# MathDraw 全量绘图原语接口参考手册（Phase 3.9 冻结基线）

本文档按功能分类梳理 `MathDraw` 已实现的全部底层绘图、几何、资产导入、着色、标注、排版与导出原语。

- **语言与模块约定**：Haskell 前端严格遵循零扩展纯核心 **Haskell2010**（无 `{-# LANGUAGE ... #-}`），主要导出自 `MathDraw.Core`，辅以 `MathDraw.Core.Dual`（前向自动微分）与 `MathDraw.Std.Layout`（物理 `pt` 单位 2D 排版）。
- **求值模型**：轻量类型构造与样式/场景修饰为纯函数；重几何计算、资产解析、空间查询与渲染统一在 `Draw` Monad 中经本地 Unix Domain Socket（MessagePack）即时调用常驻 `mathdraw-daemon`（带内容哈希 LRU 缓存与 Session Pinning）。
- **参数顺序约定**：所有管道修饰函数遵循 **Object-Last**（被操作对象放最后一个参数），配合高优先级 `(|>)`（`infixl 8`，高于 `<>` 的 `6`、`|||` 的 `6`、`===` 的 `5`）链式书写。

## 目录

1. [运行时会话、管道运算符与自动微分](#1-运行时会话管道运算符与自动微分)
2. [3D 基础几何、参数曲面与实体构造](#2-3d-基础几何参数曲面与实体构造)
3. [3D 曲线构造、几何查询与曲面求交](#3-3d-曲线构造几何查询与曲面求交)
4. [3D 变换、空间平面、布尔切分与投影反查](#4-3d-变换空间平面布尔切分与投影反查)
5. [批量实例化与逐顶点着色（ColorFunction）](#5-批量实例化与逐顶点着色colorfunction)
6. [外部 2D / 3D 资产导入与文本 / 公式矢量化](#6-外部-2d--3d-资产导入与文本--公式矢量化)
7. [2D 自由矢量路径、覆盖层与裁剪](#7-2d-自由矢量路径覆盖层与裁剪)
8. [曲面 UV 贴合与参数域展开](#8-曲面-uv-贴合与参数域展开)
9. [场景装配、材质光照、轮廓消隐、标注与标记](#9-场景装配材质光照轮廓消隐标注与标记)
10. [2D 物理排版、视口渲染与多格式导出](#10-2d-物理排版视口渲染与多格式导出)

---

## 1. 运行时会话、管道运算符与自动微分

### 1.1 `runMathDraw` / `runMathDrawDefault`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1050`, `L1059`）；对应守护进程 `crates/mathdraw-daemon/src/server.rs`（`RpcRequest::EndSession`）。
- **作用简介**：建立与常驻 `mathdraw-daemon` 的 Unix Domain Socket 会话，执行 `Draw a` 计算并在退出（含异常/报错）时自动发送 `EndSession` 解除句柄 Pin 标记。
- **参数格式**：
  ```haskell
  runMathDraw        :: FilePath -> Draw a -> IO (Either DrawError a)
  runMathDrawDefault :: Draw a -> IO (Either DrawError a)
  ```
  `runMathDrawDefault` 优先读取环境变量 `MATHDRAW_SOCKET`，未设置时默认连接 `/tmp/mathdraw-daemon.sock`。
- **示例用法**：
  ```haskell
  main = do
    res <- runMathDrawDefault buildDemo
    either (putStrLn . show) pure res
  ```
- **注意事项**：
  - 所有返回 `Geometry3D` / `Asset2D` / `Diagram2D` 的句柄仅在当前会话期间受 Session Pinning 保护，**不要**把句柄跨越不同 `runMathDraw` 调用复用。

### 1.2 `(|>)` 与核心几何别名
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L234`–`L247`）。
- **作用简介**：高优先级左结合管道运算符及单态 `Double` 坐标/平面/错误类型。
- **参数格式**：
  ```haskell
  infixl 8 |>
  (|>) :: a -> (a -> b) -> b
  type Pt2     = (Double, Double)
  type Pt3     = (Double, Double, Double)
  type Vec3    = (Double, Double, Double)
  type Plane3D = (Double, Double, Double, Double) -- ax + by + cz + d = 0
  data DrawError = DrawError String String        -- (错误码, 详细信息)
  ```
- **示例用法**：
  ```haskell
  let scene = cyl |> meshNode |> material mat <> curveNode
  ```
- **注意事项**：
  - `(|>)` 优先级为 `8`，高于 `(<>)`（`6`），因此 `a |> f <> b |> g` 等价于 `(a |> f) <> (b |> g)`，**切勿**误用优先级为 `1` 的 `Data.Function.(&)`。

### 1.3 `Dual` / `constD` / `evalWithDeriv` / `evalSurfaceWithNormal`
- **声明位置**：`haskell/src/MathDraw/Core/Dual.hs`。
- **作用简介**：纯 Haskell2010 一阶对偶数前向自动微分，为 `curve3d` 与 `paramSurface` 提供机器精度解析切向量与解析曲面法向。
- **参数格式**：
  ```haskell
  data Dual = Dual !Double !Double
  constD                :: Double -> Dual
  evalWithDeriv         :: (Dual -> (Dual, Dual, Dual)) -> Double -> (Pt3, Vec3)
  evalSurfaceWithNormal :: (Dual -> Dual -> (Dual, Dual, Dual)) -> Double -> Double -> (Pt3, Vec3)
  ```
- **示例用法**：
  ```haskell
  let pitch = 0.35 :: Double
      helix t = (cos t, sin t, constD pitch * t)
  ```
- **注意事项**：
  - 在 Haskell2010 单态限制下，`Double` 变量不能直接与 `Dual` 相乘，必须用 `constD x` 显式提升。
  - `Eq` 与 `Ord` 实例仅比较实部，分段函数（如 `if t < pi`）语义安全；在 `sqrt 0`、`asin (±1)` 等极点处已内置导数零保护，不会产生 `NaN`。

---

## 2. 3D 基础几何、参数曲面与实体构造

### 2.1 `cylinder` / `sphere`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L363`, `L375`, `L591`, `L594`）；Rust：`crates/mathdraw-core/src/mesh.rs`（`TriMesh3D::cylinder` / `TriMesh3D::sphere`），RPC：`RegisterPrimitive` / 内联 `GeomInput::Inline`。
- **作用简介**：构造带精确解析法向与周期性 `ParametricHost` 的圆柱体与球体（纯值构造，首次送入 RPC 时自动注册并缓存）。
- **参数格式**：
  ```haskell
  data CylinderSpec = CylinderSpec { cylCenter :: Pt3, cylRadius :: Double, cylZMin :: Double, cylZMax :: Double, cylUSegs :: Int, cylVSegs :: Int }
  data SphereSpec   = SphereSpec   { sphCenter :: Pt3, sphRadius :: Double, sphUSegs :: Int, sphVSegs :: Int }
  cylinder :: CylinderSpec -> Geometry3D
  sphere   :: SphereSpec   -> Geometry3D
  ```
- **示例用法**：
  ```haskell
  let cyl = cylinder defaultCyl { cylCenter = (1, 0, 0), cylRadius = 1.0, cylZMin = -2.0, cylZMax = 2.0 }
      sph = sphere   defaultSphere { sphRadius = 2.0 }
  ```
- **注意事项**：
  - `cylinder` 默认开放上下底面；若用于 `boolOp`（Manifold 水密布尔），需先保证实体闭合或用 `extrude`/`cone` 封盖版本。
  - `cylUSegs`/`sphUSegs` 建议不低于 `48`（Gouraud 模式下 `64` 即可得极平滑轮廓）。

### 2.2 `paramSurface` / `paramSurfaceNum`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1193`, `L1215`）；Rust：`crates/mathdraw-core/src/mesh.rs`（`TriMesh3D::from_parametric_grid`），RPC：`RegisterParamSurface`。
- **作用简介**：由参数方程 $(u,v) \mapsto (x,y,z)$ 采样构造通用参数曲面网格，自动附带 `ParametricHost`（支持 `wrapOnto` / `unwrapUV`）。`paramSurface` 通过 `Dual` 自动求导获得精确解析法向；`paramSurfaceNum` 使用数值有限差分（适合外部黑盒函数）。
- **参数格式**：
  ```haskell
  paramSurface    :: (Dual -> Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> (Double, Double) -> (Int, Int) -> (Bool, Bool) -> Draw Geometry3D
  paramSurfaceNum :: (Double -> Double -> Pt3)            -> (Double, Double) -> (Double, Double) -> (Int, Int) -> (Bool, Bool) -> Draw Geometry3D
  ```
  参数依次为：曲面函数、`u` 区间、`v` 区间、`(uSegs, vSegs)` 细分格数、`(uPeriodic, vPeriodic)` 是否周期闭合。
- **示例用法**：
  ```haskell
  torus <- paramSurface torusFn (0, 2*pi) (0, 2*pi) (64, 32) (True, True)
  plane <- paramSurface tiltedPlane (-1.4, 1.4) (-1.0, 1.0) (1, 1) (False, False)
  ```
- **注意事项**：
  - 空间任意平面贴字/贴图直接用 `(1, 1)` 格数的 `paramSurface` 即可，Rust 内核对共面宿主自动启用零曲率仿射快路径，无需额外细分。
  - 周期方向（如环面、圆柱侧面）务必将对应周期标记设为 `True`，否则 `unwrapUV` 跨接缝处不会自动断链。
  - 顶点顺序按 `v` 为外层、`u` 为内层行主序排列，总顶点数为 `(uSegs + 1) * (vSegs + 1)`（配合 `applyScalarColormap` / `setVertexColors` 时必须匹配）。

### 2.3 `cone`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1656`）；Rust：`crates/mathdraw-core/src/solids.rs`（`build_cone`），RPC：`RegisterCone`。
- **作用简介**：构造圆锥（`rTop == 0`）或圆台（`rTop > 0`），带解析侧母线法向、微半径尖顶闭合与锥面 `ParametricHost`。
- **参数格式**：
  ```haskell
  cone :: Pt3 -> Double -> Double -> Double -> Int -> Int -> Bool -> Draw Geometry3D
  -- cone center rBottom rTop height uSegs vSegs capped
  ```
- **示例用法**：
  ```haskell
  frustum <- cone (0, 0, 0) 0.8 0.45 1.4 48 8 True
  tipCone <- cone (2, 0, 0) 0.7 0.0  1.5 48 8 True
  ```
- **注意事项**：
  - `center` 为**底面圆心**，沿 `+Z` 向上延伸 `height`（如需指向任意方向，配合 `rotateFromTo` 或 `instancedMesh`）。
  - 尖顶（`rTop == 0`）内部自动采用解析侧母线法向与极小闭合半径，避免顶点零法向退化及轮廓线 S 弯。

### 2.4 `loft`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1673`）；Rust：`crates/mathdraw-core/src/solids.rs`（`build_loft`），RPC：`RegisterLoft`。
- **作用简介**：在多条 3D 截面曲线之间生成平滑蒙皮放样曲面（如方到圆过渡管），自动附带 `ParametricHost` 可直接 `wrapOnto`。
- **参数格式**：
  ```haskell
  loft :: [[Pt3]] -> Int -> Int -> Bool -> Bool -> Draw Geometry3D
  -- loft sections uSegs vSubdivs closedU smoothV
  ```
  `sections` 至少包含 2 条截面折线；`uSegs` 为每条截面重采样点数；`vSubdivs` 为相邻截面间插值段数；`closedU` 控制截面是否闭合；`smoothV` 为 `True` 时在截面间使用 Catmull-Rom 平滑插值。
- **示例用法**：
  ```haskell
  vase <- loft [bottomSquare, midOctagon, topCircle] 48 12 True True
  ```
- **注意事项**：
  - 所有截面的绕向（逆时针/顺时针）和起始点方位角应保持一致，否则蒙皮会在相邻截面间发生麻花扭转。

### 2.5 `polyhedron`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1688`）；Rust：`crates/mathdraw-core/src/solids.rs`（`build_polyhedron`），RPC：`RegisterPolyhedron`。
- **作用简介**：由显式顶点列表与多边形面片索引（支持三角形及任意凸/凹多边形面）构造带锐边硬棱法向的多面体。
- **参数格式**：
  ```haskell
  polyhedron :: [Pt3] -> [[Int]] -> Draw Geometry3D
  -- polyhedron vertices faces  (0-based 顶点索引)
  ```
- **示例用法**：
  ```haskell
  tetra <- polyhedron [(0,0,1), (1,0,0), (-0.5,0.866,0), (-0.5,-0.866,0)]
                      [[0,1,2], [0,2,3], [0,3,1], [1,3,2]]
  ```
- **注意事项**：
  - 面片顶点顺序按**右手定则外法向**排列；同一面片自动计算统一平面法向并标记锐边，渲染轮廓时会保留清晰棱线。
  - 若用于 `boolOp`，多面体必须是闭合、无自交、法向一致外指的水密流形。

### 2.6 `revolve` / `extrude`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1700`, `L1713`）；Rust：`crates/mathdraw-core/src/solids.rs`（`build_revolve` / `build_extrude`），RPC：`RegisterRevolve` / `RegisterExtrude`。
- **作用简介**：`revolve` 将 $(r, z)$ 轮廓折线绕 $Z$ 轴旋转指定角度区间生成旋转曲面（支持非整圈剖开）；`extrude` 将 $XY$ 平面 2D 轮廓沿 $+Z$ 方向拉伸生成棱柱/管壁（可选上下封盖）。
- **参数格式**：
  ```haskell
  revolve :: [(Double, Double)] -> (Double, Double) -> Int -> Draw Geometry3D
  -- revolve profileRZ (angleStartRad, angleEndRad) uSegs
  extrude :: [Pt2] -> Double -> Int -> Bool -> Draw Geometry3D
  -- extrude profileXY height vSegs capped
  ```
- **示例用法**：
  ```haskell
  goblet <- revolve [(0.5,0), (0.15,0.4), (0.6,1.2)] (0, 1.5*pi) 48
  prism  <- extrude [(0,0), (1,0), (0.5,0.866)] 1.2 4 True
  ```
- **注意事项**：
  - `revolve` 中 $r \ge 0$；若角度跨度 $< 2\pi$，生成的是开放剖切薄壳（默认应配合 `PerSheetGroup` 或 `Gouraud` 渲染，不直接传给 `SolverManifold`）。
  - `extrude` 启用 `capped = True` 时，输入 `profileXY` 应为简单不自交多边形（由 `earcutr` 自动三角化上下盖）。

### 2.7 `sweep` / `circle2d` / `arc2d`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L402`, `L407`, `L416`, `L834`）；Rust：`crates/mathdraw-core/src/sweep.rs`（`sweep_along_curve`），RPC：`Sweep`。
- **作用简介**：沿 3D 脊线使用双反射旋转最小化标架（RMF）零扭曲扫掠 2D 截面；`ClosedProfile` 生成圆管/闭口实体（可选封盖），`OpenProfile` 生成带 `ParametricHost` 的开放丝带曲面。
- **参数格式**：
  ```haskell
  data Profile2D    = ClosedProfile [Pt2] | OpenProfile [Pt2]
  data SweepOptions = SweepOptions { sweepCap :: Bool }
  circle2d :: Double -> Int -> Profile2D
  arc2d    :: Double -> Double -> Double -> Int -> Profile2D -- r theta0 theta1 segs
  sweep    :: Profile2D -> SweepOptions -> Curve3DData -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  pipe   <- helix |> sweep (circle2d 0.18 24) defaultSweep { sweepCap = True }
  ribbon <- helix |> sweep (arc2d 0.25 (-pi/3) (pi/3) 16) defaultSweep
  ```
- **注意事项**：
  - `sweepCap = True` 仅对 `ClosedProfile` 生效；若脊线曲率过大且截面半径超过最小曲率半径，管壁会出现局部自交。

---

## 3. 3D 曲线构造、几何查询与曲面求交

### 3.1 `curve3d` / `curve3dNum` / `curve3dFromPts` / `segment3d`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L459`, `L468`, `L477`, `L1436`）；纯 Haskell 严格采样构造 `Curve3DData`。
- **作用简介**：构造带点列与切向量的 3D 曲线数据。`curve3d` 用 `Dual` 严格采样并同步产出精确解析切向量；`curve3dNum` 用数值差分；`curve3dFromPts` 直接封装点列；`segment3d` 构造两点直线段。
- **参数格式**：
  ```haskell
  curve3d        :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3DData
  curve3dNum     :: (Double -> Pt3)              -> (Double, Double) -> Int -> Curve3DData
  curve3dFromPts :: [Pt3] -> Curve3DData
  segment3d      :: Pt3 -> Pt3 -> Curve3DData
  ```
- **示例用法**：
  ```haskell
  let helix = curve3d (\t -> (cos t, sin t, constD 0.25 * t)) (0, 4*pi) 180
      seg   = segment3d (0, 0, 0) (1, 1, 1)
  ```
- **注意事项**：
  - `Curve3DData` 本身不会直接被渲染，必须通过 `stroke3d` / `stroke3dMarked` / `stroke3dColored` / `colorFunctionCurve` 转为 `Scene3D` 节点。
  - 若后续要做 `sweep`，优先使用 `curve3d` 以获得无差分误差的解析切向量。

### 3.2 `evalCurveAtArc` / `evalCurveTangent` / `evalCurveFrame`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1439`, `L1848`, `L1871`）；纯 Haskell 弧长参数化查询。
- **作用简介**：按归一化弧长参数 $s \in [0, 1]$ 查询曲线上的 3D 位置、单位切向量 $\mathbf{T}$，以及正交标架 $(\mathbf{P}, \mathbf{T}, \mathbf{N}, \mathbf{B})$。
- **参数格式**：
  ```haskell
  evalCurveAtArc   :: Double -> Curve3DData -> Pt3
  evalCurveTangent :: Double -> Curve3DData -> Vec3
  evalCurveFrame   :: Double -> Curve3DData -> (Pt3, Vec3, Vec3, Vec3)
  ```
- **示例用法**：
  ```haskell
  let (p, tVec, nVec, bVec) = evalCurveFrame 0.5 helix
  ```
- **注意事项**：
  - 参数 $s$ 会自动钳位到 `[0, 1]`；当曲线在直线段处曲率为 0 时，`evalCurveFrame` 会自动构造稳定的参考法向避免退化。

### 3.3 `intersectSurfaces` / `intersectSurfacesIn` / `intersectSurfacesWithTimeout` / `firstBranch` / `requireSingleBranch`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L429`–`L431`, `L698`, `L702`, `L847`, `L861`, `L952`）；Rust：`crates/mathdraw-core/src/ssi.rs` + `crates/mathdraw-cas-worker`，RPC：`IntersectSurfaces`。
- **作用简介**：求解两个隐式代数曲面 $F_1(x,y,z)=0$ 与 $F_2(x,y,z)=0$ 的空间交线（SSI）：体素播种 + $2\times 3$ Gauss-Newton 雅可比伪逆高精度投影 + 可选 Giac 子进程奇点锚定。
- **参数格式**：
  ```haskell
  sym                          :: String -> ImplicitEq
  intersectSurfaces            :: ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
  intersectSurfacesIn          :: (Pt3, Pt3) -> Int -> ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
  intersectSurfacesWithTimeout :: Int -> (Pt3, Pt3) -> Int -> ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
  firstBranch                  :: [Curve3DData] -> Draw Curve3DData
  requireSingleBranch          :: [Curve3DData] -> Draw Curve3DData
  ```
- **示例用法**：
  ```haskell
  branches <- intersectSurfaces (sym "x^2 + y^2 + z^2 == 4") (sym "(x - 1)^2 + y^2 == 1")
  primary  <- firstBranch branches
  ```
- **注意事项**：
  - 默认求解包围盒为 `((-2.5,-2.5,-2.5), (2.5,2.5,2.5))`、网格分辨率 `28`；若曲面超出该范围，务必改用 `intersectSurfacesIn` 显式扩大包围盒。
  - 严禁对返回列表直接调用偏函数 `head`，应使用 `firstBranch` / `requireSingleBranch` 或遍历全部分支（如维维安尼曲线在奇点处拆为 2 支）。
  - Giac 超时默认 `1500 ms`，高次多项式可用 `intersectSurfacesWithTimeout` 单独放宽。

### 3.4 `intersectCurveSurface`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1425`）；Rust：`crates/mathdraw-core/src/mesh.rs`（`intersect_curve_surface`），RPC：`IntersectCurveSurface`。
- **作用简介**：利用 `parry3d` BVH 精确计算 3D 曲线与三角网格的全部交点，直接返回真实 `[Pt3]` 供 Haskell 逻辑做垂线、高亮或标注。
- **参数格式**：
  ```haskell
  intersectCurveSurface :: Curve3DData -> Geometry3D -> Draw [Pt3]
  ```
- **示例用法**：
  ```haskell
  hits <- intersectCurveSurface rayCurve sphereMesh
  ```
- **注意事项**：
  - 返回的交点已按相邻距离去重；贴面曲线本身不会产生无意义的密集群交点。

---

## 4. 3D 变换、空间平面、布尔切分与投影反查

### 4.1 `translate3d` / `scale3d` / `transformMesh` 与四元数旋转族
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L635`, `L1069`–`L1105`, `L1245`–`L1275`）；Rust：`crates/mathdraw-core/src/mesh.rs`（`TriMesh3D::transformed`），RPC：`TransformMesh`。
- **作用简介**：无万向节死锁的刚体/仿射网格变换，底层采用单位四元数与列主序 $4\times 4$ 矩阵（法向量自动使用逆转置矩阵更新）。
- **参数格式**：
  ```haskell
  translate3d   :: Vec3 -> Geometry3D -> Geometry3D       -- 轻量纯值平移（延迟合并）
  scale3d       :: Vec3 -> Geometry3D -> Draw Geometry3D
  transformMesh :: [Double] -> Geometry3D -> Draw Geometry3D -- 16 元素列主序 4x4 矩阵
  rotateQuat    :: Quat -> Geometry3D -> Draw Geometry3D
  rotateAxis    :: Vec3 -> Double -> Geometry3D -> Draw Geometry3D -- 轴向量, 弧度
  rotateX, rotateY, rotateZ :: Double -> Geometry3D -> Draw Geometry3D
  rotateFromTo  :: Vec3 -> Vec3 -> Geometry3D -> Draw Geometry3D
  -- 辅助纯值四元数构造：quatIdentity, quatNormalize, quatMul, quatAxisAngle, quatFromTo
  ```
- **示例用法**：
  ```haskell
  tilted <- cyl |> rotateAxis (1, 0, 0) (pi / 6) >>= scale3d (1.0, 1.0, 1.2)
  ```
- **注意事项**：
  - 所有旋转角度单位均为**弧度（rad）**，非角度制。
  - `translate3d` 是纯函数（不发 RPC），而旋转与缩放返回 `Draw Geometry3D`（在 `>>=` 链中调用）。
  - 非均匀 `scale3d` 会同步用逆转置矩阵校正法向，但 `ParametricHost` 仍以原参数域工作。

### 4.2 空间平面构造：`planeZ` / `planeXY` / `planeXZ` / `planeYZ` / `planeFromPointNormal` / `planeFromPoints`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L643`–`L659`）；纯 Haskell 构造 `Plane3D = (a, b, c, d)` 表示 $ax+by+cz+d=0$。
- **作用简介**：构造用于切分（`cutByPlane`）与空间投影（`project*`）的任意三维平面。
- **参数格式**：
  ```haskell
  planeZ, planeXY, planeXZ, planeYZ :: Double -> Plane3D
  planeFromPointNormal              :: Pt3 -> Vec3 -> Plane3D
  planeFromPoints                   :: Pt3 -> Pt3 -> Pt3 -> Plane3D
  ```
- **示例用法**：
  ```haskell
  let p = planeFromPointNormal (0, 0, 0.5) (0.3, 0.0, 1.0)
  ```
- **注意事项**：
  - `planeFromPoints p0 p1 p2` 要求三点不共线，法向按 $(p_1 - p_0) \times (p_2 - p_0)$ 确定；`cutByPlane` 中 $ax+by+cz+d \ge 0$ 归入 `cutUpper`，另一侧归入 `cutLower`。

### 4.3 `withSolver` / `cutByPlane` / `boolOp` / `boolUnion` / `boolIntersect` / `boolDiff`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L310`, `L311`, `L640`, `L797`, `L874`–`L890`）；Rust：`crates/mathdraw-core/src/boolean.rs` 与 `cut.rs`，RPC：`CutByPlane` / `BoolOp`。
- **作用简介**：对 3D 网格执行平面剖切（返回上下两半 `CutResult`）及水密实体布尔并/交/差运算；默认自动路由求解器，也支持 `withSolver` 显式覆盖。
- **参数格式**：
  ```haskell
  data GeometrySolver = SolverAuto | SolverLightCut | SolverManifold | SolverCgal
  data CutOptions     = CutOptions { cutCap :: Bool }
  data CutResult      = CutResult  { cutLower :: Geometry3D, cutUpper :: Geometry3D }
  withSolver    :: GeometrySolver -> Geometry3D -> Geometry3D
  cutByPlane    :: Plane3D -> CutOptions -> Geometry3D -> Draw CutResult
  boolOp        :: BoolOp -> Geometry3D -> Geometry3D -> Draw Geometry3D
  boolUnion, boolIntersect, boolDiff :: Geometry3D -> Geometry3D -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  cutRes <- cyl |> withSolver SolverLightCut |> cutByPlane (planeZ 0.6) defaultCut { cutCap = True }
  carved <- boolDiff sphMesh cylSolid
  ```
- **注意事项**：
  - `boolOp`（Manifold 后端）**严格要求两个输入均为闭合水密流形**；开放曲面请使用 `SolverLightCut`（或 `SolverAuto` 走 `cutByPlane`），误传入开放曲面会立即返回结构化 `DrawError`。
  - `SolverCgal` 当前仅保留接口占位，显式调用会返回 `SOLVER_UNAVAILABLE`。

### 4.4 单对象空间平面投影：`projectCurveOntoPlane` / `projectCurveAlong` / `projectMeshOntoPlane` / `projectMeshAlong`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L685`, `L691`, `L893`, `L906`）；Rust：`crates/mathdraw-core/src/project.rs`，RPC：`ProjectMesh`。
- **作用简介**：将 3D 曲线或 3D 网格正交投影（沿平面法向）或斜投影（沿指定光线方向）到任意 `Plane3D` 上；网格投影内部经 `i_overlay` 2D 布尔并集去重叠，生成无重影纯矢量投影面。
- **参数格式**：
  ```haskell
  projectCurveOntoPlane :: Plane3D -> Curve3DData -> Curve3DData             -- 纯函数
  projectCurveAlong     :: Plane3D -> Vec3 -> Curve3DData -> Draw Curve3DData
  projectMeshOntoPlane  :: Plane3D -> Geometry3D -> Draw Geometry3D
  projectMeshAlong      :: Plane3D -> Vec3 -> Geometry3D -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  shadow <- projectMeshAlong (planeXY (-1.5)) (0.4, 0.2, -1.0) knotMesh
  ```
- **注意事项**：
  - 斜投影方向 `dir` 与平面平行（$|\hat{\mathbf{n}}\cdot\hat{\mathbf{d}}| < 10^{-9}$）会返回结构化错误 `DEGENERATE_PROJECTION`。
  - 若投影面与底座平面重合，建议沿法向微移 `0.002` 或调整深度以避免与底座 Z-fighting。

### 4.5 `boundingBox` / `projectPoint`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1812`, `L1831`）；Rust：`crates/mathdraw-daemon/src/dispatch.rs`，RPC：`BoundingBox` / `ProjectPoint`。
- **作用简介**：`boundingBox` 返回几何体世界坐标轴对齐包围盒 `(pMin, pMax)`；`projectPoint` 将 3D 世界点反查为指定相机与视口下的 2D 物理 `pt` 坐标（用于 `overlay2d` 精准引线标注）。
- **参数格式**：
  ```haskell
  boundingBox  :: Geometry3D -> Draw (Pt3, Pt3)
  projectPoint :: CameraSpec -> Viewport -> Pt3 -> Draw (Maybe Pt2)
  ```
- **示例用法**：
  ```haskell
  (bMin, bMax) <- boundingBox mesh
  mPt2         <- projectPoint cam vp (1.0, 0.0, 0.5)
  ```
- **注意事项**：
  - `projectPoint` 返回 `Nothing` 表示该点位于相机近裁剪面之后（不可见）。
  - 返回的 `(x, y)` 坐标系以视口**左下角为 `(0, 0)`**、单位为物理 `pt`，可直接传给 `overlay2d` 中的 `moveTo`/`lineTo`/`stampAsset2d`。

---

## 5. 批量实例化与逐顶点着色（ColorFunction）

### 5.1 `instancedMesh` / `mat4FromPosDirScale`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1727`, `L1748`）；Rust：`crates/mathdraw-core/src/solids.rs`（`build_instanced_mesh`），RPC：`BuildInstancedMesh`。
- **作用简介**：将单个模板几何体按一组 `(4x4 列主序矩阵, 可选实例 RGB 色)` 批量合并为单个共享网格句柄，专为 3D 向量场数百箭头、采样点云与晶格阵列设计。
- **参数格式**：
  ```haskell
  mat4FromPosDirScale :: Pt3 -> Vec3 -> Double -> [Double]
  instancedMesh       :: Geometry3D -> [([Double], Maybe (Double, Double, Double))] -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  let mats = [ (mat4FromPosDirScale p dir 0.25, Just (r, g, b)) | (p, dir, r, g, b) <- arrows ]
  field <- instancedMesh unitArrow mats
  ```
- **注意事项**：
  - `mat4FromPosDirScale pos dir scale` 默认将模板的 **`+Z` 轴**对准 `dir` 方向（与 `cone` 默认沿 `+Z` 延伸一致）。
  - 实例颜色通道范围是 `[0.0, 1.0]`，设置后会自动填充网格的 `vertex_colors`，渲染时应将材质底色设为 `white`（`rgb 1 1 1`）以免底色乘算变暗。

### 5.2 曲面逐顶点标量/RGB 着色：`Colormap` / `applyScalarColormap` / `setVertexColors` / `paramSurfaceWithScalar`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L560`, `L1767`, `L1781`, `L1794`）；Rust：`crates/mathdraw-core/src/solids.rs` + `crates/mathdraw-export/src/gouraud.rs`，RPC：`ApplyScalarColormap` / `SetVertexColors`。
- **作用简介**：为任意网格写入逐顶点标量色带映射或自定义 RGB 颜色，直接对接 PDF Shading Type 4 原生 Gouraud 逐顶点插值，实现曲面高斯曲率 $K$、平均曲率 $H$、高程热力图与势能面。
- **参数格式**：
  ```haskell
  data Colormap = Viridis | Plasma | CoolWarm | Turbo
  applyScalarColormap    :: Geometry3D -> [Double] -> Colormap -> Draw Geometry3D
  setVertexColors        :: Geometry3D -> [(Double, Double, Double)] -> Draw Geometry3D
  paramSurfaceWithScalar :: (Dual -> Dual -> (Dual, Dual, Dual))
                         -> (Double -> Double -> Double)
                         -> (Double, Double) -> (Double, Double)
                         -> (Int, Int) -> (Bool, Bool) -> Colormap -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  heatSurf <- paramSurfaceWithScalar saddleFn gaussCurv (-1, 1) (-1, 1) (48, 48) (False, False) CoolWarm
  ```
- **注意事项**：
  - `applyScalarColormap` 会自动按输入列表的 `[min, max]` 归一化映射；若列表中所有值相等则安全回退到 `0.5`。
  - `scalars` 或 `colors` 的长度必须与目标网格顶点数一致（对 `paramSurface` 为 `(uSegs+1)*(vSegs+1)`）。
  - 渲染逐顶点着色网格时，务必使用 `matShading = Gouraud` 且 `matBaseColor = rgb 1 1 1 |> withAlpha ...`（因为光照乘算会将顶点色与 `matBaseColor` 相乘）。

### 5.3 曲线逐顶点渐变着色：`stroke3dColored` / `colorFunctionCurve` / `evalColormapHs`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1932`, `L1956`, `L1961`）；Rust：`crates/mathdraw-core/src/hlr.rs`（`clip_curve_hlr_colored`）与 `crates/mathdraw-export/src/{lib,svg}.rs`。
- **作用简介**：对等 Mathematica `ColorFunction` 的 3D 曲线逐顶点渐变原语。曲线经 3D HLR 消隐打断时自动按切分参数线性插值端点色，可见实线段与隐藏虚线段共享连续渐变色。
- **参数格式**：
  ```haskell
  evalColormapHs     :: Colormap -> Double -> Color -- t in [0, 1]
  stroke3dColored    :: StrokeStyle -> Maybe StrokeStyle -> [Color] -> Curve3DData -> Scene3D
  colorFunctionCurve :: (Pt3 -> Double -> Color) -> StrokeStyle -> Maybe StrokeStyle -> Curve3DData -> Scene3D
  ```
  `colorFunctionCurve` 的回调接收 `(当前三维点, 归一化参数 t ∈ [0, 1]) -> Color`。
- **示例用法**：
  ```haskell
  let orbitNode = orbitC |> colorFunctionCurve (\(_, _, z) _ -> evalColormapHs Plasma ((z + 1) / 2))
                                               (strokeSolid white 1.8)
                                               (Just (strokeDashed white 1.1 2.4 1.8))
  ```
- **注意事项**：
  - 传入的 `StrokeStyle` 中只使用其**线宽、虚线模式与透明度 `alpha`**，RGB 颜色会被逐顶点颜色覆盖。
  - 若使用 `stroke3dColored`，颜色列表长度必须与 `curveDataPts` 长度一致，否则回退为纯色描边。

---

## 6. 外部 2D / 3D 资产导入与文本 / 公式矢量化

### 6.1 2D 资产导入：`input` / `inputSvg` / `inputImage` / `inputPdfPage` / `inputPdfDoc` / `pdfPage`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1295`–`L1321`）；Rust：`crates/mathdraw-core/src/asset.rs`（`usvg` / `hayro-svg` / `image`），RPC：`ImportAsset` / `ImportPdfDoc` / `ExtractPdfPage`。
- **作用简介**：100% 纯 Rust 零外部 CLI 依赖导入外部 2D 矢量/位图资产并缓存于 `DaemonCache`，统一返回 `Asset2D`（可直接用于 `wrapOntoAsset`、`label3dAt`、`marker3d`、`stampAsset2d`）。
- **参数格式**：
  ```haskell
  input        :: FilePath -> Draw Asset2D              -- 按后缀自动分发，.pdf 默认第 1 页
  inputSvg     :: FilePath -> Draw Asset2D
  inputImage   :: FilePath -> Draw Asset2D              -- PNG / JPG
  inputPdfPage :: FilePath -> Int -> Draw Asset2D       -- 1-based 页码
  inputPdfDoc  :: FilePath -> Draw PdfDoc               -- 多页 PDF 句柄复用
  pdfPage      :: Int -> PdfDoc -> Draw Asset2D         -- 1-based 页码
  ```
- **示例用法**：
  ```haskell
  badge <- input "assets/badge.svg"
  doc   <- inputPdfDoc "assets/figures.pdf"
  pg2   <- pdfPage 2 doc
  ```
- **注意事项**：
  - `inputPdfPage` 与 `pdfPage` 的页码均为 **1-based**（第 1 页传 `1`）。
  - 相对路径会在 Haskell 侧通过 `makeAbsolute` 转为绝对路径再发往 daemon，因此相对路径以**当前运行进程工作目录**为准。

### 6.2 普通文本与 LaTeX 公式矢量化：`textLayout` / `textLayoutWithFont` / `texLayout` / `texAsset`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L939`, `L1330`, `L1341`, `L1353`）；Rust：`crates/mathdraw-core/src/{asset,formula}.rs`（`ttf-parser` + `DvisvgmProvider`），RPC：`TextLayout` / `TexLayout` / `TexAsset`。
- **作用简介**：`textLayout` 用纯 Rust `ttf-parser` 将普通字符串离线矢量化（零 TeX 依赖，保留 `O`/`A`/`0` 孔洞）；`texAsset` 通过可插拔 `FormulaProvider`（默认按需 `latex` + `dvisvgm --no-fonts`）将 LaTeX 数学公式转为纯矢量 `Asset2D`；`texLayout` 为旧版仅返回 `FormulaLayout2D` 折线的兼容接口。
- **参数格式**：
  ```haskell
  textLayout         :: String -> Double -> Draw Asset2D
  textLayoutWithFont :: FilePath -> String -> Double -> Draw Asset2D
  texAsset           :: String -> Draw Asset2D
  texLayout          :: String -> Draw FormulaLayout2D
  ```
- **示例用法**：
  ```haskell
  title <- textLayout "Gauss-Bonnet" 12.0
  eq    <- texAsset "\\iint_M K\\,dA = 2\\pi\\chi(M)"
  ```
- **注意事项**：
  - `texAsset` 会自动在数学模式下排版公式，**不要**在外层多包 `$...$`；在 Haskell 字符串中反斜杠需双写（如 `"\\pi"`）。
  - 若需要带孔洞的字母贴面或悬浮，请始终使用 `texAsset` / `textLayout` + `wrapOntoAsset`（而非仅支持单环的旧版 `texLayout` + `wrapOnto`）。

### 6.3 外部 3D 网格导入：`importMesh3d` / `importObj` / `importStl` / `MeshImportOpts`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L1895`–`L1928`）；Rust：`crates/mathdraw-core/src/mesh_io.rs`，RPC：`ImportMesh3D`。
- **作用简介**：纯 Rust 零外部依赖导入 Wavefront `.obj`（支持 `v`/`vt`/`vn`、多边形扇形三角化、负索引）与 ASCII / Binary `.stl` 模型，返回标准 `Geometry3D` 句柄，可无缝参与材质光照、轮廓消隐、逐顶点着色与 `instancedMesh`。
- **参数格式**：
  ```haskell
  data MeshImportOpts = MeshImportOpts
    { importCreaseAngleDeg   :: Double -- 折痕平滑角阈值（默认 35.0°）
    , importRecomputeNormals :: Bool   -- 是否强制重算法向（默认 False）
    , importNormalizeUnit    :: Bool   -- 是否居中并缩放到 [-1, 1] 单位包围盒（默认 True）
    }
  defaultMeshImportOpts :: MeshImportOpts
  importMesh3d :: FilePath -> MeshImportOpts -> Draw Geometry3D
  importObj    :: FilePath -> Draw Geometry3D
  importStl    :: FilePath -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  knot <- importObj "review/assets/trefoil_knot.obj"
  gear <- importMesh3d "review/assets/bevel_gear.stl" defaultMeshImportOpts { importCreaseAngleDeg = 30.0 }
  ```
- **注意事项**：
  - STL 格式本身不含顶点法向，导入时会自动按 `importCreaseAngleDeg` 计算平滑/锐边混合顶点法向；机械件建议 `25°–35°`，有机光滑曲面可放宽到 `60°`。
  - 外部导入网格默认不带解析 `ParametricHost`，因此不支持 `wrapOnto` / `unwrapUV`。

---

## 7. 2D 自由矢量路径、覆盖层与裁剪

### 7.1 `PathCmd` 构造子与 `path2dItem` / `path2d` / `svgPath`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L511`–`L525`, `L1465`–`L1483`, `L1591`, `L1599`）；Rust：`crates/mathdraw-core/src/path2d.rs` 与 `asset.rs`，RPC：`BuildPath2D` / `ParseSvgPath`。
- **作用简介**：与 PDF 原生路径指令（`m`/`l`/`c`/`h`/`f`/`S`）1:1 对应的 2D 矢量路径构造原语，及基于 `usvg` 的 SVG `d="..."` 路径快捷解析，统一产出 `Asset2D`。
- **参数格式**：
  ```haskell
  moveTo, lineTo :: Pt2 -> PathCmd
  cubicTo        :: Pt2 -> Pt2 -> Pt2 -> PathCmd
  quadTo         :: Pt2 -> Pt2 -> PathCmd
  arcTo          :: Double -> Double -> Double -> Bool -> Bool -> Pt2 -> PathCmd -- rx ry xRotDeg largeArc sweep endPt
  closePath      :: PathCmd
  path2dItem     :: [PathCmd] -> Maybe Color -> Maybe StrokeStyle -> Path2DItem
  path2d         :: [Path2DItem] -> Draw Asset2D
  svgPath        :: String -> Maybe Color -> Maybe StrokeStyle -> Draw Asset2D
  ```
- **示例用法**：
  ```haskell
  arrow <- path2d [path2dItem [moveTo (0,0), lineTo (-8,3), lineTo (-6,0), lineTo (-8,-3), closePath]
                              (Just crimson) Nothing]
  star  <- svgPath "M 0,-10 L 3,-3 L 10,-3 L 4,2 L 6,9 L 0,5 L -6,9 L -4,2 L -10,-3 L -3,-3 Z"
                   (Just gold) (Just (strokeSolid brown 1.2))
  ```
- **注意事项**：
  - `path2d` 构造出的 `Asset2D` 既可用于 2D 覆盖层（`stampAsset2d`），也可直接作为 `ScreenMarker` 箭头或经 `wrapOntoAsset` 贴到 3D 曲面上。
  - `svgPath` 支持闭合路径的外扩描边（带 miter 钳位）及多子路径孔洞；若路径包含描边，包围盒会自动按半线宽外扩防止边缘被裁切。

### 7.2 `overlay2d` / `clipBy2d` / `stampAsset2d` / `render2dOverlay`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L526`–`L540`, `L1609`–`L1618`）；Rust：`crates/mathdraw-export/src/overlay.rs`，RPC：`Render2DOverlay` / 嵌入 `Render2D`。
- **作用简介**：在 3D 视口最上层叠加 2D 物理 `pt` 矢量层（图例、色条、引线框、裁剪窗），或使用 `render2dOverlay` 直接生成纯 2D 矢量面板（无需 3D 场景）。
- **参数格式**：
  ```haskell
  stampAsset2d    :: Double -> Double -> Double -> Double -> Maybe Color -> Asset2D -> StampedAsset2D
  -- stampAsset2d xPt yPt widthPt heightPt overrideColor asset
  clipBy2d        :: [PathCmd] -> Overlay2DLayer -> Overlay2DLayer
  overlay2d       :: Overlay2DLayer -> Scene3D
  render2dOverlay :: Viewport -> Overlay2DLayer -> Draw Diagram2D
  ```
- **示例用法**：
  ```haskell
  let layer = Overlay2DLayer Nothing [frameItem] [stampAsset2d 12 12 80 14 (Just black) lblAsset]
              |> clipBy2d clipRectCmds
      scene = main3d <> overlay2d layer
  ```
- **注意事项**：
  - 2D 覆盖层坐标原点为当前视口**左下角 `(0, 0)`**，单位为物理 `pt`（与 `projectPoint` 返回坐标系完全一致）。
  - `clipBy2d` 的裁剪路径务必以 `closePath` 闭合，否则部分 PDF 阅读器的非零环绕裁剪可能出现意外行为。

---

## 8. 曲面 UV 贴合与参数域展开

### 8.1 `uvRect` / `WrapOptions` / `wrapOnto` / `wrapOntoAsset`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L389`–`L399`, `L813`, `L1371`）；Rust：`crates/mathdraw-core/src/wrap.rs`，RPC：`WrapOnto` / `WrapAssetOnto`。
- **作用简介**：将 2D 矢量轮廓或任意 `Asset2D`（多色 SVG、PDF 页面、PNG/JPG 位图、带孔洞文本/公式）映射到带 `ParametricHost` 的 3D 曲面指定 $(u,v)$ 矩形区域内，并自动参与视线折痕裁剪与跨物体 `i_overlay` 遮挡消隐。
- **参数格式**：
  ```haskell
  uvRect        :: (Double, Double) -> (Double, Double) -> UVRect
  data WrapOptions = WrapOptions { wrapLift :: Double, wrapSubdivMax :: Double }
  wrapOnto      :: Geometry3D -> UVRect -> WrapOptions -> Color -> Maybe Color -> [Pt2] -> Draw WrappedPoly3D
  wrapOntoAsset :: Geometry3D -> UVRect -> WrapOptions -> Maybe Color -> Maybe Color -> Asset2D -> Draw WrappedPoly3D
  ```
  `wrapOntoAsset` 的第 4/5 参数为 `(覆盖可见色, 覆盖隐藏色)`；传 `Nothing` 时保留 SVG/PDF/位图的原始多色。
- **示例用法**：
  ```haskell
  wrapped <- wrapOntoAsset cyl (uvRect (-0.5, 0.5) (-0.4, 0.4)) defaultWrap (Just navy) Nothing eqAsset
  ```
- **注意事项**：
  - `wrapOntoAsset` 是首选接口（支持带孔洞复合路径、多色矢量与位图）；`wrapOnto` 仅接收单个简单多边形点列。
  - `wrapLift` 默认沿曲面法向微抬 `0.005` 以防掠射角自遮挡闪烁；若宿主是 `1×1` 平面 `paramSurface`，内核自动走零细分仿射快路径。
  - 返回的 `WrappedPoly3D` 需经 `wrappedNode` 加入 `Scene3D`。

### 8.2 `unwrapUV` / `unwrapUVCurves` / `unwrapUVWithPolys`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L919`, `L935`, `L1403`）；Rust：`crates/mathdraw-core/src/project.rs`（`unwrap_uv`），RPC：`UnwrapUv`。
- **作用简介**：将落在参数曲面宿主上的 3D 曲线与贴面多边形逆映射回 2D $(u,v)$ 参数域，自动在跨周期接缝（如 $|\Delta u| > \pi$）处插值断链并生成可直接排版的 `Diagram2D`。
- **参数格式**：
  ```haskell
  unwrapUV          :: Geometry3D -> Viewport -> [Curve3D] -> Draw Diagram2D
  unwrapUVCurves    :: Geometry3D -> Viewport -> StrokeStyle -> [Curve3DData] -> Draw Diagram2D
  unwrapUVWithPolys :: Geometry3D -> Viewport -> [Curve3D] -> [WrappedPoly3D] -> Draw Diagram2D
  ```
- **示例用法**：
  ```haskell
  uvPanel <- unwrapUVWithPolys cylLower (viewport 220 140) [vivianiCurve] [wrappedEq]
  ```
- **注意事项**：
  - 仅适用于带有 `ParametricHost` 的几何体（`cylinder`、`sphere`、`paramSurface`、`cone`、`loft`、开放 `sweep` 及其切分/布尔衍生体）；外部 `.obj`/`.stl` 不支持 UV 展开。

---

## 9. 场景装配、材质光照、轮廓消隐、标注与标记

### 9.1 场景节点与曲线装饰：`meshNode` / `wrappedNode` / `stroke3d` / `stroke3dMarked` / `startMarker` / `endMarker` / `midMarkers` / `marker3d`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L541`–`L559`, `L597`, `L600`, `L632`, `L1633`–`L1652`）；Rust：`crates/mathdraw-core/src/markers.rs`。
- **作用简介**：将网格、贴面多边形、曲线与 3D 点标记装配为可经 `(<>)` 组合的 `Scene3D`。曲线支持附加 2D 屏幕物理尺寸箭头（`ScreenMarker`）与 3D 切向锥体箭头（`ConeMarker3D`）；`marker3d` 在 3D 空间锚点放置参与深度遮挡测试的 2D 物理尺寸符号。
- **参数格式**：
  ```haskell
  meshNode       :: Geometry3D -> Scene3D
  wrappedNode    :: WrappedPoly3D -> Scene3D
  stroke3d       :: StrokeStyle -> Maybe StrokeStyle -> Curve3DData -> Scene3D -- 可见样式, 隐藏虚线样式
  data MarkerKind
    = ScreenMarker Asset2D Double Double (Maybe Color) -- 资产, 宽pt, 高pt, 覆盖色
    | ConeMarker3D Double Double Color                 -- 底半径, 高, 颜色
  startMarker    :: MarkerKind -> Scene3D -> Scene3D
  endMarker      :: MarkerKind -> Scene3D -> Scene3D
  midMarkers     :: [(Double, MarkerKind)] -> Scene3D -> Scene3D -- [(归一化弧长位置, 标记)]
  stroke3dMarked :: StrokeStyle -> Maybe StrokeStyle -> [CurveMarker] -> Curve3DData -> Scene3D
  marker3d       :: Pt3 -> Asset2D -> Double -> Double -> Maybe Color -> Bool -> Scene3D
  -- marker3d pos asset widthPt heightPt color depthTest
  ```
- **示例用法**：
  ```haskell
  let cNode = helix |> stroke3d visStyle (Just hidStyle)
                    |> endMarker (ConeMarker3D 0.06 0.18 crimson)
      ptHit = marker3d (1, 0, 0) dotAsset 5.0 5.0 (Just crimson) True
  ```
- **注意事项**：
  - `startMarker` / `endMarker` / `midMarkers` 仅作用于当前 `Scene3D` 中已有的曲线节点；若对合并后的整个场景调用，会同时给所有曲线加上箭头，建议仅管道作用于单条曲线节点。
  - `marker3d` 的最后一个 `Bool` 参数为 `True` 时参与真实 3D BVH 遮挡测试（被前面曲面挡住时不显示），`False` 时始终悬浮于最前。

### 9.2 3D 悬浮标注：`labelNode` / `label3dAt` / `textLabel3d` / `texLabel3d`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L502`–`L510`, `L1158`, `L1161`, `L1361`, `L1366`）。
- **作用简介**：在 3D 锚点处放置始终正对相机的屏幕对齐 Billboard 矢量标注，保持精确 `1:1` 物理 `pt` 字号。
- **参数格式**：
  ```haskell
  textLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D -- 锚点, 文本, 字号pt, 颜色
  texLabel3d  :: Pt3 -> String -> Double -> Color -> Draw Scene3D -- 锚点, LaTeX源码, 目标高pt, 颜色
  label3dAt   :: Pt3 -> Pt2 -> Double -> Maybe Color -> Asset2D -> Scene3D -- 锚点, 屏幕偏移pt, 目标高pt, 颜色, 资产
  labelNode   :: Label3D -> Scene3D
  ```
- **示例用法**：
  ```haskell
  lbl <- texLabel3d (0, 0, 1.3) "\\Gamma = S^2 \\cap C" 10.0 black
  ```
- **注意事项**：
  - 悬浮标注始终绘制在 3D 几何最上层（不随曲面透视变形）；如需随平面/曲面透视变形的贴面文字，请使用 `textLayout`/`texAsset` + `wrapOntoAsset`。

### 9.3 颜色、描边、材质、轮廓、光照与相机修饰器
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L267`–`L362`, `L606`–`L629`）。
- **作用简介**：纯函数式颜色/描边构造器与 Object-Last 场景渲染配置。
- **参数格式**：
  ```haskell
  -- 颜色：rgb :: Double -> Double -> Double -> Color; withAlpha :: Double -> Color -> Color
  -- 预设色：black, white, slate, crimson, warmgray, cobalt, coral
  -- 描边：stroke, strokeWidthPt, withAlphaStroke, dashed, strokeSolid, strokeDashed
  data TransparencyMode = PerFacet | PerSheetGroup | WholeObjectGroup
  data ShadingMode      = Faceted  | Gouraud
  material         :: MaterialSpec     -> Scene3D -> Scene3D
  transparency     :: TransparencyMode -> Scene3D -> Scene3D
  shading          :: ShadingMode      -> Scene3D -> Scene3D
  celBands         :: Int              -> MaterialSpec -> MaterialSpec
  silhouette       :: StrokeStyle -> Scene3D -> Scene3D
  hiddenSilhouette :: StrokeStyle -> Scene3D -> Scene3D
  silhouetteBoth   :: StrokeStyle -> StrokeStyle -> Scene3D -> Scene3D
  lighting         :: LightingSpec -> Scene3D -> Scene3D
  camera           :: CameraSpec   -> Scene3D -> Scene3D
  orthoCamera      :: Pt3 -> Pt3 -> Double -> CameraSpec -- eye, target, halfHeight
  ```
- **示例用法**：
  ```haskell
  let view = (mesh |> meshNode |> material defaultMat |> shading Gouraud |> silhouetteBoth visSil hidSil)
             |> lighting defaultLight
             |> camera (orthoCamera (4, 3, 2) (0, 0, 0) 2.2)
  ```
- **注意事项**：
  - **`PerSheetGroup` vs `PerFacet` 防白缝规范**：`defaultMat` 已默认使用 `PerSheetGroup`。若对**无网格线（`matMeshEdge = Nothing`）的半透明 `Faceted` 平面/网格**显式设为 `PerFacet`，PDF 抗锯齿合成会在相邻三角公共边处产生白色细缝；此时务必保持 `PerSheetGroup` 或改用 `Gouraud`。
  - **`WholeObjectGroup`**：会将闭合体前壁完全遮死后壁，仅适用于不需透视后壁的实心装配体。
  - **隐藏轮廓层级**：`hiddenSilhouette` 绘制于背面与正面之间——正面完全不透明时会自然遮挡，半透明时按真实 alpha 透出。

---

## 10. 2D 物理排版、视口渲染与多格式导出

### 10.1 2D 物理排版：`viewport` / `mm` / `cm` / `strutX` / `strutY` / `(|||)` / `(===)` / `hcat` / `vcat` / `grid`
- **声明位置**：`haskell/src/MathDraw/Std/Layout.hs`（`L1`–`L81`，常用项由 `MathDraw.Core` 重导出）。
- **作用简介**：以物理印刷单位 PostScript `pt`（`1 mm ≈ 2.8346 pt`）组合多个子图面板，保证所有字号与线宽 `1:1` 精准对齐。
- **参数格式**：
  ```haskell
  infixl 6 |||
  infixl 5 ===
  viewport :: Double -> Double -> Viewport
  mm, cm   :: Double -> Double
  strutX, strutY :: Double -> Diagram2D
  (|||), (===)   :: Diagram2D -> Diagram2D -> Diagram2D
  hcat, vcat     :: [Diagram2D] -> Diagram2D
  grid           :: Double -> Double -> [[Diagram2D]] -> Diagram2D -- gapX, gapY, rows
  ```
- **示例用法**：
  ```haskell
  let page = (panelA ||| strutX 12 ||| panelB) === strutY 14 === panelBottom
  ```
- **注意事项**：
  - `(|||)` 优先级（`6`）高于 `(===)`（`5`），因此水平并排默认比垂直堆叠结合更紧。

### 10.2 `renderViewport` / `render2d` / `outputPdf` / `outputSvg` / `outputGltf`
- **声明位置**：`haskell/src/MathDraw/Core.hs`（`L999`–`L1048`）；Rust：`crates/mathdraw-export/src/{lib,svg,gltf_export}.rs`，RPC：`Render2D` / `ExportPdf` / `ExportSvg` / `ExportGltf`。
- **作用简介**：将 `Scene3D` 降维消隐并投影渲染为固定物理宽高的 `Diagram2D` 面板，再导出为无损压缩纯矢量 PDF、纯 `<path>` 零字体依赖 SVG 或单文件二进制 glTF 2.0（`.glb`）。
- **参数格式**：
  ```haskell
  renderViewport :: Viewport -> Scene3D -> Draw Diagram2D
  render2d       :: (Double, Double) -> Scene3D -> Draw Diagram2D
  outputPdf      :: FilePath -> Diagram2D -> Draw ()
  outputSvg      :: FilePath -> Diagram2D -> Draw ()
  outputGltf     :: FilePath -> Scene3D   -> Draw ()
  ```
- **示例用法**：
  ```haskell
  p1 <- renderViewport (viewport 220 195) scene
  outputPdf  "review/demo.pdf" p1
  outputSvg  "review/demo.svg" p1
  outputGltf "review/demo.glb" scene
  ```
- **注意事项**：
  - `outputPdf` 与 `outputSvg` 接收**排版后的 `Diagram2D`**，而 `outputGltf` 直接接收**原始 3D `Scene3D`**（保留真实 3D 顶点、法向与 PBR 透明材质）。
  - 同一脚本中可对同一 `Diagram2D` 连续调用 `outputPdf` 与 `outputSvg`，不会重复触发 3D 消隐计算。
