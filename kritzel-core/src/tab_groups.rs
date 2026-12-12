//! Tab groups of the classic view (user request 2026-11-30, "like in Firefox"): open tabs can be moved by dragging,
//! dropping one tab onto another makes a group, a group can be collapsed or closed with all its tabs, and the tabs can
//! be grouped by their folder automatically. The hosts only draw and report what was dropped where; the rules live
//! here.
//!
//! The tabs are file paths in their order (setting `openTabs`); a group lists its tabs by path (setting `tabGroups`).
//! After every change [`normalize`] keeps the two consistent: a tab belongs to at most one group, groups list only
//! open tabs, empty groups disappear and the tabs of a group stand next to each other (where its first tab was).

/// A group of tabs.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TabGroup {
    /// Stable identifier (for the host's interaction ids).
    pub id: String,
    /// Shown on the group's label; empty = "Gruppe".
    pub name: String,
    /// Label and underline color, 0xRRGGBB.
    pub color: u32,
    /// Collapsed: only the label (and the active tab) is shown.
    pub collapsed: bool,
    /// Its tabs (file paths), in tab order.
    pub tabs: Vec<String>,
}

/// Colors for new groups, in turn (the folder base colors).
pub const COLORS: [u32; 8] = crate::folders::BASE_RGB;

/// Which folder level groups by folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderDepth {
    /// The top folder ("Mathe" for "Mathe/Analysis").
    Top,
    /// The folder the notebook lies in ("Mathe/Analysis").
    Exact,
}

/// Stable partition placing pinned items first while preserving relative order in both halves.
pub fn sort_pinned<T>(items: &mut [T], is_pinned: impl Fn(&T) -> bool) {
    items.sort_by_key(|item| !is_pinned(item));
}

/// Toggles `key` in the pinned list. Returns `true` if `key` is now pinned, `false` if unpinned.
pub fn toggle_pinned(pinned: &mut Vec<String>, key: &str) -> bool {
    if let Some(pos) = pinned.iter().position(|k| k == key) {
        pinned.remove(pos);
        false
    } else {
        pinned.push(key.to_owned());
        true
    }
}

/// Index of the group that contains `tab`.
pub fn group_of(groups: &[TabGroup], tab: &str) -> Option<usize> {
    groups.iter().position(|g| g.tabs.iter().any(|t| t == tab))
}

/// Keeps tabs and groups consistent (see the module documentation). Tabs keep their relative order, except that
/// the tabs of a group move up behind its first tab.
pub fn normalize(tabs: &mut Vec<String>, groups: &mut Vec<TabGroup>) {
    let mut seen = std::collections::HashSet::new();
    tabs.retain(|t| seen.insert(t.clone()));
    let mut taken = std::collections::HashSet::new();
    for group in groups.iter_mut() {
        group
            .tabs
            .retain(|t| tabs.contains(t) && taken.insert(t.clone()));
    }
    groups.retain(|g| !g.tabs.is_empty());
    let mut order = Vec::with_capacity(tabs.len());
    let mut done = std::collections::HashSet::new();
    for tab in tabs.iter() {
        if done.contains(tab) {
            continue;
        }
        match group_of(groups, tab) {
            Some(g) => {
                // All tabs of the group, in their current order, at the place of its first tab.
                let members: Vec<String> = tabs
                    .iter()
                    .filter(|t| groups[g].tabs.contains(t))
                    .cloned()
                    .collect();
                for member in &members {
                    done.insert(member.clone());
                    order.push(member.clone());
                }
                groups[g].tabs = members;
            }
            None => {
                done.insert(tab.clone());
                order.push(tab.clone());
            }
        }
    }
    *tabs = order;
}

/// Moves tab `from` into the gap before position `gap` (0 = before the first, `tabs.len()` = at the end). Between
/// two tabs of the same group it joins that group; next to a tab of its own group it stays in it; elsewhere it leaves
/// its group. `false` if nothing changed.
pub fn move_tab(
    tabs: &mut Vec<String>,
    groups: &mut Vec<TabGroup>,
    from: usize,
    gap: usize,
) -> bool {
    if from >= tabs.len() || gap > tabs.len() {
        return false;
    }
    let tab = tabs[from].clone();
    let own = group_of(groups, &tab);
    let at = if gap > from { gap - 1 } else { gap };
    let mut order = tabs.clone();
    order.remove(from);
    order.insert(at, tab.clone());
    let left = at.checked_sub(1).and_then(|i| order.get(i));
    let right = order.get(at + 1);
    let left_group = left.and_then(|t| group_of(groups, t));
    let right_group = right.and_then(|t| group_of(groups, t));
    let target = match (left_group, right_group) {
        (Some(a), Some(b)) if a == b => Some(a),
        _ if own.is_some() && (left_group == own || right_group == own) => own,
        _ => None,
    };
    let before = (tabs.clone(), groups.clone());
    for group in groups.iter_mut() {
        group.tabs.retain(|t| *t != tab);
    }
    if let Some(g) = target {
        groups[g].tabs.push(tab);
    }
    *tabs = order;
    normalize(tabs, groups);
    (tabs.clone(), groups.clone()) != before
}

/// Moves all tabs of group `group` as one block into the gap before position `gap` (0 = before the first tab,
/// `tabs.len()` = at the end; counted in `tabs` as they are). A gap inside another group moves on to the end of that
/// group, so groups are never split. `false` if nothing changed (user wish 2026-11-30: drag a whole group by its
/// label).
pub fn move_group(
    tabs: &mut Vec<String>,
    groups: &mut Vec<TabGroup>,
    group: usize,
    gap: usize,
) -> bool {
    let Some(members) = groups.get(group).map(|g| g.tabs.clone()) else {
        return false;
    };
    if gap > tabs.len() || members.is_empty() {
        return false;
    }
    let is_member = |t: &String| members.contains(t);
    let rest: Vec<String> = tabs.iter().filter(|t| !is_member(t)).cloned().collect();
    let block: Vec<String> = tabs.iter().filter(|t| is_member(t)).cloned().collect();
    let mut at = tabs[..gap].iter().filter(|t| !is_member(t)).count();
    while at > 0 && at < rest.len() {
        match (group_of(groups, &rest[at - 1]), group_of(groups, &rest[at])) {
            (Some(a), Some(b)) if a == b => at += 1,
            _ => break,
        }
    }
    let mut order = rest[..at].to_vec();
    order.extend(block);
    order.extend_from_slice(&rest[at..]);
    if order == *tabs {
        return false;
    }
    *tabs = order;
    normalize(tabs, groups);
    true
}

/// Drops tab `from` onto tab `target`: it joins the target's group, or both form a new group (with `id`, `name`
/// and `color`). The dropped tab lands right after the target. Returns the index of the group.
pub fn group_onto(
    tabs: &mut Vec<String>,
    groups: &mut Vec<TabGroup>,
    from: usize,
    target: usize,
    id: &str,
    name: &str,
    color: u32,
) -> Option<usize> {
    if from == target || from >= tabs.len() || target >= tabs.len() {
        return None;
    }
    let (tab, onto) = (tabs[from].clone(), tabs[target].clone());
    for group in groups.iter_mut() {
        group.tabs.retain(|t| *t != tab);
    }
    let group = match group_of(groups, &onto) {
        Some(g) => g,
        None => {
            groups.push(TabGroup {
                id: id.into(),
                name: name.into(),
                color,
                collapsed: false,
                tabs: vec![onto.clone()],
            });
            groups.len() - 1
        }
    };
    groups[group].tabs.push(tab.clone());
    tabs.retain(|t| *t != tab);
    let at = tabs
        .iter()
        .position(|t| *t == onto)
        .map_or(tabs.len(), |i| i + 1);
    tabs.insert(at, tab);
    normalize(tabs, groups);
    group_of(groups, &onto)
}

/// A new group with only `tab` (context menu "Neue Gruppe").
pub fn new_group(groups: &mut Vec<TabGroup>, tab: &str, id: &str, name: &str, color: u32) {
    for group in groups.iter_mut() {
        group.tabs.retain(|t| t != tab);
    }
    groups.push(TabGroup {
        id: id.into(),
        name: name.into(),
        color,
        collapsed: false,
        tabs: vec![tab.into()],
    });
}

/// Moves `tab` into group `group` (at its end).
pub fn add_to_group(tabs: &mut Vec<String>, groups: &mut Vec<TabGroup>, tab: &str, group: usize) {
    if group >= groups.len() {
        return;
    }
    for g in groups.iter_mut() {
        g.tabs.retain(|t| t != tab);
    }
    // Behind the group's last tab, so that it lands at its end.
    if let Some(last) = groups[group].tabs.last().cloned() {
        tabs.retain(|t| t != tab);
        let at = tabs
            .iter()
            .position(|t| *t == last)
            .map_or(tabs.len(), |i| i + 1);
        tabs.insert(at, tab.into());
    }
    groups[group].tabs.push(tab.into());
    normalize(tabs, groups);
}

/// Takes `tab` out of its group; it stays where it is, right behind the group.
pub fn remove_from_group(tabs: &mut Vec<String>, groups: &mut Vec<TabGroup>, tab: &str) {
    let Some(g) = group_of(groups, tab) else {
        return;
    };
    groups[g].tabs.retain(|t| t != tab);
    let last = groups[g].tabs.last().cloned();
    if let Some(last) = last {
        tabs.retain(|t| t != tab);
        let at = tabs
            .iter()
            .position(|t| *t == last)
            .map_or(tabs.len(), |i| i + 1);
        tabs.insert(at, tab.into());
    }
    normalize(tabs, groups);
}

/// Closes a group with all its tabs. Returns the closed tabs.
pub fn close_group(
    tabs: &mut Vec<String>,
    groups: &mut Vec<TabGroup>,
    group: usize,
) -> Vec<String> {
    if group >= groups.len() {
        return Vec::new();
    }
    let closed = groups.remove(group).tabs;
    tabs.retain(|t| !closed.contains(t));
    normalize(tabs, groups);
    closed
}

/// Groups all tabs by their folder (`folder_of`: folder path of a tab, "" or `None` at the top level, which stays
/// ungrouped). Replaces all groups; each group is named after its folder and colored with `color_of(folder)`.
/// Groups appear where their first tab was.
pub fn group_by_folder(
    tabs: &mut Vec<String>,
    groups: &mut Vec<TabGroup>,
    depth: FolderDepth,
    folder_of: impl Fn(&str) -> Option<String>,
    color_of: impl Fn(&str) -> u32,
) {
    groups.clear();
    for tab in tabs.iter() {
        let Some(folder) = folder_of(tab).filter(|f| !f.is_empty()) else {
            continue;
        };
        let key = match depth {
            FolderDepth::Top => folder.split('/').next().unwrap_or(&folder).to_owned(),
            FolderDepth::Exact => folder,
        };
        let id = format!("folder:{key}");
        match groups.iter_mut().find(|g| g.id == id) {
            Some(group) => group.tabs.push(tab.clone()),
            None => groups.push(TabGroup {
                id,
                name: key.rsplit('/').next().unwrap_or(&key).to_owned(),
                color: color_of(&key),
                collapsed: false,
                tabs: vec![tab.clone()],
            }),
        }
    }
    normalize(tabs, groups);
}

/// Color for a new group: the first of [`COLORS`] that no group uses yet, else in turn.
pub fn next_color(groups: &[TabGroup]) -> u32 {
    COLORS
        .iter()
        .copied()
        .find(|c| groups.iter().all(|g| g.color != *c))
        .unwrap_or(COLORS[groups.len() % COLORS.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(names: &str) -> Vec<String> {
        names.split_whitespace().map(str::to_owned).collect()
    }

    fn group(id: &str, members: &str) -> TabGroup {
        TabGroup {
            id: id.into(),
            name: id.into(),
            color: 1,
            collapsed: false,
            tabs: tabs(members),
        }
    }

    fn line(t: &[String]) -> String {
        t.join(" ")
    }

    #[test]
    fn normalize_keeps_groups_together_and_drops_what_is_gone() {
        let mut t = tabs("a b c d e");
        let mut g = vec![
            group("x", "b d gone"),
            group("y", "d e"),
            group("z", "gone"),
        ];
        normalize(&mut t, &mut g);
        assert_eq!(line(&t), "a b d c e", "d moves up behind b");
        assert_eq!(g.len(), 2, "the group without open tabs disappears");
        assert_eq!(line(&g[0].tabs), "b d");
        assert_eq!(line(&g[1].tabs), "e", "a tab belongs to one group only");
    }

    #[test]
    fn a_group_moves_as_a_block_and_never_splits_another() {
        let mut t = tabs("a b c d e f");
        let mut g = vec![group("x", "b c"), group("y", "e f")];
        // To the front.
        assert!(move_group(&mut t, &mut g, 0, 0));
        assert_eq!(line(&t), "b c a d e f");
        // To the end.
        let end = t.len();
        assert!(move_group(&mut t, &mut g, 0, end));
        assert_eq!(line(&t), "a d e f b c");
        // Into the middle of group y (before f): lands after y instead.
        let before_f = t.iter().position(|x| x == "f").unwrap();
        assert!(
            !move_group(&mut t, &mut g, 0, before_f),
            "inside y means after y, where x already is"
        );
        assert!(move_group(&mut t, &mut g, 1, 0));
        assert_eq!(line(&t), "e f a d b c");
        let inside_y = 1;
        assert!(move_group(&mut t, &mut g, 0, inside_y));
        assert_eq!(line(&t), "e f b c a d", "x goes behind y, y stays whole");
        assert_eq!(line(&g[0].tabs), "b c");
        assert_eq!(line(&g[1].tabs), "e f");
        // Into its own span: nothing changes.
        assert!(!move_group(&mut t, &mut g, 0, 3));
        assert!(!move_group(&mut t, &mut g, 5, 0), "no such group");
    }

    #[test]
    fn moving_reorders_and_joins_or_leaves_groups_by_its_neighbors() {
        let mut t = tabs("a b c d");
        let mut g = vec![group("x", "b c")];
        // a between b and c: joins the group.
        assert!(move_tab(&mut t, &mut g, 0, 2));
        assert_eq!(line(&t), "b a c d");
        assert_eq!(line(&g[0].tabs), "b a c");
        // c to the end, next to d (no group): leaves the group.
        assert!(move_tab(&mut t, &mut g, 2, 4));
        assert_eq!(line(&t), "b a d c");
        assert_eq!(line(&g[0].tabs), "b a");
        // b to the edge of its own group (behind a): stays in it.
        assert!(move_tab(&mut t, &mut g, 0, 2));
        assert_eq!(line(&t), "a b d c");
        assert_eq!(line(&g[0].tabs), "a b");
        // Dropping in the same place changes nothing.
        assert!(!move_tab(&mut t, &mut g, 1, 1));
    }

    #[test]
    fn dropping_onto_a_tab_makes_a_group_or_joins_it() {
        let mut t = tabs("a b c d");
        let mut g = vec![];
        assert_eq!(group_onto(&mut t, &mut g, 3, 0, "g1", "Mathe", 7), Some(0));
        assert_eq!(
            line(&t),
            "a d b c",
            "the dropped tab lands behind the target"
        );
        assert_eq!(line(&g[0].tabs), "a d");
        assert_eq!((g[0].name.as_str(), g[0].color), ("Mathe", 7));
        // Onto a member: joins that group.
        assert_eq!(group_onto(&mut t, &mut g, 3, 1, "g2", "", 0), Some(0));
        assert_eq!(line(&t), "a d c b");
        assert_eq!(line(&g[0].tabs), "a d c");
        assert_eq!(g.len(), 1);
        assert_eq!(group_onto(&mut t, &mut g, 1, 1, "g3", "", 0), None);
    }

    #[test]
    fn closing_a_group_closes_its_tabs_and_ungrouping_keeps_them() {
        let mut t = tabs("a b c");
        let mut g = vec![group("x", "a c")];
        normalize(&mut t, &mut g);
        assert_eq!(line(&t), "a c b");
        remove_from_group(&mut t, &mut g, "a");
        assert_eq!(line(&t), "c a b", "behind the rest of the group");
        add_to_group(&mut t, &mut g, "b", 0);
        assert_eq!(line(&t), "c b a");
        assert_eq!(line(&g[0].tabs), "c b");
        assert_eq!(close_group(&mut t, &mut g, 0), tabs("c b"));
        assert_eq!(line(&t), "a");
        assert!(g.is_empty());
        new_group(&mut g, "a", "n", "", 3);
        assert_eq!(line(&g[0].tabs), "a");
    }

    #[test]
    fn grouping_by_folder_uses_the_top_or_the_exact_folder() {
        let folder = |t: &str| -> Option<String> {
            Some(
                match t {
                    "ana" => "Mathe/Analysis",
                    "alg" => "Mathe/Algebra",
                    "mech" => "Physik",
                    "ana2" => "Mathe/Analysis",
                    _ => "",
                }
                .into(),
            )
        };
        let color = |f: &str| if f.starts_with("Mathe") { 1 } else { 2 };
        let mut t = tabs("ana loose mech alg ana2");
        let mut g = vec![group("old", "loose")];
        group_by_folder(&mut t, &mut g, FolderDepth::Top, folder, color);
        assert_eq!(line(&t), "ana alg ana2 loose mech");
        assert_eq!(
            g.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            ["Mathe", "Physik"]
        );
        assert_eq!(g[0].color, 1);
        group_by_folder(&mut t, &mut g, FolderDepth::Exact, folder, color);
        assert_eq!(line(&t), "ana ana2 alg loose mech");
        assert_eq!(
            g.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            ["Analysis", "Algebra", "Physik"],
            "named after the folder itself"
        );
        assert!(group_of(&g, "loose").is_none(), "top level stays ungrouped");
    }

    #[test]
    fn new_groups_take_an_unused_color() {
        let mut g = vec![group("x", "a")];
        g[0].color = COLORS[0];
        assert_eq!(next_color(&g), COLORS[1]);
    }

    #[test]
    fn pinned_tabs_toggle_and_sort_stably_to_front() {
        let mut pinned = Vec::new();
        assert!(toggle_pinned(&mut pinned, "c"));
        assert!(toggle_pinned(&mut pinned, "a"));
        let mut items = tabs("d a b c e");
        sort_pinned(&mut items, |t| pinned.iter().any(|p| p == t));
        assert_eq!(line(&items), "a c d b e");
        assert!(!toggle_pinned(&mut pinned, "a"));
        let mut items2 = tabs("d a b c e");
        sort_pinned(&mut items2, |t| pinned.iter().any(|p| p == t));
        assert_eq!(line(&items2), "c d a b e");
    }
}
