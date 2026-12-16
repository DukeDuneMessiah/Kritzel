//! Classic header bar: which tools always stay in the bar and which only in the expanded part
//! (user request, 2026-11-16). The UI only asks [`layout`]; the list `toolbarMore` is what gets stored.

/// Keys and labels of the tools in header bar order.
pub const TOOLS: &[(&str, &str)] = &[
    ("hand", "Handwerkzeug"),
    ("eraser", "Radierer"),
    ("lasso", "Lasso"),
    ("text", "Text"),
    ("shape", "Formen"),
    ("pdfSelect", "PDF-Text markieren"),
    ("ruler", "Lineal"),
    ("laser", "Laserpointer"),
    ("bucket", "Farbeimer"),
    // One button for the modes (shape on hold, math, magnet, only the pen); since 2026-11-24, before four buttons.
    ("modes", "Modi"),
    // One button for tape and study mode (user wish 2026-12-11): it shows the tape, or the study mode while that is
    // on. Before, "study" had its own button; a stored "study" key is dropped by [`clean`] and [`order`].
    ("cover", "Abdecken"),
    ("blocks", "Bausteine"),
];

/// Where the favorites bar ("Lieblingsstifte") of the classic view sits (user wish GitHub #2, 2026-12): at the left or
/// right edge as a column, or at the bottom edge as a row. Stored as `favoritesSide`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FavSide {
    #[default]
    Left,
    Right,
    Bottom,
}

impl FavSide {
    /// A row (bottom edge) instead of a column.
    pub fn horizontal(self) -> bool {
        self == Self::Bottom
    }
}

/// Free space the favorites bar takes from the page, as `(left, right, bottom)`. A column takes its width and the gap
/// to the page, the bottom row its height. `on` is false when the bar is hidden or does not float over the page.
pub fn fav_insets(side: FavSide, on: bool) -> (f32, f32, f32) {
    if !on {
        return (0.0, 0.0, 0.0);
    }
    match side {
        FavSide::Left => (FAV_COLUMN + 24.0, 0.0, 0.0),
        FavSide::Right => (0.0, FAV_COLUMN + 24.0, 0.0),
        FavSide::Bottom => (0.0, 0.0, FAV_ROW + 20.0),
    }
}

/// Width of the favorites column and height of the favorites row, in dp.
pub const FAV_COLUMN: f32 = 60.0;
pub const FAV_ROW: f32 = 66.0;

/// Only known keys, each once, in the order of [`TOOLS`].
pub fn clean(more: &[String]) -> Vec<String> {
    TOOLS
        .iter()
        .filter(|(key, _)| more.iter().any(|m| m == key))
        .map(|(key, _)| key.to_string())
        .collect()
}

/// Put a tool into the expanded part (`more`) or back into the bar.
pub fn set_more(list: &[String], key: &str, more: bool) -> Vec<String> {
    let mut next: Vec<String> = list.iter().filter(|k| *k != key).cloned().collect();
    if more {
        next.push(key.to_string());
    }
    clean(&next)
}

/// The tool keys in the user's order: the known keys of `saved` first (each once), then the rest in the order of
/// [`TOOLS`] (new tools appear at their standard place at the end).
pub fn order(saved: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::with_capacity(TOOLS.len());
    for key in saved {
        if let Some((k, _)) = TOOLS.iter().find(|(k, _)| k == key) {
            if !out.contains(k) {
                out.push(k);
            }
        }
    }
    for (k, _) in TOOLS {
        if !out.contains(k) {
            out.push(k);
        }
    }
    out
}

/// Move `key` to position `to` (in the full order); the result is the full order to store.
pub fn move_to(saved: &[String], key: &str, to: usize) -> Vec<String> {
    let mut keys = order(saved);
    if let Some(from) = keys.iter().position(|k| *k == key) {
        let k = keys.remove(from);
        keys.insert(to.min(keys.len()), k);
    }
    keys.into_iter().map(str::to_string).collect()
}

/// Split of the visible tools: `(bar, expanded part)` as indices into `visible`.
/// `slots` is the space in the bar. If there is an expanded part, its button takes one slot;
/// whatever no longer fits into the bar moves in front of the deliberately moved-out tools.
pub fn layout(visible: &[&str], more: &[String], slots: usize) -> (Vec<usize>, Vec<usize>) {
    let is_more = |key: &str| more.iter().any(|m| m == key);
    let pinned: Vec<usize> = (0..visible.len())
        .filter(|i| !is_more(visible[*i]))
        .collect();
    if pinned.len() == visible.len() && pinned.len() <= slots {
        return (pinned, vec![]);
    }
    let keep = pinned.len().min(slots.saturating_sub(1));
    let mut extra: Vec<usize> = pinned[keep..].to_vec();
    extra.extend((0..visible.len()).filter(|i| is_more(visible[*i])));
    extra.sort_unstable();
    (pinned[..keep].to_vec(), extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn an_own_order_keeps_known_tools_once_and_adds_new_ones_at_the_end() {
        assert_eq!(
            order(&[]),
            TOOLS.iter().map(|(k, _)| *k).collect::<Vec<_>>()
        );
        let o = order(&keys(&["text", "gone", "hand", "text"]));
        assert_eq!(&o[..3], &["text", "hand", "eraser"]);
        assert_eq!(o.len(), TOOLS.len());
        let moved = move_to(&[], "blocks", 0);
        assert_eq!(moved[0], "blocks");
        assert_eq!(moved[1], "hand");
        let back = move_to(&moved, "blocks", 99);
        assert_eq!(back.last().map(String::as_str), Some("blocks"));
    }

    #[test]
    fn everything_stays_in_the_row_when_it_fits_and_nothing_is_moved_out() {
        let visible = ["eraser", "lasso", "text"];
        assert_eq!(layout(&visible, &[], 3), (vec![0, 1, 2], vec![]));
        assert_eq!(layout(&visible, &[], 9), (vec![0, 1, 2], vec![]));
    }

    #[test]
    fn overflow_and_chosen_tools_go_behind_the_button_which_takes_one_slot() {
        let visible = ["eraser", "lasso", "text", "shape", "blocks"];
        // Not enough room for all: one slot belongs to the button.
        assert_eq!(layout(&visible, &[], 3), (vec![0, 1], vec![2, 3, 4]));
        // Deliberately moved out even though there would be room.
        let more = keys(&["lasso", "blocks"]);
        assert_eq!(layout(&visible, &more, 9), (vec![0, 2, 3], vec![1, 4]));
        // Both together, in header bar order.
        assert_eq!(layout(&visible, &more, 3), (vec![0, 2], vec![1, 3, 4]));
        // Without room everything stays reachable behind the button.
        assert_eq!(layout(&visible, &[], 0), (vec![], vec![0, 1, 2, 3, 4]));
    }

    #[test]
    fn the_stored_list_keeps_known_keys_once_in_header_order() {
        let stored = keys(&["blocks", "unbekannt", "lasso", "blocks"]);
        assert_eq!(clean(&stored), keys(&["lasso", "blocks"]));
        assert_eq!(
            set_more(&keys(&["blocks"]), "eraser", true),
            keys(&["eraser", "blocks"])
        );
        assert_eq!(
            set_more(&keys(&["eraser", "blocks"]), "blocks", false),
            keys(&["eraser"])
        );
        assert_eq!(set_more(&[], "gibtsnicht", true), Vec::<String>::new());
    }

    #[test]
    fn the_favorites_bar_takes_space_only_on_its_own_side() {
        assert_eq!(fav_insets(FavSide::Left, true), (84.0, 0.0, 0.0));
        assert_eq!(fav_insets(FavSide::Right, true), (0.0, 84.0, 0.0));
        assert_eq!(fav_insets(FavSide::Bottom, true), (0.0, 0.0, 86.0));
        assert_eq!(fav_insets(FavSide::Right, false), (0.0, 0.0, 0.0));
        assert!(FavSide::Bottom.horizontal() && !FavSide::Right.horizontal());
        assert_eq!(FavSide::default(), FavSide::Left);
    }

    #[test]
    fn the_side_is_stored_as_a_word_and_an_old_settings_file_stays_left() {
        assert_eq!(
            serde_json::to_string(&FavSide::Bottom).unwrap(),
            "\"bottom\""
        );
        assert_eq!(
            serde_json::from_str::<FavSide>("\"right\"").unwrap(),
            FavSide::Right
        );
        let old: crate::settings::Settings =
            serde_json::from_str("{\"showFavorites\":true}").unwrap();
        assert_eq!(old.favorites_side, FavSide::Left);
        let s = crate::settings::Settings {
            favorites_side: FavSide::Right,
            ..Default::default()
        };
        let back: crate::settings::Settings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.favorites_side, FavSide::Right);
    }
}
