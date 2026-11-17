# Training data for the stroke predictor

**The data folders here are local-only.** Everything under `trainingsdaten/` except the READMEs and the `.gitkeep`
folder placeholders is gitignored (see `.gitignore`): the pen recordings, `corpus.json`, `requirements.txt`, session files
under `sitzungen/` and the device comparison recordings under [vergleich/](vergleich/README.md). The maintainers' own corpus
is not published. Contributors record their own data and keep it in the same folders locally; the scripts expect it there.

## Layout

| Path | Content |
|---|---|
| `predict/*.log` | Complete pen recordings used for training (raw HID text logs, see below) |
| `corpus.json` | Manifest written by `organize_training.py`: source, SHA-256, byte count, contact and sample counts, inclusion status |
| `sitzungen/*.json` | Status of recording sessions made with `record_training_session.py` |
| `vergleich/linux/`, `vergleich/windows/` | Linux/Windows device comparison recordings (not part of the training corpus) |
| `4eck/`, `dreieck/`, `linie/`, `pfeil/`, `symbole/…` | Prepared folders for future shape recognition, still empty |

## Recording your own data

- **Background session (Windows):** `py -3.12 docs/stift-latenz/record_training_session.py --seconds 600 --label <label>`
  records the pen for a bounded time (1 to 3600 s) with `windows_stift_mitschnitt.py` while you write normally, e.g. in
  OneNote. It writes `predict/stift-<label>-<timestamp>.log` and `sitzungen/<label>-<timestamp>.json`, then runs
  `organize_training.py`. The automatic completion diagnosis is stored locally under
  `target/ink-training/sessions/<session ID>/completion.json`. Only train on logs from completed sessions, never on running ones.
  The script's `--publish` option commits and pushes the recording; this is meant for the maintainers' own setup and does not
  apply to the gitignored public layout, so leave it off.
- **Any other pen log** in the training format (`stift-*.log` with `HID` lines, e.g. from `KRITZEL_PEN_LOG`) can be placed in
  `trainingsdaten/predict/`, `docs/stift-latenz/` or `target/ink-training/`; `organize_training.py` collects all three.
- Raw data format: the existing HID text logs, report 20, position/pressure and device scan time; the device configuration and
  input metadata are also in the logs. None of the commands below starts a recording.

`organize_training.py` copies every usable complete recording into `predict/` and writes `corpus.json`. Files are deduplicated
by SHA-256 (with line endings normalized, so copies with different line endings, e.g. from Git autocrlf, are not counted twice;
`predict/*.log` bytes are kept as they are). Recordings without usable pen samples are listed in the manifest with the reason
they were excluded. Derived splits (e.g. 8/2-minute splits) are not added on top.

## Training procedure

Project decision (2026-11-05): the shipped model is trained on **all** available usable recordings. Comparisons after
training on this corpus are repeat checks on known data, not an independent accuracy measurement. Test new data against the
previous model first, then add it to the full corpus, retrain and test again. More varied, correctly captured movements help;
duplicate files do not.

```powershell
py -3.12 docs/stift-latenz/organize_training.py
py -3.12 docs/stift-latenz/train_context_model.py --corpus trainingsdaten/corpus.json --epochs 180 --jerk 0.7 --out target/ink-context-all
```

The [model shipped on 2026-11-07](../docs/stift-latenz/PREDICTION_AND_PIPELINE_2026-11-07.md) consists of four averaged
networks. Only the Rust predictor computes the features; Python trains on its export:

```bash
cargo build --release -p kritzel-core --features ink-calibration --example ink_frames   # with CARGO_TARGET_DIR=target/ink-lab
bash tools/ink/export_rows.sh 93                                                       # 93 = features + 20 columns, list in target/ink-lab/rows/all.txt
py -3.12 tools/ink/train_final.py --seeds 11 12 13 14 --epochs 150 --jerk 0
py -3.12 docs/stift-latenz/make_ink_golden.py
```

`train_final.py` writes `kritzel-core/src/ink_model.bin` and the manifest. `make_ink_golden.py` checks the Rust inference
against NumPy. The shared browser app builds directly from the Rust source (the legacy web app with its own WASM core has been
archived since 2026-11-12, so it no longer needs rebuilding).
For an honest comparison of new features, hold one recording back: `tools/ink/crossval.py`, `fit_holdout.py`, `sweep.py`.
The manifest and measurements of the 2026-11-07 training run are kept locally and not published.

Requirements: Python 3.12 and NumPy (pinned at `numpy==2.5.2`; `py -3.12 -m pip install numpy==2.5.2`, or from a local
`trainingsdaten/requirements.txt` containing that line). The client needs neither Python nor NumPy: it uses the trained model
directly in Rust. Model, evaluations, training manifest and WASM must follow in the same change. On Linux, use `python3` in a
Python environment instead of `py -3.12`.

## Future shape recognition

The folders `4eck/` (quadrilateral), `dreieck/` (triangle), `linie/` (line), `pfeil/` (arrow), `symbole/integral/`,
`symbole/summenzeichen/` (sum sign) and `symbole/sonstige/` (other) are prepared but contain **no labeled examples** yet.
Prediction recordings are not automatically labeled as shape examples.

For this later collection, capture: real raw points including time/pressure, a unique session/example ID, the intended class,
the stroke order for multi-stroke symbols, the closed shape, and deliberate negative examples. Distinguish
quadrilateral/rectangle/rhombus if recognition is meant to tell them apart later. Integral/sum sign are symbol classes, not a
claim about mathematical meaning or complete handwriting recognition. The later trainer gets its own manifested corpus; the
predictor stays a single production path.

Draw and hold is rule-based in the shared Rust core (`shape_hold.rs`, `shape_recognition.rs`).
Learned shape recognition is a later addition.
