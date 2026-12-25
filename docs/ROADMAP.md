# MathDraw 后续规划（Roadmap）

本文档介绍 MathDraw 的后续方向，并说明相关功能当前支持的范围。

## 1. 出版色彩与跨阅读器验证

普通平面文字支持子集嵌入和轮廓对照，自动回读覆盖项目 PDF 解析器与 Poppler。完整多阅读器验证仍需分平台执行。[文字复验](../scripts/audits/check_text_exports.py)

- **rtex 公式的 PDF 复制与提取**：当前 rtex 输出可嵌入字体子集并正确显示。由于定位字形缺少可靠的 Unicode 映射，人工审阅时从 PDF 复制公式得到乱码。后续需从排版后端取得可验证的字形与原文对应关系，再写入 PDF 的 `ToUnicode` 或 `ActualText`。以实际复制和文本提取结果核对预期 Unicode 序列。[公式验收记录](../lab/evidence/formula-backends.md)
- **CMYK 与专色支持**：在现有 sRGB（`Color`）之外扩展印刷级 `DeviceCMYK` / ICC 色彩空间导出，满足传统纸媒与学术专著的印刷分色需求。
- **四阅读器兼容性验证**：建立面向 Adobe Acrobat、Chrome（PDFium）、Apple Preview 与 MuPDF 的专项验证矩阵，记录验证日期、样本路径与已知渲染差异，重点覆盖：
  - Type 4 高密度三角网格（百万级三角）的打开与缩放帧率；
  - `0 w` 发丝线在各阅读器与不同 DPI 下的最小线宽表现；
  - `W* n` 奇偶裁剪路径在半透明透明度组（`/Group`）中的一致性；
  - **Type 4 内部三角形边界抗锯齿（MuPDF / Chrome PDFium 差异）**：MuPDF（`fz_paint_shade`）与 Chrome PDFium 仅对矢量裁切路径（`W* n`）与描边（`S`）抗锯齿，不对单个 `/ShadingType 4` 流内部三角形边界抗锯齿（Adobe Acrobat 自带内部抗锯齿）。由于连续不透明面片保持单流合批以保证零白缝，且封闭不透明高亏格曲面（如双环面）的内孔近端边缘与远端内壁同属 `front_tris`，仅拆分 `back_tris`/`front_tris` 无法消除其内孔锯齿，而在内核按地平线切分 `front_tris` 深度子片存在尖点白缝回归风险与额外开销；当前暂不修改，后续可按需评估针对开放不透明壳体的单物体 `back`/`front` 分离裁切，或在材质/示例层提供极细自适配轮廓描边。
- **分形与隐式场的缩放边界**：主流静态 PDF 阅读器不会在缩放时对 `/ShadingType 1` + `/FunctionType 4` 实时重算（例如 MuPDF 复用固定 `256 × 256` 细分，Poppler 在深迭代下报 PostScript 递归过深）。静态出版与缩放动画统一通过显式重指定数学计算域（`heatmap2d` / 像素层替换）实现，不依赖 PDF 内嵌脚本重求值。

## 2. 二维盒排版弹性胶水（TeX-style Glue）

- 当前 `Box2D` 已提供定长刚性间距（`strutX` / `strutY`）与基础拼盒（`hcat` / `vcat`）。
- 后续计划引入类 TeX 的弹性胶水原语（`glueX` / `glueY`、`hfil` / `hfill` / `vfil` / `vfill`），支持自然宽度、伸长量（stretch）与收缩量（shrink）按盒模型自动分配，并补齐多面板基线对齐与页眉/图注自动居中。

## 3. 几何、渲染与动画

### 3.1 准备场景与多帧导出

Core 支持 `prepareScene`、持久网格节点 ID、`measurePreparedFrame` 和 `renderPreparedFrame`。逐帧更新相机、刚体姿态和材质。帧作用域回收临时面板和派生数据，按现有预算计量缓存数据。帧率、缓动、相机轨迹与动画封装由上层决定。[准备场景与逐帧输出](ARCHITECTURE.md#准备场景与逐帧输出)

动画功能面向离线导出。PDF 动画可由 LaTeX `animate` 封装，SVG 动画可将离散帧组织成单个文件，视频可由 FFmpeg 编码。固定拓扑的网格可用 `meshUpdateVertices` 更新顶点并生成新句柄。实时渲染、局部 BVH 复用和准备场景内的任意几何替换尚未列入计划。[十二面体 SVG](../assets/animations/dodecahedron-unfolding.svg) · [轨道观测台视频](OBSERVATORY.md)

- **当前支持**　Core 的 `shipoutMdva` 和 Lab 的 `shipoutRigMdva` 可流式导出 MDVA v1.1。配套的 `mathdraw wrap-html` 生成离线 HTML 播放器。写入器与播放器已支持 Gouraud、参考帧差分和网格线端点索引。[格式与播放语义](ARCHITECTURE.md#pdf-和-svg-合成)
- **无损体积优化**　待验证批内折线坐标字典、同色相邻不透明三角形区域合并及已有色带边界提取；后续研究独立颜色索引与跨帧拓扑复用。参见[架构手册 MDVA 编码策略](ARCHITECTURE.md#纯矢量二进制动画格式-mdva-的设计理由与编码策略)。
- **并行导出与资源上限**　Rust 马克杯每批最多并行生成四帧，按序写入。三个 [Haskell 动画](ARCHITECTURE.md#mdva-动画示例) 通过 Lab Runner 的独立会话并行提交，daemon 暂存乱序帧，按连续帧号写出。工作线程数限制了同时渲染的帧数，等待早期帧的队列仍缺少字节上限。跨会话取消权限、乱序冲刷原子回滚与临时文件回收已完成；后续补充等待早期帧队列的字节上限与慢首帧峰值内存压测。
- **独立扩展实验**　ThorVG 的 WebGPU/WebGL 播放后端、多页 PDF 分镜、2D dotLottie 分别评估。dotLottie 需验证降为独立帧前能否保留对象身份与路径对应。每项单独提供可复现的收益和实现成本，再决定是否接入。

### 3.2 任意曲面与多面体的展开（评估现有 `unwrap` 接口）

- **现状评估**：当前 `unwrapUV` 仅覆盖自带 `ChartDomain` 的 `SurfaceInstance`（回映其已有 UV 曲线与贴花），**不足以**表达多面体铰链展开或一般非参数曲面的展平：
  - `meshPolyhedron` 在三角化后会丢失原始多边形面环与共享铰链拓扑，直接沿渲染三角折叠会把内部剖分线当折痕；
  - 球面等非零高斯曲率曲面无法做全局等距展开，需要显式接缝与低畸变参数化。
- **规划方向**：
  - 在三角化前保留面环、半边/铰链拓扑，新增面向刚性多面体展开的原语族（如 `planNet` / `poseNet` / `net2d`），支持生成树搜索、任意展开角 `t ∈ [0, 1]` 的三维姿态、二维平面网图、切边配对与重叠检测；
  - 区分三类展开语义并独立验收：**解析可展面**（圆柱/圆锥精确保长展开）、**刚性多面体网图**（有界无重叠搜索与失败诊断）、**一般曲面参数化**（切缝图集 + 角度/面积畸变度量）。

### 3.3 二维区域与渐变着色

- **当前支持**：
  - **区域求解与布尔**：`Region2` 已在 Core 层统一多孤岛、孔中岛、空集、标量场子水平集（`regionFromField`，支持与 `regionBool` 组合求解多不等式区域 `f(x, y) <= 0 ∧ g(x, y) >= 0`）、矢量字形（`regionFromAsset`）、路径正则化（`regionFromPath`）、分量提取（`regionComponents`）、点符号分类（`regionSign`）与精确带符号距离查询（`regionSignedDistance`）。面积、质心、包围盒与周长等区域度量可直接基于 `regionComponents` 在 Haskell 侧计算，无需下沉至 Core。
  - **2D / 1D / 3D `colorFunction` 标准组合模式**（完整对照表见 `docs/PRIMITIVES.md` / `docs/PRIMITIVES.zh-CN.md`）：
    - **2D 区域热力图**：走 `Region2` 矢量裁切（`Overlay2DLayer.overlayClip`）+ `assetPixels`（平滑插值 `pixelInterpolate = True`，PDF `/Subtype /Image` + `/Interpolate true`，SVG `<image>` + `<clipPath>`），见 `examples/core/stress/Region2Demo.hs` Panel 2；规则参数域亦可走 $z=0$ `meshParamSurface` + `meshSetVertexColors` + `Gouraud`（见 `09-gouraud-300-512`）。
    - **1D 曲线**：2D 走分段 `Path2DItem` 描边（每段可单独指定颜色），3D 走 `CurveNode.curveColors`，均为 100% 纯矢量。
    - **3D 曲面**：走 `meshSetVertexColors` + `MaterialSpec.matShading = Gouraud`（PDF `/ShadingType 4` + `clip_contour` 矢量边界裁切），或 `assetPixels` + `wrapOnto` 曲面贴图。
- **当前限制**：
  - **任意带孔 `Region2` 内部强要求 PDF 100% 零光栅（必须使用 Type 4 Gouraud）**：当前 `meshRegion` 仅对边界环做耳切（`earcutr`，无内部加密顶点），因此任意带孔 `Region2` 的内部连续 `colorFunction` 着色统一走 `assetPixels`（`/Interpolate true`）+ 精确矢量裁切。外轮廓和镂空边界保留为矢量，渐变内部仍为光栅。若未来需要支持禁止 `/Subtype /Image` 对象的 PDF，可考虑补充区域内部三角剖分与 2D Type 4 原语。

### 3.4 维度提升算子泛化（`sweep` / `extrude` / `loft` / `revolve`）与 `Solid` 实体概念

- **现状评估**：
  - 当前 `MathDraw.Core` 仅用单一 `Mesh3D` 同时表示开放曲面与封闭壳，缺乏一等的、经拓扑验证的“实体（`Solid`）”契约（`meshBool` 已升级为严格有向孪生半边与顶点单连通检查，但仍未覆盖非相邻面自交与嵌套空腔包含层次的完整实体认证）。
  - 现有四类构造算子各自绑定了受限输入：`meshRegion` 仅支持 XY 平面 `Region2` 沿 `+Z` 拉伸；`meshSweep` 仅支持单环/开折线 `Profile2D`；`meshLoft` 缺少通用端盖、孔对应与缝点控制；`meshRevolve` 仅支持 `(r, z)` 轮廓绕 Z 轴旋转且部分旋转缺切口端面。
- **规划方向**：
  - **显式 `Solid3` 实体契约**：保留网格边界表示，引入不透明 `Solid3` 类型与验证入口（如 `inspectSurface` / `asSolid` / `boundary`），校验流形性、定向、非相邻面自交、壳包含层次与有向体积；布尔、体积、体包含与实体剖切统一面向 `Solid3`，允许合法空体与多连通体；
  - **统一维度提升模型（`1D -> 2D -> 3D`）**：按输入拓扑维度（点 / 1D 曲线 / 2D 平面区域或带边界空间曲面 / 3D 实体）与运动模型（平移 `extrude`、定轴旋转 `revolve`、路径扫掠 `sweep`、截面族放样 `loft`）正交分派，支持对一般空间曲面在横截无自交条件下升维成体，同时保留解析环带、极点与 RMF 的紧凑高效专用路径。

### 3.5 实体切分与开放曲面裁切

- **当前支持闭流形实体切分**：统一 `SurfaceGeometry`/`SurfaceInstance`/`FaceSource` 内核与 `meshSplit :: SplitSpec -> Cutter -> Mesh3D -> Draw SplitResult`（支持 `PlaneCutter`、`MeshCutter`、`ImplicitCutter`，返回 `SplitResult { splitNegative, splitPositive }`），配合归一化双曲面交线求解器与成对零裂隙边界事务（见 `examples/core/haskell/SurfaceSplitDemo.hs` 与复杂截口/交线三联示例 `examples/core/haskell/SectionIntersectionDemo.hs`，含径向曲率轮廓判别、解析曲面面积加权全局定向与填充零白缝 $G^1$ 贝塞尔拟合）。
- **后续延伸（开放曲面裁切）**：
  - 若需用开放参数曲面裁切非闭网格，可复用现有 SSI 与网格交线链路，在裁切面上切分目标三角网并输出交线 `Curve3D`（供高亮描边或进一步沿线扫掠）。

## 4. `MathDraw.Std` 格式层（独立于 `MathDraw.Plain`）

`MathDraw.Std` 将直接构建在 `MathDraw.Core` 之上，与 `MathDraw.Plain` 互不依赖（类比 `LaTeX2e` 与 `plain.tex`）。计划在 `Std` 层集中提供的高阶安全与人体工学封装包括：

- **结构化错误匹配**：基于 `DrawError String String` 提供 `DrawErrorKind` 与模式匹配助手（如 `isInvalidHandle`、`matchDrawError`），避免上层业务手写字符串比对。
- **值域校验构造器（Smart Constructors）**：对 `Color`（分量钳位到 `[0, 1]`）与 `Mat4`（保证 16 元有限值与仿射约束）提供安全构造入口，同时保持 `Core` 层数据构造子完全透明。
- **具名语义封装**：为参数易混淆的组合助手（如 `MathDraw.Plain.extrudeAsset` 中区分 2D 资源缩放高度 `assetWorldHeight` 与 Z 向拉伸深度 `extrudeHeight`）提供高可读性具名接口。
- **高阶绘图组件**：三维坐标系与刻度、自动标注避让、出版级配色主题与多子图编号排版（二维两层出版主题 `MathDraw.Lab.Theme`、二维尺规作图库 `MathDraw.Lab.Euclid` 与声明式几何约束求解/定理猜想发现引擎 `MathDraw.Lab.GeometricScene` 已在 `lab/` 完成原型与样例验证，见 `lab/demos/ThemeShowcase.hs`、`lab/demos/EuclidShowcase.hs`、`lab/demos/AdvancedEuclid.hs` 与 `lab/demos/GeometricSceneShowcase.hs`）。
- **三维函数曲面高层接口（`MathDraw.Lab.Plot3D` / `plot3d`）**：计划在 `v0.1.1` / `v0.2.0` 中于 `MathDraw.Lab.Surfaces` 之上新增 `MathDraw.Lab.Plot3D`，提供与 `MathDraw.Lab.Calculus` 对齐的声明式 `plot3d` 接口（支持等高线分带 `withContourBands`、科学坐标盒 `withBoxFrame`、三色 3D 坐标轴 `withColoredAxes` 与图例球体），并将光滑曲面 `matCreaseAngleDeg = 180.0`、分带轮廓偏置与透视截断等底层调优内置为默认行为。

## 5. 几何内核的性能方向

实体切分保留数值精度和拓扑一致性检查。纯数值求值的性能另行评估。

- **自适应细分共享边界与渲染表示**：在现有“低成本 3D 零裂隙回投 + 2D 误差有界贝塞尔拟合”之上，按输出屏幕误差预算在 3D 共享交线上做保守局部边细分（两侧与成对切分双半同步重三角化），并在相机裁剪/BVH/HLR/填充前派生只读 Rendering Proxy，同时保持 GLB 与几何查询的计算语义纯净。

## 6. 数学计算与 CAS

当前支持独立于 CAS 后端的表达式、编译后的数值求值和一阶自动微分。外部 CAS 通过 Protocol v2 提供隐式曲面交线的奇点候选和符号导数。后续扩展取决于具体绘图需求。

- **Haskell Core 符号原语与表达式型参数面**：遵守“不提前扩张 Core Primitives”原则，待出现明确出版绘图用例时，再以单一最小正交原语族（如类型化 `computeSymbolic` 或少量语义明确的 `differentiate` / `solve`）暴露至 `MathDraw.Core`，不引入后端名称进入几何语言。
- **精确有理数扩展**：当前 `Expr::Number` 已区分精确 `Integer` 与 `Approx(f64)`；后续按需补充规范化 `Rational`（任意精度仍由外部库或 CAS 承担）。
- **高阶自动微分与奇点分析**：待曲率计算或高阶退化奇点需求明确时，再扩展二阶 AD / Hessian。
- **更多外部 CAS 适配器与符号算子**：基于已验证的 Protocol v2 契约按需补充 SymPy、SageMath、Wolfram 等真实适配器，并按具体场景逐个引入 `expr.simplify`、方程组求解、符号积分等运算，不预建空壳。
