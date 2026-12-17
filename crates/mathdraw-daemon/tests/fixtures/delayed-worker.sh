#!/bin/sh
while read -r request
do
    id=$(printf '%s' "$request" | sed -n 's/.*"id":"\([0-9]*\)".*/\1/p')
    case "$request" in
        *hello*) result='{"backend":"fixture","version":"1","ops":["ssi.singularities"]}' ;;
        *) sleep 0.25; result='{"points":[[0,0,0]]}' ;;
    esac
    printf '{"v":1,"id":"%s","ok":true,"result":%s}\n' "$id" "$result"
done
