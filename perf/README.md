# 性能调研

| 调研 | 阅读与复现 |
| --- | --- |
| 四块薄球壳的超时与画序 | [报告与复现命令](shell_study/REPORT.md) · [源码补丁](shell_study/repro/) · [日志](shell_study/logs/) · [输出对照](shell_study/outputs/) |
| 准备场景与 2400 帧动画压测 | [测试报告](ANIMATION_STRESS_REPORT.md) · [实施方案](../docs/NEXT_ROUND_PLAN.md) |
| 内核收尾的验证、性能与图件审阅 | [冻结与复核记录](finalization/README.md#冻结结论) · [运行命令](finalization/COMMANDS.md) · [性能对照](finalization/PERFORMANCE.md) · [当前合并页码](finalization/PAGES.md) |
| 开源 CAD/CAE 内核的截口曲线与布尔性能 | [报告](cad_cae/REPORT.md) · [复现命令](cad_cae/REPRODUCE.md) · [实验源码](cad_cae/experiment/) · [日志](cad_cae/logs/) · [输出对照](cad_cae/outputs/) |

两份调研共用 [计时脚本](run_demo.py)。每次调用启动独立 daemon，`--runs` 大于一时后续运行复用 daemon 缓存。复现生成的构建产物、日志和图形可放在 `target/perf/`。方案与数据均对应报告注明的历史提交和样例。
