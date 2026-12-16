module MathDraw.Core.Scene
  ( unwrapUV
  , measureScene
  , renderScene
  , renderOverlay
  , shipoutPdf
  , shipoutSvg
  , shipoutGlb
  ) where

import System.Directory (makeAbsolute)
import MathDraw.Core.Encode
import MathDraw.Core.Layout (Box2D (..), Viewport (..))
import MathDraw.Core.Session (rpcDraw)
import MathDraw.Core.Wire (decodePoint2)
import MathDraw.Core.Types
import MathDraw.Wire.MsgPack (MpVal (..), expectDouble, expectMap, expectUInt, lookupKey)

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

measureScene :: CameraSpec -> Viewport -> Scene3D -> Draw (Maybe SceneMeasure)
measureScene cam vp scene
  | invalidSceneTransform scene = invalidTransform
  | otherwise =
      let req = MpMap
            [ ("op", MpStr "MeasureScene")
            , ("camera", encCamSpec cam)
            , ("viewport_pt", encViewport vp)
            , ("scene", encScene3D scene)
            ]
          expectBoolVal v = case v of
            MpBool b -> Right b
            _        -> Left "expected bool"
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
      in rpcDraw req parse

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
shipoutPdf :: FilePath -> Maybe [TexLabel] -> Box2D -> Draw ()
shipoutPdf path labels box = Draw $ \conn -> do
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
        , ("tex_labels", encMaybe (MpArr . map encode) labels)
        ]
  unDraw (rpcDraw req (\_ -> Right ())) conn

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
