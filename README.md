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
- `haskell/`（零 `LANGUAGE` 扩展纯核心 Haskell2010，仅依赖 `base` / `bytestring` / `network`）：
  - `MathDraw.Wire.MsgPack` & `MathDraw.Wire.Client`：纯 Haskell2010 MessagePack 编解码器与 Unix Socket RPC 客户端。
  - `MathDraw.Core`：高优先级 `infixl 8 |>`、`|||`、`===`、`Draw` Monad 与 `runMathDraw`（退出自动发送 `EndSession`）。
  - `app/VivianiM0b.hs`：通过 `mathdraw-daemon` 复现 M0a 双视图基准图，输出至 `review/vivianim0b.pdf`。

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
（首次冷缓存约 `10 ms`，第二次运行新 Haskell 进程命中守护进程热缓存 `< 5 ms`。）

### 3. 运行单元测试
```bash
cargo test --workspace
```
