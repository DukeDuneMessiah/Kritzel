//! Comment pages: a real page attached to another page (`"attachedTo": "<page id>"` in its [`PageRef`]).
//!
//! An attached page lies in the notebook's page list like any other page, so saving, sync, merge, copy, search and
//! undo treat it as a page. It is shown beside its page at the same zoom and does not count as a page of its own:
//! page numbers, page navigation and the page count skip it. Older versions without this rule simply show it as an
//! ordinary page after its page.
//!
//! A page and its attached pages form a *row*. A reference to a missing page, to an attached page or to an endless
//! page is ignored: the page then counts as an ordinary page.

use crate::archive::KritzelFile;
use crate::model::{DocMeta, PageRef};

/// Key in the [`PageRef`] of an attached page: id of the page it belongs to.
pub const ATTACHED_TO: &str = "attachedTo";

/// Id of the page `page` is attached to, as stored (not checked, see [`parent_of`]).
pub fn attached_to(page: &PageRef) -> Option<&str> {
    page.extra.get(ATTACHED_TO).and_then(|v| v.as_str())
}

/// Index of the page that page `i` belongs to, if the reference is valid: the page exists, is not attached itself
/// and is not an endless page.
pub fn parent_of(pages: &[PageRef], i: usize) -> Option<usize> {
    let parent = attached_to(pages.get(i)?)?;
    let j = pages.iter().position(|p| p.id == parent)?;
    (j != i && attached_to(&pages[j]).is_none() && pages[j].endless != Some(true)).then_some(j)
}

/// Parent index per page (`None` for an ordinary page). One pass over the page list (an id map), for the layout.
pub fn parents(pages: &[PageRef]) -> Vec<Option<usize>> {
    // Most notebooks have no comment pages: no id map then.
    if !pages.iter().any(|p| p.extra.contains_key(ATTACHED_TO)) {
        return vec![None; pages.len()];
    }
    let index: std::collections::HashMap<&str, usize> = pages
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
    pages
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let j = *index.get(attached_to(p)?)?;
            (j != i && attached_to(&pages[j]).is_none() && pages[j].endless != Some(true))
                .then_some(j)
        })
        .collect()
}

/// Whether page `i` counts as a page of its own (not a valid attached page).
pub fn is_main(pages: &[PageRef], i: usize) -> bool {
    parent_of(pages, i).is_none()
}

/// The page whose row page `i` belongs to (itself for an ordinary page).
pub fn main_of(pages: &[PageRef], i: usize) -> usize {
    parent_of(pages, i).unwrap_or(i)
}

/// The rows of the notebook in page order: each ordinary page with its attached pages (in page order).
pub fn rows(pages: &[PageRef]) -> Vec<Vec<usize>> {
    let parents = parents(pages);
    let mut row_of = vec![usize::MAX; pages.len()];
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for (i, parent) in parents.iter().enumerate() {
        if parent.is_none() {
            row_of[i] = rows.len();
            rows.push(vec![i]);
        }
    }
    for (i, parent) in parents.iter().enumerate() {
        if let Some(p) = parent {
            rows[row_of[*p]].push(i);
        }
    }
    rows
}

/// The row of page `i`: its main page first, then the attached pages.
pub fn row(pages: &[PageRef], i: usize) -> Vec<usize> {
    let main = main_of(pages, i);
    std::iter::once(main)
        .chain((0..pages.len()).filter(|&j| j != main && parent_of(pages, j) == Some(main)))
        .collect()
}

/// Indices of the pages attached to page `i`.
pub fn attached(pages: &[PageRef], i: usize) -> Vec<usize> {
    (0..pages.len())
        .filter(|&j| parent_of(pages, j) == Some(i))
        .collect()
}

/// Number of pages of their own (what the page count shows).
pub fn main_count(pages: &[PageRef]) -> usize {
    (0..pages.len()).filter(|&i| is_main(pages, i)).count()
}

/// Page number shown for page `i` (1-based): an attached page shows the number of its page.
pub fn page_number(pages: &[PageRef], i: usize) -> usize {
    let main = main_of(pages, i);
    (0..=main.min(pages.len().saturating_sub(1)))
        .filter(|&j| is_main(pages, j))
        .count()
        .max(1)
}

/// Index of the page with number `n` (1-based, as [`page_number`] counts).
pub fn index_of_number(pages: &[PageRef], n: usize) -> Option<usize> {
    (0..pages.len())
        .filter(|&i| is_main(pages, i))
        .nth(n.checked_sub(1)?)
}

/// The next page of its own after (`forward`) or before the row of page `i`.
pub fn step(pages: &[PageRef], i: usize, forward: bool) -> Option<usize> {
    let main = main_of(pages, i);
    if forward {
        (main + 1..pages.len()).find(|&j| is_main(pages, j))
    } else {
        (0..main).rev().find(|&j| is_main(pages, j))
    }
}

/// Whether a page can get a comment page: a paper page that is not attached itself.
pub fn can_attach(meta: &DocMeta, i: usize) -> bool {
    meta.pages
        .get(i)
        .is_some_and(|p| p.endless != Some(true) && is_main(&meta.pages, i))
}

/// Attaches a new blank page (`page` from [`crate::page_template::paper_page`], its id unused) to page `parent`. It
/// goes after the row's last page, so older versions show it right after its page. Returns its index.
pub fn attach(file: &mut KritzelFile, parent: usize, mut page: PageRef) -> Result<usize, String> {
    if !can_attach(&file.meta, parent) {
        return Err("Diese Seite kann keine Kommentarseite bekommen.".into());
    }
    if file.meta.pages.iter().any(|p| p.id == page.id) {
        return Err("Die Seitenkennung ist schon vergeben.".into());
    }
    let parent_id = file.meta.pages[parent].id.clone();
    page.extra.insert(ATTACHED_TO.into(), parent_id.into());
    page.endless = None;
    let at = row(&file.meta.pages, parent)
        .into_iter()
        .max()
        .unwrap_or(parent)
        + 1;
    file.pages.insert(page.id.clone(), Default::default());
    file.meta.pages.insert(at, page);
    Ok(at)
}

/// Duplicates page `i` with its attached pages (covers and content too, [`KritzelFile::duplicate_paper_page`]):
/// the copies are attached to the copy of the page, and the new row goes right after the original row. `new_id`
/// gives the ids (first the page's copy). Returns the index of the page's copy. A comment page alone is copied as
/// another comment page of the same page.
pub fn duplicate_row(
    file: &mut KritzelFile,
    i: usize,
    mut new_id: impl FnMut() -> String,
) -> Result<usize, String> {
    let pages = &file.meta.pages;
    let source = pages.get(i).ok_or("Seite nicht gefunden.")?.id.clone();
    let row: Vec<String> = if is_main(pages, i) {
        row(pages, i)
            .into_iter()
            .map(|j| pages[j].id.clone())
            .collect()
    } else {
        vec![source]
    };
    let copies: Vec<String> = row.iter().map(|_| new_id()).collect();
    for (from, to) in row.iter().zip(&copies) {
        file.duplicate_paper_page(from, to)?;
    }
    if row.len() > 1 {
        for copy in &copies[1..] {
            if let Some(p) = file.meta.pages.iter_mut().find(|p| &p.id == copy) {
                p.extra.insert(ATTACHED_TO.into(), copies[0].clone().into());
            }
        }
    }
    // The new row after the original row's last page.
    let mut moved = Vec::new();
    file.meta.pages.retain(|p| {
        let new = copies.contains(&p.id);
        if new {
            moved.push(p.clone());
        }
        !new
    });
    moved.sort_by_key(|p| copies.iter().position(|c| *c == p.id));
    let last = file
        .meta
        .pages
        .iter()
        .rposition(|p| row.contains(&p.id))
        .map_or(file.meta.pages.len(), |k| k + 1);
    let at = last;
    for (k, p) in moved.into_iter().enumerate() {
        file.meta.pages.insert(at + k, p);
    }
    Ok(at)
}

/// Pages to export for the chosen rows (row numbers from 0, as [`rows`] counts them): each page, then its
/// attached pages if `attached` is on.
pub fn export_order(rows: &[Vec<usize>], chosen: &[usize], attached: bool) -> Vec<usize> {
    chosen
        .iter()
        .filter_map(|&r| rows.get(r))
        .flat_map(|row| {
            row.iter()
                .take(if attached { row.len() } else { 1 })
                .copied()
        })
        .collect()
}

/// Page order with every row together (main page, then its attached pages), for moving and exporting. Pages that
/// are already in this order stay where they are.
pub fn grouped_order(pages: &[PageRef]) -> Vec<usize> {
    rows(pages).into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(id: &str, attached: Option<&str>) -> PageRef {
        let mut p = crate::page_template::paper_page(id, 595.0, 842.0, "BLANK", 0.0, None).unwrap();
        if let Some(a) = attached {
            p.extra.insert(ATTACHED_TO.into(), a.into());
        }
        p
    }

    #[test]
    fn attached_pages_belong_to_their_page_and_are_not_counted() {
        let pages = vec![
            page("a", None),
            page("a1", Some("a")),
            page("b", None),
            page("b1", Some("b")),
            page("b2", Some("b")),
            page("c", None),
        ];
        assert_eq!(
            parents(&pages),
            [None, Some(0), None, Some(2), Some(2), None]
        );
        assert_eq!(rows(&pages), [vec![0, 1], vec![2, 3, 4], vec![5]]);
        assert_eq!(main_count(&pages), 3);
        assert_eq!(
            (0..6).map(|i| page_number(&pages, i)).collect::<Vec<_>>(),
            [1, 1, 2, 2, 2, 3]
        );
        assert_eq!(index_of_number(&pages, 3), Some(5));
        assert_eq!(index_of_number(&pages, 4), None);
        assert_eq!(row(&pages, 4), [2, 3, 4]);
        assert_eq!(attached(&pages, 2), [3, 4]);
        // Next/previous page skip the attached pages, also from an attached page.
        assert_eq!(step(&pages, 0, true), Some(2));
        assert_eq!(step(&pages, 1, true), Some(2));
        assert_eq!(step(&pages, 4, false), Some(0));
        assert_eq!(step(&pages, 5, true), None);
    }

    #[test]
    fn invalid_references_count_as_ordinary_pages() {
        let mut endless = page("e", None);
        endless.endless = Some(true);
        let pages = vec![
            page("a", None),
            page("x", Some("missing")),
            page("y", Some("y")),
            page("z", Some("a1")),
            page("a1", Some("a")),
            endless,
            page("w", Some("e")),
        ];
        assert_eq!(
            parents(&pages),
            [None, None, None, None, Some(0), None, None]
        );
        assert_eq!(
            (0..pages.len())
                .map(|i| parent_of(&pages, i))
                .collect::<Vec<_>>(),
            parents(&pages)
        );
        // The attached page lies before its page: it still belongs to it.
        assert_eq!(rows(&pages)[0], [0, 4]);
        assert_eq!(main_count(&pages), 6);
    }

    #[test]
    fn a_new_comment_page_goes_after_the_row_and_survives_saving() {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "d", "pages": [
                {"id": "a", "w": 595, "h": 842, "tpl": "LINED"},
                {"id": "b", "w": 595, "h": 842, "tpl": "LINED"}
            ]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        let a5 = crate::page_template::paper_page("k1", 420.0, 595.0, "GRID", 0.0, None).unwrap();
        assert_eq!(attach(&mut file, 0, a5).unwrap(), 1);
        let second = page("k2", None);
        assert_eq!(
            attach(&mut file, 0, second).unwrap(),
            2,
            "after the first comment page"
        );
        assert!(
            attach(&mut file, 1, page("k3", None)).is_err(),
            "no comment page on a comment page"
        );
        assert!(attach(&mut file, 0, page("b", None)).is_err(), "id taken");
        let file = KritzelFile::read(&file.write().unwrap()).unwrap();
        let ids: Vec<_> = file.meta.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["a", "k1", "k2", "b"]);
        assert_eq!(attached_to(&file.meta.pages[1]), Some("a"));
        assert_eq!(
            (file.meta.pages[1].w, file.meta.pages[1].tpl.as_str()),
            (420.0, "GRID")
        );
        assert!(file.pages.contains_key("k1"));
        assert_eq!(main_count(&file.meta.pages), 2);
    }

    #[test]
    fn duplicating_a_page_copies_its_comment_pages_as_a_new_row() {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "d", "pages": [
                {"id": "a", "w": 595, "h": 842, "tpl": "LINED"},
                {"id": "a1", "w": 420, "h": 595, "tpl": "GRID", "attachedTo": "a"},
                {"id": "b", "w": 595, "h": 842, "tpl": "LINED"}
            ]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.get_mut("a1").unwrap().elements.push(
            serde_json::from_value(serde_json::json!(
                {"t": "x", "id": "t", "text": "Notiz", "x": 1, "y": 1, "size": 12, "c": 0}
            ))
            .unwrap(),
        );
        let mut n = 0;
        let at = duplicate_row(&mut file, 0, || {
            n += 1;
            format!("c{n}")
        })
        .unwrap();
        assert_eq!(at, 2);
        let ids: Vec<_> = file.meta.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["a", "a1", "c1", "c2", "b"]);
        assert_eq!(attached_to(&file.meta.pages[3]), Some("c1"));
        assert_eq!(
            attached_to(&file.meta.pages[1]),
            Some("a"),
            "the original stays"
        );
        assert_eq!(file.pages["c2"].elements.len(), 1, "the content is copied");
        assert_eq!(main_count(&file.meta.pages), 3);
        // A comment page alone: another comment page of the same page.
        let at = duplicate_row(&mut file, 1, || "d1".into()).unwrap();
        assert_eq!(attached_to(&file.meta.pages[at]), Some("a"));
        assert_eq!(row(&file.meta.pages, 0).len(), 3);
    }

    #[test]
    fn the_export_takes_each_page_with_or_without_its_attached_pages() {
        let rows = vec![vec![0, 3], vec![1], vec![2, 4, 5]];
        assert_eq!(export_order(&rows, &[0, 1, 2], true), [0, 3, 1, 2, 4, 5]);
        assert_eq!(export_order(&rows, &[0, 1, 2], false), [0, 1, 2]);
        assert_eq!(
            export_order(&rows, &[2, 9], true),
            [2, 4, 5],
            "missing rows are skipped"
        );
    }

    #[test]
    fn grouped_order_puts_each_row_together() {
        let pages = vec![page("a1", Some("a")), page("b", None), page("a", None)];
        assert_eq!(grouped_order(&pages), [1, 2, 0]);
    }
}
