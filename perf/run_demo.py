"""Measure a compiled demo against a fresh daemon and collect its outputs."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import time


def wait_for_daemon(daemon, socket):
    deadline = time.monotonic() + 10
    while not socket.exists():
        if daemon.poll() is not None or time.monotonic() >= deadline:
            raise RuntimeError("Daemon did not start. See profile.log.")
        time.sleep(0.01)


def run(args):
    daemon_path = args.daemon.resolve()
    demo_path = args.demo.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir="/tmp") as temporary, (args.output / "profile.log").open("w") as log:
        socket = Path(temporary) / "shell.sock"
        env = dict(os.environ, MATHDRAW_PROFILE="1", MATHDRAW_SOCKET=str(socket))
        if args.manifold_timing:
            env["MANIFOLD_TIMING"] = "1"
        with subprocess.Popen([daemon_path], cwd=args.output, env=env, stdout=log, stderr=log) as daemon:
            try:
                wait_for_daemon(daemon, socket)
                for iteration in range(args.runs):
                    start = time.monotonic()
                    try:
                        subprocess.run(
                            [demo_path], cwd=args.output, env=env, stdout=log, stderr=log,
                            timeout=args.timeout, check=True,
                        )
                    except subprocess.TimeoutExpired:
                        print(f"run {iteration + 1}: timed out after {args.timeout:g} s")
                        return 124
                    print(f"run {iteration + 1}: {(time.monotonic() - start) * 1000:.1f} ms")
            finally:
                if daemon.poll() is None:
                    daemon.terminate()
                    try:
                        daemon.wait(timeout=2)
                    except subprocess.TimeoutExpired:
                        daemon.kill()
    return 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("daemon", type=Path)
    parser.add_argument("demo", type=Path)
    parser.add_argument("output", type=Path, help="New directory for outputs and profile.log")
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--timeout", type=float, default=120)
    parser.add_argument("--manifold-timing", action="store_true")
    raise SystemExit(run(parser.parse_args()))
