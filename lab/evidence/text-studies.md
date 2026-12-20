# 文字排版与字形几何

从仓库根目录执行。以下命令使用独立的 Lab 工程，运行已有的 v5 daemon 时，可以用 `MATHDRAW_SOCKET` 指定其套接字。

```sh
lab/scripts/mathdraw-lab lab/demos/TypographyDemo.hs --both -o lab/out/type.pdf
lab/scripts/mathdraw-lab lab/demos/RegionTypesettingDemo.hs --both -o lab/out/regions.pdf
```

- [TypographyDemo](../demos/TypographyDemo.hs) 的曲线基线按弧长放字，字重和宽度对照页左列为墨迹框与基线、中列为轮廓、右列为局部放大。末行比较挤出与柱面映射。[PDF](../../review/text/TypographyDemo.pdf) · [SVG](../../review/text/TypographyDemo.svg)
- [RegionTypesettingDemo](../demos/RegionTypesettingDemo.hs) 在同一 B 上比较视觉裁剪、区域交集与完整小字排列。下方分别是含孔多岛分栏和固定种子的字形填充。[PDF](../../review/text/RegionTypesettingDemo.pdf) · [SVG](../../review/text/RegionTypesettingDemo.svg)

## 独立复验

```sh
cargo build --release --locked -p mathdraw-daemon
python3 -B lab/scripts/check_text_studies.py
```

脚本自行启动独立服务，使用公开 Core，生成六个单项、两个组合、定位对照页及其报告。输出为 `target/text-audit/after/lab/<名称>.{pdf,svg,txt}`，同目录保存调用日志。六个模块均可单独传给 Lab Runner。定位对照的首行是原生、曲线和外部重建，第二行是复用原面板、上移与剪切、透视公告牌。五个语义贴印共用一份字体子集，另一个面板是手绘曲线。[源码](../scripts/PositionedProof.hs) · [原生 PDF](../../review/text/positioned.pdf) · [轮廓 PDF](../../review/text/positioned-outlines.pdf) · [SVG](../../review/text/positioned.svg)

| 模块 | 自动检查与实测 |
| --- | --- |
| [TextOnPath](../demos/TextOnPath.hs) | 去除零长段，短路径返回失败，反向切线反转。37 个字形，advance 385.5 bp，两对组合附标共用切线。 |
| [TextInRegion](../demos/TextInRegion.hs) | 两个字腔留空，逐片段验证墨迹差集为空。排入 112 个词，其余文本见报告。 |
| [GlyphPacking](../demos/GlyphPacking.hs) | 种子 2026，每字至多 32 次。280 次尝试，41 个入选，未排入一个 M，净墨迹占容器面积 12.05%。 |
| [Parshape](../demos/Parshape.hs) | 中间行带得到三段，整篇 7 个片段按序回读，包含连字和组合附标。 |
| [TypographyEffects](../demos/TypographyEffects.hs) | 27 bp 的 Junicode 从 wdth 75 到 125，advance 从 77.706 增至 109.242，加重至 700 后为 112.347。Noto 关闭 kern 后增加 1.08 bp，关闭 liga 后从 7 个字形变为 9 个。相同 run 直接赋两种颜色。 |
| [GlyphExtrusionAndWarp](../demos/GlyphExtrusionAndWarp.hs) | 两孔，挤出高度 0.26 世界单位，柱面正向跨度 1.30 rad，PDF 无字体对象。孔洞、方向和表面贴合仍需目视核对。 |

[行带算法](../demos/TextBands.hs)按顶点高度划分带内区间，对每条线性边取两端的保守交集，按从上到下、从左到右的顺序消耗词。仅支持本例中以单个空格分隔的单向文本，确定断点后重塑最终片段。区间左右各留 1 bp，每片段最多尝试 32 个词。空行继续，行数有限。填充用包围盒初筛、区域差集检查越界、正面积交集检查冲突，允许边界接触。曲线检查按 12 步离散，间距独立设置。容器由 regionFromAsset 默认精度生成。布尔和曲面结果只保留几何。

[公式后端和回退对照](formula-backends.md) · [字体与 PDF 总报告](../../docs/TEXT_IMPLEMENTATION_REPORT.md)
