# MathDraw v0.1.0 开源发布规划（Commit 97–100）

当前进度：**96 commits**。本计划将剩余 4 个核心 commit 按「内核稳定性 → 文档与契约对齐 → `mathdraw_demos.pdf` 样张精修与洁净构建 → 正式打 tag 发布」的依赖顺序推进，确保首个公开版本（`v0.1.0`）在代码质量、视觉呈现与开箱体验上全部闭环。

## 总览路线表

| Commit | 主题 | 核心交付 | 完成判据 |
| --- | --- | --- | --- |
| **97** | 内核最终审计 | Bug/退化几何修复、资源生命周期与异常边界回归测试、降级验证 | Rust/Haskell 全量单测与 `clippy` / `-Wall -Werror` 零告警；精简环境降级通过 |
| **98** | 全面审查文档 | 中英文手册签名核对、三层稳定性声明、架构文档与 TeX 源对齐 | 所有公开原语与默认行为和实现 100% 一致，无文档漂移 |
| **99** | 样张整理与洁净构建 | `mathdraw_demos.pdf` 逐组微调、README Gallery、安装说明、`LICENSE`、干净环境盲测 | `assemble_review.py --run --strict` 全绿，全新目录按 README 一次跑通 |
| **100** | 正式开源 Release | 版本号落定、`CHANGELOG.md`、annotated tag `v0.1.0`、Release 附件 | 仓库整洁无缓存残留，GitHub Release 附带可直接预览的矢量 PDF 与离线 HTML |

---

## Commit 97：内核最终审计与稳定性冻结

目标：在公开前把底层几何、会话协议、资源生命周期与异常路径收口，建立稳定的 `v0.1.0` 回归基线。

### 审计与回归清单

* \[ \] **几何与可见性边界复查**：检查近相切交线（SSI）、布尔切分退化薄片、透明层排序、Type 4 渐变裁切与 HLR 轮廓断链等高频风险点，为发现的潜在缺陷补齐最小回归单测。
* \[ \] **资源生命周期与协议守卫**：
  * \[ \] 核对 Core RPC v11 线协议字段、结构化错误码与 256 MiB 单帧上限校验。
  * \[ \] 核对 `withScope` 资源交接、过期句柄拒绝、跨会话动画取消隔离（`finishAnim`/`abortAnim`）及 `--max-cache-mb` LRU 驱逐行为。
* \[ \] **外部工具缺失的优雅降级**：
  * \[ \] 在无 `latex`、`typst`、`giac`、`ffmpeg` 的精简 `PATH` 下执行 `mathdraw --check` 与核心数值/几何测试，确认纯几何路径完全可用，缺失工具时返回清晰诊断而非 panic。
* \[ \] **静态检查与告警清零**：
  * \[ \] `cargo clippy --workspace --all-targets` 零告警。
  * \[ \] `cargo test --workspace --locked` 全绿。
  * \[ \] Haskell `Core` / `Plain` / `Lab` 在 `-Wall -Werror` 下零告警，无遗留调试日志或死代码。
  * \[ \] `python3 scripts/check_hygiene.py` 与 `python3 lab/scripts/check_lab.py --smoke` 全绿。

---

## Commit 98：全面审查文档与契约对齐

目标：消除代码快速演进带来的文档漂移，明确项目边界与各层 API 的稳定性预期。

### 文档核对清单

* \[ \] **原语与接口签名逐项核对**：
  * \[ \] `docs/PRIMITIVES.md` / `docs/PRIMITIVES.zh-CN.md`：核对 `MathDraw.Core` 公开类型、函数签名、默认参数与错误码。
  * \[ \] `docs/PLAIN.md` / `docs/PLAIN.zh-CN.md`：核对 `MathDraw.Plain` 默认预设与调优字段。
  * \[ \] `docs/QUICKSTART.md` / `docs/QUICKSTART.zh-CN.md` & `docs/COOKBOOK*.md`：确认所有示例代码可直接编译运行。
  * \[ \] `docs/CAS_ADAPTER.md`：核对 JSON Lines v2 协议字段与超时/回退语义。
  * \[ \] `lab/API_REFERENCE.md`：核对全部 15 个公开 `MathDraw.Lab.*` 模块签名与最新功能（`WuProver`、`euAutoLabels` 等）。
* \[ \] **明确三层稳定性承诺**：
  * \[ \] 在 `README.md` 与 `docs/ARCHITECTURE.md` 中清晰区分：`MathDraw.Core`（微核原语 + RPC v11）与 `MathDraw.Plain` 为稳定基线；`lab/` 为高阶领域扩展与实验层（迭代更灵活）。
* \[ \] **边界声明与单一事实源**：
  * \[ \] 确认 `docs/ARCHITECTURE.md` 中的非目标声明完整（MathDraw 聚焦矢量出版与 MDVA 矢量动画，不专门扩展/优化位图视频导出）。
  * \[ \] 核查 `docs/ARCHITECTURE_TeX/mathdraw_architecture.pdf`：要么同步重编，要么明确标注以 `docs/ARCHITECTURE.md` 为唯一事实源。

---

## Commit 99：`mathdraw_demos.pdf` 精修、Gallery 与干净环境验证

目标：把合册样张、首屏视觉展示和外部用户“从零到出图”的上手体验打磨到位。

### 1. `review/mathdraw_demos.pdf` 样例整理与微调

`review/mathdraw_demos.pdf` 由 `scripts/assemble_review.py` 汇总 7 大分组并生成书签与 `.index.tsv`：

* \[ \] **全量重跑合册**：执行 `python3 -B scripts/assemble_review.py --run --strict`，检查无报错、无缺页、书签层级完整。
* \[ \] **按 7 大分组逐页视觉审阅与微调**（微调单组时可用 `--only <group>` 快速局部重出）：
  * \[ \] **Plain 与 Core**：检查布局边距、图注清晰度与 3D 消隐边缘。
  * \[ \] **Rust**：检查底层内核示例输出与排版一致性。
  * \[ \] **压力测试（Stress）**：核对万神殿、链式布尔、穿插遮挡等重负载样张零白缝、零断线。
  * \[ \] **Lab**：重点核对新增高阶示例（`ThemeShowcase`、`EuclidShowcase`、`AdvancedEuclid`、`GeometricSceneShowcase`、`AutoLabelShowcase`、`CoaxialPencilsShowcase`）。
  * \[ \] **文字与公式**：核对 LaTeX/Typst 公式基线对齐、字形清晰度与区域排版。
  * \[ \] **描边**：核对发丝线、虚线相位与极细/极粗描边表现。
  * \[ \] **动画关键帧**：核对关键帧采样构图与标注完整性。
* \[ \] **裁剪冗余或过时样例**：剔除重复度高或审美掉队的测试图，保持合册整体达到出版级水准。

### 2. README Gallery 与开源基础信息

* \[ \] **README 首屏 Gallery（精选 4–6 张代表作）**：
  * \[ \] 万神殿半剖 3D 矢量消隐（展示 3D 实体布尔 + 精确可见性 + 紧凑矢量输出）
  * \[ \] 《几何瑰宝》图 8.36 正交共轴圆系（展示 `Euclid` DSL + 50 标签全自动零遮挡避让 `euAutoLabels`）
  * \[ \] `GeometricScene` + 吴方法自动发现与证明（展示约束求解 + 纯 Haskell 符号证明闭环）
  * \[ \] 跨亏格变形 / 球面外翻 MDVA 矢量动画（展示高帧率纯矢量离线动画）
  * \[ \] 1–2 张出版级函数/曲面/排版代表图（展示 `Theme` 语法与公式文字混排）
* \[ \] **安装与快速上手说明**：明确 Rust/Cargo、GHC/Cabal、可选工具（`latex`/`dvisvgm`/`typst`/`giac`/`qpdf`/`ffmpeg`）的版本要求与最短运行命令。
* \[ \] **许可证与元数据**：确认根目录 `LICENSE` 文件与 `Cargo.toml`、`haskell/mathdraw.cabal`、`lab/mathdraw-lab.cabal` 的 license 字段一致。
* \[ \] **版本号统一**：同步对齐 `Cargo.toml`（workspace）、`haskell/mathdraw.cabal`、`lab/mathdraw-lab.cabal` 及 `mathdraw --version` 至 `0.1.0`。

### 3. 干净环境构建与仓库卫生

* \[ \] **全新目录盲测**：将仓库导出到干净目录，严格按 `README.md` 步骤完整执行编译并渲染第一张 Quickstart 图形。
* \[ \] **缓存与路径清理**：核查 `.gitignore` 与 `git status`，确保未误提交 `review/`、`.build_demos_cache/`、`lab/.cache/`、`lab/out/`、`target/`、`dist-newstyle/` 及任何本机绝对路径硬编码。

---

## Commit 100：正式开源与 `v0.1.0` Release

目标：保持第 100 个 commit 极致干净，只承载发布定稿信息。

* \[ \] 编写 `CHANGELOG.md` 首个公开版本（`v0.1.0`）发布说明，简述核心能力、架构亮点与已知边界。
* \[ \] 复核最终 `git diff` 仅包含版本定稿与发布文档，无临时改动。
* \[ \] 创建带注释的发布标签：

  ```bash
  git tag -a v0.1.0 -m "MathDraw v0.1.0: Initial public release"
  ```
* \[ \] 在 Release 页面附带可直接预览的体验包（方便未安装工具链的读者先看效果）：
  * \[ \] `mathdraw_demos.pdf`（完整矢量审阅合册）
  * \[ \] 2–3 份单页代表性矢量 PDF（如万神殿半剖、图 8.36 正交共轴圆系）
  * \[ \] 1–2 份离线单文件 MDVA 矢量动画 `.html` 播放器（如 `genus-morph` / `sphere-eversion`）

---

## 常用验收命令速查

```bash
# 1. Rust 工作区构建、单测与静态检查
cargo build --release --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets

# 2. 仓库卫生与 Lab 冒烟检查
python3 scripts/check_hygiene.py
python3 lab/scripts/check_lab.py --smoke

# 3. 动画抽样验收（含曼德博罗双管线边界压测）
python3 scripts/render_animations.py --profile sample --skip-rust-build

# 4. 生成完整审阅合册 review/mathdraw_demos.pdf（严格模式）
python3 -B scripts/assemble_review.py --run --strict

# 5. 局部微调时仅重跑指定分组（示例：只跑 lab 或 stress）
python3 -B scripts/assemble_review.py --run --only lab
python3 -B scripts/assemble_review.py --run --only stress
```