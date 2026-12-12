#!/bin/sh
# Reply after the short deadline but before the retry deadline.
while read -r request
do
    sleep 0.25
    printf '%s\n' '{"status":"Points","points":[[0,0,0]]}'
done
