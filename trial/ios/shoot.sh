#!/bin/bash
# Runs a program in the booted simulator: shoot.sh PROGRAM SECONDS...
# It takes a picture after each of the waits.
set -uo pipefail
out=${OUT:-target/ios-trial}/proof
id=com.agenticalang.micro.trial
program=$1
shift
mkdir -p "$out"
log=$PWD/$out/$program.log
: > "$log"
SIMCTL_CHILD_TOUCH=1 SIMCTL_CHILD_PROGRAM=$program xcrun simctl launch --terminate-running-process \
    --stdout="$log" --stderr="$log" booted $id
number=0
for wait in "$@"; do
    sleep "$wait"
    number=$((number + 1))
    echo "picture $number" >> "$log"
    xcrun simctl io booted screenshot "$out/$program-$number.png"
done
cat "$log"
xcrun simctl spawn booted launchctl list | grep "$id" || { echo "NOT RUNNING"; exit 1; }
