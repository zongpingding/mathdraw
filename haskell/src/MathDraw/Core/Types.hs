module MathDraw.Core.Types where

import Data.Word (Word64)
import qualified MathDraw.Core.Tolerance as Tol
import MathDraw.Std.Layout (Viewport (..))
import MathDraw.Wire.Client (EngineConn)

infixl 8 |>

-- High-precedence Object-Last pipeline operator (tighter than <> / ||| / ===).
(|>) :: a -> (a -> b) -> b
x |> f = f x

type Pt2 = (Double, Double)
type Pt3 = (Double, Double, Double)
type Vec3 = (Double, Double, Double)
type Plane3D = (Double, Double, Double, Double)

drawError :: DrawError -> Draw a
drawError e = Draw $ \_ -> pure (Left e)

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
data GeometrySolver = SolverAuto | SolverLightCut | SolverManifold deriving (Show, Eq)
data BoolOp = BoolUnion | BoolIntersect | BoolDifference deriving (Show, Eq)

data FormulaLayout2D = FormulaLayout2D
  { formulaWidthPt  :: Double
  , formulaHeightPt :: Double
  , formulaPaths    :: [[Pt2]]
  } deriving (Show, Eq)

data MeshEdge = TriangleEdges StrokeStyle | ParameterGrid StrokeStyle deriving (Show, Eq)

strokeHairline :: Color -> StrokeStyle
strokeHairline col = strokeSolid col 0

data MaterialSpec = MaterialSpec
  { matBaseColor      :: Color
  , matBackColor      :: Maybe Color
  , matSpecular       :: Double
  , matShininess      :: Double
  , matCreaseAngleDeg :: Double
  , matCelBands       :: Maybe Int
  , matMeshEdge       :: Maybe MeshEdge
  , matTransparency   :: TransparencyMode
  , matShading        :: ShadingMode
  } deriving (Show, Eq)

defaultMaterial :: MaterialSpec
defaultMaterial = MaterialSpec
  { matBaseColor      = Color 0.70 0.78 0.87 0.56
  , matBackColor      = Nothing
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

defaultLighting :: LightingSpec
defaultLighting = LightingSpec (1.2, 1.0, 2.0) 0.34 0.66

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

defaultCylinder :: CylinderSpec
defaultCylinder = CylinderSpec (1.0, 0.0, 0.0) 1.0 (-2.0) 2.0 48 12 True

data SphereSpec = SphereSpec
  { sphCenter :: Pt3
  , sphRadius :: Double
  , sphUSegs  :: Int
  , sphVSegs  :: Int
  } deriving (Show, Eq)

defaultSphere :: SphereSpec
defaultSphere = SphereSpec (0.0, 0.0, 0.0) 2.0 48 28

data ConeSpec = ConeSpec
  { coneCenter :: Pt3, coneBottomRadius :: Double, coneTopRadius :: Double
  , coneHeight :: Double, coneUSegs :: Int, coneVSegs :: Int
  , coneCapped :: Bool, coneApexEpsRatio :: Double
  } deriving (Show, Eq)

defaultCone :: ConeSpec
defaultCone = ConeSpec (0,0,0) 1 0 2 48 12 True 0

data LoftSpec = LoftSpec
  { loftUSegs :: Int, loftVSubdivs :: Int, loftClosedU :: Bool, loftSmoothV :: Bool
  } deriving (Show, Eq)

defaultLoft :: LoftSpec
defaultLoft = LoftSpec 48 1 True False

data ExtrudeSpec = ExtrudeSpec
  { extrudeHeight :: Double, extrudeVSegs :: Int, extrudeCapped :: Bool
  } deriving (Show, Eq)

defaultExtrude :: ExtrudeSpec
defaultExtrude = ExtrudeSpec 1 1 True

data ProfileRegion = ProfileRegion
  { profileOuter :: [Pt2], profileHoles :: [[Pt2]]
  } deriving (Show, Eq)

simpleRegion :: [Pt2] -> ProfileRegion
simpleRegion points = ProfileRegion points []

data BoolSpec = BoolSpec
  { boolSolver :: GeometrySolver, boolCreaseAngleDeg :: Double
  } deriving (Show, Eq)

defaultBool :: BoolSpec
defaultBool = BoolSpec SolverAuto 32

data SilhouetteSpec = SilhouetteSpec
  { visibleOutline :: Maybe StrokeStyle, hiddenOutline :: Maybe StrokeStyle
  } deriving (Show, Eq)

defaultSilhouette :: SilhouetteSpec
defaultSilhouette = SilhouetteSpec Nothing Nothing

data TextLayoutSpec = TextLayoutSpec
  { textFlatten :: AssetFlattenSpec, textFontPath :: Maybe FilePath
  } deriving (Show, Eq)

defaultTextLayout :: TextLayoutSpec
defaultTextLayout = TextLayoutSpec defaultAssetFlatten Nothing

data CutSpec = CutSpec
  { cutSolver :: GeometrySolver
  , cutCap        :: Bool
  , cutPlaneEps   :: Double
  , cutCapWeldEps :: Double
  } deriving (Show, Eq)

defaultCut :: CutSpec
defaultCut = CutSpec SolverAuto True Tol.cutPlaneDefault Tol.cutWeldDefault

data UVRect = UVRect Double Double Double Double deriving (Show, Eq)

uvRect :: (Double, Double) -> (Double, Double) -> UVRect
uvRect (u0, u1) (v0, v1) = UVRect u0 u1 v0 v1

data WrapSpec = WrapSpec
  { wrapLift      :: Double
  , wrapSubdivMax :: Double
  } deriving (Show, Eq)

defaultWrap :: WrapSpec
defaultWrap = WrapSpec 0.015 0.04

data Profile2D
  = ClosedProfile [Pt2]
  | OpenProfile [Pt2]
  deriving (Show, Eq)


data SweepSpec = SweepSpec
  { sweepCap        :: Bool
  , sweepClosed     :: Maybe Bool
  , sweepClosureEps :: Double
  } deriving (Show, Eq)

defaultSweep :: SweepSpec
defaultSweep = SweepSpec True Nothing Tol.sweepClosureDefault

data RevolveSpec = RevolveSpec
  { revolveClampFull :: Bool
  , revolveClosedV   :: Bool
  } deriving (Show, Eq)

defaultRevolve :: RevolveSpec
defaultRevolve = RevolveSpec True False

data SsiSpec = SsiSpec
  { ssiBbox           :: (Pt3, Pt3)
  , ssiGridRes        :: Int
  , ssiTimeoutMs      :: Maybe Int
  , ssiMaxNewtonIters :: Int
  , ssiTol            :: Double
  , ssiMaxTraceSteps  :: Int
  } deriving (Show, Eq)

defaultSsi :: SsiSpec
defaultSsi = SsiSpec ((-2.5, -2.5, -2.5), (2.5, 2.5, 2.5)) 30 Nothing 14 Tol.ssiResidualDefault 400

data AssetFlattenSpec = AssetFlattenSpec
  { flattenCurveSteps  :: Int
  , flattenMiterMinCos :: Double
  } deriving (Show, Eq)

defaultAssetFlatten :: AssetFlattenSpec
defaultAssetFlatten = AssetFlattenSpec 10 0.35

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
  , tunHlrPierceEps       = Tol.hlrPierceDefault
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


data Curve3D = Curve3D
  { curvePoints       :: [Pt3]
  , curveVisible      :: StrokeStyle
  , curveHidden       :: Maybe StrokeStyle
  , curveVertexColors :: Maybe [Color]
  , curveEngineering :: Bool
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
  | ArrowMarker Asset2D Double Double Color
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

data ScalarRange = AutoRange | FixedRange Double Double deriving (Show, Eq)

data ScalarSpec = ScalarSpec
  { scalarPalette :: Colormap
  , scalarRange :: ScalarRange
  } deriving (Show, Eq)

defaultScalar :: ScalarSpec
defaultScalar = ScalarSpec Viridis AutoRange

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
    , sceneLighting     = if sceneLighting b /= defaultLighting then sceneLighting b else sceneLighting a
    , sceneCamera       = if sceneCamera b /= defaultCamera then sceneCamera b else sceneCamera a
    , sceneCameraClip   = maybe (sceneCameraClip a) Just (sceneCameraClip b)
    , sceneTuning       = if sceneTuning b /= defaultTuning then sceneTuning b else sceneTuning a
    }

instance Monoid Scene3D where
  mempty = Scene3D [] [] [] [] [] [] [] defaultLighting defaultCamera Nothing defaultTuning
  mappend = (<>)


data WrapSource = WrapPolygon [Pt2] Color | WrapAsset Asset2D deriving (Show, Eq)
data WrapBack = HideBack | ShowBack | FadeBack Double deriving (Show, Eq)
data WrapStyle = WrapStyle
  { wrapOpacity :: Double
  , wrapTint :: Maybe Color
  , wrapBack :: WrapBack
  } deriving (Show, Eq)

defaultWrapStyle :: WrapStyle
defaultWrapStyle = WrapStyle 1 Nothing HideBack


data LineVisibility = HiddenLine | OpaqueOnly deriving (Show, Eq)
data FogSpec = LinearFog Color Double Double | ExponentialFog Color Double Double
  deriving (Show, Eq)

data RenderSpec = RenderSpec
  { curveVisibility :: LineVisibility
  , outlineVisibility :: LineVisibility
  , bgColor :: Maybe Color
  , renderFog :: Maybe FogSpec
  } deriving (Show, Eq)

defaultRender :: RenderSpec
defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

data UVItem = UVCurve Curve3D | UVDecal Wrapped3D deriving (Show, Eq)
data UVView = UVView RenderSpec Viewport Scene3D deriving (Show, Eq)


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


data MeshImportSpec = MeshImportSpec
  { importCreaseAngleDeg  :: Double
  , importRecomputeNormals :: Bool
  , importNormalizeUnit   :: Bool
  } deriving (Show, Eq)

defaultMeshImport :: MeshImportSpec
defaultMeshImport = MeshImportSpec
  { importCreaseAngleDeg = 35.0
  , importRecomputeNormals = False
  , importNormalizeUnit = True
  }

-- | Imports an external 3D mesh file (.obj or ASCII/Binary .stl) as an opaque Geometry3D handle.
