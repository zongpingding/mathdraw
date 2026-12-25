# MathDraw 示意图实战指南

> English version: [`COOKBOOK.md`](COOKBOOK.md)

面向使用 `MathDraw.Plain` 绘制数学示意图、教材插图与带标注三维图形的常用范式与避坑技巧。

## 1. 示意图与教材插图（正交布局相机）

绘制需要保持平行线与比例不畸变的出版示意图时，用 `withOrtho` 将相机切换为正交投影：

```haskell
let cam = defaultCamera
      { camEye    = (8.0, -10.0, 5.5)
      , camTarget = (0.0, 0.0, 0.0)
      } |> withOrtho 4.2
    view = defaultView |> withCamera cam
```

- `CameraSpec` 为右手坐标系（默认 `+Z` 朝上；视线与 Z 轴近似共线时自动回退至 `+Y`）。
- 绘制“透视投影原理图”这类画中画场景时，让**外层布局相机**保持正交，而用 Haskell 向量代数（`vAdd`、`vSub`、`vDot`、`vScale`）解析计算射线与投影平面的交点。
- 若需把三维锚点精确换算到二维画布坐标（配合 `Overlay2DLayer` 绘制二维图例或辅助框），直接调用 `projectPoint cam viewport pt3`。

## 2. 标注对齐（`Label3D` 左下角锚点与 LaTeX `graphicx`）

`Label3D` 将二维资源的**左下角 `(0, 0)`** 对齐至 `project(labelAnchor) + labelOffsetPt`（PostScript `pt` 坐标，`+X` 向右、`+Y` 向上）。若希望以资源中心对齐锚点，可写一个 4 行辅助函数：

```haskell
labelCentered :: Pt3 -> Pt2 -> Double -> Color -> Asset2D -> Scene3D
labelCentered anchor (dx, dy) heightPt col asset =
  let (aw, ah) = assetSizePt asset
      w = heightPt * aw / max 1.0e-6 ah
  in labelNode (Label3D anchor (dx - 0.5 * w, dy - 0.5 * heightPt) asset w heightPt (Just col))
```

- `assetFormula FormulaLaTeX` 直接编译原始 LaTeX 正文，已预加载 `amsmath`、`amssymb`、`graphicx`，**不会**自动包裹 `$...$`：
  - 纯数学：`assetFormula FormulaLaTeX "$\\varphi$"`
  - 旋转混排标注：`assetFormula FormulaLaTeX "\\rotatebox{32}{$d$ = distance}"`
- `assetFormula FormulaTypst` 同理直接接受原始 Typst 标记（`"$alpha + beta$"`、`"#rotate(32deg)[$d$ = distance]"`）。

## 3. 箭头与双向尺寸线

- `CurveMarker.markerPos` 为沿折线的**归一化弧长比例**，范围 `[0.0, 1.0]`。
- `ArrowMarker` 默认二维 `Asset2D` 在数学 Y-up 坐标系下朝向 **`+X`**（例如 `assetPath` 尖端在 `(1, 0)`、尾翼在 `(0, ±0.4)`）。
- `ConeMarker3D` 在曲线上放置真实三维圆锥，底面中心落于曲线上并沿三维切向指向（在起点 `markerPos = 0.0` 处会自动反向并裁剪箭杆）。
- 绘制双向尺寸箭头时，直接使用 `doubleArrowCurve`：

```haskell
let dimLine = doubleArrowCurve (strokeSolid ink 0.7) Nothing arrowMk [pA, pB]
```

### 锐角三角形与尺寸线

闭合多边形用 `ClosePath`。对开放尺寸线，平帽能让墨迹在切向上止于指定端点。下例的 20 用于约 6° 的锐角。完整尖端距数学顶点为半线宽乘以斜接比例，若担心相邻标注被遮住，降低上限或用 `JoinBevel`。见[极限压测源码](../examples/plain/stress/StrokeExtremesDemo.hs)。

```haskell
geometryPen :: StrokeStyle
geometryPen = (strokeSolid black 1.35)
  { strokeLineJoin = JoinMiter
  , strokeLineCap = CapButt
  , strokeMiterLimit = 20
  }
```

## 4. 任意斜平面与多面体绕序排查

- **任意斜平面**：给定平面上一点 `p` 与法向量 `n`，直接调用 `planeFromPointNormal p n` 即可得到 `Plane3D`（无需手动拼四元组）。若要在场景中画出该平面的有限矩形区域，取与 `n` 正交的两个单位基向量 `u, v`，用 `meshPolyhedron` 或 `sampleSurfaceNum` 构造即可。
- **CCW 朝外绕序**：`meshPolyhedron vertices faces` 使用 0 起始索引并要求右手定则下逆时针（CCW）朝外。调试时若怀疑某个面法向反了，可临时给材质加上 `withBackColor (Just (rgb 0.90 0.25 0.25))`——背面会立刻高亮成红色，一眼即可定位。

## 5. 自动取景与多帧统一相机（`fitView` / `fitViewFrames`）

无需反复试凑 `camEye`、`camTarget` 或 `camOrthoHalfHeight`，只需先选定观察方向与投影模式（正交或透视），再调用 `fitView` 按物理留白自动贴边居中：

```haskell
let vp = Viewport (mm 90) (mm 65)
view <- fitView (pt 12) vp (defaultView |> withCamera myCam) scene
panel <- renderScene view vp scene
```

- 绘制旋转序列或多帧动画时，将所有帧列表传给 `fitViewFrames (pt 12) vp baseView frames`，即可计算全局统一的固定相机，避免帧间缩放抖动。

- 多帧共用网格和素材时，先调用一次 `prepareScene`。用 `fitViewPreparedFrames` 求统一相机，再对每一帧在 `withScope ReleaseAll` 内调用 `renderPreparedFrame` 和 `shipoutSvg`。

十二面体样例把 70 帧矢量图封进同一个 SVG，以 20 fps 循环播放。静态查看时首帧可见。运行 `python3 -B scripts/render_stress.py --figure 10 --format svg` 可复现。[打开 SVG](../assets/animations/dodecahedron-unfolding.svg) · [样例源码](../examples/plain/stress/DodecaNetDemo.hs)

## 6. 标量场等值区、字形布尔镂空、热图遮罩与三维拉伸

```haskell
let spec = Field2Spec 160 160 (-2.2, -2.2) (2.2, 2.2)
regField <- regionFromScalarFn spec 0.0 (\x y -> min (abs (sqrt (x*x + y*y) - 1.35) - 0.42) (sqrt (x*x + y*y) - 0.45))
glyph    <- assetText (defaultTextSpec { textSizePt = 32.0 }) black "M"
regGlyph <- regionFromAsset 0.55 glyph
regFinal <- regionBool RegionDifference regField regGlyph
comps    <- regionComponents regFinal
-- 二维用 clipByRegion 裁剪 assetPixels 热图并用 paintRegion 描边，三维直接 meshExtrude 拉伸：
solid    <- meshExtrude (defaultExtrude { extrudeHeight = 0.65 }) regFinal
```

### 文字和出版

`MathDraw.Plain` 中的 `assetText (defaultTextSpec { textSizePt = 12 }) black "AV"` 只向外层交接资产。相同文字需要度量、轮廓或多种颜色时，直接复用 `shapeText` 的结果。按自然尺寸贴印时，将墨迹框左下角偏移加到基线。默认字号 10 bp，采用标准字偶距和连字，缺字会报错。空格会改变前进量。多行按基线分开排版，见[多行布局测试](../haskell/test/TextSpec.hs)。

`pdf "plot.pdf" panel` 采用首选嵌入模式，丢弃成功报告。需要核对嵌入和映射时，用 `report <- shipoutPdf "plot.pdf" (PdfSpec PdfRequireEmbedded Nothing) panel`。详见[原语手册](PRIMITIVES.zh-CN.md#单段文字与-pdf-策略)。

## 7. 三维光滑曲面、等高线分带与图例球体调优

使用 `meshParamSurface` 配合水平面 `meshSplit` 绘制分带三维函数曲面时，有三个细节能直接避开常见视觉瑕疵（参见 [SurfacePlot3DDemo.hs](../examples/plain/haskell/SurfacePlot3DDemo.hs)）：

- **光滑曲面关闭硬折痕**：`defaultMaterial` 默认 `matCreaseAngleDeg = 42.0`（面向多面体）。对于光滑解析曲面的陡峰或鞍点，相邻 UV 面片夹角可能超过 42° 而被误判为粗黑折痕；应显式设置 `matCreaseAngleDeg = 180.0`，并配合 `withBackColor (Just col)` 使背面与正面色带一致。
- **分带切片后的轮廓线偏置**：`meshSplit` 将曲面切分为多个等高线子网格后，峰顶/谷底小块子网格的包围盒变小，容易引发光滑轮廓线自遮挡断裂；在 `ViewSpec` 中设置 `withTuning (Just (defaultTuning { tunSilSmoothNormBias = 0.012, tunSilSmoothViewBias = 0.004 }))` 即可消除。
- **边框线上 3D 图例球的透视截断**：在竖直边框 `(x, y, z)` 上居中放置高光 3D 球体时，若相机俯角 $\theta > 0$，竖直边框从球体下轮廓后方穿出的实际高度是 $z_c - R\sec\theta$ 而非 $z_c - R$。将每段边框上端点按 `zc - sphereR * secTheta - 0.008` 截断（并让背景板网格线避开该重合边框），可彻底消除球体下方因 HLR `W*` 遮挡裁剪产生的细台阶。
