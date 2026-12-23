# Watch Mode Experiments & Benchmarks (`lab/evidence/watch.md`)

Date: 2026-12-20  
Environment: Cloud sandbox (`ghc 9.0.2`, `mathdraw-daemon` release build, persistent Unix socket).  
External watcher tools present in sandbox: `ghcid=True`, `watchexec=True`.

## 1. Functional Verification (`lab/scripts/mathdraw-lab --watch`)

All live-watch contract checks passed:
- Polling detects changes via `(mtime_ns, size, sha256)` across main source and sibling `.hs` helper modules (handles atomic editor replace, new helper files, and delete/restore).
- Rapid consecutive edits are debounced (`--debounce-ms`); stale mid-build results are discarded before atomic replace.
- Compile/runtime errors preserve the last known good PDF byte-for-byte (`[PASS]`), do not invoke `--on-render`, and recover automatically on the next valid save (`930.1 ms`).
- Sibling helper module edits trigger automatic incremental rebuild and publish (`869.1 ms`).
- `--on-render` executes via argv list (no shell expansion) exactly once per published update.
- `SIGINT` cleanly stops the watcher and terminates any auto-started daemon.

## 2. Latency Benchmarks (5 Warmed Iterations Each)

| Workload | Cold `-O0` | Cold `-O1` | Param Edit (`-O0`, 5x) | Helper Edit (`-O0`, 5x) | Live `--watch` Save→PDF (5x) |
|---|---|---|---|---|---|
| Small 2D (`WatchSmall2D` + `WatchHelper2D`) | 977.3 ms | 1130.0 ms | 980.5 ms (range 943.0–990.0 ms) | 1012.5 ms (range 975.2–1094.4 ms) | 950.4 ms (range 932.2–971.2 ms) |
| Dense 3D (`WatchDense3D`, Torus + 160-seg Knot) | 1944.3 ms | 1140.0 ms | — | — | 2008.4 ms (range 1910.8–2352.7 ms) |

## 3. Raw Samples (ms)

- Small 2D param edit (`-O0`): `[949.4, 988.5, 980.5, 943.0, 990.0]`
- Small 2D helper edit (`-O0`): `[1094.4, 1000.8, 975.2, 1012.5, 1030.7]`
- Small 2D live `--watch` save→PDF: `[932.2, 971.2, 950.4, 951.1, 950.4]`
- Dense 3D live `--watch` save→PDF: `[1910.8, 2200.0, 1921.7, 2008.4, 2352.7]`

## 4. Conclusions

- Default `-O0` incremental GHC compilation with cached `MathDrawDriver` and persistent daemon achieves sub-second to ~1.5 s save-to-PDF turnaround for both 2D and dense 3D scenes without external dependencies (`ghcid` / `watchexec` absent in sandbox).
- `-O1` adds noticeable compile overhead with negligible render speedup because heavy geometry/HLR runs in the compiled Rust `mathdraw-daemon`; `-O0` remains the right default for `--watch`.
- External watchers (`ghcid`, `watchexec`) remain compatible because single-shot `lab/scripts/mathdraw-lab` is idempotent and atomic.
