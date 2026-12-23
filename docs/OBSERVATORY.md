# 轨道观测台装配动画

[播放或下载 MP4](../assets/animations/observatory-build.mp4) · [Haskell 源码](../examples/plain/stress/ObservatoryBuildDemo.hs)

动画从空场开始，依次装配底座、立柱和仪器。Haskell 用准备场景复用 31 个节点引用的 11 份网格，每帧更新相机、姿态和材质。帧面板写出 SVG 后随作用域释放。FFmpeg 将 2400 张 SVG 栅格化并编码为 1280 × 720、120 fps、20 秒的 H.264 视频。

从源码仓库根目录运行。FFmpeg 需包含 `librsvg` 解码器与 `libx264` 编码器，脚本使用 FFprobe 核验编码结果。

```sh
python3 -B scripts/render_stress.py --figure 13 --format mp4 --timeout 900
```

运行器会打印本次的输出目录。MP4 位于其下的 `13-build-video-0/0/13-build-video.mp4`，同级 `frames/` 保留逐帧 SVG。该用例只在显式选择时运行。

在一次 Linux x86-64 离线测试中，建场景并写出 SVG 耗时约 138 秒，平均约 57 ms/帧。FFmpeg 栅格化和编码另耗约 178 秒。120 fps 是成品播放帧率。
