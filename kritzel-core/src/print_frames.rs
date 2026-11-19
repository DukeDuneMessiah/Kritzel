//! Output frames ("Ausgaberahmen", F12) of an endless surface for printing and PDF export (user request
//! 2026-11-19): which areas of the unbounded canvas become which paper pages.
//!
//! - [`Layout`]: paper (A5, A4, A3, Letter), portrait or landscape, and how large the content is printed:
//!   fitted to the paper width, at its real size (1 page unit = 1 point, several pages side by side when wider),
//!   or everything on one page.
//! - [`auto_frames`] lays the frames out. Page breaks go into horizontal gaps of the content (between lines of
//!   handwriting, between drawings), so that no stroke is cut, as long as a gap lies in the lower part of the page;
//!   otherwise the page is cut at its full height. Frames without content are left out.
//! - [`print_area`] says how a frame lands on its paper page: scaled to fit, anchored at the top, centered
//!   horizontally; the rest of the page stays empty paper.
//!
//! Frames are stored in `endless.json` (format of the web app, `fmt` like `"A4h"` = A4 portrait, `"A4q"` = A4
//! landscape). Hand-moved or resized frames are kept; [`auto_frames`] only runs on request.
use crate::{endless::Frame, geom::Bounds, model::Element};
use serde::{Deserialize, Serialize};

/// Space around the content of an endless surface.
pub const MARGIN: f64 = 24.0;
/// A page break looks for a gap in the lower part of the page: at least this share of the height stays on it.
const MIN_FILL: f64 = 0.55;
/// Distance of a break from the content above it.
const BREAK_GAP: f64 = 4.0;
/// Smallest frame side in page units (hand-resized frames).
pub const MIN_SIDE: f64 = 40.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Paper {
    A5,
    #[default]
    A4,
    A3,
    Letter,
}

impl Paper {
    pub const ALL: [Paper; 4] = [Paper::A5, Paper::A4, Paper::A3, Paper::Letter];

    pub fn label(self) -> &'static str {
        match self {
            Paper::A5 => "A5",
            Paper::A4 => "A4",
            Paper::A3 => "A3",
            Paper::Letter => "Letter",
        }
    }

    /// Size in points, portrait (width, height).
    pub fn portrait_pt(self) -> (f64, f64) {
        match self {
            Paper::A5 => (419.53, 595.28),
            Paper::A4 => (595.28, 841.89),
            Paper::A3 => (841.89, 1190.55),
            Paper::Letter => (612.0, 792.0),
        }
    }
}

/// How the content is printed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Fit {
    /// Content width = paper width, as many pages downwards as needed.
    #[default]
    Width,
    /// Real size (1 page unit = 1 point): wide content goes onto several pages side by side.
    Actual,
    /// Everything on a single page.
    OnePage,
}

impl Fit {
    pub const ALL: [Fit; 3] = [Fit::Width, Fit::Actual, Fit::OnePage];

    pub fn label(self) -> &'static str {
        match self {
            Fit::Width => "Breite einpassen",
            Fit::Actual => "Originalgrösse",
            Fit::OnePage => "Eine Seite",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Layout {
    pub paper: Paper,
    pub landscape: bool,
    pub fit: Fit,
}

impl Layout {
    /// Page size in points with orientation.
    pub fn page_pt(&self) -> (f64, f64) {
        let (w, h) = self.paper.portrait_pt();
        if self.landscape {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// Format code of a frame as in the web app: paper plus `h` (hoch, portrait) or `q` (quer, landscape).
    pub fn fmt(&self) -> String {
        format!(
            "{}{}",
            self.paper.label(),
            if self.landscape { 'q' } else { 'h' }
        )
    }

    /// Paper and orientation from a format code; unknown codes give `None`.
    pub fn parse_fmt(fmt: &str) -> Option<(Paper, bool)> {
        let (name, orientation) = fmt.split_at(fmt.len().checked_sub(1)?);
        let landscape = match orientation {
            "h" | "H" => false,
            "q" | "Q" => true,
            _ => return None,
        };
        let paper = Paper::ALL
            .into_iter()
            .find(|p| p.label().eq_ignore_ascii_case(name))?;
        Some((paper, landscape))
    }

    /// Short description for the user, e.g. "A4 hoch".
    pub fn describe(&self) -> String {
        format!(
            "{} {}",
            self.paper.label(),
            if self.landscape { "quer" } else { "hoch" }
        )
    }
}

/// Paper size in points of a frame (from its `fmt`); without a known format A4 portrait.
pub fn paper_of(frame: &Frame) -> (f64, f64) {
    frame
        .fmt
        .as_deref()
        .and_then(Layout::parse_fmt)
        .map(|(paper, landscape)| {
            Layout {
                paper,
                landscape,
                fit: Fit::Width,
            }
            .page_pt()
        })
        .unwrap_or_else(|| Paper::A4.portrait_pt())
}

/// Area of the canvas that fills the paper page of a frame: the frame itself, enlarged to the paper's aspect ratio
/// (anchored at the top, centered horizontally). Content outside the frame is not printed (the host clips to the
/// frame); the enlarged rest stays empty paper.
pub fn print_area(frame: &Bounds, paper: (f64, f64)) -> Bounds {
    let (pw, ph) = paper;
    let (w, h) = (frame.r - frame.l, frame.b - frame.t);
    if !(w > 0.0 && h > 0.0 && pw > 0.0 && ph > 0.0) {
        return *frame;
    }
    let aspect = ph / pw;
    let width = w.max(h / aspect);
    let height = width * aspect;
    let l = frame.l - (width - w) / 2.0;
    Bounds {
        l,
        t: frame.t,
        r: l + width,
        b: frame.t + height,
    }
}

/// Vertical stretches occupied by content, merged and sorted.
fn bands(boxes: &[Bounds]) -> Vec<(f64, f64)> {
    let mut list: Vec<(f64, f64)> = boxes.iter().map(|b| (b.t, b.b)).collect();
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (t, b) in list {
        match out.last_mut() {
            Some(last) if t <= last.1 => last.1 = last.1.max(b),
            _ => out.push((t, b)),
        }
    }
    out
}

/// Where a page starting at `top` with full height `height` ends: in a gap of the content if there is one in its
/// lower part, otherwise at the full height.
fn page_break(bands: &[(f64, f64)], top: f64, height: f64) -> f64 {
    let ideal = top + height;
    let lowest = top + height * MIN_FILL;
    match bands.iter().find(|(t, b)| *t < ideal && *b > ideal) {
        None => ideal,
        Some((t, _)) if *t - BREAK_GAP >= lowest => *t - BREAK_GAP,
        Some(_) => ideal,
    }
}

/// Lay out frames over the content of an endless surface. Numbering row by row from the top left.
pub fn auto_frames(elements: &[Element], layout: Layout) -> Vec<Frame> {
    let boxes: Vec<Bounds> = elements
        .iter()
        .filter_map(crate::selection::bounds)
        .filter(Bounds::is_valid)
        .collect();
    let Some(content) = boxes.iter().copied().reduce(Bounds::union) else {
        return Vec::new();
    };
    let content = content.expanded(MARGIN);
    let (cw, ch) = (content.r - content.l, content.b - content.t);
    let (pw, ph) = layout.page_pt();
    let aspect = ph / pw;
    let (fw, fh) = match layout.fit {
        Fit::Width => (cw, cw * aspect),
        Fit::Actual => (pw, ph),
        Fit::OnePage => {
            let w = cw.max(ch / aspect);
            (w, w * aspect)
        }
    };
    let columns = ((cw / fw) - 1e-9).ceil().max(1.0) as usize;
    let left = content.l - (columns as f64 * fw - cw) / 2.0;
    // Rows: one page for "eine Seite" (centered), otherwise breaks in the gaps.
    let mut rows: Vec<(f64, f64)> = Vec::new();
    if layout.fit == Fit::OnePage {
        rows.push((content.t - (fh - ch) / 2.0, fh));
    } else {
        let bands = bands(&boxes);
        let mut top = content.t;
        while top < content.b - 1e-6 {
            let bottom = if top + fh >= content.b {
                content.b
            } else {
                page_break(&bands, top, fh)
            };
            rows.push((top, bottom - top));
            top = bottom;
        }
    }
    let fmt = layout.fmt();
    let mut frames = Vec::new();
    for (top, height) in rows {
        for column in 0..columns {
            let rect = Bounds {
                l: left + column as f64 * fw,
                t: top,
                r: left + (column + 1) as f64 * fw,
                b: top + height,
            };
            if !boxes.iter().any(|b| b.intersects(&rect)) {
                continue;
            }
            let n = frames.len() + 1;
            frames.push(Frame {
                id: format!("f{n}"),
                x: rect.l,
                y: rect.t,
                w: rect.r - rect.l,
                h: rect.b - rect.t,
                fmt: Some(fmt.clone()),
                n: n as f64,
                extra: Default::default(),
            });
        }
    }
    frames
}

/// Layout that produced these frames (paper and orientation of the first frame), for the editing panel.
pub fn layout_of(frames: &[Frame]) -> Option<(Paper, bool)> {
    frames
        .first()
        .and_then(|f| f.fmt.as_deref())
        .and_then(Layout::parse_fmt)
}

/// New frame of the given layout at real size, centered at `(x, y)`, with the next free number and id.
pub fn new_frame(frames: &[Frame], layout: Layout, x: f64, y: f64) -> Frame {
    let (w, h) = layout.page_pt();
    let n = frames.iter().map(|f| f.n).fold(0.0, f64::max) + 1.0;
    let mut i = frames.len() + 1;
    while frames.iter().any(|f| f.id == format!("f{i}")) {
        i += 1;
    }
    Frame {
        id: format!("f{i}"),
        x: x - w / 2.0,
        y: y - h / 2.0,
        w,
        h,
        fmt: Some(layout.fmt()),
        n,
        extra: Default::default(),
    }
}

/// Number the frames 1, 2, … in their current order of `n` (after deleting one).
pub fn renumber(frames: &mut [Frame]) {
    frames.sort_by(|a, b| a.n.total_cmp(&b.n));
    for (i, frame) in frames.iter_mut().enumerate() {
        frame.n = (i + 1) as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(id: &str, points: &[(f64, f64)]) -> Element {
        let p: Vec<f64> = points.iter().flat_map(|&(x, y)| [x, y, 0.5]).collect();
        serde_json::from_value(serde_json::json!({
            "t":"s","id":id,"pen":"BALLPOINT","c":-16777216,"w":2,"p":p
        }))
        .unwrap()
    }

    /// Lines of handwriting every 40 units, 30 units high.
    fn lines(count: usize, width: f64) -> Vec<Element> {
        (0..count)
            .map(|i| {
                let y = 100.0 + i as f64 * 40.0;
                stroke(&format!("l{i}"), &[(100.0, y), (100.0 + width, y + 30.0)])
            })
            .collect()
    }

    #[test]
    fn format_codes_round_trip_and_unknown_ones_fall_back_to_a4() {
        for paper in Paper::ALL {
            for landscape in [false, true] {
                let layout = Layout {
                    paper,
                    landscape,
                    fit: Fit::Width,
                };
                assert_eq!(Layout::parse_fmt(&layout.fmt()), Some((paper, landscape)));
            }
        }
        assert_eq!(Layout::parse_fmt("A4h"), Some((Paper::A4, false)));
        assert_eq!(Layout::parse_fmt("x"), None);
        assert_eq!(Layout::parse_fmt(""), None);
        let mut frame = new_frame(&[], Layout::default(), 0.0, 0.0);
        frame.fmt = Some("B7z".into());
        assert_eq!(paper_of(&frame), Paper::A4.portrait_pt());
        frame.fmt = Some("A3q".into());
        assert_eq!(paper_of(&frame), (1190.55, 841.89));
    }

    #[test]
    fn fitted_to_the_width_pages_break_between_lines_not_through_them() {
        let elements = lines(60, 500.0);
        let frames = auto_frames(&elements, Layout::default());
        assert!(frames.len() >= 2, "{}", frames.len());
        let boxes: Vec<Bounds> = elements
            .iter()
            .filter_map(crate::selection::bounds)
            .collect();
        for pair in frames.windows(2) {
            let cut = pair[0].y + pair[0].h;
            assert!((pair[1].y - cut).abs() < 1e-9, "Seiten schliessen an");
            assert!(
                !boxes.iter().any(|b| b.t < cut && b.b > cut),
                "Schnitt bei {cut} geht durch eine Zeile"
            );
        }
        // Same width = whole content width; no frame taller than the paper's aspect ratio allows.
        let width = frames[0].w;
        let (pw, ph) = Layout::default().page_pt();
        for f in &frames {
            assert!((f.w - width).abs() < 1e-9);
            assert!(f.h <= width * ph / pw + 1e-9);
            assert_eq!(f.fmt.as_deref(), Some("A4h"));
        }
        let numbers: Vec<f64> = frames.iter().map(|f| f.n).collect();
        assert_eq!(
            numbers,
            (1..=frames.len()).map(|n| n as f64).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_drawing_taller_than_a_page_is_cut_at_the_full_height() {
        let tall = vec![stroke("t", &[(0.0, 0.0), (300.0, 5000.0)])];
        let frames = auto_frames(&tall, Layout::default());
        let (pw, ph) = Layout::default().page_pt();
        assert!((frames[0].h - frames[0].w * ph / pw).abs() < 1e-6);
        assert!(frames.len() > 2);
    }

    #[test]
    fn real_size_puts_wide_content_on_pages_side_by_side_and_skips_empty_ones() {
        // Two islands far apart: top left and bottom right.
        let elements = vec![
            stroke("a", &[(0.0, 0.0), (300.0, 300.0)]),
            stroke("b", &[(1500.0, 2000.0), (1800.0, 2300.0)]),
        ];
        let layout = Layout {
            fit: Fit::Actual,
            ..Default::default()
        };
        let frames = auto_frames(&elements, layout);
        let (pw, _) = layout.page_pt();
        assert!(
            frames.iter().all(|f| (f.w - pw).abs() < 1e-9),
            "Originalgrösse"
        );
        assert!(
            frames.len() < 9,
            "leere Seiten fallen weg: {}",
            frames.len()
        );
        for e in &elements {
            let b = crate::selection::bounds(e).unwrap();
            assert!(frames.iter().any(|f| Bounds {
                l: f.x,
                t: f.y,
                r: f.x + f.w,
                b: f.y + f.h
            }
            .intersects(&b)));
        }
    }

    #[test]
    fn one_page_holds_everything_in_the_paper_aspect_ratio() {
        let elements = lines(80, 1200.0);
        let layout = Layout {
            fit: Fit::OnePage,
            landscape: true,
            ..Default::default()
        };
        let frames = auto_frames(&elements, layout);
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        let (pw, ph) = layout.page_pt();
        assert!((f.h / f.w - ph / pw).abs() < 1e-9);
        let all = crate::endless::content_bounds(&elements, &[]).unwrap();
        assert!(f.x <= all.l && f.y <= all.t && f.x + f.w >= all.r && f.y + f.h >= all.b);
        assert!(auto_frames(&[], layout).is_empty());
    }

    #[test]
    fn a_short_frame_is_printed_at_the_top_of_its_paper_without_distortion() {
        let frame = Bounds {
            l: 0.0,
            t: 100.0,
            r: 500.0,
            b: 300.0,
        };
        let paper = Paper::A4.portrait_pt();
        let area = print_area(&frame, paper);
        assert_eq!((area.l, area.t, area.r), (0.0, 100.0, 500.0));
        assert!(((area.b - area.t) / (area.r - area.l) - paper.1 / paper.0).abs() < 1e-9);
        // Too tall and narrow: wider, centered.
        let narrow = Bounds {
            l: 0.0,
            t: 0.0,
            r: 100.0,
            b: 1000.0,
        };
        let area = print_area(&narrow, paper);
        assert!(area.l < 0.0 && area.r > 100.0 && (area.l + area.r - 100.0).abs() < 1e-9);
        assert!((area.b - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn new_frames_get_free_numbers_and_renumbering_closes_gaps() {
        let mut frames = auto_frames(&lines(60, 500.0), Layout::default());
        let count = frames.len();
        let extra = new_frame(&frames, Layout::default(), 50.0, 50.0);
        assert!(frames.iter().all(|f| f.id != extra.id));
        assert_eq!(extra.n, count as f64 + 1.0);
        frames.push(extra);
        frames.remove(0);
        renumber(&mut frames);
        assert_eq!(frames[0].n, 1.0);
        assert_eq!(frames.last().unwrap().n, frames.len() as f64);
    }
}
