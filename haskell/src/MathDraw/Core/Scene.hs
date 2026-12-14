module MathDraw.Core.Scene where

import System.Directory (makeAbsolute)
import MathDraw.Core.Encode
import MathDraw.Core.Ops (bakeTranslate, texAsset, textLayout, typstAsset)
import MathDraw.Core.Session (rpcDraw)
import qualified MathDraw.Core.Tolerance as Tol
import MathDraw.Core.Types
import MathDraw.Std.Layout (Diagram2D (..), Viewport (..))
import MathDraw.Wire.MsgPack (MpVal (..), expectDouble, expectMap, expectUInt, lookupKey)

cylinder :: CylinderSpec -> Geometry3D
cylinder spec = Geometry3D (GeomInlineCyl spec) (0.0, 0.0, 0.0) SolverAuto

sphere :: SphereSpec -> Geometry3D
sphere spec = Geometry3D (GeomInlineSphere spec) (0.0, 0.0, 0.0) SolverAuto

meshNode :: Geometry3D -> Scene3D
meshNode g = mempty { sceneMeshes = [SceneMeshItem g defaultMat Nothing Nothing] }

wrappedNode :: Wrapped3D -> Scene3D
wrappedNode wp = mempty { sceneWrapped = [wp] }

updateMeshItems :: (SceneItem -> SceneItem) -> Scene3D -> Scene3D
updateMeshItems f s = s { sceneMeshes = map f (sceneMeshes s) }

material :: MaterialSpec -> Scene3D -> Scene3D
material mat = updateMeshItems (\(SceneMeshItem g _ sil hsil) -> SceneMeshItem g mat sil hsil)

transparency :: TransparencyMode -> Scene3D -> Scene3D
transparency mode = updateMeshItems $ \(SceneMeshItem g mat sil hsil) ->
  SceneMeshItem g (mat { matTransparency = mode }) sil hsil

shading :: ShadingMode -> Scene3D -> Scene3D
shading mode = updateMeshItems $ \(SceneMeshItem g mat sil hsil) ->
  SceneMeshItem g (mat { matShading = mode }) sil hsil

silhouette :: StrokeStyle -> Scene3D -> Scene3D
silhouette sil = updateMeshItems (\(SceneMeshItem g mat _ hsil) -> SceneMeshItem g mat (Just sil) hsil)

hiddenSilhouette :: StrokeStyle -> Scene3D -> Scene3D
hiddenSilhouette hsil = updateMeshItems (\(SceneMeshItem g mat sil _) -> SceneMeshItem g mat sil (Just hsil))

silhouetteBoth :: StrokeStyle -> StrokeStyle -> Scene3D -> Scene3D
silhouetteBoth vis hid = updateMeshItems (\(SceneMeshItem g mat _ _) -> SceneMeshItem g mat (Just vis) (Just hid))

lighting :: LightingSpec -> Scene3D -> Scene3D
lighting l s = s { sceneLighting = l }

camera :: CameraSpec -> Scene3D -> Scene3D
camera c s = s { sceneCamera = c }

cameraClip :: (Double, Double) -> Scene3D -> Scene3D
cameraClip nf s = s { sceneCameraClip = Just nf }

tuning :: TuningSpec -> Scene3D -> Scene3D
tuning t s = s { sceneTuning = t }

stroke3d :: StrokeStyle -> Maybe StrokeStyle -> Curve3DData -> Scene3D
stroke3d vis hid c = mempty { sceneCurves = [Curve3D (curveDataPts c) vis hid Nothing] }

translate3d :: Vec3 -> Geometry3D -> Geometry3D
translate3d (dx, dy, dz) g =
  let (ox, oy, oz) = geomTranslate g
  in g { geomTranslate = (ox + dx, oy + dy, oz + dz) }

withSolver :: GeometrySolver -> Geometry3D -> Geometry3D
withSolver s g = g { geomSolver = s }


panelRequest :: [(String, MpVal)] -> Draw Diagram2D
panelRequest fields = rpcDraw (MpMap fields) parse
  where
    parse kvs = do
      d <- lookupKey "diagram" kvs >>= expectMap
      pid <- lookupKey "id" d >>= expectUInt
      w <- lookupKey "width_pt" d >>= expectDouble
      h <- lookupKey "height_pt" d >>= expectDouble
      Right (Panel2D pid w h)

renderWith :: RenderOptions -> Viewport -> Scene3D -> Draw Diagram2D
renderWith opts vp scene = panelRequest
  [ ("op", MpStr "RenderWith")
  , ("viewport_pt", encViewport vp)
  , ("scene", encScene3D scene)
  , ("options", encRenderOptions opts)
  ]

unwrapUVItems :: Geometry3D -> Viewport -> [UVItem] -> Draw Diagram2D
unwrapUVItems host vp = unwrapItems host vp Nothing

unwrapVisibleUV :: Geometry3D -> Viewport -> UVView -> [UVItem] -> Draw Diagram2D
unwrapVisibleUV host vp view = unwrapItems host vp (Just view)

unwrapItems :: Geometry3D -> Viewport -> Maybe UVView -> [UVItem] -> Draw Diagram2D
unwrapItems raw vp view items = do
  host <- bakeTranslate raw
  panelRequest
    [ ("op", MpStr "UnwrapItems")
    , ("host", encGeomInput host)
    , ("viewport_pt", encViewport vp)
    , ("items", MpArr (map encUVItem items))
    , ("view", encMaybe encView view)
    ]

-- Resolves relative output paths against the client CWD before sending to mathdraw-daemon.
outputPdf :: FilePath -> Diagram2D -> Draw ()
outputPdf path diag = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let req = MpMap
        [ ("op", MpStr "ExportPdf")
        , ("path", MpStr absPath)
        , ("diagram", encDiagram diag)
        , ("emit_pdf_tex", MpBool False)
        ]
  unDraw (rpcDraw req (\_ -> Right ())) conn

outputSvg :: FilePath -> Diagram2D -> Draw ()
outputSvg path diag = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let req = MpMap
        [ ("op", MpStr "ExportSvg")
        , ("path", MpStr absPath)
        , ("diagram", encDiagram diag)
        ]
  unDraw (rpcDraw req (\_ -> Right ())) conn

outputGlb :: FilePath -> Scene3D -> Draw ()
outputGlb path scene = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let req = MpMap
        [ ("op", MpStr "ExportGlb")
        , ("path", MpStr absPath)
        , ("scene", encScene3D scene)
        ]
  unDraw (rpcDraw req (\_ -> Right ())) conn

-- Connects to mathdraw-daemon, executes the Draw session, and guarantees EndSession unpinning.

labelNode :: Label3D -> Scene3D
labelNode lbl = mempty { sceneLabels = [lbl] }

label3dAt :: Pt3 -> Pt2 -> Double -> Maybe Color -> Asset2D -> Scene3D
label3dAt anchor offPt heightPt mCol asset =
  let aspect = assetWidthPt asset / max Tol.labelHeightMinPt (assetHeightPt asset)
      wPt = heightPt * aspect
  in labelNode (Label3D anchor offPt asset wPt heightPt mCol)

textLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
textLabel3d anchor txt sizePt col = do
  a <- textLayout txt sizePt
  pure (label3dAt anchor (4.0, 4.0) (assetHeightPt a) (Just col) a)

texLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
texLabel3d = formulaLabel3d texAsset

typstLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
typstLabel3d = formulaLabel3d typstAsset

formulaLabel3d :: (String -> Draw Asset2D) -> Pt3 -> String -> Double -> Color -> Draw Scene3D
formulaLabel3d makeAsset anchor src heightPt col = do
  a <- makeAsset src
  pure (label3dAt anchor (4.0, 4.0) heightPt (Just col) a)


overlay2d :: Overlay2DLayer -> Scene3D
overlay2d ov = mempty { sceneOverlays2d = [ov] }

clipBy2d :: [PathCmd] -> Overlay2DLayer -> Overlay2DLayer
clipBy2d cmds ov = ov { overlayClip = Just cmds }

stampAsset2d :: Double -> Double -> Double -> Double -> Maybe Color -> Asset2D -> StampedAsset2D
stampAsset2d x y w h col a = StampedAsset2D x y w h a col

render2dOverlay :: Viewport -> Overlay2DLayer -> Draw Diagram2D
render2dOverlay (Viewport vw vh) ov =
  let req = MpMap
        [ ("op", MpStr "Render2DOverlay")
        , ("viewport_pt", MpArr [MpFloat vw, MpFloat vh])
        , ("layer", encOverlay2D ov)
        ]
      parse kvs = do
        dMap <- lookupKey "diagram" kvs >>= expectMap
        pid  <- lookupKey "id" dMap >>= expectUInt
        w    <- lookupKey "width_pt" dMap >>= expectDouble
        h    <- lookupKey "height_pt" dMap >>= expectDouble
        Right (Panel2D pid w h)
  in rpcDraw req parse

attachCurveMarkers :: [CurveMarker] -> Scene3D -> Scene3D
attachCurveMarkers mks sc =
  let promoted = [(c, mks) | c <- sceneCurves sc]
      updated  = [(c, old ++ mks) | (c, old) <- sceneMarkedCurves sc]
  in sc { sceneCurves = [], sceneMarkedCurves = updated ++ promoted }

startMarker :: MarkerKind -> Scene3D -> Scene3D
startMarker mk = attachCurveMarkers [CurveMarker 0.0 mk]

endMarker :: MarkerKind -> Scene3D -> Scene3D
endMarker mk = attachCurveMarkers [CurveMarker 1.0 mk]

midMarkers :: [(Double, MarkerKind)] -> Scene3D -> Scene3D
midMarkers pairs = attachCurveMarkers [CurveMarker t mk | (t, mk) <- pairs]

stroke3dMarked :: StrokeStyle -> Maybe StrokeStyle -> [CurveMarker] -> Curve3DData -> Scene3D
stroke3dMarked vis hid mks c =
  mempty { sceneMarkedCurves = [(Curve3D (curveDataPts c) vis hid Nothing, mks)] }

marker3d :: Pt3 -> Asset2D -> Double -> Double -> Maybe Color -> Bool -> Scene3D
marker3d pos a w h col dt =
  mempty { sceneMarkers3d = [Marker3D pos a w h col dt] }


stroke3dColored :: StrokeStyle -> Maybe StrokeStyle -> [Color] -> Curve3DData -> Scene3D
stroke3dColored vis hid cols c =
  mempty { sceneCurves = [Curve3D (curveDataPts c) vis hid (Just cols)] }

-- | Mathematica-style ColorFunction for 3D curves: maps (point, normalized parameter t in [0,1]) to Color.
colorFunctionCurve :: (Pt3 -> Double -> Color) -> StrokeStyle -> Maybe StrokeStyle -> Curve3DData -> Scene3D
colorFunctionCurve fn vis hid c =
  let pts = curveDataPts c
      n   = max 1 (length pts - 1)
      cols = [ fn pt (fromIntegral i / fromIntegral n) | (i, pt) <- zip [0 :: Int ..] pts ]
  in stroke3dColored vis hid cols c
