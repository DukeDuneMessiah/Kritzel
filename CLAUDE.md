@AGENTS.md

## Development in English (mandatory)

Commit messages, code comments, docs and all other development text are English; only UI strings stay German in the code and
get their English entry in `kritzel-desktop/i18n/en.tsv`. Details in `AGENTS.md`, section "Language".

## Always keep speed in mind (mandatory)

No change, even to features unrelated to drawing, may make the stroke slower. Before changing the editor, canvas, saving,
header bar, settings or window options, read `docs/stift-latenz/PERFORMANCE_RULES.md`.
Nothing blocking on the UI thread, no vsync by default, no per-frame work that grows with the notebook, no busy loops.
Measure before/after (`write_bench`, `app_write_bench`) and state "Tempo: …" in the commit message.
