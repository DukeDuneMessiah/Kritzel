//! Conservative estimate of a single writing line and rigid alignment of an ink selection.
use crate::{
    geom::Bounds,
    model::Element,
    selection::{self, Transform},
};
use std::collections::HashSet;

pub const MAX_CORRECTION: f64 = 45.0;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct InkAlignment {
    pub bounds: Bounds,
    pub suggestion: Option<f64>,
}

impl InkAlignment {
    pub fn for_selection(elements: &[Element], ids: &[String]) -> Option<Self> {
        let ids: HashSet<_> = ids.iter().map(String::as_str).collect();
        let mut boxes = Vec::new();
        for element in elements
            .iter()
            .filter(|e| e.id().is_some_and(|id| ids.contains(id)))
        {
            let Element::Stroke(stroke) = element else {
                return None;
            };
            if stroke.p.is_empty()
                || !stroke.p.len().is_multiple_of(3)
                || stroke.p.iter().any(|p| !p.is_finite())
            {
                return None;
            }
            boxes.push(selection::bounds(element)?);
        }
        if boxes.len() != ids.len() {
            return None;
        }
        let bounds = boxes.iter().copied().reduce(Bounds::union)?;
        Some(Self {
            bounds,
            suggestion: estimate_baseline(&boxes),
        })
    }

    pub fn transform(self, degrees: f64) -> Result<Transform, String> {
        if !(-MAX_CORRECTION..=MAX_CORRECTION).contains(&degrees) {
            return Err("Winkel muss zwischen −45° und 45° liegen.".into());
        }
        let (anchor_x, anchor_y) = self.bounds.center();
        Ok(Transform {
            anchor_x,
            anchor_y,
            degrees,
            ..Transform::default()
        })
    }

    pub fn preview(self, elements: &[Element], degrees: f64) -> Result<Vec<Element>, String> {
        let tf = self.transform(degrees)?;
        elements
            .iter()
            .map(|element| {
                let Element::Stroke(original) = element else {
                    return Err("Zum Ausrichten nur Handschrift auswählen.".into());
                };
                let mut aligned = selection::transform(element, tf)?;
                if let Element::Stroke(stroke) = &mut aligned {
                    stroke.w = original.w;
                }
                Ok(aligned)
            })
            .collect()
    }
}

impl InkAlignment {
    /// Like [`Self::preview`], then each word of the line moves up or down onto one common baseline (GitHub #2:
    /// "all words should be moved to be on an invisible straight line"). Words are never turned or squeezed, so the
    /// handwriting stays itself. When the strokes do not form one line of several words, only the rotation applies.
    pub fn preview_words(self, elements: &[Element], degrees: f64) -> Result<Vec<Element>, String> {
        let mut turned = self.preview(elements, degrees)?;
        if let Some(shifts) = word_shifts(&turned) {
            for (element, dy) in turned.iter_mut().zip(shifts) {
                if dy == 0.0 {
                    continue;
                }
                let Element::Stroke(stroke) = element else {
                    continue;
                };
                for point in stroke.p.as_chunks_mut::<3>().0 {
                    point[1] = ((point[1] + dy) * 100.0).round() / 100.0;
                }
            }
        }
        Ok(turned)
    }
}

/// Whether [`InkAlignment::preview_words`] can move words in this (already level) line of strokes.
pub fn has_words(elements: &[Element]) -> bool {
    word_shifts(elements).is_some()
}

/// The vertical move of each stroke that puts every word of one level writing line on a common baseline, in the order
/// of `strokes`. A word is a run of strokes with gaps narrower than half the median stroke height; its baseline is the
/// height below which 85 % of its ink lies, so i-dots, accents and the tails of g, p and y barely count. `None` for
/// fewer than two words or words further apart in height than a line (more than one line selected).
pub fn word_shifts(strokes: &[Element]) -> Option<Vec<f64>> {
    let boxes: Vec<(usize, Bounds)> = strokes
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Element::Stroke(_) => selection::bounds(e).map(|b| (i, b)),
            _ => None,
        })
        .collect();
    if boxes.len() != strokes.len() || boxes.len() < 2 {
        return None;
    }
    let height = median(&mut boxes.iter().map(|(_, b)| b.b - b.t).collect::<Vec<_>>())?;
    if !height.is_finite() || height <= 0.0 {
        return None;
    }
    let mut order: Vec<&(usize, Bounds)> = boxes.iter().collect();
    order.sort_by(|a, b| a.1.l.total_cmp(&b.1.l));
    let mut words: Vec<Vec<usize>> = Vec::new();
    let mut right = f64::NEG_INFINITY;
    for &&(index, bounds) in &order {
        match words.last_mut() {
            Some(word) if bounds.l - right <= 0.5 * height => {
                word.push(index);
                right = right.max(bounds.r);
            }
            _ => {
                words.push(vec![index]);
                right = bounds.r;
            }
        }
    }
    if words.len() < 2 {
        return None;
    }
    let baselines: Vec<f64> = words
        .iter()
        .map(|word| {
            let mut ys: Vec<f64> = word
                .iter()
                .filter_map(|&i| match &strokes[i] {
                    Element::Stroke(s) => Some(s.p.as_chunks::<3>().0.iter().map(|p| p[1])),
                    _ => None,
                })
                .flatten()
                .collect();
            ys.sort_unstable_by(f64::total_cmp);
            ys.get(((ys.len() as f64 - 1.0) * 0.85).round() as usize)
                .copied()
                .unwrap_or(f64::NAN)
        })
        .collect();
    let target = median(&mut baselines.clone())?;
    if baselines
        .iter()
        .any(|b| !b.is_finite() || (b - target).abs() > height)
    {
        return None;
    }
    let mut shifts = vec![0.0; strokes.len()];
    for (word, baseline) in words.iter().zip(&baselines) {
        let dy = target - baseline;
        let dy = if dy.abs() < 0.05 { 0.0 } else { dy };
        for &i in word {
            shifts[i] = dy;
        }
    }
    Some(shifts)
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable_by(f64::total_cmp);
    let mid = values.len() / 2;
    Some(if values.len().is_multiple_of(2) {
        values[mid - 1] / 2.0 + values[mid] / 2.0
    } else {
        values[mid]
    })
}

fn estimate_baseline(boxes: &[Bounds]) -> Option<f64> {
    let height = median(&mut boxes.iter().map(|b| b.b - b.t).collect::<Vec<_>>())?;
    if !height.is_finite() || height <= 0.0 {
        return None;
    }
    // Small dots and accents stay part of the selection but barely determine the writing line.
    let mut points: Vec<_> = boxes
        .iter()
        .filter(|b| b.b - b.t >= 0.4 * height)
        .map(|b| (b.center().0, b.b))
        .collect();
    points.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let first = points.first()?.0;
    let span = points.last()?.0 - first;
    if points.len() < 3 || !span.is_finite() || span < 3.0 * height {
        return None;
    }
    // For large lasso selections, evenly distributed sample points are enough.
    if points.len() > 64 {
        points = (0..64)
            .map(|i| points[(points.len() - 1) * i / 63])
            .collect();
    }
    let mut slopes = Vec::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        for &(next_x, next_y) in &points[i + 1..] {
            let dx = next_x - x;
            if dx >= height {
                slopes.push((next_y - y) / dx);
            }
        }
    }
    let slope = median(&mut slopes)?;
    let degrees = -slope.atan().to_degrees();
    if !(-20.0..=20.0).contains(&degrees) {
        return None;
    }
    let intercept = median(
        &mut points
            .iter()
            .map(|&(x, y)| y - slope * (x - first))
            .collect::<Vec<_>>(),
    )?;
    let tolerance = (height * 0.3).max(2.0);
    let mut inliers = points
        .iter()
        .filter(|&&(x, y)| (y - intercept - slope * (x - first)).abs() <= tolerance);
    let start = inliers.next()?.0;
    let mut last = start;
    let mut n = 1;
    for &(x, _) in inliers {
        n += 1;
        last = x;
    }
    (n * 5 >= points.len() * 4 && last - start >= 0.7 * span)
        .then_some((degrees * 100.0).round() / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Stroke;

    fn handwriting(rows: &[f64], count: usize) -> Vec<Element> {
        rows.iter()
            .flat_map(|&row| {
                (0..count).map(move |i| {
                    let x = i as f64 * 23.0;
                    let y = row + x / 6.0;
                    Element::Stroke(Stroke {
                        id: format!("{row}-{i}"),
                        pen: "BALLPOINT".into(),
                        c: -1,
                        w: 1.543,
                        p: vec![x - 2.0, y - 14.0, 0.25, x, y - 4.0, 0.6, x + 2.0, y, 0.8],
                        d: None,
                        extra: Default::default(),
                    })
                })
            })
            .collect()
    }

    fn alignment(elements: &[Element]) -> InkAlignment {
        let ids = elements
            .iter()
            .map(|e| e.id().unwrap().to_owned())
            .collect::<Vec<_>>();
        InkAlignment::for_selection(elements, &ids).unwrap()
    }

    #[test]
    fn confident_single_line_suggests_a_rigid_pressure_preserving_rotation() {
        let elements = handwriting(&[20.0], 8);
        let alignment = alignment(&elements);
        assert_eq!(alignment.suggestion, Some(-9.46));
        let Element::Stroke(a) = &elements[0] else {
            unreachable!()
        };
        let Element::Stroke(b) = alignment
            .preview(&elements[..1], alignment.suggestion.unwrap())
            .unwrap()
            .remove(0)
        else {
            unreachable!()
        };
        assert_eq!(a.w, b.w);
        assert_eq!(
            b.p.iter().skip(2).step_by(3).copied().collect::<Vec<_>>(),
            [0.25, 0.6, 0.8]
        );
        let length = |s: &Stroke| (s.p[0] - s.p[6]).hypot(s.p[1] - s.p[7]);
        assert!((length(a) - length(&b)).abs() < 0.02);
        assert!(alignment.transform(46.0).is_err());
    }

    #[test]
    fn multiple_lines_short_selection_and_mixed_objects_get_no_suggestion() {
        assert_eq!(alignment(&handwriting(&[0.0, 60.0], 6)).suggestion, None);
        assert_eq!(alignment(&handwriting(&[20.0], 2)).suggestion, None);
        let mixed = [
            handwriting(&[20.0], 1).remove(0),
            serde_json::from_value(serde_json::json!({
                "t":"x","id":"text","x":0,"y":0,"text":"A","size":14,"c":-1
            }))
            .unwrap(),
        ];
        assert!(InkAlignment::for_selection(&mixed, &["20-0".into(), "text".into()]).is_none());
    }

    /// Three words of two strokes each, written level but each at another height (`baselines`), `gap` apart.
    fn words(baselines: &[f64]) -> Vec<Element> {
        baselines
            .iter()
            .enumerate()
            .flat_map(|(w, &base)| {
                (0..2).map(move |l| {
                    let x = w as f64 * 70.0 + l as f64 * 16.0;
                    // A letter from the x-height down to the baseline, ink mostly near the line.
                    let mut p = Vec::new();
                    for k in 0..=10 {
                        let t = k as f64 / 10.0;
                        p.extend([x + 12.0 * t, base - 12.0 * (1.0 - t).powi(2), 0.5]);
                    }
                    Element::Stroke(Stroke {
                        id: format!("w{w}-{l}"),
                        pen: "BALLPOINT".into(),
                        c: -1,
                        w: 1.5,
                        p,
                        d: None,
                        extra: Default::default(),
                    })
                })
            })
            .collect()
    }

    #[test]
    fn each_word_moves_onto_one_baseline_without_turning() {
        let elements = words(&[100.0, 104.0, 97.0]);
        let alignment = alignment(&elements);
        let aligned = alignment.preview_words(&elements, 0.0).unwrap();
        let bottom = |e: &Element| crate::selection::bounds(e).unwrap().b;
        let bottoms: Vec<f64> = aligned.iter().map(bottom).collect();
        assert!(
            bottoms.iter().all(|b| (b - bottoms[0]).abs() < 0.05),
            "{bottoms:?}"
        );
        // Each word only moved up or down: the shape of a stroke stays.
        for (a, b) in elements.iter().zip(&aligned) {
            let (Element::Stroke(a), Element::Stroke(b)) = (a, b) else {
                unreachable!()
            };
            let dy = b.p[1] - a.p[1];
            for (p, q) in a.p.as_chunks::<3>().0.iter().zip(b.p.as_chunks::<3>().0) {
                assert_eq!(p[0], q[0]);
                assert!((q[1] - p[1] - dy).abs() < 0.011);
            }
        }
        assert!(has_words(&elements));
    }

    #[test]
    fn one_word_or_two_lines_are_not_moved_word_by_word() {
        let one = words(&[100.0]);
        assert!(word_shifts(&one).is_none());
        let mut two_lines = words(&[100.0, 101.0]);
        two_lines.extend(words(&[160.0]).into_iter().map(|mut e| {
            if let Element::Stroke(s) = &mut e {
                s.id.push_str("-second");
            }
            e
        }));
        assert!(word_shifts(&two_lines).is_none());
        let elements = handwriting(&[20.0], 8);
        let alignment = alignment(&elements);
        // Without words the result is the plain rotation.
        assert_eq!(
            alignment.preview_words(&elements[..1], 3.0).unwrap(),
            alignment.preview(&elements[..1], 3.0).unwrap()
        );
    }
}
