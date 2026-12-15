# MathDraw 全量绘图原语接口参考手册

本文档按功能分类梳理 `MathDraw` 已实现的全部底层绘图、几何、资产导入、着色、标注、排版与导出原语。

- **语言与导入**　Haskell2010，零语言扩展。绘图程序导入 `MathDraw.Core`。对偶数运算由 `MathDraw.Core.Dual` 提供，完整排版接口见 `MathDraw.Std.Layout`。
- **模块边界**　手册中的声明位置用于查阅源码。Cabal 将 `MathDraw.Core.{Types,Geometry,Encode,Session,Ops,Scene,Tolerance}` 列为内部模块。`Draw`、`Geometry3D`、`Asset2D`、`Diagram2D`、`Curve3D`、`Scene3D`、`Wrapped3D` 通过门面导出抽象类型。使用原语构造几何对象，通过 `runMathDraw` 或 `runMathDrawDefault` 执行动作。
- **求值模型**：轻量类型构造与样式/场景修饰为纯函数；重几何计算、资产解析、空间查询与渲染统一在 `Draw` Monad 中经本地 Unix Domain Socket（MessagePack）即时调用常驻 `mathdraw-daemon`（带内容哈希 LRU 缓存与 Session Pinning）。
- **参数顺序约定**：所有管道修饰函数遵循 **Object-Last**（被操作对象放最后一个参数），配合高优先级 `(|>)`（`infixl 8`，高于 `<>` 的 `6`、`|||` 的 `6`、`===` 的 `5`）链式书写。

三维渲染统一使用 §10.2 的 `renderWith`，贴面和展开使用 §8 的 `wrapWith`、`unwrapUVItems` 和 `unwrapVisibleUV`。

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
11. [标准库组合](#11-标准库组合)

---

## 1. 运行时会话、管道运算符与自动微分

### 1.1 `runMathDraw` / `runMathDrawDefault`
- **声明位置**：`haskell/src/MathDraw/Core/Session.hs`（经 `MathDraw.Core` 重导出）；守护进程在 `crates/mathdraw-daemon/src/dispatch/mod.rs` 处理 `EndSession`，断连清理由 `crates/mathdraw-daemon/src/server.rs` 负责。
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
  - 两个入口都在执行绘图操作前发送 `RequireProtocol`，要求协议版本 2。遇到 `PROTOCOL_MISMATCH` 时，请同步构建 Haskell 客户端和 daemon，并重启常驻进程。
  - `Geometry3D`、`Asset2D`、`Wrapped3D` 和 `Diagram2D` 对应的远程句柄仅在当前会话期间受 Session Pinning 保护，**不要**把句柄跨越不同 `runMathDraw` 调用复用。

用户组合可以用 `haskell/src/MathDraw/Core/Types.hs` 中的 `drawError :: DrawError -> Draw a` 提前结束当前动作，例如 `drawError (DrawError "INVALID_AXIS" "Coincident points")`。

### 1.2 `(|>)` 与核心几何别名
- **声明位置**：`haskell/src/MathDraw/Core/Types.hs`（经 `MathDraw.Core` 重导出）。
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
- **声明位置**：`haskell/src/MathDraw/Core/Scene.hs`（类型定义见 `Types.hs`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/geometry/mesh.rs`（`TriMesh3D::cylinder` / `TriMesh3D::sphere`），RPC：`RegisterPrimitive` / 内联 `GeomInput::Inline`。
- **作用简介**：构造带精确解析法向与周期性 `ParametricHost` 的圆柱体与球体（纯值构造，首次送入 RPC 时自动注册并缓存）。
- **参数格式**：
  ```haskell
  data CylinderSpec = CylinderSpec { cylCenter :: Pt3, cylRadius :: Double, cylZMin :: Double, cylZMax :: Double, cylUSegs :: Int, cylVSegs :: Int, cylCapped :: Bool }
  data SphereSpec   = SphereSpec   { sphCenter :: Pt3, sphRadius :: Double, sphUSegs :: Int, sphVSegs :: Int }
  cylinder :: CylinderSpec -> Geometry3D
  sphere   :: SphereSpec   -> Geometry3D
  ```
- **示例用法**：
  ```haskell
  let cyl = cylinder defaultCylinder { cylCenter = (1, 0, 0), cylRadius = 1.0, cylZMin = -2.0, cylZMax = 2.0 }
      sph = sphere   defaultSphere { sphRadius = 2.0 }
  ```
- **注意事项**：
  - `defaultCylinder` 默认封闭上下底面（`cylCapped = True`）。需要空心侧壁时显式设为 `False`。开放侧壁不能直接做 Manifold 实体布尔运算。
  - `cylUSegs`/`sphUSegs` 建议不低于 `48`（Gouraud 模式下 `64` 即可得极平滑轮廓）。

### 2.2 `paramSurface` / `paramSurfaceNum`
- **声明位置**：`haskell/src/MathDraw/Core/Ops.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/geometry/mesh.rs`（`TriMesh3D::from_param_grid`），RPC：`RegisterParamSurface`。
- **作用简介**：由参数方程 $(u,v) \mapsto (x,y,z)$ 采样构造通用参数曲面网格，自动附带 `ParametricHost`（支持 `wrapWith` / `unwrapUVItems`）。`paramSurface` 通过 `Dual` 自动求导获得精确解析法向；`paramSurfaceNum` 使用数值有限差分，适合黑盒函数。非周期边界仅在域内取样，周期轴回绕取样。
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
  - 周期方向（如环面、圆柱侧面）务必将对应周期标记设为 `True`，否则 `unwrapUVItems` 跨接缝处不会自动断链。
  - 顶点顺序按 `v` 为外层、`u` 为内层行主序排列，总顶点数为 `(uSegs + 1) * (vSegs + 1)`（配合 `applyScalarColormap` / `setVertexColors` 时必须匹配）。

### 2.3 `cone` / `ConeSpec`
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Ops}.hs`（`cone`, `ConeSpec`, `defaultCone`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/primitives/solids.rs`（`build_cone(ConeSpec)`），RPC：`RegisterCone`。
- **作用简介**：构造正锥、倒锥或圆台，带解析侧母线法向与参数宿主。零半径端默认生成真实尖顶。
- **参数格式**：
  ```haskell
  data ConeSpec = ConeSpec
    { coneCenter :: Pt3, coneBottomRadius :: Double, coneTopRadius :: Double
    , coneHeight :: Double, coneUSegs :: Int, coneVSegs :: Int
    , coneCapped :: Bool, coneApexEpsRatio :: Double }
  defaultCone = ConeSpec (0,0,0) 1 0 2 48 12 True 0
  cone :: ConeSpec -> Draw Geometry3D

  frustum <- cone defaultCone { coneTopRadius = 0.45, coneHeight = 1.4 }
  microCap <- cone defaultCone { coneCenter = (2,0,0), coneApexEpsRatio = 1.0e-5 }
  ```
- **注意事项**：
  - `center` 为**底面圆心**，沿 `+Z` 向上延伸 `height`（如需指向任意方向，配合 `rotateFromTo` 或 `instancedMesh`）。
  - 高度须为正，两个半径非负且至少一个为正。周向至少 3 段，轴向至少 1 段。`coneApexEpsRatio` 的比例范围为 [0,0.1]，0 表示真实尖顶。正比例把零半径端改为另一端半径乘比例，侧壁、端盖与参数域使用同一半径。
  - `cone`、`cylinder` 和 `revolve` 共享环带三角化。圆周采样边和剖分对角线不自动画成折痕。显式 `matMeshEdge` 仍会画出汇聚到尖顶的线。

**Rust 圆锥接口**

`mathdraw_core::build_cone(spec: ConeSpec) -> TriMesh3D` 同时处理真实尖顶和微半径封顶。`ConeSpec::is_valid(&self) -> bool` 检查中心坐标、半径、高度和尖顶比例。参数无效时 Rust 构造函数返回空网格，`RegisterCone` 返回 `SOLIDS_ERROR`。

```rust
use mathdraw_core::{build_cone, ConeSpec};

let spec = ConeSpec {
    center: [0.0, 0.0, 0.0].into(),
    r_bottom: 0.8,
    r_top: 0.0,
    height: 1.4,
    u_segs: 48,
    v_segs: 8,
    capped: true,
    apex_eps_ratio: 0.0,
};
let cone = build_cone(spec);
let micro_cap = build_cone(ConeSpec { apex_eps_ratio: 1.0e-5, ..spec });
assert!(!cone.indices.is_empty() && !micro_cap.indices.is_empty());
```

### 2.4 `loft`
- **声明位置**：`haskell/src/MathDraw/Core/Ops.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/primitives/solids.rs`（`build_loft`），RPC：`RegisterLoft`。
- **作用简介**：在多条 3D 截面曲线之间生成平滑蒙皮放样曲面（如方到圆过渡管），自动附带 `ParametricHost` 可直接 `wrapWith`。
- **参数格式**：
  ```haskell
  data LoftSpec = LoftSpec
    { loftUSegs :: Int, loftVSubdivs :: Int, loftClosedU :: Bool, loftSmoothV :: Bool }
  defaultLoft = LoftSpec 48 1 True False
  loft :: LoftSpec -> [[Pt3]] -> Draw Geometry3D
  ```
  `sections` 至少包含 2 条截面折线；每条截面重采样为 `max 8 uSegs` 段，含两端共 `max 8 uSegs + 1` 个采样点。相邻截面间插值 `max 1 vSubdivs` 段。`closedU` 控制截面是否闭合。至少 3 条截面且 `smoothV = True` 时使用 Catmull-Rom 插值，其他情况使用线性插值。
- **示例用法**：
  ```haskell
  vase <- loft defaultLoft { loftVSubdivs = 12, loftSmoothV = True } [bottomSquare, midOctagon, topCircle]
  ```
- **注意事项**：
  - 闭合放样（`closedU = True`）的首尾截面可收缩为单点，也可给出同一点的重复采样。内部截面不能退化为点，至少要保留一条非退化截面。端点法向沿相邻截面取单侧极限。带尖顶且其余截面均为等角圆环（至少 8 段）的闭合放样按光滑环带处理。规则多边形与等角采样圆无法仅凭坐标区分，有意绘制硬棱锥时请用 `polyhedron`。
  - 所有截面的绕向（逆时针/顺时针）和起始点方位角应保持一致，否则蒙皮会在相邻截面间发生麻花扭转。

### 2.5 `polyhedron`
- **声明位置**：`haskell/src/MathDraw/Core/Ops.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/primitives/solids.rs`（`build_polyhedron`），RPC：`RegisterPolyhedron`。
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

### 2.6 `revolve` / `revolveWith` / `RevolveSpec` / `extrude` / `polygonWithHoles`
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Ops}.hs`（`RevolveSpec`, `defaultRevolve`, `revolve`, `revolveWith`, `extrude`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/primitives/solids.rs`（`build_revolve`）和 `crates/mathdraw-core/src/primitives/region.rs`（`ProfileRegion::mesh`），RPC：`RegisterRevolve` / `RegisterRegion`。
- **作用简介**：`revolve` / `revolveWith` 将 $(r, z)$ 轮廓折线绕 $Z$ 轴旋转指定角度区间生成旋转曲面（支持整圈自动无缝闭合、超过 $2\pi$ 钳位及闭合截面周期拼接）；`extrude` 将 $XY$ 平面 2D 轮廓沿 $+Z$ 方向拉伸生成棱柱/管壁（可选上下封盖）。
- **参数格式**：
  ```haskell
  data RevolveSpec = RevolveSpec
    { revolveClampFull :: Bool -- 角度跨度 >= 2*pi 时自动钳位到单整圈并无缝闭合（默认 True）
    , revolveClosedV   :: Bool -- 轮廓折线首尾闭合为环形截面，如圆环面（默认 False）
    }
  defaultRevolve :: RevolveSpec
  revolve        :: [(Double, Double)] -> (Double, Double) -> Int -> Draw Geometry3D
  revolveWith    :: RevolveSpec -> [(Double, Double)] -> (Double, Double) -> Int -> Draw Geometry3D
  data ProfileRegion = ProfileRegion { profileOuter :: [Pt2], profileHoles :: [[Pt2]] }
  simpleRegion :: [Pt2] -> ProfileRegion
  data ExtrudeSpec = ExtrudeSpec
    { extrudeHeight :: Double, extrudeVSegs :: Int, extrudeCapped :: Bool }
  defaultExtrude = ExtrudeSpec 1 1 True
  extrude :: ExtrudeSpec -> ProfileRegion -> Draw Geometry3D
  polygonWithHoles :: ProfileRegion -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  goblet <- revolve [(0.5,0), (0.15,0.4), (0.6,1.2)] (0, 1.5*pi) 48
  torus  <- revolveWith defaultRevolve { revolveClosedV = True } circleProfileRZ (0, 2*pi) 64
  let ring = ProfileRegion [(-2,-2),(2,-2),(2,2),(-2,2)] [[(-1,-1),(1,-1),(0,1)]]
  flat <- polygonWithHoles ring
  prism <- extrude defaultExtrude { extrudeHeight = 1.2, extrudeVSegs = 4 } ring
  ```
- **注意事项**：
  - 剖面和角度都必须有限，半径非负，去掉连续重复点后至少有两个点。仅首尾可落在转轴上，且不能有相邻两个点都在轴上。`revolve [(1,0),(0,2)] (0,2*pi) 48` 生成开放锥面。需要封底时可直接使用 `cone` 并开启 `capped`。
  - 角度可以递增或递减，跨度绝对值须至少为 $10^{-12}$ 弧度。默认按原方向把达到或超过整圈的跨度钳制到 $2\pi$（整圈容差 $10^{-4}$ 弧度）。周期缝两侧保留各自的参数坐标。环面等闭合剖面可设置 `revolveClosedV = True`，至少提供 3 个剖面点。
  - 若旋转不足一整圈，生成的是开放剖切薄壳（默认应配合 `PerSheetGroup` 或 `Gouraud` 渲染，不直接传给 `SolverManifold`）。
  - `extrude` 沿高度平移同一个轮廓。正方形拉伸得到方柱，多边形的纵向棱线是有效几何边。需要收缩到尖顶时可用 `cone`、`revolve`、闭合 `loft` 或 §2.7 的圆轨迹扫掠。
  - `polygonWithHoles` 在 XY 平面生成法向为 +Z 的面。环可省略重复终点，绕序自动规范化。外环与孔均需简单、有限，孔必须严格位于外环内部，不得接触、嵌套或相交。拉伸高度按世界单位计，至少 1e-6，轴向细分至少 1 段。关闭封盖保留侧壁与真实开口。

### 2.7 `sweep` / `SweepSpec` / `circle2d` / `arc2d`
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Geometry,Ops}.hs`（`Profile2D`, `SweepSpec`, `defaultSweep`, `circle2d`, `arc2d`, `sweep`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/primitives/sweep.rs`（`sweep_profile_with_tangents`），RPC：`Sweep`。
- **作用简介**：沿 3D 脊线使用双反射旋转最小化标架（RMF）零扭曲扫掠 2D 截面；`ClosedProfile` 生成圆管/闭口实体（可选封盖或闭合脊线无缝扭转回卷），`OpenProfile` 生成带 `ParametricHost` 的开放丝带曲面。
- **参数格式**：
  ```haskell
  data Profile2D    = ClosedProfile [Pt2] | OpenProfile [Pt2]
  data SweepSpec = SweepSpec
    { sweepCap        :: Bool       -- 开放脊线 + ClosedProfile 时是否封盖端面（默认 True）
    , sweepClosed     :: Maybe Bool -- Nothing: 自动按首尾距离 < sweepClosureEps 判定；Just True/False: 强制闭合或强制开放
    , sweepClosureEps :: Double     -- 自动判定脊线闭合的欧氏距离阈值（默认 1.0e-4）
    }
  defaultSweep :: SweepSpec
  circle2d :: Double -> Int -> Profile2D
  arc2d    :: Double -> Double -> Double -> Int -> Profile2D -- r theta0 theta1 segs
  sweep    :: Profile2D -> SweepSpec -> Curve3DData -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  pipe    <- helix   |> sweep (circle2d 0.18 24) defaultSweep { sweepCap = True }
  trefoil <- knotC   |> sweep (circle2d 0.14 24) defaultSweep { sweepClosed = Just True }
  ribbon  <- helix   |> sweep (arc2d 0.25 (-pi/3) (pi/3) 16) defaultSweep
  ```
- **注意事项**：
  - 固定截面沿直线扫掠保持截面尺寸。沿单位圆 `curve3d (\t -> (cos t, sin t, 0)) (0,2*pi) 24` 扫掠 `OpenProfile [(-1,-2),(0,0)]` 则能形成高 2 的开放锥面。闭合等角圆轨迹上，汇聚于同一点的端点按极点处理。示例见 [RevolutionEdgesDemo](../examples/haskell/RevolutionEdgesDemo.hs)。
  - 当脊线闭合（`sweepClosed == Just True` 或自动判定闭合）时，内核会自动均摊 RMF 终态扭转角并首尾无缝焊缝，且**自动忽略 `sweepCap`**（避免在闭环内部生成穿刺隔板）。
  - `sweepCap = True` 仅对开放脊线 + `ClosedProfile` 生效；若脊线曲率过大且截面半径超过最小曲率半径，管壁会出现局部自交。

---

## 3. 3D 曲线构造、几何查询与曲面求交

### 3.1 `curve3d` / `curve3dNum` / `curve3dFromPts` / `segment3d`
- **声明位置**：`haskell/src/MathDraw/Core/Geometry.hs`（经 `MathDraw.Core` 重导出）；纯 Haskell 严格采样构造 `Curve3DData`。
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
  - `curve3dNum` 在内点做中心差分，两端用单边差分。参数区间长度为零时导数为零。`sweep` 会把导数随点列发送到 Rust，用于构造 RMF。缺少导数、数量不符或单个导数退化时使用折线方向。

### 3.2 `evalCurveAtArc` / `evalCurveTangent` / `evalCurveFrame`
- **声明位置**：`haskell/src/MathDraw/Core/Geometry.hs`（经 `MathDraw.Core` 重导出）；纯 Haskell 弧长参数化查询。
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

### 3.3 `intersectSurfaces` / `SsiSpec` / `intersectSurfacesWith` / `firstBranch` / `requireSingleBranch`
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Geometry,Ops}.hs`（`SsiSpec`, `defaultSsi`, `intersectSurfaces`, `intersectSurfacesWith`, `firstBranch`, `requireSingleBranch`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/operations/ssi.rs` + `crates/mathdraw-cas-worker`，RPC：`IntersectSurfaces`。
- **作用简介**：求解两个隐式代数曲面 $F_1(x,y,z)=0$ 与 $F_2(x,y,z)=0$ 的空间交线（SSI）：体素播种 + $2\times 3$ Gauss-Newton 雅可比伪逆高精度投影 + Giac 子进程奇点锚定。`intersectSurfacesWith` 开放完整数值迭代与追踪参数覆写。
- **参数格式**：
  ```haskell
  data SsiSpec = SsiSpec
    { ssiBbox           :: (Pt3, Pt3) -- 求解包围盒，默认 ((-2.5,-2.5,-2.5), (2.5,2.5,2.5))
    , ssiGridRes        :: Int        -- 体素播种分辨率，默认 30
    , ssiTimeoutMs      :: Maybe Int  -- Giac 奇点求解超时（ms），Nothing 用守护进程默认 1500 ms
    , ssiMaxNewtonIters :: Int        -- Gauss-Newton 最大投影迭代次数，默认 14
    , ssiTol            :: Double     -- 残差收敛容差，默认 1.0e-9
    , ssiMaxTraceSteps  :: Int        -- 单分支最大追踪步数，默认 400
    }
  defaultSsi                   :: SsiSpec
  sym                          :: String -> ImplicitEq
  intersectSurfaces            :: ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
  intersectSurfacesWith        :: SsiSpec -> ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
  firstBranch                  :: [Curve3DData] -> Draw Curve3DData
  requireSingleBranch          :: [Curve3DData] -> Draw Curve3DData
  ```
- **示例用法**：
  ```haskell
  branches <- intersectSurfacesWith
                defaultSsi { ssiGridRes = 40, ssiTol = 1.0e-11, ssiMaxTraceSteps = 800 }
                (sym "x^2 + y^2 + z^2 == 4") (sym "(x - 1)^2 + y^2 == 1")
  primary  <- firstBranch branches
  ```
- **注意事项**：
  - `ssiBbox` 限定播种点、奇点与追踪输出。抵达盒面后会同时校正两条方程和盒面约束。启动时必须验证 Giac。使用 `--cas-adapter` 时还要验证选定后端。运行中先请求选定适配器，失败时重试 Giac，二者都失败才保留本次数值结果。降级不写入成功缓存。输入错误在调用 CAS 前返回。详见[适配器协议](CAS_ADAPTER.md)。
  - 若曲面超出默认 `±2.5` 包围盒，务必通过 `intersectSurfacesWith` 显式扩大 `ssiBbox`。
  - 严禁对返回列表直接调用偏函数 `head`，应使用 `firstBranch` / `requireSingleBranch` 或遍历全部分支（如维维安尼曲线在奇点处拆为 2 支）。

### 3.4 `intersectCurveSurface`
- **声明位置**：`haskell/src/MathDraw/Core/Ops.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/geometry/mesh.rs`（`intersect_curve_surface`），RPC：`IntersectCurveSurface`。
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
- **声明位置**：`haskell/src/MathDraw/Core/{Geometry,Ops,Scene}.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/geometry/mesh.rs`（`TriMesh3D::transform_affine`），RPC：`TransformMesh`。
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
  - `TransformMesh` 要求可逆仿射矩阵。零轴缩放会返回 `INVALID_TRANSFORM`。
  - 所有旋转角度单位均为**弧度（rad）**，非角度制。
  - `translate3d` 是纯函数（不发 RPC），而旋转与缩放返回 `Draw Geometry3D`（在 `>>=` 链中调用）。
  - 非均匀 `scale3d` 会同步用逆转置矩阵校正法向，但 `ParametricHost` 仍以原参数域工作。

### 4.2 空间平面构造：`planeXY` / `planeXZ` / `planeYZ` / `planeFromPointNormal` / `planeFromPoints`
- **声明位置**：`haskell/src/MathDraw/Core/Geometry.hs`（经 `MathDraw.Core` 重导出）；纯 Haskell 构造 `Plane3D = (a, b, c, d)` 表示 $ax+by+cz+d=0$。
- **作用简介**：构造用于切分（`cutByPlane`）与空间投影（`project*`）的任意三维平面。
- **参数格式**：
  ```haskell
  planeXY, planeXZ, planeYZ :: Double -> Plane3D
  planeFromPointNormal              :: Pt3 -> Vec3 -> Plane3D
  planeFromPoints                   :: Pt3 -> Pt3 -> Pt3 -> Plane3D
  ```
- **示例用法**：
  ```haskell
  let p = planeFromPointNormal (0, 0, 0.5) (0.3, 0.0, 1.0)
  ```
- **注意事项**：
  - `planeFromPoints p0 p1 p2` 要求三点不共线，法向按 $(p_1 - p_0) \times (p_2 - p_0)$ 确定；`cutByPlane` 中 $ax+by+cz+d \ge 0$ 归入 `cutUpper`，另一侧归入 `cutLower`。

平面 `planeXY z`、`planeXZ y`、`planeYZ x` 的法向分别为 +Z、+Y、+X。参数是沿对应轴的常量坐标。

### 4.3 `cutByPlane` / `CutSpec` / `boolOp` / `boolOpWith` / `boolUnion` / `boolIntersect` / `boolDiff`
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Scene,Ops}.hs`（`CutSpec`, `defaultCut`, `cutByPlane`, `boolOp`, `boolOpWith`, `boolUnion`, `boolIntersect`, `boolDiff`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/operations/boolean.rs` 与 `lightcut.rs`，RPC：`CutByPlane` / `BoolOp`。
- **作用简介**：对 3D 网格执行平面剖切（返回上下两半 `CutResult`）及水密实体布尔并/交/差运算；支持覆写剖切平面共面容差、封盖顶点焊缝容差与布尔结果折痕法向平滑角阈值。
- **参数格式**：
  ```haskell
  data GeometrySolver = SolverAuto | SolverLightCut | SolverManifold
  data CutSpec     = CutSpec
    { cutSolver     :: GeometrySolver
    , cutCap        :: Bool   -- 是否对闭合剖口执行 earcutr 封盖（默认 True）
    , cutPlaneEps   :: Double -- 顶点贴近剖切平面的共面容差（默认 1.0e-8）
    , cutCapWeldEps :: Double -- 封盖环路首尾顶点焊接容差（默认 1.0e-5）
    }
  data CutResult      = CutResult { cutLower :: Geometry3D, cutUpper :: Geometry3D }
  cutByPlane       :: Plane3D -> CutSpec -> Geometry3D -> Draw CutResult
  boolOp           :: BoolOp -> Geometry3D -> Geometry3D -> Draw Geometry3D
  data BoolSpec = BoolSpec { boolSolver :: GeometrySolver, boolCreaseAngleDeg :: Double }
  defaultBool = BoolSpec SolverAuto 32
  boolOpWith :: BoolSpec -> BoolOp -> Geometry3D -> Geometry3D -> Draw Geometry3D
  boolUnion, boolIntersect, boolDiff :: Geometry3D -> Geometry3D -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  cutRes <- cyl |> cutByPlane (planeXY 0.6) defaultCut { cutSolver = SolverLightCut }
  carved <- boolOpWith defaultBool { boolCreaseAngleDeg = 22 } BoolDifference sphMesh cylSolid
  ```
- **注意事项**：
  - `cutByPlane` 对四个平面系数共同归一化。正倍缩放保持两半不变，负倍缩放交换两半。零法向或非有限系数返回 `INVALID_PLANE`。LightCut 按网格尺度约束共面和焊接容差，减少短边被误焊。相切时只保留实体所在侧。
  - 两种平面切割都传递顶点色和宿主裁剪面。`unwrapUVItems` 保留曲线与贴面落在半空间内的部分。多来源布尔结果只有在宿主标识和裁剪面都一致时才保留该宿主。
  - `boolOp` / `boolOpWith`（Manifold 后端）**严格要求两个输入均为闭合水密流形**；开放曲面请使用 `SolverLightCut`（或 `SolverAuto` 走 `cutByPlane`），误传入开放曲面会立即返回结构化 `DrawError`。
  - `boolOpWith` 控制布尔交界后重算顶点法向时的二面角硬棱阈值（默认 `32.0°`）；机械锐边可收紧至 `20°–25°`，有机光滑过渡可放宽至 `50°–60°`。
  - 求解器属于操作。默认平面切分用 LightCut，实体布尔用 Manifold。指定 Manifold 切分时必须保留默认封盖与容差，否则返回 `SOLVER_INCOMPATIBLE`。LightCut 不支持实体布尔。
  - 二元运算按数学顺序传参，`boolDiff a b` 计算 a 减 b，`a |> boolDiff b` 计算 b 减 a。平移是纯函数，旋转和缩放经 `Draw` 求值。

### 4.4 单对象空间平面投影：`projectCurveOntoPlane` / `projectCurveAlong` / `projectMeshOntoPlane` / `projectMeshAlong`
- **声明位置**：`haskell/src/MathDraw/Core/{Geometry,Ops}.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/operations/project.rs`，RPC：`ProjectMesh`。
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
- **声明位置**：`haskell/src/MathDraw/Core/Ops.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-daemon/src/dispatch/{geometry,render}.rs`，RPC：`BoundingBox` / `ProjectPoint`。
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
- **声明位置**：`haskell/src/MathDraw/Core/{Geometry,Ops}.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/primitives/solids.rs`（`build_instanced_mesh`），RPC：`BuildInstancedMesh`。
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
  - 实例变换会展开为顶点和面。PDF、SVG 的面板复用不合并三维实例，GLB 也会导出展开后的网格。
  - `mat4FromPosDirScale pos dir scale` 默认将模板的 **`+Z` 轴**对准 `dir` 方向（与 `cone` 默认沿 `+Z` 延伸一致）。
  - 实例颜色通道范围是 `[0.0, 1.0]`，设置后会自动填充网格的 `vertex_colors`，渲染时应将材质底色设为 `white`（`rgb 1 1 1`）以免底色乘算变暗。

### 5.2 标量色域与逐顶点 RGB

`haskell/src/MathDraw/Core/Types.hs` 定义 `Colormap`、`ScalarRange` 与 `ScalarSpec`，`Ops.hs` 构造请求，`crates/mathdraw-core/src/geometry/mesh.rs` 中的 `with_scalar_colormap_range` 和 `with_vertex_colors` 写入顶点颜色。

```haskell
data Colormap = Viridis | Plasma | CoolWarm | Turbo
data ScalarRange = AutoRange | FixedRange Double Double
data ScalarSpec = ScalarSpec { scalarPalette :: Colormap, scalarRange :: ScalarRange }
defaultScalar :: ScalarSpec
applyScalarColormap :: ScalarSpec -> [Double] -> Geometry3D -> Draw Geometry3D
setVertexColors :: Geometry3D -> [(Double, Double, Double)] -> Draw Geometry3D
paramSurfaceWithScalar :: ScalarSpec -> (Dual -> Dual -> (Dual, Dual, Dual))
                       -> (Double -> Double -> Double)
                       -> (Double, Double) -> (Double, Double)
                       -> (Int, Int) -> (Bool, Bool) -> Draw Geometry3D
```

`defaultScalar = ScalarSpec Viridis AutoRange`。自动色域取输入最小值和最大值。固定范围要求两个有限、严格递增的端点，单位与标量相同，超出范围时钳位。标量必须有限。标量或 RGB 列表须与网格顶点一一对应，参数面按 v 外层、u 内层排列。顶点 RGB 替代基色 RGB，保留材质 alpha。平滑渐变选择 `Gouraud`。

```haskell
let spec = ScalarSpec CoolWarm (FixedRange (-1) 1)
heatSurf <- paramSurfaceWithScalar spec (\u v -> (u,v,u*v)) (*) (-1,1) (-1,1) (48,48) (False,False)
```

### 5.3 曲线逐顶点渐变着色：`stroke3dColored` / `colorFunctionCurve` / `evalColormapHs`
- **声明位置**：`haskell/src/MathDraw/Core/{Geometry,Scene}.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/visibility/hlr.rs`、`crates/mathdraw-core/src/scene/stroke.rs`、`crates/mathdraw-export/src/pdf/drawing.rs` 和 `crates/mathdraw-export/src/svg/mod.rs`。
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
  - 同一绘制层内，逐点变色曲线先合成各采样段，再统一施加描边不透明度。实线和虚线的圆头在采样点重叠时不会使接头变暗。连续同款虚线按投影弧长跨采样点和绘制层延续相位。逐点色及前景透射率仍可沿曲线变化，见[球面螺旋示例](../review/phase39_colorfunction_demo.pdf)。
  - 若使用 `stroke3dColored`，颜色列表长度必须与 `curveDataPts` 长度一致，否则回退为纯色描边。

---

## 6. 外部 2D / 3D 资产导入与文本 / 公式矢量化

### 6.1 2D 资产导入：`input` / `inputSvg` / `inputImage` / `inputPdfPage` / `inputPdfDoc` / `pdfPage`
- **声明位置**：`haskell/src/MathDraw/Core/Ops.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/mapping/asset.rs`（`usvg` / `hayro-svg` / `image`），RPC：`ImportAsset` / `ImportPdfDoc` / `ExtractPdfPage`。
- **作用简介**：100% 纯 Rust 零外部 CLI 依赖导入外部 2D 矢量/位图资产并缓存于 `DaemonCache`，统一返回 `Asset2D`（可用于 `wrapWith` 和 `stampAsset2d`，`marker3d` 需要矢量资产）。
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

### 6.2 普通文本、LaTeX 与 Typst 公式矢量化：`textLayout` / `textLayoutWith` / `texLayout` / `texAsset` / `typstLayout` / `typstAsset`
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Ops}.hs`（`AssetFlattenSpec`, `defaultAssetFlatten`, `textLayout`, `textLayoutWith`, `texLayout`, `texAsset`, `typstLayout`, `typstAsset`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/mapping/{asset,formula}.rs`。新 RPC `FormulaLayout` 和 `FormulaAsset` 显式传入 `backend` 与 `source`。旧 RPC `TexLayout` 和 `TexAsset` 保留 LaTeX 语义。
- **作用简介**：`textLayout` / `textLayoutWith` 用纯 Rust `ttf-parser` 将普通字符串离线矢量化（零 TeX 依赖，保留 `O`/`A`/`0` 孔洞，并可覆写贝塞尔展平步数）；`texAsset` 通过可插拔 `FormulaProvider`（默认按需 `latex` + `dvisvgm --no-fonts`）将 LaTeX 数学公式转为纯矢量 `Asset2D`；`texLayout` 为旧版仅返回 `FormulaLayout2D` 折线的兼容接口。
- **参数格式**：
  ```haskell
  data AssetFlattenSpec = AssetFlattenSpec
    { flattenCurveSteps  :: Int    -- 二次/三次贝塞尔曲线展平细分步数（默认 10）
    , flattenMiterMinCos :: Double -- 描边尖角斜接最小余弦阈值（默认 0.35，小于则退化为 bevel）
    }
  defaultAssetFlatten :: AssetFlattenSpec
  textLayout         :: String -> Double -> Draw Asset2D
  data TextLayoutSpec = TextLayoutSpec { textFlatten :: AssetFlattenSpec, textFontPath :: Maybe FilePath }
  defaultTextLayout = TextLayoutSpec defaultAssetFlatten Nothing
  textLayoutWith :: TextLayoutSpec -> String -> Double -> Draw Asset2D
  texAsset           :: String -> Draw Asset2D
  texLayout          :: String -> Draw FormulaLayout2D
  typstLayout        :: String -> Draw FormulaLayout2D
  typstAsset         :: String -> Draw Asset2D
  texLabel3d         :: Pt3 -> String -> Double -> Color -> Draw Scene3D
  typstLabel3d       :: Pt3 -> String -> Double -> Color -> Draw Scene3D
  ```
- **示例用法**：
  ```haskell
  title <- textLayout "Gauss-Bonnet" 12.0
  ink   <- typstAsset "frac(alpha^2 + beta^2, 1 + sqrt(x))"
  label <- typstLabel3d (0,0,1) "mat(a, b; c, d)" 16 cobalt
  eq    <- texAsset "\\iint_M K\\,dA = 2\\pi\\chi(M)"
  ```
- **注意事项**：
  - `typst*` 只接受 Typst 数学模式公式体。模板使用 10 pt 字体、单页自适应尺寸、零边距和透明背景。禁止 `#` 和 `$`，不提供包导入、脚本或在线资源接口。命令在临时目录运行，使用 `--root . --ignore-system-fonts`。LaTeX 禁用 shell escape。外部工具按当前用户权限运行，只传入受信任的本地公式。
  - 两套后端共用布局和资产缓存。缓存按后端、模板、工具路径与文件元数据、字体环境和公式源区分。原地更换字体或宏包后重启服务。每个外部命令限时 15 秒，公式体最多 64 KiB，生成的 SVG 最多 8 MiB。错误带后端名和工具诊断，不切换语法。
  - Typst 的字形轮廓按可见墨迹及描边留量归一化，尺寸从 CSS 像素转换为 pt，左下为原点，Y 向上。标签高度以 pt 指定，锚点偏移与 `texLabel3d` 相同。需要保留字形孔洞和分数线时优先使用资产。参见[双后端贴面示例](../examples/haskell/FormulaBackendsDemo.hs)。
  - `texAsset` 会自动在数学模式下排版公式，**不要**在外层多包 `$...$`；在 Haskell 字符串中反斜杠需双写（如 `"\\pi"`）。
  - 带孔洞的字母贴面使用 `texAsset`、`typstAsset` 或 `textLayout` 生成资产，再将 `WrapAsset asset` 传给 `wrapWith`。

### 6.3 外部 3D 网格导入：`importMesh3d` / `importObj` / `importStl` / `MeshImportSpec`
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Ops}.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/geometry/mesh_io.rs`，RPC：`ImportMesh3D`。
- **作用简介**：纯 Rust 零外部依赖导入 Wavefront `.obj`（支持 `v`/`vt`/`vn`、多边形扇形三角化、负索引）与 ASCII / Binary `.stl` 模型，返回标准 `Geometry3D` 句柄，可无缝参与材质光照、轮廓消隐、逐顶点着色与 `instancedMesh`。
- **参数格式**：
  ```haskell
  data MeshImportSpec = MeshImportSpec
    { importCreaseAngleDeg   :: Double -- 折痕平滑角阈值（默认 35.0°）
    , importRecomputeNormals :: Bool   -- 是否强制重算法向（默认 False）
    , importNormalizeUnit    :: Bool   -- 是否居中并缩放到 [-1, 1] 单位包围盒（默认 True）
    }
  defaultMeshImport :: MeshImportSpec
  importMesh3d :: FilePath -> MeshImportSpec -> Draw Geometry3D
  importObj    :: FilePath -> Draw Geometry3D
  importStl    :: FilePath -> Draw Geometry3D
  ```
- **示例用法**：
  ```haskell
  knot <- importObj "assets/meshes/trefoil_knot.obj"
  gear <- importMesh3d "assets/meshes/bevel_gear.stl" defaultMeshImport { importCreaseAngleDeg = 30.0 }
  ```
- **注意事项**：
  - STL 格式本身不含顶点法向，导入时会自动按 `importCreaseAngleDeg` 计算平滑/锐边混合顶点法向；机械件建议 `25°–35°`，有机光滑曲面可放宽到 `60°`。
  - 外部导入网格默认不带解析 `ParametricHost`，因此不支持 `wrapWith` / `unwrapUVItems`。

---

### 6.4 三维文字与浮雕

`haskell/src/MathDraw/Core/Ops.hs` 的 `extrudeAsset` 调用 `crates/mathdraw-core/src/primitives/region.rs` 的 `Asset2D::extrude`。独立字形的外环与孔沿用 `ProfileRegion` 的校验和三角化。

```haskell
extrudeAsset :: ExtrudeSpec -> Double -> Asset2D -> Draw Geometry3D

glyphs <- textLayout "B O" 32
relief <- extrudeAsset defaultExtrude { extrudeHeight = 0.08 } 1.2 glyphs
```

第二个参数为资产整体高度，单位为世界长度，保持宽高比。左下角位于局部 XY 原点，沿正 Z 挤出。仅取填充轮廓，位图、无填充路径与非法孔会报错。分离的轮廓保留独立壳体，不自动融合重叠区域。需要实体融合时，先验证水密性并用 `boolUnion`。压测图 5 的 `05` 和 `05-reverse` 在墙面上用 `textLayout` 和 `wrapWith` 印字。单独的 [`05-relief`](../examples/mathdraw_stress_test_bundle_fca1d48/demos/MollySpiralDemo.hs) 由 `reliefScene` 将同一段文字中的 “la mer écarlate” 挤出为实体。字高 1，厚度 0.18，背板和字形在 Z = 0 处相接。可旋转 [GLB](../review/stress/full/05-relief.glb) 检查字孔与侧壁。这个例子只处理平面底板。

## 7. 2D 自由矢量路径、覆盖层与裁剪

### 7.1 `PathCmd` 构造子与 `path2dItem` / `path2d` / `svgPath` / `svgPathWith`
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Ops}.hs`（`PathCmd`, `Path2DItem`, `path2dItem`, `path2d`, `svgPath`, `svgPathWith`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/primitives/path2d.rs` 与 `mapping/asset.rs`，RPC：`BuildPath2D` / `ParseSvgPath`。
- **作用简介**：与 PDF 原生路径指令（`m`/`l`/`c`/`h`/`f`/`S`）1:1 对应的 2D 矢量路径构造原语，及基于 `usvg` 的 SVG `d="..."` 路径快捷解析（`svgPathWith` 支持显式覆写曲线展平步数与尖角 miter 钳位阈值），统一产出 `Asset2D`。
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
  svgPathWith    :: AssetFlattenSpec -> String -> Maybe Color -> Maybe StrokeStyle -> Draw Asset2D
  ```
- **示例用法**：
  ```haskell
  arrow <- path2d [path2dItem [moveTo (0,0), lineTo (-8,3), lineTo (-6,0), lineTo (-8,-3), closePath]
                              (Just crimson) Nothing]
  star  <- svgPath "M 0,-10 L 3,-3 L 10,-3 L 4,2 L 6,9 L 0,5 L -6,9 L -4,2 L -10,-3 L -3,-3 Z"
                   (Just gold) (Just (strokeSolid brown 1.2))
  ```
- **注意事项**：
  - `path2d` 构造出的 `Asset2D` 既可用于 2D 覆盖层（`stampAsset2d`），也可直接作为 `ScreenMarker` 箭头或经 `wrapWith` 贴到 3D 曲面上。
  - `svgPath` 支持闭合路径的外扩描边（带 miter 钳位）及多子路径孔洞；若路径包含描边，包围盒会自动按半线宽外扩防止边缘被裁切。

### 7.2 `overlay2d` / `clipBy2d` / `stampAsset2d` / `render2dOverlay`
- **声明位置**：`haskell/src/MathDraw/Core/Scene.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-export/src/{pdf,svg}/overlay.rs`，RPC：`Render2DOverlay` / 嵌入 `RenderWith`。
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

### 7.3 像素缓冲区与独立面板

`haskell/src/MathDraw/Core/Scene.hs` 声明以下接口，`crates/mathdraw-daemon/src/dispatch/raster.rs` 中的 `render` 负责检查与缓存。缓冲类型来自 `Data.ByteString`。

```haskell
data PixelFormat = RGB8 | RGBA8
data RasterSpec = RasterSpec
  { rasterWidth :: Int, rasterHeight :: Int, rasterFormat :: PixelFormat
  , rasterViewport :: Viewport, rasterInterpolate :: Bool }
rasterImage2d :: RasterSpec -> ByteString -> Draw Diagram2D
```

从左上角开始逐行紧排，每通道 8 位，RGBA 使用直通 alpha。输入按设备 RGB 写出，不做 ICC 变换。正整数宽高以像素计，显示矩形为整个视口，单位为 pt。尺寸和字节数必须相符，像素载荷上限 128 MiB，单个 RPC 帧上限 256 MiB。PDF 使用图像和可选透明蒙版，SVG 嵌入 PNG。插值为 `False` 时 SVG 使用 `pixelated`，为 `True` 时由阅读器选择平滑方式。例中 `BS` 为 `Data.ByteString` 的限定导入。

```haskell
p <- rasterImage2d (RasterSpec 2 1 RGBA8 (viewport 120 60) False)
       (BS.pack [255,0,0,255, 0,0,255,128])
outputPdf "pixels.pdf" p
```

## 8. 曲面 UV 贴合与参数域展开

### 8.1 `uvRect`、`WrapSpec`、`WrapStyle` 和 `wrapWith`

`haskell/src/MathDraw/Core/Types.hs` 定义贴面选项与 `uvRect`，`Ops.hs` 实现 `wrapWith`，统一由 `MathDraw.Core` 导出。`wrapWith` 通过 RPC `WrapWith` 调用 `mapping/wrap.rs`。`Wrapped3D` 是当前会话的贴面句柄，`wrappedNode` 把它加入场景。

```haskell
uvRect :: (Double, Double) -> (Double, Double) -> UVRect
data WrapSpec = WrapSpec { wrapLift :: Double, wrapSubdivMax :: Double }
defaultWrap :: WrapSpec
data WrapSource = WrapPolygon [Pt2] Color | WrapAsset Asset2D
data WrapBack = HideBack | ShowBack | FadeBack Double
data WrapStyle = WrapStyle
  { wrapOpacity :: Double, wrapTint :: Maybe Color, wrapBack :: WrapBack }
defaultWrapStyle :: WrapStyle
wrapWith :: Geometry3D -> UVRect -> WrapSpec -> WrapStyle
         -> WrapSource -> Draw Wrapped3D
```

```haskell
logo <- inputSvg "assets/p35_samples/badge_multicolor.svg"
let host = cylinder (CylinderSpec (0,0,0) 1 (-1) 1 64 8 True)
    rect = uvRect (-0.9,0.9) (-0.45,0.45)
    style = defaultWrapStyle { wrapOpacity = 0.4, wrapBack = FadeBack 0.5 }
ink <- wrapWith host rect defaultWrap style (WrapAsset logo)
let scene = (meshNode host <> wrappedNode ink)
            |> camera (orthoCamera (5,0,1) (0,0,0) 1.4)
```

- `WrapPolygon [(0,0),(1,0),(0,1)] coral` 给出单位方框内的单环。多色或带孔图形、SVG、选页 PDF、PNG/JPG、文字、LaTeX 和 Typst 公式用 `WrapAsset`。
- `defaultWrap = WrapSpec 0.015 0.04`。`wrapLift` 是沿法向的世界长度，`wrapSubdivMax` 是归一化素材坐标下的正步长。曲面上矢量细分的步长下限为 0.001，位图按步长倒数向上取整，每轴限制为 12 至 36 段。平面可跳过曲率细分。按未抬升位置裁剪后，正面沿 +N 抬升，`ShowBack` 和 `FadeBack` 在背面沿 −N 抬升。背面自然镜像，反向 UV 可再次翻转。要让窄带从两侧都贴紧宿主边界，可用 `ShowBack` 配合 `defaultWrap { wrapLift = 0 }`，参见压测图 1。矩形两轴的端点须分别不同，坐标和几何选项须有限，否则返回 `INVALID_WRAP`。
- `defaultWrapStyle = WrapStyle 1 Nothing HideBack`。`wrapOpacity` 控制整张贴花合成后的不透明度。`Just c` 用 `c` 的 RGB 着色，其 alpha 继续乘到组上。保留导入后的路径和像素 alpha。`ShowBack` 沿用正面，`FadeBack k` 再乘 `k`，均须通过实际遮挡判断。`wrapOpacity`、着色 alpha 和 `FadeBack` 倍率都须在闭区间 [0,1] 内，否则返回 `INVALID_OPACITY`。
- 两个不透明色块重叠并设置 `wrapOpacity = 0.4`，重叠处仍为 0.4。外部玻璃在三维图中按实际画序叠加。导入只保留 `Asset2D` 可表达的信息，复杂滤镜、蒙版、混合模式与嵌套透明组可能简化。

`uvRect (u0,u1) (v0,v1)` 指定素材在宿主参数域中的位置。不同宿主使用不同单位，角度均为弧度。

| 宿主 | U | V |
| --- | --- | --- |
| `cylinder` 侧面 | 方位角 $[-\pi,\pi]$ | 相对 `cylCenter` 的局部高度，从 `cylZMin` 到 `cylZMax` |
| `cone` 侧面 | 方位角 $[-\pi,\pi]$ | 从底面算起的高度 $[0,h]$ |
| `sphere` | 方位角 $[-\pi,\pi]$ | 从正 Z 轴起算的极角 $[0,\pi]$ |
| `paramSurface` / `paramSurfaceNum` | 构造时的 U 区间 | 构造时的 V 区间 |
| `revolve` / `revolveWith` | 实际旋转角区间 | 按剖面采样序号归一化到 [0,1] |
| `loft` | 截面方向 [0,1] | 放样方向 [0,1] |
| `sweep` | 截面方向 [0,1] | 脊线方向 [0,1] |

端盖不属于侧面参数域。`extrude`、`polyhedron` 和导入的 OBJ/STL 不提供 `ParametricHost`。可对照[贴花遮挡示例](../examples/haskell/DecalVisibilityDemo.hs)查看同一贴面在不同前景下的效果。

### 8.2 `unwrapUVItems` 与 `unwrapVisibleUV`

`haskell/src/MathDraw/Core/Types.hs` 定义 `UVItem` 和 `UVView`，`Scene.hs` 实现两个展开函数，均由 `MathDraw.Core` 导出。两种展开均通过 `UnwrapItems` 调用 `operations/unwrap.rs`，输出可排版的 `Diagram2D`。`unwrapVisibleUV` 按传入的 `UVCurve` 切分可见区间。即便 `UVView` 中的场景只有遮挡网格，也无需把待展开曲线再次加入场景。

```haskell
data UVItem = UVCurve Curve3D | UVDecal Wrapped3D
data UVView = UVView RenderSpec Viewport Scene3D
unwrapUVItems :: Geometry3D -> Viewport -> [UVItem] -> Draw Diagram2D
unwrapVisibleUV :: Geometry3D -> Viewport -> UVView -> [UVItem] -> Draw Diagram2D
```

```haskell
let items = [UVDecal ink]
    panel = viewport 240 140
    view = UVView defaultRender (viewport 320 240) scene
flat <- unwrapUVItems host panel items
seen <- unwrapVisibleUV host panel view items
outputPdf "review/uv.pdf" (flat ||| seen)
```

| 用途 | `unwrapUVItems` | `unwrapVisibleUV` |
| --- | --- | --- |
| 印刷或检查完整图案 | 按列表顺序叠放，后项在上。保留背向区域、源正面样式、曲线逐点色与位图源分辨率 | 仅保留正向、视锥内且可见的目标贡献 |
| 移动相机、前景或改变观察宽高比 | 结果不变 | 重新计算可见区域。输出画布和 `UVView` 的观察画布可不同 |
| 目标前有两层不透明度 0.5 的玻璃 | 不受影响 | 同一区域内先按场景顺序合成所选目标，再乘 0.25。省去前景颜色、光照、标签和隐藏线 |

- 两者都受宿主参数域、周期缝和有效切面限制。曲线在每个周期方向按相邻采样点间的最短跨度连接，建议将单步跨度控制在半个周期以内。按视角展开从投影前保留的三角形和来源坐标回映，透视时修正重心权重。完整裁空得到空面板。
- `UVDecal` 必须来自对应宿主及变换。`UVCurve` 接收带样式的 `Curve3D`。对普通描边节点 `node = stroke3d vis hid points`，可用 `map UVCurve (sceneCurves node)` 提取目标。曲线应落在同一宿主上。按视角展开还要求每个目标在观察场景中可唯一识别。只选择已加入场景的目标，不重复追加。原始 OBJ/STL 缺少参数宿主，无法直接展开。
- 两种展开都显示完整参数域。例如圆柱的 U 范围为 $[-\pi,\pi]$，以 $\pi$ 为中心的商标会分别出现在图的左边和右边。空白表示该处没有选中内容。示例见 [UnwrapVisibilityDemo](../examples/haskell/UnwrapVisibilityDemo.hs)。
- 曲线可沿法向略微抬高。相邻网格面等距时，内核仅在两侧沿宿主法向反求到同一个局部 UV 后接受该点。极点、重叠分支或仍有多解的采样点会返回 `AMBIGUOUS_UV`。贴花可直接使用保留来源坐标的 `UVDecal`。
- 常见诊断包括 `INVALID_HANDLE`、`MISSING_HOST`、`HOST_MISMATCH`、`MISSING_UV`、`AMBIGUOUS_UV`、`MISSING_INSTANCE` 和 `AMBIGUOUS_INSTANCE`。调用前请一并更新 daemon 和 Haskell 库，会话启动时检查协议版本 2。

---

## 9. 场景装配、材质光照、轮廓消隐、标注与标记

### 9.1 场景节点与曲线装饰：`meshNode` / `wrappedNode` / `stroke3d` / `stroke3dMarked` / `startMarker` / `endMarker` / `midMarkers` / `marker3d`
- **声明位置**：`haskell/src/MathDraw/Core/Scene.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/primitives/markers.rs`（`ScreenMarkerSpec` / `project_screen_marker`）。
- **作用简介**：将网格节点、矢量或位图贴面、曲线与 3D 点标记（`Marker3D`）装配为可经 `(<>)` 组合的 `Scene3D`。曲线支持附加 2D 屏幕物理尺寸箭头（`ScreenMarker`）与 3D 切向锥体箭头（`ConeMarker3D`）；`marker3d` 在 3D 空间锚点放置参与深度遮挡测试的 2D 物理尺寸符号。
- **参数格式**：
  ```haskell
  meshNode       :: Geometry3D -> Scene3D
  wrappedNode    :: Wrapped3D -> Scene3D
  engineeringLines :: Scene3D -> Scene3D
  styledCurve :: StrokeStyle -> Maybe StrokeStyle -> Curve3DData -> Curve3D
  stroke3d       :: StrokeStyle -> Maybe StrokeStyle -> Curve3DData -> Scene3D -- 可见样式, 隐藏虚线样式
  data ConeAlign
    = ConeAlignChord       -- 弦向量对齐：底面居中于截断末端，锥尖精确钉在原终点
    | ConeAlignBaseTangent -- 底面切线对齐：底面居中于截断末端，轴线严格垂直于截断末端切线
  data MarkerKind
    = ScreenMarker Asset2D Double Double (Maybe Color)         -- 资产, 宽pt, 高pt, 覆盖色
    | ArrowMarker Asset2D Double Double Color                  -- 尖端对齐，宽高单位 pt
    | ConeMarker3D Double Double Color                         -- 底半径, 高, 颜色（默认 ConeAlignChord）
    | ConeMarker3DAligned Double Double Color ConeAlign        -- 底半径, 高, 颜色, 对齐策略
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
  - 内核在曲线接触不透明网格投影边界时，结合笔宽、圆形线帽和轮廓宽度局部裁剪笔画。PDF 和 SVG 共用裁剪结果，轴线端帽因此不会盖住锥头轮廓。
  - 起点与终点的矢量 `ArrowMarker` 将箭尖放在原端点，按投影弧长缩短线杆，使其接到箭头中线的凹口。退让量至少为可见笔宽的一半。线杆过短时只保留箭头。居中对齐的 `ScreenMarker` 和中途标记不截短线杆。
  - `marker3d` 与 `ScreenMarker` 使用矢量资产，按锚点判断深度。`marker3d` 的 `depthTest = True` 时，不透明前景遮住标记，半透明前景后的标记先将自身 alpha 乘 0.45，再参与前景混合。`False` 时标记置顶。
  - **三维锥体箭头自动截断与双对齐模式**：在曲线端点附加 `ConeMarker3D` / `ConeMarker3DAligned`（`startMarker` / `endMarker`）时，内核（`crates/mathdraw-core/src/primitives/markers.rs`）会在 HLR 消隐前自动按锥体 `length` 沿弧长裁切端点线段，并由 `ConeAlign` 控制弯曲路径上的锥体朝向：`ConeAlignChord`（默认）保持锥尖精确落在原端点、锥底居中于截断处；`ConeAlignBaseTangent` 使锥底严格垂直于截断处的曲线切线方向。

**Rust 曲线消隐与屏幕标记**

`crates/mathdraw-core/src/visibility/context.rs` 定义 `VisibilityContext`，`visibility/hlr.rs` 实现曲线消隐，`primitives/markers.rs` 实现屏幕标记。下列入口均由 `mathdraw_core` 根模块导出。`DVec3` 来自 `glam`。

| 接口 | 参数（按调用顺序） | 返回值 |
| --- | --- | --- |
| `VisibilityContext::build` | `meshes: &[&TriMesh3D]`、`camera: CameraSpec`、`viewport_pt: (f64, f64)`、`tuning: TuningSpec` | `VisibilityContext` |
| `clip_curve_hlr_with_ctx` | `curve_pts: &[DVec3]`、`vertex_colors: Option<&[ColorRgba]>`、`ctx: &VisibilityContext` | `HlrCurveResult` |
| `project_screen_marker` | `spec: &ScreenMarkerSpec<'_>`、`ctx: &VisibilityContext`、`depth_test: bool`、`out_visible: &mut Vec<ProjectedPoly2D>`、`out_hidden: &mut Vec<ProjectedPoly2D>` | `()` |

同一组遮挡网格、相机、视口和调优参数可以共用一个上下文。更换任一项后重新构建。`meshes` 由调用方按遮挡策略选取。`ctx.point_visible(pos)` 测试世界空间点对相机是否可见。

```rust
use mathdraw_core::{
    clip_curve_hlr_with_ctx, project_screen_marker, Asset2D, CameraSpec,
    ScreenMarkerSpec, TriMesh3D, VisibilityContext,
};

pub fn draw(occluders: &[&TriMesh3D], camera: CameraSpec, asset: &Asset2D) {
    let ctx = VisibilityContext::build(occluders, camera, (320.0, 240.0), Default::default());
    let points = [[0.0, 0.0, 0.0].into(), [1.0, 0.0, 0.0].into()];
    let curve = clip_curve_hlr_with_ctx(&points, None, &ctx);
    let marker = ScreenMarkerSpec {
        tip: false,
        pos: points[1], tangent: Some(points[1] - points[0]), asset,
        width_pt: 6.0, height_pt: 4.0, color_override: None,
    };
    let (mut visible, mut hidden) = (Vec::new(), Vec::new());
    project_screen_marker(&marker, &ctx, true, &mut visible, &mut hidden);
    println!("{}", curve.polylines.len());
}
```

`tangent = None` 保持屏幕方向，`color_override = None` 优先使用素材填色。函数将矢量轮廓追加到对应的输出列表。关闭深度测试时仅追加到 `out_visible`。位图或无法投影的锚点不会产生轮廓。

### 9.2 3D 悬浮标注：`labelNode` / `label3dAt` / `textLabel3d` / `texLabel3d` / `typstLabel3d`
- **声明位置**：`haskell/src/MathDraw/Core/Scene.hs`（经 `MathDraw.Core` 重导出）。
- **作用简介**：在 3D 锚点处放置始终正对相机的屏幕对齐 Billboard 矢量标注，保持精确 `1:1` 物理 `pt` 字号。
- **参数格式**：
  ```haskell
  textLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D -- 锚点, 文本, 字号pt, 颜色
  texLabel3d  :: Pt3 -> String -> Double -> Color -> Draw Scene3D -- 锚点, LaTeX源码, 目标高pt, 颜色
  typstLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
  label3dAt   :: Pt3 -> Pt2 -> Double -> Maybe Color -> Asset2D -> Scene3D -- 锚点, 屏幕偏移pt, 目标高pt, 颜色, 资产
  labelNode   :: Label3D -> Scene3D
  ```
- **示例用法**：
  ```haskell
  lbl <- texLabel3d (0, 0, 1.3) "\\Gamma = S^2 \\cap C" 10.0 black
  ```
- **注意事项**：
  - 悬浮标注始终绘制在 3D 几何最上层（不随曲面透视变形）；如需随平面/曲面透视变形的贴面文字，请使用 `textLayout`/`texAsset` + `wrapWith`。

### 9.3 颜色、描边、材质、轮廓、光照与相机修饰器
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Scene}.hs`（`MaterialSpec`, `defaultMaterial`, `defaultLighting`, `defaultCamera`, `shininess`, `creaseAngle`, `celBands`, `camera`, `orthoCamera`, `cameraClip`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/{scene/mod,scene/mesh,visibility/clip_contour}.rs`。
- **作用简介**：纯函数式颜色/描边构造器与 Object-Last 场景渲染配置。`MaterialSpec` 开放镜面高光指数 `matShininess`（默认 `24.0`）与轮廓硬棱折痕角阈值 `matCreaseAngleDeg`（默认 `32.0°`）；`cameraClip` 支持显式覆写相机近/远裁剪面。
- **参数格式**：
  ```haskell
  -- 颜色：rgb :: Double -> Double -> Double -> Color; withAlpha :: Double -> Color -> Color
  -- 预设色：black, white, slate, crimson, warmgray, cobalt, coral
  stroke          :: Color -> StrokeStyle
  strokeWidthPt   :: Double -> StrokeStyle -> StrokeStyle
  withAlphaStroke :: Double -> StrokeStyle -> StrokeStyle
  strokeSolid     :: Color -> Double -> StrokeStyle
  strokeHairline :: Color -> StrokeStyle
  data MeshEdge = TriangleEdges StrokeStyle | ParameterGrid StrokeStyle
  strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
  dashed       :: Double -> StrokeStyle -> StrokeStyle
  defaultMaterial   :: MaterialSpec
  data TransparencyMode = PerFacet | PerSheetGroup | WholeObjectGroup
  data ShadingMode      = Faceted  | Gouraud
  material         :: MaterialSpec     -> Scene3D -> Scene3D
  transparency     :: TransparencyMode -> Scene3D -> Scene3D
  shading          :: ShadingMode      -> Scene3D -> Scene3D
  celBands         :: Int              -> MaterialSpec -> MaterialSpec
  shininess        :: Double           -> MaterialSpec -> MaterialSpec -- Blinn-Phong 高光指数（默认 24.0）
  creaseAngle      :: Double           -> MaterialSpec -> MaterialSpec -- 轮廓硬棱二面角阈值（默认 32.0°）
  silhouette       :: StrokeStyle -> Scene3D -> Scene3D
  hiddenSilhouette :: StrokeStyle -> Scene3D -> Scene3D
  data SilhouetteSpec = SilhouetteSpec { visibleOutline :: Maybe StrokeStyle, hiddenOutline :: Maybe StrokeStyle }
  defaultSilhouette = SilhouetteSpec Nothing Nothing
  silhouetteWith :: SilhouetteSpec -> Scene3D -> Scene3D
  lighting         :: LightingSpec -> Scene3D -> Scene3D
  defaultCamera    :: CameraSpec -- 默认透视相机（eye=(7.4,5.4,3.6), target=(0.95,0,0.32), fov=35°）
  camera           :: CameraSpec   -> Scene3D -> Scene3D
  orthoCamera      :: Pt3 -> Pt3 -> Double -> CameraSpec -- eye, target, halfHeight
  cameraClip       :: (Double, Double) -> Scene3D -> Scene3D -- (near, far) 裁剪面覆写
  ```
- **示例用法**：
  ```haskell
  let glossyMat = defaultMaterial |> shininess 96.0 |> creaseAngle 24.0
      view = (mesh |> meshNode |> material glossyMat |> shading Gouraud |> silhouetteWith (SilhouetteSpec (Just visSil) (Just hidSil)))
             |> lighting defaultLighting
             |> camera (orthoCamera (4, 3, 2) (0, 0, 0) 2.2)
             |> cameraClip (0.1, 150.0)
  ```
- **注意事项**：
  - `stroke color` 默认使用 0.8 pt 实线。`strokeDashed color width on off` 的线宽、短划长度与空隙均以 pt 计。`dashed len style` 将虚线模式设为 `[3*len, 2*len]`。圆形线帽会占用部分空隙。
  - `strokeHairline black` 使用零宽笔画。PDF 输出设备发丝线。SVG 用 `vector-effect="non-scaling-stroke"` 抵消几何缩放，另用屏幕分辨率媒体查询补偿页面缩放和显示密度。在支持这两种机制的查看器中，1 至 16 dppx 范围的目标宽度约为 1 个设备像素。忽略媒体查询时回退到 1 CSS px。忽略矢量效果或对已栅格化的画面再放大时，线条仍会变粗。
  - `CameraSpec` 没有自动取景开关。观察方向由 `camEye` 和 `camTarget` 决定。固定方向后，透视相机可调 `camFovDeg`，正交相机可调 `camOrthoHalfHeight`。[图 1 的局部函数 `fitView`](../examples/mathdraw_stress_test_bundle_fca1d48/demos/NormalSectionDemo.hs) 用 `projectPoint` 投影包围盒角点和额外锚点，按两轴所需空间较大的一侧计算垂直视场角。示例为标签预留 22 pt，未自动测量所有字形，也不搜索观察方向。
  - `matBackColor :: Maybe Color` 默认为 `Nothing`。显式背色在光照前覆盖背面顶点 RGB，不施加额外背面衰减。两侧 alpha 必须相同。`Faceted` 使用几何面法向，`Gouraud` 使用顶点法向。
  - `matMeshEdge :: Maybe MeshEdge` 可用 `Just (ParameterGrid (strokeHairline black))` 描参数坐标等值边，不画对角线。需要原始网格边标记，缺失时返回 `MISSING_GRID`。网格标记随仿射变换、实例及视锥裁剪传递，实体布尔、切平面重建和导入网格无此信息。`TriangleEdges` 画全部原始三角边。相交网格分层时，两种模式都只保留各层中原边所在的区间，裁剪产生的切口和新对角线不描边。`silhouetteWith` 同时覆盖两侧，单侧修改器保留另一侧。
  - `defaultMaterial` 的底色 alpha 为 0.56，采用 `Faceted`、`PerSheetGroup`，默认关闭网格线。需要完全遮挡时，请把 `matBaseColor` 的 alpha 设为 1。
  - **`PerSheetGroup` vs `PerFacet` 防白缝规范**：`defaultMaterial` 已默认使用 `PerSheetGroup`。若对**无网格线（`matMeshEdge = Nothing`）的半透明 `Faceted` 平面/网格**显式设为 `PerFacet`，PDF 抗锯齿合成会在相邻三角公共边处产生白色细缝；此时务必保持 `PerSheetGroup` 或改用 `Gouraud`。
  - PDF 的 `Faceted` 面片在启用防白缝描边时使用等色顶点的 Type 4 网格打底，让抗锯齿边缘与局部面色混合。两种透明分组方式都会保留 `Gouraud` 正反面的 Type 4 着色流和轮廓裁剪。
  - **`WholeObjectGroup`**：将整物体前后壁合入同一独立透明组（PDF Isolated Form XObject / SVG `<g opacity>`），默认禁用，仅在刻意需要剪影效果或不需透视后壁的实心装配体时显式开启。
  - 默认外部轮廓使用 `OpaqueOnly`，隔着玻璃保留可见样式并按前壁颜色混合。`outlineVisibility = HiddenLine` 时可改用隐藏样式。自身前壁始终参与轮廓消隐。
  - `Gouraud` 通常提取平滑轮廓。对于沿母线法向恒定的环形网格，内核沿相邻面朝向变号的实际边提取轮廓，让两侧描边到达锥尖，同时保留平滑着色。`Faceted` 始终按面朝向提取轮廓。两者共享真实折角、开边与可见性判断。`silhouetteWith` 提供显隐两种样式，线条策略见 `renderWith`。
  - **`Gouraud` Type 4 抗锯齿外轮廓裁剪与细分建议**：`Gouraud` 模式下（`crates/mathdraw-core/src/visibility/clip_contour.rs`），内核会自动对每个网格的背面/正面三角流通过 `i_overlay` 精确溶解出闭合 2D 外轮廓与孔洞环，在底层垫入 `0.5 pt` 外扩同色 Type 4 微裙边后套用 PDF `W* n` / SVG `<clipPath clip-rule="evenodd">` 裁剪，彻底消除无描边 Type 4 网格的 1px 阶梯锯齿与半透明缝隙。由于裁剪严格贴合真实几何外轮廓而不做启发式弯曲，曲面轮廓本身的圆润度仍取决于网格细分，建议无描边 Gouraud 曲面保持足够分段（例如 `cone` 取 `uSegs >= 28`、`sphere` 取 `48×32`、环面取 `64×32`）。

### 9.4 场景级底层数值与导出调优：`TuningSpec` / `defaultTuning` / `tuning`
- **声明位置**：`haskell/src/MathDraw/Core/{Types,Scene}.hs`（`TuningSpec`, `defaultTuning`, `tuning`，经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-core/src/geometry/types.rs`（`TuningSpec`）与 `crates/mathdraw-core/src/geometry/tolerance.rs`（物理空间容差常量），经 `hlr.rs`、`silhouette.rs`、`raster_proj.rs`、`mathdraw-export/src/{pdf,svg}/mod.rs` 透传。
- **容差与单位**　Rust 在 `geometry/tolerance.rs` 中分别管理世界长度、方向与角度、UV 与曲线参数、素材坐标、标量残差和屏幕物理单位。`WorldTolerance` 和 `ScreenTolerancePt` 由 `mathdraw_core` 导出。Haskell 内部的 `MathDraw.Core.Tolerance` 保存纯计算及共享默认值。调用方通过原语选项和 `TuningSpec` 调整参数。
- **作用简介**：第 2 层（专家/调试）场景级数值容差、轮廓拟合与导出微调参数包。所有字段均在 Rust/MessagePack 侧标注 `#[serde(default)]`，保持默认零侵入，仅在极端尺度场景、特写放大或特殊出版排版需求时按需覆写。
- **参数格式**：
  ```haskell
  data TuningSpec = TuningSpec
    { tunHlrRayBias         :: Double -- 1D 曲线 HLR 中点射线相对包围盒的相机向偏置（默认 0.0025）
    , tunHlrRayBiasMin      :: Double -- 1D 曲线 HLR 射线偏置下限绝对值（默认 0.012）
    , tunHlrPierceEps       :: Double -- 1D 曲线 3D 穿透共面防抖容差（默认 1.0e-4）
    , tunSilOpenRayBias     :: Double -- 开放边界/硬折痕轮廓 HLR 射线相机向偏置（默认 0.004）
    , tunSilSmoothNormBias  :: Double -- 光滑轮廓/掠射边缘外法向推离偏置（默认 0.0015）
    , tunSilSmoothViewBias  :: Double -- 光滑轮廓叠加视线方向微偏置（默认 0.0004）
    , tunSilCornerSplitDeg  :: Double -- 轮廓 Catmull-Rom 拟合尖角分裂阈值（默认 41.4°）
    , tunSilSimplifyPt      :: Double -- 轮廓 2D Ramer-Douglas-Peucker 简化容差（默认 0.35 pt）
    , tunRasterMaxPx        :: Int    -- 位图曲面映射最大采样像素边长（默认 420，自动钳位 16..2048）
    , tunAntiSeamBevelPt    :: Double -- Faceted 防白缝同色 Bevel 描边宽度（默认 0.18 pt）
    , tunPanelBorderWidthPt :: Double -- 子图面板外框线宽（默认 0.5 pt，设为 <= 0 关闭边框）
    }
  defaultTuning :: TuningSpec
  tuning        :: TuningSpec -> Scene3D -> Scene3D
  ```
- **示例用法**：
  ```haskell
  let customScene =
        scene |> tuning defaultTuning
                  { tunPanelBorderWidthPt = 0.0   -- 无边框子图
                  , tunSilCornerSplitDeg  = 30.0  -- 更敏锐保留锐角
                  , tunSilSimplifyPt      = 0.20  -- 更高精度贝塞尔轮廓
                  }
  ```
- **注意事项**：
  - `tuning` 与 `(<>)` 组合时，非默认 `TuningSpec` 会优先保留；建议统一在整幅 `Scene3D` 的最外层管道调用一次 `|> tuning ...`。

---

## 10. 2D 物理排版、视口渲染与多格式导出

### 10.1 2D 物理排版：`viewport` / `mm` / `cm` / `strutX` / `strutY` / `(|||)` / `(===)` / `hcat` / `vcat` / `grid`
- **声明位置**：`haskell/src/MathDraw/Std/Layout.hs`（常用项由 `MathDraw.Core` 重导出）。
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
- 同页重复放置已渲染的同一面板（如 `p ||| p`）时，PDF 使用 Form XObject，SVG 使用 `<use>`。各位置保留平移与面板裁剪。分别渲染的相似画面不保证复用。
- **注意事项**：
  - `(|||)` 优先级（`6`）高于 `(===)`（`5`），因此水平并排默认比垂直堆叠结合更紧。

### 10.2 `renderWith` / `outputPdf` / `outputSvg` / `outputGlb`
- **声明位置**：`haskell/src/MathDraw/Core/Scene.hs`（经 `MathDraw.Core` 重导出）；Rust：`crates/mathdraw-daemon/src/dispatch/{render,export}.rs`、`crates/mathdraw-export/src/{pdf,svg}/mod.rs` 和 `crates/mathdraw-export/src/glb.rs`，RPC：`RenderWith` / `ExportPdf` / `ExportSvg` / `ExportGlb`。
- **作用简介**：`renderWith` 将 `Scene3D` 投影并消隐，生成固定物理宽高的 `Diagram2D` 面板，供 PDF 和 SVG 导出。`outputGlb` 直接将三维场景中的网格写成单文件二进制 glTF 2.0（`.glb`）。
- **参数格式**：
  ```haskell
  data LineVisibility = HiddenLine | OpaqueOnly
  data FogSpec = LinearFog Color Double Double | ExponentialFog Color Double Double
  data RenderSpec = RenderSpec
    { curveVisibility :: LineVisibility, outlineVisibility :: LineVisibility
    , bgColor :: Maybe Color, renderFog :: Maybe FogSpec }
  defaultRender :: RenderSpec
  renderWith :: RenderSpec -> Viewport -> Scene3D -> Draw Diagram2D
  outputPdf      :: FilePath -> Diagram2D -> Draw ()
  outputSvg      :: FilePath -> Diagram2D -> Draw ()
  outputGlb      :: FilePath -> Scene3D   -> Draw ()
  ```
- **示例用法**：
  ```haskell
  p1 <- renderWith defaultRender (viewport 220 195) scene
  outputPdf  "review/demo.pdf" p1
  outputSvg  "review/demo.svg" p1
  outputGlb  "review/demo.glb" scene
  ```
- **注意事项**：
  - `bgColor` 默认透明，只填充当前视口。雾效在网格光照后混合 RGB，保留 alpha，标注不受影响。线性雾指定相机正视深起止值，终点必须较大。指数雾指定起点及非负密度（世界长度的倒数）。例如 `defaultRender { bgColor = Just white, renderFog = Just (LinearFog white 4 7) }`。GLB 仅导出三维材质基色与几何，不烘焙这些出版效果或独立背色。
  - `stroke3d vis (Just hid) axis |> engineeringLines` 对当前节点内的普通曲线和带标记曲线开启工程隐藏线，在不透明遮挡面上方、前景实线下方绘制隐藏笔画。更靠近相机的不透明锥形箭头仍会遮住该笔画。无隐藏样式则省略。标记自身、UV 展开与轮廓策略保持独立。
  - `defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing`。透明度按填充 alpha 判断。全透明不挡，完全不透明遮住后方内容。半透明前景下，`HiddenLine` 改用隐藏样式（未指定时省略），`OpaqueOnly` 保留可见样式，两者都接受前景混合。轮廓自身前壁仍参与消隐。
  - 需要隔着玻璃显示虚线轮廓时，同时指定 `silhouetteWith` 和 `defaultRender { outlineVisibility = HiddenLine }`。仅改变虚线样式不会切换遮挡物。参见[调优示例](../examples/haskell/Phase39TuningDemo.hs)首个面板。点标记按锚点测深，关闭测深的标记和屏幕标签置顶。
  - `outputPdf` 与 `outputSvg` 接收**排版后的 `Diagram2D`**，而 `outputGlb` 直接接收**原始 3D `Scene3D`**，只导出网格、法向与材质等三维数据，不烘入相机消隐、贴花、曲线或屏幕标注。
  - 同一脚本中可对同一 `Diagram2D` 连续调用 `outputPdf` 与 `outputSvg`，不会重复触发 3D 消隐计算。


### 10.3 带 LaTeX 文字层的 PDF 出版

`haskell/src/MathDraw/Core/Scene.hs` 定义 `TexLabel` 和 `outputPdfTex`。daemon 的 `dispatch/export.rs` 中，`tex_source` 直接复用 PDF 的页面尺寸和排版位置。

```haskell
data TexLabel = TexLabel Int Pt2 String
outputPdfTex :: FilePath -> [TexLabel] -> Diagram2D -> Draw ()

outputPdfTex "pair.pdf" [TexLabel 0 (6,8) "(a)", TexLabel 1 (6,8) "$x^2$"] (p ||| q)
```

[出版示例](../examples/mathdraw_stress_test_bundle_fca1d48/demos/SignpostDemo.hs)的 `panels` 在底图中省略两处待替换公式，复用原二维锚点和 `projectPoint` 的投影结果。`externalMath` 按样例所用的 10 pt Computer Modern 字形修正左侧留白和基线。更换字体或公式时需重新校准。

首参是以 `.pdf` 结尾的文件路径，文件名使用 ASCII 字母、数字、点、短横线或下划线。另写出同目录的 `pair.pdf_tex`。面板按布局树从左至右、从上到下的叶子顺序从 0 编号，跳过间隔。每个坐标指文字左侧基线，相对面板左下角，1 单位为 1/72 英寸，对应 TeX 的 `1bp`。文字按面板裁剪，越界的面板编号返回 `INVALID_LABEL`。PDF 已有的矢量字形仍保留，需由主文档排版的文字只传给 `TexLabel` 一次。

主文档加载 `graphicx` 和 `trimclip`，在这两个文件的目录中编译，使用 `\input{pair.pdf_tex}`。LaTeX 源码原样写入，使用受信任的表达式。主文档控制字体和数学宏包。完整双面板示例见压测包 `demos/Main.hs` 与 `scripts/run_stress.py` 的 `publication`。

| 能力 | PDF | SVG | GLB |
| --- | --- | --- | --- |
| 网格颜色 | 分面或原生 Gouraud | 三角面颜色 | 基础材质及 alpha |
| 双面异色、参数网格、雾和视口底色 | 支持 | 支持 | 不烘入 |
| 屏幕标记和二维图像 | 支持 | 支持 | 不导出 |
| 可替换字体的文字层 | 显式 `TexLabel` | 无 | 无 |

## 11. 标准库组合

以下模块按需导入，声明均在 `haskell/src/MathDraw/Std/` 对应的同名文件。所有几何距离沿用世界单位。角度用弧度，屏幕尺寸用 pt。

### 11.1 曲线、分子与曲面

```haskell
-- MathDraw.Std.Plot
polyline3d :: [Pt3] -> Curve3DData
-- MathDraw.Std.Mol
cylinderBetween :: CylinderSpec -> Pt3 -> Pt3 -> Draw Geometry3D
-- MathDraw.Std.Surfaces
data Platonic = Tetrahedron | Cube | Octahedron | Dodecahedron | Icosahedron
platonicFaces :: Platonic -> Double -> ([Pt3], [[Int]])
platonic :: Platonic -> Double -> Draw Geometry3D
hollowFaces :: Platonic -> Double -> Double -> Draw Geometry3D
```

`polyline3d` 去掉连续重复点，闭合时显式重复首点。`cylinderBetween` 以两端点决定轴向、中心位置与长度，保留配置中的半径、细分及封盖。端点重合返回 `INVALID_AXIS`。`platonicFaces` 返回外向绕序的面环与从 0 编号的顶点，尺度取正外接球半径。实心与镂空构造要求半径有限且为正。镂空比例在 (0,1) 内，按面中心缩放内环。镂空框是开放面，不能直接用于实体布尔。

```haskell
rod <- cylinderBetween defaultCylinder { cylRadius = 0.1 } (0,0,1) (0,0,-1)
frame <- hollowFaces Icosahedron 2 0.8
let outline = polyline3d [(0,0,0),(1,0,0),(0,1,0),(0,0,0)]
```

### 11.2 屏幕箭头和参考字高

`MathDraw.Std.Decorations` 复用屏幕矢量资产。箭头朝投影切向，在起点反向。箭尖对齐曲线锚点，投影无方向时省略。一般 `ScreenMarker` 仍以资产中心对齐。

```haskell
data Arrow2D = LatexArrow2D | OpenTexArrow2D
screenArrow :: Arrow2D -> Double -> Double -> Color -> Draw MarkerKind
adaptiveEndMarker :: CameraSpec -> Viewport -> Double -> (Pt3,Pt3)
                  -> MarkerKind -> MarkerKind -> Scene3D -> Draw Scene3D
labelByReference :: Asset2D -> Double -> Pt3 -> Pt2 -> Maybe Color -> Asset2D -> Draw Scene3D

arrow <- screenArrow OpenTexArrow2D 9 8 black
let shaft = stroke3d (stroke black) Nothing (segment3d (0,0,0) (1,0,0)) |> endMarker arrow
ref <- texAsset "H"
fraction <- texAsset "\\frac{a}{b}" >>= labelByReference ref 9 (0,0,0) (4,4) (Just black)
```

`screenArrow` 依次接收长度与总宽，单位为 pt，二者为有限正值。长度为 10 pt 时，`LatexArrow2D` 与 `OpenTexArrow2D` 的凹口距箭尖分别为 8 pt 和 4 pt。`adaptiveEndMarker` 使用指定相机、视口、阈值和末端弦的两端点，短于阈值时使用第二个标记，重合或无法投影时保留原线。默认锥体不会自动替换。见图 4 的 `markerProof`。参考字形与实际文字应使用同一后端、字体和模板。第二参数为参考字高，实际高度按两资产的高度比缩放，目标或结果无效时返回 `INVALID_METRICS`。可用 `textLayout`、`texAsset` 或 `typstAsset` 制作参考资产。这种方法按墨迹框校准，不推算字体基线。

### 11.3 色图、像素场与坐标函数

```haskell
-- MathDraw.Std.Color
colorsByArc :: (Double -> Color) -> Curve3DData -> [Color]
-- MathDraw.Std.Fields
heatmap2d :: RasterSpec -> (Pt2 -> Color) -> Draw Diagram2D
-- MathDraw.Std.Spherical
spherePoint :: Double -> Double -> Double -> Pt3
-- MathDraw.Std.Hyperbolic
hyperboloidPoint :: Double -> Double -> Pt3
poincareDisk :: Double -> Double -> Pt2
```

`colorsByArc` 使用归一化累积弦长，总长为零时取 0。将结果传给 `stroke3dColored`。`colorFunctionCurve` 的第二个参数仍是归一化样本序号。像素场在单位方形的像素中心取样，Y 轴向上，分量钳位到 [0,1] 后量化。RGB8 忽略 alpha。见图 9 的 `MandelbrotDemo.hs`。

```haskell
p <- heatmap2d (RasterSpec 300 300 RGB8 (viewport 180 180) False)
       (\(x,y) -> evalColormapHs Viridis (x*y))
let north = spherePoint 1 0 (pi/2)
    diskPoint = poincareDisk 1 (pi/3)
```

球面按半径、经度、纬度给点，北极朝 +Z。双曲面和庞加莱圆盘函数使用单位曲率尺度的径向距离与极角，圆盘半径为 `tanh (distance / 2)`。极大距离可能产生浮点溢出或舍入至圆周。

### 11.4 数值接口边界

`ImplicitEq` 和 `sym` 用于隐式曲面求交，`intersectCurveSurface` 接收曲线和网格。折线之间的最近点、重叠区间和隐式成面目前仅在 `examples/rust/tests/` 做数值实验，尚未作为绘图原语导出。
