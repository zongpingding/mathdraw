module MathDraw.Core.Scene
  ( unwrapUV
  , measureScene
  , renderScene
  , prepareScene
  , renderPreparedFrame
  , measurePreparedFrame
  , preparedMeshNodes
  , renderOverlay
  , transformBox
  , stackBoxes
  , shipoutPdf
  , shipoutSvg
  , shipoutGlb
  , beginAnim
  , pushAnimFrame
  , finishAnim
  , abortAnim
  , shipoutMdva
  ) where

import Control.Exception (mask, onException)
import Control.Monad ((>=>), void)
import Data.Word (Word64)
import System.Directory (makeAbsolute)
import MathDraw.Core.Encode
import MathDraw.Core.Layout (Box2D (..), Viewport (..))
import MathDraw.Core.Session (rpcDraw, withScope)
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

parseDiagram :: MpVal -> Either String Box2D
parseDiagram val = do
  d <- expectMap val
  kind <- lookupKey "kind" d >>= expectStr
  case kind of
    "Panel" -> Panel2D <$> (lookupKey "id" d >>= expectUInt)
                       <*> (lookupKey "width_pt" d >>= expectDouble)
                       <*> (lookupKey "height_pt" d >>= expectDouble)
    "HCat"  -> HCat2D <$> (lookupKey "items" d >>= expectArr >>= mapM parseDiagram)
    "VCat"  -> VCat2D <$> (lookupKey "items" d >>= expectArr >>= mapM parseDiagram)
    "StrutX" -> StrutX2D <$> (lookupKey "width_pt" d >>= expectDouble)
    "StrutY" -> StrutY2D <$> (lookupKey "height_pt" d >>= expectDouble)
    _ -> Left ("Unexpected diagram kind: " ++ kind)

validateChannel :: ScalarChannel -> Maybe String
validateChannel (ChannelAutoPca r)
  | isNaN r || isInfinite r || r < 0 || r > 1 =
      Just ("invalid AutoPca min_variance_ratio " ++ show r ++ ": must be in [0, 1]")
validateChannel _ = Nothing

validateBoxTransformSpec :: BoxTransformSpec -> Maybe String
validateBoxTransformSpec spec = case btTriMode spec of
  TriKeepRaw -> Nothing
  TriIsoBands iso
    | isoBands iso <= 0 ->
        Just ("TriIsoBands requires bands >= 1 (got " ++ show (isoBands iso) ++ ")")
    | isoBands iso > 512 ->
        Just ("TriIsoBands bands " ++ show (isoBands iso) ++ " exceeds max 512")
    | isNaN (isoGamma iso) || isInfinite (isoGamma iso) || isoGamma iso <= 0 ->
        Just ("TriIsoBands gamma " ++ show (isoGamma iso) ++ " must be finite and > 0")
    | isNaN (isoMinAreaPt2 iso) || isInfinite (isoMinAreaPt2 iso) || isoMinAreaPt2 iso < 0 ->
        Just ("TriIsoBands min_area_pt2 " ++ show (isoMinAreaPt2 iso) ++ " must be finite and >= 0")
    | otherwise -> validateChannel (isoChannel iso)
  TriContourLines cl
    | clLevels cl <= 0 ->
        Just ("TriContourLines requires levels >= 1 (got " ++ show (clLevels cl) ++ ")")
    | clLevels cl > 512 ->
        Just ("TriContourLines levels " ++ show (clLevels cl) ++ " exceeds max 512")
    | isNaN (clGamma cl) || isInfinite (clGamma cl) || clGamma cl <= 0 ->
        Just ("TriContourLines gamma " ++ show (clGamma cl) ++ " must be finite and > 0")
    | otherwise -> validateChannel (clChannel cl)

transformBox :: BoxTransformSpec -> Box2D -> Draw Box2D
transformBox spec box = case validateBoxTransformSpec spec of
  Just msg -> drawError (DrawError "INVALID_TRANSFORM_SPEC" msg)
  Nothing -> rpcDraw req (\kvs -> lookupKey "diagram" kvs >>= parseDiagram)
  where
    req = MpMap
      [ ("op", MpStr "TransformBox")
      , ("diagram", encBox2D box)
      , ("spec", encBoxTransformSpec spec)
      ]

stackBoxes :: [Box2D] -> Draw Box2D
stackBoxes boxes = panelRequest
  [ ("op", MpStr "StackBoxes")
  , ("diagrams", MpArr (map encBox2D boxes))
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

encCoordMode :: CoordMode -> MpVal
encCoordMode CoordF32Planar      = MpStr "F32Planar"
encCoordMode CoordI32PlanarDelta = MpStr "I32PlanarDelta"

encPlaybackMode :: PlaybackMode -> MpVal
encPlaybackMode PlaybackOnce     = MpStr "Once"
encPlaybackMode PlaybackLoop     = MpStr "Loop"
encPlaybackMode PlaybackPingPong = MpStr "PingPong"

encExportPolicy :: ExportPolicy -> MpVal
encExportPolicy PolicyVectorOnly     = MpStr "VectorOnly"
encExportPolicy PolicyPreserveAssets = MpStr "PreserveAssets"

decCoordMode :: MpVal -> Either String CoordMode
decCoordMode v = expectStr v >>= \tag -> case tag of
  "F32Planar"      -> Right CoordF32Planar
  "I32PlanarDelta" -> Right CoordI32PlanarDelta
  other            -> Left ("unknown coord_mode: " ++ other)

decPlaybackMode :: MpVal -> Either String PlaybackMode
decPlaybackMode v = expectStr v >>= \tag -> case tag of
  "Once"     -> Right PlaybackOnce
  "Loop"     -> Right PlaybackLoop
  "PingPong" -> Right PlaybackPingPong
  other      -> Left ("unknown playback_mode: " ++ other)

decExportPolicy :: MpVal -> Either String ExportPolicy
decExportPolicy v = expectStr v >>= \tag -> case tag of
  "VectorOnly"     -> Right PolicyVectorOnly
  "PreserveAssets" -> Right PolicyPreserveAssets
  other            -> Left ("unknown export_policy: " ++ other)

parseAnimReport :: [(String, MpVal)] -> Either String AnimReport
parseAnimReport fields = do
  r <- lookupKey "report" fields >>= expectMap
  let dbl k = lookupKey k r >>= expectDouble
      u64 k = lookupKey k r >>= expectUInt
      int k = fromIntegral <$> u64 k
      strs k = lookupKey k r >>= expectArr >>= mapM expectStr
  AnimReport
    <$> dbl "width_pt"
    <*> dbl "height_pt"
    <*> int "frame_count"
    <*> int "fps_num"
    <*> int "fps_den"
    <*> (lookupKey "coord_mode" r >>= decCoordMode)
    <*> dbl "coord_scale"
    <*> (lookupKey "playback_mode" r >>= decPlaybackMode)
    <*> (lookupKey "export_policy" r >>= decExportPolicy)
    <*> u64 "total_compressed_frame_bytes"
    <*> u64 "total_raw_frame_bytes"
    <*> u64 "total_file_bytes"
    <*> int "heaviest_frame_idx"
    <*> int "heaviest_frame_comp_bytes"
    <*> int "unique_styles"
    <*> int "unique_rasters"
    <*> strs "raster_sources"
    <*> strs "warnings"

beginAnim :: FilePath -> MdvaSpec -> Int -> Draw Word64
beginAnim path spec frameCount
  | frameCount < 1 = drawError (DrawError "INVALID_SPEC" "beginAnim requires frameCount >= 1")
  | mdvaFpsNum spec < 1 || mdvaFpsDen spec < 1 =
      drawError (DrawError "INVALID_SPEC" "beginAnim requires positive fps_num and fps_den")
  | otherwise = Draw $ \conn -> do
      absPath <- makeAbsolute path
      let req = MpMap
            [ ("op", MpStr "BeginAnim")
            , ("path", MpStr absPath)
            , ("frame_count", MpUInt (fromIntegral frameCount))
            , ("fps_num", MpUInt (fromIntegral (mdvaFpsNum spec)))
            , ("fps_den", MpUInt (fromIntegral (mdvaFpsDen spec)))
            , ("coord_mode", encCoordMode (mdvaCoordMode spec))
            , ("coord_scale", MpFloat (mdvaCoordScale spec))
            , ("playback_mode", encPlaybackMode (mdvaPlaybackMode spec))
            , ("export_policy", encExportPolicy (mdvaExportPolicy spec))
            , ("background", encColor (mdvaBackground spec))
            , ("gop_size", MpUInt (fromIntegral (max 0 (mdvaGopSize spec))))
            , ("predictive_paths", MpBool (mdvaPredictivePaths spec))
            ]
      unDraw (rpcDraw req (\kvs -> lookupKey "anim_id" kvs >>= expectUInt)) conn

pushAnimFrame :: Word64 -> Int -> Box2D -> Draw ()
pushAnimFrame animId idx box =
  let req = MpMap
        [ ("op", MpStr "PushAnimFrame")
        , ("anim_id", MpUInt animId)
        , ("frame_idx", MpUInt (fromIntegral idx))
        , ("diagram", encBox2D box)
        ]
  in rpcDraw req (const (Right ()))

finishAnim :: Word64 -> Draw AnimReport
finishAnim animId =
  rpcDraw (MpMap [("op", MpStr "FinishAnim"), ("anim_id", MpUInt animId)]) parseAnimReport

abortAnim :: Word64 -> Draw ()
abortAnim animId =
  rpcDraw (MpMap [("op", MpStr "AbortAnim"), ("anim_id", MpUInt animId)]) (const (Right ()))

-- Streams N frames into a single MDVA v1.1 container via BeginAnim / PushAnimFrame / FinishAnim.
-- Each frame is evaluated and pushed inside its own child scope so panel leases are released
-- immediately after the daemon acknowledges the frame.
shipoutMdva :: FilePath -> MdvaSpec -> Int -> (Int -> Draw Box2D) -> Draw AnimReport
shipoutMdva path spec frameCount renderFrame = Draw $ \conn -> do
  let abortBestEffort animId = void $ unDraw (abortAnim animId) conn
      pushOne animId idx = withScope ReleaseAll (renderFrame idx >>= pushAnimFrame animId idx)
      pushAll animId = go 0
        where
          go idx
            | idx >= frameCount = pure (Right ())
            | otherwise = do
                r <- unDraw (pushOne animId idx) conn
                case r of
                  Left err -> pure (Left err)
                  Right () -> go (idx + 1)
  mask $ \restore -> do
    beg <- unDraw (beginAnim path spec frameCount) conn
    case beg of
      Left err -> pure (Left err)
      Right animId -> do
        pushed <- restore (pushAll animId) `onException` abortBestEffort animId
        case pushed of
          Left err -> do
            abortBestEffort animId
            pure (Left err)
          Right () ->
            restore (unDraw (finishAnim animId) conn)
              `onException` abortBestEffort animId
