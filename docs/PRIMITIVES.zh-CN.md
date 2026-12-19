# MathDraw 核心原语参考（Core / Protocol v4）

> English version: [`PRIMITIVES.md`](PRIMITIVES.md)

`MathDraw.Core` 是一个类 TeX 风格的不可约纯矢量三维数学绘图微核，通过 Unix Domain Socket 上的 MessagePack RPC（Protocol v4）与 `mathdraw-daemon` 通信。

## 1. 架构与模块接口

`mathdraw` 库仅暴露四个纯 Haskell2010 模块（零 `LANGUAGE` 扩展）：

- `MathDraw.Core`：完整的不可约原语集合（下方清单中的 `Draw` 操作 + 4 个纯二维盒排版原语，以及核心类型与访问器）。不含任何默认值（`default*`）、预设、语法糖或向上依赖。
- `MathDraw.Core.Tuning`：面向专家的数值容差与拟合控制（`TuningSpec`，通过 `ViewSpec.viewTuning` 可选挂载）。
- `MathDraw.Core.Dual`：独立的一阶前向自动微分对偶数模块（`Dual`、`constD`、`evalWithDeriv`、`evalSurfaceWithNormal`），用于计算精确解析导数与曲面法向。它有意不被 `MathDraw.Core` 重导出；用户可直接导入 `MathDraw.Core.Dual`，或通过 `MathDraw.Plain` 一并引入。
- `MathDraw.Plain`：直接构建在 `MathDraw.Core` 之上的单文件 `plain.tex` 风格格式库（见 [`PLAIN.zh-CN.md`](PLAIN.zh-CN.md)），独立于未来的 `MathDraw.Std` 格式。

`meshNode`、`rgb` 等常用助手见 [Plain/Core 符号速查](SYMBOLS.md)。Haskell 清单的 `Draw` 动作包含 `drawError` 与 `withScope`。会话入口 `runMathDraw` 返回 `IO`，纯构造器、访问器与盒组合子也单独列出。RPC 清单包含线协议生命周期请求，三种基础实体共享 `RegisterPrimitive`。

### 求值模型

- `Draw` 动作即时执行对 `mathdraw-daemon` 的请求，并处理以下本地逻辑：
  - `drawError`：在本地直接短路返回错误，不发 RPC；
  - `withScope`：以 `BeginScope` / `EndScope` 包裹词法句柄固定作用域；
  - 本地参数合法性校验（分段数、`Mat4` 长度、`assetPixels` 缓冲区边界）：在发送 RPC 前即以 `DrawError` 失败返回。
- 纯场景构造子（`Scene3D`、`MeshNode`、`CurveNode`、`ViewSpec`）、不透明 `Box2D` 的排版组合子（`hcat`、`vcat`、`strutX`、`strutY`）以及缓存访问器（`assetSizePt`、`pdfDocPageCount`）均不发送 RPC。

### 参数顺序约定

`meshLoft`、`meshSweep` 和 `meshRevolve` 等网格构造器接受配置记录作为首个参数。其他原语的参数顺序见各自签名。

### 核心载体类型

| 类型 | 角色 |
| --- | --- |
| `Draw a` | 带词法 `withScope` 内存控制的守护进程会话计算 |
| `Mesh3D` | 指向远端有向三角网格（`TriMesh3D`）的不透明句柄 |
| `Curve3D` | 纯三维折线点列及可选的解析切向量列表 |
| `Asset2D` / `PdfDoc` | 单个二维矢量/位图资源句柄（含缓存的 `pt` 尺寸）/ 缓存的多页 PDF 句柄 |
| `Wrapped3D` | 附着在带 `ChartDomain` 的 `SurfaceInstance` 曲面上的三维贴图句柄 |
| `Scene3D` | 纯结合性节点列表（`Monoid` 即列表拼接），与相机和光照完全解耦 |
| `ViewSpec` | 相机、光照、渲染可见性/雾效与可选的 `TuningSpec` |
| `Box2D` | 由已渲染面板与固定间距支柱组成的可组合 `pt` 物理排版树 |

### 基础值类型

```haskell
type Pt2     = (Double, Double)
type Vec2    = (Double, Double)
type Pt3     = (Double, Double, Double)
type Vec3    = (Double, Double, Double)
type Mat4    = [Double]                          -- 16-element column-major 4x4 affine matrix
type Plane3D = (Double, Double, Double, Double)  -- ax + by + cz + d = 0

data DrawError = DrawError String String
data Viewport  = Viewport { vpWidthPt :: Double, vpHeightPt :: Double }
data Color     = Color Double Double Double Double  -- sRGB RGBA in [0, 1]
```

- `Mat4` 是包含 16 个元素的列主序仿射矩阵。几何变换、场景节点和准备场景的帧更新均在 Haskell 校验矩阵长度。守护进程按操作验证仿射约束和可逆性，帧更新另要求旋转与平移组成的刚体姿态。

### 前向自动微分

以下类型和函数由 `MathDraw.Core.Dual` 导出，也可通过 `MathDraw.Plain` 导入。`Dual` 依次保存实部和一阶导数。`constD` 将普通数值提升为导数为零的常量。`evalSurfaceWithNormal` 返回曲面点与两个偏导向量的叉积。需要单位法向时须归一化。

```haskell
data Dual = Dual !Double !Double

constD                :: Double -> Dual
dualVal               :: Dual -> Double
dualDeriv             :: Dual -> Double
evalWithDeriv         :: (Dual -> (Dual, Dual, Dual)) -> Double -> ((Double, Double, Double), (Double, Double, Double))
evalSurfaceWithNormal :: (Dual -> Dual -> (Dual, Dual, Dual)) -> Double -> Double -> ((Double, Double, Double), (Double, Double, Double))
```

## 2. 不可约原语清单

### 2.1 运行时会话与作用域

```haskell
runMathDraw :: FilePath -> Draw a -> IO (Either DrawError a)
withScope   :: ScopeExit a -> Draw a -> Draw a
drawError   :: DrawError -> Draw a

data ScopeExit a = ReleaseAll | TransferToParent (a -> [ResourceRef])
boxResources     :: Box2D -> [ResourceRef]
meshResource     :: Mesh3D -> ResourceRef
regionResource   :: Region2 -> ResourceRef
assetResource    :: Asset2D -> ResourceRef
pdfDocResource   :: PdfDoc -> ResourceRef
wrappedResource  :: Wrapped3D -> ResourceRef
preparedResource :: PreparedScene -> ResourceRef
```

- `runMathDraw` 连接 Unix 套接字并执行 Protocol v4 握手。会话退出时尝试发送 `EndSession` 并关闭连接。连接失败等 I/O 异常可以由调用方捕获。
- `withScope` 创建词法资源作用域。`ReleaseAll` 释放本层引用。`TransferToParent` 从成功结果中选取资源引用，原子交接给直接父作用域。无效或过期引用返回 `INVALID_HANDLE`，对应数据即使仍在 LRU 中也一样。
- `boxResources` 从排版树提取面板引用。例如 `withScope (TransferToParent boxResources) buildFigure` 将排版盒交给外层导出。`meshResource`、`regionResource`、`assetResource`、`pdfDocResource`、`wrappedResource` 和 `preparedResource` 是纯引用访问器。
- `drawError`：在本地以结构化 `DrawError` 短路终止 `Draw` 计算。

### 2.2 三维网格构造器（10）

```haskell
meshCylinder     :: CylinderSpec -> Draw Mesh3D
meshSphere       :: SphereSpec -> Draw Mesh3D
meshCone         :: ConeSpec -> Draw Mesh3D
meshParamSurface :: ParamGridSpec -> Draw Mesh3D
meshPolyhedron   :: [Pt3] -> [[Int]] -> Draw Mesh3D
meshRevolve      :: RevolveSpec -> [(Double, Double)] -> (Double, Double) -> Int -> Draw Mesh3D
meshLoft         :: LoftSpec -> [[Pt3]] -> Draw Mesh3D
meshRegion       :: Maybe ExtrudeSpec -> Region2 -> Draw Mesh3D
meshSweep        :: SweepSpec -> Profile2D -> Curve3D -> Draw Mesh3D
meshImport       :: MeshImportSpec -> FilePath -> Draw Mesh3D
```

- `meshPolyhedron vertices faces`：面顶点索引采用 **0 起始**（`0 .. length vertices - 1`），面绕序采用右手定则下的**逆时针（CCW）朝外**约定。
- `meshRegion Nothing region` 构建单层平面薄片（非水密，无 UV `ChartDomain`）；`meshRegion (Just spec) region` 沿 `+Z` 方向拉伸 `extrudeHeight` 形成实体。
- `meshParamSurface` 每次请求都传送点阵和法向数组。服务端可按内容复用已注册的网格。可以在同一会话中复用返回的网格句柄，省去反复传送数组。

#### 能力矩阵

| 构造器 | `SurfaceInstance` / `ChartDomain` | `ParameterGrid` 网格线 | 可用于 `meshBool` 的水密性 |
| --- | --- | --- | --- |
| `meshCylinder` / `meshCone` | 是（侧面） | 是 | 当相应的 `cylCapped` 或 `coneCapped` 为 `True` 时 |
| `meshSphere` | 是 | 是 | 是 |
| `meshParamSurface` | 是 | 是 | 当拓扑封闭且无自交时 |
| `meshRevolve` | 是 | 是 | 当整周封闭轮廓或沿轴封闭时 |
| `meshLoft` | 是 | 是 | 当 `loftClosedU = True` 且首末截面均收为极点时 |
| `meshSweep` | 是 | 是 | 当使用 `ClosedProfile` 且封盖或脊线封闭时 |
| `meshPolyhedron` | 否 | 否 | 当为封闭外法向流形时 |
| `meshRegion` | 否 | 否 | 当使用 `Just spec` 且 `extrudeCapped = True` 时 |
| `meshImport` | 否 | 否 | 当输入 OBJ/STL 为封闭水密网格时 |

### 2.3 网格变换、属性与空间算子（6）

```haskell
meshTransform       :: Mat4 -> Mesh3D -> Draw Mesh3D
meshInstanced       :: Mesh3D -> [(Mat4, Maybe (Double, Double, Double))] -> Draw Mesh3D
meshSetVertexColors :: [(Double, Double, Double)] -> Mesh3D -> Draw Mesh3D
meshSplit           :: SplitSpec -> Cutter -> Mesh3D -> Draw SplitResult
meshBool            :: BoolSpec -> BoolOp -> Mesh3D -> Mesh3D -> Draw Mesh3D
meshProject         :: Plane3D -> Maybe Vec3 -> Mesh3D -> Draw Mesh3D
```

- `meshTransform` 将仿射矩阵应用于网格，生成可供后续布尔、切分和包围盒查询的新网格。仅需调整场景中的位置时，可设置 `MeshNode.nodeTransform`。该设置保留原网格句柄。
- 逐顶点颜色（`meshSetVertexColors`）与逐实例颜色（`meshInstanced`）采用不含透明通道的 sRGB `(r, g, b)` 三元组；表面透明度由 `MaterialSpec.matBaseColor` 控制。若颜色列表长度与网格顶点数不一致，`meshSetVertexColors` 返回 `VERTEX_COLOR_LENGTH_MISMATCH`。
- `meshSplit spec (PlaneCutter plane opts) target` 用 `(a,b,c,d)` 表示平面 `a*x + b*y + c*z + d = 0`，切分结果分别保留非正侧和非负侧。`planeCutEps` 是平面归一化后的世界空间距离，须有限且大于零。LightCut 按网格尺度限制实际使用的容差。开放目标或无盖切分可用 `SolverLightCut`，封盖要求截边形成闭环。`SolverManifold` 要求水密目标，封盖且只接受默认平面容差。`SolverAuto` 对平面切刀使用 LightCut，对网格和隐式切刀使用 Manifold。
- 截口回投通过双侧验证后才提交。覆盖、定向或接触检查失败时可保留原切分。轮廓拟合仅应用于已验证的光滑交线，锁定边与离散边保持线段。详见[架构契约](ARCHITECTURE.md#内核实现约定)。
- `meshSplit spec (MeshCutter cutter) target` 基于 `Manifold::split` 用闭流形实体 `cutter` 切分闭流形 `target`，返回 `SplitResult`（`splitPositive = target ∩ cutter` 刀体内部，`splitNegative = target \ cutter` 刀体外部），并经成对共享边界事务保证零裂隙。
- `meshSplit spec (ImplicitCutter eq opts) target` 基于 `Manifold::level_set_with_tolerance` 自动外扩构造闭流形曲面半空间 `{ f(x, y, z) >= level }` 并切分闭流形 `target`，返回 `splitPositive`（`f >= level`）与 `splitNegative`（`f <= level`），支持归一化残差截口精确投影与成对零裂隙边界提交。
- `meshProject plane Nothing m` 执行正交投影；`meshProject plane (Just dir) m` 执行斜投影。

### 2.4 空间求交与查询（5）

```haskell
intersectSurfaces     :: SsiSpec -> ImplicitEq -> ImplicitEq -> Draw SsiResult
intersectCurveSurface :: Curve3D -> Mesh3D -> Draw [Pt3]
meshBounds            :: Mesh3D -> Draw (Pt3, Pt3)
projectPoint          :: CameraSpec -> Viewport -> Pt3 -> Draw (Maybe Pt2)
measureScene          :: CameraSpec -> Viewport -> Scene3D -> Draw (Maybe SceneMeasure)
```

- SSI 网格分辨率为 1–128，超时为正整数毫秒。符号成功须返回 exact 或 candidates_only，数值回退须返回 nil，缺字段或组合错误均拒绝。
- `intersectSurfaces` 返回结构化 `SsiResult { ssiBranches, ssiSingularities, ssiBackend, ssiCompleteness }`，调用 CAS 后端锚定奇点。`ssiBackend` 明确报告 `SsiSymbolic <后端标识>` 或降级时的 `SsiNumericalFallback <原因>`；将 `SsiSpec.ssiRequireSymbolic` 设为 `True` 时，若符号求解不可用或超时会直接返回 `SSI_SYMBOLIC_UNAVAILABLE` 而非静默降级。
- `measureScene cam viewport scene` 按相机投影测量网格顶点、曲线采样点、三维标注和标记的屏幕范围。它计入描边或标记的近似范围，跳过消隐、着色、视口裁剪、二维叠层和曲面贴花。没有有限的三维采样点时返回 `Nothing`。
  - `smInkMin` / `smInkMax` 为未裁剪的屏幕范围，单位为 PostScript 点。有三维采样点但均无法投影时，两者均为 `(0, 0)`。
  - `smDepthRange`：沿视线方向的相机空间深度范围 `(zMin, zMax)`（`camEye` 前方为正，`<= 0` 表示位于相机平面及后方）。
  - `smBehindCamera` 表示透视投影下存在深度不超过近零阈值的采样点。
- 自动取景由 `MathDraw.Plain` 根据 `measureScene` 的结果计算，包含边距、居中和裁剪面设置。[自动取景接口](PLAIN.zh-CN.md#28-相机自动取景3)

### 2.5 二维资源构造、导入与访问器（8 + 2）

```haskell
assetImport     :: AssetImportKind -> FilePath -> Draw Asset2D
pdfDocOpen      :: FilePath -> Draw PdfDoc
pdfDocPage      :: Int -> PdfDoc -> Draw Asset2D
assetFormula    :: FormulaBackend -> String -> Draw Asset2D
assetText       :: TextLayoutSpec -> String -> Double -> Color -> Draw Asset2D
assetPath       :: [Path2DItem] -> Draw Asset2D
assetSvgPath    :: AssetFlattenSpec -> String -> Maybe Color -> Maybe StrokeStyle -> Draw Asset2D
assetPixels     :: PixelSpec -> ByteString -> Draw Asset2D

assetSizePt     :: Asset2D -> (Double, Double)
pdfDocPageCount :: PdfDoc -> Int
```

- `AssetAuto` 按扩展名识别 SVG、PNG、JPEG 及 PDF，PDF 返回首页。指定页码时使用 `pdfDocOpen` 和 `pdfDocPage`，页码从 1 开始。`AssetSvg` 与 `AssetImage` 分别直接调用 SVG 和位图加载器。
- `assetFormula` 以自然 10pt 排版字号编译原始文档正文标记（在放置时通过 `Label3D` / `StampedAsset2D` / `UVRect` 缩放），**不会**自动包裹 `$...$` 数学模式：
  - `FormulaLaTeX`：在 `\documentclass[10pt]{article}` + `\usepackage{amsmath,amssymb,graphicx}` + `\pagestyle{empty}` 环境下编译（`latex -no-shell-escape` + `dvisvgm --no-fonts --exact-bbox`）。数学公式需显式写 `$...$`，同时可直接使用文本与 `graphicx` 宏（如 `\textit{...}`、`\rotatebox{角度}{...}`、`\scalebox{...}{...}`）。
  - `FormulaTypst`：在 `auto` 尺寸透明页面与 `10pt` 字号下直接编译原始 Typst 标记（`#set page(width:auto,height:auto,margin:0pt,fill:none)`）。数学公式需显式写 `$...$`，同时可直接使用 `#rotate(...)` 等 Typst 标记。
- `assetText` 按显式指定的 `fontSizePt` 渲染纯文本。
- `assetPath`：采用数学 Y 轴向上二维坐标系（`+X` 向右、`+Y` 向上）；守护进程将生成的矢量轮廓按紧凑包围盒归一化至 `[0, 1] x [0, 1]`，并将真实物理尺寸 `(widthPt, heightPt)` 缓存至 `assetSizePt`。
- `assetPixels` 接受行主序的 `RGB8` 或 `RGBA8` `ByteString`。宽高须为正，每像素分别占 3 或 4 字节，缓冲区长度须与宽高和格式匹配，最多 128 MiB。生成的素材可用于 `Overlay2DLayer` 或 `wrapOnto`。
- `assetSizePt` 与 `pdfDocPageCount` 为纯 $O(1)$ 访问器，直接读取创建时缓存在 Haskell 句柄中的元数据（零 RPC）。

### 2.6 曲面 UV 贴图与展开（2）

```haskell
wrapOnto :: Mesh3D -> UVRect -> WrapSpec -> WrapStyle -> WrapSource -> Draw Wrapped3D
unwrapUV :: Mesh3D -> Viewport -> Maybe UVView -> [UVItem] -> Draw Box2D
```

### 2.7 纯场景组装、视图配置与二维盒排版（4 个纯盒算子）

```haskell
hcat   :: [Box2D] -> Box2D
vcat   :: [Box2D] -> Box2D
strutX :: Double -> Box2D
strutY :: Double -> Box2D
```

- `Scene3D` 仅承载几何节点（`sceneMeshes`、`sceneCurves`、`sceneWrapped`、`sceneLabels`、`sceneMarkers3d`、`sceneOverlays2d`），其 `Semigroup` / `Monoid` 实例为满足结合律的列表拼接。
- `MeshNode` 包含 `nodeMesh`、`nodeTransform`、`nodeMaterial` 与 `nodeSilhouette`：
  - `MaterialSpec` 支持 `matBackColor :: Maybe Color`（独立背面着色）与 `matMeshEdge :: Maybe MeshEdge`（`TriangleEdges StrokeStyle | ParameterGrid StrokeStyle`）。
  - `SilhouetteSpec` 控制 `visibleOutline` 与 `hiddenOutline`。
- `CurveNode` 包含 `curveGeometry :: Curve3D`、`curveVisible`、`curveHidden`、`curveEngineering`、`curveColors` 与 `curveMarkers`：
  - `curveEngineering = True` 将曲线路由至工程线 HLR 通道（例如中心线或辅助构造线，不受普通曲面遮挡）。
  - `CurveMarker.markerPos` 表示沿折线的**归一化弧长比例**，自动钳位在 `[0.0, 1.0]`。
  - `ArrowMarker asset w h col` 默认假设二维 `Asset2D` 朝向 **`+X`**，并在屏幕空间旋转以对齐 `markerPos` 处的二维投影切向；`ConeMarker3D` 将三维圆锥底面中心置于曲线上，其局部 `+Z` 轴对齐三维曲线切向（位于起点 `markerPos <= eps` 时反向并裁剪箭杆）。
- `ViewSpec` 包含 `viewCamera`、`viewLighting`、`viewRender`（`curveVisibility`、`outlineVisibility`、`bgColor`、`renderFog`）与 `viewTuning :: Maybe TuningSpec`：
  - `CameraSpec` 采用**右手坐标系**（`look_at_rh`），默认上方向为 `(0, 0, 1)`（`+Z` 朝上）；当视线方向与 Z 轴近似共线时自动回退至 `(0, 1, 0)`。

### 2.8 渲染与输出（5）

```haskell
renderScene   :: ViewSpec -> Viewport -> Scene3D -> Draw Box2D
renderOverlay :: Viewport -> Overlay2DLayer -> Draw Box2D
shipoutPdf    :: FilePath -> Maybe [TexLabel] -> Box2D -> Draw ()
shipoutSvg    :: FilePath -> Box2D -> Draw ()
shipoutGlb    :: FilePath -> Scene3D -> Draw ()
```

- `Label3D` 将 `Asset2D` 公告牌锚定在三维空间中（直接渲染进 PDF/SVG 几何）：资源的**左下角 `(0, 0)`** 对齐至 `project(labelAnchor) + labelOffsetPt`，偏移采用 PostScript `pt` 坐标系（`+X` 向右、`+Y` 向上）。相比之下，`shipoutPdf` 中的 `TexLabel` 会输出配套的 `.pdf_tex` 叠层文件供外部 LaTeX 编译。
- `shipoutGlb` 仅导出 `sceneMeshes`，并将 `nodeTransform` 应用到导出的网格顶点和法向（二维叠层、曲线与标注不导出至 `.glb`）。

### 2.9 准备场景与帧

```haskell
prepareScene :: Scene3D -> Draw PreparedScene
preparedMeshNodes :: PreparedScene -> [MeshNodeId]
renderPreparedFrame :: PreparedScene -> ViewSpec -> Viewport -> [NodeUpdate] -> Draw Box2D
measurePreparedFrame :: PreparedScene -> CameraSpec -> Viewport -> [NodeUpdate] -> Draw (Maybe SceneMeasure)

data NodeUpdate = NodeUpdate
  { updateNode      :: MeshNodeId
  , updateTransform :: Maybe Mat4
  , updateMaterial  :: Maybe MaterialSpec
  }
```

`prepareScene` 验证并持有场景与依赖。`preparedMeshNodes` 按输入网格顺序返回不透明节点 ID。每帧每个节点最多更新一次。变换是与 `nodeTransform` 同为列主序的绝对刚体姿态，材质按整条记录替换。省略字段取准备时的值。可以独立测量、渲染和重试各帧。

在 `withScope ReleaseAll` 内渲染并导出，可在帧结束时回收临时面板。同一帧可共用面板输出 PDF 和 SVG。准备场景及帧面板沿用 daemon 缓存预算，回收后仍不足时返回 `CACHE_BUDGET_EXCEEDED`。默认 512 MiB，可用 `mathdraw daemon --max-cache-mb N` 调整。详见[架构手册](ARCHITECTURE.md#准备场景与逐帧输出)。

### 二维正则化区域（6 个）

```haskell
regionFromPath   :: FillRule -> AssetFlattenSpec -> [PathCmd] -> Draw Region2
regionFromAsset  :: Double -> Asset2D -> Draw Region2
regionFromField  :: Field2Spec -> Double -> ByteString -> Draw Region2
regionBool       :: RegionOp -> Region2 -> Region2 -> Draw Region2
regionComponents :: Region2 -> Draw [ProfileRegion]
regionClassify   :: Region2 -> [Pt2] -> Draw [PointClass]
```

- `Region2` 为守护进程托管的不透明正则化二维点集句柄（数学 Y-up：外环 CCW、孔洞 CW，支持空集、多孤岛、孔中岛），自动纳入 `withScope` 词法释放与内容哈希缓存。
- `regionFromPath` 为 Core 唯一路径构造入口，支持曲线自适应展平、未闭合子路径隐式闭合与 `FillNonZero`/`FillEvenOdd` 正则化；`regionFromAsset` 将矢量资产提取为 `Region2`；`regionFromField` 从行主序小端 `f64` 标量场提取 `f(x, y) <= level` 子水平集；`regionBool` 执行并/交/差/异或；`regionComponents` 与 `regionClassify` 提供分量读取与批量点内外/边界分类。

## 3. 守护进程 Protocol v4（`RpcRequest`）

- **会话与作用域**：`RequireProtocol`（`version: 4`）、`BeginScope`、`EndScope`（`transfer`）、`EndSession`
- **三维网格构造**：`RegisterPrimitive`（`Cylinder` / `Sphere` / `Cone`）、`RegisterParamSurface`、`RegisterPolyhedron`、`RegisterRevolve`、`RegisterLoft`、`RegisterRegion`、`Sweep`、`ImportMesh3D`、`BuildInstancedMesh`
- **二维正则化区域**：`RegionFromPath`、`RegionFromAsset`、`RegionFromField`、`RegionBool`、`RegionComponents`、`RegionClassify`
- **三维网格算子与查询**：`TransformMesh`、`SetVertexColors`、`Split`、`BoolOp`、`ProjectMesh`、`IntersectSurfaces`、`IntersectCurveSurface`、`BoundingBox`、`ProjectPoint`、`MeasureScene`
- **二维资源**：`ImportAsset`、`ImportPdfDoc`、`ExtractPdfPage`、`FormulaAsset`、`TextLayout`、`BuildPath2D`、`ParseSvgPath`、`BuildPixelAsset`
- **UV 映射与渲染**：`WrapWith`、`UnwrapItems`、`Render2DOverlay`、`RenderWith`
- **准备场景**：`PrepareScene`、`MeasurePreparedFrame`、`RenderPreparedFrame`
- **导出**：`ExportPdf`、`ExportSvg`、`ExportGlb`

## 4. 核心数据类型与完整字段附录

以下全部类型及其构造子、字段访问器均由 `MathDraw.Core` 导出（`TuningSpec` 由 `MathDraw.Core.Tuning` 导出）。

### 4.1 几何与空间算子规格记录

```haskell
data CylinderSpec = CylinderSpec
  { cylCenter :: Pt3, cylRadius :: Double, cylZMin :: Double, cylZMax :: Double
  , cylUSegs :: Int, cylVSegs :: Int, cylCapped :: Bool }

data SphereSpec = SphereSpec
  { sphCenter :: Pt3, sphRadius :: Double, sphUSegs :: Int, sphVSegs :: Int }

data ConeSpec = ConeSpec
  { coneCenter :: Pt3, coneBottomRadius :: Double, coneTopRadius :: Double
  , coneHeight :: Double, coneUSegs :: Int, coneVSegs :: Int
  , coneCapped :: Bool, coneApexEpsRatio :: Double }

data ParamGridSpec = ParamGridSpec
  { paramUCount :: Int, paramVCount :: Int
  , paramURange :: (Double, Double), paramVRange :: (Double, Double)
  , paramPoints :: [Pt3], paramNormals :: [Vec3]
  , paramUPeriodic :: Bool, paramVPeriodic :: Bool }

data LoftSpec       = LoftSpec { loftUSegs :: Int, loftVSubdivs :: Int, loftClosedU :: Bool, loftSmoothV :: Bool }
data ExtrudeSpec    = ExtrudeSpec { extrudeHeight :: Double, extrudeVSegs :: Int, extrudeCapped :: Bool }
data ProfileRegion  = ProfileRegion { profileOuter :: [Pt2], profileHoles :: [[Pt2]] }
data FillRule       = FillNonZero | FillEvenOdd
data RegionOp       = RegionUnion | RegionIntersect | RegionDifference | RegionXor
data PointClass     = PtOutside | PtBoundary | PtInside
data Field2Spec     = Field2Spec { fieldCols :: Int, fieldRows :: Int, fieldMin :: Pt2, fieldMax :: Pt2 }
data Profile2D      = ClosedProfile [Pt2] | OpenProfile [Pt2]
data SweepSpec      = SweepSpec { sweepCap :: Bool, sweepClosed :: Maybe Bool, sweepClosureEps :: Double }
data RevolveSpec    = RevolveSpec { revolveClampFull :: Bool, revolveClosedV :: Bool }
data GeometrySolver = SolverAuto | SolverLightCut | SolverManifold
data BoolOp         = BoolUnion | BoolIntersect | BoolDifference
data BoolSpec       = BoolSpec { boolSolver :: GeometrySolver, boolCreaseAngleDeg :: Double }
data PlaneCutSpec    = PlaneCutSpec { planeCutCap :: Bool, planeCutEps :: Double }
data ImplicitCutSpec = ImplicitCutSpec { implicitCutEdgeLength :: Maybe Double, implicitCutLevel :: Double, implicitCutTolerance :: Maybe Double }
data Cutter             = PlaneCutter Plane3D PlaneCutSpec | MeshCutter Mesh3D | ImplicitCutter ImplicitEq ImplicitCutSpec
data SplitSpec          = SplitSpec { splitSolver :: GeometrySolver, splitCreaseAngleDeg :: Double }
data SplitResult        = SplitResult { splitNegative :: Mesh3D, splitPositive :: Mesh3D }
data MeshImportSpec = MeshImportSpec { importCreaseAngleDeg :: Double, importRecomputeNormals :: Bool, importNormalizeUnit :: Bool }
newtype ImplicitEq  = ImplicitEq String
data SsiSpec        = SsiSpec
  { ssiBbox :: (Pt3, Pt3), ssiGridRes :: Int, ssiTimeoutMs :: Maybe Int
  , ssiMaxNewtonIters :: Int, ssiTol :: Double, ssiMaxTraceSteps :: Int
  , ssiRequireSymbolic :: Bool }
data SsiBackend = SsiSymbolic String | SsiNumericalFallback String
data SsiCompleteness = SsiExact | SsiCandidatesOnly
data SsiResult = SsiResult
  { ssiBranches :: [Curve3D], ssiSingularities :: [Pt3]
  , ssiBackend :: SsiBackend, ssiCompleteness :: Maybe SsiCompleteness }
data SceneMeasure   = SceneMeasure
  { smInkMin :: Pt2, smInkMax :: Pt2
  , smDepthRange :: (Double, Double), smBehindCamera :: Bool }
```

### 4.2 外观、相机、渲染与调优记录

```haskell
data StrokeStyle      = StrokeStyle { strokeColor :: Color, strokeWidth :: Double, strokeDash :: [Double] }
data TransparencyMode = PerFacet | PerSheetGroup | WholeObjectGroup
data ShadingMode      = Faceted | Gouraud
data MeshEdge         = TriangleEdges StrokeStyle | ParameterGrid StrokeStyle
data SilhouetteSpec   = SilhouetteSpec { visibleOutline :: Maybe StrokeStyle, hiddenOutline :: Maybe StrokeStyle }
data LineVisibility   = HiddenLine | OpaqueOnly
data FogSpec          = LinearFog Color Double Double | ExponentialFog Color Double Double

data MaterialSpec = MaterialSpec
  { matBaseColor :: Color, matBackColor :: Maybe Color
  , matSpecular :: Double, matShininess :: Double, matCreaseAngleDeg :: Double
  , matCelBands :: Maybe Int, matMeshEdge :: Maybe MeshEdge
  , matTransparency :: TransparencyMode, matShading :: ShadingMode }

data LightingSpec = LightingSpec { lightDir :: Vec3, lightAmbient :: Double, lightDiffuse :: Double }
data CameraSpec   = CameraSpec
  { camEye :: Pt3, camTarget :: Pt3, camFovDeg :: Double
  , camOrthoHalfHeight :: Maybe Double, camNear :: Maybe Double, camFar :: Maybe Double }
data RenderSpec   = RenderSpec
  { curveVisibility :: LineVisibility, outlineVisibility :: LineVisibility
  , bgColor :: Maybe Color, renderFog :: Maybe FogSpec }
data ViewSpec     = ViewSpec
  { viewCamera :: CameraSpec, viewLighting :: LightingSpec
  , viewRender :: RenderSpec, viewTuning :: Maybe TuningSpec }

-- 由 MathDraw.Core.Tuning 导出
data TuningSpec = TuningSpec
  { tunHlrRayBias :: Double, tunHlrRayBiasMin :: Double, tunHlrPierceEps :: Double
  , tunSilOpenRayBias :: Double, tunSilSmoothNormBias :: Double, tunSilSmoothViewBias :: Double
  , tunSilCornerSplitDeg :: Double, tunSilSimplifyPt :: Double
  , tunRasterMaxPx :: Int, tunAntiSeamBevelPt :: Double, tunPanelBorderWidthPt :: Double }
```

### 4.3 二维资源、UV 贴图、场景节点与标注

```haskell
data AssetImportKind  = AssetAuto | AssetSvg | AssetImage
data FormulaBackend   = FormulaLaTeX | FormulaTypst
data PixelFormat      = RGB8 | RGBA8
data PixelSpec        = PixelSpec { pixelWidth :: Int, pixelHeight :: Int, pixelFormat :: PixelFormat, pixelInterpolate :: Bool }
data AssetFlattenSpec = AssetFlattenSpec { flattenCurveSteps :: Int, flattenMiterMinCos :: Double }
data TextLayoutSpec   = TextLayoutSpec { textFlatten :: AssetFlattenSpec, textFontPath :: Maybe FilePath }

data PathCmd
  = MoveTo Pt2 | LineTo Pt2 | CubicTo Pt2 Pt2 Pt2 | QuadTo Pt2 Pt2
  | ArcTo Double Double Double Bool Bool Pt2 | ClosePath
data Path2DItem       = Path2DItem { pathCmds :: [PathCmd], pathFill :: Maybe Color, pathStroke :: Maybe StrokeStyle }
data StampedAsset2D   = StampedAsset2D { stampXPt :: Double, stampYPt :: Double, stampWidthPt :: Double, stampHeightPt :: Double, stampAsset :: Asset2D, stampColor :: Maybe Color }
data Overlay2DLayer   = Overlay2DLayer { overlayClip :: Maybe [PathCmd], overlayItems :: [Path2DItem], overlayStamps :: [StampedAsset2D] }

data UVRect     = UVRect Double Double Double Double
data WrapSpec   = WrapSpec { wrapLift :: Double, wrapSubdivMax :: Double }
data WrapSource = WrapPolygon [Pt2] Color | WrapAsset Asset2D | WrapRegion Region2 Color
data WrapBack   = HideBack | ShowBack | FadeBack Double
data WrapStyle  = WrapStyle { wrapOpacity :: Double, wrapTint :: Maybe Color, wrapBack :: WrapBack }
data UVItem     = UVCurve CurveNode | UVDecal Wrapped3D
data UVView     = UVView { uvViewSpec :: ViewSpec, uvViewport :: Viewport, uvScene :: Scene3D }

data Curve3D     = Curve3D { curvePoints :: [Pt3], curveTangents :: [Vec3] }
data ConeAlign   = ConeAlignChord | ConeAlignBaseTangent
data MarkerKind  = ScreenMarker Asset2D Double Double (Maybe Color)
                 | ArrowMarker Asset2D Double Double Color
                 | ConeMarker3D Double Double Color ConeAlign
data CurveMarker = CurveMarker { markerPos :: Double, markerKind :: MarkerKind }
data Label3D     = Label3D { labelAnchor :: Pt3, labelOffsetPt :: Pt2, labelAsset :: Asset2D, labelWidthPt :: Double, labelHeightPt :: Double, labelColor :: Maybe Color }
data Marker3D    = Marker3D { marker3dPos :: Pt3, marker3dAsset :: Asset2D, marker3dWidthPt :: Double, marker3dHeightPt :: Double, marker3dColor :: Maybe Color, marker3dDepthTest :: Bool }
data TexLabel    = TexLabel Int Pt2 String

data MeshNode  = MeshNode { nodeMesh :: Mesh3D, nodeTransform :: Mat4, nodeMaterial :: MaterialSpec, nodeSilhouette :: SilhouetteSpec }
data CurveNode = CurveNode { curveGeometry :: Curve3D, curveVisible :: StrokeStyle, curveHidden :: Maybe StrokeStyle, curveEngineering :: Bool, curveColors :: Maybe [Color], curveMarkers :: [CurveMarker] }
data Scene3D   = Scene3D { sceneMeshes :: [MeshNode], sceneCurves :: [CurveNode], sceneWrapped :: [Wrapped3D], sceneLabels :: [Label3D], sceneMarkers3d :: [Marker3D], sceneOverlays2d :: [Overlay2DLayer] }
```


### `colorFunction` 标准组合模式（3D / 2D / 1D）

`MathDraw.Core` 不单独引入额外的 `ColorFunction` 原语；用户自定义的任意颜色函数均在 Haskell 侧求值后组合到现有原语上：

| 维度 | Type 4 Gouraud（纯矢量渐变） | Raster（`assetPixels` 平滑插值） | 是否有矢量边界裁切 |
| :--- | :--- | :--- | :--- |
| **3D 物体（曲面/实体）** | **支持**：`meshSetVertexColors` + `MaterialSpec.matShading = Gouraud`（PDF `/ShadingType 4`） | **支持**：`assetPixels` + `wrapOnto` 曲面贴图 | **二者都有**：Type 4 走 `clip_contour` + `W* n`；贴图走 `ProjectedRaster2D` 精确 `clip_rings`（含 3D 遮挡裁切） |
| **2D 区域** | **规则域支持**（$z = 0$ `meshParamSurface` + `meshSetVertexColors` + `Gouraud` + 正交顶视，如 `09-gouraud-300-512`）；**任意带孔 `Region2` 不直接支持**（`meshRegion` 仅做边界耳切，内部无加密顶点） | **全支持**：`assetPixels`（`pixelInterpolate = True`，PDF `/Subtype /Image` + `/Interpolate true`，SVG `<image>` + `<clipPath>`）配合 `Overlay2DLayer`（如 `Region2Demo` Panel 2） | **二者都有**：Type 4 走 `clip_contour`；Raster 走 `overlayClip`（`regionComponents` 精确矢量路径） |
| **1D 曲线（2D & 3D）** | 不需要（100% 纯矢量分段描边） | 不需要（3D 走 `CurveNode.curveColors`；2D 走分段 `Path2DItem` 描边） | **支持**：2D 曲线受 `overlayClip` 裁切；3D 曲线受 HLR 精确遮挡裁切 |

- **已知边界**：当前唯一未原生覆盖的组合是**“任意带孔 `Region2` 内部连续着色 + 强要求 PDF 内 100% 零 `/Subtype /Image` 光栅对象（必须使用 Type 4）”**。实际使用中，`Region2` 矢量裁切配合 `assetPixels`（`pixelInterpolate = True`）会以矢量保留外轮廓与孔洞边界。区域内部仍是光栅图像，渐变效果取决于采样分辨率和阅读器插值。
