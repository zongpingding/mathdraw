# 纯矢量 3D 数学绘图引擎架构与 Haskell EDSL 推进文档（v8）

本文档基于 v7 架构方案与可行性评审结论全面重构，面向「**纯核心 Haskell2010 EDSL 前端 + 即时严格求值缓存会话 + 常驻 Rust 几何/矢量消隐守护进程 + 进程隔离 Giac 符号计算 + 可插拔公式排版接口 + 复杂纯矢量 3D PDF 输出**」绘图系统，锁定了三进程隔离边界、纯核心 EDSL 语法规范、完备的矢量降维桥接层算法及从 Milestone 0a/0b 起步的落地路线。

> **v8 相对 v7 的关键架构演进摘要**：
>
> 1. **彻底取消延迟 AST 求值**：放弃「Haskell 侧攒完整 Scene IR 树最后一次性发给 Rust」以及纯函数 `Either DrawError` 模型；改为 **全程严格求值 + 轻量纯值变换 + 重算子在 `Draw` Monad 中经本地 Unix Socket 即时调用常驻 Rust 引擎严格求值（带字节级 LRU + Session Pinning 缓存）**。
>
> 2. **三进程隔离边界**：明确 `Haskell 前端 ↔ 常驻 Rust 守护进程 ↔ 独立 Giac 子进程` 三层隔离，规避 `libgmp` 全局分配器冲突，同时实现超时熔断与 GPLv3 隔离。
>
> 3. **锁定高优先级 `infixl 8 |>`（不使用 `#`）**：消除 `Data.Function.(&)`（优先级 `1`）低于 `<>`（优先级 `6`）导致的括号冗余与静默误绑定陷阱。
>
> 4. **纯核心 Haskell2010 工程化**：API 全面单态化为 `Double` 三元组/二元组；引入纯 Haskell2010 `Dual` 对偶数（含 `constD`、`Eq`/`Ord` 一致实部比较、极点零保护与二维曲面法向求导）；消除偏函数 `head`；统一 `Diagram2D` 为物理排版单位 `pt` 并显式声明视口尺寸。
>
> 5. **补齐降维深水区细节**：完善曲线 HLR 的「2D 轮廓/投影边 $\cup$ 3D 穿透点」完备打断与 $\epsilon$ 偏置、限定 `0.18 pt` 防白缝描边仅在「不透明」或「`PerSheetGroup` 组内」启用、落实 `ParametricHost` 周期切缝、Gauss-Newton 多分支空间交线（SSI）、`GeomInput` 纯值/句柄统一协议与 Newell 偏序 + Tarjan SCC 局部切分；并将启动阶段拆分为 M0a / M0b。

## 1. 项目目标与核心工程铁律（v8 架构基线）

### 1.1 核心定位

填补现有 TeX 数学绘图工具链（如 TikZ/PGF、[luadraw](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fpfradin%2Fluadraw)、[Asymptote](https://www.google.com/search?q=https%3A%2F%2Fasymptote.sourceforge.io%2Fasymptote_tutorial.pdf)）在**复杂 3D 纯矢量输出**、**严格可编程性**与**准实时反馈**上的空白：

* **全程纯矢量**：不依赖 POV-Ray 等位图光栅回退，无论是理工科经典的「网格片轮廓 + 半透明」风格，还是平滑光照渐变、穿透遮挡、隐藏虚线与复杂 2D 渲染内容向 3D 曲面的映射，均优先输出无限放大清晰的纯矢量 PDF。

* **即时缓存热重载体验**：Haskell 侧保持零 C 库依赖，通过 `ghcid` / 常驻 GHCi 会话在 `< 0.3 s` 内热重载；本地 Unix Socket 单次调用仅约 `0.02 ms`，常驻 Rust 守护进程通过字节有界的内容哈希 LRU 缓存持久化保存先前计算好的几何句柄，实现准实时增量刷新。

* **开源可控与后端透明**：采用开源 Haskell/Rust/C++ 技术栈；底层符号引擎、几何求解器与公式排版后端全部接口化，默认自动路由且**向用户完全透明开放显式覆盖（如 `withSolver`）**。

* **纯核心 Haskell2010 EDSL**：坚持零 `{-# LANGUAGE ... #-}` 扩展，仅使用标准 ADT、模式匹配、记录前缀、`Semigroup`/`Monoid`、高优先级 `|>` 与 `Draw` Monad，保持编译速度与可读报错。

### 1.2 六大核心工程铁律

1. **优先复用成熟库（Buy/Reuse Over Build）**：编译器前端、符号计算、水密 3D 网格布尔、BVH 碰撞/射线检测、2D 精确布尔裁剪、字体轮廓解析与 PDF 底层编码全部复用成熟开源库；自研代码严格聚焦于「$\mathbb{R}^3 \to \mathbb{R}^2$ 纯矢量降维桥接层」（总规模控制在约 1,500 \~ 2,000 行 Rust）。

2. **微核 + 独立上层库分层（Minimal Core + External Stdlib）**：Rust 内核只暴露极简、正交的底层几何/渲染原语与句柄管理；面向数学/物理/几何用户的上层高频接口全部拆分为独立的纯 Haskell 模块（`MathDraw.Std.*`），按需导入。

3. **接口抽象优先于具体引擎绑定**：公式排版引擎（`FormulaProvider`，已接入 LaTeX 与 Typst，预留 `realtime-tex`）、符号后端（`SymbolicBackend`，强制 Giac 兜底）与几何求解器（`LightCut` / `Manifold` / `CGAL`）均通过抽象 Trait 接入，不把渲染管线写死在任何单一外部实现上。

4. **克制 Haskell 语言特性（Keep Haskell Simple）**：零 GHC 扩展（不使用 `FlexibleContexts`、`TypeFamilies`、`QuasiQuotes`、`OverloadedRecordDot`、`OverloadedStrings`、`DuplicateRecordFields`），公开 API 固定为单态 `Double` 坐标，杜绝高阶类型类报错污染与偏函数崩溃。

5. **高优先级 `infixl 8 |>` Object-Last 柯里化约定**：所有样式、变换与几何操作函数统一将**被操作对象放在最后一个参数位置**（如 `translate3d :: Vec3 -> Geometry3D -> Geometry3D`、`strokeWidth :: Double -> StrokeStyle -> StrokeStyle`），并显式定义 `infixl 8 |>`（不使用 `#`），确保 `|>` 优先级高于 `<>`（`6`）、`|||`（`6`）和 `===`（`5`），同时支持 `>>>` 组合任意 `a -> a` 变换函数。

6. **全程严格求值与即时缓存会话（No Lazy Thunks, No Delayed AST）**：参数闭包在 Haskell 侧立即严格求值采样（配合对偶数自动求导）为纯数值数组；重几何/符号/渲染算子在 `Draw` Monad 中立即通过本地 Socket 调用常驻 Rust 引擎完成求值并返回轻量句柄或实际坐标结果，彻底消除惰性空间泄漏、延迟报错错位与跨进程闭包序列化冲突。

## 2. 总体系统架构、三进程隔离边界与成熟库选型

### 2.1 三进程架构与通信隔离边界

系统采用 **Haskell EDSL 前端进程 + 常驻 Rust 核心引擎进程（`mathdraw-daemon`） + 独立符号计算子进程（`mathdraw-cas-worker`）** 三层隔离架构：

```
flowchart LR
    IN["外部数据源 CSV / JSON / SVG / PDF / PNG / OBJ / STL"] --> B
    STD["Haskell 上层库 MathDraw.Std.*"] --> A
    A["纯核心 Haskell2010 EDSL 源码 .hs"] --> B["GHCi / ghcid 热执行 + Dual 严格采样"]
    B -->|"本地 Unix Socket MessagePack 即时 RPC + 轻量句柄"| C["常驻 Rust 核心守护进程 mathdraw-daemon (512MB LRU + Session Pinning)"]
    C <-->|"独立子进程管道 + 1.5s 超时熔断"| D["必需的 mathdraw-cas-worker 与 Giac"]
    C <-->|"JSON Lines v1"| CAS["可选的外部 CAS 适配器"]
    C --> E["公式排版 FormulaProvider (LaTeX / Typst)"]
    D --> F["3D 几何切分与 2.5D 矢量消隐桥 (LightCut / Manifold + parry3d + i_overlay)"]
    E --> F
    F --> G["独立渲染层 (Lighting + Material) & 统一导出层 crates/mathdraw-export (PDF / SVG / glTF)"]
    E -.->|"Track 1: 2D 原生悬浮标注 / .pdf_tex"| G
    G --> OUT["多格式导出 PDF / PDF+pdf_tex / SVG / OBJ / glTF / CSV"]


```

**为什么必须坚持三进程隔离（而非 GHCi 进程内 C FFI）**：

1. **规避 `libgmp` 全局分配器冲突（高危 Segfault 源头）**：GHC 运行时（RTS）内部深度链接了 `libgmp`，而 Giac / NTL / PARI / CGAL 同样依赖 `libgmp` 并会在初始化时调用 `mp_set_memory_functions` 改写全局内存钩子。一旦通过 C FFI 将 Rust+Giac/CGAL 直接链入 GHCi 进程，在 `ghcid` 热重载期间极易触发内存破坏与底层段错误。

2. **保持 Haskell 包纯净零 C 依赖**：Haskell 侧仅依赖纯 Haskell 字节串/Socket/MessagePack 包，无需配置 C++ 工具链或链接路径，`cabal repl` / `ghcid` 冷启动保持在 `< 0.3 s`。

3. **跨 `ghcid` 重载的字节级 LRU 缓存与 Session Pinning**：

   * `ghcid` 每次保存文件重载都会清空 Haskell 进程堆，而常驻 `mathdraw-daemon` 内存中的 `(算子名, 输入内容哈希, 参数) -> GeomHandle` 缓存跨越重载持久有效。单次渲染包含 20 \~ 30 步 `Draw` 调用时，Unix Domain Socket 百字节往返仅 **\~0.02 ms**，未修改步骤全部毫秒级缓存命中。

   * **有界内存管理（默认 `512 MB` LRU + 会话钉住）**：为防止一天保存数百次微调参数导致内存无界膨胀，守护进程按三角网格顶点/索引与 BVH 的估算字节数统计缓存占用；同时每个 Socket 连接维护活跃集 `session_pins: HashSet<GeomHandle>`，**当前 `runMathDraw` 会话未结束前产出的句柄一律 Pin 住不参与淘汰**（杜绝长脚本中途报 `InvalidHandle`）。在收到 `EndSession` 或连接断开后统一 Unpin 转入温缓存池，超预算时优先淘汰旧会话冷网格。

4. **CAS 隔离与就绪检查**。所有模式强制依赖 Giac。通过独立的 `mathdraw-cas-worker` 托管 Giac CLI。自定义模式还需单独验证选定适配器，任一必需后端失败即阻止启动。运行中 SSI 请求按自定义后端、Giac、数值追踪顺序回退。每个后端调用默认限时 1.5 s，允许全局和单次覆盖，超时回收进程组，下一次调用重新握手。降级结果不写成功缓存。

### 2.2 各层成熟库与抽象接口选型矩阵

| 架构层级 | 首选实现 / 抽象接口 | 备选 / 扩展实现 | 核心职责与选型依据 | 
| ----- | ----- | ----- | ----- | 
| **前端 EDSL** | **纯核心 Haskell2010 EDSL**（零扩展，配合 `ghcid`） | 未来可基于同一 Socket 协议另挂轻量前端 | 零编译器维护成本，自带模式匹配、HM 类型推导、`Draw` Monad 与清晰报错 | 
| **进程通信协议** | **本地 Unix Domain Socket + MessagePack**（配 CLI 自动拉起守护进程） | 仅纯单次渲染模式复用同一守护进程二进制 | 20 μs 级低延迟即时 RPC，重数据（三角网格、BVH）留驻 Rust 内存不跨进程拷贝 | 
| **符号计算层** | 独立 Worker 托管 [Giac / Xcas](https://www-fourier.univ-grenoble-alpes.fr/~parisse/giac.html)，所有模式必需 | [外部 CAS 协议 v1](docs/CAS_ADAPTER.md) | SSI 孤立奇点候选，结果经几何验证 |
| **公式排版层** | `FormulaProvider` 按公式选择 LaTeX + dvisvgm 或 Typst | 可扩展其他后端 | 共享同一次编译的 `VectorLayout2D` 和 `Asset2D` |
| **3D 切分与布尔** | **默认自动路由 + 用户可显式 `withSolver`**：`LightCut` / [Manifold](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Felalish%2Fmanifold) | **CGAL**（GPLv3，保留候选）/ [OCCT HLRBRep](https://www.google.com/search?q=https%3A%2F%2Focct3d.com%2Fdev%2Fdoc%2Frefman%2Fhtml%2Fannotated.html) | 兼顾毫秒级开放曲面切分、复杂闭合实体水密布尔与后端完全透明可控 | 
| **可见性与 2D 裁剪** | Rust `parry3d`（BVH/射线）+ `i_overlay`（2D 精确布尔） | 参考 Blender Grease Pencil `Line Art` 屏幕空间 Tile 与 Occlusion 架构 | 工业级 BVH 加速遮挡判定与整数精度 2D 矢量裁剪，精确分离 `visible`/`hidden` 路径 | 
| **矢量 PDF 输出** | **纯 Rust [pdf-writer](https://www.google.com/search?q=https%3A%2F%2Fdocs.rs%2Fpdf-writer%2Flatest%2Fpdf_writer%2Ftypes%2Findex.html)（+ [krilla](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2FLaurenzV%2Fkrilla)）** | [Cairo](https://www.google.com/search?q=https%3A%2F%2Fwww.cairographics.org%2Fmanual%2Fcairo-cairo-pattern-t.html)（`cairo-rs`） | Typst 生产验证；同一管线支持「网格片轮廓 + 半透明」、Type 4/6 渐变与 `.pdf_tex` 分离覆盖 | 
| **通用数据 I/O 与字体** | `usvg`（SVG）、`hayro-svg`/`hayro-interpret`（纯 Rust PDF）、`image`（PNG/JPG）、`ttf-parser`（普通文本轮廓）、纯 Rust `mathdraw-core::mesh_io`（OBJ/STL） | 按需扩展 | 全程 100% 纯 Rust 零外部 CLI 依赖，统一输出 `Asset2D` 进 `DaemonCache` | 

## 3. 纯核心 Haskell EDSL 设计、即时严格求值模型与完整样例

### 3.1 `MathDraw.Core`（边界划分）与 `MathDraw.Std.*` 生态

#### A. 核心层纯函数 vs. `Draw` Monad 即时算子划分

* **纯值构造与轻量变换（不走 Socket，纯函数 `a -> a`）**：

  * 基础管道与组合：`(|>)`（`infixl 8`）、`Semigroup`（`<>`）、`Monoid`（`mempty`, `mconcat`）、`Control.Arrow.(>>>)`；

  * 几何描述构造：`sphere`、`cylinder`、一般平面 `Plane3D`（$ax+by+cz+d=0$，含 `planeFromPointNormal` / `planeFromPoints` 及快捷 `planeXY`/`planeXZ`/`planeYZ`）、`curve3d`（立即严格求值 + `Dual` 自动求导采样）、`paramSurface`、`defaultCyl` / `defaultSweep` / `defaultCut` / `defaultWrap`（Haskell 侧 `Geometry3D` ADT 同时承载「未上传纯值原语」与「已驻留 `GeomHandle`」，发送 RPC 时自动序列化为协议层的 `GeomInput`，前端无需手动注册句柄）；

  * 坐标与样式装饰：`translate3d`、无万向节死锁旋转族（`rotateAxis` / `rotateX` / `rotateY` / `rotateZ` / `rotateFromTo` / `rotateQuat`，底层统一单位四元数与 4×4 矩阵，拒绝欧拉角主接口）、`scale3d`、`translate2d`、`material`、`transparency`、`silhouette`、`lighting`、`camera`（透视）/ `orthoCamera`（正交三视图/轴测图）、`stroke3d`、`fill3d`、`withSolver`（仅在节点上标注求解器偏好）、`projectCurveOntoPlane`（纯数值正交曲线投影）。

* **重计算与查询算子（在 `Draw` Monad 中即时通过 Unix Socket 严格求值并返回句柄或真实数值）**：

  * `newtype Draw a = Draw (EngineConn -> IO (Either DrawError a))`；

  * 布尔与切分：`cutByPlane :: Plane3D -> CutOptions -> Geometry3D -> Draw CutResult`、`boolUnion` / `boolIntersect` / `boolDiff`；

  * 扫掠与求解：`sweep :: Profile -> SweepOptions -> Curve3D -> Draw Geometry3D`、`intersectSurfaces :: ImplicitEq -> ImplicitEq -> Draw [Curve3D]`（多分支归一化弧长曲线）、`intersectCurveSurface :: Curve3D -> Geometry3D -> Draw [Pt3]`（**即时直接返回真实的 `[(Double, Double, Double)]` 供 Haskell 原生逻辑反查使用**）；

  * 安全分支提取：`firstBranch :: [Curve3D] -> Draw Curve3D` 与 `requireSingleBranch :: [Curve3D] -> Draw Curve3D`（在两曲面不相交返回 `[]` 或分支数不符时返回结构化 `DrawError`，**严禁调用偏函数 `head`**）；

  * 单对象空间平面投影（正交 / 斜投影至任意 `Plane3D`）：`projectCurveAlong :: Vec3 -> Plane3D -> Curve3D -> Draw Curve3D`、`projectMeshOntoPlane :: Plane3D -> Geometry3D -> Draw Geometry3D`、`projectMeshAlong :: Vec3 -> Plane3D -> Geometry3D -> Draw Geometry3D`（Rust 侧经 `i_overlay` 2D 精确布尔并集消除重叠 + `earcutr` 三角化放回平面；投影方向与平面平行 $|\hat{\mathbf{n}}\cdot\hat{\mathbf{d}}|<10^{-9}$ 返回结构化 `DrawError` `DEGENERATE_PROJECTION`，合法投影方向下零面积结果返回合法空 `Geometry3D` 静默跳过）；

  * 外部资产导入（纯 Rust 零外部 CLI 依赖 `input` 语法）：

    * `input :: FilePath -> Draw Asset2D`（按扩展名 `.svg` / `.pdf` / `.png` / `.jpg` / `.jpeg` 自动分发，`.pdf` 默认取第 1 页；不支持的格式返回结构化 `DrawError` `UNSUPPORTED_ASSET_FORMAT`）；

    * 显式格式入口：`inputSvg :: FilePath -> Draw Asset2D`（纯 Rust `usvg` 展开全部 `transform`、保留多色与外环+内孔洞拓扑）、`inputPdfPage :: FilePath -> Int -> Draw Asset2D`（1-based，纯 Rust `hayro-svg`/`hayro-interpret` 提取单页纯矢量，不依赖 `dvisvgm`/`pdf2svg`）、多页复用 `inputPdfDoc :: FilePath -> Draw PdfDoc` + `pdfPage :: Int -> PdfDoc -> Draw Asset2D`（选页在导入阶段完成，不侵入 `wrapWith` 签名）、`inputImage :: FilePath -> Draw Asset2D`（纯 Rust `image` crate 读取 PNG/JPG）；以及可选 3D 网格导入 `inputMesh :: FilePath -> Draw Geometry3D`（OBJ/STL）；

  * 曲面 UV 参数域互转：`wrapWith` 接收 `WrapSource`，以 `WrapPolygon` 提供单环或以 `WrapAsset` 提供 `Asset2D`（带孔洞多边形、公式 `texAsset` / `typstAsset`、普通文本 `textLayout`、SVG/PDF/位图），宿主覆盖 `cylinder` 和 `cone` 侧面、`sphere`、`paramSurface`、`revolve`、`loft` 与 `sweep` 的参数曲面；空间任意平面贴字/贴图直接复用 `1×1` `paramSurface`（内核不单设 `planePatch` 原语，Rust 端对共面宿主自动启用零细分仿射快路径）；`unwrapUVItems` 同步支持展开宿主上的 3D 曲线、矢量与位图贴面，跨周期边界自动断链；

  * 曲线查询、普通文本与悬浮标注：`segment3d :: Pt3 -> Pt3 -> Curve3D`、`evalCurveAtArc :: Curve3D -> Double -> Pt3`、`textLayout :: String -> Draw Asset2D`（纯 Rust `ttf-parser` 将普通文本转为纯矢量轮廓，离线零 TeX 依赖）、`texLabel3d :: Pt3 -> String -> Draw SceneElement` 与 `textLabel3d :: Pt3 -> String -> Draw SceneElement`（均为 3D 锚点屏幕对齐 Billboard 标注，始终正对相机保持 1:1 物理 `pt` 字号）；

  * 公式与渲染：`texLayout` 和 `typstLayout` 均为 `String -> Draw FormulaLayout2D`，`renderWith :: RenderOptions -> Viewport -> Scene3D -> Draw Diagram2D`、`outputPdf` / `outputSvg` / `outputGlb`。

#### B. 独立上层用户库（`MathDraw.Std.*`）

全部以纯核心 Haskell 模块编写，全面覆盖并超越 [luadraw（v3.8）](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fpfradin%2Fluadraw) 生态：

| 上层 Haskell 模块 | 覆盖的 `luadraw` 对应能力 | 核心高层接口规划 | 
| ----- | ----- | ----- | 
| **`MathDraw.Std.Color`** | `luadraw` 常用命名色（`SteelBlue`, `SeaGreen`, `Crimson`, `Gold`, `LightGray` 等） | 常用标准命名色表（基础色、X11/SVG 扩展色与学术出版低饱和色板）及颜色混合/明暗调节辅助函数（`MathDraw.Core` 仅保留 `Color` 类型与极简基础色） | 
| **`MathDraw.Std.Surfaces`** | `line2tube`, `section2tube`, `curve2cylinder`, `curve2cone`, `rotcurve` | `sweep`（**同时支持封闭截面与开放截面曲线**，RMF 无扭结标架）、`revolve`（支持非整圈剖开）、`extrude`、`cone`、`loft` | 
| **`MathDraw.Std.Plot`** | `Daxes`, `Dcartesian`, `Dimplicit`, `Dinequalities`, `luadraw_linprog` | `axes2d`/`axes3d`（显式绑定物理宽高）、`plot2d`、`implicit2d`、`region2d`（多不等式/线性规划可行域填充） | 
| **`MathDraw.Std.Fields`** | `luadraw_fields`（向量场、梯度场、磁感线） | `vectorField2d`、`vectorField3d`、`streamlines`（结合 Giac 梯度与 RK45 数值积分） | 
| **`MathDraw.Std.Decorations`** | `luadraw_decorations`（`Dangle3d`, `Dmarkseg3d`, `Darc3d`） | `rightAngle`/`rightAngle3d`、`angleArc`/`angleArc3d`、`tickMark`、`parallelMark` | 
| **`MathDraw.Std.Layout`** | 多 3D 对象并排与网格排版 | 基于统一 `pt` 包络（Envelope）的水平并排 \` | 
| **领域扩展包** | `luadraw_spherical`, `luadraw_hyperbolicg`, `luadraw_mol` | `MathDraw.Std.Spherical`、`MathDraw.Std.Hyperbolic`、`MathDraw.Std.Mol` | 

### 3.2 纯 Haskell2010 零扩展三大工程支点

#### 支点 1：高优先级 `infixl 8 |>` 与运算符优先级表

如果直接复用 `Data.Function.(&)`（`infixl 1`），它的优先级低于 `<>`（`infixr 6`），一旦用户在 `a |> mat1 <> b |> mat2` 中漏写括号，会被静默解析为 `((a |> mat1) <> b) |> mat2`，导致 `mat2` 错误覆盖整个合并体。v8 锁定如下自定义优先级体系（**绝对不使用 `#`**）：

| 运算符 | 结合性与优先级 | 用途 | 语法效果 | 
| ----- | ----- | ----- | ----- | 
| `(>>>)` | `infixr 1` | `Control.Arrow` 组合纯变换函数 | 定义可复用材质链 `mat1 >>> trans >>> sil` | 
| `(===)` | `infixl 5` | 2D 图表垂直堆叠 | 上下子图布局 | 
| `(<> )` | `infixr 6` | `Semigroup` 场景/图元合并 | 合并多几何体与标注 | 
| \`( |  |  | )\` | 
| \`( | \>)\` | **`infixl 8`** | Object-Last 管道施加属性或变换 | 

#### 支点 2：纯 Haskell2010 `Dual` 对偶数自动求导（含 `constD`、一致实部 `Eq`/`Ord` 与极点保护）

为了在纯 Haskell 严格采样用户闭包 `\t -> (cos t, sin t, constD pitch * t)` 时同时拿到**机器精度级别的解析切向量与曲面解析法向**（消除有限差分步长误差，直接驱动 RMF 无扭结标架和光滑轮廓插值），在 `MathDraw.Core.Dual` 中用标准 Haskell2010 实现对偶数：

* **导出 `constD :: Double -> Dual`**：在 Haskell2010 单态限制（Monomorphism Restriction）下，用户定义 `let pitch = 0.35 :: Double` 或接收 `Double` 参数的构造函数时，通过 `constD pitch * t` 将普通 `Double` 常量显式提升为导数为 `0` 的 `Dual`。

* **仅比较实部的一致 `Eq`/`Ord Dual`**：为分段函数（如 `if t == pi`、`if t < pi`）提供严格一致的 `Eq` 与 `Ord` 实例，均只比较实部（**禁止 `deriving Eq` 与 `deriving Ord`**，否则采样点 `Dual pi 1 == Dual pi 0` 会因导数不同静默返回 `False`）。

* **`sqrt` / `asin` / `acos` 极点零保护**：在导数分母归零处（如 `x == 0` 或 $|x| = 1$）避免产生 `NaN` / `Infinity` 污染切向与法向量。

```
module MathDraw.Core.Dual
  ( Dual (..)
  , constD
  , evalWithDeriv
  , evalSurfaceWithNormal
  ) where

-- 严格字段避免 Thunk 堆积：Dual 值 导数（禁止 deriving Eq / Ord）
data Dual = Dual !Double !Double deriving (Show)

-- 将普通 Double 常量显式提升为对偶数（解决单态限制下的常量混算）
constD :: Double -> Dual
constD x = Dual x 0

-- Eq 与 Ord 均仅按实部比较，保证分段函数 (如 t == pi) 与排序语义严格一致
instance Eq Dual where
  Dual x _ == Dual y _ = x == y

instance Ord Dual where
  compare (Dual x _) (Dual y _) = compare x y

instance Num Dual where
  Dual x dx + Dual y dy = Dual (x + y) (dx + dy)
  Dual x dx - Dual y dy = Dual (x - y) (dx - dy)
  Dual x dx * Dual y dy = Dual (x * y) (dx * y + x * dy)
  abs (Dual x dx)       = Dual (abs x) (if x >= 0 then dx else -dx)
  signum (Dual x _)     = Dual (signum x) 0
  fromInteger n         = Dual (fromInteger n) 0

instance Fractional Dual where
  Dual x dx / Dual y dy = Dual (x / y) ((dx * y - x * dy) / (y * y))
  fromRational r        = Dual (fromRational r) 0

instance Floating Dual where
  pi                    = Dual pi 0
  exp (Dual x dx)       = let ex = exp x in Dual ex (ex * dx)
  log (Dual x dx)       = Dual (log x) (dx / x)
  sin (Dual x dx)       = Dual (sin x) (cos x * dx)
  cos (Dual x dx)       = Dual (cos x) (-sin x * dx)
  sqrt (Dual x dx)      = let sx = sqrt x in Dual sx (if sx == 0 then 0 else dx / (2 * sx))
  atan (Dual x dx)      = Dual (atan x) (dx / (1 + x * x))
  asin (Dual x dx)      = let d = sqrt (1 - x * x) in Dual (asin x) (if d == 0 then 0 else dx / d)
  acos (Dual x dx)      = let d = sqrt (1 - x * x) in Dual (acos x) (if d == 0 then 0 else -dx / d)
  sinh (Dual x dx)      = Dual (sinh x) (cosh x * dx)
  cosh (Dual x dx)      = Dual (cosh x) (sinh x * dx)
  asinh (Dual x dx)     = Dual (asinh x) (dx / sqrt (x * x + 1))
  acosh (Dual x dx)     = Dual (acosh x) (dx / sqrt (x * x - 1))
  atanh (Dual x dx)     = Dual (atanh x) (dx / (1 - x * x))

evalWithDeriv :: (Dual -> (Dual, Dual, Dual)) -> Double -> ((Double, Double, Double), (Double, Double, Double))
evalWithDeriv f t =
  let (Dual x dx, Dual y dy, Dual z dz) = f (Dual t 1)
  in ((x, y, z), (dx, dy, dz))

evalSurfaceWithNormal
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> Double -> Double
  -> ((Double, Double, Double), (Double, Double, Double))
evalSurfaceWithNormal f u v =
  let (Dual x ux, Dual y uy, Dual z uz) = f (Dual u 1) (Dual v 0)
      (Dual _ vx, Dual _ vy, Dual _ vz) = f (Dual u 0) (Dual v 1)
      nx = uy * vz - uz * vy
      ny = uz * vx - ux * vz
      nz = ux * vy - uy * vx
  in ((x, y, z), (nx, ny, nz))


```

*(对于调用外部非初等黑盒函数如 Bessel 函数的场景，同时提供 `curve3dNum :: (Double -> Pt3) -> (Double, Double) -> Curve3D` 与 `paramSurfaceNum` 回退。)*

#### 支点 3：统一 `Diagram2D` 物理排版单位（`pt`）与显式视口

为解决 `diagrams` 风格中先设字号再对整图 `scale` 导致字体被连带缩小、以及 3D 透视 NDC 范围与数学坐标系范围尺度断层的痛点：

* **强制约定**：`Diagram2D` 内部的全部坐标、线宽与间隔（包括 `strutX 12`、`strutY 14`、`strokeWidth 0.8`）统一以印刷物理排版单位 **`pt`**（PostScript Point，提供 `mm x = x * 2.83464567`、`cm x = x * 28.3464567` 转换函数）度量。

* **显式视口映射**：`renderWith` 与 `axes2d` 必须接收物理目标宽高（如 `viewport 190 145`、`axesSize = (392, 130)`）。由此，`texLayout "\\Gamma = S^2 \\cap C"` 生成的 `10pt` 公式在任意子图中均保持精确的 `1:1` 印刷字号，彻底杜绝字号缩放连坐。

### 3.3 特性边界与纯矢量取舍

1. **严格求值边界**：公共类型全单态化为 `Pt2 = (Double, Double)`、`Pt3 = (Double, Double, Double)` 等具体类型；Haskell 侧使用严格构造的采样数组；重算子（切分、布尔、SSI、渲染）在 `Draw` Monad 中即时完成，错误第一时间阻断。

2. **`sweep` 封闭与开放截面支持**：

   * 传入 `ClosedProfile`（如 `circle 0.35`）时，扫掠生成管状壳体，可选 `sweepCap = True` 封口为水密实体（`WatertightSolid`）；

   * 传入 `OpenProfile`（如圆弧、抛物线、折线）时，扫掠生成开放带状曲面（`OpenSheet`），附带解析/RMF 平滑法向量与规则 $(u, v)$ 参数坐标，可直接 `wrapWith`。

3. **`ParametricHost` 宿主元数据保留与 `unwrapUVItems` 边界**：

   * 参数曲面经 `cutByPlane` 或 `Manifold` 布尔后，Rust 端保留原解析宿主正逆映射 `ParametricHost`、有效裁剪域及周期边界（如柱面 `uPeriodic = Just (-pi, pi)`）；

   * `unwrapUVItems` 仅展开落在宿主参数域上的几何片段，在跨周期边界时自动插值切断折线，不产生横贯全图的伪影连线；**放弃**对无 UV 外部 OBJ 复杂网格做自动低畸变 UV 展开。

4. **独立渲染层（`lighting` & `material`）的纯矢量取舍**：

   * **保留并独立成层**：`lighting`（平行光、环境光、漫反射、多光源）与纯矢量友好 `material`（`baseColor`、`opacity`、`specular`、`celBands` 分层色带、`meshEdge`、`transparency`、`shading`）。

   * **纯矢量 PDF 下放弃物理 PBR 金属度（如 `metallic = 0.8`）**：真实金属反射与尖锐菲涅尔高光超出 PDF Type 4 顶点级 Gouraud 插值物理极限；若需 PBR，应通过 `outputGlb` 交由外部光栅/光追引擎。

### 3.4 零 `LANGUAGE` 扩展样例 `VivianiDemo`（纯 Haskell2010）

本节展示目标接口的组合方式，含 Phase 4 规划中的 `MathDraw.Std.Plot` 和 `MathDraw.Std.Surfaces`。当前可编译的三维渲染、贴面和展开示例见 [VivianiM0b](haskell/app/VivianiM0b.hs) 与 [UnwrapVisibilityDemo](haskell/app/UnwrapVisibilityDemo.hs)。

```
module VivianiDemo (main) where

import Control.Arrow         ((>>>))
import Data.Semigroup        ((<>))
import MathDraw.Core
import MathDraw.Core.Dual    (constD)
import MathDraw.Std.Layout   (strutX, strutY, (|||), (===))
import MathDraw.Std.Plot     (AxesConfig (..), axes2d, defaultAxes)
import MathDraw.Std.Surfaces (Profile (..), sweep)

-- 1. 纯 Haskell ADT 模式匹配（单态 Double 类型，无字面量推导歧义）
describePrimitive :: Primitive3D -> String
describePrimitive prim = case prim of
  PrimSphere _ r
    | r > 1.5   -> "Large Sphere"
    | otherwise -> "Small Sphere"
  PrimCylinder _ _ r _ -> "Cylinder (r=" ++ show r ++ ")"
  PrimParametric _     -> "Parametric Surface"

-- 2. Draw Monad 即时严格求值，全程使用高优先级 (infixl 8 |>)、安全分支提取且零语言扩展
buildScene :: Draw Diagram2D
buildScene = do
  let cylSpec = defaultCyl { cylCenter = (1, 0, 0), cylRadius = 1.0, cylHeight = (-2.2, 2.2) }
      cyl     = cylinder cylSpec
      pitch   = 0.35 :: Double

      -- 使用 constD 将 Double 常量安全引入 Dual 表达式；Haskell 侧严格采样并求导
      helix   = curve3d (\t -> (cos t, sin t, constD pitch * t)) (0, 4 * pi)

  -- sweep 内部计算几何与 RMF 标架，在 Draw Monad 中即时在 Rust 缓存中求值返回句柄
  pipe   <- helix |> sweep (ClosedProfile (circle 0.35)) defaultSweep { sweepCap = True }
  ribbon <- helix |> sweep (OpenProfile (arc2d 0.35 (-pi / 3) (pi / 3))) defaultSweep

  -- 多分支空间交线（Gauss-Newton + 奇点锚定，返回归一化弧长分支列表）
  vivianiBranches <- intersectSurfaces
    (sym "x^2 + y^2 + z^2 == 4")
    (sym "(x - 1)^2 + y^2 == 1")
  vivianiPrimary <- firstBranch vivianiBranches

  -- 透明覆盖后端求解器：若误将开放曲面传入 Manifold，本行当场返回 DrawError
  cutRes <- cyl
              |> withSolver Manifold
              |> cutByPlane (planeZ 0.6) defaultCut { cutCap = True }

  let cylLower = cutLower cutRes
      cylUpper = cutUpper cutRes |> translate3d (0, 0, 0.7)

  -- 即时 RPC 核心优势：直接取回交点坐标列表 [(Double, Double, Double)] 供原生 Haskell 循环生成垂线
  hitPts <- intersectCurveSurface helix cylLower
  dropLabels <- mapM
    (\(i, p@(x, y, _)) -> do
        lbl <- texLabel3d p ("P_" ++ show i)
        pure (segment3d p (x, y, 0) |> stroke3d (stroke slate |> dashed 1.2) Nothing <> lbl)
    )
    (zip [1 :: Int ..] hitPts)

  -- 任意 `fn param` 柯里化为 (a -> a)，用 >>> 组合；|> 优先级高于 <> 故无需对子项加括号
  let facetedMat =
        material defaultMat
          { matBaseColor = withAlpha 0.55 warmgray
          , matSpecular  = 0.15
          , matMeshEdge  = Just (stroke slate |> withAlphaStroke 0.4 |> strokeWidth 0.3)
          }
          >>> transparency PerFacet
          >>> silhouette (stroke black |> strokeWidth 0.9) (Just (stroke slate |> dashed 0.4))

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

  formula <- texAsset "(x - 1)^2 + y^2 = 1"
  decal <- wrapWith cylLower (uvRect (-0.3, 1.4) (-0.6, -0.1)) defaultWrap
    (defaultWrapStyle { wrapTint = Just black, wrapBack = FadeBack 0.25 }) (WrapAsset formula)
  let formulaOnCyl = wrappedNode decal

  mainLabel <- texLabel3d (evalCurveAtArc vivianiPrimary 0.33) "\\Gamma = S^2 \\cap C"

  -- 对全部交线分支统一渲染，防止奇点拆支后遗漏部分闭合环
  let curveStroke =
        stroke3d (stroke crimson |> strokeWidth 1.6)
                 (Just (stroke crimson |> withAlphaStroke 0.4 |> dashed 1.0))
      curve3dNode =
        mconcat [ br |> sampleArc 200 |> curveStroke | br <- vivianiBranches ]

  -- 视图 A：主 3D 场景，显式绑定 190pt x 145pt 物理印刷视口，保证 10pt 公式 1:1 对齐
  viewA <-
    ( cylLower |> facetedMat
   <> cylUpper |> facetedMat
   <> curve3dNode
   <> formulaOnCyl
   <> mconcat dropLabels
   <> mainLabel
    )
      |> sceneLight
      |> camMain
      |> renderWith defaultRenderOptions (viewport 190 145)

  -- 视图 B：封闭管道与开放带状扫掠曲面（注意 |> 绑定紧于 <>，各子项均免括号）
  viewB <-
    ( pipe   |> facetedMat
   <> ribbon |> translate3d (2.2, 0, 0) |> facetedMat
    )
      |> sceneLight
      |> camera defaultCamera { camEye = (4, -3, 3), camTarget = (1, 0, 2) }
      |> renderWith defaultRenderOptions (viewport 190 145)

  -- 视图 C：UV -> 2D 参数域展开（保留 ParametricHost，跨越 u = ±pi 时自动切断折线，无横穿伪影）
  unwrapped <- unwrapUVItems cylLower (viewport 190 145) (map UVCurve (sceneCurves curve3dNode) ++ [UVDecal decal])
  let uvAxes =
        axes2d defaultAxes
          { axesXRange = (-pi, pi)
          , axesYRange = (-2.2, 2.2)
          , axesSize   = (392, 130)  -- 190 + 12 + 190 = 392pt，与上方双图总宽精确齐平
          }
      viewUV = uvAxes <> unwrapped

  -- 纵横组合布局：所有长度单位统一为 pt
  pure ( (viewA ||| strutX 12 ||| viewB)
           === strutY 14
           === viewUV
       )

main :: IO ()
main = runMathDrawWithDefaultDaemon $ do
  fig <- buildScene
  outputPdf "viviani_layout.pdf" fig


```

## 4. 核心子系统技术方案与自研几何桥接层降维设计

### 4.1 解耦公式接口（`FormulaProvider`）、曲面映射与 `.pdf_tex` 双轨文字

* **抽象公式排版接口（不强绑 `realtime-tex`）**：
  发布版通过 `FormulaProvider` 统一编译为布局与矢量资产。LaTeX 走 dvisvgm，Typst 走单页透明 SVG，按公式选择后端，布局与资产共享编译结果。

  `DvisvgmProvider` 按需执行 `latex` 和 `dvisvgm --no-fonts`，`TypstProvider` 按需执行 `typst compile --format svg`。两套工具分别可选。守护进程按后端、模板、工具指纹、字体环境和公式源缓存编译结果。旧 TeX 请求走 LaTeX 分支，语法错误直接返回所选后端的诊断。

* **几何映射与 2D 复杂效果延迟采样分流**：

  1. **映射阶段**：公式轮廓、2D 曲线、SVG 与位图仅做 2D $\to$ 3D 曲面坐标变换，并在顶点上保留原 2D 参数 $(u, v)$ 与样式句柄。

  2. **导出阶段自动分流**：纯色、虚线、沿路径渐变、2D 线性/径向/网格渐变按 $(u, v)$ 采样输出纯矢量或 **PDF Shading Type 4**；高斯模糊、滤镜、位图贴图自动走「曲面可见投影区逆向 UV 采样 + 纯矢量外轮廓 PDF Clipping」兜底。

* **`ParametricHost` 保留与跨周期 `unwrapUVItems`**：
  经过平面切分或布尔后的参数曲面保留原解析映射句柄 `ParametricHost` 及周期性边界标记（如圆柱 `uPeriodic = Just (-pi, pi)`）。`unwrapUVItems` 仅映射落入宿主裁剪域内的片段，在 U、V 各周期方向上按最短跨度连接相邻曲线采样点，跨缝时插值切断折线，根除维维安尼曲线等跨越接缝处产生的横贯全图水平伪影。

* **2D 悬浮标注双轨输出（Phase 4）**：

  * 独立 PDF 模式（`krilla` 字体子集嵌入，开箱即用）；

  * `.pdf`（纯矢量图形）+ `.pdf_tex`（LaTeX `picture`/`\put` 原生文本覆盖层）双文件导出模式，使普通 2D 悬浮标签（`texLabel3d`、坐标轴刻度）零成本复用主论文自定义宏与数学字体。

* **贴面和展开**。统一使用 `wrapWith`。几何选项与样式分离。多色资产内按源顺序绘制，整组只施加一次 `wrapOpacity`。背面由 `HideBack`、`ShowBack`、`FadeBack` 控制。先按未抬升宿主裁剪，再抬升。矢量与位图遵循相同的深度和分组规则。
* **按视角展开**。`unwrapUVItems` 按序展开有效域内的曲线和贴花。`unwrapVisibleUV` 额外接收观察场景和视口，按来源三角形、透视修正权重回映正面覆盖区。对目标图案只乘前景透射率，不混入前景颜色。

### 4.2 3D 实体切分与透明求解器路由

引擎默认按「输入拓扑类型 + 操作语义」自动选择最优后端，并允许用户显式传入 `withSolver`：

| 求解器选项 | 默认触发条件（`Auto` 模式） | 典型耗时与特性 | 
| ----- | ----- | ----- | 
| **`LightCut`**（轻量边求交切分 + `earcutr` 封盖） | 开放曲面 / 无厚度网格的 `cutByPlane`、`cutByImplicit` | `< 1 ms`；原生支持开放曲面与单层薄壳，避免 Manifold 拒绝非流形开放网格 | 
| **`Manifold`**（[elalish/manifold](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Felalish%2Fmanifold)） | 闭合水密实体的 `union`/`intersect`/`difference` 与复杂穿透封盖 | `1 ~ 5 ms`（万级面片）；DAG 缓存，借 `OriginalID` 完整还原材质与 `ParametricHost` | 
| **`CGAL`**（仅预留接口，GPLv3） | 用户通过 `withSolver Cgal` 显式指定（Phase 3 仅留 Trait 与 `SOLVER_UNAVAILABLE` 回退，不硬链 C++ CGAL） | 未来按需以独立可选插件/子进程挂载，避免污染主进程构建与许可证 | 

### 4.3 3D 纯矢量消隐、光滑轮廓与 Gauss-Newton 空间交线（SSI）

1. **1D 空间曲线精确消隐（HLR）——完备打断集合 + 中点射线法（严禁纯 2D `i_overlay` 直接裁剪曲线）**：

   * 绕到圆柱**前方**的曲线在 2D 屏幕上的投影同样位于圆柱投影多边形内部，若直接用纯 2D `i_overlay` 做布尔求差会把前景实线一并误裁！

   * **Appel 定量不可见性完备打断集合**：空间曲线可见性发生切换，当且仅当发生以下两类事件之一：

     1. **2D 投影交点**：曲线在 2D 屏幕投影下跨过曲面的轮廓折痕边（$(\mathbf{n}_1\cdot\mathbf{v})(\mathbf{n}_2\cdot\mathbf{v}) \le 0$）或开放边界边（M0a 可先用 2D Tile 网格测试全部三角边求稳，后续一行过滤至轮廓+边界边即可提速一个数量级）；

     2. **3D 穿透交点**：曲线在 3D 空间直接穿透某三角面片内部（此时穿透点在 2D 屏幕上不落在任何三角形边上），通过 `parry3d` BVH 线段-网格求交精准补齐。

   * **贴面曲线 Z-fighting 防抖细节**：对于本身贴合在曲面上的交线（如 `cylLower` 上的维维安尼曲线），① 3D 穿透求交要求子段两端到三角形平面的有符号距离真正跨越容差带 $[-\epsilon, +\epsilon]$（过滤共面抖动）；② 对打断后可见性恒定的每个子段，取其 3D 中点并沿视线向相机微移 $\epsilon_{\text{ray}}$（例如 $10^{-4} \times \text{包围盒尺度}$）再向相机射出 1 条 `parry3d` 射线。命中次数 `== 0` 归入 `visible` 实线，命中 `> 0` 归入 `hidden` 虚线（正面贴面线不被自身微抖动误挡，背面曲线仍被前壁稳稳挡住）。

2. **曲面映射 2D 填充字形可见性（`wrapWith`）**：

   * 矢量和位图共享折痕、投影与局部深度比较。只有同一贴附局部可豁免，宿主其他部分仍须参与遮挡。不透明前景用布尔差裁除，半透明前景按深度分层，在覆盖层前绘制一次。
   * 所有路径按填充 alpha 的 0、开区间 (0,1)、1 区分不遮挡、透射和完全遮挡。曲线默认 `HiddenLine`，外部轮廓默认 `OpaqueOnly`，由 `RenderOptions` 显式选择。隐藏线样式不改变几何判断。屏幕标注置顶，笔画裁剪考虑实际宽度。
   * 旋转环带共用极点扇、绕序和边分类。标准锥使用真实尖顶，显式微截顶按有效半径封盖。光滑侧面和周期缝不产生自动折痕，保留真实折角和显式网格。

3. **2.5D 面片消隐与非接触循环遮挡（Newell 偏序 + Tarjan SCC）**：

   * 仅靠 3D BVH 无法检测出空间中**互不接触**却构成循环遮挡（$A \prec B \prec C \prec A$）的三个交错三角形。

   * **两阶段流水线**：先对真实 3D 相交面片做交线切分；随后在相机投影空间构建 2D 屏幕包围盒重叠 + Newell 五项分离平面有向深度依赖图，利用 **Tarjan 强连通分量（SCC）** 找出所有节点数 $> 1$ 的循环遮挡簇，仅对簇内面片做局部平面切分（M0a/Phase 1 先落地 3D 相交切分 + 深度排序，Phase 3 补齐 Newell SCC 局部切分）。

4. **光滑曲面轮廓线（Silhouette）零等值贝塞尔提取**：

   * 对已知顶点解析法向 $\mathbf{n}_i$ 的曲面，计算视角点积标量 $g_i = \mathbf{n}_i \cdot \mathbf{v}_i$；在 $g$ 异号的三角形内部线性插值提取 $g = 0$ 等值线段并拟合成三次贝塞尔曲线，低面数即可输出印刷级平滑外轮廓（仅在折角超阈值的几何硬边提取网格折线）。

5. **代数曲面空间交线（SSI）——网格种子 + Gauss-Newton 投影 + 奇点锚定**：

   * **放弃纯符号消元 + 梯度叉积** $\nabla F_1 \times \nabla F_2$ **追踪器**（一般二次曲面交线为亏格 1 椭圆曲线无初等参数解；且即便维维安尼曲线在自交点 $(2, 0, 0)$ 处也存在 $\nabla F_1 \times \nabla F_2 \equiv \mathbf{0}$ 导致追踪卡死）。

   * **混合鲁棒管线**。对隐式表达式进行体素播种、梯度叉积追踪和 Gauss-Newton 校正。CAS 提供满足两个零水平集且梯度叉积为零的孤立候选点。验证后将候选点用于奇点锚定。符号辅助失败时保留数值交线并报告降级。

### 4.4 独立渲染层、PDF 抗锯齿白缝根治与三种透明度模式

PDF 和 SVG 共用内核的有序局部分层。材质分组与贴花分组独立，导出端只负责裁剪、消缝和原生透明组。

「理工科网格片轮廓风格」与「平滑渐变风格」完全共享上游几何与 `Lighting` + `Material` 着色计算，仅在 PDF 写入末端按 `ShadingMode` 分发：

* **抗锯齿白缝（Conflation Artifact）防御与半透明叠色规则**：

  * **`Gouraud` 模式（Type 4 单流 + 精确溶解外轮廓 `W* n` 抗锯齿裁剪 + `0.5 pt` 微裙边）**：同一连通可见曲面片（含半透明物体的 `back_tris` 与 `front_tris`）合并写入**单个 PDF Shading Type 4 自由网格顶点流**（内部光栅化零接缝）；同时在 `mathdraw-core::clip_contour` 中经 `i_overlay` 溶解该片集的精确闭合 2D 外环与内洞，在原三角形底层前置一圈按边界顶点色插值的 `0.5 pt` 外扩微裙边（Bleed Skirt），并在 PDF（`q ... W* n /Sh sh Q`，半透明片集内置于 Form XObject 中）与 SVG（`<clipPath clip-rule="evenodd">`）执行精确矢量裁剪。该设计既彻底消除主流 PDF 阅读器对裸 `sh` 边界不做抗锯齿导致的 1px 阶梯锯齿，又避免启发式 2D 样条弯折带来的立方体棱角鼓包与低面数环面轮廓凹凸振荡。

  * **`Faceted` 有显式 `meshEdge`**：基于无向边哈希表执行**共享边去重**，防止半透明公共边双重叠加发黑；去重后的网格线本身已覆盖公共边，**不附加** `0.18 pt` 防缝描边。

  * **`Faceted` 无显式 `meshEdge` 且不透明（`alpha == 1.0`）**：对纯色填充三角片自动补 `0.18 pt` 同色 `Bevel` 描边，遮蔽 PDFium / MuPDF / Preview 边缘抗锯齿白缝。

  * **`Faceted` 无显式 `meshEdge` 且半透明（`alpha < 1.0`）**：**严禁在 `PerFacet` 半透明下附加 `0.18 pt` 同色描边**（否则相邻公共边及三角形自身描边内半宽会与填充二次混合，白缝会变成深色蛛网细纹）。此时应走 **`PerSheetGroup`**——组内以 `alpha = 1.0` 不透明填充并启用 `0.18 pt` 同色 `Bevel` 描边彻底消缝，组外再统一施加 `alpha` 透明度。

* **三种精细化透明度模式（`TransparencyMode`）**：

  * **`PerFacet`（仅建议搭配显式 `meshEdge` 网格线时使用）**：切分排序后的逐片透明叠色，配合去重网格线能清晰透过前壁看到闭合柱面/球体的后壁与内部空间交线。

  * **`PerSheetGroup`（`defaultMat` 默认模式，无网格线半透明曲面与平面首选）**：按法向朝向与深度单调性将前表面片集、后表面片集分别建入各自独立的 PDF Isolated Transparency Group（组内不透明 + `0.18 pt` 防白缝，组外统一半透明），兼顾无白缝、零叠黑线与前后壁透视层次。

  * **`WholeObjectGroup`**：默认禁用，仅在刻意需要剪影效果或不需透视后壁的实心装配体时显式开启；PDF 与 SVG 后端均提供独立整物体透明组实现（将整物体前后壁合入同一 Isolated Form XObject / `<g opacity>`）。

### 4.5 核心自研几何桥接层工程规模量化评估

底层最重型的布尔、BVH、2D 布尔、符号引擎与 PDF 编解码已由成熟库吸收 85% \~ 90%，自研 Rust 矢量降维桥接层体量高度可控（合计约 1,500 \~ 2,000 行干净 Rust）：

| 自研桥接子模块 | 预估 Rust 代码量 | 实现策略要点 | 
| ----- | ----- | ----- | 
| **PDF 防白缝、外轮廓裁剪与共享边去重** | \~240 行 | 合并 Type 4 流 + `i_overlay` 精确 `W* n` 抗锯齿裁剪与 `0.5pt` 微裙边 + 分档 `0.18pt` bevel + 无向边去重 | 
| **`unwrapUVItems` 跨周期切断 & 近平面裁剪** | \~120 行 | 按 U、V 各自周期插值切缝 + 齐次 Clip-Space 近平面裁剪 |
| **Gauss-Newton SSI 投影收敛器** | \~150 行 | `parry3d` 网格种子 + $2\times 3$ 伪逆迭代 + 奇点锚定 | 
| **光滑轮廓零等值贝塞尔提取** | \~180 行 | 三角形内部 $\mathbf{n}\cdot\mathbf{v}=0$ 等值线段连结与拟合 | 
| **1D 曲线完备 HLR 切分** | \~320 行 | 2D 轮廓/投影边交点 $\cup$ 3D 穿透点联合打断 + 贴面 $\epsilon$ 防抖中点射线判定 | 
| **Newell 偏序 + Tarjan SCC 局部切分** | \~700 \~ 1,000 行 | M0a/Phase 1 仅做 3D 相交切分+深度排序，Phase 3 补齐 SCC 环切分 | 

## 5. 即时缓存 RPC 协议与 Rust 核心数据结构草案

```
/// 跨 ghcid 热重载持久命中的算子缓存键
#[derive(Hash, Eq, PartialEq, Clone)]
pub struct OpCacheKey {
    pub op_name: &'static str,
    pub input_hashes: Vec<u64>,
    pub params_hash: u64,
}

/// 驻留 Rust 守护进程内存的轻量几何句柄（不往返拷贝重网格）
#[derive(Clone, Copy, Hash, Eq, PartialEq, Serialize, Deserialize)]
pub struct GeomHandle(pub u64);

/// 几何算子输入：既支持已驻留引擎的句柄，也支持前端纯值原语（如 cylinder cylSpec）的首次内联传入
#[derive(Serialize, Deserialize)]
pub enum GeomInput {
    Handle(GeomHandle),
    Inline(PrimitiveSpec),
}

/// 句柄缓存元数据与字节级 LRU + Session Pinning 配置
pub struct CacheEntryMeta {
    pub handle: GeomHandle,
    pub estimated_bytes: usize, // 网格顶点/索引 + BVH 内存估算
    pub pin_count: u32,         // 活跃会话钉住计数，> 0 时绝不淘汰
    pub last_used_tick: u64,
}

pub struct DaemonCacheConfig {
    pub max_bytes: usize,       // 默认 512 * 1024 * 1024 (512 MB)
}

/// 周期性参数域标记（用于 unwrapUVItems 和 unwrapVisibleUV 自动切缝）
#[derive(Clone, Serialize, Deserialize)]
pub struct PeriodicRange {
    pub min: f64,
    pub max: f64,
}

/// 参数曲面经切分/布尔后保留的宿主元数据
#[derive(Clone)]
pub struct ParametricHost {
    pub host_id: u64,
    pub u_periodic: Option<PeriodicRange>,
    pub v_periodic: Option<PeriodicRange>,
    pub clip_planes: Vec<[f64; 4]>, // ax + by + cz + d >= 0
}

/// 公开给用户的几何求解器选项（默认 Auto，支持透明覆盖）
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum GeometrySolver {
    Auto,
    LightCut,
    Manifold,
    Cgal,
}

/// 三种半透明渲染语义
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum TransparencyMode {
    PerFacet,
    PerSheetGroup,
    WholeObjectGroup,
}

pub struct MaterialSpec {
    pub base_color: [f32; 4],
    pub specular: f32,
    pub shininess: f32,                      // Blinn-Phong 高光指数（默认 24.0）
    pub crease_angle_deg: f64,               // 轮廓硬棱二面角阈值（默认 32.0°）
    pub cel_bands: Option<u8>,
    pub mesh_edge: Option<StrokeStyle>,      // 共享边去重绘制
    pub transparency: TransparencyMode,      // PerFacet | PerSheetGroup | WholeObjectGroup
    pub shading: ShadingMode,                // Faceted | Gouraud | CoonsPatch
}

/// 第 2 层场景级底层数值与导出调优参数（全部字段 #[serde(default)] 零破坏兼容）
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TuningSpec {
    pub hlr_ray_bias: f64,            // 默认 0.0025
    pub hlr_ray_bias_min: f64,        // 默认 0.012
    pub hlr_pierce_eps: f64,          // 默认 1e-4
    pub sil_open_ray_bias: f64,       // 默认 0.004
    pub sil_smooth_normal_bias: f64,  // 默认 0.0015
    pub sil_smooth_view_bias: f64,    // 默认 0.0004
    pub sil_corner_split_deg: f64,    // 默认 41.4°
    pub sil_simplify_pt: f64,         // 默认 0.35 pt
    pub raster_max_px: u32,           // 默认 420（钳位 16..2048）
    pub anti_seam_bevel_pt: f64,      // 默认 0.18 pt
    pub panel_border_width_pt: f64,   // 默认 0.5 pt（<= 0 关闭外框）
}

/// Shared vector layout and asset compilation.
pub trait FormulaProvider: Send + Sync {
    fn compile(&self, source: &str) -> Result<CompiledFormula, String>;
    fn layout_tex(&self, source: &str) -> Result<VectorLayout2D, String> {
        self.compile(source).map(|result| result.layout)
    }
}

/// 即时 Unix Socket 请求协议（MessagePack）
#[derive(Serialize, Deserialize)]
pub enum RpcRequest {
    Sweep { curve: Curve3DData, profile: Profile2D, opts: SweepOptions },
    CutByPlane { target: GeomInput, plane: [f64; 4], solver: GeometrySolver, opts: CutOptions },
    IntersectSurfaces { eq1: String, eq2: String },
    IntersectCurveSurface { curve: Curve3DData, surface: GeomInput },
    TexLayout { source: String },
    TexAsset { source: String },
    FormulaLayout { backend: FormulaBackend, source: String },
    FormulaAsset { backend: FormulaBackend, source: String },
    RegisterParamSurface { u_range: (f64, f64), v_range: (f64, f64), samples: Vec<[f64; 6]>, u_periodic: Option<PeriodicRange>, v_periodic: Option<PeriodicRange> },
    TransformMesh { target: GeomInput, matrix_4x4: [f64; 16] },
    ImportAsset2D { path: String, page: Option<u32> },
    ImportPdfDoc { path: String },
    ExtractPdfPage { doc_handle: u64, page: u32 },
    TextLayout { text: String, font_path: Option<String>, size_pt: f64 },
    RequireProtocol { version: u32 },
    WrapWith { host: GeomInput, rect: UVRect, opts: WrapOptions, style: WrapStyle, source: WrapSource },
    UnwrapItems { host: GeomInput, viewport_pt: [f64; 2], items: Vec<UVItem>, view: Option<UVView> },
    TexLabel3D { anchor: [f64; 3], source: String },
    TextLabel3D { anchor: [f64; 3], text: String, font_path: Option<String>, size_pt: f64 },
    RenderWith { options: RenderOptions, viewport_pt: (f64, f64), scene: Scene3DRef },
    ExportPdf { path: String, diagram: Diagram2DRef, emit_pdf_tex: bool },
    ExportSvg { path: String, diagram: Diagram2DRef },
    ExportGlb { path: String, scene: Scene3DRef },
    EndSession, // 解除本次会话句柄 Pin 标记并触发字节预算 LRU 回收
}

#[derive(Serialize, Deserialize)]
pub enum RpcResponse {
    Handle(GeomHandle),
    CutHandles { lower: GeomHandle, upper: GeomHandle },
    CurveBranches(Vec<Curve3DData>),
    Points3D(Vec<[f64; 3]>),
    Layout2D(VectorLayout2D),
    Diagram(Diagram2DRef),
    Ok,
    Err(EngineError),
}


```

## 6. 竞品定位对照、十大隐藏深坑防御矩阵与 Blender 开源参考

### 6.1 市面竞品空白对照

| 现有工具 | 符号计算 (CAS) | 纯矢量 3D 导出 | 隐藏线 / 曲面消隐 | 语法与实时体验 | 
| ----- | ----- | ----- | ----- | ----- | 
| [Asymptote](https://www.google.com/search?q=https%3A%2F%2Fasymptote.sourceforge.io%2Fasymptote_tutorial.pdf) | 无 | 弱（默认 PRC 或光栅化；`render=0` 复杂交面易穿帮） | 基础面片排序 | 类 C++ 命令式语法；无实时预览 | 
| [luadraw](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fpfradin%2Fluadraw) | 无（纯 Lua 数值） | 中（复杂 3D 退回位图 POV-Ray） | 画家算法，穿透需手工切割 | Lua + TikZ 混写；受限 LuaLaTeX 编译速度 | 
| [Typst + CeTZ / scenery](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2FGiggleLiu%2Fscenery%2Fblob%2Fmain%2Fscenery%2FREADME.md) | 无 | 中（无 Mesh Shading） | 画家算法，不支持穿透与循环遮挡 | 极快实时预览，但生态绑定 Typst 非 LaTeX | 
| [GeoGebra 3D](https://www.google.com/search?q=https%3A%2F%2Fgeogebra.github.io%2Fdocs%2Fmanual%2Fen%2Fcommands%2FExportImage%2F) | 强（内置 Giac） | **无**（3D 视图仅支持 PNG/GIF 位图导出） | 实时 OpenGL 渲染 | GUI 拖拽为主，不适合代码化出版定制 | 
| **Mathematica / Wolfram** | 最强（闭源） | **无**（3D 导出 PDF 默认强制栅格化） | 仅光栅化渲染 | 闭源付费；绘图选项繁杂；LaTeX 集成割裂 | 

### 6.2 十大隐藏深坑与防御策略速查表

| 编号 | 隐藏深坑 | 根因说明 | v8 强制防御策略 | 
| ----- | ----- | ----- | ----- | 
| **1** | **开放曲面 vs. 水密流形冲突** | 数学薄壳与开放 `sweep` 曲面无厚度，Manifold 直接拒收 | `Auto` 默认路由 `LightCut`；显式 `withSolver Manifold` 传入开放曲面时当场返回清晰 `DrawError` | 
| **2** | **`libgmp` 全局分配器崩溃 & 缓存内存泄漏** | GHC RTS 与 Giac/CGAL 共处同进程会篡改内存钩子；长驻缓存只存不删会涨内存 | Unix Socket 跨进程隔离 + `512 MB` 字节级 LRU 淘汰 + 会话级 `Session Pinning` | 
| **3** | **Giac 病态方程卡死预览** | 半成品方程触发 Gröbner 基指数爆炸或 OOM | `mathdraw-cas-worker` 独立常驻子进程 + 默认 `1.5s`（可全局/单次配置）超时熔断强杀重启 | 
| **4** | **SSI 奇点梯度叉积归零** | 如维维安尼曲线在 $(2,0,0)$ 处 $\nabla F_1 \times \nabla F_2 = \mathbf{0}$ | 网格 `parry3d` BVH 种子 + Gauss-Newton 投影 + Giac 奇点锚定 | 
| **5** | **切分后 UV 丢失与跨** $\pm\pi$ **横穿** | Manifold 切完丢失参数域；`unwrapUV` 跨越 $\pm\pi$ 画横穿伪影线 | 保留 `ParametricHost` 句柄与 `uPeriodic` 标记，跨周期跳变自动切分折线 | 
| **6** | **前景误裁、3D 穿透漏判与贴面抖动** | 纯 2D `i_overlay` 误裁前景曲线；只按 2D 边打断漏掉 3D 面内穿透；贴面线浮点碎切 | 「2D 轮廓/投影边 $\cup$ 3D 面片穿透点」联合打断 + 跨越 $[-\epsilon,+\epsilon]$ 过滤 + 射线起点向相机微移 $\epsilon_{\text{ray}}$ | 
| **7** | **互不接触面片的深度环** | 空间三个不接触三角面亦可构成 Newell 循环遮挡，3D BVH 扫不出 | 相机空间构建 2D 重叠 + Newell 五项检测有向图，Tarjan SCC 局部切分 | 
| **8** | **PDF 白缝与半透明描边叠黑** | 不透明相邻片抗锯齿漏白缝；`PerFacet` 半透明加 `0.18pt` 描边反变深色细纹 | `Gouraud` 合并 Type 4 流；`0.18pt` 同色描边仅限 `alpha == 1.0` 或 `PerSheetGroup` 组内 | 
| **9** | **`WholeObjectGroup` 抹除后壁** | 整个闭合体进同一 Transparency Group 会导致前壁完全遮死后壁 | 有网格用 `PerFacet`，无网格半透明用 `PerSheetGroup`，闭合体禁用整组剪影透明 | 
| **10** | **掠射自遮挡 / 极点 / 近裁剪面** | 贴图自遮挡闪烁、球极点法向退化、透视相机跨近平面坐标系翻转 | 宿主正面豁免 Bias + `Dual` 极点零保护回退 + 标准相机空间 Near-Plane Clipping | 

### 6.3 Blender 开源模块直接参考点

* **Grease Pencil `Line Art`**：直接参考其屏幕空间 Tile 网格加速、多级遮挡计数（Occlusion Level）与线段链式缝合（Chaining）数据流设计。

* **Blender 4.5 `Manifold` 集成层**：直接参考其 `Mesh <-> Manifold::MeshGL` 零损转换与基于 `OriginalID` / 属性插值还原 `ParametricHost` 与材质信息的写法。

### 6.4 工程实战排坑与根治记录（M0a -> Phase 3.9 全量复盘）

本节汇总从 M0a 原型到 Phase 3.9 冻结期间，在纯矢量 3D 渲染胶水层（`mathdraw-core` / `mathdraw-export` / `mathdraw-daemon` / 构建工具链）实际踩过的全部典型 Bug、走过的弯路及最终根治方案，供 Phase 4 维护与后续优化直接对照：

#### A. 几何构造与布尔切分

| 问题现象 | 根因 | 最终根治方案 | 
| ----- | ----- | ----- | 
| Manifold 布尔切口在 Gouraud 下变糊、硬棱消失 | 布尔输出网格默认共用顶点法向，跨切口平滑插值抹平了硬折痕 | 引入 `run_original_id` 来源追踪，按 `crease_angle_deg`（默认 `CREASE_COS = 0.90`）执行硬折痕顶点分裂 | 
| 极坐标参数曲面中心（$r=0$）与圆锥尖顶出现黑点/脏三角 | 极点处偏导叉积归零导致零面积三角形与零法向 | `TriMesh3D::from_param_grid` 自动过滤退化三角并修复极点法向；`cone` 采用可配置微半径尖顶闭合（`apex_eps_ratio`）与解析侧母线法向 | 
| 闭合环 `sweep` 接缝拧麻花，且管内出现多余隔板 | 首尾 RMF 标架存在累计扭转角；闭合脊线未屏蔽 `sweepCap` | 对闭合脊线执行 RMF 扭转角均匀回摊缝合（twist stitching），并在 `SweepOptions` 判定闭合时自动忽略端盖 | 
| 正交相机沿 $\pm Z$ 轴俯视时画面退化或翻转 | 视线与默认上向量 `(0, 0, 1)` 共线导致视图矩阵奇异 | `CameraSpec::orthographic` 内置 `safe_up_vector` 守卫，共线时自动切换正交参考上向量 | 

#### B. 轮廓提取、HLR 消隐与深度排序

| 问题现象 | 根因 | 最终根治方案 | 
| ----- | ----- | ----- | 
| 正交视角赤道光滑轮廓出现断点或重复段 | 零等值线 $\mathbf{n}\cdot\mathbf{v}=0$ 恰好穿过网格顶点产生退化交叉 | 在等值线提取中引入 Simulation-of-Simplicity 微小偏置消除零点退化 | 
| 圆柱光滑侧轮廓与底面圆环交界处出现 `~1.19 pt` 白缝，或 `loft` 顶边出现自遮挡虚线 | 单一射线偏置无法兼顾双面硬折痕与单面开放边界：底盖背向法向会把折痕推入体内误判遮挡 | `silhouette.rs` 以 `SampleKind::{Smooth, Crease, OpenBoundary}` 分流：`Crease` 沿双面外角平分线叠加外法向偏置，`OpenBoundary` 背面保持纯相机向偏置（永久回归测试 `cylinder_bottom_rim_closes_with_smooth_silhouette`） | 
| 轮廓拟合在圆锥顶或切口尖角处出现 S 形过冲 | 连续 Catmull-Rom 样条跨过大转角尖点强行保持 $C^1$ 连续 | 轮廓拟合引入尖角切向分裂（`TuningSpec` 可调角度阈值），超过阈值拆分为独立 `C0` 尖角段 | 
| 透过半透明箱壁看到的内部不透明物体边线消失或发白（SugarBox 缺陷） | 不透明网格计算可见轮廓 HLR 时误将半透明网格纳入遮挡体；SVG 导出将所有轮廓推迟到所有网格之后绘制 | `scene.rs` 中不透明网格可见轮廓 HLR 跳过半透明遮挡体（仅保留半透明自遮挡），并统一 PDF/SVG 为逐网格「正面片集 + 可见轮廓」交替发射 | 
| 半透明大平板（箱壁 / 双切平面）与内部小立方体深度排序翻转、箱壁撕裂 | 仅凭质心深度或深度区间无法正确排序跨越整个视口的大平板 | `order_meshes_newell` 升级为精确 **3D 平面半空间分离判定**（`detect_mesh_plane` + `classify_mesh_vs_plane`），无需手工切片大平板（回归测试 `planar_translucent_wall_sorts_in_front_of_opaque_cube`） | 
| 贴面文字/多边形（`WrappedPolygon3D`）在邻近物体遮挡处穿帮 | 仅区分正面/背面无法处理跨物体局部遮挡 | 升级为 2D 重心深度核验的 `i_overlay` 精确差集裁剪（`clip_wrapped_to_contours`） | 

#### C. 三维锥体箭头与 2D 矢量资产

| 问题现象 | 根因 | 最终根治方案 | 
| ----- | ----- | ----- | 
| 三维坐标轴直线穿过 `ConeMarker3D` 锥身甚至从锥顶捅出（Villarceau 缺陷） | 曲线原始折线直接画到端点，未为锥体高度预留退让空间 | 在 `markers.rs` 新增 `trim_polyline_for_cone_markers`，HLR 消隐前自动按锥体 `length` 沿弧长裁切端点线段（回归测试 `end_cone_marker_trims_shaft_to_cone_base`） | 
| 弯曲螺旋线末端三维锥体箭头底面偏心（可达半径 42%）且与虚线末端不垂直（偏角 `18.1°`） | 锥体按终点切线 $\gamma'(L)$ 放置，而线段按弧长截断在 $\gamma(L-\ell)$，曲率导致两者错位 | 新增 `ConeAlign` 双对齐策略（`Chord` 弦对齐保终点精度、`BaseTangent` 底面切线严格垂直），由 `eval_cone_marker_pose` 统一处理起点/中点/终点，Wire 协议 `#[serde(default)]` 兼容（回归测试 `curved_path_cone_align_chord_and_base_tangent`） | 
| `svgPath` 五角星闭合缺角；3D 小字号标注与贴面文字边缘发虚起锯齿 | `usvg` 扁平化漏保留 `Close` 闭合段且未按半线宽/miter 外扩包围盒；小字号走三角化 + `0.18 pt` bevel 描边 | 保留 `usvg::PathSegment::Close` 并补齐包围盒外扩；`ProjectedPoly2D` 新增原生闭合轮廓通道 `contours`（`wrapped_polys`/`unwrap_uv` 经 `i_overlay` 溶解内部三角边），以 PDF `f*` / SVG `fill-rule="evenodd"` 无描边单路径填充 | 

#### D. PDF / SVG 纯矢量着色与导出

| 问题现象 | 根因 | 最终根治方案 | 
| ----- | ----- | ----- | 
| 半透明 `Faceted` 平面出现三角对角线抗锯齿白缝 | `defaultMat` 原默认 `PerFacet` 透明模式，相邻三角片边缘在抗锯齿时透出底色 | `defaultMat` 默认升级为 `PerSheetGroup`（PDF Isolated Form XObject / SVG `<g opacity>`），组内不透明 + 统一 `0.18 pt` `BevelJoin` 消缝，组外统一施加透明度 | 
| Type 4 Gouraud 裸 `sh` 边界在无描边圆锥直母线与半透明环面边缘出现明显 1px 阶梯锯齿 | 主流 PDF 渲染器（Poppler/Cairo、MuPDF、PDFium）对裸 `/Sh sh` 外边界不做抗锯齿 | **路线演进与弯路复盘**：首版曾尝试对 `i_overlay` 溶解后的轮廓按 `48°` 拐角阈值拟合三次 Bézier，但极端测试暴露两大畸变——（1）3/4 视角立方体投影六边形外转角约 `42°`，直棱被误平滑鼓成圆枕头；（2）低面数环面/球体平面三角地平线呈锯齿折线，强行 $C^1$ 插值引发凹凸振荡。**最终根治（`clip_contour.rs`）**：直接用 `i_overlay` 溶解的**精确闭合多边形外环与内洞**执行 PDF `W* n`（半透明内置于 Form XObject）与 SVG `<clipPath clip-rule="evenodd">` 矢量抗锯齿裁剪，并在原三角形**底层**前置 `0.5 pt` 外扩微裙边（Bleed Skirt），同时给足曲面采样（如向量场圆锥 `12 -> 28` 段）；实现 100% 消除 1px 锯齿、零几何畸变、零内部着色污染 | 
| 隐藏虚线在每段贝塞尔接缝处相位重置变乱，且未压缩 PDF 体积偏大 | 每条三次贝塞尔独立成路径导致虚线周期重算；流未启用压缩 | 出口层执行连续贝塞尔子路径自动链式缝合（`contiguous Bezier chaining`），并全量开启无损 `flate2` `/Filter /FlateDecode`（典型 PDF 体积直降 \~66%） | 

#### E. 构建脚本、守护进程与跨环境工具链

| 问题现象 | 根因 | 最终根治方案 | 
| ----- | ----- | ----- | 
| `scripts/build_all_demos.py` 在 `ghcup`/`cabal` 环境报 `Could not find module 'Network.Socket'`；在仓库根目录 `cabal run` 找不到 `.cabal`；`--test` 目标名错误 | `network` 装在 `~/.cabal/store` 而非全局 `ghc-pkg`；`mathdraw.cabal` 位于 `haskell/` 且部分旧示例输出路径为 `../review/`；test-suite 实际名为 `mathdraw-test` | 脚本检测 `PATH` 中有 `cabal` 时默认启用 `cabal` 模式：在 `haskell/` 下一次性并行 `cabal build exe:<...>`，用 `cabal -v0 list-bin` 取二进制路径后按源码路径自动切换 `cwd`（`haskell/` 或仓库根目录）直接执行；无 `cabal` 环境自动回退共享对象缓存的裸 `ghc`（支持 `--use-cabal`/`--use-ghc` 覆盖）；修正 `cabal test mathdraw-test`，并由脚本自动托管单一 `mathdraw-daemon` 启停与套接字清理 | 

## 7. 分阶段推进路线（从 M0a/M0b 到 Phase 4）

**Phase 4 前 Core 修订**。按[可见性推进手册](docs/PRIMITIVE_VISIBILITY_PLAN.md)批准更新冻结接口。Haskell 会话先用 `RequireProtocol` 校验版本 1，再使用 `WrapWith`、`UnwrapItems`、`RenderWith`，删除对应旧入口，Haskell 和 daemon 同版本升级。历史阶段中的 API 名称以当时版本为准。

为降低早期跨模块联调风险，将启动阶段拆分为 **Milestone 0a（纯 Rust 渲染验真）** 与 **Milestone 0b（协议与 Haskell 闭环）**，随后按四阶段递进：

1. **Milestone 0a：纯 Rust 最小渲染闭环与四大阅读器视觉验真（预计第 1 周）**

   * **范围收缩**：暂不写 Unix Socket 守护进程、暂不接 Giac、暂不接 `realtime-tex`、暂不实现 Newell SCC。

   * **核心交付**：纯 Rust 二进制直接运行硬编码基准场景（参数圆柱 + 参数化维维安尼曲线 + `LightCut` 平面切分移开 + 简单 2D 多边形路径 `wrapOnto` + 「2D 投影边 $\cup$ 3D 穿透点」联合打断与 $\epsilon$ 偏置中点射线 HLR + `Faceted` 共享边去重 / `PerSheetGroup` 纯矢量 PDF），并将底层渲染数据结构彻底定型。

   * **强制验收基准**：输出的基准 PDF 必须在 **Adobe Acrobat、Chrome（PDFium）、Apple Preview、MuPDF** 四大主流阅读器上通过渲染检查，确认无抗锯齿白缝、无半透明叠加黑边、无限放大矢量清晰。

2. **Milestone 0b：常驻守护进程协议与最小 Haskell `Draw` 客户端闭环（预计第 2 \~ 3 周）**

   * **核心交付**：将 M0a 已验证定型的 Rust 渲染管线封装进 `mathdraw-daemon`，打通 Unix Domain Socket + MessagePack + `512 MB` LRU / `Session Pinning` 缓存，接入最小纯 Haskell2010 `Draw` 客户端复现同一基准图。

3. **Phase 1：Rust 核心完善与 `cas-worker` 接入（预计 2 周）**

   * 补齐 `ClosedProfile` / `OpenProfile` RMF `sweep`、光滑轮廓零等值贝塞尔插值、`Lighting` + `Material` 独立渲染层与 `Gouraud` 单一 Type 4 流写入。

   * 接入 `mathdraw-cas-worker` 子进程隔离的 Giac，落地 Gauss-Newton 多分支空间交线（SSI）。

4. **Phase 2：纯核心 Haskell2010 EDSL 与 `ghcid` 热重载（预计 2 \~ 3 周）**

   * 完善零扩展 `MathDraw.Core`（`infixl 8 |>`、`Draw` Monad、`Dual` 自动求导、`withSolver`、`pt` 物理视口）与 `MathDraw.Std.Layout`（`|||`、`===`、`strutX`、`strutY`）。

   * 跑通 `ghcid` 保存代码 $\to$ `mathdraw-daemon` 缓存命中增量重绘的秒级预览闭环。

5. **Phase 3：工业级布尔、完整 HLR、正交/斜投影与公式引擎接入（预计 4 \~ 6 周）**

   * 接入 **Manifold** 实现自动路由与 `ParametricHost` 无损透传（`GeometrySolver::Cgal` 仅预留接口与 `SOLVER_UNAVAILABLE` 回退）；补齐非接触面片的 Newell 偏序 + Tarjan SCC 局部切分、跨物体虚线轮廓消隐与 `wrapOnto` 折痕 + `i_overlay` 裁剪。

   * 落地三层正交投影与 UV 体系：Camera 层新增正交投影 `orthoCamera`（配合 `render2d` 出三视图/轴测图）；单对象平面投影层新增任意 `Plane3D` 构造及正交/斜投影（`projectCurveOntoPlane`/`projectCurveAlong`、`projectMeshOntoPlane`/`projectMeshAlong`，网格经 `i_overlay` 布尔并集去重叠，平行退化报 `DEGENERATE_PROJECTION`、零面积返空网格）；UV 层完善 `unwrapUV` 跨周期自动切缝。

   * 落地可插拔 `FormulaProvider`（Phase 3 首选轻量按需 `latex`+`dvisvgm --no-fonts` 进 `DaemonCache`，零常驻 400 MB 内存；预留 `rtex serve` / Typst 扩展槽）；补齐 `outputPdf` 无损 `FlateDecode` 流压缩、`outputSvg`（纯 `<path>` 轮廓不嵌字体）、`outputGlb`（单文件二进制 `.glb`），以及 CAS 超时双层配置（`mathdraw-daemon --cas-timeout-ms` 与 EDSL 单次算子覆盖）。

6. **Phase 3.5：核心原语收口、纯 Rust `input` 资产导入与接口冻结（Phase 4 前置基线）**

   在进入 Phase 4 编写 `MathDraw.Std.*` 上层生态库之前，集中补齐并冻结 `MathDraw.Core` 全部底层几何/渲染原语与 RPC 协议，避免上层开发阶段反复改动内核协议：

   * **100% 纯 Rust 外部资产导入（`input` 语法，零外部 CLI 依赖）与完备 `wrapOnto`**：

     * 落地 `input`（按后缀自动分发，`.pdf` 默认第 1 页）、`inputSvg`（纯 Rust `usvg` 展开 `transform` 与多色填充/描边）、`inputPdfPage` / `inputPdfDoc` + `pdfPage`（纯 Rust `hayro-svg`/`hayro-interpret` 解析多页 PDF 并按页提取，选页在导入阶段完成不侵入 `wrapOnto`，零 `dvisvgm`/`pdf2svg` 依赖）与 `inputImage`（纯 Rust `image` crate 读取 PNG/JPG），结果统一缓存于 `DaemonCache`；

     * 升级 `wrapOnto` 支持**带孔洞复合多边形**（外环 + 内环 `holes` 传入 `earcutr`，完整支持 `O`/`A`/`0` 及任意 SVG 复合路径）、**多色矢量资产**以及**位图曲面映射**（曲面可见投影区逆向 UV 采样 + 纯矢量外轮廓 PDF Clipping）；

     * 将 `wrapOnto` 宿主从圆柱泛化至所有带 `ParametricHost` 的参数曲面（`sphere`、`cylinder`、`paramSurface`、`sweep` 开放带状曲面），并在 Rust 内部对共面宿主（如 `1×1` 平面 `paramSurface`）自动启用零曲率细分仿射快路径，内核不单设 `planePatch` 原语。

   * **通用参数曲面原语 `paramSurface` / `paramSurfaceNum`**：打通 `MathDraw.Core.Dual.evalSurfaceWithNormal` 到 Rust RPC 的完整链路，直接支持环面、马鞍面、莫比乌斯带、空间任意平面等 $(u,v)\mapsto(x,y,z)$ 参数曲面（自动携带解析法向与 `ParametricHost` 周期边界）。

   * **无万向节死锁 3D 旋转与缩放**：底层统一使用单位四元数（`glam::DQuat`）与 4×4 仿射矩阵（法向量同步用逆转置矩阵变换），拒绝欧拉角主接口；EDSL 补齐 `rotateAxis`、`rotateX`/`rotateY`/`rotateZ`、`rotateFromTo`、`rotateQuat` 与 `scale3d`。

   * **曲线-曲面求交与弧长工具**：落地 `intersectCurveSurface :: Curve3D -> Geometry3D -> Draw [Pt3]`（经 `parry3d` BVH 精确求交并即时返回真实三维坐标供 Haskell 原生逻辑反查），补齐 `segment3d` 与 `evalCurveAtArc`。

   * **普通文本矢量化、3D 悬浮标注与渲染收口**：新增纯 Rust `ttf-parser` 驱动的 `textLayout` / `textLabel3d`（离线零 TeX 依赖，既可悬浮也可贴面）与 `texLabel3d`（均为 3D 锚点屏幕对齐 Billboard 标注，1:1 物理 `pt` 字号；空间平面透视/轴测字直接通过 `paramSurface` + `wrapOnto` 实现）；顺带收口 `celBands` 分层色带着色与 `unwrapUV` 对贴面多边形的展开。

   * **真实显隐遮挡层级**：PDF 与 SVG 渲染后端统一将隐藏轮廓虚线（`hidden_silhouette_stroke`）与隐藏曲线虚线（`hidden_stroke`）置于 `hidden_pass`（背面三角形之后、正面三角形之前），不再强制置顶绘制——正面不透明时完全遮挡，正面半透明时按真实 alpha 混合透出。

   * **阶段验收基准（已完成）**：新增 Phase 3.5 综合演示（含纯 Rust `input` 导入 SVG / 多页 PDF 指定页 / PNG 贴合通用参数曲面与平面 + 孔洞字母 + 无死锁旋转 + `intersectCurveSurface` 交点垂线 + `texLabel3d`/`textLabel3d`），`cargo test` / `cabal test` / `ghcid` 热重载与 PDF/SVG 审阅全部通过。

7. **Phase 3.9：面向上层 `std` 生态的底层原语终版补全与 Core 协议最终冻结（Phase 4 前置终版基线）**

   在正式启动 Phase 4 编写 `MathDraw.Std.*` 生态库之前，补齐所有无法在 `std` 层低成本模拟的底层几何/绘图原语，完成 `MathDraw.Core` 协议的最终冻结：

   * **通用 2D 自由矢量绘图（`Path2D` / `svgPath`）、裁剪覆盖层与箭头装饰钩子（`MarkerSpec`）**：

     * Core 提供与 PDF 路径指令（`m`/`l`/`c`/`h`/`f`/`S`）1:1 对应的 `Path2D` 组合子（`moveTo`/`lineTo`/`cubicTo`/`quadTo`/`arcTo`/`closePath`，支持同时指定填充与描边）及即时 RPC 包装 `svgPath :: String -> Maybe Color -> Maybe StrokeStyle -> Draw Asset2D`（构造期即报解析错误）（复用 `usvg` 解析 SVG `d` 字符串），统一产出 `Asset2D`；

     * 在 `StrokeStyle` / `Curve3D` 上新增端点与中段装饰钩子（`startMarker`、`endMarker`、`midMarkers`），支持 **2D 屏幕空间物理 `pt` 箭头**（以任意 `Asset2D` 定义形状）与 **3D 切向锥体箭头**；具体预设样式（`stealthArrow`、`latexArrow`、`barbArrow`、`dotMarker`、`tickMarker` 等）全部放在 `std` 层；

     * 新增 `overlay2d` 与 `clipBy2d`，允许直接向 `Diagram2D` 叠加 2D 矢量层与裁剪区，服务于图例、色条（Colorbar）、标注引线（Callout）与 2D 平面/交换图。

   * **每顶点/每面标量场与颜色插值通道（Vertex Color / Scalar Field）**：

     * 在 `TriMesh3D` 上开放每顶点（或每面）RGB 颜色 / 标量属性通道，直接对接 PDF Type 4 Gouraud 阴影的原生每顶点颜色插值，为 `std` 提供曲面高斯曲率 $K$、平均曲率 $H$、高程热力图与势能面着色能力。

   * **轻量 3D 点标记与批量实例化（`marker3d` / `instancedMesh`）**：

     * 提供按真实深度参与遮挡的 2D 物理尺寸 3D 点/符号标记 `marker3d`，以及同构网格的批量变换实例化 `instancedMesh`，避免向量场数百箭头、采样点云与交点高亮逐个构造独立重型网格带来的 HLR 开销。

   * **显式几何与投影反查原语（`evalCurveTangent` / `projectPoint` / `boundingBox`）**：

     * 补齐曲线切向量与 Frenet 标架查询（`evalCurveTangent` / `evalCurveFrame`）、3D 世界点到 2D 视口物理 `pt` 坐标的投影反查（`projectPoint`，支撑 `std` 在 2D 覆盖层做精准防重叠引线标注）以及几何/场景包围盒查询（`boundingBox`，支撑 `std` 自动推导坐标轴范围与相机构图）。

   * **显式多面体、圆锥/圆台、放样与旋转/拉伸实体原语（`polyhedron` / `cone` / `loft` / `revolve` / `extrude`）**：

     * 新增支持锐边（Sharp Crease）显式标记的顶点+面片构造 `polyhedron`；

     * 新增解析侧母线法向且无尖顶退化的圆锥/圆台原语 `cone`（支持 `rBottom`/`rTop`/`height` 与锥面 `ParametricHost`，并直接服务于 3D 锥体箭头与圆锥曲线截面）；

     * 新增多截面平滑蒙皮放样原语 `loft`（支持不同形状 3D 截面曲线间过渡并自动附带 `ParametricHost`），以及 2D 截面绕轴旋转体 `revolve` 与沿轴拉伸体 `extrude`。

   * **曲线逐顶点渐变着色（Mathematica `ColorFunction` 对等原语）**：

     * `Curve3D` 新增可选 `vertex_colors: Option<Vec<ColorRgba>>`，HLR 消隐分割时沿切分参数 $t \in [0,1]$ 自动线性插值端点色，可见实线段与隐藏虚线段共享连续渐变色（PDF / SVG 双后端一致支持）；

     * EDSL 暴露 `stroke3dColored`、`colorFunctionCurve :: (Pt3 -> Double -> Color) -> ...` 与 `evalColormapHs`，与曲面侧 `setVertexColors` / `applyScalarColormap` / `paramSurfaceWithScalar` 共同构成完整的曲线+曲面 `ColorFunction` 底层能力。

   * **纯 Rust 外部三维网格导入原语（`.obj` / `.stl`）与导出层重构**：

     * 新增 `importMesh3d :: FilePath -> MeshImportOpts -> Draw Geometry3D`（便捷别名 `importObj`、`importStl`），由 `mathdraw-core::mesh_io` 直接解析 Wavefront `.obj`（支持 `v`/`vt`/`vn`、多边形扇形三角化与负索引）与 ASCII / Binary `.stl`，支持按折痕角（`crease_angle_deg`，默认 `35°`）自动计算平滑/硬棱混合法向及可选居中单位化（`normalize_unit`）；

     * 原 `crates/mathdraw-pdf` 正式重构更名为 **`crates/mathdraw-export`**，统一承接 PDF / SVG / glTF 2.0 多后端导出。

   * **两层参数可配置化架构（端到端零破坏收口）**：

     * 针对几何构造边界、数值求解容差、轮廓拟合与导出样式中的硬编码常量，采用「**两层收口**」统一暴露到 Rust Core、MessagePack RPC（全量新增字段标注 `#[serde(default)]` 严格向后兼容，缓存哈希同步纳入）与零扩展 Haskell2010 `MathDraw.Core`：

       1. **第 1 层（按原语语义选项）**：`SweepOptions`（新增 `sweepClosed :: Maybe Bool`、`sweepClosureEps`，闭合脊线自动忽略 `sweepCap` 避免内部隔板）、`RevolveOptions`（`revolveClampFull`、`revolveClosedV` 与 `revolveWith`）、`MaterialSpec`（`matShininess`、`matCreaseAngleDeg` 与 `shininess`/`creaseAngle`）、`boolOpWithCrease`、`applyScalarColormapRange`/`paramSurfaceWithScalarRange`（多图共享固定值域色阶）、`cameraClip`（自定义 `(near, far)` 裁剪面）、`SsiOptions`/`intersectSurfacesWith`、`CutOptions`（`cutPlaneEps`/`cutCapWeldEps`）、`coneWithApexEps` 与 `AssetFlattenOpts`（`svgPathWith`/`textLayoutWithOpts`）；

       2. **第 2 层（场景级 `TuningSpec` 专家调优包）**：通过 `tuning :: TuningSpec -> Scene3D -> Scene3D` 统一覆写 HLR 射线偏置与穿透防抖、轮廓拟合尖角分裂与简化容差、位图采样上限、`anti_seam_bevel_pt` 及 `panel_border_width_pt`（设为 `<= 0` 关闭面板外框）。

   * **渲染鲁棒性与视觉细节收口**：

     * `silhouette.rs`：**法向感知的掠射边缘可见性判定**——在 `collect_crease_segments_3d` 中保留外法向并以 `SampleKind` 区分 `Smooth`、`Crease`（双面硬折痕）与 `OpenBoundary`（单面开放边界）；在 `is_sample_visible_against` 中对 `Crease` 始终沿双面外角平分线叠加外法向推离 `sil_smooth_normal_bias * scale`（不受底盖背向影响），仅对 `OpenBoundary` 背面（$\mathbf{n}\cdot\mathbf{d} < -0.05$）保持纯相机向偏置 `sil_open_ray_bias`，既消除 `loft` 顶边自遮挡虚线，又彻底根治圆柱光滑侧轮廓与底面圆环交界处的 \~1.19 pt 断裂白缝（已纳入永久回归测试 `cylinder_bottom_rim_closes_with_smooth_silhouette`）；同时引入圆锥微半径尖顶闭合与 Catmull-Rom 尖角切向分裂（消除锥顶黑块与轮廓 S 弯）；

     * `asset.rs`：保留 `usvg::PathSegment::Close` 闭合标记，补齐闭合描边 miter 钳位外扩与包围盒半线宽外扩（修复 `svgPath` 五角星闭合缺边）；

     * `mathdraw-export` & `MathDraw.Core`：将 `defaultMat` 默认透明模式升级为 `PerSheetGroup`，抗接缝 `BevelJoin` 描边默认统一为 `0.18 pt`（可通过 `TuningSpec` 覆写），根治半透明平面三角对角线抗锯齿白缝；`ProjectedPoly2D` 新增原生闭合轮廓通道 `contours`（`label3d`/`marker3d` 跳过三角化直出外环+孔洞，`wrapped_polys`/`unwrap_uv` 经 `i_overlay` 溶解内部三角边），PDF `f*` / SVG `fill-rule=\"evenodd\"` 无描边单路径填充彻底消除小字号与贴面文字锯齿；`TriMesh3D::from_param_grid` 自动过滤退化三角并修复极点（如 $r=0$）零法向。

     * `scene.rs` / `markers.rs` / `clip_contour.rs` / `mathdraw-export`：网格可见轮廓 HLR 跳过半透明遮挡体（仅保留半透明网格自遮挡）并统一 PDF/SVG 逐网格正面+轮廓绘制顺序，使半透明箱壁后方的不透明物体边线完整保留并自然叠色；`order_meshes_newell` 升级为精确 3D 平面半空间分离判定（无需手动切片大平板）；`trim_polyline_for_cone_markers` + `ConeAlign`（`Chord` 弦对齐 / `BaseTangent` 底面切线严格垂直对齐）同时解决直线穿模与弯曲路径末端偏斜问题；新增 `clip_contour.rs` 为全部 Gouraud 曲面片提供 `i_overlay` 精确闭合外轮廓 `W* n`（PDF）/ `<clipPath>`（SVG）抗锯齿裁剪与 `0.5 pt` 底层微裙边，根治无描边 Type 4 曲面（如向量场圆锥、半透明环面）的 1px 边界毛刺且保持零几何畸变。

   * **终版冻结验收基准（已完成）**：新增 6 个 Phase 3.9 专项演示、2 个 `luadraw` 经典复刻演示（`luadraw-sugar-box-demo`、`luadraw-villarceau-demo`）与 1 个 Type 4 边界抗锯齿压力测试演示（`type4-clip-stress-demo`），配套一键构建与运行脚本 `scripts/build_all_demos.py`（自动优先使用 `cabal` 并行编译），全量 18 个演示、31 项 Rust 单元测试与 Haskell `DualSpec` 全部通过；全量底层原语接口冻结并归档于 `docs/PRIMITIVES.md`，正式进入 Phase 4。

8. **原语发布收口（已批准）**。以[推进计划](docs/PRIMITIVE_RELEASE_PLAN.md)为准。统一 CLI `mathdraw` 负责启动配套 daemon 和隔离的 `--check` 自检。首发 Linux x86-64，配套 Cabal 源码包、安装回滚与离线自检。Giac 必需，LaTeX 和 Typst 分别可选，严格自检要求二者成功。
   * CAS 适配器使用独立版本的 JSON Lines 协议 v1，先握手再执行 `ssi.singularities`，所有结果经结构与数学验证。Haskell 的 `sym`、`intersectSurfaces*` 继续使用类型化 Core 请求。未来 `MathDraw.Symbolic` 按实际需要增加注册操作。
   * 扩展 `MathDraw.Core` 的 `typstLayout`、`typstAsset`、`typstLabel3d`。新 RPC 明确区分后端和源，保留原 TeX 请求。两种后端独立缓存和诊断。

9. **Phase 4：上层生态库与 LaTeX `.pdf_tex` 出版工作流**

   * 完善 `MathDraw.Std.{Color, Surfaces, Plot, Fields, Decorations, Spherical, Hyperbolic, Mol}`。

   * 补齐 `.pdf` + `.pdf_tex` 双文件导出模式与 LaTeX 宏包胶水层（Freeze/外部化缓存模式），完成完整出版级回归测试。

---

## 十二、Phase 3.10 冻结记录（稳定性、容差体系、六子目录重组与性能收敛）

在基线 `7763059` 全量代码审计基础上，Phase 3.10 完成了微核地基的全面加固与规范收口，正式为 Phase 4（`MathDraw.Std.*`）交付可信赖的冻结内核：

1. **已裁决并同步落地的 9 项架构与规范口径**：
   - **`WholeObjectGroup`**：保留显式选项，默认 `PerSheetGroup`；PDF 与 SVG 后端均补齐独立的整物体透明组渲染，同时 SVG 补齐 `mesh_edge` 网格线绘制。
   - **`Newell + Tarjan SCC`**：保留原设计，仅对 Tarjan 检出的循环遮挡簇（`len(scc) > 1`）做局部处理。
   - **`SSI` 求交路线**：确立为「体素变号播种 + 梯度叉积追踪 + Gauss-Newton 投影 + Giac 奇点锚定」；补齐 `ssiBbox` 硬裁剪、用户 `tol`/`max_newton_iters` 透传。
   - **`svgPath`**：保留 `Draw Asset2D` 即时 RPC 签名。
   - **`cylinder`**：`CylinderSpec` 与 RPC 显式透传 `cylCapped :: Bool`（默认 `True` 保持全部 18 个 Demo 兼容）。
   - **`defaultMat`**：保持 `Faceted` 默认着色，文档完全对齐。
   - **`wrapLift`**：Haskell、Rust (`mapping/wrap.rs`) 与文档三处统一为 `0.015`。
   - **严格曲线采样**：`curve3d`/`curve3dNum` 在 Haskell 侧强制严格求值，`evalCurveAtArc`/`evalCurveTangent` 跳过零长段，`evalCurveFrame` 强制正交化 `N`。
   - **微核规模定义**：以「原语正交 + 零 GUI 重依赖 + 单函数 ≤ 100 行 + 最大控制流嵌套 ≤ 3 层」为准绳，由 `scripts/check_hygiene.py` 自动化门禁守卫。
2. **核心结构重构（两项专项）**：
   - **`mathdraw-core` 六子目录重组**：平铺的 22 个模块按职责归位至 `geometry/`、`primitives/`、`operations/`、`visibility/`、`mapping/`、`scene/`，由 `lib.rs` 完整 `pub use` 向下兼容重导出。
   - **统一容差体系 (`geometry/tolerance.rs`)**：按物理空间强类型分层（`WorldTolerance`、`angular`、`parametric`、`ScreenTolerancePt`），清理散落的魔法数字并接入 `hlr.rs`、`camera.rs`、`lightcut.rs`、`clip_contour.rs`。
3. **P0/P1 正确性与性能闭环**：
   - **缓存与变换修复**：派生算子缓存键统一哈希 `(op_name, input_hashes, params_hash)`；`Core.hs` 全部 8 个重算子统一 `bakeTranslate`；`MsgPack.hs` 升级为纯 Haskell2010 1–4 字节 UTF-8 编解码；`Scene3D` `Semigroup` 修复为满足 `Monoid` 律；`runMathDraw` 改用 `bracket` 防止异常泄漏 socket。
   - **几何、相机与 HLR 精度闭环**：`camera.rs` 补齐 `near <= z <= far` 裁剪与 `clip_segment_near_far`；`hlr.rs` 统一正交 `max_toi` 与透视精确 3D 参数逆映射；`lightcut.rs` 正确处理共面网格环与 `vertex_colors` 继承；`build_polyhedron` 改用 Newell 法向 + `earcutr` 支持凹多边形；`sweep_profile` 强制闭合无缝衔接；`inverse_grid_uv` 双向邻域反查与 `unwrap_uv_scene` 裁剪面过滤；贴面多边形支持内部遮挡扣孔；`build_loft` 与 `ParametricHost` 非法输入零 panic。
   - **渲染性能与内存收敛**：引入 `visibility/context.rs`（`VisibilityContext`）在单次 `render_2d` 内共享 BVH 与 `EdgeTileGrid`；`dissolve_tris_to_contours` 与 `clip_contour.rs` 改为连续 `Vec<[[f64; 2]; 3]>` 零拷贝切片；`cache.rs` `remove_handle` 同步清理 `op_index`。
   - **构建与发布规范**：`review/assets/` 迁入根目录 `assets/meshes/`；13 个 Haskell Demo 错误时返回非零退出码；`scripts/build_all_demos.py` 增加目标 PDF/SVG 的 `mtime` 新鲜度与非空校验；全工作区 35/35 Rust 测试、Haskell `DualSpec` 及 18 个官方 Demo 全部通过。
