//! An erase gesture keeps its working state in Rust; point queries need neither JSON nor a page copy.
use crate::{
    geom,
    model::{Element, Page, Stroke},
    selection, stroke_tools,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EraserMode {
    #[default]
    Stroke,
    Pixel,
    Standard,
}

/// What the eraser may erase ("Radierer-Filter", like Goodnotes' eraser filter): the eraser ignores marks of a kind
/// that is switched off. All on by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EraseFilter {
    /// Ink of the pens (ballpoint, fountain pen, brush, calligraphy nib, colored pencil) and shapes drawn with them.
    pub pens: bool,
    pub pencil: bool,
    pub marker: bool,
    /// Text boxes (setting `eraserErasesText`).
    pub text: bool,
}

impl Default for EraseFilter {
    fn default() -> Self {
        EraseFilter {
            pens: true,
            pencil: true,
            marker: true,
            text: false,
        }
    }
}

impl EraseFilter {
    /// Ink of pen kind `pen` may be erased.
    pub fn allows_pen(&self, pen: &str) -> bool {
        match pen {
            "PENCIL" => self.pencil,
            "HIGHLIGHTER" => self.marker,
            _ => self.pens,
        }
    }
}
pub struct EraserSession {
    page: Page,
    mode: EraserMode,
    radius: f64,
    namespace: String,
    next_id: u64,
    used: HashSet<String>,
    last: Option<(f64, f64)>,
    changed: bool,
    revision: u64,
    changed_shapes: HashSet<String>,
    /// What may be erased (pens, pencil, marker, text boxes).
    filter: EraseFilter,
}
impl EraserSession {
    pub fn new(
        page: Page,
        mode: EraserMode,
        radius: f64,
        namespace: String,
    ) -> Result<Self, String> {
        if !radius.is_finite()
            || radius <= 0.0
            || namespace.is_empty()
            || namespace.len() > 100
            || namespace
                .bytes()
                .any(|b| !b.is_ascii_alphanumeric() && b != b'-' && b != b'_')
        {
            return Err("Ungültige Radierparameter.".into());
        }
        let used = page
            .elements
            .iter()
            .filter_map(Element::id)
            .map(str::to_owned)
            .collect();
        Ok(Self {
            page,
            mode,
            radius,
            namespace,
            next_id: 0,
            used,
            last: None,
            changed: false,
            revision: 0,
            changed_shapes: HashSet::new(),
            filter: EraseFilter::default(),
        })
    }
    pub fn page(&self) -> &Page {
        &self.page
    }
    pub fn into_page(self) -> Page {
        self.page
    }
    pub fn changed(&self) -> bool {
        self.changed
    }

    /// Shape outlines changed in place by the latest sample, so renderers can refresh them by ID.
    pub fn changed_shapes(&self) -> &HashSet<String> {
        &self.changed_shapes
    }
    /// Should touched text boxes disappear? Off: the eraser leaves them alone.
    pub fn set_erase_text(&mut self, erase: bool) {
        self.filter.text = erase;
    }

    /// What the eraser may erase; marks of a kind switched off stay.
    pub fn set_filter(&mut self, filter: EraseFilter) {
        self.filter = filter;
    }

    pub fn set_radius(&mut self, radius: f64) -> Result<(), String> {
        if !radius.is_finite() || radius <= 0. {
            return Err("Ungültiger Radierradius.".into());
        }
        self.radius = radius;
        Ok(())
    }
    fn id(&mut self) -> String {
        loop {
            self.next_id += 1;
            let id = format!("{}-{}", self.namespace, self.next_id);
            if self.used.insert(id.clone()) {
                return id;
            }
        }
    }
    pub fn sample(&mut self, x: f64, y: f64) -> Result<bool, String> {
        self.changed_shapes.clear();
        if !x.is_finite() || !y.is_finite() {
            return Err("Ungültige Radierposition.".into());
        }
        let before = self.revision;
        let (a, b) = self.last.unwrap_or((x, y));
        let steps = ((x - a).hypot(y - b) / (self.radius * 0.5).max(0.5))
            .ceil()
            .max(1.0);
        if steps > 10000.0 {
            return Err("Radierbewegung ist zu gross.".into());
        }
        for index in 1..=steps as usize {
            let t = index as f64 / steps;
            self.erase_at(a + (x - a) * t, b + (y - b) * t)?;
        }
        self.last = Some((x, y));
        Ok(self.revision != before)
    }
    fn erase_at(&mut self, x: f64, y: f64) -> Result<(), String> {
        for index in (0..self.page.elements.len()).rev() {
            let element = &self.page.elements[index];
            if element.locked() {
                continue;
            }
            let Some(bounds) = selection::bounds(element) else {
                continue;
            };
            if !bounds.expanded(self.radius).contains(x, y) {
                continue;
            }
            if matches!(element, Element::Shape(s) if geom::is_math_shape(&s.k) && self.filter.allows_pen(&s.pen))
            {
                self.erase_math_shape(index, x, y)?;
                continue;
            }
            // A plain shape keeps being a shape: the eraser only notes which stretches of its outline are gone.
            if self.mode != EraserMode::Stroke
                && matches!(&self.page.elements[index], Element::Shape(s)
                    if self.filter.allows_pen(&s.pen) && crate::schematic::plain(&s.extra) == s.extra)
            {
                self.cut_shape(index, x, y);
                continue;
            }
            let element = &self.page.elements[index];
            let stroke = match element {
                Element::Stroke(s) if !self.filter.allows_pen(&s.pen) => continue,
                Element::Shape(s) if !self.filter.allows_pen(&s.pen) => continue,
                Element::Stroke(s) => s.clone(),
                Element::Shape(s) => Stroke {
                    id: s.id.clone(),
                    pen: s.pen.clone(),
                    c: s.c,
                    w: s.w,
                    // An arrow keeps the head size chosen for it.
                    p: if geom::stored_head(s).is_some() {
                        geom::shape_outline(s)
                    } else {
                        geom::shape_points(&s.k, &s.p, s.w)
                    },
                    d: s.d,
                    // Cut pieces are ink: no connection points, component or wire marks.
                    extra: crate::schematic::plain(&s.extra),
                },
                Element::Text(_) if !self.filter.text => continue,
                Element::Text(_) => {
                    self.page.elements.remove(index);
                    self.changed = true;
                    self.revision += 1;
                    continue;
                }
                // Legacy Android: images, comments and charts are deleted only by the selection.
                _ => continue,
            };
            if !stroke_tools::hits_circle(&stroke, x, y, self.radius) {
                continue;
            }
            let pieces = match self.mode {
                EraserMode::Stroke => Some(Vec::new()),
                EraserMode::Standard => stroke_tools::erase_segment(stroke, x, y, self.radius),
                EraserMode::Pixel => {
                    let dense = Stroke {
                        p: stroke_tools::densify(&stroke.p, (self.radius * 0.7).max(1.5))?,
                        ..stroke
                    };
                    stroke_tools::erase_stroke(&dense, x, y, self.radius)
                }
            };
            let Some(mut pieces) = pieces else {
                continue;
            };
            for piece in &mut pieces {
                piece.id = self.id();
            }
            self.page
                .elements
                .splice(index..=index, pieces.into_iter().map(Element::Stroke));
            self.changed = true;
            self.revision += 1;
        }
        Ok(())
    }

    /// Takes the stretch of a shape's outline under the eraser away (stored as fractions of the outline length), so
    /// the shape stays editable; a shape whose whole outline is gone is deleted like a stroke.
    fn cut_shape(&mut self, index: usize, x: f64, y: f64) {
        let Element::Shape(s) = &self.page.elements[index] else {
            return;
        };
        let paths = geom::base_paths(s);
        let hit = geom::cuts_near(&paths, x, y, self.radius + s.w / 2.0);
        if hit.is_empty() {
            return;
        }
        let mut cuts = geom::cuts_of(s);
        if !geom::merge_cuts(&mut cuts, &hit) {
            return;
        }
        let gone = cuts.len() == 1 && cuts[0].0 <= 1e-6 && cuts[0].1 >= 1.0 - 1e-6;
        if gone {
            self.page.elements.remove(index);
        } else if let Element::Shape(s) = &mut self.page.elements[index] {
            if !self.changed_shapes.contains(&s.id) {
                self.changed_shapes.insert(s.id.clone());
            }
            s.extra.insert(
                geom::CUT_KEY.to_owned(),
                cuts.iter()
                    .map(|&(a, b)| serde_json::json!([a, b]))
                    .collect(),
            );
        }
        self.changed = true;
        self.revision += 1;
    }

    /// Math shapes are typeset symbols: if the eraser touches one, it disappears completely (like a text box) instead
    /// of falling apart into strokes that no longer look like the symbol.
    fn erase_math_shape(&mut self, index: usize, x: f64, y: f64) -> Result<(), String> {
        let Element::Shape(s) = &self.page.elements[index] else {
            return Ok(());
        };
        let reach = self.radius + s.w.max(1.0);
        let hit = geom::math_paths(&s.k, &s.p)
            .unwrap_or_default()
            .iter()
            .flat_map(|path| path.windows(2))
            .any(|seg| geom::seg_dist(x, y, seg[0][0], seg[0][1], seg[1][0], seg[1][1]) <= reach);
        if hit {
            self.page.elements.remove(index);
            self.changed = true;
            self.revision += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod segment_tests {
    use super::*;

    #[test]
    fn standard_leaves_a_wider_gap_only_on_the_touched_stroke() {
        let page = || Page {
            elements: serde_json::from_value(serde_json::json!([
                {"t":"s","id":"line","pen":"BALLPOINT","c":-1,"w":2,"p":[0,0,0.2,100,0,0.8]},
                {"t":"s","id":"near","pen":"BALLPOINT","c":-1,"w":2,"p":[0,6,0.5,100,6,0.5]}
            ]))
            .unwrap(),
            extra: Default::default(),
        };
        let fragments = |mode| {
            let mut session = EraserSession::new(page(), mode, 4.0, "e".into()).unwrap();
            assert!(session.sample(50.0, 0.0).unwrap());
            if mode == EraserMode::Standard {
                assert!(!session.sample(50.0, 0.0).unwrap());
            }
            let mut elements = session.into_page().elements;
            assert_eq!(elements.pop().as_ref().and_then(Element::id), Some("near"));
            elements
        };
        assert!(fragments(EraserMode::Stroke).is_empty());
        let gap = |mode| {
            let pieces = fragments(mode);
            let [Element::Stroke(left), Element::Stroke(right)] = pieces.as_slice() else {
                panic!("expected two surviving pieces of the touched stroke");
            };
            let [x, _, pressure] = *left.p.as_chunks::<3>().0.last().unwrap();
            assert_eq!(left.w, 2.0);
            assert!((pressure - (0.2 + 0.006 * x)).abs() < 1e-9);
            (x, right.p[0])
        };
        let (precision_left, precision_right) = gap(EraserMode::Pixel);
        let (standard_left, standard_right) = gap(EraserMode::Standard);
        assert!(precision_left - standard_left > 0.5);
        assert!(standard_right - precision_right > 0.5);
        assert!(standard_left > 40.0 && standard_right < 60.0);
    }
}

#[cfg(test)]
mod math_tests {
    use super::*;
    #[test]
    fn touching_a_math_symbol_erases_it_whole() {
        for mode in [EraserMode::Pixel, EraserMode::Standard, EraserMode::Stroke] {
            let shape = crate::shapes::shape_from_drag(
                "PARENS",
                (0.0, 0.0),
                (100.0, 60.0),
                "p",
                "BALLPOINT",
                -16777216,
                2.0,
            )
            .unwrap();
            let page = Page {
                elements: vec![shape],
                extra: Default::default(),
            };
            let mut session = EraserSession::new(page, mode, 4.0, "e".into()).unwrap();
            // Middle between the brackets: nothing lies there.
            assert!(!session.sample(50.0, 30.0).unwrap());
            session.last = None;
            // Touch the left bracket: the whole symbol goes, no strokes remain.
            assert!(session.sample(2.0, 30.0).unwrap());
            assert!(session.page().elements.is_empty());
        }
    }

    /// Eraser filter (user request 2026-11-30, like Goodnotes): marks of a kind switched off stay.
    #[test]
    fn the_filter_leaves_pencil_and_marker_when_they_are_switched_off() {
        let page = || Page {
            elements: serde_json::from_value(serde_json::json!([
                {"t":"s","id":"pen","pen":"BALLPOINT","c":0,"w":2,"p":[0,5,0.5,60,5,0.5]},
                {"t":"s","id":"pencil","pen":"PENCIL","c":0,"w":2,"p":[0,5,0.5,60,5,0.5]},
                {"t":"s","id":"marker","pen":"HIGHLIGHTER","c":0,"w":12,"p":[0,5,0.5,60,5,0.5]},
                {"t":"f","id":"line","k":"LINE","pen":"HIGHLIGHTER","c":0,"w":12,"p":[0,5,60,5]}
            ]))
            .unwrap(),
            extra: Default::default(),
        };
        let left = |filter: EraseFilter| {
            let mut session =
                EraserSession::new(page(), EraserMode::Stroke, 4.0, "e".into()).unwrap();
            session.set_filter(filter);
            session.sample(30.0, 5.0).unwrap();
            session
                .page()
                .elements
                .iter()
                .filter_map(|e| e.id().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        assert!(left(EraseFilter::default()).is_empty());
        assert_eq!(
            left(EraseFilter {
                pencil: false,
                marker: false,
                ..Default::default()
            }),
            ["pencil", "marker", "line"],
            "a marker shape counts as marker too"
        );
        assert_eq!(
            left(EraseFilter {
                pens: false,
                ..Default::default()
            }),
            ["pen"]
        );
    }

    /// Setting `eraserErasesText` (user request, 2026-11-09): by default, like the legacy Android app, a touched text
    /// box is deleted; when switched off it stays while strokes next to it are still erased.
    #[test]
    fn text_boxes_are_erased_only_when_the_setting_allows_it() {
        let page = || Page {
            elements: serde_json::from_value(serde_json::json!([
                {"t":"x","id":"t","text":"Hallo","x":0,"y":0,"size":20,"c":0},
                {"t":"s","id":"s","pen":"BALLPOINT","c":0,"w":2,"p":[0,5,0.5,60,5,0.5]}
            ]))
            .unwrap(),
            extra: Default::default(),
        };
        for (erase, left) in [(true, 0), (false, 1)] {
            let mut session =
                EraserSession::new(page(), EraserMode::Stroke, 4.0, "e".into()).unwrap();
            session.set_erase_text(erase);
            assert!(session.sample(10.0, 5.0).unwrap());
            let texts = session
                .page()
                .elements
                .iter()
                .filter(|e| matches!(e, Element::Text(_)))
                .count();
            assert_eq!(texts, left, "erase_text = {erase}");
            assert!(
                !session
                    .page()
                    .elements
                    .iter()
                    .any(|e| matches!(e, Element::Stroke(_))),
                "der Strich geht in beiden Fällen"
            );
        }
    }

    #[test]
    fn pieces_cut_off_a_component_are_plain_ink_and_arrows_keep_their_head() {
        let shape: crate::model::Shape = serde_json::from_value(serde_json::json!({
            "id": "a", "k": "ARROW", "pen": "BALLPOINT", "c": 0, "w": 2.0, "p": [0.0, 0.0, 100.0, 0.0],
            "pins": [0], "part": "x", "wire": true, "head": 30.0, "future": 1
        }))
        .unwrap();
        let extra = crate::schematic::plain(&shape.extra);
        assert!(["pins", "part", "wire"]
            .iter()
            .all(|k| !extra.contains_key(*k)));
        assert!(extra.contains_key("future"));
        let tall = crate::geom::shape_outline(&shape)
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| p[1].abs())
            .fold(0.0, f64::max);
        assert!(tall > 10.0, "the chosen head: {tall}");
    }
}

#[cfg(test)]
mod shape_cut_tests {
    use super::*;

    fn rect_page() -> Page {
        let shape = crate::shapes::shape_from_drag(
            "RECT",
            (0.0, 0.0),
            (100.0, 60.0),
            "r",
            "BALLPOINT",
            -16777216,
            2.0,
        )
        .unwrap();
        Page {
            elements: vec![shape],
            extra: Default::default(),
        }
    }

    fn length(paths: &[Vec<[f64; 2]>]) -> f64 {
        paths
            .iter()
            .flat_map(|p| p.windows(2))
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum()
    }

    /// User request 2026-12-09: the pixel eraser takes ink away but the object stays the same shape.
    #[test]
    fn the_pixel_eraser_leaves_a_gap_in_a_shape_and_keeps_it_a_shape() {
        let mut session =
            EraserSession::new(rect_page(), EraserMode::Pixel, 4.0, "e".into()).unwrap();
        assert!(session.sample(50.0, 0.0).unwrap());
        let [Element::Shape(s)] = session.page().elements.as_slice() else {
            panic!("the rectangle is still one shape");
        };
        assert_eq!(s.k, "RECT");
        assert_eq!(s.p, [0.0, 0.0, 100.0, 60.0]);
        let full = length(&geom::base_paths(s));
        let drawn = length(&geom::visible_paths(s).expect("a gap"));
        assert!(
            drawn < full - 6.0 && drawn > full - 14.0,
            "{drawn} of {full}"
        );
        // Erasing the same spot again changes nothing.
        session.last = None;
        assert!(!session.sample(50.0, 0.0).unwrap());
    }

    #[test]
    fn a_gap_stays_at_the_same_place_of_the_outline_when_the_shape_is_scaled() {
        let mut session =
            EraserSession::new(rect_page(), EraserMode::Pixel, 4.0, "e".into()).unwrap();
        session.sample(50.0, 0.0).unwrap();
        let mut page = session.page().clone();
        let Element::Shape(s) = &mut page.elements[0] else {
            panic!("shape");
        };
        s.p = vec![0.0, 0.0, 200.0, 120.0];
        // Twice as big: the gap is twice as wide and sits in the middle of the top edge.
        let pieces = geom::visible_paths(s).unwrap();
        let tops: Vec<f64> = pieces
            .iter()
            .flatten()
            .filter(|p| p[1].abs() < 1e-6)
            .map(|p| p[0])
            .collect();
        assert!(tops
            .iter()
            .all(|x| !(95.0..105.0).contains(x) || *x < 93.0 || *x > 107.0));
        assert!(tops.iter().any(|x| *x < 93.0) && tops.iter().any(|x| *x > 107.0));
    }

    #[test]
    fn a_shape_with_nothing_left_is_deleted_and_stroke_mode_still_deletes_whole_shapes() {
        let mut session =
            EraserSession::new(rect_page(), EraserMode::Pixel, 80.0, "e".into()).unwrap();
        assert!(session.sample(50.0, 30.0).unwrap());
        assert!(session.page().elements.is_empty());
        let mut session =
            EraserSession::new(rect_page(), EraserMode::Stroke, 4.0, "e".into()).unwrap();
        assert!(session.sample(50.0, 0.0).unwrap());
        assert!(session.page().elements.is_empty());
    }

    #[test]
    fn a_closed_outline_stays_joined_across_its_seam_unless_the_seam_is_cut() {
        let square = vec![vec![
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 10.0],
            [0.0, 10.0],
            [0.0, 0.0],
        ]];
        let one = geom::cut_paths(&square, &[(0.3, 0.4)]);
        assert_eq!(one.len(), 1, "joined at the seam");
        let two = geom::cut_paths(&square, &[(0.0, 0.1)]);
        assert_eq!(two.len(), 1);
        assert_eq!(two[0][0], [4.0, 0.0]);
    }
}
