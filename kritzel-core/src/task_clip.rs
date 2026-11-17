//! Places a task clip in the solution notebook (legacy Android app `EditorController.insertTaskClip`).
//!
//! The clip goes to the top of the page, below what is already written and inserted tasks, scaled by the ratio of
//! the page widths, locked and behind the strokes. If too little room for solving remains below it, a new page
//! begins.
use crate::geom::element_bounds;
use crate::model::Element;
use crate::KritzelFile;

/// Left and top margin in page points.
pub const MARGIN: f64 = 16.0;
/// Gap below the last written content.
const GAP: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// No room left on the current page: create a new page first (`y` then applies there).
    pub new_page: bool,
}

fn is_white(color: i64) -> bool {
    color & 0xFF_FFFF == 0xFF_FFFF
}

/// Bottom edge of the visible content: white strokes and shapes and tiny dots (accidental taps) do not count.
pub fn content_bottom(elements: &[Element]) -> Option<f64> {
    elements
        .iter()
        .filter(|e| match e {
            Element::Stroke(s) => !is_white(s.c),
            Element::Shape(s) => !is_white(s.c),
            _ => true,
        })
        .filter_map(element_bounds)
        .filter(|b| b.is_valid() && ((b.r - b.l) >= 4.0 || (b.b - b.t) >= 4.0))
        .map(|b| b.b)
        .reduce(f64::max)
}

/// `crop_w`/`crop_h`: size in the task sheet, `task_page_w`: its page width.
pub fn place(
    page_w: f64,
    page_h: f64,
    bottom: Option<f64>,
    crop_w: f64,
    crop_h: f64,
    task_page_w: f64,
) -> Placement {
    let k = if task_page_w > 1.0 {
        page_w / task_page_w
    } else {
        1.0
    };
    let (mut w, mut h) = (crop_w * k, crop_h * k);
    let max_w = page_w - 2.0 * MARGIN;
    if w > max_w {
        h *= max_w / w;
        w = max_w;
    }
    let mut y = bottom.map_or(MARGIN, |b| b + GAP);
    let room_below = 220f64.min(0.25 * page_h);
    let new_page = bottom.is_some() && y + h + room_below > page_h - 8.0;
    if new_page {
        y = MARGIN;
    }
    if y + h > page_h - 8.0 {
        y = (page_h - h - 8.0).max(0.0);
    }
    Placement {
        x: MARGIN,
        y,
        w,
        h,
        new_page,
    }
}

/// Moves the inserted image `id` to the computed position, locks it and puts it behind all other elements.
pub fn finish(
    file: &mut KritzelFile,
    page_id: &str,
    id: &str,
    placement: &Placement,
) -> Result<(), String> {
    let page = file.pages.get_mut(page_id).ok_or("Seite nicht gefunden.")?;
    let index = page
        .elements
        .iter()
        .position(|e| e.id() == Some(id))
        .ok_or("Eingefügte Aufgabe nicht gefunden.")?;
    let mut element = page.elements.remove(index);
    let Element::Image(image) = &mut element else {
        return Err("Die Aufgabe ist kein Bild.".into());
    };
    image.x = placement.x;
    image.y = placement.y;
    image.w = placement.w;
    image.h = placement.h;
    image.lk = Some(true);
    image.extra.insert("task".into(), true.into());
    page.elements.insert(0, element);
    Ok(())
}

/// This many frontmost elements are searched for tasks: tasks lie at the very back of the stack, i.e. at the start
/// of the element list. That way the search per frame does not grow with the notebook.
pub const SCAN_LIMIT: usize = 32;

/// Is the element an inserted task clip? The legacy Android app stores them as locked images `task_…`,
/// this core additionally with the mark `task`.
pub fn is_task_image(e: &Element) -> bool {
    let Element::Image(i) = e else { return false };
    i.lk == Some(true)
        && (i.file.starts_with("task_")
            || i.extra.get("task").and_then(|v| v.as_bool()) == Some(true))
}

/// Position of a task on the page (page points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TaskBox {
    pub y: f64,
    pub h: f64,
}

/// Task that sticks to the top of the screen once it has been scrolled up out of view (as in the earlier
/// versions of the legacy Android app). `tasks` sorted by `y`, `top` = page height at the top screen edge,
/// `page_h` = page height. Result: number of the task and the page y at which it is drawn. The next task
/// pushes it up and away, the page end takes it along.
pub fn pinned(tasks: &[TaskBox], top: f64, page_h: f64) -> Option<(usize, f64)> {
    if top < 0.0 || top >= page_h {
        return None;
    }
    let i = tasks.iter().rposition(|t| t.y + t.h <= top)?;
    let mut y = top;
    if let Some(next) = tasks.get(i + 1) {
        y = y.min(next.y - tasks[i].h);
    }
    Some((i, y.min(page_h - tasks[i].h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_scrolled_out_at_the_top_stays_pinned_until_the_next_one_pushes_it_away() {
        let t = [
            TaskBox { y: 16.0, h: 300.0 },
            TaskBox { y: 900.0, h: 100.0 },
        ];
        assert_eq!(pinned(&t, 100.0, 1200.0), None, "noch sichtbar");
        assert_eq!(pinned(&t, 400.0, 1200.0), Some((0, 400.0)));
        assert_eq!(
            pinned(&t, 700.0, 1200.0),
            Some((0, 600.0)),
            "wird von der nächsten weggeschoben"
        );
        assert_eq!(pinned(&t, 1010.0, 1200.0), Some((1, 1010.0)));
        assert_eq!(
            pinned(&t, 1150.0, 1200.0),
            Some((1, 1100.0)),
            "Seitenende nimmt sie mit"
        );
        assert_eq!(pinned(&t, -5.0, 1200.0), None);
    }

    #[test]
    fn first_task_sits_at_the_top_scaled_by_page_width() {
        let p = place(842.0, 595.0, None, 300.0, 100.0, 595.0);
        assert_eq!((p.x, p.y), (MARGIN, MARGIN));
        assert!((p.w - 300.0 * 842.0 / 595.0).abs() < 1e-9 && !p.new_page);
    }

    #[test]
    fn wide_tasks_shrink_to_the_page_keeping_proportions() {
        let p = place(500.0, 800.0, None, 900.0, 300.0, 500.0);
        assert_eq!(p.w, 468.0);
        assert!((p.h - 300.0 * 468.0 / 900.0).abs() < 1e-9);
    }

    #[test]
    fn next_task_goes_below_the_content_or_starts_a_page() {
        let p = place(595.0, 842.0, Some(200.0), 400.0, 100.0, 595.0);
        assert_eq!(p.y, 224.0);
        assert!(!p.new_page);
        let q = place(595.0, 842.0, Some(600.0), 400.0, 100.0, 595.0);
        assert!(q.new_page);
        assert_eq!(q.y, MARGIN);
    }

    #[test]
    fn white_strokes_and_dots_do_not_count() {
        let stroke = |c: i64, p: Vec<f64>| {
            Element::Stroke(crate::model::Stroke {
                id: "s".into(),
                pen: "BALLPOINT".into(),
                c,
                w: 1.0,
                p,
                d: None,
                extra: Default::default(),
            })
        };
        let dot = stroke(0xFF000000, vec![50.0, 50.0, 1.0]);
        let white = stroke(0xFFFFFFFF, vec![0.0, 0.0, 1.0, 100.0, 400.0, 1.0]);
        let ink = stroke(0xFF000000, vec![0.0, 0.0, 1.0, 100.0, 90.0, 1.0]);
        assert_eq!(content_bottom(&[dot.clone(), white.clone()]), None);
        let bottom = content_bottom(&[dot, white, ink]).unwrap();
        assert!((90.0..92.0).contains(&bottom));
    }
}
