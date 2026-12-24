#!/usr/bin/env python3
"""Exercise the actual distribution in a disposable prefix, outside the checkout."""
import json
import os
from pathlib import Path
import subprocess
import pty
import shutil
import sys
import tempfile
import time
from xml.etree import ElementTree

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from text_audit.session import CAS_PROTOCOL_VERSION, CORE_RPC_VERSION


def run(*cmd, code=0, env=None, cwd=None):
    result = subprocess.run(cmd, capture_output=True, text=True, env=env, cwd=cwd, timeout=180)
    if result.returncode != code:
        raise RuntimeError(f"{cmd} returned {result.returncode}\n{result.stdout}\n{result.stderr}")
    return result.stdout


def installed_rpc(path, symbolic):
    import socket
    import struct
    import msgpack

    def request(op, **fields):
        body = msgpack.packb(dict(op=op, **fields), use_bin_type=True)
        stream.sendall(struct.pack(">I", len(body)) + body)
        length, = struct.unpack(">I", incoming.read(4))
        assert 0 < length <= 256 * 1024 * 1024
        return msgpack.unpackb(incoming.read(length), raw=False)

    with socket.socket(socket.AF_UNIX) as stream:
        stream.settimeout(15)
        stream.connect(str(path))
        with stream.makefile("rb") as incoming:
            assert request("RequireProtocol", version=CORE_RPC_VERSION - 1)["error"]["code"] == "PROTOCOL_MISMATCH"
            assert request("RequireProtocol", version=CORE_RPC_VERSION)["status"] == "Ok"
            assert request("BeginScope")["status"] == "Ok"
            sphere = dict(center=[0., 0., 0.], radius=1., u_segs=24, v_segs=12)
            mesh = request("RegisterPrimitive", spec={"Sphere": sphere})
            assert mesh["status"] == "Handle", mesh
            reg = request(
                "RegionFromPath",
                fill_rule="NonZero",
                cmds=[
                    {"op": "MoveTo", "x": 0.0, "y": 0.0},
                    {"op": "LineTo", "x": 1.0, "y": 0.0},
                    {"op": "LineTo", "x": 1.0, "y": 1.0},
                    {"op": "LineTo", "x": 0.0, "y": 1.0},
                    {"op": "Close"},
                ],
            )
            assert reg["status"] == "Handle", reg
            reg_planar = request("RegisterRegion", region=reg["handle"])
            assert reg_planar["status"] == "Handle", reg_planar
            reg_legacy = request("RegisterRegion", region=reg["handle"], extrusion=None)
            assert reg_legacy["status"] == "Err", reg_legacy
            reg_ext = request(
                "RegisterExtrude",
                region=reg["handle"],
                extrusion=dict(height=1.0, v_segs=1, capped=True),
            )
            assert reg_ext["status"] == "Handle" and reg_ext["handle"] != reg_planar["handle"], reg_ext
            prof = [[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 0.0]]
            rev_open = request(
                "RegisterRevolve",
                profile_rz=prof,
                angle_range=[0.0, 3.141592653589793],
                u_segs=12,
                opts=dict(clamp_full_turn=True, closed_v=True, cap_ends=False),
            )
            rev_cap = request(
                "RegisterRevolve",
                profile_rz=prof,
                angle_range=[0.0, 3.141592653589793],
                u_segs=12,
                opts=dict(clamp_full_turn=True, closed_v=True, cap_ends=True),
            )
            assert rev_open["status"] == "Handle" and rev_cap["status"] == "Handle"
            assert rev_open["handle"] != rev_cap["handle"], (rev_open, rev_cap)
            assert request("EndScope", transfer=[])["status"] == "Ok"
            args = dict(eq1="x*y", eq2="z", grid_res=8, bbox_min=[-1.] * 3,
                        bbox_max=[1.] * 3, timeout_ms=5000, require_symbolic=True)
            result = request("IntersectSurfaces", **args)
            if symbolic:
                assert result["status"] == "CurveBranches" and result["backend"], result
                assert result["completeness"] in ("exact", "candidates_only")
                assert result["singularities"] == [[0., 0., 0.]]
            else:
                assert result["status"] == "Err", result
                assert result["error"]["code"] == "SSI_SYMBOLIC_UNAVAILABLE", result
                args["require_symbolic"] = False
                result = request("IntersectSurfaces", **args)
                assert result["status"] == "CurveBranches" and result["fallback_reason"], result
                assert result["backend"] is None and result["completeness"] is None
            print("installed RPC", path.name, mesh["handle"], result["backend"], result["completeness"])
            assert request("EndSession")["status"] == "Ok"


def unavailable_rpc(cli, root, env):
    path = root / "no-cas.sock"
    child = subprocess.Popen([cli, "daemon", "--socket", path, "--cas-adapter", "/bin/false"], env=env)
    try:
        for _ in range(100):
            if path.is_socket():
                break
            time.sleep(0.05)
        installed_rpc(path, False)
    finally:
        child.terminate()
        child.wait(timeout=5)
    assert not path.exists()


def check_required_giac(cli, root):
    # Restore the genuine solver path solely inside the selected adapter.
    proxy = root / "working-adapter"
    proxy.write_text('#!/bin/sh\nexport PATH="$REAL_PATH"\nexec "$WORKER"\n')
    proxy.chmod(0o700)
    env = dict(os.environ, PATH=str(root), REAL_PATH=os.environ["PATH"], TERM="xterm",
               WORKER=str(cli.resolve().with_name("mathdraw-cas-worker")))
    env.pop("NO_COLOR", None)
    log = run(cli, "--check", "--cas-adapter", proxy, env=env, code=1)
    assert "[PASS] Symbolic / Adapter" in log and "[FAIL] Symbolic / Giac" in log
    assert "\x1b[" not in log
    # Lazy CAS startup: daemon starts and listens even when Giac is absent from PATH.
    path = root / "no-giac.sock"
    lazy_daemon = subprocess.Popen([cli, "daemon", "--socket", path, "--cas-adapter", proxy], env=env)
    try:
        for _ in range(100):
            if path.exists():
                break
            time.sleep(0.05)
        assert path.is_socket()
        installed_rpc(path, True)
    finally:
        lazy_daemon.terminate()
        lazy_daemon.wait(timeout=5)
    assert not path.exists()
    unavailable_rpc(cli, root, env)
    for no_color in [False, True]:
        if no_color:
            env["NO_COLOR"] = "1"
        master, slave = pty.openpty()
        try:
            result = subprocess.run([cli, "--check"], env=env, stdout=slave,
                                    stderr=subprocess.DEVNULL, timeout=20)
            assert result.returncode == 1
            assert (b"\x1b[" in os.read(master, 4096)) != no_color
        finally:
            os.close(master)
            os.close(slave)


def check_quickstart(share, root, env):
    project = root / "quickstart"
    shutil.copytree(share / "template", project)
    shutil.copytree(share / "haskell", project / "mathdraw")
    for target, output in (
        ("quickstart-2d-demo", "quickstart_2d_demo"),
        ("chmutov-surface-demo", "chmutov_surface_demo"),
    ):
        run("cabal", "run", "--offline", f"exe:{target}", cwd=project, env=env)
        pdf = project / "review" / f"{output}.pdf"
        svg = pdf.with_suffix(".svg")
        assert pdf.read_bytes().startswith(b"%PDF-")
        if target=="quickstart-2d-demo":
            assert b"/FontFile2" in pdf.read_bytes() and b"/ToUnicode" in pdf.read_bytes()
        assert ElementTree.parse(svg).getroot().tag == "{http://www.w3.org/2000/svg}svg"


def check_runtime(cli, share, root):
    socket = root / "old.sock"
    daemon = subprocess.Popen([cli, "daemon", "--socket", socket])
    try:
        for _ in range(100):
            if socket.exists():
                break
            time.sleep(0.05)
        assert socket.is_socket()
        installed_rpc(socket, True)
        env = dict(os.environ, MATHDRAW_SOCKET=str(socket), NO_COLOR="1",
                   MATHDRAW_CAS_WORKER=str(cli.resolve().with_name("mathdraw-cas-worker")))
        log = run(cli, "--check", "--strict", "--cas-adapter", share / "cas_adapter.py", env=env)
        print(log)
        assert "10 passed" in log and "\x1b[" not in log and daemon.poll() is None
        check_quickstart(share, root, env)
        run(cli, "daemon", "--socket", socket, env=env, code=1)
        run(cli, "--check", "--color", "invalid", code=2)
        run(cli, "daemon", "--check", code=2)
        # Failing adapter still allows lazy daemon startup; strict health check fails closed.
        bad_sock = root / "bad.sock"
        bad_daemon = subprocess.Popen([cli, "daemon", "--socket", bad_sock, "--cas-adapter", "/bin/false"])
        try:
            for _ in range(100):
                if bad_sock.exists():
                    break
                time.sleep(0.05)
            assert bad_sock.is_socket()
            installed_rpc(bad_sock, True)
        finally:
            bad_daemon.terminate()
            bad_daemon.wait(timeout=5)
        assert not bad_sock.exists()
        broken = root / "typst"
        broken.symlink_to("/bin/false")
        missing = dict(env, PATH=str(root) + os.pathsep + env["PATH"])
        assert "[WARN] Typesetting / Typst" in run(cli, "--check", env=missing)
        assert "[FAIL] Typesetting / Typst" in run(cli, "--check", "--strict", env=missing, code=1)
        broken.unlink()
        log = run(cli, "--check", "--cas-adapter", "/bin/false", "--color", "always", env=env, code=1)
        assert "\x1b[31m[FAIL]" in log and "\x1b[32m[PASS]" in log
        log = run(cli, "--check", "--color", "always", env=dict(env, PATH=str(root)), code=1)
        assert "\x1b[33m[WARN]" in log and "[FAIL]" in log and "[SKIP]" in log
    finally:
        daemon.terminate()
        daemon.wait(timeout=5)
    assert not socket.exists()


def check_package(root, folder):
    prefix = root / "my prefix"
    cmd = ["python3", folder / "install.py", "--prefix", prefix]
    version = json.loads((folder / "share/manifest.json").read_text())["version"]
    share = prefix / "share/mathdraw" / version
    cli = prefix / "bin/mathdraw"
    print(run(*cmd, "--strict"))
    check_runtime(cli, share, root)
    check_required_giac(cli, root)
    manifest = share / "manifest.json"
    original = manifest.read_bytes()
    parsed_manifest = json.loads(original)
    assert parsed_manifest["core_rpc"] == CORE_RPC_VERSION
    assert parsed_manifest["cas"] == CAS_PROTOCOL_VERSION
    version_out = run(cli, "--version")
    assert f"Core RPC {CORE_RPC_VERSION}, CAS {CAS_PROTOCOL_VERSION})" in version_out
    try:
        for field in ("cas", "core_rpc"):
            tampered = dict(parsed_manifest)
            tampered[field] = parsed_manifest[field] + 1
            manifest.write_text(json.dumps(tampered))
            assert "incompatible manifest" in run(cli, "--check", code=1)
            run(*cmd, "--activate", version, code=1)
    finally:
        manifest.write_bytes(original)
    previous = cli.readlink()
    cli.unlink()
    cli.symlink_to("../libexec/mathdraw/0.0.0/mathdraw")
    run(*cmd, "--activate", version)
    assert cli.readlink() == previous
    user_file = share / "my-drawing.hs"
    user_file.write_text("keep")
    run(*cmd, "--uninstall", version)
    assert not cli.is_symlink() and user_file.read_text() == "keep"
    user_file.unlink()
    share.rmdir()
    empty = root / "empty"
    empty.mkdir()
    run(sys.executable, *cmd[1:], env=dict(os.environ, PATH=str(empty)), code=1)
    assert not cli.is_symlink() and not (prefix / "libexec/mathdraw" / version).exists()


def main():
    dist = Path(__file__).resolve().parents[2] / "target/dist"
    subprocess.run(["sha256sum", "-c", "SHA256SUMS"], check=True, cwd=dist)
    archive = next(dist.glob("mathdraw-*-linux-x86_64.tar.gz"))
    with tempfile.TemporaryDirectory(prefix="md-") as temp:
        root = Path(temp)
        os.chdir(root)
        run("tar", "-xzf", archive)
        check_package(root, root / archive.name.removesuffix(".tar.gz"))
    print("Release checks passed")


if __name__ == "__main__":
    main()
