"""Exercise the public Haskell client against a private Unix socket."""
import subprocess
from pathlib import Path
from session import CORE_RPC_VERSION, daemon

out = Path("target/text-audit/after")
with daemon(Path("target/debug/mathdraw-daemon"),CORE_RPC_VERSION,out/"proof.log") as rpc:
    path = rpc.conn.getpeername()
    rpc.conn.shutdown(2)
    rpc.disconnected = True
    subprocess.run([out/"proof",path,out],check=True,timeout=30)
subprocess.run(["qpdf","--check",out/"outlines.pdf"],check=True)
