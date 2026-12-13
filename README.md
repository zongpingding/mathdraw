# MathDraw

纯矢量 3D 数学绘图引擎，采用 **Rust 微核渲染引擎 + 单一常驻 Unix Domain Socket 守护进程 + 零扩展纯核心 Haskell2010 EDSL** 架构，面向数学、物理与工程出版场景，原生输出无损 `FlateDecode` 纯矢量 PDF、矢量 SVG（位图资产保留透明通道） 与单文件二进制 glTF 2.0（`.glb`）。

- 架构设计与演进路线：[`ARCHITECTURE.md`](ARCHITECTURE.md)
- 底层原语接口手册：[`docs/PRIMITIVES.md`](docs/PRIMITIVES.md)
- [原语层重构、基准与诊断](docs/PRIMITIVE_REFACTOR.md) · [四个边界案例 PDF](review/boundary_demo.pdf)
- 仓库开发规范：[`AGENTS.md`](AGENTS.md)

## 核心特性

- **纯矢量 3D 渲染管线**：PDF Shading Type 4 单流 Gouraud 着色 + 精确外轮廓 `W* n` 抗锯齿裁剪（配 `0.5 pt` 微裙边根治 1px 阶梯锯齿）、`PerSheetGroup` 隔离透明组防白缝、3D 平面半空间 Newell + Tarjan SCC 深度排序、完整 1D/2.5D HLR 显隐轮廓与虚线拆分（不透明轮廓穿透半透明面自动叠色）、`ConeMarker3D` 三维锥体箭头自动截断防穿模、原生闭合轮廓偶数填充（消除小字号与贴面文字锯齿）。
- **底层几何原语**：参数曲面 `paramSurface`、解析锥/台 `cone`、多截面放样 `loft`、旋转/拉伸 `revolve`/`extrude`、显式多面体 `polyhedron`、RMF 无扭结扫掠 `sweep`、`Manifold` 水密布尔、`LightCut` 平面切分、Giac 奇点锚定空间交线（SSI）、曲面+曲线双侧 `ColorFunction` 逐顶点着色、三层正交/斜投影与 UV 展开、两层可配置参数（按原语选项 + 场景级 `TuningSpec`）。
- **零 CLI 依赖外部资产导入**：100% 纯 Rust 导入 SVG（`usvg`）、多页 PDF 按页提取（`hayro-svg`）、PNG/JPG（`image`）、普通文本矢量化（`ttf-parser`）及 `.obj`/`.stl` 三维网格。
- **单一守护进程托管**：仅需启动 `mathdraw-daemon`，内置 `512 MB` LRU + `Session Pinning` 缓存，并自动按需拉起、超时熔断与回收 `mathdraw-cas-worker` 和 `giac` 子进程。

## 仓库结构

| 目录 / 模块 | 职责说明 |
| --- | --- |
| `crates/mathdraw-core` | 3D 几何构造、Manifold/LightCut 切分布尔、RMF 扫掠、SSI 求交、1D/2.5D HLR、Newell 深度排序、纯 Rust 2D/3D 资产导入与公式排版抽象 |
| `crates/mathdraw-export` | 统一多后端导出：无损压缩纯矢量 PDF、纯 `<path>` 矢量 SVG、单文件二进制 glTF 2.0（`.glb`） |
| `crates/mathdraw-daemon` | 常驻 Unix Domain Socket + MessagePack 即时 RPC 守护进程与物理 `pt` 2D 排版引擎 |
| `crates/mathdraw-cas-worker` | 独立子进程隔离的常驻 Giac 符号计算 Worker（由 `mathdraw-daemon` 自动托管，默认 `1.5 s` 超时熔断） |
| `haskell/` | 零 `LANGUAGE` 扩展的纯核心 Haskell2010 EDSL 客户端（`MathDraw.Core` / `MathDraw.Core.Dual` / `MathDraw.Std.Layout` / `MathDraw.Wire.*`）与 16 个官方示例 |
| `scripts/build_all_demos.py` | 一键编译、测试并运行全部 Rust 与 Haskell 示例的 Python 脚本 |
| `docs/PRIMITIVES.md` | 冻结后的 `MathDraw.Core` 全量底层原语参考手册 |
| `review/` | 所有官方示例生成的 PDF / SVG / `.glb` 审阅输出目录 |

## 环境依赖

- **必需**：Rust 工具链（`cargo` / `rustc`）、GHC（Haskell2010，推荐 9.x）与 `cabal`（可选，脚本支持纯 `ghc` 回退）、Python 3。
- **按需可选**：
  - `giac`：运行含符号奇点求交（SSI）的示例时需要，放在 `PATH` 中即可。
  - `latex` + `dvisvgm`：运行含 TeX 公式（`texAsset` / `texLabel3d` / `texLayout`）的示例时需要。
  - `ghcid`：需要保存后自动刷新 PDF 的热重载开发体验时安装。

## 一键构建与运行全部示例（推荐）

在仓库根目录执行 `scripts/build_all_demos.py`，脚本会自动完成 Rust release 构建、运行全部 Rust 示例、托管启停单一 `mathdraw-daemon`、动态解析 `haskell/mathdraw.cabal` 并编译运行全部 Haskell 示例（产物统一输出到 `review/`）：

```bash
# 一键编译并运行全部 19 个官方示例（3 个 Rust + 16 个 Haskell）
python3 scripts/build_all_demos.py

# 同时执行 Rust 工作区测试、Haskell DualSpec 和跨会话 SessionSpec
python3 scripts/build_all_demos.py --test

# 跳过 Rust 重编，仅按关键字筛选运行指定示例（如只跑 luadraw 复刻示例）
python3 scripts/build_all_demos.py --skip-rust-build --skip-rust-demos --filter luadraw

# 强制直调全局 ghc 构建 Haskell 示例（默认检测到 cabal 时自动使用 cabal 统一并行编译）
python3 scripts/build_all_demos.py --use-ghc
```

常用参数一览：

| 参数 | 说明 |
| --- | --- |
| `--test` | 先运行 `cargo test --workspace` 和 Haskell `DualSpec`，并在启动守护进程后运行 `SessionSpec` |
| `--filter <关键字>` | 仅运行名称或文件名包含 `<关键字>` 的示例（不区分大小写） |
| `--skip-rust-build` | 跳过 `cargo build --release --workspace` |
| `--skip-rust-demos` | 跳过 3 个独立 Rust 示例（`mathdraw-export`、`phase1_demo`、`boundary_demo`） |
| `--skip-haskell` | 跳过全部 Haskell EDSL 示例 |
| `--use-cabal` / `--use-ghc` | 强制使用 `cabal`（默认检测可用时自动启用）或全局 `ghc` 编译 Haskell 示例 |
| `--socket <路径>` | 自定义临时 `mathdraw-daemon` 监听的 Unix 套接字路径（默认在独立临时目录创建，拒绝覆盖已有路径） |

> 编译缓存保存在 `.build_demos_cache/`（已加入 `.gitignore`），脚本退出时会自动终止托管的 `mathdraw-daemon` 并清理临时套接字。

## 边界示例与快速自检

在仓库根目录运行以下命令即可生成[四联图](review/boundary_demo.pdf)。它展示交叉平面的局部遮挡、三条带子的循环遮挡、圆柱斜切封盖和带奇点的维维安尼曲线。这个示例直接调用 Rust 内核和 PDF 导出器，无需启动守护进程。

```bash
cargo run --release -p mathdraw-export --bin boundary_demo
# Optional visual checks require pdftoppm and rsvg-convert.
python3 scripts/check_boundary_demo.py
```

完整安装检查请运行 `python3 scripts/build_all_demos.py --test`，它还会验证 Haskell 调用、RPC、资产和其他导出格式。发布时可单独构建运行时组件，示例保留在源码仓库供开发和验收。

```bash
cargo build --release --locked -p mathdraw-daemon -p mathdraw-cas-worker
```

## 手动开发与热重载工作流

### 1. 编译并启动单一常驻守护进程

```bash
cargo build --release --workspace
./target/release/mathdraw-daemon --socket /tmp/mathdraw-daemon.sock --max-cache-mb 512
```

- 可选参数：`--cas-timeout-ms 3000` 调整 Giac CAS 全局默认超时（默认 `1500 ms`）。
- 无需手动启动 `mathdraw-cas-worker` 或 `giac`，只要 `mathdraw-cas-worker` 与 `mathdraw-daemon` 在同一目录（或 `PATH` 中），守护进程会在首次符号计算请求时自动拉起并托管。

### 2. `ghcid` 热重载

保持 `mathdraw-daemon` 运行，在另一终端中进入 `haskell/` 目录启动 `ghcid`：

```bash
cd haskell
ghcid --command="cabal repl exe:luadraw-villarceau-demo" --test=renderPreview

# 若同时修改 haskell/src/ 下的库代码，附加 --restart=src 自动重启
ghcid --command="cabal repl exe:luadraw-villarceau-demo" --restart=src --test=renderPreview
```

用 `zathura` / `sioyek` / `okular` 打开对应的 `review/*.pdf`，保存 `.hs` 文件即可自动刷新。

### 3. 运行单元测试

```bash
cargo test --workspace
cd haskell && cabal test
```

## 官方示例一览（共 19 个）

| 分类 | 可执行名 | 源码位置 | 输出文件（`review/`） |
| --- | --- | --- | --- |
| Rust 基准 | `mathdraw-export` | `crates/mathdraw-export/src/main.rs` | `vivianim0a.pdf` |
| Rust 边界案例 | `boundary_demo` | `crates/mathdraw-export/src/bin/boundary_demo.rs` | [`boundary_demo.pdf`](review/boundary_demo.pdf) |
| Rust 基准 | `phase1_demo` | `crates/mathdraw-export/src/bin/phase1_demo.rs` | `phase1_demo.pdf` |
| 早期里程碑 | `viviani-m0b` | `haskell/app/VivianiM0b.hs` | `vivianim0b.pdf` |
| 早期里程碑 | `phase2-demo` | `haskell/app/Phase2Demo.hs` | `phase2_demo.pdf` |
| Phase 3 | `phase3-demo` | `haskell/app/Phase3Demo.hs` | `phase3_demo.{pdf,svg,glb}` |
| Phase 3 | `phase3-csg-demo` | `haskell/app/Phase3CsgDemo.hs` | `phase3_csg_demo.{pdf,svg,glb}` |
| Phase 3 | `phase3-tex-wrap-demo` | `haskell/app/Phase3TexWrapDemo.hs` | `phase3_tex_wrap_demo.{pdf,svg}` |
| Phase 3.5 | `phase35-wrap-demo` | `haskell/app/Phase35WrapDemo.hs` | `phase35_wrap_demo.{pdf,svg}` |
| Phase 3.5 | `phase35-primitives-demo` | `haskell/app/Phase35PrimitivesDemo.hs` | `phase35_primitives_demo.{pdf,svg}` |
| Phase 3.9 | `phase39-path-arrow-demo` | `haskell/app/Phase39PathArrowDemo.hs` | `phase39_path_arrow_demo.{pdf,svg}` |
| Phase 3.9 | `phase39-solids-field-demo` | `haskell/app/Phase39SolidsFieldDemo.hs` | `phase39_solids_field_demo.{pdf,svg}` |
| Phase 3.9 | `phase39-curvature-heatmap-demo` | `haskell/app/Phase39CurvatureHeatmapDemo.hs` | `phase39_curvature_heatmap_demo.{pdf,svg}` |
| Phase 3.9 | `phase39-mesh-import-demo` | `haskell/app/Phase39MeshImportDemo.hs` | `phase39_mesh_import_demo.{pdf,svg}` |
| Phase 3.9 | `phase39-colorfunction-demo` | `haskell/app/Phase39ColorFunctionDemo.hs` | `phase39_colorfunction_demo.{pdf,svg}` |
| Phase 3.9 | `phase39-tuning-demo` | `haskell/app/Phase39TuningDemo.hs` | `phase39_tuning_demo.{pdf,svg}` |
| `luadraw` 复刻 | `luadraw-sugar-box-demo` | `haskell/app/LuadrawSugarBoxDemo.hs` | `luadraw_sugar_box.{pdf,svg}` |
| `luadraw` 复刻 | `luadraw-villarceau-demo` | `haskell/app/LuadrawVillarceauDemo.hs` | `luadraw_villarceau.{pdf,svg}` |
| 边界抗锯齿验证 | `type4-clip-stress-demo` | `haskell/app/Type4ClipStressDemo.hs` | `type4_clip_stress_demo.{pdf,svg}` |

## 当前进度与下一步

- **Phase 4 前的底层原语**已完成本轮重构和回归，19 份示例 PDF 均已通过人工审阅。测试范围、性能数据和边界修复见[诊断记录](docs/PRIMITIVE_REFACTOR.md)。
- **Phase 4 规划**将基于冻结后的 `MathDraw.Core` 构建上层纯 Haskell 生态库 `MathDraw.Std.{Color, Surfaces, Plot, Fields, Decorations, Spherical, Hyperbolic, Mol}` 及 LaTeX `.pdf_tex` 双文件出版工作流。

### Hygiene & Regression Checks

```bash
python3 scripts/check_hygiene.py
cargo test --workspace
python3 scripts/build_all_demos.py --test
```
