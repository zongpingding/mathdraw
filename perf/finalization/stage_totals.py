"""Report median milliseconds for non-nested timers in the isolated copy."""
from collections import defaultdict
from statistics import median
from pathlib import Path
import sys

totals = defaultdict(list)
for run in Path(sys.argv[1]).read_text().split('iteration ')[2:]:
    sums = defaultdict(float)
    for line in run.splitlines():
        if line.startswith('stage '):
            _, name, ns = line.split()
            sums[name] += int(ns)/1e6
        if line.split(' ')[0] in ('boolean_ms', 'light_ms', 'plane_ms', 'cylinder_ms', 'wave_ms'):
            totals[line.split()[0]].append(sums)
            sums = defaultdict(float)

print('## 安全检查和属性恢复的分项耗时\n')
print('在工作树副本插入计时器后单独运行，单位 ms。各列是同一操作内两半及重复调用的合计中位数。各项只覆盖部分路径，不与端到端差值直接相加。\n')
print('| 操作 | 来源或边继承 | 接触检查 | 截线提取 | 邻面调整 | 共同片 | 边表 | UV | 闭合检查 |')
print('|---|---:|---:|---:|---:|---:|---:|---:|---:|')
for name, runs in totals.items():
    assert len(runs)==5
    stages = ['trace inherit_edges','verify','extract_seam_vertices','condition_patch','common_patch',
              'build_manifold_edge_table','restore_corner_uv','closed_links']
    values = [median(sum(run[key] for key in group.split()) for run in runs) for group in stages]
    print('|', name, '|', ' | '.join(f'{v:.3f}' if v else '—' for v in values), '|')
