#!/usr/bin/env python3
"""Build Linux x86-64 archives and their SHA-256 inventory."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tarfile
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE_WEB = "https://github.com/zongpingding/mathdraw"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def archive(folder, dest, name):
    path = dest / (name + ".tar.gz")
    with tarfile.open(path, "w:gz") as tar:
        tar.add(folder, arcname=name)
    return f"{digest(path)}  {path.name}\n"


def licenses(share, packages):
    license_dir = share / "licenses"
    shutil.copytree(ROOT / "packaging/licenses", license_dir)
    shutil.copy2(ROOT / "LICENSE", license_dir / "GPL-3.0-or-later.txt")
    records = ["MathDraw: GPL-3.0-or-later",
               "Liberation Sans 1.07.4: https://github.com/liberationfonts/liberation-1.7-fonts"]
    for pkg in packages:
        if not pkg["source"]:
            continue
        key = f'{pkg["name"]}-{pkg["version"]}'
        records.append(f'{key}  {pkg["license"] or pkg["license_file"]}')
        folder = Path(pkg["manifest_path"]).parent
        for path in folder.iterdir():
            if path.is_file() and path.name.upper().startswith(("LICENSE", "COPYING", "NOTICE", "UNLICENSE")):
                shutil.copy2(path, license_dir / f"{key}-{path.name}")
    (share / "THIRD_PARTY.txt").write_text("\n".join(records) + "\n")


def library(share):
    source = ROOT / "haskell"
    output = share / "haskell"
    shutil.copytree(source / "src", output / "src")
    spec = (source / "mathdraw.cabal").read_text().split("\ntest-suite ", 1)[0]
    spec = spec.replace("license:            GPL-3.0-or-later", "license:            GPL-3.0-or-later\nlicense-file:       LICENSE")
    (output / "mathdraw.cabal").write_text(spec)
    shutil.copy2(ROOT / "LICENSE", output / "LICENSE")
    return re.search(r"(?m)^version:\s+([\d.]+)", spec).group(1)


def source_url(path):
    target = ROOT / path.partition("#")[0]
    page = "tree" if target.is_dir() else "blob"
    return f"{SOURCE_WEB}/{page}/main/{path}"


def docs(share):
    output = share / "docs"
    output.mkdir()
    shutil.copytree(ROOT / "docs/assets", output / "assets")
    for source in (ROOT / "docs").glob("*.md"):
        text = source.read_text(encoding="utf-8")
        # Keep links between shipped manuals local. Checkout-only links point to the repository.
        text = re.sub(r"\]\(\.\./((?!assets/animations/)[^\s)]+)\)", lambda m: f"]({source_url(m[1])})", text)
        (output / source.name).write_text(text, encoding="utf-8")


def stage(folder, meta, version):
    share = folder / "share"
    (folder / "bin").mkdir(parents=True)
    template = share / "template"
    shutil.copytree(ROOT / "packaging/template", template)
    # Use the same source as the repository demo targets.
    for filename in ("Quickstart2DDemo.hs", "ChmutovSurfaceDemo.hs"):
        shutil.copy2(ROOT / "examples/plain/haskell" / filename, template)
    shutil.copy2(ROOT / "packaging/install.py", folder)
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    readme = re.sub(r"\]\(((?:review|examples|lab)/[^\s)]+)\)", lambda m: f"]({source_url(m[1])})", readme)
    (share / "README.md").write_text(readme, encoding="utf-8")
    for asset_dir in (Path("assets/animations"), Path("assets/gallery")):
        if (ROOT / asset_dir).is_dir():
            shutil.copytree(ROOT / asset_dir, share / asset_dir)
    shutil.copy2(ROOT / "examples/cas/cas_adapter.py", share)
    docs(share)
    for filename in ("mathdraw", "mathdraw-daemon", "mathdraw-cas-worker"):
        binary = Path(meta["target_directory"]) / "release" / filename
        shutil.copy2(binary, folder / "bin")
    hs = library(share)
    if not re.fullmatch(r"\d+\.\d+\.\d+(?:\.\d+)?", hs):
        raise ValueError(f"Invalid Cabal library version {hs!r}")
    licenses(share, meta["packages"])
    ver_out = subprocess.check_output([str(folder / "bin/mathdraw"), "--version"], text=True).strip()
    m = re.search(r"Core RPC (\d+), CAS (\d+)", ver_out)
    if not m:
        raise ValueError(f"Could not parse protocol versions from mathdraw --version: {ver_out!r}")
    manifest = dict(version=version, haskell=hs, core_rpc=int(m.group(1)), cas=int(m.group(2)), platform="linux-x86_64")
    (share / "manifest.json").write_text(json.dumps(manifest, indent=2))
    inventory = {str(p.relative_to(folder)): digest(p) for base in (share, folder / "bin")
                 for p in sorted(base.rglob("*")) if p.is_file()}
    (folder / "files.json").write_text(json.dumps(inventory, indent=2))
    return hs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "target/dist")
    args = parser.parse_args()
    if (platform.system(), platform.machine()) != ("Linux", "x86_64"):
        parser.error("only Linux x86-64 is supported")
    os.chdir(ROOT)
    subprocess.run(["cargo", "build", "--release", "--workspace", "--locked"], check=True)
    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--offline",
                      "--format-version", "1", "--filter-platform", "x86_64-unknown-linux-gnu"]))
    version = next(p["version"] for p in meta["packages"] if p["name"] == "mathdraw-daemon")
    dest = args.output.resolve()
    dest.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp) / "release"
        hs = stage(folder, meta, version)
        sums = archive(folder, dest, f"mathdraw-{version}-linux-x86_64")
        sums += archive(folder / "share/haskell", dest, f"mathdraw-{hs}")
        (dest / "SHA256SUMS").write_text(sums)
        print(dest, sums, sep="\n")


if __name__ == "__main__":
    main()
