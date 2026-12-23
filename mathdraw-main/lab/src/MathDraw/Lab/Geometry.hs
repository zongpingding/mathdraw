-- High-level 3D geometry, transforms, shared splits, decals, and scene assembly.
module MathDraw.Lab.Geometry
  ( Shape3D
  , Axis (..)
  , Transform3D
  , identity3d
  , translate3d
  , scale3d
  , rotate3d
  , rotateAxis3d
  , mirror3d
  , compose3d
  , transformMatrix
  , transformShape
  , curve3d
  , curve3dWithTangents
  , circleProfile
  , sweep
  , sweepWith
  , cylinder
  , cylinderAt
  , sphere
  , sphereAt
  , planeZ
  , planeFromNormalPoint
  , planeCutter
  , planeCutterWith
  , defaultSplitSpec
  , defaultBoolSpec
  , differenceWith
  , unionWith
  , intersectWith
  , withShape
  , withShapeIn
  , withSplit
  , withSplitIn
  , SplitSection
  , cutBy
  , lowerHalf
  , upperHalf
  , negativeHalf
  , positiveHalf
  , wrapFormula
  , wrapFormulaWith
  , Item3D
  , solid
  , solidAt
  , line3d
  , line3dHidden
  , arrow3d
  , decal3d
  , label3d
  , titleOverlay2d
  , scene3d
  , matteMaterial
  , glossyMaterial
  , silhouetteOutline
  , cameraFrom
  , defaultLighting
  , defaultRender
  , defaultView
  , render3d
  , shapeFromDraw
  , itemFromDraw
  , transformFromMat4
  ) where

import GHC.Stack (HasCallStack)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base
import MathDraw.Lab.Internal.Eval3D
import MathDraw.Lab.Internal.Mat4

-- Opaque 3D shape recipe backed by a Core Draw Mesh3D action.
-- Constructor is intentionally hidden so unexecuted Draw values never fake identity.
newtype Shape3D = Shape3D (C.Draw C.Mesh3D)

data Axis = AxisX | AxisY | AxisZ deriving (Show, Eq)

-- Column-major 4x4 transform. Composition follows left-to-right order (A then B).
newtype Transform3D = Transform3D C.Mat4 deriving (Show, Eq)

instance Semigroup Transform3D where
  (<>) = compose3d

instance Monoid Transform3D where
  mempty = identity3d
  mappend = (<>)

identity3d :: Transform3D
identity3d = Transform3D matIdentity

translate3d :: C.Vec3 -> Transform3D
translate3d = Transform3D . matTranslate

scale3d :: C.Vec3 -> Transform3D
scale3d = Transform3D . matScale

rotate3d :: Axis -> Double -> Transform3D
rotate3d AxisX a = Transform3D (matRotateX a)
rotate3d AxisY a = Transform3D (matRotateY a)
rotate3d AxisZ a = Transform3D (matRotateZ a)

rotateAxis3d :: C.Vec3 -> Double -> Transform3D
rotateAxis3d axis a = Transform3D (matRotateAxis axis a)

mirror3d :: C.Vec3 -> Transform3D
mirror3d = Transform3D . matMirrorPlane

-- Apply first transform a, then second transform b (column-vector B * A).
compose3d :: Transform3D -> Transform3D -> Transform3D
compose3d (Transform3D a) (Transform3D b) = Transform3D (matMul b a)

transformMatrix :: Transform3D -> C.Mat4
transformMatrix (Transform3D m) = m

-- Bake a transform into mesh geometry (use before boolean, split, wrap, or queries).
transformShape :: HasCallStack => Transform3D -> Shape3D -> Shape3D
transformShape (Transform3D m) (Shape3D build) = Shape3D $ do
  if not (isFiniteMat4 m)
    then labError "LAB_INVALID_MATRIX" "transform matrix contains non-finite values"
    else do
      mesh <- build
      evalTransform m mesh

-- Sample a 3D parametric curve with consistent centered finite-difference tangents.
curve3d :: (Double -> C.Pt3) -> (Double, Double) -> Int -> C.Curve3D
curve3d f (t0, t1) segs =
  let n = max 2 segs
      dt = (t1 - t0) / fromIntegral n
      ts = [t0 + fromIntegral i * dt | i <- [0 .. n]]
      pts = map f ts
      eps = max 1.0e-6 (abs dt * 1.0e-3)
      tangentAt t =
        let pLo = f (t - eps)
            pHi = f (t + eps)
            d = sub3 pHi pLo
        in scaleVec3 (1.0 / (2.0 * eps)) d
  in C.Curve3D pts (map tangentAt ts)

-- Sample a 3D parametric curve with explicit analytical tangents.
curve3dWithTangents :: (Double -> C.Pt3) -> (Double -> C.Vec3) -> (Double, Double) -> Int -> C.Curve3D
curve3dWithTangents f df (t0, t1) segs =
  let n = max 2 segs
      dt = (t1 - t0) / fromIntegral n
      ts = [t0 + fromIntegral i * dt | i <- [0 .. n]]
  in C.Curve3D (map f ts) (map df ts)

-- Closed circular 2D profile in the cross-section plane.
circleProfile :: Double -> Int -> C.Profile2D
circleProfile r segs =
  let n = max 6 segs
      pts = [let a = 2.0 * pi * fromIntegral i / fromIntegral n
             in (r * cos a, r * sin a)
            | i <- [0 .. n - 1]]
  in C.ClosedProfile pts

sweep :: HasCallStack => C.Profile2D -> C.Curve3D -> Shape3D
sweep = sweepWith (C.SweepSpec True Nothing 1.0e-4)

sweepWith :: HasCallStack => C.SweepSpec -> C.Profile2D -> C.Curve3D -> Shape3D
sweepWith spec prof crv = Shape3D $
  if length (C.curvePoints crv) < 2
    then labError "LAB_INVALID_CURVE3D" "sweep curve requires at least 2 points"
    else evalSweep spec prof crv

-- Capped vertical cylinder centered on the Z axis over [zMin, zMax].
cylinder :: HasCallStack => Double -> (Double, Double) -> Shape3D
cylinder r (zMin, zMax) = cylinderAt (0.0, 0.0, 0.0) r (zMin, zMax) 48 12 True

cylinderAt :: HasCallStack => C.Pt3 -> Double -> (Double, Double) -> Int -> Int -> Bool -> Shape3D
cylinderAt center r (zMin, zMax) uSegs vSegs capped = Shape3D $
  if r <= 0.0 || zMax <= zMin
    then labError "LAB_INVALID_CYLINDER" "cylinder requires radius > 0 and zMin < zMax"
    else evalCylinder (C.CylinderSpec center r zMin zMax uSegs vSegs capped)

sphere :: HasCallStack => Double -> Shape3D
sphere r = sphereAt (0.0, 0.0, 0.0) r 48 24

sphereAt :: HasCallStack => C.Pt3 -> Double -> Int -> Int -> Shape3D
sphereAt center r uSegs vSegs = Shape3D $
  if r <= 0.0
    then labError "LAB_INVALID_SPHERE" "sphere requires radius > 0"
    else evalSphere (C.SphereSpec center r uSegs vSegs)

-- Horizontal plane z = h with normal +Z; negative side is z <= h, positive side is z >= h.
planeZ :: Double -> C.Plane3D
planeZ h = (0.0, 0.0, 1.0, -h)

-- General oriented plane passing through point p with unitized normal n.
planeFromNormalPoint :: C.Vec3 -> C.Pt3 -> C.Plane3D
planeFromNormalPoint n p =
  let u@(nx, ny, nz) = normalize3 n
      d = negate (dot3 u p)
  in (nx, ny, nz, d)

planeCutter :: C.Plane3D -> C.Cutter
planeCutter pl = C.PlaneCutter pl (C.PlaneCutSpec True 1.0e-8)

planeCutterWith :: Bool -> Double -> C.Plane3D -> C.Cutter
planeCutterWith cap eps pl = C.PlaneCutter pl (C.PlaneCutSpec cap eps)

defaultSplitSpec :: C.SplitSpec
defaultSplitSpec = C.SplitSpec C.SolverAuto 32.0

defaultBoolSpec :: C.BoolSpec
defaultBoolSpec = C.BoolSpec C.SolverAuto 32.0

differenceWith :: C.BoolSpec -> Shape3D -> Shape3D -> Shape3D
differenceWith spec (Shape3D cutter) (Shape3D target) = Shape3D $ do
  a <- target
  b <- cutter
  evalBool spec C.BoolDifference a b

unionWith :: C.BoolSpec -> Shape3D -> Shape3D -> Shape3D
unionWith spec (Shape3D other) (Shape3D base) = Shape3D $ do
  a <- base
  b <- other
  evalBool spec C.BoolUnion a b

intersectWith :: C.BoolSpec -> Shape3D -> Shape3D -> Shape3D
intersectWith spec (Shape3D other) (Shape3D base) = Shape3D $ do
  a <- base
  b <- other
  evalBool spec C.BoolIntersect a b

-- Evaluate a Shape3D once and share its realized mesh handle across multiple views.
withShape :: Shape3D -> (Shape3D -> Figure) -> Figure
withShape shape use = panelScope (withShapeIn shape use)

withShapeIn :: Shape3D -> (Shape3D -> C.Draw a) -> C.Draw a
withShapeIn (Shape3D build) use = do
  mesh <- build
  use (Shape3D (pure mesh))

-- Single-evaluation shared split benchmark: evaluates mesh and meshSplit once,
-- then passes both already-realized halves to the figure continuation.
withSplit
  :: C.SplitSpec
  -> C.Cutter
  -> Shape3D
  -> (Shape3D -> Shape3D -> Figure)
  -> Figure
withSplit spec cutter shape use = panelScope (withSplitIn spec cutter shape use)

withSplitIn
  :: C.SplitSpec
  -> C.Cutter
  -> Shape3D
  -> (Shape3D -> Shape3D -> C.Draw a)
  -> C.Draw a
withSplitIn spec cutter (Shape3D build) use = do
  mesh <- build
  halves <- evalSplit spec cutter mesh
  use (Shape3D (pure (C.splitNegative halves)))
      (Shape3D (pure (C.splitPositive halves)))

-- Non-shared split handle (negative control for Experiment A: each projection re-runs meshSplit).
data SplitSection = SplitSection C.SplitSpec C.Cutter Shape3D

cutBy :: C.SplitSpec -> C.Cutter -> Shape3D -> SplitSection
cutBy = SplitSection

negativeHalf :: SplitSection -> Shape3D
negativeHalf (SplitSection spec cutter (Shape3D build)) = Shape3D $ do
  mesh <- build
  C.splitNegative <$> evalSplit spec cutter mesh

positiveHalf :: SplitSection -> Shape3D
positiveHalf (SplitSection spec cutter (Shape3D build)) = Shape3D $ do
  mesh <- build
  C.splitPositive <$> evalSplit spec cutter mesh

lowerHalf :: SplitSection -> Shape3D
lowerHalf = negativeHalf

upperHalf :: SplitSection -> Shape3D
upperHalf = positiveHalf

-- Vectorize a LaTeX formula and wrap it onto a host Shape3D surface.
wrapFormula
  :: HasCallStack
  => String
  -> C.UVRect
  -> C.Color
  -> Shape3D
  -> C.Draw C.Wrapped3D
wrapFormula latex rect col =
  wrapFormulaWith latex rect (C.WrapSpec 0.016 0.045) (C.WrapStyle 1.0 (Just col) (C.FadeBack 0.25))

wrapFormulaWith
  :: HasCallStack
  => String
  -> C.UVRect
  -> C.WrapSpec
  -> C.WrapStyle
  -> Shape3D
  -> C.Draw C.Wrapped3D
wrapFormulaWith latex rect wSpec wStyle (Shape3D buildHost) = do
  host <- buildHost
  asset <- C.assetFormula C.FormulaLaTeX latex
  evalWrapOnto host rect wSpec wStyle (C.WrapAsset asset)

-- Homogeneous scene items that compile into Core's Monoid Scene3D.
newtype Item3D = Item3D (C.Draw C.Scene3D)

solid :: C.MaterialSpec -> C.SilhouetteSpec -> Shape3D -> Item3D
solid mat sil = solidAt identity3d mat sil

solidAt :: Transform3D -> C.MaterialSpec -> C.SilhouetteSpec -> Shape3D -> Item3D
solidAt (Transform3D m) mat sil (Shape3D build) = Item3D $ do
  mesh <- build
  pure (mempty { C.sceneMeshes = [C.MeshNode mesh m mat sil] })

line3d :: C.StrokeStyle -> C.Curve3D -> Item3D
line3d vis crv = Item3D $
  pure (mempty { C.sceneCurves = [C.CurveNode crv vis Nothing False Nothing []] })

line3dHidden :: C.StrokeStyle -> C.StrokeStyle -> C.Curve3D -> Item3D
line3dHidden vis hid crv = Item3D $
  pure (mempty { C.sceneCurves = [C.CurveNode crv vis (Just hid) False Nothing []] })

-- 3D curve with a cone arrowhead at its endpoint (t = 1.0).
arrow3d :: C.Color -> Double -> Double -> Double -> C.Curve3D -> Item3D
arrow3d col widthPt coneRadius coneLength crv = Item3D $
  let marker = C.CurveMarker 1.0 (C.ConeMarker3D coneRadius coneLength col C.ConeAlignChord)
      node = C.CurveNode crv (strokeOf col widthPt) Nothing False Nothing [marker]
  in pure (mempty { C.sceneCurves = [node] })

decal3d :: C.Draw C.Wrapped3D -> Item3D
decal3d buildDecal = Item3D $ do
  d <- buildDecal
  pure (mempty { C.sceneWrapped = [d] })

label3d :: C.Pt3 -> C.Pt2 -> C.Color -> String -> Item3D
label3d anchor off col latex = Item3D $ do
  asset <- C.assetFormula C.FormulaLaTeX latex
  let (w, h) = C.assetSizePt asset
  pure (mempty { C.sceneLabels = [C.Label3D anchor off asset w h (Just col)] })

-- Optional crisp 2D title strip stamped on top of a 3D panel viewport.
titleOverlay2d :: Double -> String -> Item3D
titleOverlay2d vpWidth title = Item3D $ do
  let spec = C.TextSpec (C.FontSpec C.BundledFont 0 []) (C.ShapingSpec [] Nothing Nothing Nothing) 10
  asset <- C.shapeText (spec { C.textSizePt = 9.5 }) title >>= C.assetGlyphRun inkBlack
  let (w, h) = C.assetSizePt asset
      stamp = C.StampedAsset2D (0.5 * (vpWidth - w)) 6.0 w h asset (Just inkBlack)
  pure (mempty { C.sceneOverlays2d = [C.Overlay2DLayer Nothing C.FillNonZero 1.0 [C.OverlayStamp stamp]] })

scene3d :: [Item3D] -> C.Draw C.Scene3D
scene3d items = mconcat <$> traverse (\(Item3D act) -> act) items

matteMaterial :: C.Color -> C.MaterialSpec
matteMaterial col = C.MaterialSpec
  { C.matBaseColor      = col
  , C.matBackColor      = Nothing
  , C.matSpecular       = 0.12
  , C.matShininess      = 16.0
  , C.matCreaseAngleDeg = 35.0
  , C.matCelBands       = Nothing
  , C.matMeshEdge       = Nothing
  , C.matTransparency   = C.PerFacet
  , C.matShading        = C.Gouraud
  }

glossyMaterial :: C.Color -> C.MaterialSpec
glossyMaterial col = (matteMaterial col)
  { C.matSpecular  = 0.35
  , C.matShininess = 40.0
  }

silhouetteOutline :: Double -> C.SilhouetteSpec
silhouetteOutline w = C.SilhouetteSpec (Just (strokeOf inkBlack w)) Nothing

cameraFrom :: C.Pt3 -> C.Pt3 -> Double -> C.CameraSpec
cameraFrom eye target fovDeg = C.CameraSpec eye target fovDeg Nothing Nothing Nothing

defaultLighting :: C.LightingSpec
defaultLighting = C.LightingSpec (0.55, -0.45, 0.70) 0.30 0.72

defaultRender :: C.RenderSpec
defaultRender = C.RenderSpec C.HiddenLine C.OpaqueOnly (Just paperWhite) Nothing

defaultView :: C.Pt3 -> C.Pt3 -> C.ViewSpec
defaultView eye target = C.ViewSpec (cameraFrom eye target 34.0) defaultLighting defaultRender Nothing

render3d :: C.ViewSpec -> C.Viewport -> C.Draw C.Scene3D -> Figure
render3d view vp buildScene = do
  sc <- buildScene
  C.renderScene view vp sc

shapeFromDraw :: C.Draw C.Mesh3D -> Shape3D
shapeFromDraw = Shape3D

itemFromDraw :: C.Draw C.Scene3D -> Item3D
itemFromDraw = Item3D

transformFromMat4 :: C.Mat4 -> Transform3D
transformFromMat4 = Transform3D
