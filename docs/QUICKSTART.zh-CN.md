# MathDraw 新手入门手册（`QUICKSTART`）

> English version: [`QUICKSTART.md`](QUICKSTART.md)

先运行一个完整的球体程序，再用两个进阶示例学习二维叠层和三维曲面。

---

## 1. 编译与运行环境（假设已安装 `mathdraw` 命令行工具）

MathDraw 采用「**后台几何守护进程 + Haskell 绘图客户端**」架构：守护进程负责几何计算、消隐与矢量导出，Haskell 程序负责描述场景并向守护进程发送指令。

本手册使用 **Core RPC v11**。升级时请同时更新 Haskell 库和 daemon，并重启旧服务。只导入 `MathDraw.Plain` 即可使用下文的画笔助手和 Core 记录。

### 第 1 步：检查安装环境

```bash
mathdraw --check
# 将可选检查的警告也视为失败，包括 LaTeX（含 dvisvgm）与 Typst
mathdraw --check --strict
```

### 第 2 步：在终端 1 启动守护进程

```bash
mathdraw daemon
```

默认监听 Unix 套接字 `/tmp/mathdraw-daemon.sock`（如需自定义路径，可用 `mathdraw daemon --socket /tmp/my.sock`，并在运行客户端前设置 `export MATHDRAW_SOCKET=/tmp/my.sock`）。

### 第 3 步：在终端 2 初始化并编译运行你的绘图项目

使用安装目录附带的模板快速建工程（以 `0.1.0` 版本为例）：

```bash
share="$HOME/.local/share/mathdraw/0.1.0"
cp -R "$share/template" my-drawing
cp -R "$share/haskell" my-drawing/mathdraw
cd my-drawing
cabal run --offline exe:mathdraw-example
```

### 第 4 步：读一遍完整的 `Main.hs`

上面运行的就是模板里的这个文件。把它作为第一个绘图程序时，只需要 Cabal 的 `base` 和 `mathdraw` 两项依赖。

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

运行后，当前目录会出现 `sphere.pdf`、`sphere.svg` 和 `sphere.glb`。`meshSphere` 在绘图会话内创建网格，`meshNode` 把它放进 `Scene3D`，`renderScene` 返回用于二维导出的 `Box2D`，`shipoutGlb` 直接接收三维场景。

`runMathDrawDefault` 来自 `MathDraw.Plain`。它读取 `MATHDRAW_SOCKET`，未设置时连接 `/tmp/mathdraw-daemon.sock`。Core 的对应入口 `runMathDraw` 接受显式套接字路径。`main` 将 `Draw` 动作交给会话运行，遇到 `Left` 时打印错误并以非零状态退出。

---

## 2. 先学会查文档：该看哪份、怎么看

MathDraw 遵循类似 TeX 的分层设计：日常绘图只需要 `import MathDraw.Plain` 一个模块；文档则按用途拆分，遇到不同问题直接查对应手册即可：

| 你的目标 | 打开哪份文档 |
| --- | --- |
| 第一次上手、照着例子跑通第一张 2D / 3D 图 | 本手册 `docs/QUICKSTART.zh-CN.md` |
| 查找日常绘图函数、默认配置（`default*`）、管道修改器（`with*`）、向量/矩阵工具 | [`docs/PLAIN.zh-CN.md`](PLAIN.zh-CN.md) |
| 查找教材/论文示意图常见写法与避坑技巧（正交相机、标注居中、斜平面绕序等） | [`docs/COOKBOOK.zh-CN.md`](COOKBOOK.zh-CN.md) |
| 查询所有底层原语、记录类型的**完整字段列表**与枚举的**全部构造子** | [`docs/PRIMITIVES.zh-CN.md`](PRIMITIVES.zh-CN.md) |
| 使用 Giac 符号计算（CAS）或排查协议问题 | [`docs/CAS_ADAPTER.md`](CAS_ADAPTER.md) |
| 了解 Rust 内核、消隐（HLR）与导出器架构 | [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) |

[Plain/Core 符号速查](SYMBOLS.md)列出本教程常用助手的签名与导入位置。

### 2.1 怎么读函数的类型签名与参数说明

Haskell 函数签名用 `->` 分隔各个参数，**最后一个类型是返回值**。例如核心原语手册中的签名：

```haskell
renderScene :: ViewSpec -> Viewport -> Scene3D -> Draw Box2D
```

读法如下：
1. 第 1 个参数是 `ViewSpec`（相机、光照、渲染模式与微调参数）；
2. 第 2 个参数是 `Viewport`（画布宽高，单位为 PostScript 点 `pt`）；
3. 第 3 个参数是 `Scene3D`（要画的几何体、曲线、标注或 2D 叠层）；
4. 返回 `Draw Box2D`：表示这是一个在 `Draw` 绘图会话中执行的动作，结果是一个可以继续拼版（如 `hcatSep`、`vcatSep`）或导出（`shipoutPdf`、`shipoutSvg`）的二维盒子 `Box2D`。

再看纯修改器函数的惯例（配置参数在前、目标对象在后）：

```haskell
withShading :: ShadingMode -> MaterialSpec -> MaterialSpec
```

这种顺序专门为管道运算符 `|>`（把左边的值传给右边的函数）设计，让链式配置像自然语言一样从上到下阅读：

```haskell
let mat = defaultMaterial
      |> withBaseColor white
      |> withSpecular 0.26
      |> withShading Gouraud
```

另外，看到 `Maybe a` 类型的参数时，只有两种填法：`Nothing`（不启用/留空）或 `Just 值`（启用并传入具体值）。

### 2.2 怎么知道一个参数有哪些可用选项（构造子与记录字段）

当你看到某个参数类型是 `ShadingMode`、`PathCmd` 或 `MaterialSpec`，想知道「它到底能填哪些值」时，直接在 [`PRIMITIVES.zh-CN.md`](PRIMITIVES.zh-CN.md)（或 `haskell/src/MathDraw/Core/Types.hs`）搜索该类型名，看它的 `data` 定义即可：

- **枚举/和类型（Sum Type）**：`|` 分隔的每一个大写名称都是一个**可用构造子**。例如：
  ```haskell
  data ShadingMode = Faceted | Gouraud
  data PathCmd
    = MoveTo Pt2
    | LineTo Pt2
    | CubicTo Pt2 Pt2 Pt2
    | QuadTo Pt2 Pt2
    | ArcTo Double Double Double Bool Bool Pt2
    | ClosePath
  ```
  看到定义就知道：`withShading` 可以填 `Faceted`（平面分面）或 `Gouraud`（平滑 Gouraud 着色）。分阶色带通过材质字段 `matCelBands` 配置。构造二维路径可以组合 `MoveTo`、`LineTo`、`CubicTo`、`ClosePath` 等。
- **记录类型（Record Type）**：大括号 `{ ... }` 里列出了全部字段与类型。日常无需手写全部字段，先用 `PLAIN` 提供的 `default*`（如 `defaultMaterial`、`defaultView`、`defaultTuning`），再用记录更新语法 `{ 字段 = 新值 }` 只改关心的那一项即可：
  ```haskell
  let noBorder = defaultTuning { tunPanelBorderWidthPt = 0.0 }
      glossy   = defaultMaterial { matShininess = 32.0 }
  ```

---

## 3. 二维图形：从路径到 PDF 和 SVG

### 3.1 从完整的二维程序开始

在第 1 节复制的项目中，把下面的代码保存为 `FirstPlot.hs`。在 `mathdraw-example.cabal` 末尾加入一个新的可执行目标。`System.Directory` 来自 `directory`，`System.Exit` 来自 `base`，绘图符号来自 `mathdraw`。

```cabal
executable first-plot
  main-is: FirstPlot.hs
  default-language: Haskell2010
  build-depends: base >= 4.14 && < 5, directory, mathdraw
```

```haskell
module Main (main) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (die)

drawPlot :: Draw ()
drawPlot = do
  let blue = rgb 0.12 0.22 0.92
      axisGray = rgb 0.82 0.82 0.82
      axis = Path2DItem [MoveTo (16, 24), LineTo (160, 24)]
               Nothing FillNonZero (Just (strokeSolid axisGray 1.0))
      line = Path2DItem [MoveTo (16, 24), LineTo (145, 76)]
               Nothing FillNonZero (Just (strokeSolid (withAlpha 0.50 blue) 2.0))
      baseLayer = overlayFromPaths [axis]

  label <- assetText (defaultTextSpec { textSizePt = 10 }) black "y = x"
  let (wPt, hPt) = assetSizePt label
      stamp = StampedAsset2D 115 82 wPt hPt label Nothing
      topLayer = overlayFromNodes [OverlayPath line, OverlayStamp stamp]
      scene = mconcat [overlayNode baseLayer, overlayNode topLayer]
      view = defaultView
        { viewTuning = Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }) }
  panel <- renderScene view (Viewport 180 108) scene
  pdf "review/first_plot.pdf" panel
  shipoutSvg "review/first_plot.svg" panel

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  result <- runMathDrawDefault drawPlot
  either (die . show) pure result
```

保持守护进程运行，执行 `cabal run --offline exe:first-plot`，打开 `review/first_plot.pdf` 或 `review/first_plot.svg`。

- `rgb` 构造 RGB 颜色，`withAlpha 0.50` 设为半透明，`black` 和 `white` 是 Plain 的颜色常量。`strokeSolid` 根据颜色和线宽生成描边。`defaultTextSpec` 让 `assetText` 使用默认文字排版。签名见[符号速查](SYMBOLS.md)。
- `StampedAsset2D x y width height asset color` 依次接收左下角坐标、显示宽高、资产和颜色覆盖。坐标与尺寸都用 PostScript 点（bp）。`Nothing` 保留原颜色，`Just col` 指定覆盖色。例子直接用 `assetSizePt` 保留文字的自然尺寸。
- `Overlay2DLayer clip clipRule opacity nodes` 按节点顺序绘制路径、贴印和子组。Plain 的 `overlayFromNodes` 默认无裁剪、非零绕数、整层不透明度 1。`overlayFromPaths` 只接收路径项。`Path2DItem cmds fill fillRule stroke` 的填充规则与图层裁剪规则独立。
- `Overlay2DLayer` 自身没有 `Monoid` 实例。`overlayNode` 把每层包装成 `Scene3D`，再用 `mconcat` 按给定顺序合成，保留各层裁剪。这里的矢量底层先画，文字和蓝线所在上层后画。
- `defaultView` 提供默认视图。两层记录更新分别设置 `viewTuning` 和 `tunPanelBorderWidthPt`，后者为 `0.0` 时隐藏边框。`renderScene` 返回布局盒，接下来可送给两个输出函数。
- `main` 先创建相对于当前目录的 `review/`，再调用 `runMathDrawDefault`。`True` 允许目录已经存在，也允许按需创建父目录。

#### 给第一张图加上一个尖角三角形

原图只有单独的线段，只有端帽会影响它们的端点。要看到折角，把下面两段定义放在同一份 `FirstPlot.hs` 的导入之后、`drawPlot` 之前。再把 `[axis]` 改为 `[axis, triangle]`，重新运行 `cabal run --offline exe:first-plot`。

```haskell
geometryPen :: StrokeStyle
geometryPen = (strokeSolid black 1.35)
  { strokeLineJoin = JoinMiter
  , strokeLineCap = CapButt
  , strokeMiterLimit = 20
  }

triangle :: Path2DItem
triangle = Path2DItem
  [MoveTo (20, 68), LineTo (20, 94), LineTo (92, 68), ClosePath]
  (Just (withAlpha 0.10 black))
  FillNonZero
  (Just geometryPen)
```

`geometryPen` 和 `triangle` 是本例自定义的名称。`strokeSolid` 来自 Plain，默认圆角、圆帽、上限 4。`StrokeStyle`、`LineJoin`、`LineCap` 来自 Core。把 `JoinMiter` 改成 `JoinRound` 或 `JoinBevel` 可比较三个角。`ClosePath` 使首尾也按 join 相接。用 `LineTo (20, 68)` 代替它时首尾仍为开放端点，这时试试 `CapButt`、`CapRound`、`CapSquare`。换画笔保持数学顶点不动，斜接上限是无量纲比例。

直接写 Core 构造器时，等价的画笔为 `StrokeStyle black 1.35 [] JoinMiter CapButt 20`，这里的 `black` 也来自 Plain。若要把三角形制成资产，在 `Draw` 中调用 `assetPath [triangle]`。若已有 SVG 路径字符串 `d`，则调用 `assetSvgPath defaultFlatten d Nothing (Just geometryPen)`，第一个参数为展平设置。Plain 的 `defaultFlatten` 等于 `AssetFlattenSpec 10`。详见[原语手册](PRIMITIVES.zh-CN.md#描边与版本迁移)。

### 3.2 运行综合二维示例

现在运行随模板提供的 `Quickstart2DDemo.hs`。这个示例加入网格、曲线求交、剖面填充和三种文字对齐。下面从源码提取主流程，完整文件已经包含所有几何 helper。

```sh
cabal run --offline exe:quickstart-2d-demo
```

![二维综合示例渲染效果](assets/quickstart_2d.png)

### 3.3 建立画布与数学坐标映射

`MathDraw` 的二维叠层（`Overlay2DLayer`）统一以 PostScript 点（`pt`）为单位，左下角为 `(0, 0)`，`+X` 向右、`+Y` 向上。我们把数学区域 $[-8, 8]^2$ 线性映射到 $360\,\text{pt} \times 360\,\text{pt}$ 的正方形画布上：

```haskell
canvasSize :: Double
canvasSize = 360.0

scalePt :: Double
scalePt = canvasSize / 16.0

toPt :: Pt2 -> Pt2
toPt (x, y) = ((x + 8.0) * scalePt, (y + 8.0) * scalePt)
```

这个视口边长为 360 个 PostScript 点（360 bp），即 5 in。TeX 的单位为 1 in = 72.27 pt。在 LaTeX 中按原尺寸对齐这个视口时，用 `360bp` 或 `5in`。导出的整页还包含排版边距。

有了 `toPt` 之后，所有数学坐标都可以先用自然数学值计算，再在生成 `PathCmd` 时统一转为画布坐标：

```haskell
polylineCmds :: [Pt2] -> [PathCmd]
polylineCmds []       = []
polylineCmds (p : ps) = MoveTo (toPt p) : map (LineTo . toPt) ps

polygonCmds :: [Pt2] -> [PathCmd]
polygonCmds [] = []
polygonCmds ps = polylineCmds ps ++ [ClosePath]

strokePath :: Color -> Double -> [Pt2] -> Path2DItem
strokePath col w pts = Path2DItem (polylineCmds pts) Nothing FillNonZero (Just (strokeSolid col w))

fillPolygon :: Color -> [Pt2] -> Path2DItem
fillPolygon col pts = Path2DItem (polygonCmds pts) (Just col) FillNonZero Nothing
```

### 3.4 「点」：网格原点、样式标记与文字标注

点标记可以通过极小半径的正多边形或矩形填充来绘制，支持任意颜色、透明度（`withAlpha`）与尺寸：

```haskell
-- 圆点标记（半径单位 pt）
dotMarker :: Color -> Double -> Pt2 -> Path2DItem
dotMarker col radPt (mx, my) =
  let rMath = radPt / scalePt
      n = 24 :: Int
      pts = [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
              in (mx + rMath * cos a, my + rMath * sin a)
            | i <- [0 .. n - 1] ]
  in fillPolygon col pts

-- 半透明方块标记（半边长单位 pt）
squareMarker :: Color -> Double -> Pt2 -> Path2DItem
squareMarker col halfPt (mx, my) =
  let h = halfPt / scalePt
  in fillPolygon col [(mx - h, my - h), (mx + h, my - h), (mx + h, my + h), (mx - h, my + h)]
```

文字标注使用随运行时分发的默认字体。使用 `assetText` 生成 `Asset2D`，再通过 `StampedAsset2D` 贴到指定的画布坐标上：

在 `buildDemo` 里先用 `let` 定义配色，再用 `<-` 取得绘图会话生成的文字资产。

```haskell
  let redCol  = rgb 0.92 0.10 0.10
      blueCol = rgb 0.12 0.22 0.92
      blueSoft = withAlpha 0.50 blueCol

  aO  <- assetText (defaultTextSpec { textSizePt = 9.5 }) black "O = (0, 0)"
  aA1 <- assetText (defaultTextSpec { textSizePt = 9.5 }) redCol "A1 = (-4cm, 4em)"
  aA2 <- assetText (defaultTextSpec { textSizePt = 9.5 }) blueCol "A2 = (-4cm, 4cm)"
```

> 如需排版公式，可用 `assetFormula FormulaLaTeX "$p_1$"`（需要 LaTeX 和 dvisvgm）或 `assetFormula FormulaTypst "$p_1$"`（需要 Typst）。返回的 `Asset2D` 可继续放入叠层。

### 3.5 「线」：直线、显式函数、参数曲线与数值求交

1. **直线**：直接给出两点坐标，如橙色直线 $y = 2x + 1$（$x \in [-3, 3]$）与青色直线 $y = -0.9x + 7$（$x \in [-1, 7.6]$）。
2. **显式函数与奇点处理**：
   - 绿色指数曲线 $y = x e^{-x}$ 在 $[-1.5, 7.5]$ 上均匀采样 320 点。
   - 黑色高频振荡曲线 $y = 3\sin(1/x)$ 在 $x = 0$ 处有奇点，因此拆成 $[-7, -0.018]$ 与 $[0.018, 7.8]$ 两段各采样 750 点（总计 1500 点），避免在原点处错误连线。
3. **参数曲线**：红色椭圆 $(7\sin t, 4\cos t)$ 在 $t \in [0, 2\pi]$ 上采样 240 点闭合。
4. **纯 Haskell 数值求交**：写一个 6 行二分法 `bisectRoot`，即可数值求出 $p_1 \sim p_4$ 以及橙色直线与椭圆的两个交点，无需手工硬编码坐标：

```haskell
bisectRoot :: (Double -> Double) -> Double -> Double -> Double
bisectRoot f = go (50 :: Int)
  where
    go 0 a b = 0.5 * (a + b)
    go k a b =
      let m = 0.5 * (a + b)
      in if f a * f m <= 0.0 then go (k - 1) a m else go (k - 1) m b
```

### 3.6 区域裁剪与剖面线填充（`Overlay2DLayer`）

`Overlay2DLayer` 的第 1 个字段 `overlayClip :: Maybe [PathCmd]` 支持原生矢量裁剪路径：
- **右侧黑色 45° 斜线**：把 $y = xe^{-x}$ 在 $[2, 8]$ 与 $x$ 轴围成的闭合多边形作为 `overlayClip`，在层内画一组 $+45^\circ$ 平行线；
- **左侧橙色交叉网格（crosshatch）**：把 $y = 3\sin(1/x)$ 在 $[-6, -2]$ 与 $x$ 轴围成的闭合多边形作为 `overlayClip`，在层内同时画 $+45^\circ$ 与 $-45^\circ$ 两组橙色平行线。

### 3.7 把 helper 接到程序入口

`buildDemo :: Draw ()` 从纯 Haskell 的几何数据出发，调用 `assetText` 生成标签。`stampLeftOf` 让标签贴在锚点左侧，`stampAbove` 在锚点上方居中，`stampBelowRight` 贴在右下方。三者都用 `toPt` 映射锚点，再由 `assetSizePt` 的宽高比和指定高度计算占用宽度。

这是 `buildDemo` 的最后一段。`baseLayer` 先画网格和坐标轴，两个带裁剪的剖面层随后绘制，`topLayer` 最后画曲线、标记和文字。

```haskell
  let labelStamps =
        [ stampBelowRight aO  9.5 black   (0.0, 0.0) 10.0 6.0
        , stampLeftOf     aA1 9.5 redCol  pA1        5.0
        , stampLeftOf     aA2 9.5 blueCol pA2        5.0
        , stampAbove      aP1 9.0 black   p1         4.0
        , stampAbove      aP2 9.0 black   p2         4.0
        , stampAbove      aP3 9.0 black   p3         4.0
        , stampAbove      aP4 9.0 black   p4         4.0
        ]

      baseLayer = overlayFromPaths (gridItems ++ axesItems)
      topLayer  = overlayFromNodes
        (map OverlayPath ([orangeLine, cyanLine, sinNeg, sinPos, expCurve, ellipseCurve] ++ pointItems)
          ++ map OverlayStamp labelStamps)

      scene = mconcat
        [ overlayNode baseLayer
        , overlayNode expHatchLayer
        , overlayNode sinHatchLayer
        , overlayNode topLayer
        ]

      vp = Viewport canvasSize canvasSize
      viewSpec = defaultView { viewTuning = Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }) }

  panel <- renderScene viewSpec vp scene
  pdf "review/quickstart_2d_demo.pdf" panel
  shipoutSvg "review/quickstart_2d_demo.svg" panel
```

这是同一文件的模块头和入口，中间是几何 helper 与 `buildDemo`。`main` 供 Cabal 可执行程序使用，导出的 `renderPreview` 也可作为 `ghcid --test=renderPreview` 的热重载入口。

```haskell
module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (exitFailure)

-- Geometry helpers and buildDemo are defined here in the full source.

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/quickstart_2d_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Quickstart2DDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
```

模板已经在 `quickstart-2d-demo` 目标里声明 `directory`。仓库里的目标同名，从仓库根目录也可运行。完整源码见 [Quickstart2DDemo.hs](../examples/plain/haskell/Quickstart2DDemo.hs)。

---

## 4. 第二部分：三维图形（面 → 体：Chmutov 代数曲面）

进入三维后，我们直接复刻经典的 **$d = 4, 6, 8$ 三联 Chmutov 代数曲面**，展示如何把隐式曲面离散为光滑法线网格，再组装成带高洛德着色、高光与彩虹高度映射的出版级三维实体图。

运行模板中的 `ChmutovSurfaceDemo.hs`，输出 `review/chmutov_surface_demo.pdf` 和 `review/chmutov_surface_demo.svg`。模板的目标已经声明 `directory` 和 `filepath`。`Control.Exception` 与 `System.Exit` 来自 `base`。

```sh
cabal run --offline exe:chmutov-surface-demo
```

![Chmutov 代数曲面三联图](assets/quickstart_3d.png)

### 4.1 数学背景：什么是 Chmutov 曲面？

根据 [Wolfram MathWorld: Chmutov Surface](https://mathworld.wolfram.com/ChmutovSurface.html)，**$d$ 次 Chmutov 曲面**由第一类切比雪夫多项式（Chebyshev polynomial of the first kind）$T_d$ 定义为隐式方程：

$$T_d(x) + T_d(y) + T_d(z) = 0$$

其中 $T_d(t)$ 满足简洁的三项递推关系，其导数 $T_d'(t)$ 也有解析递推式：

$$T_0(t) = 1,\quad T_1(t) = t,\quad T_{n+1}(t) = 2t\,T_n(t) - T_{n-1}(t)$$

$$T_0'(t) = 0,\quad T_1'(t) = 1,\quad T_{n+1}'(t) = 2T_n(t) + 2t\,T_n'(t) - T_{n-1}'(t)$$

1992 年，S. V. Chmutov 构造这类曲面用于在给定次数 $d$ 下产生尽可能多的实普通二重点（nodes）。对于偶数次 $d = 4, 6, 8$：
- **有界闭合性**：当 $|t| > 1$ 时 $T_d(t) \to +\infty$，而在 $[-1, 1]$ 上 $T_d(t) \in [-1, 1]$。因此 $T_d(x)+T_d(y)+T_d(z) \le 0$ 严格封闭在一个类立方体区域 $[-x_{\max}, x_{\max}]^3$ 内，边界上界为 $x_{\max} = \cosh(\operatorname{arccosh}(2)/d)$：
  - **$d = 4$**：$T_4(x) = 8x^4 - 8x^2 + 1$，$x_{\max} \approx 1.055$，每个面中央有 $1$ 个通孔，每条棱有 $2$ 个波峰；
  - **$d = 6$**：$T_6(x) = 32x^6 - 48x^4 + 18x^2 - 1$，$x_{\max} \approx 1.024$，每个面有 $2 \times 2 = 4$ 个孔（顶面中央为实心凸起），每条棱有 $3$ 个波峰；
  - **$d = 8$**：$T_8(x) = 128x^8 - 256x^6 + 160x^4 - 32x^2 + 1$，$x_{\max} \approx 1.014$，每个面有 $3 \times 3 = 9$ 个孔（顶面中央为孔洞），每条棱有 $4$ 个波峰。
- **解析外法线**：因为外部满足 $f_d > 0$、内部满足 $f_d < 0$，曲面上任意一点的外法线就是精确的归一化梯度：
  $$\mathbf{n}(x,y,z) = \frac{\nabla f_d}{\|\nabla f_d\|} = \frac{(T_d'(x),\, T_d'(y),\, T_d'(z))}{\sqrt{T_d'(x)^2 + T_d'(y)^2 + T_d'(z)^2}}$$

### 4.2 「面」：从隐式方程到光滑法线与彩虹着色

在 `ChmutovSurfaceDemo.hs` 中，我们分三步把隐式曲面变成高质量三角网格：

1. **Surface Nets 等值面提取 + Newton 投影**：
   在 $[-b, b]^3$ 均匀三维网格上找出跨零点的体素单元，取边交点均值后做 5 步限幅牛顿迭代：
   $$\mathbf{p} \leftarrow \mathbf{p} - \frac{f_d(\mathbf{p})}{\|\nabla f_d(\mathbf{p})\|^2}\nabla f_d(\mathbf{p})$$
   让网格顶点更接近零水平集 $f_d(\mathbf{p}) = 0$，并赋予归一化的解析梯度法线 $\mathbf{n}(\mathbf{p})$。
2. **统一外法向绕序**：对每个跨零网格边生成的四边形按短对角线剖分为两个三角形，并检查 $(p_b - p_a) \times (p_c - p_a)$ 与顶点法线之和的点积符号，确保所有面片绕序一致朝外。
3. **按高度 $z$ 连续彩虹着色**：将顶点高度归一化到 $[0, 1]$，通过 7 段线性插值（紫 → 宝蓝 → 青 → 薄荷绿 → 暖黄 → 珊瑚橙 → 正红）生成逐顶点 RGB 颜色列表。

### 4.3 「体」：导入实体、材质光照与三联排版

把带 `v` 与 `vn` 的网格写入临时 `.obj` 后，用 `MathDraw.Plain` 的几行高阶 API 即可完成三维实体渲染与拼版：

**注意：`meshNode` 返回 `Scene3D`，不是 `MeshNode` 记录。需要记录时使用 `MeshNode` 构造器。**

```haskell
renderChmutovPanel :: Pt3 -> FilePath -> [(Double, Double, Double)] -> Draw Box2D
renderChmutovPanel camPos objPath faceColors = do
  -- 1. 导入外部网格（保留解析平滑法线 vn，并自动归一化到单位尺寸）
  rawMesh     <- meshImport defaultMeshImport objPath
  -- 2. 绑定逐顶点彩虹颜色
  coloredMesh <- meshSetVertexColors faceColors rawMesh
  -- 3. 配置材质：白底 + 0.26 高光 + 32 光泽度 + Gouraud 平滑着色
  let mat = defaultMaterial
        |> withBaseColor white
        |> withSpecular 0.26
        |> withShading Gouraud
        |> (\m -> m { matShininess = 32.0 })
      vp = Viewport 180.0 165.0
      noBorder = defaultTuning { tunPanelBorderWidthPt = 0.0 }
      -- 4. 配置对称 3/4 视角相机、柔和前上方光照与无边框微调
      viewSpec = (defaultView
        |> withCamera (CameraSpec camPos (0.0, 0.0, 0.0) 24.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (2.2, 2.0, 2.2) 0.58 0.44))
        { viewTuning = Just noBorder }
  -- 5. 渲染为二维盒子（noSilhouette 取消外轮廓黑边，呈现纯光泽曲面）
  renderScene viewSpec vp (meshNode coloredMesh mat noSilhouette)
```

### 4.4 从临时网格到整页输出

完整程序的 `renderPreview` 先创建 `review/`，再为三个阶数生成 OBJ。`writeChmutovObj` 写出顶点、解析法线和面，同时按三角形角点顺序返回颜色。`buildDemo` 在同一会话内导入并渲染三个网格，用 `hcatSep 36.0` 排列布局盒，再写出 PDF 和 SVG。`finally` 在绘图会话结束时删除临时 OBJ。

```haskell
buildDemo :: [(Pt3, FilePath, [(Double, Double, Double)])] -> Draw ()
buildDemo specs = do
  panels <- mapM (\(cam, p, cols) -> renderChmutovPanel cam p cols) specs
  let page = hcatSep 36.0 panels
  pdf "review/chmutov_surface_demo.pdf" page
  shipoutSvg "review/chmutov_surface_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  tmpDir <- getTemporaryDirectory
  let objSpecs =
        [ (4, 34, 1.16, (5.2, 5.2, 2.95), tmpDir </> "mathdraw_chmutov_d4.obj")
        , (6, 44, 1.10, (5.2, 5.2, 3.10), tmpDir </> "mathdraw_chmutov_d6.obj")
        , (8, 54, 1.07, (5.2, 5.2, 3.25), tmpDir </> "mathdraw_chmutov_d8.obj")
        ]
      cleanup = mapM_ (\(_, _, _, _, p) -> removeFile p) objSpecs
  loaded <- mapM (\(d, n, b, cam, p) -> do
    cols <- writeChmutovObj p d n b
    return (cam, p, cols)) objSpecs
  res <- runMathDrawDefault (buildDemo loaded) `finally` cleanup
  case res of
    Right () -> putStrLn "Rendered review/chmutov_surface_demo.pdf and .svg"
    Left err -> do
      putStrLn ("ChmutovSurfaceDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
```

看完整源码请打开 [ChmutovSurfaceDemo.hs](../examples/plain/haskell/ChmutovSurfaceDemo.hs)。

---

## 5. 下一步探索

- 想用内置参数曲面（`meshParamSurface`）、旋转体（`meshRevolve`）、扫掠（`meshSweep`）或布尔运算（`meshBool`）直接构造几何体？翻阅 [`docs/PLAIN.zh-CN.md`](PLAIN.zh-CN.md)。
- 想在三维曲面表面贴 LaTeX 公式（`wrapOnto`）、画虚实消隐空间曲线（`silBoth`）或绘制带正交投影的教材插图？翻阅 [`docs/COOKBOOK.zh-CN.md`](COOKBOOK.zh-CN.md)。
- 想查阅任意记录字段与构造子的完整定义？直接搜索 [`docs/PRIMITIVES.zh-CN.md`](PRIMITIVES.zh-CN.md)。

### 文字和出版

`MathDraw.Plain` 中的 `assetText (defaultTextSpec { textSizePt = 12 }) black "AV"` 只向外层交接资产。相同文字需要度量、轮廓或多种颜色时，直接复用 `shapeText` 的结果。按自然尺寸贴印时，将墨迹框左下角偏移加到基线。默认字号 10 bp，采用标准字偶距和连字，缺字会报错。空格会改变前进量。多行按基线分开排版，见[完整示例](../haskell/test/TextSpec.hs)。

`pdf "plot.pdf" panel` 采用首选嵌入模式，丢弃成功报告。需要核对嵌入和映射时，用 `report <- shipoutPdf "plot.pdf" (PdfSpec PdfRequireEmbedded Nothing) panel`。详见[原语手册](PRIMITIVES.zh-CN.md#单段文字与-pdf-策略)。
