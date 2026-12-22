"""Create isolated HTML controls, leaving original players and MDVA payloads untouched."""
from pathlib import Path
import hashlib
import subprocess


OUT = Path("target/mdva-mug-study")
OUT.mkdir(parents=True, exist_ok=True)
PLAYER_PATH = Path("crates/mathdraw-export/src/html_anim/player.js")
PLAYER = PLAYER_PATH.read_bytes().strip()
RUST_CURRENT = Path("target/mdva-p0/other/review/mug-to-torus/mug.html")
RUST_ARCHIVE = Path("review/mug-to-torus/mug.html")
HASKELL_FULL = Path("target/mdva-p0/final-long/review/mug-haskell/full.html")
ORIGINAL = Path("review/mdva-p0/mug-1200.html")
if not ORIGINAL.exists():
    ORIGINAL = HASKELL_FULL
BASE = "target/mdva-p0/base/review/mug-haskell/full.mdva"


def variant(name, old, new, page=ORIGINAL):
    assert PLAYER.count(old) == 1
    with page.open("rb") as source, (OUT / (name + ".html")).open("wb") as dest:
        prefix = page.stat().st_size - len(PLAYER) - 500
        remaining = prefix
        while remaining:
            part = source.read(min(remaining, 1024 * 1024))
            assert part
            dest.write(part)
            remaining -= len(part)
        tail = source.read()
        assert tail.count(PLAYER) == 1
        dest.write(tail.replace(old, new))


def reconstruct_archive():
    # The old self-contained file has exactly the same wrapper and payload.
    previous = subprocess.check_output(["git","show","92d7d88:"+str(PLAYER_PATH)]).strip()
    variant("original", PLAYER, previous, RUST_CURRENT)
    with (OUT / "original.html").open("rb") as f:
        sha = hashlib.file_digest(f, "sha256").hexdigest()
    assert sha == "bfebcc37c2a72f77116f7694a0d60204e7924454926ffea7a0a889bde302ddbd"


def main():
    if not RUST_ARCHIVE.exists():
        reconstruct_archive()
    subprocess.run(["target/release/mathdraw", "wrap-html", BASE,
                    str(OUT / "haskell-before.html"), "--title", "Mug ↔ Torus"], check=True)
    start = PLAYER.index(b"  function decodeBase64(b64)")
    end = PLAYER.index(b"  async function bootBrowserPlayer", start)
    variant("native", PLAYER[start:end],
            b"  function decodeBase64(b64) { return Uint8Array.fromBase64(b64); }\n\n")
    variant("stream", b"if (!supportsDeflateRawStream())",
            b'if (typeof DecompressionStream !== "function")')


if __name__ == "__main__":
    main()
