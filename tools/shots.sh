#!/bin/sh
# Off-screen screenshots of every page with demo content: tools/shots.sh <out-dir> [dark|light]
OUT=${1:-shots}; THEME=${2:-dark}
mkdir -p "$OUT"
export KT_DATA="$OUT/data"
for p in home weather map time calendar find color timer alarms stopwatch fitness calories overlays calc graph compress convert input toolbox settings; do
  ./target/release/KainzTools.exe --shot "$OUT/$p.png" --page $p --theme $THEME --demo --size 1240x820 --wait 25
done
