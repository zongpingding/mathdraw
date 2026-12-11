# 纯矢量 3D 数学绘图引擎架构与 Haskell EDSL 推进文档（v7）

本文档整理了面向「**纯核心 Haskell EDSL 前端 + Rust 核心几何/渲染引擎 + Giac 开源符号计算 + 可插拔公式排版接口 + 复杂纯矢量 3D PDF 输出**」绘图系统的核心工程准则、双层架构、无扩展纯核心 Haskell EDSL 样例、关键子系统细节、特性边界与分阶段推进路线。

## 1. 项目目标与核心工程准则

### 1.1 核心定位

填补现有 TeX 数学绘图工具链（如 TikZ/PGF、[luadraw](https://github.com/pfradin/luadraw)、[Asymptote](https://asymptote.sourceforge.io/asymptote_tutorial.pdf)）在**复杂 3D 纯矢量输出**与**纯函数式可编程性**上的空白：

- **全程纯矢量**：不依赖 POV-Ray 等位图光栅回退，无论是理工科经典的「网格片轮廓 + 半透明」风格，还是平滑光照渐变、穿透遮挡、隐藏虚线与复杂 2D 渲染内容向 3D 曲面的映射，均优先输出无限放大清晰的纯矢量 PDF。
- **实时增量体验**：Haskell 侧通过 `ghcid` / 常驻 GHCi 会话快速热求值生成 Scene IR，通过本地 IPC 发送给常驻 Rust 核心引擎实现准实时预览。
- **开源可控与后端透明**：采用开源 Haskell/Rust/C++ 技术栈（可接受 GPLv3 协议）；底层符号引擎、几何求解器与公式排版后端全部接口化，默认自动路由且**向用户完全透明开放显式覆盖**。
- **纯核心 Haskell EDSL**：坚持使用标准 Haskell 核心语言特性（避免过度依赖 GHC 语言扩展和运算符重载），用简单、透明、报错友好的纯函数与代数数据类型（ADT）构建 Scene IR。

### 1.2 核心工程铁律

1. **优先复用成熟库（Buy/Reuse Over Build）**：尽量使用经过行业检验的高质量开源库；对于编译器前端、符号计算、精确 3D 网格布尔/切分、BVH 碰撞/射线检测、2D 精确布尔裁剪、字体轮廓解析与 PDF 编解码等高风险底层算法，绝不轻易手写。
2. **微核 + 独立上层库分层（Minimal Core + External Stdlib）**：Rust 内核只暴露极简、正交的底层 Scene IR 与几何/渲染原语；面向数学/物理/几何用户的上层高频接口全部拆分为独立的 Haskell 模块（`MathDraw.Std.*`），按需导入。
3. **接口抽象优先于具体引擎绑定**：公式排版引擎（如 `realtime-tex`、`dvisvgm` 等）与几何求解器（轻切分、`Manifold`、`CGAL`）均通过抽象接口接入，不把核心渲染管线写死在任何单一外部实现上。
4. **克制 Haskell 语言特性（Keep Haskell Simple）**：优先使用标准 Haskell2010 / GHC2021 核心特性（ADT、模式匹配、普通记录前缀、标准 `String`、`Either`、基础 Typeclass），尽量不使用 `QuasiQuotes`、`OverloadedRecordDot`、`OverloadedStrings`、`DuplicateRecordFields` 等扩展，保证代码可读性、编译速度与清晰的类型报错。
5. **Object-Last 柯里化接口约定**：所有样式、变换与几何操作函数统一将**被操作的几何对象放在最后一个参数位置**（如 `translate :: Vec3 -> Geometry3D -> Geometry3D`、`strokeWidth :: Double -> Style -> Style`），使任意 `fn param` 经柯里化后自然成为一等公民变换函数 `a -> a`，既可接入 `|>` 管道，也可通过 `>>>` 自由组合或直接传给 `map`/`foldl`。

## 2. 总体系统架构与成熟库选型

系统采用 **Haskell EDSL 前端（IR 构建）+ Rust 核心引擎（计算与纯矢量渲染）** 双层解耦架构，两者通过本地 Unix Socket（MessagePack / FlatBuffers 序列化 Scene IR）或 C FFI 通信：

```mermaid
flowchart LR
    IN["外部数据源 (CSV / JSON / SVG / PNG / OBJ)"] --> B
    STD["Haskell 上层库 (MathDraw.Std.*)"] --> A
    A["纯核心 Haskell EDSL 源码 (.hs)"] --> B["GHCi / ghcid 热求值 -> 序列化 Scene IR"]
    B -->|"Unix Socket / FFI (严格求值边界)"| C["Rust 核心调度层 (Scene IR + Hash 缓存)"]
    C --> D["符号计算 Trait (默认 Giac / 可插拔)"]
    C --> E["公式排版 Trait (FormulaProvider: 预留 realtime-tex 等)"]
    D --> F["3D 几何与消隐层 (轻切分 / Manifold / CGAL + parry3d + i_overlay)"]
    E --> F
    F --> G["独立渲染层 (Lighting + Material) & 统一纯 Rust PDF 写入 (pdf-writer / krilla)"]
    E -.->|"Track 1: 原生 2D 悬浮标注"| G
    G --> OUT["多格式导出 (PDF / SVG / OBJ / glTF / CSV)"]
```

### 各层成熟库与抽象接口选型矩阵

| 架构层级 | 首选实现 / 抽象接口 | 备选 / 扩展实现 | 核心职责与选型依据 |
| :--- | :--- | :--- | :--- |
| **前端 EDSL** | **纯核心 Haskell EDSL**（无重型 GHC 扩展，配合 `ghcid`） | 未来可基于 Scene IR 另挂轻量前端 | 零编译器维护成本，自带模式匹配、HM 类型推导、惰性求值、`Either` 与清晰报错 |
| **符号计算层** | `trait SymbolicBackend`：默认 **[Giac / Xcas](https://www-fourier.univ-grenoble-alpes.fr/~parisse/english.html)**（GPLv3） | `SymEngine` / [Woxi](https://github.com/ad-si/Woxi) / 外部 Wolfram 插件 | GeoGebra 底层内核；强于多元多项式、Gröbner 基、微积分与 ODE |
| **公式排版层** | **`trait FormulaProvider`（先预留统一轮廓接口）** | 后续接入 [realtime-tex](https://github.com/HenryXiaoYang/realtime-tex) / `dvisvgm` / Typst 等 | 只需输出排布好的 2D 字形轮廓与规则线（`VectorLayout2D`），即可无缝对接 `wrapOnto` |
| **3D 切分与布尔** | **默认自动路由 + 用户可显式 `withSolver`**：轻切分 / [Manifold](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Felalish%2Fmanifold) | **CGAL**（GPLv3，保留候选）/ [OCCT HLRBRep](https://www.google.com/search?q=https%3A%2F%2Focct3d.com%2Fdev%2Fdoc%2Frefman%2Fhtml%2Fannotated.html) | 兼顾毫秒级实时预览、复杂实体水密布尔与后端完全透明可控 |
| **可见性与 2D 裁剪** | Rust `parry3d`（BVH/射线）+ `i_overlay`（2D 精确布尔） | 参考 Blender Grease Pencil `Line Art` 屏幕空间 Tile 遮挡方案 | 工业级 BVH 加速遮挡判定与整数精度 2D 矢量裁剪，精确分离 `visible`/`hidden` 路径 |
| **矢量 PDF 输出** | **纯 Rust [pdf-writer](https://www.google.com/search?q=https%3A%2F%2Fdocs.rs%2Fpdf-writer%2Flatest%2Fpdf_writer%2Ftypes%2Findex.html)（+ [krilla](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2FLaurenzV%2Fkrilla)）** | [Cairo](https://www.google.com/search?q=https%3A%2F%2Fwww.cairographics.org%2Fmanual%2Fcairo-cairo-pattern-t.html)（`cairo-rs`） | Typst 生产验证；同一写入管线同时支持「网格片轮廓 + 半透明」与 PDF 原生 Type 4/6 渐变 |
| **通用数据 I/O** | `csv`、`serde_json`、`image`、`tobj`/`stl_io`/`gltf` + `usvg` | 按需扩展 | 直接复用 Rust 生态最成熟的格式解析与序列化库 |

## 3. 纯核心 Haskell EDSL 分层设计与样例

### 3.1 底层核心原语 vs. 独立上层用户库

- **底层核心原语（`MathDraw.Core`）**：对应 Rust Scene IR 的最小正交原语——2D/3D 几何构造与向量变换（借鉴 `diagrams` 的 `translate (r2 (dx, dy))` / `translate3d (r3 (dx, dy, dz))`）、自动路由切分/布尔及公开的 `withSolver` 后端覆盖、`wrapOnto` 与逆向 `unwrapUV`（`UV -> 2D`）、`camera`、`lighting`、`material`、`render2d :: Scene3D -> Diagram2D`、普通函数接口 `sym :: String -> SymExpr` 与 `tex :: String -> Formula2D`、`Either DrawError a` 错误处理与 `input`/`output` 边界算子。
- **独立上层用户库（`MathDraw.Std.*`）**：全部以普通 Haskell 模块编写，全面覆盖并超越 [luadraw（v3.8）](https://github.com/pfradin/luadraw) 生态：

| 上层 Haskell 模块 | 覆盖的 `luadraw` 对应能力 | 核心高层接口规划 |
| :--- | :--- | :--- |
| **`MathDraw.Std.Surfaces`** | `line2tube`, `section2tube`, `curve2cylinder`, `curve2cone`, `rotcurve` | `sweep`（**同时支持封闭截面与开放截面曲线**，RMF 无扭结标架）、`revolve`（支持非整圈剖开）、`extrude`、`cone`、`loft` |
| **`MathDraw.Std.Plot`** | `Daxes`, `Dcartesian`, `Dimplicit`, `Dinequalities`, `luadraw_linprog` | `axes2d`/`axes3d`、`plot2d`、`implicit2d`、`region2d`（多不等式/线性规划可行域填充） |
| **`MathDraw.Std.Fields`** | `luadraw_fields`（向量场、梯度场、磁感线） | `vectorField2d`、`vectorField3d`、`streamlines`（结合 Giac 梯度与 RK45 数值积分） |
| **`MathDraw.Std.Decorations`** | `luadraw_decorations`（`Dangle3d`, `Dmarkseg3d`, `Darc3d`） | `rightAngle`/`rightAngle3d`、`angleArc`/`angleArc3d`、`tickMark`、`parallelMark` |
| **`MathDraw.Std.Layout`** | 多 3D 对象并排与网格排版 | 借鉴 `diagrams`：基于包络（Envelope）的水平并排 `|||`、垂直堆叠 `===`、隐形占位原语 `strutX`/`strutY` 与 `grid` |
| **领域扩展包** | `luadraw_spherical`, `luadraw_hyperbolicg`, `luadraw_mol` | `MathDraw.Std.Spherical`、`MathDraw.Std.Hyperbolic`、`MathDraw.Std.Mol` |

### 3.2 特性边界与纯矢量取舍

1. **惰性求值（Lazy Evaluation）**：在 Haskell 侧构建 Scene IR 时天然生效；但**跨进程/FFI 边界（Giac、Manifold、`input.*`）必须强制严格求值**，避免空间泄漏与报错时机错乱。
2. **`sweep` 封闭与开放截面支持**：
   - 传入**封闭 2D 曲线**（如 `circle 0.35`）时，扫掠生成管状壳体，可选 `sweepCap = True` 封口为水密实体（`WatertightSolid`）；
   - 传入**开放 2D 曲线**（如圆弧、抛物线、折线段）时，扫掠生成开放带状曲面（`OpenSheet`），同样附带平滑法向量与规则 $(u, v)$ 参数坐标，可直接 `wrapOnto`。
3. **`UV -> 2D` 变换**：原生支持**参数曲面 UV 展平（`unwrapUV`，`wrapOnto` 的逆操作）**与 **3D 相机投影（`render2d`）**；**放弃**对无 UV 外部 OBJ 复杂网格做自动低畸变 UV 展开。
4. **独立渲染层（`lighting` & `material`）的纯矢量取舍**：
   - ✅ **保留并独立成层**：`lighting`（平行光方向、环境光、漫反射、多光源）与纯矢量友好 `material`（`baseColor`、`opacity`、`specular`、`celBands` 分层色带、`meshEdge` 网格轮廓线）。
   - ❌ **纯矢量 PDF 下放弃物理 PBR 金属度（如 `metallic = 0.8`）**：真实金属反射与尖锐菲涅尔高光超出 PDF Type 4 顶点级 Gouraud 插值的物理极限；若需真实 PBR，应通过 `outputGltf` 交由外部光栅/光追引擎。

### 3.3 纯核心 Haskell EDSL 样例（零 LANGUAGE 扩展，Object-Last 柯里化风格）

下面这份样例**不开启任何 GHC 语言扩展**，完全基于标准 Haskell 核心特性（普通函数、ADT、记录字段前缀、`Either`、`Data.Function.(&)` 别名为 `|>`、`Control.Arrow.(>>>)`），并采用 `diagrams` 风格的 `translate (r2/r3 ...)` 与 `strutX`/`strutY`：

```haskell
module VivianiDemo (main) where

import Control.Arrow         ((>>>))
import MathDraw.Core
import MathDraw.Std.Layout   (strutX, strutY, (|||), (===))
import MathDraw.Std.Plot     (axes2d)
import MathDraw.Std.Surfaces (Profile (..), sweep)

-- 1. 标准 Haskell 类型签名 + Typeclass 多态 + 模式匹配
describeGeometry :: (RealFloat a) => Geometry3D a -> String
describeGeometry geom = case geom of
  Sphere   _ r | r > 1.5   -> "Large Sphere"
               | otherwise -> "Small Sphere"
  Cylinder _ _ r _         -> "Cylinder (r=" ++ show r ++ ")"
  _                        -> "Composite Mesh"

-- 2. 使用 Either DrawError 处理错误，全程 Object-Last 柯里化管道
buildScene :: Either DrawError Diagram2D
buildScene = do
  let cyl    = cylinder defaultCyl { cylCenter = (1, 0, 0), cylRadius = 1.0, cylHeight = (-2.2, 2.2) }
      helix  = curve3d (\t -> (cos t, sin t, 0.35 * t)) (0, 4 * pi)

      -- sweep 同时支持封闭截面（ClosedProfile）与开放曲线截面（OpenProfile）
      pipe   = helix |> sweep (ClosedProfile (circle 0.35)) defaultSweep { sweepCap = True }
      ribbon = helix |> sweep (OpenProfile   (arc2d 0.35 (-pi / 3) (pi / 3))) defaultSweep

  viviani <- symIntersectCurve (sym "x^2 + y^2 + z^2 == 4")
                               (sym "(x - 1)^2 + y^2 == 1")

  -- 默认自动路由求解器，也可通过 withSolver 透明显式指定
  cutRes  <- cyl
               |> withSolver Manifold
               |> cutByPlane (planeZ 0.6) defaultCut { cutCap = True }

  let cylLower = cutLower cutRes
      cylUpper = cutUpper cutRes |> translate3d (r3 (0, 0, 0.7))

  -- 任意 `fn param` 都是柯里化后的变换函数 (a -> a)，可用 >>> 自由组合复用
  let facetedMat =
        material defaultMat
          { matBaseColor = withAlpha 0.55 warmgray
          , matSpecular  = 0.15
          , matMeshEdge  = Just (stroke slate |> withAlphaStroke 0.4 |> strokeWidth 0.3)
          }
          >>> transparency PerFacet
          >>> silhouette (solid 0.9) (Just (dashed 0.4))

      sceneLight =
        lighting defaultLight
          { lightDir     = (1, 1, 2)
          , lightAmbient = 0.30
          , lightDiffuse = 0.70
          }

      camMain =
        camera defaultCamera
          { camEye        = (5, 4, 3)
          , camTarget     = (0, 0, 0)
          , camProjection = Perspective 35
          }

  -- 公式排版走抽象 FormulaProvider 接口，wrapOnto 只依赖其输出的 2D 矢量轮廓
  formulaOnCyl <-
    tex "(x - 1)^2 + y^2 = 1"
      |> layoutToPaths
      |> wrapOnto cylLower (uvRect (-0.3, 1.4) (-0.6, -0.1)) defaultWrap { wrapLift = 0.005 }
      |> fmap (fill3d black (Just (withAlpha 0.25 gray)))

  let curve3dNode =
        viviani
          |> sample 200
          |> stroke3d (crimson |> strokeWidth 1.6)
                      (Just (withAlphaStroke 0.4 crimson |> dashed 1.0))

  -- 视图 A：主 3D 场景
  let viewA =
        ( (cylLower |> facetedMat)
       <> (cylUpper |> facetedMat)
       <> curve3dNode
       <> formulaOnCyl
       <> label3d (evalCurve viviani (pi / 3)) (tex "\\Gamma = S^2 \\cap C")
        )
          |> sceneLight
          |> camMain
          |> render2d

  -- 视图 B：封闭管道与开放带状扫掠曲面
  let viewB =
        ( (pipe |> facetedMat)
       <> (ribbon |> translate3d (r3 (2.2, 0, 0)) |> facetedMat)
        )
          |> sceneLight
          |> camera defaultCamera { camEye = (4, -3, 3), camTarget = (1, 0, 2) }
          |> render2d

  -- 视图 C：UV -> 2D 参数域展开（支持 translate (r2 ...) 做 2D 位移）
  unwrapped <- unwrapUV cylLower (curve3dNode <> formulaOnCyl)
  let viewUV = axes2d (-pi, pi) (-2.2, 2.2) <> (unwrapped |> translate2d (r2 (0, 0)))

  -- 纵横组合布局：strutX / strutY 作为普通隐形 Diagram2D 参与 ||| 与 === 组合
  Right ( (viewA ||| strutX 12 ||| viewB)
            === strutY 14
            === viewUV
        )

main :: IO ()
main = case buildScene of
  Left err  -> putStrLn ("Render Error: " ++ formatError err)
  Right fig -> outputPdf "viviani_layout.pdf" fig
```

## 4. 核心子系统技术细节

### 4.1 解耦的公式排版接口（`FormulaProvider`）与通用曲面映射（`wrapOnto` / `unwrapUV`）

- **抽象公式排版接口（不强绑 `realtime-tex`）**：
  Rust 内核只定义最小抽象 `trait FormulaProvider { fn layout_tex(&self, source: &str) -> Result<VectorLayout2D, EngineError>; }`。任何能把 TeX 字符串排布成「2D 字形贝塞尔轮廓 + 数学规则线（分式线/根号）+ 包围盒」的引擎（未来无论是你改造的 `realtime-tex`、`dvisvgm`、还是其他 TeX/Typst 排版后端）都能即插即用。当前只需优先跑通通用的 `VectorLayout2D -> wrapOnto` 管线。
- **几何与复杂 2D 渲染效果解耦、延迟求值**：
  1. **映射阶段（Geometry Pass）**：公式轮廓、2D 曲线、SVG 与位图在映射阶段不写死 PDF 指令，仅做 2D $\to$ 3D 变换并保留每个顶点的原 2D 参数 $(u, v)$（或弧长 $t$）与样式句柄；逆向 `unwrapUV` 则将曲面上的参数对象展平回 2D 平面。
  2. **导出阶段（PDF Emit Pass）自动分流**：纯色、虚线、沿路径渐变、2D 线性/径向/网格渐变直接按 $(u, v)$ 采样输出纯矢量或 **PDF Shading Type 4（Gouraud）**；高斯模糊、滤镜、位图贴图等像素级效果自动走「曲面可见投影区逆向 UV 采样 + 纯矢量外轮廓 PDF Clipping」兜底。

### 4.2 3D 实体切分与透明求解器路由（默认自动 + 用户开放 `withSolver`）

引擎默认按「输入拓扑类型 + 操作语义」自动选择最优后端，同时**正式向用户开放 `withSolver` 选项**，确保底层后端完全透明可控：

| 求解器选项 | 默认触发条件（`Auto` 模式） | 典型耗时与特性 |
| :--- | :--- | :--- |
| **`LightCut`**（轻量边求交切分 + `earcutr` 封盖） | 开放曲面 / 无厚度网格的 `cutByPlane`、`cutByImplicit` | < 1 ms；支持开放曲面，避免 Manifold 拒绝非流形开放网格 |
| **`Manifold`**（[elalish/manifold](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Felalish%2Fmanifold)） | 闭合水密实体的 `union`/`intersect`/`difference` 与复杂穿透封盖 | 1 ~ 5 ms（万级面片），惰性求值 + DAG 缓存，支持属性/UV 保留 |
| **`CGAL`**（保留候选，GPLv3） | 极端退化非流形或用户通过 `withSolver CGAL` 显式指定 | 百毫秒至秒级，作为精确算术兜底候选 |

### 4.3 3D 纯矢量消隐与空间交线

- **面片消隐**：利用 `parry3d` BVH 筛出发生穿透或循环遮挡的局部面片簇，仅对冲突簇做精确切分与局部 BSP 排序，解决画家算法穿透穿帮与半透明叠色问题，同时避免全局 BSP 面片膨胀。
- **曲线与曲面映射内容可见性**：空间曲线、轮廓线与映射后的矢量路径统一走 `parry3d` BVH + `i_overlay` 2D 精确裁剪（同时可借鉴 **Blender Grease Pencil `Line Art`** 的屏幕空间 Tile 网格加速 + 多级遮挡计数 Occlusion Level + 线段链式缝合 Chaining 架构，见 [Blender Line Art 隐藏边机制](https://blender.stackexchange.com/questions/274412/line-art-how-to-show-the-hidden-edges-those-which-usually-are-dotted-in-techni)），精准分离 `visible` 与 `hidden` 路径。
- **空间交线（SSI）**：代数曲面优先 Giac 符号消元；通用曲面走网格求交兜底；光滑交线结合 Giac 符号梯度叉积 $\mathbf{t} = \nabla F_1 \times \nabla F_2$ 做预测校正追踪并拟合为 PDF 贝塞尔曲线。

### 4.4 独立渲染层与统一单管线纯矢量 PDF 输出

「理工科网格片轮廓风格」与「平滑渐变风格」**完全共享同一套上游与 PDF 写入管线**，由独立的 `Lighting` + `Material` 渲染层统一计算着色，仅在 PDF 写入阶段按 `ShadingMode` 分发：

- **默认主打模式（`Faceted` 网格片轮廓 + 半透明）**：基于纯 Rust `pdf-writer`（+ `krilla`）输出多边形填充路径与 `ExtGState` 透明度；通过**共享边去重**杜绝半透明公共边叠加发黑；同时支持 `PerFacet`（逐片透明）与 `IsolatedGroup`（PDF 原生 Transparency Group 整体均匀半透明）。
- **进阶平滑渐变模式（`SmoothMesh`）**：在同一写入器内按需输出 **PDF Shading Type 4（Gouraud）** 或 **Type 6/7（Coons Patch）**，并支持纯矢量友好的 `celBands` 分层色带。

## 5. Scene IR 与核心抽象接口草案（Rust 侧）

```rust
/// 抽象公式排版接口：解耦 realtime-tex 与其他 TeX 引擎
pub trait FormulaProvider: Send + Sync {
    fn layout_tex(&self, source: &str) -> Result<VectorLayout2D, EngineError>;
}

/// 公开给用户的几何求解器选项（默认 Auto，支持透明覆盖）
pub enum GeometrySolver {
    Auto,
    LightCut,
    Manifold,
    Cgal,
}

pub struct Scene3D {
    pub camera: Camera,
    pub lighting: LightingConfig,
    pub surfaces: Vec<SurfaceNode>,          // 参数/隐式/封闭或开放 sweep 曲面
    pub curves: Vec<Curve3DNode>,            // 空间曲线与交线（含 visible/hidden 样式）
    pub mapped_2d: Vec<SurfaceMapped2DNode>, // 映射到曲面的 2D 内容（携带 UV 与延迟渲染样式）
    pub overlays: Vec<Label2DNode>,          // 2D 悬浮原生标注
}

pub struct MaterialSpec {
    pub base_color: Rgba,
    pub specular: f32,
    pub cel_bands: Option<u8>,
    pub mesh_edge: Option<StrokeStyle>,      // 共享边去重绘制
    pub transparency: TransparencyMode,      // PerFacet | IsolatedGroup
    pub shading: ShadingMode,                // Faceted | Gouraud | CoonsPatch
}
```

## 6. 竞品定位、隐藏深坑防御与 Blender 开源参考

### 6.1 市面竞品空白对照

| 现有工具 | 符号计算 (CAS) | 纯矢量 3D 导出 | 隐藏线 / 曲面消隐 | 语法与实时体验 |
| :--- | :--- | :--- | :--- | :--- |
| **[Asymptote](https://asymptote.sourceforge.io/asymptote_tutorial.pdf)** | 无 | 弱（默认 PRC 或光栅化；`render=0` 复杂交面易穿帮） | 基础面片排序 | 类 C++ 命令式语法；无实时预览 |
| **[luadraw](https://github.com/pfradin/luadraw)** | 无（纯 Lua 数值） | 中（复杂 3D 退回位图 POV-Ray） | 画家算法，穿透需手工切割 | Lua + TikZ 混写；受限 LuaLaTeX 编译速度 |
| **[Typst + CeTZ / scenery](https://github.com/GiggleLiu/scenery/blob/main/scenery/README.md)** | 无 | 中（无 Mesh Shading） | 画家算法，不支持穿透与循环遮挡 | 极快实时预览，但生态绑定 Typst 非 LaTeX |
| **[GeoGebra 3D](https://geogebra.github.io/docs/manual/en/commands/ExportImage/)** | 强（内置 Giac） | **无**（3D 视图仅支持 PNG/GIF 位图导出） | 实时 OpenGL 渲染 | GUI 拖拽为主，不适合代码化出版定制 |
| **Mathematica / Wolfram** | 最强（闭源） | **无**（3D 导出 PDF 默认强制栅格化） | 仅光栅化渲染 | 闭源付费；绘图选项繁杂；LaTeX 集成割裂 |

### 6.2 已知隐藏深坑与防御策略（含 Blender 参考）

1. **开放曲面 vs. 水密流形冲突**：数学绘图大量曲面无厚度（包括开放截面 `sweep` 曲面），Manifold 仅接受水密实体 $\to$ 默认按 `SurfaceTopology` 自动分流，若用户显式 `withSolver Manifold` 传入开放曲面则返回清晰的 `Either DrawError`。
2. **惰性求值与 FFI 边界冲突**：Haskell 侧仅懒构造纯 Scene IR，提交给 Rust 守护进程时强制严格求值并统一返回 `Either DrawError`。
3. **曲面贴图在掠射角下的自遮挡闪烁**：BVH 遮挡查询加入**宿主正面豁免（Host Front-Face Bias）**，正面朝向相机时豁免来自宿主曲面极近距离的自遮挡。
4. **参数曲面极点奇异（球面南北极、圆锥顶点）**：网格生成层内置**极点顶点焊接**与**解析极限法向回退**。
5. **透视投影近裁剪面爆炸**：投影前强制执行标准相机空间 **Near-Plane Clipping**。
6. **Blender 开源模块直接参考点**：
   - **Grease Pencil `Line Art`**：参考其屏幕空间 Tile 加速、多级遮挡计数（Occlusion Level）与线段链式缝合（Chaining）。
   - **Blender 4.5 `Manifold` 集成层**：参考其 `Mesh <-> Manifold::MeshGL` 零损转换与 `OriginalID`/属性插值还原材质和 UV 的写法。

## 7. 分阶段推进路线

1. **Phase 1：Rust 核心原语 + Scene IR 协议闭环（预计 2 ~ 4 周）**
   - 锁定语言无关的 Scene IR 序列化协议与 `FormulaProvider` 抽象接口（Phase 1 先用 mock / 简单 SVG 路径测试 `wrapOnto`，暂不强绑 `realtime-tex`）。
   - 打通 Giac FFI、轻量平面切分、封闭/开放截面 `sweep`（RMF 标架），以及纯 Rust `pdf-writer`（`Faceted` 网格片轮廓 + 共享边去重 + `Lighting`/`Material` 层）。
   - 跑通首个基准图：圆柱/扫掠管面 + 平面切分移开 + 2D 矢量路径曲面映射 + 隐藏虚线纯矢量 PDF。
2. **Phase 2：纯核心 Haskell EDSL 与热重载预览（预计 2 ~ 3 周）**
   - 编写零扩展的 `MathDraw.Core`（`|>`、`>>>`、`<>`、`Either DrawError`、`withSolver`、`camera`/`lighting`/`material`、`sym`/`tex`）与 `MathDraw.Std.Layout`（`|||`/`===`/`strutX`/`strutY`）。
   - 打通 `ghcid` 热求值 $\to$ 常驻 Rust 引擎的准实时预览闭环。
3. **Phase 3：工业级布尔、消隐、复杂 2D 映射与公式引擎接入（预计 4 ~ 6 周）**
   - 接入 **Manifold**（保留 CGAL 评估接口）实现自动路由与用户透明覆盖的闭合体布尔；接入 `parry3d` + `i_overlay` 完成精确可见性切分。
   - 正式对接 `realtime-tex`（或其他 TeX 引擎）实现 `FormulaProvider`，补齐 `unwrapUV`、复杂 2D 效果延迟采样（Type 4 Shading + 滤镜 UV 重采样兜底）、`IsolatedGroup` 透明度组与 `outputGltf`/`outputSvg`。
4. **Phase 4：独立上层 Haskell 库生态与 LaTeX 宏包胶水**
   - 完善 `MathDraw.Std.{Surfaces, Plot, Fields, Decorations, Spherical, Hyperbolic, Mol}`。
   - 补齐 LaTeX 宏包胶水层与 Freeze/外部化缓存模式，完成多 PDF 阅读器兼容性回归测试。

## 8. 待审阅与决策清单

1. **Haskell 与 Rust 通信方式**：优先采用 **常驻 Rust 守护进程 + 本地 Unix Socket（MessagePack）**（最利 `ghcid` 热重载与跨语言扩展），还是直接 **Haskell C FFI 静态/动态链接 `libmathdraw`**？
2. **Giac 集成方式**：在 Rust 核心进程内通过 C++ FFI 直接链接 `libgiac`，还是独立子进程隔离？
3. **首个基准测试场景（Milestone 0）**：先从「单圆柱/开放带状扫掠 + 2D 路径 `wrapOnto` + 隐藏虚线」起手，还是直接跑第 3.3 节的完整多视角纵横排版场景？
