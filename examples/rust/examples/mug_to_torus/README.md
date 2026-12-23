# 马克杯与圆环面

从仓库根目录运行

```sh
cargo run --locked --release -p mathdraw-examples --example mug_to_torus
```

打开 `review/mug-to-torus/mug.html` 即可离线播放。默认 20 秒、60 fps，拖动进度条可定位，滚轮可缩放。相同目录下的 `mug.mdva` 是独立帧流，六张 SVG 以秒数命名。命令末尾加 `-- 3` 可快速生成低帧率预览，会覆盖同名产物。

- `surface.rs` 用同一张闭合网格描述杯腔、杯沿、杯底和杯把。两个连接环共用顶点。先用三轮 Catmull–Clark 细分圆滑接合处，再让杯底升起、杯腔收拢，最后按调和坐标展开为圆环面。
- 两组线沿原四边形网格的局部 U、V 方向延伸，始终跟随同一块曲面。圆环上的线距保留形变造成的疏密变化。镜头小幅往返，便于观察杯把的孔。
- `drawing.rs` 在示例内完成正交投影、隐藏线裁剪和分层色带绘制，`fit.rs` 提供折线与三次贝塞尔混合拟合。`main.rs` 将矢量路径交给 MathDraw 的 `Overlay2DLayer`、`MdvaFileWriter` 和 `write_self_contained_html`，无需视频编码器。

运行 `cargo test --locked --release -p mathdraw-examples --example mug_to_torus` 可检查边的配对、欧拉示性数及形变采样中的局部面片朝向。该检查不证明任意两片曲面全程无自交。

默认循环共 1200 帧。该示例使用 18 层高光加密的感知色带（`0.50 pt` 混合拟合，过滤 `< 0.5 pt²` 退化微环）、8 层精确 4 段三次贝塞尔阴影椭圆，将可见网格线与轮廓线拼接为连续折线（轮廓按 `0.25 pt` 桥接微缝）后进行选择性三次贝塞尔拟合（网格 `0.30 pt`、轮廓 `0.24 pt`），并将 `I32PlanarDelta` 坐标量化精度设为 `2.0`（`0.5 pt`）。与 [Haskell 三维场景版](../../../plain/haskell/mug_to_torus/README.md)比较时，请区分画面表达和文件编码的影响。详见 [架构手册](../../../../docs/ARCHITECTURE.md#纯矢量二进制动画格式-mdva-的设计理由与编码策略)。
