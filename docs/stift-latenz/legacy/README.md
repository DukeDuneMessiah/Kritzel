# Historical comparison methods

These sources and weights come from earlier Kritzel states. They are **not** wired into the production modules or the
client. Only the research examples `predict_lab`, `adaptive_replay` and `ink_frames` use them as a reproducible comparison
baseline.

- `model.rs`, `predict_prior.bin`: earlier trained linear model with four speed ranges.
- `physik.rs`: physics-based comparison variant.
- `adaptive.rs`: two-candidate wrapper, rejected because of lag.
- `horizon-20261106/`, `frame-20261107/`: predictor and weights from 2026-11-06 and from the first pass of 2026-11-07,
  comparison baseline for `ink_frames`.
- `ADAPTIVE_WRAPPER_20261105.md`: results of that time, source links and pipeline plan.

Current single production path: `kritzel_core::predict::PenPredictor` in `kritzel-core/src/ink_predictor.rs`.
Current trainer: `../train_context_model.py`. `vorhersage_training.py` and `prediction_audit.py` in the parent folder
only read/write the old prior archived here.
