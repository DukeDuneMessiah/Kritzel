//! Classic header bar: which tools always stay in the bar and which only in the expanded part
//! (user request, 2026-11-16). The UI only asks [`layout`]; the list `toolbarMore` is what gets stored.

/// Keys and labels of the tools in header bar order.
pub const TOOLS: &[(&str, &str)] = &[
    ("hand", "Handwerkzeug"),
    ("eraser", "Radierer"),
    ("lasso", "Lasso"),
    ("text", "Text"),
    ("shape", "Formen"),
    ("pdfText", "PDF-Text einfügen"),
    ("pdfSelect", "PDF-Text markieren"),
    ("ruler", "Lineal"),
    ("hold", "Zeichnen und Halten"),
    ("math", "Mathe-Modus"),
    ("snap", "Einrasten"),
    ("stylusOnly", "Nur der Stift zeichnet"),
    ("cover", "Abdecken"),
    ("study", "Lernmodus"),
    ("favorites", "Gespeicherte Stifte"),
    ("blocks", "Bausteine"),
    ("pages", "Seitenleiste"),
];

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
}
