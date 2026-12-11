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
  , WrappedPoly3D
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
  , wrapOnto
  , sweep
  , intersectSurfaces
  , intersectSurfacesIn
  , render2d
  , renderViewport
  , outputPdf
  , viewport
  , mm
  , cm
  , strutX
  , strutY
  ) where

import Data.Word (Word64)
import System.Directory (makeAbsolute)
import System.Environment (lookupEnv)
import MathDraw.Core.Dual (Dual, evalWithDeriv)
import MathDraw.Core.Wire (decodeBranches, parseResponse)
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

data MaterialSpec = MaterialSpec
  { matBaseColor    :: Color
  , matSpecular     :: Double
  , matMeshEdge     :: Maybe StrokeStyle
  , matTransparency :: TransparencyMode
  , matShading      :: ShadingMode
  } deriving (Show, Eq)

defaultMat :: MaterialSpec
defaultMat = MaterialSpec
  { matBaseColor    = Color 0.70 0.78 0.87 0.56
  , matSpecular     = 0.18
  , matMeshEdge     = Nothing
  , matTransparency = PerFacet
  , matShading      = Faceted
  }

data LightingSpec = LightingSpec
  { lightDir     :: Vec3
  , lightAmbient :: Double
  , lightDiffuse :: Double
  } deriving (Show, Eq)

defaultLight :: LightingSpec
defaultLight = LightingSpec (1.2, 1.0, 2.0) 0.34 0.66

data CameraSpec = CameraSpec
  { camEye    :: Pt3
  , camTarget :: Pt3
  , camFovDeg :: Double
  } deriving (Show, Eq)

defaultCamera :: CameraSpec
defaultCamera = CameraSpec (7.4, 5.4, 3.6) (0.95, 0.0, 0.32) 35.0

data CylinderSpec = CylinderSpec
  { cylCenter :: Pt3
  , cylRadius :: Double
  , cylZMin   :: Double
  , cylZMax   :: Double
  , cylUSegs  :: Int
  , cylVSegs  :: Int
  } deriving (Show, Eq)

defaultCyl :: CylinderSpec
defaultCyl = CylinderSpec (1.0, 0.0, 0.0) 1.0 (-2.0) 2.0 48 12

data SphereSpec = SphereSpec
  { sphCenter :: Pt3
  , sphRadius :: Double
  , sphUSegs  :: Int
  , sphVSegs  :: Int
  } deriving (Show, Eq)

defaultSphere :: SphereSpec
defaultSphere = SphereSpec (0.0, 0.0, 0.0) 2.0 48 28

data CutOptions = CutOptions { cutCap :: Bool } deriving (Show, Eq)
defaultCut :: CutOptions
defaultCut = CutOptions True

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

data SweepOptions = SweepOptions { sweepCap :: Bool } deriving (Show, Eq)
defaultSweep :: SweepOptions
defaultSweep = SweepOptions True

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

newtype WrappedPoly3D = WrappedPoly3D Word64 deriving (Show, Eq)

data CutResult = CutResult
  { cutLower :: Geometry3D
  , cutUpper :: Geometry3D
  } deriving (Show, Eq)

-- Strictly evaluated 3D curve samples with optional analytical tangents from Dual auto-diff.
data Curve3DData = Curve3DData
  { curveDataPts      :: [Pt3]
  , curveDataTangents :: [Vec3]
  } deriving (Show, Eq)

curve3d :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3DData
curve3d f (t0, t1) steps =
  let n = max 2 steps
      samples = [ let t = t0 + (fromIntegral i / fromIntegral n) * (t1 - t0)
                  in evalWithDeriv f t
                | i <- [0 .. n]
                ]
  in Curve3DData (map fst samples) (map snd samples)

curve3dNum :: (Double -> Pt3) -> (Double, Double) -> Int -> Curve3DData
curve3dNum f (t0, t1) steps =
  let n = max 2 steps
      pts = [ let t = t0 + (fromIntegral i / fromIntegral n) * (t1 - t0)
              in f t
            | i <- [0 .. n]
            ]
  in Curve3DData pts []

curve3dFromPts :: [Pt3] -> Curve3DData
curve3dFromPts pts = Curve3DData pts []

data Curve3D = Curve3D
  { curvePoints  :: [Pt3]
  , curveVisible :: StrokeStyle
  , curveHidden  :: Maybe StrokeStyle
  } deriving (Show, Eq)

data SceneItem = SceneMeshItem Geometry3D MaterialSpec (Maybe StrokeStyle) deriving (Show, Eq)

data Scene3D = Scene3D
  { sceneMeshes   :: [SceneItem]
  , sceneCurves   :: [Curve3D]
  , sceneWrapped  :: [WrappedPoly3D]
  , sceneLighting :: LightingSpec
  , sceneCamera   :: CameraSpec
  } deriving (Show, Eq)

instance Semigroup Scene3D where
  a <> b = Scene3D
    { sceneMeshes   = sceneMeshes a ++ sceneMeshes b
    , sceneCurves   = sceneCurves a ++ sceneCurves b
    , sceneWrapped  = sceneWrapped a ++ sceneWrapped b
    , sceneLighting = sceneLighting b
    , sceneCamera   = sceneCamera b
    }

instance Monoid Scene3D where
  mempty = Scene3D [] [] [] defaultLight defaultCamera
  mappend = (<>)

cylinder :: CylinderSpec -> Geometry3D
cylinder spec = Geometry3D (GeomInlineCyl spec) (0.0, 0.0, 0.0) SolverAuto

sphere :: SphereSpec -> Geometry3D
sphere spec = Geometry3D (GeomInlineSphere spec) (0.0, 0.0, 0.0) SolverAuto

meshNode :: Geometry3D -> Scene3D
meshNode g = mempty { sceneMeshes = [SceneMeshItem g defaultMat Nothing] }

wrappedNode :: WrappedPoly3D -> Scene3D
wrappedNode wp = mempty { sceneWrapped = [wp] }

updateMeshItems :: (SceneItem -> SceneItem) -> Scene3D -> Scene3D
updateMeshItems f s = s { sceneMeshes = map f (sceneMeshes s) }

material :: MaterialSpec -> Scene3D -> Scene3D
material mat = updateMeshItems (\(SceneMeshItem g _ sil) -> SceneMeshItem g mat sil)

transparency :: TransparencyMode -> Scene3D -> Scene3D
transparency mode = updateMeshItems $ \(SceneMeshItem g mat sil) ->
  SceneMeshItem g (mat { matTransparency = mode }) sil

shading :: ShadingMode -> Scene3D -> Scene3D
shading mode = updateMeshItems $ \(SceneMeshItem g mat sil) ->
  SceneMeshItem g (mat { matShading = mode }) sil

silhouette :: StrokeStyle -> Scene3D -> Scene3D
silhouette sil = updateMeshItems (\(SceneMeshItem g mat _) -> SceneMeshItem g mat (Just sil))

lighting :: LightingSpec -> Scene3D -> Scene3D
lighting l s = s { sceneLighting = l }

camera :: CameraSpec -> Scene3D -> Scene3D
camera c s = s { sceneCamera = c }

stroke3d :: StrokeStyle -> Maybe StrokeStyle -> Curve3DData -> Scene3D
stroke3d vis hid c = mempty { sceneCurves = [Curve3D (curveDataPts c) vis hid] }

translate3d :: Vec3 -> Geometry3D -> Geometry3D
translate3d (dx, dy, dz) g =
  let (ox, oy, oz) = geomTranslate g
  in g { geomTranslate = (ox + dx, oy + dy, oz + dz) }

withSolver :: GeometrySolver -> Geometry3D -> Geometry3D
withSolver s g = g { geomSolver = s }

planeZ :: Double -> (Double, Double, Double, Double)
planeZ z = (0.0, 0.0, 1.0, -z)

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
  , ("cel_bands", MpNil)
  , ("mesh_edge", encMaybe encStroke (matMeshEdge m))
  , ("transparency", encTransparency (matTransparency m))
  , ("shading", encShading (matShading m))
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
cutByPlane (a, b, c, d) opts target =
  let req = MpMap
        [ ("op", MpStr "CutByPlane")
        , ("target", encGeomInput target)
        , ("plane", MpArr [MpFloat a, MpFloat b, MpFloat c, MpFloat d])
        , ("solver", encSolver (geomSolver target))
        , ("opts", MpMap [("cut_cap", MpBool (cutCap opts))])
        ]
      parse kvs = do
        lo <- lookupKey "lower" kvs >>= expectUInt
        hi <- lookupKey "upper" kvs >>= expectUInt
        Right (CutResult (Geometry3D (GeomHandleRef lo) (0, 0, 0) SolverAuto)
                         (Geometry3D (GeomHandleRef hi) (0, 0, 0) SolverAuto))
  in rpcDraw req parse

wrapOnto
  :: Geometry3D
  -> UVRect
  -> WrapOptions
  -> Color
  -> Maybe Color
  -> [Pt2]
  -> Draw WrappedPoly3D
wrapOnto host (UVRect u0 u1 v0 v1) opts visCol hidCol polyPts =
  let req = MpMap
        [ ("op", MpStr "WrapOnto")
        , ("host", encGeomInput host)
        , ("rect", MpMap [("u_min", MpFloat u0), ("u_max", MpFloat u1), ("v_min", MpFloat v0), ("v_max", MpFloat v1)])
        , ("opts", MpMap [("wrap_lift", MpFloat (wrapLift opts)), ("max_subdiv_step", MpFloat (wrapSubdivMax opts))])
        , ("path", MpArr [MpArr [MpFloat x, MpFloat y] | (x, y) <- polyPts])
        , ("fill_visible", encColor visCol)
        , ("fill_hidden", encMaybe encColor hidCol)
        ]
      parse kvs = fmap WrappedPoly3D (lookupKey "handle" kvs >>= expectUInt)
  in rpcDraw req parse

sweep :: Profile2D -> SweepOptions -> Curve3DData -> Draw Geometry3D
sweep prof opts spine =
  let req = MpMap
        [ ("op", MpStr "Sweep")
        , ("spine", MpArr (map encVec3 (curveDataPts spine)))
        , ("profile", encProfile prof)
        , ("opts", MpMap [("sweep_cap", MpBool (sweepCap opts))])
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0) SolverAuto)
  in rpcDraw req parse

intersectSurfacesIn :: (Pt3, Pt3) -> Int -> ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
intersectSurfacesIn (bmin, bmax) gridRes (ImplicitEq eq1) (ImplicitEq eq2) =
  let req = MpMap
        [ ("op", MpStr "IntersectSurfaces")
        , ("eq1", MpStr eq1)
        , ("eq2", MpStr eq2)
        , ("bbox_min", encVec3 bmin)
        , ("bbox_max", encVec3 bmax)
        , ("grid_res", MpInt gridRes)
        ]
      parse kvs = fmap (map curve3dFromPts) (decodeBranches kvs)
  in rpcDraw req parse

intersectSurfaces :: ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
intersectSurfaces = intersectSurfacesIn ((-2.5, -2.5, -2.5), (2.5, 2.5, 2.5)) 30

encSceneItem :: SceneItem -> MpVal
encSceneItem (SceneMeshItem g mat sil) = MpMap
  [ ("target", encGeomInput g)
  , ("translate", encVec3 (geomTranslate g))
  , ("material", encMaterial mat)
  , ("silhouette_stroke", encMaybe encStroke sil)
  ]

encCurve :: Curve3D -> MpVal
encCurve c = MpMap
  [ ("points", MpArr (map encVec3 (curvePoints c)))
  , ("visible_stroke", encStroke (curveVisible c))
  , ("hidden_stroke", encMaybe encStroke (curveHidden c))
  ]

renderViewport :: Viewport -> Scene3D -> Draw Diagram2D
renderViewport (Viewport vw vh) = render2d (vw, vh)

render2d :: (Double, Double) -> Scene3D -> Draw Diagram2D
render2d (vw, vh) scene =
  let sceneMap = MpMap
        [ ("meshes", MpArr (map encSceneItem (sceneMeshes scene)))
        , ("curves", MpArr (map encCurve (sceneCurves scene)))
        , ("wrapped_polys", MpArr [MpUInt h | WrappedPoly3D h <- sceneWrapped scene])
        , ("lighting", MpMap
            [ ("dir", encVec3 (lightDir (sceneLighting scene)))
            , ("ambient", MpFloat (lightAmbient (sceneLighting scene)))
            , ("diffuse", MpFloat (lightDiffuse (sceneLighting scene)))
            ])
        , ("camera", MpMap
            [ ("eye", encVec3 (camEye (sceneCamera scene)))
            , ("target", encVec3 (camTarget (sceneCamera scene)))
            , ("fov_y_deg", MpFloat (camFovDeg (sceneCamera scene)))
            ])
        ]
      req = MpMap
        [ ("op", MpStr "Render2D")
        , ("viewport_pt", MpArr [MpFloat vw, MpFloat vh])
        , ("scene", sceneMap)
        ]
      parse kvs = do
        dMap <- lookupKey "diagram" kvs >>= expectMap
        pid  <- lookupKey "id" dMap >>= expectUInt
        w    <- lookupKey "width_pt" dMap >>= expectDouble
        h    <- lookupKey "height_pt" dMap >>= expectDouble
        Right (Panel2D pid w h)
  in rpcDraw req parse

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

-- Connects to mathdraw-daemon, executes the Draw session, and guarantees EndSession unpinning.
runMathDraw :: FilePath -> Draw a -> IO (Either DrawError a)
runMathDraw sockPath (Draw action) = do
  conn <- connectDaemon sockPath
  res <- action conn
  _ <- callRpc conn (MpMap [("op", MpStr "EndSession")])
  closeDaemon conn
  pure res

-- Connects using MATHDRAW_SOCKET env var or the default /tmp/mathdraw-daemon.sock.
runMathDrawDefault :: Draw a -> IO (Either DrawError a)
runMathDrawDefault action = do
  mSock <- lookupEnv "MATHDRAW_SOCKET"
  let sockPath = maybe "/tmp/mathdraw-daemon.sock" id mSock
  runMathDraw sockPath action
