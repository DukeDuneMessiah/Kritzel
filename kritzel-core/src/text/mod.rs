//! Formatted text boxes: format, list paragraphs and layout. Pure logic without UI, same rules as the
//! legacy web app (`kritzel-web/src/textlayout.ts`).
//!
//! The text box stays `model::Text` (`t: "x"`, `id`, `text`, `x`, `y`, `size`, `c`). The formatting lives in
//! optional extra fields that older versions and the tablet ignore and carry along unchanged in `extra`:
//!
//! | Field | Meaning |
//! |---|---|
//! | `rt` | Runs `[{ s, b?, i?, u?, st?, c?, sz?, f?, hl?, href? }]`; the `s` together give exactly `text` |
//! | `f`  | Font of the box: `sans` (default), `serif`, `mono`, `hand` |
//! | `al` | Alignment: `l` (default), `c`, `r` |
//! | `w`  | Width in page points incl. padding; missing = as wide as the longest line, no wrapping |
//! | `bd` | Frame `{ w, c, s: solid \| dash \| long \| dot }` |
//! | `bg` | Background color (ARGB), e.g. sticky note |
//! | `sh` | `1` = shadow |
//!
//! **Safety rule:** If the runs do not give exactly `text` (e.g. changed on the tablet), only `text` applies.
//! Formatting may be lost, text never. Invalid values are ignored when reading, never reported as errors.
//!
//! Lists are ordinary characters in the text: 3 spaces per level, then `•`/`◦`/`▪`/`→`/`1.`/`a.`/`A.`/`i.`/`I.`
//! and a space (see [`list`]).

pub mod command;
pub mod edit;
pub mod format;
pub mod geometry;
pub mod history;
pub mod layout;
pub mod list;

pub use edit::EditState;
pub use format::{Align, Border, BorderStyle, FontKey, Run, RunStyle, TextFormat};
pub use layout::{layout_text, EstimateMeasure, Frag, Layout, Line, Measure, RunFont};
pub use list::{ListKind, Para};
