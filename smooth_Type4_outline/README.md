# PDF Type 4 渐变轮廓平滑

正式导出器已经采用维护者验收通过的 `t64all` 分区方法。连续渐变仍可合批，遮挡边和颜色突变的共边具有独立的矢量裁剪路径。三份正式 PDF 都保留 Type 4 着色，图像对象数为零。没有改示例、增加描边、修改 Haskell Core 或升级 RPC。

## 样本

| 示例 | 正式程序直出 | 原始提交 3284da4 | 人工验收参照 | Type 4 流数变化 |
| --- | --- | --- | --- | --- |
| [CylinderGeodesicsDemo](../examples/plain/stress/CylinderGeodesicsDemo.hs) | [cylinder.pdf](after/cylinder.pdf) | [原版](before/cylinder.pdf) | [t64all](t64all/cylinder.pdf) | 5 → 17 |
| [ChmutovSurfaceDemo](../examples/plain/haskell/ChmutovSurfaceDemo.hs) | [chmutov.pdf](after/chmutov.pdf) | [原版](before/chmutov.pdf) | [t64all](t64all/chmutov.pdf) | 3 → 18 |
| [Core Type4ClipStressDemo](../examples/core/haskell/Type4ClipStressDemo.hs) | [stress.pdf](after/stress.pdf) | [原版](before/stress.pdf) | [t64all](t64all/stress.pdf) | 7 → 23 |
| [BlenderUvSphereDemo](../examples/plain/haskell/BlenderUvSphereDemo.hs) | [blender_uv_sphere.pdf](after/blender_uv_sphere.pdf) | — | 维护者确认 UV 格点黑球平滑 | 未单独测量 |

`after/` 是正式程序生成的文件。`t64all/` 是实验阶段在原页面上替换部分着色指令的留档，保留了旧资源，仅作视觉参照。正式导出器直接生成完整页面，不依赖本目录中的 PDF、截图或脚本。

## 为什么单流会有锯齿

MuPDF 在这些样例中会对矢量裁剪路径做覆盖率抗锯齿。多个面共用一个 Type 4 流时，流内部的颜色跳变没有对应的裁剪边。圆管挡住后方圆管、孔前缘遮住远壁时，这些边都位于整体外轮廓内。近缘和远壁还可能同属于正面。锥底与侧壁则可能只有共边，投影重叠面积为零。只看对象、正反面或投影重叠面积，都会漏掉其中一类。

把每个三角形独立裁剪又会让相邻面在同一像素分别混入背景。即使两侧覆盖率都为一半，依次合成后仍有四分之一背景透出。狭缝、尖角处若仅按顶点找最近颜色，其他表面的深色也会沿着边插值进高光。

## 统一实现

1. **确定画序和覆盖。** [face_resolve.rs](../crates/mathdraw-core/src/scene/face_resolve.rs) 沿穿插线切分一侧，玻璃与不透明面相交时保留玻璃连续覆盖。[order.rs](../crates/mathdraw-core/src/scene/order.rs) 的 `coverage_layers` 从近到远求每个位置的可见片段。不透明面扣除已遮挡部分，半透明 `PerFacet` 按前方覆盖次数分层。新顶点的颜色用源三角形重心坐标插值。
2. **找出可见的颜色跳变。** [shading_regions.rs](../crates/mathdraw-core/src/visibility/shading_regions.rs) 通过共用的 BVH 寻找接触边，比较实际重合区间两端的线性 RGB，兼容局部共边及相反绕序。任一端的分量相差达到一个 8 位色阶时，两面必须分开。优先从跳变两侧向内部合并连续面，合并前检查冲突，防止绕过孔尖重新连通。无冲突的区域可以复用同一流。
3. **让边界下方始终有颜色。** [clip_contour.rs](../crates/mathdraw-core/src/visibility/clip_contour.rs) 保留多边形上的共线颜色节点。单区只需一份裁剪着色。多区在整体覆盖域内先画共同底色，再对每个区独立执行 `W* n` 和 `sh`。整体裁剪约束所有分区，避免补色越出外轮廓。补色带的两端从同一条源边取色，全部轮廓按 0.5、0.25、0.125、0.0625、0.03125 pt 由宽到窄绘制。底色覆盖边的两侧，各区先铺外侧颜色再画真实三角形。参数集中于 [tolerance.rs](../crates/mathdraw-core/src/geometry/tolerance.rs)。
4. **透明度只施加一次。** [drawing.rs](../crates/mathdraw-export/src/pdf/drawing.rs) 将同一透明层的底色和各区放入隔离 Form，再按原透明度合成。[直接导出](../crates/mathdraw-export/src/pdf/mod.rs) 和 [TriKeepRaw](../crates/mathdraw-export/src/pdf/overlay.rs) 共用这套几何与着色逻辑。投影场景不再携带 PDF 专用补色三角形。

## 缺陷对照

[原始标注截图](reference/) 保留了维护者指出的位置。下列局部图由同一版 MuPDF 直接渲染，点击查看原尺寸。

| 部位 | 修复前或中间版本 | 正式版 |
| --- | --- | --- |
| 圆管浅斜交界 | [原版](evidence/tubes-before.png) · [v21](evidence/negative/v21-tubes.png) | [圆管](evidence/tubes.png) |
| 竖管接头裂口 | [v25](evidence/negative/v25-joints.png) | [接头](evidence/joints.png) |
| 两处高光暗点 | [v26](evidence/negative/v26-tubes.png) | [高光](evidence/tubes.png) |
| 紫球外侧虚线 | [t54](evidence/negative/t54-sphere.png) | [球面](evidence/sphere.png) |
| Chmutov 中图孔缘和短线 | [原版](evidence/middle-before.png) · [早期修复](evidence/negative/provisional_after-middle_rim.png) | [中图](evidence/middle.png) · [孔缘](evidence/middle_rim.png) |
| Chmutov 最右图右孔 | [中间版本](evidence/negative/t56-right.png) | [右图](evidence/right.png) · [顶部](evidence/right_top.png) · [侧缘](evidence/right_edge.png) |
| Core 右下锥底及邻锥交界 | [v26](evidence/negative/v26-cap.png) | [锥底](evidence/cap.png) · [接触处](evidence/contact.png) · [全组](evidence/cones.png) |

## 验证结果

- [MuPDF 1.28.7 报告](evidence/report.json) 中 12 个区域通过。Chmutov 中图和右图共 6 个区域与验收参照逐像素一致。圆管两处暗点的绿色通道由 155、121 恢复到 250、171。圆管、接头、紫球、锥底的最大通道差分别为 15、10、6、5。整组锥体有 26 个像素的通道差超过 16，最大为 43。使用本机 libmupdf 直接渲染，未操作 Zathura 界面。
- [旧版反测](evidence/negative/reports.json) 中，原版及 6 组中间版本均触发失败。测试在同一渲染器中对照验收样本。各区逐像素最大通道差的均值须不超过 0.1，峰值不超过 16。锥体全景峰值上限为 48，锥底和接触处另按 16 检查。两个高光点还要求绿色通道差不超过 8。这些都是复验阈值，生产代码不含样例坐标。
- 另将修复前的 PDF 按每轴 6 倍渲染，取每个 6×6 像素块的均值作参照。仅统计块内至少一个颜色通道跨度达到 30 的像素。8 位 RGB 平均绝对误差越小，越接近该参照。
- Core 四幅图沿水平和垂直方向从白底进入物体时，检测到中间色的比例依次为 99.08%、94.07%、97.80%、97.58%，与旧版相差均小于 0.12 个百分点。关闭抗锯齿后各项均低于 1%。此项只衡量白底轮廓，内部共边由局部图另测。
- [三引擎审计](evidence/stage-b.json) 覆盖 MuPDF、Poppler、Ghostscript。黑白底、三档分辨率和抗锯齿开关共 36 项连续面合批检查，内部像素差均为零。6 项遮挡顺序检查通过。环境缺少 mutool，MuPDF 分支使用 [render.c](render.c) 调用对应库。
- [几何取色](../crates/mathdraw-core/tests/gouraud_outline.rs)、[遮挡与透明度](../crates/mathdraw-export/tests/export_regression.rs)、[PDF 读回](../crates/mathdraw-export/tests/pdf_shading_b.rs) 共 27 项通过。把相同测试放回原始代码，有 8 项失败，包括只共享部分边且中点同色、两端异色的情况。详见[反测清单](evidence/regressions.txt)和[架构记录](../docs/ARCHITECTURE.md#回归与性能记录)。

| 检查区 | 边缘像素数 | 原版误差 | 正式版误差 | PDF 字节数变化 |
| --- | ---: | ---: | ---: | ---: |
| Cylinder 圆管 | 9,321 | 16.248 | 5.680 | 667,453 → 10,515,593 |
| Chmutov 中图 | 1,017 | 33.796 | 6.088 | 1,650,888 → 8,149,542 |
| Core 锥体组 | 6,462 | 9.003 | 4.636 | 239,322 → 1,382,031 |

本阶段优先确保平滑效果，未做减容和性能优化。输入网格的折线形状仍然保留。查看器关闭路径抗锯齿、极端缩放或小于几何容差的特征都会影响结果。

## 复验

从仓库根目录执行。需要项目构建工具、C 编译器、MuPDF 头文件与库、qpdf、Python 3、NumPy 和 Pillow。渲染脚本使用临时 Unix 套接字，会刷新对应的 `review/` 文件。使用下面的独立输出目录可保留本次验收样本。

```sh
cargo build --release --locked -p mathdraw-daemon
cabal build exe:core-type4-clip-stress-demo exe:chmutov-surface-demo exe:mathdraw-stress
bash smooth_Type4_outline/render_examples.sh target/type4-current
python3 -B smooth_Type4_outline/verify.py --candidate target/type4-current
cargo test --locked -p mathdraw-core -p mathdraw-export --test gouraud_outline --test export_regression --test pdf_shading_b
```

省略 `--candidate` 即复查本目录的正式 PDF。用 `--quick --candidate smooth_Type4_outline/before` 可复现负对照，预期以非零状态退出。默认报告存于 `target/visibility-audit/type4/`。

Rust 工作区 325 项测试、格式、Clippy、源码规范、Haskell 联机测试、PDF 文字导出和 34 项示例构建渲染任务通过。全量 `verify_all.py` 最后的审阅合册测试有 3 项断言失败、1 项错误，原始提交也可复现。旧测试按二元组传参，合册工具已使用含书签的三元组，动画清单还缺两项 Mandelbrot 示例。本次未修改合册工具或其测试。
