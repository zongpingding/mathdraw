# MathDraw 内核优化与 `meshExtrude` 拆分重构计划

> **基线提交**：`mathdraw-main` (`e0885091c8e43b6f8b2b36a2cb86f12883164f27`)\
> **数据来源**：万神殿（Pantheon）纯 `MathDraw.Core` 阶段一（外部复刻）+ 阶段二（180° 半剖 + 28×5 藻井穹顶）实测复盘\
> **约束与决策**：
>
> * 不保留任何老接口/过渡别名（直接 Breaking 升级）。
> * 所有协议版本提升一个等级（详见 §2.3）。
> * 保持 `MathDraw.Core` 极简正交：**不**将 `Mat4` 构造器下沉至 `Core`（继续留在 `Plain.hs:274-362`），**不**新增 `meshBox`。
> * 任何修复均按 `AGENTS.md` 规范补充防回退测试，并记录到 `docs/ARCHITECTURE.md#回归与性能记录`。

---

## 一、实测瓶颈与根因摘要

### 1. P0 · 不透明网格 SCC 无条件回退至单线程 `split_component`

几何构建与布尔运算本身极快（阶段一全部 27 次几何与布尔操作合计仅 `~27 ms`），但渲染排序 `order_us` 出现极端分化：

| 测试场景与视图 | `projected` | `order_us` | `render_us` | 说明 |
| :--- | ---: | ---: | ---: | :--- |
| 阶段一 · 视图 2（右后 3/4） | 19,815 | **78 ms** | 405 ms | 纯 DAG，跳过面级拆分 |
| 阶段一 · 视图 3（门廊正面） | 17,958 | **11.84 s** | 12.24 s | 柱列与门廊檐板形成 SCC |
| 阶段一 · 视图 1（左前 3/4） | 16,779 | **42.77 s** | 43.22 s | 比视图 2 少 3k 面却慢 **550×** |
| 阶段二 · 整体鼓壁 + 藻井（单 Mesh） | 13,250 | **95.04 s** | 95.33 s | 凹壳包覆藻井落入超大 SCC |
| 阶段二 · 拆分鼓壁 L/R + 14 扇区藻井（视图 1） | 12,554 | **2.55 s** | 2.86 s | 仅拆分凹壳即提速 **37×** |
| 阶段二 · 拆分后正剖面 + `PerFacet` 内切球（视图 2） | 12,985 | **57.3 ms** | 381.6 ms | 几乎全 DAG |
| 阶段二 · 拆分后仰视藻井与壁龛（视图 3） | 13,252 | **4.36 s** | 4.67 s | 低角度局部小 SCC |

**根因定位**：`crates/mathdraw-core/src/scene/face_order.rs:31-33`（由 `order.rs` 的 `resolve_scc` 调用）：

```rust
if group.iter().all(|&i| slots[i].mat.base_color.a >= 1.) {
    return Some(split_component(group, slots, indexes));
}
```

所有不透明 SCC 直接绕过下方的 `greedy_sheet_batches`（第 35–38 行，目前仅透明 SCC 会执行），无条件在单线程中用 `i_overlay` 对 SCC 内**每一个三角形**与同 SCC 其余所有网格执行 2D 布尔相减。

### 2. P1 · `MATHDRAW_PROFILE=1` 缺少 SCC 诊断信息

阶段一/二中网格微小穿插（未布尔修剪的过渡块、内壳与藻井背面）曾直接拖死 `order_us`（`>120s` 超时），但日志只输出总 `order_us`，没有 SCC 数量、最大 SCC 规模和回退路径耗时。

### 3. P1 · `meshRevolve` 非整圆旋转缺少端面封口

`meshRevolve ... (0, pi)` 生成开口薄壳，无法直接用于实体剖面布尔运算（如雕凿壁龛），迫使调用方先旋转 `2*pi` 再额外构造 `halfCut` 做布尔差集。

### 4. P2 · `meshExtrude` 与 `meshRegion` 耦合不对称

当前 `Core/Ops.hs:171` 将 2D 平面三角化与 3D 拉伸合并在 `meshRegion :: Maybe ExtrudeSpec -> Region2 -> Draw Mesh3D`，Rust 内部共用 `mesh_from_region(region, Option<ExtrudeSpec>)`（`region2.rs:883-908`），语义层级上与 `meshRevolve`、`meshLoft`、`meshSweep` 不平级。

### 5. P2 · SVG 导出体积偏大（PDF 的 7.5× – 10.1×）

| 阶段 | PDF | SVG | GLB | SVG / PDF |
| :--- | ---: | ---: | ---: | ---: |
| 阶段一（外部三视图） | 762 KB | 7.7 MB | 420 KB | **10.1×** |
| 阶段二（半剖三视图） | 760 KB | 5.7 MB | 355 KB | **7.5×** |

---

## 二、可执行改造计划

### 2.1 P0 · 根治不透明 SCC 性能与可观测性

1. **调整 `face_order.rs` 不透明 SCC 路径**：
   * 在进入 `split_component` 前，先尝试对不透明 SCC 走 `greedy_sheet_batches`（或先分离出无环子批次）。
   * 若仍需执行面级拆分，仅对**实际参与 2D 投影环路或 3D 交叠的三角形子集**调用 `split_face`。
2. **并行化 `split_component`**：
   * 对逐三角形相互独立的 `split_face` 裁剪循环接入 `rayon` 并行执行。
3. **补强 `MATHDRAW_PROFILE=1` 诊断字段**：
   * 输出 `scc_count`、`max_scc_meshes`、`max_scc_tris`、`strict_scope_hits`、`greedy_sheet_hits`、`split_component_us`。
4. **回归与基准验证**：
   * 新增不透明凹壳嵌套（鼓壁 + 内凹藻井 / 大檐板 + 柱列）回归测试与性能基准，并对比修复前后的万神殿阶段一/二三视图 `order_us`。

### 2.2 P1 · `meshExtrude` 独立拆模块与 `meshRevolve` 封口

1. **Rust 内核模块拆分（不保留 `Option<ExtrudeSpec>` 共用入口）**：
   * 新增独立模块 `crates/mathdraw-core/src/operations/extrude.rs`（与 `region2.rs` 同级；`ExtrudeSpec` 留在 `primitives/` 并导出，或一并独立至 `primitives/extrude.rs`）：
     * `pub fn mesh_extrude(region: &Region2Data, spec: ExtrudeSpec) -> Result<TriMesh3D, String>`（独占 `height` / `v_segs` 校验与侧壁/封盖拉伸逻辑）。
   * 瘦身 `crates/mathdraw-core/src/operations/region2.rs`：
     * `pub fn mesh_from_region(region: &Region2Data) -> Result<TriMesh3D, String>`（仅负责 2D 区域平面三角化）。
   * 仅保留无业务分支的底层纯几何 helper 供两模块复用：单组件 2D 带孔三角剖分、多组件 `TopologyMap` 偏移拼接、`check_mesh_budget`（256 MiB 预算保护）。
2. **Haskell `Core` API 拆分（无老接口兼容）**：
   * `meshRegion :: Region2 -> Draw Mesh3D`（纯 2D 平面网格）
   * `meshExtrude :: ExtrudeSpec -> Region2 -> Draw Mesh3D`（与 `meshRevolve`、`meshLoft`、`meshSweep` 平级）
   * 同步迁移仓库内全部 **18 个**调用 `meshRegion` 的文件（`haskell/`、`examples/`、`lab/`）以及 `Plain.hs:824` 的 `extrudeAsset`。
3. **`RevolveSpec` 支持非整圆端面封口**：
   * 新增 `capEnds :: Bool`：当旋转角度 `< 2*pi` 且截面闭合时，自动生成起止角端面封口，直接产出闭合实体以支持剖面布尔运算。

### 2.3 协议版本统一升级（Breaking）

按“不保留老接口、所有协议升一级”的要求，同步升级：

| 协议常量 | 所在位置 | 当前版本 | 目标版本 | 说明 |
| :--- | :--- | ---: | ---: | :--- |
| `CORE_RPC_VERSION` | `crates/mathdraw-daemon/src/lib.rs:2` | `10` | **`11`** | 拆分 `"mesh_region"`（无 `extrusion`）与新 `"mesh_extrude"` op；更新 `RevolveSpec` `cap_ends` 字段 |
| `mathdraw_cas_worker::VERSION` | `crates/mathdraw-cas-worker/src/protocol.rs:5` | `2` | **`3`** | 同步提升 CAS worker 协议版本（运行时 `runtime.rs` manifest 校验一并更新） |

* Haskell `Core` 编码器、daemon `dispatch`、CLI/manifest 校验与相关协议测试同步对齐至新版本号。

### 2.4 P2 · 自动空间分块与 SVG 体积压缩

1. **大凹壳自动空间二分（Auto-Split）**：
   * 当 `order.rs` 检测到超大凹壳 `MeshNode` 落入 SCC 时，按包围盒中轴做轻量空间拆分，无需用户手动布尔切分。
2. **SVG 渐变去重与精度量化**：
   * 为 `shipoutSvg` 增加坐标小数位量化与相似 `Gouraud` 渐变去重（或允许小面积三角形按阈值降级为纯色 `<polygon>`），压缩 SVG 输出体积。

---

## 三、审阅确认项

1. **`CORE_RPC_VERSION` `10 → 11`** 与 **`mathdraw_cas_worker::VERSION` `2 → 3`** 是否按上表同时升级？（CAS worker 本身逻辑不变，仅同步升版本号与 manifest。）-- 改为11 ，方便代码维护。 同时记得把 CAS protocol 的版本检测也加入 hygiene 检查

2. **执行顺序**：建议分两个独立提交推进——

3. * Commit A：**P0**（`face_order.rs` 不透明 SCC 优化 + `rayon` 并行化 + `MATHDRAW_PROFILE` SCC 诊断 + 回归基准）
   * Commit B：**P1 + 协议升级**（独立 `extrude.rs` + `meshRegion`/`meshExtrude` 拆分 + `RevolveSpec.capEnds` + 18 处调用迁移 + RPC v11 / CAS v3）
   * Commit C（可选）：**P2**（大凹壳 Auto-Split + SVG 压缩）

   按照你的计划来