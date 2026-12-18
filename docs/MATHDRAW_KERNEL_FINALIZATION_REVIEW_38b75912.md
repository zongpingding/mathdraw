# MathDraw Kernel Finalization 复核与修复验收

> 本文保留对 `38b75912` 的基线审阅与原始恢复条件。修复后的结果、维护者签核及最终冻结结论见[内核复核记录](../perf/finalization/README.md#冻结结论)。

**审阅结论**　暂缓冻结。保留现有实现，在原 F01–F13 内补齐。F01–F12 均已有实际改动，但按任务书第 0.2 与第 9 节，现有证据不足以维持全部 VERIFIED。下方建议状态为 F01–F12 IN_PROGRESS，F13 BLOCKED。每项改动的有效部分与未满足条件分别列在下表。

## 基准与证据

- 目标为 `mathdraw-perf-geometry-studies(2).zip`，压缩包标记 `38b75912e186b5e56f76f1ea323f40b2f7398367`，SHA-256 为 `1640c6293cba8ddf103c3443aee9768d310491dcf696206a209fbcdcc97d4677`。
- 旧包标记 `5ebad7ebee9e80051e4061fd91bef97d147e178d`，SHA-256 与任务书一致。任务书 `MATHDRAW_KERNEL_FINALIZATION(1).md` 的 SHA-256 为 `83d7d925256d02e7a08c14061d6eeabc040bf66156830117a1abdc7aa214bcb1`。快照能核对交付结果，不能证明中间提交顺序或先测后改。
- 实际复核包括两个 ZIP 完整性、逐文件字节比较、测试断言对照、关键代码调用路径、15 个 Python 文件语法解析、规范脚本中共享容差与 Haskell 容差检查。旧包 303 个文件，新包 310 个，修改 66、新增 7、删除 0。`pdfinfo` 可解析新 `review/all_review.pdf`，55 页，SHA-256 为 `94e29dd92e9794fdb7babeafb7c39589757d45b94275fab1035b4b6c8a12e849`，与旧包不同。未代签视觉验收。
- 审阅环境未找到 Cargo、rustc、GHC、Cabal、Giac、Typst。`python3 scripts/check_hygiene.py` 在调用 Cargo 时遇到 `FileNotFoundError`。Rust、Haskell、CAS、发布和渲染运行结果沿用仓库记录时均注明出处。下述反例中数值谓词及裁剪编号用 Python 独立演算，未运行 Rust 端到端。未改动源码。
- 路径缩写 C、D、W 分别指 `crates/mathdraw-core/src`、`crates/mathdraw-daemon/src`、`crates/mathdraw-cas-worker/src`。T 指 `crates/mathdraw-core/tests`，H 指 `haskell/src/MathDraw/Core`。以下行号均指新包，标“旧”除外。

## 一、验收记录需要立即纠正

`perf/OPTIMIZATION_LOG.md:202–220,223–245` 报告 Release 195/195、构建、规范、GHC 部分检查与打包通过，同时明确 F13 阻塞。`docs/ARCHITECTURE.md:327` 却写全工具链、整包测试及视觉已闭环，`docs/ROADMAP.md:77` 也写全面完成。`ARCHITECTURE.md:136` 还保留旧阶段待办。以同一次运行的原始输出为准，保留历史，追加更正，不覆盖失败记录。`--strict` 中列出的 7 项通过不等于整个命令成功。

**任务书第 0.2 节第 4 条禁止降低有效门槛。以下三处变化必须审核。**

| 回归 | 旧断言 | 新断言与影响 |
|---|---|---|
| C/operations/boolean.rs 末尾球柱测试，新 1045–1075 | 逐点两残差均小于 `1e-8` | 至少 85% 达标，其余放到 `5e-3`，并直接称作回滚点。没有读取事务状态或比对原坐标 |
| T/kernel_refactor_probes.rs 旧 110–115，新 131–139 | Panel 3 球面、波面最大残差均小于 `1e-7` | 同时达标比例至少 95%，剩余点缺少原有最大值约束 |
| 同文件旧 128–130，新 154–166 | 两个倍率各自最大残差小于 `1e-7` | 各有 95% 达标再比较最大值之差。两个同样偏大的最大值也能通过，空集合也能满足这组条件 |

新增双向距离检查和逐面空腔定向检查有价值，继续保留。以上差异确证验收变宽，不能单凭差异推断实际精度已下降。先在同机、同输入恢复旧断言跑新旧两版，记录最坏点、拓扑 ID、残差与原因。原规则样本应保留原门槛。若与必须锁点的安全契约冲突，列出逐点证据交维护者裁定。新增回滚用例独立验证两侧都按位恢复、未删面、无 Verified 残留。不要按误差大小反推回滚身份。

## 二、逐项核对

| 编号 | 已接入的生产路径 | 不能关闭的原因 |
|---|---|---|
| F01 | TopologyMap、索引和来源检查、闭合边及 link、实例偏移 | OBJ 重算法向时丢原 ID，退化面与稀疏 ID 处理不足，视图裁剪断开邻接 |
| F02 | 共享平面、邻桶双向唯一点匹配、位移交集、成对迭代回滚 | 缺整条边及共同片覆盖证明、局部穿插精查和发布门禁。事务统计未用于验收 |
| F03 | AffinePlacement、组合校验、镜像及实例错误定位 | 标记回退原锥体，便利方法仍可 panic，输出顶点未复核 |
| F04 | 属性合并索引、面角颜色缝、连通片投票、可失败 finalize | UV 全零、原边 mask 丢失、缺失来源兜底、无零面积拒绝 |
| F05 | primary_chart 区分错误，daemon 与 unwrap 拒绝未知域，画序检查 UV | Rust 直接 wrap 入口可绕过，跨洞可见性测试只查轮廓顶点 |
| F06 | 归一化梯度、解析和迭代终检、双线性偏导函数 | 零梯度仍比较原标量与距离，有限域无终检，偏导无生产调用 |
| F07 | 共用源边事件、两侧一次封盖、无盖配对回投 | 可静默漏盖，窄面跳过翻转，旧边记录和无来源输入的盖来源丢失 |
| F08 | 多类结构化错误、人工墙分类与输出检查 | 未知来源仍可当作隐式面，缓存与执行未共用验证计划，存在无效参数 |
| F09 | 物理边表、临时边过滤、显式 Locked 测试 | 无记录时仍推断可拟合，边角色未读，坐标串链仍在，裁剪破坏拓扑 |
| F10 | mesh 跨条目 Arc 账本、末次释放、withScope 正常清理错误可见 | 懒索引刷新仅测试构建存在，编译程序漏计，序列化失败仍产生可复用键 |
| F11 | NumericFunction 与工作区用于 SSI、隐式面和切刀，支持多变量一阶导 | 旧求值与新求值规则有分歧，绑定校验和分配证据不足 |
| F12 | 严格载荷、握手后发布、共同 deadline、完整性传递、发行版本同步 | 微分结果变量、错误恢复、发帧上限、Haskell 缺字段处理及安装联调未闭合 |
| F13 | 日志、部分基准、合并 PDF 与打包路径已有改动 | 仍缺全量命令、所需基准、安装后真实 RPC 和本轮视觉签核 |


## 三、P0　先修可能发布错误几何的路径

### A. 让裁剪保留邻接，缺失证明时禁止拟合（F01、F09）

生产链为 C/scene/mod.rs:350–355 → scene/clip.rs:8–61,86–101 → scene/mesh.rs:44–58,252 → visibility/silhouette.rs:605–629,653–699。

- 全部可见时借用原网格，这条快路径正确。只要有一个顶点超出近远面，就在新网格逐三角形追加三个属性点，拓扑保持默认 Identity。虽然记录了 Original，消费者用输出顶点编号建边。原面 `[0,1,2]`、`[0,2,3]` 共享 `(0,2)`，两个完整保留的三角形重发为 `[0,1,2]`、`[3,4,5]` 后共享边集合为空。此时即使超界的是第三个不相关的三角形，公共对角线也能被识别成两条开边。视图伪边过滤不处理这种原边。实际是否显线还取决于材质及遮挡。
- `verified_fit_pair` 在 593–602 行仅在找到记录时要求 Verified，缺记录仍返回来源 ID 对。675–682 行仍有 `diff_analytic` 与 `0.999`。759–815 行继续用位置桶算度、遍历剩余线段找邻点。生产中查到 EdgeRole 的写入，未见按 `rec.role` 消费。`T/kernel_finalization_batch_c.rs:181` 测了强制 Locked，缺少删除记录的反例。
- `C/operations/lightcut.rs:76–110` 仅按新截线建表，旧截线即使完整保留也可能丢失 Locked。`boundary.rs:238–240,460–462` 无候选时提前返回，不能假设边表总是齐全。圆柱等原生盖缘若需要平滑，须由构造器明确写出其依据。

**修复**　分别编号属性顶点与视图拓扑点。保留原点复用源拓扑 ID，交点按规范源拓扑边和裁剪平面共用，反向遍历将参数转成 `1-t`。同一多边形扇形顶点复用。分别标记 ViewClip 和 Triangulation，继承原边状态及子区间。用拓扑邻接和约束建链，在度数、界面、状态和可见性变化处切断。缺记录只允许普通离散描边。几何先生成明确证据，再删除拟合兜底，防止所有平滑路径被关掉。

**回归**　固定相机并仅移动第三个无关三角形跨近面，对照上述方片公共边相邻面数始终为 2、内部对角线不画、原网格线只画一次。对同一球切口分别保留 Verified、改 Locked、删单条记录、删整表，再做第二次切分与镜像。检查局部拟合资格及正样本曲线，不能仅统计整张图曲线总数。

### B. 统一两种切分器的事务与发布检查（F02、F07、F08）

- `C/operations/boolean.rs:641–655` 确实共用一份平面。`boundary.rs:352–376,475–539` 对候选做 27 邻桶双向唯一与位移交集。当前证明止于点，歧义用 continue 跳过单点。未核对相邻边反向对应、整环与内部共同片覆盖，也未看见移动前后包围盒内的三角形穿插精查。`boolean.rs:546–560` 直接 finalize 并组装两半。两个各自水密的壳仍可能界面不同。
- `boundary.rs:186–232` 的 Manifold 窄面已有参考法向检查。另一套 `576–605` 的 LightCut 判定仍把方向检查放在 `area0_sq > sliver_sq` 后。取同一邻域的最大双面积平方 1，阈值由 `geometry/tolerance.rs:239–241` 得 0.01。令窄面 A=(0,0,0)、B=(1,0,0)、C=(0,0.001,0)，移动 C 到 (0,-0.001,0)。新旧双面积平方均为 1e-6，大于底限 1e-20，点积为 -1e-6。当前窄面判定放行。可让同一顶点 C 还连接 D=(0,1.001,0)、E=(1,1.001,0)，第二面保持正向，用两面一起测验证器。此例证明谓词有缺口，未证明某个 demo 必然产生这次移动。
- `boundary.rs:616–674` 使用 HashMap 遍历、固定 `0.08 * scale` 和逐项撤销。若互相依赖的两项中撤回任一项即可恢复合法，遍历顺序可能改变保留集合。需实测不同种子和面序。`boundary.rs:25–32` 有统计，但 `boolean.rs:556` 和 `lightcut.rs:525` 丢弃结果，`committed` 也包含零位移或历史点。不能据此声称真实联合移动。
- `lightcut.rs:158–199,249–265,371–436,516–532` 找不到闭环可返回 None，earcutr 错误变 Option 并被跳过，`split.rs:166` 又无条件包装为 Ok。单个跨平面的开放三角形只产生一段截线，无法封盖。显式要求盖且确有截线时应诊断，无切中及合法空半体另行处理。`lightcut.rs:42–51,303–305,487–497` 让输入缺 face_sources 时新盖也无面级记录。无盖的临时平面只留下 ID，还应验证变换与实例化时约束能否解析。
- `split.rs:118–166` 在 LightCut 前未验证网格，`lightcut.rs:501–508` 直接索引。对跨面且带坏索引的直接 Rust 请求有 panic 风险。`cap_weld_eps` 只在默认值、验证和兼容检查中出现，未见 LightCut 消费。`D/dispatch/operations.rs:20–70` 在 Core 完整验证前查缓存。现有完整键降低了误命中机会，未实证存在特定碰撞。

**修复顺序**

1. Core 产生唯一已验证切分参数，daemon 从它取缓存键。删掉已失效的焊点参数并同步双端，或者只让它承担有明确定义且可测试的几何检查。失败返回含阶段与原因的 SplitError。
2. 两后端保留各自原始交点生成方式，把候选、双向边关系、反向共同片和一环交给同一验证器。按连通分量验证顺序、缺失、重复和共享片覆盖，不强求两个后端使用相同三角编号。未配齐的分量整体锁定。历史交线单独处理。
3. 共用双方局部预算和法向验证，对不可靠窄面保守锁定。用已有空间索引筛移动前后 AABB 并集候选，窄相查新穿插及相邻面异常重叠。按依赖分组确定性提交或回滚。检查环自交、孔归属、面方向、来源与交界覆盖。两半通过结构与适用的闭合条件后再缓存。
4. 用内部测试报告记录候选、配对、实际发生位移的配对、锁定、回滚、原因及最大误差。可继续保留生产 API。球斜切、球柱和波面均须有真实正向联合移动。注入错边序、缺 partner、翻面、薄壳穿插和三角化失败。所有失败都核对两侧原值与状态。

### C. 数学候选校验（F06）

`C/operations/ssi.rs:328–336,356–382,449–456` 在梯度为零时仍用原始函数值和世界距离 tol 比较。令 `f=1e-15*(x*x+1)`、`g=z`，原点梯度分别为零和单位 z，默认 tol=1e-10。原点会通过当前条件，但 f 在实数上恒正。去掉倍率后同一点会被拒绝。此问题可影响外部后端坏候选的复核，无需假定 Giac 会主动生成这个点。

**修复**　零梯度分支接受可确认的零值，非零时需要独立的尺度化证据，否则拒绝或标不确定。保留 `x*y,z` 原点真退化正例。把方向阈值从距离 tol 中独立出来。`operations/intersection.rs:51–69,160–178` 已统一快慢路径终检，仍须在此验证有限支撑域。`geometry/surface.rs:417–456` 的锥台沿 z 外推，支撑求值允许延拓，提交点须回到局部 z 范围并符合保留半空间。


`GridSurface::eval_bilinear_partials` 在 `geometry/surface.rs:237` 实现，仓库调用只见 `T/kernel_finalization_batch_b.rs:152`。同一文件的 `eval_local_implicit` 对 SampledGrid 返回 None，`has_implicit_eval` 未开放它。保守离散有安全价值，但偏导函数单测不能证明局部参数曲面回投已经接入。以来源单元、UV 种子和有效邻域为前提，做有界局部逆映射，在放置后用偏导叉积构造法向，复核空间残差、跨片及周期歧义。单元不唯一、退化或越域时明确锁点。不要向任意未知网格开放平滑。

### D. 拓扑输入与来源不能被静默改写（F01、F04、F08）

- `C/geometry/mesh_io.rs:35–85,149–175,190,234–255` 在没有 vn 或要求重算法向时丢弃 out_topo，按位置桶直接合并。相同 OBJ 仅改变法向选项就可能改变连通性。应优先按 OBJ 位置索引压成稠密映射，在各 ID 内独立分法向簇。STL 才需要导入期候选搜索、实际距离和冲突检查。
- `geometry/topology.rs:26–30,155–161,188–208` 按最大 ID 加一分配，未提前限制稀疏 ID。直接 Rust 构造的极少量顶点可请求极大内存。先把内部 ID 映射规范化，检查长度、上界与密度，再做分配。导入合法但跳号的索引先压密。`geometry/mesh.rs:357–358` 映射短时回退原下标，改成已验证视图或显式失败。`validate_mesh` 和 `boolean.rs:448–458` 均未拒绝三个不同 ID 共线造成的零面积。应区分确切退化和可用窄面，避免全局固定面积阈值误伤缩放模型。
- `operations/boolean.rs:117–143,406–435,513,527` 实现 RGB 和属性合并，但是输出 UV 全零、grid_edges 全 None。无法恢复完整网格可返回 MISSING_GRID，不能把缺失 UV 伪装成有效参数。保留可追溯面角参数及原边子区间，周期先解缝，回投后重算，否则显式标为不可用。`T/kernel_finalization_batch_a.rs:139–142` 只查整网格存在红和蓝，改在同一拓扑点的两侧面角断言不同颜色。
- `boolean.rs:317–350,367–372,798–833,900–909` 在票数无可靠方向时仍由 vote < 0 决定翻转。人工面已有墙面检查，但绑定缺 face_id 时用序号，无法查到映射时回退 imp_surf。已知来源缺失不能冒充真实隐式面。按真实、人工、不确定分开，组合 run 和 face 键验证全覆盖。混合归属、缺 ID、零投票各做内部夹具，未知定向使用几何法向，禁止参与平滑。

## 四、P1　统一现有入口与资源生命周期

### E. 仿射和贴花（F03、F05）

- `C/geometry/surface.rs:113–150` 的规范底行、组合校验及 `T/kernel_finalization_batch_a.rs:63–99` 值得保留。`geometry/mesh.rs:622–670` 对输出顶点未复核有限性，translate 和 rotate_quat 仍 expect。零四元数或非有限输入应产生错误。`primitives/markers.rs:165` 的 `unwrap_or(local_cone)` 会在变换失败后返回局部原锥体，`scene/mod.rs:342` 消费。用统一可失败接口贯通渲染准备，错误不可生成错误位置的标记。另测无来源网格的组合病态约束，因为组合检查目前依赖 surfaces。
- `D/dispatch/mapping.rs:72,188` 和 `C/operations/unwrap.rs:390` 已做域检查。`C/lib.rs:84` 导出的 `mapping/wrap.rs:101,157,261,300` 仍直接接受 SurfaceInstance，调用者可从 `primary_chart_raw` 取得未知域绕过检查。公开路径统一要求已校验宿主或返回 Result，内部未检查函数缩小可见性。`scene/order.rs:768–786` 已按 UV 和域决定是否给面豁免，继续验证放置、patch 和覆盖。`T/visibility.rs` 末尾新增跨洞测试只测轮廓点离中心够远，包住中心的大多边形也能通过。用实际填充区域与洞内安全采样区求交面积，另要求保留区有非零覆盖。

### F. 缓存与作用域（F10）

- `D/cache.rs:253–266` 的 `refresh_shared_bytes` 标有 `#[cfg(test)]`。`610–614` 测试手动刷新并用 ≥ 判断，即使未增长也可能通过。`C/geometry/surface.rs:204–205,263–265` 的 OnceLock 可能在入缓存后才构建，`D/cache.rs:460–468` 对已存在键只增加引用计数。`surface.rs:357–360` 的隐式面估算未包含编译程序。此为预算低估证据，尚未测得进程泄漏或 RSS 增幅。
- 推荐在首次记账时按已知点数预留有依据的 GridIndex 上界，或在索引首次创建后的生产入口刷新账本并触发预算检查，二选一。按实际容量计入编译节点，记录共享定义、贴花和像素缓冲的所有者。用两条目共享网格、真正 inverse_uv、逐个释放、零预算驱逐验证精确差值。预留模式验证访问前已覆盖预算且访问后不重计。
- `D/cache.rs:82–94` 的哈希失败在 debug 触发断言，release 用类型名与错误文本合成键，同类失败仍可能共享键。让键构造返回 Result 或明确绕过缓存。`H/Session.hs:37–49` 已能报告正常返回后的 EndScope 失败。补实际连接的主错误叠加清理异常、嵌套作用域、断连和面板重复提升测试。保留 Panel 至 EndSession 的既有语义，不能据此承诺逐帧内存有界。

### G. 表达式、CAS 与双端协议（F11、F12）

- `C/primitives/expr.rs:176–199,236–349` 的编译循环真实接入。仍有 `435–469,490–494` 的递归旁路。例子 `(-2)^(x*x)` 在 x=0 时旧 eval_val 用 powf 得 1，新 `570–585` 为变量指数负底数返回错误。绑定器重复检查重复变量，未统一校验合法名字与保留常量。统一运算域规则并让旧入口委托，显式区分值存在与导数不存在。按百万次预热后的 eval_with 和 eval_jet3_with 分别计分配，不能把返回 Vec 的 eval_grad 也宣称为零分配。
- `W/lib.rs:197–245,262–295,297–345` 已有候选握手、共享截止时间、完整性反序列化、Incomplete 拒绝与故障回退不入首选缓存。仍须修 `query_diff` 对 `Expr::parse(..., None)` 不约束结果自由变量的问题。假适配器对 `x*x` 返回 `y` 和 exact 时应拒绝。非法表达式被映射为 SolveFailed，损坏成功载荷需清理连接后重握手。`W/protocol.rs:200–205` 与 `W/giac.rs:121–127` 的变量首字符规则不同，统一词法。`W/main.rs` 输入有限长读取，写回也应对包含换行的编码字节做上限检查。
- `W/lib.rs:76–90,118–125,190–194` 确有剩余时间检查，仍存在毫秒取整 max(1)。这不证明过期后必然发请求。应在实际发送和等待前重新计算剩余预算，覆盖序列化和不足 1 ms 的边界。`H/Ops.hs:401` 与 `D/dispatch/operations.rs:277` 重复下限 100 ms。网格分辨率 daemon 夹到 8–64，Core 接受 1–128。选择一个已公布的规范化位置，键与实际运行参数一致。
- `H/Wire.hs:73–79` 将缺失 completeness 当 Nothing，`H/Ops.hs:409–419` 未检查 backend 与完整性组合。数值回退允许空状态，符号成功必须有合法状态。`docs/PRIMITIVES.md:133` 和中文版 132 行仍列旧三字段，补 `ssiCompleteness` 与错误规则。`W/lib.rs:310–314,336–345` 的适配器失败后 Giac 成功只在日志可知故障原因，建议把原因随结果传递，并区分无能力正常选路。


## 五、可直接加入 T/finalization_contract.rs 的最小回归

以下是待运行的红灯用例。先用目标快照运行，记录每个失败原因。若某例已通过，核对实际进入的分支，不要为了得到失败而改生产逻辑。开放三角形测试要求有截线且明确请求封盖，另加 cut_cap=false 成功对照。

```rust
use glam::DVec3;
use mathdraw_core::{
    parse_obj_bytes, split_mesh, validate_ssi_singularity_candidates, Cutter, Expr,
    GeometrySolver, MeshImportSpec, PlaneCutSpec, SplitSpec,
};

#[test]
fn zero_gradient_positive_function_never_yields_a_root() {
    let z = Expr::parse_implicit("z").unwrap();
    for eq in ["x*x+1", "1e-15*(x*x+1)"] {
        let f = Expr::parse_implicit(eq).unwrap();
        let result = validate_ssi_singularity_candidates(vec![[0.0; 3]], &f, &z, 1e-10);
        assert!(result.is_err(), "false candidate for {eq}");
    }
    let xy = Expr::parse_implicit("x*y").unwrap();
    let ok = validate_ssi_singularity_candidates(vec![[0.0; 3]], &xy, &z, 1e-10);
    assert_eq!(ok.unwrap(), vec![[0.0; 3]]);
}

#[test]
fn normals_must_not_change_obj_connectivity() {
    let obj = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 0\nv -1 0 0\nv 0 -1 0\n\
                vn 0 0 1\nf 1//1 2//1 3//1\nf 4//1 5//1 6//1\n";
    for recompute_normals in [false, true] {
        let opts = MeshImportSpec { recompute_normals, ..Default::default() };
        let m = parse_obj_bytes(obj, opts).unwrap();
        assert_eq!(m.validate().unwrap(), 6);
    }
}

#[test]
fn distinct_indices_do_not_make_a_collinear_triangle_valid() {
    let mut m = parse_obj_bytes(b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", Default::default()).unwrap();
    let [a, b, c] = m.indices[0];
    m.vertices[a].pos = DVec3::ZERO;
    m.vertices[b].pos = DVec3::X;
    m.vertices[c].pos = DVec3::X * 2.0;
    assert!(m.validate().is_err());
}

#[test]
fn open_cut_cannot_silently_claim_to_be_capped() {
    let mesh = parse_obj_bytes(b"v -1 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", Default::default()).unwrap();
    let cut = |cut_cap| {
        let c = Cutter::Plane {
            plane: [1.0, 0.0, 0.0, 0.0],
            spec: PlaneCutSpec { cut_cap, ..Default::default() },
        };
        split_mesh(&mesh, c, SplitSpec { solver: GeometrySolver::LightCut, ..Default::default() })
    };
    let open = cut(false).unwrap();
    assert!(!open.negative.indices.is_empty() && !open.positive.indices.is_empty());
    assert!(cut(true).is_err());
}
```

## 六、复验与停止条件

1. 将上述用例及第 3 节内部夹具先跑成基线。按原 F 编号逐项修复。普通成功、拒绝及保守退化均有确定断言。保留旧的严格精度对比。
2. 按任务书第 8.1、8.2 节执行完整命令，增加 `cargo test --locked -p mathdraw-core --test finalization_contract`。记录 revision、锁文件摘要、工具版本、命令、退出码、各目标实际运行数与跳过原因。不要靠过滤器返回 0 或源码中的 test 标记数量证明通过。
3. `scripts/package_release.py:86–95` 从 CLI 版本信息生成 manifest，`scripts/test_release.py:113–122` 增加了两种篡改。这些改动应保留。`test_release.py:31–43,75–87` 在特殊环境只验证 socket 存在，补连接到该 socket 的协议握手与实际建球或切分 RPC。分别模拟坏 adapter、缺 Giac、两个后端均不可用，最后一种应拒绝强制符号请求。完整跑安装、严格检查、还原清单与退出清理。
4. 依任务书第 8.3 节补五组同机对照。现有日志例示 2208 三角形从 1.763 到 1.931 ms，约 +9.5%，SVG wrap 加首次渲染从 13.267 到 14.290 ms，约 +7.7%。单组数字不证明稳定退化。固定质量、相机和输入，预热后重复至少五次，报告中位数、范围与峰值 RSS。分别记录布尔/切分的实际配对与回滚，百万点分配，CAS 冷热与超时，裁剪/HLR 线段和拟合数，缓存释放及驻留。先量化再优化。
5. 按第 8.4 节重建本次 PDF、SVG、GLB 并留摘要。优先复核 SurfaceSplitDemo Panel 3、Viviani、近面裁剪方片、无盖与多孔 LightCut、跨洞贴花及透明叠层。脚本解析和维护者视觉确认分别登记。原包 review 目录仅含合并 PDF，不能代替新版本的分后端证据。
6. 代码、文档、发布与证据表一致后逐条恢复 VERIFIED。只有 F01–F13 全部满足原门槛才冻结。不需要新增 crate、新公开绘图语法、K10 加密重网格、动画或扩张 CAS 算子。当前最有价值的内核简化是复用经过验证的网格视图、统一边界提交检查、让渲染只消费明确的边状态。
