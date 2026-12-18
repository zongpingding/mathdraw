# MathDraw 外部 CAS 适配器 v2

用户可以指定一个受信任的本地可执行文件。它读取标准输入、写标准输出，通过 UTF-8 JSON Lines（协议 v2）与守护进程通信。标准错误可写日志。MathDraw 使用自有协议，未实现 WSTP。Haskell 仍经由原有的 MessagePack 会话请求隐式曲面交线。

## 跑通样例

仓库里的 [Python 示例](../examples/cas/cas_adapter.py) 透明转发到第二个真实 Giac Worker，并将握手名称改为 `example-giac`。它演示协议 v2 的帧处理和生命周期。接入其他 CAS 时，替换调用 Worker 的部分，按下文实现数学运算。

```bash
cargo build --release --locked --workspace
export MATHDRAW_CAS_WORKER="$PWD/target/release/mathdraw-cas-worker"
adapter="$PWD/examples/cas/cas_adapter.py"
target/release/mathdraw --check --strict --cas-adapter "$adapter"
target/release/mathdraw daemon --cas-adapter "$adapter"
```

安装包中的样例位于 `<prefix>/share/mathdraw/<version>/cas_adapter.py`。将上面的环境变量设为同版本的 `<prefix>/libexec/mathdraw/<version>/mathdraw-cas-worker`。自定义实现无需该变量。程序只接受绝对路径，直接执行文件。进程拥有当前用户的权限，适配器及其子进程须留在原进程组中。

## 交互契约（Protocol v2）

每个请求和响应占一行并以 LF 结束，及时刷新。每个进程串行处理，读取到 EOF 后关闭并回收自己的子进程，随后退出。不要在 stdout 输出提示符和进度。单帧上限 1 MiB，包含换行。以下每对行分别为请求与响应。

```jsonl
{"v":2,"id":"1","op":"hello"}
{"v":2,"id":"1","ok":true,"result":{"backend":"my-cas","version":"1.0","expression_schema":1,"ops":["ssi.singularities","expr.differentiate"]}}
{"v":2,"id":"2","op":"ssi.singularities","timeout_ms":1500,"args":{"variables":["x","y","z"],"equations":["x^2+y^2+z^2-4","(x-1)^2+y^2-1"]}}
{"v":2,"id":"2","ok":true,"result":{"points":[[2,0,0]],"completeness":"candidates_only"}}
{"v":2,"id":"3","op":"expr.differentiate","timeout_ms":1500,"args":{"expr":"x^3 + 2*x","var":"x"}}
{"v":2,"id":"3","ok":true,"result":{"expr":"((3*(x^2))+2)","completeness":"exact"}}
```

- **版本与握手**：`v` 固定为整数 `2`。`id` 是不透明字符串，原样回传。每次创建子进程后先收到 `hello`，该请求省略 `args` 和 `timeout_ms`。握手响应必须返回非空 `backend`、`version`、`expression_schema: 1`，并在 `ops` 中列出支持的符号操作（至少包含一项）。更改求解配置时应更新版本标识，并重启 daemon。
- **表达式交换规范（`expression_schema: 1`）**：表达式遵循统一的有限规范 AST：支持有限整数与小数（含科学记数法）、数学常数 `pi` / `e`、ASCII 标识符变量、括号、负号、`+ - * / ^` 和单参数 `sin cos exp sqrt`。统一预算限制为：单式最多 `16 KiB`、`2048` 词法单元、`1024` AST 节点、深度不超过 `64`。守护进程和官方 Worker 先解析再输出带括号的规范形式，禁止直接求值任意脚本文本。
- **`ssi.singularities`**：`equations` 表示两个左端表达式，均等于零，变量顺序固定为 `["x","y","z"]`。求两曲面同时为零且两梯度叉积为零的孤立实点。每点恰好包含三个有限数值，最多 4096 点，必须返回 `completeness`（`"exact"` 或 `"candidates_only"`，官方 Giac 后端返回 `"candidates_only"`）。客户端将 `"incomplete"` 视为求解失败。所有候选点一律由 `mathdraw-core::validate_ssi_singularity_candidates` 在核心层重新检验方程残差、梯度关系并按容差去重，随后再按请求包围盒过滤。边界处导数无定义、解集非离散或无法可靠数值化时应返回求解错误。
- **`expr.differentiate`**：对给定规范表达式 `expr` 关于变量 `var`（合法 ASCII 标识符）求符号导数，返回合法规范表达式字符串 `expr` 与 `completeness`（官方 Giac 后端返回 `"exact"`）。
- **错误模型与进程生命周期**：正常空解返回 `{"v":2,"id":"3","ok":true,"result":{"points":[],"completeness":"candidates_only"}}`。求解失败返回 `{"v":2,"id":"4","ok":false,"error":{"code":"SOLVE_FAILED","message":"No finite point list"}}`。成功只带 `result`，失败只带 `error`。标准错误码包括 `VERSION`、`UNSUPPORTED`、`INPUT`、`START_FAILED`、`SOLVE_FAILED`、`TIMEOUT`、`TRANSPORT`。其中 `UNSUPPORTED` 与 `INPUT` 属于非致命业务错误，客户端不会强杀健康子进程；`TIMEOUT`、`TRANSPORT`、协议版本失步或畸形响应才会回收该适配器进程组，下次调用时重新握手。
- **统一总超时预算与能力路由**：`timeout_ms` 是本次请求剩余的总时间预算。客户端从准备请求起用单一截止时间（`Instant`）计时，覆盖自定义适配器与 Giac 回退的总耗时（不再把超时翻倍）。客户端按握手声明的 `ops` 做能力路由：自定义适配器未声明某项操作时直接路由到主 Giac 后端。全局默认时限为 `1500 ms`，可通过 `--cas-timeout-ms` 和单次 `ssiTimeoutMs` 覆写。

## 实现流程

1. 用持续运行的进程读取请求并按行派发。启动求解引擎后返回 `hello` 握手信息（含 `v: 2`、`expression_schema: 1` 和实际支持的 `ops`），让后续验收请求和正式请求能复用同一个进程。
2. 将规范化表达式解析为后端的数学表达式。对 `ssi.singularities`，设输入为 `f`、`g`，联立 `f = 0`、`g = 0` 和梯度叉积三个分量为零，保留孤立实解并转换为有限三维坐标，附带诚实的 `completeness` 标记。对 `expr.differentiate`，返回化简后的规范表达式字符串。
3. 给后端计算设置内部时限，预留序列化和写入响应的时间。诊断写 stderr。在无图形界面的环境中跑一遍。退出时关闭后端句柄和子进程，并让子进程留在受管进程组。
4. 用 `mathdraw --check --cas-adapter /absolute/path` 验证握手和连续求解。需要连同两套公式工具验收时加 `--strict`。格式与协议回归可跑 `cargo test --release -p mathdraw-cas-worker`。当前样例把数学运算交给 Giac，可复用其帧处理作为其他后端的起点。

## 验收、懒启动与回退

- **守护进程懒启动**：`mathdraw daemon` 启动时不再因 Giac 或自定义 CAS 预检阻塞纯数值与几何会话，CAS 进程按需在首次符号请求时惰性拉起与握手。显式健康验收由 `mathdraw --check [--cas-adapter /PATH]` 完成。
- **`--check` 验收矩阵**：`--check` 绕过 SSI 结果缓存，每个进程依次接受下表中的四次请求，不能用数值追踪代替成功响应：

| 两个零水平集 | 期望点集 |
| --- | --- |
| `x^2+y^2+z^2-4`、`(x-1)^2+y^2-1` | (2,0,0) |
| `z`、`(x^2-1)^2-y^2` | (−1,0,0)、(1,0,0)，顺序不限 |
| `z`、`x^2+y^2-1` | 空 |
| 第一组重复 | (2,0,0) |

运行时按自定义后端（支持该 `op` 时）、Giac、纯数值 SSI 的顺序处理故障。只有首选后端的有效结果可缓存，包括正常空解；SSI 缓存键同时区分 `require_symbolic` 与求解器版本标识，降级结果绝不满足后续 `require_symbolic = true` 请求。查看 daemon 的 `[CAS]` 日志可区分实际调用、命中、异常和降级。协议测试见 `cargo test --release -p mathdraw-cas-worker`。

### Protocol v2 严格解码与版本同步（F12）

- **严格字段校验与强制 `completeness`**：`Hello`、`SsiResultPayload` 与 `DiffResultPayload` 均启用 `#[serde(deny_unknown_fields)]`，拒绝未知字段、缺失 `completeness`、不匹配的响应载荷类型以及 `completeness = "incomplete"`（按 `SOLVE_FAILED` 拒绝），并向 daemon 缓存与 Haskell `SsiResult` 透传 `SsiCompleteness`。
- **原子握手、单帧上限与共享总截止**：`connect()` 仅在握手完全成功后替换活动连接，单帧发送严格限制 `<= 1 MiB`，所有后端与回退阶段共享单一 `Instant` 截止时间且到期后不伪造最小毫秒预算。
- **协议版本单一来源**：`mathdraw --version` 输出 `MathDraw 0.1.0 (Core RPC 4, CAS 2)`，`scripts/package_release.py` 从构建产物动态读取版本写入 `manifest.json`，`mathdraw --check` 与安装态 `runtime.rs` 均按同一协议版本校验。
