# Animation & 300-Frame Long-Run Evidence (`lab/evidence/animation.md`)

Date: 2026-12-20  
Work: `16 OrbitMotion` (`lab/demos/OrbitMotion.hs` + `MathDraw.Lab.Animation`)  
Session model: Single `prepareRig` (`TransferToParent preparedResource`), per-frame `C.withScope C.ReleaseAll`, dual `.pdf` + `.svg` shipout.

## 1. Out-of-Order & Repeat Frame Consistency

| Frame Index | Sequential `[0,150,299]` SVG SHA | Out-of-Order `[299,150,0]` SVG SHA | PDF Page Size | Match |
|---|---|---|---|---|
| 0 | `75eeca48ee78` | `75eeca48ee78` | 248 x 218 pts | EXACT |
| 150 | `746699b027d9` | `746699b027d9` | 248 x 218 pts | EXACT |
| 299 | `c3fbb5a6cc65` | `c3fbb5a6cc65` | 248 x 218 pts | EXACT |
| 0 (repeat after 299) | `75eeca48ee78` | `75eeca48ee78` | 248 x 218 pts | EXACT |

## 2. Contract & Resumable Manifest Checks

- `measurePreparedFrame` across representative frames `[0, 150, 299]`: **PASS** (valid non-empty ink bounds).
- Duplicate `FrameUpdate` on `"planet"` in same frame: **PASS** (`LAB_DUPLICATE_NODE_UPDATE`).
- Unknown prepared node `"comet"`: **PASS** (`LAB_UNKNOWN_NODE_NAME`).
- Non-finite `Transform3D` (`NaN`): **PASS** (`LAB_INVALID_TRANSFORM`).
- 12-frame smoke + `manifest.tsv` resume: deleted `frame_004.pdf` and `frame_009.svg` -> reconciled and re-rendered **only 2 frames (`[4, 9]`)**, skipping the 10 intact frames.

## 3. 300-Frame Single-Session Long Run (600 Files: 300 PDF + 300 SVG)

### External OS & Wall-Clock Measurements
- **Total wall time (300 frames, dual PDF+SVG)**: **14.75 s** (mean **49.2 ms/frame**)
- **Per-frame delta distribution**: median **49.0 ms**, p95 **58.0 ms**, min **42.0 ms**, max **76.0 ms**
- **Daemon RSS (`VmRSS`)**: before = **14.4 MB**, after 300 frames = **14.9 MB**, max sampled = **17.1 MB**, OS peak (`VmHWM`) = **17.1 MB**
- **Output footprint**: 300 PDFs = **18643.5 KB** (62.1 KB/frame), 300 SVGs = **296931.4 KB** (989.8 KB/frame)

### Daemon `MATHDRAW_PROFILE=1` Excerpt
```text
profile request_bytes=491 decode_us=9 dispatch_us=20834 export_us=20834
profile entries=9 own_bytes=8026140 shared_bytes=1680 root_pins=0 local_pins=6
profile request_bytes=479 decode_us=11 dispatch_us=44474 export_us=44474
profile entries=3 own_bytes=869292 shared_bytes=1680 root_pins=0 local_pins=0
profile request_bytes=23 decode_us=3 dispatch_us=46 session_us=46
profile entries=3 own_bytes=869292 shared_bytes=1680 root_pins=0 local_pins=0
profile request_bytes=15 decode_us=0 dispatch_us=5 session_us=5
profile entries=3 own_bytes=869292 shared_bytes=1680 root_pins=0 local_pins=0
```

## 4. Supported vs Rebuild-Required Capabilities

- **In-place `NodeUpdate` (zero rebuild)**: absolute rigid `Mat4` pose (`translate3d`, `rotate3d`, `rotateAxis3d`, composed via `Motion`) and whole `MaterialSpec` replacement (unset inherits prepared state).
- **Requires scene rebuild**: non-rigid scaling, topology changes, dynamic curves, and visibility toggling.
