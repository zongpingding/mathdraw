# 复核阶段的验收命令与实际运行数

本页计数来自复核阶段归档日志。后续的维护者验收和冻结结论见[复核记录](README.md#冻结结论)。Core RPC 4 与 2400 帧长序列的运行证据见[动画压测报告](../ANIMATION_STRESS_REPORT.md)。

每项日志首行为命令，末尾含墙钟时间、进程峰值 RSS 和退出码。Rust 数字按非零测试目标的执行顺序排列，重复运行分别列示。空二进制及文档测试不计入总数。

| 日志 | 命令 | Rust 通过数 | 退出码 |
|---|---|---|---:|
| fmtend | `cargo fmt --all -- --check` | — | 0 |
| clend | `cargo clippy --workspace --all-targets --locked -- -D warnings` | — | 0 |
| debugend | `cargo test --workspace --locked` | 4 + 13 + 63 + 3 + 13 + 8 + 7 + 4 + 4 + 4 + 3 + 2 + 12 + 26 + 28 + 3 + 3 + 1 + 15 | 0 |
| releaseend | `cargo test --release --workspace --locked` | 4 + 13 + 63 + 3 + 13 + 8 + 7 + 4 + 4 + 4 + 3 + 2 + 12 + 26 + 28 + 3 + 3 + 1 + 15 | 0 |
| buildend | `cargo build --release --workspace --locked` | — | 0 |
| cabalfinal | `cabal test mathdraw-test` | — | 0 |
| hyend | `python3 scripts/check_hygiene.py` | — | 0 |
| fixedtests | `cargo test --locked -p mathdraw-core --test finalization_contract` | 8 | 0 |
| recheckaudit | `cargo test --locked -p mathdraw-core --test kernel_audit_repro` | 7 | 0 |
| recheckprobes | `cargo test --locked -p mathdraw-core --test kernel_refactor_probes` | 3 | 0 |
| recheckinvariants | `cargo test --locked -p mathdraw-core --test mesh_invariants --test boundaries --test visibility --test audit_regression` | 3 + 13 + 2 + 26 | 0 |
| recheckadapter | `cargo test --locked -p mathdraw-cas-worker --test adapter` | 13 | 0 |
| recheckdaemon | `cargo test --locked -p mathdraw-daemon` | 28 | 0 |
| recheckexport | `cargo test --locked -p mathdraw-export --test export_regression` | 15 | 0 |
| samplefinal | `python3 scripts/build_all_demos.py --filter SurfaceSplitDemo --test` | 4 + 13 + 63 + 3 + 13 + 8 + 7 + 4 + 4 + 4 + 3 + 2 + 12 + 26 + 28 + 3 + 3 + 1 + 15 | 0 |
| demosfinal | `python3 scripts/build_all_demos.py --test` | 4 + 13 + 63 + 3 + 13 + 8 + 7 + 4 + 4 + 4 + 3 + 2 + 12 + 26 + 28 + 3 + 3 + 1 + 15 | 0 |
| primitive | `cargo run --release --locked -p mathdraw-core --example primitive_bench` | — | 0 |
| strictend | `env MATHDRAW_CAS_WORKER=/home/zpd/Code/vector-math-draw/target/release/mathdraw-cas-worker target/release/mathdraw --check --strict --cas-adapter /home/zpd/Code/vector-math-draw/examples/cas/cas_adapter.py` | — | 0 |
| package | `python3 scripts/package_release.py` | — | 0 |
| installed | `python3 scripts/test_release.py` | — | 0 |
| smoke | `python3 -u -B scripts/run_stress.py --format pdf` | — | 0 |
| full | `python3 -u -B scripts/run_stress.py --format pdf --full` | — | 0 |
| reviewbuild2 | `ghc -Wall -package-db /home/zpd/.cabal/store/ghc-9.6.7/package.db -package network -ihaskell/src -outputdir target/final/ghc -o target/final/boundary-review perf/finalization/BoundaryReview.hs` | — | 0 |
| extra | `bash perf/finalization/render.sh` | — | 0 |
| mergefinal | `python3 -B perf/finalization/merge.py` | — | 0 |
| benchend | `cargo build --release --locked -p mathdraw-core --example primitive_bench --example kernel_bench` | — | 0 |
| profile | `env MATHDRAW_PROFILE=1 target/release/examples/kernel_bench` | — | 0 |
| harden2 | `env MATHDRAW_PROFILE=1 cargo test --locked -p mathdraw-core --lib --test kernel_refactor_probes -- --nocapture --test-threads=1` | 63 + 3 | 0 |
| stages | `env STAGE_TARGET=target/final/instrument python3 perf/finalization/stages.py` | — | 0 |

两个 workspace 各 216 项，失败、忽略和过滤均为 0。Haskell 为 1 个 Cabal 套件，实时 daemon 断言另见 samplefinal 与 demosfinal。压力测试两个批次分别为 27 与 31 项，独立的出版底图和校样另计。

## 工作区测试目标

| 目标 | Debug | Release |
|---|---:|---:|
| mathdraw-cas-worker unittests src/lib.rs | 4 | 4 |
| mathdraw-cas-worker tests/adapter.rs | 13 | 13 |
| mathdraw-core unittests src/lib.rs | 63 | 63 |
| mathdraw-core tests/audit_regression.rs | 3 | 3 |
| mathdraw-core tests/boundaries.rs | 13 | 13 |
| mathdraw-core tests/finalization_contract.rs | 8 | 8 |
| mathdraw-core tests/kernel_audit_repro.rs | 7 | 7 |
| mathdraw-core tests/kernel_finalization_batch_a.rs | 4 | 4 |
| mathdraw-core tests/kernel_finalization_batch_b.rs | 4 | 4 |
| mathdraw-core tests/kernel_finalization_batch_c.rs | 4 | 4 |
| mathdraw-core tests/kernel_refactor_probes.rs | 3 | 3 |
| mathdraw-core tests/mesh_invariants.rs | 2 | 2 |
| mathdraw-core tests/region2.rs | 12 | 12 |
| mathdraw-core tests/visibility.rs | 26 | 26 |
| mathdraw-daemon unittests src/main.rs | 28 | 28 |
| mathdraw-examples tests/implicit_surface.rs | 3 | 3 |
| mathdraw-examples tests/polyline_contacts.rs | 3 | 3 |
| mathdraw-export unittests src/lib.rs | 1 | 1 |
| mathdraw-export tests/export_regression.rs | 15 | 15 |
