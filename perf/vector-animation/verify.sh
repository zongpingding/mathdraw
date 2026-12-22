#!/usr/bin/env bash
# Verify each published animation, including random seeks and the frame directory.
set -euo pipefail
out="$PWD/target/mdva-p0"
pair() {
    local name="$1" before="$out/$2/$4.mdva" after="$out/$3/$4.mdva"
    MDVA_BASE="$before" MDVA_CANDIDATE="$after" \
        cargo test --locked --release -p mathdraw-export --test mdva_pair -- --ignored --nocapture \
        >"$out/$name.rust" 2>&1
    node perf/vector-animation/compare.js "$before" "$after" >"$out/$name.json"
    cat "$out/$name.json"
}
if [[ ${1:-} == full ]]; then
    pair full base final-long review/mug-haskell/full
    exit
fi
pair short base final review/mdva-mug-60fps/mug
pair sample base final review/mug-haskell/sample
pair spheres base other review/mdva-shading/comparison
pair uv base other 'surface(48,1,64)'
pair gradient base-gradient gradient 'surface(80,0,64)'
pair rust base other review/mug-to-torus/mug
