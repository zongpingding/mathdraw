# MathDraw Lab Architectural Decisions & Evidence (`lab/evidence/decisions.md`)

Date: 2026-12-20  
Scope: End-to-end architectural review across Delivery Groups 1–6 (16 works, 2 competing design experiments, 6 deletion experiments, 3 `MathDraw.Plain` side-by-side comparisons, and release-isolation checks).

> **Evidence Honesty Note**: The 16 demos in `lab/demos/` were authored systematically to exercise Lab capabilities and test invariants. They represent **16 controlled engineering testbeds**, NOT 16 independent organic daily-use choices by human users. Final promotion to `MathDraw.Plain` or a future `Std` layer remains strictly the maintainer's decision after real daily use.

## 1. Delivery Group Status Ledger

| Delivery Group | Auto Checks | Visual Sign-Off | Core Evidence |
|---|---|---|---|
| Group 1: 01–03 & Single-Shot CLI | PASS (`LabSpec` + `check_lab.py --smoke`) | SIGNED OFF (User) | `lab/evidence/env.md`, `lab/evidence/figures.tsv` |
| Group 2: 04–06 & Experiment A | PASS (`op_counter_proxy.py` 1x vs 2x split) | SIGNED OFF (User) | `lab/evidence/recipe.md`, `lab/sandbox/RecipeAst.hs` |
| Group 3: 07–09 & Experiment B | PASS (`LabSpec` 25/25, `HasCallStack`, 3-stage labels) | SIGNED OFF (User + `Core-Gap-01` logged) | `lab/evidence/style.md`, `lab/sandbox/StyleFunc.hs` |
| Group 4: 10–15, Style Replications & `--watch` | PASS (`LabSpec` 38/38, `bench_watch.py`) | SIGNED OFF (User, 8 PDFs) | `lab/evidence/watch.md`, `StyleReplications.hs` |
| Group 5: 16 OrbitMotion & 300-Frame Long Run | PASS (out-of-order exact SHA, 0 handle leak, 14.4 MB peak RSS) | SIGNED OFF (User, 2 PDFs) | `lab/evidence/animation.md`, `bench_anim.py` |
| Group 6: Deletion Review, Plain Compare & Release Isolation | PASS (`check_lab.py --all`, `--bench`, release isolation) | N/A (code/evidence audit) | `lab/evidence/api.tsv`, `lab/evidence/decisions.md`, `lab/README.md` |

## 2. Completed Design Experiments

| Area | Mainline Choice | Retained Counterexample | Evidence |
|---|---|---|---|
| Shared 3D evaluation (Exp. A) | `withSplit` / `withShape` (`Draw` continuation sharing) | `lab/sandbox/RecipeAst.hs` (local AST) | `lab/evidence/recipe.md` |
| Composable styling (Exp. B) | Record `StyleSpec` + `Setting a` + `<>` (`MathDraw.Lab.Style`) | `lab/sandbox/StyleFunc.hs` (`>>>`) | `lab/evidence/style.md` |
| Diagnostics | `HasCallStack` -> `SourceOrigin` (`Internal.Diagnostic`), separate IO/Lab/RPC error reporting | N/A | Group 3 (`LabSpec`) |
| 2D Annotations | 3-stage pipeline: measure (`assetSizePt`) -> pure 8-dir avoidance -> render | N/A | Group 3 (`07`, `09`) |
| Live Watch | Built-in polling watcher (`--watch`) + preserved `ghcid` path | `ghcid` / `watchexec` external drivers | `lab/evidence/watch.md` |

## 3. Six Deletion Experiments (Executed in Isolated Temp Copies)

All six experiments were executed in isolated temporary copies under `/tmp/lab_del_*` without modifying the main working tree, recompiled with `-Wall -Werror`, and verified against live `mathdraw-daemon` PDF+SVG renders.

| ID | Deleted Symbol(s) | Affected Target | Rewrite LOC Delta | SVG SHA Match | Extra Concepts & Error Surface Exposed |
|---|---|---|---|---|---|
| **D1** | `rotateAxis3d` (arbitrary-axis Rodrigues rotation) | `Topology.hs` / `NetStudy.hs` | **+14 LOC** per caller | **EXACT** (`c9de015db19c`) | Exposes column-major 16-element `C.Mat4` layout, unit-axis normalization, zero-axis guard; high risk of transpose bug or `NaN` |
| **D2** | `StyleSpec` / `Setting` / `<>` (`MathDraw.Lab.Style`) | `StyleReplications.hs` (`gauss01Paper`) | **+0 LOC** in 16 demos | **EXACT** (`2177fc236ace`) | Honest finding: the 16 demos called `strokeOf`/`dashedStroke` directly; `StyleSpec` only pays off in multi-layer theme overrides (`ExperimentB`) |
| **D3** | `placeLabels` / `renderPlacedLabels` (3-stage annotation) | `GeometryMarks.hs` | **+2 LOC** (naive fixed offset) | **DIFF** (`69fb488b922c` vs `0b919943500c`) | Naive `(ax+d, ay+d)` loses viewport boundary clamping, obstacle avoidance, and leader lines on mirrored/short-edge/long-formula stress panels |
| **D4** | `withSplit` (shared 3D split continuation) | `ObliqueSection.hs` (2 panels) | **+8 LOC** (+4 LOC/panel) | **EXACT** (`d4722e52a947`) | Exposes `C.withScope`, `C.TransferToParent C.boxResources`, `C.meshSplit`, `C.splitNegative`/`C.splitPositive`; easy to leak scope or duplicate split RPCs |
| **D5** | `hstackSepM` (monadic horizontal layout) | `MultiPanelGaussian.hs` | **+4 LOC** | **EXACT** (`74f250831ad4`) | Exposes per-panel `C.withScope (C.TransferToParent C.boxResources)` and manual `C.strutX` insertion; high boilerplate in multi-panel figures |
| **D6** | `SplitSection`, `cutBy`, `lowerHalf`, `upperHalf`, `negativeHalf`, `positiveHalf` | `Geometry.hs` / `ObliqueSection.hs` | **0 demo LOC** (`Geometry.hs` **-25 LOC**) | **EXACT** (`d4722e52a947`) | Zero callers outside Exp A negative control; non-shared split is an anti-pattern that silently doubles `meshSplit` RPCs |

### Five-Question Assessment on Deletion Candidates

| Candidate | 1. Frequency | 2. Cross-Domain | 3. Orthogonality | 4. Deletion Cost | 5. Signature Stability | Recommendation |
|---|---|---|---|---|---|---|
| `rotateAxis3d` (D1) | Medium (nets, animation, custom 3D) | Yes (3D geometry + animation) | High (pure `Vec3 -> Double -> Mat4`) | High (+14 LOC + transpose/NaN bugs) | High | **Plain 加法候选** |
| `StyleSpec` / `Setting` (D2) | Low in demos, high in themed systems | Yes (2D + 3D styling) | High (`Semigroup` + `Clear`) | Low today (+0 in demos), medium in multi-layer themes | Medium | **Lab 长期保留** |
| `placeLabels` (D3) | Low (1 demo, 3 stress variants) | 2D diagrams only | Medium (coupled to `MeasuredLabel`) | High visually (overlaps/clipping) | Medium | **Lab 长期保留** |
| `withSplit` (D4) | High in 3D CSG (4 demos) | 3D solid modeling | High (continuation + scope handoff) | High (+4 LOC/panel + 2x RPC / leak risk) | High | **Std 候选** |
| `hstackSepM` (D5) | Very high (8 demos with `vstackSepM`) | Universal (all 2D/3D multi-panel) | High (thin `traverse panelScope` + `hcat`) | Medium (+4 LOC/figure + scope leak risk) | High | **Plain 加法候选** |
| `SplitSection` synonyms (D6) | Zero in demos | N/A | Redundant / harmful (non-shared RPC) | Zero (-25 LOC cleanup) | N/A | **合并或删除** |

## 4. Three `MathDraw.Plain` Side-by-Side Comparisons (Read-Only Audit)

Compared against existing upstream `examples/plain/` demos without importing or building `MathDraw.Plain` inside `lab/`:

| Comparison | Upstream `MathDraw.Plain` Demo | Lab Counterpart | Key Structural Differences |
|---|---|---|---|
| **C1: 2D Plot & Shading** | `examples/plain/haskell/Quickstart2DDemo.hs` (249L total / 200L code, `main :: IO ()`, explicit `shipout` + directory/exit plumbing) | `lab/demos/TangentIntegral.hs` (47L total / 36L code, pure `figure :: Figure`, zero IO/socket/shipout boilerplate) | Lab separates mathematical content (`Figure`) from CLI execution/daemon/atomic shipout; Plain demo mixes plotting math with CLI/IO harness (~5.5x more lines). |
| **C2: 3D Normal Section** | `examples/plain/stress/NormalSectionDemo.hs` (239L total / 193L code) | `lab/demos/NormalSection.hs` (113L total / 99L code, includes `figure` + `textbook` + `paper` style variants) | Lab's `paramSurfaceDual` + `surfacePointNormal` (with normalized `Core.Dual` normal) + `tangentPlanePatch` eliminates manual surface mesh/frame plumbing while adding 2 print-ready themes in half the code. |
| **C3: Dodecahedron Net** | `examples/plain/stress/DodecaNetDemo.hs` (408L total / 358L code, includes external process calls + manual hinge math) | `lab/demos/NetStudy.hs` (29L total / 25L code, backed by reusable `MathDraw.Lab.Topology`) | Lab isolates reusable polyhedron-net geometry & hinge folding (`dodecahedronNet`, `unfoldTransforms`, `verifyNetEdges`) into a testable library module (`LabSpec` verifies edge lengths & fold states), leaving the user script concise and declarative. |

## 5. Final API Classification Summary (See `lab/evidence/api.tsv` for Full Table)

- **Plain 加法候选** (thin 2–15 line combinators, zero new conceptual types, directly over Core):
  - `panelScope`, `hstackSepM` / `vstackSepM` / `hstackM` / `vstackM`, `strokeOf` / `dashedStroke`, `rotateAxis3d`
- **Std 候选** (reused across >= 3 independent scenes, stable signature, high deletion cost, clear error semantics):
  - `withSplit` / `withShape`, `Transform3D` (`translate3d` / `rotate3d` / `Semigroup`), `labError` (`HasCallStack` origin)
- **Lab 长期保留** (high daily value, domain-specific or still gathering real-user feedback):
  - `Calculus` (`plotWith` / `addShadedIntegral`), `Style` (`StyleSpec` / `Setting`), `Annotation` (`placeLabels`), `Geometry` (`scene3d` / `render3d` / `decal3d`), `VectorFields`, `Surfaces`, `Animation` (`prepareRig` / `Timeline` / `Motion`)
- **Sandbox / 独立扩展候选** (specialized or competing routes):
  - `Topology` (`dodecahedronNet`, `torusKnotCurve`), `lab/sandbox/RecipeAst.hs`, `lab/sandbox/StyleFunc.hs`
- **合并或删除** (zero callers / redundant or anti-pattern):
  - `SplitSection`, `cutBy`, `lowerHalf`, `upperHalf`, `negativeHalf`, `positiveHalf` (move to `lab/sandbox/` only as Exp A negative control, remove from public `MathDraw.Lab`), `hstackSep` / `vstackSep` (unexport; keep internal to `Layout.hs`)

*(Per plan rules, this round does NOT modify `MathDraw.Plain`, create `Std`, or alter `Core`.)*

## 6. Upstream Core Gaps Observed in Lab Usage

### Core-Gap-01 · Stroke joins, caps and miter limits · Closed in Core RPC v6

The findings below describe the v5 baseline.
- **Observed in**: Group 3 visual sign-off (`09_geometry_marks.pdf` acute polygonal corners rendered with rounded joins).
- **Root cause verified in upstream repo (read-only audit, untouched by `lab/`)**:
  - `crates/mathdraw-core/src/geometry/types.rs` (`StrokeStyle`) and `haskell/src/MathDraw/Core/Types.hs` (`StrokeStyle`) expose only `color`, `width_pt` (`strokeWidth`), and `dash_pt` (`strokeDash`).
  - `crates/mathdraw-export/src/pdf/drawing.rs` (`apply_stroke_style`, curve emitter) and `crates/mathdraw-export/src/pdf/overlay.rs` (`apply_pdf_stroke`) hardcode `LineCapStyle::RoundCap` and `LineJoinStyle::RoundJoin`.
  - `crates/mathdraw-export/src/svg/mod.rs` (`stroke_attrs`), `crates/mathdraw-export/src/svg/overlay.rs`, and `crates/mathdraw-core/src/primitives/path2d.rs` hardcode `stroke-linecap="round" stroke-linejoin="round"`.
- **Recommended upstream fix**: Add optional `line_join` (`Miter | Round | Bevel`, default `Round`), `line_cap` (`Butt | Round | Square`, default `Round`), and `miter_limit` (default `4.0`–`10.0` to clamp extreme acute spikes) to `StrokeStyle` across `mathdraw-core`, `mathdraw-daemon` protocol, `mathdraw-export` (PDF + SVG), and `MathDraw.Core.Types`.
- **Lab posture**: Do not add a dead/no-op field to `MathDraw.Lab.Style` until `Core` supports it; wire it straight through once upstream lands.

## 7. Maintainer Daily-Use Feedback (Open Slots)

- **Most ergonomic APIs in real daily figures**: *[Reserved for maintainer input]*
- **Most awkward line / friction point in real daily figures**: *[Reserved for maintainer input]*
- **Final Plain / Std / Delete sign-off**: *[Reserved for maintainer input]*

### Core-Gap-01 follow-up · Core RPC v6

The audit above describes the v5 baseline. The new wire fields are required. Lab's `strokeOf` and `dashedStroke` retain round joins, round caps and a miter limit of 4. `StyleSpec` now resolves `stLineJoin`, `stLineCap` and `stMiterLimit` through the ordinary theme and override rules. GeometryMarks explicitly uses miter joins and limit 20 on its closed triangles. The same path now has independent fill and stroke opacity in PDF.

All twelve sheets passed user review on 2026-12-20, including the six stress sheets and the Lab comparison, alpha, asset and prepared-frame proofs. Core-Gap-01 is closed. The approved Haskell Core interface is frozen again. See the [implementation report](../../docs/STROKE_IMPLEMENTATION_REPORT.md) and [comparison script](../../scripts/check_stroke_exports.py).
