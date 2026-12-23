#!/bin/sh
set -eu
mkdir -p target/core-audit
set --
for d in target/release/deps target/release/build/*/*/out; do
    if [ -d "$d" ]; then set -- "$@" -L "dependency=$d"; fi
done
rustc "$@" --edition=2021 -O perf/core-audit/cases/field.rs --extern mathdraw_core=target/release/libmathdraw_core.rlib -o target/core-audit/field
rustc "$@" --edition=2021 -O perf/core-audit/cases/fields-extra.rs --extern mathdraw_core=target/release/libmathdraw_core.rlib -o target/core-audit/fields-extra
target/core-audit/fields-extra
for args in '80 1' '80 4' '3 1'; do
    echo "n threads = $args"
    /usr/bin/time -f 'peak_kib=%M elapsed_s=%e' target/core-audit/field $args
done
