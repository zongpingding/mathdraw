# MathDraw Lab 接口使用手册

`mathdraw-lab` 是构建在 `MathDraw.Core` 之上的高阶数学绘图库。本手册按模块整理所有公开接口、核心类型与典型用法，所有签名均以 `lab/src/MathDraw/Lab/` 当前源码为准。

## 导入约定

绝大多数日常脚本只需导入总入口模块即可：

```haskell
import MathDraw.Lab
```

`MathDraw.Lab` 自动 re-export 以下 **13 个模块**：`Base`、`Layout`、`Style`、`Theme`、`Euclid`、`GeometricScene`、`Annotation`、`Calculus`、`Geometry`、`VectorFields`、`Surfaces`、`Topology`、`Animation`。

另外 **2 个专项模块** 按需显式导入：

* `MathDraw.Lab.Formula`（多后端公式渲染与实时 TeX 会话）
* `MathDraw.Lab.Runner`（批处理导出、并行动画渲染与 CLI 驱动）

内部算法模块（`MathDraw.Lab.Internal.*`：`Diagnostic`、`Plot2D`、`Mat4`、`Eval3D`、`GeoSolver`、`WuProver`、`LabelPlacer`）仅供库内部使用，不对外暴露。

---

## 1. `MathDraw.Lab.Base` — 核心类型、管道与配色

所有二维与三维成品图统一表示为 `type Figure = C.Draw C.Box2D`。

| 分类 | 接口 | 说明 |
| :--- | :--- | :--- |
| 核心类型与管道 | `Figure`、`(\|>)`、`((>>>))` | `Figure` 为 `C.Draw C.Box2D`；`\|>` 用于正向流式管道组合（如 `plot f (-3, 3) \|> withGrid \|> render2d`）。 |
| 资源作用域 | `panelScope :: Figure -> Figure` | 为单个子图隔离临时资源生命周期。 |
| 颜色与描边 | `rgb`、`rgba`、`strokeOf`、`dashedStroke` | 构造颜色（`[0, 1]` 分量）以及实线/虚线 `C.StrokeStyle`。 |
| 内置调色板 | `inkBlack`、`slateGray`、`gridGray`、`axisGray`、`steelBlue`、`crimsonRed`、`forestGreen`、`warmAmber`、`paperWhite` | 开箱即用的出版级基础色。 |
| 诊断辅助 | `callerLocation`、`labError` | 附带 `HasCallStack` 源码位置的错误报告。 |

---

## 2. `MathDraw.Lab.Layout` — 多子图拼装排版

支持对已生成的 `C.Box2D`（纯函数版）或 `Figure`（单子版 `M` 后缀）进行水平、垂直与网格排版。

| 接口 | 签名 | 说明 |
| :--- | :--- | :--- |
| `hstack` / `vstack` | `[C.Box2D] -> C.Box2D` | 紧凑水平/垂直拼接。 |
| `hstackSep` / `vstackSep` | `Double -> [C.Box2D] -> C.Box2D` | 带间距（pt）的水平/垂直拼接。 |
| `hstackM` / `vstackM` | `[Figure] -> Figure` | `Figure` 版本的水平/垂直拼接。 |
| `hstackSepM` / `vstackSepM` | `Double -> [Figure] -> Figure` | 带间距（pt）的 `Figure` 水平/垂直拼接。 |
| `gridM` / `gridSepM` | `Int -> [Figure] -> Figure` / `Int -> Double -> Double -> [Figure] -> Figure` | 按指定列数排成多行网格（`gridSepM cols colGap rowGap`）。 |

---

## 3. `MathDraw.Lab.Style` — 局部样式覆盖

采用 `Setting a`（`Inherit | Set a`）单子/幺半群语义，支持用 `<>` 局部覆盖样式字段。

| 接口 | 说明 |
| :--- | :--- |
| `StyleSpec`、`emptyStyle`、`defaultTheme2D` | 二维样式规格与默认值。 |
| `fill`、`noFill`、`stroke`、`noStroke` | 控制填充色与描边色。 |
| `strokeWidth`、`opacity`、`dashed`、`solidLine` | 控制线宽（pt）、透明度与虚线样式。 |
| `validateStyle`、`resolveStyle`、`resolveMaterial3D` | 校验颜色合法性，并将 `StyleSpec` 解析为 `ResolvedStyle` 或三维材质。 |

---

## 4. `MathDraw.Lab.Theme` — 两层出版级视觉主题

将**全局图形语法**（`FigureTheme`）与**二维坐标壳层**（`PlotChrome`）解耦，均支持 `<>` 组合覆盖。

### Layer 1：全局图形语法（`FigureTheme`）

* **线宽阶梯**：`StrokeScale` 及三套预设 `tikzStrokeScale`、`monographStrokeScale`、`scientificStrokeScale`。
* **调色与排版**：`FigurePalette`、`TypographyMode`（`TypoTeXMath` / `TypoSans`）、`ArrowTip`、`figureAccent :: FigureTheme -> Int -> C.Color`、`figureMonographDash :: Int -> [Double]`。

### Layer 2：可组合坐标壳层（`PlotChrome`）

使用 `emptyChrome` 为起点，用 `<>` 任意拼装：

* **坐标轴布局**：`axesOrigin`（原点十字轴）、`axesBoxed`（四边框）、`axesHalfOpen`（左/下开放轴）。
* **箭头与刻度**：`arrowsNone` / `arrowsPositive` / `arrowsBoth`、`ticksStraddle` / `ticksOutside`、`axisOvershoot`、`tickHalfLength`。
* **网格、刻度底纹与图例**：`gridOff` / `gridMajor`、`tickBgTransparent` / `tickBgHalo`、`legendOff` / `legendBox`。
* **解析**：`resolvePlotChrome :: PlotChrome -> PlotChrome -> ResolvedPlotChrome`。

### Layer 3：开箱即用出版预设（`PlotTheme`）

* `themeTextbook`：教材风格（原点轴、stealth 箭头、透明刻度底纹、TeX 数学字体）。
* `themeMonograph`：黑白印刷专著风格（单色墨黑 + 自动虚线层级区分多曲线）。
* `themeScientific`：科研论文风格（四边框、无衬线、主网格、图例盒）。

---

## 5. `MathDraw.Lab.Calculus` — 二维微积分与函数绘图

典型流水线：`plot f (a, b) |> addCurveAuto ... |> withPlotTheme themeTextbook |> render2d`。

| 分类 | 接口 | 说明 |
| :--- | :--- | :--- |
| 创建与加曲线 | `plot`、`plotWith`、`addCurve`、`addCurveAuto`、`addCurveStyled` | 创建 `Plot2D` 并叠加多条曲线；`addCurveAuto` 自动按当前主题分配颜色或虚线层级。 |
| 阴影与标点 | `addShadedIntegral`、`addPointMarker` | 绘制定积分填充区域与离散点标记。 |
| 数学标注 | `addMathLabel`、`labelAt`、`labelOnCurve` | `labelAt` 与 `labelOnCurve` 支持直接在曲线/坐标旁放置 LaTeX 公式标注。 |
| 主题与外观 | `withPlotTheme`、`withChrome`、`withTheme`、`withViewport` | 绑定出版主题、局部覆盖 `PlotChrome` 与画布尺寸（pt）。 |
| 坐标与结构 | `withXRange`、`withYRange`、`withXTicks`、`withYTicks`、`withAxes`、`withGrid`、`withTitle`、`withLabels`、`withLegend` | 配置坐标范围、刻度、标题、轴名与图例。 |
| 奇点处理 | `withAsymptotes`、`withDiscontinuities` | 绘制竖直渐近线并在间断点处自动断开曲线避免错误连线。 |
| 渲染 | `render2d :: Plot2D -> Figure` | 生成最终矢量 `Figure`。 |

---

## 6. `MathDraw.Lab.Euclid` — 二维尺规作图、反演、双曲几何与自动避让

### 纯几何构造

* **向量与变换**：`dist2`、`midpoint2`、`lerp2`、`unit2`、`perp2`、`projectOntoLine`、`reflectOverLine`、`parallelThrough`、`squareFromEdge`。
* **交点计算**：`interLL`（两直线）、`interLC`（直线与圆双交点）、`interLCNextTo`（距参考点更近的交点）、`interLCOther`（排除已知交点取另一交点）。
* **圆反演与双曲几何**：`invertPoint`、`invertCircle`、`poincareGeodesic`（庞加莱单位圆盘正交测地弧）。
* **三角形心与特殊三角形**：`centroid`、`circumcenter`、`orthocenter`、`eulerCenter`、`incenter`、`lemoinePoint`、`excenters`、`spiekerCenter`、`medialTriangle`、`incentralTriangle`、`symmedianTriangle`、`ninePointCircle`、`excircle`。

### 主题化作图原语与自动标签避让

* **场景构建与渲染**：`euclidScene th bounds viewport items` + `renderEuclid`。
* **图形原语**：`euSegment`、`euDashed`、`euPolygon`、`euFillPolygon`、`euFillEvenOdd`、`euCircle`、`euFillCircle`、`euSemicircle`、`euLineInCircle`、`euPoincarePoly`。
* **圆内外裁切**：`euClipCircleIn`、`euClipCircleOut`（基于 `OverlayGroup` 精确裁切子图元）。
* **记号与点**：`euPoint`、`euHollowPoint`、`euRightAngle`、`euSegmentMark`。
* **标签排版**：
  * 手动方位：`euLabel`（配合 `LabelPos` 8 方位）、`euCenterLabel`。
  * **全自动避让**：`euAutoLabel :: Double -> C.Color -> C.Pt2 -> String -> EuclidItem` 与 `euAutoLabels :: Double -> C.Color -> [(C.Pt2, String)] -> [EuclidItem]`——直接读取真实 LaTeX 包围盒，自动感知全图所有点、线段、圆周与边界，经 3 环 16 方位模拟退火实现密集标签零遮挡（必要时自动补细灰引线）。

---

## 7. `MathDraw.Lab.GeometricScene` — 声明式几何约束求解与吴方法自动证明

受 Wolfram `GeometricScene` 启发的纯 Haskell 混合符号-数值引擎（前向对偶数 LM 求解器 + Ritt–Wu 特征列自动定理证明器）。

| 分类 | 接口 | 说明 |
| :--- | :--- | :--- |
| 场景与变量 | `emptyScene`、`GeometricScene` (`SceneSpec`)、`PtVar`、`CircVar`、`ScalarVar` | 声明点、圆、标量自由变量。 |
| 添加实体 | `addFreePoint` / `addFreePointNamed`、`addFixedPoint` / `addFixedPointNamed`、`addFreeCircle` / `addFreeCircleNamed`、`addFixedCircle`、`addFreeScalar` | 自由/固定几何实体注册，命名实体可参与自动猜想发现与证明。 |
| 未约束参数与步骤 | `addUnconstrainedPoint`、`addUnconstrainedScalar`、`addStep`、`sceneSteps`、`scenePointNames`、`sceneCircleNames` | 对应 `UnconstrainedParameters`（供 `RandomInstance` 随机采样）与 `GeometricStep`。 |
| 声明式约束（`Constraint`） | `CFixPoint`、`CFixCircle`、`CFixCircleCenter`、`CFixScalar`、`CDistEq`、`CEqualDist`、`CRatioEq`、`CMidpoint`、`CCollinear`、`CParallel`、`CPerpendicular`、`CConcyclic`、`CAngleEq`、`CAngleVal`、`CConvex`、`CCongruentTri`、`CSimilarTri`、`COnCircle`、`CTangentLineSigned`、`CTangentExt`、`CTangentInt`、`CInDisk`、`CInTriangle`、`COnSegment`、`CEqualExpr`、`CPositiveRadius`、`CPositiveArea`、`CDistMin` | 覆盖相切、共线、共圆、角度、全等、相似、凸性、区域内点与符号表达式相等。 |
| 数值求解与随机采样 | `defaultSolveConfig`、`solveScene`、`randomInstance`、`randomInstances`、`solvedPoint`、`solvedCircle`、`solvedScalar` | 多起点 LM 阻尼最小二乘求解与随机实例批量生成。 |
| 符号量求值与断言校验 | `GeoExpr`（`ExprDist`、`ExprAngle`、`ExprArea`、`ExprRadius` 及四则运算）、`geometricSolveValue`、`geometricSolveValues`、`GeoPredicate`、`geometricTest`、`TestOutcome` | 对应 `GeometricSolveValues` 与 `GeometricTest`。 |
| 自动发现 + 吴方法证明 | `findGeometricConjectures`、`formatConjecture`、`provePredicate`、`proveConjecture`、`findAndProveConjectures`、`ProofResult`、`ProvedConjecture`、`isProved` | 先跨多组随机实例自动筛出恒成立猜想，再用吴方法（Ritt–Wu 三角化 + 精确伪余）给出严格代数证明及非退化前提。 |
| 内置著名定理场景 | `sceneMalfatti`、`sceneVarignon`、`sceneEulerLine`、`sceneSimsonLine` | 开箱即用的经典定理声明式场景。 |

---

## 8. `MathDraw.Lab.Annotation` — 二维通用标注与避让

供 `Calculus`、`VectorFields` 等通用二维画布使用的轻量标签避让工具。

* **测量**：`measureFormula :: C.Color -> String -> C.Draw MeasuredLabel`、`measureText :: Double -> C.Color -> String -> C.Draw MeasuredLabel`。
* **排版与渲染**：`Rect2D`、`LabelSpec`、`PlacedLabel`、`rectsOverlapArea`、`placeLabels`、`renderPlacedLabels`。

---

## 9. `MathDraw.Lab.VectorFields` — 向量场、流线与等高线

| 分类 | 接口 | 说明 |
| :--- | :--- | :--- |
| 数值计算 | `defaultIntegrateSpec`、`integrateRK4Dir`、`integrateStreamline`、`sampleVectorGrid`、`marchingSquares`、`finiteDiffGrad`、`colorRamp` | RK4 双向流线积分、规则网格向量采样、Marching Squares 等高线提取与有限差分梯度。 |
| 画布构建 | `fieldPlot2d`、`withFieldArrows`、`withStreamlines`、`withContours`、`withColorbar`、`withFieldTitle`、`withFieldLabels`、`withFieldViewport`、`withFieldPoints` | 流式配置向量箭头、流线、等高线、色带与奇点标记。 |
| 渲染 | `renderField2d :: FieldPlot2D -> Figure` | 输出二维场图 `Figure`。 |

---

## 10. `MathDraw.Lab.Geometry` — 三维建模、布尔运算与剖分渲染

| 分类 | 接口 | 说明 |
| :--- | :--- | :--- |
| 三维变换 | `Axis`、`Transform3D`、`identity3d`、`translate3d`、`scale3d`、`rotate3d`、`rotateAxis3d`、`mirror3d`、`compose3d`、`transformMatrix`、`transformShape` | 刚体/仿射变换构造与组合。 |
| 基础几何体与扫掠 | `curve3d`、`curve3dWithTangents`、`circleProfile`、`sweep`、`sweepWith`、`cylinder`、`cylinderAt`、`sphere`、`sphereAt` | 参数曲线、圆截面扫掠与常见解析实体。 |
| 布尔与平面剖分 | `planeZ`、`planeFromNormalPoint`、`planeCutter`、`planeCutterWith`、`defaultSplitSpec`、`defaultBoolSpec`、`differenceWith`、`unionWith`、`intersectWith`、`cutBy`、`lowerHalf`、`upperHalf`、`negativeHalf`、`positiveHalf` | CSG 布尔运算与剖分前后半体提取。 |
| 作用域与贴花 | `withShape`、`withShapeIn`、`withSplit`、`withSplitIn`、`wrapFormula`、`wrapFormulaWith` | 共享网格句柄避免重复计算，支持曲面公式贴花。 |
| 场景项与渲染 | `solid`、`solidAt`、`line3d`、`line3dHidden`、`arrow3d`、`decal3d`、`label3d`、`titleOverlay2d`、`scene3d`、`matteMaterial`、`glossyMaterial`、`silhouetteOutline`、`cameraFrom`、`defaultLighting`、`defaultRender`、`defaultView`、`render3d` | 组装 3D 场景与 2D 叠加层并渲染成 `Figure`。 |
| 底层互操作 | `shapeFromDraw`、`itemFromDraw`、`transformFromMat4` | 与 `MathDraw.Core` 底层原语无缝桥接。 |

---

## 11. `MathDraw.Lab.Surfaces` — 参数曲面与隐式标量场

* **参数曲面与微分几何**：`paramSurfaceDual`（基于对偶数自动微分计算精确法向量）、`surfacePointNormal`、`tangentPlanePatch`。
* **隐式场与布尔平滑**：`implicitCutter`、`sampleField3D`、`blendField3D`、`smin`（多项式平滑最小值）。
* **相机拟合**：`fitOrthoCamera`（按包围盒自动计算正交相机参数）。

---

## 12. `MathDraw.Lab.Topology` — 环面、纽结与多面体展开

* **环面与环面纽结**：`torusSurface`、`torusKnotPoint`、`torusKnotCurve`、`closedSweep`。
* **多面体展开动画**：`Hinge`、`PolyNet`、`dodecahedronNet`、`unfoldTransforms`、`verifyNetEdges`、`polyNetItems`。

---

## 13. `MathDraw.Lab.Animation` — 时间线、3D Rig 与离线动画

* **时间与缓动**：`Easing`、`Timeline`、`defaultTimeline`、`applyEasing`、`frameProgress`、`frameTime`。
* **运动组合**：`Motion`、`stillMotion`、`translateMotion`、`spinMotion`。
* **3D 刚体 Rig 增量更新**：`NamedSolid`、`PreparedRig`、`FrameUpdate`、`prepareRig`、`resolveUpdates`、`renderRigFrame`、`measureRigFrame`、`renderTriptych`、`shipoutRigMdva`。

---

## 14. `MathDraw.Lab.Formula` — 多后端公式排版（需显式导入）

* **快速渲染**：`latex`、`typst`、`liftSimple`。
* **实时 TeX 会话与回放**：`TeXConfig`、`TeXSession`、`withTeXSession`、`realtimeTeX`、`fromRecording`。
* **格式转换**：`Formula`、`FormulaMetrics`、`FormulaItem`、`FormulaError`、`formulaToOverlay`、`formulaToBox`、`formulaToPaths`。

---

## 15. `MathDraw.Lab.Runner` — 导出与 CLI 驱动（需显式导入）

* **环境探测**：`daemonSocketFromEnv`、`mathdrawBinFromEnv`、`defaultMdvaSpec`。
* **单图导出**：`exportFigure`、`exportFigureBoth`、`runFigure`。
* **动画导出（串行 / 并行）**：`wrapMdvaHtml`、`exportAnimMdva`、`exportAnimMdvaPar`、`exportAnimMdvaParWith`、`exportAnimHtml`、`exportAnimHtmlPar`、`exportAnimHtmlParWith`、`runAnimHtml`、`runAnimHtmlPar`、`runAnimHtmlParWith`。