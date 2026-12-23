//! Android SplitPicker / SplitPane: shared tools, separate documents and histories.
use super::*;
use crate::host;
use crate::library::Entry;
use crate::theme::AppMenu;
use kritzel_core::settings::SplitView;
#[path = "editor_split_picker.rs"]
mod picker;
#[cfg(test)]
#[path = "editor_split_tests.rs"]
mod tests;

/// Writes a notebook's notes into the directly opened PDF (also from the save thread).
pub(super) fn write_into_pdf(pdf: &std::path::Path, file: &KritzelFile) -> Result<(), String> {
    let fail = |e: String| format!("In die PDF speichern fehlgeschlagen: {e}");
    let current = host::read_linked(pdf).map_err(fail)?;
    let fonts = crate::text_render::pdf_fonts();
    let bytes = kritzel_core::pdf_overlay::save_with(&current, file, Some(&fonts)).map_err(fail)?;
    if bytes != current {
        host::write_linked(pdf, &bytes).map_err(|e| {
            fail(format!(
                "{e}. Ist die PDF in einem anderen Programm geöffnet? Sonst über das Menü der PDF als Heft speichern."
            ))
        })?;
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Split {
    pub open: bool,
    pub editor: Option<Box<Editor>>,
    pub active: bool,
    /// Keep a PDF alongside when returning to the notebook that opened it.
    pdf: bool,
    docs: Vec<Entry>,
    last_tools: Option<Tools>,
    pdf_picker: Option<host::FilePicker>,
    picker: picker::Picker,
    /// File name for the next PDF taken over (the storage location names by title).
    import_name: Option<String>,
    /// Share of the left half in the width (0 = default 50 %), adjustable at the divider.
    ratio: f32,
    /// Right half hidden; notebook/PDF stay open, a tab at the edge brings them back.
    pub hidden: bool,
    /// Reading options (setting `splitView`), see [`Editor::set_split_view`].
    pub view: SplitView,
}

/// Height of the header bar above the right half (name, status, buttons).
const HEAD_H: f32 = 44.0;
/// Width of the tab at the right edge while the right half is hidden.
const TAB_W: f32 = 32.0;
/// Button of the header bar that opens the menu "Leseansicht".
const VIEW_BUTTON: usize = 6;
/// Divider width between the halves.
const GAP: f32 = 8.0;

impl Split {
    pub(crate) fn save(&mut self) -> Result<(), String> {
        if let Some(editor) = &mut self.editor {
            editor.save()?;
        }
        Ok(())
    }

    pub(crate) fn needs_save(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.dirty || editor.saving_in_background())
    }

    pub(crate) fn poll_save(&mut self, ctx: &egui::Context) -> Option<String> {
        let editor = self.editor.as_mut()?;
        let error = editor.poll_background_save();
        if error.is_none()
            && editor.dirty
            && let Err(error) = editor.save_in_background()
        {
            return Some(error);
        }
        if editor.saving_in_background() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        error
    }

    #[cfg(test)]
    pub(super) fn set_ratio(&mut self, ratio: f32) {
        self.ratio = ratio;
    }
}

/// New share of the left half when dragging the divider, between 20 % and 80 %.
pub(super) fn split_ratio(left: f32, width: f32, pointer_x: f32) -> f32 {
    if width <= 0.0 || !pointer_x.is_finite() {
        return 0.5;
    }
    ((pointer_x - left) / width).clamp(0.2, 0.8)
}

enum PdfBadgeAction {
    ToNotebook,
    Discard,
}

#[derive(Clone, Copy, PartialEq)]
struct Tools {
    tool: Tool,
    pen_color: u32,
    hl_color: u32,
    pen_w: f64,
    pen_dash: i64,
    hl_w: f64,
    text_size: f64,
    text_color: u32,
    shape_choice: ShapeChoice,
    shape_pen: &'static str,
    eraser_mode: EraserMode,
    eraser_radius: f64,
    marker_pdf_text: bool,
    marker_merge: bool,
}
impl Tools {
    fn read(ed: &Editor) -> Self {
        Self {
            tool: ed.tool,
            pen_color: ed.pen_color,
            hl_color: ed.hl_color,
            pen_w: ed.pen_w,
            pen_dash: ed.pen_dash,
            hl_w: ed.hl_w,
            text_size: ed.text_size,
            text_color: ed.text_color,
            shape_choice: ed.shape_choice,
            shape_pen: ed.shape_pen,
            eraser_mode: ed.eraser_mode,
            eraser_radius: ed.eraser_radius,
            marker_pdf_text: ed.marker_pdf_text,
            marker_merge: ed.marker_merge,
        }
    }
    fn apply(self, ed: &mut Editor) {
        if ed.tool != self.tool {
            ed.select_tool(self.tool);
        }
        let text_changed = ed.text_color != self.text_color || ed.text_size != self.text_size;
        ed.pen_color = self.pen_color;
        ed.hl_color = self.hl_color;
        ed.pen_w = self.pen_w;
        ed.pen_dash = self.pen_dash;
        ed.hl_w = self.hl_w;
        ed.text_size = self.text_size;
        ed.text_color = self.text_color;
        ed.shape_choice = self.shape_choice;
        ed.shape_pen = self.shape_pen;
        ed.eraser_mode = self.eraser_mode;
        ed.eraser_radius = self.eraser_radius;
        ed.marker_pdf_text = self.marker_pdf_text;
        ed.marker_merge = self.marker_merge;
        if text_changed {
            let size = self.text_size * ed.page_scale();
            if let Some(draft) = &mut ed.text_edit {
                draft.value.size = size;
                draft.value.c = self.text_color as i32 as i64;
            }
        }
    }
}
impl Editor {
    /// For visual checks: a directly opened PDF on the right with a given width, hidden on request.
    #[cfg(test)]
    pub(crate) fn open_split_for_test(
        &mut self,
        file: KritzelFile,
        pdf: PathBuf,
        hidden: bool,
        ratio: f32,
    ) {
        let mut right = Editor::new(file, None);
        right.pdf_direct = Some(pdf);
        self.split.pdf = true;
        self.split.open = true;
        self.split.editor = Some(Box::new(right));
        self.split.hidden = hidden;
        self.split.set_ratio(ratio);
    }

    pub(crate) fn take_alongside_pdf(&mut self) -> Option<Split> {
        if !self.split.pdf || self.split.editor.is_none() {
            return None;
        }
        let mut split = std::mem::take(&mut self.split);
        if let Some(editor) = &mut split.editor {
            editor.release_pen_hold();
        }
        split.active = false;
        split.last_tools = None;
        Some(split)
    }

    pub(crate) fn attach_alongside_pdf(&mut self, split: Split) {
        self.split = split;
        self.fit_pending = true;
    }

    /// How far the notebook starts right of `rect` (the canvas): 0 unless the document alongside is on the left.
    /// The floating bars of the classic view belong to the notebook and move along.
    pub(super) fn notebook_start(&self, rect: Rect) -> f32 {
        self.notebook_span(rect).left() - rect.left()
    }

    /// The part of `rect` (the canvas) that shows the notebook: all of it, or its half when a document or the
    /// picker is open alongside (the same split as `Split::ui`). The Goodnotes tool row is centered on it, so it
    /// does not reach over the header of the half alongside (user report 2026-12-15).
    pub(super) fn notebook_span(&self, rect: Rect) -> Rect {
        let split = &self.split;
        if !split.open {
            return rect;
        }
        let edge = if split.hidden && split.editor.is_some() {
            if split.view.on_left {
                rect.left() + TAB_W
            } else {
                rect.right() - TAB_W
            }
        } else {
            split.split_x(rect)
                + if split.view.on_left {
                    GAP / 2.0
                } else {
                    -GAP / 2.0
                }
        };
        if split.view.on_left {
            Rect::from_min_max(pos2(edge, rect.top()), rect.max)
        } else {
            Rect::from_min_max(rect.min, pos2(edge, rect.bottom()))
        }
    }

    /// Takes the reading options of the half alongside over from the settings.
    pub fn set_split_view(&mut self, view: SplitView) {
        if self.split.view.on_left != view.on_left && self.split.ratio > 0.0 {
            // `ratio` is the share of the left half: the document keeps its width when it changes sides.
            self.split.ratio = 1.0 - self.split.ratio;
        }
        self.split.view = view;
    }

    pub fn set_split_view_defaults(&mut self, view: SplitView) {
        if self.split.editor.is_none() {
            self.set_split_view(view);
        }
    }

    pub fn clear_split_scroll_override(&mut self) {
        self.split.view.scroll = None;
    }

    pub fn toggle_split(&mut self, docs: Vec<Entry>) -> Result<(), String> {
        if self.split.open && self.split.hidden {
            // Hidden: show again instead of closing.
            self.split.hidden = false;
            self.fit_pending = true;
            return Ok(());
        }
        if self.split.open {
            return self.close_split();
        }
        self.split.open = true;
        self.split.docs = docs;
        self.split.picker.docs_changed();
        self.split.picker.start_in(&self.file.meta.folder);
        self.split.picker.files = false;
        self.fit_pending = true;
        Ok(())
    }
    /// The home view shows cards (setting `libraryLayout`): the picker alongside then shows folders and cards too,
    /// with previews all the same size or in the page's proportions (`format`, setting `libraryPreview`). Runs every
    /// frame, only a copy.
    pub fn set_split_cards(&mut self, cards: bool, format: bool) {
        self.split.picker.cards = cards;
        self.split.picker.format = format;
    }
    /// The open picker waits for the library's folder colors (once per list of notebooks).
    pub fn split_wants_folder_colors(&self) -> bool {
        self.split.open && self.split.editor.is_none() && self.split.picker.wants_colors()
    }
    pub fn set_split_folder_colors(&mut self, colors: Vec<(String, Color32)>) {
        self.split.picker.set_colors(colors);
    }
    /// File name of the next PDF taken over as a notebook (`None`: by identifier).
    pub fn set_split_import_name(&mut self, name: Option<String>) {
        self.split.import_name = name;
    }
    /// Subject folder (start of the file view), its name and the Kritzel storage location inside it.
    pub fn split_places(&mut self, root: Option<PathBuf>, label: String, data: Option<PathBuf>) {
        self.split.picker.places(root, label, data);
    }
    /// Show the files of the subject folder on the right. An open right notebook is saved first.
    pub fn show_split_files(&mut self, docs: Vec<Entry>) -> Result<(), String> {
        if let Some(right) = &mut self.split.editor {
            right.save()?;
        }
        self.split.editor = None;
        self.split.pdf = false;
        self.split.active = false;
        self.split.last_tools = None;
        self.split.open = true;
        self.split.docs = docs;
        self.split.picker.docs_changed();
        self.split.picker.start_in(&self.file.meta.folder);
        self.split.picker.files = self.split.picker.has_files();
        self.fit_pending = true;
        Ok(())
    }
    /// Open a PDF directly on the right: no copy, notes go into the PDF itself on save.
    pub fn open_split_pdf_direct(&mut self, path: PathBuf, bytes: Vec<u8>) -> Result<(), String> {
        let tools = Tools::read(self);
        let read_only = self.pdf_read_only;
        let mut split = std::mem::take(&mut self.split);
        let result = split.open_pdf(tools, path, bytes, read_only);
        self.split = split;
        if result.is_ok() {
            self.fit_pending = true;
        }
        result
    }
    /// Save the PDF opened directly on the right, including notes, as a Kritzel notebook under `path`.
    pub fn split_pdf_to_notebook(&mut self, path: PathBuf) -> Result<(), String> {
        let Some(right) = self.split.editor.as_deref_mut() else {
            return Err("Rechts ist keine PDF geöffnet.".into());
        };
        right.pdf_direct = None;
        right.path = Some(path);
        right.dirty = true;
        right.save()
    }
    /// Title of the PDF opened directly on the right (for a file name in the storage location).
    pub fn split_pdf_title(&self) -> Option<String> {
        let right = self.split.editor.as_deref()?;
        right.pdf_direct.as_ref()?;
        Some(right.file.meta.title.clone())
    }
    /// Writes the notes into the directly opened PDF. Without notes it stays (again) like the original.
    pub(super) fn save_into_pdf(&mut self, pdf: &std::path::Path) -> Result<(), String> {
        write_into_pdf(pdf, &self.file)?;
        self.dirty = false;
        Ok(())
    }
    pub fn close_split(&mut self) -> Result<(), String> {
        if let Some(right) = &mut self.split.editor {
            right.save()?;
        }
        // The chosen width stays for the next opening.
        let ratio = self.split.ratio;
        self.split = Default::default();
        self.split.ratio = ratio;
        self.fit_pending = true;
        Ok(())
    }
    pub fn pick_split_pdf(&mut self, ctx: &egui::Context, directory: Option<PathBuf>) {
        if self.split.pdf_picker.is_none() {
            self.split.pdf_picker = Some(host::pick_file(
                ctx,
                "PDF daneben öffnen",
                ("PDF", &["pdf"]),
                directory,
            ));
        }
    }
    pub fn poll_split_pdf(&mut self) -> Option<Result<Option<host::PickedFile>, String>> {
        host::poll_file(&mut self.split.pdf_picker)
    }
    /// Create a PDF as a standalone notebook in the storage location and open it on the right.
    pub fn open_split_pdf(
        &mut self,
        data: &std::path::Path,
        picked: host::PickedFile,
    ) -> Result<(), String> {
        // An already open notebook on the right is saved and replaced; without an open column, it opens.
        if let Some(right) = &mut self.split.editor {
            right.save()?;
        }
        let title = std::path::Path::new(&picked.name)
            .file_stem()
            .and_then(|name| name.to_str())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or("PDF");
        let timestamp = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        self.next_id += 1;
        let id = format!("pdf-{timestamp:x}-{}", self.next_id);
        let name = self
            .split
            .import_name
            .take()
            .unwrap_or_else(|| format!("{id}.kritzel"));
        let path = data.join(name);
        let file = kritzel_core::assets::pdf_notebook(id, title.into(), now_ms(), picked.bytes)?;
        host::save_notebook(&file, &path)?;
        let tools = Tools::read(self);
        self.split.editor = None;
        self.split.open = true;
        self.split.install(file, Some(path), tools);
        self.split.pdf = true;
        self.split.active = true;
        self.fit_pending = true;
        Ok(())
    }
    /// A renamed notebook file stays open on the left or right.
    pub fn moved(&mut self, from: &std::path::Path, to: &std::path::Path) {
        if self.path.as_deref() == Some(from) {
            self.path = Some(to.to_path_buf());
        }
        if let Some(right) = self.split.editor.as_deref_mut() {
            right.moved(from, to);
        }
    }
    pub fn update_split_candidates(&mut self, docs: Vec<Entry>) {
        self.split.docs = docs;
        self.split.picker.docs_changed();
    }
    pub(super) fn active_mut(&mut self) -> &mut Editor {
        if self.split.active && self.split.editor.is_some() {
            self.split
                .editor
                .as_deref_mut()
                .expect("Rechtes Heft ist vorhanden")
        } else {
            self
        }
    }
    pub(super) fn active(&self) -> &Editor {
        if self.split.active {
            self.split.editor.as_deref().unwrap_or(self)
        } else {
            self
        }
    }
}
impl Split {
    fn load(&mut self, primary: &Editor, path: &std::path::Path) -> Result<(), String> {
        let file =
            crate::host::read_notebook(path).map_err(|e| format!("Öffnen fehlgeschlagen: {e}"))?;
        if file.meta.id == primary.file.meta.id {
            return Err("Dieses Heft ist bereits links geöffnet.".into());
        }
        if file.meta.pages.is_empty() {
            return Err("Das Heft hat keine Seiten.".into());
        }
        if let Some(right) = &mut self.editor {
            right.save()?;
        }
        self.install(file, Some(path.to_path_buf()), Tools::read(primary));
        Ok(())
    }
    fn install(&mut self, file: KritzelFile, path: Option<PathBuf>, tools: Tools) {
        let mut editor = Editor::new(file, path);
        tools.apply(&mut editor);
        self.editor = Some(Box::new(editor));
        self.pdf = false;
        self.last_tools = Some(tools);
        self.active = false;
        self.pdf_picker = None;
    }
    fn open_pdf(
        &mut self,
        tools: Tools,
        path: PathBuf,
        bytes: Vec<u8>,
        read_only: bool,
    ) -> Result<(), String> {
        if let Some(right) = &mut self.editor {
            right.save()?;
        }
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "PDF".into());
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = format!(
            "pdf-{:x}-{}",
            now_ms(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let file = kritzel_core::pdf_overlay::open(bytes, id, title, now_ms())
            .map_err(|e| format!("PDF konnte nicht geöffnet werden: {e}"))?;
        self.open = true;
        self.install(file, None, tools);
        self.pdf = true;
        if let Some(right) = &mut self.editor {
            right.pdf_direct = Some(path);
            right.set_read_only(read_only);
        }
        Ok(())
    }
    /// Header bar of the right half: name on the left (PDF with status and menu, otherwise notebook name), on the right
    /// undo, redo, switch, hide and close. Lies above the page, not on it.
    fn pane_header(
        ed: &mut Editor,
        ui: &mut Ui,
        head: Rect,
        view: &mut SplitView,
        th: &Theme,
        icons: &mut Icons,
    ) -> (Option<PdfBadgeAction>, Option<usize>) {
        let overlay = cfg!(target_os = "android");
        // The arrow points to the edge behind which the half disappears.
        let hide = if view.on_left { "r_chevl" } else { "r_chevr" };
        if overlay {
            // Android like the legacy Android app and like the study bar: semi-transparent surface, radius 24, icons
            // above the labels, at the top right on the notebook instead of its own header bar. No undo and redo:
            // those of the header bar act on the half written in last (`active_mut`).
            let items = [
                (
                    VIEW_BUTTON,
                    "r_more",
                    "Leseansicht: fortlaufend, Sperren, Seite",
                ),
                (2, "m_folderOpen", "Anderes Heft oder andere PDF wählen"),
                (3, hide, "Ausblenden (bleibt geöffnet)"),
                (4, "m_close", "Zweites Heft schliessen"),
            ];
            let mut pressed = None;
            egui::Area::new(ui.scope_id().with("split_pane_bar"))
                .order(egui::Order::Foreground)
                .pivot(Align2::RIGHT_TOP)
                .fixed_pos(pos2(head.right(), head.top()))
                .show(ui.ctx(), |ui| {
                    egui::Frame::new()
                        .fill(th.surface.gamma_multiply(0.62))
                        .stroke(Stroke::new(1.0, th.line))
                        .corner_radius(CornerRadius::same(24))
                        .inner_margin(egui::Margin::symmetric(4, 3))
                        .show(ui, |ui| {
                            // Small icon buttons (38) as before, only in the look of the study bar.
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.horizontal(|ui| {
                                for (i, icon, title) in items {
                                    let (r, _) =
                                        ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                                    let resp = Editor::icon_btn(
                                        ui,
                                        r.center(),
                                        icon,
                                        title,
                                        false,
                                        th,
                                        icons,
                                    );
                                    if i == VIEW_BUTTON {
                                        Self::view_menu(ed, &resp, view, th, icons);
                                    } else if resp.clicked() {
                                        pressed = Some(i);
                                    }
                                }
                            });
                        });
                });
            return (None, pressed);
        }
        let p = ui.painter().clone();
        p.rect_filled(head, 0.0, th.surface);
        p.line_segment(
            [head.left_bottom(), head.right_bottom()],
            Stroke::new(0.5, th.line2),
        );
        // Buttons on the right. No undo and redo (user wish 2026-12-15, they were there twice): those of the header bar
        // act on the half written in last (`active_mut`).
        let buttons = [
            (
                VIEW_BUTTON,
                "r_more",
                "Leseansicht: fortlaufend, Sperren, Seite",
            ),
            (2, "m_folderOpen", "Anderes Heft oder andere PDF wählen"),
            (3, hide, "Ausblenden (bleibt geöffnet)"),
            (4, "m_close", "Zweites Heft schliessen"),
        ];
        let mut pressed = None;
        let first = head.right() - 22.0 - (buttons.len() - 1) as f32 * 38.0;
        for (slot, (i, icon, title)) in buttons.into_iter().enumerate() {
            let resp = Editor::icon_btn(
                ui,
                pos2(first + slot as f32 * 38.0, head.center().y),
                icon,
                title,
                false,
                th,
                icons,
            );
            if i == VIEW_BUTTON {
                Self::view_menu(ed, &resp, view, th, icons);
            } else if resp.clicked() {
                pressed = Some(i);
            }
        }
        let pdf = ed.pdf_direct.clone();
        // Read-only for the PDF: pill on the left before the buttons (user request, 2026-11-09).
        let mut name_right = first - 30.0;
        if pdf.is_some() {
            let pill = Rect::from_min_max(
                pos2(first - 30.0 - 104.0, head.center().y - 14.0),
                pos2(first - 30.0, head.center().y + 14.0),
            );
            if pill.left() > head.left() + 160.0 {
                name_right = pill.left() - 6.0;
                let resp = ui
                    .interact(pill, ui.scope_id().with("pdf_read_only"), Sense::click())
                    .on_hover_text(crate::i18n::t(if ed.read_only {
                        "Schreibgeschützt: nur ansehen, Text markieren und Ausschnitte kopieren. Klicken zum Beschriften."
                    } else {
                        "Schreibschutz einschalten: der Stift verschiebt dann nur, Ausschnitt und Text markieren gehen weiter."
                    }));
                let on = ed.read_only;
                let fill = if on {
                    th.acc
                } else if resp.hovered() {
                    th.surface2
                } else {
                    th.surface
                };
                p.rect(
                    pill,
                    14.0,
                    fill,
                    Stroke::new(1.0, if on { th.acc } else { th.line2 }),
                    StrokeKind::Inside,
                );
                let ink = if on { th.onacc } else { th.ink };
                icons.paint(
                    &p,
                    pos2(pill.left() + 16.0, pill.center().y),
                    16.0,
                    "r_lock",
                    ink,
                );
                p.text(
                    pos2(pill.left() + 30.0, pill.center().y),
                    egui::Align2::LEFT_CENTER,
                    crate::i18n::t(if on { "Nur lesen" } else { "Bearbeiten" }),
                    font(12.5, W::Semi),
                    ink,
                );
                if resp.clicked() {
                    pressed = Some(5);
                }
            }
        }
        // Name on the left, up to the buttons
        let name_rect = Rect::from_min_max(
            head.min + vec2(8.0, 4.0),
            pos2(name_right.max(head.left() + 60.0), head.bottom() - 4.0),
        );
        let (name, status) = match &pdf {
            Some(path) => {
                let notes = ed.file.pages.values().any(|p| !p.elements.is_empty());
                (
                    path.file_name()
                        .map_or_else(|| "PDF".into(), |n| n.to_string_lossy().into_owned()),
                    Some(crate::i18n::t(if ed.read_only {
                        "Schreibgeschützt · ansehen, markieren, ausschneiden"
                    } else if ed.dirty {
                        "Notizen werden in diese PDF gespeichert"
                    } else if notes {
                        "Notizen sind in dieser PDF gespeichert"
                    } else {
                        "Nur ansehen · es wird nichts gespeichert"
                    })),
                )
            }
            None => (ed.file.meta.title.clone(), None),
        };
        let resp = ui.interact(name_rect, ui.scope_id().with("pane_name"), Sense::click());
        let resp = match &pdf {
            Some(path) => resp.on_hover_text(path.display().to_string()),
            None => resp,
        };
        if pdf.is_some() && resp.hovered() {
            p.rect_filled(name_rect, 10.0, th.surface2);
        }
        let (icon, tint) = if pdf.is_some() {
            ("m_file", Color32::from_rgb(0xE5, 0x48, 0x4D))
        } else {
            ("r_lib", th.muted)
        };
        icons.paint(
            &p,
            pos2(name_rect.left() + 16.0, name_rect.center().y),
            20.0,
            icon,
            tint,
        );
        let wrap = |text: &str, size: f32, weight: W, color: Color32| {
            let mut job =
                egui::text::LayoutJob::simple_singleline(text.into(), font(size, weight), color);
            job.wrap = egui::text::TextWrapping {
                max_width: (name_rect.width() - 52.0).max(10.0),
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            ui.painter().layout_job(job)
        };
        let text_x = name_rect.left() + 34.0;
        match status {
            Some(status) => {
                let title = wrap(&name, 13.0, W::Semi, th.ink);
                p.galley(pos2(text_x, name_rect.top() + 2.0), title, th.ink);
                let sub = wrap(
                    status,
                    11.0,
                    W::Regular,
                    if ed.dirty { th.acc } else { th.muted },
                );
                p.galley(pos2(text_x, name_rect.top() + 19.0), sub, th.muted);
                icons.paint(
                    &p,
                    pos2(name_rect.right() - 14.0, name_rect.center().y),
                    20.0,
                    "a_arrowDropDown",
                    th.muted,
                );
            }
            None => {
                let title = wrap(&name, 14.0, W::Semi, th.ink);
                let y = name_rect.center().y - title.size().y / 2.0;
                p.galley(pos2(text_x, y), title, th.ink);
            }
        }
        let mut act = None;
        if pdf.is_some() {
            egui::Popup::menu(&resp).app_menu().show(|ui| {
                if ui
                    .button(crate::i18n::t("Als Kritzel-Heft in der Ablage speichern"))
                    .on_hover_text(crate::i18n::t(
                        "Kopie mit allen Notizen; die PDF bleibt unverändert, wo sie ist.",
                    ))
                    .clicked()
                {
                    act = Some(PdfBadgeAction::ToNotebook);
                }
                if ui
                    .add_enabled(
                        ed.dirty,
                        egui::Button::new(crate::i18n::t("Ungespeicherte Notizen verwerfen")),
                    )
                    .clicked()
                {
                    act = Some(PdfBadgeAction::Discard);
                }
            });
        }
        (act, pressed)
    }

    /// Menu "Leseansicht": how the document alongside is read (GitHub issue 2).
    fn view_menu(
        ed: &Editor,
        button: &egui::Response,
        view: &mut SplitView,
        th: &Theme,
        icons: &mut Icons,
    ) {
        egui::Popup::menu(button)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui: &mut Ui| {
                // As wide as the longest row with its switch, so all switches line up.
                let width = super::pointer::toggle_menu_width(
                    ui,
                    [
                        "Seiten fortlaufend scrollen",
                        "Zoom sperren",
                        "Nur senkrecht verschieben",
                        "Links anzeigen",
                        "Dunkel anzeigen",
                    ],
                );
                ui.set_width(width);
                super::pointer::menu_caption(ui, th, "Leseansicht");
                let mut toggle = |ui: &mut Ui, icon, label, on| {
                    super::pointer::menu_toggle(ui, icons, th, icon, label, on).clicked()
                };
                let scroll = view.scroll.unwrap_or(ed.scroll_pages);
                if toggle(ui, "r_scroll", "Seiten fortlaufend scrollen", scroll) {
                    view.scroll = Some(!scroll);
                }
                if toggle(ui, "r_lock", "Zoom sperren", view.lock_zoom) {
                    view.lock_zoom = !view.lock_zoom;
                }
                if toggle(
                    ui,
                    "r_down",
                    "Nur senkrecht verschieben",
                    view.lock_sideways,
                ) {
                    view.lock_sideways = !view.lock_sideways;
                }
                if toggle(ui, "r_split", "Links anzeigen", view.on_left) {
                    view.on_left = !view.on_left;
                }
                if toggle(ui, "r_moon", "Dunkel anzeigen", view.dark) {
                    view.dark = !view.dark;
                }
            });
    }

    /// Tab at the right edge while the right half is hidden. Returns `true` when it is shown again.
    fn show_tab(&self, ui: &mut Ui, tab: Rect, th: &Theme, icons: &mut Icons) -> bool {
        let resp = ui
            .interact(tab, ui.scope_id().with("split_show"), Sense::click())
            .on_hover_text(crate::i18n::t("Zweites Heft einblenden"));
        let p = ui.painter();
        p.rect_filled(
            tab,
            0.0,
            if resp.hovered() {
                th.surface2
            } else {
                th.surface
            },
        );
        p.line_segment(
            if self.view.on_left {
                [tab.right_top(), tab.right_bottom()]
            } else {
                [tab.left_top(), tab.left_bottom()]
            },
            Stroke::new(0.5, th.line2),
        );
        icons.paint(
            p,
            pos2(tab.center().x, tab.top() + 24.0),
            20.0,
            if self.view.on_left {
                "r_chevr"
            } else {
                "r_chevl"
            },
            th.ink,
        );
        let pdf = self
            .editor
            .as_ref()
            .is_some_and(|ed| ed.pdf_direct.is_some());
        icons.paint(
            p,
            pos2(tab.center().x, tab.top() + 56.0),
            18.0,
            if pdf { "m_file" } else { "r_lib" },
            if pdf {
                Color32::from_rgb(0xE5, 0x48, 0x4D)
            } else {
                th.muted
            },
        );
        resp.clicked()
    }

    /// Divider between the halves: dragging changes the widths. Returns `true` when the width has finished
    /// changing (released or double-click); then both pages are refitted.
    fn divider(&mut self, ui: &mut Ui, rect: Rect, gap: Rect, th: &Theme) -> bool {
        let resp = ui
            .interact(
                gap.expand2(vec2(3.0, 0.0)),
                ui.scope_id().with("split_divider"),
                Sense::drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            self.ratio = split_ratio(rect.left(), rect.width(), pos.x);
        }
        let done = resp.drag_stopped() || resp.double_clicked();
        if resp.double_clicked() {
            self.ratio = 0.5;
        }
        let p = ui.painter();
        p.rect_filled(gap, 0.0, th.bg);
        let active = resp.hovered() || resp.dragged();
        let grip = Rect::from_center_size(gap.center(), vec2(4.0, 44.0));
        p.rect_filled(grip, 2.0, if active { th.acc } else { th.line2 });
        done
    }

    /// Share of the left half.
    fn share(&self) -> f32 {
        if self.ratio > 0.0 { self.ratio } else { 0.5 }
    }

    fn split_x(&self, rect: Rect) -> f32 {
        (rect.left() + rect.width() * self.share()).round()
    }

    pub fn ui(
        &mut self,
        primary: &mut Editor,
        ui: &mut Ui,
        rect: Rect,
        th: &Theme,
        icons: &mut Icons,
        pen: &PenFrame,
        eraser: bool,
        allow: bool,
    ) -> Result<Option<EdAction>, String> {
        if !self.open {
            primary.canvas_ui(ui, rect, th, icons, pen, eraser, allow);
            return Ok(None);
        }
        if self.hidden && self.editor.is_some() {
            let (main, tab) = if self.view.on_left {
                let edge = rect.left() + TAB_W;
                (
                    Rect::from_min_max(pos2(edge, rect.top()), rect.max),
                    Rect::from_min_max(rect.min, pos2(edge, rect.bottom())),
                )
            } else {
                let edge = rect.right() - TAB_W;
                (
                    Rect::from_min_max(rect.min, pos2(edge, rect.bottom())),
                    Rect::from_min_max(pos2(edge, rect.top()), rect.max),
                )
            };
            self.active = false;
            primary.canvas_ui(ui, main, th, icons, pen, eraser, allow);
            if self.show_tab(ui, tab, th, icons) {
                self.hidden = false;
                primary.fit_pending = true;
            }
            return Ok(None);
        }
        let share = self.share();
        let split_x = self.split_x(rect);
        let gap = Rect::from_min_max(
            pos2(split_x - GAP / 2.0, rect.top()),
            pos2(split_x + GAP / 2.0, rect.bottom()),
        );
        // `main` is the notebook with its tools, `pane` the document alongside (right, or left by choice).
        let mut main = Rect::from_min_max(rect.min, gap.left_bottom());
        let mut pane = Rect::from_min_max(gap.right_top(), rect.max);
        if self.view.on_left {
            std::mem::swap(&mut main, &mut pane);
        }
        if self.divider(ui, rect, gap, th) {
            // Refit the notebook. Preserve the document's reading position if a lock is active.
            primary.fit_pending = true;
            if let Some(ed) = &mut self.editor
                && !self.view.lock_sideways
                && !self.view.lock_zoom
            {
                ed.fit_pending = true;
            }
        }
        let head = if cfg!(target_os = "android") {
            // Small bar at the top right on the notebook (here only to intercept stroke starts).
            Rect::from_min_size(
                pos2(pane.right() - 6.0 - 244.0, pane.top() + 6.0),
                vec2(244.0, 46.0),
            )
        } else {
            Rect::from_min_max(pane.min, pos2(pane.right(), pane.top() + HEAD_H))
        };
        let right = if self.editor.is_some() && !cfg!(target_os = "android") {
            Rect::from_min_max(pos2(pane.left(), head.bottom()), pane.max)
        } else {
            pane
        };
        for sample in &pen.samples {
            if sample.phase == Phase::Down && allow {
                if pane.contains(sample.pos) && self.editor.is_some() {
                    primary.finish_text();
                    self.active = true;
                } else if main.contains(sample.pos) {
                    if let Some(ed) = &mut self.editor {
                        ed.finish_text();
                    }
                    self.active = false;
                }
            }
        }
        let tools = Tools::read(primary);
        if self.last_tools != Some(tools) {
            if let Some(ed) = &mut self.editor {
                tools.apply(ed);
            }
            self.last_tools = Some(tools);
        }
        primary.canvas_ui(ui, main, th, icons, pen, eraser, allow);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("split_right").max_rect(pane));
        child.set_clip_rect(pane);
        if let Some(ed) = &mut self.editor {
            ed.overlay_top = if cfg!(target_os = "android") {
                56.0
            } else {
                0.0
            };
            ed.smoothing = primary.smoothing;
            ed.stylus_only = primary.stylus_only;
            ed.finger_undo = primary.finger_undo;
            ed.finger_clipboard = primary.finger_clipboard;
            ed.scroll_pages = self.view.scroll.unwrap_or(primary.scroll_pages);
            ed.lock_zoom = self.view.lock_zoom;
            ed.lock_sideways = self.view.lock_sideways;
            ed.night = self.view.dark;
            ed.endless_canvas_mode = primary.endless_canvas_mode;
            ed.shape_recognition = primary.shape_recognition;
            ed.shape_sketch = primary.shape_sketch;
            if ed.shape_colors != primary.shape_colors {
                ed.shape_colors.clone_from(&primary.shape_colors);
            }
            ed.scribble_erase = primary.scribble_erase;
            ed.scribble_erase_turns = primary.scribble_erase_turns;
            ed.math_mode = primary.math_mode;
            ed.templates = primary.templates.clone();
            ed.templates_src.clone_from(&primary.templates_src);
            ed.schematic_mode = primary.schematic_mode;
            ed.study_preferences(primary.study.color, primary.study.style);
            ed.comment_preferences(primary.show_comments, primary.comment_color);
            ed.input_blocked = primary.input_blocked
                || primary
                    .block_gallery
                    .as_ref()
                    .is_some_and(super::blocks_ui::BlockGallery::has_dialog);
            ed.eraser_speed_grow = primary.eraser_speed_grow;
            ed.eraser_erases_text = primary.eraser_erases_text;
            ed.snap_enabled = primary.snap_enabled;
            ed.snap_radius = primary.snap_radius;
            ed.snap_grid = primary.snap_grid;
            ed.snap_line_grid = primary.snap_line_grid;
            ed.snap_angle = primary.snap_angle;
            ed.snap_objects = primary.snap_objects;
            ed.snap_resize = primary.snap_resize;
            ed.snap_guides = primary.snap_guides;
            ed.hold_delay = primary.hold_delay;
            ed.pen_wheel = primary.pen_wheel;
            ed.pen_wheel_delay = primary.pen_wheel_delay;
            ed.double_tip = primary.double_tip;
            ed.hover_marker = primary.hover_marker;
            ed.hover_dot = primary.hover_dot;
            ed.hover_style = primary.hover_style;
            ed.hover_opacity = primary.hover_opacity;
            ed.hold_animation = primary.hold_animation;
            ed.text_font = primary.text_font;
            ed.triple_tip = primary.triple_tip;
            ed.tap_action.clone_from(&primary.tap_action);
            ed.clip_stays = primary.clip_stays;
            ed.palette.clone_from(&primary.palette);
            ed.text_palette.clone_from(&primary.text_palette);
            ed.tape_palette.clone_from(&primary.tape_palette);
            ed.tape_palette_index = primary.tape_palette_index;
            ed.comment_palette.clone_from(&primary.comment_palette);
            ed.palette_choices.clone_from(&primary.palette_choices);
            // The header bar lies above the page: no stroke starts there.
            let filtered = PenFrame {
                samples: pen
                    .samples
                    .iter()
                    .copied()
                    .filter(|s| s.phase != Phase::Down || !head.contains(s.pos))
                    .collect(),
                near: pen.near,
            };
            let day = crate::ink::set_night(ed.night);
            ed.canvas_ui(&mut child, right, th, icons, &filtered, eraser, allow);
            crate::ink::set_night(day);
            // A tape palette chosen in this pane's tape bar is stored by the main editor (`store_preferences`).
            if let Some(index) = ed.pending_tape_palette.take() {
                primary.choose_tape_palette(index);
            }
            let mut view = self.view;
            // On the tablet the header is a foreground area. A full settings page or another
            // app-level overlay must cover it and receive its taps.
            let (badge_action, pressed) = if primary.input_blocked {
                (None, None)
            } else {
                Self::pane_header(ed, &mut child, head, &mut view, th, icons)
            };
            if view != self.view {
                if view.on_left != self.view.on_left {
                    self.ratio = 1.0 - share;
                    primary.fit_pending = true;
                    ed.fit_pending = true;
                }
                self.view = view;
                return Ok(Some(EdAction::SplitView(view)));
            }
            let mut change = false;
            let mut close = false;
            match pressed {
                Some(2) => change = true,
                Some(3) => {
                    self.hidden = true;
                    self.active = false;
                    primary.fit_pending = true;
                }
                Some(5) => {
                    let on = !ed.read_only;
                    ed.set_read_only(on);
                    primary.pending_toast = Some(if on {
                        "PDF schreibgeschützt: Stift verschiebt, Ausschnitt und Text markieren gehen weiter."
                            .into()
                    } else {
                        "Auf der PDF kann wieder geschrieben werden.".into()
                    });
                }
                Some(_) => close = true,
                None => {}
            }
            match badge_action {
                Some(PdfBadgeAction::ToNotebook) => return Ok(Some(EdAction::SplitPdfToNotebook)),
                Some(PdfBadgeAction::Discard) => {
                    if let Some(path) = ed.pdf_direct.clone() {
                        ed.dirty = false;
                        let read_only = ed.read_only;
                        let bytes = host::read_linked(&path)?;
                        self.open_pdf(Tools::read(primary), path, bytes, read_only)?;
                        return Ok(None);
                    }
                }
                None => {}
            }
            if change || close {
                ed.save()?;
                self.editor = None;
                self.active = false;
                self.last_tools = None;
                if close {
                    self.open = false;
                    self.hidden = false;
                    primary.fit_pending = true;
                }
            }
        } else {
            let busy = self.pdf_picker.is_some();
            match self
                .picker
                .ui(&mut child, right, &self.docs, th, icons, busy)
            {
                Some(picker::Pick::Close) => {
                    self.open = false;
                    self.pdf_picker = None;
                    primary.fit_pending = true;
                    return Ok(None);
                }
                Some(picker::Pick::Notebook(path)) => self.load(primary, &path)?,
                Some(picker::Pick::Pdf(path)) => {
                    let bytes = host::read_linked(&path)?;
                    self.open_pdf(Tools::read(primary), path, bytes, primary.pdf_read_only)?;
                    primary.fit_pending = true;
                }
                Some(picker::Pick::Import(path)) => {
                    return Ok(Some(EdAction::SplitPdfImport(path)));
                }
                Some(picker::Pick::Browse) => return Ok(Some(EdAction::SplitBrowse)),
                None => {}
            }
        }
        if self.editor.is_some() {
            // Like the legacy Android app's `FocusFrame`: 3 dp, corners 6.
            let active = if self.active { pane } else { main };
            ui.painter().rect_stroke(
                active,
                CornerRadius::same(6),
                Stroke::new(3.0, th.acc),
                StrokeKind::Inside,
            );
        }
        Ok(None)
    }
}
