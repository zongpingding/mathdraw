# 原生文字与 PDF 验收记录

执行依据为[实施计划](MATHDRAW_NATIVE_TEXT_AND_PDF_AGENT_PLAN.md)修订版 2。Core RPC v5 的定向变更已完成，接口重新冻结。常规示例、压力测试示例和本轮文字与公式样张已通过人工目视审阅。

## 旧版对照

2026-12-20 在 main 的 `67aa0189df98aee076347ec52cbea028b3e184b4` 建立基线。开始时仅计划文件已有两处文字修改，见 `target/text-audit/before/initial.diff`。此版本已有独立 Lab。旧版共 47 个 RPC 请求变体，导出和调用点清单分别在同目录的 Core.txt、Plain.txt、rust.txt、rpc.txt、migration.tsv。迁移范围如下。

| v4 | v5 接口 | 验收关注点 |
| --- | --- | --- |
| Core 的四参数 assetText、TextLayoutSpec | FontSpec、ShapingSpec、TextSpec、shapeText、assetGlyphRun，Plain 三参数 assetText | 默认字偶距、真实缺字报错、纯空格前进量、单段与多行分离 |
| 构造文字时展平 | 原生曲线和消费者侧精度 | 逐字形孔洞、区域与贴花的物理比例 |
| TextLayout | 单段塑形、逐字形查询、轮廓与赋色请求 | 快照、作用域和缓存 |
| shipoutPdf 的标签参数和无报告响应 | PdfSpec 和 PdfReport | 同一入口、标签叠层与嵌入独立 |
| assetSizePt、Label3D、StampedAsset2D、TexLabel、SVG、GLB、CAS v2 | 保持调用形式 | 锚点、颜色、叠放、图形导出与公式 |

在独立的旧版检出目录构建 daemon，使用本次迁移的 scripts/text_audit 工具。运行前核对 `versions.txt`，包含环境和内置字体摘要。性能样本使用同一份 NotoSansCJK-Regular.ttc 的默认 face，摘要见[字体清单](../assets/text/fonts.json)。[字体与参考值复建方法](../assets/text/README.md)独立于 daemon。

```sh
mkdir -p target/text-audit/before target/text-audit/after
cargo build --release --locked -p mathdraw-daemon
cp target/release/mathdraw-daemon target/text-audit/before/daemon
python3 scripts/text_audit/inventory.py target/text-audit/before
python3 -B scripts/text_audit/baseline.py
python3 -B scripts/text_audit/benchmark.py legacy
```

`before/samples.{json,pdf,svg}` 记录 14 个输入。v4 已丢失基线原点，JSON 的 bounds 由 fontTools 独立重建，并与实际 RPC 尺寸交叉校验。贴印用面板左下角坐标，纸面还包含 14 pt 外边距。旧版墨迹框不包含首尾空格。空串、纯空格、全缺字都输出字号大小的空框，0.5 pt 按 1 pt 排版。未发现常规 Haskell 示例直接传入含换行的文字字面量，专门加入了 CRLF、内部空行和末尾 LF 的组合。v4 的 12 pt 基线间距为 15 pt。独立 HarfBuzz 的 AV 和 To 在 kern 关闭、开启时分别为 16.0078125 / 15.1171875 和 14.00390625 / 12.673828125 pt。这些值是前进量。

### 性能基线

Intel i3-10110U、Rust 1.100.1 release，独立本机 Unix socket，开启 MATHDRAW_PROFILE。每个案例新建进程，握手单列。首轮后预热 5 轮，再取 30 轮，中位数与最近秩 P95 包含作用域、构造、渲染和 PDF 写出。frames 每轮改变文字。内存为进程高水位和 daemon 估算两种口径。原始数据和请求日志在 `before/legacy/`。旧版读取、逐字符查表和轮廓离散共用一次 RPC，没有独立塑形或子集阶段。

| 输入 | 启动 ms | 首轮 ms | 中位 ms | P95 ms | RPC/轮 | 首轮 PDF 字节 | 峰值 RSS KiB | 峰值缓存字节 | 峰值 pin |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| label | 2.927 | 26.575 | 0.430 | 0.582 | 5 | 2045 | 7360 | 126416 | 2 |
| few | 2.778 | 2.347 | 1.634 | 2.071 | 8 | 12526 | 8244 | 1003328 | 5 |
| digits | 2.813 | 184.092 | 175.608 | 270.974 | 1004 | 1619071 | 262692 | 243140352 | 2 |
| words | 3.220 | 1153.335 | 1157.374 | 1198.646 | 1004 | 14188334 | 603452 | 517223960 | 1001 |
| large | 2.867 | 6.599 | 0.385 | 0.718 | 5 | 1782 | 25072 | 112848 | 2 |
| panels | 2.762 | 1.658 | 1.109 | 1.336 | 5 | 14670 | 8292 | 1026832 | 2 |
| frames | 2.764 | 1.871 | 1.784 | 2.408 | 5 | 21063 | 10436 | 3050512 | 2 |
| colors | 2.828 | 93.541 | 94.030 | 101.595 | 1004 | 575353 | 116712 | 104329952 | 5 |

## 外部定位字形接入前的核对

[增补任务](MATHDRAW_POSITIONED_GLYPHS_AND_FORMULA_BACKENDS.md)的分支扫描保存在 `target/text-audit/positioned/g0.txt`。

1. Rust 的 `PositionedGlyph.origin` 已含 offset，保留二维 advance、offset 和 UTF-8 起止位置。增补入口需要补充线性变换及无映射状态。
2. `FontKey` 由不可变字节的 SHA-256、face 及含默认值的有序设计轴组成。已有 `DaemonCache`、`PinStack`，尚未接入 run。
3. PDF 仍接收旧版多边形，没有 GID、文本矩阵、原文或子集。后续需把嵌入与原文覆盖分开统计。
4. 客户端、daemon、CLI 仍为 v4。定位请求与原生塑形一起并入尚未发布的 v5。外部公式会话只在 Lab 中实现。

已核对本机 rtex 0.0.5，支持 serve，程序 SHA-256 为 `a32de25533e121ee66439dfc281d96ce98747989df1a89ae7615cf73cc4934f2`。doctor 找到 LuaHBTeX 1.24.0。此处为接入前记录。实际事件和结果见[公式后端实验](../lab/evidence/formula-backends.md)。PDF 检查工具使用 qpdf 12.4.3 的 JSON v2 和项目内的内容流解析器，无需安装 Python PDF 包。

```sh
python3 -B scripts/text_audit/pdf_objects.py target/text-audit/before/legacy/panels.pdf
```

旧样张有一个 Form 被执行四次。原有导入素材 atlas_multipage.pdf 的两页缺少 Resources，qpdf 返回警告，见 `before/atlas.check.log`。素材保持原样，新输出仍须通过严格检查。

## RTL 回读裁定

仅对固定阿拉伯语样本，按用户裁定分开验收 PDF 的逻辑原文和 Poppler 26.12.0 的显示顺序。项目解析器从实际执行的文字和 ActualText 读取，必须逐码点等于 U+0633 U+0644 U+0627 U+0645。pdftotext 默认及 -raw 输出原样写入 `after/rtl.default.txt` 和 `after/rtl.raw.txt`，忽略末尾换行与换页后，两份都必须精确等于 U+202B U+0645 U+0627 U+0644 U+0633 U+202C。不删除方向控制符、不做 Unicode 归一化。其他样本继续按原文断言。

## 迁移结果

当前工作树以 `67aa0189` 为基线。Core RPC v5 的请求变体由 47 增至 52，CAS v2 保持不变。客户端与 daemon 须配套更新。源码声明、单位、限制和用法见[中文](PRIMITIVES.zh-CN.md#单段文字与-pdf-策略)与[英文](PRIMITIVES.md#text-runs-and-pdf-policy)手册。下列路径以 `target/text-audit/` 为基准。

- Haskell Core 移除旧文字构造及展平参数，新增 `shapeText`、`glyphRunFromPositioned`、`glyphRunItems`、`glyphRunOutlines`、`glyphOutline`、`assetGlyphRun` 和本地的 `glyphRunMetrics`、`glyphRunResource`。Plain 保留新的三参数 `assetText` 和 `pdf` 组合。显式策略的唯一入口返回 PdfReport。
- Rust 的 `mathdraw_core::text` 读取字体快照，按内容、face、轴标识实例。语义资产作为 `Asset2D::Text` 随面板保留，导出器用 `write_vector_pdf` 返回字节和报告。字体文件最大 64 MiB，单段最多 524288 个路径命令。弱引用不延长作用域，文件改变不会影响已经创建的面板。
- rustybuzz 0.20.1 负责塑形，ttf-parser 0.25.1 读取表，kurbo 0.11.3 计算曲线极值，sha2 0.10.9 计算摘要。subsetter 0.2.6 只在导出 crate 中使用。发行脚本按 Cargo 元数据生成 THIRD_PARTY.txt 和许可副本。[测试字体来源与许可](../assets/text/README.md)独立归档。外部 STIX、TeX、rtex 不打入发行包。
- 同实例跨字号、颜色、面板和定位方式共享子集。TrueType 采用 CIDFontType2，静态 CFF 采用 CIDFontType0C。映射冲突使用不同编码资源并共享字节。重排和一对多使用 ActualText。报告以参与绘制的贴印为单位累计该段字形，包含段内空格，部分裁剪不逐字形做可见面积统计。
- `PdfPreferEmbedded` 的可恢复失败会写入出现位置的 fallback。明确受限、位图专用、禁止子集或冲突权限对三种模式都返回错误。SVG 输出轮廓。外部 `.pdf_tex` 标签、已转成几何的资产及未映射字形与可提取文字分开核验。
- `before/` 和 `after/` 的 Core.txt、Plain.txt、rpc.txt、rust.txt、migration.tsv 可逐项对照。历史协议仅留在基线复现脚本、迁移记录、计划和负向测试。未保留旧 RPC 分支。公开 `assetSizePt`、Label3D、SVG 和 GLB 写出签名未变。

```haskell
import MathDraw.Plain

example :: Draw PdfReport
example = do
  run <- shapeText defaultTextSpec "AV To"
  ink <- assetGlyphRun black run
  let (w,h) = assetSizePt ink
      stamp = StampedAsset2D 8 8 w h ink Nothing
  box <- renderOverlay (Viewport 80 32) (Overlay2DLayer Nothing [] [stamp])
  shipoutPdf "text.pdf" (PdfSpec PdfRequireEmbedded Nothing) box
```

### 主计划验收索引

| 项目 | 入口与结果 |
| --- | --- |
| T01 | `independent_harfbuzz` 对照 22 行独立参考，包括 AV、To、AVATAR。内置字体 12 bp 的 AV 前进量从 16.0078125 变为 15.1171875。 |
| T02 | `extract.py` 的 latin、mark 和 `positions.py` 的 aliases。ffi、ﬃ 和无映射同 GID 共用一份字体流，前两段恢复原文，后一段单独报告。 |
| T03 | `ink_and_advance`、`TextSpec.testTextSocket` 和 `compare.py` 覆盖空墨迹、首尾空格、CRLF、空行和 0.5 bp。两版 samples.json、PDF 和 SVG 对照。 |
| T04 | `extract.py` 的 han、rtl、nonbmp 与 `lifecycle.py` 中文路径通过。默认字体缺失中文明确返回 MISSING_GLYPH。 |
| T05 | `invalid_inputs_are_diagnostic`、collection、variable、axes 检查面、轴和实例隔离。 |
| T06 | `transformed_ink_and_explicit_gid_zero`、`glyph_extrusion_keeps_counters_and_separate_accents`、`static_subsets_match_original_widths_and_keep_composites` 检查轮廓、孔和复合依赖。 |
| T07 | `leases` 原地更改同长度字体并恢复 mtime，替换文件后再删除。旧面板可写出 snapshot.pdf 和 SVG。 |
| T08 | `leases`、`ordered`、TextProof、frames 的嵌套交接、失效引用、重连与回收。 |
| T09 | `positions` 的旋转、镜像、剪切、负 bearing、非等比缩放和公告牌，与 `ordered` 的 prepared 输出对照。矩阵与 SVG 起点最大误差 0.00004 bp，容差 0.01 bp。 |
| T10 | `ordered`、`interleaved.pdf`、`repeated.pdf` 和 Lab 的裁剪样例。重复面板执行同一 Form 两次，一份 TrueType 子集，提取两次 AV To Office。 |
| T11 | `extract.check`、`font_subset.rs` 用 qpdf、对象遍历、Poppler 和子集重解析交叉验证四种字体来源。 |
| T12 | `publication` 与 `prefer_outlines` 注入权限位 2、6、256、512、含颜色表的字体及写入失败，验证三种模式、降级原因和旧文件保护。 |
| T13 | `atlas.py` 跑过 Core、Plain 双页导入与 qpdf。两个页框均为 200×120 bp，左边距 10、8 bp。`external.tex` 调用 pdflatex 复核叠层，空列表仍写 sidecar。 |
| T14 | `invalid`、`leases`、Haskell 负例覆盖超限输入、截断文件、非有限值、非法 GID、错误类型与握手错配，随后可正常请求。 |
| T15 | [六个 Lab 实验和两个组合](../lab/evidence/text-studies.md)，两组各千帧。 |
| T16 | `compile_clients` 独立临时源码，Core、Plain 正例各一，五个旧写法负例核对 GHC 原因。安装态再验证模板及 v4 拒绝。 |
| T17 | `positioned_round_trip_does_not_shape_or_reapply_offsets` 检测重塑形，八组端到端数据见下表。 |
| T18 | `flattening_is_local_to_geometry` 比较 3 和 24 步展平，两个字腔均保留，命令和度量不变。原生 PDF 独立使用字体子集。 |

### 耗时与驻留

表格为同一机器上的热态中位数 / P95，单位 ms。每组单独启动 release daemon，首轮后预热五次，再测三十轮。v5 显式构造和复用均不含 Plain 为每个独立资产建立的两次内部 scope 往返。完整分项含启动、冷态、字节、字体数、RSS、预算、RPC 次数、赋色和写出，见 `after/performance.csv`。

| 输入 | 旧轮廓 | 新轮廓 | 原生子集 | 复用相同 run 后原生子集 |
| --- | ---: | ---: | ---: | ---: |
| label | 0.43 / 0.58 | 0.98 / 1.37 | 0.99 / 1.18 | 0.92 / 1.43 |
| few | 1.63 / 2.07 | 1.26 / 2.27 | 1.30 / 2.26 | 1.36 / 2.04 |
| digits | 175.61 / 270.97 | 132.93 / 144.37 | 84.04 / 123.58 | 40.44 / 47.00 |
| words | 1157.37 / 1198.65 | 316.97 / 332.48 | 88.65 / 102.41 | 88.23 / 123.97 |
| large | 0.39 / 0.72 | 4.12 / 5.80 | 4.72 / 6.45 | 4.85 / 7.16 |
| panels | 1.11 / 1.34 | 1.08 / 1.86 | 1.04 / 1.74 | 1.06 / 1.38 |
| frames | 1.78 / 2.41 | 1.16 / 1.43 | 1.05 / 1.24 | 1.24 / 2.75 |
| colors | 94.03 / 101.59 | 116.75 / 131.48 | 84.67 / 99.04 | 41.83 / 51.73 |

单标签包含作用域、渲染、写出，旧版 5 次 RPC，显式拆分后 6 次。千个同内容标签的显式路径为 2004 次，复用后 1005 次。保留独立塑形和赋色，批量场景建议复用 run。1000 个不同短词没有这项复用收益。只创建少量标签时子集和磁盘同步有固定成本。未增加融合 RPC。

大字库样本的旧缓存以路径命中，无法可靠识别同路径替换。初版 v5 每次重算摘要，原生热态中位数 93.46 ms。现按文件描述符分块核对全部内容，完全一致才复用不可变字节和摘要，热态降至 4.72 ms，冷态仍约 95 ms。`after/stages.csv` 的独立分解中，大字库首次读取与摘要、比对、塑形含精确边界、曲线生成、子集生成的中位数分别为 91.24、2.79、0.120、0.006、0.485 ms。独立分解与 RPC 端到端口径不能相加。

在 1 MiB 预算下，重复帧和变化帧的峰值缓存分别为 757362 和 1048498 字节。每帧退出后两类 pin 均为 0。重复组命中 1998 次，变化组 0 次。RSS 高水位分别为 9224 和 9364 KiB。原始序列见 `after/{fixed,changing}.frames.json`。预算约束缓存，进程 RSS 还含代码、堆分配器和临时缓冲。

### 复跑与证据

仓库根目录执行。依赖实测为 Rust 1.100.1、GHC 9.6.7、Cabal 3.14.2.0、Python 3.14.10、msgpack 1.1.2、fontTools 4.69.1、Pillow 13.0.0、qpdf 12.4.3、Poppler 26.12.0、rsvg-convert、pdflatex、graphicx 和 trimclip。release 基准默认读取 Arch 的 NotoSansCJK-Regular.ttc。先按旧版对照建立 before。Lab 的真实公式验证另需[列出的工具与字体](../lab/evidence/formula-backends.md)。

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cabal test mathdraw-test
python3 scripts/check_hygiene.py
python3 scripts/build_all_demos.py --test
python3 -B scripts/check_text_exports.py --out target/text-audit/after
cargo build --release --locked -p mathdraw-daemon
cp target/release/mathdraw-daemon target/text-audit/after/daemon
python3 -B scripts/text_audit/atlas.py
python3 -B scripts/text_audit/frames.py
python3 -B scripts/text_audit/timings.py
for mode in native outlines reuse; do python3 -B scripts/text_audit/benchmark.py "$mode"; done
python3 -B scripts/text_audit/summary.py
python3 -B scripts/text_audit/inventory.py target/text-audit/after
python3 -B lab/scripts/check_text_studies.py
python3 -B lab/scripts/check_formula_backends.py --replay
MATHDRAW_DAEMON="$PWD/target/release/mathdraw-daemon" python3 -B lab/scripts/check_formula_backends.py --live
python3 scripts/package_release.py
python3 scripts/test_release.py
```

Lab 的 Cabal 测试需要一个监听中的 v5 daemon，先运行 `target/release/mathdraw-daemon --socket /tmp/md-lab.sock`，在另一终端执行 `(cd lab && cabal build lib:mathdraw-lab && MATHDRAW_SOCKET=/tmp/md-lab.sock cabal test lab-test --test-show-details=direct)`。自动脚本使用各自的独立套接字。

单图核对从 `after/native.pdf`、`outlines.pdf`、`outlines.svg`、`mixed.pdf`、`repeated.pdf`、`expected.txt`、`*.objects.json`、`*.report.json`、`*.raw.txt`、`*.default.txt`、`*.differences.json` 开始。栅格比较采用 300 dpi，保留 hinting 和抗锯齿差异。脚本检查字形位置和逻辑原文，不能代替多阅读器或人工审阅。


## 交付状态

2026-12-20，本地 main 工作树，未提交。主计划 T01–T18 全部运行，定位 G01–G08 和公式 F01–F07 的对应入口见[分项记录](../lab/evidence/formula-backends.md)。合计 33 组自动检查，失败 0，阻塞 0，未运行 0。分组是用例索引，独立于工作区测试数。

- Rust fmt、Clippy、232 项测试通过。Haskell mathdraw-test、Lab lab-test、源码规范与全量示例 33 项通过。两套 Phase35WrapDemo 另行执行，保留各自的导入结果。
- 本地安装包版本为运行时 0.1.0、Haskell 0.3.0.0、Core RPC 5、CAS 2。安装验收及严格自检通过，模板输出含 FontFile2 和 ToUnicode，v4 握手按预期被拒绝。发行文件和校验清单位于 target/dist。
- [详细计时](../lab/evidence/text-performance.csv)和[字体分项](../lab/evidence/text-stages.csv)为同机样本。额外几何验证包括固定 DPI 的原生和轮廓叠图。
- 常规示例、压力测试示例，以及本轮 10 页文字与公式合并样张均通过人工目视审阅。审阅时从 PDF 复制 rtex 公式得到乱码，该缺陷已列入后续规划。[合并样张](../review/text/text-review.pdf) · [Roadmap](ROADMAP.md#1-出版色彩与跨阅读器验证)
- [两张综合样例](../lab/evidence/text-studies.md)和[公式对照](../lab/evidence/formula-backends.md)集中在 review/text/。注意未映射的 rtex 字形、图形化公式、导入页等均不能保证原文回读。手动位置变换与受控公式已经验证，任意文档、复杂排版指令及图片混合页未纳入支持范围。
