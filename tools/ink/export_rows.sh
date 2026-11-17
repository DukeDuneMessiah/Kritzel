#!/bin/bash
# Exports, per recording, the features computed by the Rust predictor, with and without hover movement.
cd "$(dirname "$0")/../.."
EXE=target/ink-lab/release/examples/ink_frames.exe
OUT=target/ink-lab/rows
COLUMNS=$1
mkdir -p $OUT
for log in $(cat $OUT/all.txt); do
  name=$(basename "$log" .log)
  for mode in h n; do
    extra=""
    [ $mode = n ] && extra="--set hover=0"
    $EXE --dump $OUT/$name-$mode.f32 $extra "$log" > /dev/null
    echo "{\"columns\":$COLUMNS}" > $OUT/$name-$mode.f32.json
  done
done
ls $OUT/*-h.f32 | wc -l
