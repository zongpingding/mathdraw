# 定位字形与公式后端验收

源码见 [Formula.hs](../src/MathDraw/Lab/Formula.hs)、[FormulaProof.hs](../scripts/FormulaProof.hs)、[桥接程序](../scripts/formula_bridge.py)与[独立检查器](../scripts/check_formula_backends.py)。原实验使用 Core RPC v5，当前客户端与 daemon 使用 v6。rtex 进程、Display List 和事件缓存只存在于 Lab。

## 复现

```sh
cargo build --release --locked -p mathdraw-daemon
export MATHDRAW_DAEMON="$PWD/target/release/mathdraw-daemon"
python3 -B lab/scripts/check_formula_backends.py --replay
python3 -B lab/scripts/check_formula_backends.py --live
```

两条命令都需要 GHC、Cabal、Python、msgpack、fontTools、qpdf、Poppler 和真实 STIX 字体文件。回放读取 [stix-page.json](../scripts/formula/stix-page.json)，无须运行排版引擎。这是本项目用 [reference.tex](../scripts/formula/reference.tex) 和自写短公式录制的单页数据，随 Lab 源码分发，仅含布局数值和字体引用，不含字体字节。live 还需要 Pillow、latex、dvisvgm、Typst、kpsewhich、LuaLaTeX、unicode-math、fontspec 和本机 rtex。仅处理可信本地工程。输出目录为 `target/text-audit/positioned/`。

本轮实测 rtex 0.0.5，二进制 SHA-256 为 `a32de25533e121ee66439dfc281d96ce98747989df1a89ae7615cf73cc4934f2`。LuaHBTeX 1.24.0。两端都从 TeX Live 的 `fonts/opentype/public/stix2-otf` 显式读取 STIX Two 2.12，OS/2 v4，fsType 均为 0。完整路径、版本和摘要见 stix.json 与 [live.py](../scripts/formula/live.py)。保留严格字体策略，原先权限冲突的数学字体没有列入白名单。

## 作品

本轮 10 页文字与公式合并样张已通过人工目视审阅。人工复制测试确认，从 PDF 复制 rtex 公式会得到乱码。该缺陷与可见字形的嵌入结果分别记录。[合并样张](../../review/text/text-review.pdf) · [Roadmap](../../docs/ROADMAP.md#1-出版色彩与跨阅读器验证)

- [定位对照](../../review/text/positioned.pdf)与[六项实验](text-studies.md)。
- [三个后端 PDF](../../review/text/backends.pdf) · [SVG](../../review/text/backends.svg)。公式为 `\frac{x_i^2}{\sqrt{1+x}}`，Typst 输入为 `$frac(x_i^2, sqrt(1+x))$`。LaTeX、Typst 仅返回图形，墨迹尺寸分别为 28.200 × 22.429 和 20.840 × 17.660 bp，基线未知。rtex 逻辑宽、高、深为 21.631893、12.692880、7.226410 bp。
- [rtex 原生 PDF](../../review/text/rtex.pdf) · [轮廓 PDF](../../review/text/rtex-outlines.pdf) · [SVG](../../review/text/rtex.svg)。四段字形和两条规则线。七个字形共用一份 1072 字节的 CFF 子集。七个均无可靠 Unicode 映射，报告逐段计入未映射数量。对照页标题另有可检索的普通文字。
- [回退参考页](../../review/text/whole-reference.pdf) · [重新导入后的图形](../../review/text/whole.pdf)。受控输入为 `x\pdfextension literal direct {q Q}+y`。原始全页不精确时重新生成同一公式的紧边界页，按内容寻址保存到证据目录，在 Draw 中用 pdfDocOpen 和 pdfDocPage 1 读取。整页只贴一次，未将预览字形再次覆盖。含图片、任意 XObject、裁剪或未验证图形状态的测试页会明确拒绝。任意 PDF 效果仍需独立核对。

## 自动验收

| 项目 | 复跑入口与实测结果 |
| --- | --- |
| G01、G02 | Cargo 的 positioned_round_trip_does_not_shape_or_reapply_offsets 测试。原生 AV To 重建后轮廓与度量相等，第二字上移 3 bp，其余原点与原 run 不变，外部路径未调用塑形器。 |
| G03 | scripts/check_text_exports.py 比较 Tm、SVG 起点、曲线及公告牌，旋转、镜像、剪切与非等比缩放最大误差 0.00004 bp。 |
| G04、G05 | text.rs、TextSpec.hs 和 contracts.py 对照空白、空列表、GID 0、无映射、附标、face、GID、区间、超限与非有限坐标。错误未污染后续请求。 |
| G06 | aliases.pdf 中 ffi、ﬃ 和无映射同形字只有一份底层字体流。RTL 的逻辑原文与两种 Poppler 输出分别严格比对，另含非 BMP。 |
| G07、G08 | TextProof.hs、positions.py 和 lifecycle.py 检查重复 Form、轴隔离、三种策略、批量导入、失效租约、文件替换和跨会话拒绝。 |
| F01 | 直接函数与 IO 分离接口都已运行。错误 TeX 产生 FormulaError，Core 失败沿 DrawError 传播。 |
| F02 | 6578176 sp 等于 100 bp。LuaLaTeX 盒宽高深与 Display List 均为 1422984、834960、475366 sp。对照原始 PDF 的字号、GID、位置与规则线误差最大 0.000477 bp，限值 0.01 bp。collection.tex 核对 TTC 两面，Lua subfont 1、2 对应 face 0、1。颜色栈和扩展、倾斜组合另有数值用例，参考页本身没有非零 expansion。 |
| F03 | 分式、根号、上下标与伸缩括号均经过定位路径。delimiters.pdf 同时使用数学和正文字体。 |
| F04 | interleaved.pdf 以图层保留字形、半透明横条、字形的顺序。未知命令触发整式路径。通用 PDF 导入修复后，whole.pdf 与原页在 720 dpi 对齐裁切的平均绝对灰度差为 9.11 / 255，门槛 14。 |
| F05 | 同一进程执行 30 次实际内容编辑，按 UTF-8 字节发送 start/end，均收到 fast 路由与 ParagraphUpdate。同输入命中缓存。过期和删除事件回放通过。第 31 版预览转换结果与收敛布局一致。 |
| F06 | 错误命令后修复、中文偏移、更新前导、杀死子进程、按当前全文恢复、空队列超时均已验证。原始错误及重启次数见 bridge.jsonl。 |
| F07 | 首次、更新、重复和完整回退分别记录。原始样本和计算口径见下文。 |

通用导入失真的原因在 usvg 0.45 的变换引用。hayro-svg 给出 0.00996264，缓存的绝对变换重复叠加为 0.00009925419，Y 轴翻转也被抵消。沿节点树累计局部矩阵后，引用与同位置直接路径一致。PDF 页保留物理边界与留白，普通 SVG 仍按墨迹定尺寸。旧失真样例留在 failed-import/，差异图为 whole-diff.png。另将原生数学公式和 LuaLaTeX 参考页按基线原点对齐，300 dpi 平均绝对灰度差为 8.01 / 255，叠图为 stix-overlay.png。

## 计时

端到端从提交到匹配 PDF 写出，单位 ms。首次各一次，热编辑与相同输入各五次，表中成对数据为中位数 / 最近秩 P95。普通后端的编译发生在 daemon 请求中。rtex 行包含完整布局请求和收敛等待，预览单列。

| 后端 | 首次 | 不同内容 | 重复输入 |
| --- | ---: | ---: | ---: |
| LaTeX | 567.04 | 448.16 / 458.72 | 2.23 / 2.32 |
| Typst | 12.91 | 12.99 / 13.89 | 2.30 / 3.19 |
| rtex 完整布局 | 2895.53 | 1703.26 / 1951.30 | 4.83 / 6.43 |

30 次增量预览从编辑到事件为 0.842 / 1.606 ms，转换为 4.378 / 7.274 ms，调用客户端至绘制并写出为 4.242 / 9.405 ms，端到端为 **9.763 / 16.485 ms**。各分位数单独计算。最后一次编辑至后台收敛约 1473.50 ms。整页回退一例的布局约 1568 ms，重建参考页与转换约 1792 ms。

证据包括 events.jsonl、edits.json、bridge.jsonl、live.report、live.daemon.log、measurements.json、reference.json、lua.objects.json、rtex.objects.json、*.raw.txt。事件、Draw 与落盘分开计时。重放和 live 共用相同的绘制断言。保留 SimpleRenderer 用于单资产后端，FormulaRenderer 用于有进程和基线的多段后端。当前画序可以通过有序图层表达，未发现需要新增 Core 复合资产原语的反例。
