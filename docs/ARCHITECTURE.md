# MathDraw 架构与开发手册

MathDraw 面向数学与工程出版。Haskell2010 EDSL 负责采样、组合与物理排版，Rust 守护进程负责即时求值、几何缓存和渲染，独立 CAS 进程为数值求解提供符号辅助。支持矢量 PDF、SVG、二进制 glTF（GLB）及 MDVA 矢量动画和离线 HTML 播放器。PDF 和 SVG 将已导入的位图按图像保留。

微核原语签名见[中文原语手册](PRIMITIVES.zh-CN.md)或[英文原语手册](PRIMITIVES.md)。通用格式库见 [Plain 中文手册](PLAIN.zh-CN.md)或 [Plain 英文手册](PLAIN.md)。外部 CAS 实现的线协议见 [CAS_ADAPTER.md](CAS_ADAPTER.md)。开发约束与架构改动规则见 [AGENTS.md](../AGENTS.md)。

## 系统边界

```mermaid
flowchart LR
    H["Haskell EDSL · 严格采样与排版"] <-->|"Unix Socket · MessagePack (Protocol v11)"| D["mathdraw-daemon · 会话与缓存"]
    D <-->|"受管子进程"| G["mathdraw-cas-worker · Giac"]
    D <-->|"JSON Lines v2"| C["可选外部 CAS"]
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

核心维持少量正交原语（详见[原语与协议清单](PRIMITIVES.zh-CN.md)），上层领域组合与语法糖留给纯 Haskell 扩展库。成熟库承担通用工作，包括 Parry 空间查询、Manifold 实体布尔、`i_overlay` 二维裁剪、`earcutr` 三角化、`usvg` 和 `hayro-svg` 导入、`ttf-parser` 字形轮廓与 `pdf-writer` 编码。微核规模以职责边界和源码规范约束。

> **位图与视频导出边界声明**：MathDraw 的核心定位是矢量出版图形（PDF/SVG）与矢量动画（MDVA v1.1）。**MathDraw 不会专门改进或增加位图（视频）导出接口与性能**；仓库中涉及逐帧位图或外部视频编码的压力示例仅作为 MathDraw 能力边界的探索产物保留。

### 即时 RPC 与会话

数值闭包在 Haskell 中严格采样，所有重算子在 `Draw` 中立即发送请求并返回不可变句柄（`Mesh3D`、`Asset2D`、`Wrapped3D`、`Box2D`）、数值或结构化错误。派生缓存键由操作类型、输入内容哈希和参数哈希组成。

`runMathDraw` 管理 Unix 套接字，连接开始时校验 Core RPC v11。`withScope` 成功退出后可以把明确选取的资源交给直接父作用域，未交接的局部引用失效。面板、网格和素材共用规则，daemon 区分对外资源引用与缓存数据身份。默认 512 MiB 的 LRU 由 `--max-cache-mb` 配置。缓存命中可生成新的有效引用，同一数据留在缓存也不会恢复已过期的引用。协议及 Haskell 签名见[原语参考](PRIMITIVES.zh-CN.md)。

每个 Core RPC 请求帧最多 256 MiB，读取端先检查长度再分配。协议、发行清单、CLI 和 Haskell 库配套更新。外部 CAS 独立使用 JSON Lines v2（详见 [CAS_ADAPTER.md](CAS_ADAPTER.md)）。

### 原生文字与独立 PDF

`mapping/text` 固定字体快照，按字节摘要、集合 face 和规范化设计轴标识实例。rustybuzz 处理单段塑形，外部定位入口直接验证最终字形。二者共享字形段、精确曲线、资产、租约和导出。度量用 Bézier 极值，按需提取轮廓，布尔或挤出时才离散化。文字资源和面板复用现有预算。文字颜色属于资产，同一段可以重复使用。

PDF 按实际面板收集文字，按字体实例预检权限并构建子集。重复面板共享 Form，字符映射冲突在编码资源层隔离。SVG 使用曲线。通用 PDF 导入按页面尺寸保留留白，沿 SVG 节点树合成局部矩阵，避免重复应用引用变换。导入的图形无法恢复原文。详见[接口与策略](PRIMITIVES.zh-CN.md#单段文字与-pdf-策略)和[公式实验](../lab/evidence/formula-backends.md)。

### CAS 和公式

统一数学计算层在 `mathdraw-core::primitives::expr` 中建立通用有限规范 `Expr` AST（区分精确整数/浮点近似与数学常数 `pi`/`e`，支持科学记数法与统一字节/词法/节点/深度预算）、`ScalarFunction` 与编译态槽索引 `NumericFunction` 求值器，以及域安全的一阶自动微分（禁止对负底数非常数幂做 `ln(|a|)` 越界求导）。`mathdraw-cas-worker` 抽象后端无关的 `SymbolicBackend`（当前支持 `ssi.singularities` 与 `expr.differentiate`），通过 JSON Lines Protocol v2（`v: 2`、`expression_schema: 1`、`Completeness` 完备性契约与结构化 `SymbolicError`）托管 Giac 或外部受信任适配器；`GiacCliBackend` 在后端边界统一将 Giac 2.x 的 `**` 幂方言归一化为规范 `^`，保持核心 `Expr` 与线协议严格单一语法。

守护进程采用按需懒启动策略：启动监听套接字时不因 Giac 或外部 CAS 自检阻塞纯数值/几何会话，首次符号请求时再惰性拉起并握手；显式健康验收由 `mathdraw --check [--cas-adapter /PATH]` 完成。运行中 `CasWorkerClient` 按握手声明的 `ops` 做能力路由，并在自定义适配器与 Giac 回退之间共享单一总超时预算（默认 `1500 ms`）；`UNSUPPORTED`/`INPUT` 业务错误保留健康子进程，`TIMEOUT`/`TRANSPORT` 或协议失步才回收进程组。所有符号奇点候选一律回到 `mathdraw-core::validate_ssi_singularity_candidates` 复核残差与梯度条件，SSI 缓存键同时区分 `require_symbolic` 与求解器版本标识。协议、错误码和合法表达式详见 [CAS_ADAPTER.md](CAS_ADAPTER.md)。

`FormulaProvider` 在收到公式时生成布局和矢量资产。LaTeX 调用 `latex` 与 `dvisvgm --no-fonts`，Typst 编译单页透明 SVG。两套工具独立可选，解析错误报告所选后端的诊断。缓存区分后端、模板、工具和字体环境、源文本等输入。同一编译结果供布局和资产复用。普通文字使用前述独立的塑形与字体管线。公式输入按受信任本地内容处理，选装工具及其字体、包和环境仍会影响结果。

## 几何、可见性与渲染

### 统一几何内核与连续交线重建架构

几何内核从数学曲面定义出发，计算三维交线并检查切分两半的共享边界。随后沿拓扑连接交线、判断可见性，再在屏幕空间做误差有界的贝塞尔拟合。

```text
SurfaceGeometry (不可变数学定义: Plane / Sphere / Frustum / Implicit / SampledGrid / Discrete)
  └── SurfaceInstance (id, support_id, AffinePlacement, Option<ChartDomain>)
        └── FaceSource (面级紧凑引用与定向) + TriMesh3D (共享拓扑、角点属性与原边掩码)
              │
        统一几何运算 (operations/{boolean,split,lightcut,ssi}.rs)
              │
        统一局部交线求解 (operations/intersection.rs) + 成对零裂隙边界事务 (operations/boundary.rs)
              │
        3D 轮廓/语义折痕链化与 HLR 切分 (visibility/silhouette.rs)
              │
        2D 填充零白缝约束贝塞尔拟合 (visibility/crease_fit.rs) → PDF / SVG / GLB
```

#### 1. 唯一数学曲面与仿射不变隐式求值（`geometry/surface.rs`、`geometry/mesh.rs`）

- **正交数据职责**：
  - `SurfaceGeometry` 承载唯一的不可变数学定义（`Plane`、`Sphere`、`Frustum`、`Implicit(ImplicitSurface)`、`SampledGrid(Arc<GridSurface>)`、`Discrete`）；`SurfaceKind`（`Discrete` / `Planar` / `SmoothCurved`）严格由 `SurfaceGeometry::kind()` 派生，不再手动并行维护。
  - `SurfaceInstance` 记录单次空间放置的唯一运行标识 `id: SurfaceId`、跨切分片共享的底层支撑曲面标识 `support_id: SurfaceId`、可逆仿射变换 `placement: AffinePlacement`（校验底行 `[0,0,0,1]` 拒绝透视矩阵，并以尺度无关线性行列式判别奇异性）以及可选参数映射域 `chart: Option<ChartDomain>`（含周期范围、旋转轴、世界空间裁切半空间 `clip_planes` 与非平面切分标记 `has_nonplanar_cut`）。贴花（`Decal`）同时记录宿主曲面的 `support_id`，自遮挡豁免与布尔/切分后的宿主存活面片裁剪（`Cover::partition`）均按 `support_id`、朝向与视图射线深度邻近度判定（显式悬浮贴花走独立路径，宿主贴花要求有效的保留域），`primary_chart` 仅扫描 `face_sources` 实际引用的活跃曲面。
  - `TriMesh3D::surfaces`（`Vec<Arc<SurfaceInstance>>`）、可选的每面来源 `face_sources: Option<Vec<FaceSource>>`（含连通片的 `flipped` 定向）以及 `topology: TopologyMap`（避免布尔重建后反复按坐标重新焊接）绑定每个三角面的真实数学来源。水密性校验 `is_watertight_mesh` 严格要求有向孪生半边 `(u,v)`/`(v,u)` 唯一成对且顶点邻域单连通。缓存字节估算按 `Arc::as_ptr` 去重统计共享曲面与隐式表达式内存。
- **世界空间一阶归一化隐式求值（`ImplicitEval`）**：
  对于局部到世界的可逆仿射变换 $\mathbf{p} = A\mathbf{q} + \mathbf{b}$（$\det A \ne 0$），局部逆坐标为 $\mathbf{q} = A^{-1}(\mathbf{p} - \mathbf{b})$，世界空间梯度按协变律变换：
  $$\nabla_{\text{world}} F(\mathbf{p}) = A^{-\top} \nabla_{\text{local}} F(\mathbf{q})$$
  为消除隐式方程整体乘以常数因子带来的数值尺度依赖，统一输出世界空间一阶有符号距离估计与单位法向：
  $$f_{\text{world}}(\mathbf{p}) = \frac{F(\mathbf{p}) - \ell}{\|\nabla_{\text{world}} F(\mathbf{p})\|}, \qquad \hat{\mathbf{n}}(\mathbf{p}) = \frac{\nabla_{\text{world}} F(\mathbf{p})}{\|\nabla_{\text{world}} F(\mathbf{p})\|}$$
  球面、柱/锥台侧面与隐式曲面统一实现 `eval_implicit_world`（梯度退化下界采用 `IMPLICIT_GRAD_MIN_ABS = 1e-300`，保证极小尺度缩放方程仍可正确归一化），并按 `has_implicit_eval()` 严格区分真解析光滑曲面与仅具双线性离散插值的 `SampledGrid`。

#### 2. 统一布尔/切分调度与解析法向定向（`operations/{split,boolean,lightcut}.rs`）

- **三层契约统一**：Rust `split_mesh`、RPC `Split` 与 Haskell `meshSplit` 统一支持 `PlaneCutter`、`MeshCutter`、`ImplicitCutter`。Rust 使用 `SplitResult { negative, positive }`，Haskell 使用 `SplitResult { splitNegative, splitPositive }`；`boolean_meshes` / `meshBool` 保留二元实体集合运算。`LightCut` 专注平面切分与开放网格耳切封盖，`Manifold` 专注封闭实体布尔、非平面切分与 `level_set_with_tolerance` 隐式切分（其 AABB 人工闭合面不标记为真实隐式等值面）；协议层显式拒绝不可用的后端组合。
- **解析光滑曲面全局面积加权定向（`boolean.rs::finalize_raw_manifold`）**：
  Manifold 布尔在交线附近偶发生成面积极小（如 $10^{-5}$ 量级）的狭长或折叠三角形（sliver），且空腔差集可能使同一支撑曲面的不同连通片具有相反朝向。内核在 `compute_patch_flips` 中按共享边将同 `SurfaceId` 的面划分为拓扑连通片，对每个满足 `has_implicit_eval() && SurfaceKind::SmoothCurved` 的连通片独立执行面积加权投票确定其朝向 `flipped`：
  $$s_P = \operatorname{sgn}\!\left(\sum_{T \in P} \mathbf{A}_T \cdot \hat{\mathbf{n}}_{\text{impl}}(\mathbf{c}_T)\right) \in \{-1, +1\}$$
  其中 $\mathbf{A}_T = \tfrac{1}{2}(\mathbf{p}_1 - \mathbf{p}_0) \times (\mathbf{p}_2 - \mathbf{p}_0)$ 为三角面有向面积向量，$\mathbf{c}_T$ 为重心。投票结果写入每面的 `FaceSource { surface, flipped }`，顶点解析法向直接由 `flipped` 定向为 $s_P \hat{\mathbf{n}}_{\text{impl}}(\mathbf{p})$，并在 `SmoothCluster` 中按 `(SurfaceId, flipped)` 隔离平滑组，彻底消除窄条法向污染、内腔反向平滑与轮廓假零交叉。

#### 3. 3D 精确交线求解与成对零裂隙边界事务（`operations/{intersection,boundary,ssi}.rs`）

布尔边界重建与独立曲面求交（SSI）共享同一套局部双曲面求解器 `operations/intersection.rs`：

- **解析快路径（球面 $\cap$ 平面交圆）**：
  对于单位仿射变换下的球面 $(\mathbf{c}_s, R)$ 与单位法向平面 $\hat{\mathbf{n}}\cdot\mathbf{x} + d = 0$，球心有向距 $h = \hat{\mathbf{n}}\cdot\mathbf{c}_s + d$，在 $r^2 = R^2 - h^2 > \epsilon_{\text{ratio}} R^2$ 时，交圆圆心 $\mathbf{c}_c = \mathbf{c}_s - h\hat{\mathbf{n}}$，最近点解析投影为：
  $$\mathbf{v}_{\parallel} = (\mathbf{p}_0 - \mathbf{c}_c) - [(\mathbf{p}_0 - \mathbf{c}_c)\cdot\hat{\mathbf{n}}]\hat{\mathbf{n}}, \qquad \mathbf{p}^* = \mathbf{c}_c + \sqrt{R^2 - h^2}\,\frac{\mathbf{v}_{\parallel}}{\|\mathbf{v}_{\parallel}\|}$$
- **通用归一化阻尼高斯-牛顿求交（`solve_normalized_pair`）**：
  给定两曲面在迭代点 $\mathbf{p}$ 的归一化求值 $(f_1, \hat{\mathbf{n}}_1)$ 与 $(f_2, \hat{\mathbf{n}}_2)$，令 $c = \hat{\mathbf{n}}_1 \cdot \hat{\mathbf{n}}_2$，格拉姆行列式（两法向夹角正弦平方）为：
  $$\Delta = 1 - c^2 = \|\hat{\mathbf{n}}_1 \times \hat{\mathbf{n}}_2\|^2$$
  在条件数守卫 $\Delta \ge \sin^2\theta_{\min} = 0.0064$（约 $4.6^\circ$，防止近相切病态漂移）下，约束线性化方程 $\hat{\mathbf{n}}_i \cdot \Delta\mathbf{p} = -f_i$（$i=1,2$）的最小范数解为：
  $$\Delta\mathbf{p} = \alpha\,\hat{\mathbf{n}}_1 + \beta\,\hat{\mathbf{n}}_2, \qquad \alpha = \frac{-f_1 + c f_2}{1 - c^2}, \qquad \beta = \frac{-f_2 + c f_1}{1 - c^2}$$
  每步执行位移预算截断与最多 5 次折半回溯线搜索，要求残差 $R(\mathbf{p}) = \max(|f_1(\mathbf{p})|, |f_2(\mathbf{p})|)$ 严格下降；迭代结束强制重算终态残差、总位移 $\|\mathbf{p} - \mathbf{p}_0\| \le 0.08\,s_{\min}$ 与终态 $\Delta \ge 0.25\sin^2\theta_{\min}$，任一不满足即回退原离散顶点。
- **语义边界提取、1-ring 翻转检验与成对零裂隙事务（`boundary.rs`）**：
  1. 在法向拆点之前，直接从焊接拓扑 `RawManifoldMesh` 以确定性 `BTreeMap` 顺序提取恰邻接两个不同可求值曲面且至少一侧为 `SmoothCurved` 的交线顶点；邻接 $\ge 3$ 张曲面的多面交汇角点自动锁定不动。位移上限同时受局部 1-ring 最大边长约束（$\le 0.5 \cdot L_{\max,\text{local}}$）。
  2. 候选位移写入暂存表后，检验所有 1-ring 邻接三角形。窄条也必须有有限非零面积与可靠正向证据。稳定面还要求
     $$\|\mathbf{n}'_T\|^2 \ge \gamma_{\text{area}}\|\mathbf{n}_T\|^2, \qquad \frac{\mathbf{n}_T \cdot \mathbf{n}'_T}{\|\mathbf{n}_T\|\|\mathbf{n}'_T\|} > 0$$
     任意回滚会触发重检直至不动点收敛，杜绝多顶点同时移动引发的级联翻转。
  3. 对 `split_mesh` 产出的 `(negative, positive)` 成对半体，按局部原点去中心化的 `(quantized_pos, ordered_support_id_pair)` 执行**成对原子事务（`reproject_split_pair`）**：两侧共享同一回投坐标，且仅当两半体的不动点 1-ring 检验全部通过时才共同提交，否则双侧同步回滚，保证切口交线按位重合、零裂隙。

#### 4. 3D 轮廓径向曲率判别与语义折痕链化（`visibility/silhouette.rs`）

- **沿视线径向曲率判别轮廓凹凸性**：
  对三角面 $T = (\mathbf{p}_0, \mathbf{p}_1, \mathbf{p}_2)$ 上的视线点积标量场 $g_i = \hat{\mathbf{n}}_i \cdot \mathbf{v}_i$ 提取零等值线 $g(\mathbf{x}) = 0$（附微小 `SIL_VIEW_BIAS` 避免正交赤道退化）。为避免各向同性平均曲率 $\sum(\mathbf{p}_i - \mathbf{c})\cdot\hat{\mathbf{n}}_i$ 在马鞍面上被垂直负曲率误导，内核直接计算三角形面内线性梯度 $\nabla_T g$ 与视线方向 $\mathbf{v}$ 的点积（径向曲率符号，与三角形绕向无关）：
  $$\mathbf{f} = (\mathbf{p}_1 - \mathbf{p}_0) \times (\mathbf{p}_2 - \mathbf{p}_0), \qquad \nabla_T g = \frac{(\mathbf{p}_2 - \mathbf{p}_0) \times \mathbf{f}\,(g_1 - g_0) + \mathbf{f} \times (\mathbf{p}_1 - \mathbf{p}_0)\,(g_2 - g_0)}{\|\mathbf{f}\|^2}, \qquad \kappa_r = \nabla_T g \cdot \mathbf{v}$$
  - $\kappa_r \ge 0$（`SampleKind::Smooth`，沿视线外凸，包括马鞍面外凸方向）：主射线从外凸侧 $\mathbf{p} + \epsilon_n\hat{\mathbf{n}} + \epsilon_d\mathbf{v}$ 发射；
  - $\kappa_r < 0$（`SampleKind::ConcaveSmooth`，封闭体凹孔壁或背面观察的开放薄壳）：主射线采用零法向偏移 $\mathbf{p} + \epsilon_d\mathbf{v}$（防止跳过封闭圆孔前唇造成隐藏轮廓泄漏）；若被自身遮挡，先沿 $-\hat{\mathbf{n}}$ 发射长度 $\epsilon_n$ 的短射线守卫确认不穿透薄壁，未穿壁时再回退至外凸空气侧 $\mathbf{p} - \epsilon_n\hat{\mathbf{n}} + \epsilon_d\mathbf{v}$（完整保留开放曲面背面实线轮廓）。
- **语义折痕分类与单壁内腔回退**：
  - 同源真解析光滑曲面（`id0 == id1 && has_implicit_eval() && SmoothCurved`）且无法向跳变的内边不判为折痕，消除布尔窄条伪折痕；同时保留 `SampledGrid` 多边形扫掠杆（如 8 边杆）的真实棱线。
  - 按拓扑边的显式约束与角色保留切口。无记录时只允许普通离散描边，禁止从曲面 ID 差异推断可拟合性。
  - 折痕在 3D 空间链化时严格锁定分支/T 型节点（$\deg \ne 2$）与 `smooth_pair` 跳变点。对单壁镂空盒内腔的背面折痕，若主射线被自身盒壁遮挡且法向背向相机（$\mathbf{n}_{\text{pick}}\cdot\mathbf{v} < 0$），通过 `is_back_crease_visible` 沿内腔侧 $-\mathbf{n}_{\text{pick}}$ 做二次探测。

#### 5. 截口的投影与误差有界拟合（`visibility/crease_fit.rs`）

只有带有匹配曲面对约束、且状态为 `Verified` 的光滑截口才能拟合。平面交线、离散边与锁定边保持线段。截口和光滑轮廓统一使用同一个带偏置的法向点积判据。截口按支撑 ID 对齐两侧的法向，防止邻接三角形的遍历顺序改变轮廓交点。可见性判定独立于是否允许拟合。

拟合优先采用两支撑面法向叉积的投影切向。透视视图对透视除法求导。拟合保留遮挡切换点和硬尖点，使用共线简化和最小二乘拟合。在递归分段处，相邻曲段共享切向。内部分段点可沿屏幕法线微调，位移最多使用一半误差预算。逐弦检查限制在原弦两侧的 0.10 pt 范围内，短段利用细分后的凸包约束控制柄。真实尖角和无法可靠拟合的段保留折线语义。

#### 6. 拓扑、变换与数学计算契约

- **共享拓扑与曲面定向**：布尔重建输出在 `TriMesh3D::topology` 中持久化共享拓扑顶点索引，减少后续按坐标二次焊接的误差；水密性校验升级为严格有向孪生半边 + 顶点邻域单连通；同源曲面的不同连通片各自独立计算 `FaceSource.flipped`，平滑组按 `(SurfaceId, flipped)` 隔离，杜绝空腔差集的法向反转与窄条污染。
- **仿射变换与切分域的验证**：`AffinePlacement::from_mat4` 显式拒绝透视矩阵并以归一化列向量行列式做尺度无关可逆性检验，`SurfaceInstance::with_transform` 改为可失败传播；`RetainedDomain::UnresolvedTrim` 显式标记无法可靠恢复的切分域，`primary_chart` 仅扫描活跃面；隐式求值梯度下界降至 `1e-300` 以保持极端缩放方程的归一化稳定性。
- **确定性的边界验证与回滚**：`operations/boundary.rs` 采用 `BTreeMap` 确定性遍历、局部 1-ring 边长位移上限与不动点回滚循环（避免多点同时移动引发的级联翻转），成对切分结合支撑对、空间邻桶与双向唯一性查找匹配，整片通过覆盖与接触检查后原子提交。
- **数值求值与符号计算**：`mathdraw-core::primitives::expr` 独立于几何与 CAS，提供通用有限规范 `Expr` AST（区分精确整数、浮点近似与命名常数 `pi`/`e`）、编译态槽索引 `NumericFunction` 热循环与域安全一阶 AD（拒绝负底数非常数幂的非法求导）；外部符号计算经 `mathdraw-cas-worker` Protocol v2（`expression_schema: 1`、`Completeness`、`SymbolicError`）与 `CasWorkerClient`（能力路由、共享总超时预算、业务错误保活、核心层奇点残差复核、守护进程按需懒启动）彻底与几何求交逻辑解耦。

### 构造、求交与容差补充

- 旋转曲面共用环带三角化、绕序、极点扇和端盖策略。默认锥尖汇聚为一个拓扑极点，法向和 UV 仍可按扇区保留属性。Rust 用 `build_cone(ConeSpec)`，微截顶通过显式比例配置。光滑环带和周期缝不应产生自动折痕。保留真实开边、折角、端盖边和显式网格线。
- 闭合扫掠通过 RMF 的扭转回摊让首尾相接，闭合脊线忽略端盖。开放截面可生成带参数域的薄片。独立 SSI 用体素变号播种、梯度叉积追踪与 `operations/intersection.rs` 共享的归一化 Gauss-Newton 校正，由 CAS 提供孤立奇点候选。候选需要通过方程残差和梯度关系检查，结果遵循求解包围盒。
- [容差定义](../crates/mathdraw-core/src/geometry/tolerance.rs) 区分尺度相关的世界空间、方向与角度、参数和 UV、素材坐标、标量残差、屏幕物理 pt。几何距离、平方距离和深度比各自命名。位置量化先取局部原点，避免大平移压缩有效精度。

`Region2`（不透明正则化二维点集句柄，内部规范化存储数学 Y-up 的 `Vec<ProfileRegion>`，支持空集、多孤岛与孔中岛）统一平面、带孔封盖、三维拉伸、标量场子水平集、光栅遮罩与矢量字形。每个轮廓先检查有限坐标、自交和包含关系，再规范化绕序并三角化。参数网格的每个源三角形使用一个字节记录三个原边标志。镜像和实例化重排位，视锥裁剪通过重心坐标继承原边，临时对角线和封盖辐条不画。布尔或切面重建不推测新参数网格。

### 曲线可见性与局部画序

1. 相机先统一近平面和远平面裁剪。曲线、折痕、开边及光滑轮廓共享屏幕投影边与三维穿透事件。有限线段只遍历一次候选 BVH，过滤共面与相切命中，再按参数排序去重。轮廓只对自身使用支撑面偏置。段中点向相机微移后用 BVH 判定遮挡，可避免误裁前景线与贴面抖动。透视投影需将屏幕参数换回三维参数。曲线和屏幕标记可共用 `VisibilityContext` 的相机、视口与遮挡数据。对于仍保留采样点和原三角形对的参数网格，若命中所在格的双线性插值面包含待测点，再检查视线是否在格内有第二个前向交点。只有能排除真实遮挡时才跳过该格的三角化自交，继续检查其他命中。
2. 面片按局部深度和空间平面比较构建 Newell 依赖关系，用 Tarjan 找出循环遮挡簇。正交比较线性视深，透视比较倒深度。可拆的不透明面和 `PerFacet` 面共用投影面池。每对穿插面沿深度相等线切一侧，透明与不透明相交时优先切不透明侧，使玻璃在交界处保有连续覆盖。按依赖顺序排布透明层和层间不透明面，局部不透明循环按实际遮挡范围扣除隐藏部分。需要保留整组透明度的簇继续遵守片集与物体分组。临时切分边不生成网格线。
3. 在空间关系上判断填充 alpha。零 alpha 的填充不遮挡，半透明透射，不透明完全遮挡。曲线默认 `HiddenLine`，外部轮廓默认 `OpaqueOnly`，同宿主仍做自身遮挡。默认虚线样式只控制隐藏段画法。曲线显式启用 `engineeringLines` 后，另将不透明遮挡区间用隐藏样式叠绘。屏幕标记可按锚点测深，悬浮标签置顶。曲线笔画评估其宽度、端帽及前景轮廓。实体锥形标记单独比较遮挡深度，避免消隐偏置使线段穿过小锥体。屏幕箭头按矢量轮廓计算端点退让距离，沿投影弧长定位后换回原曲线参数，保留深度和顶点色插值。
4. 渲染层输出有序局部内容、裁剪域和分组。一个大图元可以在不同局部分别位于前景和背景。半透明前景后的内容按实际深度合成。PDF、SVG 和遮挡计算共用局部顺序，每个已排序网格或切分片的背面和正面相邻，先背后正。若把所有背面集中在全场景的底层，前景墙的背面会被远处正面盖住。

### 贴面与 UV 展开

`wrapOnto` 统一单环、公式、多色矢量与位图，分开控制宿主几何和样式。宿主以未抬升位置裁剪，再逐局部面选择正反侧并沿该侧法向抬升。只有相符的局部支撑面可豁免自遮挡。宿主其他部分、切分后产生的相邻实体和移位副本仍能参与比较。背面选样式之后仍遵守正常画序。

构建遮挡掩模时，按 `ScreenTolerancePt::CONTOUR_SNAP_PT` 对齐相邻交点，再一次合并覆盖区，避免对零抬升贴带的每个碎片重复求并。

同一贴花先保留源内容顺序，再施加整组不透明度。两个不透明色块重叠且设置整组 alpha 0.4 时，重叠处仍为 0.4。前景透射由合成步骤负责，每个实际分组合成一次。位图保留像素 alpha，矢量保留外环、孔洞与裁剪路径。

`unwrapUV` 按宿主的有效域展开完整内容，周期 U/V 的跨缝线段断开并插值；切分或布尔只在能追溯到一致宿主时保留对应参数域。传入 `Just UVVisibilitySpec` 时，额外按观察场景与视口回映正面局部并对目标图案乘前景透射率。前景颜色只参与三维成图。缺少法向或逆映射存在多解时，按原语手册处理。导入网格无自动低畸变 UV 图集。

### PDF 和 SVG 合成

面片着色和材质独立于几何关系。光照按面片的几何朝向确定受光侧，顶点法线决定光强，避免同一面内法线穿过视平面时翻转明暗。光滑轮廓可提取视向与法向点积的零等值线，拟合时在尖角断开。PDF Gouraud 在每个可见层内按共边两侧的颜色连续性组织 Type 4 流。外轮廓、孔洞、内部遮挡边和颜色突变的共边均由多边形裁剪控制。SVG 消费相同的有序内容，使用自己的裁剪和分组。GLB 导出三维网格，出版用的透明分层和物理 pt 样式属于二维输出。

MDVA v1.1 的三角形批次按颜色选择编码。逐面常量色使用 `0x10`，每面一个 RGBA8。存在不同顶点色时使用 `0x11`，在文件头 `req_caps` 置位 `CAP_GOURAUD`（位 0），每个索引顶点对应一个 RGBA8。两者均按 R、G、B、A 分平面存储。后者以编码后的坐标和颜色共同去重，允许同一位置保留不同颜色。Rust 和 JS 读取器拒绝未知能力位及缺少能力声明的逐顶点批次。

MDVA 写入器只为实际使用的扩展设置 `req_caps`。导出文件使用扩展能力时，封装 HTML 需要配套版本的 `mathdraw wrap-html`。

- 位 1（`CAP_FRAME_DELTA`）启用参考帧差分。使用逐帧 DEFLATE 且总帧数不超过 2³¹ 时，每 15 帧一组，组首独立编码。组内等长帧把原始指令流与组首逐字节相减，按 256 取模。只有差分压缩后更短才使用它，帧块头的帧号最高位置 1。索引和块长布局沿用原格式。读取器最多读取两个块，先校验组首，再按模加回并校验目标帧 CRC。组首禁止引用其他帧。写入器保留一份组首字节，播放器缓存一个组首，随机跳转无需顺序回放。
- 位 2（`CAP_INDEXED_LINES`）允许 `0x23` 线段批次紧跟 `0x10` 或 `0x11`。当一批均为两点线段且每个端点都能按当前坐标编码精确匹配前一批顶点时，写入样式编号、虚线偏移、线段数和每段两个 u16 索引。索引沿用三角形的差分、ZigZag 和字节平面编码，从 0 起算。遇到未匹配的裁剪端点、跨批次引用或多点折线时，整批使用原 `0x22`。读取器验证索引范围并恢复原始折线，保留线序、样式和裁剪。

- 位 3（`CAP_PATH_PREDICTIVE`）允许路径使用预测编码。位 4（`CAP_GOP_DEFLATE`）允许多帧共享 DEFLATE 块。分组大小大于 1 且总帧数大于 1 时，开启压缩的写入器使用分组路径。跳帧解码会读取该组。组大小影响写入和解码的临时内存，不能用 LRU 限额估算总进程内存。

HTML 播放器按当前缩放和设备像素比重新采样矢量三角形。连续批次共用 2×2 子像素采样，扫描线采用上、左闭合和下、右开放规则。逐顶点色在屏幕空间线性插值，按画序进行预乘透明度合成，最后一次性解析到当前画层。裁剪、分组及路径指令构成批次边界。临时采样缓冲区按条带复用，不写入帧流。


`Faceted` 下显式网格线去重；不透明内容或透明组内部始终保留零外扩的 Type 4 平铺底衬（避免 `ParameterGrid` 对角线与局部遮挡切分边透出背景），外扩防白缝描边则仅在无网格线时启用。`PerFacet` 逐片混合，`PerSheetGroup` 默认按片集隔离再施加透明度，`WholeObjectGroup` 将同一物体整组合成后再施加透明度。贴花透明组独立于材质分组。可见性计算排除抗锯齿补边与裙边。

PDF 直接导出与 `transformBox` 的 `TriKeepRaw` 共用 `clip_contour::gouraud_layers`。投影场景只保存真实三角形。按画序从近到远做覆盖计算，不透明层保留可见部分，半透明 `PerFacet` 按每个位置的前方覆盖次数分层，再从远到近绘制。切分点沿用源三角形的重心插值。每个实际透明层在隔离的 Form 内画完，再施加一次透明度。Type 4 流数与透明层数分别统计。

每层只比较共边实际重合区间两端的线性 RGB。分量相差达到一个 8 位色阶的邻面必须分属不同裁剪区，连续面优先合并。无冲突时整层共用一个 Type 4 流。存在冲突时，先在整层覆盖域内画一份连续底色，再将各区的着色分别用 `W* n` 裁剪。各区独立保存和恢复图形状态，共享外层裁剪。每条边的两个端点由同一条源边插值。补色带从外到内分档绘制，分区自身的三角形最后绘制，避免邻近边的延伸色覆盖真实高光。详见[方案与回归样本](../smooth_Type4_outline/README.md)。

> **核心可见性与矢量导出架构（Core RPC v11 / CAS v2）**：
> - **可见性与 PDF 导出内核**使用 `f64` 计算坐标，默认 24 位 Type 4 编码。`draw_panel_meshes` 在不跨越绘制屏障的前提下合并相邻不透明面，交给 `visibility/shading_regions.rs` 与 `visibility/clip_contour.rs` 分区并构建裁剪。共享投影面池（`scene/face_pool.rs`）和局部求解器（`scene/face_resolve.rs`）使用同一 `BvhIndex` 处理穿插、局部循环、薄条校验与显式网格边裁剪。
> - **Core RPC 原语与 SVG 压缩**：平面区域网格 `meshRegion :: Region2 -> Draw Mesh3D`（`RegisterRegion`）与三维拉伸 `meshExtrude :: ExtrudeSpec -> Region2 -> Draw Mesh3D`（`RegisterExtrude`）保持正交；`RevolveSpec` 提供 `cap_ends` / `revolveCapEnds`（默认 `False`，支持非整圆闭截面水密封口，缓存键隔离）；CAS 协议采用 v2，并由 `scripts/check_hygiene.py` 校验协议与代码卫生。SVG 导出（`mathdraw-export/src/svg/mod.rs`）跳过 PDF 专用裙边，合批连续不透明片、同色三角形与同样式 `mesh_edge`，并采用基于整型百分之一 pt 的零漂移相对坐标编码（`m`/`l`/`z`）。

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

为支持空集、多孤岛、孔中岛与集合布尔运算，同时避免在核心中引入采样策略或外部 Haskell 依赖，二维区域能力按以下边界分层：

- **不透明正则化句柄 `Region2`（纳入 `DaemonCache` 与 `withScope`）**：Core 新增 7 个正交原语（`regionFromPath`、`regionFromAsset`、`regionFromField`、`regionBool`、`regionComponents`、`regionSign`、`regionSignedDistance`），与平面原语 `meshRegion :: Region2 -> Draw Mesh3D`、三维拉伸原语 `meshExtrude :: ExtrudeSpec -> Region2 -> Draw Mesh3D` 保持正交（`regionFromAsset` 可直接与二者组合）。
- **路径单一入口与局部原点去中心化**：Core 仅保留 `regionFromPath`（支持 `MoveTo`/`LineTo`/`CubicTo`/`QuadTo`/`ArcTo`/`ClosePath`，未闭合子路径按 PDF/SVG 规则隐式闭合，曲线按自适应弦高展平为折线）；`regionFromRings` 退为 `MathDraw.Plain` 的纯函数包装。`region_bool` 与 `region_from_path` 在调用 `i_overlay` 前先平移到包围盒中心、输出后再加回，消除大坐标平移（如 `(1e6, -1e6)`）造成的定点量化精度损失。
- **标量场等值区方案 B 实测对比（纯 Haskell Marching Squares vs. Haskell `doubleLE` 打包 + Rust Core Marching Squares）**：针对测试场 `f(x, y) = (x^2 + y^2 - 1.1)^2 + 0.18 cos(5x) sin(5y) - 0.55 <= 0`（窗口 `[-2, 2]^2`，GHC `-O1 -XHaskell2010` 仅依赖 `base` + `bytestring` 对比 Rust `--release`），在四档分辨率下的真实端到端对比如下：

| 网格分辨率（总点数） | 方案 A：纯 Haskell Marching Squares | 方案 B：Haskell `doubleLE` 打包 + Rust MS | 对比结论 |
| --- | --- | --- | --- |
| **100×100**（10,201） | 求值 `0.93 ms` + MS `2.69 ms` = **`3.62 ms`**；IPC `7.2 KB`；RSS `4.7 MB` | 求值打包 `1.04 ms` + Rust `0.12 ms` = **`1.16 ms`**；IPC `81.6 KB`；RSS `4.9 / 4.9 MB` | 方案 B 快 **3.1×** |
| **300×300**（90,601） | 求值 `9.73 ms` + MS `18.04 ms` = **`27.77 ms`**；IPC `21.5 KB`；RSS `9.3 MB` | 求值打包 `5.06 ms` + Rust `0.64 ms` = **`5.70 ms`**；IPC `724.8 KB`；RSS `4.9 / 4.9 MB` | 方案 B 快 **4.9×**，HS 内存省 **47%** |
| **600×600**（361,201） | 求值 `38.48 ms` + MS `83.12 ms` = **`121.60 ms`**；IPC `42.9 KB`；RSS `31.8 MB` | 求值打包 `18.61 ms` + Rust `3.66 ms` = **`22.27 ms`**；IPC `2.89 MB`；RSS `8.0 / 6.3 MB` | 方案 B 快 **5.5×**，HS 内存省 **75%** |
| **1000×1000**（1,002,001） | 求值 `129.98 ms` + MS `222.06 ms` = **`352.04 ms`**；IPC `71.6 KB`；RSS `70.7 MB` | 求值打包 `51.10 ms` + Rust `11.37 ms` = **`62.47 ms`**；IPC `8.02 MB`；RSS `18.3 / 16.5 MB` | 方案 B 快 **5.6×**，HS 内存省 **74%** |

因此标量场子水平集最终定案为 **方案 B（`regionFromField` 二进制小端 `f64` 协议 + Rust Core Marching Squares，含双线性中心值鞍点消歧、窗口边界封口与 `NaN` 节点跳过）**，`MathDraw.Plain.regionFromScalarFn` 仅用流式 `Data.ByteString.Builder.doubleLE` 打包即可获得 5× 速度优势与 74% Haskell 内存节省，且保持零新增外部依赖。

- **引入 `regionSignedDistance` 与 `regionSign`（原 `regionClassify`）的架构理由与 2D BVH 实测**：
  - **为何需要精确带符号距离而非仅靠 `regionSign`**：`regionSign` 仅返回离散三态符号（`PtInside` / `PtBoundary` / `PtOutside`），用于黑盒非线性拉回并送入 `regionFromField` 时会将连续边界量化为阶跃场，使 Marching Squares 退化为一阶 $O(h)$ 锯齿误差；而 `regionSignedDistance :: Region2 -> [Pt2] -> Draw [Double]` 将任意多孔/字形 `Region2` 升级为 1-Lipschitz 连续标量场（内部为负、边界为零、外部为正，返回小端 `f64` 二进制流 `distances_le`），直接恢复 `regionFromField` 的 $O(h^2)$ 亚网格精度（同一 `'B'` 布尔场景漩涡波纹变换实测：`regionSign 224×224` 对称差误差 `1.76%`，而 `regionSignedDistance 160×160` 仅用一半采样点即降至 **`0.10%`**，精度提升 **17.4×**）。
  - **极高组合杠杆，不污染内核边界**：相比引入特化的“非线性变形/膨胀/圆角/形变”重原语，单一纯只读查询 `regionSignedDistance` 与 `regionSign` 对称正交，配合现有 `regionFromField` 即可在纯 Haskell / `MathDraw.Lab` 层组合出精确等距膨胀与腐蚀（无尖角自交）、光滑布尔融合（`smin`）、等距地形轮廓线、最大内切圆中心（Pole of Inaccessibility）以及跨亏格拓扑形变动画。
  - **为何下沉至 Rust Core（2D AABB-Tree BVH 实测）**：Haskell 侧若基于 `regionComponents` 暴力遍历线段，复杂度为 $O(Q \cdot |E|)$，在密集文字/公式场景下耗时数秒；Rust Core 直接对 `Region2` 边界线段构建轻量中位数切分 2D BVH（叶节点上限 8、零堆分配栈式遍历、零新增外部 crate），复杂度降至 $O(|E|\log|E| + Q\log|E|)$。在 `rustc -O` 下的实测加速比如下（与暴力真值误差均为 `0.00e0`）：

| 场景规模（边界线段数 $|E|$） | 查询网格 $Q$ | 2D BVH 构建 + 查询总耗时 | 暴力遍历耗时 | 实测加速比 | 数值误差 |
| --- | --- | --- | --- | --- | --- |
| **单字形 `'B'`**（`E = 360`） | `160×160`（25,600） | `0.032 + 3.61 = 3.65 ms` | `30.62 ms` | **8.4×** | `0.00e0` |
| **短语 / 公式**（`E = 3,600`） | `256×256`（65,536） | `0.377 + 13.03 = 13.41 ms` | `782.76 ms` | **58.4×** | `0.00e0` |
| **密集文本轮廓**（`E = 14,400`） | `256×256`（65,536） | `1.603 + 16.21 = 17.82 ms` | `3,112.15 ms` | **174.7×** | `0.00e0` |


![方案 A（AABB）与方案 B（measureScene）自动取景效果对比](assets/fitview_A_vs_B_comparison.png)

实测表明，AABB 的 8 角点近似在经过 `meshTransform` 烘焙的斜向实体与透视组合场景中会造成 18–30 pt 的构图偏心与留白浪费；而方案 B 以 1 个零策略测量原语和亚毫秒级开销（单帧 `< 1.3 ms`，70 帧动画 `7.4 ms`）即可得到像素级贴边与严格居中的成图，同时保持 `MathDraw.Core` 零策略、零默认预设的边界不变。因此最终采用**方案 B**。

### 微核扩展原语的设计决策（`Overlay2DLayer`、`transformBox`、`GlyphRun`、`Field3D`）

- **统一二维叠层节点树（`Overlay2DLayer` / `OverlayNode`）**：采用单一递归节点树（`OverlayPath | OverlayStamp | OverlayGroup`）统一表达路径、贴印与带局部裁剪/透明度的子组的任意交错画序；每层保有独立的 `overlayClip` 与 `overlayOpacity`，且刻意不为 `Overlay2DLayer` 实现 `Monoid`（避免静默丢弃或误合并裁剪域；多层通过 `mconcat (map overlayNode layers)` 显式顺序组合），使 PDF、SVG 与 MDVA 共享唯一画序契约。
- **显示列表后处理（`transformBox`）与面板叠合（`stackBoxes`）**：矢量等值带（`TriIsoBands`）、亮度等值线（`TriContourLines`）和 RDO 曲线化简本质上作用于渲染后的二维显示列表，而非三维几何或材质属性。将其抽离为 `Box2D -> Draw Box2D` 后处理原语而非塞入 `MaterialSpec` / `renderScene`，既保持三维 HLR 管线纯粹，又允许同一份三维渲染结果零重复消隐地派生多种二维输出风格（如印刷级原始 PDF vs. 轻量色带动画）。默认严格保真（保留路径方向、虚线相位 `dash_offset_pt` 与独立透明覆盖），并拒绝 `0` 或非有限参数（`INVALID_ARG`）。`stackBoxes` 则将独立二维阴影/标注面板与三维面板按精确画序合成。
- **语义文字与定位字形（`GlyphRun` / `shapeText` / `glyphRunFromPositioned`）**：若仅将文字展平为路径（outlines），会丢失字体身份与 Unicode 语义，导致 PDF 不可选中检索且多页体积膨胀；但微核又必须保持零 TeX 依赖。因此在 Core 引入带字体指纹、字形 ID 与可选 UTF-8 源码映射的 `GlyphRun` 句柄：`shapeText` 负责单段原生塑形，`glyphRunFromPositioned` 承接外部排版器（如 Lab 的 `realtime-tex`）产出的精确定位字形，并将语义一路穿透至 `shipoutPdf` 的字体子集嵌入（`PdfPreferEmbedded` / `PdfRequireEmbedded`），兼顾出版级可检索文字与外部公式后端解耦。
- **三维体场与带符号距离（`Field3D` / `SDF3D`）**：`meshFromField3D` 与 `meshFromImplicit` 先按体素数与封盖面积估算三角形上界，仅在可能超过 400 万面预算时先行无分配计数（80³ 极端交替场实测峰值 RSS 由 `358.9 MiB` 降至 `11.0 MiB`，降幅 `96.9%`）；等值面残差采用先按公共尺度规约再相减，避免极端 `f64` 动态范围下减法溢出；`meshFromImplicit` 在开放边界模式采用盒约束牛顿投影（0–4 步）配合一环翻面回退，保证投影顶点不越出采样盒。三维 SDF 中，`SdfWindingNumber` 基于分层广义绕数（阈值 `0.5`），不强制水密并在开放网格上平滑退化；`SdfPseudonormal` 强制局部拓扑水密（否则 `OPEN_MESH_SDF`）；查询与构建模式不一致直接返回 `SDF_MODE_MISMATCH`。

### 纯矢量二进制动画格式 `MDVA` 的设计理由与编码策略

- **为何单独封装 `MDVA`（而非仅依赖 SMIL SVG 或 MP4）**：
  - 相比 **MP4/WebM**：纯矢量渲染在任意缩放倍率与 HiDPI 屏上保持锐利，保留逐顶点 Gouraud 渐变与精确矢量描边，且导出链路零外部视频编码器依赖。
  - 相比 **单文件 SMIL SVG**：SMIL SVG 适合 20–70 帧的轻量展示（如 README 首页三联 Showcase），但在 600–1200 帧、60 fps、每帧数千至数万图元的数学动画中，XML 文本与 DOM 节点数会急剧膨胀导致浏览器卡顿。
  - **`MDVA` v1.1** 采用二进制流式写出、按帧独立/GOP 参考帧差分压缩、随机拖动（任意跳转最多解码目标帧与 1 帧参考帧）以及零外部依赖的自包含 HTML Canvas 2×2 子像素播放器，并通过 `beginAnim` / `pushAnimFrame` / `finishAnim` / `abortAnim` 支持多工作会话并发提交乱序帧（强制仅创建会话可结束或取消，断连或中途出错时原子清理临时文件并保留旧目标文件）。
- **已落地的无损编码优化与实测对比**：
  - 写入器、Rust 读取器与 HTML 播放器均支持**参考帧差分**与**网格线端点索引（`0x23`）**，按能力位显式声明，逐帧按实际压缩长度在基线与候选间择优，严格保持坐标、画序、透明分组与 CRC。
  - 600 帧（60 fps、960×720 pt）实测体积降幅：双球自包含 HTML 由 `9.85 MB` 降至 `2.22 MB`；形变曲面 + UV（28×14）由 `9.33 MB` 降至 `4.52 MB`；48×24 由 `24.81 MB` 降至 `9.65 MB`。
  - 通用压缩器对照表明，在复杂三维动态网格（如 600 帧原始 Gouraud 马克杯 `89.56 MB`）上仅将 DEFLATE 换为 Zstd 难以跨越量级差距；真正有效的途径是**无损结构压缩**（批内折线坐标字典、同色相邻不透明三角形区域合并、已有色带边界提取）或在上层显式通过 `transformBox`（`TriIsoBands` + RDO）控制几何密度。

### 已知边界

- 密集循环和自交透明壳仍可能增加切分片段。不同透明模式会改变闭合体前后壁的合成效果。检查分层行为时应保留半透明和全不透明两类场景。
- 每条无向边恰与两面关联只是局部条件。水密性仍需关注朝向、顶点邻域和自交。布尔后的多来源网格没有统一参数域，焊接可能合并不连续的角点属性。
- 参数面折叠、重叠或极点会造成 UV 反查多解。贴面导入受 `Asset2D` 的表达范围约束，复杂滤镜、蒙版、嵌套透明组可能简化。屏幕标记的锚点测深不覆盖整个标记面积。
- **PDF Type 4 的轮廓精度**取决于输入三角网格、阅读器的矢量裁剪抗锯齿及缩放倍率。颜色连续的共边保留合批，颜色突变处允许分流并共享底色。分区不会把低面数网格拟合成曲面，也不会恢复输入中缺失的几何。极细特征仍受几何容差、坐标量化和设备采样限制。遮挡密集或颜色跳变多的场景会增加片段、PDF 体积和导出耗时。
- PDF/SVG 以出版用矢量着色为目标。物理 PBR 和光追由使用 GLB 的下游处理。不同阅读器及缩放设置会影响边缘抗锯齿。SVG 发丝线以 `non-scaling-stroke` 处理视口变换，并按屏幕分辨率分档补偿 CSS 像素与设备像素之间的比例。打印和不支持媒体查询的查看器使用原始 SVG 笔宽。

## 回归与性能记录

| 现象与原因 | 修复和复现入口 |
| --- | --- |
| 圆管浅斜交界和 Chmutov 中图孔缘在同一流内呈台阶。同为正面的近缘与远壁被合成了一个外轮廓。 | `coverage_layers` 先解析可见片段，`shading_regions` 分开颜色跳变的共边。回归 `occluding_front_faces_have_a_separate_antialiased_clip` 覆盖单网格和跨网格。维护者另确认 `BlenderUvSphereDemo` 的 UV 格点黑球轮廓平滑。 |
| 圆管穿过玻璃时，交界两侧同时切开导致竖管出现缝隙，v21 的接头仍有台阶，v25 接口处出现裂口。 | `collect_split_deltas` 保持玻璃连续，分区共享原覆盖域底色。回归 `crossing_glass_keeps_the_underlying_colour_on_both_sides` 交换输入顺序，另检查 [joints](../smooth_Type4_outline/evidence/joints.png) 与 [tubes](../smooth_Type4_outline/evidence/tubes.png)。 |
| Chmutov 孔缘有短灰线，右图右孔顶部及侧缘也会出现细线。相邻轮廓的延伸颜色可能覆盖对侧。 | `bleed` 在所有轮廓上按距离由宽到窄绘制，各区内部由真实面片覆盖。回归 `narrow_opening_preserves_both_nearby_rim_colours` 和 `verify.py` 的 `middle_rim`、`middle_corner`、`right_top`、`right_edge`。 |
| v26 圆管高光内部出现两个暗点。简化共线顶点会丢失渐变转折，补色也可能盖住真实高光。 | `outline` 保留共线分段，`pad` 先铺边色再绘真实渐变。回归 `straight_rim_keeps_a_highlight_between_two_dark_ends` 和 `verify.py` 中两处高光采样。 |
| Core `Type4ClipStressDemo` 第四图的锥底与侧壁只共边，没有投影面积重叠，按重叠拆分仍有锯齿。 | 检查共线边的重合区间及两端色差。回归 `creases_split_even_without_area_overlap_in_meshes_and_raw_overlays` 覆盖网格和原始三角形叠层，并保留锥底与邻锥接触处的像素检查。 |
| t54 球体轮廓外侧出现间断的深色弧线。仅共享一个顶点的不同曲面会互相借色。 | `edge_colors` 对整条轮廓段选择同一源边。回归 `grazing_contact_does_not_transfer_colour_across_a_vertex` 与 [sphere](../smooth_Type4_outline/evidence/sphere.png)。[MuPDF 对照报告](../smooth_Type4_outline/evidence/report.json) 与[三引擎接缝报告](../smooth_Type4_outline/evidence/stage-b.json)保留检验数据。 |
| 半透明环面（`PerSheetGroup`）环绕圆锥时正面出现多边形白缝（`Phase39TuningDemo` Panel 1）：`greedy_sheet_batches` 提前排空不阻塞圆锥的正面侧翼而滞留正面中心，导致同一正面被拆为多个独立裁切透明组。 | `scene/face_order.rs` 在 `greedy_sheet_batches` 引入 $O(V+E)$ 跨桶后缀延迟调度（`compute_blocks_other` + 双队列排空 + 同桶相邻合批），保持非阻塞正面侧翼与中心在单一连续片内。单测见 `greedy_sheet_batches_keeps_non_blocking_front_flanks_united_with_front_center`；MuPDF 400 dpi 验收白缝清零。 |
| Type 4 渐变极掠射圆锥底缘出现深色锯齿黑边（`Type4ClipStressDemo` Panel 4）：`TriColorGrid::scan_row` 按画家序正序遍历并在首个近点短路，使共享底缘顶点采样到暗色背向底盖颜色填充 `0.5 pt` 外扩裙边。 | `visibility/clip_contour.rs` 将 `TriColorGrid` 改为逆序遍历并在 snap 阈值内优先选取最大索引（最前景画家序）三角形。单测见 `bleed_skirt_samples_frontmost_triangle_at_shared_rim_vertex`；MuPDF 400 dpi 验收黑边清零。 |
| 3D 圆锥箭头侧面轮廓在锥尖附近出现约 `2 pt` 断口（`SignpostDemo` / `04-default` 的 `F_{z1}`、`w_z`、`b_2`），以及示例内 `x_1`/`z_1`/`F_{z1}`/`b_2` 箭头三维穿模埋入招牌或钢柱导致轮廓遮挡与底缘咬口。 | `visibility/silhouette.rs::extend_crease_chain` 在连接点法线反向（$\mathbf{n}_1\cdot\mathbf{n}_2 \le 0$）处立即断链，避免跨锥尖插值翻转法线触发自遮挡；同步修正 `examples/{plain,core}/stress/SignpostDemo.hs` 中 `yf = -0.305`、`fz1Arrow`（`y = -0.30`）与 `dimB2`（`y = -0.255`）的三维净空。单测见 `cone_marker_horizon_has_no_near_apex_gap`；MuPDF 1600 dpi 全箭头验收清零。 |
| 复杂 3D 场景 SVG 体积约为同场景 PDF 的 6–14 倍（大量 PDF 专用裙边、冗余 `<clipPath>`、未合并的同色 bevel 三角形与逐段 `mesh_edge` 绝对坐标）。 | `mathdraw-export/src/svg/mod.rs` 跳过 `tri.is_skirt()`、合批连续不透明片（`blender_uv_sphere.svg` 消除 3,856 个冗余 `<clipPath>`）、放开 `use_bevel` 下连续同色 `<path>` 与同样式 `mesh_edge` 合并，并引入基于整型百分之一 pt（`quantize_c2`）的零漂移相对坐标编码（`m`/`l`/`z`）。单测见 `svg_merges_beveled_same_color_runs_and_batches_mesh_edges`；`rsvg-convert` 验收通过，`blender_uv_sphere.svg` `22.61 MB → 6.75 MB`（`-70.15%`），`04-default.svg` `1.08 MB → 604 KB`（`-44.27%`），`phase39_tuning_demo.svg` `1.33 MB → 849 KB`（`-36.30%`），`type4_clip_stress_demo.svg` `1.57 MB → 1.17 MB`（`-25.44%`）。 |
| 近相切双球 SSI 交线绕两圈或纯数值后备误判小环。 | `ssi.rs` 预测-校正联合限制投影改变量与切向转角，按起始切向法平面判闭；48 组复测中 24 组正则交圆全部单支闭合无折返，假环清零。 |
| 半透明 `PerFacet` 重叠区出现细碎黑弧或背面混色丢失。 | `scene::facet_layers` 改为从相机侧统计覆盖次数并按原画序从远到近合成，层内共享 Type 4 流并裁剪抗锯齿裙边；144 dpi 下直接 PDF 与 `TriKeepRaw` 像素差归零。 |
| 网格面与大量 3D 穿插遮挡体交错分批时，同网格共边 UV 线（`ParameterGrid`）消失或被后序同网格面覆盖一半变细，且不透明流被网格边/轮廓线反复打断导致 MuPDF/Chrome 出现白缝、杂色与秒级耗时。 | `face_resolve.rs` 修正同网格严格内部裁剪、将连续不透明段内已裁剪网格边推迟至段末（`defer_opaque_run_edges`），并以 `EdgeClipBvh`、父邻接继承与零克隆合批消除热点；`pdf/mod.rs` 将不透明 HLR 轮廓线推迟至 `flush_opaque_run` 末绘制（`svg/mod.rs` 兼容纯边批次）。回归测试 `shared_mesh_edge_survives_same_mesh_batch_split` 与 `pdf_shading_b` 全绿：`BlenderUvSphereDemo` `order_us` `4,635.6 ms` → `962.1 ms`、`pdf_export_us` `1,197.7 ms` → `215.3 ms`、Type 4 流 `17 → 1`；`17-grid-occluders`（512 表面遮挡体）Type 4 流 `32 → 1`；`16-pantheon-cutaway` Type 4 流 `128 → 5`，MuPDF 下白缝、杂色与半宽细线全部归零。 |
| 跨会话动画误取消、乱序冲刷状态污染与 `transformBox` 描边失真。 | 限制 `finishAnim`/`abortAnim` 仅由创建会话执行，乱序冲刷失败原子回滚；`transformBox` 默认完整保真路径方向、虚线相位与透明层序，0/非法色带参数报 `INVALID_ARG`。 |
| 跨 Mesh 穿插/循环 SCC 遇首对穿插即整簇回退 `split_component` 布尔差集，导致万神殿未拆分鼓壁 `order_ms` 达 70 s、外景达 31.9 s；以及 `i_overlay` 固定点量化导致选择性 FAS 验证误报薄条。 | 可见性局部求解重构：新增 `scene/order/face_pool.rs`（共享面池、唯一关系图与单一生产 `BvhIndex`）与 `scene/order/face_resolve.rs`（局部穿插切分与增量更新、波次 DAG 输出、贪心 FAS 排序 + 选择性裁剪 + `CONTOUR_SNAP_PT` 薄条校验 + 原子回滚 `local_full_difference` + 1D 显式网格边遮挡裁剪）。回归见 `bvh_matches_bruteforce_exactly`、`d_selective_fas_and_atomic_local_full_difference_on_three_cycle`、`d_penetration_split_invariant_under_unrelated_faces` 与 `d_unrelated_distant_faces_do_not_increase_crossing_splits`。5× 冷 / 2× 热 Release 实测：`15-pantheon-exterior` 冷态中位 `1.293 s` / 热态 `0.083 s`（`sum_order = 263.0 ms`, `peak_rss = 61.5 MiB`）；`16-pantheon-cutaway` 冷态中位 `1.048 s` / 热态 `0.067 s`（`sum_order = 123.8 ms`, `peak_rss = 48.8 MiB`）；`16-pantheon-unsplit` 冷态中位 `0.849 s` / 热态 `0.062 s`（`sum_order = 102.1 ms`, `peak_rss = 42.7 MiB`，较 74.08 s 提速 87×）。 |
| SVG 大场景输出逐三角形重复样式与长坐标文本导致万神殿外景 SVG 达 10.47 MB；合并带 bevel 描边三角形时共享顶点抗锯齿出现 `max_diff=52` 像素偏移。 | SVG 紧凑编码：`svg/mod.rs::emit_svg_tris` 引入紧凑坐标 `push_f2`、`<g>` 级 bevel 样式提升，并区分透明混合与不透明合批语义。单测见 `svg_lossless_compression_respects_bevel_and_translucent_semantics`；`rsvg-convert` 1×/2× 严格 0 像素差（`max=0, px=0`），万神殿外景/半剖/未拆分 SVG 原始体积分别降至 `5.99 / 4.17 / 3.71 MB`（`-42.8% / -39.2% / -39.3%`），gzip -6 降 `10.0%–11.3%`。 |
| 连续不透明批次独立裁剪引发跨缝漏底与 PDF Type 4 16 位 `f32` `/Decode` 漂移；裙边取色 $O(N_{\text{ring}} \cdot N_{\text{tris}})$ 线性扫描。 | PDF Type 4 着色与合批重构：`mesh_shading.rs` 改为 `f64` 固定可写出 `/Decode` 基准与默认 24 位编码，`pdf/mod.rs` 合并相邻合成等价不透明覆盖域，`clip_contour.rs` 引入 `TriColorGrid`；`pdf_shading_b.rs` 生产回读（含错配负例）与三引擎（Poppler 22.12 / MuPDF 1.21.1 / GS 10.00）36 组黑白底多 DPI 像素差归零，`06` Type 4 由 36 降至 1（PDF -13.5%），`16-pantheon-cutaway` 由 260 降至 128（PDF -16.2%）。 |
| 光滑锥面出现黑顶或假折痕。零半径环退化或常规共享法向导致尖点法向失真。 | 使用单点三角扇和单侧极限法向，边分类区分周期缝与真实折边。锥尖、倒锥、微截顶、方锥及点接触见 [boundaries.rs](../crates/mathdraw-core/tests/boundaries.rs) 和 `revolution-edges-demo`。 |
| 开边或圆柱底缘产生自遮挡虚线。单一偏置可能将硬折边推入物体。 | 光滑边、折边和开边分开偏置。见 `cylinder_bottom_rim_closes_with_smooth_silhouette`。 |
| 箱壁撕裂或内部曲线画序翻转。单一深度值无法表达局部覆盖。 | 平面对比和循环局部切分，回归含透明平板和不透明立方体。运行 `boundary_demo` 和 `luadraw-sugar-box-demo`。 |
| PDF 局部切分后出现异色细线。近共线三角形面积极小，防缝描边仍有固定宽度。 | 以屏幕空间的最长边对应高度滤除退化片段。裁剪补边方案用精确环和孔洞，保留立方体硬棱。运行 `boundary_demo` 和 `type4-clip-stress-demo`。 |
| 隐藏虚线跨透明层反复重置，逐顶点颜色的短划互相叠黑。 | 深度查询与 HLR 共用射线起点，虚线沿整条投影弧长保留相位。同曲线同绘制层先合成逐段 RGB，再施加一次透明度。回归见 [export_regression.rs](../crates/mathdraw-export/tests/export_regression.rs)。 |
| 贴花跨玻璃深度边界穿帮、色彩过暗或孔洞丢失；不透明墙面裁剪地板文字时在重合边残留零宽度尖刺或细线空洞。 | 使用局部覆盖分割、矢量偶奇裁剪、共享位图资源及整组透明度；不透明遮挡改为逐面精确三角形差集，并在 `decal::contours` 以 `SPIKE_PRUNE_PT` 滤除退化尖刺与细条。运行 `decal-visibility-demo` 与压测 `05` / `05-reverse`。 |
| 宿主几何体经布尔差/交或切分移除部分表面后，贴花仍悬空显示在切口或新切面上。 | `Decal` 保留宿主 `support_id`，渲染时若场景存在该 `support_id` 的活跃面片，`Cover::partition` 先按同侧存活宿主面片与视图射线深度邻近度对贴花求交裁剪，再执行前方遮挡体差集。运行 `visibility` 测试 `decal_clips_to_surviving_host_surface_after_boolean_cut` 与压测 `12`（`ChainedBoolDemo`）。 |
| 环面经线抬升后误报多解，跨缝出现长线。场景只有展开曲线时还曾漏掉遮挡边切分。 | 反查在局部候选经插值法向回投收敛时消除伪歧义，周期域显式断链。仅有 UV 曲线也构建必要的可见性索引。见 [visibility.rs](../crates/mathdraw-core/tests/visibility.rs) 和 `unwrap-visibility-demo`。 |
| 锥体箭头的轴线穿入锥身，或弯曲末端的底面和线段错位。 | 消隐前按弧长让出箭头长度，按场景需要选择弦对齐或底面切向对齐。运行 `phase39-path-arrow-demo` 和 `luadraw-villarceau-demo`。 |
| 平面切分时共面环或相切点导致错误封盖，布尔后折边变软。 | 切分统一归一平面与分类，封盖由开边环生成。按来源传递颜色及宿主，按边分类恢复折角。见 [audit_regression.rs](../crates/mathdraw-core/tests/audit_regression.rs) 与 `phase3-csg-demo`。 |
| GHC 直编报找不到 `Network.Socket`，已安装依赖实际位于 Cabal store。 | 示例默认使用 Cabal。直编模式需让 GHC 看到兼容的包数据库。两种构建从仓库根运行，以统一素材与产物路径。 |
| 马鞍面（波浪脊、螺旋管/三叶结内弯、花瓶颈部）与开放碗底轮廓断成虚线。原实现用平均曲率 $\sum(\mathbf{p}_i-\mathbf{c})\cdot\hat{\mathbf{n}}_i$ 误判凹凸且 `ConcaveSmooth` 偏移为 0。 | 改用面内梯度径向曲率 $\kappa_r = \nabla_T g \cdot \mathbf{v}$；`ConcaveSmooth` 主射线零法向偏移（防孔唇泄漏）+ 带短射线穿壁守卫的 $-\hat{\mathbf{n}}$ 回退（保开放曲面背面实线）。回归见 `open_bowl_backside_and_saddle_neck_silhouettes_stay_visible` 与 `sphere_cylinder_borehole_has_no_concave_leak_and_closes_smooth_seam`。 |
| `BoolUnion(sph, cyl)` 圆柱壁多出竖直虚线、`BoolIntersect` 左缘残留黄色虚线、`SectionIntersectionDemo` 圆锥-圆柱右缘轮廓缺口（`tri=1207` 折叠窄条翻转法向 $180^\circ$）。 | `boolean.rs::finalize_raw_manifold` 对真解析光滑曲面（`has_implicit_eval() && SmoothCurved`）按整个 `SurfaceId` 面积加权投票确定定向并直接赋精确解析法向；同源解析光滑内边不判折痕（排除无解析隐式求值的 `SampledGrid`，从而保留 `RuledRodsDemo` 的 8 边扫掠杆棱线）。 |
| 单壁镂空盒（`PerforatedCubeDemo` 左图）洞内背面棱线消失。原 `SampleKind::Crease` 仅沿外法向偏移，将背面棱线光线推入盒壁外侧。 | 在 `is_back_crease_visible` 中对背面折痕（$\mathbf{n}_{\text{pick}}\cdot\mathbf{v} < 0$）增加内腔侧 $-\mathbf{n}_{\text{pick}}$ 二次探测，单壁内腔恢复可见，封闭实心盒背面仍严格隐藏。 |
| 斜切圆环顶部浅掠射角截口断线，透视转弯处出现折痕。 | Manifold 接入参数网格与平面的交线验证，重建时恢复可唯一求得的来源法向。视图轮廓和截口使用同一转接判据。原 72×40 网格的 174 对截口点全部通过校验，未发生位移。 |
| 半透明球壳（`LuadrawSphericalRegionsShellDemo`）手画 `horizCurve` 顶部弦高自遮挡断口，以及改用统一轮廓后背面 S 形接缝变成不透明黑线；`SectionIntersectionDemo` 中图半透明橙色插塞后的圆锥交线未变虚线。 | 删除手画外圆改用统一模型轮廓，并将上述两例的 `outlineVisibility` 设为 `HiddenLine`（`OpaqueOnly` 下半透明前壁不遮挡后侧轮廓），使后侧接缝正确被前壁遮挡并走半透明衰减或虚线样式。 |

### 性能基线

- **统一内核重构后实测基线（Release `mathdraw-daemon` + `ghc -O1`，含 PDF + SVG 双导出）**：
  - `LuadrawSphericalRegionsShellDemo`（厚度球壳，5 次布尔共 `131.4 ms`）：冷执行 **`465.0 ms`** / 热执行 **`114.3 ms`**（热态 `render_us = 0.05 ms`），`projected = 37,908`（`order_us = 124.7 ms`、`finish_us = 48.5 ms`），PDF + SVG 导出 `20.6 + 41.6 ms`；
  - `LuadrawSphericalRegionsZeroThickDemo`（零厚贴布）：冷执行 **`565.2 ms`** / 热执行 **`565.1 ms`**（daemon 侧仅 `~33 ms`，其余 `~530 ms` 为 Haskell 端四片球面三角网纯 CPU 构造）。
- **30 fps × 10 s（300 帧）曼德博罗深度放大动画边界压测（2 核 CPU，实测对比）**：
  - **MathDraw 原生管线**（`mandelbrot-mdva-stress`，`examples/core/stress/MandelbrotMdvaStressAnim.hs`，`assetPixels` + `exportAnimHtmlParWith` + `PolicyPreserveAssets` + 预缓存 LaTeX HUD，480×300 × 300 帧）：总耗时 **`176.93 s`**（`589.75 ms/帧`，`1.70 fps`），产出 `.mdva` **`88.60 MB`** / 单文件离线 `.html` **`97 MB`**。其中 300 帧矢量 HUD 与公式流压缩后仅 **`1.68 MB`**，而 300 张高熵分形位图在 MDVA 中逐帧无损 PNG 编码占掉 **`98.1%`** 体积与主要耗时。
  - **纯 Haskell `-O2 -threaded` 直出 RGB24 管道给 `ffmpeg`**（`mandelbrot-ffmpeg-stress`，`examples/core/stress/MandelbrotFfmpegStressAnim.hs`，640×400 × 300 帧，H.264 CRF 18）：像素数提升 **1.78×** 的前提下总耗时降至 **`83.62 s`**（`278.73 ms/帧`，`3.59 fps`），输出 `.mp4` **`15 MB`**。
  - **结论与边界定位**：MDVA v1.1 的优势在纯矢量帧（数千条路径与公式帧可压缩至数 MB 级离线播放）；高熵全帧像素流与视频编码天然属于外部编码器（如 `ffmpeg`）的职责范畴。两例均已接入 `scripts/render_animations.py`（可通过 `--profile sample --filter mandelbrot` 快速验证）。**MathDraw 不会专门改进/增加位图（视频）接口或性能，它们只是 MathDraw 探索边界的产物。**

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
python3 -B scripts/verify_all.py
python3 -B scripts/render_demos.py
```

改动字形、二维贴印或 PDF 时再运行 `python3 -B scripts/audits/check_text_exports.py --out target/text-audit/after`。通用导入回归使用 `python3 -B scripts/text_audit/atlas.py`，需先构建 release daemon。Lab 的复验步骤和依赖见[文字排版与字形几何](../lab/evidence/text-studies.md#独立复验)。

示例脚本还会运行 Rust 测试与 Haskell `DualSpec`（含实时 daemon 集成测试），由脚本启动临时 daemon。通过独立套接字避免干扰正在运行的服务，必要时用 `--socket` 指定空闲路径。默认使用 Cabal 构建全部匹配的 Haskell 目标，也支持 `--use-ghc`。后者要求 `ghc-pkg` 或 `GHC_PACKAGE_PATH` 能找到 `network` 等依赖。

Rust 示例目标为 `mathdraw-export`、`phase1_demo`、`boundary_demo`。Haskell 目标由脚本从 [mathdraw-examples.cabal](../examples/plain/haskell/mathdraw-examples.cabal)与 [mathdraw-core-examples.cabal](../examples/core/haskell/mathdraw-core-examples.cabal)（自动并入纯 Core 示例，如 `SurfaceSplitDemo.hs`、`SectionIntersectionDemo.hs`）动态发现。脚本支持 `--filter`、`--skip-rust-build`、`--skip-rust-demos` 和 `--skip-haskell`。例如只重跑贴花示例：

```sh
python3 -B scripts/render_demos.py --skip-rust-build --filter decal-visibility
```

各示例的输出路径由示例源码声明。脚本检查是否刷新且非空，并在测试模式下解析 PDF、SVG 根节点和 GLB 头及数据块。缺少 `pdfinfo` 会提示跳过 PDF 解析。[review/](../review) 汇集用于检查画序、透明度和排版的输出。

### MDVA 动画示例

`scripts/render_animations.py` 默认生成下表的短样片（`--profile sample`），完整导出使用 `--profile full`。两档分别写入 `review/animations/sample/` 和 `review/animations/full/` 下的样例目录。同一目录中有自包含 HTML、配套 MDVA 及示例实际导出的关键帧。HTML 可直接在浏览器打开。

| 目录与源码 | 短样片 | 完整版 |
| --- | --- | --- |
| [rust-mug](../examples/rust/examples/mug_to_torus/main.rs) | 20 帧 | 1200 帧，60 fps |
| [haskell-mug](../examples/plain/haskell/mug_to_torus/MugToTorus.hs) | 20 帧 | 1200 帧，60 fps |
| [genus-morph](../examples/plain/haskell/GenusMorphAnim.hs) | 12 帧 | 600 帧，30 fps |
| [sphere-eversion](../examples/plain/haskell/SphereEversionAnim.hs) | 12 帧 | 288 帧，24 fps |

```sh
python3 -B scripts/render_demos.py
python3 -B scripts/render_animations.py
python3 -B scripts/render_animations.py --profile full
python3 -B scripts/render_animations.py --filter sphere-eversion
python3 -B scripts/render_stress.py --figure 10 --format svg
```

三个 Haskell 动画通过 Lab 的 Runner 封装 HTML，构建器在独立的 `lab/cabal.project` 环境编译，根项目保持隔离。Rust 示例需要 Cargo 的 example 目标，若使用 `--skip-rust-build` 请先运行 `cargo build --release --locked -p mathdraw-examples --example mug_to_torus`。动画导出检查文件头、帧率、索引、帧数和 HTML 封装。`--test` 在 Node.js 可用时还会调用仓库播放器逐帧解码并逐字节比对内嵌数据。浏览器播放和缩放效果另行目视审阅。

### 准备场景与逐帧输出

`prepareScene` 验证场景和依赖并生成场景内稳定的网格节点 ID。`measurePreparedFrame` 与 `renderPreparedFrame` 接收相机、刚体姿态和材质，按准备时的基准状态独立求值。每帧仍走现有几何放置、裁剪、投影、消隐与画序。帧面板最后一个引用释放后回收。准备场景和帧面板在预算不足时以 `CACHE_BUDGET_EXCEEDED` 拒绝提交，单帧渲染的临时分配另计。接口边界见[原语接口](PRIMITIVES.zh-CN.md#29-准备场景与帧)。

同一帧可在一个作用域内输出到多个后端。十二面体示例将 70 张矢量帧封装为单文件 SVG，通过离散的 SVG `<animate>` 切换帧组，帧 ID 与相应引用各自隔离，首帧默认可见。播放帧率由上层封装决定。[README 动画](../assets/animations/dodecahedron-unfolding.svg) · [源码](../examples/plain/stress/DodecaNetDemo.hs)

轨道观测台示例展示准备场景、姿态与材质更新、逐帧资源回收及 FFmpeg 视频编码。[示例与复现命令](OBSERVATORY.md)

[平面绘图示例](../examples/plain/haskell/DrawOnPlane.hs) 使用同一平行投影绘制四个平面的网格、曲线和字形轮廓。启动 daemon 后运行 `cabal run exe:draw-on-plane`，输出 `review/draw-on-plane.pdf` 和同名 SVG。默认通过 TeX 查找 Latin Modern Math，也可用 `MATHDRAW_MATH_FONT` 指定支持数学字符的字体文件。

### 原语压测与合册审阅

独立 Cabal 目标 `mathdraw-stress` 使用公开 API。压测样例位于 `examples/plain/stress`（纯微核对照版位于 `examples/core/stress`）。以下命令分别跑轻量集、全尺寸 PDF 和单图重复测量。

```sh
python3 -B scripts/render_stress.py
python3 -B scripts/render_stress.py --full
python3 -B scripts/render_stress.py --figure 3 --format svg --cold 5 --warm 2
python3 -B scripts/render_stress.py --figure 14
python3 -B scripts/render_stress.py --figure 14 --format svg
python3 -B scripts/audits/check_stroke_exports.py
python3 -B scripts/assemble_review.py --run
```

合册需要支持 JSON v2 的 qpdf。默认从已生成的样张合并到 `review/mathdraw_demos.pdf`，同时写出 `mathdraw_demos.index.tsv`，列出源文件、起始页和页数。每份 PDF 都有跳往首页的书签。顶层按 Plain 与 Core、Rust、压力测试、Lab、文字与公式、描边、动画关键帧分组。脚本按每页可见裁剪框等比缩放，默认宽 600 PDF 点（72 点为一英寸），高度随原比例变化。书签和等宽处理使用 qpdf，页面仍保留原来的矢量和文字。原始单页及播放器单独保留。

```sh
python3 -B scripts/assemble_review.py --run --strict
python3 -B scripts/assemble_review.py -o review/my-review.pdf --width 720
python3 -B scripts/assemble_review.py --only lab --only text --original-width -o review/type.pdf
python3 -B scripts/assemble_review.py --only stress --figure 14 --only stroke -o review/pens.pdf
python3 -B scripts/tests/test_review_assembly.py
```

`--run` 重新生成所选类别，只收录此次刷新的文件。`--strict` 要求所选类别有输出且压测未报错。无 `--run` 时只合并已有文件。`-o` 相对仓库根解析，`--filter` 按最终 PDF 路径筛选。可重复指定 `--only demo|rust|stress|lab|text|stroke|animation`。`--full` 切换压力测试档位，动画档位独立使用 `--animations sample|full|off`。合册只纳入动画自带的 PDF 关键帧。默认 smoke 不含交互式 PDF 动画。选中带表单控件的交互式 PDF 时，合册保留静态屏幕外观，原文件仍供单独播放。带不支持的批注的外部文件可用 `--original-width` 保留页面尺寸。

文字组运行[原生文字检查](../scripts/audits/check_text_exports.py)、[八份 Lab 作品及定位字形](../lab/scripts/TextStudies.hs)和[公式对照](../lab/scripts/FormulaProof.hs)，使用 Poppler、Python 的 msgpack、fontTools、Pillow、所需字体和 TeX 工具。实时对照需要[已核对的 rtex、STIX、LuaLaTeX 和 Typst](../lab/evidence/formula-backends.md)，也可指定 `--formula replay` 使用录制的布局或 `--formula off` 跳过公式对照。自动模式在 rtex 或 Typst 缺席时选择回放，实时运行失败会明确报错。描边组三份独立样张由 [check_stroke_exports.py](../scripts/audits/check_stroke_exports.py) 生成。第 14 号压测的六张极限页和 Lab 几何标记分别保留在原分组，历史合册不重复纳入。Lab 分组由 `scripts/render_lab.py` 调用 `lab/scripts/check_lab.py` 的 `review_jobs` 统一渲染，包含两层出版主题示例（`18_theme_showcase`，验证 `MathDraw.Lab.Theme` 的 `FigureTheme + PlotChrome` 三预设）、二维尺规作图示例（`19_euclid_showcase`，验证 `MathDraw.Lab.Euclid` 的三角形中心、圆内外裁切与 LaTeX 标注）、进阶反演/双曲几何示例（`20_advanced_euclid`，验证阿波罗尼奥斯垫片、庞加莱圆盘 $\{5,4\}$ 铺砌与庞斯莱闭合包络）、声明式几何约束求解示例（`21_geometric_scene`，验证 `MathDraw.Lab.GeometricScene` 的对偶数 LM 求解器、`RandomInstance` 多实例采样、`GeometricSolveValues` 与 `FindGeometricConjectures` + 吴方法自动定理证明）与密集标签自动避让示例（`22_auto_label_showcase`，验证 `euAutoLabels` 在 33 标签阿波罗尼奥斯图上的零重叠自动排版）。

运行器从 `mathdraw-stress --list-cases` 取得图号、变体、档位和产物清单。新增用例在 Haskell 侧登记。2400 帧装配动画通过 `python3 -B scripts/render_stress.py --figure 13 --format mp4 --timeout 900` 显式运行。样例逐帧导出 SVG，再用带 librsvg 和 libx264 的 FFmpeg 编成 120 fps 的 MP4。FFprobe 校验帧数、帧率和时长。

每个冷态样本使用独立 daemon，热态重新连接同一服务。输出路径在启动时打印。环境、日志和 JSONL 记录位于 `target/stress/`，首次成功输出复制到 `review/stress/`。客户端采样与编码合并计时，往返包含服务端工作，禁止与内层计时相加。RSS 为 Linux 进程高水位，热态服务端沿用该进程累计高水位。图 4 同时输出默认与工程图模式。图 5 的 `05-relief` 从法语墙取一段文字做平面浮雕特写，PDF 组同时导出实体 GLB。图 7 使用 PSTricks 源文件的几何和配色。图 12（`ChainedBoolDemo`）以三联图依次展示同一球体经 `BoolUnion` → `BoolDifference` → `BoolIntersect` 三步链式布尔及多层表面贴花裁剪。

同一页中重复引用同一份不可变的已渲染面板时，PDF 以 Form XObject、SVG 以 `<use>` 复用绘制内容。每个位置仍独立平移，保留视口裁剪与边框。导出器只比较面板引用，不能由三维模板相同推断投影、光照和遮挡相同。

像素场使用 MessagePack bin，单图原始载荷最多 128 MiB。显示尺寸、像素排列、插值和内容共同决定面板缓存键。PDF 与 SVG 分别写图像及 PNG。双文件出版由同一布局结果生成页面和文字坐标，`TexLabel` 在所属面板内裁剪。图 4 的出版校样依赖 `pdflatex`、`graphicx` 和 `trimclip`。

独立实验按输入隔离。运行 `cargo run --release --locked --example data_cost -- instances 1000` 测实例展开。把末两个参数改为 `obj 1000000`、`uv 1000000`、`ascii 1000000` 或 `stl 1000000` 测导入。运行 `cargo test --release --locked -p mathdraw-examples --tests -- --nocapture` 检查折线与隐式网格实验。`python3 -B scripts/audits/probe_pdf_shader.py` 仅生成离线兼容性样本到 `target/stress/pdf-shader/`，阅读器返回成功也需检查诊断与数值。大网格测试与计时测试分开运行。

### 发布与安装验收

```sh
python3 scripts/package_release.py
python3 scripts/tests/test_release.py
```

发布验收脚本需要 Python 的 `msgpack` 包，用于连接临时安装的 daemon，执行 Core RPC 11 握手、建球、区域平面/拉伸、旋转封口缓存隔离、作用域与 SSI 请求。首发打包目标为 Linux x86-64。输出位于 `target/dist/`，包含运行时归档、Haskell 库源码归档和 SHA-256 清单。运行时包只分发生产程序、文档、最小 Cabal 模板、CAS 适配器示范及许可和清单。Giac、GHC、Cabal 和所选排版工具由目标环境提供。

安装器校验清单并写入版本化目录。`<prefix>/libexec/mathdraw/<version>/` 存放配套程序，`<prefix>/share/mathdraw/<version>/` 存放模板、库、文档和适配器。通过离线自检后切换 `bin/mathdraw`。升级用同一前缀，`python3 install.py --activate <version>` 可重新校验并切换版本，`--uninstall <version>` 校验后删除所属文件，改动过的文件会阻止卸载。切换后重启服务。

`mathdraw --check` 用私有套接字验证真实 Giac、两次绘图会话、几何与消隐、公式和离线模板输出。指定 `--cas-adapter` 时会额外验证适配器。`--strict` 将缺失可选排版工具等警告提升为失败，完整发布要求两套公式都能出图。退出码 0 表示必需项通过，1 表示检查失败，2 表示参数错误。发布测试还验证安装、版本切换、拒绝破损或被篡改的文件和卸载流程。

后续规划（CMYK、弹性胶水、四阅读器验证矩阵、SSI 降级可见性与 `MathDraw.Std` 路线）见 [ROADMAP.md](ROADMAP.md)。

### 内核实现约定

**描边接口契约**：`StrokeStyle` 显式携带 `LineJoin`、`LineCap` 与 `miter_limit`，`AssetFlattenSpec` 仅控制曲线离散步数。直接描边保留数学路径，PDF 与 SVG 共用几何语义，填充与描边透明度分开。矢量资产在局部坐标按虚线、轮廓展开、变换、填充规则合并、归一化的次序处理。投影视轮廓保留链边界，独立网格边按独立子路径绘制；物理端点和描边对齐由 Plain 负责。[描边复验入口](../scripts/audits/check_stroke_exports.py)

**原生文字与 PDF 接口契约**：核心层提供字体与单段塑形、字形度量和轮廓、语义文字资产及其资源引用，以及统一的 `shipoutPdf` 策略与报告接口；普通文字的便捷构造和默认预设由 Plain 提供。[文字导出复验入口](../scripts/audits/check_text_exports.py)

定位字形增补同批批准 `glyphRunFromPositioned` 和必要的数据类型，复用相同的 run、快照及租约。realtime-tex 的协议和进程只属于 Lab。二维叠层按输入次序绘制，每层按 `overlayNodes` 依次绘制路径、贴印与子组。普通场景与准备场景共用此规则。[定位字形与公式验收](../lab/evidence/formula-backends.md)

Haskell 的 `MathDraw.Core` 原语已冻结。实体切分在提交结果前执行数值精度和拓扑一致性检查。离线动画的性能以具体场景为准。[轨道观测台示例与测量数据](OBSERVATORY.md)

- **显式拓扑与边语义**：`TriMesh3D` 携带 `TopologyMap`（`Identity | Indexed`）与稀疏确定性 `EdgeTable`（`EdgeRole`、`EdgeConstraint`、`EdgeReconstruction`、`ViewEdgeOrigin`）。Manifold、LightCut 与视锥裁剪统一写入边语义与视图裁剪标记（`ViewEdgeOrigin::ViewClip`）；`visibility/silhouette.rs`、`scene/mesh.rs` 与 `geometry/rotation.rs` 直接消费拓扑和边表，仅对 `EdgeReconstruction::Verified` 的光滑交线子链执行 Bézier 拟合，`Locked` / `Discrete` 边严格保直。
- **切分两半的共享界面与边界验证**：平面切分（Manifold 与 LightCut）只创建一份数学平面支撑（`support_id`），正负两半通过 `FaceSource.flipped` 记录相反定向；`boundary.rs` 对 Manifold 使用 27 邻桶双向唯一配对与反向片边界核对，对 LightCut 使用源边事件与有向截边检查。两条路径均检查双侧位移预算、一环法向、局部接触并原子回滚。Manifold 原始界面回滚后逐面检查双向覆盖，LightCut 在回投后共用一次封盖三角化；隐式切刀显式分类人工 AABB 闭合面并拒绝 `ARTIFICIAL_CLOSURE_INTERSECTION`。
- **仿射变换、保留域与编译后的数值求值**：`AffinePlacement` 全链路可失败原子校验；`RetainedDomain` 取代布尔标记并显式拒绝 `UnresolvedTrim`；生产热路径统一使用编译态 `NumericFunction` + 可复用 `NumericWorkspace` 与尺度鲁棒 `normalize_implicit_eval`；`GridSurface` 明确双线性偏导契约。参数网格与平面求交只在参数可唯一恢复且局部横截成立时提交，移动限制在唯一来源单元内。已满足残差门槛的网格边界点逐个复核相邻单元及周期接缝，可原位提交。
- **共享资源记账、作用域清理与协议版本**：`DaemonCache` 对网格共享定义按 `Arc` 分配身份跨条目去重，预留惰性格点索引预算，编译程序容量计入共享字节；Haskell `withScope` 以 `mask` + `onException` 保证异常安全与正常清理失败可见；CLI `--version`、安装 `manifest.json`、守护进程握手与 Haskell 客户端统一对齐 `Core RPC 11, CAS 2`（由 `scripts/check_hygiene.py` 同时校验 Core RPC 与 CAS 协议版本一致性）。
