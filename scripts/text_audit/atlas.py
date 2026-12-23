"""Run both PDF atlas clients against a private socket, retaining each output."""
from pathlib import Path
import os
import shutil
import subprocess

from session import CORE_RPC_VERSION, daemon
from lifecycle import DEST

with daemon(Path("target/release/mathdraw-daemon"),CORE_RPC_VERSION,DEST/"atlas.log") as rpc:
    env = dict(os.environ,MATHDRAW_SOCKET=rpc.conn.getpeername())
    rpc.conn.shutdown(2)
    rpc.disconnected = True
    for program in ("core-phase35-wrap-demo","phase35-wrap-demo"):
        subprocess.run(["cabal","run","--offline","exe:"+program],env=env,check=True)
        for ext in (".pdf",".svg"):
            shutil.copyfile(Path("review")/("phase35_wrap_demo"+ext),DEST/(program+ext))
        subprocess.run(["qpdf","--check",DEST/(program+".pdf")],check=True)
