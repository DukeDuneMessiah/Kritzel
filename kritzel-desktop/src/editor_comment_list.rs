//! Overview of all comments of the notebook (user request 2026-11-23): a panel at the right edge of the canvas with
//! number, page and first line of every comment, filtered by open/ticked off and by color; a click jumps to the page
//! and opens the comment. Opened from Insert › "Alle Kommentare" or the classic ⋮ menu.
//!
//! Speed: the list is built only while the panel is open and only when the notebook changed (the key of the margin
//! cards), not per frame over all pages.
use super::*;
use kritzel_core::model::Comment;

/// Which comments the overview shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Open,
    Done,
}

/// The open overview.
#[derive(Default)]
pub(super) struct CommentList {
    filter: Filter,
    /// Only this color (0xRRGGBB), or all.
    color: Option<u32>,
    /// Comments per page with the key they were collected for.
    cache: Option<(u64, Vec<(usize, Comment)>)>,
}

/// Color of a comment as 0xRRGGBB (for the color filter).
fn rgb_of(c: &Comment) -> u32 {
    (c.col.unwrap_or(kritzel_core::comments::DEFAULT_COLOR) as u32) & 0xFF_FFFF
}

/// The comments that pass the filter.
fn filtered(all: &[(usize, Comment)], filter: Filter, color: Option<u32>) -> Vec<(usize, Comment)> {
    all.iter()
        .filter(|(_, c)| match filter {
            Filter::All => true,
            Filter::Open => !kritzel_core::comments::is_done(c),
            Filter::Done => kritzel_core::comments::is_done(c),
        })
        .filter(|(_, c)| color.is_none_or(|col| rgb_of(c) == col))
        .cloned()
        .collect()
}

impl Editor {
    /// Show or hide the overview.
    pub(super) fn toggle_comment_list(&mut self) {
        self.comment_list = match self.comment_list.take() {
            Some(_) => None,
            None => Some(CommentList::default()),
        };
    }

    /// All comments of the notebook in the order of their numbers (page by page, from top to bottom), each with the
    /// number it shows in `n`.
    fn all_comments(&self) -> Vec<(usize, Comment)> {
        let mut out = Vec::new();
        for (index, page) in self.file.meta.pages.iter().enumerate() {
            let elements: &[Element] = if index == self.page {
                self.elements()
            } else {
                self.file.pages.get(&page.id).map_or(&[], |p| &p.elements)
            };
            let mut list: Vec<Comment> = elements
                .iter()
                .filter_map(|e| match e {
                    Element::Comment(c) => {
                        let mut c = c.clone();
                        c.n = self.comment_number(index, &c) as f64;
                        Some(c)
                    }
                    _ => None,
                })
                .collect();
            list.sort_by(|a, b| a.n.total_cmp(&b.n));
            out.extend(list.into_iter().map(|c| (index, c)));
        }
        out
    }

    /// Comments of the open overview, rebuilt only when the notebook changed.
    fn listed_comments(&mut self) -> Vec<(usize, Comment)> {
        let key = self.margin_key();
        let fresh = self
            .comment_list
            .as_ref()
            .and_then(|l| l.cache.as_ref())
            .is_some_and(|(k, _)| *k == key);
        if !fresh {
            let all = self.all_comments();
            if let Some(list) = &mut self.comment_list {
                list.cache = Some((key, all));
            }
        }
        self.comment_list
            .as_ref()
            .and_then(|l| l.cache.as_ref())
            .map(|(_, all)| all.clone())
            .unwrap_or_default()
    }

    /// Jump to a comment (its page) and open it.
    pub(super) fn jump_to_comment(&mut self, page: usize, id: &str) {
        if page != self.page {
            self.save_or_toast_in_background();
            self.go_aligned(page, scroll::Align::Top);
        }
        let comment = self.elements().iter().find_map(|e| match e {
            Element::Comment(c) if c.id == id => Some(c.clone()),
            _ => None,
        });
        if let Some(comment) = comment {
            if !self.show_comments {
                self.comment_preferences(true, self.comment_color);
            }
            self.open_comment(comment, true);
        }
    }

    /// The overview panel at the right edge of the canvas.
    pub(super) fn comment_list_ui(&mut self, ui: &Ui, th: &Theme) {
        if self.comment_list.is_none() || self.input_blocked {
            return;
        }
        let Some(canvas) = self.canvas_rect else {
            return;
        };
        let all = self.listed_comments();
        let names = &self.color_names;
        let Some(list) = &mut self.comment_list else {
            return;
        };
        // Tablet: 48 dp rows.
        let row = if cfg!(target_os = "android") {
            48.0
        } else {
            34.0
        };
        let width = 300.0f32.min(canvas.width() - 16.0);
        let shown = filtered(&all, list.filter, list.color);
        // Colors in use; named ones (categories) first, by name.
        let mut colors: Vec<(u32, Option<&str>)> = all
            .iter()
            .map(|(_, c)| rgb_of(c))
            .map(|rgb| (rgb, kritzel_core::comments::color_name(names, rgb)))
            .collect();
        colors.sort_unstable_by(|a, b| match (a.1, b.1) {
            (Some(x), Some(y)) => x.to_lowercase().cmp(&y.to_lowercase()).then(a.0.cmp(&b.0)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.0.cmp(&b.0),
        });
        colors.dedup();
        let mut close = false;
        let mut jump = None;
        egui::Area::new(egui::Id::unique(("comment_list", &self.file.meta.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(canvas.right() - width - 8.0, canvas.top() + 8.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .fill(th.surface)
                    .corner_radius(CornerRadius::same(14))
                    .show(ui, |ui| {
                        ui.set_width(width - 16.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(crate::i18n::trs(format!(
                                    "Kommentare ({})",
                                    all.len()
                                )))
                                .font(font(15.0, W::Semi))
                                .color(th.ink),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(egui::Button::new("×").min_size(vec2(row, row)))
                                        .on_hover_text(crate::i18n::t("Schliessen"))
                                        .clicked()
                                    {
                                        close = true;
                                    }
                                },
                            );
                        });
                        ui.horizontal_wrapped(|ui| {
                            for (filter, label) in [
                                (Filter::All, "Alle"),
                                (Filter::Open, "Offen"),
                                (Filter::Done, "Erledigt"),
                            ] {
                                if ui
                                    .selectable_label(list.filter == filter, crate::i18n::t(label))
                                    .clicked()
                                {
                                    list.filter = filter;
                                }
                            }
                        });
                        // Colors in use; tapping one shows only its comments, tapping it again all.
                        if colors.len() > 1 {
                            ui.horizontal_wrapped(|ui| {
                                for &(rgb, name) in &colors {
                                    let col = Color32::from_rgb(
                                        (rgb >> 16) as u8,
                                        (rgb >> 8) as u8,
                                        rgb as u8,
                                    );
                                    let side = row.min(30.0);
                                    // A named color gets a chip with its name.
                                    let galley = name.map(|n| {
                                        ui.painter().layout_no_wrap(
                                            n.to_owned(),
                                            font(12.5, W::Medium),
                                            th.ink,
                                        )
                                    });
                                    let w =
                                        side + galley.as_ref().map_or(0.0, |g| g.size().x + 8.0);
                                    let (r, resp) =
                                        ui.allocate_exact_size(vec2(w, side), Sense::click());
                                    let dot = pos2(r.left() + side / 2.0, r.center().y);
                                    if list.color == Some(rgb) {
                                        if galley.is_some() {
                                            ui.painter().rect_stroke(
                                                r,
                                                CornerRadius::same(15),
                                                Stroke::new(2.0, th.acc),
                                                StrokeKind::Inside,
                                            );
                                        } else {
                                            ui.painter().circle_stroke(
                                                dot,
                                                12.0,
                                                Stroke::new(2.0, th.acc),
                                            );
                                        }
                                    }
                                    ui.painter().circle_filled(dot, 9.0, col);
                                    if let Some(g) = galley {
                                        ui.painter().galley(
                                            pos2(r.left() + side, r.center().y - g.size().y / 2.0),
                                            g,
                                            th.ink,
                                        );
                                    }
                                    if resp.clicked() {
                                        list.color = (list.color != Some(rgb)).then_some(rgb);
                                    }
                                }
                            });
                        }
                        ui.separator();
                        if shown.is_empty() {
                            ui.label(
                                egui::RichText::new(crate::i18n::t("Keine Kommentare"))
                                    .color(th.muted),
                            );
                        }
                        egui::ScrollArea::vertical()
                            .max_height((canvas.height() - 150.0).max(120.0))
                            .show(ui, |ui| {
                                for (page, c) in &shown {
                                    let done = kritzel_core::comments::is_done(c);
                                    let color = render::comment_color(c);
                                    let first = c
                                        .text
                                        .as_deref()
                                        .and_then(|t| t.lines().find(|l| !l.trim().is_empty()))
                                        .map(str::to_owned)
                                        .unwrap_or_else(|| {
                                            if c.ink.as_ref().is_some_and(|i| !i.is_empty()) {
                                                crate::i18n::t("Handschrift").to_owned()
                                            } else {
                                                crate::i18n::t("(leer)").to_owned()
                                            }
                                        });
                                    let (r, resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), row + 8.0),
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            r,
                                            CornerRadius::same(8),
                                            th.hover(),
                                        );
                                    }
                                    let badge = pos2(r.left() + 16.0, r.center().y);
                                    ui.painter().circle_filled(badge, 10.0, color);
                                    ui.painter().text(
                                        badge,
                                        Align2::CENTER_CENTER,
                                        format!("{}", c.n as i64),
                                        font(11.0, W::Semi),
                                        Color32::WHITE,
                                    );
                                    let text_color = if done { th.muted } else { th.ink };
                                    let galley = ui.painter().layout_no_wrap(
                                        crate::notebook_tabs::truncate(
                                            ui,
                                            &first,
                                            r.width() - 110.0,
                                            13.0,
                                        )
                                        .0,
                                        font(13.0, W::Medium),
                                        text_color,
                                    );
                                    ui.painter().galley(
                                        pos2(r.left() + 34.0, r.center().y - galley.size().y / 2.0),
                                        galley,
                                        text_color,
                                    );
                                    ui.painter().text(
                                        pos2(r.right() - 8.0, r.center().y),
                                        Align2::RIGHT_CENTER,
                                        crate::i18n::trs(format!("S. {}", page + 1)),
                                        font(11.5, W::Regular),
                                        th.muted,
                                    );
                                    if resp.clicked() {
                                        jump = Some((*page, c.id.clone()));
                                    }
                                }
                            });
                    });
            });
        if close {
            self.comment_list = None;
        }
        if let Some((page, id)) = jump {
            self.jump_to_comment(page, &id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notebook() -> Editor {
        let mut ed = super::super::test_util::editor_pages(3, Tool::Pen("BALLPOINT"));
        for (page, json) in [
            (
                0,
                serde_json::json!({"t":"c","id":"a","x":10,"y":50,"n":1,"text":"Offen"}),
            ),
            (
                2,
                serde_json::json!({"t":"c","id":"b","x":10,"y":30,"n":2,"text":"Erledigt","done":true,"col":-14575885}),
            ),
            (
                2,
                serde_json::json!({"t":"c","id":"c","x":10,"y":80,"n":3,"ink":[{"t":"s","id":"s","pen":"BALLPOINT","c":-16777216,"w":2,"p":[1,1,0.5,9,9,0.5]}]}),
            ),
        ] {
            let id = ed.file.meta.pages[page].id.clone();
            ed.file
                .pages
                .get_mut(&id)
                .unwrap()
                .elements
                .push(serde_json::from_value(json).unwrap());
        }
        ed
    }

    #[test]
    fn the_overview_lists_all_comments_page_by_page_and_filters_them() {
        let ed = notebook();
        let all = ed.all_comments();
        let ids: Vec<(usize, &str)> = all.iter().map(|(p, c)| (*p, c.id.as_str())).collect();
        assert_eq!(ids, [(0, "a"), (2, "b"), (2, "c")]);
        let ids =
            |list: Vec<(usize, Comment)>| list.into_iter().map(|(_, c)| c.id).collect::<Vec<_>>();
        assert_eq!(ids(filtered(&all, Filter::Open, None)), ["a", "c"]);
        assert_eq!(ids(filtered(&all, Filter::Done, None)), ["b"]);
        let blue = (-14575885_i64 as u32) & 0xFF_FFFF;
        assert_eq!(ids(filtered(&all, Filter::All, Some(blue))), ["b"]);
    }

    #[test]
    fn a_click_in_the_overview_goes_to_the_page_and_opens_the_comment() {
        let mut ed = notebook();
        ed.toggle_comment_list();
        assert!(ed.comment_list.is_some());
        ed.jump_to_comment(2, "c");
        assert_eq!(ed.page, 2);
        assert_eq!(ed.comment.as_ref().map(|d| d.marker_id()), Some("c"));
        ed.toggle_comment_list();
        assert!(ed.comment_list.is_none());
    }
}
