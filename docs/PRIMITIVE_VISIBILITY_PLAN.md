# Phase 4 前的旋转曲面、遮挡与 UV 映射推进手册

**内核、接口与示例已迁移，23 份 PDF 人工验收通过** · 2026-12-14 · 诊断基线 `a8934e3`

审阅决定覆盖原有兼容建议。统一 Haskell 接口，删除被替代的入口及旧 RPC，无兼容层。普通展开和按视角展开都在本轮范围内。维护者已重新构建并逐份审阅全部示例 PDF。第 2 节记录改动前的诊断，链接指向当前接替相同职责的文件，旧实现可从基线 Git 提交查看。实施记录见[重构记录](PRIMITIVE_REFACTOR.md)。

## 1. 已批准的范围

| 决策 | 建议 | 对已有用户的影响 |
| --- | --- | --- |
| 旋转曲面 | `cone`、`cylinder`、`revolve` 共享环带、极点和边分类逻辑。标准圆锥使用真实尖顶，显式微截顶单独保留 | 保留便利原语、局部坐标和宿主能力。默认圆锥几何会变，布尔、切面、箭头和 GLB 都要复核 |
| 遮挡 | 所有可参与三维遮挡的内容共享深度关系和材质判定。线型、背面样式与绘制顺序各自独立 | 完全透明的填充不再挡线。接近不透明的面仍能透出背景。仅设置虚线样式不会改变遮挡物集合 |
| 贴面 | 让单环、多色矢量、公式和位图共享贴面样式及分层。增加独立的整张贴花不透明度 | 新接口允许保留原色、孔洞和源透明度 |
| 普通展开 | 默认展开宿主上的内容，补齐位图和混合顺序 | 外部物体移走或相机旋转，展开图不变。切掉的宿主区域始终不显示 |
| 按视角展开 | 增加独立的 `unwrapVisibleUV`，复用同一场景的可见区域与透射率 | 已批准，不影响普通展开和三维贴面修复 |
| Haskell 与 RPC | 新接口按用途命名，删除旧入口。仅向用户开放有明确绘图意义的选项 | 错误遮挡、漏裁剪和不闭合不作为兼容目标 |

已授权同步架构的旋转曲面、遮挡、映射和 Core 协议条目。保留 §6.4 的历史记录。

## 2. 重构前的现状与复现依据

### 2.1 旧接口能否指定贴花透明度

能指定部分颜色的 alpha。`withAlpha` 的值是**不透明度**，0 为全透明，1 为全不透明。它会替换颜色原有的 alpha。`WrapOptions` 目前只有抬升距离和最大细分步长。

```haskell
single <- wrapOnto host rect defaultWrap (withAlpha 0.4 coral) Nothing points
tinted <- wrapOntoAsset host rect defaultWrap (Just (withAlpha 0.4 coral)) Nothing logo
original <- wrapOntoAsset host rect defaultWrap Nothing Nothing logo
```

| 内容 | 当前正面 | 当前背面 | 当前外部遮挡 |
| --- | --- | --- | --- |
| `wrapOnto` 单环 | 指定 RGBA | `Nothing` 不画，`Just` 指定颜色 | 正面按深度裁掉不透明覆盖区，并在半透明前景之前绘制 |
| `wrapOntoAsset` 矢量，包括 SVG、PDF 提取结果、文本和公式 | `Nothing` 使用已导入的各形状填充，缺色有回退色。`Just` 统一替换 RGBA，会丢失原多色与原 alpha | `Nothing` 将正面颜色的 alpha **设为** 0.20，`Just` 替换背面色 | 正面同上。背面走独立路径，没有复用正面的局部分层 |
| `wrapOntoAsset` 位图 | 保留源像素 alpha，JPG 本身无透明通道。两个颜色覆盖参数均被忽略 | 当前剔除背向三角形 | 仅扣除判定为不透明的遮挡区，缺少与矢量一致的半透明插层 |

因此，`tinted` 对矢量素材相当于统一着色，无法表达“把这张多色图片按原样淡化到 40%”。背面颜色描述贴花随宿主转到背面的样子，不能用它指定物体挡在前面时的效果。导入阶段已经简化或丢失的信息，统一遮挡也无法恢复。

依据见 [Haskell 接口](../haskell/src/MathDraw/Core.hs)、[导入](../crates/mathdraw-core/src/mapping/asset.rs)、[贴面](../crates/mathdraw-core/src/mapping/wrap.rs)、[位图投影](../crates/mathdraw-core/src/mapping/raster_proj.rs)、[正面覆盖分区](../crates/mathdraw-core/src/scene/order.rs)和[背面处理](../crates/mathdraw-core/src/scene/mod.rs)。

### 2.2 普通展开为什么看不到外部遮挡

`unwrapUV` 接收宿主、画布和曲线，`unwrapUVWithPolys` 还接受贴面句柄。两者都没有相机或遮挡场景。当前曲线按宿主裁剪面截断、按周期切缝，使用可见线型，未保留逐点色。矢量贴面按 UV 展开并使用正面色。位图句柄在 [daemon](../crates/mathdraw-daemon/src/dispatch/mapping.rs) 被拒绝，返回 `INVALID_HANDLE / expected a vector decal`。详见[展开实现](../crates/mathdraw-core/src/operations/unwrap.rs)。

以贴有商标的透明圆柱和前方红棒为例。三维图要看见红棒挡住商标，印刷用的展开图要得到完整商标，分析相机视野时才需要商标上缺一条斜带。三者可以共享宿主域与三角形来源，只有第一和第三种需要求相机遮挡。

### 2.3 当前遮挡的分歧

| 位置 | 现状及风险 |
| --- | --- |
| [曲线与轮廓](../crates/mathdraw-core/src/scene/mod.rs) | 曲线使用全场景 BVH。轮廓会根据是否设置隐藏线样式切换遮挡物集合。前期探针中，球体 alpha 取 0、0.1、0.95、1，后方直线中段都被判隐藏 |
| [贴花覆盖区](../crates/mathdraw-core/src/scene/order.rs) | `alpha >= 0.999` 被当作不透明。按相同 `host_id` 整体跳过遮挡，对环面近侧遮住远侧、折回曲面及同源切分件有漏判风险 |
| [场景装配](../crates/mathdraw-daemon/src/dispatch/scene.rs) | 矢量和位图按类型拆成两列，无法完整保留两者交错的提交顺序和整张资产的分组边界 |
| [箭头覆盖](../crates/mathdraw-core/src/scene/stroke.rs) | 中心线消隐之外另裁实际线宽与圆端帽，现有处理仅针对不透明锥头。删除这一步会让轴杆重新盖住底缘 |
| [位图采样](../crates/mathdraw-core/src/mapping/raster_proj.rs) | 每个像素只保留最近的样本。若同一贴图投影有多层，前层像素透明时还需要正确显示后层 |

### 2.4 圆锥黑顶和闭合是两个问题

`revolve` 已从母线估计法向，参数网格也过滤退化面。但自动折痕仍可能把圆周采样造成的二面角识别为棱线。`cone` 提供明确的尺寸、封盖、解析侧法向和箭头复用能力，也会受该判定影响。用户主动要求绘制所有网格边时，母线汇聚本来就会变深。

前期侧视探针中，8 段、32° 阈值时两种圆锥都出现侧棱，48 段、32° 时都未出现，48 段、5° 时又出现。另以底半径 1、顶半径 0、高 2、纵向 2 段、`capped=True` 测试，圆周 8、24、48、96 段的 `cone` 均未通过焊接后的闭合检查，顶半径 0.2 的圆台均通过。原因是侧壁用微半径，顶盖却接收原始零半径。以上为前期诊断，实施时先固化为回归用例。

依据见[锥体与旋转体](../crates/mathdraw-core/src/primitives/solids.rs)、[闭合检查](../crates/mathdraw-core/src/operations/boolean.rs)、[平滑折痕](../crates/mathdraw-core/src/visibility/silhouette.rs)及[分面折痕](../crates/mathdraw-core/src/scene/mod.rs)。

## 3. 统一规则

### 3.1 旋转曲面的边由几何来源决定

1. 共享环带构造、绕序、端盖和参数缝处理。`cylinder` 保留解析宿主、逆映射及现有参数范围。`revolveWith` 保留角度范围、整周钳制与母线闭合选项。锥体箭头调用同一个锥体构造器。
2. 半径为零的端点生成三角扇。拓扑上只有一个极点，着色和 UV 允许按扇区保留不同的角点属性。使用母线的单侧极限法向，避免对整个顶点环求一个平均法向。几何焊接与渲染属性分开。
3. 默认 `cone` 使用真实尖顶。`coneWithApexEps` 明确请求微截顶，侧壁、端盖、法向与宿主使用相同的有效半径。兼顾倒锥、上下均非零的圆台及开放端。基线 Haskell 的 `cone` 直接调用 `coneWithApexEps 1.0e-4`，迁移时必须在请求中区分两种意图。
4. 给可追溯的边记录 `Smooth`、`Crease`、`Boundary` 或 `Unknown`，周期缝作为独立属性，避免把缝误当开边。环带内部和三角剖分边不产生自动折痕。保留真实母线折角、端盖交界、切口和开边。无可靠来源的导入网格或布尔新边才回退到邻接、法向及折角阈值。显式 `meshEdge` 继续按用户要求画网格。
5. 平滑与分面共用边分类，光滑轮廓仍按朝向变号提取。变换和裁剪传递边来源，新生成的临时切分边不得变成轮廓。几何容差随尺度选取，有限性、零高度、连续零半径和重复母线点要在构造时处理。仅在一点接触的双锥需检查顶点邻域，不能只靠每边有两个邻面就宣布为流形实体。

### 3.2 先求空间关系，再选样式，最后合成

**第一步，几何关系。** 统一近远平面、投影、深度方向与容差单位。线段沿用投影边交点、三维穿透点和 BVH，面片沿用空间索引、局部深度比较、Newell 排序与循环区域切分。两条路径都返回可追溯的局部关系，包括无重叠、在前、在后、共面和相交。相交时先切分，正交使用线性视深，透视使用倒深度。世界长度、屏幕 pt 和无量纲 alpha 分开处理。

**第二步，遮挡资格。** 对经过验证的有效填充 alpha 统一分类。`0` 不挡，`0 < a < 1` 透射，`1` 完全遮挡。拒绝非有限值和越界的新接口输入，分类使用规范化后的内部表示，导出量化不能反向改变分类。描边和填充分开，透明面上显式画出的边只覆盖自身笔迹。用户样式不能改变空间索引里的候选集。

**第三步，内容策略。** 表中“前景”指已经判定严格在前、覆盖该局部的面。背向、宿主裁剪和自身折回单独判定。

| 策略 | 前景 alpha 为 0 | 半透明前景 | 不透明前景 | 推荐默认对象 |
| --- | --- | --- | --- | --- |
| `Composite` | 原样 | 原样放在前景后自然混合 | 删除完全被挡的区域 | 面、贴花、普通实体箭头 |
| `HiddenLine` | 可见样式 | 换隐藏样式，再按真实深度混合。无隐藏样式则省略 | 判隐藏，完全覆盖区可剔除 | 工程曲线、启用深度测试的点标记 |
| `OpaqueOnly` | 可见样式 | 保留可见样式，仍经过前景混合 | 判隐藏 | 外部遮挡下希望保留实线的轮廓或曲线 |
| `Overlay` | 置顶 | 置顶 | 置顶 | 屏幕标注、二维覆盖层、明确关闭深度测试的标记 |

轮廓默认对外部物体用 `OpaqueOnly`，对自身前壁用几何隐藏线规则。设置 `hidden_silhouette_stroke` 只选择隐藏段画法。希望隔着玻璃显示虚线时显式选择 `HiddenLine`。普通隐藏线不会越过不透明面强制置顶。首版保留点标记按锚点测试的约定，锚点与整幅图形的逐片测试要在文档中区分。

**第四步，绘制顺序。** 内核为每个有效区域输出有序的绘制内容、裁剪域、分组和来源。保留现有矢量正面贴花“在最远的覆盖层前绘制一次”的思路，扩展至位图、背面、曲线和轮廓。按局部深度分区，允许同一张贴花一部分在前、一部分在后。不要通过一次全局对象排序近似穿插关系。PDF 和 SVG 消费同一份顺序，各自完成原生裁剪与分组，禁止在导出端重新判断材质是否挡住另一物体。

### 3.3 宿主、背面和笔画

- 宿主裁剪使用未抬升的曲面位置和参数域，先裁剪再应用 `wrapLift`。同宿主仅对贴附位置附近、同一局部曲面且深度相符的支撑面豁免。利用实例、来源三角形或参数单元与邻域确定对应关系。环面另一侧、同源切分件以及移位副本依然能遮挡。
- 在宿主视线折痕处分割正背面，两种素材共用边界。先选正面或背面样式，再与外部物体及自身前壁比较深度。背面开关不能使贴花穿过不透明前壁。保留源路径顺序和各次贴面顺序，真实共面时后提交者在上，非共面以几何深度为准。
- 轴杆按箭头尺寸退让是造型约束，仍应保留。中心线 HLR 后，由共享笔画裁剪逻辑考虑宽度、圆端帽、连接和前景轮廓半宽，保护真实可见边。先用锥头、普通圆锥和圆柱做对照，再移除锥头专用的遮挡分支。半透明前景下不能把整段笔画硬裁掉。
- 共享结果保留原始三角形、裁剪插值权重、宿主 UV 与素材 UV。只有在不再需要回映、同样式同层且覆盖等价时才溶解三角形。抗锯齿裙边、补缝描边和轮廓拟合不得进入遮挡计算。

### 3.4 贴花透明度与外部前景

`wrapOpacity` 取 0 到 1，默认 1。对单个像素或无重叠图形，贴花有效 alpha 等于源 alpha 乘贴花不透明度。多色资产内有重叠时，先按源顺序合成，再对整张资产施加一次不透明度。两个重叠的不透明色块整体设为 0.4，重叠区仍是 0.4，逐块相乘再叠加则会错误地得到 0.64。

在普通 source-over 合成下，一块源 alpha 为 0.5 的图案设 `wrapOpacity = 0.4`，自身有效 alpha 为 0.20。前方另有一层 alpha 为 0.95 的玻璃，图案对最终颜色的权重为 `0.20 × (1 − 0.95) = 0.01`。场景输出还含玻璃颜色和背景。三维绘图只需把图案放在玻璃后，提前再乘一次 0.05 会造成重复衰减。

- 将贴花分组与网格的 `PerFacet`、`PerSheetGroup`、`WholeObjectGroup` 分开。透明层按实际合成单元计数。同一层因裁剪拆出的片段不得重复扣透射率，前后两层真实玻璃可以各衰减一次。闭合体保留已有分组限制。
- 矢量用 PDF 隔离透明组与 SVG 分组透明度，保留孔洞。位图使用像素 alpha 和局部裁剪，按预乘 alpha 插值以免透明边缘串色。重叠深度层不能因为最近样本透明就丢掉远层。允许共享图像资源，禁止整页栅格化。
- 先核对 `Asset2D` 所能表达的范围。现有 SVG 组透明度会折入路径，不能保证还原所有嵌套透明组、滤镜、蒙版或混合模式。测试拆为“导入后资产是否正确”和“贴面后是否正确”。对已知不支持的源特性报告限制，不把任意 SVG/PDF 的无损重放列作本轮承诺。

## 4. Haskell 接口与迁移

### 4.1 一个贴面入口

保留 `WrapOptions` 的两个几何字段和位置构造方式。用单独的 `WrapStyle` 管颜色、背面和不透明度。以下为 Haskell 2010 接口。

```haskell
newtype Wrapped3D = Wrapped3D Word64

data WrapSource = WrapPolygon [Pt2] Color | WrapAsset Asset2D
data WrapBack = HideBack | ShowBack | FadeBack Double
data WrapStyle = WrapStyle
  { wrapOpacity :: Double
  , wrapTint    :: Maybe Color
  , wrapBack    :: WrapBack
  }

defaultWrapStyle :: WrapStyle
defaultWrapStyle = WrapStyle 1 Nothing HideBack

wrapWith :: Geometry3D -> UVRect -> WrapOptions -> WrapStyle
         -> WrapSource -> Draw Wrapped3D
```

`WrapPolygon` 提供单环和源色。带孔洞图形走 `Asset2D`。`wrapTint = Nothing` 保留原色，`Just c` 用指定 RGB 着色并将颜色 alpha 作为附加倍率，保留源透明区域。`ShowBack` 沿用正面外观，`FadeBack k` 再乘 `k`。所有倍率都按 0 到 1 校验。新入口默认不显示背面。`wrappedNode` 继续接受贴面句柄 `Wrapped3D`。

```haskell
logo <- inputSvg "logo.svg"
let style = defaultWrapStyle { wrapOpacity = 0.4 }
decal <- wrapWith cylinderHost rect defaultWrap style (WrapAsset logo)
let scene = meshNode cylinderHost <> wrappedNode decal <> foreground
```

将 `inputSvg` 换成 `inputImage`、指定页的 `inputPdfPage`、`texAsset` 或 `typstAsset` 后，透明度和遮挡规则一致。

删除两种旧贴面入口，全部示例改用 `wrapWith`。

### 4.2 只公开用户需要选择的线条语义

建议将 `Composite` 和 `Overlay` 作为内容自身的默认行为。Haskell 用户主要需要选择隔着玻璃看到的线条是否变虚。先按一次渲染中的曲线与轮廓分别选择，保留现有 `Scene3D`、`Curve3D` 和 `Marker3D` 记录构造方式。

```haskell
data LineVisibility = HiddenLine | OpaqueOnly
data RenderOptions = RenderOptions
  { curveVisibility   :: LineVisibility
  , outlineVisibility :: LineVisibility
  }

defaultRenderOptions :: RenderOptions
defaultRenderOptions = RenderOptions HiddenLine OpaqueOnly

renderWith :: RenderOptions -> Viewport -> Scene3D -> Draw Diagram2D
```

用 `renderWith defaultRenderOptions` 取代旧的两个三维绘图入口。`silhouetteBoth` 只提供两种样式。旧图若依赖“配置隐藏轮廓后隔着玻璃自动变虚”，迁移到 `defaultRenderOptions { outlineVisibility = HiddenLine }`。`marker3dDepthTest` 继续控制标记是否参加深度测试。首版不增加全场景统一的置顶开关，不向 Haskell 暴露 BVH、深度容差或遮挡三角形列表。

### 4.3 两种展开明确分开

```haskell
data UVItem = UVCurve Curve3D | UVDecal Wrapped3D

unwrapUVItems :: Geometry3D -> Viewport -> [UVItem] -> Draw Diagram2D

data UVView = UVView RenderOptions Viewport Scene3D
unwrapVisibleUV :: Geometry3D -> Viewport -> UVView -> [UVItem] -> Draw Diagram2D
```

```haskell
let items = [UVDecal decal]
    panel = viewport 300 160
    view = UVView defaultRenderOptions (viewport 480 360) scene
flat <- unwrapUVItems cylinderHost panel items
seen <- unwrapVisibleUV cylinderHost panel view items
```

- `unwrapUVItems` 按列表顺序绘制，后项在上。仅保留宿主有效域，包含背向相机的区域。使用源正面样式与贴花不透明度，曲线使用可见线型和逐点色。`unwrapUV`、`unwrapUVCurves`、`unwrapUVWithPolys` 全部移除。位图用原图和素材坐标展开，不能拿相机视图的低分辨率采样结果代替。
- `unwrapVisibleUV` 的第二个参数控制输出画布。`UVView` 中的画布控制观察时的视锥和宽高比，相机、近远平面、材质和遮挡物均来自该场景。目标列表选择要提取的内容，必须能唯一关联到场景实例。以稳定标识匹配，重复实例无法区分时明确报错。不要把目标再次添加进场景。
- 这一模式输出目标对该视角的**可见贡献**。只展开正向、视域内、未被完全遮住的宿主区域。半透明前景按实际合成层累计透射率，乘到输出 alpha 上一次。保留目标自身颜色，不带入前景颜色、背景、光照、屏幕标签或隐藏虚线。多项重叠时按实际前后次序合成，选中目标之间的覆盖只计算一次。首版限定可追溯到宿主的曲线和贴花，外部遮挡以三维表面覆盖为准，不从最终页面像素反推。
- 在溶解轮廓前，把局部覆盖分区沿来源三角形映回原始 UV。正交按重心坐标插值，透视先按顶点视深修正权重，再与相机裁剪和宿主裁剪产生的权重组合。曲线保留来源段参数。U、V 两方向周期接缝都要先拆分，再平移到主域。极点或自交处优先使用来源参数，无法唯一反求时返回可诊断错误。
- 两种展开均校验宿主对应关系、实例变换、裁剪域与句柄类型。无宿主、错宿主、失效句柄、无可恢复 UV 和多义实例要有可区分的错误。完全裁空返回空面板。外部无参数化 OBJ/STL 自动展 UV 不在本轮范围。

### 4.4 RPC、缓存和导出边界

1. 保留新的协议边界。新请求显式携带来源、样式、锥顶模式、线条策略、按序的内容及可选观察场景。给新能力加版本或能力协商，旧 daemon 不支持时明确失败，防止忽略新字段后返回貌似正确的图。
2. 先解析并固定全部句柄，再查缓存。键中纳入宿主及变换、裁剪域、源资产内容与顺序、贴面选项、样式、展开模式和输出尺寸。按视角展开还要纳入完整场景内容、观察画布、相机、裁剪和渲染规则。普通展开不得因无关相机变化失去复用。检查下游面板内容哈希，不能仅用曲线和画布区分不同贴花。
3. 原始资产与几何可重用，观察相关的覆盖结果独立缓存。每次渲染共享候选索引，跳过空覆盖和无关图层。保留共面宿主快路径。只在重叠区切分，按需保留回映数据，避免复制整张位图或为每个贴花重建整场 BVH。
4. PDF 与 SVG 验收可见图、普通 UV 图和按视角 UV 图。GLB 验收几何、法向、接缝及现有材质输出，不将二维隐藏线策略或固定相机遮挡烘进三维模型。

## 5. 推进顺序与交付门槛

每步先建能暴露旧问题的定向用例，再迁移调用者。旧实现只在有等价覆盖后移除。生产模块按职责命名，遵守仓库的嵌套、函数长度与英文注释规范。

- [x] **准备。** 记录审阅结论和批准范围，同步架构对应条目。冻结旧调用样例、当前 20 份 PDF 的验收基线和上述探针。登记预期发生变化的图及原因。
- [x] **旋转曲面。** 在 `geometry` 与 `primitives` 提取环带和极点构造，共享边分类，先通过闭合、法向、切割、布尔和宿主往返测试。接入箭头，再验证 GLB。
- [x] **深度与样式。** 在 `visibility` 统一材质分类、候选筛选和局部关系。曲线、轮廓及标记先迁移。引入线条选项，验证隐藏样式不再改变候选集。
- [x] **局部分层。** 在 `scene` 保留来源和有序内容，先迁移已有矢量正面样例，再覆盖背面、位图、透明分组及笔画。PDF 和 SVG 同步消费。删除重复阈值和已被通用笔画规则覆盖的特判。
- [x] **贴面与普通展开。** 在 `mapping`、`operations`、daemon 和 Haskell 同步接入 `wrapWith`、`unwrapUVItems`、位图和顺序信息。加入协议版本检查、无效输入与缓存隔离测试。
- [x] **按视角展开。** 复用上一阶段的覆盖结果，补充来源映射、透视回映和透射率。
- [x] **示例构建。** 完整脚本通过，已生成 23 份 PDF。
- [x] **全量人工验收。** 维护者清空 `review/` 后重新运行 `python3 scripts/build_all_demos.py --test`，确认全部 23 份 PDF 通过。
- [x] **开发检查和文档收尾。** 实施期间执行测试、性能对照和静态检查。更新 [PRIMITIVES.md](PRIMITIVES.md) 的接口、默认值和迁移示例，在 [PRIMITIVE_REFACTOR.md](PRIMITIVE_REFACTOR.md) 记录实现、性能、诊断与未解限制。同步 README 中实际受影响的用法。本轮不含发布打包验收。

## 6. 验收矩阵

本表是核验目标。已测结果与限制详见[本轮记录](PRIMITIVE_REFACTOR.md#旋转曲面遮挡与-uv-展开)。PDF 已由维护者审阅通过。

| 场景 | 必须满足的结果 |
| --- | --- |
| 正锥、倒锥、圆台、圆柱、旋转母线和箭头 | 8/24/48/96 段与 5°/32° 折角下，光滑侧壁无自动放射棱线，真实折角与显式网格线存在。精确与微截顶封盖闭合，无零面积面、非有限法向或反绕序。开放锥不误报闭合 |
| 部分旋转、负角、闭合母线、轴上极点、极小和极大尺度 | 开边与周期缝正确，UV 往返稳定，退化或非流形输入有明确结果 |
| 前景 alpha 为 0、0.1、0.5、0.95、0.9989、0.999、0.9991、1 | 对相同位置的线、轮廓、点标记、矢量与位图，几何关系一致。透明面不挡，只有 1 才完全裁除。比较量化前结果，另测非法 alpha |
| 隐藏线、可见轮廓、轴杆圆端帽、普通几何挡住粗线 | 只改虚线颜色或开关，几何分段和候选不变。检查锥头底缘、交点、切线、前后穿越和透明箭头 |
| 多色带孔 SVG、PDF 选页、LaTeX、Typst、PNG 透明边与 JPG | 保留原色、孔洞和像素 alpha。整组 0/0.4/1 和背面策略正确。矢量与等价位图在远离边缘处的覆盖一致。两张贴花交换顺序只影响共面重叠区 |
| 红棒穿过宿主、两层透明板、透明箱、环面自遮挡、交错三片 | 实际前后次序正确，重叠区没有重复变暗。两层独立的 0.5 前景使目标权重剩 0.25。一个被切成两片的 0.5 层仍剩 0.5 |
| 展开、再贴回、移动相机和移动前景 | 普通展开对相机及无关前景不变。按视角展开缺口随视角移动。将缺口边界重投影后与原遮挡边界在屏幕容差内一致。覆盖正交、透视、近远裁剪、双周期缝、平面切分、移位和极点 |
| 失败路径与缓存 | 错宿主、失效句柄、无 UV、重复实例与旧 daemon 可诊断。只改前景 alpha、贴面顺序、观察画布或相机不能命中错误结果。空覆盖不报错 |
| PDF 与 SVG | 不出现内部分片细线、双重透明、掠射白缝和锥头压线。检查真实矢量路径、透明组、位图裁剪和资源复用，保留 Gouraud / Faceted 各自的消缝约束 |

### 6.1 供审阅的 Demo

| 新增样例 | 排版与观察点 |
| --- | --- |
| `RevolutionEdgesDemo` | 同母线的 `cone` 与 `revolve` 并排，切换粗细采样、自动轮廓与显式网格，局部放大锥顶。第三行对比 `revolve`、点截面 `loft`、圆脊线 `sweep` 与保留真实棱边的 `extrude` |
| `DecalVisibilityDemo` | 同一多色带孔图样分别用矢量和透明 PNG，穿过不透明红棒和两层玻璃。并排比较原色、整体 40% 与背面淡化 |
| `UnwrapVisibilityDemo` | 同一圆柱商标跨参数缝，展示三维图、完整展开和按视角展开。移动前景后重复一行，完整展开保持不变，按视角展开中的缺口随前景移动 |

建议重点复核 `Phase39ColorFunctionDemo`、`Phase3TexWrapDemo`、`Phase35WrapDemo`、`Phase39TuningDemo`、`Phase39SolidsFieldDemo`、`LuadrawSugarBoxDemo`、`LuadrawVillarceauDemo`、`Type4ClipStressDemo` 和 `FormulaBackendsDemo`。建议人工检查覆盖 MuPDF 小倍率、常用倍率与局部放大，以及 Chrome 的稳定画面。缩放中的暂态与稳定残线分别记录。

### 6.2 性能与最终检查

用同机同编译配置分别记录基线和改造后数据。覆盖无贴花、大量曲线、密集公式、多张位图、深度交错透明层与重复 UV 展开。记录冷启动、热缓存耗时、中位数、峰值内存、候选数、实际切片数、输出体积与重复图像资源数。先对比相同功能，再单列新增能力的成本。若无重叠场景仍产生大量切片、每个贴花重复遍历全场或图像资源按分片增长，必须定位原因再验收。

以下命令用于复现开发检查和示例生成。验收范围见[性能与验收记录](PRIMITIVE_REFACTOR.md#性能与验收记录)。

```sh
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
(cd haskell && cabal test)
python3 scripts/check_hygiene.py
python3 scripts/build_all_demos.py --test
```

完成标准是测试、图形审阅和文档都能从同一条规则解释结果。保留有独立几何意义的处理，例如极点法向、周期切缝、箭头退让和透明组边界。清除散落的材质阈值、通过样式推断遮挡资格的逻辑，以及不同导出端各自决定前后顺序的分支。
