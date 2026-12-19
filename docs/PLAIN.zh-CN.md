# MathDraw Plain 格式库参考（`MathDraw.Plain`）

> English version: [`PLAIN.md`](PLAIN.md)

`MathDraw.Plain` 是直接构建在 `MathDraw.Core` 之上的单文件 Haskell2010 格式层（零 `LANGUAGE` 扩展），提供与 `mathdraw-core` 对齐的规范默认参数、纯记录管道运算符、三维向量/平面/矩阵代数、解析采样辅助函数与二维盒排版组合子。

## 1. 架构与模块接口

`MathDraw.Plain` 遵循 `plain.tex` 的定位：面向日常数学与工程绘图的轻量格式层，直接构建在 `MathDraw.Core` 微核之上，独立于未来的 `MathDraw.Std` 格式（两者互不依赖）。

> **两份手册怎么配合使用？** 日常绘图优先直接使用 `MathDraw.Plain`（本手册）；仅在需要底层不可约原语或查阅完整记录字段列表时再查 [`PRIMITIVES.zh-CN.md`](PRIMITIVES.zh-CN.md)。绘制教科书/论文示意图的常见范式与避坑技巧（正交布局相机、居中标注、任意斜平面与绕序排查）见 [`COOKBOOK.zh-CN.md`](COOKBOOK.zh-CN.md)。

- **单行导入入口**：`import MathDraw.Plain` 完整重导出 `MathDraw.Core`、`MathDraw.Core.Tuning` 与 `MathDraw.Core.Dual`，并同时提供全部 100 个 `Plain` 辅助符号。
- **原生 Core 载体**：所有 `Plain` 辅助函数构造或变换的都是标准 `MathDraw.Core` 值（`Mesh3D`、`Curve3D`、`Scene3D`、`ViewSpec`、`Box2D`、`Draw a`）。可随时与底层 `Core` 原语及记录构造子自由混用，无需任何转换。
- **零命名冲突**：`Core` 保留大写数据构造子与底层原语名；`Plain` 统一采用小写前缀（`default*`、`v*`、`plane*`、`mat*`、`stroke*`、`sil*`、`with*`、`*Node`、`sample*`）。

### 设计约定

- **场景与视图分离**：`Scene3D` 仅承载三维几何、贴图、标注、标记与二维叠层（`Monoid` 即列表拼接）；`ViewSpec` 承载相机、光照、渲染可见性/雾效与可选 `TuningSpec`。`(|>)` 仅用于纯记录链式变换，不会向 `Scene3D` 引入隐式可变状态。
- **原点居中几何默认**：`defaultCylinder`、`defaultSphere` 与 `defaultCone` 均以原点 `(0.0, 0.0, 0.0)` 为中心。
- **仅不透明轮廓默认**：`defaultRender` 对曲线采用 `HiddenLine`，对网格轮廓采用 `OpaqueOnly`，与标准出版级消隐配置一致。
- **参数顺序**：纯修改器（`with*`、`withAlpha`、`mixColor`、`vScale`、`vLerp`、`hcatSep`、`vcatSep`、`padBox`）均以配置参数在前、目标值在后，便于配合 `(|>)` 链式书写与部分应用。

### 快速上手：从零到第一张图

仅用几行代码即可画出一条线段与一个空间三角形并导出 PDF：

```haskell
module Main (main) where

import MathDraw.Plain

main :: IO ()
main = runMathDrawDefault work >>= either (error . show) pure
  where
    work = do
      tri <- meshPolyhedron [(0, 0, 0), (1.4, 0, 0), (0.5, 1.2, 0.8)] [[0, 1, 2]]
      let scene = seg3d (strokeSolid ink 1.0) Nothing (-1, 0, 0) (1.6, 0, 0)
               <> meshNode tri defaultMaterial (silSolid (strokeSolid ink 0.8))
      panel <- renderScene defaultView (Viewport (mm 80) (mm 60)) scene
      shipoutPdf "first.pdf" Nothing panel
```

### 完整示例：平面剖切与管道组合

```haskell
module Main (main) where

import MathDraw.Plain

build :: FilePath -> Draw ()
build outPdf = do
  cyl <- meshCylinder defaultCylinder { cylCenter = (1.0, 0.0, 0.0) }
  cut <- meshSplit defaultSplit { splitSolver = SolverLightCut } (PlaneCutter (planeXY 0.65) defaultPlaneCut) cyl

  let mat = defaultMaterial
        |> withBaseColor (rgba 0.70 0.78 0.87 0.56)
        |> withTransparency PerSheetGroup
      sil = silSolid (strokeSolid (rgba 0.14 0.18 0.24 0.90) 0.75)
      scene = meshNode (cutLower cut) mat sil
           <> meshNodeAt (matTranslate (0.0, 0.0, 0.65)) (cutUpper cut) mat sil
      view = defaultView
        |> withCamera defaultCamera
        |> withTuning (Just defaultTuning { tunPanelBorderWidthPt = 0.0 })

  panel <- renderScene view (Viewport (mm 80) (mm 90)) scene
  shipoutPdf outPdf Nothing panel

main :: IO ()
main = runMathDrawDefault (build "review/demo.pdf") >>= either (error . show) pure
```

## 2. 导出符号清单

### 2.1 重导出模块与管道运算符（3 模块 + 1）

```haskell
module MathDraw.Core
module MathDraw.Core.Tuning
module MathDraw.Core.Dual

infixl 8 |>
(|>) :: a -> (a -> b) -> b
```

- `(|>)` 为左结合反向函数应用（`x |> f = f x`），优先级为 8，高于 `(<>)`（`infixr 6`）而低于函数应用，可在 `Scene3D` 组合表达式中直接内联链式记录修改而无需额外括号。

### 2.2 物理单位与颜色（12）

```haskell
pt   :: Double -> Double
mm   :: Double -> Double
cm   :: Double -> Double
inch :: Double -> Double

rgb       :: Double -> Double -> Double -> Color
rgba      :: Double -> Double -> Double -> Double -> Color
gray      :: Double -> Color
withAlpha :: Double -> Color -> Color
mixColor  :: Double -> Color -> Color -> Color
black     :: Color
white     :: Color
ink       :: Color
```

- 单位换算函数将物理长度转换为 PostScript 点（`1 inch = 72 pt`，`1 mm = 72 / 25.4 pt`，`1 cm = 72 / 2.54 pt`）。
- `rgb` 与 `gray` 生成不透明 sRGB 颜色（`alpha = 1.0`）；`rgba` 是 `Color` 的同义词。
- `mixColor t c1 c2` 对全部四个 RGBA 分量做线性插值（`(1 - t) * c1 + t * c2`）。
- `ink` 为出版级深墨色（`Color 0.11 0.14 0.19 1.0`）。

MathDraw 接口的 `pt` 为 PostScript 点（bp）。在 TeX 中同尺寸对应 `bp`。1 in = 72 bp = 72.27 TeX pt。

### 2.3 三维向量、平面与 4×4 变换（24）

```haskell
-- 3D vector algebra (9)
vAdd    :: Vec3 -> Vec3 -> Vec3
vSub    :: Vec3 -> Vec3 -> Vec3
vScale  :: Double -> Vec3 -> Vec3
vDot    :: Vec3 -> Vec3 -> Double
vCross  :: Vec3 -> Vec3 -> Vec3
vNormSq :: Vec3 -> Double
vNorm   :: Vec3 -> Double
vUnit   :: Vec3 -> Vec3
vLerp   :: Double -> Vec3 -> Vec3 -> Vec3

-- Planes ax + by + cz + d = 0 (4; 任意斜平面请直接用 planeFromPointNormal)
planeXY              :: Double -> Plane3D
planeXZ              :: Double -> Plane3D
planeYZ              :: Double -> Plane3D
planeFromPointNormal :: Pt3 -> Vec3 -> Plane3D

-- Column-major 4x4 affine matrices (11)
matIdentity   :: Mat4
matTranslate  :: Vec3 -> Mat4
matScale      :: Double -> Mat4
matScaleXYZ   :: Vec3 -> Mat4
matRotateX    :: Double -> Mat4
matRotateY    :: Double -> Mat4
matRotateZ    :: Double -> Mat4
matRotateAxis :: Vec3 -> Double -> Mat4
matMul        :: Mat4 -> Mat4 -> Mat4
matApplyPt    :: Mat4 -> Pt3 -> Pt3
matApplyVec   :: Mat4 -> Vec3 -> Vec3
```

- 当输入向量模长 `<= 1.0e-12` 时，`vUnit` 返回 `(0.0, 0.0, 0.0)` 以避免产生 `NaN`。
- `planeXY z0`、`planeXZ y0` 与 `planeYZ x0` 分别表示法向沿正坐标轴的平面 `z = z0`、`y = y0`、`x = x0`；`planeFromPointNormal p n` 会通过 `vUnit` 归一化 `n`。
- 所有 `mat*` 构造器均返回合法的 16 元列主序仿射矩阵，可直接传给 `meshTransform`、`meshInstanced`、`meshNodeAt`、`renderScene`、`shipoutGlb` 与 `unwrapUV`。旋转角单位为弧度；`matRotateAxis` 使用罗德里格斯旋转公式，并在零轴向量时退化为 `matIdentity`。
- `matMul a b` 计算标准矩阵乘积 `a * b`（先施加 `b`，再施加 `a`）。`matApplyPt` 施加完整仿射变换（含平移），`matApplyVec` 仅施加左上角 3×3 线性部分。

### 2.4 规范默认记录（22）

```haskell
defaultCamera     :: CameraSpec
defaultLighting   :: LightingSpec
defaultRender     :: RenderSpec
defaultTuning     :: TuningSpec
defaultView       :: ViewSpec
defaultMaterial   :: MaterialSpec
defaultSilhouette :: SilhouetteSpec
defaultCylinder   :: CylinderSpec
defaultSphere     :: SphereSpec
defaultCone       :: ConeSpec
defaultLoft       :: LoftSpec
defaultExtrude    :: ExtrudeSpec
defaultSweep      :: SweepSpec
defaultRevolve    :: RevolveSpec
defaultSplit      :: SplitSpec
defaultPlaneCut   :: PlaneCutSpec
defaultImplicitCut :: ImplicitCutSpec
defaultBool       :: BoolSpec
defaultMeshImport :: MeshImportSpec
defaultFlatten    :: AssetFlattenSpec
defaultTextSpec   :: TextLayoutSpec
defaultWrap       :: WrapSpec
defaultWrapStyle  :: WrapStyle
defaultSsi        :: SsiSpec
```

| 符号 | 类型 | 默认字段值 |
| --- | --- | --- |
| `defaultCamera` | `CameraSpec` | `eye=(7.4, 5.4, 3.6)`、`target=(0.95, 0.0, 0.32)`、`fov=35.0`、`ortho=Nothing`、`near=Nothing`、`far=Nothing` |
| `defaultLighting` | `LightingSpec` | `dir=(1.2, 1.0, 2.0)`、`ambient=0.34`、`diffuse=0.66` |
| `defaultRender` | `RenderSpec` | `curveVisibility=HiddenLine`、`outlineVisibility=OpaqueOnly`、`bgColor=Nothing`、`renderFog=Nothing` |
| `defaultTuning` | `TuningSpec` | 与 Rust `TuningSpec::default()` 完全一致（`hlrRayBias=0.0025`、`hlrRayBiasMin=0.012`、`hlrPierceEps=1e-4`、`silOpenRayBias=0.004`、`silSmoothNormBias=0.0015`、`silSmoothViewBias=0.0004`、`silCornerSplitDeg=41.4`、`silSimplifyPt=0.35`、`rasterMaxPx=420`、`antiSeamBevelPt=0.18`、`panelBorderWidthPt=0.5`） |
| `defaultView` | `ViewSpec` | `ViewSpec defaultCamera defaultLighting defaultRender Nothing` |
| `defaultMaterial` | `MaterialSpec` | `base=Color 0.70 0.78 0.87 0.56`、`back=Nothing`、`spec=0.18`、`shininess=24.0`、`crease=32.0`、`cel=Nothing`、`meshEdge=Nothing`、`transparency=PerSheetGroup`、`shading=Faceted` |
| `defaultSilhouette` | `SilhouetteSpec` | `visibleOutline=Nothing`、`hiddenOutline=Nothing` |
| `defaultCylinder` | `CylinderSpec` | `center=(0, 0, 0)`、`radius=1.0`、`zMin=-2.0`、`zMax=2.0`、`uSegs=48`、`vSegs=12`、`capped=True` |
| `defaultSphere` | `SphereSpec` | `center=(0, 0, 0)`、`radius=2.0`、`uSegs=48`、`vSegs=24` |
| `defaultCone` | `ConeSpec` | `center=(0, 0, 0)`、`bottomRadius=1.0`、`topRadius=0.0`、`height=2.0`、`uSegs=48`、`vSegs=12`、`capped=True`、`twist=0.0` |
| `defaultLoft` | `LoftSpec` | `uSegs=32`、`vSegs=1`、`closedU=True`、`capped=True` |
| `defaultExtrude` | `ExtrudeSpec` | `height=1.0`、`vSegs=1`、`capped=True` |
| `defaultSweep` | `SweepSpec` | `capped=True`、`closed=Nothing`、`eps=1e-4` |
| `defaultRevolve` | `RevolveSpec` | `clampFull=True`、`closedV=False` |
| `defaultSplit` | `SplitSpec` | `solver=SolverAuto`、`creaseAngleDeg=32.0` |
| `defaultPlaneCut` | `PlaneCutSpec` | `cap=True`、`planeEps=1e-8` |
| `defaultImplicitCut` | `ImplicitCutSpec` | `edgeLength=Nothing`、`level=0.0`、`tolerance=Nothing` |
| `defaultBool` | `BoolSpec` | `solver=SolverAuto`、`creaseAngleDeg=35.0` |
| `defaultMeshImport` | `MeshImportSpec` | `creaseAngleDeg=35.0`、`recomputeNormals=False`、`normalizeUnit=True` |
| `defaultFlatten` | `AssetFlattenSpec` | `curveSteps=10`、`miterMinCos=0.35` |
| `defaultTextSpec` | `TextLayoutSpec` | `flatten=defaultFlatten`、`fontPath=Nothing` |
| `defaultWrap` | `WrapSpec` | `lift=0.015`、`subdivMax=0.04` |
| `defaultWrapStyle` | `WrapStyle` | `opacity=1.0`、`tint=Nothing`、`backPolicy=HideBack` |
| `defaultSsi` | `SsiSpec` | `bbox=((-2.5, -2.5, -2.5), (2.5, 2.5, 2.5))`、`gridRes=24`、`stepSize=Nothing`、`maxSubdiv=12`、`tol=1e-10`、`maxSteps=4000` |

- `defaultView` 默认设置 `viewTuning = Nothing`。`mathdraw-daemon` 在计算渲染缓存键前会通过 `unwrap_or_default()` 归一化，因此 `Nothing` 与 `Just defaultTuning` 在语义和缓存键上完全等价（不会造成双倍缓存）。日常推荐保留 `Nothing`，需要局部覆写调优字段时使用 `Just defaultTuning { ... }`。

### 2.5 画笔、轮廓与场景节点构造器（16）

```haskell
strokeSolid      :: Color -> Double -> StrokeStyle
strokeDashed     :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDotted     :: Color -> Double -> Double -> StrokeStyle

silSolid         :: StrokeStyle -> SilhouetteSpec
silBoth          :: StrokeStyle -> StrokeStyle -> SilhouetteSpec
noSilhouette     :: SilhouetteSpec

meshNode         :: Mesh3D -> MaterialSpec -> SilhouetteSpec -> Scene3D
meshNodeAt       :: Mat4 -> Mesh3D -> MaterialSpec -> SilhouetteSpec -> Scene3D
curveNode        :: Curve3D -> StrokeStyle -> Maybe StrokeStyle -> Scene3D
poly3d           :: StrokeStyle -> Maybe StrokeStyle -> [Pt3] -> Scene3D
seg3d            :: StrokeStyle -> Maybe StrokeStyle -> Pt3 -> Pt3 -> Scene3D
doubleArrowCurve :: StrokeStyle -> Maybe StrokeStyle -> MarkerKind -> [Pt3] -> Scene3D
wrappedNode      :: Wrapped3D -> Scene3D
labelNode        :: Label3D -> Scene3D
marker3dNode     :: Marker3D -> Scene3D
overlayNode      :: Overlay2DLayer -> Scene3D
```

- `strokeDotted c w gap` 将虚线模式设为 `[w, gap]`（点长等于线宽）。
- `meshNode` 以 `matIdentity` 放置网格；`meshNodeAt xf` 设置 `nodeTransform = xf` 而不烘焙顶点。
- `curveNode`、`poly3d` 与 `seg3d` 构造标准非工程线 `CurveNode`（`curveEngineering = False`、`curveColors = Nothing`、`curveMarkers = []`）。若需工程中心线、逐顶点曲线着色或自定义标记，请直接构造 `CurveNode`。
- `doubleArrowCurve vis hid mk pts` 在 `pts` 两端放置朝外箭头：`ConeMarker3D` 直接复用引擎原生双端箭杆裁剪，二维 `ArrowMarker` 则附加一条零透明度反向伴随曲线以保证主线只绘制一次。

**注意：`meshNode` 与 `meshNodeAt` 返回 `Scene3D`，不是 `MeshNode` 记录。需要记录时使用 `MeshNode` 构造器。**

`Overlay2DLayer` 没有 `Monoid` 实例。用 `mconcat (map overlayNode layers)` 合成场景，场景保留列表顺序和每层独立的裁剪域。PDF 与 SVG 先绘制位图贴片，再绘制矢量叠层。[符号速查](SYMBOLS.md)

### 2.6 记录修改器（14）

```haskell
-- MaterialSpec modifiers (6)
withBaseColor    :: Color -> MaterialSpec -> MaterialSpec
withBackColor    :: Maybe Color -> MaterialSpec -> MaterialSpec
withShading      :: ShadingMode -> MaterialSpec -> MaterialSpec
withTransparency :: TransparencyMode -> MaterialSpec -> MaterialSpec
withMeshEdge     :: Maybe MeshEdge -> MaterialSpec -> MaterialSpec
withSpecular     :: Double -> MaterialSpec -> MaterialSpec

-- ViewSpec modifiers (4)
withCamera       :: CameraSpec -> ViewSpec -> ViewSpec
withLighting     :: LightingSpec -> ViewSpec -> ViewSpec
withRender       :: RenderSpec -> ViewSpec -> ViewSpec
withTuning       :: Maybe TuningSpec -> ViewSpec -> ViewSpec

-- RenderSpec modifiers (2)
withBgColor      :: Maybe Color -> RenderSpec -> RenderSpec
withFog          :: Maybe FogSpec -> RenderSpec -> RenderSpec

-- CameraSpec modifiers (2)
withOrtho        :: Double -> CameraSpec -> CameraSpec
withClip         :: Double -> Double -> CameraSpec -> CameraSpec
```

- 每个修改器更新目标记录的一到两个字段，专为 `(|>)` 管道链式调用设计（例如 `defaultMaterial |> withBaseColor c |> withShading Gouraud`）。
- `withOrtho hh` 设置 `camOrthoHalfHeight = Just hh`；`withClip near far` 同时设置 `camNear = Just near` 与 `camFar = Just far`。

### 2.7 解析与数值参数采样（4）

```haskell
sampleSurface    :: (Dual -> Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> (Double, Double) -> (Int, Int) -> (Bool, Bool) -> Draw Mesh3D
sampleSurfaceNum :: (Double -> Double -> Pt3) -> (Double, Double) -> (Double, Double) -> (Int, Int) -> (Bool, Bool) -> Draw Mesh3D
sampleCurve      :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurveNum   :: (Double -> Pt3) -> (Double, Double) -> Int -> Curve3D
```

- `sampleSurface` 在均匀 `(uSegs + 1) × (vSegs + 1)` 网格（分段数下限为 1）上通过 `evalSurfaceWithNormal` 计算精确解析法向，并调用 `meshParamSurface` 注册生成的 `ParamGridSpec`。
- `sampleSurfaceNum` 将 `paramNormals` 留空（`[]`），交由 `mathdraw-daemon` 根据几何自动估计平滑顶点法向；适用于分段或非可微曲面。
- `sampleCurve` 通过 `evalWithDeriv` 同时填充 `curvePoints` 与解析 `curveTangents`；`sampleCurveNum` 保留 `curveTangents = []`。

### 2.8 相机自动取景（3）

```haskell
fitView       :: Double -> Viewport -> ViewSpec -> Scene3D -> Draw ViewSpec
fitViewFrames :: Double -> Viewport -> ViewSpec -> [Scene3D] -> Draw ViewSpec
fitViewPreparedFrames :: Double -> Viewport -> ViewSpec -> PreparedScene -> [[NodeUpdate]] -> Draw ViewSpec
```

- `fitView marginPt viewport view scene` 迭代调用 `Core.measureScene`（最多 8 轮），返回更新后的 `ViewSpec`，使场景投影墨迹在 `viewport` 四周均匀保留 `marginPt` 留白（缩放误差 `< 0.4%`、居中误差 `< 0.5 pt`）。
- **取景策略**：严格保留调用方的视线方向（`camTarget - camEye`）与投影模式（正交调整 `camOrthoHalfHeight`，透视保持 `camFovDeg` 并沿视线拉推 `camEye`）；若透视几何体初始位于相机后方（`smBehindCamera == True`）则先自动退回相机，同时精确计入固定 `pt` 尺寸的 `Label3D` 标注盒，并设置安全的 `camNear`/`camFar` 裁剪面。空场景原样返回 `view`。
- `fitViewFrames marginPt viewport view frames` 在每轮迭代中对多帧 `SceneMeasure` 取并集，保证多帧动画共享同一固定相机、无缩放抖动。

- `fitViewPreparedFrames marginPt viewport view prepared updates` 通过同一个准备场景测量所有帧。每帧提供一组节点更新。求出的统一相机可交给 `renderPreparedFrame` 使用。[十二面体样例](../examples/plain/stress/DodecaNetDemo.hs)

### 2.9 二维盒排版与默认运行入口（5）

```haskell
hcatSep :: Double -> [Box2D] -> Box2D
vcatSep :: Double -> [Box2D] -> Box2D
grid2D  :: Double -> Double -> [[Box2D]] -> Box2D
padBox  :: Double -> Double -> Box2D -> Box2D

runMathDrawDefault :: Draw a -> IO (Either DrawError a)
```

- `hcatSep gap xs` 与 `vcatSep gap xs` 在元素间插入 `strutX gap` / `strutY gap` 后调用 `hcat` / `vcat`。
- `grid2D gapX gapY rows` 按水平间距 `gapX`、垂直间距 `gapY` 排布二维面板列表。
- `padBox px py b` 在 `b` 的左右添加 `strutX px`、上下添加 `strutY py`。
- `runMathDrawDefault` 读取环境变量 `MATHDRAW_SOCKET` 中的套接字路径，未设置时默认连接 `/tmp/mathdraw-daemon.sock`。

## 3. 示例集对照

仓库同时维护两套完整等价的演示与压测示例集：

- `examples/core/{haskell,stress}`：纯 `MathDraw.Core` 实现，不依赖 `MathDraw.Plain`。
- `examples/plain/{haskell,stress}`：基于 `MathDraw.Plain` 的等价实现。

## 二维区域与标量场组合子

```haskell
regionFromRings    :: FillRule -> [[Pt2]] -> Draw Region2
regionRect         :: Pt2 -> Pt2 -> Draw Region2
regionDisk         :: Pt2 -> Double -> Int -> Draw Region2
regionHalfPlane    :: Pt2 -> Vec2 -> (Pt2, Pt2) -> Draw Region2
regionFromScalarFn :: Field2Spec -> Double -> (Double -> Double -> Double) -> Draw Region2
regionToPathCmds   :: [ProfileRegion] -> [PathCmd]
paintRegion        :: Maybe Color -> Maybe StrokeStyle -> [ProfileRegion] -> Overlay2DLayer
clipByRegion       :: [ProfileRegion] -> Overlay2DLayer -> Overlay2DLayer
extrudeAsset       :: ExtrudeSpec -> Double -> Asset2D -> Draw Mesh3D
```

- `regionFromRings` 以 3 行纯函数包装 `Core.regionFromPath`；`regionRect`、`regionDisk`、`regionHalfPlane` 构造常用二维基础区域。
- `regionFromScalarFn` 通过 `Data.ByteString.Builder.doubleLE` 打包标量场并调用 `Core.regionFromField`。
- `paintRegion` 与 `clipByRegion` 将 `regionComponents` 转为二维填色/描边层或带孔/多孤岛光栅热图裁剪遮罩；`extrudeAsset` 等价于 `regionFromAsset h asset >>= meshRegion (Just spec)`。
