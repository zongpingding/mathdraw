# MathDraw 项目指南

开发前阅读 [架构与开发手册](docs/ARCHITECTURE.md)，以其中的设计边界和已批准路线为准。发现架构不合理或自相矛盾时，先报告具体条目、证据和影响，等待维护者裁定后再实施相关阶段。禁止未经授权修改架构、增加功能或偏离开发路线。

## 目录职责

| 路径 | 职责 |
| --- | --- |
| `assets/` | 示例与测试的二维素材、多页 PDF 和网格输入 |
| `crates/` | 几何内核、守护进程、导出后端、独立 CAS Worker 四个生产 crate |
| `docs/` | 架构与开发、绘图原语、外部 CAS 适配器 |
| `examples/` | 仓库级示例，按 `haskell/`、`rust/`、`cas/` 区分，从仓库根目录运行渲染示例 |
| `haskell/` | `src/` 存放 EDSL、标准库和 RPC 客户端，`test/` 存放测试 |
| `packaging/` | 安装器、许可文本和最小 Cabal 模板 |
| `review/` | 供维护者人工审阅的 PDF、SVG、GLB |
| `scripts/` | 示例构建、产物检查、源码规范、打包和安装验收 |
| `target/`、`dist-newstyle/`、`.build_demos_cache/` | 工具生成的构建产物和示例缓存。发布压缩包与校验和位于 `target/dist/` |

## 开发硬规范

1. 最大控制流嵌套深度为 3。
2. 单函数不超过 100 行，复杂逻辑按职责拆分。
3. 代码注释使用英文。
4. 生产源码按功能和职责命名。开发阶段编号只用于架构、开发记录、Git 历史和阶段性示例。
5. Rust 数值容差与经验阈值集中到 `crates/mathdraw-core/src/geometry/tolerance.rs`，按物理含义和单位区分。生产代码不得散落未命名的 `1e-*`。Haskell 纯计算及共享默认值使用内部 `MathDraw.Core.Tolerance`，共享值由规范脚本检查。
6. Haskell 保持 Haskell2010，内部实现模块使用 Cabal 的 `other-modules`。变更对外原语时，同步 [PRIMITIVES.md](docs/PRIMITIVES.md) 中的签名、默认值、单位、限制和示例。声明位置按文件和符号标注。
7. 涉及 Haskell 客户端和 daemon 的 RPC 改动应同时核对两边的契约。外部 CAS 协议独立维护，契约变更同步 [CAS_ADAPTER.md](docs/CAS_ADAPTER.md)。
8. 项目目前确实没有稳定, Rust/Haskell API 也尚未承诺对外稳定，所以可以明确接受这次破坏性变更. 所以尽管放开手重构, 为了接口的统一和清晰可以零向后兼容, 也没有必要在文档中留下迁移至南之类的设计老旧接口的说明, 统统删除, 保留最新的接口即可.

## 验证入口

| 改动范围 | 从仓库根目录运行 |
| --- | --- |
| Rust | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked` |
| Haskell | `cabal test mathdraw-test`，跨会话验证用全量示例命令 |
| 源码规范与原语文档 | `python3 scripts/check_hygiene.py` |
| 渲染或示例 | `python3 scripts/build_all_demos.py --test` |
| 安装器、CLI、打包或 CAS 生命周期 | `python3 scripts/package_release.py`，随后运行 `python3 scripts/test_release.py` |

示例脚本检查产物是否刷新、非空和可解析。画序、透明度、抗锯齿与排版由维护者审阅 `review/`。保留相应示例和输出路径，便于对照历史结果。排查时先运行能复现问题的最小入口，再运行相关回归。依赖、热重载与发布操作见[开发与发布](docs/ARCHITECTURE.md#开发与发布)。
