# MathDraw

MathDraw 用 Haskell 编写可复现的数学绘图程序，支持参数曲面、空间曲线、消隐和曲面贴图。PDF 和 SVG 保留矢量几何，并可嵌入透明位图。也可导出 GLB 网格，用三维查看器旋转和检查场景。

[查看示例成品](https://github.com/zongpingding/vector-math-draw/tree/main/review) · [绘图原语](docs/PRIMITIVES.md) · [接入外部 CAS](docs/CAS_ADAPTER.md) · [架构与开发](docs/ARCHITECTURE.md)

## 安装与启动

当前打包目标为 Linux x86-64。安装环境需要 Python 3、Giac、GHC、Cabal 和已缓存的 Haskell 依赖（含 `network`）。LaTeX 与 Typst 各自可选，使用哪套公式语法就安装对应工具。

如需从源码构建安装包，参见[开发与发布](docs/ARCHITECTURE.md#开发与发布)。拿到运行时压缩包和对应的 `SHA256SUMS` 后，在下载目录执行以下命令。将版本号换成你使用的版本。

```sh
sha256sum -c SHA256SUMS --ignore-missing
tar -xzf mathdraw-0.1.0-linux-x86_64.tar.gz
cd mathdraw-0.1.0-linux-x86_64
python3 install.py --prefix "$HOME/.local"
export PATH="$HOME/.local/bin:$PATH"
mathdraw --check
mathdraw daemon
```

`mathdraw --check` 会检查安装、Giac 和模板绘图。缺少所选排版工具时，安装 LaTeX、`dvisvgm`（TeX）或 Typst。需要验证两套工具时用 `mathdraw --check --strict`。

## 生成第一张图

保持守护进程运行，在另一个终端复制随包附带的绘图模板并执行它。

```sh
share="$HOME/.local/share/mathdraw/0.1.0"
cp -R "$share/template" my-drawing
cp -R "$share/haskell" my-drawing/mathdraw
cd my-drawing
cabal run --offline exe:mathdraw-example
```

当前目录会生成 `sphere.pdf`、`sphere.svg` 和 `sphere.glb`。修改 `Main.hs` 中的半径或着色，重新运行即可。默认连接 `/tmp/mathdraw-daemon.sock`，自定义时请让守护进程与绘图终端使用相同的套接字。

如果 Cabal 报缺少依赖，从解包目录的 `share/template` 和 `share/haskell` 复制同样的工程布局，在联网环境中运行 `cabal update` 和 `cabal build`，再重试安装或绘图。
