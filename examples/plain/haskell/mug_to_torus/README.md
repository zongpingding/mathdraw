# 马克杯与圆环面 · Haskell 三维场景

默认输出 60 fps × 10 秒的完整往返动画，共 600 帧。画布为 960 × 720 pt。与 [Rust 路径版](../../../rust/examples/mug_to_torus/README.md)共用形变思路，着色与消隐交给 MathDraw 三维渲染器。

- [MugSurface.hs](MugSurface.hs) 用共享顶点连接杯把和杯壁，求解调和坐标，做两轮 Catmull–Clark 细分。杯底升起、杯腔收拢、曲面展开为圆环，UV 线随同一网格移动。
- [MugToTorus.hs](MugToTorus.hs) 用 `meshPolyhedron (PolyhedronSpec (Just 100))` 生成平滑角点法线，并用 `meshNode`、`poly3d` 和 `renderScene` 生成 Gouraud 着色的帧。仅会话和封装使用 [Lab Runner](../../../../lab/src/MathDraw/Lab/Runner.hs) 的 `runAnimHtml`，内部调用 `shipoutMdva` 和 `mathdraw wrap-html`。

## 构建

从仓库根目录执行。此长动画单独构建，使用 Lab 自己的 Cabal 工程，不加入普通示例的全量渲染。

```sh
cargo build --release --locked --bin mathdraw --bin mathdraw-daemon
mkdir -p target/mug-haskell-example
(
  cd lab &&
  cabal build lib:mathdraw-lab &&
  cabal exec -- ghc -O2 -Wall -Werror -XHaskell2010 \
    -package mathdraw -package mathdraw-lab -package array -package containers \
    -i../examples/plain/haskell/mug_to_torus -outputdir ../target/mug-haskell-example \
    ../examples/plain/haskell/mug_to_torus/MugToTorus.hs -o ../target/mug-haskell-example/mug
)
```

## 导出

在仓库根目录运行 `target/release/mathdraw daemon`。在另一个终端从同一目录执行以下命令。如果自定义了 `MATHDRAW_SOCKET`，两个终端使用相同的值。

```sh
export MATHDRAW_BIN="$PWD/target/release/mathdraw"
target/mug-haskell-example/mug
```

每次运行生成同名的 `.mdva` 和自包含 `.html` 文件，已有同名产物会被覆盖。

| 命令参数 | 帧率 × 时长 | 帧数 | 输出路径（省略扩展名） |
| --- | --- | ---: | --- |
| 无参数 | 60 fps × 10 s | 600 | `review/mdva-mug-60fps/mug` |
| `full` | 60 fps × 20 s | 1200 | `review/mug-haskell/full` |
| `compact` | 30 fps × 10 s | 300 | `review/mug-haskell/compact` |
| `sample` | 1 fps × 20 s | 20 | `review/mug-haskell/sample` |

各档都按 `t = k / 帧数` 取样，末尾不重复首帧。默认档直接计算 `full` 的第 0、2、…、1198 帧，保留 60 fps，同一个循环用时减半。导出器会比较混合角点色、区域边界和折线坐标表，无需调整场景。用同版 `mathdraw wrap-html` 封装新的帧流。详见[体积与像素对照](../../../../perf/vector-animation/P0.md)和 [MDVA 优化方案](../../../../docs/MDVA_HASKELL_OPTIMIZATION_PLAN.md)。
