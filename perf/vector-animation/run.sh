#!/usr/bin/env bash
set -euo pipefail
root=$PWD
cd "target/mdva-p0/$1"
shift
export MATHDRAW_SOCKET="/tmp/mdva-run-$$.sock" MATHDRAW_BIN="$PWD/mathdraw"
./mathdraw-daemon --socket "$MATHDRAW_SOCKET" >server.log 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
for i in {1..100}; do
  if test -S "$MATHDRAW_SOCKET"; then break; fi
  sleep 0.05
done
test -S "$MATHDRAW_SOCKET" || { cat server.log; exit 1; }
for mode; do
  args=()
  case "$mode" in
    rust) bin=./mug_to_torus ;;
    spheres) bin="$root/target/mdva-size/Shading"; mkdir -p review/mdva-shading ;;
    uv) bin="$root/target/mdva-size/Deformation"; args=('(48,1,64)') ;;
    gradient) bin="$root/target/mdva-size/Deformation"; args=('(80,0,64)') ;;
    *) bin="${MUG_BIN:-$root/target/mug-haskell-example/mug}"; if [[ $mode != short ]]; then args=("$mode"); fi ;;
  esac
  /usr/bin/time -f '%es client %MKiB' "$bin" "${args[@]}" > "$mode.log" 2>&1 || { tail "$mode.log"; exit 1; }
  tail -2 "$mode.log"
  grep VmHWM "/proc/$pid/status" | tee "$mode.hwm"
done
