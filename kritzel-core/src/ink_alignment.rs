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
}
