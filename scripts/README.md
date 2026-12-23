# MathDraw 脚本说明

`scripts/` 目录按**单一职责**组织：顶层只保留可直接执行的 CLI 入口脚本，每个脚本只负责一类任务（`assemble_review.py` 作为合册门面分发脚本除外）；内部复用库、专项审计脚本与测试脚本分别收拢到子目录中。

所有命令默认在**仓库根目录**下执行（建议附带 `python3 -B` 避免生成 `__pycache__`）。

## 顶层入口一览

| 脚本 | 职责 | 产物 / 效果 |
| :--- | :--- | :--- |
| `render_demos.py` | 构建并渲染 `examples/` 下的 Haskell（Plain / Core）与 Rust 静态样例 | `review/*.{pdf,svg,glb}` |
| `render_animations.py` | 构建并渲染独立 MDVA 矢量动画样例 | `review/animations/<sample\|full>/<name>/` |
| `render_showcase.py` | 生成并压缩 README 首页三联纯矢量 SMIL SVG 展示动画 | `assets/animations/*.svg` |
| `render_lab.py` | 编译并渲染 `lab/demos/` 样例 | `review/lab/*.{pdf,svg}`（可选同步渲染文字排版研究到 `review/text/`） |
| `render_stress.py` | 渲染压测图件与视频（PDF / SVG / MP4） | `review/stress/<smoke\|full>/` |
| `assemble_review.py` | **合册门面**：按需调度上述生成器，合并并生成带书签的审阅合册 | `review/mathdraw_demos.pdf` 与 `.index.tsv` |
| `verify_all.py` | 运行全仓验证套件（源码卫生、Rust 测试、Haskell 含实时 daemon 测试、合册脚本单测） | 终端汇总报告 |
| `check_hygiene.py` | 源码规范检查（函数长度、嵌套深度、ASCII 注释、容差同步、RPC 协议版本一致） | 终端校验结果 |
| `package_release.py` | 构建运行时发布压缩包与校验文件 | `target/dist/mathdraw-*.tar.gz`、`SHA256SUMS` |

## 常用命令

### 1. 渲染静态样例（`examples/`）

```sh
# 构建 Rust 工作区并渲染全部 Haskell + Rust 静态样例
python3 -B scripts/render_demos.py

# 跳过 Rust 编译，只按子串过滤单个样例，并校验输出可读性
python3 -B scripts/render_demos.py --skip-rust-build --filter decal-visibility --verify-outputs

# 只渲染 Haskell 或只渲染 Rust
python3 -B scripts/render_demos.py --skip-rust
python3 -B scripts/render_demos.py --skip-haskell
```

### 2. 渲染 Lab 样例（`lab/demos/`）

```sh
# 渲染全部 22 个 Lab 主图件到 review/lab/
python3 -B scripts/render_lab.py

# 同时把 9 个文字/区域排版研究样例渲染到 review/text/
python3 -B scripts/render_lab.py --with-text-studies

# 按名称过滤单个 Lab 样例（跳过 daemon 重编）
python3 -B scripts/render_lab.py --skip-rust-build --filter quick_plot
```

### 3. 渲染独立 MDVA 动画

```sh
# 默认渲染短样片（sample 档）
python3 -B scripts/render_animations.py

# 渲染完整帧数（full 档），并按名称过滤
python3 -B scripts/render_animations.py --profile full --filter sphere-eversion

# 渲染后调用 Node.js 校验 MDVA 播放器解码
python3 -B scripts/render_animations.py --verify-player
```

### 4. 更新 README 首页展示动画

```sh
# 重建并压缩全部 3 个 README 纯矢量 SMIL SVG 动画到 assets/animations/
python3 -B scripts/render_showcase.py

# 跳过 daemon 编译，只重渲染其中单个动画
python3 -B scripts/render_showcase.py --skip-rust-build --filter sphere-eversion
```

### 5. 渲染压测图件

```sh
# 冒烟档（smoke）
python3 -B scripts/render_stress.py

# 全量档（full）
python3 -B scripts/render_stress.py --full

# 指定图号与格式（如 10 号十二面体 SVG 动画、13 号 2400 帧 MP4、14 号极限描边）
python3 -B scripts/render_stress.py --figure 10 --format svg
python3 -B scripts/render_stress.py --figure 13 --format mp4 --timeout 900
python3 -B scripts/render_stress.py --figure 14 --format svg
```

### 5. 组装带书签的审阅合册（门面脚本）

```sh
# 重新生成全部 7 个分组并合并为 review/mathdraw_demos.pdf（严格模式）
python3 -B scripts/assemble_review.py --run --strict

# 全量压测 + 完整动画关键帧
python3 -B scripts/assemble_review.py --run --full --animations full

# 仅重新生成并合并指定分组（可重复指定 --only）
python3 -B scripts/assemble_review.py --run --only lab
python3 -B scripts/assemble_review.py --only lab --only text --original-width -o review/type.pdf

# 仅合并 review/ 下已有 PDF，自定义页面宽度（pt）
python3 -B scripts/assemble_review.py -o review/my-review.pdf --width 720
```

合册包含的 7 个分组与来源目录对照：

| 分组名（`--only`） | 书签标题 | PDF 来源目录 |
| :--- | :--- | :--- |
| `demo` | Plain & Core | `review/*.pdf`（Haskell 静态样例） |
| `rust` | Rust | `review/*.pdf`（Rust 静态样例） |
| `stress` | Stress | `review/stress/<smoke\|full>/` |
| `lab` | Lab | `review/lab/*.pdf` |
| `text` | Text & Formula | `review/text/*.pdf`、`review/text/after/`、`review/text/positioned/` |
| `stroke` | Stroke | `review/stroke/{opacity,assets,frames}.pdf` |
| `animation` | Animation keyframes | `review/animations/<sample\|full>/<name>/*.pdf` |

### 6. 全仓测试与源码卫生

```sh
# 运行全部 4 套测试（hygiene + Rust + Haskell 实时 daemon + 合册脚本单测）
python3 -B scripts/verify_all.py

# 只运行指定套件（可重复）
python3 -B scripts/verify_all.py --only hygiene --only review
python3 -B scripts/verify_all.py --only rust

# 单独运行源码规范检查
python3 -B scripts/check_hygiene.py
```

### 7. 发版打包与安装验收

```sh
python3 -B scripts/package_release.py
python3 -B scripts/tests/test_release.py
```

## 子目录结构

- `scripts/lib/`：内部 Python 复用模块（非直接执行入口）
  - `daemon.py`：临时 `mathdraw-daemon` 生命周期管理、Cabal/GHC 构建与 PDF/SVG/GLB 基础校验
  - `animations.py`：MDVA 动画注册表与二进制头尾结构校验
  - `review_sources.py`：合册 7 分组源发现与生成器分发
  - `review_pdf.py`：基于 `qpdf --json=2` 的页面等比缩放与两级书签生成
- `scripts/audits/`：专项导出审计与排查工具
  - `check_text_exports.py`：原生文字与 PDF 字体嵌入回读审计
  - `check_stroke_exports.py`：描边几何契约与样张审计
  - `check_animation.js`：Node.js 侧校验 MDVA 帧解码器
  - `probe_pdf_shader.py`：PDF 着色流离线实验探针
- `scripts/tests/`：脚本与打包验收测试
  - `test_review_assembly.py`：合册裁剪、旋转、书签与失败原子性回归测试
  - `test_release.py`：临时安装前缀下的发版包端到端验收测试
- `scripts/hygiene/`：Rust AST 复杂度与容差检查器（由 `check_hygiene.py` 调用）
- `scripts/text_audit/`、`scripts/stroke_audit/`：文字与描边审计辅助库（其中 `text_audit/session.py` 提供共享 RPC 测试客户端与 `CORE_RPC_VERSION` 常量）
