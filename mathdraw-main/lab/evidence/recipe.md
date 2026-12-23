# Experiment A: Shared 3D Evaluation (`lab/evidence/recipe.md`)

Date: 2026-12-20  
Works compared: Work 04 (`HelixSection3D`, 2 views sharing 1 helix sweep + 1 cylinder split) and Work 05 (`ObliqueSection`, 1 view sharing 1 sphere split).  
Measurement tools: `MATHDRAW_PROFILE=1` on both daemon and client + test-only `lab/scripts/op_counter_proxy.py` (counts MessagePack `"op"` tags without logging payloads or modifying production protocol).

## 1. Empirical Results

### Work 04 (`HelixSection3D`, 2 views, identical inputs/camera/materials)

| Path | `RegisterPrimitive` | `Sweep` | `Split` | `RenderWith` | Wire Bytes | Cold Wall (ms) | Warm Wall (ms) | SVG `geom` | SVG SHA-256 (12) | PDF SHA-256 (12) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `repeated` (negative control) | 4 | 2 | 4 | 2 | 25,080 | 197.64 | 43.79 | 24,085 | `64b905ecd993` | `5f43493b3277` |
| `shared-draw` (`withShape` + `withSplit`) | 1 | 1 | 1 | 2 | 14,721 | 197.07 | 40.96 | 24,085 | `64b905ecd993` | `5f43493b3277` |
| `local-ast` (`RecipeAst`) | 1 | 1 | 1 | 2 | 14,669 | 195.91 | 39.71 | 24,085 | `64b905ecd993` | `5f43493b3277` |

### Work 05 (`ObliqueSection`, 1 view, identical inputs/camera/materials)

| Path | `RegisterPrimitive` | `Split` | `RenderWith` | Wire Bytes | Cold Wall (ms) | Warm Wall (ms) | SVG `geom` | SVG SHA-256 (12) | PDF SHA-256 (12) |
|---|---:|---:|---:|---:|---:|---:|---:|---|---|
| `repeated` (negative control) | 2 | 2 | 1 | 2,601 | 28.06 | 9.68 | 3,490 | `666340b9f539` | `75f8fcf99ce1` |
| `shared-draw` (`withSplit`) | 1 | 1 | 1 | 2,377 | 27.95 | 9.24 | 3,490 | `666340b9f539` | `75f8fcf99ce1` |
| `local-ast` (`RecipeAst`) | 1 | 1 | 1 | 2,373 | 28.65 | 9.27 | 3,490 | `666340b9f539` | `75f8fcf99ce1` |

## 2. Qualitative & Engineering Comparison

| Dimension | `repeated` (Neg. Control) | `shared-draw` (`withSplit` / `withShape`) | `local-ast` (`RecipeAst`) |
|---|---|---|---|
| Implementation footprint | ~15 LOC | ~20 LOC | ~155 LOC (AST + `ValKind` + validator + table eval) |
| Adding a new Core operator | 1 function | 1 function | New `AstNode` constructor + `validateGraph` branch + `evalGraphDry` + `evalOne` |
| Type safety | Compile-time Haskell | Compile-time Haskell | Partial runtime (`ValKind` / `lookup` table) |
| Error localization | `HasCallStack` at call site | `HasCallStack` at call site | NodeId-based validation error |
| Cross-session safety | Fresh `Draw` per session | Fresh `Draw` per session | Fresh local table per `evalGraphDraw` (no global cache) |
| Output fidelity | Identical SHA-256 | Identical SHA-256 | Identical SHA-256 |

## 3. Decision

- **Mainline choice**: Retain **`shared-draw` (`withSplit` / `withShape`)** in `MathDraw.Lab.Geometry`.
- **Rationale**:
  1. Both `shared-draw` and `local-ast` achieve the exact optimal RPC count (`Split = 1`, `RegisterPrimitive = 1`, `Sweep = 1`) and cut wire traffic on Work 04 by **41.3%** (`25,080` -> `14,721` bytes) compared to the repeated negative control.
  2. Cold and warm wall-clock latencies are virtually indistinguishable (`197.07 ms` vs `195.91 ms` cold; `40.96 ms` vs `39.71 ms` warm) because `mathdraw-daemon` handles heavy geometry caching internally.
  3. `local-ast` introduces a parallel AST/validator layer (~8× implementation size) with runtime table lookups and high friction whenever adding new Core operators (booleans, wraps, curves, overlays), without delivering measurable runtime or ergonomics benefits over `withSplit`.
- **Retained counterexamples**: `lab/sandbox/RecipeAst.hs` and `lab/sandbox/ExperimentA.hs` remain runnable for future regression/re-evaluation; `cutBy`/`lowerHalf`/`upperHalf` remain clearly marked as non-shared negative-control helpers.
