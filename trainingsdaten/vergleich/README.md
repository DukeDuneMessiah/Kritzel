# Linux and Windows device comparison

Recordings of the same pen on both systems, so the two can really be compared. **The recordings are local-only and
gitignored**; only this README is published. Contributors record on their own machines and keep the files in the folders below
(to compare across systems, copy them over by hand). These recordings are not part of the training corpus under `predict/` and
do not change the model.

```text
linux/    YYYYMMDD-HHMMSS-name.log and .csv
windows/  YYYYMMDD-HHMMSS-name.log and .csv
```

Per report, `.log` contains the raw data (`HID`, the format of the training recordings) and per frame the times (`PC` present,
`PS` visible, `PD` replaced, `PT` tip); on Linux also the compositor events (`WL`), the cursor tip (`CC`, `CS`) and the fallback
of the VRR pacing (`VP`), on Windows the raw DXGI values (`PR`). `.csv` is the `KRITZEL_TRACE` output per UI pass. Windows
recordings from before the evening of 2026-11-12 have wrong `PS` times, see
[cursor plane](../../docs/stift-latenz/LINUX_CURSOR_PLANE_2026-11-12.md).

## Recording

On Linux, in the project folder:

```bash
bash tools/ink/aufnahme_linux.sh short-name
```

On Windows, in the project folder:

```powershell
powershell -ExecutionPolicy Bypass -File tools/ink/aufnahme_windows.ps1 short-name
```

Closing the app ends the recording. Then note it in your own list (system, build, power source, content, impression). For a
Windows comparison, test both apps in a normal window at roughly the same size and screen position: short strokes, normal
handwriting and long lines. Note battery or mains power. Record fullscreen attempts separately.

## Comparing

All recordings side by side:

```bash
python3 tools/ink/vergleich.py
```

One recording in detail: raw data and compositor (append the training recordings as a comparison), and frame times with the
rules for the deadline:

```bash
python3 tools/ink/pen_log_compare.py trainingsdaten/vergleich/linux/NAME.log
```

```bash
python3 tools/ink/present_compare.py trainingsdaten/vergleich/linux/NAME.log
```

Replay through the model; the `HID` lines are enough:

```bash
target/ink-lab/release/examples/ink_frames --quick --on-arrival --latency 26 --guard 1.5 trainingsdaten/vergleich/linux/NAME.log
```

Measurement conclusions are summarized in [docs/stift-latenz/](../../docs/stift-latenz/README.md); the recordings
themselves stay local.
