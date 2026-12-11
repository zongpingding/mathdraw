# MathDraw Milestone 0a（纯 Rust 纯矢量 3D 渲染验真）

严格按照架构文档 v8 第 7.1 节范围实现的最小纯 Rust 渲染闭环，用于在接入 Unix Socket 守护进程、Giac 和 Haskell EDSL 之前，完成底层数据结构定型与四大 PDF 阅读器视觉验真。

## 包含模块

- `crates/mathdraw-core`：
  - `types.rs`：`GeomHandle` / `GeomInput` / `ParametricHost` / `GeometrySolver` / `TransparencyMode` / `MaterialSpec`
  - `mesh.rs`：参数圆柱生成（解析法向 + 周期性 `ParametricHost`）
  - `lightcut.rs`：`LightCut` 平面切分 + `earcutr` 截面封盖 + `ParametricHost` 裁剪半空间透传
  - `wrap.rs`：`wrapOnto` 2D 矢量多边形向参数圆柱面映射（细分贴合 + `wrap_lift`）
  - `hlr.rs`：1D 空间曲线 HLR（「2D Tile 投影边交点 $\cup$ 3D `parry3d` BVH 穿透点」联合打断 + 贴面 $\epsilon$ 防抖中点射线判定 + 链式合并）
  - `scene.rs`：Blinn-Phong 着色、共享边去重、轮廓/折痕提取与前后表层分离
- `crates/mathdraw-pdf`：
  - `lib.rs`：基于 `pdf-writer` 的纯矢量 PDF 写入器，支持 `Faceted` 共享边去重与 `PerSheetGroup` 独立 `Isolated Transparency Group`（组内不透明 + `0.12 pt` 同色 `Bevel` 防白缝，组外统一 `alpha`）
  - `main.rs`：输出左右双视图基准图 `viviani_m0a.pdf`（左：`Faceted + meshEdge + PerFacet`；右：无网格线 `PerSheetGroup`）

## 构建与运行

```bash
cargo run --release -p mathdraw-pdf -- viviani_m0a.pdf
```

## 四大 PDF 阅读器验收清单

请在 **Adobe Acrobat、Chrome（PDFium）、Apple Preview、MuPDF** 中放大至 400%+ 逐项检查：
1. 左视图（`PerFacet + meshEdge`）共享网格线无双倍叠加发黑；
2. 右视图（`PerSheetGroup`）无抗锯齿白缝，也无深色蛛网细纹，且能清晰透视圆柱后壁；
3. 维维安尼曲线在前壁为实线、绕至后壁及被切分圆柱遮挡段自动切换为半透明虚线；
4. `LightCut` 切分后的上段圆柱封盖完整，且 `wrapOnto` 贴面 2D 矢量多边形无穿模闪烁。


已在 Adobe Acrobat, Chrome(PDFium), MuPDF 中验证通过上述的测试, 全部正常(通过).
