#!/usr/bin/env bash
set -euo pipefail
out="$PWD/target/mdva-p0"
browser="${CHROME:-google-chrome}"
args=(--headless --user-data-dir="$out/chrome" --disable-gpu --virtual-time-budget=60000)
check_pair() {
    local page="$out/$1.html"
    node perf/vector-animation/browser.js "$2" "$3" > "$page"
    "$browser" "${args[@]}" --dump-dom "file://$page" > "$out/$1.out" 2>"$out/$1-browser.log"
    grep -F '"differences":0' "$out/$1.out" | cut -c1-200
}
check_pair mug-check "$out/base/review/mug-haskell/sample.mdva" "$out/final/review/mug-haskell/sample.mdva"
for name in region-false-false region-false-true region-true-false region-true-true; do
    check_pair "$name" "$out/$name.base.mdva" "$out/$name.new.mdva"
done
"$browser" "${args[@]}" --window-size=1200,620 --screenshot="$out/sample.png" "file://$out/mug-check.html#preview"
