# MathDraw 截口曲线与三维布尔性能调研

2026-12-17 · 当前版本 74c3c7d952639b2dfd5b390ae3a22a1859fbb48e · 历史基线 d99389870679ed125e11f6da73a0b2e361f3ff10

**结论**　布尔结果需要保留交边来源，才能安全地决定哪条线能变成曲线。性能上，四块球壳的瓶颈分布在两个独立阶段。历史基线被二维画序切分拖住，当前版本的三维求交则对切刀三角形的形状非常敏感。在保持原锥面、锥尖、封盖及球壳采样不变的试验里，细分长锥面将四次求交耗时降到原来的 31%。整图仍需约 2 秒。本次只做调研和隔离试验，未改生产代码或公开接口。

## 1　开源内核的取舍

| 参考 | 截口与光滑性 | 构造和布尔性能 |
|---|---|---|
| Open CASCADE | [IntAna_QuadQuadGeo](https://dev.opencascade.org/doc/refman/html/class_int_ana___quad_quad_geo.html) 能识别一部分二次曲面的直线、圆、椭圆等解析交线。一般面面相交由 [IntTools_FaceFace](https://dev.opencascade.org/doc/refman/html/class_int_tools___face_face.html) 控制近似容差和两张面上的参数曲线。[Section](https://dev.opencascade.org/doc/refman/html/class_b_rep_algo_a_p_i___section.html) 能查询部分截边的来源面。 | [网格化](https://dev.opencascade.org/doc/overview/html/occt_user_guides__mesh.html) 分别控制弦偏差和角度，先离散边再铺面。[PaveFiller](https://dev.opencascade.org/doc/refman/html/class_b_o_p_algo___pave_filler.html) 提供有向包围盒和并行选项。[Cells Builder](https://dev.opencascade.org/doc/refman/html/class_b_o_p_algo___cells_builder.html) 从同一次整体切分得到的各部分组合结果。 |
| Blender | [Mesh Boolean 节点](https://docs.blender.org/manual/en/5.0/modeling/geometry_nodes/mesh/operations/mesh_boolean.html) 的 Exact 模式能单独输出新交边选择。[Freestyle](https://docs.blender.org/manual/en/2.81/render/freestyle/parameter_editor/line_style/modifiers/geometry/bezier_curve.html) 的 Bézier 描线有最大距离参数，[源码](https://github.com/blender/blender/blob/main/source/blender/freestyle/intern/stroke/BasicStrokeShaders.cpp#L344-L365) 将二维笔画和误差交给拟合器。两个接口彼此独立，无自动光滑所有交边的保证。 | 同一节点按拓扑和重叠情况选 Float、Exact、Manifold。Float 对重叠面有限制，Exact 处理共面和重叠，Manifold 适用于满足条件的流形输入。速度建议依赖输入。 |
| CGAL | [Corefinement](https://doc.cgal.org/6.2/PMP_Boolean_operations/group__PMP__boolop__grp.html) 使交线成为两个网格共有的边，可标为约束边并传到细分后的子边。原有约束也可能保留，需要独立区分来源。网格交线仍是折线。 | [同一对输入的多个布尔结果](https://doc.cgal.org/latest/PMP_Boolean_operations/) 可共享一次共同细分。[多次平面切片](https://doc.cgal.org/latest/PMP_Boolean_operations/classCGAL_1_1Polygon__mesh__slicer.html) 可传入已构造的 AABB 树。四个不同切刀仍有四组交点。 |
| Manifold | [MeshGL](https://manifoldcad.org/docs/html/structmanifold_1_1_mesh_g_l_p.html) 提供原对象编号、面编号等来源信息。[法向和细分](https://manifoldcad.org/docs/jsapi/classes/manifold.Manifold.html) 可分别表达锐边与光滑面。光滑着色不会消除投影边界的多边形误差。 | [上游算法说明](https://github.com/elalish/manifold/wiki/Manifold-Library) 采用空间筛选缩小需精判的候选对。上游 C++ 的并行和延迟执行能力不能直接当成 Rust 端的现有行为。 |

### 对照仓库

- 架构手册要求保留真实折角，平面切分走 LightCut，闭合实体布尔走 Manifold。可以沿用现有分工。引入新的 B-rep 内核、求解器、批量 RPC 均需要单独评估。
- 当前 Cargo.lock 锁定 manifold-rust 0.19.8。检查本机依赖的 src/manifold_boolean.rs 第 32、64 行可见，split 分别执行交和差，batch_boolean 逐个折叠成单一结果。二者都不能直接一次返回四块独立彩色球壳。src/types.rs 和 src/boolean3.rs 表明默认运算引擎是 Exact。from_mesh_gl64_robust 是导入入口，不能凭函数名断定在运行 Robust 求交。
- src/boolean3_kernels.rs 第 373 行的 intersect12 对每条正向边取轴对齐包围盒，查询另一张网格缓存的面 BVH，然后逐候选调用 kernel12。交换两张网格再做一次。长斜边和狭长三角形都可能让包围盒过大。输入面数只能解释部分开销。
- crates/mathdraw-core/src/operations/boolean.rs 第 93、112、138、229、249 行。水密检查和导入各焊接一次，返回网格时未持久保留每面原对象编号。crates/mathdraw-daemon/src/dispatch/operations.rs 第 111 行附近按两输入和参数缓存结果，四个不同锥体不能命中同一项。

## 2　直边为什么弯，怎么保护截口

当前 visibility/silhouette.rs 第 590 行附近对可见和隐藏折痕链简化、平滑并拟合。geometry/types.rs 默认以 41.4° 判断投影拐角。真实棱角透视缩短时，二维转向也可能很小。三点链即使跳过 Taubin，Bézier 控制柄仍能把直边拉弯。以下是两个相邻 100 pt 直线段的独立拟合测试，见 experiment/corners.rs 和 logs/corners.log。它复现了风险机制，未对截图逐边反推。

| 屏幕转向 | 15° | 30° | 40° | 45° | 90° |
|---|---:|---:|---:|---:|---:|
| d993898 采样偏移 pt | 0 | 0 | 0 | 0 | 0 |
| 74c3c7d 采样偏移 pt | 1.9337 | 3.8344 | 5.0670 | 0 | 0 |

建议按以下顺序处理。

1. 在布尔输出仍有来源数据时，结合焊接后边的两侧面、操作数及原始面类型标记候选交边。原对象编号变化只说明来源发生变化，两个平面相交仍是直线。多次布尔、共面重合和丢失来源需要保守回退。区分用户棱线、布尔交边、视向轮廓和网格辅助边。
2. 沿拓扑连接。分叉、真实尖角、来源面变化和可见性切换处锁定端点。普通硬棱、平面交线和无法判别的折线保持线性。解析曲线按原曲线投影。若双方隐式方程都可用，可借鉴 operations/ssi.rs 的梯度叉积切向与 Gauss–Newton 回投，近相切和奇点不能直接使用归一化叉积。
3. 只对确认光滑的链做带误差上限的拟合。建议先测试 0.1 pt 的屏幕误差预算，按项目规则集中到 tolerance.rs。检查曲线到原折线和反方向的偏差，控制柄中部也要检查。超差便细分或回退。拟合若与填色边界偏离，优先共用边界采样，不能靠移动描线掩盖裂缝。若原网格弦误差已经太大，应先改善构造精度。
4. 加入多面体浅转角、球与平面、圆柱斜切、盒与盒、相切、三叉口、可见与隐藏切换的多视角回归。分别验证直边偏差、截口误差、端点连续和填色贴合。当前球壳示例第 174 行附近关闭自动轮廓并手工生成 Curve3D 接缝，只适合性能与透明度测试。

## 3　球壳实测

机器为 i3-10110U，2 核 4 线程。未按赤道切开。外球半径 3、72×36，内球半径 2.975、56×28。每个锥体有 192 条径向侧边，锥尖在原点，封盖顶点半径 4R。原样示例来自 74c3c7d。两个版本的 operations/boolean.rs 内容一致。下文各组的计时边界不同，不能直接拼接。

### 历史基线与当前瓶颈

d993898 搭配原样示例在带计时的 release 中仅画序就用了 34,928 ms。网格级出现四节点强连通分量。此前的面级依赖试验在该视角 13,838 个面上未检测到非平凡面级环或穿插，画序约 115 ms，但透明组与接缝仍需验证。详见 logs/d993898-profile、logs/face-trial-profile。二维画序问题需要独立解决，以下三维改进无法消掉这段时间。

### 试验 A　复用输入与并发

用 Haskell 示例的原始顶点与面调用独立 Rust 优化构建。轮换四种顺序，去掉首轮，取 12 轮中位数。只计四次交集调用，含相应的验证和转换，排除球壳差集、RPC 与渲染。逐块排序后核对输出三角形的顶点坐标位模式。

| 路径 | 四次求交 ms |
|---|---:|
| 逐个调用 | 604.4 |
| 共用一次球壳验证与转换 | 584.7 |
| 四个独立任务并发 | 340.9 |
| 并发且共用球壳 | 333.1 |

见 logs/balanced，时间列单位为微秒。此机上缓存输入收益较小。固定运行顺序的初测甚至出现反向差异，应以轮换结果为准。并发测试使用独立线程，现有顺序 RPC 无法凭空获得这一收益。后续要限制线程、内存和嵌套并发。

### 试验 B　只改变锥面划分

在锥体原有径向边上取 0.875R 和 1.125R 两圈，原平面内分带重新三角化，保持外封盖不变。数值供本次诊断使用。原始实现和试验差异见 experiment/cone.diff。额外试验用五圈 0.75R、0.96R、1.04R、1.25R、1.75R。这里没有切分成前后半球。

| 方案 | 每个锥体三角形 | 双向边面包围盒重叠对估计 | 四次串行交集 ms |
|---|---:|---:|---:|
| 原始 | 382 | 1,797,810 | 598.2 |
| 加两圈 | 1,150 | 285,868 | 178.4 |
| 加五圈 | 2,302 | 256,719 | 180.6 |

独立执行，每轮轮换顺序，剔除首轮后取 9 轮中位数，见 logs/rings.log。重叠对由输入焊接网格独立枚举，属于近似工作量指标，未直接读取内核候选计数。两圈减少约 84% 的重叠，五圈的额外开销抵消了更多筛选收益。三种方案每块水密检查均通过，面数相同，体积和表面积在日志所列精度一致。这些检查不足以证明逐顶点或逐像素相同。

### 试验 C　完整 Haskell 示例

在 74c3c7d 上每次启动独立 release daemon，开启 MATHDRAW_PROFILE 和 MANIFOLD_TIMING。交替次序见 logs/wall.csv。每组 3 次取中位数。计时从启动已编译 Haskell 程序到 PDF 和 SVG 输出完成，不含 GHC、Cargo 编译和 daemon 启动。Rust 与 Haskell 的原版和两圈版分别在 experiment 目录。各阶段单独取中位数，子项含于父项。

| 指标 | 原始 | 两圈 |
|---|---:|---:|
| 四次交集内 Intersect12 双方向总和 ms | 536.2 | 108.6 |
| 四次交集 geometry_us 总和折算 ms | 602.7 | 186.9 |
| 画序 order ms | 1,095.4 | 1,055.1 |
| 收尾 finish ms | 467.2 | 477.7 |
| 渲染 render ms | 1,632.7 | 1,601.0 |
| 完整程序 ms | 2,452 | 2,012 |
| 输出三维面数 | 13,838 | 13,838 |
| 日志 projected 数量 | 77,620 | 78,351 |

记录见 logs/ref1 至 ref3、ring1 至 ring3。几何时间下降约 69%，完整程序下降约 18%。原版四次交集中的双向边面求交占约 89%。当前整图最大的剩余开销在二维画序和收尾。不能把独立试验的加速倍数相乘。

**画面差异**　outputs 包含第一组两份矢量输出与各自的光栅化预览。PDF 用 pdftoppm 288 dpi，SVG 用 rsvg-convert，均为 1392×1392。以任一 RGB 通道绝对差值计，PDF 有 51,877 个像素发生变化，其中 14 个超过 8 级。SVG 分别是 62,916 和 12。两种格式各有 8 个超过 32 级，集中在左上原点的 x=613–618、y=817–818 附近。差异原因未定位，不能认定改动完全无损。详见 logs/pixels.txt。

## 4　实施优先级与复测

1. 先隔离硬棱与截线的拟合，在平面几何上保证直线。用手工接缝以外的示例验收。
2. 保留原始球壳作为回归输入。先检查长边的候选放大程度，在构造端局部细分或在内核侧研究更紧的保守剔除。仅在误差界可靠时排除候选，相切和共面保留原精判。不要将本次两圈半径写成所有模型的固定策略。
3. 对二维强连通分量按局部面关系判断哪些真的需要布尔切分，保留透明分组及隐藏线语义。不同视角、薄壳、共面、真实交叉都须回归。三维并发和输入复用可后置。
4. 独立跟踪源码编译、冷几何、热缓存、画序、导出。两位数毫秒的冷整图尚无实测支持。实验不含完整仓库回归，也未对新划分复测 debug。

复测命令、依赖和输出路径见 [REPRODUCE.md](REPRODUCE.md)。
