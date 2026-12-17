"""Build a standalone Rust experiment using the workspace's release artifacts."""
import argparse
from pathlib import Path
import subprocess


def compile_experiment(experiment):
    folder = Path(__file__).resolve().parent
    release = Path("target/release")
    libraries = [release / "deps", *sorted((release / "build").glob("*/*/out"))]
    source = folder / f"{experiment}.rs"
    externs = []
    if experiment != "corners":
        boolean = Path("crates/mathdraw-core/src/operations/boolean.rs").read_text()
        boolean = boolean.split("/// Splits a watertight mesh by plane")[0]
        boolean = boolean.replace("use serde::{Deserialize, Serialize};", "")
        boolean = boolean.replace(", Serialize, Deserialize", "").replace("crate::", "mathdraw_core::")
        driver = folder / f"{experiment}_driver.rs"
        driver.write_text(boolean + source.read_text())
        source = driver
        manifold = [p for d in libraries for p in d.glob("libmanifold_rust-*.rlib")]
        if len(manifold) != 1:
            raise SystemExit("Expected one release manifold-rust rlib. Use a fresh Cargo build directory.")
        externs = [
            "--extern", f"mathdraw_core={release / 'libmathdraw_core.rlib'}",
            "--extern", f"manifold_rust={manifold[0]}",
        ]
    errors = []
    for glam in (p for d in libraries for p in d.glob("libglam-*.rlib")):
        result = subprocess.run(
            [
                "rustc", "--edition=2021", "-O", "-Awarnings", str(source),
                "-o", str(folder / experiment), "--extern", f"glam={glam}",
                *externs, *(f"-Ldependency={d}" for d in libraries if d.is_dir()),
            ],
            capture_output=True, text=True,
        )
        if result.returncode == 0:
            return
        errors.append(result.stderr)
    raise SystemExit("\n".join(errors) or "No release glam rlib was found.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("experiment", choices=["bench", "rings", "corners"])
    compile_experiment(parser.parse_args().experiment)
