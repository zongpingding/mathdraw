# MathDraw 新手入门手册（`QUICKSTART`）

> English version: [`QUICKSTART.md`](QUICKSTART.md)

本手册面向**第一次接触 MathDraw** 的用户，沿着**「二维：点 → 线（含裁剪填充）→ 三维：面 → 体」**的递进路线，带你完成从查文档、编译运行到绘制出版级矢量数学图形的全流程。

---

## 1. 先学会查文档：该看哪份、怎么看

MathDraw 遵循类似 TeX 的分层设计：日常绘图只需要 `import MathDraw.Plain` 一个模块；文档则按用途拆分，遇到不同问题直接查对应手册即可：

| 你的目标 | 打开哪份文档 |
| --- | --- |
| 第一次上手、照着例子跑通第一张 2D / 3D 图 | 本手册 `docs/QUICKSTART.zh-CN.md` |
| 查找日常绘图函数、默认配置（`default*`）、管道修改器（`with*`）、向量/矩阵工具 | [`docs/PLAIN.zh-CN.md`](PLAIN.zh-CN.md) |
| 查找教材/论文示意图常见写法与避坑技巧（正交相机、标注居中、斜平面绕序等） | [`docs/COOKBOOK.zh-CN.md`](COOKBOOK.zh-CN.md) |
| 查询所有底层原语、记录类型的**完整字段列表**与枚举的**全部构造子** | [`docs/PRIMITIVES.zh-CN.md`](PRIMITIVES.zh-CN.md) |
| 使用 Giac 符号计算（CAS）或排查协议问题 | [`docs/CAS_ADAPTER.md`](CAS_ADAPTER.md) |
| 了解 Rust 内核、消隐（HLR）与导出器架构 | [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) |

### 1.1 怎么读函数的类型签名与参数说明

Haskell 函数签名用 `->` 分隔各个参数，**最后一个类型是返回值**。例如在 `PLAIN.zh-CN.md` 中看到：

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

### 1.2 怎么知道一个参数有哪些可用选项（构造子与记录字段）

当你看到某个参数类型是 `ShadingMode`、`PathCmd` 或 `MaterialSpec`，想知道「它到底能填哪些值」时，直接在 [`PRIMITIVES.zh-CN.md`](PRIMITIVES.zh-CN.md)（或 `haskell/src/MathDraw/Core/Types.hs`）搜索该类型名，看它的 `data` 定义即可：

- **枚举/和类型（Sum Type）**：`|` 分隔的每一个大写名称都是一个**可用构造子**。例如：
  ```haskell
  data ShadingMode = Faceted | Gouraud | Cel
  data PathCmd
    = MoveTo Pt2
    | LineTo Pt2
    | CubicTo Pt2 Pt2 Pt2
    | QuadTo Pt2 Pt2
    | ArcTo Double Double Double Bool Bool Pt2
    | ClosePath
  ```
  看到定义就知道：`withShading` 可以填 `Faceted`（平面分面）、`Gouraud`（平滑高洛德着色）或 `Cel`（卡通分阶着色）；构造二维路径可以组合 `MoveTo`、`LineTo`、`CubicTo`、`ClosePath` 等。
- **记录类型（Record Type）**：大括号 `{ ... }` 里列出了全部字段与类型。日常无需手写全部字段，先用 `PLAIN` 提供的 `default*`（如 `defaultMaterial`、`defaultView`、`defaultTuning`），再用记录更新语法 `{ 字段 = 新值 }` 只改关心的那一项即可：
  ```haskell
  let noBorder = defaultTuning { tunPanelBorderWidthPt = 0.0 }
      glossy   = defaultMaterial { matShininess = 32.0 }
  ```

---

## 2. 编译与运行环境（假设已安装 `mathdraw` 命令行工具）

MathDraw 采用「**后台几何守护进程 + Haskell 绘图客户端**」架构：守护进程负责几何计算、消隐与矢量导出，Haskell 程序负责描述场景并向守护进程发送指令。

### 第 1 步：检查安装环境

```bash
mathdraw --check
# 若后续需要渲染 LaTeX（含 dvisvgm）或 Typst 公式，追加 --strict 检查：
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

之后只需把下文的两份源码替换到 `Main.hs`（或在 `.cabal` 中新增 `executable` 条目），再次执行 `cabal run --offline` 即可生成对应的 `.pdf` 和 `.svg` 矢量文件。

> 如果你就在 MathDraw 源码仓库内开发，直接把 `.hs` 放入 `examples/plain/haskell/`，并在 `examples/plain/haskell/mathdraw-examples.cabal` 末尾追加一个 `executable` 条目，然后运行 `cabal run <可执行文件名>` 即可。

---

## 3. 第一部分：二维图形（点 → 线 + 裁剪区域填充）

下面我们用纯 `MathDraw.Plain` 从零复刻一张综合二维函数图，涵盖**坐标网格、坐标轴箭头、点与文字标注、直线/显式函数/高频振荡曲线/参数椭圆、数值求交**，以及用**原生二维裁剪路径实现斜线与网格剖面填充**。

![二维综合示例渲染效果](assets/quickstart_2d.png)

### 3.1 建立画布与数学坐标映射

`MathDraw` 的二维叠层（`Overlay2DLayer`）统一以 PostScript 点（`pt`）为单位，左下角为 `(0, 0)`，`+X` 向右、`+Y` 向上。我们把数学区域 $[-8, 8]^2$ 线性映射到 $360\,\text{pt} \times 360\,\text{pt}$ 的正方形画布上：

```haskell
canvasSize :: Double
canvasSize = 360.0

scalePt :: Double
scalePt = canvasSize / 16.0

toPt :: Pt2 -> Pt2
toPt (x, y) = ((x + 8.0) * scalePt, (y + 8.0) * scalePt)
```

有了 `toPt` 之后，所有数学坐标都可以先用自然数学值计算，再在生成 `PathCmd` 时统一转为画布坐标：

```haskell
polylineCmds :: [Pt2] -> [PathCmd]
polylineCmds []       = []
polylineCmds (p : ps) = MoveTo (toPt p) : map (LineTo . toPt) ps

polygonCmds :: [Pt2] -> [PathCmd]
polygonCmds [] = []
polygonCmds ps = polylineCmds ps ++ [ClosePath]

strokePath :: Color -> Double -> [Pt2] -> Path2DItem
strokePath col w pts = Path2DItem (polylineCmds pts) Nothing (Just (strokeSolid col w))

fillPolygon :: Color -> [Pt2] -> Path2DItem
fillPolygon col pts = Path2DItem (polygonCmds pts) (Just col) Nothing
```

### 3.2 「点」：网格原点、样式标记与文字标注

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

文字标注使用内置零依赖字体 `assetText` 生成 `Asset2D`，再通过 `StampedAsset2D` 贴到指定像素坐标上：

```haskell
aO  <- assetText defaultTextSpec "O = (0, 0)"       9.5 black
aA1 <- assetText defaultTextSpec "A1 = (-4cm, 4em)" 9.5 redCol
aA2 <- assetText defaultTextSpec "A2 = (-4cm, 4cm)" 9.5 blueCol
```

> **提示（渲染真 LaTeX / Typst 数学公式）**：如果本机已安装 LaTeX（含 `dvisvgm`）或 Typst，只需把 `assetText defaultTextSpec "p1" 9.0 black` 替换为 `assetTex defaultTexSpec "$p_1$"` 或 `assetTypst defaultTypstSpec "$p_1$"`，即可直接输出斜体下标公式。

### 3.3 「线」：直线、显式函数、参数曲线与数值求交

1. **直线**：直接给出两点坐标，如橙色直线 $y = 2x + 1$（$x \in [-3, 3]$）与青色直线 $y = -0.9x + 7$（$x \in [-1, 7.6]$）。
2. **显式函数与奇点处理**：
   - 绿色指数曲线 $y = x e^{-x}$ 在 $[-1.5, 7.5]$ 上均匀采样 320 点。
   - 黑色高频振荡曲线 $y = 3\sin(1/x)$ 在 $x = 0$ 处有奇点，因此拆成 $[-7, -0.018]$ 与 $[0.018, 7.8]$ 两段各采样 750 点（总计 1500 点），避免在原点处错误连线。
3. **参数曲线**：红色椭圆 $(7\sin t, 4\cos t)$ 在 $t \in [0, 2\pi]$ 上采样 240 点闭合。
4. **纯 Haskell 数值求交**：写一个 6 行二分法 `bisectRoot`，即可把 $p_1 \sim p_4$ 以及橙色直线与椭圆的两个交点精确求出来，无需手工硬编码坐标：

```haskell
bisectRoot :: (Double -> Double) -> Double -> Double -> Double
bisectRoot f = go (50 :: Int)
  where
    go 0 a b = 0.5 * (a + b)
    go k a b =
      let m = 0.5 * (a + b)
      in if f a * f m <= 0.0 then go (k - 1) a m else go (k - 1) m b
```

### 3.4 区域裁剪与剖面线填充（`Overlay2DLayer`）

`Overlay2DLayer` 的第 1 个字段 `overlayClip :: Maybe [PathCmd]` 支持原生矢量裁剪路径：
- **右侧黑色 45° 斜线**：把 $y = xe^{-x}$ 在 $[2, 8]$ 与 $x$ 轴围成的闭合多边形作为 `overlayClip`，在层内画一组 $+45^\circ$ 平行线；
- **左侧橙色交叉网格（crosshatch）**：把 $y = 3\sin(1/x)$ 在 $[-6, -2]$ 与 $x$ 轴围成的闭合多边形作为 `overlayClip`，在层内同时画 $+45^\circ$ 与 $-45^\circ$ 两组橙色平行线。

最后用 `mconcat` 按「底层网格与坐标轴 → 两个裁剪填充层 → 顶层曲线、交点与标注」的顺序叠合，再把 `tunPanelBorderWidthPt` 设为 `0.0` 去掉外框，调用 `renderScene` 与 `shipoutPdf`/`shipoutSvg` 导出即可。

> 完整可运行源码见仓库中的 [`examples/plain/haskell/Quickstart2DDemo.hs`](../examples/plain/haskell/Quickstart2DDemo.hs)。

---

## 4. 第二部分：三维图形（面 → 体：Chmutov 代数曲面）

进入三维后，我们直接复刻经典的 **$d = 4, 6, 8$ 三联 Chmutov 代数曲面**，展示如何把隐式曲面离散为光滑法线网格，再组装成带高洛德着色、高光与彩虹高度映射的出版级三维实体图。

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
   把每个网格顶点精确拉到 $f_d(\mathbf{p}) = 0$ 上，并赋予解析梯度法线 $\mathbf{n}(\mathbf{p})$。
2. **统一外法向绕序**：对每个跨零网格边生成的四边形按短对角线剖分为两个三角形，并检查 $(p_b - p_a) \times (p_c - p_a)$ 与顶点法线之和的点积符号，确保所有面片绕序一致朝外。
3. **按高度 $z$ 连续彩虹着色**：将顶点高度归一化到 $[0, 1]$，通过 7 段线性插值（紫 → 宝蓝 → 青 → 薄荷绿 → 暖黄 → 珊瑚橙 → 正红）生成逐顶点 RGB 颜色列表。

### 4.3 「体」：导入实体、材质光照与三联排版

把带 `v` 与 `vn` 的网格写入临时 `.obj` 后，用 `MathDraw.Plain` 的几行高阶 API 即可完成三维实体渲染与拼版：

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

最后把 $d = 4, 6, 8$ 三个 `Box2D` 用水平排版组合子 `hcatSep 36.0` 并排拼接并导出：

```haskell
let page = hcatSep 36.0 panels
shipoutPdf "review/chmutov_surface_demo.pdf" Nothing page
shipoutSvg "review/chmutov_surface_demo.svg" page
```

> 完整可运行源码见仓库中的 [`examples/plain/haskell/ChmutovSurfaceDemo.hs`](../examples/plain/haskell/ChmutovSurfaceDemo.hs)。

---

## 5. 下一步探索

- 想用内置参数曲面（`meshParamSurface`）、旋转体（`meshRevolve`）、扫掠（`meshSweep`）或布尔运算（`meshBool`）直接构造几何体？翻阅 [`docs/PLAIN.zh-CN.md`](PLAIN.zh-CN.md)。
- 想在三维曲面表面贴 LaTeX 公式（`wrapTex`）、画虚实消隐空间曲线（`silBoth`）或绘制带正交投影的教材插图？翻阅 [`docs/COOKBOOK.zh-CN.md`](COOKBOOK.zh-CN.md)。
- 想查阅任意记录字段与构造子的完整定义？直接搜索 [`docs/PRIMITIVES.zh-CN.md`](PRIMITIVES.zh-CN.md)。
