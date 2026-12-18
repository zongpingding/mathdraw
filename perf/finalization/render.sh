#!/bin/bash
set -eu
socket_dir=$(mktemp -d)
export MATHDRAW_SOCKET="$socket_dir/daemon.sock"
target/release/mathdraw-daemon --socket "$MATHDRAW_SOCKET" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true; rmdir "$socket_dir"' EXIT
for ((i=0;i<100;i++)); do
    if [[ -S "$MATHDRAW_SOCKET" ]]; then break; fi
    sleep 0.05
done
target/final/boundary-review
