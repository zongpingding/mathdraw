# MathDraw 内核复核记录

2026-12-18 · `perf/geometry-studies` · 起点 `38b75912e186b5e56f76f1ea323f40b2f7398367` 加本轮工作树改动。依据[复核文档](../../docs/MATHDRAW_KERNEL_FINALIZATION_REVIEW_38b75912.md)执行。

- [当前合并 PDF](../../review/all_review.pdf) · [逐页来源](PAGES.md)
- [运行命令和测试计数](COMMANDS.md) · [性能对照](PERFORMANCE.md) · [原始日志](evidence.zip) · [历史图件快照摘要](SHA256SUMS)

## 冻结结论

**2026-12-19，维护者确认冻结 Core Finalization（F01–F13）。** 冻结范围包含已验收的几何与渲染契约，以及本轮 Core RPC 4 的显式资源交接、准备场景和离线帧输出。此前的功能、发布和图件签核，以及本轮的接口和长序列测试共同构成验收证据。保留既有数值、拓扑、覆盖和接触门槛。

- 维护者接受切分安全成本。纯值求值耗时差异继续独立跟踪。
- 维护者接受装配场景约 58 ms/帧的离线 SVG 生成速度。2400 帧全部导出，合成的 MP4 解码确认 120 fps、20 秒。实时渲染不属于本次冻结目标。[长序列压测报告](../ANIMATION_STRESS_REPORT.md)
- 十二面体的 70 张 SVG 与原逐帧路径逐文件字节一致。本轮工作区 221 项 Rust 测试、Clippy、Cabal 实时集成、31 项示例流程、轻量及全尺寸压力测试和发布验收通过。[README 动画](../../assets/animations/dodecahedron-unfolding.svg)

## 维护者验收

2026-12-19，维护者确认两份修订 PDF 均通过复审，并完成全量验收。

| 项目 | 结果 |
|---|---|
| `cargo test`、`cargo build`、`cargo clippy` | 维护者确认通过 |
| `cabal test` | 维护者确认通过 |
| `python3 scripts/package_release.py && python3 scripts/test_release.py` | 维护者确认通过 |
| 生成的全部 PDF、SVG、GLB | 维护者确认目视审核通过 |

完整参数、逐目标计数与退出码以已有的[复核日志](COMMANDS.md)为准。维护者确认的这轮结果单独登记。F13 的功能、发布及目视验收已完成。维护者随后接受切分安全检查的成本，纯值求值的耗时变化单独跟踪。基准数据对应较早的复核工作树。

## 复现与逐点裁定

环境为 Linux x86-64，Rust/Cargo 1.100.1，GHC 9.6.7，Cabal 3.14.2.0，Giac 2.1.0，Typst 0.15.1，Python msgpack 1.1.2。构建使用仓库 `target/`。锁文件 SHA-256 为 `676e0d58751da4a64b882308431833b73d3b84ece75fee4ea3edfd3e403c863c`。任务书 SHA-256 为 `83d7d925256d02e7a08c14061d6eeabc040bf66156830117a1abdc7aa214bcb1`。旧版 release 单测 53 项、探针 3 项通过。起点恢复旧门槛后球柱和两个波面测试均失败，六个公开反例也全部失败。LightCut 窄面另有独立红灯。

下表是同一 release 探针提取的负半边界。每格为最大绝对残差和对应的拓扑 ID。球柱截线 240 点，Panel 3 为 208 点，两个倍率各 164 点。倍率均代回同一未放大方程。完整坐标见 `oldprofile` 和 `profile` 的 `worst` 行，axis 0 表示球面，1 表示切刀。拓扑 ID 是各自输出的编号。

| 样本 | 原球面 | 当前球面 | 原切刀 | 当前切刀 | 门槛 |
|---|---:|---:|---:|---:|---|
| 球柱 | 1.480e-3 / 1995 | 3.854e-11 / 2012 | 1.517e-3 / 980 | 2.290e-12 / 2012 | 两者逐点 < 1e-8 |
| Panel 3 | 7.396e-3 / 1228 | 6.294e-11 / 1319 | 2.996e-4 / 1229 | 7.562e-12 / 1358 | 两者最大值 < 1e-7 |
| 波面 ×1 | 1.252e-2 / 844 | 9.778e-11 / 856 | 1.457e-3 / 844 | 1.328e-11 / 650 | 方程最大值 < 1e-7 |
| 波面 ×1000 | 1.252e-2 / 844 | 9.778e-11 / 856 | 1.457e-3 / 844 | 1.328e-11 / 650 | 同上，且两组最大值差 < 1e-12 |

球柱有对称的并列最坏点。原调试追踪记录的负半 214、正半 44 坐标为 (-0.2919779651, -0.2355923205, -1.4005924481)。只投影这对点能把两残差降至 1.49e-14 和 4.44e-15，但面 419 的法向点积为 -1.31e-9。旧事务因邻面翻转撤回。波面点 1228/1106、1229/1105 和倍率点 844/785 的原始及试投坐标也在 `trace`。重建保留方向门槛，在相同支撑面内尝试调整单支撑内部点或更换内部对角线，再核验两半的边、共同片、一环和局部接触。没有为命中示例增删采样点或放宽残差。

`profile` 中平面 LightCut、平面 Manifold、球柱网格切分、波面切分的候选分别为 90、100、344、416，实际移动且提交 90、50、172、208 对，四组锁定与回滚均为 0。LightCut 按共享事件计候选，Manifold 按两侧顶点合计。四组双向最大点距均为 0。球柱差集为单输出，172 个候选提交 172 个，不计配对。闭合三角网格的边数以 3F/2 计算，差集 2068 面、3102 边，四个切分的双半合计依次为 2196/3294、2036/3054、3432/5148、5516/8274。

**保守回退仍会发生。** `harden2` 中 Viviani 相切样本有 185 个候选、92 对匹配、1 个歧义点，90 个提案整体回滚。另一个体积约束波面样本触发局部接触拒绝，156 对回滚。原始两半须通过双向逐面覆盖和发布检查。回滚身份来自事务计数。强制缺配对的单测比对了两侧所有坐标位、三角索引和边状态。当前做法在相互依赖时保守回滚整批，可能连带放弃可单独修复的局部拟合。

## 逐项证据

下表的 VERIFIED 限于列出的契约和本轮反例。F13 的维护者验收见上节。C、D、W 分别指 core、daemon、cas-worker 的 src 目录，H 为 Haskell Core。测试名用唯一片段定位。日志名称对应 evidence.zip 内文件。

| 编号 | 状态 | 原行为与改动后的生产路径 | 本轮实测与日志 |
|---|---|---|---|
| F01 | VERIFIED | OBJ 按位置索引保留独立点，STL 按精确点导入。C/geometry/topology 拒绝稀疏、坏索引和共线面。C/scene/clip 复用源拓扑点、规范源边与裁剪面，扇形不再独立发点 | normals_must_not_change、sparse_mapping、distinct_indices、unrelated_near_clip，fixedtests、debugend |
| F02 | VERIFIED | C/operations/boundary 检查双向唯一配对、反向边界及共享三角化。contact 用新旧包围盒并集筛选并精查，coverage 在回滚后复验。删除只凭点距通过的路径 | shared_ring_moves、rollback_patch、rejects_thin_sheet、三个严格样本，harden2、recheckprobes、profile |
| F03 | VERIFIED | C/geometry/mesh、primitives/markers、scene 和 D/dispatch/render 传递错误并检查输出。去掉异常时使用局部锥体及便利方法强制解包 | transforms_and_markers、f03_fallible_affine、实例变换，fixedtests、debugend |
| F04 | VERIFIED | C/operations/boolean 检查 run、merge 和面来源，零投票取几何法向并锁边，按面角恢复可解析的 UV 和颜色缝。source_edges 只继承唯一可证的原边区间 | absent_sources_and_zero_votes、f04_hollow_sphere、manifold_roundtrip、grid_provenance，harden2、debugend、recheckinvariants |
| F05 | VERIFIED | C/mapping/wrap、operations/unwrap 和 D/dispatch/mapping 统一拒绝未知域。scene/order 依赖贴花放置与实际 UV 覆盖 | direct_wrap、chart_rejects、decal_clips_to_surviving_host 检查洞内填充及保留区，fixedtests、recheckinvariants |
| F06 | VERIFIED | C/operations/ssi 将零梯度与距离判据分开。intersection 检查有限域、双线性偏导、放置和唯一局部网格种子 | zero_gradient_positive、bilinear_plane、f06_scaled、scaled_implicit，fixedtests、harden2、recheckprobes |
| F07 | VERIFIED | C/operations/lightcut 按有向源事件检查覆盖，boundary 在封盖前联合回投，随后一次三角化给两半。保留旧边和临时数学平面，开链或坏盖返回错误 | open_cut、missing_or_misoriented、lightcut_rejects_inverted、f07_lightcut、双孔图，fixedtests、harden2、extra |
| F08 | VERIFIED | C/operations/split 的 SplitPlan 先验证再供 D/dispatch/operations 取键与执行。拒绝人工墙、混合及未知切刀面，双端删除 cap_weld_eps | f08_validation、split_by_mesh_and_implicit_cache、open_cut，debugend、recheckdaemon |
| F09 | VERIFIED | C/visibility/silhouette 与 scene/mesh 只消费角色、支撑与 Verified 一致的记录。按拓扑串联，视图伪边过滤，原生盖缘显式登记 | rim_fitting_requires、f09_locked、box_boolean_creases、sphere_cylinder_borehole，harden2、debugend |
| F10 | VERIFIED | D/cache 预留惰性索引，计编译节点，序列化失败不复用。server 释放断连 pin，H/Session 正常清理失败可见，双错保留主错误 | shared_surface_counted、failed_serialization、panel_produced、disconnect_before、DualSpec，recheckdaemon、demosfinal、repeated/after-rpc |
| F11 | VERIFIED | C/primitives/expr 统一绑定、保留名及值与一阶导的实域规则，删除旧递归求值。SSI 与隐式切刀复用编译工作区 | checked_binding、f11_arbitrary、百万值及 Jet 预热后均 0 分配，debugend、repeated |
| F12 | VERIFIED | W/lib、protocol、main 约束导数变量、失败后重握手、限制收发帧和共同期限。D 与 H/Ops、Wire 校验完整性，故障回退不进入首选缓存 | malformed_derivative、f12_strict、ssi_require_symbolic、真实安装后四种环境，recheckadapter、recheckdaemon、installed |
| F13 | VERIFIED | Rust、Haskell、发布及目视验证均已由维护者确认 | 性能取舍见下节和同机对照 |

## 接口、协议与资源边界

- Rust 的网格拓扑查询返回 `Option`。平移、四元数旋转、标记构造、场景渲染及直接 wrap 路径返回 `Result`。使用 `ScalarFunction::new` 校验变量并绑定。导入时无法恢复解析面的情况保留离散语义。缺证据、未知定向和锁定边均禁止解析拟合。
- Rust 与 Haskell 同时移除了未消费的焊点参数。Haskell 的 `PlaneCutSpec` 保留是否封盖和面距容差两项。编译两端与随包模板时使用同一版源码。Core RPC 3、CAS 2，安装清单对应版本。本轮没有增加公开绘图语法或依赖 crate。
- SSI 网格在 Core 接受 1–128，客户端不再预先钳制请求。Haskell 的 `SsiResult` 含 `ssiCompleteness`，符号分支接受 exact 或 candidates_only，数值分支要求显式 nil，缺失或组合非法均拒绝。适配器异常后 Giac 成功时，Rust 和 RPC 包含故障原因。Haskell 的 `SsiBackend` 在有符号结果时展示实际后端，数值回退时展示原因。
- `target/dist/SHA256SUMS` 限定本次归档为 Linux x86-64 0.1.0 运行时及 Haskell 0.3.0.0 源码。目录内已有旧 0.1.0.0 库包未列入。安装后验证了版本篡改、重新激活、文件保护和退出清理。正常环境、坏适配器、缺 Giac 都取得 Giac 2.1.0 的 candidates_only。二者均不可用时强制请求报 SSI_SYMBOLIC_UNAVAILABLE，允许回退后返回数值解。

| 资源 | 计量位置与生命周期 |
|---|---|
| 网格顶点、颜色、索引、拓扑、边与面来源 | D/cache 的 estimate_mesh_own_bytes 和 C/geometry/mesh 的元数据估算。网格主缓冲按长度计并留 BVH 系数。驱逐条目时释放自有计量 |
| SurfaceInstance、数学定义、GridSurface、Expr、编译节点 | 网格引用的共享分配按存活 Arc 身份在缓存账本首次计入，末次驱逐扣除。编译节点按容量，格点及法向按元素数 |
| 延迟 UV 索引 | 中位二分，根以外叶子至少 4 个单元，按叶数上界 L 预留 2L−1 个节点和每单元一个索引。首次 inverse_uv 前后不重复增账 |
| 贴花、像素、面板 | 缓存分别估算多边形、栅格、面板矢量和图像缓冲，单面板按图像身份去重。按条目估算可能重复计共享图像。面板提升到根，EndSession 或断连释放 pin |
| SSI 和索引 | 分支与奇点按三维点估算，操作索引随条目失效。HashMap 桶、进程开销、三角布尔与碰撞检测临时空间不等于缓存计量，RSS 单独实测 |

1 MiB 预算下，根球体为 1 条目、自有 73,524 B、共享 560 B。两层嵌套重复注册同一大球后为 2 条目、4,660,536 B 和 1,120 B，根及局部 pin 为 1 和 2。退出两层后恢复根球。带 SSI 缓存的连接断开后根及局部 pin 都为 0，3 个预算内条目仍驻留。零预算测试另证最后释放后归零。未据此推断常驻面板的内存有固定上限。

## 性能取舍和复跑

[完整表](PERFORMANCE.md)使用 `repeated/`。两版交替先后，预热一轮后统计五轮。首次对照外层进程收到终止信号，单独保留于 `comparison/`，完整重跑退出码 0。两组都观察到几何时间上升。没有改变相机、容差或网格。计时器插桩只放在一次性副本，保留所有检查。独立基准过程与插桩过程的样本互不拼接。

- 近面裁剪球体为 96×48，投影面数均为 6482。可见和隐藏轮廓按控制点共线分类，从 19736 条直线降至 144 条，弯曲段均为 0。热渲染中位数从 174.035 降到 24.622 ms。这组收益来自共享拓扑消除伪开边，不能外推到所有渲染。2208 面基准 2.681 → 2.627 ms，SVG wrap 加首次渲染 118.870 → 114.129 ms。合成场景两版均为 2212 投影面、4 条绘制记录、2 个图像掩膜和 1 份 RGB 缓冲。
- LightCut 从 1.091 增至 3.543 ms。边继承和局部接触检查的独立计时中位数为 0.683、1.444 ms。Manifold 平面、球柱、波面切分为 15.205、26.208、53.776 ms。来源匹配和接触检查是主要新增工作，球柱分别为 4.660、2.637 ms。去除了闭合判定中的二次焊接、重复验证及每点独立哈希表，在稠密 ID 上复用有向邻接数组。原边按输出边去重，空来源不建树。维护者接受余下的切分安全成本。
- 百万次纯值中位数从 49.845 增至 61.243 ms，Jet 从 112.727 降至 103.332 ms。两者逐次热循环零分配，仅限 eval_with 和 eval_jet3_with。纯值循环函数体本轮未改，未能单独确定时间差原因。返回向量的 eval_grad 和临时编译旧入口不在零分配结论内。
- 实际 SSI 使用 x*y 与 z，冷请求包含惰性握手、求解及跟踪。热请求把网格 8 改为 9 避免命中，随后重复 9 验证命中。每版有 6 次命中日志。当前中位数分别为 51.667、4.629、0.103 ms。正常路径 4 分支、1 奇点，Giac 2.1.0 返回 candidates_only。阻塞适配器的 100 ms 预算含回退和数值求交实测 100.727 ms，2 分支、0 锚点。

在仓库根目录执行以下命令。运行比较需要 git 历史、GNU time、Python msgpack 和本地 socket。脚本在临时基线中加入相同的探针，适配旧渲染返回值。测试本身不依赖性能阈值。

```sh
bash perf/finalization/compare.sh
python3 perf/finalization/summarize.py target/final/comparison
python3 perf/finalization/stages.py > target/final/stages.log
python3 perf/finalization/stage_totals.py target/final/stages.log
MATHDRAW_PROFILE=1 target/release/examples/kernel_bench
```

## 图件与复现

当前合并件有 55 页。第 1–27 页为仓库示例，第 28–55 页为轻量压力测试输出。合并页与分件的栅格摘要已逐页核对，仓库仅保留合并件。此前复核使用 70 页合并件，含补充样张、两套压力测试与出版校样。两轮的覆盖范围见[页码索引](PAGES.md)。

- 边界专项样张将跨近面的独立三角形移到画框外，两份 GLB 与专项初审的摘要一致。源码及复建命令见本节。
- 圆环截口使用 72×40 双周期网格，174 对截口顶点原位通过验证。SVG 原断点间距从 0.89 pt 降至 0。对每条三次曲线取 129 个样本，两半到原投影折线的最大采样距离分别为 0.0984 pt、0.0987 pt。回归测试为 `oblique_torus_section_joins_the_grazing_silhouette`。
- 截口样张右栏的隐式鞍面切分触发局部接触保护，501 对回投整体回滚，沿用通过覆盖检查的原始切分。这组样本与上文 208 点的数值探针不同。

复建时使用当前 checkout。合并前应确保 review 仅包含准备纳入的当轮样张。第一次单独运行 GHC 未找到 network，以下命令显式选择本机 Cabal 包数据库。

```sh
python3 scripts/build_all_demos.py --test
mkdir -p target/final
ghc -Wall -package-db "$HOME/.cabal/store/ghc-$(ghc --numeric-version)/package.db" -package network -ihaskell/src -outputdir target/final/ghc -o target/final/boundary-review perf/finalization/BoundaryReview.hs
bash perf/finalization/render.sh
python3 -u -B scripts/run_stress.py --format pdf
python3 -u -B scripts/run_stress.py --format pdf --full
python3 -B perf/finalization/merge.py
python3 -B perf/finalization/inventory.py > perf/finalization/SHA256SUMS
sha256sum -c perf/finalization/SHA256SUMS
```
