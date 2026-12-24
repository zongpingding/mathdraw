"""Run a private daemon and measure real MessagePack round trips."""
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter_ns, sleep
import os
import socket
import struct
import subprocess

import msgpack

CORE_RPC_VERSION = 11
CAS_PROTOCOL_VERSION = 2


class Session:
    def __init__(self, conn, stream, pid):
        self.conn, self.stream, self.pid = conn, stream, pid
        self.calls = 0
        self.disconnected = False

    def request(self, op, **fields):
        body = msgpack.packb(dict(op=op, **fields), use_bin_type=True)
        self.conn.sendall(struct.pack(">I", len(body)) + body)
        self.calls += 1
        size, = struct.unpack(">I", self.stream.read(4))
        assert 0 < size <= 256 * 1024 * 1024
        return msgpack.unpackb(self.stream.read(size), raw=False)

    def __call__(self, op, **fields):
        response = self.request(op, **fields)
        assert response["status"] != "Err", (op, response)
        return response

    def peak_kib(self):
        lines = Path(f"/proc/{self.pid}/status").read_text().splitlines()
        return int(next(row.split()[1] for row in lines if row.startswith("VmHWM:")))


@contextmanager
def daemon(binary, version, log, budget=512):
    start = perf_counter_ns()
    with TemporaryDirectory() as tmp, log.open("wb") as errors:
        path = Path(tmp) / "audit.sock"
        args = [binary, "--socket", path, "--max-cache-mb", str(budget)]
        child = subprocess.Popen(args, env=dict(os.environ, MATHDRAW_PROFILE="1"), stderr=errors)
        try:
            with socket.socket(socket.AF_UNIX) as conn:
                conn.settimeout(60)
                connect(conn, path, child)
                with conn.makefile("rb") as stream:
                    rpc = Session(conn, stream, child.pid)
                    rpc("RequireProtocol", version=version)
                    rpc.version = version
                    rpc.startup_ms = (perf_counter_ns() - start) / 1e6
                    yield rpc
                    if not rpc.disconnected:
                        rpc("EndSession")
        finally:
            child.terminate()
            child.wait(timeout=10)


def connect(conn, path, child):
    for _ in range(500):
        assert child.poll() is None, "daemon exited before handshake"
        try:
            conn.connect(str(path))
            return
        except (FileNotFoundError, ConnectionRefusedError):
            sleep(.002)
    raise TimeoutError(path)


def stamp(asset, x, y):
    return dict(x_pt=x, y_pt=y, width_pt=asset["width_pt"], height_pt=asset["height_pt"],
                asset=asset["handle"])


def overlay_layer(items=(), stamps=()):
    nodes = [dict(kind="Path", item=item) for item in items]
    nodes.extend(dict(kind="Stamp", stamp=s) for s in stamps)
    return dict(nodes=nodes)


def panel(rpc, stamps, w, h):
    # The historical text and stroke benchmarks use archived binaries.
    layer = dict(stamps=stamps) if rpc.version < 8 else overlay_layer(stamps=stamps)
    return rpc("Render2DOverlay", viewport_pt=[w, h], layer=layer)["diagram"]


COLOR = dict(r=.125, g=.25, b=.625, a=.75)
