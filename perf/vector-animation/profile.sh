#!/usr/bin/env bash
set -euo pipefail
out="$PWD/target/mdva-p0"
study() {
    MDVA_STUDY="$out/$2.mdva" MDVA_CSV="$out/$1.csv" \
        cargo test --locked --release -p mathdraw-export --lib profile_candidates -- --ignored --nocapture
}
study sample base/review/mug-haskell/sample
study short base/review/mdva-mug-60fps/mug
study spheres base/review/mdva-shading/comparison
study uv 'base/surface(48,1,64)'
study gradient 'base-gradient/surface(80,0,64)'
study rust base/review/mug-to-torus/mug
study full base/review/mug-haskell/full
