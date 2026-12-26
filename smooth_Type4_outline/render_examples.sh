#!/usr/bin/env bash
# From the repository root, use freshly built executables and a private local socket.
set -euo pipefail
dir=$(mktemp -d /tmp/mathdraw-type4.XXXXXXXX)
export MATHDRAW_SOCKET="$dir/daemon.sock" TMPDIR="$dir"
dest_default=smooth_Type4_outline/after
dest=${1:-$dest_default}
mkdir -p "$dest"
MATHDRAW_PROFILE=1 target/release/mathdraw-daemon --socket "$MATHDRAW_SOCKET" > "$dir/profile.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
for i in {1..200}; do
    [[ -S "$MATHDRAW_SOCKET" ]] && break
    sleep .025
done
echo "Profile log in $dir/profile.log"
"$(cabal list-bin exe:core-type4-clip-stress-demo)"
cp review/type4_clip_stress_demo.pdf "$dest/stress.pdf"
"$(cabal list-bin exe:chmutov-surface-demo)"
cp review/chmutov_surface_demo.pdf "$dest/chmutov.pdf"
"$(cabal list-bin exe:mathdraw-stress)" review/stress/full pdf 18-cylinder-geodesics
cp review/stress/full/18-cylinder-geodesics.pdf "$dest/cylinder.pdf"
grep 'profile_export ' "$dir/profile.log"
