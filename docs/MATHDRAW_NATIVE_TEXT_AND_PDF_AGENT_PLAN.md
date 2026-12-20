# MathDraw 原生文字、字形几何与 PDF 字体子集化实施计划

执行对象为负责 MathDraw 的 AGENT。制定日期为 2026-12-20。依据 `mathdraw-main.zip`，SHA-256 为 `f92b2e99ec501ec3a9d46f746f64b2e13b36aecfdc58a178b859a74ef6255851`。

> **修订版 2 · 已批准破坏性迁移。** 本版取代上一版保留旧签名和双 PDF 入口的设计。维护者已同意针对文字与 PDF 定向解冻，完成全仓迁移后重新冻结。下文描述目标状态，当前快照尚未实现这些变更。
>
> 从仓库根目录执行。先建立对照图，按 S0、P0、P1、Lab 和全量复验推进。同一次塑形应服务文字测量、几何运算和可检索的 PDF。每阶段都要交付代码、自动断言和实际产物。勾选项均待执行。

## 1. 交付范围与决策

第一张验收图用同一份文字生成三列。左列画基线、前进宽度和墨迹框，中列展示轮廓与孔洞，右列在独立 PDF 中保留可选择的文字。将同一面板重复放置两次，并在图中加入一个透视相机下的三维公告牌。终验再交付一张大写 `B` 内部排列小字的图，两个字腔都必须留白。

| 阶段 | 必须完成 | 完成证据 |
|---|---|---|
| S0 | 基线、字体夹具、冻结接口差异表、现有输出对照 | 工具版本、输入摘要、旧产物与可复现命令 |
| P0.1 | 字体实例、TTC、可变轴、OpenType 特性、塑形、度量和缺字诊断 | 数值测试、参考塑形结果、错误测试 |
| P0.2 | 语义文字资产、按需 Bézier 轮廓、二维与三维场景、缓存和资源生命周期 | 同一面板导出 PDF 与 SVG、几何一致性、作用域测试 |
| P0.3 | Haskell 与 Rust 调用方一次迁移，Core RPC 升版 | 旧用法到新用法的映射、全仓编译、握手与失效句柄测试 |
| P1 | 原生 PDF 字体子集、定位、Unicode 提取、资源作用域和明确的轮廓策略 | 结构检查、文本回读、视觉对照和性能报告 |
| Lab | 六类真实绘图实验 | 可运行 Haskell 作品、PDF/SVG、边界断言 |
| 收尾 | 清理旧实现，更新文档、回归、打包、重新冻结 | 命令日志、产物索引、公开符号差异、冻结记录 |

P0、P1 和 Lab 六类实验属于本次交付。阶段表示依赖顺序。不要把未通过项改写成以后考虑，也不要以只有英文示例、仅能生成轮廓或仅有字体对象作为结项依据。

### 1.1 冻结边界

- 先读 `AGENTS.md`、`docs/ARCHITECTURE.md`、`docs/PRIMITIVES.zh-CN.md`、`docs/PRIMITIVES.md`。以执行仓库的实际版本为准，先记录 HEAD、工作树状态和与本快照的差异，保留已有修改。
- `AGENTS.md` 第 8 条所要求的维护者裁定已覆盖第 1.2 节。直接实施这些破坏性更新，勿为相同决定再次请求确认。S0 先将裁定写入仓库架构记录，注明范围、旧版基线和目标版本。保留仓库长期冻结规则。范围之外的新冲突按仓库规则处理，继续独立任务。
- `assetSizePt`、`Label3D`、`StampedAsset2D`、`TexLabel`、`shipoutSvg` 和 `shipoutGlb` 的 Haskell 调用形式保持不变。保持 Plain 与 Lab 相互独立。默认样式放 Plain，段落算法和实验组合放上层。
- 普通文字无需外部进程。LaTeX、Typst 继续承担公式和复杂文档排版。系统字体族搜索、自动字体回退和完整段落双向算法由外围提供，本轮明确支持给定文件和单一方向的文字段。不要声称已支持自动混排、彩色 emoji、任意字体格式或完整 PDF 无障碍合规。
- 生产代码按职责命名，英文 ASCII 注释，函数最多 100 行、控制流嵌套最多三层，Haskell2010。具名数值容差按既有规则集中在 `geometry/tolerance.rs` 与 `MathDraw.Core.Tolerance`。不增加专用 CAS 操作，不改外部 CAS 协议，不另建字体 daemon。

### 1.2 已裁定的接口变更

| 旧设计 | 本轮目标 | 删除或禁止 |
|---|---|---|
| `TextLayoutSpec` 把路径和离散化绑在一起 | `TextSpec` 组合 `FontSpec`、`ShapingSpec`、`textSizePt` | 删除 `TextLayoutSpec`、`textFontPath`、`textFlatten` 及其别名 |
| Core `assetText spec str size col` | Core 使用 `shapeText spec str >>= assetGlyphRun col`。Plain 提供 `assetText spec col str` | Core 不再导出 `assetText`，不做多态参数兼容 |
| 创建文字时指定 `AssetFlattenSpec` | 在需要多边形的几何消费者处选择精度 | 禁止把精度挂回字体、塑形、语义资产或文字 RPC |
| `shipoutPdf path labels box` 返回 `Draw ()` | 唯一 Core 入口 `shipoutPdf path spec box` 返回 `Draw PdfReport` | 取消旧签名和上一版提议的 `shipoutPdfWith`，删除双响应分支 |
| LaTeX 标签占用独立位置参数 | `PdfSpec` 内含 `pdfTextMode` 和 `pdfTexLabels` | 不新增各种排版引擎的专用写出原语 |
| PDF 默认行为隐含在写出器 | Core 显式给策略，Plain 的 `defaultPdfSpec` 首选嵌入，`pdf` 负责日常写出 | Core 不提供默认预设，不为空对称性增加 SVG/GLB 配置 |
| Core RPC v4 | 此快照升为 v5，客户端、daemon、CLI、发行清单一致 | 不提供 v4 兼容层，不改 CAS v2 |

**一次迁移的含义**　允许按有依赖关系的提交推进。合入前移除过渡适配、废弃分支、旧教程和旧调用。历史快照与迁移说明可展示旧签名，生产代码和正常示例只使用新契约。旧项目需要纯轮廓时显式传 `PdfSpec PdfOutlines Nothing`。启用标准塑形会改变部分字宽，提交变更前后的测量与图像差异，不能靠关闭字偶距掩盖变化。

文字支持归 Rust 资产层，PDF 字体对象只出现在 `mathdraw-export`。禁止为字体重写整个几何、布局、资源管理或 PDF 写出系统。

## 2. 已核对的代码与改动落点

表中 `C` 为 `crates/mathdraw-core/src`，`D` 为 `crates/mathdraw-daemon/src`，`E` 为 `crates/mathdraw-export/src`，`H` 为 `haskell/src/MathDraw`。路径按文件与符号定位，执行前用 `rg` 复查。

| 路径和符号 | 快照行为及改动 |
|---|---|
| `C/mapping/asset.rs` 中的 `layout_plain_text_with`、`GlyphCollector`、`normalize_raw_shapes` | 固定 face 0，逐字符查表、用水平 advance 累加，缺字跳过并前进 0.4 em，字号至少 1 pt，行距 1.25 倍。改为统一塑形、按需取曲线。保留墨迹原点和排版原点的关系 |
| `C/geometry/types.rs`、`C/primitives/path2d.rs` | `Asset2D` 只有 Vector/Raster，Rust `StampedAsset2D` 只存 shapes。给文字保留独立表示，并让贴印可以携带它 |
| `C/mapping/formula.rs`、`C/mapping/asset.rs` 中的 `extract_pdf_page` | LaTeX 使用 `dvisvgm --no-fonts`，Typst 输出 SVG 并设置 `--ignore-system-fonts`，PDF 页经 `hayro_svg` 转 SVG。三路继续作为图形，不从轮廓猜回 Unicode |
| `C/operations/region2.rs`、`C/mapping/wrap.rs`、`C/primitives/markers.rs` | 需要轮廓的消费者统一请求几何视图。核对孔洞、填充规则、UV、箭头退让和高度缩放 |
| `C/mapping/raster_proj.rs` 的 `project_label_3d`、`C/scene/mod.rs` | 当前 `Label3D` 在投影时变成多边形。投影后保留有序的文字绘制项，检查普通渲染与准备场景 |
| `D/dispatch/assets.rs` 的 `text_layout`、`D/cache.rs` | 缓存键只有路径等参数，没有字体文件内容。补全字体快照、共享资源记账、逐级失效和有界淘汰 |
| `D/dispatch/scene.rs` 的 `resolve_overlay_layer`、`D/dispatch/render.rs`、`D/dispatch/raster.rs` | 当前矢量贴印克隆 shapes，栅格另走 `append_overlay_rasters`。文字不能被 Vector 模式匹配吞掉。锁定遮盖关系和透明度 |
| `D/dispatch/mapping.rs`、`D/dispatch/region2.rs`、`D/dispatch/prepared.rs` 及其子模块 | 检查贴花、区域化、场景准备、逐帧更新、度量和资源依赖。扫描所有资产分支，含早返回与过滤 |
| `D/protocol.rs`、`D/dispatch/mod.rs`、`D/dispatch/handles.rs`、`D/server.rs`、`D/scopes.rs` | 双向协议、资源租约、输入解析和响应发放必须全覆盖 |
| `H/Core.hs`、`H/Core/{Types,Ops,Encode,Wire,Scene,Session}.hs`、`H/Wire/MsgPack.hs` | 核对公开导出、路径绝对化、编码、UTF-8、句柄及作用域。新内部模块同步 `haskell/mathdraw.cabal` 的 library/test 两处 |
| `D/dispatch/export.rs`、`E/pdf/{mod,overlay,resources}.rs` | `tex_source` 只生成外部叠层。`write_vector_pdf` 目前返回字节，`PdfRenderCtx` 管理页面、Form 和透明组。新增可失败的 PDF 写出路径与字体资源 |
| `E/svg/{mod,overlay}.rs`、`E/glb.rs` | SVG 保留可移植轮廓并复用已有面板机制。检查 GLB 既有能力与限制，不扩展成三维字体导出器 |

### 2.1 迁移规模与查找方法

以下为上传快照根目录按 `rg -l` 的符号单词边界统计，计入实现、声明、测试与说明。按文件计数，同一文件可命中多行或多个符号，不能相加作为工作量。实际分支以重新扫描为准。

| 标识符 | 命中文件数 | 容易遗漏的位置 |
|---|---:|---|
| `assetText` | 44 | Core 示例 17 个文件、Plain 示例 18 个文件，旧实现和双语手册 |
| `TextLayoutSpec` | 33 | 示例自定义默认值、构造器、显式类型标注与 record update |
| `defaultTextSpec` | 30 | Core 示例中的本地定义与 Plain 的公共预设要分开迁移 |
| `shipoutPdf` | 61 | 两套 stress、`haskell/test/DualSpec.hs`、README、`packaging/template/Main.hs` |
| `layout_plain_text` 或 `layout_plain_text_with` | 6 | Rust Region2 测试、`examples/rust/src/bin/boundary_demo.rs` |
| `write_vector_pdf` | 10 | CLI 自检、导出回归、daemon 渲染测试、Rust 示例 |

```bash
rg -n '\b(TextLayoutSpec|textFlatten|textFontPath|assetText|defaultTextSpec|defaultTextLayout|fineTextLayout)\b'
rg -n '\b(shipoutPdf|shipoutPdfWith|TexLabel|ExportPdf|write_vector_pdf)\b'
rg -n '\b(TextLayout|layout_plain_text(_with)?|text_layout|RequireProtocol|CORE_RPC_VERSION)\b'
```

将实际命中点按模块和调用语义分类，保存迁移前后清单。局部别名、部分应用、跨行调用、重导出和生成模板还需依靠编译与导出表检查。扫描结果只能帮助定位。

## 3. S0 · 先固定能发现问题的基线

- [ ] 建立 `target/text-audit/before/` 与 `after/`。记录 Git/快照、Rust/Cabal/GHC、字体文件 SHA-256、face、轴、OpenType 特性、语言方向及外部检查器版本。旧产物单独保存，不能让全量脚本覆盖唯一对照。
- [ ] 记录旧版 `assetText` 的文字尺寸、墨迹框、锚点、颜色与 PDF/SVG。至少覆盖 `AV`、`To`、`AVATAR`、`Hello`、首尾空格、`OA0`、`B`、多行、空串、完全缺字和小于 1 pt 的字号。
- [ ] 固定仓库内 `crates/mathdraw-core/assets/LiberationSans-Regular.ttf`。在此快照上独立调用系统 HarfBuzz，12 pt、UPEM 2048 时，`AV` 关闭和开启 `kern` 的前进宽分别为 16.0078125 与 15.1171875 pt，`To` 为 14.00390625 与 12.673828125 pt。用作复核线索，重新测量并保存结果。不能拿 `assetSizePt` 和前进宽直接比较。
- [ ] 增加有明确测试及再分发许可的最小字体夹具。覆盖能实际形成 `ffi` 连字的字体、组合附标、阿拉伯语、中文、非 BMP 字符、两个可辨 face 的 TTC、非默认 `wght` 或 `wdth`、静态 CFF 和 TrueType 复合字形。可用有许可的原始字体和固定版本脚本生成小夹具，保留来源、许可、生成脚本和摘要。确保删减后所需表仍有效。
- [ ] 用 `hb-shape` 或独立 HarfBuzz 调用生成金标准，统一字体、轴、方向、语言、OpenType 特性、cluster 单位和缩放。库版本差异必须解释。正常 CI 可直接读取已验证的固定结果，不能依赖宿主机碰巧安装的字体。关键能力无夹具时不能把跳过算通过。
- [ ] 保存迁移前公开符号表、RPC 清单、现有多行样例与性能基线。标记各项应保持的能力和允许变化的结果。对已有错误与本轮回归分开记账。

## 4. P0 · 公共契约与内部数据流

### 4.1 Haskell 公共契约

#### Core 只导出基础操作与必要类型

下列片段列出目标类型及函数签名，并非完整模块。`GlyphRun` 与资源句柄保持不透明，`TextMetrics`、`PositionedGlyph` 和 `PdfReport` 需要公开可读字段或等价访问器。

```haskell
data FontSource = BundledFont | FontFile FilePath

data FontSpec = FontSpec
  { fontSource     :: FontSource
  , fontFaceIndex  :: Int
  , fontVariations :: [(String, Double)]
  }

data ShapingSpec = ShapingSpec
  { shapeFeatures  :: [(String, Int)]
  , shapeLanguage  :: Maybe String
  , shapeScript    :: Maybe String
  , shapeDirection :: Maybe TextDirection
  }

data TextDirection = LeftToRight | RightToLeft

data TextSpec = TextSpec
  { textFont    :: FontSpec
  , textShaping :: ShapingSpec
  , textSizePt  :: Double
  }

shapeText        :: TextSpec -> String -> Draw GlyphRun
glyphRunMetrics  :: GlyphRun -> TextMetrics
glyphRunItems    :: GlyphRun -> Draw [PositionedGlyph]
glyphRunResource :: GlyphRun -> ResourceRef

assetGlyphRun    :: Color -> GlyphRun -> Draw Asset2D
glyphOutline     :: FontSpec -> GlyphId -> Draw [PathCmd]
glyphRunOutlines :: GlyphRun -> Draw [[PathCmd]]

data PdfTextMode = PdfOutlines | PdfPreferEmbedded | PdfRequireEmbedded

data PdfSpec = PdfSpec
  { pdfTextMode  :: PdfTextMode
  , pdfTexLabels :: Maybe [TexLabel]
  }

shipoutPdf :: FilePath -> PdfSpec -> Box2D -> Draw PdfReport
```

- `GlyphRun` 为不透明的不可变句柄。创建响应附带度量，`glyphRunMetrics` 在本地读取。大数组只在明确请求时传输。`glyphRunItems` 至少给出 GID、源串区间、二维 advance/offset、实际原点。需要逐字形几何的 Lab 调用一次批量接口，禁止按字形反复走 socket。
- `glyphOutline` 针对指定实例和任意合法 GID，返回基线原点、Y 向上、1 em 归一单位的原生曲线。允许直接访问没有 Unicode 映射的字形。`glyphRunOutlines` 以该 run 的原始字体快照返回已定位的 pt 路径，顺序与 items 一致，空格保留空列表。禁止二次加 offset 或按路径重开已变化的文件。
- `TextMetrics` 至少包含有符号二维 advance、`Maybe` 墨迹框、ascent、descent、line gap 和首行基线原点。统一使用 PostScript pt，1 pt = 1/72 英寸。约定相对基线 ascent 为正、descent 为非正，行距建议值为 `ascent - descent + lineGap`。记录实际字体表来源和回退顺序。
- `shapeText` 接受单行、单字体、单书写系统与单方向的文字段。显式字段优先，省略字段才推断。换行与制表符返回可定位错误，由上层拆分处理。字号为有限正值，按实值计算，禁止沿用 1 pt 下限。混合方向段落由上层分段并重排。
- `assetGlyphRun col run` 复用定位结果，只赋予颜色和资产身份。同一 run 可创建不同颜色的资产。精度、画布和输出策略均不进入此操作。
- `PdfReport` 是纯值，释放面板后仍可读取。至少提供实际嵌入实例及子集数、各实例的 GID 数与字节数、原生文字与轮廓输出统计、降级位置与原因、外部叠层写出状态。严格模式错误通过 `DrawError` 返回。`Nothing` 不生成叠层，`Just []` 保留请求空叠层的语义。
- 空串和纯空格有可用度量，墨迹框为 `Nothing`。纯空格的前进宽度保留。复核旧资产正尺寸占位约定，空墨迹禁止生成虚假矩形、制造除零或把占位宽度当作排版宽度。无墨迹几何视图为空。

#### Plain 只提供日常组合与默认值

`H/Plain.hs` 现有 `module MathDraw.Core` 重导出。先删除 Core 中的旧符号，再显式导出下列组合，避免同名遮蔽。以下为目标写法。本计划在 Plain 中选用 10 pt 作为便捷预设的起点，用户可做 record update。字体特性空列表沿用塑形器标准行为。

```haskell
defaultTextSpec :: TextSpec
defaultTextSpec =
  TextSpec (FontSpec BundledFont 0 [])
           (ShapingSpec [] Nothing Nothing Nothing)
           10

assetText :: TextSpec -> Color -> String -> Draw Asset2D
assetText spec col str = shapeText spec str >>= assetGlyphRun col

defaultPdfSpec :: PdfSpec
defaultPdfSpec = PdfSpec PdfPreferEmbedded Nothing

pdf :: FilePath -> Box2D -> Draw ()
pdf path box = do
  _ <- shipoutPdf path defaultPdfSpec box
  pure ()
```

`pdf` 显式丢弃成功报告，所有失败继续通过 `Draw` 传播。出版验收、降级检查和严格输出直接使用 `shipoutPdf`，不要在这些调用点丢弃报告。让同一套 Core 支持以下两种典型场景。

```haskell
-- Plain
label <- assetText (defaultTextSpec { textSizePt = 12 }) black "AV"
figure |> pdf "figure.pdf"
```

```haskell
-- Core
run <- shapeText spec "AV"
let metrics = glyphRunMetrics run
inkA <- assetGlyphRun red run
inkB <- assetGlyphRun blue run
report <- shipoutPdf "figure.pdf" (PdfSpec PdfRequireEmbedded Nothing) figure
```

以上为独立调用片段，第 4.5 节给出集成测试所需的绘图函数。Plain 实现须检查临时 run 的作用域。用例在长会话中独立构造大量资产时，可在组合内部使用 `withScope (TransferToParent (\a -> [assetResource a]))` 只交接资产，或使用已有批次作用域。计入额外请求，验证不会造成根作用域长期固定无用 run。

#### 多行迁移必须保留能力

1. 显式区分单段塑形与多行放置。Plain 或用户代码按行拆分 LF、CRLF，保留内部空行和末尾空行，用独立的基线 y 坐标定位各行。若需复刻旧行距，可在上层指定 `1.25 × textSizePt`。至少提供一个可运行的多行示例与自动测试。
2. 每个非空行复用 `shapeText` 和 `assetGlyphRun`。按相同基线参考点加上每行墨迹框最小坐标，再构造 `StampedAsset2D`。空行推进基线但不绘制。不能用各行墨迹高度简单 `vcat` 代替行距。普通多行标签仍应能在 PDF 中逐行提取。
3. 原调用确需整体几何时，先将各行 `glyphRunOutlines` 按各自基线平移，再按几何需要组合路径或区域。记录这一转换已经消耗文字语义。三维公告牌可共用同一锚点、逐行施加 `labelOffsetPt`。不要为保留旧函数的多行特例增加第二套塑形器。

### 4.2 P0.1 · FontInstance 与字形塑形

建议在 `C/mapping/` 下按需要拆分字体实例、塑形、曲线和资产转换模块。现有 `asset.rs` 只保留入口与共享资产职责。布局不依赖 PDF 写出器。

1. 在 workspace 和消费者 crate 显式声明 `rustybuzz`。快照中 `usvg` 已传递依赖 `rustybuzz 0.20.1` 与 `ttf-parser 0.25.1`。优先复用兼容版本，核对 feature 与锁文件，检查重复依赖。字体子集库只由导出 crate 使用。
2. 从内置字节或已绝对化的文件读入不可变快照。检查文件长度上限，使用同一份字节计算内容摘要并解析。以 `Arc<[u8]>` 加 face index、规范化轴坐标保存实例。按需构造借用字节的 face，避免自引用、泄漏或把文件路径当永久身份。
3. 验证集合索引，非集合只接受 0。轴标签使用四字节 OpenType tag，检查重复、未知轴、非有限值和范围。建议越界报错，省略轴按字体默认值补齐。规范顺序只用于无顺序语义的键。明确设计坐标与规格化坐标的转换责任，避免两次应用轴映射。
4. 同一实例贯穿 shaping、轮廓、度量、子集化。轴覆盖要同时作用于定位和字形几何。字体大小、颜色、位置、面板缩放不拆分 PDF 字体实例。若引入自动光学尺寸，先把实际 `opsz` 固化为实例的一部分。
5. 用原始 UTF-8 文本构造 Unicode buffer。设置文字方向、script 和语言，解析整段 Feature tag 与数值，保留字体支持的标准默认特性，允许 `kern=0`、`liga=0` 等覆盖。禁止在塑形后额外应用传统 kern 表。校验每个请求，拒绝负值转无符号、非法 tag、NaN 和无穷。
6. 读取塑形返回的 infos 与 positions，按返回绘制顺序处理。令 `s = fontSizePt / unitsPerEm`，初始 pen 为基线原点。每个字形原点为 `pen + s × offset`，随后 `pen += s × advance`，保留两个分量。直接使用返回的 GID。不能按字符重新查字，也不能自行倒转 RTL 输出。
7. cluster 统一以原始 UTF-8 字节偏移表达。由有序的不同起点和文本字节长度构造半开区间，再映回视觉序列。验证边界合法。一个 cluster 可以含多个码点或多个 glyph，视觉顺序可能递减。Haskell 禁止用该字节偏移直接 `take/drop` 一个 `String`。在客户端提供安全换算或直接返回源段。
8. 以字体实例下的字形边界和定位求墨迹并集。需要精确墨迹时计算二次与三次曲线的区间内极值，不把控制点包围框当精确外框。可缓存解析边界，度量不应强制生成整套离散多边形。出墨边界和前进宽度分别存储。
9. 处理缺字时依据塑形结果和源段定位，区分缺字、合法空白、默认忽略字符、无轮廓与不支持的图形字体。新接口遇到真实缺字时返回带源段位置的错误，禁止继续静默跳过加固定 0.4 em。对缺字策略变化单列迁移记录。

**验收**　切换 `kern` 只按参考结果改变位置，`liga` 在有连字的夹具中改变 GID 数和映射，组合符能正确定位，阿拉伯语有上下文形和 RTL 顺序，TTC 两个 face 结果不同，轴端点与中间值都能复核。缺字、非法参数和坏字体不会使服务退出。

### 4.3 P0.2 · 语义资产与统一几何视图

将 `Asset2D` 扩展为 Vector、Raster 和 Text。Text 持有共享的定位 run、颜色、墨迹框和局部基线。也可以采用等价内部表示，只要每个消费者都能访问原始语义或显式请求几何。禁止创建第二套按路径或句柄反查文本的全局侧表。

- [ ] 用 `ttf-parser::OutlineBuilder` 一次性实现 `MoveTo / LineTo / QuadTo / CubicTo / ClosePath`。保留复合轮廓、方向和闭合关系。缓存单位 em 的曲线路径。每次消费只做一次尺度和原点变换。
- [ ] 建立唯一的文字到几何转换入口。原生 PDF 文字不经三角化或离散化。SVG 和强制轮廓 PDF 优先输出曲线，PDF 二次曲线按精确等价方式转三次。只有 Region、贴花、标记等多边形消费者才执行离散化。不同精度的几何结果分开缓存。
- [ ] 统一几何精度来源。保留 `regionFromAsset h asset` 的公开签名。现有消费者若有离散设置就将其传给共享的曲线离散化函数，否则采用一份集中命名、文档化且有回归测试的内部几何精度策略。其参数和单位进入派生缓存键。不要把 `wrapSubdivMax` 直接当作字体曲线步数。
- [ ] 需要精确控制精度时，调用 `glyphRunOutlines` 后在上层按字形调用 `regionFromPath FillNonZero flatten cmds`，再以 `RegionUnion` 合并。按需把基线坐标换成左下角或世界单位。比较粗细两档所得面积、轮廓点数和孔洞，确认 run 度量、原生 PDF 定位和子集数都没有变化。保留其他几何接口使用的 `AssetFlattenSpec`。
- [ ] 逐字形按字体轮廓的非零绕数解释填充。重叠部件先正则化，保留字腔。不同字形做区域占用时按并集合并，绘制时按原有顺序和透明度语义输出。不要对整串轮廓一律套全局奇偶规则。验证 `B`、`O`、`8`、附标和重叠笔画。
- [ ] `regionFromAsset h` 的 `h` 是目标世界高度。沿用现有左下角原点和等比换算，宽度为 `h × widthPt / heightPt`，仅处理有效非空框。`glyphRunOutlines` 的原点是基线，比较两条路径时先统一坐标。不要把 `h` 当容差。
- [ ] 同步处理 `Asset2D` 的序列化派生、Debug、Clone 和缓存估算。不要让运行时字体对象、惰性缓存或原始字体文件随每个场景被序列化。稳定身份使用内容键。检查嵌套 serde 约束，不能为通过编译而跳过影响图形结果的字段。

#### 放置变换只计算一次

设墨迹框左下角为 `(xmin, ymin)`，尺寸为 `(w, h)`，目标贴印矩形为 `(x, y, W, H)`。对 run 局部 pt 坐标 `(u, v)`，使用以下定义。

```text
sx = W / w
sy = H / h
X  = x + sx * (u - xmin)
Y  = y + sy * (v - ymin)
```

仅在墨迹框有效时使用。二维贴印放在目标矩形，三维公告牌的 `(x,y)` 来自 `project(labelAnchor) + labelOffsetPt`。多行的基线偏移先在本地合成。面板平移、SVG 的 Y 轴翻转各由既有后端完成一次。PDF 原生文字、曲线、离散多边形共享这份变换。测试负 bearing、下伸部、重音、非等比缩放和跨面板平移。

#### 场景和生命周期

- [ ] Rust `StampedAsset2D` 的内容改为能承载矢量或定位文字的有序绘制项。`resolve_overlay_layer` 只施加颜色覆盖和放置。复用现有栅格分支，不把文字另放在所有叠层之上。用交错文字与图形对照验证旧有画序。`Nothing`、空 clip、带孔 clip、透明和剪裁后局部可见都要测试。
- [ ] `project_label_3d` 对文字保留投影后的文字项，对其他资产沿用原路径。若改变 `RenderedScene2D.labels`，采用有序枚举或等价方案，避免两组贴印相互穿插时重排。同步 PDF、SVG、测量、缓存、准备场景及按帧渲染。非线性 `wrapOnto` 明确消费几何。
- [ ] 在 daemon 使用现有缓存与租约。字体键为内容摘要、face、实际轴。run 键再含源文本、方向、语言、script、Features、字号及影响结果的设置。几何键另含离散精度等。颜色进入绘制资产键。不得把不同颜色或字号的文字资产缓存误当成不同字体子集。
- [ ] 同路径替换字体后新请求必须命中新内容，旧 run 和旧 panel 继续使用旧快照。导出时不重新打开路径。缓存依赖采用不可变共享引用或等价的现有机制。父层只接收 panel 时仍可独立导出。检查 `estimate_asset_bytes`、panel、prepared 的深层内存与跨对象共享计费。
- [ ] 延迟生成的曲线和多边形须受 LRU 预算控制。推荐单独的有界派生缓存，避免首次估算后在对象内无限增长。以小缓存重复渲染 1,000 帧，每帧 `withScope ReleaseAll`，分别测试固定文字和变化文字。记录 pin、估算字节、缓存命中及 RSS，验证释放后 pin 回到基线、无随帧数增长的永久引用。

### 4.4 P0.3 · RPC、资源和发行同步

移除旧 `TextLayout` 请求、解码、分派和按路径缓存。Core 以显式 run 路径统一测量、重用和几何消费。保持路径相对于 Haskell 客户端工作目录解析的行为，`FontFile` 在客户端转为绝对路径。以下为建议 wire 名，字段语义必须一致。

| 建议请求 | 必需参数 | 响应与验证点 |
|---|---|---|
| `ShapeText` | text_spec（font、shaping、size_pt）、text | 新租约及 metrics，原始文本和字体快照留在 daemon |
| `GetGlyphRunItems` | run | 按视觉顺序返回 GID、cluster 区间、原点与定位 |
| `BuildGlyphRunAsset` | color、run | 既有 `AssetInfo`，不传精度，不做无用离散化 |
| `GetGlyphOutline` / `GetRunOutlines` | 字体实例与 GID，或 run | 原生路径，明确单位和空轮廓，超限返回错误 |
| `ExportPdf` | path、pdf_spec（text_mode、tex_labels）、diagram | 所有模式成功均返回 `PdfReport`，失败走结构化错误。缺少策略字段不得假设旧默认行为 |

- [ ] 接入 `CachedPayload`、op cache、`PinStack`。`dispatch/handles.rs` 同时覆盖 request 和 response。租约与资源内部标识必须分离。`glyphRunResource` 对应 `TransferToParent`，转移只到直接父层。跨会话、已释放、类型错误的句柄全部拒绝。即使命中同一缓存也不能复活过期句柄。
- [ ] 验证三种转移。只转移 run 后能构造新资产。只转移 asset 后能渲染。只转移 `boxResources` 后能写 PDF/SVG。覆盖两层嵌套、失败退出、断线、并发或连续独立会话、共享字体不同轴。
- [ ] 既有单个请求上限为 256 MiB。单独设置并记录字体字节、输入字节、glyph 数、曲线命令、输出帧、子集大小等预算，分配前做有界检查和溢出检查。不得静默截断。大结果可按 cluster 安全分批，批量上限与错误语义要测试。
- [ ] 为非法 face、轴、Feature、字体解析、缺字、无效 GID、不可用轮廓、资源超限、字体策略和 PDF 写出失败建立可识别错误。复用已有 `EngineError`、`DrawError` 与 `INVALID_HANDLE`。诊断含操作、字体实例短 ID 和输入区间，避免回显全文或原始字节。
- [ ] 该快照实际是 Core RPC v4。本次整体升级至 v5。若执行分支已占用该版本，统一选取该分支的下一未用版本并记录原因。不能仅靠 serde 默认值使不支持新请求的旧 daemon 握手成功。改动 `D/protocol.rs`、`D/bin/mathdraw/main.rs`、`H/Core/Session.hs`、`scripts/test_release.py` 中的版本，检查 `D/bin/mathdraw/runtime.rs`、`scripts/package_release.py`、CLI 输出与生成的 manifest。修正 `haskell/mathdraw.cabal` 中旧的 v3 描述。外部 CAS 仍为 JSON Lines v2。
- [ ] 正反两种握手、CLI 和安装后的真实调用均要复验。验证 Haskell 含非 ASCII 路径、中文、组合符和非 BMP 字符的往返。客户端和 daemon 都要拒绝非法参数，不能依赖单边构造器。

#### 先测量，再决定是否融合 RPC

- [ ] 用同一字体、文本、场景、作用域和缓存状态，对比旧快照、显式两步、一次塑形多色复用。分别记录冷启动和热缓存、单个标签和 1,000 个标签的往返次数、端到端时间、P95 与 pin 数。将建 run、构造资产、scope 管理和导出分开计时。
- [ ] 若性能剖析证明往返是主要瓶颈，可在 Haskell 客户端内部和 daemon 融合 Plain 单段直出请求。内部请求直接调用相同的字体解析、塑形与资产构造函数，不对外暴露临时 run 租约。显式 `shapeText` 必须仍能独立测量与复用。若收益不明显，保留组合实现并附数据。
- [ ] 对比同输入的度量、轮廓、颜色、错误类型、资源释放与 PDF 回读。无论是否融合，均不得恢复旧 `TextLayout`、第二套字符循环或 Core 的 `assetText`。

#### 全仓迁移顺序

1. 先在 Rust 完成共享塑形、测量和几何路径。迁移 `C/lib.rs` 导出、`C/primitives/region.rs`、`crates/mathdraw-core/tests/region2.rs` 和 `examples/rust/src/bin/boundary_demo.rs`。删除旧逐字符实现，保留有价值的孔洞断言。
2. 同批修改 Haskell 类型、导出表、RPC 编解码、daemon 分派与版本。`MathDraw.Core` 示例直接构造 `TextSpec`，`MathDraw.Plain` 示例使用默认值或 record update。禁止为了缩小 diff 让 Core 示例导入 Plain，也不要在每个文件复制原有四参数包装器。
3. 对 `assetText old str n col`，将 `Nothing` 字体路径映射到 `BundledFont`、`Just fp` 映射到 `FontFile fp`，原默认 face 取 0。把 `n` 放进 `textSizePt`，颜色留给 `assetGlyphRun`。逐处判断旧 `textFlatten` 是否用于模板几何，精度敏感的调用按第 4.3 节迁移。
4. 将 `shipoutPdf path Nothing page` 的轮廓基准改为 `shipoutPdf path (PdfSpec PdfOutlines Nothing) page`，日常 Plain 示例可用 `page |> pdf path`。带标签时迁移为 `PdfSpec mode (Just labels)`，不能丢弃旧 `.pdf_tex` 内容。若后续仍需 `Draw ()`，显式消费报告，例如 `void (shipoutPdf path spec page)` 并导入 `Control.Monad (void)`。验收代码必须检查报告。
5. 重点修复 `examples/{core,plain}/stress/Main.hs` 中的部分应用。原 `writePanel _ path = shipoutPdf path Nothing` 需按原签名改成 `writePanel _ path box = void (shipoutPdf path (PdfSpec PdfOutlines Nothing) box)`。迁移 `04-publication.pdf` 的 `Just labels`，保持外部编译对照。核对 `haskell/test/DualSpec.hs`、`packaging/template/Main.hs`、README 和 Lab Runner。
6. 改造 Rust 写出器及全部调用者，更新 `D/bin/mathdraw/checks.rs`、`D/dispatch/render.rs` 中的测试、`crates/mathdraw-export/tests/export_regression.rs` 与 `examples/rust/`。旧图形回归显式选轮廓，新测试同时跑三种策略。按第 7 节验证安装后的模板，不能只验证仓库工作目录。

### 4.5 第一条端到端用例

以下为目标用例，按本次裁定的签名编写，当前快照不能直接编译。把它加入集成测试并按最终接口更新。先跑通显式轮廓与 SVG 输出，P1 完成后加入严格嵌入断言。例中只向父作用域移交盒子，专门检测字体与 run 的生存期。

```haskell
import qualified MathDraw.Core as C

textProof :: FilePath -> C.Draw C.PdfReport
textProof dir = C.withScope C.ReleaseAll $ do
  panel <- C.withScope (C.TransferToParent C.boxResources) $ do
    let font = C.FontSpec C.BundledFont 0 []
        shaping = C.ShapingSpec [("kern", 1), ("liga", 1)]
                    (Just "en") (Just "Latn") (Just C.LeftToRight)
        spec = C.TextSpec font shaping 12
    run <- C.shapeText spec "AV To Office"
    ink <- C.assetGlyphRun (C.Color 0 0 0 1) run
    let (w, h) = C.assetSizePt ink
        item = C.StampedAsset2D 8 8 w h ink Nothing
    C.renderOverlay (C.Viewport (w + 16) (h + 16))
      (C.Overlay2DLayer Nothing [] [item])
  let sheet = C.hcat [panel, panel]
  C.shipoutSvg (dir ++ "/outlines.svg") sheet
  _ <- C.shipoutPdf (dir ++ "/outlines.pdf")
         (C.PdfSpec C.PdfOutlines Nothing) sheet
  C.shipoutPdf (dir ++ "/native.pdf")
    (C.PdfSpec C.PdfRequireEmbedded Nothing) sheet
```

断言两处文字都可见，提取两次 `AV To Office`，报告中只有一个字体实例，两个面板共享同一 Form，保存后所有临时租约释放。另用已验证的连字字体测试 `ffi`，不能依赖内置字体必然合字。再用同一个 panel 颠倒 SVG 与 PDF 的导出顺序，避免先取轮廓破坏语义缓存。 同时在测试驱动中单独校验轮廓报告的嵌入数为零。再用 `PdfPreferEmbedded` 配置执行一次，验证可嵌入夹具不会无故回退。

## 5. P1 · 可独立发布的原生文字 PDF

### 5.1 输出策略

| 策略 | 可嵌入的普通文字 | 无法嵌入 | 已显式转为几何的内容 |
|---|---|---|---|
| `PdfOutlines` | 以轮廓绘制 | 不尝试字体嵌入，遵守允许的使用范围 | 保持原绘制 |
| `PdfPreferEmbedded` | 嵌入子集，并输出文本 | 仅在允许轮廓输出时回退并返回原因，否则失败 | 保持原绘制 |
| `PdfRequireEmbedded` | 嵌入子集，并输出文本 | 任一应嵌入的非空语义文字不满足条件就失败 | 仍为几何，报告范围和计数 |

严格模式覆盖正常二维文字贴印和可见的平面 `Label3D`。已经进入 Region 布尔、挤出、非线性 UV 变形、手工路径、公式 SVG、导入 PDF 页的图形没有可恢复的原文。不要虚构文字、以 OCR 补字、在轮廓下偷偷叠不可见文字，或把 `.pdf_tex` 中的标签算作内嵌成功。若调用者要验证独立 PDF，使用 `Nothing` 关闭外部标签并要求报告中实际嵌入数量大于零。

### 5.2 先预检，再生成字体资源，最后写页面

1. **预检**。从 `collect_layout_panels` 得到本次文档的面板。沿最终绘制项遍历，尊重空裁剪、可见性、重复面板和实际的绘制方式。确定每个文字项的模式并产出报告。收集与写出必须复用同一决策，避免收集了字体却没有绘制文字。
2. **字体使用限制**。解析所选 face 的 OS/2 `fsType`，按表版本处理。区分 Restricted、Preview & Print、Editable、Installable、No Subsetting 和 Bitmap Only。限制信息有冲突、不能满足或未能判定时按明确策略保守处理并诊断。禁止子集化就不能调用子集器，禁止自动改为打包完整字体。不得借轮廓回退规避限制。记录夹具的许可与可用输出方式，测试用模拟标志或自制夹具。
3. **实例合并**。按字体快照、TTC 索引和规范化轴聚合实际 GID 集合，按文档去重，遍历顺序和分配顺序确定。覆盖复合字形依赖和保留的 `.notdef`。按塑形后的 GID 收集，不按 Unicode 字符重新推导。一个字体实例跨颜色、字号、标签、面板复用。一次 shipout 的收集状态不能泄漏到下次。
4. **创建子集**。保留 `pdf-writer`，先用独立小样验证 `subsetter` 与当前工具链。测试静态 TrueType、静态 CFF、集合中非零 face、可变 TrueType 非默认实例。对变量用与塑形相同的设计坐标生成静态实例，检测得到的轮廓类型与宽度。只有实际验证的类型才声明支持。CFF2、彩色与纯位图字体没有通过验证时报告具体限制。
5. **编码映射**。建立文档内的原 GID → 子集 GID → CID 与 PDF 字符码 → CID 的显式关系。采用 `subsetter` 时核对其重映射契约。可使用 Identity-H 及双字节 CID 的前提是映射成立。TrueType 与 CFF 写入相符的后代字体、字形流和描述符，避免对 CFF 照搬 TrueType 的 `CIDToGIDMap`。分配稳定的六位大写字母子集前缀及一致的字体名，处理重名、空集、编码空间上限。
6. **字宽和定位**。生成 Type 0、CIDFont、FontDescriptor、FontFile2 或匹配实际格式的 FontFile3、宽度和 ToUnicode 等对象。宽度按实际字体实例换算至千分 em。`W` 使用字形固有宽度，字偶调整和附标 offset 由文本定位表达，防止把同一对 kern 计入两次。先用绝对定位 `Tm` 配合 `Tj` 做正确性参考，再把可合并的连续横排内容写成 `TJ`。保持单词可提取，带纵向偏移的 glyph 须单独定位。非等比缩放、基线、大小、颜色、alpha 和外层 CTM 各应用一次。
7. **Unicode 映射**。`ToUnicode` 从实际 PDF 字符码映射到原始 Unicode 序列，目标使用正确的 UTF-16BE，支持代理对和多码点连字。一个 `ffi` 连字复制为原输入的三个字符。禁止认为一个 GID 永远对应一个字符串。同 GID 多种源串、一个 cluster 多 glyph、视觉重排时，按需使用独立字符码或带 `ActualText` 的 Span，按逻辑原文一次覆盖完整 cluster 或 run，避免重复提取。RTL 按逻辑顺序断言，保留组合序列，不做未声明的归一化。
8. **资源作用域**。扩展 `E/pdf/resources.rs` 中 `PdfRenderCtx` 的资源分配。页面直接引用的字体写入页面 `/Resources/Font`。`panel_form`、嵌套透明组等每个实际执行 `Tf` 的 Form 都要能解析自己的字体名。共享间接对象，禁止把字体字节复制到每个 Form。维护现有图像、ExtGState、shading 和组隔离行为。
9. **写出与失败**。在 `E/pdf/mod.rs`、`overlay.rs` 的原画序位置写 `BT/ET`，确保图形状态和文字状态成对恢复。将 `write_vector_pdf` 统一改为显式接收文字模式并返回可失败的字节与报告结果，例如 `Result<(Vec<u8>, PdfReport), PdfError>`。daemon 负责路径和叠层状态，导出器只处理 PDF 内容。迁移所有调用方并移除旧的无报告入口。严格模式先完成预检和编码再发布文件。使用同目录临时文件和重命名，失败清理临时文件，旧产物不得被空文件覆盖。若同时要求 `.pdf_tex`，预先验证标签，防止本次失败留下新旧错配，报告写出状态。
10. **降级可观测**。按实例或出现位置记录模式、GID 数、子集字节数和原因。严格模式不得先把要求嵌入的文字转换为路径再判定没有文字。为每个失败分支构造正反例，不允许 panic、悄悄丢字或通过外部 TeX 规避测试。

### 5.3 PDF 验收必须同时看结构、文字和画面

新增 `scripts/check_text_exports.py` 或等价的可复跑测试入口。检查器依赖单独声明，记录固定版本。实际注册在开发验收流程中。以下为产物生成后的人工复核命令示例，文件名按第 7 节约定。

```bash
out=target/text-audit/after
qpdf --check "$out/native.pdf"
pdffonts "$out/native.pdf"
pdftotext -enc UTF-8 -raw "$out/native.pdf" "$out/native.raw.txt"
pdftotext -enc UTF-8 "$out/native.pdf" "$out/native.txt"
pdffonts "$out/outlines.pdf"
pdftoppm -r 300 -png -singlefile "$out/native.pdf" "$out/native"
pdftoppm -r 300 -png -singlefile "$out/outlines.pdf" "$out/outlines"
```

- [ ] 用 PDF 对象解析器递归检查页面及 Form 的实际资源引用、解压的内容流和字体流。检查实际执行的文字操作符、嵌入对象、CID 和宽度范围。`pdffonts` 对正常嵌入夹具应显示 `emb/sub/uni` 为 yes。再比对原字体与子集的字形覆盖，子集名称本身不能证明已经裁减。
- [ ] 用只有原生文字的独立夹具比对逻辑文本，另测 `ffi`、原始 `ﬃ`、组合附标、非 BMP、中文和 RTL。逐项检查错位、重复、丢失和顺序。跨阅读器差异用另一独立提取器复核，保留原始输出。只允许显式列明的换行、分页控制处理，不能过滤失败字符。
- [ ] 轮廓对照只含文字路径，不应出现相应字体对象或额外文本层。另测导入 PDF、LaTeX 与 Typst 资产仍走原图形路径，外部 `TexLabel` 保持可单独编译。
- [ ] 固定视口和分辨率比较原生 PDF、轮廓 PDF、轮廓 SVG。锚点、基线和变换用几何数值断言，渲染图另做差异报告。建议初始位置阈值 0.01 pt，先在固定夹具上验证适用性并集中命名。光栅器 hinting 和抗锯齿差异单列，不要求像素逐点相同。
- [ ] 解析重复面板 Form，验证同实例只有一个共享字体子集，两个轴实例各自有资源。检查视口剪裁、带孔剪裁、透明组和颜色覆盖。给严格模式提供一个受限字体，断言失败后之前存在的 PDF 摘要不变。

## 6. Lab · 以真实作品检验接口是否够用

快照没有 `lab/`。执行时已有 Lab 则接入现有 Runner 和证据目录。尚未落地时在 `lab/` 自建最小独立 Cabal 项目引用 `../haskell`，单独运行作品和测试，不改变根项目包清单。沿用 `figure :: Figure` 与 `Draw Box2D`，由 Runner 负责会话及写出。实验仅使用公开 Core，禁止导入 Plain、隐藏模块或直接发 RPC。每图交付源文件、PDF、SVG、测量结果和复现命令。 如果已有 Lab 任务书仍使用旧 `assetText` 或旧 `shipoutPdf`，仅针对本轮变更按本文迁移。Lab 的 Runner 自行显式构造 `PdfSpec` 并接收报告。

| 作品 | 实现路径 | 自动验收 |
|---|---|---|
| `TextOnPath` | 路径建立弧长表。按塑形后的累计 advance 在弧长上定位，按切向旋转，同一 cluster 的附标随主体变换 | 检查零长段、路径不足、方向反转，附标不能被拆散 |
| `TextInRegion` | 从 `Region2` 取得外环、孔洞与多岛。按完整行带求可用区间，按自然前进宽度放置词或短句，最后检查真实墨迹 | `B` 的两个孔均为空，所有已放置墨迹在容器内，溢出文本可追踪 |
| `GlyphPacking` | 固定种子生成候选。包围盒做初筛，精确冲突用 `regionBool` 的差集和交集验证，必要时对候选建立空间索引 | 不越界、不互相覆盖，报告尝试次数、占用率及未放置项 |
| `Parshape` | 将每行的可用区间表示为有序列表，允许同一高度多段。以词或允许断行的 cluster 为候选，确定断点后重新塑形最终片段 | 原文字序完整，无断开连字、组合符或跨孔排字。极窄行可跳过且循环一定终止 |
| `TypographyEffects` | 同一字体切换字重、宽度、连字和字偶距。显示基线、advance、墨迹框、原生轮廓及局部放大 | 只改颜色不重塑形，改变轴后几何与度量符合夹具，显示各实例缓存命中 |
| `GlyphExtrusionAndWarp` | `regionFromAsset` 后用 `meshRegion (Just extrudeSpec)` 挤出，另用 `wrapOnto` 映射到柱面或参数曲面 | 孔洞贯通，字形朝向正确，曲面无重复翻转，非线性部分按几何输出 |

**异形排版算法要求**

1. 对容器按行带上下边和内部顶点高度切分。考虑边界在整个带内的变化，使用保守区间或用矩形差集再次验证。仅采样基线或上下两条线都会漏掉中间穿过的字腔。
2. 放置时用 advance 估算可容纳内容，保留词间空格。用墨迹框及真实轮廓检查负 bearing、下伸部和附标。用 `candidate \ container` 是否为空验证包含，用正面积交集验证冲突，边界接触政策写清楚。离散化误差和间距预算分开记录。
3. 根据阅读顺序处理多岛和孔洞。遇到下一段放不下就换段或换行，行数与重试有界，余文原样返回。只要求支持已声明的文字分段，复杂段落断行可使用外围成熟库。
4. 对同一张 `B` 输出三个小图，分别做视觉裁剪、真实布尔交集和完整小字排入。前两种允许截断图案，最后一种禁止截断。只有保持文字资产贴印的普通平面文字有资格要求 PDF 嵌入。这样可以直接检查几何和文字两条路径的分工。

## 7. 自动回归、性能与交付物

### 7.1 最小测试矩阵

| 编号 | 输入或操作 | 必须满足 |
|---|---|---|
| T01 | `AV`、`To`、`AVATAR`，切换 kern | GID、二维位置和 advance 与金标准一致，未发生二次 kerning |
| T02 | `office`、`ffi`、`ﬃ`、组合符 | 开关有效，同形异文可还原，不重复附标 |
| T03 | 空串、纯空格、前后空格、空行、结尾换行、低字号 | 墨迹与 advance 分开，小于 1 pt 不被抬高，Core 拒绝换行，Plain 多行基线与空行正确 |
| T04 | 中文、RTL、非 BMP、UTF-8 路径 | cluster 边界合法，文字方向和源串可回读 |
| T05 | TTC face 0/1、非法索引、未知轴、不同轴实例 | 解析和嵌入一致，错误可诊断，缓存不串用 |
| T06 | 原生二次和三次曲线、复合 glyph、孔洞、非编码 GID | 路径闭合、方向与面积正确，空白 glyph 不生造路径 |
| T07 | 同一路径更换字体，旧面板继续写出 | 新旧结果分别绑定正确快照，不依赖导出时的磁盘状态 |
| T08 | 内外 scope、分开转移 run/asset/box、LRU 压力 | 租约不复活，父层仍可写出，缓存可回收 |
| T09 | 普通与 prepared 场景、二维贴印、三维公告牌、非等比缩放 | 投影锚点与颜色一致，PDF/SVG 画序一致 |
| T10 | 交错文字、路径、栅格、裁剪、透明组、重复 panel | 无少画、重复或错误覆盖，所有 Form 引用可解析 |
| T11 | TrueType、CFF、TTC、可变实例 PDF | 子集覆盖与 GID 映射真实有效，可搜索、复制，嵌入无外部依赖 |
| T12 | 禁止嵌入、禁止子集、受限输出、失败注入 | 三种模式行为符合策略表，错误可定位，无残缺产物 |
| T13 | 原有公式、导入 PDF、迁移后的 Core/Plain 样例、`.pdf_tex` | 新签名下叠层位置与编译流程正确，`Nothing` 与 `Just []` 可区分 |
| T14 | 超长输入、截断字体、非法数值、错误句柄、版本错配 | 有界失败，后续同会话正常请求仍可执行或按协议安全断开 |
| T15 | 六类 Lab 作品、1,000 帧缓存压力 | 作品可复跑，约束断言通过，未出现跨帧永久保留 |
| T16 | Haskell 公开符号、示例、安装后模板、RPC v4/v5 | 新入口可用，旧类型和旧签名负向编译应失败，版本不匹配在握手时拒绝 |
| T17 | 单段直接构造、同一 run 多色复用、可选内部融合 | 无二次塑形，语义一致且无额外长期租约，性能选择有数据 |
| T18 | 两档离散精度与独立原生 PDF | 几何精度可控，塑形、精确曲线和 PDF 字体身份不受影响 |

新增测试要挂到真实测试入口。Haskell 快照的 test-suite 入口为 `haskell/test/DualSpec.hs`，如拆出新测试模块，确认测试主程序会调用它。daemon 端同时覆盖直接调用和真实 socket 请求。Rust 单元测试不能替代安装包端到端验证。

### 7.2 性能对照

- 取相同文本、字体、轴、位置和视口，分别测少量标签、1,000 个重复数字标签、1,000 个不同短词、大字库少量中文、重复面板及连续帧。记录旧版、统一塑形后轮廓模式、原生子集模式三组数据。
- 冷启动与热缓存分开。热测建议预热 5 次后至少 30 次，记录中位数和 P95。另记读取字体、塑形、轮廓生成、子集生成、写出耗时、峰值 RSS、缓存字节、RPC 次数、文件字节与字体实例数。
- 一次创建并重复放置同一 run 不得反复塑形。只写原生 PDF 时不得为了缓存隐式构造全部扁平轮廓。逐 glyph 往返、同实例多份完整字体、单帧结束后 pin 持续累积均需修复。少数字形时嵌入文件可能更大，不设全场景更小的错误指标。
- 将耗时异常分解到具体阶段。报告测量环境和输入，禁止用主观的“毫秒级”替代数据。性能改动不能牺牲复制、字距或孔洞正确性。

### 7.3 复验命令

以下为快照已有的根目录验收入口。新增依赖后先受控更新并审查 `Cargo.lock`，再执行锁定构建。按仓库开发手册启动匹配版本的 daemon，避免旧进程污染对照。发行验证会生成本地安装包，不涉及向外发布。

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cabal test mathdraw-test
python3 scripts/check_hygiene.py
python3 scripts/build_all_demos.py --test
python3 scripts/package_release.py
python3 scripts/test_release.py
```

本轮需另外落地一条文字端到端命令。建议实现 `python3 scripts/check_text_exports.py --out target/text-audit/after`，驱动实际样例生成、PDF 对象与文本断言、SVG 解析、数值对照和报告。按独立 Lab 工程执行 `(cd lab && cabal build lib:mathdraw-lab)` 和 `(cd lab && cabal test lab-test --test-show-details=direct)`，并记录六图渲染命令。若现有 Lab 使用不同目标名，按实际清单调整，写入最终说明。

### 7.4 文档和归档

- [ ] 更新 `docs/ARCHITECTURE.md`、`docs/PRIMITIVES.md`、`docs/PRIMITIVES.zh-CN.md`、`docs/SYMBOLS.md`，以及相关语言版本的 Cookbook 与 Quickstart。文档列符号、声明文件、签名、默认行为、坐标、单位、错误、模式、限制、RPC 版本及完整可运行示例。禁止用动态行号定位 API。
- [ ] 审查 `docs/ROADMAP.md`、README、发行脚本及许可清单。记录兼容性变化，尤其是默认字偶距、缺字诊断、空白、字号、资产尺寸和字体限制。手册不能把原生标签、轮廓公式和外部叠层混为一谈。
- [ ] `target/text-audit/after/` 至少保留 `native.pdf`、`outlines.pdf`、`outlines.svg`、`mixed.pdf`、`repeated.pdf`、`expected.txt`、提取结果、结构报告、性能表和日志。再按仓库惯例将有代表性的 PDF/SVG 及六图索引放入维护者可见的 review 或 Lab 证据目录。不要把临时字体副本、构建目录或未授权的字体打进发行包。
- [ ] 生成可长期保留的 `docs/TEXT_IMPLEMENTATION_REPORT.md` 或仓库等价验收记录。逐条映射 T01–T18 的测试名、复跑命令、实际结果与证据位置。注明人工审阅项，只有维护者实际确认后才能写“人工通过”。

### 7.5 删除旧接口并重新冻结

- [ ] 在独立临时工程中分别编译 Core 与 Plain 正例，再运行负例。确保仅导入 Core 时 `assetText` 与旧文字类型不可见，Plain 旧参数顺序、旧 PDF 第二参数和双入口都不能通过编译。负例要核对失败原因，不能因依赖缺失而误判。
- [ ] 复跑第 2.1 节扫描。正常代码中不得保留已删除的类型、字段、兼容类型类、旧 wire 分支或无报告的 PDF 写出器。仍可命中 Plain 新组合、迁移说明、负例及历史记录，对每类命中给出解释。确认 `assetSizePt` 和既有非 PDF 导出签名没有漂移。
- [ ] 汇总 Core、Plain、Rust 公开符号和 RPC 的前后差异，更新双语手册中的原语计数、参数单位及声明位置。确认安装模板和旧客户端的预期拒绝行为。重新生成发行清单，记录版本、测试命令、文档位置及剩余视觉审阅项。
- [ ] 完成全量验证后在 `docs/ARCHITECTURE.md` 中记录此次迁移边界、最终协议、接口和重新冻结状态。保留 `AGENTS.md` 的冻结规则，取消临时解冻说明。测试有阻塞时据实标明，不提前宣告完成。

## 8. 最终交接模板

执行 Agent 将下表填为实际完成状态，并附上最短的 Haskell 调用示例。缺少工具、夹具或超出第 1.2 节授权范围的真实架构冲突须列为阻塞，给出复现记录和影响范围。先完成其余可执行工作。不得用 TODO、空壳、默认跳过或“后续迭代”替代本轮承诺。

| 项目 | 交接时填写 |
|---|---|
| 代码与协议 | 基线、最终提交或变更集、Core RPC 版本、依赖与许可、已裁定接口差异 |
| 塑形与字体 | 支持格式、方向、轴、精度、缺字行为、T01–T06 结果 |
| 语义与几何 | 作用域转移、边界、图层、缓存、T07–T10 结果 |
| PDF | 实际嵌入子集数、提取结果、降级原因、T11–T13 结果 |
| 稳健性与 Lab | T14–T18 结果、性能对照、六图入口、需目视核查位置 |
| 完成判定 | 完成、失败、阻塞、未运行分别计数，列出复现命令和报告路径 |

**结项标准**　同一个 run 可以测量、作图、提取精确曲线、参与区域与曲面运算，并在普通平面放置时独立输出能正确复制原文的子集字体 PDF。Core 只保留一套文字基础操作与一个 PDF 导出入口，Plain 提供便捷组合。普通文本无需 TeX/Typst。旧接口已清理，仓库内调用者全部迁移，契约重新冻结。所有承诺项均有可复验的证据。

## 9. 实施参考

依赖 API 以最终锁定版本为准。以下资料用于确认塑形范围、映射与写出契约。

- [HarfBuzz 的 OpenType 特性](https://harfbuzz.github.io/shaping-opentype-features.html)、[cluster 语义](https://harfbuzz.github.io/clusters.html) 与 [职责边界](https://harfbuzz.github.io/what-harfbuzz-doesnt-do.html)
- [rustybuzz 0.20.1](https://docs.rs/rustybuzz/0.20.1/rustybuzz/) 与 [ttf-parser OutlineBuilder](https://docs.rs/ttf-parser/0.25.1/ttf_parser/trait.OutlineBuilder.html)
- [OpenType OS/2 表及 fsType](https://learn.microsoft.com/en-us/typography/opentype/spec/os2)
- [subsetter 的 PDF 使用说明](https://docs.rs/subsetter/latest/subsetter/) 与 [pdf-writer 0.12.1](https://docs.rs/pdf-writer/0.12.1/pdf_writer/)
- [PDF Association 的文字提取及 ActualText 验证说明](https://pdfa.org/understanding-pdf-accessibility-techniques)
