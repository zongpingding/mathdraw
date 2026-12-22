#!/usr/bin/env bash
# Repeat the 20-frame export in both orders with a fresh daemon for each measurement.
set -euo pipefail
out="$PWD/target/mdva-p0"
for name in base final final base; do
    dest=$(mktemp -d "$out/timing-XXXXXXXX")
    cp "$out/$name"/mathdraw{,-daemon} "$dest/"
    echo "$name"
    bash perf/vector-animation/run.sh "${dest##*/}" sample
    for ext in mdva html; do
        cmp "$dest/review/mug-haskell/sample.$ext" "$out/$name/review/mug-haskell/sample.$ext"
    done
done
