# MathDraw 后续规划（Roadmap）

本文档记录 `MathDraw` 在 Core v3、`Region2`、自动取景（`fitView`）、`MathDraw.Plain`、Kernel 审计收尾（K01–K05/K11）与 CAS Protocol v2 稳定之后、留待后续阶段实现的能力与工程项。

## 1. 出版色彩与跨阅读器验证

- **CMYK 与专色支持**：在现有 sRGB（`Color`）之外扩展印刷级 `DeviceCMYK` / ICC 色彩空间导出，满足传统纸媒与学术专著的印刷分色需求。
- **四阅读器兼容性矩阵（`docs/READER_COMPAT.md`）**：建立面向 Adobe Acrobat、Chrome（PDFium）、Apple Preview 与 MuPDF 的专项验证矩阵，记录验证日期、样本路径与已知渲染差异，重点覆盖：
  - Type 4 高密度三角网格（百万级三角）的打开与缩放帧率；
  - `0 w` 发丝线在各阅读器与不同 DPI 下的最小线宽表现；
  - `W* n` 奇偶裁剪路径在半透明透明度组（`/Group`）中的一致性。
- **分形与隐式场的缩放边界**：主流静态 PDF 阅读器不会在缩放时对 `/ShadingType 1` + `/FunctionType 4` 实时重算（例如 MuPDF 复用固定 `256 × 256` 细分，Poppler 在深迭代下报 PostScript 递归过深）。静态出版与缩放动画统一通过显式重指定数学计算域（`heatmap2d` / 像素层替换）实现，不依赖 PDF 内嵌脚本重求值。

## 2. 二维盒排版弹性胶水（TeX-style Glue）

- 当前 `Box2D` 已提供定长刚性间距（`strutX` / `strutY`）与基础拼盒（`hcat` / `vcat`）。
- 后续计划引入类 TeX 的弹性胶水原语（`glueX` / `glueY`、`hfil` / `hfill` / `vfil` / `vfill`），支持自然宽度、伸长量（stretch）与收缩量（shrink）按盒模型自动分配，并补齐多面板基线对齐与页眉/图注自动居中。

## 3. Core v3.x / Protocol v3.x 演进与核心原语 TODO

### 3.1 通用动画与多帧导出接口（复用已构建场景）

- **目标**：避免动画/参数步进时每帧重新编译或重复序列化整棵 `Scene3D`，同时解决长序列下 `DaemonCache` 会话期固定对象导致的内存膨胀问题。
- **推荐分层**：
  - **Core 负责场景复用与两层生命周期**：提供 `prepareScene`（固定持久节点 ID、拓扑与局部空间索引）与逐帧增量更新（相机、刚体姿态、材质、可见性、动态曲线/受控几何替换）；帧级临时面板与派生网格在多后端写出后自动释放，支持可恢复写出清单（按内容摘要校验已有帧）。
  - **上层（`Std` / 用户代码）管理时间轴**：帧率、缓动、相机轨迹与路径命名留在客户端，内核只接收确定性帧增量。
- **PDF / SVG 动画是否需要另造 `animate` 库**：**无需在 Core 内自建独立 `animate` 库**。
  - **PDF**：编号矢量帧 PDF 为母版，可合并为多页静态 PDF 页册，或由极薄 LaTeX 包装模板调用现成 CTAN `animate` 宏包（`\animategraphics`）生成可播放 PDF；视频发布则按清单固定 DPI 栅格化后交由外部编码器。
  - **SVG**：由导出层输出单文件动态 SVG（同 `viewBox` 帧分组 + 原生离散 `<animate>` 切换可见性，重写每帧 ID/clipPath/渐变作用域并保证首帧静态回退）。

### 3.2 任意曲面与多面体的展开（评估现有 `unwrap` 接口）

- **现状评估**：当前 `unwrapUVItems` / `unwrapVisibleUV` 仅覆盖自带 `ChartDomain` 的 `SurfaceInstance`（回映其已有 UV 曲线与贴花），**不足以**表达多面体铰链展开或一般非参数曲面的展平：
  - `meshPolyhedron` 在三角化后会丢失原始多边形面环与共享铰链拓扑，直接沿渲染三角折叠会把内部剖分线当折痕；
  - 球面等非零高斯曲率曲面无法做全局等距展开，需要显式接缝与低畸变参数化。
- **规划方向**：
  - 在三角化前保留面环、半边/铰链拓扑，新增面向刚性多面体展开的原语族（如 `planNet` / `poseNet` / `net2d`），支持生成树搜索、任意展开角 `t ∈ [0, 1]` 的三维姿态、二维平面网图、切边配对与重叠检测；
  - 区分三类展开语义并独立验收：**解析可展面**（圆柱/圆锥精确保长展开）、**刚性多面体网图**（有界无重叠搜索与失败诊断）、**一般曲面参数化**（切缝图集 + 角度/面积畸变度量）。

### 3.3 二维绘图原语完备性审查（已完成）

- **已完成（零新增 Core 原语收尾）**：
  - **区域求解与布尔**：`Region2` 已在 Core 层统一多孤岛、孔中岛、空集、标量场子水平集（`regionFromField`，支持与 `regionBool` 组合求解多不等式区域 `f(x, y) <= 0 ∧ g(x, y) >= 0`）、矢量字形（`regionFromAsset`）、路径正则化（`regionFromPath`）、分量提取（`regionComponents`）与点分类（`regionClassify`）。面积、质心、包围盒与周长等区域度量可直接基于 `regionComponents` 在 Haskell 侧计算，无需下沉至 Core。
  - **2D / 1D / 3D `colorFunction` 标准组合模式**（完整对照表见 `docs/PRIMITIVES.md` / `docs/PRIMITIVES.zh-CN.md`）：
    - **2D 区域热力图**：走 `Region2` 矢量裁切（`Overlay2DLayer.overlayClip`）+ `assetPixels`（平滑插值 `pixelInterpolate = True`，PDF `/Subtype /Image` + `/Interpolate true`，SVG `<image>` + `<clipPath>`），见 `examples/core/stress/Region2Demo.hs` Panel 2；规则参数域亦可走 $z=0$ `meshParamSurface` + `meshSetVertexColors` + `Gouraud`（见 `09-gouraud-300-512`）。
    - **1D 曲线**：2D 走分段 `Path2DItem` 描边（`MathDraw.Plain` 提供 `curveColorFn`），3D 走 `CurveNode.curveColors`，均为 100% 纯矢量。
    - **3D 曲面**：走 `meshSetVertexColors` + `MaterialSpec.matShading = Gouraud`（PDF `/ShadingType 4` + `clip_contour` 矢量边界裁切），或 `assetPixels` + `wrapWith` 曲面贴图。
- **已知边界（明确记录，暂不扩充 Core）**：
  - **任意带孔 `Region2` 内部强要求 PDF 100% 零光栅（必须使用 Type 4 Gouraud）**：当前 `meshRegion` 仅对边界环做耳切（`earcutr`，无内部加密顶点），因此任意带孔 `Region2` 的内部连续 `colorFunction` 着色统一走 `assetPixels`（`/Interpolate true`）+ 精确矢量裁切。在 MuPDF 等阅读器放大至 1600% 下，该方案视觉上与 Type 4 几乎无差异，且轮廓与镂空保持 100% 矢量锐度；仅当未来存在严格“PDF 内禁止任何 `/Subtype /Image` 对象”的出版硬约束时，再考虑补充内部三角剖分与 2D Type 4 原语。

### 3.4 维度提升算子泛化（`sweep` / `extrude` / `loft` / `revolve`）与 `Solid` 实体概念

- **现状评估**：
  - 当前 `MathDraw.Core` 仅用单一 `Mesh3D` 同时表示开放曲面与封闭壳，缺乏一等的、经拓扑验证的“实体（`Solid`）”契约（`meshBool` 已升级为严格有向孪生半边与顶点单连通检查，但仍未覆盖非相邻面自交与嵌套空腔包含层次的完整实体认证）。
  - 现有四类构造算子各自绑定了受限输入：`meshRegion` 仅支持 XY 平面 `Region2` 沿 `+Z` 拉伸；`meshSweep` 仅支持单环/开折线 `Profile2D`；`meshLoft` 缺少通用端盖、孔对应与缝点控制；`meshRevolve` 仅支持 `(r, z)` 轮廓绕 Z 轴旋转且部分旋转缺切口端面。
- **规划方向**：
  - **显式 `Solid3` 实体契约**：保留网格边界表示，引入不透明 `Solid3` 类型与验证入口（如 `inspectSurface` / `asSolid` / `boundary`），校验流形性、定向、非相邻面自交、壳包含层次与有向体积；布尔、体积、体包含与实体剖切统一面向 `Solid3`，允许合法空体与多连通体；
  - **统一维度提升模型（`1D -> 2D -> 3D`）**：按输入拓扑维度（点 / 1D 曲线 / 2D 平面区域或带边界空间曲面 / 3D 实体）与运动模型（平移 `extrude`、定轴旋转 `revolve`、路径扫掠 `sweep`、截面族放样 `loft`）正交分派，支持对一般空间曲面在横截无自交条件下升维成体，同时保留解析环带、极点与 RMF 的紧凑高效专用路径。

### 3.5 非平面切分与通用 `cutBySurface` 曲面裁切原语（闭流形部分已完成）

- **已完成（统一几何内核与闭流形实体切分）**：统一 `SurfaceGeometry`/`SurfaceInstance`/`FaceSource` 内核与 `meshSplit :: SplitSpec -> Cutter -> Mesh3D -> Draw SplitResult`（支持 `PlaneCutter`、`MeshCutter`、`ImplicitCutter`，返回 `SplitResult { splitNegative, splitPositive }`），配合归一化双曲面交线求解器与成对零裂隙边界事务（见 `examples/core/haskell/SurfaceSplitDemo.hs` 与复杂截口/交线三联示例 `examples/core/haskell/SectionIntersectionDemo.hs`，含径向曲率轮廓判别、解析曲面面积加权全局定向与填充零白缝 $G^1$ 贝塞尔拟合）。
- **后续延伸（开放曲面裁切）**：
  - 若需用开放参数曲面裁切非闭网格，可复用现有 SSI 与网格交线链路，在裁切面上切分目标三角网并输出交线 `Curve3D`（供高亮描边或进一步沿线扫掠）。

## 4. `MathDraw.Std` 格式层（独立于 `MathDraw.Plain`）

`MathDraw.Std` 将直接构建在 `MathDraw.Core` 之上，与 `MathDraw.Plain` 互不依赖（类比 `LaTeX2e` 与 `plain.tex`）。计划在 `Std` 层集中提供的高阶安全与人体工学封装包括：

- **结构化错误匹配**：基于 `DrawError String String` 提供 `DrawErrorKind` 与模式匹配助手（如 `isInvalidHandle`、`matchDrawError`），避免上层业务手写字符串比对。
- **值域校验构造器（Smart Constructors）**：对 `Color`（分量钳位到 `[0, 1]`）与 `Mat4`（保证 16 元有限值与仿射约束）提供安全构造入口，同时保持 `Core` 层数据构造子完全透明。
- **具名语义封装**：为参数易混淆的组合助手（如 `MathDraw.Plain.extrudeAsset` 中区分 2D 资源缩放高度 `assetWorldHeight` 与 Z 向拉伸深度 `extrudeHeight`）提供高可读性具名接口。
- **高阶绘图组件**：三维坐标系与刻度、自动标注避让、出版级配色主题与多子图编号排版。

## 5. 几何内核深度演进（`KERNEL_AUDIT_AND_CAS_REFACTOR` 遗留项）

本轮已完成 Kernel 审计的全部 P0 阻塞项与核心结构收尾（K01–K05、K06 缩放归一化、K11 缓存去重计费），以下偏深层的几何内核演进项纳入后续路线图：

- **LightCut 无盖截口与统一网格构建（K07）**：保留 LightCut 专用平面切分与 `earcutr` 封盖算法，但将无盖切口（`cap = false`）的曲面+切面边约束纳入统一边界管道；无来源网格的封盖面显式记录 `Discrete` / `Planar` 来源，并让封盖三角化与双半边界同步校验。
- **公共配置收口与隐式人工闭合面显式分类（K08）**：进一步收口 `SplitSpec` / `PlaneCutSpec` / `Boolean` 的参数验证与错误类型，避免非法 solver/cap 组合在构造期之外才暴露；将隐式切刀在 Manifold 内部生成的 AABB 人工闭合面从“padding + ID 回退”升级为显式来源分类，杜绝人工闭合面被误认作真实零等值面。
- **显式几何边语义表（K09）**：在几何层引入显式边角色与重建状态（物理开边、硬折痕、经验证的连续数学交线、未重建离散边、相机视锥临时裁剪边），取代渲染层 `visibility/silhouette.rs` 对 `primary_chart` 与硬编码角度的二次猜测，渲染层只消费边表并独立计算视向轮廓。
- **求交数值契约细化（K06 残余项）**：在 `SsiSpec` 中分离世界距离容差与标量残差容差单位；将球-平面解析快路径纳入与通用归一化 Gauss–Newton 相同的终态残差/域校验；为 `SampledGrid` 明确分片双线性插值偏导契约，不冒充光滑解析曲面。
- **3D 自适应共享边界精化与只读 Rendering Proxy（K10）**：在现有“低成本 3D 零裂隙回投 + 2D 误差有界贝塞尔拟合”之上，按输出屏幕误差预算在 3D 共享交线上做保守局部边细分（两侧与成对切分双半同步重三角化），并在相机裁剪/BVH/HLR/填充前派生只读 Rendering Proxy，同时保持 GLB 与几何查询的计算语义纯净。

## 6. 统一数学计算与 CAS 后续演进（R38 / R40–R42）

本轮已落地后端无关 `Expr` / `ScalarFunction` / 编译态 `NumericFunction`、域安全一阶 AD、CAS Protocol v2（`ssi.singularities` + `expr.differentiate` 纵向切片）、能力路由、共享总超时预算与守护进程懒启动（R33–R37、R39 核心语义、C01–C10）。以下按需扩展项留待后续真实用例驱动落地：

- **Haskell Core 符号原语与表达式型参数面（R38）**：遵守“不提前扩张 Core Primitives”原则，待出现明确出版绘图用例时，再以单一最小正交原语族（如类型化 `computeSymbolic` 或少量语义明确的 `differentiate` / `solve`）暴露至 `MathDraw.Core`，不引入后端名称进入几何语言。
- **精确有理数扩展（R39 扩展）**：当前 `Expr::Number` 已区分精确 `Integer` 与 `Approx(f64)`；后续按需补充规范化 `Rational`（任意精度仍由外部库或 CAS 承担）。
- **高阶自动微分与奇点分析（R40）**：待曲率计算或高阶退化奇点需求明确时，再扩展二阶 AD / Hessian。
- **更多外部 CAS 适配器与符号算子（R41 / R42）**：基于已验证的 Protocol v2 契约按需补充 SymPy、SageMath、Wolfram 等真实适配器，并按具体场景逐个引入 `expr.simplify`、方程组求解、符号积分等运算，不预建空壳。
