# MathDraw

MathDraw 是一套基于 Rust 几何与渲染引擎和 Haskell2010 前端（零 `LANGUAGE` 扩展）的纯矢量三维数学绘图系统，支持参数曲面、解析自动微分、空间隐式交线（SSI）、布尔运算与平面剖切、精确消隐（HLR）及曲面 UV 贴图。PDF 与 SVG 输出保留完整矢量几何，并支持透明位图与公式嵌入；同时可导出 GLB 网格在三维查看器中交互检查。

[快速入门](docs/QUICKSTART.zh-CN.md)（[English](docs/QUICKSTART.md)） · [符号速查](docs/SYMBOLS.md) · [示例与压力测试 PDF](review/all_review.pdf) · [核心原语](docs/PRIMITIVES.md)（[中文](docs/PRIMITIVES.zh-CN.md)） · [Plain 格式库](docs/PLAIN.md)（[中文](docs/PLAIN.zh-CN.md)） · [接入外部 CAS](docs/CAS_ADAPTER.md) · [架构与开发](docs/ARCHITECTURE.md) · [后续规划](docs/ROADMAP.md)

## 十二面体展开

[![十二面体展开为平面网图的矢量动画](assets/animations/dodecahedron-unfolding.svg)](assets/animations/dodecahedron-unfolding.svg)

70 帧在单个 SVG 中以 20 fps 循环播放。可以直接打开图件查看动画，或用以下命令复现。[样例源码](examples/plain/stress/DodecaNetDemo.hs)

```sh
python3 -B scripts/run_stress.py --figure 10 --format svg
```

## 模块分层

`mathdraw` Haskell 库遵循类 TeX 的分层设计，共暴露四个纯 Haskell2010 模块：

- **`MathDraw.Core`**（搭配 `MathDraw.Core.Tuning`、`MathDraw.Core.Dual`）：不可约微核层，提供 `Draw` 原语与纯二维盒排版（Core RPC 4），零默认参数、零语法糖。详参 [PRIMITIVES.zh-CN.md](docs/PRIMITIVES.zh-CN.md)。
- **`MathDraw.Plain`**：直接构建在 `MathDraw.Core` 之上的单文件日常格式库（类比 `plain.tex`），自动重导出 `Core` / `Tuning` / `Dual`，提供与 Rust 内核对齐的 `default*` 默认记录、管道符 `(|>)`、`with*` 记录修改器、三维向量/平面/矩阵代数、解析采样和二维盒排版组合子。详参 [PLAIN.zh-CN.md](docs/PLAIN.zh-CN.md)。

## 最小示例

日常绘图只需导入 `MathDraw.Plain`：

```haskell
module Main (main) where

import MathDraw.Plain
import System.Exit (die)

example :: Draw ()
example = do
  ball <- meshSphere defaultSphere { sphRadius = 1.0, sphUSegs = 24, sphVSegs = 12 }
  let mat   = defaultMaterial |> withShading Gouraud
      scene = meshNode ball mat defaultSilhouette
  page <- renderScene defaultView (Viewport 144.0 144.0) scene
  shipoutPdf "sphere.pdf" Nothing page
  shipoutSvg "sphere.svg" page
  shipoutGlb "sphere.glb" scene

main :: IO ()
main = runMathDrawDefault example >>= either (die . show) pure
```

## 内核验收

**Core Finalization（F01–F13）已冻结。** 维护者接受完整数值与拓扑安全检查的切分成本，并确认约 58 ms/帧的离线 SVG 生成速度满足用途。实时渲染不在验收范围内，纯值求值的性能差异独立跟踪（详细冻结与压测证据归档于 `perf` 历史分支）。

准备场景和逐帧资源管理见[准备场景与逐帧输出](docs/ARCHITECTURE.md#准备场景与逐帧输出)。

### 轨道观测台装配动画

[![轨道观测台装配动画的成品画面](assets/animations/observatory-build.jpg)](assets/animations/observatory-build.mp4)

从空场逐步装配底座、立柱和双环仪器。MathDraw 复用准备好的场景，逐帧更新相机、节点姿态和材质，导出 2400 张 SVG，再由 FFmpeg 编成 120 fps、20 秒的 MP4。[播放或下载视频](assets/animations/observatory-build.mp4) · [源码与复现命令](docs/OBSERVATORY.md)

## 安装与启动

当前打包目标为 Linux x86-64。运行环境需要 Python 3、Giac、GHC、Cabal 和已缓存的 Haskell 依赖（含 `network`）。LaTeX 与 Typst 各自可选，按需安装对应公式工具即可。

如需从源码构建安装包，参见[架构与开发](docs/ARCHITECTURE.md)。获取运行时压缩包和 `SHA256SUMS` 后，在下载目录执行：

```sh
sha256sum -c SHA256SUMS --ignore-missing
tar -xzf mathdraw-0.1.0-linux-x86_64.tar.gz
cd mathdraw-0.1.0-linux-x86_64
python3 install.py --prefix "$HOME/.local"
export PATH="$HOME/.local/bin:$PATH"
mathdraw --check
mathdraw daemon
```

`mathdraw --check` 会验证安装、Giac 与模板绘图；需要同时校验 LaTeX（含 `dvisvgm`）与 Typst 时使用 `mathdraw --check --strict`。

## 生成第一张图

保持守护进程运行，在另一个终端复制随包附带的绘图模板并执行：

```sh
share="$HOME/.local/share/mathdraw/0.1.0"
cp -R "$share/template" my-drawing
cp -R "$share/haskell" my-drawing/mathdraw
cd my-drawing
cabal run --offline exe:mathdraw-example
```

模板也包含二维入门图与 Chmutov 曲面示例，分别用 `cabal run --offline exe:quickstart-2d-demo` 和 `cabal run --offline exe:chmutov-surface-demo` 运行。

球体示例会在当前目录生成 `sphere.pdf`、`sphere.svg` 与 `sphere.glb`。`runMathDrawDefault` 默认读取环境变量 `MATHDRAW_SOCKET`，未设置时连接 `/tmp/mathdraw-daemon.sock`；自定义套接字路径时请保持守护进程与绘图终端一致。

## 仓库目录与示例

| 目录 | 说明 |
| --- | --- |
| `crates/` | Rust 核心几何引擎（`mathdraw-core`）、导出器（`mathdraw-export`）、守护进程（`mathdraw-daemon`）与 Giac CAS Worker |
| `haskell/` | 纯 Haskell2010 前端库（`MathDraw.Core*`、`MathDraw.Plain`）与单元测试 |
| `examples/plain/` | 基于 `MathDraw.Plain` 的绘图示例（`haskell/`）与综合压测（`stress/`） |
| `examples/core/` | 纯 `MathDraw.Core` 实现（含 Plain 的对照示例，以及 `SurfaceSplitDemo.hs` 等 Core 示例） |
| `examples/rust/`、`examples/cas/` | Rust 引擎示例与外部 CAS 适配器示例 |
| `docs/` | 中英文核心原语手册、Plain 格式库手册、外部 CAS 契约与架构文档 |
