module MathDraw.Core
  ( (|>)
  , (|||)
  , (===)
  , Draw
  , DrawError (..)
  , Pt2
  , Pt3
  , Vec3
  , Color (..)
  , StrokeStyle (..)
  , TransparencyMode (..)
  , ShadingMode (..)
  , GeometrySolver (..)
  , MaterialSpec (..)
  , LightingSpec (..)
  , CameraSpec (..)
  , CylinderSpec (..)
  , SphereSpec (..)
  , CutOptions (..)
  , CutResult (..)
  , UVRect (..)
  , WrapOptions (..)
  , Profile2D (..)
  , SweepOptions (..)
  , ImplicitEq (..)
  , Geometry3D
  , Wrapped3D
  , Curve3D (..)
  , Curve3DData (..)
  , SceneItem (..)
  , Scene3D (..)
  , Diagram2D (..)
  , Viewport (..)
  , runMathDraw
  , runMathDrawDefault
  , defaultCyl
  , defaultSphere
  , defaultCut
  , defaultWrap
  , defaultSweep
  , defaultMat
  , defaultLight
  , defaultCamera
  , rgb
  , withAlpha
  , black
  , white
  , slate
  , crimson
  , warmgray
  , cobalt
  , coral
  , stroke
  , strokeWidthPt
  , withAlphaStroke
  , dashed
  , strokeSolid
  , strokeDashed
  , cylinder
  , sphere
  , meshNode
  , wrappedNode
  , material
  , transparency
  , shading
  , silhouette
  , lighting
  , camera
  , stroke3d
  , translate3d
  , withSolver
  , planeZ
  , uvRect
  , sym
  , curve3d
  , curve3dNum
  , curve3dFromPts
  , circle2d
  , arc2d
  , firstBranch
  , requireSingleBranch
  , cutByPlane
  , WrapSource (..)
  , WrapBack (..)
  , WrapStyle (..)
  , defaultWrapStyle
  , wrapWith
  , sweep
  , intersectSurfaces
  , intersectSurfacesIn
  , LineVisibility (..)
  , RenderOptions (..)
  , defaultRenderOptions
  , renderWith
  , Plane3D
  , BoolOp (..)
  , FormulaLayout2D (..)
  , orthoCamera
  , hiddenSilhouette
  , silhouetteBoth
  , planeXY
  , planeXZ
  , planeYZ
  , planeFromPointNormal
  , planeFromPoints
  , projectCurveOntoPlane
  , projectCurveAlong
  , projectMeshOntoPlane
  , projectMeshAlong
  , boolOp
  , boolUnion
  , boolIntersect
  , boolDiff
  , UVItem (..)
  , UVView (..)
  , unwrapUVItems
  , unwrapVisibleUV
  , texLayout
  , typstLayout
  , intersectSurfacesWithTimeout
  , outputPdf
  , outputSvg
  , outputGlb
  , viewport
  , mm
  , cm
  , strutX
  , strutY
  , Asset2D (..)
  , PdfDoc (..)
  , Quat (..)
  , Label3D (..)
  , celBands
  , quatIdentity
  , quatNormalize
  , quatMul
  , quatAxisAngle
  , quatFromTo
  , paramSurface
  , paramSurfaceNum
  , transformMesh
  , rotateQuat
  , rotateAxis
  , rotateX
  , rotateY
  , rotateZ
  , rotateFromTo
  , scale3d
  , input
  , inputSvg
  , inputPdfPage
  , inputPdfDoc
  , pdfPage
  , inputImage
  , textLayout
  , textLayoutWithFont
  , texAsset
  , typstAsset
  , labelNode
  , label3dAt
  , textLabel3d
  , texLabel3d
  , typstLabel3d
  , intersectCurveSurface
  , segment3d
  , evalCurveAtArc
  , PathCmd (..)
  , Path2DItem (..)
  , StampedAsset2D (..)
  , Overlay2DLayer (..)
  , ConeAlign (..)
  , MarkerKind (..)
  , CurveMarker (..)
  , Marker3D (..)
  , Colormap (..)
  , moveTo
  , lineTo
  , cubicTo
  , quadTo
  , arcTo
  , closePath
  , path2dItem
  , path2d
  , svgPath
  , overlay2d
  , clipBy2d
  , stampAsset2d
  , render2dOverlay
  , startMarker
  , endMarker
  , midMarkers
  , stroke3dMarked
  , marker3d
  , cone
  , loft
  , polyhedron
  , revolve
  , extrude
  , instancedMesh
  , mat4FromPosDirScale
  , applyScalarColormap
  , setVertexColors
  , paramSurfaceWithScalar
  , MeshImportOpts (..)
  , defaultMeshImportOpts
  , importMesh3d
  , importObj
  , importStl
  , stroke3dColored
  , colorFunctionCurve
  , evalColormapHs
  , boundingBox
  , projectPoint
  , evalCurveTangent
  , evalCurveFrame
  , TuningSpec (..)
  , defaultTuning
  , tuning
  , cameraClip
  , shininess
  , creaseAngle
  , RevolveOptions (..)
  , defaultRevolve
  , revolveWith
  , SsiOptions (..)
  , defaultSsi
  , intersectSurfacesWith
  , AssetFlattenOpts (..)
  , defaultFlattenOpts
  , svgPathWith
  , textLayoutWithOpts
  , boolOpWithCrease
  , coneWithApexEps
  , applyScalarColormapRange
  , paramSurfaceWithScalarRange
  ) where

import Control.Exception (bracket, finally)
import Data.Word (Word64)
import System.Directory (makeAbsolute)
import System.Environment (lookupEnv)
import MathDraw.Core.Dual (Dual, evalSurfaceWithNormal, evalWithDeriv)
import MathDraw.Core.Wire (decodeBranches, decodePaths2D, decodePointList, parseResponse)
import MathDraw.Std.Layout
  ( Diagram2D (..)
  , Viewport (..)
  , (|||)
  , (===)
  , cm
  , mm
  , strutX
  , strutY
  , viewport
  )
import MathDraw.Wire.Client (EngineConn, callRpc, closeDaemon, connectDaemon)
import MathDraw.Wire.MsgPack
  ( MpVal (..)
  , expectDouble
  , expectMap
  , expectUInt
  , lookupKey
  )

infixl 8 |>

-- High-precedence Object-Last pipeline operator (tighter than <> / ||| / ===).
(|>) :: a -> (a -> b) -> b
x |> f = f x

type Pt2 = (Double, Double)
type Pt3 = (Double, Double, Double)
type Vec3 = (Double, Double, Double)
type Plane3D = (Double, Double, Double, Double)

data DrawError = DrawError String String deriving (Show, Eq)

newtype Draw a = Draw { unDraw :: EngineConn -> IO (Either DrawError a) }

instance Functor Draw where
  fmap f (Draw action) = Draw (\conn -> fmap (fmap f) (action conn))

instance Applicative Draw where
  pure x = Draw (\_ -> pure (Right x))
  Draw mf <*> Draw mx = Draw $ \conn -> do
    ef <- mf conn
    case ef of
      Left err -> pure (Left err)
      Right f  -> fmap (fmap f) (mx conn)

instance Monad Draw where
  Draw mx >>= k = Draw $ \conn -> do
    ex <- mx conn
    case ex of
      Left err -> pure (Left err)
      Right x  -> unDraw (k x) conn

data Color = Color Double Double Double Double deriving (Show, Eq)

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

black, white, slate, crimson, warmgray, cobalt, coral :: Color
black    = rgb 0.10 0.12 0.16
white    = rgb 1.00 1.00 1.00
slate    = rgb 0.28 0.36 0.46
crimson  = rgb 0.84 0.10 0.14
warmgray = rgb 0.72 0.74 0.78
cobalt   = rgb 0.22 0.54 0.84
coral    = rgb 0.88 0.38 0.32

data StrokeStyle = StrokeStyle
  { strokeColor :: Color
  , strokeWidth :: Double
  , strokeDash  :: [Double]
  } deriving (Show, Eq)

stroke :: Color -> StrokeStyle
stroke c = StrokeStyle c 0.8 []

strokeWidthPt :: Double -> StrokeStyle -> StrokeStyle
strokeWidthPt w s = s { strokeWidth = w }

withAlphaStroke :: Double -> StrokeStyle -> StrokeStyle
withAlphaStroke a s = s { strokeColor = withAlpha a (strokeColor s) }

dashed :: Double -> StrokeStyle -> StrokeStyle
dashed len s = s { strokeDash = [len * 3.0, len * 2.0] }

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid c w = StrokeStyle c w []

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed c w onPt offPt = StrokeStyle c w [onPt, offPt]

data TransparencyMode = PerFacet | PerSheetGroup | WholeObjectGroup deriving (Show, Eq)
data ShadingMode = Faceted | Gouraud deriving (Show, Eq)
data GeometrySolver = SolverAuto | SolverLightCut | SolverManifold | SolverCgal deriving (Show, Eq)
data BoolOp = BoolUnion | BoolIntersect | BoolDifference deriving (Show, Eq)

data FormulaLayout2D = FormulaLayout2D
  { formulaWidthPt  :: Double
  , formulaHeightPt :: Double
  , formulaPaths    :: [[Pt2]]
  } deriving (Show, Eq)

data MaterialSpec = MaterialSpec
  { matBaseColor      :: Color
  , matSpecular       :: Double
  , matShininess      :: Double
  , matCreaseAngleDeg :: Double
  , matCelBands       :: Maybe Int
  , matMeshEdge       :: Maybe StrokeStyle
  , matTransparency   :: TransparencyMode
  , matShading        :: ShadingMode
  } deriving (Show, Eq)

defaultMat :: MaterialSpec
defaultMat = MaterialSpec
  { matBaseColor      = Color 0.70 0.78 0.87 0.56
  , matSpecular       = 0.18
  , matShininess      = 24.0
  , matCreaseAngleDeg = 32.0
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = PerSheetGroup
  , matShading        = Faceted
  }

celBands :: Int -> MaterialSpec -> MaterialSpec
celBands k m = m { matCelBands = Just (max 2 k) }

shininess :: Double -> MaterialSpec -> MaterialSpec
shininess p m = m { matShininess = max 1.0 p }

creaseAngle :: Double -> MaterialSpec -> MaterialSpec
creaseAngle deg m = m { matCreaseAngleDeg = deg }

data LightingSpec = LightingSpec
  { lightDir     :: Vec3
  , lightAmbient :: Double
  , lightDiffuse :: Double
  } deriving (Show, Eq)

defaultLight :: LightingSpec
defaultLight = LightingSpec (1.2, 1.0, 2.0) 0.34 0.66

data CameraSpec = CameraSpec
  { camEye             :: Pt3
  , camTarget          :: Pt3
  , camFovDeg          :: Double
  , camOrthoHalfHeight :: Maybe Double
  } deriving (Show, Eq)

defaultCamera :: CameraSpec
defaultCamera = CameraSpec (7.4, 5.4, 3.6) (0.95, 0.0, 0.32) 35.0 Nothing

orthoCamera :: Pt3 -> Pt3 -> Double -> CameraSpec
orthoCamera eye target halfH = CameraSpec eye target 35.0 (Just halfH)

data CylinderSpec = CylinderSpec
  { cylCenter :: Pt3
  , cylRadius :: Double
  , cylZMin   :: Double
  , cylZMax   :: Double
  , cylUSegs  :: Int
  , cylVSegs  :: Int
  , cylCapped :: Bool
  } deriving (Show, Eq)

defaultCyl :: CylinderSpec
defaultCyl = CylinderSpec (1.0, 0.0, 0.0) 1.0 (-2.0) 2.0 48 12 True

data SphereSpec = SphereSpec
  { sphCenter :: Pt3
  , sphRadius :: Double
  , sphUSegs  :: Int
  , sphVSegs  :: Int
  } deriving (Show, Eq)

defaultSphere :: SphereSpec
defaultSphere = SphereSpec (0.0, 0.0, 0.0) 2.0 48 28

data CutOptions = CutOptions
  { cutCap        :: Bool
  , cutPlaneEps   :: Double
  , cutCapWeldEps :: Double
  } deriving (Show, Eq)

defaultCut :: CutOptions
defaultCut = CutOptions True 1.0e-8 1.0e-5

data UVRect = UVRect Double Double Double Double deriving (Show, Eq)

uvRect :: (Double, Double) -> (Double, Double) -> UVRect
uvRect (u0, u1) (v0, v1) = UVRect u0 u1 v0 v1

data WrapOptions = WrapOptions
  { wrapLift      :: Double
  , wrapSubdivMax :: Double
  } deriving (Show, Eq)

defaultWrap :: WrapOptions
defaultWrap = WrapOptions 0.015 0.04

data Profile2D
  = ClosedProfile [Pt2]
  | OpenProfile [Pt2]
  deriving (Show, Eq)

circle2d :: Double -> Int -> Profile2D
circle2d r segs =
  let n = max 6 segs
      pts = [ let a = (fromIntegral i / fromIntegral n) * 2.0 * pi
              in (r * cos a, r * sin a)
            | i <- [0 .. n - 1]
            ]
  in ClosedProfile pts

arc2d :: Double -> Double -> Double -> Int -> Profile2D
arc2d r startRad endRad segs =
  let n = max 2 segs
      pts = [ let a = startRad + (fromIntegral i / fromIntegral n) * (endRad - startRad)
              in (r * cos a, r * sin a)
            | i <- [0 .. n]
            ]
  in OpenProfile pts

data SweepOptions = SweepOptions
  { sweepCap        :: Bool
  , sweepClosed     :: Maybe Bool
  , sweepClosureEps :: Double
  } deriving (Show, Eq)

defaultSweep :: SweepOptions
defaultSweep = SweepOptions True Nothing 1.0e-4

data RevolveOptions = RevolveOptions
  { revolveClampFull :: Bool
  , revolveClosedV   :: Bool
  } deriving (Show, Eq)

defaultRevolve :: RevolveOptions
defaultRevolve = RevolveOptions True False

data SsiOptions = SsiOptions
  { ssiBbox           :: (Pt3, Pt3)
  , ssiGridRes        :: Int
  , ssiTimeoutMs      :: Maybe Int
  , ssiMaxNewtonIters :: Int
  , ssiTol            :: Double
  , ssiMaxTraceSteps  :: Int
  } deriving (Show, Eq)

defaultSsi :: SsiOptions
defaultSsi = SsiOptions ((-2.5, -2.5, -2.5), (2.5, 2.5, 2.5)) 30 Nothing 14 1.0e-9 400

data AssetFlattenOpts = AssetFlattenOpts
  { flattenCurveSteps  :: Int
  , flattenMiterMinCos :: Double
  } deriving (Show, Eq)

defaultFlattenOpts :: AssetFlattenOpts
defaultFlattenOpts = AssetFlattenOpts 10 0.35

data TuningSpec = TuningSpec
  { tunHlrRayBias         :: Double
  , tunHlrRayBiasMin      :: Double
  , tunHlrPierceEps       :: Double
  , tunSilOpenRayBias     :: Double
  , tunSilSmoothNormBias  :: Double
  , tunSilSmoothViewBias  :: Double
  , tunSilCornerSplitDeg  :: Double
  , tunSilSimplifyPt      :: Double
  , tunRasterMaxPx        :: Int
  , tunAntiSeamBevelPt    :: Double
  , tunPanelBorderWidthPt :: Double
  } deriving (Show, Eq)

defaultTuning :: TuningSpec
defaultTuning = TuningSpec
  { tunHlrRayBias         = 0.0025
  , tunHlrRayBiasMin      = 0.012
  , tunHlrPierceEps       = 1.0e-4
  , tunSilOpenRayBias     = 0.004
  , tunSilSmoothNormBias  = 0.0015
  , tunSilSmoothViewBias  = 0.0004
  , tunSilCornerSplitDeg  = 41.4
  , tunSilSimplifyPt      = 0.35
  , tunRasterMaxPx        = 420
  , tunAntiSeamBevelPt    = 0.18
  , tunPanelBorderWidthPt = 0.5
  }

newtype ImplicitEq = ImplicitEq String deriving (Show, Eq)

sym :: String -> ImplicitEq
sym = ImplicitEq

data GeomRef
  = GeomInlineCyl CylinderSpec
  | GeomInlineSphere SphereSpec
  | GeomHandleRef Word64
  deriving (Show, Eq)

data Geometry3D = Geometry3D
  { geomRef       :: GeomRef
  , geomTranslate :: Vec3
  , geomSolver    :: GeometrySolver
  } deriving (Show, Eq)

newtype Wrapped3D = Wrapped3D Word64 deriving (Show, Eq)

data CutResult = CutResult
  { cutLower :: Geometry3D
  , cutUpper :: Geometry3D
  } deriving (Show, Eq)

-- Strictly evaluated 3D curve samples with optional analytical tangents from Dual auto-diff.
data Curve3DData = Curve3DData
  { curveDataPts      :: [Pt3]
  , curveDataTangents :: [Vec3]
  } deriving (Show, Eq)

forcePt3 :: Pt3 -> Pt3
forcePt3 p@(x, y, z) = x `seq` y `seq` z `seq` p

forcePt3List :: [Pt3] -> [Pt3]
forcePt3List [] = []
forcePt3List (p:ps) =
  let p' = forcePt3 p
      ps' = forcePt3List ps
  in p' `seq` ps' `seq` (p' : ps')

curve3d :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3DData
curve3d f (t0, t1) steps =
  let n = max 2 steps
      samples = [ let t = t0 + (fromIntegral i / fromIntegral n) * (t1 - t0)
                  in evalWithDeriv f t
                | i <- [0 .. n]
                ]
      pts = forcePt3List (map fst samples)
      tangs = forcePt3List (map snd samples)
  in pts `seq` tangs `seq` Curve3DData pts tangs

curve3dNum :: (Double -> Pt3) -> (Double, Double) -> Int -> Curve3DData
curve3dNum f (t0, t1) steps =
  let n = max 2 steps
      pts = forcePt3List
              [ let t = t0 + (fromIntegral i / fromIntegral n) * (t1 - t0)
                in f t
              | i <- [0 .. n]
              ]
      dt = (t1 - t0) / fromIntegral n
      diff h (x,y,z) (u,v,w)
        | h == 0 = (0,0,0)
        | otherwise = ((u-x)/h, (v-y)/h, (w-z)/h)
      tangents = case pts of
        a:b:_ -> diff dt a b : zipWith (diff (2*dt)) pts (drop 2 pts)
                 ++ [diff dt (pts !! (n-1)) (last pts)]
        _ -> []
      strictTangents = forcePt3List tangents
  in pts `seq` strictTangents `seq` Curve3DData pts strictTangents

curve3dFromPts :: [Pt3] -> Curve3DData
curve3dFromPts pts = Curve3DData pts []

data Curve3D = Curve3D
  { curvePoints       :: [Pt3]
  , curveVisible      :: StrokeStyle
  , curveHidden       :: Maybe StrokeStyle
  , curveVertexColors :: Maybe [Color]
  } deriving (Show, Eq)

data SceneItem = SceneMeshItem Geometry3D MaterialSpec (Maybe StrokeStyle) (Maybe StrokeStyle) deriving (Show, Eq)

data Asset2D = Asset2D
  { assetHandle   :: Word64
  , assetWidthPt  :: Double
  , assetHeightPt :: Double
  } deriving (Show, Eq)

data PdfDoc = PdfDoc
  { pdfDocHandle :: Word64
  , pdfPageCount :: Int
  } deriving (Show, Eq)

data Quat = Quat !Double !Double !Double !Double deriving (Show, Eq)

data Label3D = Label3D
  { labelAnchor   :: Pt3
  , labelOffsetPt :: Pt2
  , labelAsset    :: Asset2D
  , labelWidthPt  :: Double
  , labelHeightPt :: Double
  , labelColor    :: Maybe Color
  } deriving (Show, Eq)

data PathCmd
  = MoveTo Pt2
  | LineTo Pt2
  | CubicTo Pt2 Pt2 Pt2
  | QuadTo Pt2 Pt2
  | ArcTo Double Double Double Bool Bool Pt2
  | ClosePath
  deriving (Show, Eq)

data Path2DItem = Path2DItem
  { pathCmds   :: [PathCmd]
  , pathFill   :: Maybe Color
  , pathStroke :: Maybe StrokeStyle
  } deriving (Show, Eq)

data StampedAsset2D = StampedAsset2D
  { stampXPt      :: Double
  , stampYPt      :: Double
  , stampWidthPt  :: Double
  , stampHeightPt :: Double
  , stampAsset    :: Asset2D
  , stampColor    :: Maybe Color
  } deriving (Show, Eq)

data Overlay2DLayer = Overlay2DLayer
  { overlayClip   :: Maybe [PathCmd]
  , overlayItems  :: [Path2DItem]
  , overlayStamps :: [StampedAsset2D]
  } deriving (Show, Eq)

data ConeAlign
  = ConeAlignChord
  | ConeAlignBaseTangent
  deriving (Show, Eq)

data MarkerKind
  = ScreenMarker Asset2D Double Double (Maybe Color)
  | ConeMarker3D Double Double Color
  | ConeMarker3DAligned Double Double Color ConeAlign
  deriving (Show, Eq)

data CurveMarker = CurveMarker
  { markerPos  :: Double
  , markerKind :: MarkerKind
  } deriving (Show, Eq)

data Marker3D = Marker3D
  { marker3dPos       :: Pt3
  , marker3dAsset     :: Asset2D
  , marker3dWidthPt   :: Double
  , marker3dHeightPt  :: Double
  , marker3dColor     :: Maybe Color
  , marker3dDepthTest :: Bool
  } deriving (Show, Eq)

data Colormap = Viridis | Plasma | CoolWarm | Turbo deriving (Show, Eq)

data Scene3D = Scene3D
  { sceneMeshes       :: [SceneItem]
  , sceneCurves       :: [Curve3D]
  , sceneMarkedCurves :: [(Curve3D, [CurveMarker])]
  , sceneWrapped      :: [Wrapped3D]
  , sceneLabels       :: [Label3D]
  , sceneMarkers3d    :: [Marker3D]
  , sceneOverlays2d   :: [Overlay2DLayer]
  , sceneLighting     :: LightingSpec
  , sceneCamera       :: CameraSpec
  , sceneCameraClip   :: Maybe (Double, Double)
  , sceneTuning       :: TuningSpec
  } deriving (Show, Eq)

instance Semigroup Scene3D where
  a <> b = Scene3D
    { sceneMeshes       = sceneMeshes a ++ sceneMeshes b
    , sceneCurves       = sceneCurves a ++ sceneCurves b
    , sceneMarkedCurves = sceneMarkedCurves a ++ sceneMarkedCurves b
    , sceneWrapped      = sceneWrapped a ++ sceneWrapped b
    , sceneLabels       = sceneLabels a ++ sceneLabels b
    , sceneMarkers3d    = sceneMarkers3d a ++ sceneMarkers3d b
    , sceneOverlays2d   = sceneOverlays2d a ++ sceneOverlays2d b
    , sceneLighting     = if sceneLighting b /= defaultLight then sceneLighting b else sceneLighting a
    , sceneCamera       = if sceneCamera b /= defaultCamera then sceneCamera b else sceneCamera a
    , sceneCameraClip   = maybe (sceneCameraClip a) Just (sceneCameraClip b)
    , sceneTuning       = if sceneTuning b /= defaultTuning then sceneTuning b else sceneTuning a
    }

instance Monoid Scene3D where
  mempty = Scene3D [] [] [] [] [] [] [] defaultLight defaultCamera Nothing defaultTuning
  mappend = (<>)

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

planeZ :: Double -> Plane3D
planeZ z = (0.0, 0.0, 1.0, -z)

planeXY :: Double -> Plane3D
planeXY z = (0.0, 0.0, 1.0, -z)

planeXZ :: Double -> Plane3D
planeXZ y = (0.0, 1.0, 0.0, -y)

planeYZ :: Double -> Plane3D
planeYZ x = (1.0, 0.0, 0.0, -x)

planeFromPointNormal :: Pt3 -> Vec3 -> Plane3D
planeFromPointNormal (px, py, pz) (nx, ny, nz) =
  (nx, ny, nz, -(nx * px + ny * py + nz * pz))

planeFromPoints :: Pt3 -> Pt3 -> Pt3 -> Plane3D
planeFromPoints (x0, y0, z0) (x1, y1, z1) (x2, y2, z2) =
  let ux = x1 - x0; uy = y1 - y0; uz = z1 - z0
      vx = x2 - x0; vy = y2 - y0; vz = z2 - z0
      nx = uy * vz - uz * vy
      ny = uz * vx - ux * vz
      nz = ux * vy - uy * vx
  in planeFromPointNormal (x0, y0, z0) (nx, ny, nz)

projectPointAlong :: Plane3D -> Vec3 -> Pt3 -> Either String Pt3
projectPointAlong (a, b, c, d) (dx, dy, dz) (px, py, pz) =
  let nLen = sqrt (a * a + b * b + c * c)
      dLen = sqrt (dx * dx + dy * dy + dz * dz)
  in if nLen < 1e-12 || dLen < 1e-12
       then Left "plane normal or projection direction is zero"
       else
         let nx = a / nLen; ny = b / nLen; nz = c / nLen; dn = d / nLen
             ux = dx / dLen; uy = dy / dLen; uz = dz / dLen
             denom = nx * ux + ny * uy + nz * uz
         in if abs denom < 1e-9
              then Left "projection direction is parallel to target plane"
              else
                let t = -(nx * px + ny * py + nz * pz + dn) / denom
                in Right (px + t * ux, py + t * uy, pz + t * uz)

-- Pure orthogonal projection of a 3D curve onto an arbitrary plane.
projectCurveOntoPlane :: Plane3D -> Curve3DData -> Curve3DData
projectCurveOntoPlane pl@(a, b, c, _) curve =
  let projectOne p = either (const p) id (projectPointAlong pl (a, b, c) p)
  in Curve3DData (map projectOne (curveDataPts curve)) []

-- Oblique projection of a 3D curve along a direction vector onto an arbitrary plane.
projectCurveAlong :: Plane3D -> Vec3 -> Curve3DData -> Draw Curve3DData
projectCurveAlong pl dir curve =
  case mapM (projectPointAlong pl dir) (curveDataPts curve) of
    Left msg  -> Draw (\_ -> pure (Left (DrawError "DEGENERATE_PROJECTION" msg)))
    Right pts -> pure (Curve3DData pts [])

-- Safe branch extraction without partial head.
firstBranch :: [Curve3DData] -> Draw Curve3DData
firstBranch (b : _) = pure b
firstBranch []      = Draw (\_ -> pure (Left (DrawError "EMPTY_BRANCHES" "no intersection curve branch found")))

requireSingleBranch :: [Curve3DData] -> Draw Curve3DData
requireSingleBranch [b] = pure b
requireSingleBranch xs  =
  let msg = "expected exactly 1 branch, found " ++ show (length xs)
  in Draw (\_ -> pure (Left (DrawError "BRANCH_COUNT_MISMATCH" msg)))

encVec3 :: Vec3 -> MpVal
encVec3 (x, y, z) = MpArr [MpFloat x, MpFloat y, MpFloat z]

encColor :: Color -> MpVal
encColor (Color r g b a) =
  MpMap [("r", MpFloat r), ("g", MpFloat g), ("b", MpFloat b), ("a", MpFloat a)]

encStroke :: StrokeStyle -> MpVal
encStroke s = MpMap
  [ ("color", encColor (strokeColor s))
  , ("width_pt", MpFloat (strokeWidth s))
  , ("dash_pt", MpArr (map MpFloat (strokeDash s)))
  ]

encMaybe :: (a -> MpVal) -> Maybe a -> MpVal
encMaybe _ Nothing  = MpNil
encMaybe f (Just x) = f x

encSolver :: GeometrySolver -> MpVal
encSolver s = MpStr $ case s of
  SolverAuto     -> "Auto"
  SolverLightCut -> "LightCut"
  SolverManifold -> "Manifold"
  SolverCgal     -> "Cgal"

encTransparency :: TransparencyMode -> MpVal
encTransparency t = MpStr $ case t of
  PerFacet         -> "PerFacet"
  PerSheetGroup    -> "PerSheetGroup"
  WholeObjectGroup -> "WholeObjectGroup"

encShading :: ShadingMode -> MpVal
encShading Faceted = MpStr "Faceted"
encShading Gouraud = MpStr "Gouraud"

encGeomInput :: Geometry3D -> MpVal
encGeomInput g = case geomRef g of
  GeomHandleRef h -> MpMap [("Handle", MpUInt h)]
  GeomInlineCyl c ->
    let cylMap = MpMap
          [ ("center", encVec3 (cylCenter c))
          , ("radius", MpFloat (cylRadius c))
          , ("z_min", MpFloat (cylZMin c))
          , ("z_max", MpFloat (cylZMax c))
          , ("u_segs", MpInt (cylUSegs c))
          , ("v_segs", MpInt (cylVSegs c))
          , ("capped", MpBool (cylCapped c))
          ]
    in MpMap [("Inline", MpMap [("Cylinder", cylMap)])]
  GeomInlineSphere s ->
    let sphMap = MpMap
          [ ("center", encVec3 (sphCenter s))
          , ("radius", MpFloat (sphRadius s))
          , ("u_segs", MpInt (sphUSegs s))
          , ("v_segs", MpInt (sphVSegs s))
          ]
    in MpMap [("Inline", MpMap [("Sphere", sphMap)])]

encProfile :: Profile2D -> MpVal
encProfile (ClosedProfile pts) =
  MpMap [("Closed", MpMap [("points", MpArr [MpArr [MpFloat x, MpFloat y] | (x, y) <- pts])])]
encProfile (OpenProfile pts) =
  MpMap [("Open", MpMap [("points", MpArr [MpArr [MpFloat x, MpFloat y] | (x, y) <- pts])])]

encMaterial :: MaterialSpec -> MpVal
encMaterial m = MpMap
  [ ("base_color", encColor (matBaseColor m))
  , ("specular", MpFloat (matSpecular m))
  , ("shininess", MpFloat (matShininess m))
  , ("crease_angle_deg", MpFloat (matCreaseAngleDeg m))
  , ("cel_bands", encMaybe (MpUInt . fromIntegral) (matCelBands m))
  , ("mesh_edge", encMaybe encStroke (matMeshEdge m))
  , ("transparency", encTransparency (matTransparency m))
  , ("shading", encShading (matShading m))
  ]

encTuning :: TuningSpec -> MpVal
encTuning t = MpMap
  [ ("hlr_ray_bias", MpFloat (tunHlrRayBias t))
  , ("hlr_ray_bias_min", MpFloat (tunHlrRayBiasMin t))
  , ("hlr_pierce_eps", MpFloat (tunHlrPierceEps t))
  , ("sil_open_ray_bias", MpFloat (tunSilOpenRayBias t))
  , ("sil_smooth_normal_bias", MpFloat (tunSilSmoothNormBias t))
  , ("sil_smooth_view_bias", MpFloat (tunSilSmoothViewBias t))
  , ("sil_corner_split_deg", MpFloat (tunSilCornerSplitDeg t))
  , ("sil_simplify_pt", MpFloat (tunSilSimplifyPt t))
  , ("raster_max_px", MpUInt (fromIntegral (max 16 (tunRasterMaxPx t))))
  , ("anti_seam_bevel_pt", MpFloat (tunAntiSeamBevelPt t))
  , ("panel_border_width_pt", MpFloat (tunPanelBorderWidthPt t))
  ]

encFlattenOpts :: AssetFlattenOpts -> MpVal
encFlattenOpts o = MpMap
  [ ("curve_steps", MpUInt (fromIntegral (max 2 (flattenCurveSteps o))))
  , ("miter_min_cos", MpFloat (flattenMiterMinCos o))
  ]

encDiagram :: Diagram2D -> MpVal
encDiagram d = case d of
  Panel2D pid w h ->
    MpMap [("kind", MpStr "Panel"), ("id", MpUInt pid), ("width_pt", MpFloat w), ("height_pt", MpFloat h)]
  HCat2D xs -> MpMap [("kind", MpStr "HCat"), ("items", MpArr (map encDiagram xs))]
  VCat2D xs -> MpMap [("kind", MpStr "VCat"), ("items", MpArr (map encDiagram xs))]
  StrutX2D w -> MpMap [("kind", MpStr "StrutX"), ("width_pt", MpFloat w)]
  StrutY2D h -> MpMap [("kind", MpStr "StrutY"), ("height_pt", MpFloat h)]

rpcDraw :: MpVal -> ([(String, MpVal)] -> Either String a) -> Draw a
rpcDraw req parseOk = Draw $ \conn -> do
  raw <- callRpc conn req
  pure $ case raw of
    Left wireErr -> Left (DrawError "WIRE_ERR" wireErr)
    Right mpVal  -> parseResponse DrawError mpVal parseOk

cutByPlane :: (Double, Double, Double, Double) -> CutOptions -> Geometry3D -> Draw CutResult
cutByPlane (a, b, c, d) opts targetRaw = do
  target <- bakeTranslate targetRaw
  let req = MpMap
        [ ("op", MpStr "CutByPlane")
        , ("target", encGeomInput target)
        , ("plane", MpArr [MpFloat a, MpFloat b, MpFloat c, MpFloat d])
        , ("solver", encSolver (geomSolver target))
        , ("opts", MpMap
            [ ("cut_cap", MpBool (cutCap opts))
            , ("plane_eps", MpFloat (cutPlaneEps opts))
            , ("cap_weld_eps", MpFloat (cutCapWeldEps opts))
            ])
        ]
      parse kvs = do
        lo <- lookupKey "lower" kvs >>= expectUInt
        hi <- lookupKey "upper" kvs >>= expectUInt
        Right (CutResult (Geometry3D (GeomHandleRef lo) (0, 0, 0) SolverAuto)
                         (Geometry3D (GeomHandleRef hi) (0, 0, 0) SolverAuto))
  rpcDraw req parse

data WrapSource = WrapPolygon [Pt2] Color | WrapAsset Asset2D deriving (Show, Eq)
data WrapBack = HideBack | ShowBack | FadeBack Double deriving (Show, Eq)
data WrapStyle = WrapStyle
  { wrapOpacity :: Double
  , wrapTint :: Maybe Color
  , wrapBack :: WrapBack
  } deriving (Show, Eq)

defaultWrapStyle :: WrapStyle
defaultWrapStyle = WrapStyle 1 Nothing HideBack

encSource :: WrapSource -> MpVal
encSource (WrapPolygon ps color) = MpMap
  [ ("kind", MpStr "Polygon")
  , ("points", MpArr [MpArr [MpFloat x, MpFloat y] | (x,y) <- ps])
  , ("color", encColor color)
  ]
encSource (WrapAsset a) = MpMap [("kind", MpStr "Asset"), ("asset", MpUInt (assetHandle a))]

encBack :: WrapBack -> MpVal
encBack HideBack = MpNil
encBack ShowBack = MpFloat 1
encBack (FadeBack k) = MpFloat k

wrapWith :: Geometry3D -> UVRect -> WrapOptions -> WrapStyle -> WrapSource -> Draw Wrapped3D
wrapWith raw (UVRect u0 u1 v0 v1) opts style source = do
  host <- bakeTranslate raw
  let req = MpMap
        [ ("op", MpStr "WrapWith")
        , ("host", encGeomInput host)
        , ("rect", MpMap [("u_min", MpFloat u0), ("u_max", MpFloat u1), ("v_min", MpFloat v0), ("v_max", MpFloat v1)])
        , ("opts", MpMap [("wrap_lift", MpFloat (wrapLift opts)), ("max_subdiv_step", MpFloat (wrapSubdivMax opts))])
        , ("style", MpMap [("opacity", MpFloat (wrapOpacity style)), ("tint", encMaybe encColor (wrapTint style))
                          , ("back", encBack (wrapBack style))])
        , ("source", encSource source)
        ]
  rpcDraw req (\kvs -> fmap Wrapped3D (lookupKey "handle" kvs >>= expectUInt))

sweep :: Profile2D -> SweepOptions -> Curve3DData -> Draw Geometry3D
sweep prof opts spine =
  let req = MpMap
        [ ("op", MpStr "Sweep")
        , ("spine", MpArr (map encVec3 (curveDataPts spine)))
        , ("tangents", MpArr (map encVec3 (curveDataTangents spine)))
        , ("profile", encProfile prof)
        , ("opts", MpMap
            [ ("sweep_cap", MpBool (sweepCap opts))
            , ("closed_spine", encMaybe MpBool (sweepClosed opts))
            , ("closure_eps", MpFloat (sweepClosureEps opts))
            ])
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0) SolverAuto)
  in rpcDraw req parse

intersectSurfacesWithTimeout :: Int -> (Pt3, Pt3) -> Int -> ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
intersectSurfacesWithTimeout timeoutMs (bmin, bmax) gridRes (ImplicitEq eq1) (ImplicitEq eq2) =
  let req = MpMap
        [ ("op", MpStr "IntersectSurfaces")
        , ("eq1", MpStr eq1)
        , ("eq2", MpStr eq2)
        , ("bbox_min", encVec3 bmin)
        , ("bbox_max", encVec3 bmax)
        , ("grid_res", MpInt gridRes)
        , ("timeout_ms", MpUInt (fromIntegral (max 100 timeoutMs)))
        ]
      parse kvs = fmap (map curve3dFromPts) (decodeBranches kvs)
  in rpcDraw req parse

intersectSurfacesWith :: SsiOptions -> ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
intersectSurfacesWith opts (ImplicitEq eq1) (ImplicitEq eq2) =
  let (bmin, bmax) = ssiBbox opts
      req = MpMap
        [ ("op", MpStr "IntersectSurfaces")
        , ("eq1", MpStr eq1)
        , ("eq2", MpStr eq2)
        , ("bbox_min", encVec3 bmin)
        , ("bbox_max", encVec3 bmax)
        , ("grid_res", MpInt (ssiGridRes opts))
        , ("timeout_ms", encMaybe (MpUInt . fromIntegral . max 100) (ssiTimeoutMs opts))
        , ("max_newton_iters", MpUInt (fromIntegral (max 1 (ssiMaxNewtonIters opts))))
        , ("tol", MpFloat (ssiTol opts))
        , ("max_trace_steps", MpUInt (fromIntegral (max 16 (ssiMaxTraceSteps opts))))
        ]
      parse kvs = fmap (map curve3dFromPts) (decodeBranches kvs)
  in rpcDraw req parse

intersectSurfacesIn :: (Pt3, Pt3) -> Int -> ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
intersectSurfacesIn bbox gridRes =
  intersectSurfacesWith defaultSsi { ssiBbox = bbox, ssiGridRes = gridRes }

boolOp :: BoolOp -> Geometry3D -> Geometry3D -> Draw Geometry3D
boolOp = boolOpWithCrease 32.0

boolOpWithCrease :: Double -> BoolOp -> Geometry3D -> Geometry3D -> Draw Geometry3D
boolOpWithCrease creaseDeg op aRaw bRaw = do
  a <- bakeTranslate aRaw
  b <- bakeTranslate bRaw
  let req = MpMap
        [ ("op", MpStr "BoolOp")
        , ("bool_op", encBoolOp op)
        , ("a", encGeomInput a)
        , ("b", encGeomInput b)
        , ("solver", encSolver (geomSolver a))
        , ("crease_angle_deg", MpFloat creaseDeg)
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0) SolverAuto)
  rpcDraw req parse

boolUnion, boolIntersect, boolDiff :: Geometry3D -> Geometry3D -> Draw Geometry3D
boolUnion     = boolOp BoolUnion
boolIntersect = boolOp BoolIntersect
boolDiff      = boolOp BoolDifference

projectMeshOntoPlane :: Plane3D -> Geometry3D -> Draw Geometry3D
projectMeshOntoPlane (a, b, c, d) targetRaw = do
  target <- bakeTranslate targetRaw
  let req = MpMap
        [ ("op", MpStr "ProjectMesh")
        , ("target", encGeomInput target)
        , ("plane", MpArr [MpFloat a, MpFloat b, MpFloat c, MpFloat d])
        , ("dir", MpNil)
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0) SolverAuto)
  rpcDraw req parse

projectMeshAlong :: Plane3D -> Vec3 -> Geometry3D -> Draw Geometry3D
projectMeshAlong (a, b, c, d) dir targetRaw = do
  target <- bakeTranslate targetRaw
  let req = MpMap
        [ ("op", MpStr "ProjectMesh")
        , ("target", encGeomInput target)
        , ("plane", MpArr [MpFloat a, MpFloat b, MpFloat c, MpFloat d])
        , ("dir", encVec3 dir)
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0) SolverAuto)
  rpcDraw req parse

texLayout :: String -> Draw FormulaLayout2D
texLayout = formulaLayout "LaTeX"

typstLayout :: String -> Draw FormulaLayout2D
typstLayout = formulaLayout "Typst"

formulaLayout :: String -> String -> Draw FormulaLayout2D
formulaLayout backend src =
  let req = MpMap
        [ ("op", MpStr "FormulaLayout")
        , ("backend", MpStr backend)
        , ("source", MpStr src)
        ]
      parse kvs = do
        w  <- lookupKey "width_pt" kvs >>= expectDouble
        h  <- lookupKey "height_pt" kvs >>= expectDouble
        ps <- decodePaths2D kvs
        Right (FormulaLayout2D w h ps)
  in rpcDraw req parse

intersectSurfaces :: ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
intersectSurfaces = intersectSurfacesIn ((-2.5, -2.5, -2.5), (2.5, 2.5, 2.5)) 30

encBoolOp :: BoolOp -> MpVal
encBoolOp op = MpStr $ case op of
  BoolUnion      -> "Union"
  BoolIntersect  -> "Intersect"
  BoolDifference -> "Difference"

encSceneItem :: SceneItem -> MpVal
encSceneItem (SceneMeshItem g mat sil hsil) = MpMap
  [ ("target", encGeomInput g)
  , ("translate", encVec3 (geomTranslate g))
  , ("material", encMaterial mat)
  , ("silhouette_stroke", encMaybe encStroke sil)
  , ("hidden_silhouette_stroke", encMaybe encStroke hsil)
  ]

encScene3D :: Scene3D -> MpVal
encScene3D scene = MpMap
  [ ("meshes", MpArr (map encSceneItem (sceneMeshes scene)))
  , ("curves", MpArr (map encCurve (sceneCurves scene) ++ map (uncurry encMarkedCurve) (sceneMarkedCurves scene)))
  , ("decals", MpArr [MpUInt h | Wrapped3D h <- sceneWrapped scene])
  , ("labels", MpArr (map encLabel3D (sceneLabels scene)))
  , ("markers_3d", MpArr (map encMarker3D (sceneMarkers3d scene)))
  , ("overlays_2d", MpArr (map encOverlay2D (sceneOverlays2d scene)))
  , ("lighting", MpMap
      [ ("dir", encVec3 (lightDir (sceneLighting scene)))
      , ("ambient", MpFloat (lightAmbient (sceneLighting scene)))
      , ("diffuse", MpFloat (lightDiffuse (sceneLighting scene)))
      ])
  , ("camera", MpMap
      [ ("eye", encVec3 (camEye (sceneCamera scene)))
      , ("target", encVec3 (camTarget (sceneCamera scene)))
      , ("fov_y_deg", MpFloat (camFovDeg (sceneCamera scene)))
      , ("ortho_half_height", encMaybe MpFloat (camOrthoHalfHeight (sceneCamera scene)))
      , ("near", encMaybe MpFloat (fmap fst (sceneCameraClip scene)))
      , ("far", encMaybe MpFloat (fmap snd (sceneCameraClip scene)))
      ])
  , ("tuning", encTuning (sceneTuning scene))
  ]

encCurve :: Curve3D -> MpVal
encCurve c = MpMap
  [ ("points", MpArr (map encVec3 (curvePoints c)))
  , ("visible_stroke", encStroke (curveVisible c))
  , ("hidden_stroke", encMaybe encStroke (curveHidden c))
  , ("vertex_colors", encMaybe (MpArr . map encColor) (curveVertexColors c))
  ]

data LineVisibility = HiddenLine | OpaqueOnly deriving (Show, Eq)
data RenderOptions = RenderOptions
  { curveVisibility :: LineVisibility
  , outlineVisibility :: LineVisibility
  } deriving (Show, Eq)

defaultRenderOptions :: RenderOptions
defaultRenderOptions = RenderOptions HiddenLine OpaqueOnly

data UVItem = UVCurve Curve3D | UVDecal Wrapped3D deriving (Show, Eq)
data UVView = UVView RenderOptions Viewport Scene3D deriving (Show, Eq)

encUVItem :: UVItem -> MpVal
encUVItem (UVCurve c) = MpMap [("kind", MpStr "Curve"), ("curve", encCurve c)]
encUVItem (UVDecal (Wrapped3D h)) = MpMap [("kind", MpStr "Decal"), ("decal", MpUInt h)]

encRenderOptions :: RenderOptions -> MpVal
encRenderOptions opts = MpMap
  [ ("curve_visibility", MpStr (show (curveVisibility opts)))
  , ("outline_visibility", MpStr (show (outlineVisibility opts)))
  ]

encViewport :: Viewport -> MpVal
encViewport (Viewport w h) = MpArr [MpFloat w, MpFloat h]

encView :: UVView -> MpVal
encView (UVView opts vp scene) = MpMap
  [ ("options", encRenderOptions opts)
  , ("viewport_pt", encViewport vp)
  , ("scene", encScene3D scene)
  ]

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
runMathDraw :: FilePath -> Draw a -> IO (Either DrawError a)
runMathDraw sockPath action =
  bracket
    (connectDaemon sockPath)
    (\conn -> callRpc conn (MpMap [("op", MpStr "EndSession")])
              `finally` closeDaemon conn)
    (unDraw (requireProtocol >> action))

requireProtocol :: Draw ()
requireProtocol = Draw $ \conn -> do
  let request = MpMap [("op", MpStr "RequireProtocol"), ("version", MpUInt 1)]
  result <- unDraw (rpcDraw request (const (Right ()))) conn
  pure $ case result of
    Left (DrawError "DECODE_ERROR" _) ->
      Left (DrawError "PROTOCOL_MISMATCH" "Rebuild mathdraw-daemon and the Haskell client together")
    _ -> result

-- Connects using MATHDRAW_SOCKET env var or the default /tmp/mathdraw-daemon.sock.
runMathDrawDefault :: Draw a -> IO (Either DrawError a)
runMathDrawDefault action = do
  mSock <- lookupEnv "MATHDRAW_SOCKET"
  let sockPath = maybe "/tmp/mathdraw-daemon.sock" id mSock
  runMathDraw sockPath action

-- =========================================================================
-- Phase 3.5: Quaternions, General ParamSurface, Pure-Rust Assets & Labels
-- =========================================================================

quatIdentity :: Quat
quatIdentity = Quat 1.0 0.0 0.0 0.0

quatNormalize :: Quat -> Quat
quatNormalize (Quat w x y z) =
  let n = sqrt (w * w + x * x + y * y + z * z)
  in if n < 1.0e-12 then quatIdentity else Quat (w / n) (x / n) (y / n) (z / n)

quatMul :: Quat -> Quat -> Quat
quatMul (Quat w1 x1 y1 z1) (Quat w2 x2 y2 z2) = quatNormalize $ Quat
  (w1 * w2 - x1 * x2 - y1 * y2 - z1 * z2)
  (w1 * x2 + x1 * w2 + y1 * z2 - z1 * y2)
  (w1 * y2 - x1 * z2 + y1 * w2 + z1 * x2)
  (w1 * z2 + x1 * y2 - y1 * x2 + z1 * w2)

quatAxisAngle :: Vec3 -> Double -> Quat
quatAxisAngle (ax, ay, az) rad =
  let n = sqrt (ax * ax + ay * ay + az * az)
      half = 0.5 * rad
      s = sin half
  in if n < 1.0e-12
     then quatIdentity
     else quatNormalize (Quat (cos half) ((ax / n) * s) ((ay / n) * s) ((az / n) * s))

quatFromTo :: Vec3 -> Vec3 -> Quat
quatFromTo (x1, y1, z1) (x2, y2, z2) =
  let n1 = sqrt (x1 * x1 + y1 * y1 + z1 * z1)
      n2 = sqrt (x2 * x2 + y2 * y2 + z2 * z2)
      (ax, ay, az) = (x1 / max 1.0e-12 n1, y1 / max 1.0e-12 n1, z1 / max 1.0e-12 n1)
      (bx, by, bz) = (x2 / max 1.0e-12 n2, y2 / max 1.0e-12 n2, z2 / max 1.0e-12 n2)
      d = ax * bx + ay * by + az * bz
      cx = ay * bz - az * by
      cy = az * bx - ax * bz
      cz = ax * by - ay * bx
  in if d < -0.999999
     then let ortho = if abs ax < 0.9 then (1.0, 0.0, 0.0) else (0.0, 1.0, 0.0)
              (ox, oy, oz) = ortho
              px = ay * oz - az * oy
              py = az * ox - ax * oz
              pz = ax * oy - ay * ox
          in quatAxisAngle (px, py, pz) pi
     else quatNormalize (Quat (1.0 + d) cx cy cz)

quatToMat4Cols :: Quat -> [Double]
quatToMat4Cols q =
  let Quat w x y z = quatNormalize q
      xx = x * x; yy = y * y; zz = z * z
      xy = x * y; xz = x * z; yz = y * z
      wx = w * x; wy = w * y; wz = w * z
  in [ 1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz),       2.0 * (xz - wy),       0.0
     , 2.0 * (xy - wz),       1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx),       0.0
     , 2.0 * (xz + wy),       2.0 * (yz - wx),       1.0 - 2.0 * (xx + yy), 0.0
     , 0.0,                   0.0,                   0.0,                   1.0
     ]


translateToMat4Cols :: Vec3 -> [Double]
translateToMat4Cols (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

bakeTranslate :: Geometry3D -> Draw Geometry3D
bakeTranslate g =
  let (tx, ty, tz) = geomTranslate g
  in if tx == 0.0 && ty == 0.0 && tz == 0.0
     then pure g
     else transformMesh (translateToMat4Cols (tx, ty, tz)) g { geomTranslate = (0.0, 0.0, 0.0) }

scaleToMat4Cols :: Vec3 -> [Double]
scaleToMat4Cols (sx, sy, sz) =
  [ sx,  0.0, 0.0, 0.0
  , 0.0, sy,  0.0, 0.0
  , 0.0, 0.0, sz,  0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

encLabel3D :: Label3D -> MpVal
encLabel3D lbl = MpMap
  [ ("anchor", encVec3 (labelAnchor lbl))
  , ("offset_pt", let (ox, oy) = labelOffsetPt lbl in MpArr [MpFloat ox, MpFloat oy])
  , ("asset", MpUInt (assetHandle (labelAsset lbl)))
  , ("width_pt", MpFloat (labelWidthPt lbl))
  , ("height_pt", MpFloat (labelHeightPt lbl))
  , ("color_override", encMaybe encColor (labelColor lbl))
  ]

labelNode :: Label3D -> Scene3D
labelNode lbl = mempty { sceneLabels = [lbl] }

label3dAt :: Pt3 -> Pt2 -> Double -> Maybe Color -> Asset2D -> Scene3D
label3dAt anchor offPt heightPt mCol asset =
  let aspect = assetWidthPt asset / max 1.0e-6 (assetHeightPt asset)
      wPt = heightPt * aspect
  in labelNode (Label3D anchor offPt asset wPt heightPt mCol)

registerParamGrid
  :: (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> [Pt3]
  -> [Vec3]
  -> Draw Geometry3D
registerParamGrid (u0, u1) (v0, v1) (uc, vc) (up, vp) pts nrms =
  let req = MpMap
        [ ("op", MpStr "RegisterParamSurface")
        , ("u_count", MpUInt (fromIntegral uc))
        , ("v_count", MpUInt (fromIntegral vc))
        , ("u_range", MpArr [MpFloat u0, MpFloat u1])
        , ("v_range", MpArr [MpFloat v0, MpFloat v1])
        , ("points", MpArr (map encVec3 pts))
        , ("normals", MpArr (map encVec3 nrms))
        , ("u_periodic", MpBool up)
        , ("v_periodic", MpBool vp)
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0) SolverAuto)
  in rpcDraw req parse

-- Analytic AD parametric surface S(u, v) -> (x, y, z) with exact normals and ParametricHost.
paramSurface
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Geometry3D
paramSurface fn (u0, u1) (v0, v1) (uSegs, vSegs) periodic =
  let uc = max 2 (uSegs + 1)
      vc = max 2 (vSegs + 1)
      samples =
        [ let tv = fromIntegral iv / fromIntegral (vc - 1)
              tu = fromIntegral iu / fromIntegral (uc - 1)
              u = u0 + tu * (u1 - u0)
              v = v0 + tv * (v1 - v0)
          in evalSurfaceWithNormal fn u v
        | iv <- [0 .. vc - 1]
        , iu <- [0 .. uc - 1]
        ]
  in registerParamGrid (u0, u1) (v0, v1) (uc, vc) periodic (map fst samples) (map snd samples)

-- Numerical parametric surface S(u, v) -> Pt3 using central differences for normals.
paramSurfaceNum
  :: (Double -> Double -> Pt3)
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Geometry3D
paramSurfaceNum fn (u0, u1) (v0, v1) (uSegs, vSegs) periodic =
  let uc = max 2 (uSegs + 1)
      vc = max 2 (vSegs + 1)
      eps = 1.0e-5
      evalAt u v =
        let p = fn u v
            (px1, py1, pz1) = fn (u + eps) v
            (px0, py0, pz0) = fn (u - eps) v
            (qx1, qy1, qz1) = fn u (v + eps)
            (qx0, qy0, qz0) = fn u (v - eps)
            (ux, uy, uz) = (px1 - px0, py1 - py0, pz1 - pz0)
            (vx, vy, vz) = (qx1 - qx0, qy1 - qy0, qz1 - qz0)
        in (p, (uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx))
      samples =
        [ let tv = fromIntegral iv / fromIntegral (vc - 1)
              tu = fromIntegral iu / fromIntegral (uc - 1)
          in evalAt (u0 + tu * (u1 - u0)) (v0 + tv * (v1 - v0))
        | iv <- [0 .. vc - 1]
        , iu <- [0 .. uc - 1]
        ]
  in registerParamGrid (u0, u1) (v0, v1) (uc, vc) periodic (map fst samples) (map snd samples)

-- Applies a column-major 4x4 affine transform matrix to a Geometry3D in the Rust backend.
transformMesh :: [Double] -> Geometry3D -> Draw Geometry3D
transformMesh mat16 gRaw = do
  g <- bakeTranslate gRaw
  let req = MpMap
        [ ("op", MpStr "TransformMesh")
        , ("target", encGeomInput g)
        , ("matrix", MpArr (map MpFloat mat16))
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0) (geomSolver g))
  rpcDraw req parse

rotateQuat :: Quat -> Geometry3D -> Draw Geometry3D
rotateQuat q = transformMesh (quatToMat4Cols q)

rotateAxis :: Vec3 -> Double -> Geometry3D -> Draw Geometry3D
rotateAxis axis rad = rotateQuat (quatAxisAngle axis rad)

rotateX :: Double -> Geometry3D -> Draw Geometry3D
rotateX = rotateAxis (1.0, 0.0, 0.0)

rotateY :: Double -> Geometry3D -> Draw Geometry3D
rotateY = rotateAxis (0.0, 1.0, 0.0)

rotateZ :: Double -> Geometry3D -> Draw Geometry3D
rotateZ = rotateAxis (0.0, 0.0, 1.0)

rotateFromTo :: Vec3 -> Vec3 -> Geometry3D -> Draw Geometry3D
rotateFromTo a b = rotateQuat (quatFromTo a b)

scale3d :: Vec3 -> Geometry3D -> Draw Geometry3D
scale3d s = transformMesh (scaleToMat4Cols s)

parseAssetInfo :: [(String, MpVal)] -> Either String Asset2D
parseAssetInfo kvs = do
  h <- lookupKey "handle" kvs >>= expectUInt
  w <- lookupKey "width_pt" kvs >>= expectDouble
  ht <- lookupKey "height_pt" kvs >>= expectDouble
  Right (Asset2D h w ht)

importAssetKind :: FilePath -> MpVal -> Draw Asset2D
importAssetKind path kindVal = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let req = MpMap
        [ ("op", MpStr "ImportAsset")
        , ("path", MpStr absPath)
        , ("kind", kindVal)
        ]
  unDraw (rpcDraw req parseAssetInfo) conn

input :: FilePath -> Draw Asset2D
input path = importAssetKind path (MpMap [("kind", MpStr "Auto")])

inputSvg :: FilePath -> Draw Asset2D
inputSvg path = importAssetKind path (MpMap [("kind", MpStr "Svg")])

inputImage :: FilePath -> Draw Asset2D
inputImage path = importAssetKind path (MpMap [("kind", MpStr "Image")])

inputPdfPage :: FilePath -> Int -> Draw Asset2D
inputPdfPage path pageNum =
  importAssetKind path (MpMap [("kind", MpStr "PdfPage"), ("page", MpUInt (fromIntegral pageNum))])

inputPdfDoc :: FilePath -> Draw PdfDoc
inputPdfDoc path = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let req = MpMap
        [ ("op", MpStr "ImportPdfDoc")
        , ("path", MpStr absPath)
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        n <- lookupKey "page_count" kvs >>= expectUInt
        Right (PdfDoc h (fromIntegral n))
  unDraw (rpcDraw req parse) conn

pdfPage :: Int -> PdfDoc -> Draw Asset2D
pdfPage pageNum doc =
  let req = MpMap
        [ ("op", MpStr "ExtractPdfPage")
        , ("doc", MpUInt (pdfDocHandle doc))
        , ("page", MpUInt (fromIntegral pageNum))
        ]
  in rpcDraw req parseAssetInfo

textLayout :: String -> Double -> Draw Asset2D
textLayout txt sizePt =
  let req = MpMap
        [ ("op", MpStr "TextLayout")
        , ("text", MpStr txt)
        , ("font_size_pt", MpFloat sizePt)
        , ("font_path", MpNil)
        , ("color", encColor (rgb 0.08 0.10 0.14))
        ]
  in rpcDraw req parseAssetInfo

textLayoutWithFont :: FilePath -> String -> Double -> Draw Asset2D
textLayoutWithFont fontPath = textLayoutWithOpts defaultFlattenOpts (Just fontPath)

textLayoutWithOpts :: AssetFlattenOpts -> Maybe FilePath -> String -> Double -> Draw Asset2D
textLayoutWithOpts opts mFontPath txt sizePt = Draw $ \conn -> do
  mpFont <- case mFontPath of
    Nothing -> pure MpNil
    Just fp -> fmap MpStr (makeAbsolute fp)
  let req = MpMap
        [ ("op", MpStr "TextLayout")
        , ("text", MpStr txt)
        , ("font_size_pt", MpFloat sizePt)
        , ("font_path", mpFont)
        , ("color", encColor (rgb 0.08 0.10 0.14))
        , ("flatten_opts", encFlattenOpts opts)
        ]
  unDraw (rpcDraw req parseAssetInfo) conn

texAsset :: String -> Draw Asset2D
texAsset = formulaAsset "LaTeX"

typstAsset :: String -> Draw Asset2D
typstAsset = formulaAsset "Typst"

formulaAsset :: String -> String -> Draw Asset2D
formulaAsset backend src =
  let req = MpMap
        [ ("op", MpStr "FormulaAsset")
        , ("backend", MpStr backend)
        , ("source", MpStr src)
        ]
  in rpcDraw req parseAssetInfo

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

intersectCurveSurface :: Curve3DData -> Geometry3D -> Draw [Pt3]
intersectCurveSurface c gRaw = do
  g <- bakeTranslate gRaw
  let req = MpMap
        [ ("op", MpStr "IntersectCurveSurface")
        , ("curve", MpArr (map encVec3 (curveDataPts c)))
        , ("target", encGeomInput g)
        ]
      parse kvs = lookupKey "points" kvs >>= decodePointList
  rpcDraw req parse

segment3d :: Pt3 -> Pt3 -> Curve3DData
segment3d p0 p1 = curve3dFromPts [p0, p1]

evalCurveAtArc :: Double -> Curve3DData -> Pt3
evalCurveAtArc frac c = case curveDataPts c of
  [] -> (0.0, 0.0, 0.0)
  [p] -> p
  _ ->
    let segLens = zipWith dist3 (curveDataPts c) (tail (curveDataPts c))
        total = sum segLens
        target = max 0.0 (min 1.0 frac) * total
        walk _ [p] = p
        walk remD (p:q:rest) =
          let d = dist3 p q
          in if d < 1.0e-12
             then walk remD (q:rest)
             else if remD <= d
               then lerp3 p q (remD / d)
               else walk (remD - d) (q:rest)
        walk _ [] = (0.0, 0.0, 0.0)
    in walk target (curveDataPts c)
  where
    dist3 (x1, y1, z1) (x2, y2, z2) =
      sqrt ((x2 - x1) * (x2 - x1) + (y2 - y1) * (y2 - y1) + (z2 - z1) * (z2 - z1))
    lerp3 (x1, y1, z1) (x2, y2, z2) t =
      (x1 + t * (x2 - x1), y1 + t * (y2 - y1), z1 + t * (z2 - z1))


-- Phase 3.9: Path2D, svgPath, 2D overlays, markers, solids, colormaps, and geometry queries.

moveTo :: Pt2 -> PathCmd
moveTo = MoveTo

lineTo :: Pt2 -> PathCmd
lineTo = LineTo

cubicTo :: Pt2 -> Pt2 -> Pt2 -> PathCmd
cubicTo = CubicTo

quadTo :: Pt2 -> Pt2 -> PathCmd
quadTo = QuadTo

arcTo :: Double -> Double -> Double -> Bool -> Bool -> Pt2 -> PathCmd
arcTo = ArcTo

closePath :: PathCmd
closePath = ClosePath

path2dItem :: [PathCmd] -> Maybe Color -> Maybe StrokeStyle -> Path2DItem
path2dItem = Path2DItem

encPathCmd :: PathCmd -> MpVal
encPathCmd (MoveTo (x, y)) =
  MpMap [("op", MpStr "MoveTo"), ("x", MpFloat x), ("y", MpFloat y)]
encPathCmd (LineTo (x, y)) =
  MpMap [("op", MpStr "LineTo"), ("x", MpFloat x), ("y", MpFloat y)]
encPathCmd (CubicTo (x1, y1) (x2, y2) (x, y)) =
  MpMap
    [ ("op", MpStr "CubicTo")
    , ("x1", MpFloat x1), ("y1", MpFloat y1)
    , ("x2", MpFloat x2), ("y2", MpFloat y2)
    , ("x", MpFloat x), ("y", MpFloat y)
    ]
encPathCmd (QuadTo (x1, y1) (x, y)) =
  MpMap
    [ ("op", MpStr "QuadTo")
    , ("x1", MpFloat x1), ("y1", MpFloat y1)
    , ("x", MpFloat x), ("y", MpFloat y)
    ]
encPathCmd (ArcTo rx ry rot la sw (x, y)) =
  MpMap
    [ ("op", MpStr "ArcTo")
    , ("rx", MpFloat rx), ("ry", MpFloat ry), ("x_rot_deg", MpFloat rot)
    , ("large_arc", MpBool la), ("sweep", MpBool sw)
    , ("x", MpFloat x), ("y", MpFloat y)
    ]
encPathCmd ClosePath = MpMap [("op", MpStr "Close")]

encPath2DItem :: Path2DItem -> MpVal
encPath2DItem it = MpMap
  [ ("cmds", MpArr (map encPathCmd (pathCmds it)))
  , ("fill", maybe MpNil encColor (pathFill it))
  , ("stroke", maybe MpNil encStroke (pathStroke it))
  ]

encStampedAsset :: StampedAsset2D -> MpVal
encStampedAsset st = MpMap
  [ ("x_pt", MpFloat (stampXPt st))
  , ("y_pt", MpFloat (stampYPt st))
  , ("width_pt", MpFloat (stampWidthPt st))
  , ("height_pt", MpFloat (stampHeightPt st))
  , ("asset", MpUInt (assetHandle (stampAsset st)))
  , ("color_override", maybe MpNil encColor (stampColor st))
  ]

encOverlay2D :: Overlay2DLayer -> MpVal
encOverlay2D ov = MpMap
  [ ("clip_cmds", maybe MpNil (MpArr . map encPathCmd) (overlayClip ov))
  , ("items", MpArr (map encPath2DItem (overlayItems ov)))
  , ("stamps", MpArr (map encStampedAsset (overlayStamps ov)))
  ]

encConeAlign :: ConeAlign -> MpVal
encConeAlign ConeAlignChord       = MpStr "Chord"
encConeAlign ConeAlignBaseTangent = MpStr "BaseTangent"

encMarkerKind :: MarkerKind -> MpVal
encMarkerKind (ScreenMarker a w h col) = MpMap
  [ ("kind", MpStr "ScreenAsset")
  , ("asset", MpUInt (assetHandle a))
  , ("width_pt", MpFloat w)
  , ("height_pt", MpFloat h)
  , ("color", maybe MpNil encColor col)
  ]
encMarkerKind (ConeMarker3D r len col) =
  encMarkerKind (ConeMarker3DAligned r len col ConeAlignChord)
encMarkerKind (ConeMarker3DAligned r len col aln) = MpMap
  [ ("kind", MpStr "Cone3D")
  , ("radius", MpFloat r)
  , ("length", MpFloat len)
  , ("color", encColor col)
  , ("align", encConeAlign aln)
  ]

encCurveMarker :: CurveMarker -> MpVal
encCurveMarker cmk = MpMap
  [ ("position", MpFloat (markerPos cmk))
  , ("kind", encMarkerKind (markerKind cmk))
  ]

encMarkedCurve :: Curve3D -> [CurveMarker] -> MpVal
encMarkedCurve c mks = MpMap
  [ ("points", MpArr (map encVec3 (curvePoints c)))
  , ("visible_stroke", encStroke (curveVisible c))
  , ("hidden_stroke", maybe MpNil encStroke (curveHidden c))
  , ("vertex_colors", encMaybe (MpArr . map encColor) (curveVertexColors c))
  , ("markers", MpArr (map encCurveMarker mks))
  ]

encMarker3D :: Marker3D -> MpVal
encMarker3D m = MpMap
  [ ("position", encVec3 (marker3dPos m))
  , ("asset", MpUInt (assetHandle (marker3dAsset m)))
  , ("width_pt", MpFloat (marker3dWidthPt m))
  , ("height_pt", MpFloat (marker3dHeightPt m))
  , ("color", maybe MpNil encColor (marker3dColor m))
  , ("depth_test", MpBool (marker3dDepthTest m))
  ]

encColormap :: Colormap -> MpVal
encColormap Viridis  = MpStr "Viridis"
encColormap Plasma   = MpStr "Plasma"
encColormap CoolWarm = MpStr "CoolWarm"
encColormap Turbo    = MpStr "Turbo"

encCamSpec :: CameraSpec -> MpVal
encCamSpec cam = MpMap
  [ ("eye", encVec3 (camEye cam))
  , ("target", encVec3 (camTarget cam))
  , ("fov_y_deg", MpFloat (camFovDeg cam))
  , ("ortho_half_height", encMaybe MpFloat (camOrthoHalfHeight cam))
  ]

path2d :: [Path2DItem] -> Draw Asset2D
path2d items =
  let req = MpMap
        [ ("op", MpStr "BuildPath2D")
        , ("items", MpArr (map encPath2DItem items))
        ]
  in rpcDraw req parseAssetInfo

svgPath :: String -> Maybe Color -> Maybe StrokeStyle -> Draw Asset2D
svgPath = svgPathWith defaultFlattenOpts

svgPathWith :: AssetFlattenOpts -> String -> Maybe Color -> Maybe StrokeStyle -> Draw Asset2D
svgPathWith opts dStr mFill mStroke =
  let req = MpMap
        [ ("op", MpStr "ParseSvgPath")
        , ("d", MpStr dStr)
        , ("fill", maybe MpNil encColor mFill)
        , ("stroke", maybe MpNil encStroke mStroke)
        , ("flatten_opts", encFlattenOpts opts)
        ]
  in rpcDraw req parseAssetInfo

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

cone :: Pt3 -> Double -> Double -> Double -> Int -> Int -> Bool -> Draw Geometry3D
cone = coneWithApexEps 0

coneWithApexEps :: Double -> Pt3 -> Double -> Double -> Double -> Int -> Int -> Bool -> Draw Geometry3D
coneWithApexEps apexEps center rb rt h uSegs vSegs capped =
  let req = MpMap
        [ ("op", MpStr "RegisterCone")
        , ("center", encVec3 center)
        , ("r_bottom", MpFloat rb)
        , ("r_top", MpFloat rt)
        , ("height", MpFloat h)
        , ("u_segs", MpUInt (fromIntegral uSegs))
        , ("v_segs", MpUInt (fromIntegral vSegs))
        , ("capped", MpBool capped)
        , ("apex_eps_ratio", MpFloat apexEps)
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0) SolverAuto)
  in rpcDraw req parse

loft :: [[Pt3]] -> Int -> Int -> Bool -> Bool -> Draw Geometry3D
loft sections uSegs vSubdivs closedU smoothV =
  let req = MpMap
        [ ("op", MpStr "RegisterLoft")
        , ("sections", MpArr (map (MpArr . map encVec3) sections))
        , ("u_segs", MpUInt (fromIntegral uSegs))
        , ("v_subdivs", MpUInt (fromIntegral vSubdivs))
        , ("closed_u", MpBool closedU)
        , ("smooth_v", MpBool smoothV)
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0) SolverAuto)
  in rpcDraw req parse

polyhedron :: [Pt3] -> [[Int]] -> Draw Geometry3D
polyhedron verts faces =
  let req = MpMap
        [ ("op", MpStr "RegisterPolyhedron")
        , ("vertices", MpArr (map encVec3 verts))
        , ("faces", MpArr (map (MpArr . map (MpUInt . fromIntegral)) faces))
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0) SolverAuto)
  in rpcDraw req parse

revolve :: [(Double, Double)] -> (Double, Double) -> Int -> Draw Geometry3D
revolve = revolveWith defaultRevolve

revolveWith :: RevolveOptions -> [(Double, Double)] -> (Double, Double) -> Int -> Draw Geometry3D
revolveWith opts profRz (a0, a1) uSegs =
  let req = MpMap
        [ ("op", MpStr "RegisterRevolve")
        , ("profile_rz", MpArr [MpArr [MpFloat r, MpFloat z] | (r, z) <- profRz])
        , ("angle_range", MpArr [MpFloat a0, MpFloat a1])
        , ("u_segs", MpUInt (fromIntegral uSegs))
        , ("opts", MpMap
            [ ("clamp_full_turn", MpBool (revolveClampFull opts))
            , ("closed_v", MpBool (revolveClosedV opts))
            ])
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0) SolverAuto)
  in rpcDraw req parse

extrude :: [Pt2] -> Double -> Int -> Bool -> Draw Geometry3D
extrude profXy h vSegs capped =
  let req = MpMap
        [ ("op", MpStr "RegisterExtrude")
        , ("profile_xy", MpArr [MpArr [MpFloat x, MpFloat y] | (x, y) <- profXy])
        , ("height", MpFloat h)
        , ("v_segs", MpUInt (fromIntegral vSegs))
        , ("capped", MpBool capped)
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0) SolverAuto)
  in rpcDraw req parse

instancedMesh :: Geometry3D -> [([Double], Maybe (Double, Double, Double))] -> Draw Geometry3D
instancedMesh protoRaw insts = do
  proto <- bakeTranslate protoRaw
  let encInst (mat16, mRgb) =
        MpArr
          [ MpArr (map MpFloat mat16)
          , case mRgb of
              Nothing -> MpNil
              Just (r, g, b) -> MpArr [MpFloat r, MpFloat g, MpFloat b]
          ]
      req = MpMap
        [ ("op", MpStr "BuildInstancedMesh")
        , ("target", encGeomInput proto)
        , ("instances", MpArr (map encInst insts))
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0) SolverAuto)
  rpcDraw req parse

-- Builds a column-major 4x4 affine matrix mapping +Z to `dir`, scaled by `s`, translated to `pos`.
mat4FromPosDirScale :: Pt3 -> Vec3 -> Double -> [Double]
mat4FromPosDirScale (px, py, pz) (dx, dy, dz) s =
  let dLen = sqrt (dx * dx + dy * dy + dz * dz)
      (zx, zy, zz) = if dLen > 1.0e-12 then (dx / dLen, dy / dLen, dz / dLen) else (0.0, 0.0, 1.0)
      (refX, refY, refZ) = if abs zz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      ux0 = refY * zz - refZ * zy
      uy0 = refZ * zx - refX * zz
      uz0 = refX * zy - refY * zx
      uLen = sqrt (ux0 * ux0 + uy0 * uy0 + uz0 * uz0)
      (ux, uy, uz) = if uLen > 1.0e-12 then (ux0 / uLen, uy0 / uLen, uz0 / uLen) else (1.0, 0.0, 0.0)
      vx = zy * uz - zz * uy
      vy = zz * ux - zx * uz
      vz = zx * uy - zy * ux
  in [ ux * s, uy * s, uz * s, 0.0
     , vx * s, vy * s, vz * s, 0.0
     , zx * s, zy * s, zz * s, 0.0
     , px,     py,     pz,     1.0
     ]

applyScalarColormap :: Geometry3D -> [Double] -> Colormap -> Draw Geometry3D
applyScalarColormap gRaw scalars pal = applyScalarColormapRange gRaw scalars Nothing pal

applyScalarColormapRange
  :: Geometry3D
  -> [Double]
  -> Maybe (Double, Double)
  -> Colormap
  -> Draw Geometry3D
applyScalarColormapRange gRaw scalars mRange pal = do
  g <- bakeTranslate gRaw
  let encRange (lo, hi) = MpArr [MpFloat lo, MpFloat hi]
      req = MpMap
        [ ("op", MpStr "ApplyScalarColormap")
        , ("target", encGeomInput g)
        , ("scalars", MpArr (map MpFloat scalars))
        , ("palette", encColormap pal)
        , ("range", encMaybe encRange mRange)
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0) SolverAuto)
  rpcDraw req parse

setVertexColors :: Geometry3D -> [(Double, Double, Double)] -> Draw Geometry3D
setVertexColors gRaw cols = do
  g <- bakeTranslate gRaw
  let req = MpMap
        [ ("op", MpStr "SetVertexColors")
        , ("target", encGeomInput g)
        , ("colors", MpArr [MpArr [MpFloat r, MpFloat gC, MpFloat b] | (r, gC, b) <- cols])
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0) SolverAuto)
  rpcDraw req parse

paramSurfaceWithScalar
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double -> Double -> Double)
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Colormap
  -> Draw Geometry3D
paramSurfaceWithScalar surfFn scalarFn = paramSurfaceWithScalarRange surfFn scalarFn Nothing

paramSurfaceWithScalarRange
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double -> Double -> Double)
  -> Maybe (Double, Double)
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Colormap
  -> Draw Geometry3D
paramSurfaceWithScalarRange surfFn scalarFn mRange (u0, u1) (v0, v1) (uSegs, vSegs) periodic pal = do
  mesh <- paramSurface surfFn (u0, u1) (v0, v1) (uSegs, vSegs) periodic
  let us = max 1 uSegs
      vs = max 1 vSegs
      uVals = [u0 + (u1 - u0) * fromIntegral i / fromIntegral us | i <- [0 .. us]]
      vVals = [v0 + (v1 - v0) * fromIntegral j / fromIntegral vs | j <- [0 .. vs]]
      scalars = [scalarFn u v | v <- vVals, u <- uVals]
  applyScalarColormapRange mesh scalars mRange pal

boundingBox :: Geometry3D -> Draw (Pt3, Pt3)
boundingBox gRaw = do
  g <- bakeTranslate gRaw
  let req = MpMap
        [ ("op", MpStr "BoundingBox")
        , ("target", encGeomInput g)
        ]
      decodeV3 (MpArr [a, b, c]) = do
        x <- expectDouble a
        y <- expectDouble b
        z <- expectDouble c
        Right (x, y, z)
      decodeV3 _ = Left "expected 3-element point array"
      parse kvs = do
        mn <- lookupKey "min" kvs >>= decodeV3
        mx <- lookupKey "max" kvs >>= decodeV3
        Right (mn, mx)
  rpcDraw req parse

projectPoint :: CameraSpec -> Viewport -> Pt3 -> Draw (Maybe Pt2)
projectPoint cam (Viewport vw vh) pt =
  let req = MpMap
        [ ("op", MpStr "ProjectPoint")
        , ("camera", encCamSpec cam)
        , ("viewport_pt", MpArr [MpFloat vw, MpFloat vh])
        , ("point", encVec3 pt)
        ]
      parse kvs = case lookupKey "point" kvs of
        Right MpNil -> Right Nothing
        Right (MpArr [a, b]) -> do
          x <- expectDouble a
          y <- expectDouble b
          Right (Just (x, y))
        _ -> Right Nothing
  in rpcDraw req parse

evalCurveTangent :: Double -> Curve3DData -> Vec3
evalCurveTangent frac c = case curveDataPts c of
  [] -> (1.0, 0.0, 0.0)
  [_] -> (1.0, 0.0, 0.0)
  pts ->
    let segLens = zipWith dist3 pts (tail pts)
        total = sum segLens
        target = max 0.0 (min 1.0 frac) * total
        walk [p, q] _ = norm3 (sub3 q p)
        walk (p:q:rest) remD =
          let d = dist3 p q
          in if d < 1.0e-12
             then walk (q:rest) remD
             else if remD <= d
               then norm3 (sub3 q p)
               else walk (q:rest) (remD - d)
        walk _ _ = (1.0, 0.0, 0.0)
    in walk pts target
  where
    sub3 (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)
    dist3 a b = let (x, y, z) = sub3 a b in sqrt (x * x + y * y + z * z)
    norm3 (x, y, z) =
      let l = sqrt (x * x + y * y + z * z)
      in if l > 1.0e-12 then (x / l, y / l, z / l) else (1.0, 0.0, 0.0)

evalCurveFrame :: Double -> Curve3DData -> (Pt3, Vec3, Vec3, Vec3)
evalCurveFrame frac c =
  let p = evalCurveAtArc frac c
      t = evalCurveTangent frac c
      tPrev = evalCurveTangent (max 0.0 (frac - 0.015)) c
      tNext = evalCurveTangent (min 1.0 (frac + 0.015)) c
      dtRaw = sub3 tNext tPrev
      (tx, ty, tz) = t
      dtDot = dot3 dtRaw t
      dt = sub3 dtRaw (tx * dtDot, ty * dtDot, tz * dtDot)
      dtLen = len3 dt
      n = if dtLen > 1.0e-8
          then norm3 dt
          else let ref = if abs tz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
               in norm3 (cross3 ref t)
      b = norm3 (cross3 t n)
  in (p, (tx, ty, tz), n, b)
  where
    dot3 (ax, ay, az) (bx, by, bz) = ax * bx + ay * by + az * bz
    sub3 (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)
    len3 (x, y, z) = sqrt (x * x + y * y + z * z)
    norm3 v = let l = len3 v in if l > 1.0e-12 then (fst3 v / l, snd3 v / l, trd3 v / l) else (0.0, 0.0, 1.0)
    fst3 (x, _, _) = x
    snd3 (_, y, _) = y
    trd3 (_, _, z) = z
    cross3 (ax, ay, az) (bx, by, bz) = (ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx)

data MeshImportOpts = MeshImportOpts
  { importCreaseAngleDeg  :: Double
  , importRecomputeNormals :: Bool
  , importNormalizeUnit   :: Bool
  } deriving (Show, Eq)

defaultMeshImportOpts :: MeshImportOpts
defaultMeshImportOpts = MeshImportOpts
  { importCreaseAngleDeg = 35.0
  , importRecomputeNormals = False
  , importNormalizeUnit = True
  }

-- | Imports an external 3D mesh file (.obj or ASCII/Binary .stl) as an opaque Geometry3D handle.
importMesh3d :: FilePath -> MeshImportOpts -> Draw Geometry3D
importMesh3d fp opts =
  let req = MpMap
        [ ("op", MpStr "ImportMesh3D")
        , ("path", MpStr fp)
        , ("opts", MpMap
            [ ("crease_angle_deg", MpFloat (importCreaseAngleDeg opts))
            , ("recompute_normals", MpBool (importRecomputeNormals opts))
            , ("normalize_unit", MpBool (importNormalizeUnit opts))
            ])
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0) SolverAuto)
  in rpcDraw req parse

importObj :: FilePath -> Draw Geometry3D
importObj fp = importMesh3d fp defaultMeshImportOpts

importStl :: FilePath -> Draw Geometry3D
importStl fp = importMesh3d fp defaultMeshImportOpts

-- | Evaluates a built-in perceptual colormap at t in [0, 1] on the Haskell side.
evalColormapHs :: Colormap -> Double -> Color
evalColormapHs pal tIn =
  let t = max 0.0 (min 1.0 tIn)
      stops = case pal of
        Viridis ->
          [ (0.267, 0.005, 0.329), (0.230, 0.322, 0.546), (0.128, 0.567, 0.551)
          , (0.369, 0.789, 0.383), (0.993, 0.906, 0.144) ]
        Plasma ->
          [ (0.050, 0.030, 0.528), (0.494, 0.012, 0.658), (0.798, 0.280, 0.470)
          , (0.973, 0.586, 0.254), (0.940, 0.975, 0.131) ]
        CoolWarm ->
          [ (0.230, 0.299, 0.754), (0.553, 0.690, 0.996), (0.865, 0.865, 0.865)
          , (0.958, 0.605, 0.482), (0.706, 0.016, 0.150) ]
        Turbo ->
          [ (0.190, 0.072, 0.232), (0.160, 0.733, 0.925), (0.482, 0.955, 0.355)
          , (0.985, 0.720, 0.130), (0.480, 0.016, 0.012) ]
      scaled = t * 4.0
      i0 = min 3 (floor scaled :: Int)
      f  = scaled - fromIntegral i0
      (r0, g0, b0) = stops !! i0
      (r1, g1, b1) = stops !! (i0 + 1)
  in rgb (r0 + (r1 - r0) * f) (g0 + (g1 - g0) * f) (b0 + (b1 - b0) * f)

-- | Renders a 3D curve with explicit per-vertex colors (interpolated across HLR splits).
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
