-- MathDraw.Plain: plain.tex-style ergonomic format built directly on MathDraw.Core.
-- Pure Haskell2010, zero LANGUAGE pragmas, zero upward dependencies.
module MathDraw.Plain
  ( -- * Re-exported Core microkernel
    module MathDraw.Core
  , module MathDraw.Core.Tuning
  , module MathDraw.Core.Dual

    -- * Pipe operator
  , (|>)

    -- * Physical units (PostScript pt)
  , pt
  , mm
  , cm
  , inch

    -- * Color helpers
  , rgb
  , rgba
  , gray
  , withAlpha
  , mixColor
  , black
  , white
  , ink

    -- * 3D vector, plane and 4x4 transform algebra
  , vAdd
  , vSub
  , vScale
  , vDot
  , vCross
  , vNormSq
  , vNorm
  , vUnit
  , vLerp
  , planeXY
  , planeXZ
  , planeYZ
  , planeFromPointNormal
  , matIdentity
  , matTranslate
  , matScale
  , matScaleXYZ
  , matRotateX
  , matRotateY
  , matRotateZ
  , matRotateAxis
  , matMul
  , matApplyPt
  , matApplyVec

    -- * Canonical defaults aligned with mathdraw-core
  , defaultCamera
  , defaultLighting
  , defaultRender
  , defaultTuning
  , defaultView
  , defaultMaterial
  , defaultSilhouette
  , defaultCylinder
  , defaultSphere
  , defaultCone
  , defaultLoft
  , defaultExtrude
  , defaultSweep
  , defaultRevolve
  , defaultSplit
  , defaultPlaneCut
  , defaultImplicitCut
  , defaultBool
  , defaultMeshImport
  , defaultFlatten
  , defaultPdfSpec
  , pdf
  , defaultTextSpec
  , assetText
  , defaultWrap
  , defaultWrapStyle
  , defaultSsi

    -- * Strokes, silhouettes and scene node builders
  , strokeSolid
  , strokeDashed
  , strokeDotted
  , silSolid
  , silBoth
  , noSilhouette
  , meshNode
  , meshNodeAt
  , curveNode
  , poly3d
  , seg3d
  , doubleArrowCurve
  , wrappedNode
  , labelNode
  , marker3dNode
  , overlayNode

    -- * Record modifiers for (|>) pipelines
  , withBaseColor
  , withBackColor
  , withShading
  , withTransparency
  , withMeshEdge
  , withSpecular
  , withCamera
  , withLighting
  , withRender
  , withTuning
  , withBgColor
  , withFog
  , withOrtho
  , withClip
  , fitView
  , fitViewFrames
  , fitViewPreparedFrames

    -- * Parametric sampling (Dual analytical and numeric)
  , sampleSurface
  , sampleSurfaceNum
  , sampleCurve
  , sampleCurveNum

    -- * 2D region builders, scalar fields and overlay helpers
  , regionFromRings
  , regionRect
  , regionDisk
  , regionHalfPlane
  , regionFromScalarFn
  , regionToPathCmds
  , pathItem
  , defaultOverlayLayer
  , overlayFromNodes
  , overlayFromPaths
  , overlayFromStamps
  , paintRegion
  , clipByRegion
  , extrudeAsset

    -- * Display-list transform and animation presets
  , rdoWash
  , rdoGrid
  , rdoRim
  , transformCompact
  , transformBalanced
  , transformContours
  , animSpecCompact

    -- * 2D box layout combinators
  , hcatSep
  , vcatSep
  , grid2D
  , padBox

    -- * Default daemon runner
  , runMathDrawDefault
  ) where

import qualified Data.ByteString.Builder as BSB
import qualified Data.ByteString.Lazy as BL
import Data.List (intersperse)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual
import qualified MathDraw.Core.Tolerance as Tol
import MathDraw.Core.Tuning
import System.Environment (lookupEnv)

-- ---------------------------------------------------------------------------
-- Pipe operator
-- ---------------------------------------------------------------------------

infixl 8 |>

(|>) :: a -> (a -> b) -> b
x |> f = f x

-- ---------------------------------------------------------------------------
-- Physical units (PostScript points)
-- ---------------------------------------------------------------------------

pt :: Double -> Double
pt x = x

mm :: Double -> Double
mm x = x * (72.0 / 25.4)

cm :: Double -> Double
cm x = x * (72.0 / 2.54)

inch :: Double -> Double
inch x = x * 72.0

-- ---------------------------------------------------------------------------
-- Colors
-- ---------------------------------------------------------------------------

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

rgba :: Double -> Double -> Double -> Double -> Color
rgba = Color

gray :: Double -> Color
gray v = Color v v v 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

mixColor :: Double -> Color -> Color -> Color
mixColor t (Color r1 g1 b1 a1) (Color r2 g2 b2 a2) =
  let u = 1.0 - t
  in Color (u * r1 + t * r2) (u * g1 + t * g2) (u * b1 + t * b2) (u * a1 + t * a2)

black :: Color
black = Color 0.0 0.0 0.0 1.0

white :: Color
white = Color 1.0 1.0 1.0 1.0

ink :: Color
ink = Color 0.11 0.14 0.19 1.0

-- ---------------------------------------------------------------------------
-- 3D vectors, planes and column-major 4x4 matrices
-- ---------------------------------------------------------------------------

vAdd :: Vec3 -> Vec3 -> Vec3
vAdd (x1, y1, z1) (x2, y2, z2) = (x1 + x2, y1 + y2, z1 + z2)

vSub :: Vec3 -> Vec3 -> Vec3
vSub (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)

vScale :: Double -> Vec3 -> Vec3
vScale s (x, y, z) = (s * x, s * y, s * z)

vDot :: Vec3 -> Vec3 -> Double
vDot (x1, y1, z1) (x2, y2, z2) = x1 * x2 + y1 * y2 + z1 * z2

vCross :: Vec3 -> Vec3 -> Vec3
vCross (x1, y1, z1) (x2, y2, z2) =
  (y1 * z2 - z1 * y2, z1 * x2 - x1 * z2, x1 * y2 - y1 * x2)

vNormSq :: Vec3 -> Double
vNormSq v = vDot v v

vNorm :: Vec3 -> Double
vNorm = sqrt . vNormSq

vUnit :: Vec3 -> Vec3
vUnit v =
  let n = vNorm v
  in if n <= Tol.directionLengthMin then (0.0, 0.0, 0.0) else vScale (1.0 / n) v

vLerp :: Double -> Vec3 -> Vec3 -> Vec3
vLerp t a b = vAdd (vScale (1.0 - t) a) (vScale t b)

planeXY :: Double -> Plane3D
planeXY z0 = (0.0, 0.0, 1.0, -z0)

planeXZ :: Double -> Plane3D
planeXZ y0 = (0.0, 1.0, 0.0, -y0)

planeYZ :: Double -> Plane3D
planeYZ x0 = (1.0, 0.0, 0.0, -x0)

planeFromPointNormal :: Pt3 -> Vec3 -> Plane3D
planeFromPointNormal p n =
  let (nx, ny, nz) = vUnit n
  in (nx, ny, nz, -(vDot (nx, ny, nz) p))

matIdentity :: Mat4
matIdentity =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

matTranslate :: Vec3 -> Mat4
matTranslate (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

matScale :: Double -> Mat4
matScale s = matScaleXYZ (s, s, s)

matScaleXYZ :: Vec3 -> Mat4
matScaleXYZ (sx, sy, sz) =
  [ sx,  0.0, 0.0, 0.0
  , 0.0, sy,  0.0, 0.0
  , 0.0, 0.0, sz,  0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

matRotateX :: Double -> Mat4
matRotateX a =
  let c = cos a
      s = sin a
  in [ 1.0, 0.0, 0.0, 0.0
     , 0.0, c,   s,   0.0
     , 0.0, -s,  c,   0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

matRotateY :: Double -> Mat4
matRotateY a =
  let c = cos a
      s = sin a
  in [ c,   0.0, -s,  0.0
     , 0.0, 1.0, 0.0, 0.0
     , s,   0.0, c,   0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

matRotateZ :: Double -> Mat4
matRotateZ a =
  let c = cos a
      s = sin a
  in [ c,   s,   0.0, 0.0
     , -s,  c,   0.0, 0.0
     , 0.0, 0.0, 1.0, 0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

matRotateAxis :: Vec3 -> Double -> Mat4
matRotateAxis axis a =
  let (ux, uy, uz) = vUnit axis
      c = cos a
      s = sin a
      t = 1.0 - c
  in [ t * ux * ux + c,      t * ux * uy + s * uz, t * ux * uz - s * uy, 0.0
     , t * ux * uy - s * uz, t * uy * uy + c,      t * uy * uz + s * ux, 0.0
     , t * ux * uz + s * uy, t * uy * uz - s * ux, t * uz * uz + c,      0.0
     , 0.0,                  0.0,                  0.0,                  1.0
     ]

matElem :: Mat4 -> Int -> Int -> Double
matElem m r c = m !! (c * 4 + r)

-- Column-major 4x4 matrix product (a * b).
matMul :: Mat4 -> Mat4 -> Mat4
matMul a b =
  [ sum [matElem a r k * matElem b k c | k <- [0 .. 3]]
  | c <- [0 .. 3]
  , r <- [0 .. 3]
  ]

matApplyPt :: Mat4 -> Pt3 -> Pt3
matApplyPt m (x, y, z) =
  let gx r = matElem m r 0 * x + matElem m r 1 * y + matElem m r 2 * z + matElem m r 3
      w = gx 3
  in if abs w <= Tol.directionLengthMin
       then (gx 0, gx 1, gx 2)
       else (gx 0 / w, gx 1 / w, gx 2 / w)

matApplyVec :: Mat4 -> Vec3 -> Vec3
matApplyVec m (x, y, z) =
  let gx r = matElem m r 0 * x + matElem m r 1 * y + matElem m r 2 * z
  in (gx 0, gx 1, gx 2)

-- ---------------------------------------------------------------------------
-- Canonical defaults aligned with mathdraw-core
-- ---------------------------------------------------------------------------

defaultCamera :: CameraSpec
defaultCamera = CameraSpec (7.4, 5.4, 3.6) (0.95, 0.0, 0.32) 35.0 Nothing Nothing Nothing

defaultLighting :: LightingSpec
defaultLighting = LightingSpec (1.2, 1.0, 2.0) 0.34 0.66

defaultRender :: RenderSpec
defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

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

defaultView :: ViewSpec
defaultView = ViewSpec defaultCamera defaultLighting defaultRender Nothing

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

defaultSilhouette :: SilhouetteSpec
defaultSilhouette = SilhouetteSpec Nothing Nothing

defaultCylinder :: CylinderSpec
defaultCylinder = CylinderSpec (0.0, 0.0, 0.0) 1.0 (-2.0) 2.0 48 12 True

defaultSphere :: SphereSpec
defaultSphere = SphereSpec (0.0, 0.0, 0.0) 2.0 48 24

defaultCone :: ConeSpec
defaultCone = ConeSpec (0.0, 0.0, 0.0) 1.0 0.0 2.0 48 12 True 0.0

defaultLoft :: LoftSpec
defaultLoft = LoftSpec 32 1 True True

defaultExtrude :: ExtrudeSpec
defaultExtrude = ExtrudeSpec 1.0 1 True

defaultSweep :: SweepSpec
defaultSweep = SweepSpec True Nothing Tol.sweepClosureDefault

defaultRevolve :: RevolveSpec
defaultRevolve = RevolveSpec True False False

defaultSplit :: SplitSpec
defaultSplit = SplitSpec SolverAuto 32.0

defaultPlaneCut :: PlaneCutSpec
defaultPlaneCut = PlaneCutSpec True Tol.cutPlaneDefault

defaultImplicitCut :: ImplicitCutSpec
defaultImplicitCut = ImplicitCutSpec Nothing 0.0 Nothing

defaultBool :: BoolSpec
defaultBool = BoolSpec SolverAuto 35.0

defaultMeshImport :: MeshImportSpec
defaultMeshImport = MeshImportSpec 35.0 False True

defaultFlatten :: AssetFlattenSpec
defaultFlatten = AssetFlattenSpec 10

defaultPdfSpec :: PdfSpec
defaultPdfSpec = PdfSpec PdfPreferEmbedded Nothing

pdf :: FilePath -> Box2D -> Draw ()
pdf path box = do
  _ <- shipoutPdf path defaultPdfSpec box
  pure ()

defaultTextSpec :: TextSpec
defaultTextSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

assetText :: TextSpec -> Color -> String -> Draw Asset2D
assetText spec col str = withScope (TransferToParent (\a -> [assetResource a])) $
  shapeText spec str >>= assetGlyphRun col

defaultWrap :: WrapSpec
defaultWrap = WrapSpec 0.015 0.04

defaultWrapStyle :: WrapStyle
defaultWrapStyle = WrapStyle 1.0 Nothing HideBack

defaultSsi :: SsiSpec
defaultSsi = SsiSpec ((-2.5, -2.5, -2.5), (2.5, 2.5, 2.5)) 24 Nothing 12 Tol.ssiTolDefault 4000 False

-- ---------------------------------------------------------------------------
-- Strokes, silhouettes and scene node builders
-- ---------------------------------------------------------------------------

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid c w = StrokeStyle c w [] JoinRound CapRound Tol.strokeMiterDefault

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed c w dashOn dashOff = (strokeSolid c w) { strokeDash = [dashOn, dashOff] }

strokeDotted :: Color -> Double -> Double -> StrokeStyle
strokeDotted c w gap = strokeDashed c w w gap

silSolid :: StrokeStyle -> SilhouetteSpec
silSolid s = SilhouetteSpec (Just s) Nothing

silBoth :: StrokeStyle -> StrokeStyle -> SilhouetteSpec
silBoth vis hid = SilhouetteSpec (Just vis) (Just hid)

noSilhouette :: SilhouetteSpec
noSilhouette = SilhouetteSpec Nothing Nothing

meshNode :: Mesh3D -> MaterialSpec -> SilhouetteSpec -> Scene3D
meshNode = meshNodeAt matIdentity

meshNodeAt :: Mat4 -> Mesh3D -> MaterialSpec -> SilhouetteSpec -> Scene3D
meshNodeAt xf m mat sil = mempty { sceneMeshes = [MeshNode m xf mat sil] }

curveNode :: Curve3D -> StrokeStyle -> Maybe StrokeStyle -> Scene3D
curveNode geom vis hid =
  mempty { sceneCurves = [CurveNode geom vis hid False Nothing []] }

poly3d :: StrokeStyle -> Maybe StrokeStyle -> [Pt3] -> Scene3D
poly3d vis hid pts = curveNode (Curve3D pts []) vis hid

seg3d :: StrokeStyle -> Maybe StrokeStyle -> Pt3 -> Pt3 -> Scene3D
seg3d vis hid a b = poly3d vis hid [a, b]

-- | Curve with outward-pointing markers at both endpoints.
-- Uses native dual-end trimming for ConeMarker3D, and a zero-alpha reversed
-- companion curve for 2D ArrowMarker so the stroke is painted only once.
doubleArrowCurve :: StrokeStyle -> Maybe StrokeStyle -> MarkerKind -> [Pt3] -> Scene3D
doubleArrowCurve vis hid mk pts = case mk of
  ConeMarker3D _ _ _ _ ->
    mempty { sceneCurves = [CurveNode (Curve3D pts []) vis hid False Nothing [CurveMarker 0.0 mk, CurveMarker 1.0 mk]] }
  _ ->
    let ghost = strokeSolid (Color 0.0 0.0 0.0 0.0) 0.0
        fwd = CurveNode (Curve3D pts []) vis hid False Nothing [CurveMarker 1.0 mk]
        rev = CurveNode (Curve3D (reverse pts) []) ghost Nothing False Nothing [CurveMarker 1.0 mk]
    in mempty { sceneCurves = [fwd, rev] }

wrappedNode :: Wrapped3D -> Scene3D
wrappedNode w = mempty { sceneWrapped = [w] }

labelNode :: Label3D -> Scene3D
labelNode l = mempty { sceneLabels = [l] }

marker3dNode :: Marker3D -> Scene3D
marker3dNode m = mempty { sceneMarkers3d = [m] }

overlayNode :: Overlay2DLayer -> Scene3D
overlayNode o = mempty { sceneOverlays2d = [o] }

-- ---------------------------------------------------------------------------
-- Record modifiers for (|>) pipelines
-- ---------------------------------------------------------------------------

withBaseColor :: Color -> MaterialSpec -> MaterialSpec
withBaseColor c m = m { matBaseColor = c }

withBackColor :: Maybe Color -> MaterialSpec -> MaterialSpec
withBackColor c m = m { matBackColor = c }

withShading :: ShadingMode -> MaterialSpec -> MaterialSpec
withShading sh m = m { matShading = sh }

withTransparency :: TransparencyMode -> MaterialSpec -> MaterialSpec
withTransparency tr m = m { matTransparency = tr }

withMeshEdge :: Maybe MeshEdge -> MaterialSpec -> MaterialSpec
withMeshEdge me m = m { matMeshEdge = me }

withSpecular :: Double -> MaterialSpec -> MaterialSpec
withSpecular sp m = m { matSpecular = sp }

withCamera :: CameraSpec -> ViewSpec -> ViewSpec
withCamera c v = v { viewCamera = c }

withLighting :: LightingSpec -> ViewSpec -> ViewSpec
withLighting l v = v { viewLighting = l }

withRender :: RenderSpec -> ViewSpec -> ViewSpec
withRender r v = v { viewRender = r }

withTuning :: Maybe TuningSpec -> ViewSpec -> ViewSpec
withTuning t v = v { viewTuning = t }

withBgColor :: Maybe Color -> RenderSpec -> RenderSpec
withBgColor c r = r { bgColor = c }

withFog :: Maybe FogSpec -> RenderSpec -> RenderSpec
withFog f r = r { renderFog = f }

withOrtho :: Double -> CameraSpec -> CameraSpec
withOrtho hh c = c { camOrthoHalfHeight = Just hh }

withClip :: Double -> Double -> CameraSpec -> CameraSpec
withClip near far c = c { camNear = Just near, camFar = Just far }

-- ---------------------------------------------------------------------------
-- Parametric surface and curve sampling
-- ---------------------------------------------------------------------------

linSpace :: Double -> Double -> Int -> [Double]
linSpace a b segs =
  let n = max 1 segs
  in [a + (b - a) * fromIntegral i / fromIntegral n | i <- [0 .. n]]

sampleSurface
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Mesh3D
sampleSurface f (u0, u1) (v0, v1) (uSegs, vSegs) (uPer, vPer) =
  let us = linSpace u0 u1 uSegs
      vs = linSpace v0 v1 vSegs
      evals = [evalSurfaceWithNormal f u v | v <- vs, u <- us]
      pts = map fst evals
      nrms = map snd evals
  in meshParamSurface ParamGridSpec
       { paramUCount    = length us
       , paramVCount    = length vs
       , paramURange    = (u0, u1)
       , paramVRange    = (v0, v1)
       , paramPoints    = pts
       , paramNormals   = nrms
       , paramUPeriodic = uPer
       , paramVPeriodic = vPer
       }

sampleSurfaceNum
  :: (Double -> Double -> Pt3)
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Mesh3D
sampleSurfaceNum f (u0, u1) (v0, v1) (uSegs, vSegs) (uPer, vPer) =
  let us = linSpace u0 u1 uSegs
      vs = linSpace v0 v1 vSegs
      pts = [f u v | v <- vs, u <- us]
  in meshParamSurface ParamGridSpec
       { paramUCount    = length us
       , paramVCount    = length vs
       , paramURange    = (u0, u1)
       , paramVRange    = (v0, v1)
       , paramPoints    = pts
       , paramNormals   = []
       , paramUPeriodic = uPer
       , paramVPeriodic = vPer
       }

sampleCurve
  :: (Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> Int
  -> Curve3D
sampleCurve f (t0, t1) segs =
  let evals = [evalWithDeriv f t | t <- linSpace t0 t1 segs]
  in Curve3D (map fst evals) (map snd evals)

sampleCurveNum
  :: (Double -> Pt3)
  -> (Double, Double)
  -> Int
  -> Curve3D
sampleCurveNum f (t0, t1) segs =
  Curve3D [f t | t <- linSpace t0 t1 segs] []


-- ---------------------------------------------------------------------------
-- 2D region builders, scalar fields and overlay helpers
-- ---------------------------------------------------------------------------

ringToPathCmds :: [Pt2] -> [PathCmd]
ringToPathCmds []     = []
ringToPathCmds (p:ps) = MoveTo p : map LineTo ps ++ [ClosePath]

regionFromRings :: FillRule -> [[Pt2]] -> Draw Region2
regionFromRings rule rings =
  regionFromPath rule defaultFlatten (concatMap ringToPathCmds rings)

regionRect :: Pt2 -> Pt2 -> Draw Region2
regionRect (x0, y0) (x1, y1) =
  let (lx, hx) = (min x0 x1, max x0 x1)
      (ly, hy) = (min y0 y1, max y0 y1)
  in regionFromRings FillNonZero [[(lx, ly), (hx, ly), (hx, hy), (lx, hy)]]

regionDisk :: Pt2 -> Double -> Int -> Draw Region2
regionDisk (cx, cy) r n =
  let k = max 3 n
      ring = [ (cx + r * cos a, cy + r * sin a)
             | i <- [0 .. k - 1]
             , let a = 2.0 * pi * fromIntegral i / fromIntegral k
             ]
  in regionFromRings FillNonZero [ring]

regionHalfPlane :: Pt2 -> Vec2 -> (Pt2, Pt2) -> Draw Region2
regionHalfPlane (px, py) (nx, ny) ((bx0, by0), (bx1, by1)) =
  let len = sqrt (nx * nx + ny * ny)
      (lx, hx) = (min bx0 bx1, max bx0 bx1)
      (ly, hy) = (min by0 by1, max by0 by1)
  in if len < Tol.directionLengthMin || hx <= lx || hy <= ly
       then regionFromPath FillNonZero defaultFlatten []
       else
         let (ux, uy) = (nx / len, ny / len)
             sd (x, y) = (x - px) * ux + (y - py) * uy
             rect = [(lx, ly), (hx, ly), (hx, hy), (lx, hy)]
             edges = zip rect (tail rect ++ [head rect])
             clipEdge (a@(ax, ay), b@(bx, by)) =
               let da = sd a
                   db = sd b
                   inter =
                     let t = da / (da - db)
                     in (ax + t * (bx - ax), ay + t * (by - ay))
               in case (da >= 0.0, db >= 0.0) of
                    (True,  True)  -> [b]
                    (True,  False) -> [inter]
                    (False, True)  -> [inter, b]
                    (False, False) -> []
             clipped = concatMap clipEdge edges
         in if length clipped < 3
              then regionFromPath FillNonZero defaultFlatten []
              else regionFromRings FillNonZero [clipped]

regionFromScalarFn :: Field2Spec -> Double -> (Double -> Double -> Double) -> Draw Region2
regionFromScalarFn spec@(Field2Spec cols rows (x0, y0) (x1, y1)) level fn =
  let dx = if cols > 1 then (x1 - x0) / fromIntegral (cols - 1) else 0.0
      dy = if rows > 1 then (y1 - y0) / fromIntegral (rows - 1) else 0.0
      rowBuilder r =
        let y = if r == rows - 1 then y1 else y0 + fromIntegral r * dy
            colBuilder c =
              let x = if c == cols - 1 then x1 else x0 + fromIntegral c * dx
              in BSB.doubleLE (fn x y)
        in mconcat [colBuilder c | c <- [0 .. cols - 1]]
      bytes = BL.toStrict (BSB.toLazyByteString (mconcat [rowBuilder r | r <- [0 .. rows - 1]]))
  in regionFromField spec level bytes

regionToPathCmds :: [ProfileRegion] -> [PathCmd]
regionToPathCmds comps =
  concatMap (\(ProfileRegion o hs) -> ringToPathCmds o ++ concatMap ringToPathCmds hs) comps

pathItem :: [PathCmd] -> Maybe Color -> Maybe StrokeStyle -> Path2DItem
pathItem cmds mFill mStroke = Path2DItem cmds mFill FillNonZero mStroke

defaultOverlayLayer :: Overlay2DLayer
defaultOverlayLayer = Overlay2DLayer Nothing FillNonZero 1.0 []

overlayFromNodes :: [OverlayNode] -> Overlay2DLayer
overlayFromNodes ns = Overlay2DLayer Nothing FillNonZero 1.0 ns

overlayFromPaths :: [Path2DItem] -> Overlay2DLayer
overlayFromPaths ps = Overlay2DLayer Nothing FillNonZero 1.0 (map OverlayPath ps)

overlayFromStamps :: [StampedAsset2D] -> Overlay2DLayer
overlayFromStamps ss = Overlay2DLayer Nothing FillNonZero 1.0 (map OverlayStamp ss)

paintRegion :: Maybe Color -> Maybe StrokeStyle -> [ProfileRegion] -> Overlay2DLayer
paintRegion mFill mStroke comps =
  case regionToPathCmds comps of
    []   -> defaultOverlayLayer
    cmds -> overlayFromPaths [Path2DItem cmds mFill FillNonZero mStroke]

clipByRegion :: [ProfileRegion] -> Overlay2DLayer -> Overlay2DLayer
clipByRegion comps layer =
  layer { overlayClip = Just (regionToPathCmds comps), overlayClipRule = FillEvenOdd }

rdoWash :: RdoProfile
rdoWash = RdoProfile 0.65 0.5 0.035

rdoGrid :: RdoProfile
rdoGrid = RdoProfile 0.45 0.5 0.025

rdoRim :: RdoProfile
rdoRim = RdoProfile 0.25 0.25 0.01

transformCompact :: BoxTransformSpec
transformCompact = BoxTransformSpec
  { btTriMode = TriIsoBands IsoBandSpec
      { isoBands = 16
      , isoGamma = 0.86
      , isoChannel = ChannelAutoPca 0.96
      , isoMinAreaPt2 = 2.0
      , isoRdo = rdoWash
      }
  , btStrokeRdo = Just rdoRim
  , btPolyRdo = Just rdoGrid
  , btRasterPolicy = RasterKeep
  }

transformBalanced :: BoxTransformSpec
transformBalanced = BoxTransformSpec
  { btTriMode = TriIsoBands IsoBandSpec
      { isoBands = 24
      , isoGamma = 0.90
      , isoChannel = ChannelAutoPca 0.96
      , isoMinAreaPt2 = 1.0
      , isoRdo = RdoProfile 0.40 0.25 0.015
      }
  , btStrokeRdo = Just rdoRim
  , btPolyRdo = Just (RdoProfile 0.30 0.25 0.015)
  , btRasterPolicy = RasterKeep
  }

transformContours :: Int -> StrokeStyle -> BoxTransformSpec
transformContours levels st = BoxTransformSpec
  { btTriMode = TriContourLines ContourSpec
      { clLevels = levels
      , clGamma = 1.0
      , clChannel = ChannelLuminance
      , clStroke = st
      , clBaseFill = Nothing
      , clRdo = Just rdoGrid
      }
  , btStrokeRdo = Just rdoRim
  , btPolyRdo = Just rdoGrid
  , btRasterPolicy = RasterKeep
  }

-- Compact MDVA preset (quantization step = 1 / mdvaCoordScale pt = 1/16 pt,
-- matching the daemon default).
animSpecCompact :: Int -> MdvaSpec
animSpecCompact fps = MdvaSpec
  { mdvaFpsNum = fps
  , mdvaFpsDen = 1
  , mdvaCoordMode = CoordI32PlanarDelta
  , mdvaCoordScale = 16.0
  , mdvaPlaybackMode = PlaybackLoop
  , mdvaExportPolicy = PolicyVectorOnly
  , mdvaBackground = rgb 1.0 1.0 1.0
  , mdvaGopSize = 60
  , mdvaPredictivePaths = True
  }

extrudeAsset :: ExtrudeSpec -> Double -> Asset2D -> Draw Mesh3D
extrudeAsset spec h asset = regionFromAsset h asset >>= meshExtrude spec

-- ---------------------------------------------------------------------------
-- 2D box layout combinators
-- ---------------------------------------------------------------------------

hcatSep :: Double -> [Box2D] -> Box2D
hcatSep gap xs = hcat (intersperse (strutX gap) xs)

vcatSep :: Double -> [Box2D] -> Box2D
vcatSep gap xs = vcat (intersperse (strutY gap) xs)

grid2D :: Double -> Double -> [[Box2D]] -> Box2D
grid2D gapX gapY rows = vcatSep gapY (map (hcatSep gapX) rows)

padBox :: Double -> Double -> Box2D -> Box2D
padBox px py b =
  vcat [strutY py, hcat [strutX px, b, strutX px], strutY py]

-- ---------------------------------------------------------------------------
-- Default daemon runner
-- ---------------------------------------------------------------------------

runMathDrawDefault :: Draw a -> IO (Either DrawError a)
runMathDrawDefault action = do
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  runMathDraw sock action

-- ---------------------------------------------------------------------------
-- Automatic Framing (Policy Layer over Core.measureScene)
-- ---------------------------------------------------------------------------

fitSafeUp :: Vec3 -> Vec3 -> Vec3
fitSafeUp eye tgt =
  let d = vUnit (vSub eye tgt)
  in if abs (vDot d (0.0, 0.0, 1.0)) > Tol.safeUpCosMax then (0.0, 1.0, 0.0) else (0.0, 0.0, 1.0)

fitCamBasis :: CameraSpec -> (Vec3, Vec3, Vec3)
fitCamBasis cam =
  let fwd = vUnit (vSub (camTarget cam) (camEye cam))
      rgt = vUnit (vCross fwd (fitSafeUp (camEye cam) (camTarget cam)))
      up  = vCross rgt fwd
  in (rgt, up, fwd)

unionSceneMeasures :: [SceneMeasure] -> Maybe SceneMeasure
unionSceneMeasures [] = Nothing
unionSceneMeasures ms =
  Just (SceneMeasure
    (minimum (map (fst . smInkMin) ms), minimum (map (snd . smInkMin) ms))
    (maximum (map (fst . smInkMax) ms), maximum (map (snd . smInkMax) ms))
    (minimum (map (fst . smDepthRange) ms), maximum (map (snd . smDepthRange) ms))
    (any smBehindCamera ms))

fitCameraWith :: Double -> Viewport -> CameraSpec -> (CameraSpec -> Draw (Maybe SceneMeasure)) -> Draw CameraSpec
fitCameraWith marginPt (Viewport vw vh) cam0 measureFn =
  let availW = max 4.0 (vw - 2.0 * marginPt)
      availH = max 4.0 (vh - 2.0 * marginPt)
      applyClip c zA zB =
        let padZ = max 0.5 (0.2 * (zB - zA))
        in case camOrthoHalfHeight c of
             Just _  -> c { camNear = Just (zA - padZ), camFar = Just (zB + padZ) }
             Nothing -> c { camNear = Just (max 0.02 (zA - 0.1 * (zB - zA))), camFar = Just (zB + padZ) }
      go iter cam
        | iter >= (8 :: Int) = pure cam
        | otherwise = do
            mRes <- measureFn cam
            case mRes of
              Nothing -> pure cam
              Just sm ->
                let (x0, y0) = smInkMin sm
                    (x1, y1) = smInkMax sm
                    (z0, z1) = smDepthRange sm
                    (rgt, up, fwd) = fitCamBasis cam
                    spanZ = max 0.5 (z1 - z0)
                in if smBehindCamera sm
                     then
                       let pull = max 1.0 (-z0 + 0.8 * spanZ)
                           camNext = cam { camEye = vSub (camEye cam) (vScale pull fwd) }
                       in go (iter + 1) camNext
                     else
                       let inkW = max Tol.fitInkSpanMinPt (x1 - x0)
                           inkH = max Tol.fitInkSpanMinPt (y1 - y0)
                           cxPt = 0.5 * (x0 + x1)
                           cyPt = 0.5 * (y0 + y1)
                           scaleRatio = max (inkW / availW) (inkH / availH)
                           done = abs (scaleRatio - 1.0) < 0.004
                               && abs (cxPt - 0.5 * vw) < 0.5
                               && abs (cyPt - 0.5 * vh) < 0.5
                       in case camOrthoHalfHeight cam of
                            Just hh ->
                              let aspect = vw / max Tol.fitViewportMinPt vh
                                  hw = hh * aspect
                                  dxW = ((cxPt - 0.5 * vw) / (0.5 * vw)) * hw
                                  dyW = ((cyPt - 0.5 * vh) / (0.5 * vh)) * hh
                                  shift = vAdd (vScale dxW rgt) (vScale dyW up)
                                  hhNext = max Tol.fitOrthoHalfHeightMin (hh * scaleRatio)
                                  camNext = applyClip (cam
                                    { camEye = vAdd (camEye cam) shift
                                    , camTarget = vAdd (camTarget cam) shift
                                    , camOrthoHalfHeight = Just hhNext
                                    }) z0 z1
                              in if done
                                   then pure (applyClip cam z0 z1)
                                   else go (iter + 1) camNext
                            Nothing ->
                              let zMid = max 0.1 (0.5 * (z0 + z1))
                                  halfTan = tan (camFovDeg cam * pi / 360.0)
                                  hhMid = zMid * halfTan
                                  hwMid = hhMid * (vw / max Tol.fitViewportMinPt vh)
                                  dxW = ((cxPt - 0.5 * vw) / (0.5 * vw)) * hwMid
                                  dyW = ((cyPt - 0.5 * vh) / (0.5 * vh)) * hhMid
                                  shift = vAdd (vScale dxW rgt) (vScale dyW up)
                                  dCur = vNorm (vSub (camEye cam) (camTarget cam))
                                  dDelta = zMid * (scaleRatio - 1.0)
                                  dNew = max 0.2 (dCur + dDelta)
                                  tgtNext = vAdd (camTarget cam) shift
                                  eyeNext = vSub tgtNext (vScale dNew fwd)
                                  camNext = applyClip (cam { camEye = eyeNext, camTarget = tgtNext })
                                    (z0 + dDelta) (z1 + dDelta)
                              in if done
                                   then pure (applyClip cam z0 z1)
                                   else go (iter + 1) camNext
  in go 0 cam0

-- | Fits a ViewSpec camera to a Scene3D with uniform inner margin (pt),
-- preserving viewing direction and projection mode while setting auto clip planes.
fitView :: Double -> Viewport -> ViewSpec -> Scene3D -> Draw ViewSpec
fitView marginPt vp view scene = do
  cam <- fitCameraWith marginPt vp (viewCamera view) (\c -> measureScene c vp scene)
  pure (view { viewCamera = cam })

-- | Fits a single unified ViewSpec camera across a sequence of Scene3D frames
-- so multi-frame animations maintain constant framing without per-frame zoom jitter.
fitViewFrames :: Double -> Viewport -> ViewSpec -> [Scene3D] -> Draw ViewSpec
fitViewFrames marginPt vp view frames = do
  cam <- fitCameraWith marginPt vp (viewCamera view) $ \c -> do
    ms <- mapM (measureScene c vp) frames
    pure (unionSceneMeasures [ m | Just m <- ms ])
  pure (view { viewCamera = cam })

-- | Fits one camera to independent pose updates of a prepared scene.
fitViewPreparedFrames :: Double -> Viewport -> ViewSpec -> PreparedScene -> [[NodeUpdate]] -> Draw ViewSpec
fitViewPreparedFrames marginPt vp view prepared frames = do
  cam <- fitCameraWith marginPt vp (viewCamera view) $ \c -> do
    ms <- mapM (measurePreparedFrame prepared c vp) frames
    pure (unionSceneMeasures [m | Just m <- ms])
  pure (view { viewCamera = cam })
