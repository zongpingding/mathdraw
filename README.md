# MathDraw

MathDraw 是一套基于 Rust 几何与渲染引擎和 Haskell2010 前端（零 `LANGUAGE` 扩展）的纯矢量三维数学绘图系统，支持参数曲面、解析自动微分、空间隐式交线（SSI）、布尔运算与平面剖切、精确消隐（HLR）及曲面 UV 贴图。PDF 与 SVG 输出保留完整矢量几何，并支持透明位图与公式嵌入；同时可导出 GLB 网格在三维查看器中交互检查。

[快速入门](docs/QUICKSTART.zh-CN.md)（[English](docs/QUICKSTART.md)） · [符号速查](docs/SYMBOLS.md) · [生成带书签的示例合册](docs/ARCHITECTURE.md#原语压测与合册审阅) · [核心原语](docs/PRIMITIVES.md)（[中文](docs/PRIMITIVES.zh-CN.md)） · [Plain 格式库](docs/PLAIN.md)（[中文](docs/PLAIN.zh-CN.md)） · [接入外部 CAS](docs/CAS_ADAPTER.md) · [架构与开发](docs/ARCHITECTURE.md) · [后续规划](docs/ROADMAP.md)

## 纯矢量动画展示

以下三组动画均由 MathDraw 直接输出为单文件纯矢量 SMIL SVG（零位图、零脚本，在浏览器与 GitHub README 中原生循环播放）：

<table>
  <tr>
    <td align="center" width="33%">
      <a href="assets/animations/sphere-eversion.svg"><img src="assets/animations/sphere-eversion.svg" width="268" alt="球面外翻纯矢量动画"/></a><br/>
      <strong>球面外翻（Sphere Eversion）</strong><br/>
      <sub>Bednorz–Bednorz 解析正则同伦 · 双面半透明自交剖分 · 3D HLR 经纬网 · <a href="examples/plain/haskell/SphereEversionAnim.hs">源码</a></sub>
    </td>
    <td align="center" width="33%">
      <a href="assets/animations/genus-morph.svg"><img src="assets/animations/genus-morph.svg" width="268" alt="亏格拓扑变形纯矢量动画"/></a><br/>
      <strong>亏格拓扑变形（Genus Morph）</strong><br/>
      <sub>亏格 0 → 1 → 2 → 0 连续 SDF 融合 · <code>meshFromField3D</code> · <code>TriIsoBands</code> 矢量等值带 · <a href="examples/plain/haskell/GenusMorphAnim.hs">源码</a></sub>
    </td>
    <td align="center" width="33%">
      <a href="assets/animations/dodecahedron-unfolding.svg"><img src="assets/animations/dodecahedron-unfolding.svg" width="268" alt="十二面体展开纯矢量动画"/></a><br/>
      <strong>十二面体展开（Dodecahedron Unfolding）</strong><br/>
      <sub>多面体铰链展开树 · <code>fitViewPreparedFrames</code> 统一相机 · 70 帧 20 fps · <a href="examples/plain/stress/DodecaNetDemo.hs">源码</a></sub>
    </td>
  </tr>
</table>

点击任意图件可直接单独打开查看，或运行以下命令一键重建并压缩上述首页展示动画：

```sh
python3 -B scripts/render_showcase.py
```

## 模块分层

`mathdraw` Haskell 库遵循类 TeX 的分层设计，共暴露四个纯 Haskell2010 模块：

- **`MathDraw.Core`**（搭配 `MathDraw.Core.Tuning`、`MathDraw.Core.Dual`）：不可约微核层，提供 `Draw` 原语与纯二维盒排版（Core RPC 11），零默认参数、零语法糖。详参 [PRIMITIVES.zh-CN.md](docs/PRIMITIVES.zh-CN.md)。
- **几何描边**可分别指定折角、端帽和斜接上限。比较锐角、虚线和短线的效果见[极限描边示例](examples/plain/stress/StrokeExtremesDemo.hs)，从仓库根目录运行 `python3 -B scripts/render_stress.py --figure 14`。参见[原语手册](docs/PRIMITIVES.zh-CN.md#描边几何)。
- **`MathDraw.Plain`**：直接构建在 `MathDraw.Core` 之上的单文件日常格式库（类比 `plain.tex`），自动重导出 `Core` / `Tuning` / `Dual`，提供与 Rust 内核对齐的 `default*` 默认记录、管道符 `(|>)`、`with*` 记录修改器、三维向量/平面/矩阵代数、解析采样和二维盒排版组合子。详参 [PLAIN.zh-CN.md](docs/PLAIN.zh-CN.md)。
- **`lab/`（`MathDraw.Lab.*`）**：高阶领域扩展与实验层（二维出版主题、尺规作图、声明式几何约束求解与吴方法证明、排版研究等）。`MathDraw.Core`（RPC v11）与 `MathDraw.Plain` 为稳定基线，`lab/` 保持更灵活的迭代节奏。详参 [lab/API_REFERENCE.md](lab/API_REFERENCE.md)。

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
  pdf "sphere.pdf" page
  shipoutSvg "sphere.svg" page
  shipoutGlb "sphere.glb" scene

main :: IO ()
main = runMathDrawDefault example >>= either (die . show) pure
```

## 文字与字形几何

普通文字可以直接输出带子集字体的 PDF，无需安装 TeX。需要修改位置、沿路径排字或挤出立体字时，可复用同一段文字的度量和曲线。导入页、公式路径和曲面贴花按图形输出。[文字与 PDF 原语](docs/PRIMITIVES.zh-CN.md#单段文字与-pdf-策略)

两个独立的 Lab 示例展示了六种用法。[字形与曲面](lab/demos/TypographyDemo.hs)组合曲线排字、可变字体及立体字。[区域排版](lab/demos/RegionTypesettingDemo.hs)比较裁剪、布尔求交与保留完整字形的排版，再演示带孔分栏和字形填充。[运行方法与样张](lab/evidence/text-studies.md)

另有四组基于 `FigureTheme` 出版主题体系的 Lab 综合示例：[出版主题对照](lab/demos/ThemeShowcase.hs)（`themeTextbook` / `themeMonograph` / `themeScientific` 与可组合 `PlotChrome`）、[欧氏几何作图](lab/demos/EuclidShowcase.hs)（`MathDraw.Lab.Euclid` 复刻 `tkz-euclide` / `tkz-elements` 风格阿波罗尼奥斯圆、圆内外裁切玫瑰窗与似中线构造）、[进阶反演与双曲几何](lab/demos/AdvancedEuclid.hs)（整数阿波罗尼奥斯垫片、庞加莱圆盘 $\{5,4\}$ 双曲铺砌与庞斯莱闭合包络）、[声明式几何约束求解](lab/demos/GeometricSceneShowcase.hs)（`MathDraw.Lab.GeometricScene` 复刻 Wolfram `GeometricScene` 风格：Malfatti 问题、21 未知数 Steiner 6 圆链、`RandomInstance` 采样与 `FindGeometricConjectures` + 吴方法自动定理证明）以及[密集标签自动避让](lab/demos/AutoLabelShowcase.hs)（`euAutoLabels` 零手工方位提示自动排版 33 个几何标签）。

## 离线动画与视频导出

准备一次场景后，可以逐帧更新相机、物体姿态和材质，导出矢量帧。每帧写出后，临时渲染资源随帧作用域释放。[准备场景与逐帧输出](docs/ARCHITECTURE.md#准备场景与逐帧输出)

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

## 致谢

感谢以下开源项目及其贡献者。

- **Luadraw**：MathDraw 中的许多三维几何、曲面与空间作图示例复刻自 [luadraw](https://github.com/pfradin/luadraw) 手册，谨向 Patrick Fradin 及 luadraw 社区致谢。
- 三维实体布尔运算与切分使用 Manifold 的 Rust 移植。[Manifold](https://github.com/elalish/manifold) · [manifold-rust](https://github.com/larsbrubaker/manifold-rust)
- 二维区域布尔运算与裁剪使用 iOverlay，多边形三角剖分使用 earcutr。[iOverlay（`i_overlay`）](https://github.com/iShape-Rust/iOverlay) · [earcutr](https://github.com/frewsxcv/earcutr)
- 三维空间查询与消隐中的射线测试使用 Parry，PDF 文件写出使用 pdf-writer。[Parry](https://github.com/dimforge/parry) · [pdf-writer](https://github.com/typst/pdf-writer)
- 普通文字使用 Rustybuzz 做 OpenType 塑形，PDF 字体嵌入使用 subsetter 生成子集。[Rustybuzz](https://github.com/harfbuzz/rustybuzz) · [subsetter](https://github.com/typst/subsetter)
- 字体解析与曲线度量分别使用 ttf-parser 和 kurbo，内置字体为 Liberation Sans。
