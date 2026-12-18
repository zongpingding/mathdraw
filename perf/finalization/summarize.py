"""Summarize compare.sh logs. Index zero is the warm-up."""
from collections import defaultdict
import json
from pathlib import Path
import re
from statistics import median
import sys


def metrics(root, version):
    data = defaultdict(list)
    for index in range(1, 6):
        for binary in ('kernel_bench', 'primitive_bench'):
            path = root / f'{version}-{binary}-{index}'
            for line in path.read_text().splitlines():
                timing = re.fullmatch(r'(.+) ([0-9.]+) ms', line)
                kernel = re.match(r'(\w+_(?:ms|us)) ([0-9.]+)', line)
                peak = re.search(r'rss_kb=(\d+)', line)
                if timing or kernel:
                    name, number = (timing or kernel).groups()
                    data[name].append(float(number))
                if peak:
                    data[f'{binary} RSS KiB'].append(int(peak[1]))
    text = (root / f'{version}-rpc').read_text()
    assert text.count('ssi.singularities cache hit') == 6
    for raw in text.splitlines():
        if not raw.startswith('{'):
            continue
        row = json.loads(raw)
        if row['run'] > 0:
            data[f"SSI {row['stage']}"].append(row['ms'])
            data[f"daemon {row['stage']} RSS KiB"].append(row['rss_kib'])
    assert all(len(values) == 5 for values in data.values()), data
    return data


def cell(v):
    return f'{median(v):.3f} [{min(v):.3f}, {max(v):.3f}]'


def main(root):
    before, after = (metrics(root, version) for version in ('before', 'after'))
    assert before.keys() == after.keys()
    print('# 同机 Release 对照\n')
    print('各轮交替先后顺序，预热一轮后五次，报告中位数和 [最小值, 最大值]。除标有 us 或 KiB 的行外均为 ms。')
    print('进程 RSS 取每次峰值，区间右端为五次最高值。daemon 在各请求返回后读 VmHWM。\n')
    print('| 指标 | 38b75912 | 工作树 | 中位数变化 |')
    print('|---|---:|---:|---:|')
    for name, values in before.items():
        current = after[name]
        change = median(current) / median(values) - 1
        print(f'| {name} | {cell(values)} | {cell(current)} | {change:+.1%} |')


if __name__ == '__main__':
    main(Path(sys.argv[1]))
