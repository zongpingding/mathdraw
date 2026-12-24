# Plain / Core 符号速查 · Symbol index

日常绘图可直接 `import MathDraw.Plain`。它重导出 Core，同时提供下表中的辅助函数。**表中符号由 `MathDraw.Plain` 提供，不属于 `MathDraw.Core`。** Core 类型与原语见[中文原语手册](PRIMITIVES.zh-CN.md)和 [Core reference](PRIMITIVES.md)。

For everyday drawing, import `MathDraw.Plain`. It re-exports Core and defines the helpers below.

| 符号 · Symbol | 签名 · Signature | 用途 · Purpose |
| --- | --- | --- |
| `runMathDrawDefault` | `Draw a -> IO (Either DrawError a)` | 用环境变量 `MATHDRAW_SOCKET` 或默认套接字运行。Run a session with the configured socket. |
| `overlayNode` | `Overlay2DLayer -> Scene3D` | 把独立叠层装入场景。Wrap a layer in a scene. |
| `rgb` | `Double -> Double -> Double -> Color` | 由 RGB 分量构造不透明颜色。Construct an opaque color. |
| `withAlpha` | `Double -> Color -> Color` | 设置透明度。Set alpha. |
| `strokeSolid` | `Color -> Double -> StrokeStyle` | 创建指定颜色和宽度的实线，宽度用 PostScript 点。Create a solid stroke of the given color and width in bp. |
| `black`, `white` | `Color` | 不透明的黑色和白色。Opaque black and white. |
| `defaultView` | `ViewSpec` | 默认相机、光照及渲染配置。Default camera, lighting and rendering. |
| `defaultTuning` | `TuningSpec` | 用于记录更新的默认调优参数。Default tuning values for record updates. |
| `defaultMaterial` | `MaterialSpec` | 默认网格材质。Default mesh material. |
| `defaultTextSpec` | `TextSpec` | `assetText` 的默认排版设置。Default layout options for `assetText`. |
| `assetText` | `TextSpec -> Color -> String -> Draw Asset2D` | 单段文字。Single run. |
| `defaultPdfSpec` | `PdfSpec` | `PdfSpec PdfPreferEmbedded Nothing` |
| `pdf` | `FilePath -> Box2D -> Draw ()` | 忽略成功报告。Discard the success report. |
| `hcatSep` | `Double -> [Box2D] -> Box2D` | 按指定间距横排布局盒。Lay out boxes horizontally with a gap in bp. |
| `meshNode` | `Mesh3D -> MaterialSpec -> SilhouetteSpec -> Scene3D` | 生成含单个网格节点的场景。Build a scene containing one mesh node. |
| `noSilhouette` | `SilhouetteSpec` | 同时关闭可见和隐藏轮廓。Disable both visible and hidden outlines. |
| `defaultRevolve` | `RevolveSpec` | 默认旋转选项（`revolveClampFull = True`, `revolveClosedV = False`, `revolveCapEnds = False`）。Default revolve options. |
| `extrudeAsset` | `ExtrudeSpec -> Double -> Asset2D -> Draw Mesh3D` | 组合 `regionFromAsset` 与 `meshExtrude` 拉伸矢量资产。Extrude a vector asset via `regionFromAsset` and `meshExtrude`. |

`StrokeStyle`、`LineJoin`、`LineCap` 由 Core 定义，Plain 重新导出。Plain 的 `strokeSolid` 默认使用 `JoinRound`、`CapRound` 和上限 4。Core defines the pen records and enums. Plain re-exports them and supplies the defaults. [中文用法](PLAIN.zh-CN.md#25-画笔轮廓与场景节点构造器) · [English](PLAIN.md#25-strokes-silhouettes--scene-node-builders)

**`meshNode` 返回 `Scene3D`。** `MeshNode` 是 Core 导出的记录构造器。直接构造记录时，用 `MeshNode mesh transform material silhouette`，再放入场景的 `sceneMeshes` 字段。

`Overlay2DLayer` 自身没有 `Monoid` 实例。用 `mconcat (map overlayNode layers)` 合成 `Scene3D`，场景保留列表顺序和每层独立的裁剪域。Core 中可直接设置 `sceneOverlays2d = layers`。

`meshNode` returns a `Scene3D`. Construct a `MeshNode` record directly when populating `sceneMeshes` yourself. `Overlay2DLayer` has no `Monoid` instance. Compose layers through `overlayNode` or assign the ordered list to `sceneOverlays2d`. See the Plain reference for raster and vector paint order.

[Plain 中英文手册](PLAIN.zh-CN.md) · [Plain reference](PLAIN.md) · [Quickstart](QUICKSTART.md) · [快速入门](QUICKSTART.zh-CN.md)
