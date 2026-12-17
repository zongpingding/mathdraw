# MathDraw 架构与开发手册

MathDraw 面向数学与工程出版。Haskell2010 EDSL 负责采样、组合与物理排版，Rust 守护进程负责即时求值、几何缓存和渲染，独立 CAS 进程为数值求解提供符号辅助。当前输出为矢量 PDF、SVG 和二进制 glTF（GLB）。PDF 和 SVG 将已导入的位图按图像保留。

微核原语签名见 [PRIMITIVES.md](PRIMITIVES.md)，通用格式库见 [PLAIN.md](PLAIN.md)。外部 CAS 实现的线协议见 [CAS_ADAPTER.md](CAS_ADAPTER.md)。开发约束与架构改动规则见 [AGENTS.md](../AGENTS.md)。

## 系统边界

```mermaid
flowchart LR
    H["Haskell EDSL · 严格采样与排版"] <-->|"Unix Socket · MessagePack (Protocol v3)"| D["mathdraw-daemon · 会话与缓存"]
    D <-->|"受管子进程"| G["mathdraw-cas-worker · Giac"]
    D <-->|"JSON Lines v1"| C["可选外部 CAS"]
    D --> F["按需调用的 LaTeX 或 Typst"]
    D --> R["mathdraw-core · 几何与可见性"]
    R --> E["mathdraw-export · PDF / SVG / GLB"]
```

| 组件 | 职责 |
| --- | --- |
| [haskell/](../haskell) | 维持纯 Haskell2010（零 `LANGUAGE` 扩展）。使用具体的 `Double` 坐标类型与 `Dual` 一阶前向自动微分严格采样。公开微核门面 `MathDraw.Core`、`MathDraw.Core.Tuning`、`MathDraw.Core.Dual` 以及单文件通用格式库 `MathDraw.Plain`；类型、布局、编码、会话、算子、场景留在内部模块。 |
| [mathdraw-core](../crates/mathdraw-core) | 按 geometry、primitives、operations、visibility、mapping 和 scene 划分。维护几何、映射、容差和画序，网格投影与着色集中在 `scene/mesh.rs`。 |
| [mathdraw-daemon](../crates/mathdraw-daemon) | 管理 Unix Socket、内容缓存、会话与句柄，分派运算、布局与导出。统一 CLI `mathdraw` 也由该 crate 提供。 |
| [mathdraw-export](../crates/mathdraw-export) | PDF 和 SVG 消费相同的有序二维绘制内容，分别写原生路径、裁剪、图像和透明组。GLB 从三维场景导出网格，采用独立路径。 |
| [mathdraw-cas-worker](../crates/mathdraw-cas-worker) | 托管 Giac，处理受限的符号请求。进程隔离规避把 Giac 或其他 C/C++ 求解器及其 GMP 全局状态引入 GHCi 或 Rust 渲染进程。 |

核心维持少量正交原语（47 个 `Draw` 原语 + 4 个纯二维盒排版原语，零默认预设与语法糖），上层领域组合与语法糖留给纯 Haskell 扩展库。成熟库承担通用工作，包括 Parry 空间查询、Manifold 实体布尔、`i_overlay` 二维裁剪、`earcutr` 三角化、`usvg` 和 `hayro-svg` 导入、`ttf-parser` 字形轮廓与 `pdf-writer` 编码。微核规模以职责边界和源码规范约束。

### 即时 RPC 与会话

数值闭包在 Haskell 中严格采样，所有重算子在 `Draw` 中立即发送请求并返回不可变句柄（`Mesh3D`、`Asset2D`、`Wrapped3D`、`Box2D`）、数值或结构化错误。派生缓存键由操作类型、输入内容哈希和参数哈希组成。

`runMathDraw` 管理套接字的异常释放，连接开始时以 `RequireProtocol` 校验 Core RPC v3。会话引用的几何会被钉住，支持 `withScope`（`BeginScope`/`EndScope`）词法作用域即时回收局部句柄，同时将作用域内产出的面板提升至根作用域以便外层排版引用。守护进程默认以 512 MB 字节预算管理 LRU，未改动的绘图可在热重载后命中原有缓存。协议和数据结构以 [Rust 请求定义](../crates/mathdraw-daemon/src/protocol.rs) 与 [Haskell 编解码](../haskell/src/MathDraw/Core/Encode.hs) 为准。发布时 Haskell 库、daemon 和 Worker 使用配套版本，内部 Rust API 可随重构调整。

每个 Core RPC 请求帧最多 256 MiB，读取端先检查长度再分配。协议、发行清单、CLI 和 Haskell 库配套更新。外部 CAS 独立使用 JSON Lines v1。

### CAS 和公式

所有模式都要求 Giac 通过实际求解。指定适配器时也要独立验证该适配器，必需后端未就绪时拒绝监听。运行中按选定适配器、Giac、数值 SSI 顺序处理故障，只有首选后端的有效结果可写成功缓存。默认后端时限为 1500 ms，可全局或逐次覆盖。协议失步或超时回收进程组，再次使用时重新握手。Giac 子进程在无显示环境运行，stderr 由托管方排空并保留有限诊断。协议、错误码和合法表达式只在 [CAS_ADAPTER.md](CAS_ADAPTER.md) 定义。

`FormulaProvider` 在收到公式时生成布局和矢量资产。LaTeX 调用 `latex` 与 `dvisvgm --no-fonts`，Typst 编译单页透明 SVG。两套工具独立可选，解析错误报告所选后端的诊断。缓存区分后端、模板、工具和字体环境、源文本等输入。同一编译结果供布局和资产复用。普通文本走字体轮廓。公式输入按受信任本地内容处理，选装工具及其字体、包和环境仍会影响结果。

## 几何、可见性与渲染

### 构造、求交与容差

- `LightCut` 处理平面切分和开放网格，封盖使用耳切。Manifold 处理可用的封闭实体布尔与非平面切分（`SplitByMesh` 走 `Manifold::split`，`SplitByImplicit` 走 `Manifold::level_set_with_tolerance` + `Manifold::split`）。按操作和拓扑自动路由，并支持显式求解器选择。公开求解器为 Auto、LightCut、Manifold。Auto 在平面切分时使用 LightCut，在二元布尔时使用 Manifold。协议层显式拒绝不可用的 CGAL 请求。
- 旋转曲面共用环带三角化、绕序、极点扇和端盖策略。默认锥尖汇聚为一个拓扑极点，法向和 UV 仍可按扇区保留属性。Rust 用 `build_cone(ConeSpec)`，微截顶通过显式比例配置。光滑环带和周期缝不应产生自动折痕。保留真实开边、折角、端盖边和显式网格线。
- 闭合扫掠通过 RMF 的扭转回摊让首尾相接，闭合脊线忽略端盖。开放截面可生成带参数域的薄片。SSI 用体素变号播种、梯度叉积追踪与 Gauss-Newton 校正，由 CAS 提供孤立奇点候选。候选需要通过方程残差和梯度关系检查，结果遵循求解包围盒。
- [容差定义](../crates/mathdraw-core/src/geometry/tolerance.rs) 区分尺度相关的世界空间、方向与角度、参数和 UV、素材坐标、标量残差、屏幕物理 pt。几何距离、平方距离和深度比各自命名。位置量化先取局部原点，避免大平移压缩有效精度。

`Region2`（不透明正则化二维点集句柄，内部规范化存储数学 Y-up 的 `Vec<ProfileRegion>`，支持空集、多孤岛与孔中岛）统一平面、带孔封盖、三维拉伸、标量场子水平集、光栅遮罩与矢量字形。每个轮廓先检查有限坐标、自交和包含关系，再规范化绕序并三角化。参数网格的每个源三角形使用一个字节记录三个原边标志。镜像和实例化重排位，视锥裁剪通过重心坐标继承原边，临时对角线和封盖辐条不画。布尔或切面重建不推测新参数网格。

### 曲线可见性与局部画序

1. 相机先统一近平面和远平面裁剪。曲线、折痕、开边及光滑轮廓共享屏幕投影边与三维穿透事件。有限线段只遍历一次候选 BVH，过滤共面与相切命中，再按参数排序去重。轮廓只对自身使用支撑面偏置。段中点向相机微移后用 BVH 判定遮挡，可避免误裁前景线与贴面抖动。透视投影需将屏幕参数换回三维参数。曲线和屏幕标记可共用 `VisibilityContext` 的相机、视口与遮挡数据。
2. 面片按局部深度和空间平面比较构建 Newell 依赖关系，用 Tarjan 找出循环遮挡簇并局部切分。全局质心排序无法解决空间不接触却投影交错的面。正交比较线性视深，透视比较倒深度。切分产生的临时边与原有几何边分别处理。
3. 在空间关系上判断填充 alpha。零 alpha 的填充不遮挡，半透明透射，不透明完全遮挡。曲线默认 `HiddenLine`，外部轮廓默认 `OpaqueOnly`，同宿主仍做自身遮挡。默认虚线样式只控制隐藏段画法。曲线显式启用 `engineeringLines` 后，另将不透明遮挡区间用隐藏样式叠绘。屏幕标记可按锚点测深，悬浮标签置顶。曲线笔画评估其宽度、端帽及前景轮廓。实体锥形标记单独比较遮挡深度，避免消隐偏置使线段穿过小锥体。屏幕箭头按矢量轮廓计算端点退让距离，沿投影弧长定位后换回原曲线参数，保留深度和顶点色插值。
4. 渲染层输出有序局部内容、裁剪域和分组。一个大图元可以在不同局部分别位于前景和背景。半透明前景后的内容按实际深度合成。PDF、SVG 和遮挡计算共用局部顺序，每个已排序网格或切分片的背面和正面相邻，先背后正。若把所有背面集中在全场景的底层，前景墙的背面会被远处正面盖住。

### 贴面与 UV 展开

`wrapOnto` 统一单环、公式、多色矢量与位图，分开控制宿主几何和样式。宿主以未抬升位置裁剪，再逐局部面选择正反侧并沿该侧法向抬升。只有相符的局部支撑面可豁免自遮挡。宿主其他部分、切分后产生的相邻实体和移位副本仍能参与比较。背面选样式之后仍遵守正常画序。

构建遮挡掩模时，按 `ScreenTolerancePt::CONTOUR_SNAP_PT` 对齐相邻交点，再一次合并覆盖区，避免对零抬升贴带的每个碎片重复求并。

同一贴花先保留源内容顺序，再施加整组不透明度。两个不透明色块重叠且设置整组 alpha 0.4 时，重叠处仍为 0.4。前景透射由合成步骤负责，每个实际分组合成一次。位图保留像素 alpha，矢量保留外环、孔洞与裁剪路径。

`unwrapUV` 按宿主的有效域展开完整内容，周期 U/V 的跨缝线段断开并插值；切分或布尔只在能追溯到一致宿主时保留对应参数域。传入 `Just UVVisibilitySpec` 时，额外按观察场景与视口回映正面局部并对目标图案乘前景透射率。前景颜色只参与三维成图。缺少法向或逆映射存在多解时，按原语手册处理。导入网格无自动低畸变 UV 图集。

### PDF 和 SVG 合成

面片着色和材质独立于几何关系。光滑轮廓可提取视向与法向点积的零等值线，拟合时在尖角断开。PDF Gouraud 共享 Type 4 着色流，对精确多边形外环和孔洞做偶奇裁剪，流底部微裙边填补抗锯齿边界。SVG 消费相同的有序内容，使用自己的裁剪和分组。GLB 导出三维网格，出版用的透明分层和物理 pt 样式属于二维输出。

`Faceted` 下显式网格线去重。无网格线时，防白缝补边只用于不透明内容或透明组内部。`PerFacet` 逐片混合，`PerSheetGroup` 默认按片集隔离再施加透明度，`WholeObjectGroup` 将同一物体整组合成后再施加透明度。贴花透明组独立于材质分组。可见性计算排除抗锯齿补边与裙边。

### 自动取景分层决策（`measureScene` 与 `Plain.fitView`）

自动取景容易让人纠结是否应直接放进微核，因为 `Mesh3D` 是守护进程侧的不透明句柄，Haskell 侧无法直接遍历其内部顶点。按 TeX 的分层原则，取景可以拆成**零策略的几何测量**（类比 TeX 的 `\wd`/`\ht`/`\dp`）与**可定制的排版取景策略**两部分。我们在立项前对两种实现路线做了同场景实测对照（目标四边留白 `12.0 pt`，视口 `90 × 65 mm`，200 DPI PNG 像素扫描）：

- **方案 A（纯 Haskell + `meshBounds` AABB）**：不新增任何 Core 原语，仅用 `meshBounds` 取世界空间轴对齐包围盒，在 Haskell 侧将 8 个角点乘以 `nodeTransform` 投影并迭代求取相机参数。
- **方案 B（Core `+1` 测量原语 `measureScene` + `Plain` 层 `fitView` / `fitViewFrames`）**：Core 仅新增无策略的 `MeasureScene` 查询（单次零克隆遍历网格投影顶点、曲线与 `Label3D` 固定 `pt` 盒，返回未裁剪屏幕墨迹包围盒 `ink_min`/`ink_max`、相机空间深度范围 `z_min`/`z_max` 与 `behind_camera` 标志）；所有留白、居中、相机退避、焦距/正交半高缩放与近远平面计算全部留在 `MathDraw.Plain`。

| 测试场景 | 方案 A（`meshBounds` AABB） | 方案 B（Core `measureScene` + `Plain`） | 关键差异 |
| --- | --- | --- | --- |
| **Case 1**：经 `meshTransform` 烘焙的斜向细长柱（正交） | `0.12 ms` / 2 次迭代 / 1 RPC；实测留白 `L=46.8 R=46.8 T=42.5 B=42.5 pt`（最小 `42.5 pt`，多浪费 `+30.5 pt`），墨迹 `161.3 × 99.0 pt` | `0.35 ms` / 2 次迭代 / 2 RPC；实测留白 `L=11.9 R=12.3 T=21.3 B=21.3 pt`（误差 `0.1 pt`），墨迹 `230.8 × 141.5 pt` | 方案 B 画面线性放大 **+43%**，彻底消除斜向 AABB 虚胖留白 |
| **Case 2**：透视相机初始位于几何体后方 + 球 + 斜杆 + LaTeX `Label3D` | `0.32 ms` / 7 次迭代 / 2 RPC；实测留白 `L=51.2 R=32.4 T=12.3 B=35.7 pt`（水平偏心 `18.8 pt`、垂直偏心 `23.4 pt`），墨迹 `171.4 × 136.1 pt` | `1.23 ms` / 8 次迭代 / 8 RPC；实测留白 `L=25.2 R=25.2 T=12.6 B=11.9 pt`（水平完全居中，垂直误差 `0.1–0.6 pt`），墨迹 `204.5 × 159.5 pt` | 方案 B 消除透视偏心，有效面积提升 **+19.3% 宽 × +17.2% 高** |
| **Case 3**：`80×80`（6,561 顶点）密集参数曲面 + `\rotatebox{35}` 旋转 LaTeX 标注（正交） | `0.22 ms` / 3 次迭代 / 1 RPC；实测留白 `L=11.9 R=11.9 T=22.4 B=19.5 pt`（垂直偏心 `2.9 pt`） | `0.84 ms` / 3 次迭代 / 3 RPC；实测留白 `L=11.9 R=11.9 T=20.9 B=20.9 pt`（`0.0 pt` 绝对对称） | 密集网格仅增加 `0.62 ms`，消除曲面外接盒非对称偏移 |
| **Case 4**：70 帧旋转细长实体统一取景（`fitViewFrames`） | `2.23 ms` / 2 次迭代 / 1 RPC（`hh = 2.1330`） | `7.40 ms` / 2 次迭代 / 140 RPC（`hh = 2.1330`） | 70 帧总耗时仅 `7.40 ms`，单帧摊销 `0.11 ms` |

### 二维区域与标量场等值区决策（`Region2` 与 `regionFromField`）

为解决旧 `ProfileRegion { outer, holes }` 仅能表达单个非空连通外环 + 若干严格内含孔、无法表达空集/多孤岛/孔中岛且不支持集合布尔的限制，同时避免在核心中引入采样策略或外部 Haskell 依赖，二维区域能力按以下边界分层：

- **不透明正则化句柄 `Region2`（纳入 `DaemonCache` 与 `withScope`）**：Core 新增 6 个正交原语（`regionFromPath`、`regionFromAsset`、`regionFromField`、`regionBool`、`regionComponents`、`regionClassify`），并统一 `meshRegion :: Maybe ExtrudeSpec -> Region2 -> Draw Mesh3D`、移除特化原语 `meshExtrudeAsset`（由 `regionFromAsset` + `meshRegion` 正交组合替代，使公式/文字/SVG 在拉伸前也可先参与二维布尔或热图遮罩）。
- **路径单一入口与局部原点去中心化**：Core 仅保留 `regionFromPath`（支持 `MoveTo`/`LineTo`/`CubicTo`/`QuadTo`/`ArcTo`/`ClosePath`，未闭合子路径按 PDF/SVG 规则隐式闭合，曲线按自适应弦高展平为折线）；`regionFromRings` 退为 `MathDraw.Plain` 的纯函数包装。`region_bool` 与 `region_from_path` 在调用 `i_overlay` 前先平移到包围盒中心、输出后再加回，消除大坐标平移（如 `(1e6, -1e6)`）造成的定点量化精度损失。
- **标量场等值区方案 B 实测对比（纯 Haskell Marching Squares vs. Haskell `doubleLE` 打包 + Rust Core Marching Squares）**：针对测试场 `f(x, y) = (x^2 + y^2 - 1.1)^2 + 0.18 cos(5x) sin(5y) - 0.55 <= 0`（窗口 `[-2, 2]^2`，GHC `-O1 -XHaskell2010` 仅依赖 `base` + `bytestring` 对比 Rust `--release`），在四档分辨率下的真实端到端对比如下：

| 网格分辨率（总点数） | 方案 A：纯 Haskell Marching Squares | 方案 B：Haskell `doubleLE` 打包 + Rust MS | 对比结论 |
| --- | --- | --- | --- |
| **100×100**（10,201） | 求值 `0.93 ms` + MS `2.69 ms` = **`3.62 ms`**；IPC `7.2 KB`；RSS `4.7 MB` | 求值打包 `1.04 ms` + Rust `0.12 ms` = **`1.16 ms`**；IPC `81.6 KB`；RSS `4.9 / 4.9 MB` | 方案 B 快 **3.1×** |
| **300×300**（90,601） | 求值 `9.73 ms` + MS `18.04 ms` = **`27.77 ms`**；IPC `21.5 KB`；RSS `9.3 MB` | 求值打包 `5.06 ms` + Rust `0.64 ms` = **`5.70 ms`**；IPC `724.8 KB`；RSS `4.9 / 4.9 MB` | 方案 B 快 **4.9×**，HS 内存省 **47%** |
| **600×600**（361,201） | 求值 `38.48 ms` + MS `83.12 ms` = **`121.60 ms`**；IPC `42.9 KB`；RSS `31.8 MB` | 求值打包 `18.61 ms` + Rust `3.66 ms` = **`22.27 ms`**；IPC `2.89 MB`；RSS `8.0 / 6.3 MB` | 方案 B 快 **5.5×**，HS 内存省 **75%** |
| **1000×1000**（1,002,001） | 求值 `129.98 ms` + MS `222.06 ms` = **`352.04 ms`**；IPC `71.6 KB`；RSS `70.7 MB` | 求值打包 `51.10 ms` + Rust `11.37 ms` = **`62.47 ms`**；IPC `8.02 MB`；RSS `18.3 / 16.5 MB` | 方案 B 快 **5.6×**，HS 内存省 **74%** |

因此标量场子水平集最终定案为 **方案 B（`regionFromField` 二进制小端 `f64` 协议 + Rust Core Marching Squares，含双线性中心值鞍点消歧、窗口边界封口与 `NaN` 节点跳过）**，`MathDraw.Plain.regionFromScalarFn` 仅用流式 `Data.ByteString.Builder.doubleLE` 打包即可获得 5× 速度优势与 74% Haskell 内存节省，且保持零新增外部依赖。


![方案 A（AABB）与方案 B（measureScene）自动取景效果对比](assets/fitview_A_vs_B_comparison.png)

实测表明，AABB 的 8 角点近似在经过 `meshTransform` 烘焙的斜向实体与透视组合场景中会造成 18–30 pt 的构图偏心与留白浪费；而方案 B 以 1 个零策略测量原语和亚毫秒级开销（单帧 `< 1.3 ms`，70 帧动画 `7.4 ms`）即可得到像素级贴边与严格居中的成图，同时保持 `MathDraw.Core` 零策略、零默认预设的边界不变。因此最终采用**方案 B**。

### 已知边界

- 密集循环和自交透明壳仍可能增加切分片段。不同透明模式会改变闭合体前后壁的合成效果。检查分层行为时应保留半透明和全不透明两类场景。
- 每条无向边恰与两面关联只是局部条件。水密性仍需关注朝向、顶点邻域和自交。布尔后的多来源网格没有统一参数域，焊接可能合并不连续的角点属性。
- 参数面折叠、重叠或极点会造成 UV 反查多解。贴面导入受 `Asset2D` 的表达范围约束，复杂滤镜、蒙版、嵌套透明组可能简化。屏幕标记的锚点测深不覆盖整个标记面积。
- PDF/SVG 以出版用矢量着色为目标。物理 PBR 和光追由使用 GLB 的下游处理。不同阅读器及缩放设置会影响边缘抗锯齿。SVG 发丝线以 `non-scaling-stroke` 处理视口变换，并按屏幕分辨率分档补偿 CSS 像素与设备像素之间的比例。打印和不支持媒体查询的查看器使用原始 SVG 笔宽。

## 回归与性能记录

| 现象与原因 | 修复和复现入口 |
| --- | --- |
| 光滑锥面出现黑顶或假折痕。零半径环退化或常规共享法向导致尖点法向失真。 | 使用单点三角扇和单侧极限法向，边分类区分周期缝与真实折边。锥尖、倒锥、微截顶、方锥及点接触见 [boundaries.rs](../crates/mathdraw-core/tests/boundaries.rs) 和 `revolution-edges-demo`。 |
| 开边或圆柱底缘产生自遮挡虚线。单一偏置可能将硬折边推入物体。 | 光滑边、折边和开边分开偏置。见 `cylinder_bottom_rim_closes_with_smooth_silhouette`。 |
| 箱壁撕裂或内部曲线画序翻转。单一深度值无法表达局部覆盖。 | 平面对比和循环局部切分，回归含透明平板和不透明立方体。运行 `boundary_demo` 和 `luadraw-sugar-box-demo`。 |
| PDF 局部切分后出现异色细线。近共线三角形面积极小，防缝描边仍有固定宽度。 | 以屏幕空间的最长边对应高度滤除退化片段。裁剪补边方案用精确环和孔洞，保留立方体硬棱。运行 `boundary_demo` 和 `type4-clip-stress-demo`。 |
| 隐藏虚线跨透明层反复重置，逐顶点颜色的短划互相叠黑。 | 深度查询与 HLR 共用射线起点，虚线沿整条投影弧长保留相位。同曲线同绘制层先合成逐段 RGB，再施加一次透明度。回归见 [export_regression.rs](../crates/mathdraw-export/tests/export_regression.rs)。 |
| 贴花跨玻璃深度边界穿帮、色彩过暗或孔洞丢失；不透明墙面裁剪地板文字时在重合边残留零宽度尖刺或细线空洞。 | 使用局部覆盖分割、矢量偶奇裁剪、共享位图资源及整组透明度；不透明遮挡改为逐面精确三角形差集，并在 `decal::contours` 以 `SPIKE_PRUNE_PT` 滤除退化尖刺与细条。运行 `decal-visibility-demo` 与压测 `05` / `05-reverse`。 |
| 环面经线抬升后误报多解，跨缝出现长线。场景只有展开曲线时还曾漏掉遮挡边切分。 | 反查在局部候选经插值法向回投收敛时消除伪歧义，周期域显式断链。仅有 UV 曲线也构建必要的可见性索引。见 [visibility.rs](../crates/mathdraw-core/tests/visibility.rs) 和 `unwrap-visibility-demo`。 |
| 锥体箭头的轴线穿入锥身，或弯曲末端的底面和线段错位。 | 消隐前按弧长让出箭头长度，按场景需要选择弦对齐或底面切向对齐。运行 `phase39-path-arrow-demo` 和 `luadraw-villarceau-demo`。 |
| 平面切分时共面环或相切点导致错误封盖，布尔后折边变软。 | 切分统一归一平面与分类，封盖由开边环生成。按来源传递颜色及宿主，按边分类恢复折角。见 [audit_regression.rs](../crates/mathdraw-core/tests/audit_regression.rs) 与 `phase3-csg-demo`。 |
| GHC 直编报找不到 `Network.Socket`，已安装依赖实际位于 Cabal store。 | 示例默认使用 Cabal。直编模式需让 GHC 看到兼容的包数据库。两种构建从仓库根运行，以统一素材与产物路径。 |

### 性能调研入口

- [四球壳超时与画序](../perf/shell_study/REPORT.md)记录 d993898 后端运行四块未按赤道切分的球壳时的超时、阶段计时和面级排序原型。报告附有固定输入、补丁和复现命令。
- [开源 CAD/CAE 内核调研](../perf/cad_cae/REPORT.md)对照 Blender、Open CASCADE、CGAL 和 Manifold 的截口与布尔处理，附有 [MathDraw 复现实验](../perf/cad_cae/REPRODUCE.md)，覆盖直边拟合、切刀划分、操作数复用和并行求交。
- [perf/ 总索引](../perf/README.md)汇总两份调研的源码、日志和渲染对照。

## 开发与发布

以下命令从仓库根目录运行。源码开发需要 Rust/Cargo、GHC/Cabal、Python 3 和 Giac。全量示例与严格发布验收另需 `latex`、amsmath、amssymb、`dvisvgm`、Typst 和 `pdfinfo`。离线运行前准备好 Cargo 和 Cabal 所需依赖。

### 日常开发

```sh
cargo build --release --workspace --locked
target/release/mathdraw daemon
```

在另一终端运行示例。Rust 边界示例直接使用内核，Haskell 示例连接守护进程。若使用自定义套接字，两端设置同一个路径。

```sh
cabal run exe:viviani-m0b
cargo run --release -p mathdraw-examples --bin boundary_demo
```

热重载也从仓库根启动。守护进程保持运行，PDF 阅读器打开对应的 `review/` 文件。这里通过 `cabal exec` 从仓库根启动 GHCi，使示例继续以根目录解析素材和产物路径。修改库代码时，`ghcid` 会重启命令并重新构建库。

```sh
ghcid --command='cabal build lib:mathdraw && cabal exec -- ghci -package mathdraw examples/plain/haskell/LuadrawVillarceauDemo.hs' \
  --restart=haskell/src --test=renderPreview
```

### 全量示例与测试

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cabal test mathdraw-test
python3 scripts/check_hygiene.py
python3 scripts/build_all_demos.py --test
```

末条命令还会运行 Rust 测试与 Haskell `DualSpec`（含实时 daemon 集成测试），由脚本启动临时 daemon。通过独立套接字避免干扰正在运行的服务，必要时用 `--socket` 指定空闲路径。默认使用 Cabal 构建全部匹配的 Haskell 目标，也支持 `--use-ghc`。后者要求 `ghc-pkg` 或 `GHC_PACKAGE_PATH` 能找到 `network` 等依赖。

Rust 示例目标为 `mathdraw-export`、`phase1_demo`、`boundary_demo`。Haskell 目标由脚本从 [mathdraw-examples.cabal](../examples/plain/haskell/mathdraw-examples.cabal)（20 个 Plain 示例）与 [mathdraw-core-examples.cabal](../examples/core/haskell/mathdraw-core-examples.cabal)（自动并入纯 Core 示例，如 `SurfaceSplitDemo.hs`）动态发现。脚本支持 `--filter`、`--skip-rust-build`、`--skip-rust-demos` 和 `--skip-haskell`。例如只重跑贴花示例：

```sh
python3 scripts/build_all_demos.py --skip-rust-build --filter decal-visibility
```

完整运行生成 23 个 PDF、18 个 SVG 和 2 个 GLB。脚本检查是否刷新且非空，并在测试模式下解析 PDF、SVG 根节点和 GLB 头及数据块。缺少 `pdfinfo` 会提示跳过 PDF 解析。维护者在 [review/](../review) 做视觉复核。

### 原语压测与合册审阅

独立 Cabal 目标 `mathdraw-stress` 使用公开 API。压测样例位于 `examples/plain/stress`（纯微核对照版位于 `examples/core/stress`）。以下命令分别跑轻量集、全尺寸 PDF 和单图重复测量。

```sh
python3 -B scripts/run_stress.py
python3 -B scripts/run_stress.py --full
python3 -B scripts/run_stress.py --figure 3 --format svg --cold 5 --warm 2
python3 -B scripts/merge_review_pdfs.py --run
```

每个冷态样本使用独立 daemon，热态重新连接同一服务。输出路径在启动时打印。环境、日志和 JSONL 记录位于 `target/stress/`，首次成功输出复制到 `review/stress/`。客户端采样与编码合并计时，往返包含服务端工作，禁止与内层计时相加。RSS 为 Linux 进程高水位，热态服务端沿用该进程累计高水位。图 4 同时输出默认与工程图模式。图 5 的 `05-relief` 从法语墙取一段文字做平面浮雕特写，PDF 组同时导出实体 GLB。图 7 使用 PSTricks 源文件的几何和配色。

同一页中重复引用同一份不可变的已渲染面板时，PDF 以 Form XObject、SVG 以 `<use>` 复用绘制内容。每个位置仍独立平移，保留视口裁剪与边框。导出器只比较面板引用，不能由三维模板相同推断投影、光照和遮挡相同。

像素场使用 MessagePack bin，单图原始载荷最多 128 MiB。显示尺寸、像素排列、插值和内容共同决定面板缓存键。PDF 与 SVG 分别写图像及 PNG。双文件出版由同一布局结果生成页面和文字坐标，`TexLabel` 在所属面板内裁剪。图 4 的出版校样依赖 `pdflatex`、`graphicx` 和 `trimclip`。

独立实验按输入隔离。运行 `cargo run --release --locked --example data_cost -- instances 1000` 测实例展开。把末两个参数改为 `obj 1000000`、`uv 1000000`、`ascii 1000000` 或 `stl 1000000` 测导入。运行 `cargo test --release --locked -p mathdraw-examples --tests -- --nocapture` 检查折线与隐式网格实验。`python3 scripts/probe_pdf_shader.py` 仅生成离线兼容性样本到 `target/stress/pdf-shader/`，阅读器返回成功也需检查诊断与数值。大网格测试与计时测试分开运行。

### 发布与安装验收

```sh
python3 scripts/package_release.py
python3 scripts/test_release.py
```

首发打包目标为 Linux x86-64。输出位于 `target/dist/`，包含运行时归档、Haskell 库源码归档和 SHA-256 清单。运行时包只分发生产程序、文档、最小 Cabal 模板、CAS 适配器示范及许可和清单。Giac、GHC、Cabal 和所选排版工具由目标环境提供。

安装器校验清单并写入版本化目录。`<prefix>/libexec/mathdraw/<version>/` 存放配套程序，`<prefix>/share/mathdraw/<version>/` 存放模板、库、文档和适配器。通过离线自检后切换 `bin/mathdraw`。升级用同一前缀，`python3 install.py --activate <version>` 可重新校验并切换版本，`--uninstall <version>` 校验后删除所属文件，改动过的文件会阻止卸载。切换后重启服务。

`mathdraw --check` 用私有套接字验证真实 Giac、两次绘图会话、几何与消隐、公式和离线模板输出。指定 `--cas-adapter` 时会额外验证适配器。`--strict` 将缺失可选排版工具等警告提升为失败，完整发布要求两套公式都能出图。退出码 0 表示必需项通过，1 表示检查失败，2 表示参数错误。发布测试还验证安装、版本切换、拒绝破损或被篡改的文件和卸载流程。

后续规划（CMYK、弹性胶水、四阅读器验证矩阵、SSI 降级可见性与 `MathDraw.Std` 路线）见 [ROADMAP.md](ROADMAP.md)。
