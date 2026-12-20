module MathDraw.Core.Scene
  ( unwrapUV
  , measureScene
  , renderScene
  , prepareScene
  , renderPreparedFrame
  , measurePreparedFrame
  , preparedMeshNodes
  , renderOverlay
  , shipoutPdf
  , shipoutSvg
  , shipoutGlb
  ) where

import Control.Monad ((>=>))
import System.Directory (makeAbsolute)
import MathDraw.Core.Encode
import MathDraw.Core.Layout (Box2D (..), Viewport (..))
import MathDraw.Core.Session (rpcDraw)
import MathDraw.Core.Wire (decodePoint2, expectArr)
import MathDraw.Core.Types
import MathDraw.Wire.MsgPack (MpVal (..), expectDouble, expectMap, expectStr, expectUInt, lookupKey)

invalidSceneTransform :: Scene3D -> Bool
invalidSceneTransform scene = any (\node -> length (nodeTransform node) /= 16) (sceneMeshes scene)

invalidTransform :: Draw a
invalidTransform = drawError (DrawError "INVALID_TRANSFORM" "expected 16-element column-major Mat4")

panelRequest :: [(String, MpVal)] -> Draw Box2D
panelRequest fields = rpcDraw (MpMap fields) parse
  where
    parse kvs = do
      d   <- lookupKey "diagram" kvs >>= expectMap
      pid <- lookupKey "id" d >>= expectUInt
      w   <- lookupKey "width_pt" d >>= expectDouble
      h   <- lookupKey "height_pt" d >>= expectDouble
      Right (Panel2D pid w h)

unwrapUV :: Mesh3D -> Viewport -> Maybe UVView -> [UVItem] -> Draw Box2D
unwrapUV host vp mView items
  | maybe False (invalidSceneTransform . uvScene) mView = invalidTransform
  | otherwise = panelRequest
      [ ("op", MpStr "UnwrapItems")
      , ("host", encMeshHandle host)
      , ("viewport_pt", encViewport vp)
      , ("items", MpArr (map encUVItem items))
      , ("view", encMaybe encUVView mView)
      ]

measureRequest :: [(String, MpVal)] -> Draw (Maybe SceneMeasure)
measureRequest fields = rpcDraw (MpMap fields) parse
  where
    expectBoolVal (MpBool b) = Right b
    expectBoolVal _ = Left "expected bool"
    parse kvs = do
      isEmpty <- lookupKey "empty" kvs >>= expectBoolVal
      if isEmpty
        then Right Nothing
        else do
          mn <- lookupKey "ink_min" kvs >>= decodePoint2
          mx <- lookupKey "ink_max" kvs >>= decodePoint2
          z0 <- lookupKey "z_min" kvs >>= expectDouble
          z1 <- lookupKey "z_max" kvs >>= expectDouble
          bh <- lookupKey "behind_camera" kvs >>= expectBoolVal
          Right (Just (SceneMeasure mn mx (z0, z1) bh))

measureScene :: CameraSpec -> Viewport -> Scene3D -> Draw (Maybe SceneMeasure)
measureScene cam vp scene
  | invalidSceneTransform scene = invalidTransform
  | otherwise = measureRequest
      [ ("op", MpStr "MeasureScene")
      , ("camera", encCamSpec cam)
      , ("viewport_pt", encViewport vp)
      , ("scene", encScene3D scene)
      ]

prepareScene :: Scene3D -> Draw PreparedScene
prepareScene scene
  | invalidSceneTransform scene = invalidTransform
  | otherwise = rpcDraw (MpMap [("op", MpStr "PrepareScene"), ("scene", encScene3D scene)]) parse
  where
    parse kvs = do
      ident <- lookupKey "handle" kvs >>= expectUInt
      ns <- lookupKey "nodes" kvs
      case ns of
        MpArr nodes -> PreparedScene ident <$> mapM (fmap MeshNodeId . expectUInt) nodes
        _ -> Left "expected prepared scene node IDs"

preparedMeshNodes :: PreparedScene -> [MeshNodeId]
preparedMeshNodes (PreparedScene _ nodes) = nodes

frameFields :: PreparedScene -> Viewport -> [NodeUpdate] -> [(String, MpVal)]
frameFields (PreparedScene ident _) vp updates =
  [ ("prepared", MpUInt ident)
  , ("viewport_pt", encViewport vp)
  , ("updates", MpArr (map encode updates))
  ]
  where
    encode (NodeUpdate (MeshNodeId node) transform material) = MpMap
      [ ("node", MpUInt node)
      , ("transform", encMaybe (MpArr . map MpFloat) transform)
      , ("material", encMaybe encMaterial material)
      ]

validUpdates :: [NodeUpdate] -> Bool
validUpdates = all (maybe True ((== 16) . length) . updateTransform)

renderPreparedFrame :: PreparedScene -> ViewSpec -> Viewport -> [NodeUpdate] -> Draw Box2D
renderPreparedFrame scene view vp updates
  | not (validUpdates updates) = invalidTransform
  | otherwise = panelRequest
      (("op", MpStr "RenderPreparedFrame") : ("view", encViewSpec view) : frameFields scene vp updates)

measurePreparedFrame :: PreparedScene -> CameraSpec -> Viewport -> [NodeUpdate] -> Draw (Maybe SceneMeasure)
measurePreparedFrame scene cam vp updates
  | not (validUpdates updates) = invalidTransform
  | otherwise = measureRequest
      (("op", MpStr "MeasurePreparedFrame") : ("camera", encCamSpec cam) : frameFields scene vp updates)

renderScene :: ViewSpec -> Viewport -> Scene3D -> Draw Box2D
renderScene view vp scene
  | invalidSceneTransform scene = invalidTransform
  | otherwise = panelRequest
      [ ("op", MpStr "RenderWith")
      , ("view", encViewSpec view)
      , ("viewport_pt", encViewport vp)
      , ("scene", encScene3D scene)
      ]

renderOverlay :: Viewport -> Overlay2DLayer -> Draw Box2D
renderOverlay (Viewport vw vh) ov = panelRequest
  [ ("op", MpStr "Render2DOverlay")
  , ("viewport_pt", MpArr [MpFloat vw, MpFloat vh])
  , ("layer", encOverlay2D ov)
  ]

-- Resolves relative output paths against the client CWD before sending to mathdraw-daemon.
parsePdfReport :: [(String,MpVal)] -> Either String PdfReport
parsePdfReport fields = do
  r <- lookupKey "report" fields >>= expectMap
  let objects k parse = lookupKey k r >>= expectArr >>= mapM (expectMap >=> parse)
  PdfReport <$> objects "fonts" font <*> objects "occurrences" site
            <*> number r "embedded" <*> number r "outlined"
            <*> number r "mapped" <*> number r "unmapped" <*> bool r "tex_written"
  where
    number m k = fromIntegral <$> (lookupKey k m >>= expectUInt)
    str m k = lookupKey k m >>= expectStr
    bool m k = do
      b <- lookupKey k m
      case b of
        MpBool x -> Right x
        _ -> Left "Expected boolean PDF report flag"
    reason MpNil = Right Nothing
    reason v = Just <$> expectStr v
    font m = PdfFont <$> str m "instance" <*> str m "name" <*> number m "glyphs"
                     <*> number m "bytes" <*> str m "format" <*> str m "permission"
    site m = PdfOccurrence <$> number m "panel" <*> number m "layer" <*> number m "stamp"
                          <*> str m "instance" <*> number m "glyphs" <*> bool m "mapped"
                          <*> bool m "embedded" <*> (lookupKey "fallback" m >>= reason)

shipoutPdf :: FilePath -> PdfSpec -> Box2D -> Draw PdfReport
shipoutPdf path (PdfSpec mode labels) box = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let encode (TexLabel i (x, y) tex) = MpMap
        [ ("panel", MpInt i)
        , ("baseline", MpArr [MpFloat x, MpFloat y])
        , ("latex", MpStr tex)
        ]
      req = MpMap
        [ ("op", MpStr "ExportPdf")
        , ("path", MpStr absPath)
        , ("diagram", encBox2D box)
        , ("pdf_spec", MpMap [("text_mode",MpStr (show mode))
                             ,("tex_labels",encMaybe (MpArr . map encode) labels)])
        ]
  unDraw (rpcDraw req parsePdfReport) conn

shipoutSvg :: FilePath -> Box2D -> Draw ()
shipoutSvg path box = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let req = MpMap
        [ ("op", MpStr "ExportSvg")
        , ("path", MpStr absPath)
        , ("diagram", encBox2D box)
        ]
  unDraw (rpcDraw req (\_ -> Right ())) conn

shipoutGlb :: FilePath -> Scene3D -> Draw ()
shipoutGlb path scene
  | invalidSceneTransform scene = invalidTransform
  | otherwise = Draw $ \conn -> do
      absPath <- makeAbsolute path
      let req = MpMap
            [ ("op", MpStr "ExportGlb")
            , ("path", MpStr absPath)
            , ("scene", encScene3D scene)
            ]
      unDraw (rpcDraw req (\_ -> Right ())) conn
