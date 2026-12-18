# MathDraw 几何与画序优化实测记录（`perf/geometry-studies`）

本文档记录按 `perf/OPTIMIZATION_PROPOSAL.md` 分阶段推进的同机性能对照、画面验收与回归测试结果。

## 测试环境与口径

- **测试机**：2 核 Linux VM，Rust Release 优化构建（`cargo build --release --locked -p mathdraw-daemon -p mathdraw-cas-worker`），同一份已编译的 Haskell 示例二进制。
- **测速脚本**：`python3 -B perf/run_demo.py <daemon> <demo> <out> --runs N --timeout 35`，开启 `MATHDRAW_PROFILE=1`。
- **冷/热口径**：冷测每轮重启独立 daemon（每阶段跑 3 轮取中位数）；热测在同一 daemon 内跑 `--runs 2` 取第 2 轮（含文件导出）。

---

## 汇总对照表（四球壳，同机 Release）

| 阶段 | 切刀 | 冷执行中位数 (ms) | 热执行 (ms) | 四次布尔交集 (ms) | `order_us` (ms) | `finish_us` (ms) | `render_us` (ms) | `projected` 三角数 | PDF / SVG 导出 (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 基线 (`74c3c7d`) | 原切刀 | 1566.8 | 214.5 | 330.8 | 714.3 | 289.4 | 1053.2 | 77,620 | 29.8 / 81.5 |
| 阶段 1（直边线性修复） | 原切刀 | 1616.5 | 164.2 | 330.8 | 734.1 | 290.9 | 1067.1 | 77,620 | — |
| 阶段 2（面级画序快路径） | 原切刀 | 615.1 | 63.9 | 330.8 | 93.8 | 32.3 | 165.2 | 24,926 | 12.9 / 22.5 |
| **阶段 2 + 阶段 3** | **两圈切刀（默认）** | **414.9** | **63.9** | **110.1** | **88.9** | **32.3** | **157.5** | **24,920** | **12.8 / 25.9** |
| **阶段 4（全套收官）** | **两圈切刀（默认）** | **414.9** | **64.2** | **~110** | **92.8** | **31.9** | **~160** | **24,920** | **~13 / ~26** |
| 阶段 4（全套，复现对照） | 原切刀 (`--orig-cutter`) | 665.6 | 64.4 | ~331 | 94.4 | 33.2 | ~165 | 24,926 | ~13 / ~23 |

- 相比 `74c3c7d` 基线，阶段 2 + 阶段 3 联合落地后：
  - **四次三维布尔交集**：`330.8 ms -> 110.1 ms`（**提速 3.0×**，远优于 `<= 250 ms` 门槛）
  - **二维画序 `order_us`**：`714.3 ms -> 88.9 ms`（**提速 8.0×**，优于 `<= 200 ms` 门槛）
  - **渲染收尾 `finish_us`**：`289.4 ms -> 32.3 ms`（**提速 9.0×**）
  - **完整冷执行**：`1566.8 ms -> 414.9 ms`（**提速 3.78×**，远低于 `<= 1 s` 目标）
  - **完整热执行**：`214.5 ms -> 63.9 ms`（**提速 3.36×**）

---

## 阶段 1：恢复硬棱、开边与来源不明折线的线性输出

- **改动文件**：`crates/mathdraw-core/src/visibility/silhouette.rs`
- **改动摘要**：
  - 在 `project_edges` 恢复 `polyline_to_linear_beziers`，移除对折痕与开边的全局 Taubin 平滑及无条件 Bézier 拟合；视向轮廓（`extract_smooth_silhouettes_*`）继续走原有独立光滑拟合路径。
  - 新增单测 `polyhedral_shallow_turn_edges_stay_strictly_linear`：构造投影转角分别为 15°、30°、40° 的多面体直边，断言所有输出 Bézier 控制柄法向偏移 `< 1e-9 pt` 且硬角顶点精确锁定（`< 1e-5 pt`）。
- **验证**：`scripts/check_hygiene.py` 通过（88 个 Rust 文件）；`cargo test --release --workspace --locked` 157/157 通过（含圆柱底缘闭合回归）。
- **实测样本**：冷执行 3 次 `1717.2 / 1567.8 / 1616.5 ms`（中位数 `1616.5 ms`），热执行 `164.2 ms`。

---

## 阶段 2：网格级 SCC 内面级画序快路径

- **改动文件**：`crates/mathdraw-core/src/scene/face_order.rs`（新增）、`crates/mathdraw-core/src/scene/order.rs`、`crates/mathdraw-core/src/scene/mod.rs`
- **改动摘要**：
  - 仅在网格级 SCC（`group.len() > 1`）内触发 `try_face_order_scc`，无环网格继续走原有零开销路径。
  - **面级 DAG 校验（`build_face_dag`）**：复用 `Face`（正交线性视深 / 透视倒深度）与屏幕 `Index`，带候选对预算上限（`MAX_FACE_CANDIDATE_PAIRS = 4_000_000`）；检测到重叠区内深度反转（真交叉）或非平凡面级 SCC 时立即回退。
  - **两级透明组保序发射**：
    1. 优先校验严格现有合成作用域（`try_strict_scopes`：`WholeObjectGroup` 整体不可拆，`PerSheetGroup` 按前/后两片聚合），无环时直接按拓扑序输出并保留原始 clip contours。
    2. 若因空心薄壳前后半球同属一个 `front_tris`/`back_tris` 而在严格聚合下成环，且组内所有网格均满足 `can_split_sheets`（不拆半透明 `WholeObjectGroup`），则执行极大连通片贪心 Kahn 拓扑批排（`greedy_sheet_batches`）：优先背面片、按当前就绪批次最大化一次排空同 `(mesh, sheet)` 的连续就绪面，避免原型中按最长路 `rank` 切碎连续曲面导致的内部分割发丝缝。
    3. 每个原始网格的 `smooth_silhouettes` 与 `hidden_smooth_silhouettes` 统一保留在拓扑序最前（最后绘制）的片上，避免隐藏虚线被前景半透明层遮挡。
  - 新增单测 `face_order_preserves_whole_object_group_and_falls_back_on_crossing`，验证真实交叉四边形正确回退到 2D 切分。
- **验证**：
  - `scripts/check_hygiene.py` 通过（89 个 Rust 文件，函数 `<= 100` 行，嵌套 `<= 3`）；`cargo test --release --workspace --locked` **158/158 通过**。
  - **四球壳视觉与像素复核（288 DPI）**：面级原型 `prototype.png` 中绿色背面片内部的锯齿状发丝接缝已彻底消除；与 `74c3c7d` 差异热力图确认主球面区域一致，差异仅集中在 `74c3c7d` 回退 `split_component` 时同壳前后壁未分离的局部自重叠区（阶段 2 使四块壳的前后壁透明叠加完全一致）。
  - **`SurfaceSplitDemo` 视觉回归**：3 个面板（含 Panel 2 真实穿插回退路径、黄色与灰色隐藏虚线）全部正常渲染，整图耗时 `514.5 ms`。
- **实测样本**：冷执行 3 次 `615.1 / 614.8 / 615.2 ms`（中位数 `615.1 ms`），热执行 `63.9 ms`。

---

## 阶段 3：降低三维布尔候选量（两圈共面细分切刀）

- **改动文件**：`examples/plain/haskell/LuadrawSphericalRegionsShellDemo.hs`
- **局部像素差异归因（288 DPI，1392×1392 共 1,937,664 像素）**：
  - 在阶段 2 基础上对比原切刀与两圈切刀输出：仅 **28 个像素**（占 **0.0014%**）通道差值 `> 32`，集中在 `x=614–618, y=817–818`（8 像素）与顶部黑线边缘 `x=792–810, y=161–164`。
  - 8× 像素放大与 RGB 核查确认：**全部差异均来自 `rad + 0.004` 处黑色 `Curve3D` 接缝曲线（RGB `10/20`）的亚像素 HLR 擦边可见性翻转**——原切刀在 `(616, 817)` 处黑线边缘有 1 像素微小缺口，两圈切刀反而更平滑；球面填色、透明叠加与几何拓扑（3D 面数同为 `13,838`）完全无损。
- **改动摘要**：
  - 将 `examples/plain/haskell/LuadrawSphericalRegionsShellDemo.hs` 默认切刀升级为在 `0.875R` 与 `1.125R` 处共面细分的两圈锥体（不改变锥面、锥尖与外封盖几何），同时保留 `--orig-cutter` 命令行参数及 `perf/cad_cae/experiment/LuadrawSphericalRegionsShellDemo.hs` 作为原切刀独立复现入口。
- **验证**：
  - `ghc -O1 -Wall -Werror -XHaskell2010` 零警告编译通过；`--orig-cutter` 复现开关已实测跑通。
  - 四次布尔交集 `geometry_us` 从 `330.8 ms` 降至 **`110.1 ms`**（其中双向 `Intersect12` 仅 `60.0 ms`）。
- **实测样本**：冷执行 3 次 `414.9 / 415.2 / 364.7 ms`（中位数 **`414.9 ms`**），热执行 **`63.9 ms`**。

---

## 阶段 4：保留截边来源与双向 0.1 pt 误差控制的自适应拟合

- **改动文件**：
  - `crates/mathdraw-core/src/geometry/tolerance.rs`（集中定义 `ScreenTolerancePt::CREASE_FIT_ERR_PT = 0.1`、`CREASE_FIT_HANDLE_MIN_RATIO`、`CREASE_FIT_HANDLE_MAX_RATIO`）
  - `crates/mathdraw-core/src/geometry/mesh.rs`（新增 `SurfaceKind`、`FaceProvenance`、`fresh_source_id()` 与 `TriMesh3D::face_provenance`，球体标记 `SmoothCurved`，仿射变换保持来源）
  - `crates/mathdraw-core/src/geometry/rotation.rs`（圆柱/圆锥/圆台侧壁标记 `SmoothCurved`，上下底面封盖各自标记 `Planar`）
  - `crates/mathdraw-core/src/primitives/solids.rs`（多面体共享单一 `source_id` 并标记 `Planar`，既保证 `Planar-Planar` 严格走直线，又保留 Manifold 共面简化不膨胀面数）
  - `crates/mathdraw-core/src/operations/lightcut.rs`（平面切割保留原面来源，新建封盖面标记 `Planar`）
  - `crates/mathdraw-core/src/operations/boolean.rs`（通过 `Manifold::reserve_ids(1)` 与 `MeshGL64::face_id` 传递 `source_id`，在 `boolean_meshes_with` / `split_by_mesh_with` / `split_by_plane_manifold` / `split_by_implicit_with` 中准确还原面来源）
  - `crates/mathdraw-core/src/visibility/crease_fit.rs`（新增自适应三次 Bézier 拟合器：含 Newton 重参数化测距、双向屏幕误差检查——折线顶点与线段中点到曲线、曲线 7 点采样到折线以拦截控制柄过冲——超差递归分段或回退直线）
  - `crates/mathdraw-core/src/visibility/silhouette.rs`（仅当折痕为流形双面边、两侧 `source_id` 不同、均非 `Unknown` 且至少一侧为 `SmoothCurved` 时进入拟合；组链时在度 `!= 2` 的分叉/T 结点、来源切换点、尖角与 HLR 可见性切换点严格锁死端点）
- **自动折痕与视觉验收（四球壳示例关闭了自动轮廓并使用手工 `Curve3D` 接缝，因此自动截口光滑性专门通过开启自动轮廓的用例验证）**：
  - **定向单元测试（新增 3 项，全量 161/161 通过）**：
    - `box_boolean_creases_stay_strictly_linear`：双盒布尔差集的全部可见/隐藏折痕曲率偏差 `< 1e-9`（严格直线）。
    - `sphere_lightcut_emits_bounded_smooth_beziers`：球面 `LightCut` 截口圆输出压缩后的光滑三次 Bézier，全曲线与解析圆径向误差 `<= 0.25 pt`（相对网格折线双向误差 `<= 0.1 pt`）。
    - `oblique_cylinder_cut_and_sphere_cylinder_boolean_emit_smooth_seams`：斜切圆柱与球-圆柱布尔差集截口均输出误差受控的光滑 Bézier 曲线。
  - **`SurfaceSplitDemo`（开启自动轮廓，300/600 DPI 视觉与体积对比）**：
    - 导出体积较阶段 2 **更小**：PDF `353,971 B -> 344,054 B`（-9.9 KB），SVG `4,973,811 B -> 4,959,180 B`（-14.6 KB）。
    - **Panel 1（球-平面 LightCut）** 与 **Panel 2（球-圆柱布尔 + 透明叠加 + 虚线）**：600 DPI 放大检查确认截口顺滑、与填色边界严丝合缝、无过冲无裂缝。
    - **Panel 3（隐式波面分割，未知来源切刀）**：与阶段 2 像素差值 **`max_diff = 0`（0 像素变化）**，严格保守走直线。
- **规范与性能回归验收**：
  - `python3 -B scripts/check_hygiene.py` 通过（90 个 Rust 文件，`<= 100` 行/函数，嵌套深度 `<= 3`）。
  - `cargo test --release --workspace --locked -j 2` 全部 **161/161** 通过。
  - **四球壳性能无回退**：两圈默认冷执行 `414.9 / 414.9 / 414.8 ms`（中位数 **`414.9 ms`**，相对基线提速 **3.78×**），热执行 **`64.2 ms`**，`faces = 13,838`、`projected = 24,920`、`order_us = 92.8 ms`、`finish_us = 31.9 ms`；原切刀冷执行 `665.6 / 666.1 / 615.3 ms`，热执行 **`64.4 ms`**，`order_us = 94.4 ms`。
---

## 第二轮修复与内核下沉（在 `f42251e` 基线上）

### 1. 斜切圆柱 LightCut 轮廓缺口修复

- **改动文件**：`crates/mathdraw-core/src/visibility/silhouette.rs`、`crates/mathdraw-core/src/operations/lightcut.rs`、`crates/mathdraw-core/src/geometry/tolerance.rs`
- **根因**：
  1. 光滑侧面与平面端盖/切面相交的棱边（`SmoothCurved` vs `Planar`）在 `split_vis_hid_subchains` 中仅按 BVH 平面三角边缘拆分，未在光滑顶点法向零点 `n_smooth · dir = 0` 处分段，导致原本包含可见前半段的边被中点判为隐藏，在上下右缘形成 `1.129 pt` / `0.543 pt` 缺口；同时 `crease_offset_normal` 此前使用平均法向，在掠射处容易向实体内部倾斜。
  2. `lightcut::append_cap_polygon` 偶发产出零面积共线细长三角，引发伪棱边干扰。
- **修复**：
  1. 仅对 `SmoothCurved` 与 `Planar` 相邻的棱边记录 `smooth_normal`，在 `split_vis_hid_subchains` 中补插光滑零点参数 `t_sil`，并在 `crease_offset_normal` 中于正面半段采用光滑法向（保持紧致偏置不破坏 `M` 槽口隐藏立棱回归）。
  2. 在 `append_cap_polygon` 中使用无量纲缩放不变判据（`sin^2(theta) <= CAP_AREA_SQ_MIN`）跳过零面积退化切盖三角。
- **回归测试**：
  - 新增 `oblique_cylinder_lightcut_right_rim_closes_with_smooth_silhouette`（断言上下两片右缘光滑轮廓到棱边缺口 `< 0.05 pt`，实测 `0.000 pt`）。
  - `smooth_cone_and_marker_outlines_meet_at_the_true_pole`、`hidden_vertical_crease_behind_top_cap_does_not_leak_visible_stub` 及 `boundaries.rs` 13/13（含 `1e-6` 极小缩放不变性）全部通过。

### 2. 布尔交线顶点解析回投 + `SurfaceSplitDemo` 细线宽

- **改动文件**：`crates/mathdraw-core/src/operations/seam_project.rs`（新增）、`crates/mathdraw-core/src/operations/mod.rs`、`crates/mathdraw-core/src/operations/boolean.rs`、`examples/core/haskell/SurfaceSplitDemo.hs`
- **做法**：
  - 在 `from_manifold_with_seam` 完成顶点拆分与法向累加前，对同时归属两方 `orig_id`（且无第三方曲面）且具备解析 `ParametricHost`（`Sphere` / `Cylinder` 侧面）的共享交线顶点，执行最多 4 步阻尼 Gauss-Newton 迭代回投至精确解析交线（跳过端盖与近切点奇异区域）。
  - 填色边界与提取的截口描边共享同一批 3D 顶点位置，消除 Panel 2 球-柱三角交线波纹且绝不脱节；重算的法向同步保持 Gouraud 明暗过渡自然。
  - 将 `SurfaceSplitDemo.hs` 描边线宽调细至 `0.38 pt`（隐藏虚线 `0.32 pt`），便于矢量 PDF 放大审阅。
- **验证**：新增 `sphere_cylinder_split_projects_seam_vertices_onto_exact_analytic_intersection`，断言所有球-柱接缝顶点 `|ds| < 1e-8` 且 `|dc| < 1e-8`；重新生成 `core_surface_split_demo_fixed.pdf`。

### 3. 阶段 3 布尔提速下沉到内核（AABB 引导共面预细分）

- **改动文件**：`crates/mathdraw-core/src/operations/seam_project.rs`、`crates/mathdraw-core/src/operations/boolean.rs`
- **做法**：
  - 在 `to_manifold_pair` 中焊接顶点后、送入 `Manifold` 前，计算双方 AABB 与特征中位边长；仅当一侧存在跨越对手 AABB 且长度 `> 3.5 * other_median_edge` 的超大边（且对手三角数 `>= 64`）时，做最多 3 轮水密红绿（1-to-2 / 1-to-3 / 1-to-4）中点共面预细分。
  - 几何零变化、无 T 型裂缝，同分辨率网格直接零开销跳过。
- **实测对照（四球壳，同机 Release，`perf/run_demo.py`）**：

| 切刀模式 | 第一轮冷执行 (ms) | 第二轮冷执行 (ms) | 第二轮热执行 (ms) | `order_us` (ms) | `finish_us` (ms) | `projected` 三角数 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 两圈默认 | 414.9 | **364.6** | 64.2 | 87.9 | 31.7 | 24,920 |
| 原切刀 (`--orig-cutter`) | 665.6 | **364.5** | 64.4 | 86.1 | 31.3 | 24,944 |

- 原切刀冷执行由 `665.6 ms` 降至 **`364.5 ms`**（提速 **1.83×**，且与手工两圈切刀 `364.6 ms` 完全持平），证明阶段 3 的共面切分提速已成功下沉至内核自动触发。

### 4. 校验与未安装工具说明

- `python3 -B scripts/check_hygiene.py`：**PASSED**（91 Rust files, `<=100` lines, depth `<=3`）。
- `cargo test --release --workspace --locked -j 2`：**160/160 全部通过**。
- `ghc -O1 -Wall -Werror -XHaskell2010`：`SurfaceSplitDemo.hs`、`LuadrawSphericalRegionsShellDemo.hs`、`LightCutCheck.hs` 零警告通过。
- 备注：当前 VM 工具链未安装 `cargo-clippy` 组件，请在本地执行一次 `cargo clippy --workspace --all-targets -- -D warnings` 复核。

### 5. `SurfaceSplitDemo` Panel 2 二次审阅修复（凹面轮廓泄露 + 光滑-光滑交线零点拆分）

- **改动文件**：`crates/mathdraw-core/src/visibility/silhouette.rs`
- **根因与修复**：
  1. **上方红圈多出的深蓝实线短段（`3.01 pt`）**：内孔圆柱壁属于**凹面**光滑轮廓（`(p1 - p0) · (n1 - n0) < 0`），原 `SampleKind::Smooth` 的法向侧偏 `sil_smooth_norm` 将光线起点向内孔空腔横向推移，绕过了球面前唇遮挡导致隐藏立线漏出。新增 `SampleKind::ConcaveSmooth`，对凹面光滑轮廓仅沿视向做紧致偏置 `dir * sil_smooth_view`，不再施加横向法向偏移。
  2. **下方红圈 `0.39 pt` 微小断口**：上一轮 `smooth_normal` 仅对 `SmoothCurved` + `Planar` 棱边生效，未覆盖 `SmoothCurved` + `SmoothCurved`（球-柱交线），导致交线跨过球面光滑轮廓零点时整条边被中点判为隐藏。改为对所有 `smooth_pair` 棱边同时记录两侧 `SmoothCurved` 法向并在 `push_smooth_sil_crossing` 中双侧补插零点，断口收敛至 `0.0000 pt`。
- **回归测试**：新增 `sphere_cylinder_borehole_has_no_concave_leak_and_closes_smooth_seam`；`cargo test --release --workspace --locked -j 2` 161/161 全部通过。

---

## 第三轮：几何内核审计收尾（K01–K11）与统一数学计算 / CAS 接口重构（R33–R42）

本轮按 `perf/MATHDRAW_KERNEL_AUDIT_AND_CAS_REFACTOR.md` 执行零向后兼容、根因修复的架构收尾与 CAS 重构，先建立 7 项最小失败复现测试（`crates/mathdraw-core/tests/kernel_audit_repro.rs`，基线 0/7 通过），随后逐项根治并完成全量回归。

### 1. Part A — 几何内核审计收尾（K01–K11）

- **K01（拓扑表示与严格有向水密性）**：`TriMesh3D` 新增 `topo_ids: Option<Vec<u32>>`，在 `finalize_raw_manifold` 中持久化共享拓扑顶点索引，`weld_vertices` 优先直接复用；`is_watertight_mesh` 升级为严格有向孪生半边校验（每条有向边 `(u,v)` 恰出现一次且存在相反边 `(v,u)`）与顶点邻域单连通校验。
- **K02（边界重投事务收敛与确定性）**：重写 `operations/boundary.rs`，改用 `BTreeMap` 保证确定性提取顺序，引入局部 1-ring 最大边长位移上限（`0.5 * local_max_edge_len`）与不动点回滚循环（消除多顶点同时移动的级联翻转），`combined_bounds` 移除 `.max(1.0)` 尺度污染，成对切分匹配键升级为 `(quantized_pos, ordered_support_id_pair)`。
- **K03（仿射放置与实例变换统一）**：`AffinePlacement::from_mat4` 严格校验底行 `[0,0,0,1]`（容差 `AFFINE_ROW_EPS = 1e-12`）拒绝透视矩阵，并以列范数归一化后的线性行列式做尺度无关可逆性检验（接受 `1e-6` 等均匀微缩变换）。`SurfaceInstance::with_transform` / `with_transform_with_support` 改为可失败返回 `Option<Arc<Self>>`，`TriMesh3D::transform_affine` 保持跨片共享 `support_id`，`build_instanced_mesh` 统一走 `proto.transform_affine(mat)`。
- **K04（连通片真实定向 `FaceSource.flipped`）**：在 `boolean.rs` 中新增 `compute_patch_flips` / `walk_patch_component`，按同 `SurfaceId` 的共享边连通分量分别执行面积加权投票填充 `FaceSource.flipped`，`SmoothCluster` 按 `(surf_id, flipped)` 隔离平滑组，解析顶点法向直接由 `flipped` 定向。
- **K05（参数域非平面切分语义与活跃面扫描）**：`ChartDomain` 新增 `has_nonplanar_cut: bool`，非平面布尔/切分曲面显式标记，`TriMesh3D::primary_chart` 仅扫描 `face_sources` 实际引用的活跃曲面。
- **K06（隐式方程缩放不变归一化）**：将 `eval_implicit_world` 梯度下界调整为 `WorldTolerance::IMPLICIT_GRAD_MIN_ABS = 1e-300`，使 `1e-15 * f` 等极端缩放隐式方程仍可准确归一化。
- **K09（代码卫生拆分）**：拆分 `visibility/silhouette.rs` 中的 `collect_crease_segments_3d` 与长测试函数，`scripts/check_hygiene.py` 全部通过（97 个 Rust 文件，函数 `<= 100` 行，嵌套深度 `<= 3`）。
- **K11（缓存内存去重统计）**：`TriMesh3D::estimated_surface_bytes` 按 `Arc::as_ptr` 去重统计共享曲面与几何体并计入 `topo_ids`；隐式曲面内存改用 `imp.source.len() + imp.expr.estimated_bytes()`；`cache.rs` 补计 `vertex_colors` 内存。
- **范围说明（K10）**：3D 交线边自适应细分（K10）属于后续拓扑细化议题，本轮未引入未请求的网格重划分策略，保留现有零裂隙回投 + 2D 误差有界贝塞尔拟合流水线。

### 2. Part B — 统一数学计算系统与 CAS 接口重构（R33–R42 / C01–C10）

- **通用规范表达式与编译态数值求值（`primitives/expr.rs`，R33/R34/R39，C01–C03）**：
  - 重构 `Expr` AST 支持任意 ASCII 标识符变量、`Number::{Integer, Approx}` 与 `MathConstant::{Pi, E}`、科学记数法词法分析、统一预算约束（`16 KiB` / `2048` tokens / `1024` AST 节点 / 深度 `64`）、`Expr::canonical()` 与 `Expr::estimated_bytes()`。
  - 新增 `ScalarFunction` 与编译态槽索引 `NumericFunction` 求值器及结构化 `EvalError`。
  - 修复 `Pow` 一阶自动微分域安全漏洞：基于 AST `b.is_constant()` 区分常数幂与变量幂，对负底数非常数幂（如 `(-2)^x`）显式返回非可微域错误而非错误的 `ln(|a|)`。
- **CAS Protocol v2 与通用后端接口（`mathdraw-cas-worker`，R35/R36，C05/C06/C09/C10）**：
  - 升级为 JSON Lines Protocol v2（`VERSION = 2`、`EXPRESSION_SCHEMA = 1`、`Completeness::{Exact, CandidatesOnly, Incomplete}`、`SymbolicError` / `SymbolicErrorCode`、`BackendInfo`、`SymbolicRequest`、`SymbolicResult`），移除旧 `CasRequest`/`CasResponse` 与 `protocol::validate`。
  - `GiacCliBackend` 实现后端无关 `SymbolicBackend`（支持 `ssi.singularities` 与 `expr.differentiate`），通过前置 `purge(...):;` 与独立 `cat(...)` 终态语句保证长连接 Giac 进程复用无状态污染，并在后端边界通过 `parse_giac_expr` 将 Giac 2.x 的 `**` 幂方言归一化为规范 `^`。
  - `CasWorkerClient` 实现基于握手 `ops` 的能力路由、自定义适配器与 Giac 回退共享单一总截止时间（`Instant`）、`UNSUPPORTED`/`INPUT` 非致命错误保留健康子进程，以及基于 `mathdraw_core::validate_ssi_singularity_candidates` 的核心层奇点复核。
  - 同步升级 `examples/cas/cas_adapter.py`、`crates/mathdraw-cas-worker/tests/adapter.rs`、`crates/mathdraw-daemon/tests/fixtures/delayed-worker.sh` 与 `examples/rust/src/bin/phase1_demo.rs`。
- **Daemon 集成、去重解析与懒启动（`mathdraw-daemon`，R37，C04/C05/C07/C08）**：
  - `mathdraw-core::operations::ssi` 暴露 `validate_ssi_singularity_candidates` 与 `intersect_implicit_exprs`；`dispatch/operations.rs` 单次解析隐式方程并在 SSI `OpCacheKey` 中纳入 `params.require_symbolic`。
  - `server.rs` 改为按需惰性连接 CAS Worker/适配器，纯数值与几何守护进程启动不再阻塞在 Giac 预检。

### 3. 全量验证结果

- `cargo test --release --workspace --locked -j 2`：**179/179 全部通过**（`mathdraw-cas-worker` 13、`mathdraw-core` 118 含 `kernel_audit_repro` 7/7、`mathdraw-daemon` 26、`mathdraw-examples` 6、`mathdraw-export` 16）。
- `RUSTFLAGS="-D warnings" cargo check --release --workspace --all-targets --locked -j 2`：**0 错误、0 警告**。
- `python3 scripts/check_hygiene.py`：**PASSED（97 Rust files, <=100 lines, depth <=3）**。
- `mathdraw --check --cas-adapter .../examples/cas/cas_adapter.py`：Runtime、Symbolic/Giac (`giac 1.9.0`)、Symbolic/Adapter (`example-giac 1.9.0`)、Geometry、Rendering、LaTeX、Socket/Sessions **7 项全部 PASS**（当前 VM 未安装 `cabal`、`typst`、`cargo-fmt`、`cargo-clippy`，需在本地补充 `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings` 与 Haskell/Export 联调）。

---

## 第四轮：Kernel Finalization（F01–F13）架构收口与验收

本节记录当时的实现和运行结果。截至最新验收的状态见[维护者验收](finalization/README.md#维护者验收)。

本轮严格按 `MATHDRAW_KERNEL_FINALIZATION.md` 执行 F01–F13，零向后兼容，移除所有遗留启发式/兼容分支（`MISSING_HOST`、`smooth_surface_seam_pair`、`is_diff_surface_seam`、sliver 豁免、世界坐标边猜测等），并在 `crates/mathdraw-core/tests/kernel_finalization_batch_{a,b,c}.rs`、`crates/mathdraw-cas-worker/tests/adapter.rs`、`crates/mathdraw-daemon/src/cache.rs` 中建立全路径自动化回归。

### 1. F01–F13 状态与证据表

| 编号 | 状态 | 核心实现与消费点 | 已移除路径 | 验证测试与结果 |
|---|---|---|---|---|
| F01 | VERIFIED | `geometry/topology.rs` (`TopologyMap`, `validate_mesh`), `geometry/edge.rs` (`EdgeTable`)，全构造器与 IO 接线 | 坐标回退焊点与隐式拓扑假设 | `kernel_finalization_batch_a` + `mesh_invariants` PASS |
| F02 | VERIFIED | `boolean.rs` 单平面共享 `support_id` + `flipped`，`boundary.rs` 边度=2 锁定、27 邻桶双向 1-to-1 证明、位移交集、无豁免 sliver 校验、原子回滚 | 双平面无关支撑、单向最近点配对、sliver `continue` 豁免 | `kernel_refactor_probes` (3/3) + `kernel_finalization_batch_c` PASS |
| F03 | VERIFIED | `TransformError`、可失败仿射链与原子性，`daemon` 透传 `INVALID_TRANSFORM` | 静默吞错或半更新矩阵 | `kernel_finalization_batch_a` + `kernel_audit_repro` PASS |
| F04 | VERIFIED | Manifold `merge_from_vert`/`merge_to_vert`、`run_index`/`face_id`、颜色缝隔离、可失败 `finalize_raw_manifold` | 忽略颜色缝与不可失败 finalize | `kernel_finalization_batch_a` + `kernel_refactor_probes` PASS |
| F05 | VERIFIED | `RetainedDomain`、`ChartError`、`unwrap.rs` 与 `scene/order.rs` 严格拒绝 `UnresolvedTrim` | `MISSING_HOST` 兼容路径 | `kernel_finalization_batch_a` + `visibility` PASS |
| F06 | VERIFIED | `normalize_implicit_eval`、`GridSurface::eval_bilinear_partials`、球-平面快路径接入统一验证、正规/奇异秩判别 | 未归一化标量残差与孤立快路径 | `kernel_finalization_batch_b` + `ssi` PASS |
| F07 | VERIFIED | `lightcut.rs` 共享平面支撑与精确拓扑映射，接入 `reproject_lightcut_pair`（`cut_cap=true/false`） | 无盖不投影、坐标猜公共切口 | `kernel_finalization_batch_c` + `silhouette` LightCut 用例 PASS |
| F08 | VERIFIED | `PlaneCutSpec::validate`、`boolean_meshes_checked` 结构化错误码、隐式人工闭合面显式分类 `ARTIFICIAL_CLOSURE_INTERSECTION` | 错误码扁平化为 `BOOLEAN_ERROR`、人工闭合面误认 | `kernel_finalization_batch_c` + `daemon` dispatch PASS |
| F09 | VERIFIED | `EdgeTable` 写入（Manifold/LightCut/clip），`visibility/silhouette.rs`、`scene/clip.rs`、`scene/mesh.rs` 与 `rotation.rs` 消费显式拓扑/边表与 `ViewEdgeOrigin::ViewClip` | `smooth_surface_seam_pair`、`is_diff_surface_seam`、逐边扫描 `primary_chart` | `kernel_finalization_batch_c` (`f09_*`) + `visibility` (25/25) + `export_regression` (15/15) PASS |
| F10 | VERIFIED | `DaemonCache` 缓存级共享资源账本（`shared_ledger`、`own_bytes`/`shared_bytes`）、`hash_serde` 加固、Haskell `withScope` `mask`+`onException` | 单网格局部去重双计、`hash_serde` 静默空输入、`EndScope` 吞错 | `cache::tests::shared_surface_counted_once_*` + `server::tests` (27/27) + `runghc DualSpec.hs` PASS |
| F11 | VERIFIED | 编译态 `NumericFunction` + 可复用 `NumericWorkspace` 接入 `ImplicitSurface`/Manifold/`ssi.rs`，统一实数域检查 | 生产热路径解释执行与不对称域检查 | `kernel_finalization_batch_b` + `expr::tests` PASS |
| F12 | VERIFIED | Protocol v2 `#[serde(deny_unknown_fields)]`、强制 `completeness`、`Approx` 精确往返、原子握手、共享总截止、`Core RPC 3 / CAS 2` 统一至 CLI/manifest/Haskell/打包脚本 | `Core RPC 1/2` 与 `CAS 1` 硬编码漂移、`max(1)` 伪造剩余超时 | `adapter` (12/12) + `mathdraw --version` + `package_release.py` + `runghc DualSpec.hs` PASS |
| F13 | BLOCKED（等待本地工具链与人工视觉审阅） | Rust 全量测试、零警告构建、卫生检查、基准对照、Giac+Adapter 严检、Haskell `ghc -Wall -Werror` + `DualSpec.hs`、发行包构建均已通过 | 见下方阻塞项 | 缺 `cabal`/`typst`/`cargo-fmt`/`cargo-clippy` 及维护者本轮 PDF/SVG/GLB 人工视觉签核 |

### 2. 自动化与性能对照（同 2-core Linux VM，Release 模式）

- **测试与静态检查**：
  - `cargo test --release --workspace --locked -j 2`：**195/195 全部通过**（`mathdraw-cas-worker` 16、`mathdraw-core` 130、`mathdraw-daemon` 27、`mathdraw-examples` 6、`mathdraw-export` 16）。
  - `RUSTFLAGS="-D warnings" cargo build --release --workspace --locked -j 2`：**0 错误、0 警告**。
  - `python3 scripts/check_hygiene.py`：**PASSED（102 Rust files, <=100 lines, depth <=3）**。
  - `ghc -XHaskell2010 -Wall -Werror -fno-code`（11 个核心模块）与 `runghc DualSpec.hs`：**全部通过，0 警告**。
  - `mathdraw --version`：`MathDraw 0.1.0 (Core RPC 3, CAS 2)`。
  - `mathdraw --check --strict --cas-adapter examples/cas/cas_adapter.py`：Runtime、Symbolic/Giac (`giac 1.9.0`)、Symbolic/Adapter (`example-giac 1.9.0`)、Geometry、Rendering、LaTeX、Socket/Sessions **7/7 PASS**；仅 `Typst` 与 `Cabal` 因 VM 未安装对应二进制报 `No such file or directory`。
  - `python3 scripts/package_release.py`：**PASSED**，生成 `mathdraw-0.1.0-linux-x86_64.tar.gz` 与 `mathdraw-0.3.0.0.tar.gz` 及 `SHA256SUMS`。
- **`primitive_bench` 基线 vs 收口后**：
  - `standalone context build`：`0.416 ms -> 0.432 ms`
  - `1000 inverse_uv 32x32 / 64x64 / 128x128`：`1.141 / 1.218 / 1.281 ms -> 1.220 / 1.283 / 1.356 ms`
  - `2208 triangles base`：`1.763 ms -> 1.931 ms`
  - `SVG wrap + first render` / `SVG render`：`13.267 / 12.571 ms -> 14.290 / 13.155 ms`
  - `3 PNG render` / `glass + SVG + PNG`：`16.780 / 19.535 ms -> 16.894 / 19.608 ms`
  - `UV visible=false / true`：`2.669 / 17.679 ms -> 2.639 / 17.299 ms`
- **阻塞项与本地恢复命令**：
  - 当前 VM 未安装 `cargo-fmt`、`cargo-clippy`、`cabal`、`typst`，且尚未执行维护者本轮 PDF/SVG/GLB 人工视觉审阅。请在本地执行：
    - `cargo fmt --all -- --check`
    - `cargo clippy --workspace --all-targets --locked -- -D warnings`
    - `cabal test mathdraw-test`
    - `python3 scripts/build_all_demos.py --test`
    - `python3 scripts/test_release.py`

## 复核更正

基线 `38b75912` 的架构及路线图错误地宣称已经全面闭环。上方历史运行仅代表当时的代码和断言，`--strict` 的局部成功不能替代命令退出码。撤回冻结结论。F01–F12 为 IN_PROGRESS，F13 为 BLOCKED。维护者要求保留逐点门槛，无法安全满足时阻塞对应项。视觉签核单独登记。

同机旧版 `5ebad7eb` 的 release 单测 53/53 和 probes 3/3 通过。对 `38b75912` 恢复球柱、Panel 3、倍率方程逐点门槛后三组均失败。球柱负半拓扑点 214 配正半 44，回投将残差从 2.96e-5、1.52e-3 降至 1.49e-14、4.44e-15，但邻面 419 新旧法向点积为 -1.31e-9。此点由事务追踪确认双侧回滚。

### 2026-12-18 复核后实测

[逐项证据与恢复条件](finalization/README.md) · [运行命令与目标计数](finalization/COMMANDS.md) · [性能表](finalization/PERFORMANCE.md) · [压力测试与示例页码](finalization/PAGES.md) · [原始日志](finalization/evidence.zip)

F01–F12 的功能复核结果见逐项证据表。保留三组原精度门槛，球柱 240 对、Panel 3 波面 208 对、两种倍率各 164 对实际移动并通过回归。工作区 Debug、Release 各 216 项，忽略数均为 0。Haskell 套件、实时联调、31 项示例流程、27 项轻量和 31 项全尺寸压力测试通过。严格自检 10 项通过，无警告、失败和跳过。安装包实测含四种后端环境及 socket RPC。

这次基准保留了来源、覆盖及接触检测。近面裁剪 HLR 热渲染中位数减少 85.9%，LightCut 由 1.091 增至 3.543 ms，Manifold 切分和百万次纯值计算也有额外耗时。

### 维护者验收

F01–F12 的功能证据已归档。维护者确认 Rust 测试、构建与 Clippy、Cabal 测试、打包与安装验收，以及生成的 PDF、SVG、GLB 全部通过。F13 的验证与目视签核已完成。维护者接受切分安全检查的成本，纯值求值性能单独跟踪。 [验收明细](finalization/README.md#维护者验收)

### 最终冻结

**Core Finalization（F01–F13）已冻结。** 维护者接受完整数值与拓扑安全检查的切分成本，并确认约 58 ms/帧的离线 SVG 生成速度满足用途。实时渲染不在验收范围内，纯值求值的性能差异独立跟踪。 十二面体的 70 帧矢量动画收入 README。本轮协议和资源验收见[冻结记录](finalization/README.md#冻结结论)及[长序列压测报告](ANIMATION_STRESS_REPORT.md)。
