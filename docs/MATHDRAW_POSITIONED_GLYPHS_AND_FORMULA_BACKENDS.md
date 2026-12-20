# MathDraw 增补任务 · 外部定位字形与函数式公式后端

交给正在实施原生字体子系统的 Agent · 2026-12-20

> **直接在当前工作树接续实施。** 这是一份独立增补任务，接入《MathDraw 原生文字、字形几何与 PDF 字体子集化实施计划》修订版 2。保留已经实现的代码与本地修改。本轮增加一个通用的 Core 构造操作，在 Lab 实测函数式公式后端和常驻 realtime-tex。完成本单的验证后再结束字体子系统的重新冻结。

## 1. 先做什么

第一条贯通用例只需要 MathDraw 和已固定的测试字体。用 `shapeText` 塑形 `AV To`，读出每个字形的位置，用新入口重建一份 run。验证两者几何与排版相同。然后只把第二个字形向上移动 3 pt，原始 run 保持不变，重建结果中其余字形必须原地不动。最后才接真实 TeX 进程。这个顺序能把定位错误与外部协议错误分开。

| 交付项 | 插入主计划的位置 | 必须交付 |
|---|---|---|
| G0 · 现状核对 | 现在，改代码前 | 当前分支的接口映射和未完成依赖 |
| G1 · Core | P0.1 的字体实例与定位结构确定后 | `glyphRunFromPositioned`、单一 run 表示、往返与非法输入测试 |
| G2 · 跨层集成 | P0.2 / P0.3，与现有资产和 RPC 一起落地 | 批量构造、资源释放、曲线与位置一致性 |
| G3 · PDF | P1 字体收集与文本写出时 | 外部定位、共享子集、可选原文、可核验报告 |
| F1 · Lab | 与 G1–G3 并行准备夹具 | 两种函数接口、公式度量、有序绘制与降级 |
| F2 · Lab | G2 可用后贯通，G3 完成后验收 | 真实 `rtex serve` 会话、增量预览、最终输出、三后端对比 |
| 收尾 | 主计划重新冻结前 | 本单 G/F 用例、主计划 T01–T18 回归、示例、报告 |

### 1.1 执行边界

- 先读当前 `AGENTS.md`、`docs/ARCHITECTURE.md`、公开原语手册和实际工作树。基线资料为主计划及此前的 `mathdraw-main.zip`，其中没有正在实施的代码。本文的符号和文件路径用于定位，已有等价类型或模块时直接扩展。禁止根据旧快照重建、回滚或重命名整套系统。
- 本次维护者指定的新增范围包括外部已定位字形入口及必要的数据、资产、RPC、缓存、PDF 和 Lab 改动。承接主计划已批准的定向解冻。保留 `TextSpec`、`shapeText`、`assetGlyphRun`、`PdfSpec`、`PdfReport` 和单一 `shipoutPdf` 的分工。已开工的同类实现先对照验收，缺什么补什么。
- **Core 新增一种构造途径。** 禁止在 Core、daemon 或 PDF 导出器引入 realtime-tex 专用依赖、进程、Display List 协议、`FormulaRealtimeTeX` 枚举或插件注册表。保留现有 `assetFormula FormulaLaTeX` 与 `assetFormula FormulaTypst`。Lab 只用公开 Core，不依赖 Plain 或隐藏模块。
- 不新增通用复合资产原语，不改 `Draw` 的 IO 能力，不在本轮实现完整 TeX 解释器。若严格画序或复用整条公式遇到表达缺口，提供最小反例、可用的整式回退和测量证据。
- 保持 Haskell2010、英文 ASCII 代码注释、现有容差和源码规范。项目内新增依赖说明用途。外部 TeX 仅处理受信任的本地项目。
- 本单的功能、真实接入和测试均须交付。不能把录制夹具回放当作实时接入。缺工具时先完成不依赖它的部分，记录尝试、阻塞与复验命令，未跑项不得标为通过。

### 1.2 G0 · 核对正在实施的分支

```bash
git status --short
git rev-parse HEAD
rg -n 'GlyphRun|PositionedGlyph|TextMapping|TextMetrics|FontInstance|GlyphTransform' haskell crates
rg -n 'ShapeText|BuildGlyphRunAsset|CORE_RPC_VERSION|RequireProtocol|PdfReport|PdfSpec' haskell crates scripts
rg -n 'resolve_overlay_layer|project_label_3d|panel_form|Asset2D::Text|ToUnicode|ActualText' crates
```

记录以下四点即可。无 Git 时记录工作树来源。若有模块还未落地，先补对应测试和类型契约，接入主任务已有实现。

1. 当前 `PositionedGlyph` 表达最终原点还是逐步位移，是否保留 cluster、offset 和 advance。
2. 实际字体实例如何标识字体字节、集合索引及轴，缓存和资源租约在哪里建立。
3. 当前 PDF 写出如何获取 GID、放置矩阵、Unicode 与字形子集，是否能在缺少原文时继续输出。
4. 当前字体协议是否已经对外发布。未发布时并入同一次协议升级，不能为每个子任务顺手再升一版。已经发布且协议不兼容时按仓库规则协调下一版本。

## 2. G1 · 外部已定位字形入口

### 2.1 最小 API

```haskell
glyphRunFromPositioned
  :: PositionedRunSpec
  -> [PositionedGlyph]
  -> Draw GlyphRun

data PositionedRunSpec = PositionedRunSpec
  { runFont      :: FontSpec
  , runSizePt    :: Double
  , runAdvancePt :: Pt2
  , runTextMap   :: Maybe TextMapping
  }
```

使用 `PositionedRunSpec` 解决裸 `FontSpec` 无法表达的字号、逻辑前进量与可选原文问题。单个 run 对应一个确定的字体实例和字号。颜色由 `assetGlyphRun :: Color -> GlyphRun -> Draw Asset2D` 赋予。多字体、不同字号和画序组合由上层管理。

以下字段表达最低能力，实际名称服从当前实现。复用 `glyphRunItems` 已返回的公开类型，确保用户能读取、修改并回送。禁止删除主任务要求的 offset、cluster 或诊断信息。

```haskell
data GlyphTransform = GlyphTransform Double Double Double Double

data PositionedGlyph = PositionedGlyph
  { glyphId        :: GlyphId
  , glyphOriginPt  :: Pt2
  , glyphAdvancePt :: Pt2
  , glyphTransform :: GlyphTransform
  }
```

- `glyphOriginPt` 是相对 run 基线原点的最终位置，单位为 PostScript pt，右为正 X，上为正 Y。它已经包含 offset。列表顺序就是绘制顺序。允许原点重复、重叠、反向排列、负 bearing 和零 advance。
- `glyphAdvancePt` 用于查询与编辑。`runAdvancePt` 是排版器指定的逻辑前进向量，可含尾部空白或人工间距。禁止用墨迹宽度代替，也不因两种 advance 不相等就改动原点。
- `GlyphTransform a b c d` 取线性作用 `(x,y) ↦ (a*x+c*y, b*x+d*y)`，单位阵为 `(1,0,0,1)`。局部平移由原点承担。若已有仿射类型，统一折入原点一次。不得分别存两套互相冲突的位置。
- `glyphRunItems` 返回的原生 offset 可保留为元数据。导入时若另有 cluster 引用，须与 `TextMapping` 一致。无映射时明确标记缺失，禁止伪造 `0..0` 作为真实源段。
- 新入口与 `shapeText` 共用最终 run 的实例、度量与资源模型。API 不接收 `ShapingSpec`、颜色、离散精度或 TeX 专用字段。不得再次查 cmap 塑形，禁止二次应用 kern、ligature、字体 advance 或附标偏移。

### 2.2 坐标与度量只有一个真值

生产代码固定一条变换顺序。设 `p` 是原始字体设计单位下的曲线点，`M_i` 是第 i 个字形的无量纲矩阵。

```text
s         = runSizePt / unitsPerEm
p_run     = glyphOriginPt[i] + M_i * (s * p)
p_output  = placement(p_run)
```

如果缓存路径已经归一到 1 em，直接乘字号。若已是 pt，跳过单位换算。归一化贴印、公告牌投影和 SVG 坐标翻转复用主任务的 `placement`。PDF 文本矩阵与轮廓使用同一有效变换，避免字号通过 `Tf` 和 `Tm` 重复放大。

- [ ] 原生塑形路径先将 pen 和 offset 折算为最终原点，再与外部输入共用验证及组装逻辑。只在原生路径调用 shaper。禁止把导入的 glyph 逆推成 Unicode 后重排。
- [ ] `inkBounds` 并合实际变换后的字形墨迹。对旋转和剪切，先变换曲线控制点再求极值，不能仅旋转原轴对齐包围盒。字体 ascent、descent、line gap 保持字体度量，实际越界由墨迹框表达。空墨迹返回 `Nothing`，保留逻辑前进量。
- [ ] 使用同一字体快照检查集合索引、轴、GID 范围、正有限字号、有限向量与矩阵。先校验再作窄整数转换。对奇异变换定义可测试策略，建议报定位到字形序号的错误。支持合法镜像、旋转、剪切和非均匀缩放。缺失 GID 与显式 GID 0 分开处理。
- [ ] 设定字形数、文字字节、映射项数和返回路径的资源预算，检查乘法和累加溢出。整批校验通过后再发布句柄。空列表、纯空格、未编码字形及一个字形对应多个码点均有测试。

### 2.3 可选原文映射

优先复用当前 cluster 模型。若尚无模型，可用原始 Unicode 字符串、逻辑顺序的 cluster 表和每个 cluster 所覆盖的字形索引集合。源区间按原文 UTF-8 字节计算，使用半开区间。逻辑顺序和绘制顺序分别保存。

| 输入 | 要求 |
|---|---|
| `Just mapping` | 验证 UTF-8 边界、区间范围、索引合法性与归属一致性。支持多对一、一对多、RTL 和组合附标。不能把 Haskell 字符序号当字节下标 |
| `Nothing` | 几何、度量、轮廓和符合条件的字体嵌入仍可工作。报告该段无可靠原文，不承诺可搜索或复制 |
| 只知道部分映射 | 在不破坏 cluster 和画序时分段。无法安全拆分时整段标记无映射。拒绝格式损坏的 `Just`，不能默默改成 `Nothing` |

不得将 TeX 源码、字体私用区编码、GID 数字或无法验证的 `char_code` 当作原文。视觉等价的 `ffi` 和 `ﬃ` 可能共享同一 GID，原文必须可区分。对未映射用例，验证没有错误继承其他 run 的 Unicode。

## 3. G2 / G3 · 接入 RPC、几何与 PDF

### 3.1 复用当前管线

| 层 | 定位提示与具体改动 |
|---|---|
| Haskell | 在 `haskell/src/MathDraw/Core.hs` 和当前 Types / Ops / Encode / Wire 模块新增构造与编码。沿用 `FontFile` 的客户端路径解析，回复复用含 metrics 的 run 句柄。类型不暴露内部句柄构造器 |
| daemon | 在 `crates/mathdraw-daemon/src/protocol.rs`、`dispatch/mod.rs` 及实际文字处理模块接入单条批量请求，如 `BuildPositionedGlyphRun`。`dispatch/handles.rs` 校验输入中实际存在的引用，返回走已有 run 租约。禁止逐 glyph RPC |
| Rust 文字层 | 复用主任务的 FontInstance、定位字形、轮廓、曲线变换、语义资产和几何转换。构造期间绑定不可变字体字节，导出时禁止重读路径。字体声明与实际文件不一致时拒绝或由 Lab 整体回退 |
| 场景与资源 | 沿用 `assetGlyphRun`、`glyphRunResource`、`assetResource`、`boxResources`。测试 `ReleaseAll`、只交接 asset、只交接 panel、准备场景复用、失效租约。缓存要计入深层数组与共享资源 |
| PDF / SVG | 对照 `crates/mathdraw-export/src/pdf/` 的 overlay、mod、resources 及 SVG 对应分支。定位矩阵在最终画序处生效，重复面板的 Form 引用共享字体资源。几何、SVG 和强制轮廓模式共用相同的精确曲线 |

缓存分三层。字体身份仅由内容快照、集合 face、实际轴决定。run 身份还包含字号、有序 GID、原点、变换、可观察的定位信息、逻辑前进量及映射。颜色与几何精度按主任务落到资产和几何层。几何缓存可以共享，带不同原文的语义结果禁止串用。同一路径换字体后新请求使用新内容，既有 run 和 panel 继续使用旧内容。若从旧 run 的 items 重建，必须确认 `FontSpec` 仍指向相同字体实例。

### 3.2 PDF 的嵌入与文本可提取性分开验收

1. 同一字体实例的原生与外部 run 合并收集实际 GID，共享同一子集及重映射。不能按颜色、字号、单字矩阵或来源拆分字体实例。不同字形变换通过文本矩阵表达。
2. 有可靠映射的文字沿用主任务的 `ToUnicode` 和必要的 `ActualText`。不能将不同原文强行映射到同一 PDF 字符码。混合有映射与无映射的相同 GID 时，隔离字符码或编码资源，底层字体数据仍尽量共享。
3. 无映射的可嵌入 GID 允许原生输出，明确报告缺失。不得编造 Unicode、借用同 GID 的其他源段或添加不可见假文字。并非每个 PDF 阅读器都能可靠回读无映射字形，检查 PDF 对象和报告，不能以某个阅读器碰巧猜出的结果为准。
4. `PdfRequireEmbedded` 约束语义文字的字体嵌入。缺失映射只影响提取报告。若上层要求可检索，另检查映射覆盖和实测回读。`PdfPreferEmbedded` 与 `PdfOutlines` 沿用字体使用限制与可观察降级规则。不得将回退后的整页轮廓算成原生嵌入成功。
5. `PdfReport` 至少区分嵌入与轮廓数量、有可靠映射与无映射的可见字形数量及对应位置。已经成为外部图形的内容由 Lab 的公式报告另记。主任务原有 `pdffonts` 全部 `uni=yes` 的断言仅用于完整映射夹具。混合夹具须逐段验收。

**G 阶段过关条件**　同一 run 分别经原生构造、外部重建、轮廓、普通二维贴印、三维公告牌及 PDF 子集写出，定位一致。测试计数器确认外部入口没有调用 shaper。另将无 Unicode 的合法 GID 直接放置一次，确认可以独立绘制。

## 4. F1 · Lab 中让公式后端成为函数

在现有 `lab/` 中按需落地。若该目录尚未建立，使用最小独立 Cabal 工程引用现有 mathdraw 包，不依赖完整 Lab 落地。推荐将实验放在 `MathDraw.Lab.Formula`，将 rtex 协议放在独立的内部模块。示例使用 `figure` 和 Runner 的会话管理。

### 4.1 两个可运行的对照

**A · 直接函数**，用于已有的单一资产后端。

```haskell
type SimpleRenderer = String -> Draw Asset2D

latex :: SimpleRenderer
latex = assetFormula FormulaLaTeX

typst :: SimpleRenderer
typst = assetFormula FormulaTypst
```

**B · 外部 IO 与 Draw 分开**，用于常驻引擎与多元素排版。

```haskell
type FormulaRenderer =
  String -> IO (Either FormulaError (Draw Formula))

realtimeTeX :: TeXSession -> FormulaRenderer

withTeXSession :: TeXConfig -> (TeXSession -> IO a) -> IO a
```

- `TeXSession` 由闭包捕获。IO 阶段完成排版、等待对应版本、解析与必要的资源快照。返回的 `Draw Formula` 只在调用方的 MathDraw 会话中构建资产。进程错误保留 `FormulaError`，Core 失败沿用 `DrawError`。不得使用 `unsafePerformIO`、擅加 `MonadIO Draw` 或返回其他会话中的旧句柄。
- 将简单后端提升到 B 时单资产即可。只知道 `assetSizePt` 时记录墨迹尺寸和基线未知状态，不要伪造 TeX depth。仅对具备真实逻辑度量的后端启用精确基线对齐。
- 对比两个实现的调用长度、错误传播、复用、预览热更新、作用域、资源清理。两个都要有调用示例。实验结束后在 Lab 报告给出保留建议，不把函数注册表或新语法加入 Core。

### 4.2 公式承载排版尺寸与有序绘制项

以下为 Lab 侧设计草图。可按实际公开 API 调整。逻辑尺寸与墨迹框应分开，使用共同的公式基线原点。

```haskell
data FormulaMetrics
  = BaselineMetrics Double Double Double
  | InkOnly Double Double

data FormulaItem
  = FormulaGlyphs Pt2 Color GlyphRun
  | FormulaPath Path2DItem
  | FormulaStamp StampedAsset2D

data Formula = Formula
  { formulaMetrics :: FormulaMetrics
  , formulaItems   :: [FormulaItem]
  }
```

- `BaselineMetrics` 顺序为 width、height、depth，height 向上、depth 向下均取正长度。局部墨迹最小点须加到 run 的基线原点才能得到贴印左下角。确保 `FormulaGlyphs` 的放置偏移与 run 内原点只加一次。外层宽度不等于各 run 墨迹宽度之和。
- 实验 `formulaToOverlay`、`formulaToBox` 和 `formulaToPaths`。对无法表达的路径转换返回明确限制。仅当所有相关资产都有可访问的矢量轮廓时才承诺精确路径。位图、无法恢复的导入页等不得被静默省略。
- 保留来源绘制顺序，用一例“字形、半透明横条、字形”观察遮盖。若现有 Overlay 把 items 和 stamps 分组，先检查能否用有序图层、现有贴印或同一有序路径序列精确表达。路径化导致的文字语义丢失必须记录。不能准确表达时整式回退，不能排序后假装正确。
- 实验必须给出一个保留文字语义的多 run 公式，以及一个可靠的纯图形退路。把复合资产的必要性留给真实反例判断。

## 5. F2 · realtime-tex 最小真实接入

### 5.1 驱动常驻会话

首选 Lab 调用 `rtex serve` 的 JSON Lines 接口。无需同时实现 Rust crate 和 C FFI 三条通路。以下据上游 0.0.11 / Display List revision 1 文档整理，落地前锁定实际版本、提交或发行包校验值并录制一份真实事件。字段有差异时以固定版本为准。

```bash
rtex doctor
rtex serve --project /absolute/path/to/isolated-formula-project
```

1. 建立隔离项目，固定 `main.tex`、preamble、字体、字号和唯一可更新公式区。优先选能提供真实 GID 的 OpenType 文字与数学字体。在基础用例中只保留一条可识别公式，移除页眉、页脚、段首缩进等干扰。先验证 LuaLaTeX 完整排版以及首轮布局。
2. 更新范围按当前 UTF-8 文档的字节偏移计算。避免每次编辑重启进程、重建 preamble 或生成全项目 PDF。记录 `edit` 的回复与路由，持续独立读取 stdout 事件并排空 stderr。回复只表示请求被处理，绘制结果来自异步事件。相同输入无变化时复用匹配版本，不无限等待新事件。
3. 会话按项目、preamble 与字体环境隔离，编辑分配递增 revision，并关联引擎版本、文档、单位与页。上一轮迟到事件不得覆盖最新结果。`ParagraphUpdate` 以 `par_id` 更新，`removed` 清除，`error` 展示诊断。`ok_degraded`、旧上下文和近似位置均不得冒充精确终稿。
4. `LayoutUpdate` 只更新变化页面，保留其余有效页并裁掉超出总数的旧页。检查对应 source revision、编译状态、精确标志和收敛情况。只用已匹配最终版本的可靠结果交付。无法收敛或超时要返回明确失败。预览可暂留上一成功结果并显式标记过期。
5. 使用 `bracket` 或等效机制管理子进程、事件线程、超时、取消与回收。测试异常终止后用完整当前文档恢复。持续预览的 Runner 必须在多次更新间复用同一会话，记录进程启动数。缓存持久数据和输入快照，不跨 MathDraw 会话复用租约。
6. 返回的 Draw 动作若依赖临时字体或 PDF，必须在资源仍有效时执行，或将文件复制到按内容寻址的稳定位置并在消费后清理。上游 `pdf_fallback` 路径有效期有限，收到对应事件时及时保留副本。禁止把已删除的临时路径留给延迟执行的动作。

### 5.2 Display List 转换

| 来源 | 适配要求 |
|---|---|
| 单位与坐标 | 所有 TeX sp 长度换算为 MathDraw 物理 pt，`pt = sp / 65536 × 72 / 72.27`。相对选定基线 `(x0,y0)` 的位置为 `((x-x0)*k, (y0-baseline_y)*k)`，其中 `k = 1/65781.76`。先验证 `6578176 sp = 100 pt`。不能再叠加第二次 Y 翻转 |
| 行与页面 | 区分 unit 与 page 的坐标原点。单公式优先取局部行。需要页面放置时按 fragments 的行索引、目标 x 与基线换算一次，不能把整页边距当成公式宽度 |
| 字体 | 解析实际字体文件、集合 face 与 `size_sp`。先用已知 TTC 验证 subfont 基数和缺省值。检查文件来源、轴实例及 GID，无法确定同一实例时回退。遇到无 GID 的 TFM / Type 1 记录不得把字符码直接转成 GID |
| 字形 | `x` 与 `baseline_y` 已包含定位偏移。`advance` 只作元数据，不能重新累加定位。只合并相邻且同字体实例、字号、颜色及画序上下文的记录。run 分段覆盖范围和逻辑度量由适配器提供 |
| 变换 | 水平扩展因子包括 `1 + expansion / 1000000` 以及非零 `extend / 1000`，倾斜量 `slant / 1000`。按锁定版本的变换顺序合成矩阵，与原生 LuaLaTeX PDF 对照。局部变换与位置分开，不重复缩放原点 |
| 规则与颜色 | RULE 转为填充矩形，验证分数线、根号横线和负坐标。按颜色栈编号处理 set、push、pop 等操作。只解析明确支持的颜色指令，不执行任意 PDF 字面量 |
| 图片和矩阵 | 简单图片与可可靠转换的矩阵调用现有能力。保持变换栈和绘制顺序。无法保证正确时标记整式回退 |
| 异常与降级 | `FLAG`、`LITERAL`、`UNSUPPORTED`、不可解释的绘制记录或不精确页进入保守路径。解析器跳过未知记录时仍须记录可能缺失的内容，不能宣称精确 |

**度量决策**　优先从实际 TeX 公式盒或受控单行盒获取 width、height 和 depth。普通段落可能带行宽胶、strut、居中偏移及外层间距。先与独立 LuaLaTeX 测得的同一盒子尺寸对照，不能直接把页面、行宽或可见墨迹当作公式盒。若引擎只给出墨迹，明确返回 `InkOnly`。精确基线实验至少有一个经验证的受控模板，不能每次预览都另启 TeX 获取尺寸。

**回退次序**　能可靠重现字形与路径时保留语义。只有画序需要路径化且完整几何可得时使用有序轮廓。否则等待同版本的完整布局，按页使用 `pdf_fallback`，或请求该版本的完整 PDF。优先用单公式紧边界页，明确裁切框与基线，按实际契约调用 `pdfDocOpen` 和从 1 开始的 `pdfDocPage`。外部 PDF 导入会重建图形，不能保证保留原始字体或任意 PDF 效果。做视觉对照，无法可靠转换时明确失败，保留原始参考页。整式回退必须替换原有内容，禁止把残缺 Display List 与完整页叠画。

## 6. 自动验收矩阵

新增编号独立于主计划，不重排 T01–T18。单元测试与录制回放可不依赖 TeX。单独提供真实引擎集成命令，在配齐依赖的环境跑完。每项写入命令、输入、预期、实际结果及产物路径。

| 编号 | 用例 | 通过标准 |
|---|---|---|
| G01 | `AV To` 原生塑形后读出并重建 | 同实例条件下 GID、原点、advance、墨迹、基线及轮廓一致，外部路径调用 shaper 次数为零 |
| G02 | 第二个字形上移 3 pt，指定独立逻辑前进量 | 仅目标字形移动，其余原点与指定前进量保持不变，原 run 不变 |
| G03 | 旋转、镜像、剪切、非均匀缩放、负 bearing | PDF、SVG 和轮廓位置一致，不重复缩放，三维公告牌保持锚点 |
| G04 | 未编码 GID、纯空白、空列表、零 advance 附标 | 有效输入可正常度量与绘制，无虚构文字或墨迹 |
| G05 | 非法 GID、越界 face、非有限参数、错误区间、过大请求 | 有定位信息的结构化错误，不发布残缺句柄，后续请求正常 |
| G06 | `ffi` 与 `ﬃ`、同 GID 无映射、RTL、非 BMP | 能恢复的原文按逻辑顺序回读，无映射部分单独报告，不串用 ToUnicode |
| G07 | 同字体多位置、多色、不同轴、重复面板 Form | 同实例子集共享，轴实例隔离，所有字体引用可解析，三种 PDF 模式正确 |
| G08 | 嵌套 scope、替换同路径字体、面板独立导出、跨会话 | 旧快照可用，旧租约不复活，缓存有界，批量导入无逐字形 RPC |
| F01 | A/B 函数后端调用及 IO 失败 | 普通 LaTeX、Typst 和 rtex 均有真实调用。错误不越层，临时资源有效且可清理 |
| F02 | 单位、TTC、多字号、规则线、颜色栈、变换 | 与同模板 LuaLaTeX 参考匹配，位置、基线、分数线和孔洞可测 |
| F03 | `x_i^2`、分式、根号、伸缩定界符、混合文字 | 至少一例有两个以上 run 和规则线，经过原生定位路径并嵌入字体，不能全部回退 |
| F04 | 路径和字形交错、图片、不可描述绘制 | 画序正确或整式降级，报告解释原因，无重复绘制、漏画或伪造文字 |
| F05 | 快速连续编辑、中文字节偏移、无变化、删除、过期事件 | 最新预览无倒退，最终结果与最新文档一致，陈旧帧不会写成终稿 |
| F06 | 错误 TeX、修复、进程退出、超时、preamble 改动 | 错误后可恢复，无僵尸进程、泄漏文件或错误缓存命中 |
| F07 | 真实首帧、常驻增量、完整回退、重复输入 | 明确区分缓存命中、真实增量和后台重排，提交原始样本、分位数和结果质量 |

### 6.1 必交作品与性能证据

1. **定位对照页**　同一段文字的原生、外部重建、手动变换和基线辅助线。交付原生 PDF、轮廓 PDF、SVG 及可重跑的源文件。
2. **公式后端对照页**　LaTeX、Typst、rtex 绘制等价公式，按各自语法提供输入。标注基线可用性、逻辑尺寸和实际输出模式。不同引擎或字体不做逐像素相等断言。rtex 对照使用相同 LuaLaTeX 模板、字体与源文档。
3. **增量编辑记录**　同一常驻会话连续变更至少 30 次实际公式内容，另测相同输入缓存命中、冷启动与至少一次完整回退。保存每次 revision、事件类型、是否精确、耗时、子进程启动数和失败原因。真实快路径命中至少一次，不能将启动一次完整编译或仅重绘旧结果计为实时排版。
4. 三后端分列首次结果、热编辑、缓存命中。记录端到端及可观测的排版、协议、转换、RPC、渲染与写出时间，报告中位数和 P95。端到端以提交新输入至匹配版本产物可读为准，常驻预览与最终收敛分别计时。不承诺固定毫秒阈值。
5. 字体结构以 `qpdf --check`、`pdffonts`、PDF 对象解析和 `pdftotext` 交叉验证。定位与曲线用数值断言，视觉差异另存固定 DPI 叠图。记录容差、参考来源和实际偏差。时间、位置、资源和文字提取互相独立验收。

### 6.2 命令与交接

使用当前分支主计划的既有验收命令。以下为基线仓库入口，接入新测试后从根目录运行。协议和安装相关变化一并做发行验收。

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

- [ ] 将 G01–G08 注册在实际运行的 Rust、Haskell、socket 和 PDF 测试入口。与主计划已有的文字检查器合并相同断言，避免重复维护。保持核心构建无需 rtex。
- [ ] 在 Lab 增加两条独立命令，建议 `python3 lab/scripts/check_formula_backends.py --replay` 与 `python3 lab/scripts/check_formula_backends.py --live`。它们是本单待实现的入口。前者使用带版本、输入与许可说明的夹具，后者驱动真实进程。依赖缺失时 live 模式非零退出并明确列出缺项。
- [ ] 更新 Core 中英文原语手册、RPC 契约、字体实施报告及 Lab 示例说明。按现有项目规范列出声明位置、单位、映射缺失、作用域、错误与模式。不要将实验函数写成 Core 原语。
- [ ] 建议将实验说明和复验索引保存至 `lab/evidence/formula-backends.md`，原始样本与产物保存至 `target/text-audit/positioned/` 或项目既有证据目录。清理会话临时目录，不能把用户字体与 TeX 安装目录打入发行包。
- [ ] 最终回复列出当前提交或变更集、主计划衔接点、每项 G/F 结果、T01–T18 回归结果、三后端对照、性能统计、复现命令和失败项。明确哪些公式保留原生字体、哪些仅有几何、哪些缺少原文，以及是否发现复合资产表达缺口。全部验收后再与主计划一起重新冻结。

## 7. 一手资料

- [realtime-tex 项目与构建说明](https://github.com/HenryXiaoYang/realtime-tex)
- [会话、异步事件与 JSON Lines 接口](https://github.com/HenryXiaoYang/realtime-tex/blob/main/docs/embedding.md)
- [Display List 单位、字体记录和降级语义](https://github.com/HenryXiaoYang/realtime-tex/blob/main/docs/display-list.md)

实施时将参考链接中的 `main` 换成实际锁定的提交并在证据记录中保存。外部协议差异只由 Lab 适配器处理。
