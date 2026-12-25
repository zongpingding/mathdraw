# MathDraw Lab

Experimental high-level Haskell library and CLI built strictly on top of `MathDraw.Core` (zero `MathDraw.Plain` imports, zero modifications to upstream `crates/` or `haskell/`).

## Prerequisites

- GHC (verified with GHC 9.4.7; works with `cabal` locally or via `lab/.ghc-pkg-db/` without `cabal`)
- Built `mathdraw-daemon` binary (`target/release/mathdraw-daemon`, or `MATHDRAW_DAEMON` env var, or `mathdraw daemon` on `PATH`)
- Python 3.10+ (`pdfinfo` / `pdftoppm` for verification scripts)

## Quickstart

### 1. Render Your First Figure (Script Mode)

Run any script or module defining `figure :: Figure` (defaults to `<stem>.pdf` if `-o` is omitted):

```bash
lab/scripts/mathdraw-lab lab/demos/MultiPanelGaussian.hs -o lab/out/gauss.pdf
```

Add `--both` to emit both `.pdf` and `.svg` atomically, or `--preview` to open the rendered output once on success.

### 2. Render Another Target from the Same File

Use `--target <identifier>` to select any top-level `Figure` binding (restricted to safe simple identifiers):

```bash
lab/scripts/mathdraw-lab lab/demos/QuickPlot2D.hs --target envelope -o lab/out/env.svg
lab/scripts/mathdraw-lab lab/demos/StyleReplications.hs --target gauss01Paper -o lab/out/gauss_paper.pdf
```

### 3. Edit Local Helper Modules & Live Refresh (`--watch`)

`mathdraw-lab` automatically adds the source file's directory to GHC's search path so adjacent helper modules work out of the box, and `--watch` tracks both the entry file and local dependencies (including atomic editor save-replace and error recovery without overwriting the last good PDF):

```bash
lab/scripts/mathdraw-lab lab/demos/HelixSection3D.hs --watch -o lab/out/helix.pdf
```

Useful watch options:
- `--poll-ms 120` / `--debounce-ms 120` — polling & coalescing intervals
- `--opt-level 0|1` — GHC optimization level (`-O0` for fast 2D edit loops; `-O1` for dense 3D scenes)
- `--on-render /path/to/hook` — invoked once per successful publish without shell expansion
- `ghcid` remains supported as an external watcher driving single-shot `mathdraw-lab`.

## Verification Suite

Run from the repository root:

```bash
python3 lab/scripts/check_lab.py --smoke   # Fast hygiene + LabSpec + 01/04 + error preservation
python3 lab/scripts/check_lab.py --all     # Full 16-work suite + static checks + watch + negative tests
python3 lab/scripts/check_lab.py --bench   # Compile, shared-split, watch, and 300-frame animation benchmarks
```

## Evidence Index

- `lab/evidence/env.md` — toolchain & sandbox environment snapshot
- `lab/evidence/figures.tsv` — index of all 16 works, commands, assertions, artifacts, and visual status
- `lab/evidence/recipe.md` — Experiment A (`withSplit` vs `RecipeAst` RPC counts)
- `lab/evidence/style.md` — Experiment B (`StyleSpec` Record vs `StyleFunc`) + `Core-Gap-01` (closed in Core RPC v6)
- `lab/evidence/watch.md` — `--watch` cold/hot compile & save-to-PDF benchmarks
- `lab/evidence/animation.md` — 300-frame single-session long run, out-of-order SHA & memory profiling
- `lab/evidence/api.tsv` — symbol-level usage & classification table
- `lab/API_REFERENCE.md` — complete module-by-module API reference manual for all 15 public `MathDraw.Lab.*` modules
- `lab/evidence/decisions.md` — final Group 6 architectural decisions, 6 deletion experiments, and 3 `MathDraw.Plain` comparisons

## Publication Themes & Synthetic Euclidean Geometry

- **`MathDraw.Lab.Theme`**: Two-layer visual styling separating global figure grammar (`FigureTheme`: TikZ stroke ladder, palette, `TypoTeXMath` / `TypoSans`, arrow tips) from composable 2D coordinate shells (`PlotChrome` merged via `<>`). Ships three orthogonal presets: `themeTextbook` (open origin axes, `stealth` arrows, transparent tick numerals, direct LaTeX curve labels), `themeMonograph` (print-first monochrome ink + automatic dash hierarchy), and `themeScientific` (boxed frame, sans-serif, grid, legend).
- **`MathDraw.Lab.Euclid`**: Dedicated 2D synthetic Euclidean geometry DSL over `FigureTheme` (triangle centers, line/circle intersections, cubic Bezier circles/semicircles, `OverlayGroup` in/out circle clipping, right-angle & segment marks, directional LaTeX labels).
- **`MathDraw.Lab.GeometricScene`**: Pure-Haskell declarative 2D geometric constraint solver & automated conjecture finder inspired by Wolfram `GeometricScene` (forward-mode dual numbers, multi-start Levenberg-Marquardt, `RandomInstance`, `GeometricSolveValues`, `GeometricTest`, `FindGeometricConjectures`, `UnconstrainedParameters`, and `GeometricStep`).

```bash
lab/scripts/mathdraw-lab lab/demos/ThemeShowcase.hs -o lab/out/theme_showcase.pdf
lab/scripts/mathdraw-lab lab/demos/EuclidShowcase.hs -o lab/out/euclid_showcase.pdf
lab/scripts/mathdraw-lab lab/demos/AdvancedEuclid.hs -o lab/out/advanced_euclid.pdf
lab/scripts/mathdraw-lab lab/demos/GeometricSceneShowcase.hs -o lab/out/geometric_scene_showcase.pdf
lab/scripts/mathdraw-lab lab/demos/AutoLabelShowcase.hs -o lab/out/auto_label_showcase.pdf
lab/scripts/mathdraw-lab lab/demos/CoaxialPencilsShowcase.hs -o lab/out/coaxial_pencils_showcase.pdf
```

## Text studies

[Typography and region layout](evidence/text-studies.md) provides two runnable demos and six individual checks. [Formula backends](evidence/formula-backends.md) compares LaTeX, Typst and an optional live rtex session. The Lab uses public Core operations and its own Cabal project.
