-- Core data types (monomorphic Double, physical pt, radians, zero sugar).
module MathDraw.Core.Types where

import Data.Word (Word8, Word64)
import MathDraw.Core.Layout (Viewport (..))
import MathDraw.Core.Tuning (TuningSpec (..))
import MathDraw.Wire.Client (EngineConn)

type Pt2     = (Double, Double)
type Vec2    = (Double, Double)
type Pt3     = (Double, Double, Double)
type Vec3    = (Double, Double, Double)
type Mat4    = [Double]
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

drawError :: DrawError -> Draw a
drawError e = Draw $ \_ -> pure (Left e)

newtype ResourceRef = ResourceRef Word64 deriving (Show, Eq, Ord)

data ScopeExit a = ReleaseAll | TransferToParent (a -> [ResourceRef])

newtype MeshNodeId = MeshNodeId Word64 deriving (Show, Eq)
data PreparedScene = PreparedScene Word64 [MeshNodeId] deriving (Show, Eq)

data NodeUpdate = NodeUpdate
  { updateNode      :: MeshNodeId
  , updateTransform :: Maybe Mat4
  , updateMaterial  :: Maybe MaterialSpec
  } deriving (Show, Eq)

-- sRGB RGBA in [0, 1].
data Color = Color Double Double Double Double deriving (Show, Eq)

data LineJoin = JoinMiter | JoinRound | JoinBevel deriving (Show, Eq)
data LineCap = CapButt | CapRound | CapSquare deriving (Show, Eq)

data StrokeStyle = StrokeStyle
  { strokeColor :: Color
  , strokeWidth :: Double
  , strokeDash  :: [Double]
  , strokeLineJoin :: LineJoin
  , strokeLineCap :: LineCap
  , strokeMiterLimit :: Double
  } deriving (Show, Eq)

data TransparencyMode = PerFacet | PerSheetGroup | WholeObjectGroup deriving (Show, Eq)
data ShadingMode      = Faceted | Gouraud deriving (Show, Eq)
data GeometrySolver   = SolverAuto | SolverLightCut | SolverManifold deriving (Show, Eq)
data BoolOp           = BoolUnion | BoolIntersect | BoolDifference deriving (Show, Eq)
data MeshEdge         = TriangleEdges StrokeStyle | ParameterGrid StrokeStyle deriving (Show, Eq)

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

data LightingSpec = LightingSpec
  { lightDir     :: Vec3
  , lightAmbient :: Double
  , lightDiffuse :: Double
  } deriving (Show, Eq)

data CameraSpec = CameraSpec
  { camEye             :: Pt3
  , camTarget          :: Pt3
  , camFovDeg          :: Double
  , camOrthoHalfHeight :: Maybe Double
  , camNear            :: Maybe Double
  , camFar             :: Maybe Double
  } deriving (Show, Eq)

data CylinderSpec = CylinderSpec
  { cylCenter :: Pt3
  , cylRadius :: Double
  , cylZMin   :: Double
  , cylZMax   :: Double
  , cylUSegs  :: Int
  , cylVSegs  :: Int
  , cylCapped :: Bool
  } deriving (Show, Eq)

data SphereSpec = SphereSpec
  { sphCenter :: Pt3
  , sphRadius :: Double
  , sphUSegs  :: Int
  , sphVSegs  :: Int
  } deriving (Show, Eq)

data ConeSpec = ConeSpec
  { coneCenter       :: Pt3
  , coneBottomRadius :: Double
  , coneTopRadius    :: Double
  , coneHeight       :: Double
  , coneUSegs        :: Int
  , coneVSegs        :: Int
  , coneCapped       :: Bool
  , coneApexEpsRatio :: Double
  } deriving (Show, Eq)

data ParamGridSpec = ParamGridSpec
  { paramUCount    :: Int
  , paramVCount    :: Int
  , paramURange    :: (Double, Double)
  , paramVRange    :: (Double, Double)
  , paramPoints    :: [Pt3]
  , paramNormals   :: [Vec3]
  , paramUPeriodic :: Bool
  , paramVPeriodic :: Bool
  } deriving (Show, Eq)

data LoftSpec = LoftSpec
  { loftUSegs    :: Int
  , loftVSubdivs :: Int
  , loftClosedU  :: Bool
  , loftSmoothV  :: Bool
  } deriving (Show, Eq)

data ExtrudeSpec = ExtrudeSpec
  { extrudeHeight :: Double
  , extrudeVSegs  :: Int
  , extrudeCapped :: Bool
  } deriving (Show, Eq)

data ProfileRegion = ProfileRegion
  { profileOuter :: [Pt2]
  , profileHoles :: [[Pt2]]
  } deriving (Show, Eq)

data FillRule
  = FillNonZero
  | FillEvenOdd
  deriving (Show, Eq)

data RegionOp
  = RegionUnion
  | RegionIntersect
  | RegionDifference
  | RegionXor
  deriving (Show, Eq)

data PointClass
  = PtOutside
  | PtBoundary
  | PtInside
  deriving (Show, Eq)

data Field2Spec = Field2Spec
  { fieldCols :: Int
  , fieldRows :: Int
  , fieldMin  :: Pt2
  , fieldMax  :: Pt2
  } deriving (Show, Eq)

data Field3Spec = Field3Spec
  { field3Nx  :: Int
  , field3Ny  :: Int
  , field3Nz  :: Int
  , field3Min :: Pt3
  , field3Max :: Pt3
  } deriving (Show, Eq)

data FieldBoundaryMode
  = FieldOpen
  | FieldCapBox
  deriving (Show, Eq)

data SdfSignMode
  = SdfWindingNumber
  | SdfPseudonormal
  deriving (Show, Eq)

data BoolSpec = BoolSpec
  { boolSolver         :: GeometrySolver
  , boolCreaseAngleDeg :: Double
  } deriving (Show, Eq)

data SilhouetteSpec = SilhouetteSpec
  { visibleOutline :: Maybe StrokeStyle
  , hiddenOutline  :: Maybe StrokeStyle
  } deriving (Show, Eq)

data AssetFlattenSpec = AssetFlattenSpec
  { flattenCurveSteps  :: Int
  } deriving (Show, Eq)

data FontSource = BundledFont | FontFile FilePath deriving (Show, Eq)

data FontSpec = FontSpec
  { fontSource :: FontSource
  , fontFaceIndex :: Int
  , fontVariations :: [(String, Double)]
  } deriving (Show, Eq)

data TextDirection = LeftToRight | RightToLeft deriving (Show, Eq)

data ShapingSpec = ShapingSpec
  { shapeFeatures :: [(String, Int)]
  , shapeLanguage :: Maybe String
  , shapeScript :: Maybe String
  , shapeDirection :: Maybe TextDirection
  } deriving (Show, Eq)

data TextSpec = TextSpec
  { textFont :: FontSpec
  , textShaping :: ShapingSpec
  , textSizePt :: Double
  } deriving (Show, Eq)

data TextMetrics = TextMetrics
  { textAdvancePt :: Pt2
  , inkBounds :: Maybe (Double, Double, Double, Double)
  , ascentPt :: Double
  , descentPt :: Double
  , lineGapPt :: Double
  , baselinePt :: Pt2
  } deriving (Show, Eq)

type GlyphId = Int
newtype TextMapping = TextMapping String deriving (Show, Eq)
data GlyphRun = GlyphRun Word64 TextMetrics deriving (Show, Eq)

data GlyphTransform = GlyphTransform Double Double Double Double deriving (Show, Eq)

data PositionedGlyph = PositionedGlyph
  { glyphId :: GlyphId
  , glyphOriginPt :: Pt2
  , glyphAdvancePt :: Pt2
  , glyphTransform :: GlyphTransform
  , glyphOffsetPt :: Pt2
  , glyphCluster :: Maybe (Int, Int)
  , glyphFontId :: Maybe [Word8]
  } deriving (Show, Eq)

data PositionedRunSpec = PositionedRunSpec
  { runFont :: FontSpec
  , runSizePt :: Double
  , runAdvancePt :: Pt2
  , runTextMap :: Maybe TextMapping
  } deriving (Show, Eq)

data PlaneCutSpec = PlaneCutSpec
  { planeCutCap        :: Bool
  , planeCutEps        :: Double
  } deriving (Show, Eq)

data ImplicitCutSpec = ImplicitCutSpec
  { implicitCutEdgeLength :: Maybe Double
  , implicitCutLevel      :: Double
  , implicitCutTolerance  :: Maybe Double
  } deriving (Show, Eq)

data SplitSpec = SplitSpec
  { splitSolver         :: GeometrySolver
  , splitCreaseAngleDeg :: Double
  } deriving (Show, Eq)

data UVRect = UVRect Double Double Double Double deriving (Show, Eq)

data WrapSpec = WrapSpec
  { wrapLift      :: Double
  , wrapSubdivMax :: Double
  } deriving (Show, Eq)

data Profile2D
  = ClosedProfile [Pt2]
  | OpenProfile [Pt2]
  deriving (Show, Eq)

data SweepSpec = SweepSpec
  { sweepCap        :: Bool
  , sweepClosed     :: Maybe Bool
  , sweepClosureEps :: Double
  } deriving (Show, Eq)

data RevolveSpec = RevolveSpec
  { revolveClampFull :: Bool
  , revolveClosedV   :: Bool
  , revolveCapEnds   :: Bool
  } deriving (Show, Eq)

data SsiSpec = SsiSpec
  { ssiBbox            :: (Pt3, Pt3)
  , ssiGridRes         :: Int
  , ssiTimeoutMs       :: Maybe Int
  , ssiMaxNewtonIters  :: Int
  , ssiTol             :: Double
  , ssiMaxTraceSteps   :: Int
  , ssiRequireSymbolic :: Bool
  } deriving (Show, Eq)

data SsiBackend
  = SsiSymbolic String
  | SsiNumericalFallback String
  deriving (Show, Eq)

data SsiCompleteness
  = SsiExact
  | SsiCandidatesOnly
  deriving (Show, Eq)

data SsiResult = SsiResult
  { ssiBranches      :: [Curve3D]
  , ssiSingularities :: [Pt3]
  , ssiBackend       :: SsiBackend
  , ssiCompleteness  :: Maybe SsiCompleteness
  } deriving (Show, Eq)

data MeshImportSpec = MeshImportSpec
  { importCreaseAngleDeg   :: Double
  , importRecomputeNormals :: Bool
  , importNormalizeUnit    :: Bool
  } deriving (Show, Eq)

newtype ImplicitEq = ImplicitEq String deriving (Show, Eq)

data AssetImportKind
  = AssetAuto
  | AssetSvg
  | AssetImage
  deriving (Show, Eq)

data FormulaBackend
  = FormulaLaTeX
  | FormulaTypst
  deriving (Show, Eq)

data PixelFormat = RGB8 | RGBA8 deriving (Show, Eq)

data PixelSpec = PixelSpec
  { pixelWidth       :: Int
  , pixelHeight      :: Int
  , pixelFormat      :: PixelFormat
  , pixelInterpolate :: Bool
  } deriving (Show, Eq)

-- Opaque remote handles managed by mathdraw-daemon.
newtype Mesh3D = Mesh3D { meshHandle :: Word64 } deriving (Show, Eq)

newtype Region2 = Region2 { regionHandle :: Word64 } deriving (Show, Eq, Ord)

newtype Wrapped3D = Wrapped3D { wrappedHandle :: Word64 } deriving (Show, Eq)

data Asset2D = Asset2D
  { assetHandle   :: Word64
  , assetWidthPt  :: Double
  , assetHeightPt :: Double
  } deriving (Show, Eq)

assetSizePt :: Asset2D -> (Double, Double)
assetSizePt a = (assetWidthPt a, assetHeightPt a)

data PdfDoc = PdfDoc
  { pdfDocHandle :: Word64
  , pdfPageCount :: Int
  } deriving (Show, Eq)

pdfDocPageCount :: PdfDoc -> Int
pdfDocPageCount = pdfPageCount

data Cutter
  = PlaneCutter Plane3D PlaneCutSpec
  | MeshCutter Mesh3D
  | ImplicitCutter ImplicitEq ImplicitCutSpec
  deriving (Show, Eq)

data SplitResult = SplitResult
  { splitNegative :: Mesh3D
  , splitPositive :: Mesh3D
  } deriving (Show, Eq)

-- Pure 3D polyline data with optional analytical tangents.
data Curve3D = Curve3D
  { curvePoints   :: [Pt3]
  , curveTangents :: [Vec3]
  } deriving (Show, Eq)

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
  { pathCmds     :: [PathCmd]
  , pathFill     :: Maybe Color
  , pathFillRule :: FillRule
  , pathStroke   :: Maybe StrokeStyle
  } deriving (Show, Eq)

data StampedAsset2D = StampedAsset2D
  { stampXPt      :: Double
  , stampYPt      :: Double
  , stampWidthPt  :: Double
  , stampHeightPt :: Double
  , stampAsset    :: Asset2D
  , stampColor    :: Maybe Color
  } deriving (Show, Eq)

data OverlayNode
  = OverlayPath Path2DItem
  | OverlayStamp StampedAsset2D
  | OverlayGroup Overlay2DLayer
  deriving (Show, Eq)

data Overlay2DLayer = Overlay2DLayer
  { overlayClip     :: Maybe [PathCmd]
  , overlayClipRule :: FillRule
  , overlayOpacity  :: Double
  , overlayNodes    :: [OverlayNode]
  } deriving (Show, Eq)

data ConeAlign
  = ConeAlignChord
  | ConeAlignBaseTangent
  deriving (Show, Eq)

data MarkerKind
  = ScreenMarker Asset2D Double Double (Maybe Color)
  | ArrowMarker Asset2D Double Double Color
  | ConeMarker3D Double Double Color ConeAlign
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

data MeshNode = MeshNode
  { nodeMesh       :: Mesh3D
  , nodeTransform  :: Mat4
  , nodeMaterial   :: MaterialSpec
  , nodeSilhouette :: SilhouetteSpec
  } deriving (Show, Eq)

data CurveNode = CurveNode
  { curveGeometry    :: Curve3D
  , curveVisible     :: StrokeStyle
  , curveHidden      :: Maybe StrokeStyle
  , curveEngineering :: Bool
  , curveColors      :: Maybe [Color]
  , curveMarkers     :: [CurveMarker]
  } deriving (Show, Eq)

data Scene3D = Scene3D
  { sceneMeshes     :: [MeshNode]
  , sceneCurves     :: [CurveNode]
  , sceneWrapped    :: [Wrapped3D]
  , sceneLabels     :: [Label3D]
  , sceneMarkers3d  :: [Marker3D]
  , sceneOverlays2d :: [Overlay2DLayer]
  } deriving (Show, Eq)

instance Semigroup Scene3D where
  a <> b = Scene3D
    { sceneMeshes     = sceneMeshes a ++ sceneMeshes b
    , sceneCurves     = sceneCurves a ++ sceneCurves b
    , sceneWrapped    = sceneWrapped a ++ sceneWrapped b
    , sceneLabels     = sceneLabels a ++ sceneLabels b
    , sceneMarkers3d  = sceneMarkers3d a ++ sceneMarkers3d b
    , sceneOverlays2d = sceneOverlays2d a ++ sceneOverlays2d b
    }

instance Monoid Scene3D where
  mempty = Scene3D [] [] [] [] [] []
  mappend = (<>)

data WrapSource = WrapPolygon [Pt2] Color | WrapAsset Asset2D | WrapRegion Region2 Color deriving (Show, Eq)
data WrapBack   = HideBack | ShowBack | FadeBack Double deriving (Show, Eq)

data WrapStyle = WrapStyle
  { wrapOpacity :: Double
  , wrapTint    :: Maybe Color
  , wrapBack    :: WrapBack
  } deriving (Show, Eq)

data LineVisibility = HiddenLine | OpaqueOnly deriving (Show, Eq)

data FogSpec
  = LinearFog Color Double Double
  | ExponentialFog Color Double Double
  deriving (Show, Eq)

data RenderSpec = RenderSpec
  { curveVisibility   :: LineVisibility
  , outlineVisibility :: LineVisibility
  , bgColor           :: Maybe Color
  , renderFog         :: Maybe FogSpec
  } deriving (Show, Eq)

data ViewSpec = ViewSpec
  { viewCamera   :: CameraSpec
  , viewLighting :: LightingSpec
  , viewRender   :: RenderSpec
  , viewTuning   :: Maybe TuningSpec
  } deriving (Show, Eq)

data UVItem = UVCurve CurveNode | UVDecal Wrapped3D deriving (Show, Eq)

data UVView = UVView
  { uvViewSpec :: ViewSpec
  , uvViewport :: Viewport
  , uvScene    :: Scene3D
  } deriving (Show, Eq)

data PdfTextMode = PdfOutlines | PdfPreferEmbedded | PdfRequireEmbedded deriving (Show, Eq)

data PdfSpec = PdfSpec
  { pdfTextMode :: PdfTextMode
  , pdfTexLabels :: Maybe [TexLabel]
  } deriving (Show, Eq)

data PdfFont = PdfFont
  { pdfFontInstance :: String
  , pdfSubsetName :: String
  , pdfSubsetGlyphs :: Int
  , pdfSubsetBytes :: Int
  , pdfFontFormat :: String
  , pdfFontPermission :: String
  } deriving (Show, Eq)

data PdfOccurrence = PdfOccurrence
  { pdfPanelIndex :: Int
  , pdfLayerIndex :: Int
  , pdfStampIndex :: Int
  , pdfInstance :: String
  , pdfGlyphCount :: Int
  , pdfHasMapping :: Bool
  , pdfIsEmbedded :: Bool
  , pdfFallback :: Maybe String
  } deriving (Show, Eq)

data PdfReport = PdfReport
  { pdfFonts :: [PdfFont]
  , pdfOccurrences :: [PdfOccurrence]
  , pdfEmbeddedGlyphs :: Int
  , pdfOutlinedGlyphs :: Int
  , pdfMappedGlyphs :: Int
  , pdfUnmappedGlyphs :: Int
  , pdfTexWritten :: Bool
  } deriving (Show, Eq)

data TexLabel = TexLabel Int Pt2 String deriving (Show, Eq)

data SceneMeasure = SceneMeasure
  { smInkMin       :: Pt2
  , smInkMax       :: Pt2
  , smDepthRange   :: (Double, Double)
  , smBehindCamera :: Bool
  } deriving (Eq, Show)

data CoordMode
  = CoordF32Planar
  | CoordI32PlanarDelta
  deriving (Show, Eq)

data PlaybackMode
  = PlaybackOnce
  | PlaybackLoop
  | PlaybackPingPong
  deriving (Show, Eq)

data ExportPolicy
  = PolicyVectorOnly
  | PolicyPreserveAssets
  deriving (Show, Eq)

data MdvaSpec = MdvaSpec
  { mdvaFpsNum          :: Int
  , mdvaFpsDen          :: Int
  , mdvaCoordMode       :: CoordMode
  , mdvaCoordScale      :: Double
  , mdvaPlaybackMode    :: PlaybackMode
  , mdvaExportPolicy    :: ExportPolicy
  , mdvaBackground      :: Color
  , mdvaGopSize         :: Int
  , mdvaPredictivePaths :: Bool
  } deriving (Show, Eq)

data RdoProfile = RdoProfile
  { rdoMaxErrPt :: Double
  , rdoQpPt     :: Double
  , rdoLambda   :: Double
  } deriving (Show, Eq)

data ScalarChannel
  = ChannelAutoPca Double
  | ChannelLuminance
  | ChannelHue
  deriving (Show, Eq)

data IsoBandSpec = IsoBandSpec
  { isoBands      :: Int
  , isoGamma      :: Double
  , isoChannel    :: ScalarChannel
  , isoMinAreaPt2 :: Double
  , isoRdo        :: RdoProfile
  } deriving (Show, Eq)

data ContourSpec = ContourSpec
  { clLevels   :: Int
  , clGamma    :: Double
  , clChannel  :: ScalarChannel
  , clStroke   :: StrokeStyle
  , clBaseFill :: Maybe Color
  , clRdo      :: Maybe RdoProfile
  } deriving (Show, Eq)

data TriVectorizeMode
  = TriKeepRaw
  | TriIsoBands IsoBandSpec
  | TriContourLines ContourSpec
  deriving (Show, Eq)

data RasterPolicy
  = RasterKeep
  | RasterDropAll
  | RasterDropWrappedOnly
  deriving (Show, Eq)

data BoxTransformSpec = BoxTransformSpec
  { btTriMode      :: TriVectorizeMode
  , btStrokeRdo    :: Maybe RdoProfile
  , btPolyRdo      :: Maybe RdoProfile
  , btRasterPolicy :: RasterPolicy
  } deriving (Show, Eq)

data AnimReport = AnimReport
  { animWidthPt                   :: Double
  , animHeightPt                  :: Double
  , animFrameCount                :: Int
  , animFpsNum                    :: Int
  , animFpsDen                    :: Int
  , animCoordMode                 :: CoordMode
  , animCoordScale                :: Double
  , animPlaybackMode              :: PlaybackMode
  , animExportPolicy              :: ExportPolicy
  , animTotalCompressedFrameBytes :: Word64
  , animTotalRawFrameBytes        :: Word64
  , animTotalFileBytes            :: Word64
  , animHeaviestFrameIdx          :: Int
  , animHeaviestFrameCompBytes    :: Int
  , animUniqueStyles              :: Int
  , animUniqueRasters             :: Int
  , animRasterSources             :: [String]
  , animWarnings                  :: [String]
  } deriving (Show, Eq)
