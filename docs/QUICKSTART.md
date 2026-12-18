# MathDraw Quickstart Guide (`QUICKSTART`)

> 中文版本：[`QUICKSTART.zh-CN.md`](QUICKSTART.zh-CN.md)

This guide is written for **first-time MathDraw users**. Following a progressive **2D (Points → Lines & Clipped Fills) → 3D (Surfaces → Solids)** path, it shows how to navigate the documentation, compile and run your first drawings, and build publication-grade vector math graphics.

---

## 1. How to Choose and Read the Documentation

MathDraw follows a TeX-inspired layered design: for everyday drawing you only need a single import (`import MathDraw.Plain`). The documentation is split by task—pick the document that matches what you need:

| Your Goal | Which Document to Open |
| --- | --- |
| First-time setup and end-to-end 2D / 3D walkthroughs | This guide (`docs/QUICKSTART.md`) |
| Everyday drawing helpers, canonical defaults (`default*`), pipe modifiers (`with*`), and 3D vector/matrix math | [`docs/PLAIN.md`](PLAIN.md) |
| Textbook/paper diagram idioms and gotchas (orthographic cameras, centered labels, oblique planes, winding) | [`docs/COOKBOOK.md`](COOKBOOK.md) |
| Low-level irreducible primitives, **complete record field lists**, and **all enum constructors** | [`docs/PRIMITIVES.md`](PRIMITIVES.md) |
| Symbolic computation via Giac CAS or protocol details | [`docs/CAS_ADAPTER.md`](CAS_ADAPTER.md) |
| Rust kernel, hidden-line removal (HLR), and exporter internals | [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) |

### 1.1 How to Read Function Signatures & Parameter Docs

In Haskell type signatures, `->` separates each input parameter, and the **last type is the return value**. For example, in `PLAIN.md`:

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

### 1.2 How to Discover All Available Options (Constructors & Record Fields)

When you see a parameter type such as `ShadingMode`, `PathCmd`, or `MaterialSpec` and want to know **every valid option it accepts**, search for its `data` declaration in [`PRIMITIVES.md`](PRIMITIVES.md) (or `haskell/src/MathDraw/Core/Types.hs`):

- **Sum types (enums)**: each capitalized name separated by `|` is a valid **constructor**:
  ```haskell
  data ShadingMode = Faceted | Gouraud | Cel
  data PathCmd
    = MoveTo Pt2
    | LineTo Pt2
    | CubicTo Pt2 Pt2 Pt2
    | QuadTo Pt2 Pt2
    | ArcTo Double Double Double Bool Bool Pt2
    | ClosePath
  ```
  From this declaration you immediately know `withShading` accepts `Faceted`, `Gouraud`, or `Cel`, and 2D paths are built from `MoveTo`, `LineTo`, `CubicTo`, `ClosePath`, etc.
- **Record types**: the `{ ... }` block lists every field and its type. Rather than filling out every field by hand, start from a `default*` helper in `PLAIN` (`defaultMaterial`, `defaultView`, `defaultTuning`) and override only the fields you need using record update syntax:
  ```haskell
  let noBorder = defaultTuning { tunPanelBorderWidthPt = 0.0 }
      glossy   = defaultMaterial { matShininess = 32.0 }
  ```

---

## 2. Compiling & Running (Assuming `mathdraw` CLI Tools Are Installed)

MathDraw runs as a **background geometry daemon + Haskell client**: the daemon executes geometry, hidden-line removal, and PDF/SVG/GLB export, while your Haskell program describes the scene over a Unix socket.

### Step 1: Verify your installation

```bash
mathdraw --check
# If you also plan to render LaTeX (with dvisvgm) or Typst formulas:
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

Replace `Main.hs` with either example below (or add a new `executable` stanza to the `.cabal` file) and run `cabal run --offline` again to produce `.pdf` and `.svg` outputs.

> If you are working inside the MathDraw source repository itself, drop your `.hs` file into `examples/plain/haskell/`, append an `executable` stanza to `examples/plain/haskell/mathdraw-examples.cabal`, and run `cabal run <executable-name>`.

---

## 3. Part 1: 2D Graphics (Points → Lines & Clipped Region Fills)

In Part 1 we build a complete 2D mathematical figure in pure `MathDraw.Plain` covering **grids, axis arrowheads, styled point markers and text labels, straight lines, explicit functions, high-frequency oscillations, parametric ellipses, numerical intersection finding**, and **native vector clip-path hatching**.

![2D Quickstart Preview](assets/quickstart_2d.png)

### 3.1 Canvas & Coordinate Mapping

MathDraw's 2D overlay layer (`Overlay2DLayer`) uses PostScript points (`pt`) with `(0, 0)` at the bottom-left, `+X` right, and `+Y` up. We map the mathematical domain $[-8, 8]^2$ linearly onto a $360\,\text{pt} \times 360\,\text{pt}$ square viewport:

```haskell
canvasSize :: Double
canvasSize = 360.0

scalePt :: Double
scalePt = canvasSize / 16.0

toPt :: Pt2 -> Pt2
toPt (x, y) = ((x + 8.0) * scalePt, (y + 8.0) * scalePt)
```

With `toPt`, every curve and marker can be computed in mathematical coordinates and converted to `PathCmd` at the very end:

```haskell
polylineCmds :: [Pt2] -> [PathCmd]
polylineCmds []       = []
polylineCmds (p : ps) = MoveTo (toPt p) : map (LineTo . toPt) ps

polygonCmds :: [Pt2] -> [PathCmd]
polygonCmds [] = []
polygonCmds ps = polylineCmds ps ++ [ClosePath]

strokePath :: Color -> Double -> [Pt2] -> Path2DItem
strokePath col w pts = Path2DItem (polylineCmds pts) Nothing (Just (strokeSolid col w))

fillPolygon :: Color -> [Pt2] -> Path2DItem
fillPolygon col pts = Path2DItem (polygonCmds pts) (Just col) Nothing
```

### 3.2 Points: Markers, Transparency, and Labels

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

Text annotations use the zero-dependency built-in font helper `assetText` and are placed via `StampedAsset2D`:

```haskell
aO  <- assetText defaultTextSpec "O = (0, 0)"       9.5 black
aA1 <- assetText defaultTextSpec "A1 = (-4cm, 4em)" 9.5 redCol
aA2 <- assetText defaultTextSpec "A2 = (-4cm, 4cm)" 9.5 blueCol
```

> **Tip (LaTeX / Typst formulas)**: If you have LaTeX (with `dvisvgm`) or Typst installed, swap `assetText defaultTextSpec "p1" 9.0 black` for `assetTex defaultTexSpec "$p_1$"` or `assetTypst defaultTypstSpec "$p_1$"` to render italic math subscripts directly.

### 3.3 Lines & Curves: Explicit, Parametric, and Numerical Intersections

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

### 3.4 Clipped Hatch Regions (`Overlay2DLayer`)

The first field of `Overlay2DLayer` (`overlayClip :: Maybe [PathCmd]`) provides native vector clipping:
- **Right black 45° diagonal hatch**: build a closed polygon from $y = xe^{-x}$ on $[2, 8]$ and the $x$-axis as `overlayClip`, then stroke parallel $+45^\circ$ lines inside the layer.
- **Left orange crosshatch**: build a closed polygon from $y = 3\sin(1/x)$ on $[-6, -2]$ and the $x$-axis as `overlayClip`, then stroke both $+45^\circ$ and $-45^\circ$ orange lines inside the layer.

Compose the layers in z-order with `mconcat` (`baseLayer` → `expHatchLayer` → `sinHatchLayer` → `topLayer`), set `tunPanelBorderWidthPt = 0.0` to remove the outer frame, and call `renderScene` + `shipoutPdf`/`shipoutSvg`.

> Full runnable source: [`examples/plain/haskell/Quickstart2DDemo.hs`](../examples/plain/haskell/Quickstart2DDemo.hs).

---

## 4. Part 2: 3D Graphics (Surfaces → Solids: Chmutov Algebraic Surfaces)

In Part 2 we replicate the classic **three-panel Chmutov algebraic surfaces ($d = 4, 6, 8$)**, moving from an implicit mathematical surface with analytical normals to glossy Gouraud-shaded 3D solids arranged side by side.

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

`ChmutovSurfaceDemo.hs` turns the implicit equation into a smooth, watertight triangle mesh in three steps:

1. **Surface Nets + Newton Projection**: locate every sign-changing voxel cell on $[-b, b]^3$, average its edge zero-crossings, and apply 5 clamped Newton steps:
   $$\mathbf{p} \leftarrow \mathbf{p} - \frac{f_d(\mathbf{p})}{\|\nabla f_d(\mathbf{p})\|^2}\nabla f_d(\mathbf{p})$$
   snapping every vertex onto $f_d(\mathbf{p}) = 0$ and attaching its exact unit gradient normal $\mathbf{n}(\mathbf{p})$.
2. **Consistent Outward Winding**: split each active-edge quad along its shorter diagonal and orient each triangle so $(p_b - p_a) \times (p_c - p_a)$ agrees with the outward vertex normals.
3. **Continuous Z-Height Rainbow Palette**: normalize each vertex's $z$-coordinate to $[0, 1]$ and interpolate across 7 color stops (violet → royal blue → cyan → mint green → warm amber → coral orange → bright red).

### 4.3 Solids: Mesh Import, Shading, Camera, and Multi-Panel Layout

After writing the smooth-normal `.obj` (`v` and `vn`) to a temporary file, a few lines of `MathDraw.Plain` import the solid, apply per-vertex rainbow colors, and render each panel:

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

Finally, compose all three `Box2D` panels horizontally with `hcatSep 36.0` and export:

```haskell
let page = hcatSep 36.0 panels
shipoutPdf "review/chmutov_surface_demo.pdf" Nothing page
shipoutSvg "review/chmutov_surface_demo.svg" page
```

> Full runnable source: [`examples/plain/haskell/ChmutovSurfaceDemo.hs`](../examples/plain/haskell/ChmutovSurfaceDemo.hs).

---

## 5. Where to Go Next

- Build solids directly with built-in parametric surfaces (`meshParamSurface`), revolutions (`meshRevolve`), sweeps (`meshSweep`), and CSG booleans (`meshBool`): see [`docs/PLAIN.md`](PLAIN.md).
- Wrap LaTeX formulas onto 3D surfaces (`wrapTex`), draw hidden-line dashed space curves (`silBoth`), and lay out orthographic textbook figures: see [`docs/COOKBOOK.md`](COOKBOOK.md).
- Look up every record field and sum-type constructor: see [`docs/PRIMITIVES.md`](PRIMITIVES.md).
