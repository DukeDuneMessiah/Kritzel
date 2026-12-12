//! Selection bar: which buttons appear in which order, for every kind of selection.
//!
//! The bar always has the same structure, whether at the top center or at the selection and whatever it looks like:
//!
//! ```text
//! [count] [specific … | specific …] | Duplicate Copy Cut Delete | More [Done]
//! ```
//!
//! - **Specific** depends on what is selected: width and color for ink, fill for shapes, align
//!   handwriting for handwriting, the text formats when writing in a text box. With a mixed selection only
//!   what applies to **all** selected elements appears (project decision, 2026-11-09), so no button silently skips
//!   part of the selection.
//! - **Common** sits on the right and is the same for every selection. Whatever does not work there stays grayed out in
//!   its place.
//! - **More** collects rare things (paste, lock, order, …).
//!
//! Scaling with − and + no longer exists in the bar: that is done with the corner handles.
//! A single, unlocked text box is always [`Subject::Text`], even if it was selected by hand or with the lasso:
//! selecting and writing are the same selection (user request, 2026-11-09). Several text boxes stay objects.
//! The UIs only draw what [`layout`] returns; new buttons are added here.

use crate::model::Element;
use std::collections::HashSet;

/// A button of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Item {
    // Ink (strokes and shapes), color also for text boxes
    InkWidth,
    Color,
    /// Fill or empty shapes.
    ShapeFill,
    /// Straighten handwriting (`ink_alignment`).
    AlignHandwriting,
    // Textfeld in Bearbeitung
    TextFont,
    TextColor,
    TextSize,
    TextStyle,
    TextAlign,
    TextList,
    TextHighlight,
    TextLink,
    TextFrame,
    /// Comment on the highlighted characters, without a highlight on the whole box (as in Word). Directly in the
    /// bar while writing, like "Kommentieren" on PDF text (user request 2026-11-30; before only in "Mehr").
    TextComment,
    // A chart (like the legacy Android chart bar)
    DiagramAxes,
    DiagramTidy,
    DiagramCurve,
    DiagramValues,
    /// Edit a linked table directly.
    TableEdit,
    /// Edit a Markdown card.
    NoteEdit,
    /// Clip (PDF clip, copy frame, task): remove or show the background again (`clip`).
    ClipBackground,
    /// Lock images: directly in the bar instead of in the "Mehr" (more) menu (bug list 2026-11-12).
    LockObject,
    // Gemeinsam
    Duplicate,
    Copy,
    Cut,
    Delete,
}

/// Entry in the "Mehr" (more) menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MoreItem {
    Paste,
    Lock,
    Unlock,
    ToFront,
    ToBack,
    /// Text box: remove the fixed width.
    AutoWidth,
    /// Study mode: put tape over the selection (legacy Android "Abdecken", cover).
    Cover,
    /// Cycles the ink's line style: solid, dashed, dotted, dash-dot.
    LineStyle,
    /// Saves the selection as a snippet (opens the snippet gallery).
    SaveBlock,
    /// Comment on the selection (as in Word): the selection is highlighted in the comment's color.
    Comment,
    /// Cycles the number of repetitions of a selected sine (1 to 8).
    SineWaves,
    /// Turns drawings a quarter clockwise (circuit symbols).
    Turn,
    /// Mirrors drawings left to right.
    Mirror,
    /// Dissolves components so their elements can be selected one by one.
    Ungroup,
    /// Scales the selection by an exact factor (opens a dialog).
    Size,
}

/// Button with state: `enabled = false` means grayed out in its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Entry<T> {
    pub item: T,
    pub enabled: bool,
}

impl<T> Entry<T> {
    fn on(item: T) -> Self {
        Entry {
            item,
            enabled: true,
        }
    }
}

/// Finished structure of the bar, from left to right.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Layout {
    /// Number of selected elements at the far left (only for objects).
    pub count: Option<usize>,
    /// Specific buttons in groups; a divider stands between the groups.
    pub specific: Vec<Vec<Entry<Item>>>,
    /// Immer dieselben vier, in dieser Reihenfolge.
    pub common: [Entry<Item>; 4],
    /// Content of "Mehr" (more); the button is always there, grayed out when empty.
    pub more: Vec<Entry<MoreItem>>,
    /// "Fertig" (done) button at the end (writing text).
    pub done: bool,
}

impl Layout {
    /// All buttons in order, for tests and simple UIs.
    pub fn items(&self) -> impl Iterator<Item = Entry<Item>> + '_ {
        self.specific
            .iter()
            .flatten()
            .copied()
            .chain(self.common.iter().copied())
    }
}

/// Which kinds occur in the selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub count: usize,
    pub strokes: usize,
    pub shapes: usize,
    pub fillable_shapes: usize,
    pub texts: usize,
    pub images: usize,
    /// Images that show a linked table (also counted in `images`).
    pub tables: usize,
    /// Of the images, Markdown cards.
    pub notes: usize,
    /// Images that show a chart from a table (also counted in `images`).
    pub charts: usize,
    /// Clips with a stored original (switchable background, also counted in `images`).
    pub clips: usize,
    pub diagrams: usize,
    /// Comments and unknown elements.
    pub other: usize,
    pub locked: usize,
    /// Elements that belong to a component.
    pub parts: usize,
    /// Sine shapes whose number of periods can be changed (`shapes::sine_periods`).
    pub sines: usize,
    /// Study tape in the selection (user wish 2026-12-12), also counted in `count`.
    pub tapes: usize,
}

impl Summary {
    pub fn of(elements: &[Element], selected: &[String]) -> Summary {
        let ids: HashSet<&str> = selected.iter().map(String::as_str).collect();
        let mut s = Summary::default();
        for e in elements
            .iter()
            .filter(|e| e.id().is_some_and(|id| ids.contains(id)))
        {
            s.count += 1;
            if e.locked() {
                s.locked += 1;
            }
            if crate::schematic::part_of(e).is_some() {
                s.parts += 1;
            }
            match e {
                Element::Stroke(_) => s.strokes += 1,
                Element::Shape(shape) => {
                    s.shapes += 1;
                    if crate::shapes::sine_periods(shape).is_some() {
                        s.sines += 1;
                    }
                    if crate::selection::fillable(shape) {
                        s.fillable_shapes += 1;
                    }
                }
                Element::Text(_) => s.texts += 1,
                Element::Image(image) => {
                    s.images += 1;
                    if crate::linked_table::is_table(image) {
                        s.tables += 1;
                    }
                    if crate::markdown_card::is_note(image) {
                        s.notes += 1;
                    }
                    if crate::chart::is_chart(image) {
                        s.charts += 1;
                    }
                    if crate::clip::background_cleared(image).is_some() {
                        s.clips += 1;
                    }
                }
                Element::Diagram(_) => s.diagrams += 1,
                Element::Comment(_) | Element::Unknown(_) => s.other += 1,
            }
        }
        s
    }

    /// The same selection with `tapes` study tapes (they live beside the elements, `study::StudyData`).
    pub fn with_tapes(mut self, tapes: usize) -> Summary {
        self.count += tapes;
        self.tapes += tapes;
        self
    }

    fn all(&self, n: usize) -> bool {
        self.count > 0 && n == self.count
    }
}

/// What the bar is currently showing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subject {
    /// Selected objects on the page.
    Objects(Summary),
    /// A text box is currently being written. `fixed_width`: the box has a fixed width.
    Text { fixed_width: bool },
}

/// Structure of the bar for this selection.
pub fn layout(subject: Subject) -> Layout {
    match subject {
        Subject::Objects(s) => objects(s),
        Subject::Text { fixed_width } => Layout {
            count: None,
            specific: vec![
                [
                    Item::TextFont,
                    Item::TextColor,
                    Item::TextSize,
                    Item::TextStyle,
                    Item::TextAlign,
                    Item::TextList,
                ]
                .map(Entry::on)
                .to_vec(),
                [
                    Item::TextHighlight,
                    Item::TextLink,
                    Item::TextFrame,
                    Item::TextComment,
                ]
                .map(Entry::on)
                .to_vec(),
            ],
            // Copy, cut and delete act on the highlighted text, without a highlight on the whole box.
            // Duplicate takes the box and puts a copy next to it.
            common: [
                Entry::on(Item::Duplicate),
                Entry::on(Item::Copy),
                Entry::on(Item::Cut),
                Entry::on(Item::Delete),
            ],
            more: vec![Entry {
                item: MoreItem::AutoWidth,
                enabled: fixed_width,
            }],
            done: true,
        },
    }
}

fn objects(s: Summary) -> Layout {
    let unlocked = s.count > s.locked;
    // Only text boxes (several, or one that is not locked): formats that apply to whole boxes.
    let text_only = unlocked && s.all(s.texts);
    let mut ink = Vec::new();
    if unlocked && s.all(s.strokes + s.shapes) {
        ink.push(Entry::on(Item::InkWidth));
    }
    // Color applies to ink, text boxes and tape (core `selection::Command::Recolor`, `cover_tools::selection_edit`).
    if unlocked && s.all(s.strokes + s.shapes + s.texts + s.tapes) {
        ink.push(Entry::on(Item::Color));
    }
    // A whole component (circuit symbol) can be filled although its leads and bars are lines: the command only
    // touches its closed shapes (`selection::apply` skips the rest).
    let component_fill = s.fillable_shapes > 0 && s.parts == s.count && s.all(s.strokes + s.shapes);
    if unlocked && (s.all(s.fillable_shapes) || component_fill) {
        ink.push(Entry::on(Item::ShapeFill));
    }
    let mut specific = if text_only {
        vec![
            [
                Item::TextFont,
                Item::TextColor,
                Item::TextSize,
                Item::TextStyle,
                Item::TextAlign,
            ]
            .map(Entry::on)
            .to_vec(),
            [Item::TextHighlight, Item::TextFrame]
                .map(Entry::on)
                .to_vec(),
        ]
    } else {
        vec![ink]
    };
    if unlocked && s.all(s.strokes) {
        specific.push(vec![Entry::on(Item::AlignHandwriting)]);
    }
    if unlocked && s.count == 1 && s.diagrams == 1 {
        specific.push(
            [
                Item::DiagramAxes,
                Item::DiagramTidy,
                Item::DiagramCurve,
                Item::DiagramValues,
            ]
            .map(Entry::on)
            .to_vec(),
        );
    }
    if unlocked && s.count == 1 && s.tables == 1 {
        specific.push(vec![Entry::on(Item::TableEdit)]);
    }
    if unlocked && s.count == 1 && s.notes == 1 {
        specific.push(vec![Entry::on(Item::NoteEdit)]);
    }
    // Drawn from data, not pictures of their own.
    let drawn = s.tables + s.charts + s.notes;
    // A single image: toggle the background if the original is stored, otherwise grayed out (ordinary
    // image or a clip from an older notebook; the UI shows the hint, core `clip::unavailable_reason`).
    // A locked clip keeps the button: tasks are locked when they go into the notebook, and the lock pins position and
    // size, not the rendering. A locked ordinary image, like everything locked, gets nothing specific.
    if s.count == 1 && s.images == 1 && drawn == 0 && (unlocked || s.clips == 1) {
        specific.push(vec![Entry::on(Item::ClipBackground)]);
    }
    // Only images: "Sperren" (lock) right in the bar (an unlocked image).
    let lock_in_bar = unlocked && s.images > 0 && s.all(s.images) && drawn == 0;
    if lock_in_bar {
        specific.push(vec![Entry::on(Item::LockObject)]);
    }
    specific.retain(|group| !group.is_empty());
    let any = s.count > 0;
    let common = [Item::Duplicate, Item::Copy, Item::Cut, Item::Delete]
        .map(|item| Entry { item, enabled: any });
    // Locking, order, covering, blocks and comments are for page elements, not for tape alone.
    let elements = s.count > s.tapes;
    let mut more = vec![Entry::on(MoreItem::Paste)];
    // For images "Sperren" (lock) is already in the bar (`Item::LockObject`), only "Entsperren" (unlock) stays in the
    // menu.
    if !lock_in_bar || s.locked > 0 {
        more.push(Entry {
            item: if s.locked > 0 {
                MoreItem::Unlock
            } else {
                MoreItem::Lock
            },
            enabled: elements,
        });
    }
    more.extend([
        Entry {
            item: MoreItem::ToFront,
            enabled: elements,
        },
        Entry {
            item: MoreItem::ToBack,
            enabled: elements,
        },
    ]);
    // More from the legacy Android bar.
    if unlocked && s.all(s.strokes + s.shapes) {
        more.push(Entry::on(MoreItem::LineStyle));
        if s.sines == 1 && s.count == 1 {
            more.push(Entry::on(MoreItem::SineWaves));
        }
        more.push(Entry::on(MoreItem::Turn));
        more.push(Entry::on(MoreItem::Mirror));
    }
    if unlocked && s.parts > 0 {
        more.push(Entry::on(MoreItem::Ungroup));
    }
    if unlocked {
        more.push(Entry::on(MoreItem::Size));
    }
    more.push(Entry {
        item: MoreItem::Cover,
        enabled: elements,
    });
    more.push(Entry {
        item: MoreItem::SaveBlock,
        enabled: unlocked && elements,
    });
    more.push(Entry {
        item: MoreItem::Comment,
        enabled: elements && s.other + s.tapes < s.count,
    });
    Layout {
        count: Some(s.count),
        specific,
        common,
        more,
        done: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_solid_fill_is_fully_opaque_and_the_tint_stays_translucent() {
        use crate::selection::{apply, Command};
        let elements: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":0,"w":2,"p":[0,0,50,40]}
        ]))
        .unwrap();
        let ids = vec!["r".to_string()];
        let alpha = |els: &[Element]| match &els[0] {
            Element::Shape(s) => (s.f.unwrap() as u32) >> 24,
            _ => panic!(),
        };
        let tint = apply(&elements, &ids, &Command::FillColor { color: 0xFF12_3456 }).unwrap();
        assert_eq!(alpha(&tint), 0x59);
        let solid = apply(&elements, &ids, &Command::FillSolid { color: 0xFF12_3456 }).unwrap();
        assert_eq!(alpha(&solid), 0xFF);
        match &solid[0] {
            Element::Shape(s) => assert_eq!(s.f.unwrap() as u32 & 0x00ff_ffff, 0x12_3456),
            _ => panic!(),
        }
    }

    fn els(json: &str) -> Vec<Element> {
        let els: Vec<Element> = serde_json::from_str(json).unwrap();
        assert!(
            !els.iter().any(|e| matches!(e, Element::Unknown(_))),
            "Testseite passt ins Schema"
        );
        els
    }
    const PAGE: &str = r#"[
        {"t":"s","id":"s1","pen":"BALLPOINT","c":-16777216,"w":2,"p":[0,0,0.5,10,0,0.5]},
        {"t":"s","id":"s2","pen":"BALLPOINT","c":-16777216,"w":2,"p":[0,5,0.5,10,5,0.5]},
        {"t":"f","id":"r1","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[0,0,10,10]},
        {"t":"f","id":"l1","k":"LINE","pen":"BALLPOINT","c":-16777216,"w":2,"p":[0,0,10,10]},
        {"t":"x","id":"t1","x":0,"y":0,"text":"Hallo","c":-16777216,"size":18},
        {"t":"i","id":"i1","file":"a.png","x":0,"y":0,"w":10,"h":10},
        {"t":"i","id":"i2","file":"b.png","x":0,"y":0,"w":10,"h":10,"lk":true}
    ]"#;
    fn for_ids(ids: &[&str]) -> Layout {
        let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
        layout(Subject::Objects(Summary::of(&els(PAGE), &ids)))
    }
    fn specific(l: &Layout) -> Vec<Item> {
        l.specific.iter().flatten().map(|e| e.item).collect()
    }
    const COMMON: [Item; 4] = [Item::Duplicate, Item::Copy, Item::Cut, Item::Delete];

    /// User wish 2026-12-12: tape in a lasso selection takes the color with the ink and has the common buttons;
    /// commands for page elements are greyed out for tape alone.
    #[test]
    fn tape_takes_the_color_and_the_common_buttons() {
        let ids: Vec<String> = ["s1"].iter().map(|s| s.to_string()).collect();
        let mixed = layout(Subject::Objects(
            Summary::of(&els(PAGE), &ids).with_tapes(1),
        ));
        assert_eq!(mixed.count, Some(2));
        assert_eq!(specific(&mixed), [Item::Color], "no width for tape");
        let only = layout(Subject::Objects(Summary::default().with_tapes(2)));
        assert_eq!(only.count, Some(2));
        assert_eq!(specific(&only), [Item::Color]);
        assert!(only.common.iter().all(|e| e.enabled));
        let enabled = |item: MoreItem| only.more.iter().find(|e| e.item == item).map(|e| e.enabled);
        assert_eq!(enabled(MoreItem::Paste), Some(true));
        assert_eq!(enabled(MoreItem::Size), Some(true));
        for item in [
            MoreItem::Lock,
            MoreItem::ToFront,
            MoreItem::ToBack,
            MoreItem::Cover,
            MoreItem::SaveBlock,
            MoreItem::Comment,
        ] {
            assert_eq!(enabled(item), Some(false), "{item:?}");
        }
    }

    #[test]
    fn every_selection_ends_with_the_same_common_part() {
        for ids in [
            &["s1"][..],
            &["r1"],
            &["t1"],
            &["i1"],
            &["s1", "i1"],
            &["i2"],
        ] {
            let l = for_ids(ids);
            assert_eq!(l.common.map(|e| e.item), COMMON, "{ids:?}");
            assert!(l.common.iter().all(|e| e.enabled));
            assert_eq!(l.count, Some(ids.len()));
            assert!(!l.done);
        }
        let text = layout(Subject::Text { fixed_width: false });
        assert_eq!(text.common.map(|e| e.item), COMMON);
        assert!(text.common[0].enabled, "Duplizieren auch beim Schreiben");
        assert!(text.done);
    }

    #[test]
    fn handwriting_gets_ink_controls_and_alignment() {
        assert_eq!(
            specific(&for_ids(&["s1", "s2"])),
            [Item::InkWidth, Item::Color, Item::AlignHandwriting]
        );
        assert_eq!(
            for_ids(&["s1"]).specific.len(),
            2,
            "Teiler zwischen Tinte und Ausrichten"
        );
    }

    #[test]
    fn mixed_selection_shows_only_what_applies_to_all() {
        // Stroke + rectangle: ink yes, fill and align no.
        assert_eq!(
            specific(&for_ids(&["s1", "r1"])),
            [Item::InkWidth, Item::Color]
        );
        // Stroke + text: only the color.
        assert_eq!(specific(&for_ids(&["s1", "t1"])), [Item::Color]);
        // Stroke + image: nothing specific.
        assert!(specific(&for_ids(&["s1", "i1"])).is_empty());
        // Fillable + non-fillable: no fill.
        assert_eq!(
            specific(&for_ids(&["r1", "l1"])),
            [Item::InkWidth, Item::Color]
        );
        assert_eq!(
            specific(&for_ids(&["r1"])),
            [Item::InkWidth, Item::Color, Item::ShapeFill]
        );
    }

    #[test]
    fn a_whole_circuit_symbol_can_be_filled_and_only_its_closed_shapes_take_the_color() {
        use crate::selection::{apply, Command};
        for name in ["Widerstand", "Diode", "Operationsverstärker"] {
            let elements = crate::schematic::symbols()
                .into_iter()
                .find(|b| b.name == name)
                .unwrap()
                .elements;
            let ids: Vec<String> = elements
                .iter()
                .filter_map(|e| e.id().map(str::to_owned))
                .collect();
            let l = layout(Subject::Objects(Summary::of(&elements, &ids)));
            let items: Vec<Item> = l.specific.iter().flatten().map(|e| e.item).collect();
            assert!(items.contains(&Item::ShapeFill), "{name}");
            let filled =
                apply(&elements, &ids, &Command::FillColor { color: 0xFFFF_0000 }).unwrap();
            let fills: Vec<bool> = filled
                .iter()
                .filter_map(|e| match e {
                    Element::Shape(s) => Some((s.k.as_str(), s.f.is_some())),
                    _ => None,
                })
                .map(|(k, f)| f == matches!(k, "RECT" | "POLY"))
                .collect();
            assert!(fills.iter().all(|ok| *ok), "{name}");
            assert!(
                filled
                    .iter()
                    .any(|e| matches!(e, Element::Shape(s) if s.f.is_some())),
                "{name}"
            );
        }
    }

    #[test]
    fn more_offers_paste_lock_and_order() {
        let more = |l: Layout| l.more.iter().map(|e| e.item).collect::<Vec<_>>();
        // An image is locked right in the bar (`Item::LockObject`); there is nothing for it in the menu.
        assert_eq!(
            more(for_ids(&["i1"])),
            [
                MoreItem::Paste,
                MoreItem::ToFront,
                MoreItem::ToBack,
                MoreItem::Size,
                MoreItem::Cover,
                MoreItem::SaveBlock,
                MoreItem::Comment
            ]
        );
        assert!(
            more(for_ids(&["s1", "r1"])).contains(&MoreItem::LineStyle),
            "Strichart nur bei Tinte"
        );
        assert_eq!(more(for_ids(&["i1", "i2"]))[1], MoreItem::Unlock);
        let text = layout(Subject::Text { fixed_width: true });
        assert_eq!(
            text.more,
            [Entry::on(MoreItem::AutoWidth)],
            "commenting is a button in the bar while writing"
        );
        assert!(!layout(Subject::Text { fixed_width: false }).more[0].enabled);
    }

    #[test]
    fn several_text_boxes_get_the_whole_field_formats() {
        let page = r#"[
            {"t":"x","id":"a","text":"A","x":0,"y":0,"size":18,"c":0},
            {"t":"x","id":"b","text":"B","x":0,"y":40,"size":18,"c":0}
        ]"#;
        let ids = vec!["a".to_string(), "b".to_string()];
        let l = layout(Subject::Objects(Summary::of(&els(page), &ids)));
        assert_eq!(
            specific(&l),
            [
                Item::TextFont,
                Item::TextColor,
                Item::TextSize,
                Item::TextStyle,
                Item::TextAlign,
                Item::TextHighlight,
                Item::TextFrame,
            ]
        );
        assert_eq!(l.count, Some(2));
    }

    #[test]
    fn a_diagram_or_a_table_gets_its_own_tools() {
        let page = r#"[
            {"t":"g","id":"g","x":0,"y":0,"w":200,"h":150},
            {"t":"i","id":"tab","file":"t.png","x":0,"y":200,"w":100,"h":50,"table":{"path":"a.csv"}}
        ]"#;
        let pick = |ids: &[&str]| {
            let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
            specific(&layout(Subject::Objects(Summary::of(
                &serde_json::from_str::<Vec<Element>>(page).unwrap(),
                &ids,
            ))))
        };
        assert_eq!(
            pick(&["g"]),
            [
                Item::DiagramAxes,
                Item::DiagramTidy,
                Item::DiagramCurve,
                Item::DiagramValues
            ]
        );
        assert_eq!(pick(&["tab"]), [Item::TableEdit]);
        assert!(pick(&["g", "tab"]).is_empty(), "gemischt nur Gemeinsames");
    }

    #[test]
    fn only_locked_items_get_no_specific_controls() {
        assert!(specific(&for_ids(&["i2"])).is_empty());
    }

    #[test]
    fn a_clip_can_switch_its_background_even_when_locked() {
        let page = r#"[
            {"t":"i","id":"clip","file":"a.png","x":0,"y":0,"w":10,"h":10,"clipOriginal":"o.png","clipClear":true},
            {"t":"i","id":"task","file":"b.png","x":0,"y":0,"w":10,"h":10,"lk":true,"clipOriginal":"p.png"},
            {"t":"i","id":"photo","file":"c.png","x":0,"y":0,"w":10,"h":10},
            {"t":"i","id":"tab","file":"t.png","x":0,"y":0,"w":10,"h":10,"table":{"path":"a.csv"}},
            {"t":"i","id":"note","file":"n.png","x":0,"y":0,"w":10,"h":10,"markdown":{"text":"a","w":280}}
        ]"#;
        let pick = |ids: &[&str]| {
            let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
            layout(Subject::Objects(Summary::of(&els(page), &ids)))
                .specific
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        };
        let on = Entry::on(Item::ClipBackground);
        let lock = Entry::on(Item::LockObject);
        assert_eq!(pick(&["clip"]), [on, lock], "Sperren gleich in der Leiste");
        assert_eq!(pick(&["task"]), [on], "gesperrte Aufgabe");
        // An ordinary image can also remove its background (it becomes the original itself).
        assert_eq!(pick(&["photo"]), [on, lock]);
        assert_eq!(pick(&["tab"]), [Entry::on(Item::TableEdit)]);
        assert_eq!(pick(&["note"]), [Entry::on(Item::NoteEdit)]);
        assert_eq!(
            pick(&["clip", "photo"]),
            [lock],
            "mehrere Bilder: nur Sperren, der Hintergrund gilt für ein einzelnes Bild"
        );
    }

    #[test]
    fn writing_text_shows_formats_then_marking_tools() {
        let l = layout(Subject::Text { fixed_width: false });
        assert_eq!(l.count, None);
        assert_eq!(
            specific(&l),
            [
                Item::TextFont,
                Item::TextColor,
                Item::TextSize,
                Item::TextStyle,
                Item::TextAlign,
                Item::TextList,
                Item::TextHighlight,
                Item::TextLink,
                Item::TextFrame,
                Item::TextComment,
            ]
        );
        assert_eq!(l.specific.len(), 2);
    }
}
