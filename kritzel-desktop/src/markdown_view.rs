//! Reading view of a Markdown note: draws the blocks of `kritzel_core::markdown_doc` as egui text. Only blocks on
//! screen are laid out; of all others the height is remembered, so a frame costs the same in a long note.
use super::*;
use crate::markdown::write::{FieldLook, Unit, Writing, look_of};
use kritzel_core::markdown_doc::{self as doc, Block, Body, Marker, Span};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::mpsc::{Receiver, Sender};

const SIZE: f32 = 15.5;
/// Pictures are scaled down to this edge before they reach the graphics memory.
const PICTURE_EDGE: u32 = 1600;

/// What was clicked in the note.
#[derive(Debug, PartialEq)]
pub(super) enum Click {
    /// Check box at this place in the source (bytes).
    Task(Range<usize>),
    Link(String),
}

enum Picture {
    Loading,
    Ready(egui::TextureHandle),
    Missing,
}

type Loaded = (String, Option<egui::ColorImage>);

pub(super) struct View {
    blocks: Vec<Block>,
    heights: Vec<Option<f32>>,
    width: f32,
    /// Size of everything; other than 1 for a card on a zoomed page.
    scale: f32,
    /// Block to scroll to in the next frame.
    target: Option<usize>,
    pictures: HashMap<String, Picture>,
    loaded: (Sender<Loaded>, Receiver<Loaded>),
}

impl Default for View {
    fn default() -> Self {
        Self {
            blocks: Vec::new(),
            heights: Vec::new(),
            width: 0.0,
            scale: 1.0,
            target: None,
            pictures: HashMap::new(),
            loaded: std::sync::mpsc::channel(),
        }
    }
}

/// Look of a piece of text.
#[derive(Clone, Copy)]
struct Look {
    size: f32,
    bold: bool,
    color: Color32,
}

impl View {
    /// Takes over a changed text. Blocks before and after the change keep their measured height.
    pub(super) fn set_text(&mut self, text: &str) {
        let next = doc::parse(text);
        let same = |a: &Block, b: &Block| {
            (a.lists, a.quotes, &a.marker, &a.body, a.line)
                == (b.lists, b.quotes, &b.marker, &b.body, b.line)
        };
        let old = std::mem::replace(&mut self.blocks, next);
        let heights = std::mem::take(&mut self.heights);
        self.heights = vec![None; self.blocks.len()];
        let head = old
            .iter()
            .zip(&self.blocks)
            .take_while(|(a, b)| same(a, b))
            .count();
        let rest = old.len().min(self.blocks.len()) - head;
        let tail = old
            .iter()
            .rev()
            .zip(self.blocks.iter().rev())
            .take(rest)
            .take_while(|(a, b)| same(a, b))
            .count();
        self.heights[..head].copy_from_slice(&heights[..head]);
        let (from, to) = (old.len() - tail, self.blocks.len() - tail);
        self.heights[to..].copy_from_slice(&heights[from..]);
        // The gap of a block depends on the one after it.
        for i in [head.checked_sub(1), to.checked_sub(1)]
            .into_iter()
            .flatten()
        {
            self.heights[i] = None;
        }
    }

    /// Draws everything with text of this size.
    pub(super) fn set_letters(&mut self, size: f32) {
        let scale = size / SIZE;
        if (scale - self.scale).abs() > 1e-4 {
            self.scale = scale;
            self.heights.fill(None);
        }
    }

    pub(super) fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// Headings for the outline: level, title and place in the source in bytes.
    pub(super) fn headings(&self) -> impl Iterator<Item = (u8, String, usize)> {
        self.blocks.iter().filter_map(|b| match &b.body {
            Body::Heading { level, spans, .. } => Some((*level, doc::plain(spans), b.at)),
            _ => None,
        })
    }

    /// Scrolls to the block at this place in the source (bytes).
    pub(super) fn scroll_to(&mut self, at: usize) {
        self.target = self.blocks.iter().rposition(|b| b.at <= at);
    }

    fn picture(&mut self, ctx: &egui::Context, dir: Option<&Path>, src: &str) -> &Picture {
        while let Ok((src, image)) = self.loaded.1.try_recv() {
            let picture = image.map_or(Picture::Missing, |image| {
                Picture::Ready(ctx.load_texture(
                    format!("markdown:{src}"),
                    image,
                    egui::TextureOptions::LINEAR,
                ))
            });
            self.pictures.insert(src, picture);
            self.heights.fill(None);
        }
        self.pictures.entry(src.to_owned()).or_insert_with(|| {
            // Pictures from the web are never fetched: opening a note must not tell anyone about it.
            let Some(path) =
                doc::local_path(src).map(|p| dir.map_or(p.clone().into(), |d| d.join(p)))
            else {
                return Picture::Missing;
            };
            let (tx, src, ctx) = (self.loaded.0.clone(), src.to_owned(), ctx.clone());
            host::spawn_job(move || {
                let image = host::fs::read(&path)
                    .ok()
                    .and_then(|bytes| image::load_from_memory(&bytes).ok())
                    .map(|image| {
                        let image = if image.width().max(image.height()) > PICTURE_EDGE {
                            image.thumbnail(PICTURE_EDGE, PICTURE_EDGE)
                        } else {
                            image
                        }
                        .to_rgba8();
                        egui::ColorImage::from_rgba_unmultiplied(
                            [image.width() as usize, image.height() as usize],
                            &image,
                        )
                    });
                let _ = tx.send((src, image));
                ctx.request_repaint();
            });
            Picture::Loading
        })
    }

    /// Draws the note into the whole width of `ui`. `dir`: folder of the note, for its pictures.
    pub(super) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        dir: Option<&Path>,
    ) -> Option<Click> {
        self.draw(ui, th, dir, None)
    }

    /// Draws the note for writing in it: the block or cell being written becomes the field of `writing`, a click on
    /// another one goes into `writing.out.clicked`.
    pub(super) fn ui_writing(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        dir: Option<&Path>,
        writing: &mut Writing,
    ) -> Option<Click> {
        self.draw(ui, th, dir, Some(writing))
    }

    /// The empty line of `writing` to write a new paragraph into.
    fn gap(&self, ui: &mut egui::Ui, th: &Theme, writing: &mut Writing) {
        let look = FieldLook {
            size: SIZE * self.scale,
            bold: false,
            color: th.ink,
            code: false,
        };
        let hint = crate::i18n::t("Schreib weiter oder tippe / für Überschrift, Liste, Tabelle …");
        writing.field(ui, th, look, hint);
        ui.add_space(SIZE * 0.7 * self.scale);
    }

    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        dir: Option<&Path>,
        mut writing: Option<&mut Writing>,
    ) -> Option<Click> {
        let k = self.scale;
        let width = ui.available_width();
        if (width - self.width).abs() > 0.5 {
            self.width = width;
            self.heights.fill(None);
        }
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let left = ui.max_rect().left();
        let mut click = None;
        // The blocks stay out of `self` while drawing, pictures are loaded on the way.
        let blocks = std::mem::take(&mut self.blocks);
        if let Some(w) = writing.as_deref_mut().filter(|w| w.gap_after(None)) {
            self.gap(ui, th, w);
        }
        // Tops of the quotes the current block lies in: each gets one bar from its first to its last block, so the
        // lines and paragraphs of a quote read as one.
        let mut quotes: Vec<f32> = Vec::new();
        let bar = |ui: &egui::Ui, depth: usize, top: f32, bottom: f32| {
            let x = left + depth as f32 * 18.0 * k;
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(x, top), pos2(x + 3.0 * k, bottom)),
                CornerRadius::same(1),
                th.line2,
            );
        };
        for (i, block) in blocks.iter().enumerate() {
            let top = ui.cursor().top();
            let wanted = self.target == Some(i);
            let next = blocks.get(i + 1);
            let inside = next.map_or(0, |n| n.quotes);
            // The field is always drawn, or it would lose the cursor.
            let active = writing.as_deref().is_some_and(|w| {
                w.is(Unit::Block(i)) || matches!(w.unit, Some(Unit::Cell(b, ..)) if b == i)
            });
            if let Some(height) = self.heights[i] {
                let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
                if !ui.is_rect_visible(rect) && !wanted && !active {
                    while quotes.len() < block.quotes {
                        quotes.push(top);
                    }
                    ui.advance_cursor_after_rect(rect);
                    while quotes.len() > inside {
                        if let Some(start) = quotes.pop() {
                            bar(ui, quotes.len(), start, top + height);
                        }
                    }
                    continue;
                }
            }
            let x = left + (block.lists as f32 * 26.0 + block.quotes as f32 * 18.0) * k;
            let heading = matches!(&block.body, Body::Heading { level, .. } if *level < 4);
            if heading && i > 0 {
                ui.add_space(SIZE * 0.8 * k);
            }
            let start = ui.cursor().top();
            while quotes.len() < block.quotes {
                quotes.push(start);
            }
            let hit = ui
                .scope_builder(
                    egui::UiBuilder::new()
                        .id_salt(("block", i))
                        .max_rect(Rect::from_min_max(
                            pos2(x, start),
                            pos2(left + width, f32::INFINITY),
                        )),
                    |ui| self.block(ui, th, dir, block, i, writing.as_deref_mut()),
                )
                .inner;
            let end = ui.cursor().top();
            if let Some(w) = writing.as_deref_mut()
                && !active
                && block.content.is_some()
            {
                // A click anywhere on the block writes in it; the check box beside it stays its own.
                let rect = Rect::from_min_max(pos2(x, start), pos2(left + width, end));
                let response =
                    ui.interact(rect, ui.scope_id().with(("write", i)), egui::Sense::click());
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                }
                if response.clicked()
                    && let Some(at) = response.interact_pointer_pos()
                {
                    if ui.input(|i| i.modifiers.shift) {
                        w.out.shift_click = Some(i);
                    } else {
                        w.out.clicked = Some((Unit::Block(i), at));
                    }
                }
            }
            if let Some(w) = writing.as_deref_mut() {
                let rect = Rect::from_min_max(pos2(left, start), pos2(left + width, end));
                w.out.rects.push((i, rect));
                if w.selects(i) {
                    ui.painter().rect_filled(
                        rect.expand2(vec2(6.0, 2.0)),
                        CornerRadius::same(6),
                        th.acc.gamma_multiply(0.16),
                    );
                }
            }
            let within_list = block.lists > 0 && next.is_some_and(|n| n.lists > 0);
            ui.add_space(if next.is_some_and(|n| n.line) {
                // The next line of a quote paragraph.
                0.0
            } else if within_list {
                3.0 * k
            } else if heading {
                SIZE * 0.35 * k
            } else {
                SIZE * 0.7 * k
            });
            let bottom = ui.cursor().top();
            while quotes.len() > inside {
                if let Some(top) = quotes.pop() {
                    bar(ui, quotes.len(), top, end);
                }
            }
            if let Some(Click::Link(target)) = &hit
                && let Some(name) = target.strip_prefix('#')
            {
                // A link within the note.
                self.target = blocks.iter().position(|b| {
                    matches!(&b.body, Body::Heading { slug, .. } if slug == name)
                        || b.anchor.as_deref() == Some(name)
                });
                ui.ctx().request_repaint();
            } else {
                click = hit.or(click);
            }
            if wanted {
                self.target = None;
                ui.scroll_to_rect(
                    Rect::from_min_max(pos2(left, start), pos2(left + width, end)),
                    Some(egui::Align::TOP),
                );
            }
            self.heights[i] = Some(bottom - top);
            if let Some(w) = writing.as_deref_mut().filter(|w| w.gap_after(Some(i))) {
                self.gap(ui, th, w);
            }
        }
        self.blocks = blocks;
        click
    }

    fn block(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        dir: Option<&Path>,
        block: &Block,
        index: usize,
        writing: Option<&mut Writing>,
    ) -> Option<Click> {
        let k = self.scale;
        let size = SIZE * k;
        let origin = ui.cursor().min;
        let done = matches!(block.marker, Some(Marker::Task { done: true, .. }));
        let look = Look {
            size,
            bold: false,
            color: if done || block.quotes > 0 {
                th.muted
            } else {
                th.ink
            },
        };
        let field = writing.as_deref().is_some_and(|w| w.is(Unit::Block(index)));
        // A `#` or `-` without its space yet is plain text, without the look of the block it would make.
        let plain = field && writing.as_deref().is_some_and(Writing::plain);
        let mut click = match &block.body {
            _ if field => {
                let hint = match &block.body {
                    Body::Heading { level, .. } if !plain => {
                        crate::i18n::trs(format!("Überschrift {level}"))
                    }
                    _ => String::new(),
                };
                let look = if plain {
                    FieldLook {
                        size,
                        bold: false,
                        color: th.ink,
                        code: false,
                    }
                } else {
                    look_of(block, th, size, k)
                };
                if let Some(w) = writing {
                    w.field(ui, th, look, &hint);
                }
                None
            }
            Body::Heading { level, spans, .. } => {
                let size = match level {
                    1 => 26.0 * k,
                    2 => 21.0 * k,
                    3 => 18.0 * k,
                    _ => size,
                };
                let look = Look {
                    size,
                    bold: true,
                    ..look
                };
                rich(ui, th, spans, look).map(Click::Link)
            }
            Body::Text(spans) => rich(ui, th, spans, look).map(Click::Link),
            Body::Code(code) => {
                code_block(ui, th, code, k);
                None
            }
            Body::Table { align, rows } => {
                table(ui, th, align, rows, look, k, writing.map(|w| (w, index))).map(Click::Link)
            }
            Body::Image { src, alt } => self.image(ui, th, dir, src, alt).map(Click::Link),
            Body::Rule => {
                let width = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(vec2(width, 9.0 * k), egui::Sense::hover());
                ui.painter()
                    .hline(rect.x_range(), rect.center().y, Stroke::new(1.5, th.line2));
                None
            }
        };
        let line = origin.y + size * 0.75;
        match block.marker.as_ref().filter(|_| !plain) {
            Some(Marker::Task { done, at }) => {
                let center = pos2(origin.x - 14.0 * k, line);
                let touch = if cfg!(target_os = "android") {
                    40.0
                } else {
                    24.0
                };
                let response = ui.interact(
                    // On a small card the boxes of neighboring lines must not cover each other.
                    Rect::from_center_size(center, vec2(touch, touch.min(32.0).min(size * 1.7))),
                    ui.scope_id().with("task"),
                    egui::Sense::click(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, true, *done, "")
                });
                let rect = Rect::from_center_size(center, vec2(16.0, 16.0) * k);
                let p = ui.painter();
                if *done {
                    p.rect_filled(rect, CornerRadius::same(4), th.acc);
                    let at = |x: f32, y: f32| rect.min + vec2(x, y) * k;
                    p.line(
                        vec![at(4.0, 8.2), at(7.0, 11.2), at(12.2, 5.2)],
                        Stroke::new(2.0 * k, th.onacc),
                    );
                } else {
                    let edge = if response.hovered() { th.acc } else { th.muted };
                    p.rect_stroke(
                        rect,
                        CornerRadius::same(4),
                        Stroke::new(1.5 * k, edge),
                        StrokeKind::Inside,
                    );
                }
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() {
                    click = Some(Click::Task(at.clone()));
                }
            }
            Some(Marker::Number(n)) => {
                ui.painter().text(
                    pos2(origin.x - 7.0 * k, line),
                    Align2::RIGHT_CENTER,
                    format!("{n}."),
                    font(size, W::Regular),
                    th.muted,
                );
            }
            Some(Marker::Bullet) => {
                let center = pos2(origin.x - 13.0 * k, line);
                if block.lists % 2 == 1 {
                    ui.painter().circle_filled(center, 2.6 * k, th.muted);
                } else {
                    ui.painter()
                        .circle_stroke(center, 2.6 * k, Stroke::new(1.2, th.muted));
                }
            }
            None => {}
        }
        click
    }

    fn image(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        dir: Option<&Path>,
        src: &str,
        alt: &str,
    ) -> Option<String> {
        let name = if alt.is_empty() { src } else { alt };
        match self.picture(ui.ctx(), dir, src) {
            Picture::Ready(texture) => {
                let size = texture.size_vec2();
                let scale = (ui.available_width() / size.x).min(1.0);
                let (rect, response) = ui.allocate_exact_size(size * scale, egui::Sense::hover());
                egui::Image::from_texture(egui::load::SizedTexture::new(texture.id(), size))
                    .corner_radius(CornerRadius::same(6))
                    .paint_at(ui, rect);
                if !alt.is_empty() {
                    response.on_hover_text(alt);
                }
                None
            }
            other => {
                let missing = matches!(other, Picture::Missing);
                let web = doc::local_path(src).is_none();
                let text = if web {
                    crate::i18n::trs(format!("Bild im Internet: {name}"))
                } else if missing {
                    crate::i18n::trs(format!("Bild nicht gefunden: {name}"))
                } else {
                    crate::i18n::t("Bild wird geladen …").to_owned()
                };
                let span = Span {
                    text,
                    italic: true,
                    link: web.then(|| src.to_owned()),
                    ..Default::default()
                };
                let look = Look {
                    size: SIZE * 0.92 * self.scale,
                    bold: false,
                    color: th.muted,
                };
                rich(ui, th, &[span], look)
            }
        }
    }
}

fn layout(spans: &[Span], th: &Theme, look: Look) -> egui::text::LayoutJob {
    let line = look.size * 1.5;
    let mut job = egui::text::LayoutJob {
        // A line of nothing but code is as high as any other.
        first_row_min_height: line,
        ..Default::default()
    };
    for span in spans {
        let color = if span.link.is_some() {
            th.acc
        } else {
            look.color
        };
        let weight = match (look.bold, span.bold) {
            (true, _) => W::Bold,
            (_, true) => W::Semi,
            _ => W::Regular,
        };
        // A footnote number (`[1]`, link `#fn-…`) stands small and raised like in a book, so it does not read as part
        // of a word or link before it.
        let note = span
            .link
            .as_deref()
            .is_some_and(|link| link.starts_with("#fn-"));
        if note {
            // As many characters as `[1]`, because a click finds its span by counting characters: a thin space
            // before, a zero-width space after.
            let number = span.text.trim_matches(['[', ']']);
            job.append(
                &format!("\u{2009}{number}\u{200B}"),
                0.0,
                egui::TextFormat {
                    font_id: font(look.size * 0.68, W::Semi),
                    // No line height of its own, so `TOP` lifts it to the top of the row.
                    valign: egui::Align::TOP,
                    color: th.acc,
                    ..Default::default()
                },
            );
            continue;
        }
        job.append(
            &span.text,
            0.0,
            egui::TextFormat {
                font_id: if span.code {
                    egui::FontId::monospace(look.size * 0.9)
                } else {
                    font(look.size, weight)
                },
                // Without a height of its own the background of code fits its letters.
                line_height: (!span.code).then_some(line),
                valign: if span.code {
                    egui::Align::Center
                } else {
                    egui::Align::BOTTOM
                },
                color,
                background: if span.code {
                    th.hover()
                } else {
                    Color32::TRANSPARENT
                },
                italics: span.italic,
                underline: if span.link.is_some() {
                    Stroke::new(1.0, color.gamma_multiply(0.6))
                } else {
                    Stroke::NONE
                },
                strikethrough: if span.strike {
                    Stroke::new(1.2, color)
                } else {
                    Stroke::NONE
                },
                ..Default::default()
            },
        );
    }
    job
}

/// Text that can be selected, with links. Returns the target of a clicked link.
fn rich(ui: &mut egui::Ui, th: &Theme, spans: &[Span], look: Look) -> Option<String> {
    if spans.is_empty() {
        ui.add_space(look.size * 1.5);
        return None;
    }
    let (pos, galley, response) = egui::Label::new(layout(spans, th, look))
        .selectable(true)
        .wrap()
        .sense(egui::Sense::click())
        .layout_in_ui(ui);
    let mut clicked = None;
    if spans.iter().any(|s| s.link.is_some())
        && let Some(pointer) = response
            .hover_pos()
            .or(response.interact_pointer_pos())
            .filter(|p| {
                galley
                    .rows
                    .iter()
                    .any(|row| row.rect().translate(pos.to_vec2()).contains(*p))
            })
    {
        let mut at = galley.cursor_from_pos(pointer - pos).index.0;
        let hit = spans.iter().find(|span| {
            let len = span.text.chars().count();
            let inside = at < len || at == len && span.link.is_some();
            at = at.saturating_sub(len);
            inside
        });
        if let Some(link) = hit.and_then(|span| span.link.as_ref()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            response.clone().on_hover_text(link);
            clicked = response.clicked().then(|| link.clone());
        }
    }
    egui::text_selection::LabelSelectionState::label_text_selection(
        ui,
        &response,
        pos,
        galley,
        look.color,
        Stroke::NONE,
    );
    clicked
}

/// Tells the cells of a table apart for their click areas.
fn unit_key(unit: Unit) -> (usize, usize) {
    match unit {
        Unit::Cell(_, r, c) => (r, c),
        _ => (usize::MAX, usize::MAX),
    }
}

fn code_block(ui: &mut egui::Ui, th: &Theme, code: &str, k: f32) {
    egui::Frame::new()
        .fill(th.surface2.lerp_to_gamma(th.line, 0.3))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric((12.0 * k) as i8, (10.0 * k) as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(code)
                            .font(egui::FontId::monospace(SIZE * 0.88 * k))
                            .line_height(Some(SIZE * 1.35 * k))
                            .color(th.ink),
                    )
                    .extend()
                    .selectable(true),
                );
            });
        });
}

fn table(
    ui: &mut egui::Ui,
    th: &Theme,
    align: &[doc::Align],
    rows: &[Vec<Vec<Span>>],
    look: Look,
    k: f32,
    mut writing: Option<(&mut Writing, usize)>,
) -> Option<String> {
    let (pad_x, pad_y) = (10.0 * k, 5.0 * k);
    let cols = rows.iter().map(Vec::len).max()?;
    let head = Look { bold: true, ..look };
    let of_row = |r: usize| if r == 0 { head } else { look };
    let mut widths = vec![24.0 * k; cols];
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let galley = ui.painter().layout_job(layout(cell, th, of_row(r)));
            widths[c] = widths[c].max(galley.size().x.ceil() + 2.0 * pad_x + 1.0);
        }
    }
    let available = ui.available_width();
    let sum: f32 = widths.iter().sum();
    if sum > available {
        // Narrow columns keep their width, the wide ones share the rest.
        let fair = available / cols as f32;
        let small: f32 = widths.iter().filter(|w| **w <= fair).sum();
        for w in widths.iter_mut().filter(|w| **w > fair) {
            *w = (*w * (available - small) / (sum - small)).max(40.0 * k);
        }
    }
    let total: f32 = widths.iter().sum();
    let mut clicked = None;
    let origin = ui.cursor().min;
    let mut y = origin.y;
    for (r, row) in rows.iter().enumerate() {
        let fill = ui.painter().add(egui::Shape::Noop);
        let mut x = origin.x;
        let mut height = look.size * 1.5;
        let mut spots = Vec::new();
        for (c, cell) in row.iter().enumerate() {
            let rect = Rect::from_min_max(
                pos2(x + pad_x, y + pad_y),
                pos2(x + widths[c] - pad_x, f32::INFINITY),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("cell", r, c))
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(match align.get(c) {
                        Some(doc::Align::Center) => egui::Align::Center,
                        Some(doc::Align::Right) => egui::Align::Max,
                        _ => egui::Align::Min,
                    })),
            );
            match writing.as_mut() {
                Some((w, i)) if w.is(Unit::Cell(*i, r, c)) => {
                    let look = FieldLook {
                        size: look.size,
                        bold: r == 0,
                        color: look.color,
                        code: false,
                    };
                    w.field(&mut child, th, look, "");
                }
                Some((_, i)) => {
                    rich(&mut child, th, cell, of_row(r));
                    spots.push((Unit::Cell(*i, r, c), x, widths[c]));
                }
                None => clicked = rich(&mut child, th, cell, of_row(r)).or(clicked),
            }
            height = height.max(child.min_rect().height());
            x += widths[c];
        }
        let rect = Rect::from_min_size(pos2(origin.x, y), vec2(total, height + 2.0 * pad_y));
        if let Some((w, _)) = writing.as_mut() {
            for (unit, x, width) in spots {
                let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
                let response = ui.interact(
                    cell,
                    ui.scope_id().with(("cell", unit_key(unit))),
                    egui::Sense::click(),
                );
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                }
                let at = response.interact_pointer_pos();
                if (response.secondary_clicked() || response.long_touched())
                    && let Some(at) = at
                {
                    w.out.menu = Some((unit, at));
                } else if response.clicked()
                    && let Some(at) = at
                {
                    if let (true, Unit::Cell(i, ..)) = (ui.input(|i| i.modifiers.shift), unit) {
                        w.out.shift_click = Some(i);
                    } else {
                        w.out.clicked = Some((unit, at));
                    }
                }
            }
        }
        if r == 0 {
            ui.painter().set(
                fill,
                egui::Shape::rect_filled(rect, CornerRadius::same(4), th.hover()),
            );
        }
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, th.line2));
        y = rect.bottom();
    }
    ui.allocate_rect(
        Rect::from_min_max(origin, pos2(origin.x + total, y)),
        egui::Sense::hover(),
    );
    clicked
}
