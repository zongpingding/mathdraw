#!/usr/bin/env bash
# Run from the repository root with the workspace binaries and lab dependencies installed.
set -euo pipefail
base="$PWD"
case "${1:-}" in
    "") out="$base/target/mdva-size-current" ;;
    --historical)
        if grep -q CAP_FRAME_DELTA crates/mathdraw-export/src/mdva/types.rs; then
            echo "Historical prototypes require baseline 0826dab. See perf/mdva-size/README.md." >&2
            exit 2
        fi
        out="$base/target/mdva-size" ;;
    *) echo "Usage: $0 [--historical]" >&2; exit 2 ;;
esac
sources="$base/perf/mdva-size"
mkdir -p "$out/review/mdva-shading"
cargo build --release --locked -p mathdraw-daemon
(
    cd lab
    cabal build --offline lib:mathdraw-lab
    for src in Shading Deformation; do
        cabal exec --offline -- ghc -O2 -Wall -Werror -fforce-recomp -package mathdraw -package mathdraw-lab \
            -outputdir "$out" "$sources/$src.hs" -o "$out/$src"
    done
)
(
    cd "$out"
    export MATHDRAW_BIN="$base/target/release/mathdraw"
    export MATHDRAW_SOCKET="$out/daemon-$$.sock"
    "$base/target/release/mathdraw-daemon" --socket "$MATHDRAW_SOCKET" &
    server=$!
    trap 'kill "$server" 2>/dev/null || true' EXIT
    for attempt in {1..100}; do
        if [[ -S "$MATHDRAW_SOCKET" ]]; then break; fi
        sleep 0.05
    done
    [[ -S "$MATHDRAW_SOCKET" ]] || { echo "Daemon did not start" >&2; exit 1; }
    ./Shading
    ./Deformation '(20,1,64)' '(24,1,64)' '(24,1,16)' '(28,1,64)' '(32,1,64)' '(40,1,64)' \
        '(48,0,64)' '(48,1,16)' '(48,1,64)' '(64,1,64)'
)
if [[ -z "${1:-}" ]]; then
    wc -c "$out"/review/mdva-shading/comparison.{mdva,html} "$out"/surface*.{mdva,html}
    node "$sources/reuse.js" "$out/surface(48,1,64).mdva" "$out/surface(32,1,64).mdva"
    exit 0
fi
python3 -B "$sources/study.py" "$out/review/mdva-shading/comparison.mdva" "$out"/surface*.mdva >"$out/study.jsonl"
python3 -B "$sources/anchor.py"
node "$sources/verify.js"
node "$sources/edges.js" 24 28 32 48
node "$sources/reuse.js" "$out/surface(48,1,64).mdva" "$out/surface(32,1,64).mdva"
