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

### 3. 启动 `ghcid` 热重载工作流
在终端 1 保持 `mathdraw-daemon` 常驻运行，在终端 2 进入 `haskell/` 目录启动 `ghcid`（自动读取 `haskell/.ghcid`）：
```bash
cd haskell && ghcid
```
配合 `zathura` / `sioyek` / `okular` 打开 `review/phase2_demo.pdf`，在编辑器中保存 `.hs` 文件即可触发毫秒级增量重绘与 PDF 自动刷新。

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
