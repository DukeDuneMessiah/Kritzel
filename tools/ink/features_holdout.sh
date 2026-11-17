#!/bin/bash
# Exports the features and measures on unseen recordings which feature groups help.
# Training: nine older recordings. Test: the three everyday OneNote recordings.
cd "$(dirname "$0")/../.."
EXE=target/ink-lab/release/examples/ink_frames.exe
OUT=target/ink-lab/rows
export_rows() {
  $EXE --dump $OUT/$1.f32 "${@:3}" $(cat $OUT/$2.txt) | tail -1
  py -3.12 -c "import sys,json; json.dump({'columns':int(sys.argv[1])},open(sys.argv[2],'w'))" 141 $OUT/$1.f32.json
}
export_rows train-h train
export_rows train-n train --set hover=0
export_rows test-h test
export_rows test-n test --set hover=0
RUNS=target/ink-lab/features
mkdir -p $RUNS
train() {
  name=$1; shift
  py -3.12 docs/stift-latenz/train_context_model.py --rows-train $OUT/train-h.f32 $OUT/train-n.f32 --rows-valid $OUT/test-h.f32 \
    --epochs 40 --jerk 0.7 --multi-horizon --near --h1 128 --h2 64 --out $RUNS/$name "$@" > $RUNS/$name.log 2>&1
}
train alles &
train ohne-grob --drop 48:64 &
train ohne-druck --drop 76:84 &
train ohne-kinematik --drop 84:97 &
train ohne-strich --drop 97:106 &
train ohne-striche-davor --drop 106:121 &
train nur-alt --drop 48:64 76:84 84:97 97:106 106:121 &
wait
echo fertig
