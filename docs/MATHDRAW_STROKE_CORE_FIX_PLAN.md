# MathDraw 描边修复计划与验收标准

**状态　四项 Core 变更已实施。12 页均已通过用户目视审阅，Core-Gap-01 已关闭，Haskell Core 已重新冻结。** 基线为 `main` 的 `12c6336c33ad8ee5333e134734f8043703a18517`，Core RPC v5，CAS v2。本轮定向解冻范围限于第 1 节的四项 Core 决策。[实施和验收记录](STROKE_IMPLEMENTATION_REPORT.md)包含 Core RPC v6 的复验结果。现行接口以[中文原语手册](PRIMITIVES.zh-CN.md)和[源码](../haskell/src/MathDraw/Core.hs)为准。

问题来自 [Lab 决策记录第 6 节](../lab/evidence/decisions.md#6-upstream-core-gaps-observed-in-lab-usage)和[样式实验](../lab/evidence/style.md)。第一张复验图用 [GeometryMarks.hs](../lab/demos/GeometryMarks.hs) 的三个三角形。验收时要能分辨数学顶点、描边外沿和填充透明度各自的变化。

## 1. 本轮边界和裁定

**已确定的分工**　Core 保持数学路径坐标，提供标准描边语义。`EndpointAlignment` 和 `StrokeAlignment` 归 `MathDraw.Plain`。不向 Core、Rust 协议、场景节点、缓存或渲染器加入这两个选项。用户换笔时，Core 不为补偿端帽或尖角移动输入点。

| 事项 | 建议 | 影响 |
|---|---|---|
| Core 定向解冻 | 增加 `LineJoin`、`LineCap`，扩充 `StrokeStyle` 三个字段 | 旧三参数构造器需要迁移。保留现有 Draw 调用签名和请求种类 |
| 线协议 | 同一次迁移升至 Core RPC v6，CAS 维持 v2 | 新旧客户端和 daemon 在握手时拒绝不匹配的版本，避免旧端忽略样式 |
| 旧资产参数 | 随旧扩张算法删除 `flattenMiterMinCos` / `miter_min_cos`，保留 `flattenCurveSteps` | 这是额外的公开记录变更，涉及所有 `AssetFlattenSpec` 构造调用，已获批准 |
| 默认值 | Plain、Lab 的基础画笔和 Rust 便利构造使用圆角、圆帽、斜接上限 4。Lab 09 三角形显式采用斜接上限 20 | 原有直接描边维持外观。修复透明度与资产转换后允许有可解释的画面差异 |
| Plain 交付时点 | 本轮先迁移 Plain 基础画笔和示例，两个对齐类型与可工作的上层构造函数在 Plain 专题一同交付 | 归属已定，交付时点是建议。若合并实施，仍按第 8 节隔离，不增加 Core 接口 |

执行前重读 [AGENTS.md](../AGENTS.md) 和[架构手册](ARCHITECTURE.md)，核对实际 HEAD 和工作树。出现与已批准边界冲突、依赖缺失或无法裁决的问题时，停下并报告复现证据、影响和选项。

本轮同时处理三项已确认问题。PDF 透明度修复可以独立验证。原生描边和资产几何须同时验收，避免相同画笔在 `renderOverlay` 与 `assetPath` 中行为分裂。GLB、CAS、文字塑形、布尔内核、BVH、相机模型及场景资源生命周期不扩展功能。

## 2. 基线证据与复现

### 2.1 闭合三角形被固定为圆角

三角形已使用 `ClosePath`。PDF 内容流依次出现 `1.35 w`、`1 J`、`1 j`，路径以 `h` 闭合，再用 `B` 填充并描边。SVG 路径以 `Z` 闭合，含 `stroke-linejoin="round"` 和 `stroke-linecap="round"`。闭合处由 join 决定，改变 cap 无法修复此例。

设内角为 θ，线宽为 w，标准斜接所需的无量纲比例为 `r = 1 / sin(θ / 2)`。完整外侧尖端距数学顶点 `w × r / 2`。选择 Miter 且 r 超过上限时改为 Bevel。该规则见 [PDF Reference §4.3](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/pdfreference1.7old.pdf#page=217) 与 [SVG 2 §13.5.5](https://www.w3.org/TR/SVG2/painting.html#StrokeLinejoinProperty)。

| Lab 09 输入 | 最小内角 | 所需比例 | 上限 4 / 10 / 20 | 1.35 pt 笔宽的完整尖端距离 |
|---|---:|---:|---|---:|
| 两直角边 4.2、2.8，含镜像 | 33.6901° | 3.4508 | 尖 / 尖 / 尖 | 2.3293 pt |
| 两直角边 5.2、0.55 | 6.0377° | 18.9882 | 斜切 / 斜切 / 尖 | 12.8170 pt |

上限 20 仅供压力图明确选用。保留标出路径顶点的放大图，展示上限 4、10、20 的差异。验收应允许数学顶点与外侧尖端分离。

### 2.2 PDF 混用了填充与描边透明度

[PDF 叠层](../crates/mathdraw-export/src/pdf/overlay.rs) 对两个 alpha 取 `fa.min(sa)`，[资源表](../crates/mathdraw-export/src/pdf/resources.rs) 将一个值同时写给 `/ca` 和 `/CA`。基线三个三角形均命中同一个错误状态。

| 不透明度 | 输入 | PDF 实测 | SVG 实测 | PDF 目标 |
|---|---:|---:|---:|---:|
| 填充 | 0.10 | 0.10 | 0.10 | `/ca 0.1` |
| 描边 | 1.00 | 0.10 | 1.00 | `/CA 1` |

这会直接影响轮廓的可见程度。先用圆角原图验证透明度，再单独更换连接样式。不能通过加粗、加深颜色或改成两条 Lab 路径掩盖问题。

### 2.3 资产转换丢失样式

[路径构造](../crates/mathdraw-core/src/primitives/path2d.rs) 的两个入口生成中间 SVG 时固定圆角、圆帽，遗漏虚线。[资产解析](../crates/mathdraw-core/src/mapping/asset.rs) 的 `collect_usvg_group` 再将描边重建成仅含颜色和宽度的实线。`expand_stroke_shape` 用自定义偏移代替标准连接，开放端点没有圆帽。因而中间 SVG 写了圆角也不保证实际轮廓为圆角。

基线探针采用 `200 × 60` SVG，路径 `M20 20 L150 20 L20 33.75`，无填充，黑色描边宽 6。分别输入 Round/Round、Bevel/Square、Miter/Butt 且上限 25、虚线 `12 5`，得到相同的归一化轮廓与尺寸。单独比较 `build_path2d_asset` 和 `parse_svg_path_asset` 各自的实线与虚线也完全相同。实施时把这个探针固化为回归测试，并逐次只改变一个属性。

还需验证源码中发现的风险。非页面资产按最大线宽的 1.45 倍预留边界并逐点钳位到单位方框，半线宽又被抬高至资产最大尺寸的 0.004 倍。尖角可能被截短，细线可能变粗。这两项要先测量再写入实施结论。

### 2.4 保留旧产物

在未改动的基线上，从仓库根目录运行下列命令。Lab 运行器会优先复用可连接的默认套接字，因此显式启动匹配版本的 release daemon 并指定私有套接字。每轮使用新目录，保留基线及其摘要。

```sh
(
  set -eu
  cargo build --release --workspace --locked
  out=target/stroke-audit/before
  mkdir -p target/stroke-audit
  mkdir "$out"
  sockdir=$(mktemp -d /tmp/mathdraw-stroke.XXXXXX)
  export MATHDRAW_SOCKET="$sockdir/daemon.sock"
  target/release/mathdraw-daemon --socket "$MATHDRAW_SOCKET" >"$out/daemon.log" 2>&1 &
  pid=$!
  trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
  for i in $(seq 1 100); do
    if [ -S "$MATHDRAW_SOCKET" ]; then break; fi
    sleep 0.05
  done
  test -S "$MATHDRAW_SOCKET"
  lab/scripts/mathdraw-lab lab/demos/GeometryMarks.hs --both -o "$out/09.pdf"
  qpdf --check "$out/09.pdf"
  qpdf --qdf --object-streams=disable "$out/09.pdf" "$out/09.qdf"
  sha256sum "$out/09.pdf" "$out/09.svg" >"$out/SHA256SUMS"
)
```

记录提交、工具版本、命令、视口、输入及文件哈希。新版本同样输出到 `after/`。保留同样画笔的前后对照和显式新画笔两组。临时目录中的历史探针或缓存二进制不作为未来执行依赖。

## 3. 数学精度与描边契约

1. **原始路径不变。** 同一几何输入改变 join、cap、limit、颜色或 alpha，用户端点、顶点、控制点、闭合命令和子路径顺序保持不变。三维模型、数学求交和原始采样点不被描边回写。保持原有相机投影、箭头退让、消隐和裁剪各自的职责。
2. **物理单位明确。** 路径坐标与线宽在二维输出中按项目的 pt 解释，1 in = 72 个 PDF 默认用户单位。端帽沿端点切线方向的自然外延为 Butt 0、Round 和 Square 各半个线宽。方帽还在法线方向覆盖半个线宽。普通端点不自动缩短。
3. **路径拓扑明确。** 真正闭合的子路径用 join，开放子路径即使末点与起点相同仍保留开放语义。多个 MoveTo 不跨接。虚线按真实短划边界使用 cap，连续短划越过折点时保留 join。不要把渲染器的拆段当成用户端点。
4. **输出精度分层核对。** 输入几何不变与导出数值误差分开验收。原生直线与 Bézier 对照反解面板平移及 SVG 翻转后的坐标。先按实际导出精度统计最大绝对误差及位置。基线 SVG 中部分路径仅保留两位小数，PDF 常转为 f32。禁止通过对两份结果预先取整来制造一致。
5. **测试门槛建议。** 对页内坐标绝对值不超过 1024 pt、无额外缩放的原生路径夹具，换样式前后同一后端的路径数值必须一致，反解到输入的每轴绝对误差不超过 0.001 pt。先用带小数和非整数面板偏移的夹具验证。对超出范围的坐标记录 f32 舍入及变换误差，不能宣称任意尺度无损。只调整必要的描边路径序列化，保留极短虚线的非零长度。
6. **离散化单独验收。** ArcTo、资产展平与拓扑归一化另测端点、包围盒、孔洞和轮廓偏差。弧末点使用输入终点，避免三角函数累计误差。不能把原生控制点误差门槛套到曲线的整段离散近似上。实现中新增容差遵循仓库集中管理规则。

## 4. 公开接口与版本迁移提案

### 4.1 目标声明

以下声明已获批准，示例按 Haskell2010 验证。

```haskell
data LineJoin = JoinMiter | JoinRound | JoinBevel
  deriving (Show, Eq)

data LineCap = CapButt | CapRound | CapSquare
  deriving (Show, Eq)

data StrokeStyle = StrokeStyle
  { strokeColor      :: Color
  , strokeWidth      :: Double
  , strokeDash       :: [Double]
  , strokeLineJoin   :: LineJoin
  , strokeLineCap    :: LineCap
  , strokeMiterLimit :: Double
  } deriving (Show, Eq)
```

| Haskell 字段 | MessagePack 键及目标 Rust 值 | PDF | SVG |
|---|---|---|---|
| `strokeLineJoin` | `line_join`，`Miter / Round / Bevel` | `0 / 1 / 2 j` | `stroke-linejoin`，小写同名值 |
| `strokeLineCap` | `line_cap`，`Butt / Round / Square` | `0 / 1 / 2 J` | `stroke-linecap`，小写同名值 |
| `strokeMiterLimit` | `miter_limit`，无量纲浮点数 | `M` | `stroke-miterlimit` |

保留 `color`、`width_pt`、`dash_pt`。新字段在目标协议中显式传递，枚举用字符串，手写编码与 Rust serde 对照检查。不要依赖两个后端各自的默认斜接上限。限制值必须有限、可表示且至少为 1，仅 Miter 改变外观。缺字段、未知枚举、非有限数和越界输入须按既有错误通道拒绝。失败不能写入缓存或污染下一次请求。

保留现有零宽直接描边的发丝线用途。虚线数组为空表示实线，非空模式须有限、非负且周期为正。奇数长度模式按两遍计算周期。测试含零长度短划的点线和全零非法模式。资产没有与设备绑定的发丝线尺寸，给零宽资产另设明确测试，建议遵循 SVG 零宽无描边语义，不凭资产大小制造正宽度。

### 4.2 调用迁移

```haskell
-- Core
pen = StrokeStyle ink 1.35 [] JoinMiter CapButt 20

-- Plain
geometryPen = (strokeSolid black 1.35)
  { strokeLineJoin = JoinMiter
  , strokeLineCap = CapButt
  , strokeMiterLimit = 20
  }
```

Core 无新增默认预设。旧 `StrokeStyle c w dash` 在保持外观的迁移中写为 `StrokeStyle c w dash JoinRound CapRound 4`。保留 Plain 的 `strokeSolid`、`strokeDashed`、`strokeDotted` 签名，核对部分应用、记录模式、局部帮助函数与零宽透明辅助笔。Lab 直接依赖 Core，自行接线，不引入 Plain。

删除旧参数时，`AssetFlattenSpec 10 0.35` 改为 `AssetFlattenSpec 10`。保留原曲线步数和 Plain 的 `defaultFlatten` 名称。不要把 0.35 直接当斜接限制，也不要把它倒数后覆盖用户给出的标准上限。审计 `assetSvgPath`、`regionFromPath`、Rust 默认值、哈希、测试和所有构造点。旧参数原本控制偏移截短，和超限改斜切的几何行为不同。

### 4.3 同步范围

- Haskell 检查 [Core.hs](../haskell/src/MathDraw/Core.hs)、[Types.hs](../haskell/src/MathDraw/Core/Types.hs)、[Encode.hs](../haskell/src/MathDraw/Core/Encode.hs)、Ops、Session、Plain、Lab、测试、普通及压力示例、模板。基线检索到 49 个引用 `StrokeStyle` 的受跟踪 Haskell 文件，实际需改的构造点单独统计。
- Rust 检查 geometry/types、lib 导出、markers、daemon 的 protocol、dispatch、场景准备、材质更新、输入验证及所有结构体字面量。验证网格边、明暗轮廓、普通和隐藏曲线、路径、资产、面板及预备场景均使用完整样式。
- 更新双方握手、CLI 自检、发行清单和安装验证。检查 `scripts/test_release.py`、`scripts/check_text_exports.py` 和 `scripts/text_audit/` 内直接传入的数字版本。保留历史对照脚本的旧端版本含义。验证新对新成功，新对旧、旧对新均返回明确的协议不匹配。
- 相同几何、不同有效样式必须命中正确的资产与渲染结果。用 A→B→A 重复请求验证，检查新字段进入已有序列化哈希、帧材质更新和字节估算。不要引入独立的样式句柄、缓存层或额外往返。

## 5. 原生 PDF 与 SVG 修复

### 5.1 独立透明度

先以现有 v5 客户端建立失败用例，再修复写出逻辑。保留同一路径的填充加描边操作和绘制顺序。

- PDF 图形状态缓存键使用有序的 `(fillAlpha, strokeAlpha)`。分别写入 `/ca` 与 `/CA`，保证交换两个值后得到不同状态。同值调用可保留现有辅助函数并委托给双值入口。
- 核对页面、重复面板 Form、嵌套透明组内的资源字典与实际引用。每个 item 独立保存和恢复状态。单独填充、单独描边、文字、图像、透明组既有行为不变。
- 成对测试 `(0.1,1)`、`(1,0.1)`、`(0,1)`、`(1,0)`、`(0.35,0.65)`、`(0.5,0.5)`，再画不透明路径检查状态泄漏。SVG 对照独立的 `fill-opacity` 和 `stroke-opacity`。组透明度只合成一次。
- 复用[现有 PDF 对象解析工具](../scripts/text_audit/pdf_objects.py)的对象和操作符读取能力，按需补充图形状态追踪。实际执行到路径绘制时检查生效值，解析 q/Q、gs、Do 与 Form 作用域。仅搜索文件中是否出现某个数字会漏掉资源错绑。

### 5.2 统一描边输出

| 出口 | 核对位置 | 实施要求 |
|---|---|---|
| PDF | [drawing.rs](../crates/mathdraw-export/src/pdf/drawing.rs)、[overlay.rs](../crates/mathdraw-export/src/pdf/overlay.rs) | 共用线宽、端帽、连接、上限和虚线设置。颜色、双 alpha 和各段相位由调用方提供。包含逐顶点色路径 |
| SVG | [mod.rs](../crates/mathdraw-export/src/svg/mod.rs)、[overlay.rs](../crates/mathdraw-export/src/svg/overlay.rs) | 共用描边属性，保留填充规则、裁剪、发丝线、相位与透明组。避免通用函数覆盖已有 fill |
| 内部抗锯齿 | PDF/SVG 面片补边、裙边和面板边框 | 这些不消费用户笔画的内部绘制保持独立，不全局替换 Bevel 或 Round |

同一面板必须可连续切换三种 join、三种 cap、不同上限、虚线和实线。Miter 超限在角点局部退化，不整条路径改成 Bevel。保留 PDF 原生路径与 SVG 矢量路径。不要通过栅格化整图或给 Lab 09 额外画三角形来通过验收。

## 6. 二维资产生成与导入

### 6.1 目标路径

保留 `Asset2D` 的几何消费者和现有资源生命周期。直接绘制保留原生描边，只有需要填充轮廓的资产转换才展开笔画。

1. `assetPath` 与 `assetSvgPath` 共享完整的描边编码。前者保持数学 Y-up，后者按既有 SVG 路径约定。保留填充、描边各自的颜色和 alpha，不能在中间 SVG 丢失 dash 或把极小正数格式化为零。
2. 对外部 SVG 使用解析后的实际样式和继承结果。不要把 MathDraw 的圆角默认值强加给没有指定属性的外部文档。保留导入所支持的虚线相位、连接、端帽和斜接上限。PDF 经现有 hayro-svg 路线回归，记录上游已转换为轮廓的情况。
3. 优先试用锁定依赖中 `usvg::Stroke::to_tiny_skia`、`tiny_skia_path::Path::dash` 和 `Path::stroke`。先用独立探针验证调用顺序，显式处理虚线，避免忽略或重复应用 dash。在路径本地坐标展开常规描边，再合成局部变换，检查镜像、非等比缩放和嵌套引用。不要重新引入 `<use>` 变换重复应用。
4. 对已展开轮廓离散化，按实际填充规则处理重叠、孔洞、凹角、自交和多条短划。只有简单嵌套环才适合直接按包含关系分组。归一化时检查同一笔画的重叠部分不漏白、不重复合成 alpha。保留资产内原有绘制顺序。
5. 普通矢量资产按实际填充及笔画轮廓联合范围计算 `assetSizePt`，再归一化。去掉会改变可见几何的固定留边、最小半宽和逐顶点截短。PDF 页面保持页面原点、完整尺寸与留白，超出页边的部分按页面裁剪。验证全空、只有描边、只有填充与极短路径的既有空资产契约。
6. 明确区分可合法产生空结果的路径和几何处理失败。无效输入或无法展开的有效非空路径须有诊断，不能自动换成实线。对极密虚线限制无界展开，沿用已有资源预算及错误处理。用旧算法与新方案的对照数据决定是否需要调整，不增加无依据的全局阈值。

### 6.2 必测几何

| 夹具 | 独立判断依据 |
|---|---|
| 长 100 pt、宽 4 pt 的水平实线 | Butt 外框 100 × 4，Round 和 Square 外框 104 × 4。另采样端部角落区分圆帽和方帽 |
| 100 pt 水平线，Butt，虚线 `[12,5]` | 应有 6 段，起始位置依次为 0、17、34、51、68、85，最后一段结束于 97。先还原资产局部原点再比较 |
| 宽 0.2 pt、长 1000 pt 的细实线 | 实际厚度仍为 0.2 pt，不随长度增粗 |
| 第 2 节两个三角形和开放 V 形 | 验证尖端位置、超限斜切、镜像、孔洞与边界，逐项改变参数 |
| 含孔复合路径、弯曲虚线、闭合虚线、回折段 | 检查拓扑、接缝和短划顺序。使用内部点与空隙点断言，避免只比轮廓数量 |
| 旋转、镜像、非等比缩放、嵌套引用 | 对照变换前的已知轮廓和变换矩阵，分别测端点、宽度与位置 |
| 实际消费者 | 同一资产按原尺寸贴印，再验证 `regionFromAsset`、贴花、矢量箭头和既有 PDF 图册导入。记录归一化尺寸变化对排版的影响 |

对非退化直线夹具，建议尺寸误差不超过 0.001 pt。曲线按明确的展平设置，用更密采样或独立解析几何作参考，报告最大偏差、分量与孔洞变化。对照时使用资产的自然尺寸和原点，禁止强制拉伸回旧包围盒来隐藏差异。

## 7. 三维投影与内部断点

这一节只处理渲染器产生的分段及已有标记。用户路径的物理端点对齐不进入此流程。

- **连续曲线和轮廓。** 检查 PDF 和 SVG 对 Bézier 链的连接条件。基线一个使用平方距离阈值，另一个直接比较 0.25 pt。优先依赖已有链和子路径信息，统一同一可见链的判断，禁止按屏幕距离把两条独立路径接起来。保留几何折角与已验证的光滑交线。
- **网格独立边。** 当前按独立线段绘制，各自使用 cap。没有共享子路径就没有 join。禁止为显示尖角擅自改变共享顶点的连通关系。三角形布线与参数网格均覆盖。
- **逐顶点颜色。** PDF 和 SVG 都会拆成单段着色。验证内部颜色切换点不被画成突出的方帽、不因平帽产生空洞，折点保留选定连接。先用恒定顶点色与无顶点色的同一路径比较覆盖范围，再测试实际变色。保持已有透明组只施加一次 alpha。
- **HLR 与图层切换。** 审查 [scene/stroke.rs](../crates/mathdraw-core/src/scene/stroke.rs) 中的 `contacts`、`stroke_clip`、`route` 和可见/隐藏画笔的使用。按真实的笔宽和端帽验证局部裁剪。不能把被遮挡部分接回前景，虚线相位沿原投影弧长连续。处理人工切点时保留图层顺序，避免重画整条曲线。
- **箭头。** 保留 [markers.rs](../crates/mathdraw-core/src/primitives/markers.rs) 对实体锥和屏幕标记的已有退让。分别测首尾箭头、两端箭头、透视缩短和遮挡，检查轴线不穿出标记、没有二次退让。
- **普通和准备场景。** 同一视图、材质与姿态得到相同的投影路径及画序。在准备场景中只更新网格边样式，下一帧省略更新时恢复基准。继续保证每层 items 在 stamps 前，贴印按原顺序，文字和位图不丢失。

不要改动几何求交、场景排序或可见性架构来规避局部样式问题。若已有数据无法区分真端点和内部切点，先列出最小失败样例和缺失的内部信息，再决定如何传递。未经裁定不得扩充公开节点类型。

## 8. Plain 的对齐职责

以下类型归 Plain，仅用于说明分层和后续接口设计。它们不出现在第 4 节的 Core 记录中。

```haskell
data EndpointAlignment = EndpointCenter | EndpointExtent
  deriving (Show, Eq)

data StrokeAlignment = StrokeCenter | StrokeInside | StrokeOutside
  deriving (Show, Eq)
```

- 开放路径由 Plain 构造函数接收首尾策略。首版可先支持已知物理单位的二维直线实线。Center 原样传递，Extent 按所选端帽沿切线方向补偿。100 pt 线段、4 pt 圆帽、两端 Extent 时，传给 Core 的中心线是 2 到 98。过短、零长度、虚线、曲线等情况由上层明确支持范围和失败方式。
- 闭合路径由 Plain 定义居中、内部、外部的区域约束。先用 100 pt 正方形、宽 4 pt 的斜接描边验证外框 104、100、108 pt。任意凹多边形、孔洞和自交需要单独验证。不能承诺所有连接样式都有唯一的物理尖端。
- 使用现有路径、资产、裁剪和 Region2 组合时，应验证坐标系及资产原点是否可还原。若遇到能力缺口，独立提交实际图例和设计，不把对齐选项塞回 Core。Plain 也不应先发布没有消费者的枚举或忽略参数的函数。
- Lab 仍仅依赖 Core。更新 `MathDraw.Lab.Base` 和 `MathDraw.Lab.Style` 的实际构造与合并规则，测试主题继承、显式覆盖和清除。Lab 09 使用标准描边即可复验，不能借助 Plain 补偿修正 Core 样张。

## 9. 推进顺序与交付

| 顺序 | 任务 | 完成证据 |
|---|---|---|
| 0 | 记录裁定，复跑 v5，建立失败测试 | 两份原始输出、PDF 对象跟踪、资产探针、源码调用清单 |
| 1 | 独立修复 PDF 双透明度 | 不改变 join 的前后样张、Form 资源与透明度断言 |
| 2 | 同步迁移类型、RPC、调用方及两个原生出口 | 新旧握手、全仓编译、同一版客户端的样式矩阵与坐标报告 |
| 3 | 修复资产样式、轮廓和归一化 | 直线解析夹具、虚线间隙、锐角、变换、图册和下游消费者 |
| 4 | 验证三维内部断点和 prepared 帧 | 明暗曲线、彩色曲线、网格、透明层、箭头及画序回归 |
| 5 | Lab 接线、全量复验、文档和重新冻结 | 审阅样张、版本差异、命令日志、性能数据、人工审阅结论 |

旧参数的删除和替代实现必须在同一可验收版本中完成。如果分阶段开发，临时迁移代码不得进入最终交付。

### 9.1 自动验收

先运行能复现问题的最小入口。针对新样式写 Haskell 编码、实际 daemon、Rust 单元及导出回归。保留现有 [export_regression.rs](../crates/mathdraw-export/tests/export_regression.rs) 中虚线相位、透明彩色曲线、发丝线、重复 Form 和空裁剪的断言。若输出结构改变，使用等价或更强的行为断言并说明原因。

在仓库根目录按改动范围执行。发布和图册验证使用当前源码构建的二进制。脚本连接方式、依赖见[架构手册](ARCHITECTURE.md#开发与发布)和 [Lab 说明](../lab/README.md)。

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
python3 -B lab/scripts/check_lab.py --all
python3 -B scripts/check_text_exports.py --out target/stroke-audit/text
python3 -B scripts/text_audit/atlas.py
python3 -B scripts/package_release.py
python3 -B scripts/test_release.py
```

常规压测之外再覆盖尺寸敏感的虚线、密集网格和矢量贴花。需要全尺寸对照时用 `python3 -B scripts/run_stress.py --full`。普通压测不代表已复验 2400 帧视频。未执行项、失败和环境限制在报告中分别列明。

### 9.2 样张与报告

建议新增独立的 `review/stroke/` 目录。保留已审阅的 `review/all_review.pdf` 和 `review/text/`，不改合册脚本。使用明确的输入清单生成一份描边专项 PDF，提供对应 SVG 和可重跑源码。记录每页来源和预期观察点。

| 专项页 | 人工检查 |
|---|---|
| Lab 09 三联对照 | 基线、仅修复 alpha、显式选用 Miter。保留镜像及压力图，顶点标记可单独查看 |
| 原生画笔矩阵 | 全部 3 × 3 连接与端帽组合、上限 4 / 10 / 20、真实闭合与开放回到起点 |
| 独立透明度 | 交换填充与描边 alpha、全透明其一、复用面板和透明组 |
| 资产一致性 | 直接路径、结构化资产、SVG 路径资产、外部 SVG。同尺寸显示，标出外框和虚线间隙 |
| 三维与帧 | 明暗轮廓、彩色折点、玻璃后方虚线、箭头与准备场景更新 |

对基线和新版本用同一 release 构建方式，分别记录 Lab 09、批量直接描边、密集虚线资产、一个彩色三维场景的冷启动与热态中位数、样本量、输出大小和峰值内存。区分资产创建、缓存命中和导出时间，解释显著差异。不要靠减少样本、跳过描边或降低精度来改善数据。

### 9.3 文档和冻结清单

- [x] 新增接口与第 1 节最终授权逐项对应。列出旧构造器到新构造器的迁移例，确认未新增 Draw 原语或 CAS 操作。
- [x] 对照源码更新中英文 PRIMITIVES、PLAIN、QUICKSTART、COOKBOOK，以及 SYMBOLS、README、ARCHITECTURE 中受影响的用法。模板、发布包和示例在新协议上实际运行。历史计划和基线报告保留其时点。
- [x] 在 Lab 决策记录和样式实验追加复验结果及入口。独立列出透明度和资产转换问题的证据。
- [x] 第 14 组及 Lab 09、透明度、资产、三维帧两组样张先后通过目视审阅，关闭 Core-Gap-01。
- [x] 记录实际误差、变更影响、未覆盖边界、测试命令和人工审阅状态。
- [x] 经审阅后重新冻结已批准的 Haskell Core 范围，保留仓库原有冻结规则。
