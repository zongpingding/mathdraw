# 四块薄球壳的超时与画序

## 输入与基线

后端基线为 `d99389870679ed125e11f6da73a0b2e361f3ff10`。输入取自 `74c3c7d952639b2dfd5b390ae3a22a1859fbb48e` 新增的 [原始 Haskell 示例](../cad_cae/experiment/LuadrawSphericalRegionsShellDemo.hs)。场景把同心双球的差集与四个径向锥体分别求交，得到四块完整球壳。这个版本的 Haskell 示例没有按赤道预切分。直接把同一可执行程序连接不同 Rust daemon，可以保持输入、相机和绘制参数一致。

## 结果

| 后端 | 构建 | 程序冷执行 | 二维画序 | 渲染 | 阶段日志 |
| --- | --- | ---: | ---: | ---: | --- |
| d993898 | Debug | 35 秒内未完成 | — | — | [原始](logs/baseline-debug.log)、[插桩](logs/trace-debug.log) |
| d993898 加计时插桩 | Release | 约 36.5 秒 | 34,928 ms | 35,707 ms | [插桩](logs/trace-release.log) |
| 74c3c7d | Release | 约 2.47 秒 | 1,094 ms | 1,638 ms | [当前](logs/current-release.log) |
| d993898 加面级排序原型 | Release | 约 1.00 秒 | 115 ms | 243 ms | [原型](logs/trial-release.log) |
| d993898 加面级排序原型 | Debug | 35 秒内完成 | 1,756 ms | 3,742 ms | [原型](logs/trial-debug.log) |

程序冷执行包含 Haskell 程序启动、几何、渲染和 PDF/SVG 输出。daemon 已启动，编译时间另算。上述整段时间来自原先的终端测量，归档日志记录阶段计时。35 秒是原先计时脚本的超时设置。Release 原型缓存命中后的完整程序约 92–122 ms，计时含文件导出。机器为 Intel i3-10110U，2 核 4 线程。

- 基线中网格级 Tarjan SCC 为 `[3, 2, 1, 0]`。各球壳同时包含前壁和后壁，所以同对网格在不同区域可能有相反的遮挡关系。
- `split_component` 对组内投影三角形调用 `split_face`。Release 插桩中遮罩约 88 ms，`split_layers` 的二维差集与交集约 34,186 ms，余区三角化和属性恢复约 637 ms。二维布尔是这次超时的主要成本。
- 面级原型在相同视角检查了 13,838 个投影面。没有发现非平凡面级 SCC 或在重叠区域中交换深度的面。原型按面依赖排名分桶，绕过了这批不需要精确二维切分的面。四块壳的三维几何仍约 671 ms。
- 原型的排名分桶会改变透明组边界，出图可见接缝差异。真实交叉、其他相机和分组语义需要额外验证。建议把精确切分限制在确认存在面内深度交叉或面级循环的局部，沿用现有透明组和隐藏线规则。

可从 [基线 PDF](outputs/trace.pdf)、[74c3c7d PDF](outputs/current.pdf) 和 [原型 PDF](outputs/trial.pdf) 对照。对应 SVG 可用 `gzip -dc` 解压。后续三维布尔耗时与直边变弯实验见 [CAD/CAE 调研](../cad_cae/REPORT.md)。

## 复现

从仓库根执行，依赖 Rust/Cargo、GHC、Cabal、Giac、Python 3 和本地 Unix socket。所有示例运行使用同一个 Haskell 可执行文件。以下命令用 Git 归档准备两份独立的历史 Rust 源码，再将诊断补丁应用到第三份。需要目录尚未使用。

```sh
mkdir -p target/perf/shell/{baseline,trace,trial}
for variant in baseline trace trial; do
  git archive d993898 Cargo.toml Cargo.lock rustfmt.toml crates examples/rust |
    tar -x -C "target/perf/shell/$variant"
done
patch -d target/perf/shell/trace -p1 < perf/shell_study/repro/trace.patch
patch -d target/perf/shell/trial -p1 < perf/shell_study/repro/trial.patch

cabal build lib:mathdraw
cabal exec -- ghc -O1 -package mathdraw -outputdir target/perf/shell/ghc \
  perf/cad_cae/experiment/LuadrawSphericalRegionsShellDemo.hs -o target/perf/shell/demo

study="$PWD/target/perf/shell"
for variant in baseline trace trial; do
  CARGO_TARGET_DIR="$study/$variant/build" cargo build --release --locked \
    --manifest-path "$study/$variant/Cargo.toml" -p mathdraw-daemon -p mathdraw-cas-worker
  python3 perf/run_demo.py "$study/$variant/build/release/mathdraw-daemon" \
    "$study/demo" "$study/$variant-release" --runs 4
done
```

Debug 复测去掉 `--release`，将 daemon 路径改为各变体的 `build/debug/mathdraw-daemon`，使用新输出目录。第一轮加 `--timeout 35` 可观察原始超时。原型的多轮耗时记录可用 `--runs 2`。复测 74c3c7d 时，在该提交的完整源码树构建 daemon 和 CAS Worker，继续使用上面的同一份 Haskell 程序。两个 Rust 补丁独立应用于 d993898。仓库中的 [face.rs](repro/face.rs) 是尝试时的代码片段，`trial.patch` 将它接入基线。归档的 trace.py 和 cost.py 记录原先的插桩生成顺序，直接复现可用合并后的 `trace.patch`。
