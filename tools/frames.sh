#!/bin/bash
# frames.sh GAME SECONDS [START FRAME] [SEED]: run GAME in MAME at full speed and compare every picture with ours.
# Differing pictures go to build/diff. Needs build/GAME.{op,data}.bin (tools/dump.lua) and build/gfx.bin (tools/gfx.py).
P=$(cd "$(dirname "$0")/.." && pwd); T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkfifo $T/out; mkdir -p "$P/build/diff"; rm -f "$P"/build/diff/*.ppm
"$P/target/release/frames" "$P/build/$1" "$P/build/gfx.bin" $T/out "$P/build/diff" > $T/log 2>&1 & R=$!
(cd $T && OUT=$T/out START=${3:-600} SEED=${4:-7} PLAY=$P/tools/input.lua mame $1 -rompath "$P/build;${ROMS:-$P/build/roms}" \
  -video none -sound none -nothrottle -frameskip 0 -seconds_to_run $2 -skip_gameinfo -autoboot_delay 0 -nvram_directory $T/nvram -cfg_directory $T/cfg \
  -autoboot_script $P/tools/frames.lua -snapshot_directory $P/build/snap_$1 >$T/mame.log 2>&1) & M=$!
wait $R; S=$?; kill $M 2>/dev/null; wait $M 2>/dev/null
echo "== $1 ${2}s start ${3:-600} seed ${4:-7}"; cat $T/log; [ -s $T/mame.log ] && tail -5 $T/mame.log; exit $S
