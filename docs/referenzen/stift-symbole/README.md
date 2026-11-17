# Pen icons (design draft, 2026-11-12)

Design draft for the pen icons (file "Notizapp-Stift-Symbole.zip"). The embedded provenance information (C2PA metadata) was
removed; the drawing itself is unchanged. Reference for `kritzel-desktop/src/pen_art.rs`, see `docs/PEN_FUN_PLAN.md`, part B.

- 64 × 64 grid, pen rotated 135° counter-clockwise (tip at the bottom left), 1.8 px outline, round corners.
- Dark appearance: outline `#E8E8EA`, body `#1C1C1E` ("-klein" files: `#222327`). Only the **tip** is colored (`currentColor`, the pen color).
- For the fountain pen only the upper part of the nib is colored (clipped to the upper half).
- Files: `fueller` (fountain pen), `kugelschreiber` (ballpoint), `bleistift` (pencil), `marker`, each normal and "-klein" (small).
  "-klein" differs only in the body color.
- There is no variant for light surfaces; outline and body must come from the theme there (see the plan, legibility).
