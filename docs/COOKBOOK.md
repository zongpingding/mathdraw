# MathDraw Diagramming Cookbook

> 中文版：[`COOKBOOK.zh-CN.md`](COOKBOOK.zh-CN.md)

Practical patterns for drawing mathematical schematics, textbook figures, and annotated 3D diagrams with `MathDraw.Plain`.

## 1. Schematic & Textbook Diagrams (Orthographic Layout Camera)

For publication schematics where parallel lines and proportions must stay distortion-free, switch `defaultCamera` to orthographic projection with `withOrtho`:

```haskell
let cam = defaultCamera
      { camEye    = (8.0, -10.0, 5.5)
      , camTarget = (0.0, 0.0, 0.0)
      } |> withOrtho 4.2
    view = defaultView |> withCamera cam
```

- `CameraSpec` is right-handed (`+Z` up by default, falling back to `+Y` if the view direction is nearly collinear with `Z`).
- To draw a 3D scene illustrating *another* camera (such as a perspective projection diagram), keep the **layout camera** orthographic while computing ray-plane intersections analytically in Haskell using `vAdd`, `vSub`, `vDot`, and `vScale`.
- When you need exact screen coordinates of a 3D anchor (for 2D callouts or `Overlay2DLayer` badges), call `projectPoint cam viewport pt3`.

## 2. Labels & Alignment (`Label3D` + LaTeX `graphicx`)

`Label3D` places the **bottom-left corner `(0, 0)`** of an `Asset2D` at `project(labelAnchor) + labelOffsetPt` (PostScript `pt`, `+X` right, `+Y` up). To center a label on its 3D anchor:

```haskell
labelCentered :: Pt3 -> Pt2 -> Double -> Color -> Asset2D -> Scene3D
labelCentered anchor (dx, dy) heightPt col asset =
  let (aw, ah) = assetSizePt asset
      w = heightPt * aw / max 1.0e-6 ah
  in labelNode (Label3D anchor (dx - 0.5 * w, dy - 0.5 * heightPt) asset w heightPt (Just col))
```

- `assetFormula FormulaLaTeX` compiles raw LaTeX document body with `amsmath`, `amssymb`, and `graphicx` preloaded (no implicit `$...$`):
  - Math: `assetFormula FormulaLaTeX "$\\varphi$"`
  - Mixed rotated label: `assetFormula FormulaLaTeX "\\rotatebox{32}{$d$ = distance}"`
- `assetFormula FormulaTypst` likewise accepts raw Typst markup (`"$alpha + beta$"`, `"#rotate(32deg)[$d$ = distance]"`).

## 3. Arrows & Double-Ended Dimension Lines

- `CurveMarker.markerPos` is a **normalized arc-length fraction** clamped to `[0.0, 1.0]`.
- `ArrowMarker` expects its 2D `Asset2D` to point along **`+X`** in math Y-up coordinates (e.g., `assetPath` with tip at `(1, 0)` and tail at `(0, ±0.4)`).
- `ConeMarker3D` places a true 3D cone whose base center sits on the curve, pointing along the 3D tangent (and automatically reversing & trimming the shaft at `markerPos = 0.0`).
- For bidirectional dimension arrows, use `doubleArrowCurve`:

```haskell
let dimLine = doubleArrowCurve (strokeSolid ink 0.7) Nothing arrowMk [pA, pB]
```

### Acute triangles and dimension lines

Close a polygon with `ClosePath`. On open dimension lines, butt caps stop at the specified endpoints along the tangent. The limit of 20 below accommodates a corner of about 6°. The full tip extends half the width times the miter ratio. Lower the limit or choose `JoinBevel` to keep adjacent labels clear. See the [stress demo](../examples/plain/stress/StrokeExtremesDemo.hs).

```haskell
geometryPen :: StrokeStyle
geometryPen = (strokeSolid black 1.35)
  { strokeLineJoin = JoinMiter
  , strokeLineCap = CapButt
  , strokeMiterLimit = 20
  }
```

## 4. Oblique Planes & Polyhedron Winding

- **Arbitrary tilted planes**: pass any point on the plane and its normal vector to `planeFromPointNormal p n` (no manual 4-tuple needed). To build a visible planar rectangle in 3D, use `meshPolyhedron` or `sampleSurfaceNum` spanning two orthonormal basis vectors `u, v` orthogonal to `n`.
- **CCW outward winding**: `meshPolyhedron vertices faces` uses 0-based indices and expects counter-clockwise (CCW) outward winding. If a face looks missing or wrongly shaded, temporarily set `withBackColor (Just (rgb 0.90 0.25 0.25))` on `MaterialSpec` to spot inverted faces immediately.

## 5. Auto-Framing Scenes & Animations (`fitView` / `fitViewFrames`)

Instead of hand-tuning `camEye`, `camTarget`, or `camOrthoHalfHeight` by trial and error, pick your desired viewing direction and projection mode and let `fitView` frame the scene with a target margin in physical units:

```haskell
let vp = Viewport (mm 90) (mm 65)
view <- fitView (pt 12) vp (defaultView |> withCamera myCam) scene
panel <- renderScene view vp scene
```

- For multi-frame animations or rotating figures where every frame must share a single steady camera, pass the frame list to `fitViewFrames (pt 12) vp baseView frames`.

- When the meshes and assets are shared, call `prepareScene` once. Fit the camera with `fitViewPreparedFrames`, then use `renderPreparedFrame` and `shipoutSvg` inside `withScope ReleaseAll` for each frame.

The dodecahedron stress example bundles 70 vector frames into one SVG, plays them at 20 fps, and keeps its first frame visible in static renderers. Generate it with `python3 -B scripts/render_stress.py --figure 10 --format svg`. [Open the SVG](../assets/animations/dodecahedron-unfolding.svg) · [Example source](../examples/plain/stress/DodecaNetDemo.hs)

## 6. 2D Scalar Field Region, Glyph Punch-Out, Masked Heatmap & 3D Extrusion

```haskell
let spec = Field2Spec 160 160 (-2.2, -2.2) (2.2, 2.2)
regField <- regionFromScalarFn spec 0.0 (\x y -> min (abs (sqrt (x*x + y*y) - 1.35) - 0.42) (sqrt (x*x + y*y) - 0.45))
glyph    <- assetText (defaultTextSpec { textSizePt = 32.0 }) black "M"
regGlyph <- regionFromAsset 0.55 glyph
regFinal <- regionBool RegionDifference regField regGlyph
comps    <- regionComponents regFinal
-- 2D masked heatmap via clipByRegion + outline via paintRegion, and 3D solid via meshExtrude:
solid    <- meshExtrude (defaultExtrude { extrudeHeight = 0.65 }) regFinal
```

### Text and publication

In `MathDraw.Plain`, `assetText (defaultTextSpec { textSizePt = 12 }) black "AV"` transfers only the asset to its parent. Reuse a `shapeText` result for measurement, curves or multiple colors. At natural size, add the lower-left ink offset to the baseline when stamping. The default is 10 bp with standard kerning and ligatures. Missing glyphs fail explicitly. Spaces contribute to advance. Place separate lines on explicit baselines as in the [multiline example](../haskell/test/TextSpec.hs).

`pdf "plot.pdf" panel` prefers embedding and discards the success report. For auditing, use `report <- shipoutPdf "plot.pdf" (PdfSpec PdfRequireEmbedded Nothing) panel`. See [text runs and PDF policy](PRIMITIVES.md#text-runs-and-pdf-policy).

## 7. Smooth 3D Surfaces, Contour Banding & Legend Spheres

When plotting analytical 3D surfaces (`meshParamSurface` + `meshSplit` along horizontal contour planes), three small tuning details prevent common visual artifacts (see [SurfacePlot3DDemo.hs](../examples/plain/haskell/SurfacePlot3DDemo.hs)):

- **Disable hard creases on smooth surfaces**: `defaultMaterial` sets `matCreaseAngleDeg = 42.0`, which is meant for polyhedra. On steep peaks or saddles of a smooth parametric surface, adjacent UV faces can exceed 42° and render as thick crease lines. Set `matCreaseAngleDeg = 180.0` (and `withBackColor (Just col)` so undersides match the band color instead of mixing into dark shading).
- **Prevent silhouette breaks on small sliced caps**: Slicing a surface into thin contour bands shrinks each sub-mesh's bounding box, which can cause convex silhouette self-occlusion on peaks or troughs. Pass `withTuning (Just (defaultTuning { tunSilSmoothNormBias = 0.012, tunSilSmoothViewBias = 0.004 }))` to `ViewSpec`.
- **Perspective-aware clipping for 3D spheres on box edges**: When placing glossy 3D legend spheres centered on a vertical box edge `(x, y, z)`, a camera looking downward at elevation $\theta > 0$ sees the vertical edge emerge from behind each sphere's lower silhouette at $z_c - R\sec\theta$ rather than $z_c - R$. Truncating the edge segment at `zc - sphereR * secTheta - 0.008` (and omitting any overlapping back-wall grid line at that boundary) avoids HLR `W*` occlusion clip notches below each sphere.
