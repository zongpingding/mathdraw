# MathDraw Lab 实验库实施与验收计划

面向执行 AGENT · 2026-12-20 · 依据 `lab-design.md` 与 `mathdraw-main.zip`  
源码快照 SHA-256 `f92b2e99ec501ec3a9d46f746f64b2e13b36aecfdc58a178b859a74ef6255851`

> 从仓库根执行。先完成高斯函数拼版的真实 PDF 和 SVG，再做三维切分的共享求值实验。继续按本文逐图推进，直到交付第一批 16 张独立作品、两组可复现的 API 实验和一次删减复盘。不要提前创建 Std，也不要先生成十个空模块。实现方法可以在 Lab 内替换，必须保留对照结果。本文是一份任务书。仓库路径与 Core 符号已做静态核对，Lab 代码片段为设计示例，未编译。全部运行检查和视觉验收均待执行。

## 1　任务边界

Lab 服务日常绘图。它可以很大、存在重复设计、随时破坏兼容。Plain 继续独立积累薄封装。两边用同一组绘图需求对照，最后给维护者一份有实证的取舍清单。

### 1.1 不可破坏的约束

- 只在 `lab/` 内新增实验包、样例、脚本、文档和独立项目配置。保留现有用户修改。Core、Plain、daemon、协议、默认 Cabal 工程、安装器和发行清单均不改。不得通过源码路径跨包导入内部模块。库、测试、demos、sandbox 都不导入 Plain。可在包外单独运行既有 Plain 样例对照。
- 先读 `AGENTS.md`、`docs/ARCHITECTURE.md`、`docs/PRIMITIVES.zh-CN.md`、`docs/PLAIN.zh-CN.md`、`docs/QUICKSTART.zh-CN.md`、`docs/OBSERVATORY.md`。进一步核对 `haskell/mathdraw.cabal`、`haskell/src/MathDraw/Core.hs` 和相关实现。遇到未授权的架构冲突，按 AGENTS 记录条款、证据和影响，仅暂停冲突部分。
- 默认 Haskell2010，内部模块登记在 `other-modules`，英文代码注释，函数至多 100 行，控制流嵌套至多三层。Sandbox 可探索其他风格。涉及超出仓库语言规则的扩展时先隔离候选，按维护者的适用范围裁定执行，不向正式包或用户脚本传播扩展要求。优先尝试 `GHC.Stack` 的公开接口并在支持的 GHC 上实际编译。
- 每个面向绘图的函数、算子、构造器都关联实际作品。错误分支和内部防御结构用故障用例覆盖。允许沙盒并存多个竞争实现，必须有可运行对照。没有调用者就不创建模块、类型类、配置层或空文件。
- 用户写原生 Haskell。`|>`、`>>>`、纯配方、样式和 `figure` 是主推候选，允许同题替代写法。不得实现另一套表达式语言、RPC 或几何内核。允许用户通过公开 Core 组合 `Draw`，不禁止 `do`。
- 新增依赖先查现有能力。首选 `base`、`mathdraw` 及必要的基础包。进程驱动可用仓库已有 Python 3 标准库。需要额外包时记录用途、替代方案及对构建的影响。不要为单个样例引入大型框架。

### 1.2 当前源码的约束

以下 H 表示 `haskell/src/MathDraw`。源码中可见不代表其他 Cabal 包可以导入。

| 核查点 | 实施含义 |
|---|---|
| `haskell/mathdraw.cabal` | `mathdraw-0.3.0.0` 同时暴露 Core 和 Plain。依赖图只能证明依赖包，需另查模块导入。允许的 MathDraw 上游模块只有 `MathDraw.Core`、`MathDraw.Core.Dual`、`MathDraw.Core.Tuning` |
| `H/Core.hs`、`H/Core/Session.hs` | 当前握手为 RPC v5。使用 `runMathDraw` 自带握手，Lab 不硬编码版本。`Draw`、`Box2D`、资源句柄不透明 |
| `H/Core/Types.hs`、`H/Core/Session.hs` | `withScope :: ScopeExit a -> Draw a -> Draw a`。成功只向直接父层转移明确选中的资源。不可沿用旧版自动保留 Panel 的假设 |
| `H/Core/Layout.hs`、`H/Core/Scene.hs` | `hcat/vcat` 组合成品盒，`strutX/strutY` 加间距。无公开任意 Box 解构器。`renderOverlay` 输出二维面板，`renderScene` 输出三维投影面板 |
| `H/Core/Ops.hs` | `meshSweep`、`meshBool`、`meshSplit`、`wrapOnto` 已有。不要从 Plain 示例复制其函数名当成 Core 原语。没有可直接假定存在的 `toVectorPaths` 公共接口 |
| `docs/ARCHITECTURE.md` 的准备场景章节 | 已有 `prepareScene`、`preparedMeshNodes`、`renderPreparedFrame`、`measurePreparedFrame`。复用这条链，不新增帧协议 |
| `cabal.project`、`scripts/check_hygiene.py`、`scripts/build_all_demos.py` | 默认工程、规范检查和样例发现都没有包含 lab。需独立构建、测试、检查和产物登记，根脚本通过不能替代 Lab 验收 |

## 2　启动与隔离

先记录 `git status --short`、`git rev-parse HEAD`、GHC/Cabal/Rust/Python 版本、可用工具与 socket。无 Git 时用快照摘要。缺工具时走仓库已有构建或可用安装途径。记录实际执行结果，不将缺少依赖、跳过或空测试计为成功。

按用例逐步长出以下目录。此表说明归属，不要求一次创建。

```text
lab/
  README.md                  # 最短运行方法、候选 API、稳定性声明
  cabal.project              # 仅本实验包与上游 mathdraw
  mathdraw-lab.cabal
  .gitignore                 # 本地缓存、临时驱动、构建、输出
  src/MathDraw/Lab.hs        # 精选入口，显式导出
  src/MathDraw/Lab/
    Base.hs                  # Figure、管道与必要别名
    Runner.hs                # IO 会话和写出，不从总入口重导出 main
    Internal/                # Diagnostic、Eval、Recipe、Algebra 按需拆分
    Style.hs  Layout.hs  Annotation.hs
    Calculus.hs  Geometry.hs  Surfaces.hs
    VectorFields.hs  Topology.hs  Animation.hs
  sandbox/                   # 竞争性 API 和后端的可运行对照
  demos/                     # 用户视角的正常作品
  test/                      # 单元、集成、编译失败夹具
  scripts/                   # mathdraw-lab、检查、基准与复验
  evidence/                  # 作品索引、实验结果、选择记录、环境
```

`lab/cabal.project` 从 lab 目录解析，建议起点如下。

```cabal
packages: ../haskell/mathdraw.cabal
          mathdraw-lab.cabal
```

包名 `mathdraw-lab`，library 以 `src` 为源目录，测试目标 `lab-test`。编译用户文件用项目环境，勿直接 `-i../haskell/src`。Lab 的内部模块测试可单独在测试组件编译所需的 Lab 内部源。另有只依赖公开包的黑盒样例，检查与真实用户一致的可见性。保持 `Lab.hs` 只重导出常用名字，领域深层 API 用限定导入。底层模块不得回导总入口，Runner 不依赖具体数学主题。

```bash
# 从仓库根执行。最后两行在最小包创建后运行
cargo build --release --workspace --locked
cabal test mathdraw-test
(cd lab && cabal build lib:mathdraw-lab)
(cd lab && cabal test lab-test --test-show-details=direct)
```

每个里程碑记录 `OPEN / IN_PROGRESS / VERIFIED / BLOCKED`。自动测试、实图输出、维护者视觉确认分栏记录。首个可运行版本必须能画图，禁止以空测试或仅能导入包交付。

## 3　第一步 · 先让三张二维图成为日常工具

**目标写法**　以下为拟实现的 Lab API。`C` 始终表示 `import qualified MathDraw.Core as C`。代码中的 Lab 函数名可在实验后改变。标注为 Core 的名字才来自已有门面。

```haskell
import MathDraw.Lab

gaussian :: Double -> Figure
gaussian sigma =
  let f x = exp (-(x*x) / (2*sigma*sigma))
  in plot f (-3, 3) |> withAxes |> withGrid |> render2d

figure :: Figure
figure = hstackM [gaussian 0.5, gaussian 1, gaussian 2]
```

### 3.1 作品 01–03

1. `MultiPanelGaussian.hs`。三个面板使用相同绘图区、x/y 范围、刻度和物理间距，分别标 σ。避免每图独立自动缩放掩盖差异。增加非法 σ 的错误用例。
2. `QuickPlot2D.hs`。画阻尼正弦和上下包络，验证多曲线共用坐标系、主题与图例。单独导出名为 `envelope` 的顶层 Figure。
3. `DiscontinuousPlot.hs`。画有理函数及渐近线，显式指定断点，并测采样点未刚好命中极点。不能跨极点连出竖线。把三张图按两列组合，推动 vstackM 和 gridM 出现。

### 3.2 最小实现

```haskell
type Figure = C.Draw C.Box2D

infixl 1 |>
(|>) :: a -> (a -> b) -> b
x |> f = f x

panelScope :: Figure -> Figure
panelScope = C.withScope (C.TransferToParent C.boxResources)

hstackM :: [Figure] -> Figure
hstackM fs = C.hcat <$> traverse panelScope fs
```

- `>>>` 可从 `Control.Arrow` 精选重导出。避免同时引入多个方向相近的自定义操作符。先用 `render2d` 与 `render3d`，等调用点稳定再比较统一 `render`。不要为两个例子先造 Renderable 层。
- plot 持有函数和区间，独立实现区间检查、有限采样、分段、数据到物理点的变换、裁剪和路径生成。已知断点优先切区间。自适应细分用投影误差、深度和样本预算，无法确认连续时断开并记录原因。空数据、常数函数、无穷值、非法区间和过密刻度均须有测试。不要承诺仅靠有限采样识别所有奇点。
- 以 `C.MoveTo/LineTo/CubicTo/ClosePath`、`C.Path2DItem`、`C.Overlay2DLayer` 构建内容，`C.renderOverlay viewport layer` 得盒。把绘图区裁剪与标签区分开，避免同一个 overlayClip 把轴标题一起切掉。可先在数据投影时裁线。文字通过 `assetFormula` 或 `shapeText spec source >>= assetGlyphRun color` 取得，`assetSizePt` 测量，`StampedAsset2D` 放置。
- hstack/vstack 的纯版本复用 `C.hcat/vcat`。加入间距时在相邻盒之间插入 `strutX/strutY`。gridM 先支持等尺寸面板，制定列数非正、空输入和尾行规则。需要尺寸时在 Lab 保存已知 viewport 或测量结果，不能解构不透明 Box。拼版必须在同一会话完成。组合和 shipout 分离。
- 建立 `Figure → PDF/SVG` 最小 Runner。渲染一次取得 box，同一会话执行 `C.shipoutPdf pdf (C.PdfSpec C.PdfPreferEmbedded Nothing) box` 和 `C.shipoutSvg svg box`。不能从 runMathDraw 返回 box 再开新会话导出。若只在子作用域内写出文件，用 `C.withScope C.ReleaseAll` 包住渲染和所有写出。外层需持有面板才交接。嵌套两层时逐层交接。

**退出检查**　无 main 的三个文件经第 6 节单次命令编译。默认目标、指定顶层目标及多图拼版均成功。自动检查坐标端点、轴交点、标注在画幅内、两种后端尺寸和曲线分段。单独用小测试验证未交接的句柄确实失效，已交接的多层组合盒仍可输出。

## 4　第二步 · 让三维作品决定配方模型

### 4.1 作品 04–06

- `HelixSection3D.hs`。曲线 `(cos t, sin t, 0.35*t)`，t 取 0 到 4π，圆截面半径 0.15。围绕半径 0.8、高 4 的封盖圆柱，自行明确 z 起止，切于 z=1.5，上半体抬高 0.5。显示原位与分离两个视图，第二个视图复用几何结果。
- `ObliqueSection.hs`。球体斜切、两半反色、平面法向及交线。增加未切中平面，按 Core 空半体契约处理，不能假报 `SPLIT_NO_INTERSECTION`。
- `CylinderDecal.hs`。数学公式绕圆柱，比较完整宿主和分离半体。`assetFormula FormulaLaTeX` 后直接构造 `WrapAsset`，用 `wrapOnto host rect spec style source`。先验证贴在可见的有效宿主上。上半移动时明确贴花随动方案并验图，不能默认绑定原始 cyl 就会随切分半体移动。不能证明正确时在独立完整柱上展示并登记限制，保留失败回归。

### 4.2 主线先用轻量包装

先试以下结构，构造器不公开。装饰与放置可再作为纯记录包裹它。不要让未经执行的 Draw 在 Show、Eq、哈希或全局表中冒充几何身份。

```haskell
newtype Shape3D = Shape3D (C.Draw C.Mesh3D)

differenceWith :: C.BoolSpec -> Shape3D -> Shape3D -> Shape3D
differenceWith spec (Shape3D cutter) (Shape3D target) =
  Shape3D $ do
    a <- target
    b <- cutter
    C.meshBool spec C.BoolDifference a b

withSplit :: C.SplitSpec -> C.Cutter -> Shape3D
          -> (Shape3D -> Shape3D -> Figure) -> Figure
withSplit spec cutter (Shape3D build) use = panelScope $ do
  mesh <- build
  halves <- C.meshSplit spec cutter mesh
  use (Shape3D (pure (C.splitNegative halves)))
      (Shape3D (pure (C.splitPositive halves)))
```

- 此示例是一次求值的基准。多视图放在同一个 use 内。仅保存 `let section = ...` 或保存同一 Draw 值，不能证明效果只执行一次。便利写法可同时试 `withSection section $ ...` 和 `section |> lower`。每个投影重新构建的版本只作负对照。
- `curve3d` 采样成 `C.Curve3D`，点和可选切向必须一致。圆截面走 `C.ClosedProfile` 与 `C.meshSweep`。平面 `planeZ h = (0,0,1,-h)`，lower/upper 分别映射非正和非负侧。一般平面可称 negative/positive，避免把反向法向误解释成世界高度。
- 渲染放置走 `C.MeshNode.nodeTransform`，影响布尔、切分、查询的变换在消费前用 `C.meshTransform` 落实到网格。列主序 16 元素，列向量先 A 后 B 用 B×A。验证平移后旋转与旋转后平移不同，镜像后布尔方向正确。禁止对同一变换重复应用。Lab 角度为弧度，`splitCreaseAngleDeg` 等明确以度表示的 Core 字段只在适配边界换算。
- `scene3d [mesh, curve, decal]` 需要同质列表。先用小型 `Item3D` 和显式 `solid/line/decal` 注入或组合 `Draw Scene3D` 片段。`C.Scene3D` 已有 Monoid，按类别合并，列表位置不能承诺任意跨类别画序。不要为此引入存在类型或第二套完整场景树。

### 4.3 沙盒 B · 最小局部 AST 对照

只为作品 04、05 实现同一纵向切片。局部编号由显式构建器分配，节点集仅需圆柱或球、切分、两个结果投影、姿态及场景引用。一个 split 节点产生一份 SplitResult，两个投影读取同一条目。在单次求值作用域用纯表显式传递已求结果，按拓扑序执行。验证不存在悬空引用、输入类型错误和循环。编号不得跨运行持久化。函数闭包采用显式引用或先采样，不比较闭包地址，不使用 unsafePerformIO、全局 IORef、Show 或调用位置生成缓存键。

**对照实验 A**　同一输入、采样、相机与材质，比较重复执行负例、显式共享的延迟 Draw、局部 AST 三条路径。记录用户代码、内部实现规模、可读性、编译耗时、运行耗时、几何请求数、错误位置和新增一个算子的改动范围。

1. 让真正的 `C.meshSplit` 都经过同一内部适配点。测试用解释器可通过显式计数状态记录实际执行的操作序列。另开只含一次建柱、切分、双投影和导出的真实会话。
2. daemon 与客户端分别启用 `MATHDRAW_PROFILE=1`。`crates/mathdraw-daemon/src/server.rs` 的 stage 把多类操作合并到 geometry，`H/Wire/Client.hs` 报帧字节及耗时。不得将 geometry 总数直接当作 split 数。控制其他请求不变，比较一次显式切分基准与重复切分负例，再用同样条件查候选。必要时用仅测试的本地转发器按现有帧格式只统计 op，不记录用户载荷，不改生产协议。
3. 冷、热各跑，验证共享组一次建柱、一次切分、两侧均可用，负例多一次切分请求。复用两视图仍只切一次。换会话重新构建，局部缓存不得复用旧句柄。检查出图和显式基准一致。
4. 默认保留较简单且满足共享的实现。只有实测局部 AST 有明确收益，才把相应部分纳入 Lab。允许局部混合。将选择及反例记入 `evidence/recipe.md`，不强制把二维图、标签、时间函数都改写成 AST。

## 5　第三步 · 样式、诊断和标注

### 5.1 对照实验 B · 用同一幅图比较两套样式

在 `sandbox/` 分别提供 Record 与 Function 两种候选。使用限定导入，避免把两个同名 fill 同时暴露。以作品 01、04、07 为对照，要求输出同样的主题继承、禁用填充、线宽和透明度。分别记录修改局部样式需要触碰的代码、类型错误质量、复用方式和默认值追踪成本。

```haskell
-- Candidate A
glass = R.fill blue <> R.opacity 0.35 <> R.strokeWidth 0.4
a = ball |> R.style glass

-- Candidate B
paintGlass = F.fill blue >>> F.opacity 0.35 >>> F.strokeWidth 0.4
b = ball |> paintGlass
```

对于需要显式清除的字段使用 `data Setting a = Inherit | Clear | Set a`。合并规则为 `left <> Inherit = left`，其他右值取右。逐字段合并，顺序为主题、组、对象、局部覆盖。最终解析时 Clear 意味着明确禁用，不能再回到主题。只允许有合理清空含义的字段使用 Clear。必填的三维材质不可把 noFill 偷换为透明材质。透明度明确采用最终覆盖或乘法中的一种，首选覆盖，禁止在两层重复相乘。使用手写枚举组合测试单位元、结合律、覆盖顺序、清空再恢复和函数组合顺序。不要直接对普通函数使用 `<>` 代替从左到右的函数复合。

统一屏幕 pt、几何世界单位、弧度、sRGB 和 alpha 范围。像素、UV、世界坐标和点间距在 API 名称或配置字段标明。拒绝非有限输入，避免无声调整。写入 `evidence/style.md`，只给默认入口选一套常用写法，另一套保留为可运行对照。

### 5.2 可定位的错误

1. Lab 校验发生在动作构造或计划验证阶段。对采样、求值、切分或资源请求等关键操作使用 `HasCallStack`，在用户边界截取文件、行、列、操作名与少量父操作，按需 `withFrozenCallStack`。只保留精简来源，避免持有完整栈。源码位置不得参与几何缓存键。比较连续管道、用户自定义函数、临时驱动、指定目标的行号。
2. 校验失败用 `C.drawError (C.DrawError code message)` 或在解释前返回结构化 Lab 错误，包含字段、来源和修复提示。样例包括非正 σ、错误区间、空采样、无效矩阵。用两段内容相同但行号不同的代码验证定位变化、几何内容不变。
3. `C.Draw` 未公开 unDraw 和错误捕获组合器。`HasCallStack` 不会自动捕获下游 RPC 的 Left。Runner 分开处理连接 I/O 异常与 `runMathDraw` 的 Left，保留原始错误码和消息。可显示已知的作品、target 和候选操作链。只有确知故障节点时标为准确位置。不能确认时显示“执行阶段，具体操作位置未知”，不要把栈顶或最后一个已构造节点标成失败行。不得通过重开会话、非法解包或重复执行来猜测位置。

### 5.3 作品 07–09 与三阶段标注

| 作品 | 真实需求 | 可验证结果 |
|---|---|---|
| 07 TangentIntegral | 一幅图内含曲线、切线、切点、定积分阴影与数学标签 | 解析切线对照，填充不跨断点，零宽区间行为明确 |
| 08 TaylorFamily | 原函数及不同阶近似、误差小图和图例 | 传入已知系数，核对展开点与余项。Core.Dual 仅用一阶能力，不承诺任意阶自动微分 |
| 09 GeometryMarks | 三角形、角标、直角记号、尺寸线和引线 | 镜像、缩放、退化短边、长公式、非方形画幅均有对照 |

标注分三步。首先在 Draw 中创建素材并经 `assetSizePt` 求尺寸。其次纯计算锚点、偏移、候选包围盒、避让和优先级。最后产生 overlayItems、overlayStamps 或三维 Label3D。固定候选优先顺序与平局规则，拥挤时报告仍有重叠或按已记录策略移位。相同输入重复渲染位置稳定。若需取景，复用 `measureScene`，按实际投影范围加 pt 边距，规定最大迭代数与失败回退。先保留最小测量接口，Diagram、forest 和 mindmap 不列入本批交付。

## 6　贯穿施工的 CLI 与预览

**顺序**　作品 01 即打通单次脚本。作品 02 补 --target 和模块导入。作品 04 后做热重载比较，最后接入 --watch。下列命令是交付目标，前缀始终为实验脚本。

```bash
lab/scripts/mathdraw-lab lab/demos/MultiPanelGaussian.hs -o lab/out/gauss.pdf
lab/scripts/mathdraw-lab lab/demos/QuickPlot2D.hs --target envelope -o lab/out/env.svg
lab/scripts/mathdraw-lab lab/demos/HelixSection3D.hs --preview
lab/scripts/mathdraw-lab lab/demos/HelixSection3D.hs --watch -o lab/out/helix.pdf
```

### 6.1 编译与运行

- 默认目标 `figure :: Figure`。允许单文件多个顶层作品。参数化函数需先绑定成具体作品，如 `narrow = gaussian 0.5`。--target 仅接收受限的简单值标识符，禁止插入任意表达式。输入文件是受信任的 Haskell 程序。进程参数用数组传递，不拼接 shell。
- **脚本模式**。省略模块头按 Haskell 默认只导出 Main 的 main，不能直接从 Driver 导入 figure。为无头脚本生成独立缓存副本，写入 `module LabUserFigure where` 和 `{-# LINE 1 "原始路径" #-}`，路径按 Haskell 字符串转义，随后复制用户正文。首版明确支持的文件开头和 pragma 范围，处理 BOM、注释与空行。文件头选项必须留在模块头之前并修正 LINE。无法可靠处理时要求显式模块模式，不能改写原文件。
- **模块模式**。已有模块头的文件原样编译，按声明模块名限定导入，检查导出列表。不要用补头方式覆盖已有模块。提供显式模块名选项作为复杂头部的退路。驱动与用户文件都传给 GHC，设置本地模块搜索路径，支持相邻辅助文件和层次模块。目标不可见或类型错误时保留 GHC 原始诊断。
- 生成 `MathDrawDriver.hs`，含 `module MathDrawDriver where`、限定导入用户模块和 Runner、`main :: IO ()`，由 Runner 运行 `User.figure` 或指定顶层值。用 lab 项目的 `cabal exec -- ghc --make`、`-package mathdraw-lab`、`-main-is MathDrawDriver.main`、独立 `-odir/-hidir/-o`。若用户显式导入公开 Core，再暴露 mathdraw。启动前确认库已构建。缓存按源文件绝对路径、模式、编译器、包环境、构建参数隔离，驱动内容没变不重写。编译 cwd 与用户程序 cwd 分开，保留用户相对素材路径的语义。
- 默认读 `MATHDRAW_SOCKET`，否则 `/tmp/mathdraw-daemon.sock`。通过 `C.runMathDraw` 建会话。支持复用手动启动的 daemon。自动启动流程只在确认服务不存在且路径由本工具管理时执行，使用项目构建的 `mathdraw daemon --socket PATH`，检查实际握手、启动竞争与退出。用户指定 socket 连接失败要明确报告。测试使用独立临时 socket，清理自己启动的进程，不杀已有服务。
- 未指定输出时使用输入同名 PDF。按最终扩展名选后端，在目标目录创建唯一临时文件并保留扩展名，成功写完和验证后原子替换。失败保留最后成功版本，清除临时文件。首版 PDF 用 Nothing，无 pdf_tex 伴随文件。GLB 属于 Scene3D 层，不从 Box2D 逆推。--preview 成功后才打开一次，阅读器是否自动重载另行实测。

### 6.2 Watch 实验

拆开“发现变动、编译、运行、发布”。先让外部 watcher 能稳定驱动单次命令，再比较 ghcid、常驻 GHCi、GHC 增量 -O0/-O1 和外部 watchexec。参考架构手册热重载命令，将项目环境改成 Lab。ghcid 保留为对照和可选入口。首版内置 watcher 可用标准库轮询，对主文件、本地依赖和声明素材用 mtime_ns、大小及必要的摘要检测，包含原子保存替换、新增依赖和删除恢复。优先用编译器依赖输出，失败时继续监控原文件及本地源目录。

短时间多次保存合并，同一目标最多一轮构建运行，执行期间有新变更只保留最新一代。过时结果不能覆盖更新结果。--on-render 只在新版本发布成功后调用一次，明确回调参数、失败退出策略，禁止隐式 shell 展开。失败继续监听，Ctrl-C 清理子进程。测小二维和密集三维，分别报告冷编译、改参数、改辅助模块、链接、会话、渲染写出、保存到可见文件更新的中位数和范围。预热后各至少五次。保留可用的快速路径，即使原生 watcher 更慢也不要移除 ghcid。


## 7　第四步 · 从实际数学题材扩展工具

沿用前面作品的参数化、拼版和诊断。每个作品有独立文件、默认目标、确定性参数、预期图像与至少一条针对数学内容的自动断言。文件名是建议，若更名须保留映射。一张图换色、变分辨率、换导出格式不另计。

| 作品 | 通过作品引入的能力 | 最小验收 |
|---|---|---|
| 10 PhasePortrait | 平面线性系统、箭头归一化、双向 RK4 流线 | 旋转场与解析圆轨道对照，步长减半误差下降，平衡点停止 |
| 11 GradientContours | 标量等值线、梯度场与色带 | 非临界点检验切向与梯度正交，零向量无 NaN，色带刻度与值域一致 |
| 12 NormalSection | 参数曲面、切平面、法向与法截线 | 用已知曲面检验切向与法向。参考 `examples/core/stress/NormalSectionDemo.hs` |
| 13 WaveSplit | 球体被隐式波面切开、两半分离、侧别说明 | 参考 `examples/core/haskell/SurfaceSplitDemo.hs`，含非零 level。不得把隐式 cutter 当作任意独立等值面网格构造器 |
| 14 TorusKnot | 环面上的纽结及管状扫掠 | 首尾闭合、接缝切向、投影视角下遮挡，显式处理退化截面 |
| 15 NetStudy | 多面体展开、铰链旋转和分步图例 | 参考 `examples/core/stress/DodecaNetDemo.hs`。验边长、铰链两端、折叠及展开状态 |
| 16 OrbitMotion | 独立运动装配图、相机轨迹及逐帧双输出 | 使用下述准备场景流程，验证同帧可复用、可乱序重试与资源回收 |

向量场统一提供积分步长、总步数、边界、近零速度和非有限值的停止理由，绘制箭头的归一化不改变积分方程。曲线闭合须由构造关系或明确条件决定。时间、几何和屏幕误差各自命名。需要新的数值算法时先调查现有库和 Core 是否已能表达。Surface Nets 或额外拓扑算法留在有独立作品驱动的沙盒实验，不能藉此修改几何内核。

**风格复刻**　再选 01、07、12 各生成教材和论文版，保持数学输入不变，换线宽、字体、网格、颜色与留白。检查关闭填充、黑白打印和在不同物理尺寸下的字号。复刻版本计入实验，不重复计作品数量。

### 7.1 动画的真实资源路径

`examples/plain/stress/ObservatoryBuildDemo.hs` 及 `docs/OBSERVATORY.md` 只作行为参考。Lab 直接面向公开 Core。先交付一段可重复生成的短序列和首、中、末帧拼版。帧数及时长可调。视频编码和单文件 SVG 封装不作为建立帧 API 的前提。

```haskell
-- Sketch inside one Draw session
prepared <- C.prepareScene scene
let ids = C.preparedMeshNodes prepared
forM_ samples $ \sample ->
  C.withScope C.ReleaseAll $ do
    let updates = updatesAt ids sample
    box <- C.renderPreparedFrame prepared (viewAt sample) viewport updates
    _ <- C.shipoutPdf (pdfAt sample) (C.PdfSpec C.PdfPreferEmbedded Nothing) box
    C.shipoutSvg (svgAt sample) box
```

- 准备场景存活覆盖全部帧。若在子作用域准备，使用 `TransferToParent` 与 `preparedResource` 正确交接。禁止将失效的节点 ID 用于另一份准备场景。按输入网格顺序关联名称，验证数量和重复名称，不能猜 ID。每帧每节点至多一条更新。
- 时间轴由 Lab 定义。整数帧映射到时间，明确单帧、是否含终点、循环和缓动。先用普通时间函数，明确变换复合顺序及单位后再试 Motion 的 Semigroup。姿态是绝对刚体矩阵，材质为整条替换，未设置取准备时状态。禁止把上一帧当隐式起点。缩放、拓扑变化、动态曲线和可见性没有对应 NodeUpdate 字段，若作品确需改变，单独标记重建路径并测成本。
- 取景可用 `measurePreparedFrame` 采代表帧，固定镜头时验全帧墨迹范围。比较 0→中→末→0 和乱序请求同帧的物理尺寸、关键节点投影及渲染差异，先排除时间戳和生成 ID 对文件摘要的影响。额外验证重复更新、错误矩阵和小预算错误。
- 以首批短序列做冒烟，再循环至少 300 帧测量。保存面板数、local/root 引用、缓存驻留、峰值 RSS、帧耗时分布及输出大小，能从现有 profile 取得的字段与外部测量分列。帧结束不得持续增长局部引用，不要求 RSS 每帧下降。帧清单记录帧号、输入版本、目标、摘要及状态，只有配置相同且文件校验成功才可跳过。中途失败后只重做缺失或无效目标。

## 8　第五步 · 用删除实验复盘

### 8.1 记录真实调用

维护 `lab/evidence/figures.tsv`，每行一幅图，含编号、主题、源路径、目标、输入、依赖、命令、数学断言、产物位置、摘要、自动结果、视觉结果、摩擦点。`api.tsv` 按符号记录模块、实际调用作品、独立场景数、签名变更次数、替代写法、删后改动、决策与理由。区分作者实际日用、AGENT 为功能设计的样例及纯测试。不能把生成 16 份演示称为 16 次真实用户选择。

从演示启动时就保留一栏“最不顺手的一行”。同一行若可用几种风格实现，记录哪种更方便改参数、定位错误、重用局部结果。不要仅以代码最短作为优胜依据。

### 8.2 删除与 Plain 加法对照

首次复盘从高频、低频、近义和易错操作各抽样，合计至少 6 个候选。在临时副本中逐个取消导出或替换调用，重写受影响作品，复跑测试及视觉对照。记录重写行数、额外概念、重复换算、出错机会和运行成本。至少包含绕任意轴旋转、样式组合或标签放置中的一项。不要破坏主工作副本。

在独立对照目录或现有 Plain 示例中选择至少 3 个同题任务，按公开 Plain 接口记录实现差异。对照不得被 Lab 构建或导入。以下是建议分类，最终决策归维护者。

| 去向 | 证据 |
|---|---|
| Plain 加法候选 | 多处重复的薄组合，无新概念类型，直接依赖现有公开能力。5–20 行只是观察尺度 |
| Std 候选 | 在至少三个独立场景复用，调用顺序和签名稳定，删后成本明显，有明确错误语义和正反例 |
| Lab 长期保留 | 日常高价值但领域专用，或写法有争议，需要继续使用 |
| Sandbox / 独立扩展候选 | 成本高、依赖特殊、同一功能仍有竞争路线 |
| 合并或删除 | 近义别名、无独立价值、删除后更容易理解。保留对照记录和迁移实例 |

每个候选都回答使用频率、跨领域性、正交性、删除成本、签名稳定性五个问题。允许复盘结果为零个 Std 候选。允许没有成熟替代的领域工具长期留在 Lab。本轮禁止修改 Plain、建立 Std、引入兼容别名层或将实验默认值写进 Core。

## 9　最终验证与交接

建议按 01–03、04–06、07–09、10–15、16、删减复盘分别留下可独立复验的提交或变更记录。每组结束更新下表。下方为初始状态，编号对应作品，不能以只生成源文件代替实际运行。

| 交付组 | 自动结果 | 实图与视觉 | 核心证据 |
|---|---|---|---|
| 01–03 与单次 CLI | OPEN | 待生成 | 拼版资源交接、脚本与模块、目标选择 |
| 04–06 与实验 A | OPEN | 待生成 | 原始调用计数、两半共享与贴花 |
| 07–09 与实验 B | OPEN | 待生成 | 两种样式等效性、错误行号、标签避让 |
| 10–15 与 watch | OPEN | 待生成 | 数学断言、主题复刻、编辑到预览耗时 |
| 16 与长帧 | OPEN | 待生成 | 乱序帧一致性、预备场景复用、资源回收 |
| 删减与发行隔离 | OPEN | 待核对 | 6 个删除实验、3 个同题对照、默认包清单 |

### 9.1 提供单一复验入口

实现 `lab/scripts/check_lab.py`，从仓库根运行下列目标。脚本名称与参数为本轮需实现的契约，当前快照没有这些命令。

```bash
python3 lab/scripts/check_lab.py --smoke
python3 lab/scripts/check_lab.py --all
python3 lab/scripts/check_lab.py --bench
```

- smoke 包括独立构建、公开导入检查、单元测试、01/04 的 PDF 与 SVG、失败保留旧文件及作用域检查。检测实际测试数和生成文件，不以退出码为唯一证据。
- all 覆盖全部 16 幅作品、脚本/模块双模式、两个竞争实验、两种风格、watch 保存和恢复、目录含空格、无效 target、无效输出格式、显式错误 socket、启动与回收、贴花及帧负例。每次使用隔离输出目录。PDF 用 pdfinfo 核对页数及尺寸，SVG 用 XML 检查根元素、viewBox、非空几何、有限坐标和引用完整性。图像比对固定相机、字体、渲染器和倍率。缺少必要解析器标 BLOCKED，不伪报视觉通过。
- bench 覆盖冷/热编译、单次与共享切分、热重载及长帧。记录样本原值、中位数和范围、工具版本、机器、配置及分辨率。避免与已有 stress 报告跨机比较。缓存命中、RPC 次数、端到端时间分别报告。
- 用独立静态检查覆盖 lab 内的模块边界、英文注释、命名和构建清单，按根规范复核复杂度。核对正式包没有暴露 Internal，默认项目没有新增 Lab 依赖。根脚本仍按 AGENTS 运行 `cabal test mathdraw-test`、`python3 scripts/check_hygiene.py` 和 `python3 scripts/build_all_demos.py --test`。涉及 CLI 验收按仓库规范运行 `python3 scripts/package_release.py` 与 `python3 scripts/test_release.py`，检查默认包未混入实验内容。对会刷新 review 或构建目录的命令用干净副本或隔离输出保护原产物。

### 9.2 完成定义

- [ ] 维护者从 README 可在干净项目中画第一张图、指定另一作品、修改本地模块并实时刷新。
- [ ] 16 张作品有独立数学内容、可复验命令、源码与产物索引。视觉审阅状态真实登记，待审项给出路径和检查重点。
- [ ] 共享求值、样式、诊断和预览各有明确选择、证据与保留的反例，未把候选固化为 Std 设计。
- [ ] 真实 Rust daemon 会话验证资源交接、失败处理、双写与长序列回收。未绕过公开 API。
- [ ] 已执行删减实验和 Plain 对照。提交 `evidence/decisions.md`，按保留、合并、淘汰、候选列出动作。保留维护者日用反馈的空位。
- [ ] 最终列出全部改动、实际执行命令、失败和跳过、性能原值、视觉待审、未完成事项及下一条恢复命令。核对工作树，避免提交生成缓存、私有路径和无关改动。

**停止条件**　本批以可日用的 Lab 和有依据的首次复盘交付。若某项需要维护者裁定，提供最小复现和可选方案，继续其余独立工作。不得靠增加十几个新模块、抽象层或生成更多近似图绕过未达标项。
