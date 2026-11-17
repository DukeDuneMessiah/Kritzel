//! Drag and drop in lists (palette color dots, favorites column): where a dragged element lands and where
//! the insertion marker sits. Same behavior everywhere: the element hangs above the pointer, its slot stays faded, a
//! marker shows the gap, releasing drops it, releasing outside cancels.
use eframe::egui::{Pos2, Rect, pos2, vec2};

/// Where a dragged color lands: position in the palette (0 = before the first) and the insertion marker between two
/// dots. Counts the row under the pointer (dots wrap). `None` if the pointer is outside `area`.
pub fn drop_in_rows(rects: &[Rect], area: Rect, p: Pos2) -> Option<(usize, Rect)> {
    if !area.contains(p) {
        return None;
    }
    let Some(first) = rects.first() else {
        let at = area.left_center();
        return Some((0, Rect::from_center_size(at + vec2(14., 0.), vec2(3., 34.))));
    };
    let row_y = rects
        .iter()
        .map(|r| r.center().y)
        .min_by(|a, b| (a - p.y).abs().total_cmp(&(b - p.y).abs()))
        .unwrap_or(first.center().y);
    let row: Vec<usize> = (0..rects.len())
        .filter(|&i| (rects[i].center().y - row_y).abs() < 1.)
        .collect();
    let bar = |x: f32, r: Rect| Rect::from_center_size(pos2(x, r.center().y), vec2(4., r.height()));
    match row.iter().copied().find(|&i| rects[i].center().x > p.x) {
        // Before this dot, in the gap to the previous one.
        Some(i) => Some((i, bar(rects[i].left() - 3., rects[i]))),
        // After the last dot of the row.
        None => {
            let last = *row.last()?;
            Some((last + 1, bar(rects[last].right() + 3., rects[last])))
        }
    }
}

/// Like [`drop_in_rows`] for a single column (`vertical`) or a row without wrapping: position before the first element
/// whose center lies beyond the pointer, and a marker across the list in the gap.
pub fn drop_in_line(rects: &[Rect], area: Rect, p: Pos2, vertical: bool) -> Option<(usize, Rect)> {
    if !area.contains(p) {
        return None;
    }
    let along = |q: Pos2| if vertical { q.y } else { q.x };
    let index = rects
        .iter()
        .position(|r| along(r.center()) > along(p))
        .unwrap_or(rects.len());
    let gap = match (
        index.checked_sub(1).and_then(|i| rects.get(i)),
        rects.get(index),
    ) {
        (Some(before), Some(after)) => {
            if vertical {
                (before.bottom() + after.top()) / 2.
            } else {
                (before.right() + after.left()) / 2.
            }
        }
        (None, Some(after)) => {
            if vertical {
                after.top() - 2.
            } else {
                after.left() - 2.
            }
        }
        (Some(before), None) => {
            if vertical {
                before.bottom() + 2.
            } else {
                before.right() + 2.
            }
        }
        (None, None) => {
            if vertical {
                area.top() + 6.
            } else {
                area.left() + 6.
            }
        }
    };
    let span = rects.first().copied().unwrap_or(area);
    let bar = if vertical {
        Rect::from_center_size(pos2(span.center().x, gap), vec2(span.width() - 8., 4.))
    } else {
        Rect::from_center_size(pos2(gap, span.center().y), vec2(4., span.height() - 8.))
    };
    Some((index, bar))
}

/// Position after moving: if the gap lies behind the old slot, it moves one forward.
/// `None` if the element would stay where it is.
pub fn moved_to(from: usize, gap: usize) -> Option<usize> {
    (gap != from && gap != from + 1).then(|| if gap > from { gap - 1 } else { gap })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_drops_between_items_and_reports_unchanged_places() {
        let rects: Vec<Rect> = (0..4)
            .map(|i| Rect::from_min_size(pos2(0., i as f32 * 46.), vec2(60., 46.)))
            .collect();
        let area = Rect::from_min_max(pos2(-10., -10.), pos2(70., 200.));
        let at = |y: f32| drop_in_line(&rects, area, pos2(30., y), true).map(|(i, _)| i);
        assert_eq!(at(5.), Some(0));
        assert_eq!(at(40.), Some(1));
        assert_eq!(at(180.), Some(4));
        assert_eq!(drop_in_line(&rects, area, pos2(200., 40.), true), None);
        let (_, bar) = drop_in_line(&rects, area, pos2(30., 40.), true).unwrap();
        assert!((bar.center().y - 46.).abs() < 0.5 && bar.height() < 5.);
        // From 0 to after 2 (gap 3) lands at position 2; gap 0 or 1 leaves 0 in place.
        assert_eq!(moved_to(0, 3), Some(2));
        assert_eq!(moved_to(3, 0), Some(0));
        assert_eq!(moved_to(1, 1), None);
        assert_eq!(moved_to(1, 2), None);
    }
}
