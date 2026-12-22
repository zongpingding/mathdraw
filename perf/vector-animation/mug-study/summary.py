"""Summarise the original, unrounded CDP records. Only copy requested evidence on --archive."""
import csv
import json
import math
from pathlib import Path
from statistics import median
import shutil
import sys


HERE = Path(__file__).resolve().parent
WORK = Path('target/mdva-mug-study')
BATCHES = {
    "load":"load-original-rust-haskell-before-native-stream-dpr1",
    "decode":"decode-original-rust-haskell-before-stream-dpr1",
    "play":"play-original-rust-haskell-before-stream-dpr1",
    "zoom":"zoom-original-rust-haskell-before-dpr1",
    "zoom2":"zoom-rust-haskell-dpr2",
    "phase":"phase-haskell-dpr1",
    "path_load":"load-rust-replay-dpr1",
    "path_zoom":"zoom-rust-replay-dpr1",
    "path_play":"play-rust-replay-dpr1",
    "default_zoom":"zoom-rust-haskell-dpr1-gpu",
    "default_play":"play-rust-haskell-dpr1-gpu",
}
CONTROL = ['wire','colours','replay']
PICTURES = ['faces-cup','faces-torus','smooth-cup','smooth-torus']


def stats(values):
    vals = sorted(values)
    return [round(median(vals), 3),round(vals[math.ceil(.95*len(vals))-1],3)]


def load(group):
    items = [s['boot'] for s in group]
    native = group[0]['name']=='native'
    assert all(t['decoded']==1 and t['label'].startswith('1 / 1200') for t in items)
    first = 'nativeStart' if native else 'atobStart'
    last = 'nativeEnd' if native else 'atobEnd'
    keys = ['dom','dataEnd',first,last,'decodeStart','decodeEnd','submitted']
    result = {k:stats(t[k] for t in items) for k in ['responseEnd','dom','submitted','nextRaf']}
    for a,b in zip(keys,keys[1:]):
        result[b+'-'+a] = stats(t[b]-t[a] for t in items)
    result['dataToDecode'] = stats(t['decodeStart']-t['dom'] for t in items)
    result['minMax'] = [round(min(t['submitted'] for t in items),1),round(max(t['submitted'] for t in items),1)]
    return result


def decode(group):
    timings = [v for s in group for v in s['result']['timing']]
    assert len(timings)==360
    nonanchor = [v for v in timings if v['frame'] % 15]
    result = {k:stats(t[k] for t in timings) for k in ['total','parse','mixed']}
    result['payload'] = stats(t['total']-t['parse'] for t in timings)
    result['nonAnchor'] = stats(t['total'] for t in nonanchor)
    result['nonAnchorMixed'] = stats(t['mixed'] for t in nonanchor)
    result['streamCalls'] = [s['result']['deflateCalls'] for s in group]
    return result


def zoom(group):
    assert all(s['result']['decodes']==7 for s in group)
    events = [v for s in group for v in s['result']['events']]
    result = {}
    for level in (0,6,12):
        selected = [v for v in events if v['level']==level]
        assert len(selected)==len(group)*48
        result[level] = {k:stats(v[k] for v in selected) for k in ['ms','toRaf']}
    return result


def play(group):
    result = {}
    for level in (0,6):
        items = [v for s in group for v in s['result']['steps'] if v['level']==level]
        intervals = [b[0]-a[0] for v in items for a,b in zip(v['frames'],v['frames'][1:])]
        counts = [len(v['frames']) for v in items]
        elapsed = sum(v['end']-v['start'] for v in items)
        source = [v['frames'][-1][1]-v['frames'][0][1] for v in items]
        gaps = [i-(n-1) for i,n in zip(source,counts)]
        result[level] = dict(submitted=counts,rate=round(sum(counts)*1000/elapsed,2),
                             interval=stats(intervals),sourceAdvance=source,skipped=gaps)
    return result


def phase(group):
    items = group[0]['result']['results']
    result = {}
    for z in (1,2,4):
        scenes = [v for v in items if v['zoom']==z]
        entries = [x for s in scenes for x in s["samples"]]
        full = [v for v in entries if v['kind']=='full']
        assert len(full)==18
        row = {k:stats(v[k] for v in full) for k in full[0] if k!='kind'}
        for kind in ('frontOnly','curves','surface'):
            row[kind] = stats(v['ms'] for v in entries if v['kind']==kind)
        row['changedPixels'] = [v['changed'] for v in scenes]
        result[z] = row
    return result


def candidates():
    with (HERE.parent/'p0/full.csv').open() as fh:
        rows = [{k:int(v) for k,v in r.items()} for r in csv.DictReader(fh)]
    assert len(rows)==1200
    fields = ['triangles','opaque','verifiedFaces','rings','boundary','base','mixed','region',
              'runFaces','repeated','points','lines','indexedBatches']
    result = {k:sum(r[k] for r in rows) for k in fields}
    result["regionSmaller"] = sum(r['region']<r['base'] for r in rows)
    result["sameAnchorLength"] = sum(i%15!=0 and r['raw']==rows[i-i%15]['raw'] for i,r in enumerate(rows))
    result["masks"] = {k:sum(r["chosenCaps"]==k for r in rows) for k in (0,9,73,105)}
    return result


def check_batch(name, groups):
    expected = {
        'load':(6,6), 'decode':(5,2), 'play':(5,2), 'zoom':(4,2), 'zoom2':(2,1),
        'phase':(1,1), 'path_load':(2,4), 'path_zoom':(2,2), 'path_play':(2,2),
        'default_zoom':(2,1), 'default_play':(2,1)
    }
    size, repeats = expected[name]
    assert len(groups)==size and all(len(g)==repeats for g in groups.values()), name
    for key,g in groups.items():
        assert sorted(s['run'] for s in g)==list(range(repeats))
        for sample in g:
            boot = sample['boot']
            assert boot['label']=='1 / 1200 (60.0 fps, 100%)'
            assert boot['canvas']==([2000,1512] if name=='zoom2' else [1000,756])
            assert boot['deflateCalls']==(2 if key=='stream' else 0)


def summary(folder):
    result = {'candidates':candidates()}
    methods = {'load':load,'decode':decode,'zoom':zoom,'play':play,'phase':phase}
    for name,stem in BATCHES.items():
        data = json.loads((folder/(stem+'.json')).read_text())
        groups = {}
        for sample in data['samples']:
            groups.setdefault(sample['name'],[]).append(sample)
        check_batch(name,groups)
        result[name] = {k:methods[data['mode']](v) for k,v in groups.items()}
    for name in CONTROL:
        result[name] = json.loads((folder/(name+'.json')).read_text())
    assert result['replay']['frames']==1200
    assert result['colours']['full']['body']+result['colours']['full']['rim']==result['candidates']['triangles']
    assert result['colours']['full']['varying']==0
    return result


def archive():
    target = HERE/'data'
    target.mkdir(exist_ok=True)
    for stem in [*BATCHES.values(),*CONTROL]:
        name = stem+'.json'
        shutil.copyfile(WORK/name,target/name)
    for stem in PICTURES:
        name = stem+'.png'
        shutil.copyfile(WORK/name,target/name)


if __name__ == '__main__':
    if '--archive' in sys.argv:
        summary(WORK)
        archive()
    folder = WORK if '--work' in sys.argv else HERE/'data'
    print(json.dumps(summary(folder),indent=2))
