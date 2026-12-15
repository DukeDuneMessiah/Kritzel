//! Markdown cards on the canvas: a note, or one section of it, between the strokes. Rules and drawing are in
//! `kritzel_core::markdown_card`; here are writing on a card at its place on the page, inserting, and keeping cards in step with the
//! files they are linked to. Files are read and cards drawn in the background.

use super::table::{Drawn, rasterize};
use super::*;
use crate::host;
use crate::i18n::{t, trs, tx};
use crate::markdown::{Act, Mode, Note, segment, tool};
use crate::theme::AppMenu;
use crate::widgets::{self, Kind};
use kritzel_core::linked_table;
use kritzel_core::markdown_card::{self as card, NoteLink};
use kritzel_core::markdown_files as files;
use kritzel_core::text::{FontKey, Measure, RunFont};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver};

const TOUCH: bool = cfg!(target_os = "android");
const WIDTH_NAMES: [&str; 3] = ["Schmal", "Normal", "Breit"];

/// Widths of the very fonts the card is drawn with, usable outside of the UI thread.
struct FontWidths;

impl Measure for FontWidths {
    fn width(&self, font: &RunFont, text: &str) -> f64 {
        use skrifa::instance::{LocationRef, Size};
        use skrifa::{FontRef, MetadataProvider};
        static FONTS: OnceLock<[Option<FontRef<'static>>; 3]> = OnceLock::new();
        let fonts = FONTS.get_or_init(|| {
            [
                FontRef::new(include_bytes!("../assets/inter-400.ttf")).ok(),
                FontRef::new(include_bytes!("../assets/inter-600.ttf")).ok(),
                super::table::code_font().and_then(|bytes| FontRef::new(bytes).ok()),
            ]
        });
        let index = match (font.key == FontKey::Mono, font.bold) {
            (true, _) => 2,
            (_, true) => 1,
            _ => 0,
        };
        let estimate = |c: usize| c as f64 * font.size * 0.6;
        let Some(face) = &fonts[index] else {
            return estimate(text.chars().count());
        };
        let chars = face.charmap();
        let metrics = face.glyph_metrics(Size::new(font.size as f32), LocationRef::default());
        text.chars()
            .map(|c| {
                chars
                    .map(c)
                    .and_then(|glyph| metrics.advance_width(glyph))
                    .map_or(estimate(1), f64::from)
            })
            .sum()
    }
}

fn draw(link: &NoteLink) -> Result<Drawn, String> {
    rasterize(card::render_svg(link.shown(), link.w, &FontWidths))
}

/// Finds and reads the file of a card: at its stored place, next to the notebook, or under the name it got in the
/// library since. Blocking.
fn read_source(link: &NoteLink, dir: Option<&Path>) -> Option<(PathBuf, Vec<u8>)> {
    let candidates = link.candidates(dir);
    let read = |path: &Path| {
        let bytes = host::fs::read(path).ok()?;
        (bytes.len() <= card::MAX_BYTES).then(|| (path.to_path_buf(), bytes))
    };
    candidates.iter().find_map(|path| read(path)).or_else(|| {
        candidates.iter().find_map(|path| {
            let folder = path.parent()?;
            let index = host::fs::read_to_string(folder.join(files::INDEX)).ok()?;
            let index = files::Index::parse(&index);
            read(&folder.join(index.renamed_to(path.file_name()?.to_str()?)?))
        })
    })
}

/// Card whose file has changed: place, state before, state now and the new picture.
struct Fresh {
    page: String,
    id: String,
    old: NoteLink,
    new: NoteLink,
    drawn: Drawn,
}

/// State of the cards of one notebook.
#[derive(Default)]
pub(super) struct Cards {
    edit: Option<Box<CardEdit>>,
    /// Notes of the library to choose from: title, folder, file.
    list: Option<NoteList>,
    import: Option<NoteImport>,
    /// The files were not looked at since the notebook was opened or the window came back.
    seen: bool,
    refresh: Option<Receiver<Vec<Fresh>>>,
    fresh: Vec<Fresh>,
    /// How the last card was written: text, both or rendered.
    mode: Mode,
    /// A note to open as a page of its own.
    open: Option<PathBuf>,
}

impl Cards {
    /// The card is drawn by its editor, not as a picture.
    pub(super) fn hides(&self, id: &str) -> bool {
        self.edit
            .as_ref()
            .is_some_and(|edit| edit.id.as_deref() == Some(id))
    }

    pub(super) fn writing(&self) -> bool {
        self.edit.is_some()
    }

    /// Where the editor lies on the screen: there the pen points instead of writing.
    pub(super) fn rects(&self) -> impl Iterator<Item = Rect> {
        let edit = self.edit.as_ref();
        edit.into_iter()
            .flat_map(|edit| edit.rect.into_iter().chain(edit.bar))
    }
}

struct NoteList {
    notes: Vec<(String, String, PathBuf)>,
    folders: Vec<String>,
    folder: Option<String>,
    query: String,
}

fn folder_label(folder: Option<&str>) -> &str {
    match folder {
        None => t("Alle Fächer"),
        Some("") => t("Ohne Fach"),
        Some(name) => name,
    }
}

struct NoteImport {
    page: String,
    result: Receiver<Result<(NoteLink, Drawn), String>>,
}

enum NoteSource {
    Library(PathBuf),
    Copy(host::PickedFile),
}

fn prepare_note(source: NoteSource, directory: Option<&Path>) -> Result<(NoteLink, Drawn), String> {
    let (bytes, path) = match source {
        NoteSource::Library(path) => {
            let bytes = host::fs::read(&path).map_err(|error| error.to_string())?;
            (bytes, Some(path))
        }
        NoteSource::Copy(file) => (file.bytes, None),
    };
    if bytes.len() > card::MAX_BYTES {
        return Err("Die Datei ist zu groß für eine Karte (höchstens 512 KB).".into());
    }
    let (text, _) = files::decode(&bytes)?;
    let link = NoteLink {
        text,
        rel: path
            .as_deref()
            .and_then(|path| linked_table::relative_path(directory?, path)),
        path: path.map(|path| path.to_string_lossy().into_owned()),
        section: None,
        w: card::WIDTHS[1],
        ahead: false,
    };
    let drawn = draw(&link)?;
    Ok((link, drawn))
}

/// A card whose text is being written, right at its place on the page.
struct CardEdit {
    /// `None`: a new card, put on the page when there is something on it.
    id: Option<String>,
    page: String,
    /// Upper left corner on the page and size of a card point there.
    at: (f64, f64),
    scale: f64,
    /// Height of the card as it was, in page points: the place does not shrink while writing.
    height: f64,
    link: NoteLink,
    note: Note,
    /// Reachable file of the card and its content when last read.
    file: Option<(PathBuf, Vec<u8>)>,
    /// The file has another state than the card.
    conflict: bool,
    error: Option<String>,
    mode: Mode,
    /// Card and tool bar on the screen in the last frame.
    rect: Option<Rect>,
    bar: Option<Rect>,
}

enum Choice {
    Store,
    Overwrite,
    TakeFile,
    Discard,
    /// Store, then open this note as a page of its own.
    Open(PathBuf),
}

/// Room for the tool bar above a new card.
const BAR_ROOM: f32 = 60.0;

impl CardEdit {
    /// A clicked link: addresses in the browser, other notes as a page of their own.
    fn follow(&mut self, ctx: &egui::Context, target: &str) -> Option<Choice> {
        match (kritzel_core::markdown_doc::local_path(target), &self.file) {
            // A heading or footnote within the text: a card shows it all, there is nowhere to jump (and it is no
            // web address for the browser).
            (None, _) if target.starts_with('#') => None,
            (None, _) => {
                self.error = host::open_url(ctx, target).err();
                None
            }
            (Some(local), Some((path, _))) => {
                let path = path.parent().unwrap_or(Path::new("")).join(local);
                crate::markdown::is_markdown(&path).then_some(Choice::Open(path))
            }
            _ => None,
        }
    }

    /// Floating bar with the same tools as the page of a note: above the card, below it where there is no room.
    fn bar_ui(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        th: &Theme,
        icons: &mut crate::icons::Icons,
    ) -> Option<Choice> {
        let card = self.rect?;
        let mut choice = None;
        let size = self.bar.map_or(vec2(700.0, 46.0), |bar| bar.size());
        let left = (canvas.left() + 8.0, canvas.right() - 8.0 - size.x);
        let x = card.left().min(left.1).max(left.0);
        let above = card.top() - size.y - 10.0;
        let y = if above >= canvas.top() + 6.0 {
            above
        } else if card.top() < canvas.top() - 40.0 {
            // Scrolled into a long card: the bar stays at the top edge.
            canvas.top() + 6.0
        } else {
            (card.bottom() + 10.0).min(canvas.bottom() - size.y - 70.0)
        };
        let narrow = canvas.width() < if TOUCH { 1080.0 } else { 800.0 };
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("note_card_bar").max_rect(
            Rect::from_min_size(pos2(x, y), vec2(canvas.width() - 16.0, f32::INFINITY)),
        ));
        child.set_clip_rect(ui.clip_rect().intersect(canvas));
        let shown = egui::Frame::new()
            .fill(th.surface)
            .stroke(th.hair())
            .corner_radius(CornerRadius::same(12))
            .shadow(egui::Shadow {
                offset: [0, 3],
                blur: 14,
                spread: 0,
                color: Color32::from_black_alpha(50),
            })
            .inner_margin(egui::Margin::symmetric(6, 5))
            .show(&mut child, |ui| {
                // Presses between the buttons belong to the bar.
                let all = self.bar.unwrap_or(Rect::NOTHING);
                ui.interact(all, ui.scope_id().with("ground"), egui::Sense::click());
                let tools = self.mode != Mode::Read;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if tools && narrow {
                        egui::ScrollArea::horizontal()
                            .id_salt("tools")
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |ui| self.note.card_tools(ui, th, icons));
                    } else if tools {
                        self.note.card_tools(ui, th, icons);
                        ui.separator();
                    }
                    if !(tools && narrow) {
                        choice = self.view_tools(ui, th, icons);
                    }
                });
                if tools && narrow {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        choice = self.view_tools(ui, th, icons);
                    });
                }
                let message = if self.conflict {
                    Some(t("Die Datei hat inzwischen einen anderen Stand.").to_owned())
                } else {
                    self.error.as_ref().map(|error| tx(error))
                };
                if let Some(message) = message {
                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        ui.colored_label(th.err, message);
                        if self.conflict {
                            if ui.button(t("Text der Datei nehmen")).clicked() {
                                choice = Some(Choice::TakeFile);
                            }
                            if ui.button(t("Datei überschreiben")).clicked() {
                                choice = Some(Choice::Overwrite);
                            }
                        }
                    });
                }
            });
        let bar = shown.response.rect;
        if self.bar.is_none_or(|old| old.size() != bar.size()) {
            ui.ctx().request_repaint();
        }
        self.bar = Some(bar);
        choice
    }

    /// Text or rendered, what the card shows, and done.
    fn view_tools(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut crate::icons::Icons,
    ) -> Option<Choice> {
        use crate::new_menu::{Extra, caption, row, scrolling};
        let mut choice = None;
        for (mode, label, hint) in [
            (Mode::Edit, "Text", "Den Text schreiben"),
            (Mode::Both, "Beides", "Text und Ergebnis nebeneinander"),
            (Mode::Read, "Gerendert", "So sieht die Karte aus"),
        ] {
            if segment(ui, th, t(label), mode == self.mode, t(hint)) {
                self.mode = mode;
                if mode != Mode::Read {
                    self.note.write_on();
                }
            }
        }
        let more = tool(ui, th, icons, "r_more", "Karte einstellen", false);
        egui::Popup::menu(&more)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                scrolling(ui, 270.0, |ui| {
                    let source = match &self.file {
                        Some((path, _)) => trs(format!(
                            "verknüpft mit {}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        )),
                        None if self.link.linked() => {
                            t("Datei nicht erreichbar, Änderungen bleiben im Heft").to_owned()
                        }
                        None => t("nur im Heft gespeichert").to_owned(),
                    };
                    caption(ui, th, &source);
                    if let Some((path, _)) = &self.file {
                        let label = t("Als Seite öffnen");
                        if row(ui, th, icons, "a_description", label, Extra::default()).clicked() {
                            choice = Some(Choice::Open(path.clone()));
                        }
                    }
                    let label = t("Änderungen verwerfen");
                    if row(ui, th, icons, "m_undo", label, Extra::default()).clicked() {
                        choice = Some(Choice::Discard);
                    }
                    caption(ui, th, t("Breite der Karte"));
                    for (width, name) in card::WIDTHS.into_iter().zip(WIDTH_NAMES) {
                        let extra = Extra {
                            on: self.link.w == width,
                            ..Default::default()
                        };
                        if row(ui, th, icons, "r_fit", t(name), extra).clicked() {
                            self.link.w = width;
                        }
                    }
                    caption(ui, th, t("Auf der Karte steht"));
                    let whole = Extra {
                        on: self.link.section.is_none(),
                        ..Default::default()
                    };
                    if row(ui, th, icons, "md_outline", t("Ganze Notiz"), whole).clicked() {
                        self.link.section = None;
                    }
                    for heading in kritzel_core::markdown::outline(self.note.text()) {
                        let extra = Extra {
                            on: self.link.section.as_ref() == Some(&heading.title),
                            indent: 14.0 * f32::from(heading.level),
                            ..Default::default()
                        };
                        if row(ui, th, icons, "md_heading", &heading.title, extra).clicked() {
                            self.link.section = Some(heading.title);
                        }
                    }
                });
                if choice.is_some() {
                    ui.close();
                }
            });
        if tool(ui, th, icons, "t_done", "Fertig (Esc)", true).clicked() {
            choice = Some(Choice::Store);
        }
        choice
    }
}

impl Editor {
    fn notebook_dir(&self) -> Option<&Path> {
        self.path.as_deref().and_then(Path::parent)
    }

    fn note_card(&self, id: &str) -> Option<NoteLink> {
        self.elements().iter().find_map(|e| match e {
            Element::Image(image) if image.id == id => card::link_of(image),
            _ => None,
        })
    }

    /// The one selected card.
    pub(crate) fn selected_note_card(&self) -> Option<(String, NoteLink)> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        Some((id.clone(), self.note_card(id)?))
    }

    /// Is there a card `id` under this page point?
    pub(super) fn note_card_at(&self, id: &str, x: f64, y: f64) -> bool {
        self.elements().iter().any(|e| {
            matches!(e, Element::Image(image) if image.id == id
                && card::is_note(image)
                && !e.locked()
                && (image.x..=image.x + image.w).contains(&x)
                && (image.y..=image.y + image.h).contains(&y))
        })
    }

    /// "Neue Markdown-Karte": an empty card to write on, in the visible part of the page.
    pub(crate) fn new_note_card(&mut self) {
        self.finish_text();
        let link = NoteLink {
            text: String::new(),
            path: None,
            rel: None,
            section: None,
            w: card::WIDTHS[1],
            ahead: false,
        };
        let page = self.page_ref();
        let scale = if page.endless == Some(true) {
            1.0
        } else {
            (page.w * 0.9 / link.w).min(1.0)
        };
        let (page_w, page_h, endless) = (page.w, page.h, page.endless == Some(true));
        let zoom = f64::from(self.zoom.max(0.01));
        let mut at = self.caret_point().unwrap_or((
            f64::from(40.0 - self.offset.x) / zoom,
            f64::from(BAR_ROOM + 30.0 - self.offset.y) / zoom,
        ));
        if !endless {
            at.0 = at.0.clamp(0.0, (page_w - link.w * scale).max(0.0));
            at.1 = at.1.clamp(0.0, (page_h - 80.0).max(0.0));
        }
        let mut note = Note::for_card(String::new(), None);
        note.write_on();
        self.cards.mode = Mode::Edit;
        self.write_card(CardEdit {
            id: None,
            page: self.page_ref().id.clone(),
            at,
            scale,
            height: 0.0,
            link,
            note,
            file: None,
            conflict: false,
            error: None,
            mode: Mode::Edit,
            rect: None,
            bar: None,
        });
    }

    fn write_card(&mut self, edit: CardEdit) {
        self.cards.edit = Some(Box::new(edit));
        self.sel.clear();
        self.sel_bar = None;
        self.pointer.caret = None;
        self.invalidate_shapes();
    }

    pub(crate) fn edit_note_card(&mut self, id: &str) -> Result<(), String> {
        self.finish_text();
        let image = self.elements().iter().find_map(|e| match e {
            Element::Image(image) if image.id == id => Some(image.clone()),
            _ => None,
        });
        let image = image.ok_or("Markdown-Karte nicht gefunden.")?;
        let link = card::link_of(&image).ok_or("Markdown-Karte nicht gefunden.")?;
        let file = link
            .linked()
            .then(|| read_source(&link, self.notebook_dir()))
            .flatten();
        let mut text = link.text.clone();
        let mut conflict = false;
        if let Some((_, bytes)) = &file {
            let (now, _) = files::decode(bytes)?;
            if link.ahead {
                conflict = now != text;
            } else {
                text = now;
            }
        }
        let path = file.as_ref().map(|(path, _)| path.clone());
        let mut note = Note::for_card(text, path);
        note.write_on();
        self.write_card(CardEdit {
            id: Some(id.to_owned()),
            page: self.page_ref().id.clone(),
            at: (image.x, image.y),
            scale: image.w / link.w.max(1.0),
            height: image.h,
            link,
            note,
            file,
            conflict,
            error: None,
            mode: self.cards.mode,
            rect: None,
            bar: None,
        });
        Ok(())
    }

    /// Prepare a copy selected through the system picker or dropped onto the notebook.
    pub(super) fn import_note_copy(&mut self, ctx: &egui::Context, file: host::PickedFile) {
        self.begin_note_import(ctx, NoteSource::Copy(file));
    }

    fn begin_note_import(&mut self, ctx: &egui::Context, source: NoteSource) {
        let (send, result) = mpsc::channel();
        let ctx = ctx.clone();
        let directory = self.notebook_dir().map(Path::to_path_buf);
        host::spawn_job(move || {
            let _ = send.send(prepare_note(source, directory.as_deref()));
            ctx.request_repaint();
        });
        self.cards.import = Some(NoteImport {
            page: self.page_ref().id.clone(),
            result,
        });
    }

    #[cfg(test)]
    pub(crate) fn import_note(&mut self, file: host::PickedFile) -> Result<(), String> {
        let source = match file.path.clone() {
            Some(path) => NoteSource::Library(path),
            None => NoteSource::Copy(file),
        };
        let (link, drawn) = prepare_note(source, self.notebook_dir())?;
        self.insert_note_card(&link, drawn)
    }

    fn insert_note_card(&mut self, link: &NoteLink, drawn: Drawn) -> Result<(), String> {
        let (png, pixels, size) = drawn;
        self.finish_text();
        let old = self.elements().to_vec();
        self.next_id += 1;
        let id = format!("md{}-{}", super::now_ms(), self.next_id);
        let page = self.page_ref().id.clone();
        card::insert(&mut self.file, &page, &id, link, png, pixels, size)?;
        self.after_image_insert(old, id);
        Ok(())
    }

    fn update_note_card(&mut self, page: &str, id: &str, link: &NoteLink) -> Result<(), String> {
        let (png, _, size) = draw(link)?;
        let old = self.elements().to_vec();
        card::update(&mut self.file, page, id, link, png, size)?;
        if page == self.page_ref().id {
            self.undo
                .push(kritzel_core::history::ElementEdit::Replace(old).into());
            self.redo.clear();
        }
        self.selection_scene = None;
        self.dirty = true;
        self.invalidate_shapes();
        Ok(())
    }

    /// Puts the written card on its page.
    fn place_card(&mut self, edit: &CardEdit, link: &NoteLink) -> Result<(), String> {
        if let Some(id) = &edit.id {
            if self.note_card(id).as_ref() == Some(link) {
                return Ok(());
            }
            return self.update_note_card(&edit.page, id, link);
        }
        let (png, pixels, size) = draw(link)?;
        let old = self.elements().to_vec();
        self.next_id += 1;
        let id = format!("md{}-{}", super::now_ms(), self.next_id);
        card::insert(&mut self.file, &edit.page, &id, link, png, pixels, size)?;
        for e in self.elements_mut() {
            if let Element::Image(image) = e
                && image.id == id
            {
                // Where it was written, in the size of its letters there.
                (image.x, image.y) = edit.at;
                (image.w, image.h) = (size.0 * edit.scale, size.1 * edit.scale);
            }
        }
        self.undo
            .push(kritzel_core::history::ElementEdit::Replace(old).into());
        self.redo.clear();
        self.selection_scene = None;
        self.dirty = true;
        self.invalidate_shapes();
        Ok(())
    }

    /// Ends writing on a card, as a text box ends when something else begins. Nothing can be asked here: if the file
    /// has changed in the meantime or cannot be written, the text stays on the card and the file as it is.
    pub(super) fn finish_note_card(&mut self) {
        let Some(edit) = self.cards.edit.take() else {
            return;
        };
        self.invalidate_shapes();
        let Err(mut edit) = self.store_note_card(edit, false) else {
            return;
        };
        let reason = match edit.error.take() {
            Some(error) => tx(&error),
            None => t("Die Datei hat inzwischen einen anderen Stand.").to_owned(),
        };
        let mut link = edit.link.clone();
        link.text = edit.note.text().to_owned();
        link.ahead = link.linked();
        if let Err(error) = self.place_card(&edit, &link) {
            edit.error = Some(error);
            self.cards.edit = Some(edit);
            return;
        }
        self.pending_toast = Some(format!(
            "{reason} {}",
            t("Dein Text steht auf der Karte im Heft.")
        ));
    }

    /// Writes back: first the file, then the card. `force` also replaces a file changed in the meantime.
    fn store_note_card(
        &mut self,
        mut edit: Box<CardEdit>,
        force: bool,
    ) -> Result<(), Box<CardEdit>> {
        let result = (|| {
            let text = edit.note.text().to_owned();
            if text.len() > card::MAX_BYTES {
                return Err("Der Text ist zu lang für eine Karte (höchstens 512 KB).".to_owned());
            }
            if edit.id.is_none() && text.trim().is_empty() {
                return Ok(());
            }
            let mut link = edit.link.clone();
            let changed = text != link.text;
            link.text = text;
            if let Some((path, base)) = &mut edit.file {
                let bytes = files::encode(&link.text, files::decode(base)?.1);
                if edit.conflict && !force {
                    return Ok(());
                }
                if bytes != *base {
                    let now = host::fs::read(&*path).map_err(|e| e.to_string())?;
                    if now != *base && now != bytes && !force {
                        *base = now;
                        edit.conflict = true;
                        return Ok(());
                    }
                    host::replace_file(path, &bytes)?;
                }
                link.ahead = false;
                link.path = Some(path.to_string_lossy().into_owned());
                let dir = self.path.as_deref().and_then(Path::parent);
                link.rel = dir.and_then(|dir| linked_table::relative_path(dir, path));
            } else if link.linked() && changed {
                link.ahead = true;
            }
            edit.conflict = false;
            // A heading that is gone: the whole note again.
            if let Some(title) = &link.section
                && card::section(&link.text, title).is_none()
            {
                link.section = None;
            }
            self.place_card(&edit, &link)
        })();
        match result {
            Ok(()) if edit.conflict => Err(edit),
            Ok(()) => Ok(()),
            Err(error) => {
                edit.error = Some(error);
                Err(edit)
            }
        }
    }

    /// Is a card being written or the list of notes open?
    pub(super) fn note_dialog_open(&self) -> bool {
        self.cards.edit.is_some() || self.cards.list.is_some()
    }

    /// Open the shared Markdown picker on the active pane.
    pub fn show_note_list(&mut self, notes: Vec<(String, String, PathBuf)>, current_folder: &str) {
        let mut folders: Vec<_> = notes.iter().map(|(_, folder, _)| folder.clone()).collect();
        folders.sort_by_cached_key(|folder| (folder.to_lowercase(), folder.clone()));
        folders.dedup();
        let folder = folders
            .iter()
            .find(|folder| !current_folder.is_empty() && folder.as_str() == current_folder)
            .cloned();
        self.active_mut().cards.list = Some(NoteList {
            notes,
            folders,
            folder,
            query: String::new(),
        });
    }

    /// Menu in both views to put a note on the page.
    pub(super) fn note_items(&mut self, ui: &mut Ui) -> Option<EdAction> {
        let th = if ui.visuals().dark_mode {
            Theme::DARK
        } else {
            Theme::LIGHT
        };
        let icons = &mut self.text_icons;
        if super::pointer::menu_row(
            ui,
            icons,
            &th,
            "a_description",
            "Neue Markdown-Karte",
            "",
            true,
        )
        .clicked()
        {
            self.active_mut().new_note_card();
            ui.close();
            return None;
        }
        if super::pointer::menu_row(ui, icons, &th, "r_folder", "Markdown einfügen …", "", true)
            .clicked()
        {
            ui.close();
            return Some(EdAction::NoteList);
        }
        None
    }

    pub(super) fn pick_note(&mut self, ctx: &egui::Context) {
        self.start_picker(ctx, media::PickKind::Markdown);
    }

    /// A Markdown file dropped on the page.
    pub fn drop_note(&mut self, picker: host::FilePicker) {
        self.active_mut()
            .wait_for_file(picker, media::PickKind::Markdown);
    }

    /// The list of notes, and a note to open as a page of its own.
    pub(super) fn note_card_ui(&mut self, ui: &mut Ui, th: &Theme) -> Option<EdAction> {
        self.note_list_ui(ui, th);
        if !self.drawing()
            && let Some(import) = &self.cards.import
        {
            let result = match import.result.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Markdown-Datei konnte nicht eingefügt werden.".into()))
                }
            };
            if let Some(result) = result {
                let same_page = import.page == self.page_ref().id;
                self.cards.import = None;
                if !same_page {
                    return Some(EdAction::Toast(
                        "Seite gewechselt. Bitte Markdown erneut einfügen.".into(),
                    ));
                }
                if let Err(error) =
                    result.and_then(|(link, drawn)| self.insert_note_card(&link, drawn))
                {
                    return Some(EdAction::Toast(error));
                }
            }
        }
        self.cards.open.take().map(EdAction::OpenNote)
    }

    /// The card being written, drawn and edited right at its place on the page (after the canvas, below the floating
    /// bars). It scrolls and zooms with the page, its letters have the size they have on the card.
    pub(super) fn note_edit_ui(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        th: &Theme,
        icons: &mut crate::icons::Icons,
    ) {
        if self
            .cards
            .edit
            .as_ref()
            .is_some_and(|edit| edit.page != self.page_ref().id)
        {
            self.finish_note_card();
        }
        let Some(mut edit) = self.cards.edit.take() else {
            return;
        };
        // Undo or the other device took the card away: what is written becomes a new one.
        if edit
            .id
            .as_ref()
            .is_some_and(|id| self.note_card(id).is_none())
        {
            edit.id = None;
        }
        let view = self.view(canvas);
        let points = edit.scale as f32 * view.zoom;
        let corner = view.to_screen(edit.at.0 as f32, edit.at.1 as f32);
        let width = edit.link.w as f32 * points;
        let letters = card::SIZE as f32 * points;
        let margin = card::PAD as f32 * points;
        // The paper is white in the dark theme too.
        let paper = &Theme::LIGHT;
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("note_card").max_rect(canvas));
        child.set_clip_rect(ui.clip_rect().intersect(canvas));
        child.style_mut().visuals = paper.visuals();
        let ground = child.painter().add(egui::Shape::Noop);
        // Below the text: a click beside it writes on at the end.
        let last = edit
            .rect
            .unwrap_or(Rect::from_min_size(corner, vec2(width, 0.0)));
        let beside = child.interact(
            last.intersect(canvas),
            child.scope_id().with("note_card_ground"),
            egui::Sense::click(),
        );
        if beside.clicked() && edit.mode != Mode::Read {
            edit.note.write_at_end(ui.ctx());
        }
        let place = Rect::from_min_size(
            corner + vec2(margin, margin),
            vec2(width - 2.0 * margin, 0.0),
        );
        let out = edit
            .note
            .inline_ui(&mut child, paper, icons, edit.mode, place, letters);
        let columns = if edit.mode == Mode::Both { 2.0 } else { 1.0 };
        let height = (out.bottom + margin - corner.y)
            .max(edit.height as f32 * view.zoom)
            .max(4.0 * letters);
        let rect = Rect::from_min_size(corner, vec2(width * columns, height));
        child.painter().set(
            ground,
            egui::epaint::RectShape::new(
                rect,
                CornerRadius::same((8.0 * points) as u8),
                Color32::WHITE,
                Stroke::new(1.5, th.acc),
                egui::StrokeKind::Outside,
            ),
        );
        if edit.mode == Mode::Both {
            let x = rect.center().x;
            child
                .painter()
                .vline(x, rect.shrink(margin * 0.6).y_range(), paper.hair());
        }
        edit.rect = Some(rect);
        if let Some(caret) = out.caret {
            // The bar only matters where it lies on a long card.
            let bar = edit.bar.filter(|bar| bar.intersects(rect));
            self.keep_in_sight(caret, canvas, bar);
        }
        let mut choice = match out.act {
            Some(Act::Mode(mode)) => {
                edit.mode = mode;
                None
            }
            Some(Act::Store) => Some(Choice::Store),
            Some(Act::Link(target)) => edit.follow(ui.ctx(), &target),
            _ => None,
        };
        choice = edit.bar_ui(ui, canvas, th, icons).or(choice);
        self.cards.mode = edit.mode;
        self.cards.edit = match choice {
            None => Some(edit),
            Some(Choice::Discard) => None,
            Some(Choice::TakeFile) => {
                if let Some((_, bytes)) = &edit.file
                    && let Ok((text, _)) = files::decode(bytes)
                {
                    edit.note.replace_text(ui.ctx(), text);
                    edit.conflict = false;
                }
                Some(edit)
            }
            Some(Choice::Store) => self.store_note_card(edit, false).err(),
            Some(Choice::Overwrite) => self.store_note_card(edit, true).err(),
            Some(Choice::Open(path)) => {
                let open = self.store_note_card(edit, false).err();
                if open.is_none() {
                    self.cards.open = Some(path);
                }
                open
            }
        };
        if self.cards.edit.is_none() {
            // The picture takes over from the editor.
            self.invalidate_shapes();
            ui.ctx().request_repaint();
        }
    }

    /// Place of the card being written on the screen.
    #[cfg(test)]
    pub(crate) fn note_edit_rect(&self) -> Option<Rect> {
        self.cards.edit.as_ref()?.rect
    }

    #[cfg(test)]
    pub(crate) fn canvas_area(&self) -> Option<Rect> {
        self.canvas_rect
    }

    #[cfg(test)]
    pub(crate) fn page_to_screen(&self, canvas: Rect, x: f64, y: f64) -> Pos2 {
        self.view(canvas).to_screen(x as f32, y as f32)
    }

    /// Moves the page so that the line being written stays visible, also beside the tool bar.
    fn keep_in_sight(&mut self, caret: Rect, canvas: Rect, bar: Option<Rect>) {
        let mut room = canvas.shrink2(vec2(24.0, 56.0));
        if let Some(bar) = bar {
            if bar.center().y < canvas.center().y {
                room.min.y = room.min.y.max(bar.bottom() + 8.0);
            } else {
                room.max.y = room.max.y.min(bar.top() - 8.0);
            }
        }
        let above = room.top() - caret.top();
        let below = caret.bottom() - room.bottom();
        if below > 0.0 {
            self.offset.y -= below;
        } else if above > 0.0 && caret.top() < canvas.top() + 56.0 {
            self.offset.y += above;
        }
    }

    fn note_list_ui(&mut self, ui: &mut Ui, th: &Theme) {
        let Some(mut list) = self.cards.list.take() else {
            return;
        };
        let mut chosen = None;
        let mut browse = false;
        let mut cancel = false;
        let icons = &mut self.text_icons;
        let width = (ui.ctx().content_rect().width() - 56.0).clamp(216.0, 500.0);
        let modal = crate::material::card(
            ui.ctx(),
            th,
            egui::Id::unique("note_list"),
            width,
            |ui| {
                crate::material::card_title(ui, th, "Markdown einfügen …", None);
                widgets::group_label(ui, th, "Kritzel-Bibliothek");
                ui.label(egui::RichText::new(t("Durchsucht die Titel der Markdown-Notizen in dieser Bibliothek. Verknüpfte Karten folgen Änderungen an der Notiz.")).color(th.muted));
                let scope = widgets::dropdown(
                    ui,
                    th,
                    icons,
                    folder_label(list.folder.as_deref()),
                    false,
                    width,
                );
                egui::Popup::menu(&scope).app_menu().show(|ui| {
                    crate::new_menu::scrolling(ui, width.min(300.0), |ui| {
                        for folder in std::iter::once(None)
                            .chain(list.folders.iter().map(|f| Some(f.as_str())))
                        {
                            if widgets::choice_row(
                                ui,
                                th,
                                icons,
                                folder_label(folder),
                                list.folder.as_deref() == folder,
                            )
                            .clicked()
                            {
                                list.folder = folder.map(str::to_owned);
                                ui.close();
                            }
                        }
                    });
                });
                widgets::text_field(
                    ui,
                    th,
                    &mut list.query,
                    "Notiztitel suchen …",
                    f32::INFINITY,
                );
                let query = list.query.trim().to_lowercase();
                let filtered: Vec<_> = list
                    .notes
                    .iter()
                    .filter(|(title, folder, _)| {
                        list.folder
                            .as_ref()
                            .is_none_or(|selected| selected == folder)
                            && (query.is_empty() || title.to_lowercase().contains(&query))
                    })
                    .collect();
                if filtered.is_empty() {
                    let message = if list.notes.is_empty() {
                        "In der Bibliothek liegt noch keine Markdown-Notiz."
                    } else {
                        "Keine passenden Markdown-Notizen."
                    };
                    ui.label(egui::RichText::new(t(message)).color(th.muted));
                } else {
                    let row_height = if TOUCH { 48.0 } else { 34.0 };
                    let max_height =
                        (ui.ctx().content_rect().height() * 0.28).clamp(row_height, 208.0);
                    egui::ScrollArea::vertical()
                        .id_salt("note_results")
                        .max_height(max_height)
                        .show_rows(ui, row_height, filtered.len(), |ui, range| {
                            for &(title, folder, path) in &filtered[range] {
                                let row = widgets::file_row(
                                    ui,
                                    th,
                                    icons,
                                    title,
                                    folder_label(Some(folder)),
                                    row_height,
                                );
                                if row.clicked() {
                                    chosen = Some(path.clone());
                                }
                            }
                        });
                }
                ui.add_space(6.0);
                ui.separator();
                widgets::group_label(ui, th, "Vom Gerät");
                ui.label(egui::RichText::new(t("Kritzel fügt eine Kopie ins Heft ein. Spätere Änderungen an der Originaldatei erscheinen nicht in der Karte.")).color(th.muted));
                ui.horizontal_wrapped(|ui| {
                    browse = widgets::button(
                        ui,
                        th,
                        icons,
                        Kind::Primary,
                        Some("r_folder"),
                        "Datei auswählen …",
                        true,
                    )
                    .clicked();
                    cancel =
                        widgets::button(ui, th, icons, Kind::Secondary, None, "Abbrechen", true)
                            .clicked();
                });
            },
        );
        if let Some(path) = chosen {
            self.begin_note_import(ui.ctx(), NoteSource::Library(path));
        } else if browse {
            self.pick_note(ui.ctx());
        } else if !cancel && !modal.should_close() {
            self.cards.list = Some(list);
        }
    }

    /// The window has the focus again or the notebook is back on screen: files may have changed.
    pub fn look_at_notes_again(&mut self) {
        self.cards.seen = false;
        if let Some(right) = &mut self.split.editor {
            right.look_at_notes_again();
        }
    }

    /// Brings linked cards up to date with their files. Reads and draws in the background; costs nothing as long as
    /// there is nothing to do.
    pub fn refresh_note_cards(&mut self, ctx: &egui::Context) {
        if let Some(right) = &mut self.split.editor {
            right.refresh_note_cards(ctx);
        }
        if let Some(rx) = &self.cards.refresh {
            match rx.try_recv() {
                Ok(fresh) => {
                    self.cards.refresh = None;
                    self.cards.fresh = fresh;
                }
                // The job died: the next look at the files starts a new one.
                Err(mpsc::TryRecvError::Disconnected) => self.cards.refresh = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !self.cards.fresh.is_empty() && !self.drawing() && self.cards.edit.is_none() {
            self.take_fresh_cards();
        }
        if self.cards.seen || self.cards.refresh.is_some() {
            return;
        }
        self.cards.seen = true;
        if self.read_only {
            return;
        }
        let linked: Vec<_> = self
            .file
            .pages
            .iter()
            .flat_map(|(page, content)| content.elements.iter().map(move |e| (page, e)))
            .filter_map(|(page, e)| match e {
                Element::Image(image) if card::is_note(image) => {
                    Some((page.clone(), image.id.clone(), card::link_of(image)?))
                }
                _ => None,
            })
            .filter(|(_, _, link)| link.linked() && !link.ahead)
            .collect();
        if linked.is_empty() {
            return;
        }
        let dir = self.notebook_dir().map(Path::to_path_buf);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        host::spawn_job(move || {
            let fresh: Vec<Fresh> = linked
                .into_iter()
                .filter_map(|(page, id, old)| {
                    let (path, bytes) = read_source(&old, dir.as_deref())?;
                    let mut new = old.clone();
                    new.text = files::decode(&bytes).ok()?.0;
                    if new.text == old.text {
                        return None;
                    }
                    new.rel = dir
                        .as_deref()
                        .and_then(|dir| linked_table::relative_path(dir, &path));
                    new.path = Some(path.to_string_lossy().into_owned());
                    let drawn = draw(&new).ok()?;
                    Some(Fresh {
                        page,
                        id,
                        old,
                        new,
                        drawn,
                    })
                })
                .collect();
            let any = !fresh.is_empty();
            let _ = tx.send(fresh);
            if any {
                ctx.request_repaint();
            }
        });
        self.cards.refresh = Some(rx);
    }

    fn take_fresh_cards(&mut self) {
        for fresh in std::mem::take(&mut self.cards.fresh) {
            // Edited or undone in the meantime: the next look at the file decides.
            let same = self.file.pages.get(&fresh.page).is_some_and(|page| {
                page.elements.iter().any(|e| {
                    matches!(e, Element::Image(image) if image.id == fresh.id
                        && card::link_of(image).as_ref() == Some(&fresh.old))
                })
            });
            let (png, _, size) = fresh.drawn;
            if same
                && card::update(
                    &mut self.file,
                    &fresh.page,
                    &fresh.id,
                    &fresh.new,
                    png,
                    size,
                )
                .is_ok()
            {
                self.dirty = true;
                self.selection_scene = None;
                self.invalidate_shapes();
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::super::test_util;
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../target/test-note-card")
                .join(format!("{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, text).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn picked(path: &Path) -> host::PickedFile {
        host::PickedFile {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            bytes: std::fs::read(path).unwrap(),
            path: Some(path.to_path_buf()),
        }
    }

    fn image(ed: &Editor) -> kritzel_core::model::Image {
        ed.elements()
            .iter()
            .find_map(|e| match e {
                Element::Image(image) if card::is_note(image) => Some(image.clone()),
                _ => None,
            })
            .expect("card on the page")
    }

    fn refresh(ed: &mut Editor) {
        let ctx = egui::Context::default();
        ed.look_at_notes_again();
        for _ in 0..400 {
            ed.refresh_note_cards(&ctx);
            if ed.cards.refresh.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("refresh does not end");
    }

    /// Types `text` in place of the old one and confirms the dialog.
    fn rewrite(ed: &mut Editor, text: &str) -> Result<(), Box<CardEdit>> {
        let id = image(ed).id;
        ed.edit_note_card(&id).unwrap();
        let mut edit = ed.cards.edit.take().unwrap();
        edit.note
            .replace_text(&egui::Context::default(), text.into());
        ed.store_note_card(edit, false)
    }

    #[test]
    fn file_picker_copy_has_no_source_link() {
        let file = host::PickedFile {
            name: "source.md".into(),
            bytes: b"# Original".to_vec(),
            path: Some(PathBuf::from("subject/source.md")),
        };
        let (link, _) = prepare_note(NoteSource::Copy(file), Some(Path::new("subject"))).unwrap();
        assert_eq!(link.text, "# Original");
        assert!(!link.linked());
    }

    #[test]
    fn letters_are_measured_like_they_are_drawn() {
        let font = |key, bold| RunFont {
            key,
            size: 10.0,
            bold,
            italic: false,
        };
        let width = |key, bold, text: &str| FontWidths.width(&font(key, bold), text);
        assert!(width(FontKey::Sans, false, "iii") < width(FontKey::Sans, false, "mmm") / 2.0);
        assert!(width(FontKey::Sans, true, "Text") > width(FontKey::Sans, false, "Text"));
        assert_eq!(
            width(FontKey::Mono, false, "iii"),
            width(FontKey::Mono, false, "mmm")
        );
        assert!(super::super::table::code_font().is_some());
    }

    #[test]
    fn a_new_card_comes_with_its_text_and_undo_takes_it_away() {
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        // Nothing written: no card.
        ed.new_note_card();
        let edit = ed.cards.edit.take().unwrap();
        assert!(ed.store_note_card(edit, false).is_ok());
        assert!(ed.elements().is_empty());

        ed.new_note_card();
        let mut edit = ed.cards.edit.take().unwrap();
        edit.note
            .replace_text(&egui::Context::default(), "# Plan\n\n- [ ] eins".into());
        assert!(ed.store_note_card(edit, false).is_ok());
        let first = image(&ed);
        assert_eq!(card::link_of(&first).unwrap().text, "# Plan\n\n- [ ] eins");
        // The tool stays too: the next stroke of the pen writes.
        assert!(ed.sel.is_empty() && ed.tool == Tool::Pen("BALLPOINT"));
        assert!(ed.note_card_at(&first.id, first.x + 1.0, first.y + 1.0));

        assert!(rewrite(&mut ed, "# Plan\n\n- [x] eins\n- [ ] zwei").is_ok());
        let second = image(&ed);
        assert!(second.file != first.file && second.h > first.h);
        assert_eq!((second.x, second.y, second.w), (first.x, first.y, first.w));
        ed.do_undo();
        assert_eq!(image(&ed).file, first.file);
    }

    #[test]
    fn a_linked_card_writes_its_file_and_follows_it() {
        let dir = Folder::new("linked");
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.path = Some(dir.0.join("heft.kritzel"));
        let path = dir.write("Notiz.md", "eins\r\n");
        ed.import_note(picked(&path)).unwrap();
        let link = card::link_of(&image(&ed)).unwrap();
        assert_eq!(
            (link.text.as_str(), link.rel.as_deref()),
            ("eins\n", Some("Notiz.md"))
        );

        assert!(rewrite(&mut ed, "zwei\n").is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "zwei\r\n");

        // Another program writes the file: the card follows.
        dir.write("Notiz.md", "drei");
        refresh(&mut ed);
        assert_eq!(card::link_of(&image(&ed)).unwrap().text, "drei");

        // Changed while the dialog is open: nothing is overwritten without being asked.
        let id = image(&ed).id;
        ed.edit_note_card(&id).unwrap();
        let mut edit = ed.cards.edit.take().unwrap();
        edit.note
            .replace_text(&egui::Context::default(), "meins".into());
        dir.write("Notiz.md", "fremd");
        let edit = ed.store_note_card(edit, false).expect_err("conflict");
        assert!(edit.conflict);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fremd");
        assert!(ed.store_note_card(edit, true).is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "meins");
    }

    #[test]
    fn a_card_without_its_file_stays_editable_and_is_not_set_back() {
        let dir = Folder::new("away");
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.path = Some(dir.0.join("heft.kritzel"));
        let path = dir.write("Notiz.md", "alt");
        ed.import_note(picked(&path)).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(rewrite(&mut ed, "unterwegs").is_ok());
        assert!(card::link_of(&image(&ed)).unwrap().ahead);
        // The file is back with its old text: the dialog asks, the refresh leaves the card alone.
        dir.write("Notiz.md", "alt");
        refresh(&mut ed);
        assert_eq!(card::link_of(&image(&ed)).unwrap().text, "unterwegs");
        let id = image(&ed).id;
        ed.edit_note_card(&id).unwrap();
        let edit = ed.cards.edit.take().unwrap();
        assert!(edit.conflict);
        assert!(ed.store_note_card(edit, true).is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "unterwegs");
        assert!(!card::link_of(&image(&ed)).unwrap().ahead);
    }

    #[test]
    fn a_renamed_note_of_the_library_is_found_again() {
        let dir = Folder::new("renamed");
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.path = Some(dir.0.join("heft.kritzel"));
        let path = dir.write("Alt.md", "eins");
        ed.import_note(picked(&path)).unwrap();
        std::fs::remove_file(&path).unwrap();
        dir.write("Neu.md", "zwei");
        let mut index = files::Index::default();
        index.rename("Alt.md", "Zwischen.md");
        index.rename("Zwischen.md", "Neu.md");
        dir.write(files::INDEX, &index.to_text().unwrap());
        refresh(&mut ed);
        let link = card::link_of(&image(&ed)).unwrap();
        assert_eq!(
            (link.text.as_str(), link.rel.as_deref()),
            ("zwei", Some("Neu.md"))
        );
    }

    /// Example notebook with cards next to `Beispiel Markdown.md`:
    /// `cargo test --lib note_card_example_notebook -- --ignored`, stored under `claude/beispiele/markdown/`.
    #[test]
    #[ignore = "writes claude/beispiele/markdown"]
    fn note_card_example_notebook() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/markdown")
            .canonicalize()
            .unwrap();
        let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-markdown-karten",
            "title": "Beispiel: Markdown im Heft",
            "folder": "",
            "pages": [{"id": "p1", "w": 1100, "h": 800, "tpl": "DOTS", "endless": true}]
        }))
        .unwrap();
        let notebook = dir.join("Beispiel Markdown im Heft.kritzel");
        let _ = std::fs::remove_file(&notebook);
        let mut ed = Editor::new(
            kritzel_core::archive::KritzelFile::new(meta),
            Some(notebook.clone()),
        );
        let text = |id: &str, text: &str, x: f64, y: f64, size: f64| -> Element {
            serde_json::from_value(serde_json::json!(
                {"t": "x", "id": id, "text": text, "x": x, "y": y, "size": size, "c": -14540254}
            ))
            .unwrap()
        };
        ed.elements_mut().extend([
            text("titel", "Markdown im Heft", 40.0, 30.0, 24.0),
            text(
                "hinweis",
                "Einfügen › Markdown. Karte auswählen und antippen, um den Text zu bearbeiten.",
                40.0,
                68.0,
                12.0,
            ),
            text("name-1", "Nur im Heft gespeichert", 40.0, 110.0, 13.0),
            text(
                "name-2",
                "Verknüpft mit Beispiel Markdown.md",
                400.0,
                110.0,
                13.0,
            ),
            text(
                "name-3",
                "Nur ein Abschnitt derselben Datei",
                760.0,
                110.0,
                13.0,
            ),
        ]);
        let source = std::fs::read_to_string(dir.join("Beispiel Markdown.md")).unwrap();
        let own = "## Merkzettel\n\n- [x] Skript lesen\n- [ ] Aufgabe 3 rechnen\n\n\
                   Der Text dieser Karte liegt **nur im Heft**.\n";
        // Only the relative place: an absolute path would name the machine.
        let linked = Some("Beispiel Markdown.md".to_string());
        for (i, (text, rel, section)) in [
            (own.to_string(), None, None),
            (source.clone(), linked.clone(), None),
            (source, linked, Some("Ablauf".to_string())),
        ]
        .into_iter()
        .enumerate()
        {
            let link = NoteLink {
                text,
                path: None,
                rel,
                section,
                w: card::WIDTHS[0],
                ahead: false,
            };
            ed.insert_note_card(&link, draw(&link).unwrap()).unwrap();
            let id = ed.sel[0].clone();
            for e in ed.elements_mut() {
                if let Element::Image(image) = e
                    && image.id == id
                {
                    (image.x, image.y) = (40.0 + 360.0 * i as f64, 136.0);
                }
            }
        }
        ed.sel.clear();
        ed.dirty = true;
        ed.save().unwrap();

        let bytes = std::fs::read(&notebook).unwrap();
        let again = kritzel_core::archive::KritzelFile::read(&bytes).unwrap();
        let links: Vec<NoteLink> = again.pages["p1"]
            .elements
            .iter()
            .filter_map(|e| match e {
                Element::Image(image) => card::link_of(image),
                _ => None,
            })
            .collect();
        assert_eq!(links.len(), 3);
        assert!(links.iter().all(|link| link.path.is_none()));
        assert!(
            read_source(&links[1], Some(&dir)).is_some(),
            "found by its relative place"
        );
        eprintln!("notebook: {}", notebook.display());
    }

    /// Visual check of the example notebook: `cargo test --lib note_card_example_snapshot -- --ignored`.
    #[test]
    #[ignore = "writes a picture, needs a wgpu adapter"]
    fn note_card_example_snapshot() {
        use crate::qa_render;
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/markdown/Beispiel Markdown im Heft.kritzel");
        let file = host::read_notebook(&path).unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut ed = Editor::new(file, Some(path));
        let mut output = None;
        for frame in 0..6 {
            ed.zoom = 1.0;
            ed.offset = egui::vec2(10.0, 10.0);
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1120.0, 720.0, frame), |ui| {
                ed.canvas(
                    ui,
                    &Theme::LIGHT,
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                    true,
                );
            }));
        }
        qa_render::save(
            &ctx,
            output.unwrap(),
            1120.0,
            720.0,
            "markdown-beispielheft",
        );
    }
}
