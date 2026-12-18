#!/bin/bash
# Run from the checkout. Pass an existing baseline release directory to reuse a build.
set -euo pipefail
out=${OUT:-target/final/comparison}
mkdir -p "$out"
base=${1:-}
if [[ -z "$base" ]]; then
    work=$(mktemp -d "$out/base.XXXXXXXX")
    git archive 38b75912e186b5e56f76f1ea323f40b2f7398367 | tar -x -C "$work"
    examples=crates/mathdraw-core/examples
    cp "$examples/kernel_bench.rs" "$work/$examples/"
    sed -i '/^    bench();/a\    clipped_hlr();' "$work/$examples/primitive_bench.rs"
    sed -n '/^fn clipped_hlr()/,$p' "$examples/primitive_bench.rs" | sed 's/render_2d(VP).unwrap()/render_2d(VP)/g' >> "$work/$examples/primitive_bench.rs"
    cargo build --manifest-path "$work/Cargo.toml" --target-dir "$work/target" --locked --release --workspace --bins --examples
    base=$work/target/release
fi
now=${CARGO_TARGET_DIR:-target}/release
cargo build --locked --release --workspace --bins --examples
for i in 0 1 2 3 4 5; do
    order=(before after)
    if ((i%2)); then order=(after before); fi
    for version in "${order[@]}"; do
        path=$base
        if [[ "$version" == after ]]; then path=$now; fi
        for prog in kernel_bench primitive_bench; do
            /usr/bin/time -f 'wall_s=%e rss_kb=%M' "$path/examples/$prog" > "$out/$version-$prog-$i" 2>&1
        done
    done
done
for version in before after; do
    path=$base
    if [[ "$version" == after ]]; then path=$now; fi
    /usr/bin/time -f 'wall_s=%e rss_kb=%M' python3 perf/finalization/rpc_bench.py "$path" > "$out/$version-rpc" 2>&1
done
