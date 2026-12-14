# MathDraw

纯矢量 3D 数学绘图引擎，采用 **Rust 微核渲染引擎 + 单一常驻 Unix Domain Socket 守护进程 + 零扩展纯核心 Haskell2010 EDSL** 架构，面向数学、物理与工程出版场景，原生输出 PDF、SVG 与单文件二进制 glTF 2.0（`.glb`）。PDF 和 SVG 保留矢量几何，导入的位图按图像嵌入并保留透明通道。

- 架构设计与演进路线：[`ARCHITECTURE.md`](ARCHITECTURE.md)
- 底层原语接口手册：[`docs/PRIMITIVES.md`](docs/PRIMITIVES.md)
- [原语层重构、基准与诊断](docs/PRIMITIVE_REFACTOR.md) · [四个边界案例 PDF](review/boundary_demo.pdf)
- 仓库开发规范：[`AGENTS.md`](AGENTS.md)

## 核心特性

- **纯矢量 3D 渲染管线**：PDF Shading Type 4 单流 Gouraud 着色 + 精确外轮廓 `W* n` 抗锯齿裁剪（配 `0.5 pt` 微裙边根治 1px 阶梯锯齿）、`PerSheetGroup` 隔离透明组防白缝、3D 平面半空间 Newell + Tarjan SCC 深度排序、完整 1D/2.5D HLR 显隐轮廓与虚线拆分（不透明轮廓穿透半透明面自动叠色）、`ConeMarker3D` 三维锥体箭头自动截断防穿模、原生闭合轮廓偶数填充（消除小字号与贴面文字锯齿）。
- **曲面贴图和可见性**。`wrapWith` 为单环、公式、多色矢量和位图统一设置颜色、背面和整组不透明度。`renderWith defaultRenderOptions` 绘制三维图，`unwrapUVItems` 展开完整内容，`unwrapVisibleUV` 提取指定视角的可见贡献。参见[贴面和展开示例](docs/PRIMITIVES.md#8-曲面-uv-贴合与参数域展开)。本次接口变更要求 daemon 与 Haskell 客户端同时更新。
- **底层几何原语**：参数曲面 `paramSurface`、解析锥/台 `cone`、多截面放样 `loft`、旋转/拉伸 `revolve`/`extrude`、显式多面体 `polyhedron`、RMF 无扭结扫掠 `sweep`、`Manifold` 水密布尔、`LightCut` 平面切分、Giac 奇点锚定空间交线（SSI）、曲面+曲线双侧 `ColorFunction` 逐顶点着色、三层正交/斜投影与 UV 展开、两层可配置参数（按原语选项 + 场景级 `TuningSpec`）。
- **零 CLI 依赖外部资产导入**：100% 纯 Rust 导入 SVG（`usvg`）、多页 PDF 按页提取（`hayro-svg`）、PNG/JPG（`image`）、普通文本矢量化（`ttf-parser`）及 `.obj`/`.stl` 三维网格。
- **单一守护进程托管**：启动 `mathdraw daemon`，内置 `512 MB` LRU + `Session Pinning` 缓存，启动时探测并托管 `mathdraw-cas-worker` 和 `giac` 子进程。

## 仓库结构

| 目录 / 模块 | 职责说明 |
| --- | --- |
| `crates/mathdraw-core` | 3D 几何构造、Manifold/LightCut 切分布尔、RMF 扫掠、SSI 求交、1D/2.5D HLR、Newell 深度排序、纯 Rust 2D/3D 资产导入与公式排版抽象 |
| `crates/mathdraw-export` | PDF 与 SVG 面板导出、位图及透明资源复用、三维网格 GLB 导出 |
| `crates/mathdraw-daemon` | 统一 CLI、自检、常驻 Unix Domain Socket + MessagePack 即时 RPC 守护进程与物理 `pt` 2D 排版引擎 |
| `crates/mathdraw-cas-worker` | 独立子进程隔离的常驻 Giac 符号计算 Worker（由 `mathdraw-daemon` 自动托管，默认 `1.5 s` 超时熔断） |
| `haskell/` | 零 `LANGUAGE` 扩展的纯核心 Haskell2010 EDSL 客户端（`MathDraw.Core` / `MathDraw.Core.Dual` / `MathDraw.Std.Layout` / `MathDraw.Wire.*`）与 20 个官方示例 |
| `scripts/build_all_demos.py` | 一键编译、测试并运行全部 Rust 与 Haskell 示例的 Python 脚本 |
| `docs/PRIMITIVES.md` | `MathDraw.Core` 全量底层原语参考手册 |
| `review/` | 所有官方示例生成的 PDF / SVG / `.glb` 审阅输出目录 |

## 安装与自检

首个打包目标为 Linux x86-64。安装前让 `giac`、`ghc` 和 `cabal` 在 PATH 中可用。Haskell 依赖包括 `base`、`bytestring`、`directory` 和 `network`。自检使用离线 Cabal，须先准备好兼容版本。安装器、构建与验收脚本使用 Python 3，已安装的默认 CLI 可独立运行。源码构建还需 Rust 和 Cargo。

LaTeX 路径需要 `latex`、amsmath、amssymb 和 `dvisvgm`，Typst 路径需要带内置字体的 `typst`。两者独立可选。完整示例、发布验收需要两套工具及 `pdfinfo`。热重载可选 `ghcid`。

在源码根目录执行 `python3 scripts/package_release.py`，得到 `target/dist/` 下的运行时包、Cabal 源码包和 `SHA256SUMS`。以下命令在包含这三个文件的目录执行。版本号取自当前工作区，尚未正式发布。

```bash
sha256sum -c SHA256SUMS
tar -xzf mathdraw-0.1.0-linux-x86_64.tar.gz
cd mathdraw-0.1.0-linux-x86_64
python3 install.py --prefix "$HOME/.local"
export PATH="$HOME/.local/bin:$PATH"
mathdraw --version
mathdraw --check
mathdraw daemon
```

安装器把配套程序放在 `<prefix>/libexec/mathdraw/0.1.0/`，模板、源码库、清单和许可放在 `<prefix>/share/mathdraw/0.1.0/`。校验和自检成功后才切换 `bin/mathdraw`。如缺少 Cabal 依赖，先将解包目录中的 `share/template` 和 `share/haskell` 按下例复制到项目，在可联网环境中运行 `cabal update` 和 `cabal build`，然后重新安装。独立的 `mathdraw-0.1.0.0.tar.gz` 也可在已有 Cabal 工程中使用。

在另一个终端从模板生成 `sphere.pdf`、`sphere.svg` 和 `sphere.glb`。默认套接字为 `/tmp/mathdraw-daemon.sock`，可给两端设置同一个 `MATHDRAW_SOCKET`。

```bash
share="$HOME/.local/share/mathdraw/0.1.0"
cp -R "$share/template" my-drawing
cp -R "$share/haskell" my-drawing/mathdraw
cd my-drawing
cabal run --offline exe:mathdraw-example
```

升级时使用新版安装器和相同前缀。指定 `python3 install.py --activate 0.1.0` 可重新检查、激活已经安装的版本。`python3 install.py --uninstall 0.1.0` 校验清单后只删除该版本所属文件，修改过的文件会阻止卸载。自定义前缀需始终传入相同的 `--prefix`。切换版本后重启旧服务，保留自己的绘图工程。

| 命令或选项 | 判定与排查 |
| --- | --- |
| `mathdraw --check` | 在私有套接字上验证两次会话、真实 Giac、几何和消隐、两套公式、离线 Haskell 工程与三种输出。无需运行示例或停止原服务。 |
| `--strict` | 将可选排版工具的警告提升为失败。安装器同样接受此参数。必需项通过返回 0，失败或必需检查被跳过返回 1，参数错误返回 2。 |
| `--color auto\|always\|never` | 自动模式在终端输出绿色 PASS、黄色 WARN 和红色 FAIL。重定向、非空 NO_COLOR 或 TERM=dumb 时关闭颜色。显式选项优先。 |
| `--cas-adapter /absolute/path` | 自检和 daemon 均接受。Giac 与选定后端须分别通过。详见[外部 CAS 协议和适配器样例](docs/CAS_ADAPTER.md)。 |

Giac 检查失败时先核实打印的路径和版本。服务启动必须完成真实求解，单次运行失败的数值降级无法通过安装检查。若提示地址占用，请为新实例选择不同的 `--socket`。检查安装版本不一致时，重新安装配套组件。公式工具报错时，按所选后端检查语法、字体和可执行文件。

## 一键构建与运行全部示例（推荐）

在仓库根目录执行 `scripts/build_all_demos.py`，脚本会自动完成 Rust release 构建、运行全部 Rust 示例、托管启停单一 `mathdraw-daemon`、动态解析 `haskell/mathdraw.cabal` 并编译运行全部 Haskell 示例（产物统一输出到 `review/`）：

```bash
# 一键编译并运行全部 23 个官方示例（3 个 Rust + 20 个 Haskell）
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
| `--test` | 先运行 `cargo test --workspace` 和 Haskell `DualSpec`，运行 `SessionSpec`，检查本次产出的 PDF 可读性、SVG 根节点和 GLB 数据块。缺少 pdfinfo 时明确跳过 PDF 解析 |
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
```

使用 `mathdraw --check` 检查安装，用 `python3 scripts/build_all_demos.py --test` 回归全部示例。运行时包只带最小模板，完整示例源码保留在仓库。

## 手动开发与热重载工作流

### 1. 编译并启动单一常驻守护进程

```bash
cargo build --release --workspace
./target/release/mathdraw-daemon --socket /tmp/mathdraw-daemon.sock --max-cache-mb 512
```

- 可选参数：`--cas-timeout-ms 3000` 调整 Giac CAS 全局默认超时（默认 `1500 ms`）。
- 无需手动启动 `mathdraw-cas-worker` 或 `giac`，守护进程在同一目录查找配套 Worker，启动时验证 Giac，随后复用进程。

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

## 官方示例一览（共 23 个）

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
| 混合排版 | `formula-backends-demo` | `haskell/app/FormulaBackendsDemo.hs` | [PDF](review/formula_backends.pdf) · [SVG](review/formula_backends.svg) |
| 旋转曲面与尖顶 | `revolution-edges-demo` | `haskell/app/RevolutionEdgesDemo.hs` | [PDF](review/revolution_edges.pdf) · [SVG](review/revolution_edges.svg) |
| 矢量与位图遮挡 | `decal-visibility-demo` | `haskell/app/DecalVisibilityDemo.hs` | [PDF](review/decal_visibility.pdf) · [SVG](review/decal_visibility.svg) |
| 两种 UV 展开 | `unwrap-visibility-demo` | `haskell/app/UnwrapVisibilityDemo.hs` | [PDF](review/unwrap_visibility.pdf) · [SVG](review/unwrap_visibility.svg) |

## 当前进度与下一步

- **Phase 4 前的原语验收**。[可见性重构](docs/PRIMITIVE_VISIBILITY_PLAN.md)新增 3 个示例。维护者清空 `review/` 后运行 `python3 scripts/build_all_demos.py --test`，重新生成全部产物并逐份审阅，23 份 PDF 全部通过。[发布推进计划](docs/PRIMITIVE_RELEASE_PLAN.md) · [重构与验收记录](docs/PRIMITIVE_REFACTOR.md)
- **Phase 4 规划**将基于冻结后的 `MathDraw.Core` 构建上层纯 Haskell 生态库 `MathDraw.Std.{Color, Surfaces, Plot, Fields, Decorations, Spherical, Hyperbolic, Mol}` 及 LaTeX `.pdf_tex` 双文件出版工作流。

### Hygiene & Regression Checks

```bash
python3 scripts/check_hygiene.py
cargo test --workspace
python3 scripts/build_all_demos.py --test
```

## 底层库与致谢

感谢以下开源项目的作者、维护者和贡献者。借助这些工具，MathDraw 可以把开发精力集中在数学绘图、三维消隐和矢量输出上。

| 用途 | 项目及其在 MathDraw 中的作用 |
| --- | --- |
| 几何与可见性 | [glam](https://crates.io/crates/glam) 提供向量和矩阵运算。[Parry](https://crates.io/crates/parry3d-f64) 的空间索引和射线查询用于求交与消隐。 |
| 网格和轮廓 | [manifold-rust](https://crates.io/crates/manifold-rust) 处理实体布尔运算，[i_overlay](https://crates.io/crates/i_overlay) 处理二维轮廓布尔运算和偏移，[earcutr](https://crates.io/crates/earcutr) 为带孔截面等多边形生成三角网格。 |
| 图形与字体导入 | [usvg](https://crates.io/crates/usvg) 解析 SVG，[hayro-svg](https://crates.io/crates/hayro-svg) 将 PDF 页面转换为 SVG，[ttf-parser](https://crates.io/crates/ttf-parser) 提取字形轮廓，[image](https://crates.io/crates/image) 读写位图。 |
| PDF 输出 | [pdf-writer](https://crates.io/crates/pdf-writer) 写入页面、透明组和三角网格着色对象，[flate2](https://crates.io/crates/flate2) 压缩 PDF 数据流。 |
| 进程通信 | Haskell 的 [network](https://hackage.haskell.org/package/network) 连接本地 Unix 套接字。Rust 端通过 [Serde](https://serde.rs/) 和 [rmp-serde](https://crates.io/crates/rmp-serde) 处理 MessagePack 请求与响应。[serde_json](https://crates.io/crates/serde_json) 用于符号计算进程通信和 GLB 场景描述。 |
| 符号计算与公式排版 | [Giac / Xcas](https://www-fourier.univ-grenoble-alpes.fr/~parisse/giac.html) 为隐式曲面交线求解提供候选奇点。[LaTeX](https://www.latex-project.org/) 和 [dvisvgm](https://dvisvgm.de/) 将 TeX 数学公式转换为矢量路径。[Typst](https://typst.app/) 提供另一套公式语法和透明 SVG 排版。 |
