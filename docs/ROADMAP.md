# MathDraw 后续规划（Roadmap）

本文档记录 `MathDraw` 在 Core v3 与 `MathDraw.Plain` 稳定之后、留待后续阶段实现的能力与工程项。关于中长期几何原语、多帧动画与展开网图的深度设计调研，另见 [`CORE_EVOLUTION_REVIEW.md`](CORE_EVOLUTION_REVIEW.md)。

## 1. 出版色彩与跨阅读器验证

- **CMYK 与专色支持**：在现有 sRGB（`Color`）之外扩展印刷级 `DeviceCMYK` / ICC 色彩空间导出，满足传统纸媒与学术专著的印刷分色需求。
- **四阅读器兼容性矩阵（`docs/READER_COMPAT.md`）**：建立面向 Adobe Acrobat、Chrome（PDFium）、Apple Preview 与 MuPDF 的专项验证矩阵，记录验证日期、样本路径与已知渲染差异，重点覆盖：
  - Type 4 高密度三角网格（百万级三角）的打开与缩放帧率；
  - `0 w` 发丝线在各阅读器与不同 DPI 下的最小线宽表现；
  - `W* n` 奇偶裁剪路径在半透明透明度组（`/Group`）中的一致性。

## 2. 二维盒排版弹性胶水（TeX-style Glue）

- 当前 `Box2D` 已提供定长刚性间距（`strutX` / `strutY`）与基础拼盒（`hcat` / `vcat`）。
- 后续计划引入类 TeX 的弹性胶水原语（`glueX` / `glueY`、`hfil` / `hfill` / `vfil` / `vfill`），支持自然宽度、伸长量（stretch）与收缩量（shrink）按盒模型自动分配，并补齐多面板基线对齐与页眉/图注自动居中。

## 3. Core v3.x / Protocol v3.x 演进

- **SSI 符号求解降级可见性**：当前 `intersectSurfaces` 在外部 CAS / Giac 失败或超时后会静默回退至纯数值 SSI，返回类型 `Draw ([Curve3D], [Pt3])` 无法在类型层面区分是否经过符号奇点锚定。后续计划二选一或组合引入：
  - 在 `SsiSpec` 中增加 `ssiRequireSymbolic :: Bool`（开启后降级直接报错，保证出版级奇点拓扑）；
  - 或将返回值扩展为结构化 `SsiResult`（携带 `ssiBackend :: Maybe SsiBackend`，`Nothing` 表示纯数值降级）。
- **中长期核心原语扩展**（详参 [`CORE_EVOLUTION_REVIEW.md`](CORE_EVOLUTION_REVIEW.md)）：
  - 渲染前自动取景（`fitView`）与多帧共享视口；
  - 一次构建、多帧静态/动态导出（PDF 页册与单文件动态 SVG）；
  - 多面体铰链展开树与平面网图；
  - 二维多连通区域集合运算与标量场等值区；
  - 经拓扑验证的实体（Solid）建模与分形视窗重求值。

## 4. `MathDraw.Std` 格式层（独立于 `MathDraw.Plain`）

`MathDraw.Std` 将直接构建在 `MathDraw.Core` 之上，与 `MathDraw.Plain` 互不依赖（类比 `LaTeX2e` 与 `plain.tex`）。计划在 `Std` 层集中提供的高阶安全与人体工学封装包括：

- **结构化错误匹配**：基于 `DrawError String String` 提供 `DrawErrorKind` 与模式匹配助手（如 `isInvalidHandle`、`matchDrawError`），避免上层业务手写字符串比对。
- **值域校验构造器（Smart Constructors）**：对 `Color`（分量钳位到 `[0, 1]`）与 `Mat4`（保证 16 元有限值与仿射约束）提供安全构造入口，同时保持 `Core` 层数据构造子完全透明。
- **具名语义封装**：为参数易混淆的原语（如 `meshExtrudeAsset` 中区分 2D 资源缩放高度 `assetWorldHeight` 与 Z 向拉伸深度 `extrudeHeight`）提供高可读性具名接口。
- **高阶绘图组件**：三维坐标系与刻度、自动标注避让、出版级配色主题与多子图编号排版。
