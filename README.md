# MathDraw（纯矢量 3D 数学绘图引擎）

严格按照 `ARCHITECTURE.md`（v8）分阶段推进，开发规范见 `AGENTS.md`，全部底层绘图原语接口参考手册见 **[`docs/PRIMITIVES.md`](docs/PRIMITIVES.md)**。

## 项目进度总览

- **Milestone 0a – Phase 3.9 已全部完成并冻结 `MathDraw.Core` 底层协议**，准备进入 **Phase 4（`MathDraw.Std.*` 上层数学/物理生态库与 `.pdf_tex` 出版工作流）**。
- **核心 crate 结构**：
  - `crates/mathdraw-core`：3D 几何构造、Manifold/LightCut 切分布尔、RMF 扫掠、SSI 求交、完备 1D/2.5D HLR、纯 Rust 2D/3D 资产导入（SVG/PDF/PNG/JPG/OBJ/STL）与公式排版抽象。
  - `crates/mathdraw-export`（原 `mathdraw-pdf`）：统一多后端导出（无损 `FlateDecode` 纯矢量 PDF、纯 `<path>` 矢量 SVG、单文件二进制 glTF 2.0 `.glb`）。
  - `crates/mathdraw-daemon`：常驻 Unix Domain Socket + MessagePack 即时 RPC 守护进程（`512 MB` 字节级 LRU 缓存 + `Session Pinning`）。
  - `crates/mathdraw-cas-worker`：独立子进程隔离的 Giac 符号计算 Worker（默认 `1.5 s` 超时熔断）。
  - `haskell/`：零 `{-# LANGUAGE ... #-}` 扩展纯核心 Haskell2010 EDSL 客户端（仅依赖 `base`/`bytestring`/`network`/`directory`）。

## 已完成里程碑

### Milestone 0a（纯 Rust 纯矢量 3D 渲染验真）
- `crates/mathdraw-core`：核心类型（`GeomHandle` / `GeomInput` / `ParametricHost` / `GeometrySolver` / `TransparencyMode` / `MaterialSpec`）、参数圆柱、`LightCut` 平面切分与 `earcutr` 封盖、`wrapOnto` 曲面映射、1D 曲线完备 HLR、着色与共享边去重。
- `crates/mathdraw-export`：基于 `pdf-writer` 的纯矢量 PDF 写入器（`Faceted` 共享边去重 + `PerSheetGroup` 独立 `Isolated Transparency Group` 0.18pt Bevel 防白缝）。
- 验收记录：`review/vivianim0a.pdf` 已在 **Adobe Acrobat、Chrome（PDFium）、MuPDF** 中验证通过。

### Milestone 0b（常驻守护进程协议与最小纯 Haskell2010 `Draw` 客户端闭环）
- `crates/mathdraw-daemon`：MessagePack 即时 RPC 协议、`512 MB` LRU + `Session Pinning` 缓存、物理 `pt` 单位 2D 布局引擎与 Unix Domain Socket 服务端。
- `haskell/`：`MathDraw.Wire.{MsgPack,Client}`、`MathDraw.Core`（`infixl 8 |>`、`|||`、`===`、`Draw` Monad 与 `runMathDraw`）与 `app/VivianiM0b.hs`（输出 `review/vivianim0b.pdf`）。

### Phase 1（Rust 核心补齐与 `cas-worker` 集成）
- RMF 零扭曲扫掠（`ClosedProfile` 封盖管道 + `OpenProfile` 开放丝带）、曲面零等值线（$\mathbf{n}\cdot\mathbf{v}=0$）3D 轮廓提取与 Catmull-Rom 三次 Bézier 拟合、Gauss-Newton + Giac 奇点锚定 SSI、PDF Shading Type 4 单流 Gouraud 渐变（`review/phase1_demo.pdf`）。

### Phase 2（纯核心 Haskell2010 EDSL 与 `ghcid` 热重载体验）
- `MathDraw.Core.Dual`（一阶对偶数自动求导、`constD`、仅比较实部的 `Eq`/`Ord`、奇异极点零保护）、`MathDraw.Std.Layout`（`pt`/`mm`/`cm`/`|||`/`===`/`grid`）、`DualSpec` 单元测试、常驻 CAS Worker 复用与 `review/phase2_demo.pdf`（热缓存 55–58 ms，`ghcid` 毫秒级增量刷新）。

### Phase 3（工业级 3D 布尔、完备 2.5D HLR、三层投影/UV、可插拔公式引擎与多格式压缩导出）
- 纯 Rust `manifold-rust` 3D 水密布尔（`BoolUnion`/`BoolIntersect`/`BoolDifference`）、Newell 五步偏序 + Tarjan SCC 排序、跨物体隐藏轮廓虚线、三层投影/UV（`orthoCamera`、`projectCurve*`/`projectMesh*`、`unwrapUV` 跨周期自动断链）、按需 `DvisvgmProvider`、无损 `FlateDecode` PDF + SVG + glTF 2.0（`.glb`）导出。
- 演示：`phase3-demo`、`phase3-csg-demo`、`phase3-tex-wrap-demo`。

### Phase 3.5（核心原语收口、纯 Rust `input` 资产导入与通用参数曲面）
- 100% 纯 Rust 零 CLI 依赖 `input` 资产导入（`usvg` SVG、`hayro-svg` 多页 PDF 按页提取、`image` PNG/JPG）与 `ttf-parser` 离线普通文本矢量化（`textLayout` / `textLabel3d`），统一产出 `Asset2D`。
- `wrapOntoAsset` 升级支持带孔洞复合路径（`O`/`A`/`0`）、多色矢量与位图曲面映射，并泛化至所有带 `ParametricHost` 的曲面（`1×1` 平面自动启用零细分仿射快路径）。
- 新增 `paramSurface` / `paramSurfaceNum`、无万向节死锁四元数旋转族（`rotateAxis`/`rotateX`/`rotateY`/`rotateZ`/`rotateFromTo`/`rotateQuat`）、`scale3d`、`intersectCurveSurface`、`segment3d`、`evalCurveAtArc`、`celBands` 与真实显隐遮挡层级。
- 演示：`phase35-wrap-demo`、`phase35-primitives-demo`。

### Phase 3.9（底层原语终版补全、外部 3D 导入与 Core 协议最终冻结）
- **2D 自由路径与覆盖裁剪**：PDF 原生指令 1:1 对应的 `Path2D`（`moveTo`/`lineTo`/`cubicTo`/`quadTo`/`arcTo`/`closePath`）、`svgPath`（支持闭合路径 miter 钳位描边外扩）、`overlay2d`/`clipBy2d`/`stampAsset2d`/`render2dOverlay`，以及曲线 `startMarker`/`endMarker`/`midMarkers`（`ScreenMarker` + `ConeMarker3D`）。
- **曲面 + 曲线双侧 `ColorFunction` 逐顶点着色**：内置 `Colormap`（`Viridis`/`Plasma`/`CoolWarm`/`Turbo`），曲面侧 `applyScalarColormap`/`setVertexColors`/`paramSurfaceWithScalar` 直连 PDF Type 4 Gouraud 插值；曲线侧 `stroke3dColored`/`colorFunctionCurve`/`evalColormapHs` 在 HLR 消隐分割时沿切分参数线性插值端点色，可见与隐藏虚线段渐变一致。
- **实体原语、批量实例化与反查**：新增 `cone`（解析侧母线法向 + 微半径尖顶闭合 + 尖角切向分裂防 S 弯）、`loft`（相机向射线偏置防顶边自遮挡虚线）、`polyhedron`、`revolve`、`extrude`、`marker3d`、`instancedMesh`（`mat4FromPosDirScale`）、`evalCurveTangent`、`evalCurveFrame`、`projectPoint`、`boundingBox`。
- **纯 Rust 外部三维网格导入与导出层重构**：新增 `mathdraw-core::mesh_io`（`importMesh3d` / `importObj` / `importStl`），支持 `.obj` 与 ASCII/Binary `.stl` 按折痕角计算混合法向及可选居中单位化；原 `crates/mathdraw-pdf` 正式更名为 **`crates/mathdraw-export`**；`defaultMat` 默认改为 `PerSheetGroup` 且抗接缝 `BevelJoin` 统一为 `0.18 pt`，根治半透明平面白缝。
- **两层可配置参数体系与掠射轮廓闭合修复**：全量打通第 1 层按原语选项（`SweepOptions`、`RevolveOptions`/`revolveWith`、`SsiOptions`/`intersectSurfacesWith`、`CutOptions`、`boolOpWithCrease`、`coneWithApexEps`、`AssetFlattenOpts`/`svgPathWith`/`textLayoutWithOpts`、`applyScalarColormapRange`/`paramSurfaceWithScalarRange`、`MaterialSpec` `shininess`/`creaseAngle`、`cameraClip`）与第 2 层场景级 `TuningSpec`/`tuning`（全量 `#[serde(default)]` 零破坏兼容）；修复圆柱光滑轮廓与底面圆环切点交界处 ~1.19 pt 断裂缺口并固化回归测试。
- **新增 6 个 Phase 3.9 专项演示**（全部同步输出 PDF + SVG）：
  - `phase39-path-arrow-demo`：手写 `Path2D`、SVG `d` 路径、`overlay2d`/`clipBy2d` 与 2D/3D 曲线箭头（`review/phase39_path_arrow_demo.{pdf,svg}`）。
  - `phase39-solids-field-demo`：`cone`/`loft`/`polyhedron`/`revolve`/`extrude`、`instancedMesh` 3D 向量场、`marker3d` 与 `projectPoint` 引线标注（`review/phase39_solids_field_demo.{pdf,svg}`）。
  - `phase39-curvature-heatmap-demo`：曲面高斯曲率 $K$、平均曲率 $H$ 与高程/势能热力图（`review/phase39_curvature_heatmap_demo.{pdf,svg}`）。
  - `phase39-mesh-import-demo`：外部 `.obj`（三叶结）与二进制 `.stl`（10 齿直齿轮）导入与轮廓/热力图渲染（`review/phase39_mesh_import_demo.{pdf,svg}`）。
  - `phase39-colorfunction-demo`：曲面 + 3D 空间轨道曲线联合 `ColorFunction` 渐变与 HLR 虚线消隐演示（`review/phase39_colorfunction_demo.{pdf,svg}`）。
  - `phase39-tuning-demo`：4 面板集中展示两层默认参数覆写（`revolveWith` 闭合环面、`coneWithApexEps`、`sweepClosed` 闭合三叶结 vs 封盖开口弧、`paramSurfaceWithScalarRange` 固定值域色带、无边框 `TuningSpec` 与 `boolOpWithCrease`）（`review/phase39_tuning_demo.{pdf,svg}`）。

## 构建与运行

### 1. 构建 Rust 工作空间并启动常驻守护进程
```bash
cargo build --release --workspace
./target/release/mathdraw-daemon --socket /tmp/mathdraw-daemon.sock --max-cache-mb 512
```
如需自定义 Giac CAS 超时（默认 `1500 ms`），附加 `--cas-timeout-ms 3000`。

### 2. 运行纯 Rust 基准演示（M0a & Phase 1）
```bash
./target/release/mathdraw-export
./target/release/phase1_demo review/phase1_demo.pdf
```

### 3. 运行 Haskell2010 EDSL 演示（支持 `cabal run`）
保持 `mathdraw-daemon` 常驻运行，在另一终端中执行：
```bash
# Phase 3.9 专项演示（仓库根目录或 haskell/ 下运行均可；Phase 3.5/3.9 相对路径默认以仓库根目录为准）
cd haskell
cabal run phase39-path-arrow-demo
cabal run phase39-solids-field-demo
cabal run phase39-curvature-heatmap-demo
cabal run phase39-mesh-import-demo
cabal run phase39-colorfunction-demo
cabal run phase39-tuning-demo

# Phase 3.5 & 历史里程碑演示
cabal run phase35-primitives-demo
cabal run phase35-wrap-demo
cabal run phase3-demo -- /tmp/mathdraw-daemon.sock ../review/phase3_demo.pdf ../review/phase3_demo.svg ../review/phase3_demo.glb
cabal run phase3-csg-demo -- /tmp/mathdraw-daemon.sock ../review/phase3_csg_demo.pdf ../review/phase3_csg_demo.svg ../review/phase3_csg_demo.glb
cabal run phase3-tex-wrap-demo -- /tmp/mathdraw-daemon.sock ../review/phase3_tex_wrap_demo.pdf ../review/phase3_tex_wrap_demo.svg
cabal run phase2-demo -- /tmp/mathdraw-daemon.sock ../review/phase2_demo.pdf
cabal run viviani-m0b -- /tmp/mathdraw-daemon.sock ../review/vivianim0b.pdf
```

### 4. 启动 `ghcid` 毫秒级热重载工作流
```bash
cd haskell
ghcid --command="cabal repl exe:phase39-colorfunction-demo" --test=renderPreview
# 如需同时监听 src/ 库模块变动自动重启：
ghcid --command="cabal repl exe:phase39-colorfunction-demo" --restart=src --test=renderPreview
```
配合 `zathura` / `sioyek` / `okular` 打开对应的 `review/*.pdf`，保存 `.hs` 即可毫秒级自动刷新。

### 5. 运行全部单元测试
```bash
cargo test --workspace
cd haskell && cabal test
```
