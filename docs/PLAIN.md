# MathDraw Plain Format Reference (`MathDraw.Plain`)

> 中文版：[`PLAIN.zh-CN.md`](PLAIN.zh-CN.md)

`MathDraw.Plain` is a single-file Haskell2010 format layer (zero `LANGUAGE` pragmas) built directly on `MathDraw.Core`, providing canonical defaults aligned with `mathdraw-core`, a pure record pipeline operator, 3D vector/plane/matrix algebra, analytic sampling helpers, and 2D box layout combinators.

## 1. Architecture & Module Surface

`MathDraw.Plain` follows the `plain.tex` model: it is an ergonomic everyday format built directly over the `MathDraw.Core` microkernel, independent of any future `MathDraw.Std` format (neither depends on the other).

> **Which manual should I read?** Use `MathDraw.Plain` (`PLAIN.md`) for everyday figures. Consult [`PRIMITIVES.md`](PRIMITIVES.md) only when you need raw microkernel primitives or full record field tables, and see [`COOKBOOK.md`](COOKBOOK.md) for schematic/textbook diagramming recipes (orthographic layout cameras, centered labels, oblique planes, and winding checks).

- **Single-import entry**: `import MathDraw.Plain` re-exports `MathDraw.Core`, `MathDraw.Core.Tuning`, and `MathDraw.Core.Dual` in full alongside all 100 `Plain` helpers.
- **Native Core carriers**: Every `Plain` helper constructs or transforms standard `MathDraw.Core` values (`Mesh3D`, `Curve3D`, `Scene3D`, `ViewSpec`, `Box2D`, `Draw a`). Core primitives and record constructors can be mixed freely without conversion.
- **Zero naming collisions**: Core retains uppercase data constructors and primitive names; `Plain` uses lowercase prefixes (`default*`, `v*`, `plane*`, `mat*`, `stroke*`, `sil*`, `with*`, `*Node`, `sample*`).

### Design Conventions

- **Scene vs. View separation**: `Scene3D` holds only 3D geometry, decals, labels, markers, and 2D overlays (`Monoid` = list concatenation); `ViewSpec` holds camera, lighting, render visibility/fog, and optional `TuningSpec`. `(|>)` applies pure record transforms without introducing implicit mutable state into `Scene3D`.
- **Origin-centered primitive defaults**: `defaultCylinder`, `defaultSphere`, and `defaultCone` are all centered at `(0.0, 0.0, 0.0)`.
- **Opaque-only silhouette default**: `defaultRender` uses `HiddenLine` for curves and `OpaqueOnly` for mesh silhouettes, matching the standard publication HLR setup.
- **Parameter order**: Pure modifiers (`with*`, `withAlpha`, `mixColor`, `vScale`, `vLerp`, `hcatSep`, `vcatSep`, `padBox`) take configuration parameters first and the target value last so they compose cleanly with `(|>)` and partial application.

### Quickstart: From Zero to Your First Figure

A complete scene drawing a line segment, a tilted polygon, and an origin sphere takes just a few lines:

```haskell
module Main (main) where

import MathDraw.Plain

main :: IO ()
main = runMathDrawDefault work >>= either (error . show) pure
  where
    work = do
      tri <- meshPolyhedron [(0, 0, 0), (1.4, 0, 0), (0.5, 1.2, 0.8)] [[0, 1, 2]]
      let scene = seg3d (strokeSolid ink 1.0) Nothing (-1, 0, 0) (1.6, 0, 0)
               <> meshNode tri defaultMaterial (silSolid (strokeSolid ink 0.8))
      panel <- renderScene defaultView (Viewport (mm 80) (mm 60)) scene
      shipoutPdf "first.pdf" Nothing panel
```

### Complete Example: Plane Cut & Pipeline

```haskell
module Main (main) where

import MathDraw.Plain

build :: FilePath -> Draw ()
build outPdf = do
  cyl <- meshCylinder defaultCylinder { cylCenter = (1.0, 0.0, 0.0) }
  cut <- meshSplit defaultSplit { splitSolver = SolverLightCut } (PlaneCutter (planeXY 0.65) defaultPlaneCut) cyl

  let mat = defaultMaterial
        |> withBaseColor (rgba 0.70 0.78 0.87 0.56)
        |> withTransparency PerSheetGroup
      sil = silSolid (strokeSolid (rgba 0.14 0.18 0.24 0.90) 0.75)
      scene = meshNode (cutLower cut) mat sil
           <> meshNodeAt (matTranslate (0.0, 0.0, 0.65)) (cutUpper cut) mat sil
      view = defaultView
        |> withCamera defaultCamera
        |> withTuning (Just defaultTuning { tunPanelBorderWidthPt = 0.0 })

  panel <- renderScene view (Viewport (mm 80) (mm 90)) scene
  shipoutPdf outPdf Nothing panel

main :: IO ()
main = runMathDrawDefault (build "review/demo.pdf") >>= either (error . show) pure
```

## 2. Exported Symbols

### 2.1 Re-exports & Pipeline Operator (3 Modules + 1)

```haskell
module MathDraw.Core
module MathDraw.Core.Tuning
module MathDraw.Core.Dual

infixl 8 |>
(|>) :: a -> (a -> b) -> b
```

- `(|>)` is left-associative reverse function application (`x |> f = f x`) with precedence 8, binding tighter than `(<>)` (`infixr 6`) and looser than function application, so record pipelines can be written inline inside `Scene3D` expressions without extra parentheses.

### 2.2 Physical Units & Colors (12)

```haskell
pt   :: Double -> Double
mm   :: Double -> Double
cm   :: Double -> Double
inch :: Double -> Double

rgb       :: Double -> Double -> Double -> Color
rgba      :: Double -> Double -> Double -> Double -> Color
gray      :: Double -> Color
withAlpha :: Double -> Color -> Color
mixColor  :: Double -> Color -> Color -> Color
black     :: Color
white     :: Color
ink       :: Color
```

- Unit helpers convert physical measurements to PostScript points (`1 inch = 72 pt`, `1 mm = 72 / 25.4 pt`, `1 cm = 72 / 2.54 pt`).
- `rgb` and `gray` produce opaque sRGB colors (`alpha = 1.0`); `rgba` is a synonym for `Color`.
- `mixColor t c1 c2` linearly interpolates all four RGBA channels (`(1 - t) * c1 + t * c2`).
- `ink` is a dark publication ink tone (`Color 0.11 0.14 0.19 1.0`).

MathDraw dimensions called `pt` use the PostScript point (bp). Use `bp` in TeX for physical 1:1 alignment. One inch is 72 bp or 72.27 TeX pt.

### 2.3 3D Vectors, Planes & 4x4 Transforms (24)

```haskell
-- 3D vector algebra (9)
vAdd    :: Vec3 -> Vec3 -> Vec3
vSub    :: Vec3 -> Vec3 -> Vec3
vScale  :: Double -> Vec3 -> Vec3
vDot    :: Vec3 -> Vec3 -> Double
vCross  :: Vec3 -> Vec3 -> Vec3
vNormSq :: Vec3 -> Double
vNorm   :: Vec3 -> Double
vUnit   :: Vec3 -> Vec3
vLerp   :: Double -> Vec3 -> Vec3 -> Vec3

-- Planes ax + by + cz + d = 0 (4; use planeFromPointNormal for arbitrary oblique planes)
planeXY              :: Double -> Plane3D
planeXZ              :: Double -> Plane3D
planeYZ              :: Double -> Plane3D
planeFromPointNormal :: Pt3 -> Vec3 -> Plane3D

-- Column-major 4x4 affine matrices (11)
matIdentity   :: Mat4
matTranslate  :: Vec3 -> Mat4
matScale      :: Double -> Mat4
matScaleXYZ   :: Vec3 -> Mat4
matRotateX    :: Double -> Mat4
matRotateY    :: Double -> Mat4
matRotateZ    :: Double -> Mat4
matRotateAxis :: Vec3 -> Double -> Mat4
matMul        :: Mat4 -> Mat4 -> Mat4
matApplyPt    :: Mat4 -> Pt3 -> Pt3
matApplyVec   :: Mat4 -> Vec3 -> Vec3
```

- `vUnit` returns `(0.0, 0.0, 0.0)` when the input norm is `<= 1.0e-12` to avoid `NaN`.
- `planeXY z0`, `planeXZ y0`, and `planeYZ x0` represent `z = z0`, `y = y0`, and `x = x0` with positive axis unit normals; `planeFromPointNormal p n` normalizes `n` via `vUnit`.
- All `mat*` constructors return 16-element column-major affine matrices accepted directly by `meshTransform`, `meshInstanced`, `meshNodeAt`, `renderScene`, `shipoutGlb`, and `unwrapUV`. Rotation angles are in radians; `matRotateAxis` uses Rodrigues' formula and falls back to `matIdentity` for zero-length axes.
- `matMul a b` computes standard matrix composition `a * b` (applying `b` first, then `a`). `matApplyPt` applies the full affine transform (including translation), while `matApplyVec` applies only the upper-left 3x3 linear part.

### 2.4 Canonical Defaults (22)

```haskell
defaultCamera     :: CameraSpec
defaultLighting   :: LightingSpec
defaultRender     :: RenderSpec
defaultTuning     :: TuningSpec
defaultView       :: ViewSpec
defaultMaterial   :: MaterialSpec
defaultSilhouette :: SilhouetteSpec
defaultCylinder   :: CylinderSpec
defaultSphere     :: SphereSpec
defaultCone       :: ConeSpec
defaultLoft       :: LoftSpec
defaultExtrude    :: ExtrudeSpec
defaultSweep      :: SweepSpec
defaultRevolve    :: RevolveSpec
defaultSplit      :: SplitSpec
defaultPlaneCut   :: PlaneCutSpec
defaultImplicitCut :: ImplicitCutSpec
defaultBool       :: BoolSpec
defaultMeshImport :: MeshImportSpec
defaultFlatten    :: AssetFlattenSpec
defaultTextSpec   :: TextLayoutSpec
defaultWrap       :: WrapSpec
defaultWrapStyle  :: WrapStyle
defaultSsi        :: SsiSpec
```

| Symbol | Type | Default Field Values |
| --- | --- | --- |
| `defaultCamera` | `CameraSpec` | `eye=(7.4, 5.4, 3.6)`, `target=(0.95, 0.0, 0.32)`, `fov=35.0`, `ortho=Nothing`, `near=Nothing`, `far=Nothing` |
| `defaultLighting` | `LightingSpec` | `dir=(1.2, 1.0, 2.0)`, `ambient=0.34`, `diffuse=0.66` |
| `defaultRender` | `RenderSpec` | `curveVisibility=HiddenLine`, `outlineVisibility=OpaqueOnly`, `bgColor=Nothing`, `renderFog=Nothing` |
| `defaultTuning` | `TuningSpec` | Matches Rust `TuningSpec::default()` (`hlrRayBias=0.0025`, `hlrRayBiasMin=0.012`, `hlrPierceEps=1e-4`, `silOpenRayBias=0.004`, `silSmoothNormBias=0.0015`, `silSmoothViewBias=0.0004`, `silCornerSplitDeg=41.4`, `silSimplifyPt=0.35`, `rasterMaxPx=420`, `antiSeamBevelPt=0.18`, `panelBorderWidthPt=0.5`) |
| `defaultView` | `ViewSpec` | `ViewSpec defaultCamera defaultLighting defaultRender Nothing` |
| `defaultMaterial` | `MaterialSpec` | `base=Color 0.70 0.78 0.87 0.56`, `back=Nothing`, `spec=0.18`, `shininess=24.0`, `crease=32.0`, `cel=Nothing`, `meshEdge=Nothing`, `transparency=PerSheetGroup`, `shading=Faceted` |
| `defaultSilhouette` | `SilhouetteSpec` | `visibleOutline=Nothing`, `hiddenOutline=Nothing` |
| `defaultCylinder` | `CylinderSpec` | `center=(0, 0, 0)`, `radius=1.0`, `zMin=-2.0`, `zMax=2.0`, `uSegs=48`, `vSegs=12`, `capped=True` |
| `defaultSphere` | `SphereSpec` | `center=(0, 0, 0)`, `radius=2.0`, `uSegs=48`, `vSegs=24` |
| `defaultCone` | `ConeSpec` | `center=(0, 0, 0)`, `bottomRadius=1.0`, `topRadius=0.0`, `height=2.0`, `uSegs=48`, `vSegs=12`, `capped=True`, `twist=0.0` |
| `defaultLoft` | `LoftSpec` | `uSegs=32`, `vSegs=1`, `closedU=True`, `capped=True` |
| `defaultExtrude` | `ExtrudeSpec` | `height=1.0`, `vSegs=1`, `capped=True` |
| `defaultSweep` | `SweepSpec` | `capped=True`, `closed=Nothing`, `eps=1e-4` |
| `defaultRevolve` | `RevolveSpec` | `clampFull=True`, `closedV=False` |
| `defaultSplit` | `SplitSpec` | `solver=SolverAuto`, `creaseAngleDeg=32.0` |
| `defaultPlaneCut` | `PlaneCutSpec` | `cap=True`, `planeEps=1e-8` |
| `defaultImplicitCut` | `ImplicitCutSpec` | `edgeLength=Nothing`, `level=0.0`, `tolerance=Nothing` |
| `defaultBool` | `BoolSpec` | `solver=SolverAuto`, `creaseAngleDeg=35.0` |
| `defaultMeshImport` | `MeshImportSpec` | `creaseAngleDeg=35.0`, `recomputeNormals=False`, `normalizeUnit=True` |
| `defaultFlatten` | `AssetFlattenSpec` | `curveSteps=10`, `miterMinCos=0.35` |
| `defaultTextSpec` | `TextLayoutSpec` | `flatten=defaultFlatten`, `fontPath=Nothing` |
| `defaultWrap` | `WrapSpec` | `lift=0.015`, `subdivMax=0.04` |
| `defaultWrapStyle` | `WrapStyle` | `opacity=1.0`, `tint=Nothing`, `backPolicy=HideBack` |
| `defaultSsi` | `SsiSpec` | `bbox=((-2.5, -2.5, -2.5), (2.5, 2.5, 2.5))`, `gridRes=24`, `stepSize=Nothing`, `maxSubdiv=12`, `tol=1e-10`, `maxSteps=4000` |

- `defaultView` sets `viewTuning = Nothing`. In `mathdraw-daemon`, `Nothing` is normalized via `unwrap_or_default()` before render-cache hashing, so `viewTuning = Nothing` and `viewTuning = Just defaultTuning` are both semantically and cache-key identical (no double caching). Use `Nothing` by default and `Just defaultTuning { ... }` whenever overriding individual tuning fields.

### 2.5 Strokes, Silhouettes & Scene Node Builders (16)

```haskell
strokeSolid      :: Color -> Double -> StrokeStyle
strokeDashed     :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDotted     :: Color -> Double -> Double -> StrokeStyle

silSolid         :: StrokeStyle -> SilhouetteSpec
silBoth          :: StrokeStyle -> StrokeStyle -> SilhouetteSpec
noSilhouette     :: SilhouetteSpec

meshNode         :: Mesh3D -> MaterialSpec -> SilhouetteSpec -> Scene3D
meshNodeAt       :: Mat4 -> Mesh3D -> MaterialSpec -> SilhouetteSpec -> Scene3D
curveNode        :: Curve3D -> StrokeStyle -> Maybe StrokeStyle -> Scene3D
poly3d           :: StrokeStyle -> Maybe StrokeStyle -> [Pt3] -> Scene3D
seg3d            :: StrokeStyle -> Maybe StrokeStyle -> Pt3 -> Pt3 -> Scene3D
doubleArrowCurve :: StrokeStyle -> Maybe StrokeStyle -> MarkerKind -> [Pt3] -> Scene3D
wrappedNode      :: Wrapped3D -> Scene3D
labelNode        :: Label3D -> Scene3D
marker3dNode     :: Marker3D -> Scene3D
overlayNode      :: Overlay2DLayer -> Scene3D
```

- `strokeDotted c w gap` sets the dash pattern to `[w, gap]` (dot length equal to stroke width).
- `meshNode` places a mesh with `matIdentity`; `meshNodeAt xf` sets `nodeTransform = xf` without baking vertices.
- `curveNode`, `poly3d`, and `seg3d` construct standard non-engineering `CurveNode` values (`curveEngineering = False`, `curveColors = Nothing`, `curveMarkers = []`). For engineering centerlines, per-vertex curve colors, or custom markers, construct `CurveNode` directly.
- `doubleArrowCurve vis hid mk pts` places outward-pointing markers at both endpoints of `pts`: it uses native dual-end shaft trimming for `ConeMarker3D` and a zero-alpha reversed companion curve for 2D `ArrowMarker` so the stroke is painted once.

**Note. `meshNode` and `meshNodeAt` return `Scene3D`. Use the `MeshNode` constructor for a node record.**

`Overlay2DLayer` has no `Monoid` instance. Combine layers as `mconcat (map overlayNode layers)`. The resulting scene preserves list order and each layer’s clip. PDF and SVG draw raster stamps before the vector overlay pass. See the [symbol index](SYMBOLS.md).

### 2.6 Record Modifiers (14)

```haskell
-- MaterialSpec modifiers (6)
withBaseColor    :: Color -> MaterialSpec -> MaterialSpec
withBackColor    :: Maybe Color -> MaterialSpec -> MaterialSpec
withShading      :: ShadingMode -> MaterialSpec -> MaterialSpec
withTransparency :: TransparencyMode -> MaterialSpec -> MaterialSpec
withMeshEdge     :: Maybe MeshEdge -> MaterialSpec -> MaterialSpec
withSpecular     :: Double -> MaterialSpec -> MaterialSpec

-- ViewSpec modifiers (4)
withCamera       :: CameraSpec -> ViewSpec -> ViewSpec
withLighting     :: LightingSpec -> ViewSpec -> ViewSpec
withRender       :: RenderSpec -> ViewSpec -> ViewSpec
withTuning       :: Maybe TuningSpec -> ViewSpec -> ViewSpec

-- RenderSpec modifiers (2)
withBgColor      :: Maybe Color -> RenderSpec -> RenderSpec
withFog          :: Maybe FogSpec -> RenderSpec -> RenderSpec

-- CameraSpec modifiers (2)
withOrtho        :: Double -> CameraSpec -> CameraSpec
withClip         :: Double -> Double -> CameraSpec -> CameraSpec
```

- Each modifier updates one or two fields of its target record and is intended for `(|>)` chaining (e.g., `defaultMaterial |> withBaseColor c |> withShading Gouraud`).
- `withOrtho hh` sets `camOrthoHalfHeight = Just hh`; `withClip near far` sets both `camNear = Just near` and `camFar = Just far`.

### 2.7 Analytic & Numeric Sampling (4)

```haskell
sampleSurface    :: (Dual -> Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> (Double, Double) -> (Int, Int) -> (Bool, Bool) -> Draw Mesh3D
sampleSurfaceNum :: (Double -> Double -> Pt3) -> (Double, Double) -> (Double, Double) -> (Int, Int) -> (Bool, Bool) -> Draw Mesh3D
sampleCurve      :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurveNum   :: (Double -> Pt3) -> (Double, Double) -> Int -> Curve3D
```

- `sampleSurface` evaluates `f` with `evalSurfaceWithNormal` over a uniform `(uSegs + 1) x (vSegs + 1)` grid (clamped to `max 1`) and registers the resulting `ParamGridSpec` via `meshParamSurface` with exact analytic normals.
- `sampleSurfaceNum` omits `paramNormals` (`[]`), letting `mathdraw-daemon` estimate smooth vertex normals from the mesh geometry; use it for piecewise or non-differentiable surfaces.
- `sampleCurve` evaluates `f` with `evalWithDeriv` to populate both `curvePoints` and analytical `curveTangents`; `sampleCurveNum` leaves `curveTangents = []`.

### 2.8 Camera Auto-Framing (3)

```haskell
fitView       :: Double -> Viewport -> ViewSpec -> Scene3D -> Draw ViewSpec
fitViewFrames :: Double -> Viewport -> ViewSpec -> [Scene3D] -> Draw ViewSpec
fitViewPreparedFrames :: Double -> Viewport -> ViewSpec -> PreparedScene -> [[NodeUpdate]] -> Draw ViewSpec
```

- `fitView marginPt viewport view scene` queries `Core.measureScene` iteratively (up to 8 iterations) and returns an updated `ViewSpec` whose projected ink fits `viewport` with uniform `marginPt` padding on all four sides (converging within `0.4%` scale and `0.5 pt` centering error).
- **Framing policy**: preserves the user's viewing direction (`camTarget - camEye`) and projection mode (`camOrthoHalfHeight` for orthographic vs. `camFovDeg` for perspective); automatically pulls `camEye` backward if perspective geometry starts behind the eye (`smBehindCamera == True`), accounts for fixed-`pt` `Label3D` boxes, and sets safe `camNear`/`camFar` clip planes. Empty scenes return `view` unchanged.
- `fitViewFrames marginPt viewport view frames` unions `SceneMeasure` across all frames on each iteration so multi-frame animations share one fixed camera with zero zoom jitter.

- `fitViewPreparedFrames marginPt viewport view prepared updates` measures each frame through the same prepared scene. Pass one list of node updates per frame. The fitted camera can be reused with `renderPreparedFrame`. See the [dodecahedron example](../examples/plain/stress/DodecaNetDemo.hs).

### 2.9 2D Box Layout & Default Session Entry (5)

```haskell
hcatSep :: Double -> [Box2D] -> Box2D
vcatSep :: Double -> [Box2D] -> Box2D
grid2D  :: Double -> Double -> [[Box2D]] -> Box2D
padBox  :: Double -> Double -> Box2D -> Box2D

runMathDrawDefault :: Draw a -> IO (Either DrawError a)
```

- `hcatSep gap xs` and `vcatSep gap xs` intersperse `strutX gap` / `strutY gap` between elements before calling `hcat` / `vcat`.
- `grid2D gapX gapY rows` arranges a 2D list of panels with horizontal spacing `gapX` and vertical spacing `gapY`.
- `padBox px py b` surrounds `b` with `strutX px` on left/right and `strutY py` on top/bottom.
- `runMathDrawDefault` connects to the socket path in `MATHDRAW_SOCKET`, falling back to `/tmp/mathdraw-daemon.sock` when unset.

## 3. Example Suites

The repository maintains parallel implementations of the complete demo and stress-test suites:

- `examples/core/{haskell,stress}`: Pure `MathDraw.Core` implementations with zero `MathDraw.Plain` dependency.
- `examples/plain/{haskell,stress}`: Equivalent implementations built on `MathDraw.Plain`.

## 2D Region & Scalar Field Combinators

```haskell
regionFromRings    :: FillRule -> [[Pt2]] -> Draw Region2
regionRect         :: Pt2 -> Pt2 -> Draw Region2
regionDisk         :: Pt2 -> Double -> Int -> Draw Region2
regionHalfPlane    :: Pt2 -> Vec2 -> (Pt2, Pt2) -> Draw Region2
regionFromScalarFn :: Field2Spec -> Double -> (Double -> Double -> Double) -> Draw Region2
regionToPathCmds   :: [ProfileRegion] -> [PathCmd]
paintRegion        :: Maybe Color -> Maybe StrokeStyle -> [ProfileRegion] -> Overlay2DLayer
clipByRegion       :: [ProfileRegion] -> Overlay2DLayer -> Overlay2DLayer
extrudeAsset       :: ExtrudeSpec -> Double -> Asset2D -> Draw Mesh3D
```

- `regionFromRings` wraps `Core.regionFromPath` for polygon ring lists; `regionRect`, `regionDisk`, and `regionHalfPlane` construct common 2D building blocks.
- `regionFromScalarFn` streams IEEE-754 little-endian `f64` samples via `Data.ByteString.Builder.doubleLE` into `Core.regionFromField`.
- `paintRegion` and `clipByRegion` turn `regionComponents` into styled 2D overlay layers or raster/vector clipping masks (including holed and multi-island masks for `assetPixels` heatmaps).
- `extrudeAsset spec h asset` composes `regionFromAsset h asset >>= meshRegion (Just spec)`.
