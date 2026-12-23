# 马克杯与圆环面 · Haskell 三维场景

默认输出 60 fps × 10 秒的完整往返动画，共 600 帧。画布为 960 × 720 pt（含边距 988 × 748 pt）。与 [Rust 路径版](../../../rust/examples/mug_to_torus/README.md)共用形变思路，着色与消隐交给 MathDraw 三维渲染器。

- [MugSurface.hs](MugSurface.hs) 用共享顶点连接杯把和杯壁，求解调和坐标，做两轮 Catmull–Clark 细分。杯底升起、杯腔收拢、曲面展开为圆环，UV 线随同一网格移动。
- [MugToTorus.hs](MugToTorus.hs) 先用 `meshPolyhedron` 构建基础拓扑网格，逐帧通过 `meshUpdateVertices` 复用拓扑并更新顶点坐标与颜色，结合 `runAnimHtmlParWith` 多核并行驱动 `meshNode`、`poly3d` 与 `renderScene` 生成三维精确消隐帧；在默认/分层 RDO 模式下，通过 `transformBox transformCompact` 将三维 `TriBatch` 转为 16 级等照度色带并对 UV 网格线做 RDO 曲线拟合，再用 `stackBoxes` 与地面投影层合成，并配合 `animSpecCompact`（`GOP=60` + 预测路径编码）导出 MDVA / 自包含 HTML。`raw` 模式保留原始 Gouraud `DisplayTri` 作为无损基线对照。

## 构建

从仓库根目录执行。此长动画单独构建，使用 Lab 自己的 Cabal 工程，不加入普通示例的全量渲染。

```sh
cargo build --release --locked --bin mathdraw --bin mathdraw-daemon
mkdir -p target/mug-haskell-example
(
  cd lab &&
  cabal build lib:mathdraw-lab &&
  cabal exec -- ghc -O2 -threaded -rtsopts -with-rtsopts=-N -Wall -Werror -XHaskell2010 \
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

每次运行生成同名的 `.mdva` 和自包含 `.html` 文件，已有同名产物会被覆盖。`sample` 模式额外导出第 0 帧的 `sample_frame0.pdf` 与 `sample_frame0.svg` 用于三后端一致性核验。

| 命令参数 | 帧率 × 时长 | 帧数 | 管线模式 | 输出路径（省略扩展名） |
| --- | --- | ---: | --- | --- |
| 无参数 | 60 fps × 10 s | 600 | 分层 RDO（`transformCompact` + `stackBoxes` + `GOP=60`） | `review/mdva-mug-60fps/mug` |
| `full` | 60 fps × 20 s | 1200 | 分层 RDO（`transformCompact` + `stackBoxes` + `GOP=60`） | `review/mug-haskell/full` |
| `raw` | 60 fps × 20 s | 1200 | 无损基线（原始 Gouraud `DisplayTri` + `GOP=60`） | `review/mug-haskell/raw` |
| `compact` | 30 fps × 10 s | 300 | 分层 RDO（`transformCompact` + `stackBoxes` + `GOP=60`） | `review/mug-haskell/compact` |
| `sample` | 1 fps × 20 s | 20 | 分层 RDO + 第 0 帧 PDF/SVG 静态导出 | `review/mug-haskell/sample` |

各档都按 `t = k / 帧数` 取样，末尾不重复首帧。默认档直接计算 `full` 的第 0、2、…、1198 帧，保留 60 fps，同一个循环用时减半。实测 `full`（1200 帧，开启 `PerSheetGroup` 半透明冷色调玻璃杯壁与 3D 光照高光）由历史原始 Gouraud 估算约 180 MB MDVA / 240 MB HTML 压缩至 **36.65 MB MDVA / 41.94 MB HTML**（不透明单层版约 17.68 MB / 19.38 MB），且不改变任何普通 `renderScene` → PDF/SVG 的精度。MDVA 编码策略与后续优化方向见 [架构手册](../../../../docs/ARCHITECTURE.md#纯矢量二进制动画格式-mdva-的设计理由与编码策略)。
