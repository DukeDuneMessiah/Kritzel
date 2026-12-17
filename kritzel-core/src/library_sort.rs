//! Order of the notebooks and folders in the library ("Sortieren"): by name, creation date, last change or file
//! format, each ascending or descending. The hosts only choose the order and show it; the rules live here so that
//! desktop, browser and tablet sort the same way. The choice is stored in the settings (`librarySort`).
use crate::model::DocMeta;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    /// Same order as the Ribbon tabs (creation date, dragged `tabOrder`, pinned tabs first).
    Tabs,
    /// Title, ignoring case and accents ("Ärger" next to "Apfel").
    Name,
    /// Creation date.
    Created,
    /// Last change (the order the library always had).
    Modified,
    /// Paper notebook, endless sheet, notebook with PDF, not yet downloaded; by name within each.
    Format,
}

impl SortKey {
    pub const ALL: [SortKey; 5] = [
        SortKey::Tabs,
        SortKey::Name,
        SortKey::Created,
        SortKey::Modified,
        SortKey::Format,
    ];

    /// Label in the menu (German; translated through the language tables).
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Tabs => "Wie Tabs",
            SortKey::Name => "Name",
            SortKey::Created => "Erstellt",
            SortKey::Modified => "Zuletzt geändert",
            SortKey::Format => "Dateiformat",
        }
    }

    /// Direction when the key is chosen: tabs, names and formats ascending, dates newest first.
    pub fn default_ascending(self) -> bool {
        matches!(self, SortKey::Tabs | SortKey::Name | SortKey::Format)
    }

    fn id(self) -> &'static str {
        match self {
            SortKey::Tabs => "tabs",
            SortKey::Name => "name",
            SortKey::Created => "created",
            SortKey::Modified => "modified",
            SortKey::Format => "format",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortOrder {
    pub key: SortKey,
    pub ascending: bool,
}

impl Default for SortOrder {
    /// Last change, newest first: the library's order before sorting could be chosen.
    fn default() -> Self {
        SortOrder {
            key: SortKey::Modified,
            ascending: false,
        }
    }
}

impl SortOrder {
    /// From the setting (`"name-asc"`, `"modified-desc"` …); anything unknown gives the default.
    pub fn parse(text: &str) -> SortOrder {
        let (key, dir) = text.split_once('-').unwrap_or((text, ""));
        let Some(key) = SortKey::ALL.into_iter().find(|k| k.id() == key) else {
            return SortOrder::default();
        };
        let ascending = match dir {
            "asc" => true,
            "desc" => false,
            _ => key.default_ascending(),
        };
        SortOrder { key, ascending }
    }

    /// Text for the setting, read back by [`SortOrder::parse`].
    pub fn to_setting(self) -> String {
        format!(
            "{}-{}",
            self.key.id(),
            if self.ascending { "asc" } else { "desc" }
        )
    }

    /// Choosing `key` in the menu: the same key flips the direction, another key starts with its default.
    pub fn choose(self, key: SortKey) -> SortOrder {
        if key == self.key {
            SortOrder {
                key,
                ascending: !self.ascending,
            }
        } else {
            SortOrder {
                key,
                ascending: key.default_ascending(),
            }
        }
    }
}

/// File format of a notebook for sorting, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NotebookFormat {
    Paper,
    Endless,
    /// Contains a PDF (opened PDF or inserted PDF pages).
    Pdf,
    /// Placeholder of a cloud file that is not downloaded yet: its contents are unknown.
    Unknown,
}

impl NotebookFormat {
    pub fn of(meta: &DocMeta) -> NotebookFormat {
        if !meta.sources.is_empty() {
            NotebookFormat::Pdf
        } else if meta.pages.iter().any(|p| p.endless == Some(true)) {
            NotebookFormat::Endless
        } else {
            NotebookFormat::Paper
        }
    }
}

/// Key for comparing names: lowercase, accents and umlauts folded to their base letter ("ä" → "a", "ß" → "ss").
pub fn name_key(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' | 'æ' => out.push('a'),
            'ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'œ' => out.push('o'),
            'ü' | 'ù' | 'ú' | 'û' => out.push('u'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            'ß' => out.push_str("ss"),
            c => out.push(c),
        }
    }
    out
}

fn by_name(a: &str, b: &str) -> Ordering {
    name_key(a).cmp(&name_key(b)).then_with(|| a.cmp(b))
}

/// Sorts notebooks. `view` gives each item's metadata and whether its contents are known (`false` for a cloud
/// placeholder, which then counts as [`NotebookFormat::Unknown`]). Ties: by name, then by the newest change, so the
/// order is stable from frame to frame. The direction applies to the key only; ties always run A → Z.
pub fn sort_notebooks<T>(items: &mut [T], order: SortOrder, view: impl Fn(&T) -> (&DocMeta, bool)) {
    let format = |meta: &DocMeta, known: bool| {
        if known {
            NotebookFormat::of(meta)
        } else {
            NotebookFormat::Unknown
        }
    };
    items.sort_by(|a, b| {
        let ((ma, ka), (mb, kb)) = (view(a), view(b));
        let primary = match order.key {
            SortKey::Tabs => ma
                .created
                .cmp(&mb.created)
                .then_with(|| ma.title.to_lowercase().cmp(&mb.title.to_lowercase())),
            SortKey::Name => by_name(&ma.title, &mb.title),
            SortKey::Created => ma.created.cmp(&mb.created),
            SortKey::Modified => ma.modified.cmp(&mb.modified),
            SortKey::Format => format(ma, ka).cmp(&format(mb, kb)),
        };
        let primary = if order.ascending {
            primary
        } else {
            primary.reverse()
        };
        primary
            .then_with(|| by_name(&ma.title, &mb.title))
            .then_with(|| mb.modified.cmp(&ma.modified))
    });
}

/// Sorts notebooks like [`sort_notebooks`], and for [`SortKey::Tabs`] reproduces the exact order of the Ribbon tab
/// bar and section navigation: creation date ascending (title as tie-breaker), custom `tab_order` from dragging or
/// "Tabs sortieren", and `pinned_tabs` first. Descending reverses that order.
pub fn sort_notebooks_with_tabs<T>(
    items: &mut Vec<T>,
    order: SortOrder,
    tab_order: &[String],
    pinned_tabs: &[String],
    view: impl Fn(&T) -> (&DocMeta, bool),
) {
    if order.key != SortKey::Tabs {
        sort_notebooks(items, order, view);
        return;
    }
    items.sort_by(|a, b| {
        let (ma, mb) = (view(a).0, view(b).0);
        (ma.created, ma.title.to_lowercase()).cmp(&(mb.created, mb.title.to_lowercase()))
    });
    let ids: Vec<String> = items.iter().map(|item| view(item).0.id.clone()).collect();
    let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let indices = crate::library::tab_order(&id_refs, tab_order);
    let mut slots: Vec<Option<T>> = items.drain(..).map(Some).collect();
    for i in indices {
        if let Some(item) = slots[i].take() {
            items.push(item);
        }
    }
    crate::tab_groups::sort_pinned(items, |item| {
        let id = &view(item).0.id;
        pinned_tabs.iter().any(|p| p == id)
    });
    if !order.ascending {
        items.reverse();
    }
}

/// Sorts folder paths (`"Mathe/Analysis"`) when sorting by name, by their last part in the chosen direction. For the
/// other keys the folders keep their order (folders have no dates or format of their own); they stay above the
/// notebooks either way.
pub fn sort_folders<T>(items: &mut [T], order: SortOrder, path: impl Fn(&T) -> &str) {
    if order.key != SortKey::Name {
        return;
    }
    let leaf = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
    items.sort_by(|a, b| {
        let o = by_name(&leaf(path(a)), &leaf(path(b)));
        if order.ascending {
            o
        } else {
            o.reverse()
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PageRef;

    fn doc(title: &str, created: i64, modified: i64) -> DocMeta {
        DocMeta {
            id: title.into(),
            title: title.into(),
            folder: String::new(),
            created,
            modified,
            sources: vec![],
            pages: vec![],
            extra: Default::default(),
        }
    }

    fn endless(mut meta: DocMeta) -> DocMeta {
        meta.pages.push(PageRef {
            id: "e".into(),
            w: 800.0,
            h: 600.0,
            tpl: "BLANK".into(),
            endless: Some(true),
            extra: Default::default(),
        });
        meta
    }

    fn pdf(mut meta: DocMeta) -> DocMeta {
        meta.sources.push("pdf".into());
        meta
    }

    fn titles(list: &[(DocMeta, bool)]) -> Vec<&str> {
        list.iter().map(|(m, _)| m.title.as_str()).collect()
    }

    fn sorted(order: SortOrder) -> Vec<String> {
        let mut list = vec![
            (doc("banane", 3, 30), true),
            (endless(doc("Apfel", 1, 50)), true),
            (pdf(doc("Ärger", 4, 10)), true),
            (doc("Cloud", 2, 40), false),
            (doc("Zitrone", 5, 20), true),
        ];
        sort_notebooks(&mut list, order, |(m, k)| (m, *k));
        titles(&list).into_iter().map(str::to_owned).collect()
    }

    fn order(key: SortKey, ascending: bool) -> SortOrder {
        SortOrder { key, ascending }
    }

    #[test]
    fn name_ignores_case_and_umlauts_in_both_directions() {
        assert_eq!(
            sorted(order(SortKey::Name, true)),
            ["Apfel", "Ärger", "banane", "Cloud", "Zitrone"]
        );
        assert_eq!(
            sorted(order(SortKey::Name, false)),
            ["Zitrone", "Cloud", "banane", "Ärger", "Apfel"]
        );
    }

    #[test]
    fn created_and_modified_sort_by_their_own_date() {
        assert_eq!(
            sorted(order(SortKey::Created, false)),
            ["Zitrone", "Ärger", "banane", "Cloud", "Apfel"]
        );
        assert_eq!(
            sorted(order(SortKey::Created, true)),
            ["Apfel", "Cloud", "banane", "Ärger", "Zitrone"]
        );
        assert_eq!(
            sorted(order(SortKey::Modified, false)),
            ["Apfel", "Cloud", "banane", "Zitrone", "Ärger"]
        );
        assert_eq!(
            sorted(order(SortKey::Modified, true)),
            ["Ärger", "Zitrone", "banane", "Cloud", "Apfel"]
        );
    }

    #[test]
    fn format_groups_paper_endless_pdf_unknown_and_names_within() {
        assert_eq!(
            sorted(order(SortKey::Format, true)),
            ["banane", "Zitrone", "Apfel", "Ärger", "Cloud"]
        );
        // Descending reverses the groups; names inside a group still run A → Z.
        assert_eq!(
            sorted(order(SortKey::Format, false)),
            ["Cloud", "Ärger", "Apfel", "banane", "Zitrone"]
        );
    }

    #[test]
    fn the_default_is_the_old_order_and_settings_round_trip() {
        assert_eq!(SortOrder::parse(""), SortOrder::default());
        assert_eq!(SortOrder::parse("bogus-asc"), SortOrder::default());
        assert_eq!(SortOrder::default(), order(SortKey::Modified, false));
        for key in SortKey::ALL {
            for ascending in [true, false] {
                let o = order(key, ascending);
                assert_eq!(SortOrder::parse(&o.to_setting()), o);
            }
        }
        assert_eq!(SortOrder::parse("name"), order(SortKey::Name, true));
    }

    #[test]
    fn choosing_the_same_key_flips_and_a_new_key_starts_with_its_default() {
        let o = SortOrder::default();
        assert_eq!(o.choose(SortKey::Modified), order(SortKey::Modified, true));
        assert_eq!(o.choose(SortKey::Name), order(SortKey::Name, true));
        assert_eq!(
            order(SortKey::Name, true).choose(SortKey::Created),
            order(SortKey::Created, false)
        );
    }

    #[test]
    fn folders_follow_only_the_name_order() {
        let base = vec!["Mathe/Zahlen", "Mathe/Ägypten", "Mathe/bio"];
        let mut list = base.clone();
        sort_folders(&mut list, order(SortKey::Name, true), |p| p);
        assert_eq!(list, ["Mathe/Ägypten", "Mathe/bio", "Mathe/Zahlen"]);
        sort_folders(&mut list, order(SortKey::Name, false), |p| p);
        assert_eq!(list, ["Mathe/Zahlen", "Mathe/bio", "Mathe/Ägypten"]);
        let mut list = base.clone();
        sort_folders(&mut list, order(SortKey::Modified, false), |p| p);
        assert_eq!(list, base);
    }

    #[test]
    fn tabs_order_matches_ribbon_tabs_with_custom_order_and_pins() {
        let mut list = vec![
            (doc("Beta", 2, 50), true),
            (doc("Alpha", 1, 10), true),
            (doc("Gamma", 3, 20), true),
            (doc("Delta", 4, 30), true),
        ];
        let tab_order = vec!["Gamma".to_owned(), "Alpha".to_owned()];
        let pinned = vec!["Delta".to_owned()];
        sort_notebooks_with_tabs(
            &mut list,
            order(SortKey::Tabs, true),
            &tab_order,
            &pinned,
            |(m, k)| (m, *k),
        );
        // Pinned first ("Delta"), then custom tab_order ("Gamma", "Alpha"), then remaining by created ("Beta").
        assert_eq!(titles(&list), ["Delta", "Gamma", "Alpha", "Beta"]);

        sort_notebooks_with_tabs(
            &mut list,
            order(SortKey::Tabs, false),
            &tab_order,
            &pinned,
            |(m, k)| (m, *k),
        );
        assert_eq!(titles(&list), ["Beta", "Alpha", "Gamma", "Delta"]);
    }
}
