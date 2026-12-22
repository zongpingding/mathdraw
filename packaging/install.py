#!/usr/bin/env python3
"""Install, switch or remove an unpacked MathDraw release."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def checked_version(name):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[a-zA-Z0-9.-]+)?", name):
        raise ValueError(f"Invalid release version {name}")
    return name


def locations(prefix, version):
    return {"bin": prefix / "libexec/mathdraw" / version,
            "share": prefix / "share/mathdraw" / version}


def verify(roots, inventory):
    files = {}
    for key, expected in inventory.items():
        category, name = key.split("/", 1)
        if Path(name).is_absolute() or ".." in Path(name).parts:
            raise ValueError(f"Invalid release path {name}")
        root = roots[category]
        path = root / name
        if root.is_symlink() or path.resolve() != path or digest(path) != expected:
            raise ValueError(f"Checksum or path mismatch for {path}")
        files[key] = path
    return files


def active(entry):
    if not entry.is_symlink():
        if entry.exists():
            raise FileExistsError(f"Refusing to replace {entry}")
        return None
    target = Path(os.readlink(entry))
    version = checked_version(target.parent.name)
    if target != Path("../libexec/mathdraw") / version / "mathdraw":
        raise FileExistsError(f"Unmanaged link {entry}")
    return version


def activate(entry, version, roots, strict):
    binary = roots["bin"] / "mathdraw"
    subprocess.run([binary, "--check"] + (["--strict"] if strict else []), check=True)
    entry.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=entry.parent) as tmp:
        link = Path(tmp) / "mathdraw"
        link.symlink_to(os.path.relpath(binary, entry.parent))
        link.replace(entry)
    print(f"Active MathDraw {version} at {entry}. Restart any running daemon.")


def install(prefix, source, version, entry, strict):
    roots = locations(prefix, version)
    inventory = json.loads((source / "files.json").read_text())
    files = verify({k: source / k for k in roots}, inventory)
    if any(os.path.lexists(root) for root in roots.values()):
        raise FileExistsError(f"Version {version} already present. Use --activate or --uninstall.")
    prefix.mkdir(parents=True, exist_ok=True)
    published = []
    try:
        with tempfile.TemporaryDirectory(dir=prefix) as tmp:
            for key, path in files.items():
                target = Path(tmp) / key
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(path, target)
            shutil.copy2(source / "files.json", Path(tmp) / "share/files.json")
            for key, root in roots.items():
                root.parent.mkdir(parents=True, exist_ok=True)
                (Path(tmp) / key).rename(root)
                published.append(root)
        verify(roots, inventory)
        activate(entry, version, roots, strict)
    except BaseException:
        if active(entry) != version:
            for path in published:
                shutil.rmtree(path)
        raise


def uninstall(entry, version, current, receipt, files, roots):
    if current == version:
        entry.unlink()
    for path in [*files.values(), receipt]:
        path.unlink()
    folders = {p for path in files.values() for p in path.parents
               if any(p == root or root in p.parents for root in roots.values())}
    for path in sorted(folders, key=lambda p: len(p.parts), reverse=True):
        if not any(path.iterdir()):
            path.rmdir()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prefix", type=Path, default=Path.home() / ".local")
    parser.add_argument("--strict", action="store_true")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--activate", metavar="VERSION")
    action.add_argument("--uninstall", metavar="VERSION")
    args = parser.parse_args()
    prefix = args.prefix.expanduser().resolve()
    entry = prefix / "bin/mathdraw"
    current = active(entry)
    if not (args.activate or args.uninstall):
        source = Path(__file__).resolve().parent
        manifest = json.loads((source / "share/manifest.json").read_text())
        install(prefix, source, checked_version(manifest["version"]), entry, args.strict)
        return
    version = checked_version(args.activate or args.uninstall)
    roots = locations(prefix, version)
    receipt = roots["share"] / "files.json"
    files = verify(roots, json.loads(receipt.read_text()))
    if args.activate:
        activate(entry, version, roots, args.strict)
    else:
        uninstall(entry, version, current, receipt, files, roots)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
