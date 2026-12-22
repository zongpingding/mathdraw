# 矢量动画引擎调研与 MDVA 帧流实验

调研基线为 MathDraw `e761de3`。下文保留实施前的原型和评审建议。正式写入器、读取器及播放器的结果见 [P0 实测与复现](P0.md)。两种前端的同路径回放、浏览器首帧与缩放、杯壁法线和轮廓对照见 [1200 帧马克杯诊断报告](mug-study/README.md)。

## 结论

对于用三维原语生成的马克杯，**先测共享二维位置、按三角形选择颜色表示**。一次完整的 600 帧离线对照将压缩帧载荷从 89.04 MB 降到 63.54 MB，减少 28.64%。每帧都变小，逐角还原验证通过。原型仍保留所有三角形、原始角点顺序和画序，因此可以沿用现有的采样器。正式接入还需验证协议、解码预算、像素和整份 HTML。

对于静态图案移动、坐标轴、印章、公式或重复插图，优先验证 SWF 式资源字典和实例变换。对于动态曲线，先检验相邻采样是否有稳定的路径对应。对持续发生遮挡和切分的场景，保留按帧直接绘制的能力。

## 1. Flash 如何做到小文件

以一颗星旋转 600 帧为例。SWF 可以只定义一次星形，给它一个字典 ID，在指定深度放一个实例，随后更新变换并发出 `ShowFrame`。同一图形可放到多个深度，子时间轴可用 `DefineSprite` 表达。即使每帧都要写一次矩阵，星形轮廓也只需保存一次。形变另有 `DefineMorphShape`，用起止形状和比例求中间状态，要求两端的边数和填充类型等满足对应约束。[SWF 9 文件格式，第 6 章](https://www.mobilefish.com/download/flash/swf_file_format_spec_v9.pdf#page=45) · [第 12 章](https://www.mobilefish.com/download/flash/swf_file_format_spec_v9.pdf#page=169)

“几百 KB、60 fps、无损”有三个不同的衡量条件。

- 文件大小取决于有多少绘制信息能被多次引用。历史 SWF 通常由已安装的播放器执行。比较 MathDraw 单文件 HTML 时，要计入播放器和 Base64。
- 60 fps 给每个显示周期约 16.67 ms。时间轴标称帧率、播放器实际呈现的帧数和离线导出耗时分别测量。
- 矢量图可按当前比例重新采样。SWF 的常用坐标单位 twip 等于 1/20 逻辑像素，编码仍有精度边界。MDVA 的无损验收以原帧流解码值为准，原始三维实数、离散网格和最终坐标各有自己的精度。[SWF 坐标和位字段](https://www.mobilefish.com/download/flash/swf_file_format_spec_v9.pdf#page=31)

如果目标是直接运行已有 SWF，Ruffle 以 Rust 和 WebAssembly 实现兼容播放器。若关注现代创作模式，Rive 延续了运行时对象和交互时间轴，PAG 延续了跨端二进制动效交付。PAG 的短标签头把类型和长度放进 16 位整数，长度字段达到 63 时再读 32 位长度。MDVA 可借鉴这种局部结构设计，同时保留必需能力位的严格检查。[Ruffle](https://github.com/ruffle-rs/ruffle) · [PAG](https://github.com/Tencent/libpag) · [标签头源码](https://github.com/Tencent/libpag/blob/main/src/codec/TagHeader.cpp)

**对 MathDraw 的限制**　只记录上一帧的增量会拉长随机跳转。可以让 15 帧组首包含资源定义，组内各帧直接引用组首，保持最多读两个帧块。首轮只认完整相同的坐标和命令。若允许实例变换，应逐点验证“先量化局部坐标再变换”与原来“先变换再量化”得到相同结果，还需核对线宽、虚线、裁剪及透明组。

## 2. Lottie 和 Rive 如何保留时间信息

| 实现 | 运行机制 | MathDraw 可借鉴的做法 |
| --- | --- | --- |
| Lottie JSON | 静态属性直接存值，动态属性按时间列出关键帧、保持标志和缓动。lottie-web 的形状插值逐点处理顶点和切线。 | 对固定结构的二维曲线分开记录路径命令与点坐标。插值可作预测，逐帧写入整数残差可消除预测误差。[属性规范](https://lottie.github.io/lottie-spec/latest/specs/properties/) · [形状插值源码](https://github.com/airbnb/lottie-web/blob/master/player/js/utils/shapes/ShapeProperty.js) |
| dotLottie 2 | ZIP/Deflate 容器包含清单、动画 JSON、图片、主题及状态机等。lottie-web 还可以选择 Canvas 播放。 | 适合作为二维交换实验。导出前保留对象、关键帧与路径对应，避免逐帧展开大量三角形再写 JSON。[容器规范](https://dotlottie.io/spec/2.0/) · [lottie-web 渲染选项](https://github.com/airbnb/lottie-web/wiki/Usage) |
| Rive | 二进制描述画板、形状、动画和状态机，使用小端数值、变长无符号整数和属性键。交互逻辑可组合多条时间轴。 | 借鉴对象身份和属性更新。固定网格可分别验证坐标、索引和颜色复用，只有真正变化的字段需要编码。[运行时格式](https://github.com/rive-app/help-center/blob/master/runtimes/advanced_topics/format.md) · [状态机](https://rive.app/docs/editor/state-machine/state-machine) · [画板源码](https://github.com/rive-app/rive-runtime/blob/main/src/artboard.cpp) |

Rive 在 2026 年 1 月公开的 Web 运行时表中列出 Canvas Lite、Canvas、WebGL2 的 WASM 部分分别为 707、1,728、2,179 KB，Brotli 9 后为 222、567、648 KB。MathDraw 做离线自包含交付，应按实际内嵌方式计入 JS、WASM、解码器和动画数据。网络传输压缩与本地 HTML 文件大小需要分别报告。[Rive 运行时体积](https://rive.app/docs/runtimes/runtime-sizes)

**对象身份的边界**　准备场景中的网格节点 ID 能标识输入网格。投影后的某个三角形可能被切成多个片段，UV 线可能出现新端点，前后层画序也会改变。只有在导出层验证过对应关系，才能把两个批次当作同一组数据。对三维折线直接插值屏幕坐标，还会跨过本应消失的遮挡区间。

## 3. 二进制绘制指令与播放器

MathDraw 已经用二进制指令驱动 Canvas。样式、坐标和索引在解码后进入数组，路径通过 Canvas 命令描绘，连续三角形在 JS 中按 2×2 子像素共同采样，随后整批合成。缩放时根据当前视口和设备像素比重画。现有逻辑包括组首缓存、解码帧缓存和异步跳转序号检查。播放器按时间推进，可以跳过来不及显示的中间帧。[播放器源码](../../crates/mathdraw-export/src/html_anim/player.js) · [编码器](../../crates/mathdraw-export/src/mdva/writer.rs)

| 技术 | 可以直接借鉴的实现 | 适用条件和验证 |
| --- | --- | --- |
| SkPicture、TinyVG | 记录有序绘制命令、复放片段、共享颜色表。 | 候选片段必须保持裁剪栈与组边界。比较片段字典和引用开销与原压缩指令的字节数。[SkPicture](https://api.skia.org/classSkPicture.html) · [TinyVG 规范](https://tinyvg.tech/download/specification.pdf) |
| Path2D | 缓存已经构造的路径，用于重复描画、缩放与裁剪。 | 先测复杂静态路径。缓存命令、坐标与子路径边界，绘制时恢复填充规则及笔样式。逐帧新建的路径需要测量构建和回收成本。[MDN Path2D](https://developer.mozilla.org/en-US/docs/Web/API/Path2D) |
| Worker、OffscreenCanvas | 在线程中解码和绘制，主线程处理播放控件。 | 有界预取，拖动时优先最新请求。记录主线程阻塞、首帧和跳转延迟。同时验证离线打开和主线程回退。[MDN OffscreenCanvas](https://developer.mozilla.org/en-US/docs/Web/API/OffscreenCanvas) |
| Vello | 场景编码分离路径标签、坐标、绘制标签、变换和样式。当前 CPU 和 GPU 路线共用稀疏条带架构，另有计算着色器实现。 | 优先借鉴分流和条带处理。现有三角形条带逐条遍历批次，可测按 Y 范围建索引后，保持画序只处理相交三角形的收益。[Encoding](https://docs.rs/vello_encoding/latest/vello_encoding/struct.Encoding.html) · [架构](https://github.com/linebender/vello/blob/main/ARCHITECTURE.md) |
| ThorVG.Web | WASM 上的 WebCanvas 提供路径和场景管理，支持 CPU/SIMD、WebGL、WebGPU。 | 先用 Rust 路径版做对照，检查孔洞、填充规则、虚线、斜接及组透明度。另测逐顶点色三角形的适配成本和附加包体。[ThorVG.Web](https://github.com/thorvg/thorvg.web) |
| WebGL2 / WebGPU | 用索引绘制已投影的三角形，或用计算着色器复现现有采样逻辑。 | 保持透明画序、屏幕空间插值、sRGB 与预乘处理顺序。硬件 MSAA 样点与现有 2×2 网格可能不同。检测 WebGPU 可用性、设备丢失和本地文件环境。[索引绘制](https://developer.mozilla.org/en-US/docs/Web/API/WebGLRenderingContext/drawElements) · [WebGPU](https://developer.mozilla.org/en-US/docs/Web/API/WebGPU_API) |

WASM 是执行环境。若要验证它对 CPU 路径的收益，可先把批量采样和解析放在连续内存中，测量一次批量调用、拷贝和回传的总开销。对于大 HTML，还可以比较当前 `atob` 加逐字节复制与 `Uint8Array.fromBase64` 的首帧延迟和内存峰值。播放端的这些变化主要影响运行时间和驻留内存。[MDN Base64 解码](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Uint8Array/fromBase64)

## 4. 四组 MathDraw 帧流的实测

每组解码全部 600 帧，合计 2,400 帧。双球为固定相机改变光照，UV 为 48×24 形变曲面。两份马克杯均取 1200 帧版本的偶数帧。对照使用同一份 JS 解码器。[统计脚本](profile.js) · [完整计数](profile.json) · [样本来源](../mdva-size/README.md)

| 样本 | 相邻帧同槽索引相同的网格批次 | 组内原始长度与组首相同 | 批内顶点记录位置重复率 | 批内折线点重复率 |
| --- | ---: | ---: | ---: | ---: |
| 双球 | 2,396 / 2,396 | 560 / 560 | 0% | — |
| UV 48×24 | 6 / 1,198 | 3 / 560 | 0.006% | 73.58% |
| Rust 马克杯 | — | 0 / 560 | — | — |
| Haskell 马克杯 | 0 / 1,198 | 0 / 560 | 59.35% | 0.85% |

分母为首帧之后的网格批次数，要求相邻两帧同一指令序号、同一操作码、索引数组完全相同。指令错位也会计为未命中。组内长度比较排除 40 个组首。重复率为每批点数减唯一位置数后求和，再除以各批总点数。折线统计包含解码还原的网格索引线。Rust 马克杯以路径表达 UV 线。

- 双球的 2,396 个后续网格批次连坐标都完全一致。参考帧差分已有较高收益。对这个样本，应先测字段级复用还能节省多少。
- Rust 马克杯的 28,720 条路径类指令中，9,753 条与前一帧同槽命令相同，连坐标也相同的只有 1,205 条。命令序列与点坐标分开存储值得试验。统计包括裁剪路径，命令数未按字节加权。
- Haskell 马克杯共 358,751 个折线批次，5,501,072 个点中只有 46,986 个在批内重复。现有计划的批内字典能覆盖的重复点很少。可另外比较相邻批次共享只读位置表的收益，逐批保留描边边界、样式和虚线相位。
- Haskell 马克杯有 12,681,408 个三角形，其中 12,444,000 个为三个角 RGBA8 相同且 alpha 为 255 的面，占 98.13%。其中 12,059,908 个落在批内连续至少两面的同色段中。该计数只筛选颜色与顺序，空间邻接、重叠、裁剪和外层透明组仍需验证。

**为什么使用 Gouraud 仍有大量恒色面**　示例用 `meshPolyhedron` 构造细分四边形。内核为每个多边形计算一个 Newell 面法向，再给面内各角写入同一法向。Gouraud 用各角法向计算颜色，在这个样本中常得到相同值。写入器只要发现一处不同的顶点色，就为整个批次按位置与颜色组合建索引。因此一处几何位置在相邻面颜色不同时会占用多条顶点记录。真正使用连续顶点法向的其他网格应单独评估。[示例](../../examples/plain/haskell/mug_to_torus/MugToTorus.hs) · [多面体构造](../../crates/mathdraw-core/src/primitives/solids.rs) · [顶点着色](../../crates/mathdraw-core/src/scene/mesh.rs)

## 5. 离线原型，按位置共享与按面选色

参考 Vello 的分流思路和 glTF 的属性与索引分开编码方式。索引沿用原角点次序。通用三角索引压缩器可能循环旋转三个角，所以实际引入前要检查它对颜色对应与采样顺序的影响。[EXT_meshopt_compression](https://github.com/KhronosGroup/glTF/blob/main/extensions/2.0/Vendor/EXT_meshopt_compression/README.md) · [meshoptimizer 索引源码](https://github.com/zeux/meshoptimizer/blob/master/src/indexcodec.cpp)

1. 只处理该样本的 `0x11` 批次。坐标比例为 64，每批先按已解码位置建唯一表，按首次出现编号。按原顺序重写索引。
2. 每个三角形用一位标记恒色或渐变。恒色存一个 RGBA8，渐变按原始角点顺序存三个 RGBA8。坐标、索引继续使用差分、ZigZag 和字节平面，颜色按通道分开。
3. 逐批读回候选字节，对照每个角点的 x、y 和四个颜色通道。其余指令直接复用原始字节。对原帧和候选帧分别调用同版本 Node 的 raw DEFLATE 6，统计完整帧载荷，包含新批头、标记、坐标表和索引。

| Haskell 马克杯 600 帧 | 压缩载荷 |
| --- | ---: |
| 原始指令重新压缩 | 89,041,389 B |
| 位置共享与混合颜色 | 63,541,226 B |
| 节省 | 25,500,163 B（28.64%） |

600 帧全部缩小，38,044,224 个角点全部还原一致。生产文件使用 Rust 压缩器且包含头、目录等，旧文件为 89,559,783 B。候选用私有标记在内存中测量，尚未做生产格式、正式播放器、像素、耗时或内存验收。按相同 Base64 封装，仅候选载荷就约 84.72 MB，距离 10 MB 单文件目标仍远。[离线原型](mixed.js) · [原始结果](mixed.json)

## 6. 下一轮建议和复现

建议评审时将混合颜色编码从原计划的独立颜色索引研究中单独列出，优先于复杂轮廓合并验证。该方案可沿用原始三角形覆盖与画序。仍需保留连续渐变网格的原有选项，以免逐角颜色造成膨胀。[现有计划](../../docs/MDVA_HASKELL_OPTIMIZATION_PLAN.md)

1. **编码对照**　对照 `0x10`、`0x11`、现有参考帧差分、紧邻网格索引线和新候选的组合成本。网格改变顶点编号后，重映射后继线段索引。若原读取接口需要原顶点表，可依首次出现的坐标与颜色对重建。保留跨批次边界、两块随机访问上限、CRC 和解码预算。
2. **路径与拓扑**　严格验证同色合并的共边、覆盖和透明度。对命令相同而位置变化的路径，先测仅复用命令及带精确残差的坐标预测。对于二维重复实例，单独建立静态图形加变换的样本，核算变换和引用的开销。
3. **播放对照**　同一设备、同一帧流与视口比较现有 Canvas、Path2D、Worker 和单个 GPU 候选。记录 HTML 总字节、启动峰值内存、逐帧解码及绘制 P50/P95、每秒实际呈现的不同帧数、跳帧率和随机拖动延迟。覆盖 1×、2× 设备像素比，缩放、孔洞、交叉遮挡、透明组、虚线与斜接。逐像素验收沿用原计划。本文的引擎比较依据格式规范和源码，跨引擎播放基准仍待实测。

从仓库根目录执行。历史样本的生成方式见[体积报告](../mdva-size/README.md#复现)。参数可以换成本机文件路径，`profile.js` 输出顺序与参数一致。归档 Haskell 示例的默认档也可用于新一轮测量。脚本只读取本地可信样本，`mixed.js` 限定 I32/64、仅 Gouraud 能力位，遇到差分或引用网格的线批次会拒绝执行。

```sh
node perf/vector-animation/profile.js review/mdva-kernel/spheres.mdva review/mdva-kernel/uv48.mdva target/mdva-size/rust600.mdva target/mdva-size/hs600.mdva
node perf/vector-animation/mixed.js target/mdva-size/hs600.mdva
```
