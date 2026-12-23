# MathDraw Quickstart Guide (`QUICKSTART`)

> 中文版本：[`QUICKSTART.zh-CN.md`](QUICKSTART.zh-CN.md)

Start with a complete sphere program, then work through 2D overlays and 3D surface rendering.

---

## 1. Compiling & Running (Assuming `mathdraw` CLI Tools Are Installed)

MathDraw runs as a **background geometry daemon + Haskell client**: the daemon executes geometry, hidden-line removal, and PDF/SVG/GLB export, while your Haskell program describes the scene over a Unix socket.

This guide uses **Core RPC v10**. Upgrade the Haskell library and daemon together and restart any running daemon. Importing `MathDraw.Plain` brings both the pen helpers and Core records into scope.

### Step 1: Verify your installation

```bash
mathdraw --check
# Treat optional check warnings as failures, including LaTeX (with dvisvgm) and Typst
mathdraw --check --strict
```

### Step 2: Start the daemon in Terminal 1

```bash
mathdraw daemon
```

By default the daemon listens on `/tmp/mathdraw-daemon.sock` (to use a custom socket, pass `mathdraw daemon --socket /tmp/my.sock` and set `export MATHDRAW_SOCKET=/tmp/my.sock` in your client terminal).

### Step 3: Create and run a drawing project in Terminal 2

Copy the bundled starter template from your installation directory (e.g., `0.1.0`):

```bash
share="$HOME/.local/share/mathdraw/0.1.0"
cp -R "$share/template" my-drawing
cp -R "$share/haskell" my-drawing/mathdraw
cd my-drawing
cabal run --offline exe:mathdraw-example
```

### Step 4: Read the complete `Main.hs`

The command above runs this file from the installed template. Its only Cabal dependencies are `base` and `mathdraw`.

```haskell
module Main (main) where

import MathDraw.Plain
import System.Exit (die)

example :: Draw ()
example = do
  ball <- meshSphere defaultSphere { sphRadius = 1.0, sphUSegs = 24, sphVSegs = 12 }
  let mat   = defaultMaterial |> withShading Gouraud
      scene = meshNode ball mat defaultSilhouette
  page <- renderScene defaultView (Viewport 144.0 144.0) scene
  pdf "sphere.pdf" page
  shipoutSvg "sphere.svg" page
  shipoutGlb "sphere.glb" scene

main :: IO ()
main = runMathDrawDefault example >>= either (die . show) pure
```

Look for `sphere.pdf`, `sphere.svg`, and `sphere.glb` in the project directory. `meshSphere` creates the mesh in the drawing session. `meshNode` places it in a `Scene3D`. `renderScene` returns the `Box2D` used by the 2D exports, while `shipoutGlb` takes the 3D scene directly.

`runMathDrawDefault` comes from `MathDraw.Plain`. It reads `MATHDRAW_SOCKET` and defaults to `/tmp/mathdraw-daemon.sock`. The Core entry point `runMathDraw` takes the socket path explicitly. `main` runs the `Draw` action in that session and reports a `Left` result with a nonzero exit status.

---

## 2. How to Choose and Read the Documentation

MathDraw follows a TeX-inspired layered design: for everyday drawing you only need a single import (`import MathDraw.Plain`). The documentation is split by task—pick the document that matches what you need:

| Your Goal | Which Document to Open |
| --- | --- |
| First-time setup and end-to-end 2D / 3D walkthroughs | This guide (`docs/QUICKSTART.md`) |
| Everyday drawing helpers, canonical defaults (`default*`), pipe modifiers (`with*`), and 3D vector/matrix math | [`docs/PLAIN.md`](PLAIN.md) |
| Textbook/paper diagram idioms and gotchas (orthographic cameras, centered labels, oblique planes, winding) | [`docs/COOKBOOK.md`](COOKBOOK.md) |
| Low-level irreducible primitives, **complete record field lists**, and **enum constructors used in drawing** | [`docs/PRIMITIVES.md`](PRIMITIVES.md) |
| Symbolic computation via Giac CAS or protocol details | [`docs/CAS_ADAPTER.md`](CAS_ADAPTER.md) |
| Rust kernel, hidden-line removal (HLR), and exporter internals | [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) |

[Plain/Core symbol index](SYMBOLS.md) lists the signatures and import locations of helpers used in this guide.

### 2.1 How to Read Function Signatures & Parameter Docs

In Haskell type signatures, `->` separates each input parameter, and the **last type is the return value**. For example, in the Core reference:

```haskell
renderScene :: ViewSpec -> Viewport -> Scene3D -> Draw Box2D
```

Read this from left to right:
1. 1st argument: `ViewSpec` (camera, lighting, render mode, and optional tuning);
2. 2nd argument: `Viewport` (canvas width and height in PostScript points `pt`);
3. 3rd argument: `Scene3D` (3D meshes, curves, labels, markers, and/or 2D overlays);
4. Return value: `Draw Box2D` — an action inside a `Draw` session that produces a 2D layout box (`Box2D`), which you can arrange (`hcatSep`, `vcatSep`) or export (`shipoutPdf`, `shipoutSvg`).

Pure modifiers always place the **configuration value first** and the **target record last**:

```haskell
withShading :: ShadingMode -> MaterialSpec -> MaterialSpec
```

This order is designed for the pipe operator `|>` (which feeds the left-hand value into the right-hand function), letting you chain settings top-to-bottom:

```haskell
let mat = defaultMaterial
      |> withBaseColor white
      |> withSpecular 0.26
      |> withShading Gouraud
```

Whenever a parameter has type `Maybe a`, there are only two choices: `Nothing` (disabled / omitted) or `Just value` (enabled with `value`).

### 2.2 How to Discover All Available Options (Constructors & Record Fields)

When you see a parameter type such as `ShadingMode`, `PathCmd`, or `MaterialSpec` and want to know **every valid option it accepts**, search for its `data` declaration in [`PRIMITIVES.md`](PRIMITIVES.md) (or `haskell/src/MathDraw/Core/Types.hs`):

- **Sum types (enums)**: each capitalized name separated by `|` is a valid **constructor**:
  ```haskell
  data ShadingMode = Faceted | Gouraud
  data PathCmd
    = MoveTo Pt2
    | LineTo Pt2
    | CubicTo Pt2 Pt2 Pt2
    | QuadTo Pt2 Pt2
    | ArcTo Double Double Double Bool Bool Pt2
    | ClosePath
  ```
  `withShading` accepts `Faceted` or `Gouraud`. The material field `matCelBands` controls stepped shading. Build 2D paths from constructors such as `MoveTo`, `LineTo`, `CubicTo` and `ClosePath`.
- **Record types**: the `{ ... }` block lists every field and its type. Rather than filling out every field by hand, start from a `default*` helper in `PLAIN` (`defaultMaterial`, `defaultView`, `defaultTuning`) and override only the fields you need using record update syntax:
  ```haskell
  let noBorder = defaultTuning { tunPanelBorderWidthPt = 0.0 }
      glossy   = defaultMaterial { matShininess = 32.0 }
  ```

---

## 3. 2D graphics from paths to PDF and SVG

### 3.1 Start with a complete 2D program

In the project you copied in Section 1, save the code below as `FirstPlot.hs`. Add an executable stanza to `mathdraw-example.cabal`. `System.Directory` comes from `directory`, `System.Exit` from `base`, and the drawing functions from `mathdraw`.

```cabal
executable first-plot
  main-is: FirstPlot.hs
  default-language: Haskell2010
  build-depends: base >= 4.14 && < 5, directory, mathdraw
```

```haskell
module Main (main) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (die)

drawPlot :: Draw ()
drawPlot = do
  let blue = rgb 0.12 0.22 0.92
      axisGray = rgb 0.82 0.82 0.82
      axis = Path2DItem [MoveTo (16, 24), LineTo (160, 24)]
               Nothing FillNonZero (Just (strokeSolid axisGray 1.0))
      line = Path2DItem [MoveTo (16, 24), LineTo (145, 76)]
               Nothing FillNonZero (Just (strokeSolid (withAlpha 0.50 blue) 2.0))
      baseLayer = overlayFromPaths [axis]

  label <- assetText (defaultTextSpec { textSizePt = 10 }) black "y = x"
  let (wPt, hPt) = assetSizePt label
      stamp = StampedAsset2D 115 82 wPt hPt label Nothing
      topLayer = overlayFromNodes [OverlayPath line, OverlayStamp stamp]
      scene = mconcat [overlayNode baseLayer, overlayNode topLayer]
      view = defaultView
        { viewTuning = Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }) }
  panel <- renderScene view (Viewport 180 108) scene
  pdf "review/first_plot.pdf" panel
  shipoutSvg "review/first_plot.svg" panel

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  result <- runMathDrawDefault drawPlot
  either (die . show) pure result
```

Keep the daemon running, run `cabal run --offline exe:first-plot`, and open `review/first_plot.pdf` or `review/first_plot.svg`.

- `rgb` constructs a color and `withAlpha 0.50` makes it half transparent. `black` and `white` are Plain color constants. `strokeSolid` takes a color and line width. `defaultTextSpec` supplies text layout settings to `assetText`. See the [symbol index](SYMBOLS.md) for signatures.
- `StampedAsset2D x y width height asset color` takes the lower-left position, displayed size, asset, and optional color override, in that order. Positions and sizes use PostScript points (bp). `Nothing` keeps the asset color. Use `Just col` to override it. Here `assetSizePt` gives the label its natural size.
- `Overlay2DLayer clip clipRule opacity nodes` paints paths, stamps and groups in order. Plain’s `overlayFromNodes` uses no clip, nonzero winding and opacity 1. Use `overlayFromPaths` for path items only. In `Path2DItem cmds fill fillRule stroke`, the fill rule is independent of the layer clip rule.
- `Overlay2DLayer` has no `Monoid` instance. Use `overlayNode` on each layer and `mconcat` on the resulting `Scene3D` values. That preserves the layer order and separate clip paths. This example draws the vector base layer before the blue line and label in the top layer.
- `defaultView` supplies the starting view. The nested record updates set `viewTuning` and make `tunPanelBorderWidthPt` zero to hide the border. `renderScene` returns a layout box that both export calls use.
- `main` creates `review/` relative to the current directory before calling `runMathDrawDefault`. The `True` argument permits an existing directory and creates parents as needed.

#### Add a sharp triangle to the first plot

The original segments have free ends and no joins. To see the difference, put both definitions below after the imports and before `drawPlot` in `FirstPlot.hs`. Change `[axis]` to `[axis, triangle]` and run `cabal run --offline exe:first-plot` again.

```haskell
geometryPen :: StrokeStyle
geometryPen = (strokeSolid black 1.35)
  { strokeLineJoin = JoinMiter
  , strokeLineCap = CapButt
  , strokeMiterLimit = 20
  }

triangle :: Path2DItem
triangle = Path2DItem
  [MoveTo (20, 68), LineTo (20, 94), LineTo (92, 68), ClosePath]
  (Just (withAlpha 0.10 black))
  FillNonZero
  (Just geometryPen)
```

This example defines `geometryPen` and `triangle`. Plain supplies `strokeSolid` with round joins, round caps and a limit of 4. Core defines `StrokeStyle`, `LineJoin` and `LineCap`. Change `JoinMiter` to `JoinRound` or `JoinBevel` to compare corners. `ClosePath` also joins the seam. Replacing it with `LineTo (20, 68)` leaves two open ends. Try `CapButt`, `CapRound` and `CapSquare` there. Changing the pen leaves the vertices fixed. The miter limit is a dimensionless ratio.

The equivalent Core constructor is `StrokeStyle black 1.35 [] JoinMiter CapButt 20`, where `black` also comes from Plain. Use `assetPath [triangle]` in a `Draw` action for a reusable asset. For an SVG path string `d`, use `assetSvgPath defaultFlatten d Nothing (Just geometryPen)`. Plain's `defaultFlatten` equals `AssetFlattenSpec 10`. See [stroke geometry and migration](PRIMITIVES.md#stroke-geometry-and-migration).

### 3.2 Run the comprehensive 2D demo

Run the template's `Quickstart2DDemo.hs` to add grid lines, curve intersections, hatching, and three label alignments. The excerpts below trace the main flow. The full source includes all geometry helpers.

```sh
cabal run --offline exe:quickstart-2d-demo
```

![2D Quickstart Preview](assets/quickstart_2d.png)

### 3.3 Canvas & Coordinate Mapping

MathDraw's 2D overlay layer (`Overlay2DLayer`) uses PostScript points (`pt`) with `(0, 0)` at the bottom-left, `+X` right, and `+Y` up. We map the mathematical domain $[-8, 8]^2$ linearly onto a $360\,\text{pt} \times 360\,\text{pt}$ square viewport:

```haskell
canvasSize :: Double
canvasSize = 360.0

scalePt :: Double
scalePt = canvasSize / 16.0

toPt :: Pt2 -> Pt2
toPt (x, y) = ((x + 8.0) * scalePt, (y + 8.0) * scalePt)
```

The viewport is 360 PostScript points (360 bp), or 5 in on each side. TeX uses 72.27 pt per inch. For 1:1 alignment in LaTeX use `360bp` or `5in` for a 360-unit viewport. The exported page can be larger because it includes layout margins.

With `toPt`, every curve and marker can be computed in mathematical coordinates and converted to `PathCmd` at the very end:

```haskell
polylineCmds :: [Pt2] -> [PathCmd]
polylineCmds []       = []
polylineCmds (p : ps) = MoveTo (toPt p) : map (LineTo . toPt) ps

polygonCmds :: [Pt2] -> [PathCmd]
polygonCmds [] = []
polygonCmds ps = polylineCmds ps ++ [ClosePath]

strokePath :: Color -> Double -> [Pt2] -> Path2DItem
strokePath col w pts = Path2DItem (polylineCmds pts) Nothing FillNonZero (Just (strokeSolid col w))

fillPolygon :: Color -> [Pt2] -> Path2DItem
fillPolygon col pts = Path2DItem (polygonCmds pts) (Just col) FillNonZero Nothing
```

### 3.4 Points: Markers, Transparency, and Labels

Point markers are small filled polygons whose radii are specified in `pt`, supporting any color and alpha (`withAlpha`):

```haskell
-- Filled circle marker with radius in pt
dotMarker :: Color -> Double -> Pt2 -> Path2DItem
dotMarker col radPt (mx, my) =
  let rMath = radPt / scalePt
      n = 24 :: Int
      pts = [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
              in (mx + rMath * cos a, my + rMath * sin a)
            | i <- [0 .. n - 1] ]
  in fillPolygon col pts

-- Translucent square marker with half-size in pt
squareMarker :: Color -> Double -> Pt2 -> Path2DItem
squareMarker col halfPt (mx, my) =
  let h = halfPt / scalePt
  in fillPolygon col [(mx - h, my - h), (mx + h, my - h), (mx + h, my + h), (mx - h, my + h)]
```

Text annotations use the bundled-font helper `assetText` and are placed via `StampedAsset2D`:

In `buildDemo`, use `let` for color values and `<-` to bind the text assets returned by the drawing session.

```haskell
  let redCol  = rgb 0.92 0.10 0.10
      blueCol = rgb 0.12 0.22 0.92
      blueSoft = withAlpha 0.50 blueCol

  aO  <- assetText (defaultTextSpec { textSizePt = 9.5 }) black "O = (0, 0)"
  aA1 <- assetText (defaultTextSpec { textSizePt = 9.5 }) redCol "A1 = (-4cm, 4em)"
  aA2 <- assetText (defaultTextSpec { textSizePt = 9.5 }) blueCol "A2 = (-4cm, 4cm)"
```

> For mathematical typesetting, use `assetFormula FormulaLaTeX "$p_1$"` (requires LaTeX and dvisvgm) or `assetFormula FormulaTypst "$p_1$"` (requires Typst). These return an `Asset2D` you can place in an overlay.

### 3.5 Lines & Curves: Explicit, Parametric, and Numerical Intersections

1. **Straight lines**: pass two endpoints for the orange line $y = 2x + 1$ ($x \in [-3, 3]$) and the cyan line $y = -0.9x + 7$ ($x \in [-1, 7.6]$).
2. **Explicit functions & singularities**:
   - The green curve $y = x e^{-x}$ is sampled uniformly on $[-1.5, 7.5]$ with 320 points.
   - The black curve $y = 3\sin(1/x)$ oscillates infinitely near $x = 0$, so we split it into two branches $[-7, -0.018]$ and $[0.018, 7.8]$ with 750 samples each (1500 total) to avoid bridging across the singularity.
3. **Parametric curve**: the red ellipse $(7\sin t, 4\cos t)$ is sampled over $t \in [0, 2\pi]$ with 240 segments.
4. **Numerical intersections**: a 6-line bisection solver `bisectRoot` locates $p_1 \dots p_4$ and both line-ellipse intersections automatically in pure Haskell:

```haskell
bisectRoot :: (Double -> Double) -> Double -> Double -> Double
bisectRoot f = go (50 :: Int)
  where
    go 0 a b = 0.5 * (a + b)
    go k a b =
      let m = 0.5 * (a + b)
      in if f a * f m <= 0.0 then go (k - 1) a m else go (k - 1) m b
```

### 3.6 Clipped Hatch Regions (`Overlay2DLayer`)

The first field of `Overlay2DLayer` (`overlayClip :: Maybe [PathCmd]`) provides native vector clipping:
- **Right black 45° diagonal hatch**: build a closed polygon from $y = xe^{-x}$ on $[2, 8]$ and the $x$-axis as `overlayClip`, then stroke parallel $+45^\circ$ lines inside the layer.
- **Left orange crosshatch**: build a closed polygon from $y = 3\sin(1/x)$ on $[-6, -2]$ and the $x$-axis as `overlayClip`, then stroke both $+45^\circ$ and $-45^\circ$ orange lines inside the layer.

### 3.7 Connect the helpers to the entry point

`buildDemo :: Draw ()` starts with pure Haskell geometry and calls `assetText` to create labels. `stampLeftOf` places a label to the left of its anchor, `stampAbove` centers it above, and `stampBelowRight` places it below and to the right. Each helper maps the anchor with `toPt` and computes the displayed width from the requested height and the `assetSizePt` aspect ratio.

These are the final lines of `buildDemo`. `baseLayer` draws the grid and axes. The two clipped hatch layers follow. `topLayer` draws curves, markers, and labels last.

```haskell
  let labelStamps =
        [ stampBelowRight aO  9.5 black   (0.0, 0.0) 10.0 6.0
        , stampLeftOf     aA1 9.5 redCol  pA1        5.0
        , stampLeftOf     aA2 9.5 blueCol pA2        5.0
        , stampAbove      aP1 9.0 black   p1         4.0
        , stampAbove      aP2 9.0 black   p2         4.0
        , stampAbove      aP3 9.0 black   p3         4.0
        , stampAbove      aP4 9.0 black   p4         4.0
        ]

      baseLayer = overlayFromPaths (gridItems ++ axesItems)
      topLayer  = overlayFromNodes
        (map OverlayPath ([orangeLine, cyanLine, sinNeg, sinPos, expCurve, ellipseCurve] ++ pointItems)
          ++ map OverlayStamp labelStamps)

      scene = mconcat
        [ overlayNode baseLayer
        , overlayNode expHatchLayer
        , overlayNode sinHatchLayer
        , overlayNode topLayer
        ]

      vp = Viewport canvasSize canvasSize
      viewSpec = defaultView { viewTuning = Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }) }

  panel <- renderScene viewSpec vp scene
  pdf "review/quickstart_2d_demo.pdf" panel
  shipoutSvg "review/quickstart_2d_demo.svg" panel
```

Here are the module header and entry points from the same file. The geometry helpers and `buildDemo` go between them. Cabal calls `main`. The exported `renderPreview` also gives `ghcid --test=renderPreview` an entry point for live reloading.

```haskell
module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (exitFailure)

-- Geometry helpers and buildDemo are defined here in the full source.

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/quickstart_2d_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Quickstart2DDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
```

The `quickstart-2d-demo` target already depends on `directory`. The same target works from the repository root. See the complete [Quickstart2DDemo.hs](../examples/plain/haskell/Quickstart2DDemo.hs).

---

## 4. Part 2: 3D Graphics (Surfaces → Solids: Chmutov Algebraic Surfaces)

In Part 2 we replicate the classic **three-panel Chmutov algebraic surfaces ($d = 4, 6, 8$)**, moving from an implicit mathematical surface with analytical normals to glossy Gouraud-shaded 3D solids arranged side by side.

Run `ChmutovSurfaceDemo.hs` from the installed template. It writes `review/chmutov_surface_demo.pdf` and `review/chmutov_surface_demo.svg`. The target declares `directory` and `filepath`. `Control.Exception` and `System.Exit` come from `base`.

```sh
cabal run --offline exe:chmutov-surface-demo
```

![Chmutov Surfaces Preview](assets/quickstart_3d.png)

### 4.1 Mathematical Background: What Is a Chmutov Surface?

As described on [Wolfram MathWorld: Chmutov Surface](https://mathworld.wolfram.com/ChmutovSurface.html), a **Chmutov surface of degree $d$** is defined in terms of the Chebyshev polynomial of the first kind $T_d$ by the implicit equation:

$$T_d(x) + T_d(y) + T_d(z) = 0$$

Both $T_d(t)$ and its exact derivative $T_d'(t)$ follow simple three-term recurrences:

$$T_0(t) = 1,\quad T_1(t) = t,\quad T_{n+1}(t) = 2t\,T_n(t) - T_{n-1}(t)$$

$$T_0'(t) = 0,\quad T_1'(t) = 1,\quad T_{n+1}'(t) = 2T_n(t) + 2t\,T_n'(t) - T_{n-1}'(t)$$

Introduced by S. V. Chmutov in 1992 to construct algebraic surfaces of degree $d$ with a large number of real ordinary double points (nodes), even-degree Chmutov surfaces ($d = 4, 6, 8$) share clean geometric properties:
- **Compact cube-like bounds**: because $T_d(t) \in [-1, 1]$ on $[-1, 1]$ and $T_d(t) \to +\infty$ for $|t| > 1$, the solid region $T_d(x) + T_d(y) + T_d(z) \le 0$ is strictly bounded inside $[-x_{\max}, x_{\max}]^3$ with $x_{\max} = \cosh(\operatorname{arccosh}(2)/d)$:
  - **$d = 4$**: $T_4(x) = 8x^4 - 8x^2 + 1$, $x_{\max} \approx 1.055$, $1$ central hole per face, $2$ lobes per edge;
  - **$d = 6$**: $T_6(x) = 32x^6 - 48x^4 + 18x^2 - 1$, $x_{\max} \approx 1.024$, $2 \times 2 = 4$ holes per face (solid central pillow on top), $3$ lobes per edge;
  - **$d = 8$**: $T_8(x) = 128x^8 - 256x^6 + 160x^4 - 32x^2 + 1$, $x_{\max} \approx 1.014$, $3 \times 3 = 9$ holes per face (central hole on top), $4$ lobes per edge.
- **Exact outward normal**: since $f_d > 0$ outside and $f_d < 0$ inside, the outward unit normal at any point on the surface is the normalized analytical gradient:
  $$\mathbf{n}(x,y,z) = \frac{\nabla f_d}{\|\nabla f_d\|} = \frac{(T_d'(x),\, T_d'(y),\, T_d'(z))}{\sqrt{T_d'(x)^2 + T_d'(y)^2 + T_d'(z)^2}}$$

### 4.2 Surfaces: Isosurface Extraction, Smooth Normals & Rainbow Coloring

`ChmutovSurfaceDemo.hs` turns the implicit equation into a triangle mesh with smooth normals in three steps:

1. **Surface Nets + Newton Projection**: locate every sign-changing voxel cell on $[-b, b]^3$, average its edge zero-crossings, and apply 5 clamped Newton steps:
   $$\mathbf{p} \leftarrow \mathbf{p} - \frac{f_d(\mathbf{p})}{\|\nabla f_d(\mathbf{p})\|^2}\nabla f_d(\mathbf{p})$$
   moving each vertex closer to the level set $f_d(\mathbf{p}) = 0$ and attaching its normalized analytical gradient $\mathbf{n}(\mathbf{p})$.
2. **Consistent Outward Winding**: split each active-edge quad along its shorter diagonal and orient each triangle so $(p_b - p_a) \times (p_c - p_a)$ agrees with the outward vertex normals.
3. **Continuous Z-Height Rainbow Palette**: normalize each vertex's $z$-coordinate to $[0, 1]$ and interpolate across 7 color stops (violet → royal blue → cyan → mint green → warm amber → coral orange → bright red).

### 4.3 Solids: Mesh Import, Shading, Camera, and Multi-Panel Layout

After writing the smooth-normal `.obj` (`v` and `vn`) to a temporary file, a few lines of `MathDraw.Plain` import the solid, apply per-vertex rainbow colors, and render each panel:

**Note. `meshNode` returns a `Scene3D`. Use the `MeshNode` constructor when you need the record itself.**

```haskell
renderChmutovPanel :: Pt3 -> FilePath -> [(Double, Double, Double)] -> Draw Box2D
renderChmutovPanel camPos objPath faceColors = do
  -- 1. Import mesh (preserves analytical smooth normals vn and normalizes to unit bounds)
  rawMesh     <- meshImport defaultMeshImport objPath
  -- 2. Attach per-vertex rainbow RGB colors
  coloredMesh <- meshSetVertexColors faceColors rawMesh
  -- 3. Configure material: white base + 0.26 specular + 32 shininess + Gouraud shading
  let mat = defaultMaterial
        |> withBaseColor white
        |> withSpecular 0.26
        |> withShading Gouraud
        |> (\m -> m { matShininess = 32.0 })
      vp = Viewport 180.0 165.0
      noBorder = defaultTuning { tunPanelBorderWidthPt = 0.0 }
      -- 4. Symmetric 3/4 camera, bright front-top lighting, borderless panel
      viewSpec = (defaultView
        |> withCamera (CameraSpec camPos (0.0, 0.0, 0.0) 24.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (2.2, 2.0, 2.2) 0.58 0.44))
        { viewTuning = Just noBorder }
  -- 5. Render to Box2D (noSilhouette omits dark outlines for a pure glossy look)
  renderScene viewSpec vp (meshNode coloredMesh mat noSilhouette)
```

### 4.4 From temporary meshes to a complete page

`renderPreview` creates `review/` before generating OBJ files for the three degrees. `writeChmutovObj` writes vertices, analytical normals, and faces, and returns colors in triangle-corner order. `buildDemo` imports and renders the three meshes in the same session, lays the boxes side by side with `hcatSep 36.0`, and writes PDF and SVG. `finally` removes the temporary OBJ files when the drawing session ends.

```haskell
buildDemo :: [(Pt3, FilePath, [(Double, Double, Double)])] -> Draw ()
buildDemo specs = do
  panels <- mapM (\(cam, p, cols) -> renderChmutovPanel cam p cols) specs
  let page = hcatSep 36.0 panels
  pdf "review/chmutov_surface_demo.pdf" page
  shipoutSvg "review/chmutov_surface_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  tmpDir <- getTemporaryDirectory
  let objSpecs =
        [ (4, 34, 1.16, (5.2, 5.2, 2.95), tmpDir </> "mathdraw_chmutov_d4.obj")
        , (6, 44, 1.10, (5.2, 5.2, 3.10), tmpDir </> "mathdraw_chmutov_d6.obj")
        , (8, 54, 1.07, (5.2, 5.2, 3.25), tmpDir </> "mathdraw_chmutov_d8.obj")
        ]
      cleanup = mapM_ (\(_, _, _, _, p) -> removeFile p) objSpecs
  loaded <- mapM (\(d, n, b, cam, p) -> do
    cols <- writeChmutovObj p d n b
    return (cam, p, cols)) objSpecs
  res <- runMathDrawDefault (buildDemo loaded) `finally` cleanup
  case res of
    Right () -> putStrLn "Rendered review/chmutov_surface_demo.pdf and .svg"
    Left err -> do
      putStrLn ("ChmutovSurfaceDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
```

See the full [ChmutovSurfaceDemo.hs](../examples/plain/haskell/ChmutovSurfaceDemo.hs).

---

## 5. Where to Go Next

- Build solids directly with built-in parametric surfaces (`meshParamSurface`), revolutions (`meshRevolve`), sweeps (`meshSweep`), and CSG booleans (`meshBool`): see [`docs/PLAIN.md`](PLAIN.md).
- Wrap formula assets onto 3D surfaces (`wrapOnto`), configure visible and hidden outlines (`silBoth`), and lay out orthographic textbook figures: see [`docs/COOKBOOK.md`](COOKBOOK.md).
- Look up every record field and sum-type constructor: see [`docs/PRIMITIVES.md`](PRIMITIVES.md).

### Text and publication

In `MathDraw.Plain`, `assetText (defaultTextSpec { textSizePt = 12 }) black "AV"` transfers only the asset to its parent. Reuse a `shapeText` result for measurement, curves or multiple colors. At natural size, add the lower-left ink offset to the baseline when stamping. The default is 10 bp with standard kerning and ligatures. Missing glyphs fail explicitly. Spaces contribute to advance. Place separate lines on explicit baselines as in the [multiline example](../haskell/test/TextSpec.hs).

`pdf "plot.pdf" panel` prefers embedding and discards the success report. For auditing, use `report <- shipoutPdf "plot.pdf" (PdfSpec PdfRequireEmbedded Nothing) panel`. See [text runs and PDF policy](PRIMITIVES.md#text-runs-and-pdf-policy).
