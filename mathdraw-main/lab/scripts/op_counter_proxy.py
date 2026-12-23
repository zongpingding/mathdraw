#!/usr/bin/env python3
"""Test-only Unix-socket forwarding proxy for MathDraw Experiment A.

Reads 4-byte big-endian length-prefixed MessagePack request frames, extracts ONLY the
top-level "op" string (without logging any user geometry payload), forwards bytes
verbatim to the real mathdraw-daemon, and writes a JSON op-count summary on exit.
"""
import argparse
import json
import os
import signal
import socket
import struct
import sys
import threading
from collections import Counter


def decode_mp_str(buf: bytes, off: int):
    b = buf[off]
    if 0xA0 <= b <= 0xBF:
        n = b & 0x1F
        return buf[off + 1 : off + 1 + n].decode("utf-8", errors="replace"), off + 1 + n
    if b == 0xD9:
        n = buf[off + 1]
        return buf[off + 2 : off + 2 + n].decode("utf-8", errors="replace"), off + 2 + n
    if b == 0xDA:
        n = struct.unpack(">H", buf[off + 1 : off + 3])[0]
        return buf[off + 3 : off + 3 + n].decode("utf-8", errors="replace"), off + 3 + n
    if b == 0xDB:
        n = struct.unpack(">I", buf[off + 1 : off + 5])[0]
        return buf[off + 5 : off + 5 + n].decode("utf-8", errors="replace"), off + 5 + n
    return None, off


def extract_op(payload: bytes) -> str:
    """Fast scan of top-level MessagePack map for the string key 'op'."""
    if not payload:
        return "<empty>"
    # In MathDraw Core, 'op' is always the first key in the top-level MpMap,
    # or appears shortly after the map header. Scan only map header + first key
    # or fallback to byte pattern b'\xa2op' followed by a msgpack string.
    b0 = payload[0]
    if 0x80 <= b0 <= 0x8F:
        off = 1
    elif b0 == 0xDE:
        off = 3
    elif b0 == 0xDF:
        off = 5
    else:
        return "<non-map>"
    key, next_off = decode_mp_str(payload, off)
    if key == "op" and next_off < len(payload):
        val, _ = decode_mp_str(payload, next_off)
        if val is not None:
            return val
    idx = payload.find(b"\xa2op")
    if idx != -1 and idx + 3 < len(payload):
        val, _ = decode_mp_str(payload, idx + 3)
        if val is not None:
            return val
    return "<unknown>"


def recv_exact(sock: socket.socket, n: int) -> bytes:
    chunks = []
    rem = n
    while rem > 0:
        data = sock.recv(rem)
        if not data:
            return b""
        chunks.append(data)
        rem -= len(data)
    return b"".join(chunks)


def handle_client(client: socket.socket, upstream_path: str, counts: Counter, lock: threading.Lock):
    upstream = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        upstream.connect(upstream_path)
        while True:
            hdr = recv_exact(client, 4)
            if not hdr:
                break
            length = struct.unpack(">I", hdr)[0]
            payload = recv_exact(client, length)
            if not payload:
                break
            op = extract_op(payload)
            with lock:
                counts[op] += 1
            upstream.sendall(hdr + payload)
            rhdr = recv_exact(upstream, 4)
            if not rhdr:
                break
            rlen = struct.unpack(">I", rhdr)[0]
            rpayload = recv_exact(upstream, rlen)
            if not rpayload:
                break
            client.sendall(rhdr + rpayload)
    finally:
        client.close()
        upstream.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--listen", required=True)
    parser.add_argument("--upstream", required=True)
    parser.add_argument("--report", required=True)
    args = parser.parse_args()

    if os.path.exists(args.listen):
        os.unlink(args.listen)

    counts = Counter()
    lock = threading.Lock()
    stop_flag = threading.Event()

    def on_signal(_signum, _frame):
        stop_flag.set()

    signal.signal(signal.SIGTERM, on_signal)
    signal.signal(signal.SIGINT, on_signal)

    srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    srv.bind(args.listen)
    srv.listen(16)
    srv.settimeout(0.2)

    try:
        while not stop_flag.is_set():
            try:
                cli, _ = srv.accept()
            except socket.timeout:
                continue
            t = threading.Thread(target=handle_client, args=(cli, args.upstream, counts, lock), daemon=True)
            t.start()
    finally:
        srv.close()
        if os.path.exists(args.listen):
            os.unlink(args.listen)
        with open(args.report, "w", encoding="utf-8") as f:
            json.dump(dict(counts), f, indent=2, sort_keys=True)


if __name__ == "__main__":
    main()
