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
  , CutOptions (..)
  , CutResult (..)
  , UVRect (..)
  , WrapOptions (..)
  , Geometry3D
  , WrappedPoly3D
  , Curve3D (..)
  , SceneItem (..)
  , Scene3D (..)
  , Diagram2D (..)
  , runMathDraw
  , defaultCyl
  , defaultCut
  , defaultWrap
  , defaultMat
  , defaultLight
  , defaultCamera
  , rgb
  , withAlpha
  , strokeSolid
  , strokeDashed
  , cylinder
  , translate3d
  , withSolver
  , planeZ
  , uvRect
  , cutByPlane
  , wrapOnto
  , render2d
  , outputPdf
  , strutX
  , strutY
  ) where

import Data.Word (Word64)
import System.Directory (makeAbsolute)
import MathDraw.Wire.Client (EngineConn, callRpc, closeDaemon, connectDaemon)
import MathDraw.Wire.MsgPack
  ( MpVal (..)
  , expectDouble
  , expectMap
  , expectStr
  , expectUInt
  , lookupKey
  )

infixl 8 |>
infixl 6 |||
infixl 5 ===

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

data StrokeStyle = StrokeStyle
  { strokeColor :: Color
  , strokeWidth :: Double
  , strokeDash  :: [Double]
  } deriving (Show, Eq)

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

data GeomRef = GeomInlineCyl CylinderSpec | GeomHandleRef Word64 deriving (Show, Eq)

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

data Diagram2D
  = Panel2D Word64 Double Double
  | HCat2D [Diagram2D]
  | VCat2D [Diagram2D]
  | StrutX2D Double
  | StrutY2D Double
  deriving (Show, Eq)

cylinder :: CylinderSpec -> Geometry3D
cylinder spec = Geometry3D (GeomInlineCyl spec) (0.0, 0.0, 0.0) SolverAuto

translate3d :: Vec3 -> Geometry3D -> Geometry3D
translate3d (dx, dy, dz) g =
  let (ox, oy, oz) = geomTranslate g
  in g { geomTranslate = (ox + dx, oy + dy, oz + dz) }

withSolver :: GeometrySolver -> Geometry3D -> Geometry3D
withSolver s g = g { geomSolver = s }

planeZ :: Double -> (Double, Double, Double, Double)
planeZ z = (0.0, 0.0, 1.0, -z)

strutX :: Double -> Diagram2D
strutX = StrutX2D

strutY :: Double -> Diagram2D
strutY = StrutY2D

(|||) :: Diagram2D -> Diagram2D -> Diagram2D
HCat2D xs ||| HCat2D ys = HCat2D (xs ++ ys)
HCat2D xs ||| y         = HCat2D (xs ++ [y])
x         ||| HCat2D ys = HCat2D (x : ys)
x         ||| y         = HCat2D [x, y]

(===) :: Diagram2D -> Diagram2D -> Diagram2D
VCat2D xs === VCat2D ys = VCat2D (xs ++ ys)
VCat2D xs === y         = VCat2D (xs ++ [y])
x         === VCat2D ys = VCat2D (x : ys)
x         === y         = VCat2D [x, y]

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

decodeRpcError :: [(String, MpVal)] -> DrawError
decodeRpcError kvs = case lookupKey "error" kvs >>= expectMap of
  Right errMap ->
    let code = either (const "ENGINE_ERR") id (lookupKey "code" errMap >>= expectStr)
        msg  = either (const "unknown error") id (lookupKey "message" errMap >>= expectStr)
    in DrawError code msg
  Left e -> DrawError "WIRE_ERR" e

rpcDraw :: MpVal -> ([(String, MpVal)] -> Either String a) -> Draw a
rpcDraw req parseOk = Draw $ \conn -> do
  raw <- callRpc conn req
  pure $ case raw of
    Left wireErr -> Left (DrawError "WIRE_ERR" wireErr)
    Right mpVal  -> parseResponse mpVal parseOk

parseResponse :: MpVal -> ([(String, MpVal)] -> Either String a) -> Either DrawError a
parseResponse mpVal parseOk = do
  kvs <- mapWireErr (expectMap mpVal)
  status <- mapWireErr (lookupKey "status" kvs >>= expectStr)
  if status == "Err"
    then Left (decodeRpcError kvs)
    else mapWireErr (parseOk kvs)

mapWireErr :: Either String a -> Either DrawError a
mapWireErr (Left e)  = Left (DrawError "DECODE_ERR" e)
mapWireErr (Right x) = Right x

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
