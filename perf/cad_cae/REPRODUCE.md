# CAD/CAE 调研复现

以 `74c3c7d952639b2dfd5b390ae3a22a1859fbb48e` 为基线。在包含本目录的仓库根运行以下命令。若工作分支已变化，先准备对应版本的源码工作区，再复制 `perf/` 进去。准备与[项目开发环境](../../docs/ARCHITECTURE.md#开发与发布)相同的 Rust、GHC/Cabal 和 Giac。原样示例与两圈版的差异见 [cone.diff](experiment/cone.diff)。

## 完整 Haskell 示例

```sh
cargo build --release --locked -p mathdraw-daemon -p mathdraw-cas-worker
cabal build lib:mathdraw
mkdir -p target/perf/cad
cabal exec -- ghc -O1 -package mathdraw -outputdir target/perf/cad/ref-ghc \
  perf/cad_cae/experiment/LuadrawSphericalRegionsShellDemo.hs -o target/perf/cad/ref
cabal exec -- ghc -O1 -package mathdraw -outputdir target/perf/cad/ring-ghc \
  perf/cad_cae/experiment/RingDemo.hs -o target/perf/cad/ring

for run in ring1 ref1 ref2 ring2 ring3 ref3; do
  program=$(printf '%s' "$run" | tr -d '0-9')
  python3 perf/run_demo.py target/release/mathdraw-daemon "target/perf/cad/$program" \
    "target/perf/cad/$run" --manifold-timing
done
```

每轮使用空缓存，`profile.log` 记录 `geometry_us`、`Intersect12`、`order_us`、`finish_us` 和 `render_us`。程序运行时间打印到终端。比较三次同组中位数。原始记录见 [wall.csv](logs/wall.csv) 和 [logs](logs/)。

## Rust 微测

[corners.rs](experiment/corners.rs) 抽取两基线的拟合路径，比较从第一段直线到拟合后首段上参数 `t = 2/3` 处的偏移。表中数值为该点的实测偏移。 [bench.rs](experiment/bench.rs) 比较串行、输入复用及并行的四次求交。[rings.rs](experiment/rings.rs) 改变锥体侧面的三角形划分，记录候选对估计、水密性、体积、面积和耗时。两者使用 [Main.hs](experiment/Main.hs) 导出的四个锥体，归档输入为 [in](experiment/in)。

从仓库根执行以下命令。编译助手把微测与基线的布尔实现拼接，再链接 release 构建所用的 Rust 库。编译与加载 Haskell 示例使用同一套 Cargo/Rust 工具链和 Cabal 项目。支持 Cargo 的 `target/release/deps` 布局和原实验使用的 `target/release/build/*/*/out` 布局。

```sh
cargo build --release --locked -p mathdraw-core
mkdir -p target/perf/cad/micro
cp perf/cad_cae/experiment/{bench.rs,rings.rs,corners.rs,compile.py,in} target/perf/cad/micro/
python3 target/perf/cad/micro/compile.py bench
python3 target/perf/cad/micro/compile.py rings
python3 target/perf/cad/micro/compile.py corners
target/perf/cad/micro/bench
target/perf/cad/micro/rings
target/perf/cad/micro/corners
```

重新生成输入时，先以 `cabal exec -- ghc -O1 -package mathdraw` 编译 `experiment/Main.hs`，运行生成的程序并将 stdout 写入微测目录下的 `in`，再编译微测。两项布尔微测均以微秒记录单次结果。取中位数时跳过首轮。旧脚本 `compile_rings.py` 随历史材料保留。

## 渲染对照

[outputs](outputs/) 收录首轮 PDF、SVG 及对应 PNG。进入该目录运行 `python3 ../experiment/pixels.py` 复算像素差异，需要 Pillow 和 NumPy。重新光栅化时，PDF 使用 `pdftoppm -r 288 -singlefile -png`，SVG 使用 `rsvg-convert -w 1392 -h 1392`。这两份出图测试包含手工接缝，自动截口拟合另见直边微测与[报告中的回归设计](REPORT.md)。
