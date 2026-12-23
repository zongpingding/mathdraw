# Experiment B: Record vs Function Style Comparison (`lab/evidence/style.md`)

Date: 2026-12-20  
Candidates compared:
- **Candidate A (`lab/sandbox/StyleRecord.hs` / `MathDraw.Lab.Style`)**: Composable Record `StyleSpec` with three-state `Setting a = Inherit | Clear | Set a`, merged via `Semigroup`/`Monoid` (`<>`).
- **Candidate B (`lab/sandbox/StyleFunc.hs`)**: Endomorphism `type StyleMod = StyleSpec -> StyleSpec`, composed left-to-right via `Control.Arrow.(>>>)` (never `<>` on raw functions).

## 1. Algebraic Laws & Semantic Verification (`ExperimentB test`)

All 9 algebraic and validation assertions passed:
- `Setting a` Monoid identity (`mempty <> x == x == x <> mempty`) across all states (`Inherit`, `Clear`, `Set`).
- `Setting a` Semigroup associativity (`(a <> b) <> c == a <> (b <> c)`) across all 64 state triples.
- Merge order `Theme <> Group <> Object <> Local`: `Clear` (`noFill`, `noStroke`, `solidLine`) explicitly blocks fallback to theme; `Clear <> Set b` restores `Set b`.
- Opacity policy: **final override** (`0.8` theme + `0.4` local -> `0.4`, never double-multiplied to `0.32`).
- Validation: rejects non-finite values, sRGB/opacity outside `[0, 1]`, and non-positive stroke widths.
- Required 3D material safety: `resolveMaterial3D` explicitly rejects `noFill` (`Clear`) with `LAB_INVALID_STYLE` instead of silently turning it into a transparent solid.
- Candidate A (`<>`) and Candidate B (`>>>`) resolve to identical `ResolvedStyle` values.

## 2. Cross-Work Render Equivalence (Works 01, 04, 07)

| Work | SVG SHA-256 (Record) | SVG SHA-256 (Func) | Exact SVG Match | PDF Notes |
|---|---|---|---|---|
| 01 (`MultiPanelGaussian`) | `aa3fc52503cf` | `aa3fc52503cf` | YES | Byte-identical except PDF timestamp metadata |
| 04 (`HelixSection3D`, 3D alpha) | `cba4b7e10419` | `cba4b7e10419` | YES | Byte-identical PDF (`480df448be55`) |
| 07 (`TangentIntegral`) | `3e29f25bac3f` | `3e29f25bac3f` | YES | Byte-identical PDF (`f5a6dce49f28`) |

## 3. Ergonomics & Decision

| Dimension | Candidate A (`Record` + `<>`) | Candidate B (`Func` + `>>>`) |
|---|---|---|
| Inspectability & debugging | First-class data value (`Show`, `Eq`, diffable) | Opaque function; must apply to `mempty` to inspect |
| Theme / group layering | Natural `theme <> group <> local` | Requires wrapping in `applyMod` |
| Type error clarity | Concrete `StyleSpec` mismatch | Higher-order function type mismatch (`StyleSpec -> StyleSpec`) |
| Pipeline fit | Explicit `style glass` or `addCurveStyled glass` | Direct `ball |> paintGlass` |

- **Mainline choice**: Adopt **Candidate A (`Record` + `Setting a` + `<>`)** in `MathDraw.Lab.Style` as the default Lab style representation because it is inspectable, directly supports theme/group/local merging and `Clear` validation, and produces clearer GHC type errors for everyday users.
- **Retained counterexample**: `lab/sandbox/StyleFunc.hs` and `lab/sandbox/ExperimentB.hs` remain runnable in `lab/sandbox/`.

## 4. Upstream Core Gap Identified During Visual Sign-Off (Group 3)

- **Missing stroke join / cap / miter-limit controls in `MathDraw.Core`**:
  - Observed during visual inspection of `09_geometry_marks.pdf` (sharp acute corners rendered with rounded caps/joins).
  - Verified in `crates/mathdraw-core/src/geometry/types.rs` (`StrokeStyle`) and `haskell/src/MathDraw/Core/Types.hs` (`StrokeStyle`): only `color`, `width_pt`/`strokeWidth`, and `dash_pt`/`strokeDash` exist in the protocol.
  - Verified in `crates/mathdraw-export/src/pdf/drawing.rs` (`apply_stroke_style`, curve strokes), `crates/mathdraw-export/src/pdf/overlay.rs` (`apply_pdf_stroke`), `crates/mathdraw-export/src/svg/mod.rs` (`stroke_attrs`), `crates/mathdraw-export/src/svg/overlay.rs`, and `crates/mathdraw-core/src/primitives/path2d.rs`: all stroke emitters hardcode `RoundCap` / `RoundJoin` (`stroke-linecap="round" stroke-linejoin="round"`).
  - **Lab decision**: Do not add a no-op `lineJoin`/`lineCap` field to `MathDraw.Lab.Style` while `Core` cannot render it; track it in `lab/evidence/decisions.md` as an upstream `Core` enhancement (`line_join`, `line_cap`, `miter_limit` with default `Round` for backward compatibility).

### Core RPC v6 verification

The missing fields described above were a v5 limitation. `StyleSpec` now passes `stLineJoin`, `stLineCap` and `stMiterLimit` to Core. [LabSpec](../test/LabSpec.hs) covers inheritance, local overrides, clearing back to the base pen, and rejection of a limit below one. [GeometryMarks](../demos/GeometryMarks.hs) selects miter joins with limit 20. The PDF baseline used 0.1 for both alpha values. The intermediate and final versions have 0.1 fill and 1.0 stroke on identical triangle coordinates. All twelve sheets passed visual review, including stress figure 14. Core-Gap-01 is closed. [Stroke export checks](../../scripts/audits/check_stroke_exports.py)
