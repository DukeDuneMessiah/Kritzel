use super::*;
use kritzel_core::{
    pen_presets::{self, Preset},
    settings::Settings,
};
impl Editor {
    /// Take the page sidebar choice from the settings when it changed there (another tab, the settings file).
    pub fn sync_page_bar(&mut self, on: bool) {
        if self.pages_synced != Some(on) {
            self.show_pages = on;
            self.pages_synced = Some(on);
        }
    }

    pub fn restore_preferences(&mut self, s: &Settings) {
        self.show_favs = s.show_favorites;
        self.fav_side = s.favorites_side;
        self.sync_page_bar(s.show_page_bar);
        let pen = pen_presets::pen_kind(&s.last_pen).unwrap_or("BALLPOINT");
        self.select_tool(Tool::Pen(pen));
        self.pen_color = s.last_ink_color() as u32;
        if s.last_width.is_finite() && s.last_width > 0. {
            self.pen_w = s.last_width;
        }
        self.pen_dash = if (0..=3).contains(&s.last_dash) {
            s.last_dash
        } else {
            0
        };
        self.choose_eraser_mode(s.eraser_mode());
        self.marker_pdf_text = s.marker_pdf_text;
        self.marker_merge = s.marker_merge;
        self.text_size = if s.text_size.is_finite() && s.text_size > 0.0 {
            s.text_size
        } else {
            16.0
        };
        self.text_color = s.text_color as u32;
        self.text_bold = s.text_bold;
        self.text_italic = s.text_italic;
        self.text_underline = s.text_underline;
        self.text_strike = s.text_strike;
        self.text_align = match s.text_align.as_str() {
            "center" => kritzel_core::text::format::Align::Center,
            "right" => kritzel_core::text::format::Align::Right,
            _ => kritzel_core::text::format::Align::Left,
        };
        self.tool_bar = s.tool_bar.clone();
        self.tool_bar.sanitize();
        self.goodnotes = (s.goodnotes_style || s.goodnotes_view) && !s.one_note_layout;
        if self.goodnotes {
            self.apply_tool_bar();
            self.sync_eraser_from_bar();
            self.tool_bar_changed = false;
        }
        if s.eraser_radius.is_finite() && s.eraser_radius > 0. {
            self.eraser_radius = s.eraser_radius;
            self.remember_eraser_size();
        }
        self.sync_favorites(s);
    }
    pub fn sync_favorites(&mut self, s: &Settings) {
        self.fav_hint_seen |= s.fav_hint_seen;
        // Rebuild only on changes (runs every frame).
        if self.palette_index != s.palette_index
            || self.hl_palette_index != s.effective_marker_palette()
            || self.text_palette_index != s.effective_text_palette()
            || self.tape_palette_index != s.effective_tape_palette()
            || self.comment_palette_index != s.effective_comment_palette()
            || self.custom_palette != s.custom_colors
            || self.palette_source != s.custom_palettes
        {
            self.palette = s.palette_colors();
            self.palette_index = s.palette_index;
            self.hl_palette = s.marker_palette_colors();
            self.hl_palette_index = s.effective_marker_palette();
            self.text_palette = s.text_palette_colors();
            self.text_palette_index = s.effective_text_palette();
            self.tape_palette = s.tape_palette_colors();
            self.tape_palette_index = s.effective_tape_palette();
            self.comment_palette = s.comment_palette_colors();
            self.comment_palette_index = s.effective_comment_palette();
            self.custom_palette.clone_from(&s.custom_colors);
            self.palette_source.clone_from(&s.custom_palettes);
            self.palette_choices = crate::color_picker::palette_choices(s);
        }
        // Cheap comparison per frame (number and source text); reading only happens on a change.
        if self.presets_changed
            || s.preset_set == self.preset_set as i32 && s.preset_json() == self.preset_source
        {
            return;
        }
        let index = s.preset_set_index();
        self.preset_set = index;
        self.preset_source = s.preset_json().into();
        self.set_count = s.pen_set_count();
        self.set_summaries = s.pen_set_summaries().unwrap_or_default();
        let loaded = s.favorite_set(index);
        self.presets_damaged = loaded.is_err();
        match loaded {
            Ok(presets) => self.presets = presets,
            Err(error) => {
                self.presets.clear();
                self.pending_toast = Some(error);
            }
        }
    }
    pub fn apply_settings_options(&mut self, before: &Settings, after: &Settings) {
        if before.double_tip_toggle != after.double_tip_toggle
            || before.triple_tip_next_pen != after.triple_tip_next_pen
            || before.tap_action != after.tap_action
        {
            self.finish_pending_dot();
            self.tip_gestures.cancel();
        }
        self.double_tip = after.double_tip_toggle;
        self.hover_marker = after.hover_marker;
        self.hover_dot = after.hover_dot;
        self.hover_style = HoverStyle::from_setting(&after.hover_style);
        self.hold_animation = after.hold_animation;
        if before.ink_style != after.ink_style || before.ink_end_dot != after.ink_end_dot {
            kritzel_core::ink_style::set_level(kritzel_core::ink_style::StyleLevel::from_setting(
                &after.ink_style,
            ));
            kritzel_core::ink_style::set_end_dot(after.ink_end_dot);
            // Re-lay out finished strokes so they show the new level.
            self.invalidate_shapes();
        }
        self.triple_tip = after.triple_tip_next_pen;
        self.tap_action.clone_from(&after.tap_action);
        if before.goodnotes_view != after.goodnotes_view {
            self.tool_bar = after.tool_bar.clone();
            self.tool_bar.sanitize();
            self.goodnotes =
                (after.goodnotes_view || after.goodnotes_style) && !after.one_note_layout;
            if self.goodnotes {
                self.apply_tool_bar();
            }
            self.tool_bar_changed = false;
        }
        if before.eraser_radius != after.eraser_radius {
            self.eraser_radius = after.eraser_radius;
            self.remember_eraser_size();
        }
        if before.eraser_mode() != after.eraser_mode() {
            self.choose_eraser_mode(after.eraser_mode());
        }
        // Text defaults from the settings page ("Neue Textfelder"): into the editor, otherwise `store_preferences`
        // writes the editor's old size and color straight back (user report 2026-12-01: size and color not clickable).
        if before.text_size != after.text_size
            && after.text_size.is_finite()
            && after.text_size > 0.0
        {
            self.text_size = after.text_size;
        }
        if before.text_color != after.text_color {
            self.text_color = after.text_color as u32;
        }
        if before.text_bold != after.text_bold
            || before.text_italic != after.text_italic
            || before.text_underline != after.text_underline
            || before.text_strike != after.text_strike
            || before.text_align != after.text_align
        {
            self.text_bold = after.text_bold;
            self.text_italic = after.text_italic;
            self.text_underline = after.text_underline;
            self.text_strike = after.text_strike;
            self.text_align = match after.text_align.as_str() {
                "center" => kritzel_core::text::format::Align::Center,
                "right" => kritzel_core::text::format::Align::Right,
                _ => kritzel_core::text::format::Align::Left,
            };
        }
        self.sync_favorites(after);
        if let Some(right) = &mut self.split.editor {
            right.apply_settings_options(before, after);
        }
    }
    /// Choose the pens' palette in the pen menu, the ribbon or the tool row: show immediately, into the settings on the
    /// next save. A marker without its own palette follows.
    pub(super) fn choose_palette(&mut self, index: i32) {
        if let Some((_, _, colors)) = self.palette_choices.iter().find(|(i, ..)| *i == index) {
            self.palette.clone_from(colors);
        }
        self.palette_index = index;
        self.pending_palette = Some(index);
        if self.hl_palette_index.is_none() {
            self.hl_palette.clone_from(&self.palette);
        }
        if self.text_palette_index.is_none() {
            self.text_palette.clone_from(&self.palette);
        }
        if self.tape_palette_index.is_none() {
            self.tape_palette.clone_from(&self.palette);
        }
    }

    /// Choose the tape's palette in the tape bar (user wish 2026-12-11); `None`: the pens' palette. The chosen tape
    /// color stays; the bar marks it again once the palette holds it.
    pub(super) fn choose_tape_palette(&mut self, index: Option<i32>) {
        let colors = index.and_then(|index| {
            self.palette_choices
                .iter()
                .find(|(i, ..)| *i == index)
                .map(|(.., colors)| colors.clone())
        });
        self.tape_palette = colors.unwrap_or_else(|| self.palette.clone());
        self.tape_palette_index = index;
        self.pending_tape_palette = Some(index);
    }

    /// Choose the marker's palette (user wish 2026-12-10); `None`: the pens' palette.
    pub(super) fn choose_marker_palette(&mut self, index: Option<i32>) {
        let colors = index.and_then(|index| {
            self.palette_choices
                .iter()
                .find(|(i, ..)| *i == index)
                .map(|(.., colors)| colors.clone())
        });
        self.hl_palette = colors.unwrap_or_else(|| self.palette.clone());
        self.hl_palette_index = index;
        self.pending_hl_palette = Some(index);
    }

    /// Palette of the pens or of the marker, for the tool row, the pen menu and the ribbon.
    pub(super) fn tool_palette(&self, marker: bool) -> &[u32] {
        if marker {
            &self.hl_palette
        } else {
            &self.palette
        }
    }

    /// Chosen palette number of the pens or of the marker (`None`: the marker follows the pens).
    pub(super) fn tool_palette_index(&self, marker: bool) -> Option<i32> {
        if marker {
            self.hl_palette_index
        } else {
            Some(self.palette_index)
        }
    }

    /// Palette choice for the pens (`Some`) or the marker (`None` = like the pens).
    pub(super) fn choose_tool_palette(&mut self, marker: bool, index: Option<i32>) {
        match (marker, index) {
            (true, index) => self.choose_marker_palette(index),
            (false, Some(index)) => self.choose_palette(index),
            (false, None) => {}
        }
    }

    /// Mixed color like the legacy Android app ("+" next to the colors): into the chosen custom palette (otherwise the
    /// first; for the marker its own palette) and directly as the pen's color.
    pub(super) fn add_mixed_color(&mut self, color: u32) {
        let color = color | 0xFF00_0000;
        self.pending_custom_color = Some((color, self.hl()));
        if self.hl() {
            self.hl_color = color;
        } else {
            self.pen_color = color;
        }
    }

    pub fn store_preferences(&mut self, s: &mut Settings) -> Result<bool, String> {
        let mut changed = false;
        // Palette choice and mixed colors from the pen menu or the ribbon.
        if let Some(index) = self.pending_palette.take() {
            changed |= s.palette_index != index;
            s.palette_index = index;
        }
        if let Some(index) = self.pending_hl_palette.take() {
            changed |= s.effective_marker_palette() != index;
            s.marker_palette_index = index;
            // Choosing an own palette in the marker row switches "Verschiedene Paletten" on.
            if index.is_some() {
                s.separate_palettes_on = Some(true);
            }
        }
        if let Some(index) = self.pending_tape_palette.take() {
            changed |= s.effective_tape_palette() != index;
            s.tape_palette_index = index;
            // Like the marker: choosing an own palette for the tape switches "Verschiedene Paletten" on.
            if index.is_some() {
                s.separate_palettes_on = Some(true);
            }
        }
        if let Some((color, marker)) = self.pending_custom_color.take() {
            if marker {
                s.add_marker_custom_color(color);
            } else {
                s.add_custom_color(color);
            }
            changed = true;
        }
        // Former own colors of the tool row become a custom palette (once; nothing to do afterwards).
        changed |= s.migrate_extra_colors();
        changed |= s.fav_hint_seen != self.fav_hint_seen;
        changed |= s.marker_pdf_text != self.marker_pdf_text;
        s.marker_pdf_text = self.marker_pdf_text;
        changed |= s.marker_merge != self.marker_merge;
        s.marker_merge = self.marker_merge;
        if std::mem::take(&mut self.tool_bar_changed) && s.tool_bar != self.tool_bar {
            s.tool_bar = self.tool_bar.clone();
            changed = true;
        }
        // Text defaults (tool row of the text tool; size and color also from the classic text pill).
        let text_color = self.text_color as i32 as i64;
        if s.text_size != self.text_size || s.text_color != text_color {
            s.text_size = self.text_size;
            s.text_color = text_color;
            changed = true;
        }
        // Look of new shapes, chosen in the shape menu.
        if std::mem::take(&mut self.shape_sketch_changed) {
            s.shape_sketch = self.shape_sketch;
            changed = true;
        }
        if std::mem::take(&mut self.text_prefs_changed) {
            s.text_bold = self.text_bold;
            s.text_italic = self.text_italic;
            s.text_underline = self.text_underline;
            s.text_strike = self.text_strike;
            s.text_align = match self.text_align {
                kritzel_core::text::format::Align::Center => "center",
                kritzel_core::text::format::Align::Right => "right",
                kritzel_core::text::format::Align::Left => "left",
            }
            .into();
            s.text_font = self
                .text_font
                .map_or_else(|| s.text_font.clone(), |f| f.key().to_owned());
            changed = true;
        }
        // Page sidebar: whichever button toggled it, the choice is kept for all tabs.
        if self.pages_synced != Some(self.show_pages) {
            s.show_page_bar = self.show_pages;
            self.pages_synced = Some(self.show_pages);
            changed = true;
        }
        // Favorites column on or off (user report 2026-12-01: it came back on every tab and after menus).
        if std::mem::take(&mut self.favs_changed) {
            s.show_favorites = self.show_favs;
            s.favorites_side = self.fav_side;
            changed = true;
        }
        // Lasso row: rectangle, filter and mode.
        if std::mem::take(&mut self.lasso_prefs_changed) {
            let f = self.select_filter;
            s.lasso_rect = self.lasso_rect;
            s.select_handwriting = f.handwriting;
            s.select_marker = f.marker;
            s.select_shapes = f.shapes;
            s.select_text = f.text;
            s.select_images = f.images;
            s.select_other = f.other;
            s.select_tape = self.select_tape;
            s.lasso_mode = self.lasso_mode.key().into();
            s.laser_line = self.laser_line;
            s.laser_color = self.laser_color;
            changed = true;
        }
        // Eraser menu of the tool row: filter and auto-deselect.
        if std::mem::take(&mut self.eraser_prefs_changed) {
            let f = self.erase_filter;
            s.eraser_erases_pens = f.pens;
            s.eraser_erases_pencil = f.pencil;
            s.eraser_erases_marker = f.marker;
            s.eraser_erases_text = f.text;
            s.eraser_erases_tape = self.eraser_erases_tape;
            s.eraser_auto_deselect = self.eraser_auto_deselect;
            changed = true;
        }
        s.fav_hint_seen = self.fav_hint_seen;
        changed |= s.last_color != self.pen_color as i32
            || s.last_width != self.pen_w
            || s.last_dash != self.pen_dash
            || s.eraser_radius != self.eraser_radius
            || s.preset_set != self.preset_set as i32;
        if s.eraser_mode() != self.eraser_mode {
            s.set_eraser_mode(self.eraser_mode);
            changed = true;
        }
        let (cover_color, cover_style, comment_color, show_comments) = {
            let active = self.active();
            (
                active.study.color,
                active.study.style,
                active.comment_color,
                active.show_comments,
            )
        };
        changed |= s.last_cover_color != cover_color || s.cover_style != cover_style;
        changed |= s.comment_color != comment_color || s.show_comments != show_comments;
        s.last_cover_color = cover_color;
        s.cover_style = cover_style;
        s.comment_color = comment_color;
        s.show_comments = show_comments;
        if let Tool::Pen(pen) = self.tool
            && s.last_pen != pen
        {
            s.last_pen.clear();
            s.last_pen.push_str(pen);
            changed = true;
        }
        s.last_color = self.pen_color as i32;
        s.last_width = self.pen_w;
        s.last_dash = self.pen_dash;
        s.eraser_radius = self.eraser_radius;
        s.preset_set = self.preset_set as i32;
        if self.presets_changed {
            s.set_favorite_set(self.preset_set, &self.presets)?;
            self.preset_source = s.preset_json().into();
            self.presets_changed = false;
            changed = true;
        }
        // Command from the sets menu, after the pens of the active set have been saved.
        if let Some(command) = self.pending_set_command.take() {
            match s.pen_set_command(command) {
                Ok(done) => {
                    changed |= done;
                    // Re-read: count, names and the now active set.
                    self.preset_source = "\0".into();
                }
                Err(error) => self.pending_toast = Some(error),
            }
        }
        Ok(changed)
    }
    pub(super) fn current_preset(&self) -> Preset {
        let pen = match self.tool {
            Tool::Pen(pen) => pen,
            _ => self.shape_pen,
        };
        let marker = pen == "HIGHLIGHTER";
        let mut preset = Preset {
            kind: pen.into(),
            color: if marker {
                self.hl_color
            } else {
                self.pen_color
            } as i32,
            width: if marker { self.hl_w } else { self.pen_w },
            extra: Default::default(),
        };
        if !marker {
            preset.set_dash(self.pen_dash);
        }
        preset
    }
    pub(super) fn apply_preset(&mut self, preset: Preset) {
        if let Some(pen) = preset.pen() {
            self.select_tool(Tool::Pen(pen));
            if pen == "HIGHLIGHTER" {
                self.hl_color = preset.color as u32;
                self.hl_w = preset.width;
            } else {
                self.pen_color = preset.color as u32;
                self.pen_w = preset.width;
                self.pen_dash = preset.dash();
            }
        }
    }
    pub(super) fn edit_presets(&mut self, command: pen_presets::Command) {
        // Damaged data is preserved; editing only after a valid load.
        if self.presets_damaged {
            self.pending_toast =
                Some("Beschädigtes Favoriten-Set: Originaldaten bleiben erhalten.".into());
            return;
        }
        match pen_presets::apply(&mut self.presets, command) {
            Ok(true) => self.presets_changed = true,
            Ok(false) => {
                self.pending_toast =
                    Some("Diesen Stift gibt es schon (oder die Liste ist voll).".into())
            }
            Err(error) => self.pending_toast = Some(error),
        }
    }
    pub(super) fn switch_preset_set(&mut self, index: usize) {
        // The app saves changes at the end of the frame, so store the old set first when switching.
        if self.presets_changed {
            return;
        }
        self.preset_set = index % self.set_count.max(1);
        self.preset_source = "\0".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editor() -> Editor {
        Editor::new(KritzelFile::new(serde_json::from_value(serde_json::json!({"id":"p","title":"Presets","pages":[{"id":"one","w":600,"h":800,"tpl":"BLANK"}]})).unwrap()),None)
    }
    #[test]
    fn hiding_the_page_sidebar_is_remembered_for_new_tabs() {
        let mut settings = Settings::default();
        let mut ed = editor();
        ed.restore_preferences(&settings);
        assert!(ed.show_pages, "on by default");
        // Closed by any button.
        ed.show_pages = false;
        assert!(ed.store_preferences(&mut settings).unwrap());
        assert!(!settings.show_page_bar);
        // The next frame's sync does not open it again, a new tab starts closed.
        ed.sync_page_bar(settings.show_page_bar);
        assert!(!ed.show_pages);
        assert!(
            !ed.store_preferences(&mut settings).unwrap(),
            "nothing new to store"
        );
        let mut next = editor();
        next.restore_preferences(&settings);
        assert!(!next.show_pages);
    }

    #[test]
    fn the_marker_palette_is_saved_apart_from_the_pens_palette() {
        let mut settings = Settings {
            palette_index: 2,
            ..Default::default()
        };
        let mut ed = editor();
        ed.restore_preferences(&settings);
        assert_eq!(
            ed.tool_palette(true),
            ed.tool_palette(false),
            "follows the pens"
        );
        ed.choose_marker_palette(Some(5));
        assert_eq!(ed.tool_palette(true), kritzel_core::palette::ALL[5].colors);
        assert!(ed.store_preferences(&mut settings).unwrap());
        assert_eq!(
            (settings.palette_index, settings.marker_palette_index),
            (2, Some(5))
        );
        // Another pens' palette leaves the marker's own one alone.
        ed.choose_palette(3);
        assert_eq!(ed.tool_palette(true), kritzel_core::palette::ALL[5].colors);
        ed.store_preferences(&mut settings).unwrap();
        // A new tab gets both from the settings.
        let mut next = editor();
        next.restore_preferences(&settings);
        assert_eq!(
            next.tool_palette(false),
            kritzel_core::palette::ALL[3].colors
        );
        assert_eq!(
            next.tool_palette(true),
            kritzel_core::palette::ALL[5].colors
        );
        // Back to "like the pens": it follows them again.
        next.choose_marker_palette(None);
        next.choose_palette(4);
        assert_eq!(
            next.tool_palette(true),
            kritzel_core::palette::ALL[4].colors
        );
        next.store_preferences(&mut settings).unwrap();
        assert_eq!(settings.marker_palette_index, None);
    }

    #[test]
    fn the_palette_switch_off_lets_the_marker_follow_the_pens() {
        use kritzel_core::palette::ALL;
        let mut settings = Settings {
            palette_index: 2,
            marker_palette_index: Some(5),
            separate_palettes_on: Some(false),
            ..Default::default()
        };
        let mut ed = editor();
        ed.restore_preferences(&settings);
        assert_eq!(ed.tool_palette(true), ALL[2].colors, "switched off");
        assert_eq!(ed.tool_palette_index(true), None);
        assert!(
            !ed.store_preferences(&mut settings).unwrap(),
            "nothing to store"
        );
        assert_eq!(settings.marker_palette_index, Some(5), "remembered");
        // Switched on in the settings: the next sync shows the marker's palette.
        settings.separate_palettes_on = Some(true);
        ed.sync_favorites(&settings);
        assert_eq!(ed.tool_palette(true), ALL[5].colors);
        // Off again, then a palette chosen in the marker row: the switch goes on with it.
        settings.separate_palettes_on = Some(false);
        ed.sync_favorites(&settings);
        ed.choose_marker_palette(Some(6));
        assert!(ed.store_preferences(&mut settings).unwrap());
        assert!(settings.separate_palettes());
        assert_eq!(settings.marker_palette_colors(), ALL[6].colors);
    }

    #[test]
    fn text_boxes_use_their_own_palette_or_follow_the_pens() {
        use kritzel_core::palette::ALL;
        let mut settings = Settings {
            palette_index: 2,
            text_palette_index: Some(5),
            separate_palettes_on: Some(true),
            ..Default::default()
        };
        let mut ed = editor();
        ed.restore_preferences(&settings);
        assert_eq!(ed.text_palette, ALL[5].colors);
        assert_eq!(
            ed.tool_palette(false),
            ALL[2].colors,
            "the pens keep theirs"
        );
        // Switched off: the text boxes take the pens' palette, also after a new pen palette.
        settings.separate_palettes_on = Some(false);
        ed.sync_favorites(&settings);
        assert_eq!(ed.text_palette, ALL[2].colors);
        ed.choose_palette(3);
        assert_eq!(ed.text_palette, ALL[3].colors);
    }

    #[test]
    fn former_own_tool_row_colors_move_into_a_palette_on_the_first_save() {
        let mut settings = Settings {
            extra_colors: vec![0xFF12_3456_u32 as i32 as i64],
            ..Default::default()
        };
        let mut ed = editor();
        ed.restore_preferences(&settings);
        assert!(ed.store_preferences(&mut settings).unwrap());
        assert!(settings.extra_colors.is_empty());
        assert_eq!(settings.palette_index, 0, "the chosen palette stays");
        ed.sync_favorites(&settings);
        assert!(ed.palette_choices.iter().any(|(_, name, colors)| {
            name == kritzel_core::palette::EXTRA_COLORS_NAME && colors == &[0xFF12_3456]
        }));
        assert!(!ed.store_preferences(&mut settings).unwrap(), "only once");
    }

    #[test]
    fn hiding_the_favorites_column_is_remembered_for_new_tabs() {
        let mut settings = Settings::default();
        let mut ed = editor();
        ed.restore_preferences(&settings);
        assert!(ed.show_favs, "on by default");
        // Toggled off in the view menu.
        ed.show_favs = false;
        ed.favs_changed = true;
        assert!(ed.store_preferences(&mut settings).unwrap());
        assert!(!settings.show_favorites);
        // A new tab (fresh editor) and the settings file keep it off.
        let mut next = editor();
        next.restore_preferences(&settings);
        assert!(!next.show_favs);
        let json = serde_json::to_value(&settings).unwrap();
        assert_eq!(json["showFavorites"], false);
    }

    #[test]
    fn favorites_sets_edits_and_tools_persist_without_document_changes() {
        let mut ed = editor();
        let mut settings = Settings::default();
        ed.restore_preferences(&settings);
        ed.switch_preset_set(1);
        ed.store_preferences(&mut settings).unwrap();
        ed.sync_favorites(&settings);
        assert!(ed.presets.is_empty());
        ed.select_tool(Tool::Pen("PENCIL"));
        ed.pen_color = 0xff123456;
        ed.pen_w = 3.;
        ed.edit_presets(pen_presets::Command::Add(ed.current_preset()));
        assert!(ed.store_preferences(&mut settings).unwrap());
        let saved: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        let mut reopened = editor();
        reopened.restore_preferences(&saved);
        assert!(reopened.tool == Tool::Pen("PENCIL"));
        assert_eq!(reopened.pen_color, 0xff123456);
        assert_eq!(reopened.pen_w, 3.);
        assert_eq!(reopened.presets.len(), 1);
        reopened.pen_action("PRESET_NEXT", None).unwrap();
        assert!(reopened.tool == Tool::Pen("PENCIL"));
        assert!(!reopened.dirty);
        assert!(reopened.undo.is_empty());
        reopened.edit_presets(pen_presets::Command::Remove(0));
        reopened.store_preferences(&mut settings).unwrap();
        assert_eq!(settings.presets1, "[]");
        assert_eq!(settings.favorite_set(0).unwrap().len(), 13);
    }
    /// User report 2026-11-26: with `penSets` (after any command of the sets menu) every change was refused as
    /// "damaged favorite set", also for the second and third of the old sets.
    #[test]
    fn favorites_stay_editable_with_pen_sets() {
        let mut settings = Settings::default();
        settings
            .pen_set_command(kritzel_core::pen_sets::Command::New("Eigene".into()))
            .unwrap();
        let set = settings.preset_set_index();
        let mut ed = editor();
        ed.restore_preferences(&settings);
        for width in [2.0, 3.0] {
            ed.pen_w = width;
            ed.edit_presets(pen_presets::Command::Add(ed.current_preset()));
            assert!(ed.pending_toast.is_none(), "{:?}", ed.pending_toast);
            assert!(ed.store_preferences(&mut settings).unwrap());
            ed.sync_favorites(&settings);
        }
        assert_eq!(settings.favorite_set(set).unwrap().len(), 2);
    }
    #[test]
    fn corrupt_set_cannot_be_replaced_by_add_button() {
        let mut ed = editor();
        let mut settings = Settings {
            presets1: "broken".into(),
            preset_set: 1,
            ..Default::default()
        };
        ed.restore_preferences(&settings);
        ed.edit_presets(pen_presets::Command::Add(ed.current_preset()));
        ed.store_preferences(&mut settings).unwrap();
        assert_eq!(settings.presets1, "broken");
        assert!(ed.presets.is_empty());
    }
    #[test]
    fn eraser_mode_and_radius_are_restored_and_unchanged_settings_do_not_save_every_frame() {
        let mut ed = editor();
        let mut settings = Settings {
            last_eraser_pixel: true,
            eraser_radius: 23.,
            ..Default::default()
        };
        ed.restore_preferences(&settings);
        assert_eq!(ed.eraser_mode, EraserMode::Pixel);
        assert_eq!(ed.eraser_radius, 23.);
        assert!(!ed.store_preferences(&mut settings).unwrap());
        ed.eraser_radius = 7.;
        assert!(ed.store_preferences(&mut settings).unwrap());
        assert!(!ed.store_preferences(&mut settings).unwrap());
    }
}

#[cfg(test)]
mod current_pen_tests {
    use super::*;
    #[test]
    fn saving_a_favorite_from_text_tool_uses_last_pen_and_cycle_starts_at_first() {
        let mut ed=Editor::new(KritzelFile::new(serde_json::from_value(serde_json::json!({"id":"p","title":"p","pages":[{"id":"p","w":600,"h":800,"tpl":"BLANK"}]})).unwrap()),None);
        ed.select_tool(Tool::Pen("PENCIL"));
        ed.pen_color = 0xff123456;
        ed.pen_w = 3.;
        ed.select_tool(Tool::Text);
        ed.text_size = 40.;
        ed.text_color = 0xffff0000;
        let preset = ed.current_preset();
        assert_eq!(preset.kind, "PENCIL");
        assert_eq!(preset.width, 3.);
        assert_eq!(preset.color, 0xff123456u32 as i32);
        ed.pen_action("PRESET_NEXT", None).unwrap();
        assert_eq!(ed.current_preset(), pen_presets::defaults()[0]);
    }
}

#[cfg(test)]
mod preference_update_tests {
    use super::*;
    #[test]
    fn settings_update_changes_palette_and_eraser_without_dirtying_or_being_overwritten() {
        let mut ed=Editor::new(KritzelFile::new(serde_json::from_value(serde_json::json!({"id":"p","title":"p","pages":[{"id":"p","w":600,"h":800,"tpl":"BLANK"}]})).unwrap()),None);
        let before = Settings::default();
        ed.restore_preferences(&before);
        let mut after = before.clone();
        after.palette_index = 2;
        after.eraser_radius = 21.;
        after.set_eraser_mode(EraserMode::Standard);
        ed.apply_settings_options(&before, &after);
        assert_eq!(ed.palette[0], 0xff0b2545);
        assert_eq!(ed.eraser_radius, 21.);
        assert_eq!(ed.eraser_mode, EraserMode::Standard);
        assert!(!ed.store_preferences(&mut after).unwrap());
        assert!(!ed.dirty);
        assert!(ed.undo.is_empty());
    }

    /// GitHub issue 2: "if i select dotted lines on one pen, every pen will be dotted".
    #[test]
    fn a_dotted_pen_does_not_make_the_others_dotted() {
        use super::super::test_util::editor_pages;
        let mut ed = editor_pages(1, Tool::Pen("FOUNTAIN"));
        ed.sync_favorites(&Settings::default());
        let mut dotted = ed.presets[1].clone();
        dotted.set_dash(2);
        ed.edit_presets(pen_presets::Command::Replace(1, dotted.clone()));
        ed.apply_preset(dotted.clone());
        assert_eq!(ed.pen_dash, 2);
        assert!(ed.current_preset().matches(&ed.presets[1]));
        ed.apply_preset(ed.presets[2].clone());
        assert_eq!(ed.pen_dash, 0, "the next pen is solid again");
        // The marker has no line style; the pen keeps its own meanwhile.
        ed.apply_preset(ed.presets[1].clone());
        ed.apply_preset(ed.presets[12].clone());
        assert_eq!(ed.current_preset().dash(), 0);
        ed.apply_preset(ed.presets[1].clone());
        assert_eq!(ed.pen_dash, 2);
        // Still the chosen pen after a restart.
        let mut settings = Settings::default();
        ed.store_preferences(&mut settings).unwrap();
        let mut again = editor_pages(1, Tool::Hand);
        again.restore_preferences(&settings);
        assert_eq!(again.pen_dash, 2);
    }

    #[test]
    fn text_defaults_from_the_settings_page_are_not_overwritten_by_the_editor() {
        let mut ed=Editor::new(KritzelFile::new(serde_json::from_value(serde_json::json!({"id":"p","title":"p","pages":[{"id":"p","w":600,"h":800,"tpl":"BLANK"}]})).unwrap()),None);
        let before = Settings::default();
        ed.restore_preferences(&before);
        let mut after = before.clone();
        after.text_size = before.text_size + 3.0;
        after.text_color = 0xff00_8800_u32 as i32 as i64;
        after.text_underline = true;
        after.text_align = "center".into();
        ed.apply_settings_options(&before, &after);
        // The next frame's write-back keeps the settings page's choice.
        assert!(!ed.store_preferences(&mut after).unwrap());
        assert_eq!(after.text_size, before.text_size + 3.0);
        assert_eq!(after.text_color, 0xff00_8800_u32 as i32 as i64);
        assert!(ed.text_underline);
        assert_eq!(ed.text_align, kritzel_core::text::format::Align::Center);
    }
}
