"""Merge this run's demos and both stress suites, including the LaTeX proof."""
from pathlib import Path
import hashlib
import os
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from merge_review_pdfs import collect_demo_pdfs, natural_key

review = Path('review')
output = review / 'all_review.pdf'


def pages(path):
    result = subprocess.check_output(['pdfinfo', path])
    return int(re.search(rb'^Pages:\s+(\d+)', result, re.M)[1])


def stress_files():
    unique = {}
    for size in ('smoke', 'full'):
        directory = review / 'stress' / size
        assert (directory / 'proof.pdf').is_file()
        for path in sorted(directory.glob('*.pdf')):
            key = (path.name, hashlib.sha256(path.read_bytes()).digest())
            unique.setdefault(key, []).append(path)
    def order(entry):
        path = entry[0]
        return natural_key('04-publication-z' if path.name == 'proof.pdf' else path.name)
    return sorted(unique.values(), key=order)


def bookmarks(title, level, page):
    return (f'BookmarkBegin\nBookmarkTitle: {title}\nBookmarkLevel: {level}\n'
            f'BookmarkPageNumber: {page}\n')


def raster(path, page):
    cmd = ['gs', '-q', '-dSAFER', '-dBATCH', '-dNOPAUSE', '-sDEVICE=ppmraw', '-dFIXEDMEDIA',
           '-dPDFFitPage', '-g600x600', f'-dFirstPage={page}', f'-dLastPage={page}', '-sOutputFile=-', path]
    pixels = subprocess.check_output(cmd)
    assert pixels.startswith(b'P6') and len(pixels) >= 600 * 600 * 3
    return hashlib.sha256(pixels[-600 * 600 * 3:]).digest()


def main():
    demos = [[p] for _, p in collect_demo_pdfs(review, output, '')]
    groups = [('示例与边界检查', demos), ('压力测试与出版校样', stress_files())]
    files = []
    outline = ''
    rows = ['# 合并审阅页码\n', '同名且 SHA-256 完全相同的两次输出共用一页，原件分别保留。\n',
            '| 页码 | 组别 | 样张来源 |', '|---:|---|---|']
    page = 1
    checks = []
    for label, collection in groups:
        outline += bookmarks(label, 1, page)
        for paths in collection:
            first = paths[0]
            count = pages(first)
            assert count > 0
            sources = ' · '.join(f'[{p.relative_to(review)}](../../{p})' for p in paths)
            title = first.stem.replace('_', ' ')
            if len(paths) == 1 and 'stress' in first.parts:
                title += f' ({first.parent.name})'
            outline += bookmarks(title, 2, page)
            num = str(page) if count == 1 else f'{page}–{page+count-1}'
            rows.append(f'| {num} | {label} | {sources} |')
            files.append(first)
            checks.extend((first, offset+1, page+offset) for offset in range(count))
            page += count
    with tempfile.TemporaryDirectory(dir=review) as temp:
        folder = Path(temp)
        merged = folder / 'merged.pdf'
        info = folder / 'outline.txt'
        final = folder / 'all.pdf'
        info.write_text(outline)
        subprocess.run(['pdftk', *files, 'cat', 'output', merged], check=True)
        subprocess.run(['pdftk', merged, 'update_info_utf8', info, 'output', final], check=True)
        assert pages(final) == page-1
        dump = subprocess.check_output(['pdftk', final, 'dump_data_utf8'])
        assert dump.count(b'BookmarkTitle:') == len(files)+len(groups)
        for path, src, dst in checks:
            assert raster(path, src) == raster(final, dst), (path, src, dst)
            print(dst, path, src, 'OK', flush=True)
        os.replace(final, output)
    Path('perf/finalization/PAGES.md').write_text('\n'.join(rows)+'\n')
    print('demos', len(demos), 'stress', len(files)-len(demos), 'pages', page-1)


if __name__ == '__main__':
    main()
