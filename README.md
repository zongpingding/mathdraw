# MathDraw（纯矢量 3D 数学绘图引擎）

严格按照 `ARCHITECTURE.md`（v8）分阶段推进，开发规范见 `AGENTS.md`。

## 已完成里程碑

### Milestone 0a（纯 Rust 纯矢量 3D 渲染验真）
- `crates/mathdraw-core`：核心类型（`GeomHandle` / `GeomInput` / `ParametricHost` / `GeometrySolver` / `TransparencyMode` / `MaterialSpec`）、参数圆柱、`LightCut` 平面切分与 `earcutr` 封盖、`wrapOnto` 曲面映射、1D 曲线完备 HLR、着色与共享边去重。
- `crates/mathdraw-pdf`：基于 `pdf-writer` 的纯矢量 PDF 写入器（`Faceted` 共享边去重 + `PerSheetGroup` 独立 `Isolated Transparency Group` 0.12pt Bevel 防白缝）。
- 验收记录：`review/vivianim0a.pdf` 已在 **Adobe Acrobat、Chrome（PDFium）、MuPDF** 中验证通过，全部正常。

### Milestone 0b（常驻守护进程协议与最小纯 Haskell2010 `Draw` 客户端闭环）
- `crates/mathdraw-daemon`：
  - `protocol.rs`：MessagePack 即时 RPC 协议（`RegisterPrimitive` / `CutByPlane` / `WrapOnto` / `Render2D` / `ExportPdf` / `EndSession`）。
  - `cache.rs`：跨会话持久化内容哈希缓存，支持 `512 MB` 字节级 LRU 淘汰与会话级 `Session Pinning`（断连或 `EndSession` 时自动 Unpin）。
  - `layout.rs`：物理 `pt` 单位 2D 布局引擎（`Panel` / `HCat` / `VCat` / `StrutX` / `StrutY`）。
  - `server.rs` / `dispatch.rs`：本地 Unix Domain Socket 4 字节大端长度前缀帧服务端与算子分发。
- `haskell/`（零 `LANGUAGE` 扩展纯核心 Haskell2010，仅依赖 `base` / `bytestring` / `network` / `directory`）：
  - `MathDraw.Wire.MsgPack` & `MathDraw.Wire.Client`：纯 Haskell2010 MessagePack 编解码器与 Unix Socket RPC 客户端。
  - `MathDraw.Core`：高优先级 `infixl 8 |>`、`|||`、`===`、`Draw` Monad 与 `runMathDraw`（退出自动发送 `EndSession`）。
  - `app/VivianiM0b.hs`：通过 `mathdraw-daemon` 复现 M0a 双视图基准图，输出至 `review/vivianim0b.pdf`。

### Phase 1（Rust 核心补齐与 `cas-worker` 集成）
- `crates/mathdraw-core`：
  - `sweep.rs`：基于双反射旋转最小化标架（RMF）的零扭曲扫掠，`Profile2D::Closed`（带 `earcutr` 封盖）与 `Profile2D::Open` 开放丝带。
  - `silhouette.rs`：曲面零等值线（$\mathbf{n}\cdot\mathbf{v}=0$）3D 空间串接、自身 BVH 遮挡裁剪与 Catmull-Rom 三次 Bézier 拟合（`CubicBezier2D`）。注：轮廓采用精确 3D Apparent Contour 语义，在前景管壁轻度压过背景管壁的拐弯处会出现短暂伸入折痕内侧并自然收口的 Koenderink 轮廓尖点，属真实三维自遮挡几何而非渲染伪影。
  - `expr.rs` & `ssi.rs`：隐式曲面表达式解析、`Jet3` 前向精确梯度计算、网格变号体素播种 + $2\times 3$ Gauss-Newton 伪逆投影 + 奇异点锚定的多分支曲面求交（SSI）。
  - `mesh.rs` & `scene.rs`：新增参数球面 `TriMesh3D::sphere`、`Gouraud` 逐顶点着色与平滑 Bézier 轮廓分离。
- `crates/mathdraw-pdf`：
  - `gouraud.rs`：将可见面片合并为单个 **PDF Shading Type 4（Free-Form Gouraud-Shaded Triangle Mesh）** 二进制流（零三角白缝；半透明自动包裹在 Isolated Form XObject 内），并原生输出三次 Bézier 轮廓（`c` 算子）。
  - `src/bin/phase1_demo.rs`：生成 `review/phase1_demo.pdf`（左：Gouraud Type 4 球柱 + Giac/Gauss-Newton SSI 维维安尼曲线与 HLR；右：RMF 闭合封盖管道 + 开放丝带）。
- `crates/mathdraw-cas-worker`：
  - 独立子进程 `mathdraw-cas-worker`（`trait SymbolicBackend` + `GiacCliBackend`）与带 `1.5s` 硬超时强杀的 `CasWorkerClient`，并已接入 `mathdraw-daemon` 的 `Sweep` / `IntersectSurfaces` RPC。

### Phase 2（纯核心 Haskell2010 EDSL 与 `ghcid` 热重载体验）
- 零 `{-# LANGUAGE ... #-}` 扩展、单态 `Double` 公共接口，严格遵循 `ARCHITECTURE.md` 第 5 节运算符优先级体系（`infixl 8 |>`、`infixl 6 |||`、`infixl 5 ===`、`infixr 6 <>`、`Control.Arrow.(>>>)`）：
  - `MathDraw.Core.Dual`：一阶对偶数前向自动微分（`Dual !Double !Double`），显式实现仅比较实部的 `Eq`/`Ord`、导出 `constD :: Double -> Dual`，并在 `sqrt`/`asin`/`acos`/`acosh`/`atanh` 奇异极点做导数零保护。
  - `MathDraw.Std.Layout`：物理 PostScript `pt` 单位 2D 排版（`viewport`、`mm`、`cm`、`strutX`、`strutY`、`|||`、`===`、`hcat`、`vcat`、`grid`）。
  - `MathDraw.Core` & `MathDraw.Core.Wire`：完善 `Semigroup`/`Monoid Scene3D`、`sphere`、`curve3d`（基于 `Dual`）、`Profile2D`（`circle2d`/`arc2d`）、`sweep`、`intersectSurfaces`、`withSolver`、对象置后流式修饰器（`material`/`transparency`/`shading`/`silhouette`/`lighting`/`camera`/`stroke3d`）以及安全分支提取（`firstBranch` / `requireSingleBranch`，零偏函数 `head`）。
  - `test/DualSpec.hs`：`MathDraw.Core.Dual` 纯 Haskell2010 单元测试套件。
  - `app/Phase2Demo.hs` & `haskell/.ghcid`：完整复现 Phase 1 场景的纯 Haskell2010 EDSL 演示与开箱即用 `ghcid` 热重载入口（`renderPreview :: IO ()`），输出至 `review/phase2_demo.pdf`。
  - **常驻 CAS Worker 与全算子 `DaemonCache` 缓存**：`IntersectSurfaces` 已接入 `DaemonCache`，`mathdraw-daemon` 内部常驻复用 `mathdraw-cas-worker` 与交互式 `giac` 会话（默认 `1.5 s` 超时硬杀与自动重拉，退出 0 残留子进程）。
  - **Arch Linux 实测验收记录**：
    - `cargo test --workspace` 与 `cd haskell && cabal test` 全部通过；
    - `cabal run phase2-demo`：首次运行 **72 ms**，后续缓存命中稳定 **55–58 ms**（含 `cabal run` 启动开销，与 `viviani-m0b` 持平；对比不经守护进程全链路冷启动的独立 Rust 二进制 `phase1_demo` 约 **271–283 ms**）；
    - `ghcid` 热重载保存 `.hs` 文件可实现**毫秒级 PDF 自动刷新**（`Rendered ../review/phase2_demo.pdf via mathdraw-daemon`）。

### Phase 3（工业级 3D 布尔、完备 2.5D HLR、三层投影/UV、可插拔公式引擎与多格式压缩导出）
- **纯 Rust 工业级 3D 布尔（`manifold-rust`）**：
  - `crates/mathdraw-core/src/boolean.rs`：接入纯 Rust 版 Manifold 引擎（`BoolOp::{Union, Intersect, Difference}` 与 `split_by_plane_manifold`），零 C++/CMake 依赖；支持 `SolverAuto` / `SolverManifold` 路由与 `ParametricHost` 元数据保护，`SolverCgal` 保留接口并返回结构化 `SOLVER_UNAVAILABLE`。
- **2.5D HLR 完备化与遮挡裁剪**：
  - `newell.rs`：Newell 五步偏序测试 + Tarjan 强连通分量（SCC）排序。
  - `silhouette.rs` & `scene.rs`：跨对象 BVH 遮挡检测支持虚线隐藏轮廓（`hiddenSilhouette` / `silhouetteBoth`）；`wrapOnto` 贴面多边形接入 `i_overlay` 精确 2D 布尔差集裁剪。
- **三层投影 / UV 体系**：
  - 相机层：`orthoCamera` 正交相机模式（含共线 Z 轴 `safe_up_vector` 防万向锁），支持三视图与轴测图。
  - 单对象任意平面投影层：`planeXY` / `planeXZ` / `planeYZ` / `planeFromPointNormal` / `planeFromPoints`；曲线与网格均支持法向正交投影（`projectCurveOntoPlane` / `projectMeshOntoPlane`）与指定方向斜投影（`projectCurveAlong` / `projectMeshAlong`，内部用 `i_overlay` 2D 布尔并集 + `earcutr` 消除重影；方向平行平面返回 `DEGENERATE_PROJECTION`，合法零面积投影返回有效空几何）。
  - UV 展开层：`unwrapUV` / `unwrapUVCurves` 支持自动跨周期接缝（$|\Delta u| > \pi$）断链。
- **可插拔公式引擎（`FormulaProvider`）与可配置 CAS 超时**：
  - `formula.rs`：抽象 `trait FormulaProvider`，默认内置零常驻内存的按需 `DvisvgmProvider`（`latex` + `dvisvgm --no-fonts --exact-bbox`，完整解析 `<defs>` + `<use x y xlink:href>` 字形定位，结果持久化于 `DaemonCache`），保留未来接入 `realtime-tex`（`rtex serve`）或 `Typst` 的接口。
  - `mathdraw-daemon` 新增 `--cas-timeout-ms <毫秒>`（默认 `1500`）CLI 参数，Haskell EDSL 新增 `intersectSurfacesWithTimeout` 算子级超时覆盖。
- **无损压缩 PDF / 纯矢量 SVG / 单文件 glTF 2.0（`.glb`）导出**：
  - `mathdraw-pdf` 全链路内容流、XObject 与 Shading Type 4 启用 `flate2` 无损 `/Filter /FlateDecode` 压缩（`phase1_demo.pdf` 由 **318 KB** 压缩至 **108 KB**，体积缩减 **66.1%**）；
  - `svg.rs` 导出零内嵌字体、纯 `<path>` 几何的矢量 SVG（`outputSvg`）；
  - `gltf_export.rs` 导出含顶点、法向与 PBR 透明材质的单文件二进制 glTF 2.0（`outputGltf`）。
- **新增 3 个 Phase 3 Haskell2010 演示程序**（均支持 `ghcid` 热重载）：
  - `phase3-demo`：2x2 四面板综合演示（Manifold 球减柱 + 正交/斜投影阴影、正交轴测管带虚线隐藏轮廓、正顶视 Z 轴正交视图、`unwrapUV` 跨周期缝展开），导出 `review/phase3_demo.{pdf,svg,glb}`（冷启动 81 ms / 热缓存 19 ms，PDF 108 KB）。
  - `phase3-csg-demo`：Manifold 三大布尔运算（并/交/差）与倾斜平面水密剖切演示，导出 `review/phase3_csg_demo.{pdf,svg,glb}`（冷启动 36 ms / 热缓存 12 ms，PDF 75 KB）。
  - `phase3-tex-wrap-demo`：`DvisvgmProvider` 按需矢量化 LaTeX 公式 `$\mathcal{M} = S^2 \setminus C$` 贴合圆柱并被前景圆管经 `i_overlay` 遮挡裁剪 + 三叶结任意倾斜三点平面正交/斜投影演示，导出 `review/phase3_tex_wrap_demo.{pdf,svg}`（冷启动 245 ms 含 `latex+dvisvgm` / 热缓存 16 ms，PDF 80 KB）。

## 构建与运行

### 1. 运行 Milestone 0a（纯 Rust）
```bash
cargo run --release -p mathdraw-pdf
```

### 2. 运行 Milestone 0b / Phase 2（Rust 常驻守护进程 + 纯 Haskell2010 客户端）
终端 1 启动常驻守护进程（确保同目录下已编译 `mathdraw-cas-worker`）：
```bash
cargo build --release --workspace
./target/release/mathdraw-daemon --socket /tmp/mathdraw-daemon.sock --max-cache-mb 512
```
终端 2 运行 Phase 2 Haskell2010 EDSL 演示（Arch Linux 实测含 `cabal run` 约 72 ms / 缓存命中 55 ms）：
```bash
cd haskell && cabal run phase2-demo -- /tmp/mathdraw-daemon.sock ../review/phase2_demo.pdf
```
或运行 M0b 向后兼容基准客户端：
```bash
cd haskell && cabal run viviani-m0b -- /tmp/mathdraw-daemon.sock ../review/vivianim0b.pdf
```

### 2b. 运行 Phase 3 多格式演示（PDF + SVG + glTF `.glb`）
启动守护进程时可通过 `--cas-timeout-ms` 自定义 CAS 超时（默认 1500 ms）：
```bash
./target/release/mathdraw-daemon --socket /tmp/mathdraw-daemon.sock --max-cache-mb 512 --cas-timeout-ms 3000
```
在终端 2 运行任意 Phase 3 演示：
```bash
cd haskell && cabal run phase3-demo -- /tmp/mathdraw-daemon.sock ../review/phase3_demo.pdf ../review/phase3_demo.svg ../review/phase3_demo.glb
cd haskell && cabal run phase3-csg-demo -- /tmp/mathdraw-daemon.sock ../review/phase3_csg_demo.pdf ../review/phase3_csg_demo.svg ../review/phase3_csg_demo.glb
cd haskell && cabal run phase3-tex-wrap-demo -- /tmp/mathdraw-daemon.sock ../review/phase3_tex_wrap_demo.pdf ../review/phase3_tex_wrap_demo.svg
```

### 3. 启动 `ghcid` 毫秒级热重载工作流
在终端 1 保持 `mathdraw-daemon` 常驻运行（监听默认 `/tmp/mathdraw-daemon.sock`），在终端 2 进入 `haskell/` 目录。

> 注意：如果目录下没有自定义 `.ghcid` 配置，直接运行无参数的 `ghcid` 会默认只加载 `lib` 组件并附加 `-fno-code`（仅做类型检查，不监视 `app/*.hs` 也不会执行渲染）。需要通过 `--command` 指定目标可执行文件并用 `--test=renderPreview` 指定零参渲染入口：

```bash
cd haskell

# 实时预览 phase3-demo（刷新 ../review/phase3_demo.{pdf,svg,glb}）
ghcid --command="cabal repl exe:phase3-demo" --test=renderPreview

# 实时预览 phase3-csg-demo（刷新 ../review/phase3_csg_demo.{pdf,svg,glb}）
ghcid --command="cabal repl exe:phase3-csg-demo" --test=renderPreview

# 实时预览 phase3-tex-wrap-demo（刷新 ../review/phase3_tex_wrap_demo.{pdf,svg}）
ghcid --command="cabal repl exe:phase3-tex-wrap-demo" --test=renderPreview

# 实时预览 phase2-demo（刷新 ../review/phase2_demo.pdf）
ghcid --command="cabal repl exe:phase2-demo" --test=renderPreview
```

- **同时编辑 `src/` 库源码与 `app/*.hs`**：`cabal repl exe:<name>` 默认只热重载该可执行文件自身模块；如需改动 `src/` 下库模块时自动重启重载，可附加 `--restart=src`，或直接使用轻量 `ghci -isrc` 模式：
  ```bash
  ghcid --command="cabal repl exe:phase3-demo" --restart=src --test=renderPreview
  # 或直接用 ghci 一次性加载 src + 目标 demo：
  ghcid --command="ghci -isrc app/Phase3Demo.hs" --test=renderPreview
  ```
- **通过 `haskell/.ghcid` 固化默认目标**：如果希望进入 `haskell/` 后直接运行无参 `ghcid`，可在 `haskell/.ghcid` 中写入当前正在编辑的 demo：
  ```text
  --command=cabal repl exe:phase3-demo
  --test=renderPreview
  ```

配合 `zathura` / `sioyek` / `okular` 打开对应的 `review/*.pdf`，在编辑器中保存 `.hs` 文件即可触发毫秒级增量重绘与 PDF 自动刷新。

### 4. 运行 Phase 1 纯 Rust 验证 Demo（需系统已安装 `giac`，否则自动降级纯数值 SSI）
```bash
cargo build --release --workspace
./target/release/phase1_demo review/phase1_demo.pdf
```

### 5. 运行全部单元测试
```bash
cargo test --workspace
cd haskell && cabal test
```
