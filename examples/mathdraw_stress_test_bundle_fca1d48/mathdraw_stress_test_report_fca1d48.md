# MathDraw 图像复刻压测总结报告（基线 `fca1d48`）

本报告汇总了在 `fca1d48` 基线上、严格遵循“禁止手动切段/拆面伪造遮挡”**与**“禁止修改/hack 内部 Haskell 原语”两项约束，连续复刻九张经典数学、工程、三维文字排版、光影雾效、多层嵌套镂空与二维分形极限压测插图过程中暴露的引擎 Bug、性能瓶颈、Haskell EDSL 接口体验，以及按优先级排列的改进路线。

## 一、九张复刻图总览与基准表现

| 序号 | 复刻对象 | 核心几何与渲染压力点 | 最终实测耗时 | 关键暴露项 | 
| ----- | ----- | ----- | ----- | ----- | 
| **图 1** | 双曲抛物面 $z = xy$ 法截线图（`NormalSectionDemo.hs`） | 参数曲面 + 6 片相互交叉的粉色法平面 + 蓝白边框带 + 法截曲线 + 粗法向量箭头与 LaTeX 标注 | 绕开 `wrapWith` 后正常出图 | ① 非平面 `wrapWith` 长细贴图 >25s 卡死；② 缺乏非布尔场景的 3D 网格互交自动切分（6 片相交法平面） | 
| **图 2** | 双重直纹双曲抛物面硬杆模型（`RuledRodsDemo.hs`） | 12 根 `sweep` 棱柱硬杆（3 根黑导轨 + 9 根白直纹杆）中心轴线穿心交汇 + 27 次 `SolverManifold` `boolDiff` + HLR 轮廓线 | **0.62s – 0.88s**（含 27 次 CSG + HLR + PDF） | ① `Faceted` 模式下扫掠体/棱柱出现斜对角灰色三角形伪影（引擎着色 Bug）；② `SolverManifold` 布尔差集表现非常稳定高效 | 
| **图 3** | 射影平面吹胀图 $\pi_1: \mathrm{Bl}_p(\mathbb{P}^2) \to \mathbb{P}^2$（`BlowupDemo.hs`） | 单张自重叠半透明直纹曲面（未像 Asymptote 那样手动拆成 `sBack`/`sFront`）+ 41 条 UV 网格线 + 例外除子 + 正交相机 + `texAsset` 双公式 + 平面 `wrapWith` | **0.49s**（含两次 `pdflatex` 编译；绕开共面 Bug 前 >8min 死循环） | ① 共面直线触发 `hlr.rs` $10^{10}$ 级 BVH 射线死循环（P0 高危 Bug）；② `matMeshEdge` 无法屏蔽四边形对角线；③ 缺少开放式 TeX 箭头 | 
| **图 4** | 路牌静力学双面板图（`SignpostDemo.hs`） | 左侧 2D 截面（`overlay2d` + 双面板水平并排排版）+ 右侧真 3D 圆柱/底座/指示牌 + 精确 `dimetric2` 正交投影 + 46 个 `ConeMarker3D` 载荷/尺寸箭头 + 17 组 `texAsset` 公式标注 | **3.83s**（含 17 次 `pdflatex` 编译） | ① 纯不透明场景下 `hidden_stroke` 虚线被静默丢弃（P0/P1 Bug）；② `ConeMarker3D` 沿近视线方向视觉退化；③ `label3dAt` 按包围盒总高度而非字号缩放 | 
| **图 5** | 莫莉独白螺旋文字墙（`MollySpiralDemo.hs`） | 16 段螺旋折墙 + 18 组完整法文 `textLayout` 矢量字形 `wrapWith` 贴图（含镜像背面文字）+ 16×16 红色底面网格 + 强透视相机 + 多层墙体相互遮挡 | **0.19s**（188ms 含 18 组矢量字形贴图与多层遮挡） | ① 不透明薄片上 `wrapWith` + `ShowBack` 因法向单侧抬升被自身宿主墙遮挡；② 背面片体变灰且 `MaterialSpec` 缺少双面配色（`matBackColor`）；③ 平面 `wrapWith` 与多层墙体字形遮挡性能极佳 | 
| **图 6** | 八面体球棍分子雾效模型（`OctaMoleculeDemo.hs`，复刻 `m3Dmanual.6`） | 6 个顶点着色 `Gouraud` 球体 + 12 根精确交圆截断圆柱连杆（约 1.4 万三角形）+ `(1,1,1)` 轴向强透视 + 高光反射 + 指数景深雾效（`setVertexColors` 近似） | **0.09s – 1.28s**（热态仅 91ms 导出纯矢量 PDF Gouraud 着色） | ① 缺少原生**光照后景深雾效（`FogSpec`）**，用光照前 `setVertexColors` 近似雾效时，远处球体背光面会被环境光压暗而无法真正融进纯白雾中；② 缺少内置“两点间圆柱连杆”便捷原语（对齐 `SpheresLink`）；③ `Gouraud` + `setVertexColors` 热态吞吐极快 | 
| **图 7** | 开普勒《宇宙的奥秘》多层嵌套模型（`KeplerDemo.hs`，复刻 `Keplerienne3.tex`） | 23 层高精双壁同心嵌套（6 组内外异色双层半球壳 + 5 组双层镂空柏拉图正多面体框 + 分面经纬太阳球，尺度跨度 **48×** `R=6.0 → 0.125`）+ 精确顶点 UV 经纬网与拐角斜接缝 + PDF `0 w` 发丝线宽 | **0.048s – 6.78s**（单壁版冷态 0.60s；双壁高精版冷态 6.78s / 热态 47.5ms，纯矢量 PDF 300KB） | ① **验证 PDF 底层已原生支持 `0 w` 缩放无关 1 像素发丝线**（传 `width_pt = 0.0` 直接输出 `0 w`，放大至 1200 DPI 线条依然等宽锐利）；② 23 个嵌套网格 Newell 排序**零穿帮**；③ 为绕过缺失的 `matBackColor` 被迫建双壁壳体导致冷态耗时增加 \~11×，凸显原生 `matBackColor` + `matQuadEdge` 的性能与代码双收益；④ 缺少内置柏拉图正多面体、`hollowFaces` 及 `strokeHairline` 便捷封装 | 
| **图 8** | 六边形镂空立方体（`PerforatedCubeDemo.hs`，复刻 LuaDraw `plans`） | 6 个正方形面各开正六边形通孔（每面 10 三角形无退化剖分）+ 双壁内外异色（外 `Crimson` / 内 `Crimson!60!black`）+ `silhouette` 自动勾勒外棱与六边形孔洞金边 + 透视穿透内腔与背孔露出灰底 | **3.2ms – 9.8ms**（冷态 7.3–9.8ms / 热态 3.2–3.4ms，纯矢量 PDF 8.4KB） | ① **暴露 P1 引擎 Bug（`silhouette.rs:231-274`）**：长直折痕边经过镂空孔洞发生多段可见性翻转（暗→明→暗）时，`split_vis_hid_subchains` 仅检测两端点导致后半段遮挡失效、金线穿透不透明红墙；② `silhouette` 能干净跳过共面剖分对角线；③ 缺少“带孔多边形面片（`polygonWithHoles` / 偶奇规则打孔）”原语，用户需手写三角剖分；④ `RenderOptions`/`TuningSpec` 缺少原生画布背景色（`bgColor`）设置 | 
| **图 9** | 曼德勃罗分形集 2D 极限吞吐压测（`MandelbrotDemo.hs`，复刻 Asymptote 159650） | 双通道 2D 极限对比：① `render2dOverlay` 纯矢量矩形路径（9 万 → 25 万个 `Path2DItem`）；② 平面 `paramSurfaceNum` + `setVertexColors` + `Gouraud`（18 万 → 50 万 → **128 万三角形**，`N = 2048` 次迭代） | **0.89s – 11.51s**（300² Overlay 2.64s/2.1MB；500² Overlay 8.12s/5.8MB；300² Gouraud 0.89s/839KB；800² 128 万三角 Gouraud 8.46–11.51s/6.0MB） | ① **纯矢量 PDF Type 4 Gouraud 吞吐极惊艳**：128 万三角形（64 万顶点、`N=2048`）含 MsgPack IPC 与 PDF 导出约 8.5–11.5s，比同像素密度 `Path2DItem` 快 **\~3×** 且体积缩小 **2.5×**；② `render2dOverlay` 25 万矢量矩形稳定在 8.1s 完成无 OOM；③ 静态烤死网格放大后必然模糊，缺少 **PDF `/ShadingType 1 + /FunctionType 4` 过程式缩放重采样着色器** 与原生像素栅格接口（`rasterImage2d`） | 

## 二、已确认的引擎 Bug 与性能瓶颈

### (P0) 1. 共面直线触发 HLR 射线步进死循环（100% CPU 锁死）

* **位置**：`crates/mathdraw-core/src/visibility/hlr.rs`（`collect_3d_penetration_ts`，第 172–203 行）与 `crates/mathdraw-core/src/geometry/tolerance.rs`（`T_SEG_MIN = 1e-10`，第 130 行）。

* **复现条件**：任意直纹曲面（圆柱、圆锥、双曲抛物面、吹胀曲面等）或平面实体表面上绘制与网格三角形共面的直线段（例如图 3 中的常 $v$ 直纹线 `vCurves`）。

* **根因**：

  ```
  while t_cursor < 1. {
      ...
      let Some(hit) = bvh.cast_local_ray_and_get_normal(&ray, remaining, false) else { break; };
      let t_hit = t_cursor + hit.time_of_impact / seg_len;
      ...
      t_cursor = t_hit + parametric::T_SEG_MIN; // T_SEG_MIN = 1e-10
  }
  
  ```

  当射线在共面三角形平面内步进时，`parry3d` 每次均返回 `hit.time_of_impact == 0.0`；循环仅将 `t_cursor` 推进 `1e-10`，且既无共面跳过逻辑也无迭代次数上限。单条共面线段即可触发约 $10^{10}$ 次 BVH 射线检测，实测将 `mathdraw-daemon` 锁死在 100% CPU 超过 8 分钟。

* **用户侧临时绕行**：给直纹曲线加 `1e-3` 的微小 Z 向/法向抬升（如图 3 的 `1e-3` 抬升、图 7 半球经纬网的 `±0.1%–0.2%` 径向偏移）后，耗时从死循环直接降至毫秒级。

* **建议修复**：

  1. 在 `!crosses_plane` 且 `hit.time_of_impact <= eps`（共面滑行）时，引入自适应/指数退避步长或检测射线方向与命中面法线近似垂直（`|dir.dot(n)| < eps`）时快速跳过；

  2. 为 `while t_cursor < 1.` 增加硬性迭代上限与安全保护，避免任何退化几何拖死整个守护进程。

### (P0/P1) 2. 纯不透明场景下 `hidden_stroke` 虚线被静默丢弃

* **位置**：`crates/mathdraw-core/src/scene/stroke.rs`（`route` 与 `render`，第 131–138 行及第 206–216 行）。

* **复现条件**：图 4 中场景全部为不透明实体（`translucent == false`），尝试将穿过圆柱钢柱与指示牌内部的中心轴 `(0,0,0) -> (0,0,5)` 通过 `stroke3d vis (Just dashedHid)` 交给 HLR 自动渲染隐藏虚线时，遮挡段完全消失。

* **根因**：当 `translucent == false` 且线段被不透明体遮挡（`vis == false`）时，`t = 0.0`、`routed = false`，片段落入 `layer = (cover.end, false)`（`hidden == false`）且被标记 `visible = false`：既未切换到 `curve.hidden_stroke`，后续导出又会跳过 `visible == false` 的片段，导致**纯不透明场景中所有曲线的 `hidden_stroke` 全部失效**。

* **建议修复**：当 `!visible && !routed`（即被不透明网格遮挡、非半透明穿透路由）且 `curve.hidden_stroke.is_some()` 时，应将其归入 `layer = (cover.end, true)` 并标记为可绘制（交由 `hidden_stroke` 样式输出）。

### (P1) 3. `ShadingMode::Faceted` 下扫掠体/棱柱出现斜对角灰色三角形伪影

* **位置**：`crates/mathdraw-core/src/scene/mesh.rs`（`process_mesh_triangle`，第 146–168 行）。

* **复现条件**：图 2 中用 `sweep (circle2d r 8)` 生成八棱柱白杆，并设置 `matShading = Faceted`。

* **根因**：`sweep` 将每个矩形侧面沿对角线拆成 2 个共面三角形，并在八边形顶点写入圆柱径向平滑法线。`Faceted` 模式下 `process_mesh_triangle` 仍使用三顶点平滑法线均值 `avg_normal`（两个三角形权重分别为 1:2 与 2:1），导致同一个平直矩形面的两半算出不同明暗，形成沿对角线切开的灰白三角形锯齿。

* **用户侧临时绕行**：切换至 `matShading = Gouraud` 后伪影完全消除。

* **建议修复**：当 `sm.material.shading == ShadingMode::Faceted` 时直接采用真实几何面法线 `geo_normal`（不再取 `avg_normal`）。

### (P1) 4. 网格折痕/轮廓边 HLR 仅检两端点，跨孔洞多段遮挡时线条穿墙漏出

* **位置**：`crates/mathdraw-core/src/visibility/silhouette.rs`（`split_vis_hid_subchains` 第 231–274 行，以及 `is_sample_visible_against` 第 150–188 行）。

* **复现条件**：图 8（六边形镂空立方体）中，内壁 `innerCube` 的底面后棱（从 `(-1.988, 1.988, -1.988)` 到 `(1.988, 1.988, -1.988)`）是一条未细分长直折痕边，沿途视线可见性实际发生 **3 次翻转**（被前墙遮挡 → 透过右侧六边形孔洞可见 → 再被右侧不透明红墙遮挡）。实测右下角金线穿透不透明红墙一直画到外角点。

* **根因（双重叠加）**：

  1. **缺少屏幕空间遮挡边精确切分**：与 `hlr.rs::split_curve_segment`（通过 `ctx.grid.collect_intersections` 在每条 2D 遮挡边交点切分）不同，`silhouette.rs::split_vis_hid_subchains` **只测一条折痕段两个端点的可见性 `vis[i], vis[i+1]`**，对 `(true, false)`/`(false, true)` 只做单次二分，无法表达“暗 → 明 → 暗”或“明 → 暗 → 明”的多段遮挡（两端同为 `false` 会把孔洞中间可见段整条吞掉；一端被误判为 `true` 则后半段遮挡区直接穿墙漏出）。

  2. **近邻薄壁上的法向/视线偏置越界**：`is_sample_visible_against` 对 `SampleKind::Crease` 按网格尺度 `s` 施加 `sample.normal * en + dir * ed` 偏置，当内壁与外壁间距仅 `0.012` 时，端点射线起点直接越过外壁，将本应被遮挡的右下角点误判为 `visible = true`。

* **建议修复**：让 `silhouette.rs::project_edges` 复用 `hlr.rs::split_curve_segment`（基于 2D 遮挡网格交点切分长直折痕/开放边界边），并校核 `SampleKind::Crease` 偏置尺度，彻底解决长棱边跨孔洞/跨多遮挡体的漏线与丢线问题。

### (P1) 5. 不透明双面薄片上 `wrapWith` 的 `ShowBack` 贴图被自身宿主墙遮挡

* **位置**：`crates/mathdraw-core/src/mapping/wrap.rs` 与贴图投影渲染管线。

* **复现条件**：图 5 初版中将螺旋墙各段按统一顺时针方向建模，并给文字贴图设置 `WrapStyle ... ShowBack`，期望背向相机的前墙/右墙自动显示镜像文字。

* **根因**：`wrapWith` 仅沿宿主曲面的**正向法线 `+N`** 做 `+wrapLift` 抬升；当相机从背面（`-N` 侧）观察不透明薄片时，位于 `+wrapLift` 处的贴图反而落在不透明宿主墙的**背面**，被自身宿主墙完全遮挡（仅残留极淡的边缘渗色）。同时，不透明薄片背面着色会退化为灰暗色，未能保留 `matBaseColor`。

* **用户侧临时绕行**：将背向墙体改为面向相机的参数化方向，并传反向 UV 区间 `uvRect (1.0 - uPad, uPad)` 实现精确镜像文字（实测效果极佳且仅 188ms）。

* **建议修复**：当 `WrapBack` 为 `ShowBack` / `FadeBack` 且宿主面背对相机时，贴图应自动沿 `-wrapLift`（相机侧）偏移，避免被自身宿主面遮挡。

### (P1) 6. `wrapWith` 在非平面长细 UV 条带上触发极端细分与 CPU 挂起

* **位置**：`crates/mathdraw-core/src/mapping/wrap.rs`（第 107 行与第 165 行）。

* **复现条件**：图 1 中在弯曲的参数曲面 $z = xy$ 上，用 `wrapWith` 贴附 4 条细长边框带（如 `[-1, -0.92] × [-1, 1]`）。

* **根因**：平面宿主走快速通道（`if host.is_planar() { 1e9 }`，如图 3 与图 5 均在毫秒级完成），但非平面宿主按 `opts.max_subdiv_step`（默认 `0.04`）在长细多边形上做密集细分和 2D 裁切叠加，导致图 1 场景满载 CPU 超过 25 秒无响应。

* **建议修复**：根据宿主曲面的实际曲率或 UV 跨度自适应控制细分步长，并增加顶点数/面片数保护阈值与日志告警。

### (P2) 7. 非 CSG 场景缺少 3D 网格互交自动切分（影响纯片体交叉排序）

* **复现条件**：图 1 中 6 片半透明粉色法平面在法向量轴线上相互贯穿；以及图 2、图 6 中若不精确截断连杆或不做 `boolDiff`，直接让圆柱插入球体/另一圆柱时，交界处可能出现微小三角形排序穿帮。

* **建议修复**：长期可为 `Scene3D` 的渲染前处理增加可选的轻量级“网格-网格交线自动切分（3D triangle-triangle intersection splitting）”开关，使开放曲面、薄片或球棍模型互相贯穿时无需依赖实体布尔即可获得精确交线与遮挡排序。

## 三、Haskell EDSL 原语与接口使用体验

### 亮点（已经非常好用的部分）

1. **`Gouraud` + `setVertexColors` 百万级三角形纯矢量吞吐极强**：图 6 中 1.4 万三角形热态仅 **91ms**；图 9 中 `800×800` **128 万三角形**（64 万顶点、`N = 2048` 迭代）通过 PDF Type 4 二进制 Gouraud 流完整导出仅需 **8.46–11.51s**（6.0 MB），比同密度 `Path2DItem` 文本路径快 **\~3×** 且体积缩小 **2.5×**；`render2dOverlay` 25 万独立矢量路径也能在 **8.12s** 稳定完成无 OOM。

2. **极端多层同心嵌套与大尺度跨度下的 Newell 排序极稳**：图 7 包含 23 层高精双壁同心嵌套壳体与镂空柏拉图框（尺度跨度达 **48×**，从外层 `R=6.0` 到最内层太阳 `R=0.125`），单壁冷态 **600.7ms** / 双壁热态 **47.5ms**，全图遮挡穿插零破面。

3. **PDF 导出器原生支持 ISO 32000-1 `0 w` 设备像素发丝线**：`mathdraw-export/src/pdf/drawing.rs:58` 直接透传 `width_pt`，传入 `strokeSolid col 0.0` 即可写入 `0 w`（1 设备像素恒定细线），无论 PDF 放大多少倍线条都不会发粗（建议在 `MathDraw.Core` 暴露语义化快捷函数 `strokeHairline`）。

4. **平面 `wrapWith` + `textLayout` 矢量字形性能与遮挡质量惊艳**：图 5 中 18 组完整法文句子（含 `é, è, à` 重音字形）贴附在 16 面交错螺旋墙与地面上，完整渲染含多层墙体自动遮挡与 PDF 导出仅耗时 **188ms**，且 `uvRect (u1, u0)` 原生支持镜像反转。

5. **单张半透明曲面自动排序能力强于 Asymptote**：图 3 原版 Asymptote 脚本必须手动把吹胀曲面劈成 `sBack` 与 `sFront` 两段；在 MathDraw 中只需传一张完整 `paramSurfaceNum` + `PerFacet`，自重叠半透明层次和前后层 HLR 曲线一次成型。

6. **`SolverManifold` 布尔求差稳健高效**：图 2 中连续 27 次 `boolDiff (withSolver SolverManifold cur) (withSolver SolverManifold rail)` 耗时不到 0.9 秒，穿心交口干净无渗漏。

7. **正交相机、多面板排版与原生 LaTeX 开箱即用**：`orthoCamera` 精确对齐 Asymptote 的 `orthographic(...)` 与 TikZ 的 `dimetric2`；`MathDraw.Std.Layout` 的水平/垂直并排组合子与 `overlay2d` 配合 `tunPanelBorderWidthPt = 0.0` 可无缝拼装双面板工程图；`texAsset` 内置 `\usepackage{amsmath,amssymb}`。

### 痛点与体验摩擦（值得补齐的 API）

1. **缺少双面材质配色（`matBackColor`）——在开放曲面与镂空模型中尤为突出**

   * 现状：`MaterialSpec` 仅支持单一 `matBaseColor`。图 5（内黄外粉的螺旋彩带）、图 7（PSTricks `incolor=gray!30` 的内灰外绿天球碗壳）与图 8（外 `Crimson` / 内 `Crimson!60!black` 的镂空立方体）均强依赖内外异色；缺少 `matBackColor` 迫使图 7 手动建双壁壳体，导致冷态耗时膨胀 \~11×。

   * 建议：在 `MaterialSpec` 增加 `matBackColor :: Maybe Color`，在 `scene/mesh.rs` 判定面片背向相机时直接采用 `matBackColor`。

2. **缺少参数曲面原生 UV 四边形网格线（对齐 Asymptote `meshpen` / PSTricks `ngrid`）**

   * `MaterialSpec.matMeshEdge` 会把每个三角形的 3 条边全部画出（含四边形对角线），画数学曲面时被迫手动叠加几十至数百条偏移 `stroke3d` 曲线（图 1、图 3 与图 7）。建议增加 `matQuadEdge :: Maybe StrokeStyle`（直接对 2D 投影四边形执行 `fill + stroke`）或标准库辅助函数 `surfaceUvGrid`。

3. **缺少 2D 过程式缩放重采样着色器（PDF `/ShadingType 1 + /FunctionType 4`）与原生像素栅格原语**

   * 现状：`mathdraw-export/src/pdf/mesh_shading.rs` 仅实现了静态烤死分辨率的 `/ShadingType 4`（Gouraud 三角网格），图 9 的曼德勃罗分形集在深度放大后必然出现三角形拉伸模糊；同时也没有直接从内存 RGB 缓冲写入 PDF 图像对象的 `rasterImage2d`。

   * 建议：

     1. 新增 **PDF `/ShadingType 1`（函数着色）+ `/FunctionType 4`（PostScript 计算器函数）**后端与受限符号表达式原语 `proceduralShader2d`（对有限步迭代做静态展开，满足 ISO 32000-1 §7.10.5 禁循环约束），使分形、复变函数相图与隐式标量场在 PDF 阅读器中支持**类似 `0 w` 的按当前视口设备像素实时重采样**，且 PDF 体积可压缩至几 KB；

     2. 补齐 `rasterImage2d` / `heatmap2d` 以支持高密静态标量场零开销嵌入。

4. **缺少原生光照后景深雾效（`FogSpec` / Atmospheric Fog）**

   * 现状：图 6 用 `setVertexColors` 在**光照计算前**向白色混合近似雾效时，背光面仍会被 `ambient + diffuse * N·L` 压暗，无法像 MetaPost `m3D` 那样在**光照计算后**将远景均匀融进纯白空气透视雾中（`final = lerp(shaded, fogColor, fogFactor)`）。

   * 建议：在 `Scene3D` 增加 `fog :: FogSpec -> Scene3D -> Scene3D`，在 `shade_color` 之后统一混合。

5. **缺少带孔多边形面片（`polygonWithHoles`）与画布背景色（`bgColor`）**

   * 图 8 中为给正方形开正六边形通孔，被迫手写 10 三角形剖分索引；且 `RenderOptions` / `TuningSpec` 无画布背景色，被迫在相机后方手动垫灰色背景面片。建议内置基于 earcut 的 `polygonWithHoles` 及 `bgColor :: Maybe Color`。

6. **缺少屏幕对齐的 2D 矢量箭头与按自然字号缩放的公式标注**

   * 图 3 开放 V 型箭头需手拼倒钩；图 4 近视线方向 `ConeMarker3D` 退化成圆球，`label3dAt` 按包围盒总高度缩放导致单字母与分式字号悬殊。建议新增 `LatexArrow2D`、`OpenTexArrow2D` 与 `texLabel3dScaled`。

7. **常用几何便捷原语与多面体标准库可进一步丰富**

   * 例如：柏拉图正多面体（`tetrahedron`, `octahedron`, `dodecahedron`, `icosahedron`）、镂空面组合子 `hollowFaces :: Double -> Geometry3D -> Draw Geometry3D`、设备像素发丝线 `strokeHairline`、两点间圆柱连杆 `cylinderBetween`、轻量折线 `polyline3d`；以及 `MathDraw.Core` 导出的短名 `planeZ` 较易与用户局部变量冲突。

## 四、建议的后续修复与迭代优先级

| 优先级 | 任务项 | 涉及模块 | 预期收益 | 
| ----- | ----- | ----- | ----- | 
| **P0** | 修复 `collect_3d_penetration_ts` 共面射线死循环，增加共面跳过与迭代上限，并补直纹面共面曲线回归测试 | `visibility/hlr.rs`, `geometry/tolerance.rs` | 彻底消除直纹面/平面网格线触发的 100% CPU 挂起风险 | 
| **P0/P1** | 修复纯不透明场景下 `stroke.rs` 丢弃 `hidden_stroke` 的问题，并补不透明体内部虚线单测 | `scene/stroke.rs` | 恢复工程图与立体几何中“被不透明实体遮挡自动画虚线”的核心能力 | 
| **P1** | 修复 `ShadingMode::Faceted` 法线选取（改用 `geo_normal`），并补棱柱/扫掠体单测 | `scene/mesh.rs` | 消除棱柱/扫掠体侧面对角灰色三角形着色伪影 | 
| **P1** | 将 `silhouette.rs` 折痕/开放边消隐切换至 `hlr.rs` 屏幕空间交点切分（替代仅检两端点的 `split_vis_hid_subchains`）并校核 `Crease` 偏置 | `visibility/silhouette.rs`, `visibility/hlr.rs` | 彻底消除长直棱边跨镂空孔洞/多遮挡体时的线条穿墙漏出或整段消失 Bug | 
| **P1** | 支持 `matBackColor` 双面材质着色，并修复不透明薄片 `ShowBack` 贴图自遮挡（背面按 `-wrapLift` 偏移） | `scene/mesh.rs`, `mapping/wrap.rs`, `MathDraw.Core` | 直接解决图 5 彩带、图 7 开普勒碗壳与图 8 镂空立方体的“内外异色”需求，消除双壁建模带来的 \~11× 性能开销 | 
| **P1** | 支持参数曲面原生四边形 UV 网格线（`matQuadEdge`，跳过三角化对角线） | `mesh/`, `scene/mesh.rs`, `MathDraw.Core` | 直接对齐 Asymptote `meshpen` 与 PSTricks `ngrid`，大幅精简曲面绘图代码并消除悬浮偏移曲线碎片 | 
| **P1** | 优化非平面 `wrapWith` 长细区域自适应细分与上限保护 | `mapping/wrap.rs` | 避免弯曲曲面贴长条装饰/公式时出现 >25s 卡顿 | 
| **P2** | 新增 PDF `/ShadingType 1 + /FunctionType 4` 过程式缩放重采样着色器（`proceduralShader2d`）及 `rasterImage2d` | `mathdraw-export/src/pdf/`, `MathDraw.Core` | 让分形、复变相图与 2D 标量场在 PDF 阅读器中支持任意倍率实时重采样且体积仅几 KB | 
| **P2** | 新增原生光照后景深雾效 `FogSpec`（线性/指数空气透视） | `scene/mesh.rs`, `scene/mod.rs`, `MathDraw.Core` | 让球棍分子、立体几何与空间网格具备真正的空气透视纵深感（背光面也自然融雾） | 
| **P2** | 新增 `polygonWithHoles`、`bgColor`、`strokeHairline`、柏拉图正多面体与 `hollowFaces`、2D 屏幕对齐箭头、`texLabel3dScaled`、`cylinderBetween` 与 `polyline3d` | `MathDraw.Core`, `MathDraw.Std` | 全面补齐学术、工程与几何建模高频原语，显著降低用户样板代码量 | 
| **P2** | 探索开放曲面/薄片 3D 互交自动切分（非 CSG 路径） | `geometry/`, `scene/` | 让多片相交平面（如图 1 法截平面）与球棍相交在不依赖闭合流形布尔的情况下也能精确消隐 | 


## 五、附录：压测套件文件索引与外部参考源码链接

本报告配套打包文件位于同级目录，所有相对链接解压 `mathdraw_stress_test_bundle_fca1d48.zip` 后均可直接跳转查看或复现：

| 序号 | MathDraw 复刻源码 | 复刻产物（PDF / PNG） | 原始参考图与 Bug 截图 | 外部参考源码 |
| :--- | :--- | :--- | :--- | :--- |
| **图 1** | [`NormalSectionDemo.hs`](demos/NormalSectionDemo.hs) | [PDF](renders/01_normal_section_repro.pdf) / [PNG](renders/01_normal_section_repro.png) | [参考图](references/images/01_ref_normal_section.jpg) | 无（纯参考图复刻） |
| **图 2** | [`RuledRodsDemo.hs`](demos/RuledRodsDemo.hs) | [PDF](renders/02_ruled_rods_v3.pdf) / [PNG](renders/02_ruled_rods_v3.png) | [参考图](references/images/02_ref_ruled_rods.jpg) / [Faceted 伪影截图](references/images/02_bug_faceted_artifact.png) | 无（纯参考图复刻） |
| **图 3** | [`BlowupDemo.hs`](demos/BlowupDemo.hs) | [PDF](renders/03_blowup_repro.pdf) / [PNG](renders/03_blowup_repro.png) | [参考图](references/images/03_ref_blowup.png) | [`03_blowup.asy`](references/sources/03_blowup.asy)（Asymptote） |
| **图 4** | [`SignpostDemo.hs`](demos/SignpostDemo.hs) | [PDF](renders/04_signpost_repro.pdf) / [PNG](renders/04_signpost_repro.png) | [参考图](references/images/04_ref_signpost.jpg) | [`04_signpost.tex`](references/sources/04_signpost.tex)（TikZ） |
| **图 5** | [`MollySpiralDemo.hs`](demos/MollySpiralDemo.hs) | [PDF](renders/05_molly_spiral_repro.pdf) / [PNG](renders/05_molly_spiral_repro.png) | [参考图](references/images/05_ref_molly_spiral.jpg) | 无（纯参考图复刻） |
| **图 6** | [`OctaMoleculeDemo.hs`](demos/OctaMoleculeDemo.hs) | [PDF](renders/06_octa_molecule_repro.pdf) / [PNG](renders/06_octa_molecule_repro.png) | [参考图](references/images/06_ref_octa_molecule.png) | [`06_m3Dmanual.mp`](references/sources/06_m3Dmanual.mp)（MetaPost m3D fig 6） |
| **图 7** | [`KeplerDemo.hs`](demos/KeplerDemo.hs) | [PDF](renders/07_kepler_repro.pdf) / [PNG](renders/07_kepler_repro.png) / [1200 DPI 中心放大](renders/07_kepler_repro_zoom.png) | [参考图](references/images/07_ref_kepler.png) / [PSTricks 放大对比](references/images/07_ref_kepler_pst_zoom.png) | [`07_Keplerienne3.tex`](references/sources/07_Keplerienne3.tex)（PSTricks `pst-solides3d`） |
| **图 8** | [`PerforatedCubeDemo.hs`](demos/PerforatedCubeDemo.hs) | [PDF](renders/08_perforated_cube.pdf) / [PNG](renders/08_perforated_cube.png) | [参考图](references/images/08_ref_perforated_cube.png) / [折痕穿墙漏线截图](references/images/08_bug_silhouette_leak.png) | [`08_perforated_cube.lua`](references/sources/08_perforated_cube.lua)（LuaDraw `plans`） |
| **图 9** | [`MandelbrotDemo.hs`](demos/MandelbrotDemo.hs) | [800² Gouraud PDF](renders/09_mandelbrot_gouraud_800.pdf) / [PNG](renders/09_mandelbrot_repro.png) / [300² Overlay PDF](renders/09_mandelbrot_overlay_300.pdf) | [参考图](references/images/09_ref_mandelbrot.png) / [放大模糊截图](references/images/09_bug_mandelbrot_zoom_blur.png) | [`09_mandelbrot.asy`](references/sources/09_mandelbrot.asy)（Asymptote） |
