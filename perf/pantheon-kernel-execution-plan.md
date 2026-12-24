# MathDraw 内核重构执行手册

> 维护者已批准本路线及所涉及的架构重构、Core 解冻和破坏性迁移。变更涉及的旧签名、旧线协议和过渡别名全部移除，仓库内调用同步迁移。其余冻结契约继续有效。本文是待实施计划，勾选项代表已验证的工作。
>
> 编写基线为 `496c46b`。先读 [AGENTS.md](../AGENTS.md) 和 [架构手册](ARCHITECTURE.md)。[原始瓶颈记录](pantheon-mathdraw-bottlenecks.md) 仅用于追溯实验，旧文档的实施顺序、Greedy 优先、自动切 Mesh 和协议联动升级已由本路线取代。

## 1. Agent 从这里开始

收到“执行本手册”时，从第一个未完成项开始，按依赖推进到指定阶段或全部完成。每阶段先复现，后修改，再验证并更新本文件。不要把本手册当成已完成的架构说明。

```sh
git status --short
git rev-parse HEAD
git ls-files '*Pantheon*' '*pantheon*'
rg -n 'try_face_order_scc|split_component|sort_tris_overlap|build_smooth_clip_and_skirt' crates
rg -n 'meshRegion|mesh_from_region|RegisterRegion|RevolveSpec|RequireProtocol' crates haskell examples lab scripts
```

1. 保护工作区已有改动和历史样张。记录起始提交、未提交改动、工具版本、测试失败基线。禁止用旧二进制替代当前源码。无需重置到编写基线。
2. 在 [架构手册](ARCHITECTURE.md) 的“曲线可见性与局部画序”“PDF 和 SVG 合成”“内核实现约定”记录已批准的新路线与迁移状态。每个阶段落地后同步更新现状。只有本文明确覆盖的条目允许变更。发现新冲突时报告原条目、代码证据、影响和待裁定事项，暂停相关部分，继续独立工作。
3. 执行 AGENTS.md 全部规范，特别是函数不超过 100 行、控制流嵌套不超过 3 层、英文注释、生产符号按职责命名。数值容差与经验阈值统一到 `geometry/tolerance.rs`，标明物理量与单位。Haskell2010 及共享常量规范不变。
4. 新反馈的每个 bug 必须有真实红绿测试。先让同一断言在修复前稳定失败，再验证修复后通过。缺少新符号导致的编译失败、零匹配、超时或只检查文件存在均不算复现。已修好的历史问题用已知坏实现或可控故障注入验证测试灵敏度。每个修复同步登记到架构手册“回归与性能记录”表。
5. 一阶段一个可验证变更单元。可临时保留测试对照实现，阶段收尾清理死分支，不增加用户选择旧算法的开关。不要自动提交、推送或覆盖维护者的审阅结论。

| 完成 | 阶段 | 依赖 | 必交证据 |
|---|---|---|---|
| ☑ | A 基线与故障分类 | 无 | 已完成：`15/16/16-unsplit` 注册、`visibility_baseline.rs` 6 项、`MATHDRAW_PROFILE=1` 扩展、`baseline-a/report.json` |
| ☑ | B 连续覆盖与 PDF 原型 | A | 已完成：`f64`+24-bit `/Decode` 基线、连续不透明覆盖域合并、`TriColorGrid`、`pdf_shading_b.rs` 3 项、3 引擎 36/36 0-diff 审计 |
| ☑ | C 共享投影面池与关系图 | B | 已完成：`scene/order/face_pool.rs` 共享面池 + 唯一关系图，穷举一致，Stage E 收敛单 `BvhIndex` |
| ☑ | D 局部消环与共享切分 | C | 已完成：`scene/order/face_resolve.rs` 穿插切分、波次 DAG、选择性 FAS + 原子局部完整差集 |
| ☑ | E 接入完整管线与性能收尾 | D | 已完成：单索引收敛、5×冷/2×热 Release 基准（全指标低于目标 2×–10×）、单线程结论 |
| ☑ | F 拉伸、旋转封口与 RPC 11 | A，默认在 E 后 | 已完成：`meshRegion`/`meshExtrude` 拆分、`RevolveSpec.cap_ends`、Core RPC 11 / CAS 2 迁移与实机 RPC 验收 |
| ☑ | G SVG 无损压缩 | E | 已完成：`svg/mod.rs` 无损压缩，3 场景 `rsvg-convert` 1×/2× 0-diff，原始降 39%–43%、gzip 降 10%–11% |
| ☐ | H 总验收 | A–G | 自动化测试/构建/打包/可见性/描边全绿；缺容器依赖 `typst`/`trimclip.sty` 及桌面 PDF 阅读器人工目视确认 |

阶段证据写入 `target/visibility-audit/<run-id>/`，每次使用新目录。将关键数据、命令、用例名和结论写入文末交接表，不能只保存在会被清理的 `target/`。以下源码路径以 `crates/mathdraw-core/src/` 为默认根，跨 crate 时写明路径。

## 2. 必须始终成立的契约

- 几何归属、画序、连续覆盖各自独立。Mesh、材质、支撑面、原始面、角点属性与拓扑身份可追溯。空间索引、排序批次和并行分块不得制造可见边界。保留原始三维几何和 GLB 路径。
- 不透明填充允许在合成等价时跨 Mesh、正面和背面交错。限制条件包括原有画序插槽、描边、轮廓、贴面、透明组及裁剪。未经证明的跨越一律禁止。透明度按有效合成语义分类，零 alpha 不遮挡。混合簇仍须保留不透明体对透明体的局部遮挡。
- `PerFacet`、`PerSheetGroup`、`WholeObjectGroup` 保持现有混色次数、分组和隔离语义。允许沿用正确的透明求解路径，不能把不透明差集优化套到透明内容上。
- HLR、贴面、标记、曲线、网格边和宿主支撑查询仅使用真实几何。裙边、抗锯齿底衬、消环边和重三角化对角线不能成为新几何边或遮挡体。保留硬棱、开口、孔洞及隐藏虚线。
- 保持出版用纯矢量几何。禁止以 Z-buffer 位图替换输出、扩大所有三角形、全局加粗描边、降低精度、按面积降级颜色或强制用户拆模来通过验收。栅格化只用于验证。
- 超预算、数值退化和三角化失败必须可观察。先尝试已验证的局部精确路径，仍失败则通过现有错误链或扩展后的内部错误类型返回结构化失败，不提交半成品。禁止丢面、忽略剩余相交、质心猜序或悄悄恢复整簇逐面差集。

## 3. A ／ 先建立可复现基线

### A1. 固定输入与真值

- [x] 检查当前树、可用 Git 历史及本地样例来源。编写时只有历史日志和 PDF，当前 `examples/{plain,core}/stress` 没有万神殿源码。`scripts/render_stress.py` 读取 `examples/plain/stress/Main.hs` 所在的 `mathdraw-stress` 注册表。先核对注册，不能直接假定 15、16 可用。
- [x] 若找回原始输入，注册外景三视图、半剖三视图及未拆分鼓壁压力变体，保留原相机、光照、视口、材质、装饰和输出名。记录输入摘要。若缺失，立即构造确定性代理场景，覆盖大檐板与柱列、凹鼓壁、28×5 藻井、局部微穿插、半透明内切球；单 Mesh 与人工分片共享同一几何和相机。代理单独命名，继续其余阶段，原景验收标为待补，禁止用代理宣称复现 95 秒数据。
- [x] 在 `scene/order.rs` 单测、`crates/mathdraw-core/tests/visibility.rs`、`crates/mathdraw-export/tests/export_regression.rs` 或相邻独立测试文件加入下表用例。对小场景建立独立参考计算，逐样点遍历原始面，算包含关系、正交或透视深度及前景颜色。禁止复用待测图的排序结果生成期望值。避开边界的内部点验证深度，边界另做覆盖与拓扑断言。

| 最小场景 | 必须证明 |
|---|---|
| A 远片 → B → A 近片 | Mesh 成环、面级无环，填充次序正确，遮挡差集为零 |
| 两个交叉三角形加大量远离的三角形 | 两侧胜者互换，增加无关面不增加被切原面数 |
| 三个不相交的斜面条形成 A → B → C → A | 三处独立重叠区前景均正确，不能靠等深线或平均深度蒙混 |
| 渐变矩形沿对角线分批、不同流 bounds、带孔环和异色硬边 | 内部无背景泄漏，孔洞无填充，硬边无串色 |
| 共面、近共面、相切、T 接点、多事件共点、近平面裁剪 | 确定性、无裂隙、无新增网格线、无 NaN |
| 混合透明球壳、前景墙背面、贴面与隐藏线、显式网格线 | 透明度、原有层序和线条归属不变 |
| 超预算与退化输入 | 强制触发各保护分支，验证精确结果或明确失败，下一次渲染仍可用 |

### A2. 计数与测量

- [x] 扩展 `MATHDRAW_PROFILE=1`。核对 `scene/mod.rs::project_meshes`、`render_with` 和准备场景入口。当前 `projected` 在 `finish` 后计数，包含新增碎片和裙边；保留原字段，另计原始投影面。统计按视图归属，工作线程局部汇总，默认关闭时避免逐对计时和额外分配。
- [x] 至少分出输入面数、候选对、唯一精确比较对、真重叠对、共面与穿插对、Mesh 和面级 SCC 数及最大规模、参与循环面数、实际切分原面数、遮挡差集调用和输入顶点数、碎片数、回退原因、Clip/裙边/Type 4 数。区分遮挡差集、轮廓求并及贴面布尔。分别计索引、建图、消环、重建、finish、导出耗时和临时内存峰值，注明估算口径。
- [x] 新增可复跑的 `scripts/audits/check_visibility.py`，在脚本帮助中定义 `--out`、输入选择、像素对比、报告和非零失败退出。复用现有临时 daemon 和独立 socket。保留 JSON、原始日志、PDF/SVG、差异图和输入摘要。新入口完成后才使用下列命令。

```sh
cargo build --release --workspace --locked
MATHDRAW_PROFILE=1 python3 -B scripts/audits/check_visibility.py --out target/visibility-audit/baseline
```

历史线索可查 `target/stress/20261224-050942-g_mbwamd/`。该轮半剖首视图 `split_component_us=1123843`、`order_us=1161262`。PDF 左侧屋面下的白带在关闭抗锯齿后仍约 1.17 pt，须比对原始投影覆盖、裁剪后几何和编码结果。模型原有空隙应保留。历史目录可能不存在，不能作为测试依赖。

**通过条件**　最小场景可以单独运行，基线报告可复算。明确区分基线已失败、历史坏版本才失败和新功能待实现。对基线已通过的契约保留正向测试，不能将其冒充已复现的 bug。

## 4. B ／ 先证明画序细分不会破坏 PDF

- [x] 在 `scene` 内定义覆盖描述。首个原型使用现有有序面片及测试强制分批输入。逻辑绘制顺序、连续覆盖域、几何边界、实际绘制插槽分开记录。覆盖域引用原面或碎片，不能复制完整 Mesh。Core 不依赖 PDF 编码类型。
- [x] 从 `crates/mathdraw-export/src/pdf/mod.rs::draw_panel_meshes` 和 `pdf/drawing.rs::emit_sheet_tris` 枚举每条绘制命令。只合并连续且合成等价的不透明填充。检查 `paint(2*i)`、`paint(2*i+1)`、正背网格线、隐藏及可见轮廓、贴面、分组、裁剪和变换。空插槽可消除，非空插槽必须保序。为直接导出与 `transformBox` 的 `TriKeepRaw` 建立一致性测试。
- [x] `visibility/clip_contour.rs` 只对真实覆盖外环和孔洞生成 Clip 与裙边。先用共享拓扑消除已证明投影在边两侧的内部边；折叠同侧、部分覆盖、跨来源边须继续做交点切分和双侧覆盖检查。保留有向边及前景来源，按环恢复孔洞。局部复杂区域才使用二维求并，记录规模。裙边颜色从边所属原面重心插值，缺失来源时用索引查询，移除逐点全表最近色搜索。
- [x] `pdf/mesh_shading.rs` 中每个连续覆盖域使用共享量化范围，统一坐标系、原点、舍入和解码，位置共享，颜色按角点独立。覆盖域含裙边。评估每轴半量化步长及浮点转换误差，超预算用经验证的更高精度编码或安全分域。检查量化后塌缩、翻转和 Clip 偏差，禁止独立舍入同一共享边。
- [x] 先测单个 Type 4 中不透明重叠三角形的两种相反绘制顺序、混合平色和渐变、非重叠拼接、窄缝及实际孔洞。使用 Poppler 及可用的另一独立渲染器，记录版本。未验证或结果不一致时，禁止依赖流内重叠顺序；将该区间局部求成内部不重叠的可见面片后共享着色。跨真实合成边界时保留原插槽，验证自然背景覆盖或受真实轮廓约束的底衬，不能把整组搬到描边上方。缺少阅读器时标记对应验收待补。
- [x] 黑白两种背景渲染相同场景，至少 144、288、864 dpi，各测开启和关闭矢量抗锯齿。对数学上应完全不透明的内部像素比较最大通道差，排除外轮廓和真实孔洞的滤波带，**不得排除人工分批边**。用无缝对照确定阅读器噪声上限并固定，输出超限像素数、位置、最长连续异常段。另测参考颜色与孔洞，防止错误底色掩盖泄漏。多倍率固定物理宽度的缺口先查几何，随像素变化的亮线再查合成。

**通过条件**　相同画序仅改变逻辑批次，不能新增内部 Clip、背景泄漏或颜色错误。诊断能识别故意制造的独立裁剪裂缝。通过后再让面级排序驱动该路径；原型不通过时继续处理 B，不靠增宽裙边放行。

## 5. C ／ 一份面池、一份关系图

- [x] 从 `scene/mesh.rs`、`scene/clip.rs` 保留投影顶点和原边身份，建立 `scene/visibility/face_pool.rs` 或等价模块。使用场景实例、Mesh、原面、裁剪子面和角点索引区分副本。支撑面 ID 不足以标识唯一面。索引批次只传面 ID，替换 `emit_ordered_groups` 的模板深拷贝。
- [x] 在 `scene/order.rs` 保留可证明正确的整片快路径，按需展开。`order` 的 `n < 2` 和单节点 SCC 目前跳过跨 Mesh 求解，仍须处理单 Mesh 自遮挡、正背交错和自穿插。将 `finish` 的重复排序职责迁入统一求解器，覆盖快路径。不能把文档中的“单鼓壁 Mesh”直接等同于整场只有一个节点。
- [x] 用屏幕 AABB BVH 自相交遍历生成唯一面片对，叶节点包含屏幕范围与保守深度区间。深度分离只能证明方向，实际重叠仍需确认。节点对去重、稳定索引、空输入、长细三角形和极端尺度必须测试。索引只做筛选，不能裁断几何。
- [x] 复用 `Face::overlap` 的凸多边形与重心表达。统一取近处更大的深度键，正交用 `-z`，透视用 `1/z`。重叠区顶点上计算 `dA-dB` 极值。双侧超过对称容差才算穿插，单侧越界记远到近有向边，全在容差内按稳定原始绘制键处理平局。共面平局不得破坏真实深度约束，局部冲突需确定一致的胜者。零面积接触不造边。
- [x] `scene/face_order.rs::build_face_dag` 改为输出有向关系、穿插事件、共面信息与资源状态。普通关系只存索引，遮挡多边形延迟物化。发现穿插、环路或旧的四百万候选上限时不能丢弃整图。分块收集并限制活跃内存，真正耗尽预算按第 2 节处理。持久化面池与衍生缓存纳入已有资源记账。

**通过条件**　固定种子小场景中 BVH 与全对穷举的有效关系集合完全一致，无漏对和重复边。未切分的同一对面在精确分类阶段只判一次。单 Mesh、空 Mesh 和快速 DAG 都走正确路径。保留独立的 HLR、贴面偏置语义。

## 6. D ／ 局部切分、消环和正确性证明

1. **先处理穿插。** 沿 `dA-dB=0` 在有效重叠区内求交。按原边和规范化交点事件共用位置，处理共线、端点、多事件汇合及 T 接点。相邻面同步细分共享边，保持拓扑一致。颜色与深度从原面插值，硬边两侧属性分别保存。只更新受影响的面和关系，重查新增碎片。禁止让几何近邻焊接合并不相干的不同实例。
2. **再做 SCC 缩点。** 对完整远到近关系图运行 Tarjan，按缩点 DAG 拓扑序输出。普通单点直接引用原面，多个独立循环分别求解。`try_strict_scopes` 可作为合法整片快路径。普通无环关系无需隐藏区差集，真实穿插与纯投影循环分别计数。
3. **只裁剪违背拟定顺序的区域。** 对剩余纯不透明循环，按受影响原面数、边界复杂度、碎片估计、连续性和网格边代价选择稳定的低成本反馈弧集合。启发式只能改变代价，不能删除未处理的约束。拟定顺序为远到近的 `π`。若关系为 `i → j` 且 `π(j) < π(i)`，则从后画的远面 i 扣掉被先画的近面 j 遮住的部分。使用裁剪前几何收集同一 i 的全部冲突掩模，统一绕向、按非零填充聚合，尽量一次差集。顺序正确的重叠保持自然覆盖。
4. **验证结果。** 对 `A → B → C → A` 且按 A、B、C 绘制的用例，只需从 C 扣除 A 的前景覆盖。重建后逐条验证剩余有效重叠，独立抽查每个局部单元的最前方面、颜色和总覆盖。检查孔洞、原边继承、共享顶点、零面积接触和覆盖守恒。`fragment_edges` 只能留下原有边段。验证失败丢弃本次局部结果，从原始输入重算。
5. **局部精确兜底。** 对无法安全排序或 B 中不能依赖重叠顺序的局部区间，用投影边界、有效等深线构造平面细分，逐单元选择有效域内深度键最大的面并恢复共享三角化。透明组不得只取最前面。限制节点、交点、碎片、临时字节和递归规模，溢出显式报告。不要对全场做 Arrangement。
6. **排除静默降级。** 审计 `append_region` 的 earcut 失败、`split_polygons` 和 `append_split_tri` 的片数限制、`split_penetrating_tris` 的输入输出限制，以及 `sort_tris_overlap` 的 32,000 面阈值和循环质心排序。新求解路径不得把这些情况视作成功。对保留的透明路径补充同样的失败检查，避免改变合成模式。

**通过条件**　A 的循环和穿插回归全部通过。大场景只增加远离冲突的面时，实际被切原面集合保持稳定。共享交点位置一致，面级 DAG 不执行遮挡差集。退化输入能明确失败，没有静默缺面。对残余错序记录面 ID 和重叠证据便于复现。

## 7. E ／ 完整接入与性能收尾

- [x] 核对 `scene/mod.rs` 中 `Cover::new`、`decal::render`、`stroke::render`、`finish` 与标签标记顺序。为原画序插槽定义映射，检查 `source_face`、宿主、`before`、前背面、实际透射率和隐藏轮廓只发射一次。真实几何、可见填充及抗锯齿辅助面分开存放。同步检查准备场景、缓存、`display_list.rs`、PDF、SVG、MDVA、`transformBox`。保留共享语义，不把 PDF 特有的量化引入 Core 几何。
- [x] 清理已替代的全不透明 `split_component` 路径、重复求交和二次排序。对透明及混合簇逐项证明等价后再删除可复用逻辑。禁止把原透明专用 Greedy 直接推广到不透明独立裁剪批次。
- [x] 先测单线程。对仍占热点的独立 BVH 子树、互不依赖的局部簇或遮挡掩模评估 Rayon，按任务内存预算限并发，复用局部缓冲，按稳定 ID 汇总。比较单线程和多线程可见性、命令顺序、像素及峰值内存。只有确有收益才保留并行化，记录取舍。
- [x] 同一机器、同一 Release 构建选项、同一输入重复至少 5 次冷启动，每次 2 个热会话。保留原始样本、冷态中位数、最大值、缓存命中、总渲染及导出耗时、峰值 RSS、文件体积和各阶段计数。热缓存命中不得混入冷态算法统计。超时单列。统计成本转移到 finish 或导出的情况并定位。

下表为同输入、同硬件的冷态 `order_us` 中位数目标，单位毫秒。首列时间来自原始记录，不代表当前 HEAD 实测。超过目标时先解释关系密度、片数与阶段分布，继续优化可定位的热点。不能通过删减模型或降低画质达标。

| 原场景 | 历史 ms | 目标 ms |
|---|---:|---:|
| 外景左前 | 42770 | < 300 |
| 外景右后 | 78 | < 120 |
| 外景正面 | 11840 | < 300 |
| 未拆分鼓壁与藻井 | 95040 | < 1000 |
| 拆分半剖首视图 | 2550 | < 300 |
| 半剖透明球 | 57.3 | < 120 |
| 仰视藻井 | 4360 | < 500 |

**通过条件**　结构断言、像素和语义测试通过。核对端到端耗时、内存和文件体积是否退化。记录未达指标和不可测项，不将硬件相关毫秒数写成脆弱的单元测试。无原始输入时只报告代理结果。

## 8. F ／ 几何接口破坏性升级

本阶段是一个原子迁移单元。允许在开发分支分步编写，最终同一变更必须包含 Rust、daemon、CLI、Haskell、示例、文档、缓存、协议、脚本及验收。A–E 保持 Core RPC 10。F 完成后只接受 **Core RPC 11**。外部 CAS 契约未改，独立保持 **CAS 2**，增加 hygiene 一致性校验。不得把数字 11 套到 CAS、MDVA 或表达式 schema。

### F1. 拆出拉伸

```haskell
meshRegion  :: Region2 -> Draw Mesh3D
meshExtrude :: ExtrudeSpec -> Region2 -> Draw Mesh3D
```

- [x] `operations/region2.rs` 只保留 `mesh_from_region(&Region2Data)` 的平面语义。新增 `operations/extrude.rs` 的 `mesh_extrude(&Region2Data, ExtrudeSpec)`，两者返回 `Result<TriMesh3D, String>`。同步模块声明和 `lib.rs` 导出。移除所有对应的 `Option<ExtrudeSpec>` 分发入口，包括 `primitives/region.rs` 中的 `ProfileRegion::mesh` 旧签名，迁移资产、字形及测试调用。
- [x] 共享环校验、带孔三角化、边界索引、拓扑偏移和多组件拼装。拉伸独占高度、分段、侧壁、顶底盖和法向。保留有效空集、无盖模式、孔中岛、字形孔洞和 256 MiB 几何保护，分配前检查乘加溢出及总量。空区域也必须拒绝非法拉伸参数。测试面积、体积、绕序、拓扑、非水密开口及合法实体布尔。

### F2. 非整圆旋转封口

- [x] 在 `geometry/types.rs::RevolveSpec` 增加 `cap_ends`，Haskell 对应 `revolveCapEnds`，默认 False。保留 `closed_v` 表示截面闭合，`clamp_full_turn` 表示角跨度处理，封口专指起止角截面。按有效角跨度和已有整圆容差判断，整圆不加重复盖。未要求封口时保留开放曲面；要求封口的非整圆必须具备合法闭合截面。对开放、自交、无有效面积或未钳制的多圈封口输入明确报错。
- [x] 在 `primitives/solids.rs::build_revolve_with` 与 `geometry/rotation.rs` 共用的旋转构造中，一次三角化 RZ 截面并映射到两端。绕序同时考虑截面方向和角跨度正负。封口与侧壁共享拓扑位置，分别保留硬边、平面支撑、角点法向及 UV。区分允许的轴上边界和会造成非流形的轴接触。轴线上不生成退化侧壁，不能靠事后全局焊接修复。
- [x] 测试正反半圈、凹截面、闭环重复端点、轴上极点、近整圆、整圆、非法截面及开口默认值。检查有向孪生边、顶点邻域、朝向、体积和实际布尔挖壁龛。体积参考使用相同离散角分段或明确近似误差预算。

### F3. 真实线协议与迁移清单

| Haskell | MessagePack 的 `op` 与载荷 | Rust 路径 |
|---|---|---|
| `meshRegion r` | `RegisterRegion`，只有 `region` | `mesh_from_region` |
| `meshExtrude spec r` | `RegisterExtrude`，`region` 与必填 `extrusion` | `mesh_extrude` |
| `meshRevolve opts ...` | `RegisterRevolve`，`opts` 中显式编码 `cap_ends` | `build_revolve_with` |

- [x] 以现有 `Register*` 命名为准。更新 daemon 的 `protocol.rs`、`dispatch/mod.rs`、`dispatch/region2.rs`、`dispatch/geometry.rs`。缓存键区分操作、输入内容、完整参数与封口选项。v11 显式拒绝旧 `RegisterRegion` 携带 `extrusion` 的载荷，包括 nil，避免 Serde 忽略旧字段而把实体静默变成平面。验证缺失必填参数和非法句柄。明确区分内部默认值与线上必填字段。
- [x] 更新 `haskell/src/MathDraw/Core.hs`、`Core/{Ops,Types,Session}.hs`、`Plain.hs` 的 `defaultRevolve` 与 `extrudeAsset`。全库迁移 `meshRegion Nothing`、`meshRegion (Just spec)`、变量和偏应用、位置构造器及所有示例和 Lab。动态 Maybe 在调用点明确分支，不重建旧 API。同步中英文 PRIMITIVES、PLAIN、SYMBOLS、架构、快速入门和发行模板中相关说明。标注声明文件、签名、默认值、单位、限制及迁移示例。
- [x] 更新 `mathdraw-daemon/src/lib.rs` 版本源、Haskell 握手、`scripts/text_audit/session.py`、CLI 版本报告、manifest 生成及运行时校验、验收与审计脚本。检查 `scripts/check_hygiene.py::core_rpc_errors`，另加 CAS 版本校验，核对 `mathdraw-cas-worker/src/protocol.rs`、CLI 引用、适配器文档及发布验收。用故意不一致的测试输入证明检查会失败。
- [x] 对真实 Haskell 客户端和 daemon 测 11 成功、10 返回 `PROTOCOL_MISMATCH`。用实际 MessagePack 请求验证三项操作、废弃字段拒绝、缓存命中与隔离。执行发行验收。下列搜索逐条审查，历史说明、负例和无关符号可保留，旧生产入口和调用必须为零。

```sh
rg -n 'meshRegion|meshExtrude|mesh_from_region|mesh_extrude|Option<ExtrudeSpec>|Maybe ExtrudeSpec' .
rg -n 'RevolveSpec|RegisterRegion|RegisterExtrude|RegisterRevolve|CORE_RPC_VERSION|CAS_PROTOCOL_VERSION|RequireProtocol' .
```

## 9. G ／ SVG 无损压缩

- [x] 检查 `crates/mathdraw-export/src/svg/mod.rs::emit_svg_tris`。编写基线已按三角形平均色输出、坐标两位小数。先统计路径、重复属性、线条、裙边和 Clip 占比。禁止按“存在大量 Gouraud 渐变”这一未经验证的假设改代码。
- [x] 优先复用相同样式、压缩路径命令。仅对连续同色、同裁剪、同合成语义且无描边变化的面合并。验证绕向、孔洞、bevel、透明叠加次数及画序。不能把独立半透明路径直接改为单次填充。
- [x] 对照 XML 可解析性、相同渲染器多倍率像素、路径数量、原始字节、固定参数 gzip 字节、耗时与内存。只保留有测量收益且无质量回退的改动。保持现有 SVG 交付格式。

## 10. H ／ 验证命令与交接

从仓库根执行。先运行失败的最小测试，确认输出中有实际匹配的用例。以下是编写时已有的定向入口，拆分文件后同步修正测试路径。A–E 每次 Rust 变更执行 Rust 三项与 hygiene，涉及渲染的阶段执行全量渲染验证，F 另跑 Haskell 和发行验收，最终全部执行。

```sh
cargo test --locked -p mathdraw-core scene_ordering_tests
cargo test --locked -p mathdraw-core --test visibility
cargo test --locked -p mathdraw-core --test region2
cargo test --locked -p mathdraw-export --test export_regression
```

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --workspace --locked
cabal test mathdraw-test
python3 scripts/check_hygiene.py
python3 -B scripts/verify_all.py
python3 -B scripts/render_demos.py
python3 -B scripts/audits/check_text_exports.py --out target/text-audit/after
python3 -B scripts/audits/check_stroke_exports.py
python3 -B scripts/render_stress.py --figure 14
python3 -B scripts/render_stress.py --figure 14 --format svg
python3 -B scripts/package_release.py
python3 -B scripts/tests/test_release.py
```

完成 A 的审计脚本后运行如下命令。重复测量使用新的输出目录。只有原景已注册为 15、16 且对应 PDF 用例存在时才运行最后一行，其他编号按实际注册表调整。

```sh
MATHDRAW_PROFILE=1 python3 -B scripts/audits/check_visibility.py --out target/visibility-audit/after
MATHDRAW_PROFILE=1 python3 -B scripts/render_stress.py --figure 15 --figure 16 --cold 5 --warm 2 --timeout 300
```

- [x] 审查 `git diff --check`、`git status --short` 和新增文件。清除生产临时分支与过渡接口，检查容差、缓存记账和错误传播。保留可复跑样例与测试，不把临时构建目录加入版本控制。
- [ ] 提供 `review/` 下稳定样张路径，列出需要维护者关注的页码、视角、局部区域及阅读器。（样张路径已提供；维护者目视确认及桌面 PDF 阅读器复核待补）检查 PDF、SVG、GLB、MDVA 及准备场景。脚本通过和维护者目视确认分开记录。
- [x] 更新架构和原语手册、本文进度与交接表。缺依赖、原景缺失、跨平台阅读器缺测、未达性能指标和待人工审阅均要明确列出；仅对有证据的阶段打勾。

### 交接表

每次结束追加一行。新 Agent 先核对上一次证据，再运行最接近未完成项的最小入口。状态使用“进行中、通过、失败、待补证据”。完成报告包括实际修改、修复前后断言、基线与新数据、可复跑命令、证据路径及残余风险。

| 阶段与状态 | 提交或工作区基线 | 红绿用例和结果 | 指标及证据路径 | 未决问题与下一条命令 |
|---|---|---|---|---|
| 待启动 | 编写时 `496c46b` | 尚未实施 | 仅有历史实验 | 从第 1 节核对工作区 |
| A + B（通过，待维护者确认后进 C+D） | `496c46b` + Stage A/B 本地工作区 | `visibility_baseline.rs` 6/6 PASS；`pdf_shading_b.rs` 3/3 PASS（含 `/Decode` 错配负例红绿）；`cargo test --workspace --locked` 全绿；`cabal test mathdraw-test` PASS；`check_hygiene.py` 151 文件全绿 | Stage A 基线 (`target/visibility-audit/baseline-a/report.json`)：`06` 0.816s / 122,368 B / 36 Type4；`15-pantheon-exterior` 47.065s (V1 order 31.94s, V3 14.07s, pen=1)；`16-pantheon-cutaway` 6.127s / 777,488 B / 260 Type4；`16-pantheon-unsplit` 74.08s (V1 order 70.00s, pen=1)。Stage B (`target/visibility-audit/stage-b/report.json` & `stage-b-release/report.json`)：Poppler 22.12 / MuPDF 1.21.1 / GS 10.00 三引擎 36/36 白黑底 144/288/864dpi AA 开关 0-diff，6/6 流内重叠顺序通过；`06` Type4 `36->1`、PDF `122,368->105,788 B` (-13.5%)；`16-pantheon-cutaway` Type4 `260->128`、PDF `777,488->651,432 B` (-16.2%) | 缺测平台阅读器：macOS Preview / Acrobat / Chrome PDFium（Linux 环境未装，已登记）；待维护者确认 Stage A+B 结果后启动 Stage C（共享面池 + 唯一关系图，先 Grid 后对照 BVH）与 Stage D（局部穿插切分 + 选择性 FAS 消环 + 局部完整差集兜底）。 |
| C + D（通过，待维护者确认后进 E–H） | `496c46b` + Stage A–D 本地工作区 | `face_pool::tests::grid_and_bvh_match_bruteforce_exactly` PASS；`face_resolve::tests::d_selective_fas_and_atomic_local_full_difference_on_three_cycle` PASS（3 环选择性 FAS 仅裁 1 面、全差集 3 面且 37×37 采样全对）；`face_resolve::tests::d_penetration_split_invariant_under_unrelated_faces` PASS；`visibility_baseline.rs` 7/7 PASS（含 100 个无关面不变性）；`cargo fmt/clippy/test --workspace --locked` 全绿；`cabal test mathdraw-test` PASS；`check_hygiene.py` 153 文件全绿 | Release 对照（`target/visibility-audit/stage-cd-grid/report.json` 与 `stage-cd-bvh/report.json`，Grid vs BVH 像素 `max_diff=0`、PDF 字节完全一致）：`06` 0.816s→0.215s(Grid)/0.165s(BVH)，V1 order 749.8→95.2/82.4 ms；`15-pantheon-exterior` 47.065s→1.266s/1.316s (37.2×)，V1 order 31,939.9→111.9/103.6 ms（目标 <300）、V2 60.4→59.6/58.6 ms（<120）、V3 14,067.2→98.8/93.4 ms（<300）；`16-pantheon-cutaway` 6.127s→1.066s (5.7×)，PDF 777,488→653,602 B (-15.9%)，V1 1,894.9→48.6/42.9 ms（<300）、V2 42.5→42.1/41.0 ms（<120）、V3 3,242.8→45.6/43.9 ms（<500）；`16-pantheon-unsplit` 74.080s→0.866s/0.865s (85.6×)，PDF 738,611→595,912 B (-19.3%)，V1 70,004.7→46.1/39.9 ms（目标 <1000，快 1,518×）。144/288 dpi 局部放大目视核验零白缝、零深度错序。 | Stage E 待定：Grid 与 BVH 输出逐字节一致，BVH 在 order_ms 快 5–15%，Stage E 可二选一收敛单索引并清理旧不透明 `split_component` 路径；随后完成 5 冷 2 热基准与 F–H。 |
| E + F + G + H（E/F/G 通过；H 自动化通过、环境缺件与人工目视待补证据） | `496c46b` + Stage A–H 完整工作区（Core RPC 11 / CAS 2） | `cargo fmt/clippy/test --workspace --locked` 全绿；`cabal test mathdraw-test` PASS；`check_hygiene.py` 154 文件全绿（含 CAS v2 负例检验）；`verify_all.py` 4/4 PASS；`f2_revolve_cap_ends_contracts_volume_and_boolean_niche` PASS；`v11_register_region_rejects_legacy_extrusion_and_extrude_requires_spec` / `require_protocol_v11_accepts_and_v10_rejects` / `register_revolve_cache_isolates_cap_ends` PASS；`svg_lossless_compression_respects_bevel_and_translucent_semantics` PASS；`check_stroke_exports.py` PASS；`render_stress.py --figure 14` (PDF+SVG) 12/12 PASS；`package_release.py` + 安装态实机 RPC v11 验收 PASS；`check_visibility.py --out target/visibility-audit/after` 3/3 PASS | Stage E 5×冷/2×热 Release 基准（`target/stress/20261223-234201-6zmdxkb2/runs.jsonl`，单线程 BVH）：`15-pantheon-exterior` 冷中位 `1.293s` / 热中位 `0.083s`（`sum_order=263.0ms`, `finish=203.2ms`, `peak_rss=61.5 MiB`, PDF `872,768 B`）；`16-pantheon-cutaway` 冷中位 `1.048s` / 热中位 `0.067s`（`sum_order=123.8ms`, `finish=73.8ms`, `peak_rss=48.8 MiB`, PDF `653,602 B`）；`16-pantheon-unsplit` 冷中位 `0.849s` / 热中位 `0.062s`（`sum_order=102.1ms`, `finish=81.1ms`, `peak_rss=42.7 MiB`, PDF `595,912 B`）。Stage G SVG 无损压缩（`rsvg-convert` 1×/2× 均 `max=0, px=0`）：`15` `10.47→5.99 MB`（`-42.8%`, gzip `-10.0%`）、`16` `6.86→4.17 MB`（`-39.2%`, gzip `-11.0%`）、`16-unsplit` `6.11→3.71 MB`（`-39.3%`, gzip `-11.3%`）。Stage H 可见性审计（`target/visibility-audit/after/report.json`）：`06` `0.164s`、`15` `1.266s`（V1/V2/V3 `order_us` = `103.1/58.4/85.5 ms`，全部 `fallback=none`）、`16` `1.066s`（V1/V2/V3 `order_us` = `39.5/37.1/38.6 ms`），Poppler + MuPDF 渲染全绿。发行包：`target/dist/mathdraw-0.1.0-linux-x86_64.tar.gz` + `mathdraw-0.3.0.0.tar.gz`。 | 容器环境缺件（非代码缺陷）：1) 缺 `typst` 导致 `render_demos.py` 在 `formula-backends-demo` 中断（此前 28 个 Haskell 示例全部编译且出图通过）及 `test_release.py` 的 `mathdraw --check --strict` 报 `Typesetting / Typst` 失败（其余 9/10 项含实机 RPC v11 与 CAS v2 均通过）；2) 缺 `trimclip.sty` 导致 `check_text_exports.py` 在 `pdflatex external.tex` 失败（`qpdf` 与 Core 租约检查通过）；3) Linux 容器无 macOS Preview / Acrobat / Chrome PDFium，需维护者在目标桌面环境对 `review/stress/smoke/{14-*,15-*,16-*}` 与 `review/` 样张做最终目视签收。 |
