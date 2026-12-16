#!/bin/bash
# replay.sh GAME SECONDS [START FRAME] [SEED]: run GAME in MAME and check the 68000 core against it live.
# CHECK=lockstep checks the board too.
# The ROM zips are looked for in $ROMS, or build/roms.
# About 30 s of real time per game second. Needs build/GAME.{op,data}.bin (tools/dump.lua).
P=$(cd "$(dirname "$0")/.." && pwd); T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkfifo $T/tr $T/rd
"$P/target/release/${CHECK:-replay}" "$P/build/$1" $T/tr $T/rd > $T/out & R=$!
(cd $T && TR=$T/tr RD=$T/rd START=${3:-600} SEED=${4:-7} PLAY=$P/tools/input.lua mame $1 -rompath "$P/build;${ROMS:-$P/build/roms}" \
  -video none -sound none -nothrottle -seconds_to_run $2 -skip_gameinfo -debug -debugger none -autoboot_delay 0 -nvram_directory $T/nvram -cfg_directory $T/cfg \
  -autoboot_script $P/tools/replay.lua -snapshot_directory $P/build/snap_$1 >$T/mame.log 2>&1) & M=$!
wait $R; S=$?; kill $M 2>/dev/null; wait $M 2>/dev/null
echo "== $1 ${2}s start ${3:-600} seed ${4:-7}"; cat $T/out; exit $S
