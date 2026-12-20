# MathDraw 描边修复与验证记录

2026-12-20 · 基线 `12c6336c33ad8ee5333e134734f8043703a18517` · Core RPC v5 → v6 · CAS v2

[实施计划](MATHDRAW_STROKE_CORE_FIX_PLAN.md)第 1 节的四项定向变更已实施。**两组共 12 页均已通过用户目视审阅。Core-Gap-01 已关闭，Haskell Core 描边接口已重新冻结。** 后续 Core 变更继续按 [AGENTS.md](../AGENTS.md) 第 8 条单独裁定。

## 样张入口

在工作区的 `review/stroke/` 打开 `stroke-pending.pdf` 查看第二组已通过的 6 页（保留原审阅文件名），或打开 `stroke-review.pdf` 查看全部 12 页。每张单页都有同名 SVG。合册仅使用指定的输入文件，不扫描旧目录。`review/all_review.pdf`、`review/text/` 和原合册脚本保持不变。

| 第二组页码 | 全册页 | 文件名 | 观察点 |
|---|---|---|---|
| 1 | 1 | `09-before` | v5 原图，轮廓和填充均被写为 0.1 |
| 2 | 2 | `09-alpha` | 仅分开 alpha，仍为圆角。可见镜像图的原有标注靠近斜边 |
| 3 | 3 | `09-after` | 1.35 pt 斜接，上限 20。底部 6.0377° 三角形的外尖端离数学顶点约 12.82 pt |
| 第一组 1–6 | 4–9 | `14-matrix`、`14-needles`、`14-caps`、`14-seams`、`14-torture`、`14-spikes` | 九种组合、临界角、短线、虚线、闭合与折返、超长尖端 |
| 4 | 10 | `opacity` | 重复面板中的七对填充与描边透明度，最右边为不透明对照 |
| 5 | 11 | `assets` | 直接路径、结构化资产、SVG 路径资产、外部 SVG 的自然尺寸与墨迹边界 |
| 6 | 12 | `frames` | 玻璃球、明暗轮廓、带两端箭头的曲线。只把独立网格边由平帽改为方帽，第三帧恢复原样 |

已通过的独立合册 `14-extremes.pdf` 的 SHA-256 是 `29aec86c8a33fab4c92edf67301e68cab17f1f51ccefa2a244553cde6871e8f8`。极端参数下允许查看器的栅格化差异。第 6 页 0.25°、上限 459 的尖端可在 pdftocairo 中看到，pdftoppm 的同尺度预览会截短它。PDF 内容流中实际是 458 和 459 两个不同的上限。零长度方帽短划也可能显示为空，下一行给出 0.01 pt 的对照。按审阅意见保留原生描边，不针对查看器改写坐标或阈值。

## 迁移与实现

- [Core 类型](../haskell/src/MathDraw/Core/Types.hs)及[编码](../haskell/src/MathDraw/Core/Encode.hs)与 [Rust 类型](../crates/mathdraw-core/src/geometry/types.rs)配套。旧三参数构造迁移到 `StrokeStyle c w ds JoinRound CapRound 4`。旧 `AssetFlattenSpec 10 0.35` 改为 `AssetFlattenSpec 10`，保留原步数。39 个 Haskell 文件的差异中涉及上述两类声明或构造。无新增 Draw、RPC 请求种类、CAS 操作或公开场景节点字段。v5、v6 客户端及 daemon 需同步升级。
- [Plain](PLAIN.zh-CN.md) 的基础画笔保留原签名，Lab 的主题、覆盖与清除直接映射到 Core。Lab 09 只更换三角形的 join 和 limit。`EndpointAlignment` 与 `StrokeAlignment` 留给 Plain 专题。本轮不提供任何没有实现的对齐参数。
- PDF 对每条叠层路径保存和恢复图形状态。ExtGState 用有序的填充和描边 alpha 对做键。PDF、SVG 后端分别复用各自的画笔输出。绘制同一路径时保持控制点和闭合命令。原生直线与 Bézier 的 SVG 坐标及相应页面、面板输出精度提高到小数点后四位。
- [矢量导入](../crates/mathdraw-core/src/mapping/asset.rs)在路径局部坐标使用 usvg 和 tiny-skia-path 展开虚线与笔画，随后变换、离散、按填充规则合并并取实际外框。保留 PDF 页面尺寸，裁剪页外轮廓。移除旧偏移近似、固定扩边、强制最小半宽和逐点钳位。依赖对虚线展开的估算上限为每路径一百万个短划，超限报错。平帽纯零短划、整段落在空隙、零宽资产可以合法无墨迹。
- 投影视轮廓的两组 Rust 字段由平铺的 Vec 迁移为 [SilhouettePaths](../crates/mathdraw-core/src/visibility/silhouette.rs)，仍支持切片读取。导出端用 `runs()` 区分相邻甚至端点重合的独立链。独立网格边仍各自使用端帽。HLR 局部裁剪使用实际选中的可见或隐藏画笔宽度。原有标记退让、投影、布尔、画序和 BVH 保持原职责。
- [彩色曲线](../crates/mathdraw-export/src/colored.rs)共用分段绘制。恒定 RGB 直接输出整条路径。逐边变色并需要非默认几何时，保留跨边折角，只有实际端点和短划边界使用端帽，透明组只合成一次。显式展开按每面板最多 2,000,000 个模式区间的保守估算检查，超出时渲染失败。该限制只影响需要展开的变色虚线。缓存估算包含链边界和画笔虚线向量。

## 手册复核

对照 Haskell 导出表、声明与 Rust 的 `RpcRequest` 核对中英文 PRIMITIVES。两版各有 74 个公开函数签名（含 Dual 模块）、98 个类型声明及 52 种协议请求。逐项比对了记录字段顺序和类型，所有函数签名均通过 GHC 类型检查。两版 QUICKSTART 和两版 PRIMITIVES 的 Haskell 代码块在忽略注释及空白后分别一致。

从两种语言的正文分别提取球体、二维第一张图、加闭合三角形的变体以及 Core 双路径资产示例，在 Haskell2010 下用 `-Wall -Werror` 编译。二维教程展示在开放路径上选择端帽、在闭合处选择连接样式，以及从 Plain 预设更新 Core 记录。PRIMITIVES 同时给出两种坐标方向和 `AssetFlattenSpec` 的单字段用法。

## 复验数据

- [专项脚本](../scripts/check_stroke_exports.py)对私有套接字执行 v6 正常握手及新旧双向拒绝。15 种非法输入被拒，后续同连接 A→B→A 资产宽度为 9.24264、13.48528、9.24264 pt。普通场景和准备场景基准 SVG 相等，材质更新改变实际网格端帽，省略更新后恢复。文字和栅格贴印顺序另由文字回归覆盖。
- [PDF 图形状态检查](../scripts/stroke_audit/pdf.py)沿 q/Q、gs、Do 与 Form 资源解析执行时状态。三版 Lab 09 的三个闭合三角形路径完全相同。v5 实测 `/ca 0.1 /CA 0.1`，中间版和最终版均为 `/ca 0.1 /CA 1`。仅改透明度时 SVG 哈希相同。重复面板验证 (0.1,1)、(1,0.1)、(0,1)、(1,0)、(0.35,0.65)、(0.5,0.5)、(1,1)。
- 非整数偏移夹具对九种样式逐项反解，后端内所有坐标串相同。PDF 最大绝对误差 **0.000013 pt**，在第二个三次控制点的 x。SVG 最大误差 **0.000066 pt**，在起点 y。均小于 0.001 pt，适用范围为计划第 3 节的页内夹具。保留 0.0005 pt 短划。超大坐标或额外变换仍受单精度与查看器限制。
- [资产回归](../crates/mathdraw-core/tests/stroke.rs)验证 100 × 4、104 × 4 pt 外框、端部内外点、六段虚线、奇数周期和空隙，覆盖锐角阈值、镜像、非等比变换、嵌套引用、自交与孔洞。1000 pt 长、0.2 pt 宽的线在 v5 的资产厚度为 0.58 pt，现为 0.2 pt。半径 2 pt 圆帽默认离散后为一个分量、无孔，沿每条弦取 17 点对照解析圆，最大径向偏差 0.006272 pt。弧末点精确取输入终点。
- 288 dpi、关闭矢量抗锯齿的单折角 PDF 掩膜比较中，九种组合的恒定顶点色与无顶点色完全相同。逐顶点变色与基准相差 0–9 个像素，每图墨迹 15,353–17,059 像素。另测跨折角虚线、玻璃分层相位、透明组、两端箭头及透视退让。此夹具只用于检测明显覆盖缺失，不能推导出任意尺度的逐像素等价。

## Release 性能

两个版本按相同输入各跑三轮，顺序为 v5/v6、v6/v5、v5/v6。每轮每例启动新的 release daemon，计 1 个冷样本及 9 个热样本。表中为 3 个冷样本和 27 个热样本各自的中位数，峰值为各轮 daemon 的最大 VmHWM。单位分别是 ms、KiB 和字节。耗时包含请求、PDF 和 SVG 写出，排除 daemon 进程启动。Lab 09 含已编译客户端进程、公式排版及双导出。各列按 v5 → v6 排列。

| 用例 | 冷态 ms | 热态 ms | 峰值 KiB | PDF 字节 | SVG 字节 |
|---|---:|---:|---:|---:|---:|
| Lab 09 | 3281.56 → 3311.72 | 21.45 → 31.28 | 13956 → 14672 | 89064 → 89067 | 232852 → 338689 |
| 1000 条开放折线 | 9.07 → 9.77 | 8.96 → 10.03 | 12104 → 12328 | 8526 → 8554 | 175773 → 208801 |
| 1000 pt 虚线资产 | 1.46 → 36.03 | 0.83 → 23.27 | 9808 → 15544 | 772 → 68578 | 550 → 413744 |
| 1200 点彩色三维曲线 | 5.72 → 10.55 | 5.36 → 7.40 | 9572 → 9552 | 21836 → 21894 | 187014 → 223012 |

密集虚线用 1.35 pt 圆帽和 `[1,1]`。基线错误地生成实线，现按 500 个短划展开，相邻圆帽会重叠。冷态构造 0.30 → 13.66 ms，热态缓存请求 0.045 → 0.068 ms。v6 热态 PDF、SVG 写出分别为 8.99、14.19 ms。该例的主要成本在轮廓序列化。彩色曲线热态构建 1.30 → 1.33 ms，SVG 写出 1.45 → 3.32 ms。额外属性和更高的坐标精度增加了输出量。Lab 09 的 v6 各轮热态中位数为 31.3、21.3、32.1 ms，整进程耗时存在波动，不能把全部差额归因于内核计算。各阶段中位数不直接相加。

原始数据在 `review/stroke/benchmarks.json`，另有 `errors.json`、`coverage.json` 和 `SHA256SUMS`。重测时为每一版分别准备同版本的 release `mathdraw-daemon` 和已编译的 GeometryMarks `driver` 放在各自目录。用 `PYTHONPATH=scripts/text_audit python3 -B scripts/stroke_audit/benchmark.py 目录 版本号` 测量，版本号为 5 或 6。[基线步骤](MATHDRAW_STROKE_CORE_FIX_PLAN.md#24-保留旧产物)与[计时代码](../scripts/stroke_audit/benchmark.py)可复核输入与统计方式。

## 命令与范围

本地环境为 Linux x86-64、Rust 1.100.1、GHC 9.6.7、qpdf 12.4.3。以下命令在仓库根目录执行。两套 Cabal 在线测试要先按[开发手册](ARCHITECTURE.md#开发与发布)启动同版本 daemon 并设置 `MATHDRAW_SOCKET`。Lab 最初直接运行因没有默认套接字失败，指定私有套接字后两套均通过。

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --workspace --locked
cabal test mathdraw-test
(cd lab && cabal test lab-test)
python3 -B scripts/check_hygiene.py
python3 -B scripts/build_all_demos.py --test
python3 -B scripts/run_stress.py
python3 -B scripts/run_stress.py --figure 14 --format svg
python3 -B lab/scripts/check_lab.py --all
python3 -B scripts/check_text_exports.py --out target/stroke-audit/text
python3 -B scripts/text_audit/atlas.py
python3 -B scripts/check_stroke_exports.py
python3 -B scripts/package_release.py
python3 -B scripts/test_release.py
```

Rust 工作区 242 项测试、格式、Clippy、release 构建、源码规范、两套 Cabal 测试、33 项普通任务、33 个常规 PDF 压测用例、6 个第 14 组 SVG 用例、Lab 16 件作品及变体、错误处理和热重载、文字和两套图册导入均通过。两种专项检查模式、发行打包和临时安装验证均通过。安装态严格自检 10 项通过，无警告、失败或跳过。第 14 组最终单页与原审阅 PDF 在 pdftoppm 长边 1024 像素的同条件下逐页相同。未跑全尺寸 `--full` 和独立的 2400 帧视频。

专项脚本需要 qpdf、pdftoppm、Python msgpack 和第 14 组的 PDF、SVG。默认生成 `stroke-current.pdf`，复验当前版本无需旧二进制。本轮添加 `--baseline`，从 `target/stroke-audit/` 读取保留的 `before/mathdraw-daemon` 及 `before`、`alpha`、`after` 三组 Lab 09 证据，额外校验旧端握手和三版图形状态，生成第二组和完整合册。历史文件仅用于这组对照。命令日志保留在该工作目录。
