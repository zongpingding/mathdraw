# MathDraw · PDF 解码基准和外轮廓抗锯齿复核

**先看[离线对照页](compare.html)**。下载或保留整个目录，在浏览器中打开 `compare.html`，可切换放大倍数和圆弧位置。页面读取随附的原始 PNG，无需网络或服务器。

本轮复核两项独立风险。第一项是量化端的边界与 PDF 中实际写出的 `/Decode` 数字可能不同。第二项是同一 Type 4 流内部拼接正常时，外轮廓仍可能有锯齿。测试基于仓库 `496c46b` 所用的 pdf-writer 0.12.1 和独立 PDF 样张，没有修改生产代码。

| 用途 | 文件 |
|---|---|
| 判断哪些建议可以采纳 | [B1 与 B2 实施建议和验收清单](agent-notes.md) |
| 查看数据和测量边界 | [实验报告](report.md) |
| 核对序列化 | [Rust 程序](probe/decode/src/main.rs) · [对象片段](evidence/decode.txt) · [偏差表](evidence/decode.csv) |
| 查看外轮廓 | [5 份 PDF](evidence/pdf/) · [15 张原始 PNG](evidence/png/) · [逐次测量](evidence/outline.csv) |
| 复跑 | [Python 入口](probe/run.py) · [MuPDF C 入口](probe/render_mu.c) · [环境](evidence/environment.json) · [校验和](evidence/sha256.txt) |

**结论**　建议统一编码和序列化基准。无描边光滑外轮廓暂不默认直接使用 Type 4。此次三个渲染器对无描边直接着色样张都没有产生部分覆盖的边缘像素。裁剪加裙边在 MuPDF 提升明显，在另两种引擎上没有恢复部分覆盖。带描边的改善限于本次完整、连续、不透明的 0.6 pt 黑线。

## 独立复跑

在本目录运行。需要 Python 3、NumPy、Pillow、C11 编译器、MuPDF 开发头文件和可链接的 `libmupdf`、`pdftoppm`、`gs`、Rust 和 Cargo。Rust 实验自带独立工作区和锁文件。若本地缺少依赖缓存，先联网运行 `cargo fetch --locked --manifest-path probe/decode/Cargo.toml`。复跑本身使用离线 Cargo。

```sh
set -e
work=$(mktemp -d)
python3 -B probe/run.py --out "$work/results"
(cd evidence && sha256sum -c sha256.txt)
diff -u evidence/decode.csv "$work/results/decode.csv"
diff -u evidence/outline.csv "$work/results/outline.csv"
```

输出目录必须不存在，脚本不会覆盖原始证据。相同环境可额外比较 `sha256.txt`。更换引擎、压缩库或平台后可能出现像素或字节差异，先核对环境及选项。脚本检查样张尺寸与基本前景、背景，量化结果和外缘差异按表复核。这里记录的是观察值，不能把有锯齿的旧结果设成生产回归的合格标准。

本次整理后重新生成了全部样张。5 份 PDF 与原实验逐字节相同，15 张 PNG 解码成 RGB 后逐像素相同。
