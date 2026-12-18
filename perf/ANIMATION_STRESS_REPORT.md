# 准备场景与 2400 帧动画压测报告

2026-12-19，基线为 `30758af2d80496d0bf9058ccfcc12ee2af38025a`，运行本轮未提交的工作树。结束条件包括导出连续编号的 2400 张 SVG、实际编成 120 fps 的 20 秒 MP4，以及检查帧作用域是否回收面板。

## 结果与产物

| 项目 | 结果 |
| --- | --- |
| 场景 | 轨道观测台。先构建多边形底座及外圈饰片，再安装四根立柱和仪器底座，最后装配双环与球体，并继续转动仪器 |
| 场景资源 | 31 个网格节点，11 份底层网格。相机、刚体姿态和材质由客户端按帧更新 |
| 矢量帧 | `frame-0000.svg` 至 `frame-2399.svg` 顺序连续。共 625,526,996 B，最小 393 B，中位数 127,839 B |
| MP4 | H.264、1280×720、YUV 4:2:0、方形像素，2,425,485 B |
| 解码核验 | FFprobe 实读 2400 帧，标称和平均帧率均为 120/1，时长 20.000000 秒 |
| SHA-256 | `e48cccac9c926810b12753e32f28ad46a0b8b868dcaf651d683ba3313b662b3a` |

本机产物位于 `target/next-round/observatory-build.mp4`，抽帧拼图位于 `target/next-round/observatory-frames.png`。原始 SVG、运行参数和日志保存在 `target/stress/20261219-024146-5eeludn_/13-build-video-0/` 下，结构化结果在该轮运行目录的 `runs.jsonl`。抽看 MP4 中的第 0、600、1200、1800、2399 帧，分别可见空场、底座、立柱和装配中的饰件、主体仪器，以及完整装配后的场景。

早期预览里，零透明度的待装零件仍有淡轮廓。正式样例把尚未入场的节点放到视锥外，然后用现有姿态更新让它们进入场景。正式运行使用现有裁剪规则，开场抽帧只剩背景。该修正位于样例，沿用内核现有的轮廓及透明度契约。

## 复现

从仓库根目录运行。需要 Cabal、FFmpeg 的 librsvg 解码器及 libx264 编码器，以及 FFprobe。

```sh
python3 -B scripts/run_stress.py --figure 13 --format mp4 --timeout 900
```

运行器会打印 `target/stress/<run>/`。MP4 在 `13-build-video-0/0/13-build-video.mp4`，本轮 `frames/` 下保留逐帧 SVG。首次成功输出也会复制到 `review/stress/smoke/`。图 13 是显式选择的 MP4 用例，轻量 PDF、全尺寸 PDF 与合册命令的默认覆盖范围沿用现有设置。[样例源码](../examples/plain/stress/ObservatoryBuildDemo.hs) · [运行器](../scripts/run_stress.py)

独立核验视频时，在该 MP4 所在目录执行以下命令。

```sh
ffprobe -v error -select_streams v:0 -count_frames \
  -show_entries stream=codec_name,width,height,pix_fmt,sample_aspect_ratio,r_frame_rate,avg_frame_rate,duration,nb_read_frames \
  -of json 13-build-video.mp4
```

环境为 Linux x86-64，Intel Core i3-10110U，4 个逻辑 CPU，内存约 7.49 GiB。Rust 1.100.1，GHC 9.6.7，FFmpeg 与 FFprobe n9.1。Rust 使用 Release 构建，Haskell 使用 Cabal 默认的 `-O1`。daemon 使用默认 512 MiB 缓存预算。耗时来自单次冷态运行，期间也执行了其他项目验证，适合作为复现参考和热点定位。

## 耗时和请求量

| 指标 | 结果 |
| --- | ---: |
| 客户端用例墙钟，包括编码 | 315.431 s |
| 建场景及导出 SVG 的墙钟 | 137.660 s |
| FFmpeg 栅格化 SVG 与编码的墙钟 | 177.750 s |
| daemon 渲染请求总耗时 | 122.531 s |
| daemon 导出 SVG 请求总耗时 | 8.711 s |
| 单帧渲染中位数 / P95 / 最大值 | 49.60 / 125.70 / 309.33 ms |
| 单帧 SVG 导出中位数 / P95 / 最大值 | 2.84 / 8.79 / 201.01 ms |
| daemon 收到的请求载荷 | 29,905,334 B |

服务端分项里，投影与轮廓合计 71.159 s，画序合计 40.804 s，轮廓索引构建合计 1.817 s。它们都包含在渲染请求总耗时内。FFmpeg 编码阶段还包含 SVG 栅格化。120 fps 是产物的播放帧率，离线渲染耗时按上表记录。

## 资源生命周期和内存

从 daemon 日志中逐次取各帧渲染应答前与退出作用域后的账本快照。以下是 2400 帧的范围，字节数据均为瞬时值。

| 观测点 | 观测次数 | 根作用域固定引用 | 局部固定引用 | 缓存条目 | 账本总字节 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 帧面板生成后 | 2400 | 0 | 13 | 13 | 428,162–2,694,018 |
| 帧作用域退出后 | 2400 | 0 | 12 | 12 | 413,794 |
| 准备场景退出及会话结束 | 2 | 0 | 0 | 11 | 400,028 |

准备期的 12 个引用对应 11 份网格和 1 个准备场景。每帧增加 1 个面板，并在退出时释放。结束后剩余 11 份未固定网格，可以由 LRU 回收。最大单帧账本为 2,694,018 B，准备阶段之后的共享字节始终为 83,472 B。

daemon 的进程峰值 RSS 为 13,112 KiB，Haskell 客户端峰值为 25,772 KiB。这两项是操作系统的进程高水位，与缓存字节采用不同口径。客户端数字只覆盖 Haskell 进程，FFmpeg 子进程的 RSS 本轮未单独采集。

## 维护者裁定

维护者接受这组离线输出性能。`137.660 s / 2400` 得到约 57.36 ms/帧，包含场景准备、逐帧更新、渲染和 SVG 写出。120 fps 是成品播放速率，实时生成速度不列为验收目标。此结果随 Core Finalization 冻结归档。[冻结记录](finalization/README.md#冻结结论)

## 关联回归和验收

- 在同一版 daemon 中比较十二面体的 70 帧。对照组沿用基线的逐帧完整场景调用，仅用新 `withScope` 签名。实验组使用 `prepareScene`、`measurePreparedFrame`、`renderPreparedFrame`。70 对 SVG 逐文件字节相同。客户端记录的整段帧载荷分别为 1,470,041 B 和 544,331 B，准备场景路径减少 63.0%。
- Rust 回归覆盖作用域一层交接、批量交接失败、过期引用遇到缓存命中、共享依赖记账、小预算拒绝和重试，以及姿态与透明度变化后与等价静态场景的测量和 SVG 对比。
- `cargo test --workspace --locked` 通过 221 项。`cargo clippy --workspace --all-targets --locked -- -D warnings`、格式检查和源码规范检查通过。
- `scripts/build_all_demos.py --test` 通过 31 项流程，含 Cabal 测试和实时 daemon 集成。轻量 PDF 27 项、全尺寸 PDF 31 项均通过，包含出版校样和 GLB 附件检查。
- `scripts/package_release.py` 与 `scripts/test_release.py` 通过。安装态使用 Core RPC 4，CAS 协议版本仍为 2。
