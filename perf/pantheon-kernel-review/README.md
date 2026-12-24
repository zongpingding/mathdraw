# 万神殿内核重构 · 第二轮架构评审

**建议优先验证共享 Type 4，再按实际冲突范围切分。** 对能按画序直接覆盖的面保留原几何。候选索引和覆盖轮廓的优化由测量决定。通用二维 Arrangement 暂缓。

本目录针对仓库 `496c46b`，收录评审建议和独立实验，不代表生产内核已改动或已通过验收。原始文档留在原路径。

| 需要做什么 | 从哪里开始 |
|---|---|
| 交给 Agent 评估或实施 | [阶段调整与决策条件](execution-delta.md)，配合[原执行手册](../pantheon-kernel-execution-plan.md) |
| 核对 Type 4 是否可用 | [实验报告与复跑命令](type4-report.md) |
| 查看输入及结果 | [13 份原生 PDF](evidence/pdf/)、[4 张原始渲染图](evidence/preview/)、[78 行结果](evidence/results.csv)、[环境](evidence/environment.json)、[输入校验和](evidence/sha256.txt) |
| 重跑或增加用例 | [Python 生成及断言](probe/run.py)、[MuPDF C 入口](probe/render_mu.c) |
| 追溯万神殿性能 | [两轮历史日志摘录](evidence/historical-stress.csv)、[原始瓶颈记录](../pantheon-mathdraw-bottlenecks.md) |

## 可以据此做出的决定

- 三个渲染器对本次 72 个正常组合均能正确显示流内重叠区的前景，右侧拼接区未测到白底泄漏。另有 6 个故意开缝的对照，全部检出。值得推进生产编码器原型。
- 24 位值得先测。原始坐标、归一化和量化前的加法必须保持 `f64`。现有 `f32` 路径会提前损失精度。真实输出体积、细长三角形和阅读器有效精度仍需测量。
- 仅凭这个实验不能删除 Clip 或裙边、默认发布 24 位、宣布跨阅读器一致，或估算万神殿提速比例。下一项最有价值的工作是用 MathDraw 自身导出同样输入，再加入独立 Clip、窄片和多倍率测试。

## 两分钟目视复核

打开 [蓝色后画](evidence/pdf/gradient-24-blue.pdf) 和 [红色后画](evidence/pdf/gradient-24-red.pdf)。左侧重叠区应随画序切换颜色，右侧渐变四边形应保持连续。再打开 [故意开缝](evidence/pdf/gap-control.pdf)，右侧应出现清晰白线。用这个顺序也可在 Acrobat、Preview 和 PDFium 做首轮人工检查。

| 正常拼接 | 故意开缝的对照 |
|---|---|
| ![同一 Type 4 流内两个红色三角形共享一条对角边](evidence/preview/flat-24-blue-mupdf-1.png) | ![第二个红色三角形向右上平移，白色背景沿对角线露出](evidence/preview/gap-control-mupdf-1.png) |

两图均为 MuPDF 1.28.7、216 dpi、开启抗锯齿的原始输出。对照中的白线由测试主动制造，不能据此判定万神殿屋面白带的原因。
