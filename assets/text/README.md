# 字体测试数据

这些小型测试字体以 [SIL Open Font License 1.1](OFL.txt) 分发。原作者、版本、许可声明和输入输出 SHA-256 见 [fonts.json](fonts.json)。子集已改名为 MathDrawAudit 系列。仓库的内置 Liberation Sans 保持原样，另见[许可](../../packaging/licenses/LiberationSans.txt)。测试文件无需安装，也不随运行时发布。

| 文件 | 来源 | 检查对象 |
| --- | --- | --- |
| Latin.ttf | [Noto Sans Regular](https://github.com/notofonts/latin-greek-cyrillic) | ffi、ﬃ、组合附标、复合 é、U+10780 |
| Faces.ttc | 同系列 Regular 和 Bold | face 0 和 1 的宽度和形状 |
| Arabic.ttf | [Noto Sans Arabic](https://github.com/notofonts/arabic) | 单向 RTL 和上下文形 |
| Han.otf | [Noto Sans CJK](https://github.com/notofonts/noto-cjk)，简体中文 face 2 | 静态 CFF |
| Variable.ttf | [Adwaita Sans](https://gitlab.gnome.org/GNOME/adwaita-fonts) | wght、opsz 和非默认实例 |
| Width.ttf | JunicodeVF Roman，TeX Live 的 public/junicodevf | wght、wdth 联动 |

复建使用 Arch 的 noto-fonts 1:2026.12.01-1、noto-fonts-cjk 20240730-1、adwaita-fonts 51.0-2 和 fontTools 4.69.1。按清单中的相对路径放置原文件，先核对输入摘要。常规测试直接读取这里的文件。

```sh
python3 scripts/text_audit/fixtures.py /usr/share/fonts
python3 scripts/text_audit/golden.py
```

[golden.json](golden.json) 来自 C 调用系统 HarfBuzz 15.2.0。每行 items 的六列依次为字形编号、原文 UTF-8 字节起点、水平和垂直前进量、水平和垂直偏移量。后四列用字体设计单位，advance_pt 为 12 PostScript pt 下的水平前进宽度。空特性字符串保留标准特性。空轴字符串使用默认实例。只在有意更新参考数据时重建。
