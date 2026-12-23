# MathDraw 内核与示例审计

2026-12-22 · main · 比较起点 `e761de3b242bfe890a083d89f122863b35c243ff` · 修复前 `fc55eb752c76fc4c8a370619692be45a991af70e` · 修复后为本次工作区。

[35 页边界样张](results/edge-samples.pdf) · [边界样张索引](results/edge-samples.index.tsv) · [修复前数据](results/before/) · [修复后数据](results/after/) · [复现源码](cases/) · [示例合册与动画生成](../../docs/ARCHITECTURE.md#原语压测与合册审阅)

## 1. 结论及修复范围

核心问题涉及四条路径。CLI 和发布验收仍在使用过期协议。近相切的交线可以在残差足够小时绕两圈，纯数值后备还会把孤立相切误判为小环。高密度等值面会在分配全部三角形后才拒绝输入。Rust 的 SDF 查询模式与构建模式不一致时可能 panic。以上均已修复并回归。没有变更 Haskell Core 公共签名，没有把外部 CAS 升级到其他版本。

审计还复现了四类独立问题，涉及跨会话的动画终止及错误归属、三维描边转换、极端场值和隐式投影越界。第 5 节给出证据和建议。涉及语义、预算和接口取舍的行为仍保留原状，等待裁定。**视觉签核由审阅者完成**，下列通过项仅指自动检查。

### 审计基线

本地比较覆盖 8 个提交。按 `git diff e761de3..fc55eb7 -- haskell/src/MathDraw/Core.hs` 统计新增的公开函数，类型和构造子另看相关记录。测试前后的实际基线均为本仓库构建。用户压缩包中原记录使用不同版本的 daemon 和 Giac，只用作输入及预期参照。

| 提交 | 本次检查内容 |
| --- | --- |
| fb96d28 | 外部历史衔接、配置及协议基线 |
| b8b7c07、36ed334、338963f | 马克杯样例、路径拟合、预测编码、GOP、HTML 嵌入数据及解码 |
| 1b6badb、31976e3 | 统一 Overlay 节点、路径填充规则、变换与叠放、色带和描边拼接 |
| b0312d1 | 多会话、工作线程、网格位置更新、乱序帧与缓存 |
| fc55eb7 | 自交切分、三维场、SDF、球面外翻和相关样例 |

## 2. 协议、示例与验证入口

- daemon 和 Haskell 原来使用 v10，CLI 使用 v8，安装验收仍用 v7。Rust 的 [共享常量](../../crates/mathdraw-daemon/src/lib.rs) 现由 daemon 与 CLI 直接引用。Haskell 握手、Python 活跃审计客户端、发行清单、文档均与之对齐。独立的 Giac 适配器维持 JSON Lines v2。
- [AGENTS.md 第 7 条](../../AGENTS.md) 要求三端同批升级。[规范检查](../../scripts/check_hygiene.py) 比较 Rust、Haskell、Python 三处值。[安装验收](../../scripts/test_release.py) 检查安装清单、CLI 输出、v9 被拒绝、v10 成功、作用域及 SSI。旧版本归档性能对照仍使用相应历史协议，仅用于历史二进制。
- v10 的叠层按 `overlayNodes` 绘制。修复测试夹具中的旧层布局和遗漏的 `FillNonZero`，覆盖文字、描边、公式、GeometryMarks、TransformComparison。Plain 与 Core 的 Region2 压测已迁移至 `regionSign`。保留 Lab 独立的 Cabal 工程。Lab 静态检查现在能识别函数名和 `::` 分行的签名，100 行上限不变。
- [DrawOnPlane.hs](../../examples/plain/haskell/DrawOnPlane.hs) 可从仓库根运行 `cabal run exe:draw-on-plane`，需已有 daemon。字体默认由 `kpsewhich latinmodern-math.otf` 解析，也可设置 `MATHDRAW_MATH_FONT`。本机用 Poppler 120 dpi 分别渲染提供的 PDF 与新输出，两个 PPM 的 SHA-256 均为 `e9c98a98a4d5bde01e1c3d50e898f3698de58adfba8fc1b2e57de15da150e2f7`。
- [GenusMorphAnim.hs](../../examples/plain/haskell/GenusMorphAnim.hs) 和 [SphereEversionAnim.hs](../../examples/plain/haskell/SphereEversionAnim.hs) 已移至 Plain 示例目录，内容与移动前一致。构建器通过独立的 Lab 环境使用 Runner，Lab 自身不再导入 Plain。移动后重跑样片和 Lab 全套检查。

## 3. 几何边界复测

### 3.1 近相切的两个单位球

球心位于 `(0,0,±d/2)`。当 d 小于 2 时，解析交线是 z=0 上半径 `sqrt(1-d²/4)` 的圆。除了方程残差，还要检查首尾点、极角有向差总和、极角绝对差总和、最大空缺角和折线长度。只检查端点或有向绕数都会漏检折返。

旧追踪器使用与包围盒和网格相关的固定步长，过大的预测步投影后可跨过小圆弧，且必须走过若干步才判闭。默认 d=1.9999 的径向误差仅 1.75×10⁻¹²，路径却绕了两圈。加密网格仍可复现。

[ssi.rs](../../crates/mathdraw-core/src/operations/ssi.rs) 的预测与校正现在共同限制投影改变量和相邻切向转角。校正量超过预测步的 1/4 或切向夹角过大时缩短步长。接受后可再增长到原步长。回到起点附近时，以起始切向为法向，取穿过起点的平面。仅当从正确的一侧接近该平面且切向一致时，才直接接回起点。通过横截强度和步长判断位移是否高于残差引起的定位不确定度，避免在奇点附近制造闭环。阈值见 [tolerance.rs](../../crates/mathdraw-core/src/geometry/tolerance.rs)。

| d | 半宽 / gridRes / tol | 点数（前 → 后） | 绝对转数（前 → 后） | 折线长 / 圆周（前 → 后） |
| --- | --- | ---: | ---: | ---: |
| 1.9999 | 2.5 / 24 / 1e-10 | 10 → 46 | 2 → 1 | 1.834587 → 0.999187 |
| 1.999999 | 2.5 / 24 / 1e-10 | 10 → 37 | 2 → 1 | 1.804734 → 0.998731 |
| 1.9999 | 1.2 / 96 / 1e-8 | 10 → 48 | 1.100881 → 1 | 1.071132 → 0.999252 |
| 1.999999 | 1.2 / 96 / 1e-8 | 10 → 39 | 2 → 1 | 1.830493 → 0.998892 |
| 1.9999 | 0.03 / 24 / 1e-8 | 60 → 60 | 1 → 1 | 0.999518 → 0.999518 |

共 48 个请求，Giac 2.1.0 和强制数值后备各 24 个。两个后端共用数值追踪器。修复前 24 个正则交圆中有 10 个双绕、2 个折返。修复后 24 个均为单支闭合且无折返，长度比 0.997966–0.999594，最大空缺角 12.725°，最大方程残差约 1.99×10⁻¹⁰。16 个相离样本全部为空。8 个相切样本均无曲线，Giac 的 4 个样本返回原点，纯数值后备 4 个样本为空，原有 3 个假环消失。

**适用边界** 按用户裁定，孤立相切的奇点由 CAS 提供。数值后备可能遗漏小于分辨尺度的真实细支。靠近相切时，方程残差与几何位置误差并不同量级。宽松容差组的最大径向误差约 9.95×10⁻⁸，个别样本位置误差比原来更大。当前验收约束点序、闭合和残差，不承诺对任意曲面找全所有连通支或逐点位置都更精确。

### 3.2 折叠 UV、接缝及半透明交叉面

- [状态](results/after/core-status.json) 和 [UV 区间](results/after/uv-metrics.json) 前后相同。折叠面 `P(u,v)=(u²,v,δu)` 中，δ 为 1e-3 或 1e-8 时恢复到 x=186 pt。δ 为 0 或 1e-11 时返回 `AMBIGUOUS_UV`，球极点同样拒绝。240 pt 球面周期缝只在两侧出现红线，未穿过中间。这里的 δ 仅适用于该尺度。
- 两块板 z=±sx，每层 alpha=0.48，4 种斜率 × 3 种透明模式 × 2 种输入顺序。非共面时，交换顺序后左右采样区的 RGB 仍为 [133,69,191] 与 [191,69,133]。120 dpi 下交线附近分别有 1 或 2 列像素受顺序影响。完全共面时混色由输入顺序决定。保留此语义，未作几何扰动或针对阅读器补偿。[逐项数据](results/after/transparency-metrics.json)
- [order.rs](../../crates/mathdraw-core/src/scene/order.rs) 的自交切分因嵌套超限拆为按面切分和多边形切分两个辅助函数。未改变原阈值、切分顺序或颜色。原有自交测试及上述 12 组交换顺序指标均通过。
- 补充合册第 1–5 页为成功展开的 UV，第 6–29 页为 24 张玻璃板，第 30–35 页为下文的描边问题。错误样本由结构化状态验收。

### 3.3 目视审阅后的修复与复核（2026-12-23）

原合册中除下表所列问题外，其余内容已通过人工审阅。独立的 `10-anim.pdf` 在 Acrobat 中播放正常。新样张待复审，主合册和边界合册的页码不变。本地另有 `review/visual-fixes/visual-fixes.pdf`，前 20 页集中展示这轮修复，第 21–25 页为静态回归中另有可见变化的样例。

| 专册 | 原合册 | 原因和验证 |
| --- | --- | --- |
| 1 | 主册 10 | Villarceau 灰箭头的单侧半透明网格混入了抗锯齿裙边，逐面绘制时没有轮廓裁剪。现在仅在 PDF 分层之后生成裙边并裁剪。放大抽查两端圆锥。 |
| 2–3 | 主册 17–18 | 两份热图的透光面原先各自填充，内部共享边分别抗锯齿，且直接 PDF 丢失了顶点渐变。改为保留顶点色，按覆盖层共享 Type 4 着色流。 |
| 4 | 主册 70 | 圆柱和螺旋管循环遮挡时，贪心分批把连续的圆柱拆成多块独立裁剪的可见面。保留整片排序快路径，无法整片排序的全不透明簇改为扣除实际被挡区域。该例的 Type 4 流由 60 个减至 12 个。 |
| 5–6 | 主册 78–79 | 蓝线位于双线性曲面 `z=xy` 上，三角面弦差导致视线提前命中。现在核对原始单元、点在曲面上的残差及第二交点，继续检查其他遮挡物。两份 SVG 中横坐标 196.0007–197.3117 pt 的误隐藏段都已消失，真实隐藏段保留。 |
| 7–12 | 主册 127–132 | 外翻前后面混合时缺少外环裁剪，原始三角批次又被整体赋予一次透明度，背面混色丢失。修复后重叠区更深。六帧在 988 × 748 下用 Poppler Cairo 比较，去掉描边后直接输出和 `TriKeepRaw` 曲面逐像素相同。整页的 UV 线仍受 `transformCompact` 的描边简化影响。 |
| 13–20 | 边界 6、7、12、13、18、19、24、25 | 保留 `PerFacet`，四种斜率、两种输入顺序均比较直接 PDF 与原始三角形变换。144 dpi 下八组像素差为零。避开真正的交线后，16 个区域内的最大单通道极差均从 7 降至 0。120 dpi 的原有交叠区颜色和顺序敏感性指标未变。 |
| 21–25 | 另查 | Phase35 Wrap、Phase39 Solids Field、Unwrap Visibility、Viviani A/B，供核对同一内核改动的影响。 |

[复现入口](cases/CoreEdges.hs) 将变换对照存入 `glass/raw/`。[采样脚本](cases/CheckRender.py) 将两条路径的差异和每个纯色区的极差写入[覆盖数据](results/after/facet-coverage.json)。按第 6 节重跑 `replay.py after --render` 后，用 `python3 -B perf/core-audit/cases/verify.py target/core-audit/after` 核对原有指标、整页像素相等和区域极差不超过 1。旧版数据只用于比较，原有基准未重置。

本轮 Rust 283 项测试、格式、Clippy、源码规范和 Haskell 测试通过。全量示例脚本完成静态示例后在动画阶段收到 SIGTERM，随后用 `--skip-rust-build --animations-only --test` 重跑，四份动画样片解码通过，MDVA 均与原样片逐字节相同。沿用已审阅的完整动画，刷新了外翻的六张静态关键帧。外翻 s2 原图已有几处橙色三角斑点，本轮未改变其几何或朝向。高重叠情况下 PDF 分层有成本，s35 单页约从 153 KiB 增至 1.2 MiB。抗锯齿处理保留网格原有的多边形外轮廓。

### 3.4 热图与外翻的二次复审

首轮专册中灰箭头、圆柱、法截面与透明板等已通过人工审阅。热图和外翻仍有细碎的黑弧，外翻轮廓有折角和暗斑。本次单独生成 `review/contour-review/contours.pdf`。第 1–2 页是曲率热图与颜色映射，第 3–8 页是外翻六个静态样本，s35 在第 5 页。原合册保留供对比。

- 在 PDF 副本中禁用描边，断续细弧仍然存在。原先从后向前计算覆盖次数，后方折叠的起止会切开连续的前景，这些独立裁剪的片段在边界露出底色。现在从相机侧统计覆盖次数，再按原画序从远到近合成。真实的透明度变化仍可见。没有为原先的实线添加虚线样式。
- 外翻轮廓来自三角网格投影。原先同一三角形的顶点各自判断正反侧，视线附近可能混入反向光照。统一使用几何面朝向，平滑顶点法线仍决定各自的光强。
- 静态样张在参数域对跨越视向切线的三角形细分两轮，新点及法线由原函数求得，邻面共享细分边。通过临时 OBJ 传递非规则网格，输出后自动清理。六帧最大 18,776 面，保留现有的自交切分。静态 UV 加密并关闭描边简化。动画保留参数网格和原采样预算。光照改动属于共享内核，本次没有重新生成动画。
- 以 Poppler Cairo 放大检查两份热图与六个关键帧，13 项针对性测试通过。s2 仍可看到少量原有橙色小斑点。此次复审仅针对新导出的静态 PDF，上一节的直接导出与变换对照数据属于首次修复。

## 4. 等值面预算及 SDF

[等值面实现](../../crates/mathdraw-core/src/primitives/field3.rs) 先用体素数和封盖面积计算三角形数上界。每轴的格子数记为 x、y、z，上界为 12xyz，封盖模式再加 8(xy+yz+xz)。上界在预算内时只做一次提取。可能超限时复用相同的发射和退化判断，先只计数，各工作线程分批扣减同一 400 万面额度，封盖也计入。计数失败时不分配三角形数组。通过后按分片容量分配，按原顺序消费各分片，省去全部三角形的合并副本。

[测量程序](cases/field.rs) 使用 80³ 个 ±1 交替样本，开边界原始发射量为 5,916,468 面。release、单独进程、GNU time 最大 RSS。每种情况一次测量，耗时仅作参考。

| 工作线程 | 修复前 KiB / 秒 | 修复后 KiB / 秒 | 峰值降幅 |
| ---: | ---: | ---: | ---: |
| 1 | 288104 / 0.93 | 10640 / 0.50 | 96.3% |
| 4 | 358880 / 0.63 | 11008 / 0.28 | 96.9% |

[原始日志](results/field-before.log) · [修复后日志](results/field-after.log)。两版均拒绝超预算请求。新版本提前终止，不再报告完整超额面数。上界很大但实际合法的稀疏场可能多做一遍计数。样本本身、隐式求值缓存、合法网格和并发任务仍要占内存。测试覆盖精确边界 N 与 N−1、开边界与封盖、退化和多线程。尚未测量所有合法大网格的吞吐变化。

[SDF 实现](../../crates/mathdraw-core/src/operations/sdf3.rs) 现在在最近点和表面容差短路之前核对符号模式。以 WindingNumber 构建后调用 Pseudonormal，原来访问不存在的法线数据，退出码 101。现在两个方向的不匹配均返回 `SDF_MODE_MISMATCH`，表面、内部、外部测试均覆盖。合法模式仍可复用该结构。公共 Rust 方法签名和 Haskell 调用不变。

## 5. 新增接口风险及待裁定项

逐项区分实测与代码审查。下列建议均未擅自改动内核契约。

### 5.1 需要优先裁定的问题

| 优先级 | 涉及的调用 | 可复现的影响 | 建议和验收 |
| --- | --- | --- | --- |
| 高 | `beginAnim`、`pushAnimFrame`、`finishAnim`、`abortAnim` | [双会话实测](results/animation.json) 中工作会话取消协调会话的动画成功。创建者再次开始得到 `ANIM_IN_PROGRESS`，清理旧 ID 得到 `INVALID_ANIM_ID`。另一个会话也能进入 finish 的移除路径，后者为代码审查结论 | 限制 finish 和 abort 只由创建会话执行，保留其他会话代交帧。拒绝时不得改变注册表，断连后临时文件要清除 |
| 高 | 乱序帧错误处理 | 先交第 1 帧，后交尺寸不同的第 0 帧。第 1 帧调用已成功，第 0 帧收到 `CANVAS_SIZE_MISMATCH`，重试第 0 帧得到 `FRAME_INDEX_MISMATCH`。错误发生在连续冲刷缓冲时 | 明确入队与写入的区别。失败时报告实际失败帧号，决定整段原子取消或允许按失败帧重交。建议前者，避免混用已写入与未写入的状态 |
| 高 | `transformBox`、`stackBoxes` | [SVG 路径](results/strokes.log) 显示三维蓝、橙、蓝三笔经 KeepRaw 后变成蓝蓝、橙。单条 11/5 虚线也被反向。关闭 RDO 或仅叠放单个面板仍可触发。144 dpi 下裁掉边框后，任一通道差值大于 8 的像素分别为 482 和 812 | 建议默认保留路径方向、虚线相位、层序和独立透明覆盖。近似拼接需显式启用。回归应同时比较像素、指令顺序和断点 |
| 高 | `TriIsoBands`、`TriContourLines` | 代码审查发现 Haskell 的有符号 `Int` 会经 `fromIntegral` 编入无符号数。负数或过大值可能触发极大分配或循环。零色带直接丢弃三角形，零等值线按至少一层计算 | 建议两端检查正数、有限参数和工作量上限。需要确定零值语义和预算来源。未在生产 daemon 上运行耗尽内存的输入 |
| 中 | `meshFromField3D` | [2³ 网格实测](results/fields-extra.log) 中，X 两端分别为 −1e308 和 1.5e308，level 为 1e308。所有输入有限，残差减法溢出，结果错误地变成 `EMPTY_ISOSURFACE` | 建议先按公共尺度规约再相减，或在无法安全计算时明确返回数值错误。需确定是否接受极端动态范围 |
| 中 | `meshFromImplicit` | 单位盒 6³、方程 x²+y²+z²−1.2，开放边界 0 步的最大坐标为 1，4 步为 1.008438968。投影可越出采样盒 | 先确定盒子是采样域还是强裁剪域。若为强边界，需约束边界点在原面或原棱上求解并验证邻面，避免简单夹紧坐标造成残差或翻面 |

对应实现及定位如下。

- [dispatch/export.rs](../../crates/mathdraw-daemon/src/dispatch/export.rs) 的 `finish_anim`、`abort_anim` 只根据所有权清理本连接的记录，随后无条件操作共享注册表。`flush_contiguous_frames` 先从队列取走元素，再调用 writer。示例在自有临时 daemon 上使用两个正常协作的客户端。
- [transform/mod.rs](../../crates/mathdraw-export/src/transform/mod.rs) 对三维降级路径调用 `coalesce_layer_strokes`，现有二维叠层另走一条路径。[stitch.rs](../../crates/mathdraw-export/src/transform/stitch.rs) 在连续描边段内按样式分桶，采用 1/16 pt 的端点网格，延伸后反转链。即使只有一条线也可能反向。三维路径与折线批次又忽略了输入虚线相位。该复现不涉及更改 `StrokeStyle` 的 join 或 cap 默认值。
- [Core/Encode.hs](../../haskell/src/MathDraw/Core/Encode.hs) 的 `encTriVectorizeMode` 与 [iso_bands.rs](../../crates/mathdraw-export/src/transform/iso_bands.rs) 的 `vectorize_iso_bands_par`、`vectorize_contour_lines_par` 之间缺少完整的参数上限。实现按层生成并合并多边形，输入三角形数和层数会共同放大成本。
- [field3.rs](../../crates/mathdraw-core/src/primitives/field3.rs) 的 `normalize_residuals` 使用全局最大绝对残差计算归零阈值。极大离群值也可能抹掉小的符号变化。`project_implicit_vertex` 有步长保护，缺少原盒约束和一环几何验收。封盖模式不执行这一步投影。

### 5.2 其余审查发现

| 接口或模块 | 证据及影响 | 后续验证建议 |
| --- | --- | --- |
| [withSession、runInSession](../../haskell/src/MathDraw/Core/Session.hs) | Session 包装单条连接，多个线程共用同一 Session 没有事务锁。已有 [Runner](../../lab/src/MathDraw/Lab/Runner.hs) 每个工作线程各建会话 | 保持一会话内顺序调用。若要支持同会话并发，先明确作用域交错规则 |
| [meshUpdateVertices](../../crates/mathdraw-core/src/geometry/mesh.rs) | 位置按拓扑次序更新，颜色可按两套次序给出。现有立方体单测覆盖次序和重算法向。新网格清除了 surfaces 和 face_sources，仍复制 edges。任意变形后旧的解析边来源和 Verified 状态是否仍有效，尚须用切分后变形的样本验证 | 先限定已知拓扑次序的输入，明确变形后边来源失效规则。不要假定不透明句柄能还原导入前的顶点顺序 |
| [meshSignedDistance3D、meshSignedField3D](../../crates/mathdraw-daemon/src/dispatch/field3.rs) | 同一 RPC 统一传递符号模式。Haskell 按 25 万点分批，daemon 每次点集或网格查询都重建加速结构。Rust 直接调用 build 仍假设三角形索引合法。伪法线的水密检查不保证无全局自交 | 分离测量加速结构构建与查询。直接 Rust 调用在构建前校验索引。决定是否按网格身份和模式限额复用 |
| [帧缓存](../../crates/mathdraw-daemon/src/cache.rs) 与 [MDVA 写入](../../crates/mathdraw-export/src/mdva/writer.rs) | `pending` 可在缺少早期帧时积累后续已解析面板。面板引用可越过工作线程的作用域。GOP 保留多帧原始指令，压缩时还会拼接。普通网格的 LRU 可因固定引用超额。默认 512 MiB 不能作为总 RSS 上限 | 建议按在途字节和帧号窗口施加背压，单独给缺失的最早帧保留推进空间。验证慢首帧、超大 GOP、取消和断连，不凭正常导出推断最坏内存 |
| [图层变换](../../crates/mathdraw-export/src/transform/mod.rs) | `draw_raster` 只取仿射对角和位移，且只有带裁剪路径时显式写入透明度。这是潜在的非轴对齐输入限制，尚未证明当前公开场景必然触发 | 先验证降级器能否产生有剪切、旋转或独立透明度的实际输入 |
| [自交排序](../../crates/mathdraw-core/src/scene/order.rs) | 输入超过 20000 面会跳过穿插切分，单面 24 个多边形及约 60000 输出面是停止继续切分的阈值，未限制此前收集的全部交线。排序超过 32000 面后按深度近似。极端重叠的候选数量仍可能很大 | 建议增加阈值两侧的可见性与内存对照，先决定精确失败还是可诊断的近似降级 |
| [并行调度](../../crates/mathdraw-daemon/src/dispatch/field3.rs) | 新请求按当前活跃任务数估算线程配额，已经启动的任务不会收回线程，字段与显示转换也有独立计数 | 以 1、2、4 个工作会话记录吞吐、尾延迟和 RSS，再决定是否需要统一并发预算 |

## 6. 示例交付与验证

[合册脚本](../../scripts/merge_review_pdfs.py) 调用 qpdf JSON v2 处理每页的可见框、旋转和平移，用等比矩阵包裹内容并生成两级书签。独立源文件保留原尺寸。记录页码的 TSV 与 PDF 同名。默认 `--run --strict` 在本机获得 132 页，宽 600 PDF 点。另用含偏移裁剪、旋转和多页输入的夹具验证像素、中文书签及失败时保留旧输出。交互式 TeX 动画的独立 PDF 存在 qpdf 控件可达性警告，作为静态屏幕外观并入时会再次检验生成文件。原件单独保留。

| 分组 | 页数 | 内容 |
| --- | ---: | --- |
| Plain 与 Core | 27 | 含第 5 页 DrawOnPlane |
| Rust | 3 | 独立绘图程序 |
| Stress | 35 | smoke、出版校样及第 60–65 页六张极限描边 |
| Lab | 22 | 主作品和变体，含第 75 页几何标记及变换对照 |
| Text & Formula | 32 | 原生文字、八个 Lab 作品、两种定位字形输出及七份实时公式对照 |
| Stroke | 3 | 第 120–122 页，assets、frames、opacity |
| Animation keyframes | 10 | 属数变化 3 页、Haskell 杯首帧、球面外翻 6 页。Rust 杯另有 6 张 SVG |

[动画构建器](../../scripts/build_all_demos.py) 默认生成短样片。完整档使用 Rust 和 Haskell 马克杯各 1200 帧、属数变化 600 帧、球面外翻 288 帧。十二面体使用 70 帧 SVG。短样片与完整版共有的 9 份关键帧 PDF 经 120 dpi 渲染一致，合册只收入一组。动画的帧数、格式与脚本解码检查独立于视觉签核。此次未重跑 2400 帧 MP4，也未执行整套全尺寸压测。rtex 数学公式仍没有可靠的 Unicode 映射，字体嵌入成功不代表可正确复制。

### 复现命令

从仓库根目录执行。实测环境为 Linux x86-64、Intel i3-10110U（4 逻辑线程）、Rust 1.100.1、GHC 9.6.7、Giac 2.1.0、qpdf 12.4.3、Node.js 22。需要 Cabal 已缓存依赖、Python 的 msgpack、Pillow、fontTools、Poppler、GNU time 及相关字体和排版工具。数值后备组由脚本隔离 PATH 强制触发，Giac 组要求真实符号后端可用。

```sh
cargo build --release --workspace --locked
cabal build --offline lib:mathdraw
python3 -B perf/core-audit/cases/replay.py after --render
python3 -B perf/core-audit/cases/verify.py target/core-audit/after
sh perf/core-audit/cases/field.sh
python3 -B perf/core-audit/cases/animation.py
python3 -B perf/core-audit/cases/strokes.py
python3 -B perf/core-audit/cases/sheets.py
```

[verify.py](cases/verify.py) 不传目录时核对随报告保存的数据。重做历史对照可在单独检出的 fc55eb7 编译 release，然后设置 `MATHDRAW_DAEMON` 指向该版 daemon，旁边保留同版 CAS worker，用当前脚本执行 `replay.py before --render`。Rust 单独进程探针需要链接相应版本的 release rlib。同一套测试的两端避免共用过期编译产物。原压缩包的 SHA-256 为 `0730b2d8515f066c1d45debcd8e2e0cbb152c58d8dfe546c8ba57cf932581fef`。

### 首次审计的自动验证记录

- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked` 均通过，Rust 279 项通过、0 失败。
- `cabal test mathdraw-test`、`python3 scripts/check_hygiene.py`、`python3 scripts/build_all_demos.py --test` 通过。迁移后再次执行 `--test --animations-only`，并编译 `exe:core-mathdraw-stress`。
- `python3 -B lab/scripts/check_lab.py --all` 通过，包括 60 项 LabSpec、22 个静态目标、实验编译、负例及热重载。
- `python3 -B scripts/check_text_exports.py`、`lab/scripts/check_text_studies.py`、`lab/scripts/check_formula_backends.py --live` 通过。首次 rtex 冷启动出现超时，复测和整套合册再跑均通过。实时组验证 30 次编辑，整页回退平均灰度误差约 9.11/255，门槛为 14。
- `python3 -B scripts/run_stress.py --figure 14 --format svg` 和 `python3 -B scripts/check_stroke_exports.py` 通过。六份极限样张和三份独立样张各只在合册出现一次。
- `python3 -B scripts/package_release.py` 和 `python3 -B scripts/test_release.py` 通过，包含真实临时安装和 CLI 自检。合册和动画产物无需打入运行时发布包。

## 7. 完整动画与多核对照

四份完整版合计 3288 帧。[播放器解码日志](results/decoder.log) 记录每份 MDVA 的逐帧解码结果和 HTML 内嵌字节比对。[文件明细](results/animations.tsv) 另列短样片及 600 帧 Haskell 杯，文件大小按十进制 MB 计算。

| 动画 | 帧数 | fps | 秒 | MDVA / MB | HTML / MB |
| --- | ---: | ---: | ---: | ---: | ---: |
| [Rust 马克杯](../../examples/rust/examples/mug_to_torus/main.rs) | 1200 | 60 | 20 | 3.65 | 4.23 |
| [Haskell 马克杯](../../examples/plain/haskell/mug_to_torus/MugToTorus.hs) | 1200 | 60 | 20 | 23.25 | 26.64 |
| 属数变化 | 600 | 30 | 20 | 8.99 | 10.34 |
| 球面外翻 | 288 | 24 | 12 | 14.71 | 16.88 |

两版马克杯的几何表达、画布及坐标量化设置有差异，文件大小不能用于判断语言本身的效率。Haskell 杯重试后完整导出耗时 568.55 秒，运行期间有其他测试。此前两次执行收到终止信号，未确定信号来源，临时文件均未作为交付物。十二面体 SVG 单独验证 70 个动画元素。浏览器绘制、缩放与播放流畅性仍需人工确认。

### 工作线程与逻辑 CPU

本机 `lscpu` 显示 Intel Core i3-10110U 有 2 个物理核心，每个核心支持 2 个逻辑线程，逻辑 CPU 0 与 2 共用一个核心，1 与 3 共用另一个。三个 Haskell 动画用 [Lab Runner](../../lab/src/MathDraw/Lab/Runner.hs) 按 GHC 的能力数分配帧工作线程，构建脚本当前传入 `+RTS -N2`。daemon 的网格采样及显示变换也能在单帧内并行，帧提交后由写入器顺序写出。仅设 `-N1` 仍允许单帧使用多个逻辑 CPU。Rust 杯使用独立的四帧分批路径。

[对照脚本](cases/parallel.py) 在完整动画及其他测试结束后运行。每轮启动新 daemon，客户端与 daemon 继承相同的 CPU 亲和性。仅计量已编译的属数变化样片进程从启动至退出，包含三组静态 PDF/SVG、12 帧动画与 HTML 封装，不含编译、启动 daemon 及输出校验。每档三次，交错执行。复现需在 Linux 仓库根目录运行以下命令。

```sh
python3 -B scripts/build_all_demos.py --animations-only --filter genus-morph
python3 -B perf/core-audit/cases/parallel.py
```

| 允许的逻辑 CPU | 帧工作线程 | 三次耗时 / 秒 | 中位数 / 秒 | 相对单逻辑 CPU |
| ---: | ---: | --- | ---: | ---: |
| 1 | 1 | 4.0323、3.8123、3.9221 | 3.9221 | 1.00× |
| 4 | 1 | 2.9520、2.7627、2.8220 | 2.8220 | 1.39× |
| 4 | 2 | 2.2332、2.2023、2.1924 | 2.2023 | 1.78× |
| 4 | 4 | 2.0933、2.1039、2.1232 | 2.1039 | 1.86× |

[十二次测量与输出哈希](results/parallel.json) 中 MDVA 和 HTML 各自的 SHA-256 全部一致。放开 CPU 限制后，即使只有一个帧工作线程，导出也有约 1.39 倍加速。在相同的四逻辑 CPU 条件下，从一个工作线程增到四个，吞吐提升到 1.34 倍。从两个增到四个，中位耗时再缩短 4.47%。同一物理核的超线程共享执行资源，单帧内部的并行工作也在使用这些资源，静态导出、顺序写入与封装限制了整体提速。本对照没有拆分各阶段占比，也没有全程采集峰值内存。结果只适用于该短样片，本轮保留两个工作线程的原设置。
