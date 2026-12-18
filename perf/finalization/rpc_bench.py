"""Measure live daemon, SSI and pin lifecycle. Run with the release binary directory."""
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import tempfile
import time

import msgpack


def session(path, proc, slow, index):
    with socket.socket(socket.AF_UNIX) as stream:
        stream.settimeout(12)
        stream.connect(str(path))
        with stream.makefile('rb') as src:
            def call(op, **args):
                data = msgpack.packb(dict(op=op, **args), use_bin_type=True)
                stream.sendall(struct.pack('>I', len(data)) + data)
                size, = struct.unpack('>I', src.read(4))
                assert 0 < size < 256 * 1024**2
                return msgpack.unpackb(src.read(size), raw=False)

            def sphere(res):
                arg = dict(center=[0.] * 3, radius=1., u_segs=res, v_segs=res//2)
                return call('RegisterPrimitive', spec={'Sphere': arg})['handle']

            assert call('RequireProtocol', version=3)['status'] == 'Ok'
            sphere(24)
            assert call('BeginScope')['status'] == 'Ok'
            h = sphere(192)
            assert call('BeginScope')['status'] == 'Ok'
            assert sphere(192) == h
            assert call('EndScope')['status'] == 'Ok'
            assert call('EndScope')['status'] == 'Ok'
            for stage, res in ([('timeout', 8)] if slow else [('cold', 8), ('hot', 9), ('cached', 9)]):
                t = time.perf_counter()
                r = call('IntersectSurfaces', eq1='x*y', eq2='z', grid_res=res,
                         bbox_min=[-1.] * 3, bbox_max=[1.] * 3,
                         timeout_ms=100 if slow else 5000, require_symbolic=not slow)
                elapsed = 1000 * (time.perf_counter() - t)
                assert r['status'] == 'CurveBranches', r
                assert bool(r['backend']) != slow and bool(r['fallback_reason']) == slow, r
                rss = Path(f'/proc/{proc.pid}/status').read_text().split('VmHWM:')[1].split()[0]
                print(json.dumps(dict(run=index, stage=stage, ms=elapsed, rss_kib=int(rss),
                                      branches=len(r['branches']), anchors=len(r['singularities']),
                                      backend=r['backend'], completeness=r['completeness'],
                                      fallback=r['fallback_reason'])), flush=True)
            # Leave local and root handles live at disconnect.
            assert call('BeginScope')['status'] == 'Ok'
            sphere(192)


def run(binary_dir, slow, index):
    with tempfile.TemporaryDirectory() as d:
        path = Path(d) / 'daemon.sock'
        cmd = [binary_dir/'mathdraw-daemon', '--socket', path, '--max-cache-mb', '1']
        if slow:
            adapter = Path(d) / 'slow'
            adapter.write_text('#!/bin/sh\nexec sleep 5\n')
            adapter.chmod(0o700)
            cmd.extend(['--cas-adapter', adapter])
        env = dict(os.environ, MATHDRAW_PROFILE='1', MATHDRAW_CAS_WORKER=str(binary_dir/'mathdraw-cas-worker'))
        p = subprocess.Popen(cmd, env=env)
        try:
            for _ in range(200):
                if path.is_socket() or p.poll() is not None:
                    break
                time.sleep(.01)
            session(path, p, slow, index)
            time.sleep(.03)
        finally:
            p.terminate()
            p.wait(timeout=5)
        assert not path.exists()


if __name__ == '__main__':
    for i in range(int(sys.argv[2]) if len(sys.argv) > 2 else 6):
        for stall in [False, True]:
            run(Path(sys.argv[1]).resolve(), stall, i)
