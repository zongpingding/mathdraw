# MathDraw 外部 CAS 适配器 v1

用户可以指定一个受信任的本地可执行文件。它读取标准输入、写标准输出，通过 UTF-8 JSON Lines 与守护进程通信。标准错误可写日志。MathDraw 使用自有协议，未实现 WSTP。Haskell 仍经由原有的 MessagePack 会话请求隐式曲面交线。

## 跑通样例

仓库里的 [Python 示例](../examples/cas/cas_adapter.py) 透明转发到第二个真实 Giac Worker，并将握手名称改为 `example-giac`。它演示帧处理和生命周期。接入其他 CAS 时，替换调用 Worker 的部分，按下文实现数学运算。

```bash
cargo build --release --locked --workspace
export MATHDRAW_CAS_WORKER="$PWD/target/release/mathdraw-cas-worker"
adapter="$PWD/examples/cas/cas_adapter.py"
target/release/mathdraw --check --strict --cas-adapter "$adapter"
target/release/mathdraw daemon --cas-adapter "$adapter"
```

安装包中的样例位于 `<prefix>/share/mathdraw/<version>/cas_adapter.py`。将上面的环境变量设为同版本的 `<prefix>/libexec/mathdraw/<version>/mathdraw-cas-worker`。自定义实现无需该变量。程序只接受绝对路径，直接执行文件。进程拥有当前用户的权限，适配器及其子进程须留在原进程组中。

## 交互契约

每个请求和响应占一行并以 LF 结束，及时刷新。每个进程串行处理，读取到 EOF 后关闭并回收自己的子进程，随后退出。不要在 stdout 输出提示符和进度。单帧上限 1 MiB，包含换行。以下每对行分别为请求与响应。

```jsonl
{"v":1,"id":"1","op":"hello"}
{"v":1,"id":"1","ok":true,"result":{"backend":"my-cas","version":"1.0","ops":["ssi.singularities"]}}
{"v":1,"id":"2","op":"ssi.singularities","timeout_ms":1500,"args":{"variables":["x","y","z"],"equations":["x^2+y^2+z^2-4","(x-1)^2+y^2-1"]}}
{"v":1,"id":"2","ok":true,"result":{"points":[[2,0,0]]}}
```

- `v` 固定为整数 1。`id` 是不透明字符串，原样回传。每次创建子进程后先收到 `hello`，该请求省略 `args` 和 `timeout_ms`。握手响应必须返回非空名称、版本，并在 `ops` 中列出 `ssi.singularities`。更改求解配置时应更新版本标识，并重启 daemon。
- `equations` 表示两个左端表达式，均等于零。变量顺序固定为 x、y、z。支持有限实数、`pi`、括号、负号、`+ - * / ^` 和单参数 `sin cos exp sqrt`。守护进程先解析再输出带括号的规范形式。每式最多 16 KiB，规范表达式树深度限制为 64。不要直接求值任意脚本文本。
- 求两个函数同时为零且两个梯度的叉积为零的孤立实点。每点恰好包含三个有限数值，最多 4096 点。守护进程检查方程残差和梯度关系，按容差去重后再按请求包围盒过滤。边界处导数无定义、解集非离散或无法可靠数值化时应返回求解错误。
- 正常空解返回 `{"v":1,"id":"3","ok":true,"result":{"points":[]}}`。求解失败返回 `{"v":1,"id":"4","ok":false,"error":{"code":"SOLVE_FAILED","message":"No finite point list"}}`。成功只带 `result`，失败只带 `error`，顶层响应只使用契约中的字段。官方 Worker 还使用 `VERSION`、`UNSUPPORTED`、`INPUT` 和 `START_FAILED`。
- `timeout_ms` 是本次后端剩余预算。守护进程从准备请求起计时，包括重新握手、读写和计算。全局默认为 1500 ms，可通过 `--cas-timeout-ms` 和单次 `ssiTimeoutMs` 覆写。失败响应、超时、断连、ID 错误或响应无效都会引发该适配器进程组回收，下次实际调用时重新握手。

## 实现流程

1. 用持续运行的进程读取请求并按行派发。启动求解引擎后返回握手信息，让后续四个验收请求和正式请求能复用同一个进程。
2. 将规范化表达式解析为后端的数学表达式。设输入为 `f`、`g`，联立 `f = 0`、`g = 0` 和梯度叉积三个分量为零。保留孤立实解，再转换为有限的三维坐标。边界导数无定义或存在正维解集时，按上节返回失败。
3. 给后端计算设置内部时限，预留序列化和写入响应的时间。诊断写 stderr。在无图形界面的环境中跑一遍。退出时关闭后端句柄和子进程，并让子进程留在受管进程组。
4. 用 `mathdraw --check --cas-adapter /absolute/path` 验证握手和连续求解。需要连同两套公式工具验收时加 `--strict`。格式回归可跑 `cargo test -p mathdraw-cas-worker`。当前样例把数学运算交给 Giac，可复用其帧处理作为其他后端的起点。

## 验收与回退

启动时 Giac 和选定后端必须分别解出维维安尼曲线的唯一奇点。任一失败都不会创建监听套接字。`--check` 绕过 SSI 结果缓存，每个进程依次接受下表中的四次请求，不能用数值追踪代替成功响应。

| 两个零水平集 | 期望点集 |
| --- | --- |
| `x^2+y^2+z^2-4`、`(x-1)^2+y^2-1` | (2,0,0) |
| `z`、`(x^2-1)^2-y^2` | (−1,0,0)、(1,0,0)，顺序不限 |
| `z`、`x^2+y^2-1` | 空 |
| 第一组重复 | (2,0,0) |

运行时按自定义后端、Giac、纯数值 SSI 的顺序处理故障。只有首选后端的有效结果可缓存，包括正常空解。数值结果不保证经过所有奇点。查看 daemon 的 `[CAS]` 日志可区分实际调用、命中、异常和降级。协议测试见 `cargo test -p mathdraw-cas-worker`。v1 只注册上述操作，将来有具体用途时再扩展 `MathDraw.Symbolic`。
