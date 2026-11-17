#!/bin/bash
# Compares the Linux pacing before and after the rework of 2026-11-07 on the test bench, each with the deadline position measured on the device.
# The model knows these recordings: retest, not a holdout. Panel and compositor are simulated.
#
#   CARGO_TARGET_DIR=target/ink-lab cargo build --release -p kritzel-core --example ink_frames
#   bash tools/ink/linux_frames.sh
set -euo pipefail
LOGS=$(python3 -c "import json;print(' '.join(r['file'] for r in json.load(open('trainingsdaten/corpus.json'))['recordings'] if r.get('status')=='included'))")
BIN=target/ink-lab/release/examples/ink_frames
run() {
  name="$1"; shift
  printf '%-48s' "$name"
  # shellcheck disable=SC2086
  "$BIN" --quick "$@" $LOGS | awk '/^ *alle /{printf "Rückstand p50 %s p95 %s  Overshoot p95 %s p99 %s  Flackern p95 %s\n",$4,$5,$6,$7,$8}'
}
for guard in 8 12 16; do
  latency=$(python3 -c "print($guard + 9.33)") # to the frame flip, half a frame to the middle of the panel, 1 ms
  echo "--- KWin-Stichtag $guard ms vor dem Bildwechsel"
  run "Vorher: Frame-Callback, Annahme 26 ms" --frame-callback --transport 0.1 --assume 26 --guard "$guard" --latency "$latency"
  run "Nachher: je Bericht, Messung, Kernelzeit" --on-arrival --transport 0.1 --draw 3 --guard "$guard" --latency "$latency"
  run "Nachher mit hidraw: im Present-Thread" --on-arrival --draw 1.5 --guard "$guard" --latency "$latency"
done
echo "--- Zum Vergleich der Windows-Takt mit der Annahme aus PREDICTION_UND_PIPELINE"
run "Windows: je Bericht, Phase bekannt, 26 ms" --on-arrival --latency 26 --guard 1.5
