# Phase 4 前的原语层重构与诊断

原语稳定性重构以 `13c4e6a` 为对照。随后在 `f2f9ae6` 基础上整理了守护进程和导出后端，并统一了 GLB 接口名称。两轮工作均在 Phase 4 之前完成。复核依据为 [AGENTS.md](../AGENTS.md)、[ARCHITECTURE.md](../ARCHITECTURE.md) 和[原语手册](PRIMITIVES.md)。

当前公开接口见[原语手册](PRIMITIVES.md)。下文各轮验收记录对应当时的版本。

## 核心模块与 Rust 调用迁移

相对 `de4f720`，Haskell 程序继续导入 `MathDraw.Core`，RPC 字段保持原有格式。拆分出的实现模块仅供库内使用。Rust 调用方需要更新下列调用，旧签名已移除。

| 旧调用 | 当前用法 |
| --- | --- |
| `build_cone` 的位置参数、`build_cone_with_apex_eps` | `build_cone(ConeSpec)`，真实尖顶设 `apex_eps_ratio = 0.0` |
| `VisibilityContext::build` 同时接收两组网格 | 按当前遮挡策略选择一组网格，调用 `VisibilityContext::build(meshes, camera, viewport_pt, tuning)` |
| `clip_curve_hlr_with_ctx` 分开传入 BVH、网格索引与视图参数 | `clip_curve_hlr_with_ctx(points, colors, &ctx)` |
| `project_screen_marker` 分开传入标记字段、相机和网格 | `project_screen_marker(&spec, &ctx, depth_test, &mut visible, &mut hidden)` |

[可见性测试](../crates/mathdraw-core/tests/visibility.rs)覆盖了场景无曲线时按遮挡边缘切分独立 UV 曲线的情况。[源码检查](../scripts/check_hygiene.py)同时校验两端共用的默认容差。算法内部阈值已限制在库内，应用通过原语选项与 `TuningSpec` 调整数值行为。

## 守护进程和导出后端重构

### GLB 接口迁移

本轮包含不向后兼容的改名。升级时请同步重建 Haskell 客户端和 Rust 守护进程，并重启已有的常驻进程。旧名称没有兼容别名。

| 调用层 | 旧名称 | 当前名称 |
| --- | --- | --- |
| Haskell | `outputGltf` | `outputGlb :: FilePath -> Scene3D -> Draw ()` |
| MessagePack 的 `op` 字段 | `ExportGltf` | `ExportGlb`，保留 `path` 和 `scene` 字段 |
| Rust 模块 | `mathdraw_export::gltf_export` | `mathdraw_export::glb` |

Rust 调用方仍可直接使用 `mathdraw_export::write_scene_glb`。文件格式仍为单文件二进制 glTF 2.0，扩展名为 `.glb`，文件头保留标准的 `glTF` 标识。两个使用 GLB 的 Haskell 示例已更新。架构文档只替换了上述 Haskell 和 RPC 名称。

### 模块职责

- [统一分发入口](../crates/mathdraw-daemon/src/dispatch/mod.rs) 用一个穷尽匹配处理 37 种请求，移除了按开发阶段串联的三段分发和末尾的 `unreachable!()`。新增请求漏接时会编译失败。圆锥和曲面求交参数分别封装为 `ConeParams` 和 `SurfaceIntersection`，MessagePack 仍在顶层传递各字段。
- `dispatch/` 下的 `geometry`、`operations`、`assets` 分别处理几何注册与变换、几何运算、资产与文字。`scene` 负责组装场景并统一相机解析，`render` 和 `export` 分别处理渲染与文件输出。处理函数的可见性限制在分发模块内。三份 `hash_serde` 合并到 [cache.rs](../crates/mathdraw-daemon/src/cache.rs)，CAS 进程路径由服务启动代码解析。
- [导出库入口](../crates/mathdraw-export/src/lib.rs) 保留公共面板类型和三个导出函数的重导出。PDF 和 SVG 共用的排版逻辑直接构建 `ViewportPanel` 列表，省去中间元组列表和第二次收集。GLB 直接使用三维场景。
- [PDF 后端](../crates/mathdraw-export/src/pdf/mod.rs) 负责页面与绘制顺序，`drawing.rs` 处理绘图和裁剪，`resources.rs` 管理透明度、图像、XObject、着色对象和压缩。[mesh_shading.rs](../crates/mathdraw-export/src/pdf/mesh_shading.rs) 统一编码 Gouraud 顶点色和分面抗接缝底色使用的 Type 4 数据流。PDF 与 [SVG](../crates/mathdraw-export/src/svg/mod.rs) 各自维护 `overlay.rs`。
- [项目规范](../AGENTS.md) 补充根目录职责和生产源码命名规则。[原语手册](PRIMITIVES.md) 同步了模块路径、接口及调用示例。

### 本轮验证

守护进程 6 项单元测试和导出库 1 项单元测试通过，包括曲面求交的扁平 MessagePack 请求、超时重试和 GLB 头部与 JSON 块检查。Haskell 库构建通过。[SessionSpec](../haskell/test/SessionSpec.hs) 通过独立 Unix 套接字验证了原有会话行为，并在临时目录验证了从 `cone`、`outputGlb` 到实际 GLB 文件的调用链。

工作区格式检查、守护进程与导出库的 Clippy 检查、源码规范检查均通过。规范检查覆盖 66 个 Rust 文件。用户运行 `python3 scripts/build_all_demos.py --test` 后，人工审阅了全部 19 份生成的 PDF，审阅通过。本轮的审阅产物随重构提交。下文的性能数字与像素断言结果来自原语稳定性重构。

## 如何验收

先打开[四联图 PDF](../review/boundary_demo.pdf)。[示例源码](../crates/mathdraw-export/src/bin/boundary_demo.rs) 中四个场景相互独立，可以复制到自己的工程。文字通过项目已有的字体轮廓接口绘制，机器上的字体会影响字形。

| 案例 | 看图时检查什么 | 原稳定性重构时的检查 |
| --- | --- | --- |
| 交叉平面 | 两片沿黑色交线交换遮挡关系，白线在被遮挡的位置中断 | 另用正视红蓝平面验证两种输入顺序和两种透明度 |
| 循环遮挡 | 左下蓝压红，右下红压绿，顶部绿压蓝。三条带子在空间中没有接触 | PDF 和 SVG 各检查三个交叠处的颜色 |
| 圆柱斜切 | 沿 `0.45x + z = 0` 切开，橙色为剖面，两半分开显示 | 生成时断言两侧水密，另查剖面及两侧外壁颜色 |
| 维维安尼曲线 | 球面与偏心圆柱的交线经过奇点，前后段采用不同线型 | 示例向追踪器传入已知奇点并断言存在分支。另测盒面残差、框外锚点及 CAS 超时重试 |

```bash
cargo run --locked --release -p mathdraw-export --bin boundary_demo
```

命令写入 `review/boundary_demo.pdf`。另可运行 `target/release/boundary_demo /tmp/boundary.svg`。历史固定像素检查已经移除，现行流程使用几何断言、产物验证与人工审阅。

## 改动与诊断依据

以下模块路径以 [mathdraw-core/src](../crates/mathdraw-core/src) 为根。架构第 6.4 节记录了历史故障。本轮把重复的几何判断移入共享算法，保留与实际输出有关的控制项，例如 PDF 轮廓裁剪、微裙边、掠射角偏置和折痕角阈值。删除这些控制项会重新暴露白缝、深度冲突或错误的平滑法向。

### 画序、相机和可见性

- `scene/order.rs` 对不同网格先做屏幕包围盒和三维平面分离判断，再用分格索引查找投影三角形的真实重叠域。正交相机比较深度，透视相机比较倒数深度。在重叠域内深度次序发生交换时建立双向依赖。
- 通过 Tarjan 找强连通分量。单个网格直接入序，多网格循环才进入局部切分。深度相等的直线就是两平面交线的投影。对不透明遮挡做区域差，对半透明重叠按前方层数分组，重新三角化、插值顶点色并重建 Gouraud 轮廓。切分只影响本次二维输出，三维原网格与 GLB 几何保持原状。
- `visibility/camera.rs`、`scene/clip.rs` 和 `geometry/clip.rs` 共用近远面与重心插值。完整在视域内的场景网格直接借用，部分可见的三角形保留位置、法向、UV 和颜色。近远面上的点和线都可见。原先一个顶点出界会丢弃整片，近面 1、远面 10 的两个复现样例现在各产生两片。
- `visibility/hlr.rs` 的射线在近面停止。投影分格复用共享顶点，出界三角形补算裁剪。穿透收集按线段参数前进，覆盖一次穿过 12 层的情况。彩色线段保留原始三维参数，红蓝线穿越中点时两色均为 0.5，裁去前 1/3 后起点为红 2/3、蓝 1/3。
- `visibility/context.rs`、`visibility/silhouette.rs`、`primitives/markers.rs` 按需构建遮挡结构。深度标记直接做点查询，不再为每个点构造短线和 BVH。曲线使用投影分格，光滑轮廓与折痕复用同一批遮挡体。没有网格线或分面轮廓时跳过对应边表。
- `scene/order.rs` 的贴面遮挡查询复用重叠域深度判断。不同来源的球体能在贴花内部遮出孔。相同宿主标识仍用于排除自身。透视位图在 `mapping/raster_proj.rs` 按像素插值深度和 UV，保留独立 alpha。PDF 写软蒙版，SVG 内嵌带透明通道的 PNG。

### 切分、属性和参数域

- `geometry/clip.rs` 统一平面归一化、线段半空间求交和三角形重心裁剪。`operations/lightcut.rs` 对相切、共面和穿越分别处理，按两侧开边确定封盖边界。16 边柱在顶底面相切时保留 96 片主体、另一侧 0 片，单盖面积约 3.06147。中心切割将平面系数乘以 1e-10 后两侧仍各 62 片。回归还覆盖 1e-6 至 1e6 的网格缩放。
- LightCut 的平面容差按网格对角线得到的 `position_eps` 限制在其 0.0001 至 10 倍之间。焊接容差取用户值与有效平面容差的较大者，再受 `weld_eps` 上限约束。这能保留斜切时很短的合法边。用户设置超过上限时会被收紧。
- `operations/boolean.rs` 将焊接后每条无向边的关联面数限制为 2，整份面重复一次会被拒绝。Manifold 使用额外属性传递 RGB。两种切割都给两半写入对应宿主裁剪面。布尔运算仅在来源标识与裁剪面都一致时保留单个宿主，防止右操作数错误继承左侧参数域。
- `operations/project.rs` 对曲线求每段保留区间并在空段断链。贴花先裁剪三角形，再插值 UV。跨越剖面的母线会准确停在截面，完全被切掉的曲线和贴花不再出现在展开图。端点恰好落在截面、离开后重新进入也有独立测试。
- `geometry/types.rs`、`geometry/grid.rs` 让参数网格按需建立单元包围盒树。每个候选单元联立求解双线性坐标，并与四条边上的最近点比较残差。连续展开优先用上一单元给出距离上界，再查索引。倾斜和非平面单元、反向参数区间均有往返检查。普通构造使用独立的宿主标识，守护进程使用原语内容标识，变换后的宿主标识包含变换信息。
- `geometry/tolerance.rs` 统一按尺度换算误差。导入网格、折痕和投影边使用局部原点量化。`geometry/mesh_io.rs` 和 `primitives/solids.rs` 共享凹面投影三角化，保留 OBJ 面角索引对应的属性。U 形样例的三角形面积和从 11 恢复到 7。`geometry/mesh.rs` 按数值误差合并交点，间距 1e-5 的两层仍能区分。

### 求交、扫掠和服务端

- `operations/ssi.rs` 遵循架构第十二节的体素播种路线。先检查种子和奇点的范围及残差，追踪到包围盒边界时联立两条隐式方程和盒面约束。盒内 `x²+y²=1.21, z=0` 得到四段，最大方程残差由约 4.56e-4 降到 3.41e-13（目标 1e-9）。框外奇点 `(1.01,0,0)` 不再把分支拉出单位盒。
- [Core.hs](../haskell/src/MathDraw/Core.hs) 的 `curve3dNum` 严格计算数值导数。10 步得到 11 个切向量。`Sweep` 将导数交给 `primitives/sweep.rs` 的最小旋转标架，方向与采样行进方向对齐。缺失或退化时回退到弦方向。闭合路径首尾使用一致的切向。
- [守护进程](../crates/mathdraw-daemon/src) 在构造场景或复制原型前查询缓存，命中后更新使用状态与会话引用。实例直接写入最终网格。排版导出借用缓存面板。面板估算计入曲线、轮廓、贴图、透明通道和覆盖层。批量逐出完成后只扫描一次操作索引。超时降级的 SSI 结果不写缓存，后续请求可以重新获得奇点。
- Haskell 建连失败时关闭套接字，结束会话抛错时也执行关闭。守护进程在读到 EOF 时释放会话引用。示例脚本使用独立的临时套接字，显式路径已存在时拒绝启动。清理前检查套接字身份。手动启动守护进程遇到遗留路径时，请确认旧会话状态或选择新路径。
- [PDF 绘制实现](../crates/mathdraw-export/src/pdf/drawing.rs) 保留第十二节规定的默认 `PerSheetGroup`。显式选择 `WholeObjectGroup` 时将两侧着色资源和裁剪置于同一隔离组。半透明 Gouraud 球在两种模式下均有 2 个 Type 4 着色对象。

## PDF 人工审阅后的修复

- 交叉平面和循环遮挡中的异色细线来自局部切分后几乎共线的三角形。其面积很小，但防白缝描边仍有固定物理宽度。`scene/order.rs` 依据最长边所对应的高和屏幕空间容差过滤这些三角形。
- 圆柱斜切示例在 MuPDF 的某些缩放比例下会显示三角网格纹路。PDF 导出在启用防白缝描边的面片下绘制一张 Type 4 网格，每个三角形的三个顶点取相同面色。透明分组仍在组外合成 alpha。
- `phase39-tuning-demo` 为环面显式配置隐藏轮廓虚线，同时将圆锥不透明度由 0.95 调至 0.65，使被遮挡部分的虚线可以透出来。
- `luadraw-villarceau-demo` 中轴线的圆形线帽会延伸至不透明锥头轮廓内。`scene/cone_clip.rs` 根据投影边界和轮廓线宽生成局部裁剪区，PDF 和 SVG 在绘制可见线段时共用该裁剪区。三个轴的锥头轮廓和 x 轴附近从锥头后方通过的红色圆弧均已放大核对。

## 同机性能对照

在 x86_64 Linux、Rust 1.100.1 的 release 构建上，将[同一个基准文件](../crates/mathdraw-core/examples/primitive_bench.rs)分别链接到 `13c4e6a` 与初次完成原语层重构的内核。这组数据采集于 PDF 人工审阅修复之前。每项先预热一次，再取五次中位数。两版交替运行五轮，再对各轮中位数取中位数。耗时单位为毫秒。场景使用 200 × 200 pt 视口和 48 × 24 球网格，共 2208 片。除独立构建一项外，场景测试包含整个 `render_2d`。不含 RPC、排版和文件写入。

| 操作 | 基线 | 重构后 | 基线耗时 / 当前耗时 |
| --- | ---: | ---: | ---: |
| 单球 | 2.327 | 0.681 | 3.42 |
| 另加 100 条两点曲线 | 2.528 | 1.717 | 1.47 |
| 100 个标记，关闭深度 | 2.379 | 0.718 | 3.31 |
| 1 个标记，开启深度 | 3.082 | 0.951 | 3.24 |
| 10 个标记，开启深度 | 10.837 | 0.999 | 10.85 |
| 100 个标记，开启深度 | 84.228 | 0.962 | 87.56 |
| 独立构建 VisibilityContext | 0.838 | 0.633 | 1.32 |
| 1000 次反查，32 × 32 | 1.962 | 1.916 | 1.02 |
| 1000 次反查，64 × 64 | 8.346 | 1.960 | 4.26 |
| 1000 次反查，128 × 128 | 33.887 | 2.045 | 16.57 |

UV 表格测量预热后的独立反查，首次建树耗时未计入。32 × 32 的差异接近测量波动。大网格的改善来自包围盒剪枝。折叠、重叠严重的参数面仍可能访问大部分单元。索引构建使用中位数分割，空间开销随单元数线性增长。多网格画序仍需两两检查包围盒，密集循环可能产生大量切分片段。未测得守护进程高并发或完整出版任务的加速比。

另用 Valgrind DHAT 各运行一次完整基准进程，统计包含预热的全部操作。分配块数从 782,619 降至 36,660，累计分配从 1,640,164,948 字节降至 134,530,180 字节。峰值存活堆从 3,233,932 变成 3,233,948 字节，基本持平。这里没有测量进程 RSS。

固定三角形改用数组和切片，变长环、孔、邻接表、显隐分支仍使用嵌套容器。按 `rg -o` 统计 `crates` 内 Rust 源码，`Vec<Vec<` 出现次数由 58 降至 53，`Vec<Vec<DVec2>>` 两版均为 20 处、分布在 18 行。旧审阅把后者的匹配行数写成了出现次数。分配对照反映整轮重构的合计效果，不能据此单独推断替换容器的收益。

```bash
cargo run --release --locked -p mathdraw-core --example primitive_bench
valgrind --tool=dhat --dhat-out-file=/tmp/mathdraw.dhat target/release/examples/primitive_bench
```

可在单独的临时目录复测旧版，保持当前检出不变。需要本地 Git 中仍有该提交。

```bash
base=$(mktemp -d)
git archive 13c4e6a | tar -x -C "$base"
mkdir -p "$base/crates/mathdraw-core/examples"
cp crates/mathdraw-core/examples/primitive_bench.rs "$base/crates/mathdraw-core/examples/"
cargo run --release --locked --manifest-path "$base/Cargo.toml" -p mathdraw-core --example primitive_bench
```

## 原语稳定性重构的回归与项目规范

| 检查 | 截至 `f2f9ae6` 的结果 |
| --- | --- |
| Rust 工作区，全特性 | 53 项通过，基线为 35 项 |
| Haskell，GHC 9.6.7 | DualSpec 通过，覆盖导数、重复点、场景单位元和 UTF-8。SessionSpec 连续运行两个会话，检查平移、投影及不同原型的实例缓存 |
| 全量示例 | 3 个 Rust 和 16 个 Haskell 全部通过。独立目录使用自定义 socket 并验证输出已刷新，结束后清理该 socket |
| 产物结构 | 19 个 PDF 可由 pdfinfo 读取，14 个 SVG 的 XML 和根节点正确，2 个 GLB 的头、长度与 JSON 块通过检查 |
| 视觉验收 | 用户在最终修复后重新生成并审阅了全部 19 份 PDF。四联图的 PDF 和 SVG 此前各通过了 6 个像素断言。另用正视交叉平面 PDF 检查两种输入顺序，结果均为左蓝右红 |
| 代码质量 | 工作区 rustfmt、Clippy 全目标全特性并拒绝警告、git diff 空白检查、源码规范检查均通过 |

最终提交前，用户在工作区运行 `python3 scripts/build_all_demos.py --test` 和 `cargo clippy --workspace --all-targets -- -D warnings`，两项均通过。

关键回归可直接查看 [边界测试](../crates/mathdraw-core/tests/boundaries.rs)、[导出测试](../crates/mathdraw-export/tests/export_regression.rs)、[Haskell 单元测试](../haskell/test/DualSpec.hs) 和 [RPC 会话测试](../haskell/test/SessionSpec.hs)。HLR 穿透、扫掠、UV 断链、缓存逐出、CAS 失败重试和断连回收放在对应模块的单元测试里。超时测试使用受控延迟的独立 worker，验证首次超时、再次成功、第三次命中的顺序。

在仓库根目录运行以下命令。全量示例会刷新现有审阅文件。要保护已有 PDF，可在独立副本运行。已缓存依赖时可给 Cargo 命令添加 `--offline`。结构检查需要 `pdfinfo`。

```bash
cargo fmt --all -- --check
cargo fmt --manifest-path scripts/hygiene/Cargo.toml -- --check
python3 scripts/check_hygiene.py
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
python3 scripts/build_all_demos.py --test
git diff --check -- . ':(exclude)*.pdf'
```

规范脚本通过 Git 文件列表选择跟踪文件和未忽略的新源码，排除 Cabal 自动生成目录。独立的 [Rust 检查器](../scripts/hygiene/src/main.rs) 解析语法树，检查函数体跨度不超过 100 行，控制流嵌套不超过 3 层，连续 `else if` 视为同层。它不展开宏，也不解析 Haskell 控制流。注释检查只能发现非 ASCII 文本，英语表达仍需代码审阅。Rust 格式规则统一见 [rustfmt.toml](../rustfmt.toml)。检查器单独锁定依赖，运行时组件不需要它。

## 兼容性和交付范围

1. 除上文的 GLB 接口改名外，Haskell 原语调用签名保持不变。`Sweep` 消息新增可选的 `tangents`，旧请求缺省为空。导数现在会改变部分曲线端部或闭合处的截面方向。动态切换版本时建议同步重建客户端与守护进程。
2. 直接构造 Rust 枚举或结构体时，`HostKind::ParamGrid` 增加 `index: Default::default()`（不序列化），`WrappedRaster3D` 增加 `host_id`，无宿主可传 `None`。`ProjectedRaster2D` 需要与像素一一对应的 `alpha`，全不透明填 255。`ProjectedCurve2D` 增加 `visible_clip`，不需要局部裁剪时可传空向量。建议使用构造器。建立索引后若直接修改公开网格点或其维度，请同时重建宿主或重置索引。
3. 守护进程拒绝奇异变换及无效切割平面。Rust 的 `transform_affine` 保留退化几何并移除不可逆宿主。直接调用无错误返回值的 `cut_by_plane` 时，无效平面会返回原网格作为下半、上半为空。需要严格报错的调用方应先校验平面。
4. 运行时只需按用途构建守护进程、CAS worker 与 Haskell 库，外部工具需求见 [README](../README.md)。示例源码保留在仓库，边界示例可独立分发用于检查几何与导出。它不会验证 Haskell、Giac 或 TeX 安装。全套测试和性能基准适合发布前执行。

## 仍需注意的边界

- 当前局部切分解决不同网格的循环遮挡。同一网格内部仍按面片深度排序。自交透明壳、多个交叠的前后壁、共面重合、跨切分边界的网格线和轮廓仍需专项验证。独立的 `visibility/newell.rs::sort_newell_scc` 只返回索引，超过 600 片仍有深度回退，主场景走 `scene/order.rs`。
- 每条边恰有两面只能检查边关联数，不能证明无自交、顶点流形或全局朝向一致。Manifold 输出的网格顶点 UV 仍置零，单宿主反查依赖保留的参数域。多来源布尔没有统一 UV 图集。颜色不连续的重合顶点在焊接时可能只保留一个来源。
- SSI 依赖体素采样和局部迭代，极小闭环、纯相切或高阶奇点可能漏检。容差是方程残差阈值，不能直接当作空间距离误差。参数反查在折叠面上也可能存在多个有效解。
- 会话引用可暂时使缓存超出预算，内存估计不等于实际驻留内存。当前性能表不覆盖冷建索引、极密集循环、RPC 长时间压力或全部字体和 PDF 阅读器。

## 发布前的原语、安装与诊断

本轮实施基线为 [已批准的推进计划](PRIMITIVE_RELEASE_PLAN.md)（`eef30fd`）。保留上文原有测量及审阅记录。新接口仍属于 Phase 4 前的准备工作。

| 位置 | 改动与验证方法 |
| --- | --- |
| `mathdraw-cas-worker` | 子进程单独移除 DISPLAY。用带标识的返回值区分空解和解析失败，验证有限三元组、方程残差、梯度关系与去重。验证同一 Giac PID 完成连续四次求解。超时覆盖读写和握手，失败回收进程组。 |
| `dispatch/operations.rs` | 先解析两条方程、校验范围与容差，再提交规范表达式。只缓存首选后端成功结果，重连后按实际后端身份写入。外部适配器失效时先重试 Giac，再保留数值追踪。错误响应、错误 ID、截断、超时后重试见[协议测试](../crates/mathdraw-cas-worker/tests/adapter.rs)。 |
| `Expr`、SSI、Dual | 原先 Rust 小分母除法返回零，负数开方会被截到零。现在保留有限商，未定义值和无效梯度不能冒充奇点。测试区分驻点、极点、接近零的分母和光滑梯度。Haskell Dual 仍做前向数值微分，极点法向退化或不可导点的保护值不能当作符号导数证明。 |
| `mapping/formula.rs` 与 `MathDraw.Core` | 两个后端都用一次编译生成布局和资产，保留原 TeX 入口。Typst 使用透明 SVG，通过 usvg 提取字形与孔洞。矩阵、希腊字母、上下标、带孔字形、出错语法、同源跨后端隔离和同后端句柄复用有回归测试。 |
| `mathdraw` 与 daemon | 守护进程绑定前逐个验证后端，拒绝覆盖已有套接字。正常 SIGINT/SIGTERM 关闭当前连接并清理本服务创建的套接字。自检使用独立临时目录，两个实际 MessagePack 会话，离线编译模板并生成 PDF、SVG 和 GLB。工具和各检查阶段有超时，整体预算 150 秒。 |
| `scene/order.rs`、PDF 与 SVG | 修复 TeX 贴面示例中公式覆盖前景红棒的问题。正面矢量贴花按网格的实际深度分割，透明网格之前只绘制位于该层后方的轮廓。红棒保留 95% 不透明度。回归覆盖正交和透视下的局部交叠、多层透明面与不透明遮挡。 |
| 安装与脚本 | 版本化安装、校验清单、原子切换入口及按清单卸载。产物结构校验已合入 `build_all_demos.py --test`，只核验本轮实际运行的示例。发布包内保留最小模板，完整的 20 个示例放在源码仓库。 |

### 验收环境和复现

本机为 Arch Linux x86-64。运行时动态库包括 libc、libm、libgcc_s 和系统动态加载器。实际使用 GHC 9.6.7、Cabal 3.14.2.0、Giac 2.1.0、TeX Live 2026、dvisvgm 3.7、Typst 0.15.1。内嵌字体为 Liberation Sans 1.07.4，附带[对应上游版本](https://github.com/liberationfonts/liberation-1.7-fonts)的授权文本。清单来自本次 Cargo 锁文件，仍需在正式分发前核对目标平台与第三方再分发要求。

```bash
cargo fmt --all -- --check
python3 scripts/check_hygiene.py
cargo clippy --locked --workspace --all-targets -- -D warnings
python3 scripts/package_release.py
python3 scripts/test_release.py
python3 scripts/build_all_demos.py --test
```

前一轮打包演练在仓库外解压至本机临时目录，使用含空格的空安装前缀。默认严格检查通过 9 项，加入样例适配器后通过 10 项。验收脚本还检查已有服务共存、错误参数、颜色开关、缺失依赖、清单损坏、激活旧版本入口和卸载保护。回滚使用模拟的另一版本入口，尚无两个真实发布版本可供跨版本验证。测试复用了本机的系统工具和 Cabal 依赖，未覆盖全新操作系统安装。

2026-12-14，维护者运行 `python3 scripts/build_all_demos.py --test`，审阅全部 20 份 PDF 并确认通过。产物同时包含 15 份 SVG 和 2 份 GLB。维护者另运行 `cargo clippy --workspace --all-targets -- -D warnings` 和 Haskell 目录下的 `cabal test`，均通过。最终审阅包含半透明红棒前后的公式叠色和 LaTeX、Typst 混排示例。

本次提交的验收范围为源码、工作区测试和示例。打包演练记录对应修复前的构建，最终版本的打包流程留待后续验证。


## 旋转曲面、遮挡与 UV 展开

2026-12-14，基线 `a8934e3`。本节记录[推进手册](PRIMITIVE_VISIBILITY_PLAN.md)的实施结果。本轮在原有 20 份示例上新增 3 份。维护者已重新生成并逐份审阅全部 23 份 PDF，确认通过。

### 接口与迁移

按审阅决定，删除旧 Haskell 入口和对应的旧 RPC。Haskell 会话先发送 `RequireProtocol`，要求版本 1。请同步构建客户端和 daemon，重启旧的常驻进程。三维图、两种展开和示例的调用方式见[原语手册](PRIMITIVES.md)。

| 基线调用 | 本轮调用 |
| --- | --- |
| `renderViewport vp scene`，`render2d (w,h) scene` | `renderWith defaultRenderOptions vp scene`，宽高由 `viewport w h` 构造 |
| `wrapOnto` 单环、`wrapOntoAsset` 资产 | `wrapWith host rect defaultWrap style (WrapPolygon ps color)` 或 `wrapWith host rect defaultWrap style (WrapAsset asset)` |
| `WrappedPoly3D` | `Wrapped3D`，通过 `wrappedNode` 加入场景 |
| `unwrapUV`、`unwrapUVCurves`、`unwrapUVWithPolys` | `unwrapUVItems host vp [UVDecal ink, UVCurve curve]`，按列表顺序叠放 |
| 从三维图提取指定视角的贡献 | `unwrapVisibleUV host vp (UVView opts cameraViewport scene) items` |

RPC 使用 `RenderWith`、`WrapWith` 和 `UnwrapItems`。daemon 先解析和固定输入再查缓存。贴面键包含几何、资产和样式，普通展开键包含宿主、有序目标和输出尺寸。按视角展开另含观察场景、相机、观察尺寸和线条策略。场景中的贴花按提交顺序存放，缓存计入嵌套分组、来源 UV 与裁剪域，共享图像按缓冲区去重。

### 锥面与极点

[旋转曲面](../crates/mathdraw-core/src/geometry/rotation.rs)区分环向参数、母线方向与真实边界。共享单元三角化按边长尺度剔除退化面。焊接后同时检查每条边的邻面数和每个顶点的连通扇，避免把只在锥尖相接的两个实体判成流形。自动折痕保留底缘、母线折角和真实切口，极点单个角的法向差异不触发整条棱线。显式网格仍可汇聚到顶点。

| 构造 | 诊断及处理 |
| --- | --- |
| `cone` | 默认精确尖顶。`coneWithApexEps` 用同一个有效半径生成侧壁、宿主和封盖。锥体箭头共用构造器 |
| `revolve` | 端点上轴形成扇形，负角修正绕序。连续轴上点与内部触轴返回错误。完整旋转和母线闭合分别处理 |
| `loft` | 复现了收缩截面法向全指向 +Z、低采样误画放射线。闭合放样允许首尾单点或重复点，按相邻环的切向计算各扇区极限法向。开放截面和内部截面不接受点退化 |
| `sweep` | 圆脊线扫过斜线可以生成锥面。原来 8 段生成 16 个面，轴上端点因浮点误差略有分离。现在同步对齐网格和宿主，8 段只保留 8 个侧面。该路径的圆周参数是 V，放样和旋转体为 U |
| `extrude` | 沿 +Z 保持截面，无法产生收缩锥顶。方柱应保留纵向棱线，单独验证其封盖与闭合性 |

[几何回归](../crates/mathdraw-core/tests/boundaries.rs)对同一底半径 1、高 2 的开放锥面比较四种构造。圆周 8、24、48、96 段分别配合 5°、32° 折角，自动放射棱线均为零。另测倒锥、微截顶、圆台、方锥、投影、Manifold 切割与求交、点接触、负角和不同尺度。本轮通过等角、共面、等半径且至少 8 段的样本识别圆环。等角圆环与规则多边形的数据可能完全相同，刻意制作硬棱锥请用 `polyhedron`。任意非均匀离散轮廓仍由折角决定。

### 遮挡、贴面和展开

- `visibility` 按填充 alpha 分为 0、中间值和 1。曲线默认 `HiddenLine`，外部轮廓默认 `OpaqueOnly`，改变隐藏线颜色和有无不会切换候选集。平滑与分面轮廓共用折角和可见性判断。轴杆保留按锥头尺寸退让，`scene/stroke.rs` 在实际接触处按笔宽、圆帽和遮挡边缘处理裁剪。
- `scene/order.rs` 在抗锯齿裙边生成前建立覆盖索引，结合来源网格、面片和周期参数单元判断宿主局部。正交比较线性视深，透视比较倒深度。同宿主其他区域仍会参与遮挡。只分割存在局部覆盖的区域。投影缓存按网格顶点建立，避免相邻面重复计算。
- `scene/decal.rs` 保留正背、抬升前的宿主裁剪和素材 UV。整张资产先合成再施加组不透明度。`wrapTint` 的 alpha 是附加倍率。位图按预乘 alpha 采样，多层像素按深度合成。PDF 和 SVG 消费同一有序内容，复用图像并保留透明组，GLB 不烘入相机可见性。
- `operations/unwrap.rs` 将普通展开与按视角展开分开。前者保留原图分辨率、曲线逐点色和背面区域，后者在轮廓溶解前沿来源三角形回映，按透射率分组，避免对重叠选中项重复衰减。两层各 0.5 的玻璃使组贡献为 0.25。三维视图由前景自然混合，不提前乘透射率。
- `Phase35WrapDemo` 的环面经线沿法向抬高 0.015。内圈相邻网格面出现等距投影，原判断误报 `AMBIGUOUS_UV`。[网格反求](../crates/mathdraw-core/src/geometry/grid.rs)现复用最近点搜索的原始误差，仅在抬高点出现局部等距候选时，分别沿插值法向反求。两侧必须收敛到同一个局部 UV。缺省法向在周期端点使用跨缝中心差分。回归覆盖示例的三条经线、三条纬线及两条波浪线，同时验证极点、折叠面及其抬高曲线仍报错。
- [可见性回归](../crates/mathdraw-core/tests/visibility.rs)覆盖零、非零、接近 1 和完全不透明的前景、正交和透视、双周期环面、贴花顺序、透射率与错误路径。[导出回归](../crates/mathdraw-export/tests/export_regression.rs)在内存检查透明组、相机无关的 GLB、遮挡、图像和蒙版。

### PDF 首轮审阅与修正

| 复现场景 | 原因与处理 |
| --- | --- |
| `luadraw_villarceau.pdf` 的轴箭头、`revolution_edges.pdf` 的锥顶 | 同一极点有多个极限法向，单个三角形内插值求零点可在母线中途结束。对沿母线法向恒定的环形参数网格，改用相邻面朝向发生变化的实际边提取轮廓，保持 Gouraud 填充。正交和透视测试验证四种构造及三个轴向的箭头各有两条轮廓到达尖顶。 |
| `phase1_demo.pdf` 和 `phase2_demo.pdf` 中的红色交线 | 消隐射线跳过了局部支撑面，分层查询却将其当成前景。反复切层使短路径的虚线相位反复归零，圆端帽互相覆盖。现在两次判断使用相同的射线起点，按投影弧长保留跨层相位。导出回归覆盖两块玻璃、返回原层与逐点色，检查 PDF 和 SVG 的实际虚线偏移。前景层数或颜色变化仍会改变线条颜色。 |
| `phase3_tex_wrap_demo.pdf` 的红棒 | 原示例不透明度为 0.95，圆柱轮廓仍能透出。更深处的黄色虚线还会受到圆柱前壁衰减。此处改用完全不透明的红棒展示彻底遮挡，保留独立的透明玻璃示例及内核透明度规则。 |
| `phase39_tuning_demo.pdf` 的环面 | 首个面板显式使用 `outlineVisibility = HiddenLine`，金色圆锥保持 0.65 不透明度。隔着圆锥观察到的环面轮廓改用虚线。其他面板沿用默认策略。 |
| 方柱与跨缝展开 | `extrude` 保持截面，边长 2 的正方形拉伸 2 得到正方体。`unwrap_visibility.pdf` 在整个圆柱参数域展开以 π 为中心、宽度 2.64 弧度的贴面。两端相接，中间约 58% 的周向范围没有图案。 |

通过 Poppler 放大核对上述箭头、锥顶、交线、红棒与环面。下文另记逐点变色曲线的修正与最终验收。

### 逐点变色曲线的透明度复核

`phase39_colorfunction_demo.pdf` 的球面螺旋线在每条短划内出现深色圆斑。首轮修正保留了虚线相位，但相邻采样段的圆头仍各自以 0.5 不透明度绘制，两段重叠时局部不透明度升至 0.75。现在三维投影和 UV 展开共用曲线绘制入口。同一曲线在同一绘制层内先合成逐段 RGB，再由 PDF 隔离透明组或 SVG 分组施加一次描边不透明度。不同前景的透射率和曲线自身的色带渐变保持不变。

[导出回归](../crates/mathdraw-export/tests/export_regression.rs) 中的 `translucent_color_samples_share_one_stroke_opacity` 用两个相邻采样段组成同一短划，检查 PDF 内容流与 SVG 分组，保证 0.5 不透明度只作用一次。

### 性能与验收记录

以下数据测于 PDF 首轮审阅修正前。在同机 release 模式下交替运行基线和本轮的 [primitive_bench](../crates/mathdraw-core/examples/primitive_bench.rs)。每项先预热再取 5 次中位数，表中为 5 轮的中位数，耗时单位为毫秒。使用 200 × 200 pt 视口、48 × 24 球面网格。`--base-only` 跳过新增映射负载。内核计时不含 RPC 和文件导出。

| 工作负载 | 基线 | 本轮 |
| --- | ---: | ---: |
| 单独建立可见性上下文 | 0.626 | 0.617 |
| 2208 片，无贴面 | 0.762 | 0.590 |
| 100 条曲线 | 1.771 | 1.509 |
| 100 个标记，关闭测深 | 0.735 | 0.626 |
| 100 个标记，开启测深 | 1.063 | 0.925 |
| 1000 次逆映射，32 / 64 / 128 格 | 1.880 / 1.939 / 2.154 | 1.857 / 1.945 / 2.034 |
| 基础负载进程峰值 RSS 中位数，KiB | 6520 | 7740 |

中间版本因保留来源信息，基础渲染一度慢于基线。改为记录来源面索引、按需提取 UV 单元，并复用共享顶点投影后，基础渲染和测深标记耗时下降。进程峰值 RSS 仍增加约 1.2 MiB，包含可执行文件和运行库，无法据此直接推断堆分配量。

新功能单列测量。多色 SVG 贴合及首次绘制 16.910 ms，复用贴合结果绘制 16.279 ms。Typst 矩阵公式绘制 12.541 ms（不含排版），三张 PNG 为 24.073 ms。两块错位透明板加 SVG 和 PNG 为 25.506 ms，普通展开 3.587 ms，按视角展开 28.271 ms。完整负载峰值 RSS 中位数 21128 KiB。首次实现按视角展开约 225 ms，去除耳切前的冗余边界细分、复用中点、跳过整片在视口内的裁剪后显著降低。

在临时源码副本中对空间索引返回的候选和合并前的覆盖多边形分别计数。混合场景单次渲染有 2212 个投影面，累计 177849 次候选面比较（同一面可被不同来源三角形命中），得到 943 个有效覆盖片段，最终输出 4 个绘制项，两个图像裁剪区共用一份 RGB 缓冲。计数构建与计时构建分开。双裁剪区导出测试得到 3250 字节 PDF 和 4675 字节 SVG，分别包含一份 RGB 图和一份软蒙版、一个内嵌 PNG。文件大小只描述该测试样本。

本地调试版 daemon 联调以圆柱上的 SVG 和 PNG 为目标，Unix socket 往返含序列化。普通展开首次 77.61 ms，重复 11 次中位数 0.075 ms。按视角展开首次 287.85 ms，重复请求中位数 0.469 ms。已核对协议不匹配、缺失实例、重复实例、相机变化、视口变化和缓存命中。调试版数据不与 release 内核耗时直接比较。

- 通过 `cargo fmt --all -- --check`、`cargo test --workspace --offline`（90 项）、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`python3 scripts/check_hygiene.py` 及 `git diff --check`。
- 通过 Cabal 离线构建、`cabal test --offline`、[SessionSpec](../haskell/test/SessionSpec.hs) 和临时真实 daemon 联调。
- `python3 scripts/build_all_demos.py --test` 全部 28 项任务通过。3 个 Rust 示例和 20 个 Haskell 示例合计生成 23 份单页 PDF、18 份 SVG 和 2 份 GLB。PDF 均通过 `pdfinfo` 可读性检查。Git 按二进制处理 `review/*.pdf`，避免把压缩流或交叉引用表当作文本检查行尾空格。
- 2026-12-14，维护者在上述修正完成后清空 `review/`，再次运行 `python3 scripts/build_all_demos.py --test`。全部 23 份 PDF 人工审阅通过，包括[逐点变色曲线](../review/phase39_colorfunction_demo.pdf)及新增的[锥面构造](../review/revolution_edges.pdf)、[贴花遮挡](../review/decal_visibility.pdf)和[两种 UV 展开](../review/unwrap_visibility.pdf)。SVG 和 GLB 计入产物检查，未纳入此次 PDF 视觉验收。

### 适用范围

导入仅保留 `Asset2D` 能表达的信息，复杂滤镜、蒙版或嵌套透明组可能简化。深度标记按锚点判断，屏幕标签置顶。曲线使用采样点逆映射，极点或检测到多解时返回 `AMBIGUOUS_UV`，建议保留原始贴面的 UV。按视角展开面向可追溯的曲线与贴花，外部遮挡来自三维表面。闭合透明实体仍受所选透明分组语义限制。本次视觉验收覆盖仓库示例，不保证所有阅读器在任意缩放下的抗锯齿结果相同。
