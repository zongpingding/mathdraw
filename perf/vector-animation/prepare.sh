#!/usr/bin/env bash
# Build an isolated baseline and the current workspace with a shared set of Haskell clients.
set -euo pipefail
out="$PWD/target/mdva-p0"
mkdir -p target
unset CARGO_TARGET_DIR
src=$(mktemp -d "$out-source-XXXXXXXX")
git archive e761de3 Cargo.toml Cargo.lock crates examples/rust | tar -x -C "$src"
mkdir -p "$out"/{base,base-gradient,final,final-long,other,gradient} target/mdva-size target/mug-haskell-example
(
    cd "$src"
    cargo build --locked --release -p mathdraw-daemon
    cargo build --locked --release -p mathdraw-examples --example mug_to_torus
    cp target/release/mathdraw{,-daemon} target/release/examples/mug_to_torus "$out/base/"
    cp target/release/mathdraw{,-daemon} "$out/base-gradient/"
)
cargo build --locked --release -p mathdraw-daemon
cargo build --locked --release -p mathdraw-examples --example mug_to_torus
for dir in final final-long other gradient; do
    cp target/release/mathdraw{,-daemon} "$out/$dir/"
done
cp target/release/examples/mug_to_torus "$out/other/"
(
    cd lab
    cabal build lib:mathdraw-lab
    for name in Shading Deformation; do
        cabal exec -- ghc -O2 -Wall -Werror -fforce-recomp -package mathdraw -package mathdraw-lab \
            -outputdir "../target/mdva-size/build-$name" "../perf/mdva-size/$name.hs" -o "../target/mdva-size/$name"
    done
    cabal exec -- ghc -O2 -Wall -Werror -XHaskell2010 -package mathdraw -package mathdraw-lab \
        -package array -package containers -i../examples/plain/haskell/mug_to_torus \
        -outputdir ../target/mug-haskell-example ../examples/plain/haskell/mug_to_torus/MugToTorus.hs \
        -o ../target/mug-haskell-example/mug
)
