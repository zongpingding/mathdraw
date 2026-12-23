"""Run from the checkout root after building the release workspace and Cabal library."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
from time import sleep

ROOT = Path(__file__).resolve().parents[3]
CASES = Path(__file__).resolve().parent
OUT = ROOT / "target/core-audit" / sys.argv[1]
OUT.mkdir(exist_ok=True, parents=True)
DAEMON = Path(os.environ.get("MATHDRAW_DAEMON", ROOT / "target/release/mathdraw-daemon")).resolve()


def intersections(sock, mode):
    for default in [True, False]:
        args = [sys.executable, CASES/"NearTangency.py", "--socket", sock]
        if default:
            args.append("--default")
        if mode == "giac":
            args.append("--symbolic")
        dest = OUT / ("ssi-" + ("default-" if default else "") + mode + ".jsonl")
        with dest.open("w") as log:
            sp.run(args, check=True, stdout=log)
        rows = list(map(json.loads, dest.read_text().splitlines()))
        assert len(rows) == (8 if default else 16)
        assert all(r["status"] == "CurveBranches" and bool(r["backend"]) == (mode=="giac") for r in rows), dest


def render(sock):
    sp.run(["cabal", "exec", "--offline", "--", "ghc", "-package", "mathdraw", "-outputdir", OUT,
            "-o", OUT/"core-edges", CASES/"CoreEdges.hs"], cwd=ROOT, check=True)
    status = {}
    for case in ("flat-control fold-overlap fold-gap-1e-3 fold-gap-1e-8 fold-gap-1e-11 "
                 "sphere-pole sphere-zero-control sphere-seam glass").split():
        folder = OUT / "render" / case
        folder.mkdir(parents=True, exist_ok=True)
        env = dict(os.environ, MATHDRAW_PROBE=case, MATHDRAW_SOCKET=str(sock))
        status[case] = sp.check_output([OUT/"core-edges"], cwd=folder, env=env, text=True).strip()
        ambiguous = case in ("fold-overlap", "fold-gap-1e-11", "sphere-pole")
        assert (status[case].startswith("ERROR AMBIGUOUS_UV") if ambiguous else status[case]=="OK"), status
    (OUT/"core-status.json").write_text(json.dumps(status,indent=2)+"\n")
    sp.run([sys.executable, CASES/"CheckRender.py"], cwd=OUT, check=True)


for mode in ["fallback", "giac"]:
    with TemporaryDirectory() as tmp, (OUT/(mode+".log")).open("w") as log:
        sock = Path(tmp)/"edge.sock"
        env = dict(os.environ)
        if mode == "fallback":
            env["PATH"] = tmp
        proc = sp.Popen([DAEMON,"--socket",sock], env=env, stderr=log)
        try:
            for _ in range(500):
                if sock.is_socket() or proc.poll() is not None:
                    break
                sleep(.01)
            assert sock.is_socket(), log.name
            intersections(sock, mode)
            if mode=="giac" and "--render" in sys.argv:
                render(sock)
        finally:
            proc.terminate()
            proc.wait(timeout=10)
