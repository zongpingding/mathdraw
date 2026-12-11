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

## 构建与运行

### 1. 运行 Milestone 0a（纯 Rust）
```bash
cargo run --release -p mathdraw-pdf
```

### 2. 运行 Milestone 0b（Rust 守护进程 + 纯 Haskell2010 客户端）
终端 1 启动常驻守护进程：
```bash
cargo run --release -p mathdraw-daemon -- --socket /tmp/mathdraw-daemon.sock --max-cache-mb 512
```
终端 2 运行 Haskell2010 基准客户端（使用 Cabal 或直接 `ghc -XHaskell2010`）：
```bash
cd haskell && cabal run viviani-m0b -- /tmp/mathdraw-daemon.sock ../review/vivianim0b.pdf
```

### 3. 运行 Phase 1 验证 Demo（需系统已安装 `giac`，否则自动降级纯数值 SSI）
```bash
cargo build --release --workspace
./target/release/phase1_demo review/phase1_demo.pdf
```

### 4. 运行单元测试
```bash
cargo test --workspace
```
