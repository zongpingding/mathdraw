#!/usr/bin/env python3
"""Minimal MathDraw CAS v2 proxy. Replace the worker call with a local CAS binding."""
import json
import os
import subprocess
import sys


def main():
    binary = os.environ.get("MATHDRAW_CAS_WORKER", "mathdraw-cas-worker")
    with subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as worker:
        for line in sys.stdin.buffer:
            worker.stdin.write(line)
            worker.stdin.flush()
            reply = json.loads(worker.stdout.readline())
            if json.loads(line)["op"] == "hello" and reply["ok"]:
                reply["result"]["backend"] = "example-giac"
            print(json.dumps(reply, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
