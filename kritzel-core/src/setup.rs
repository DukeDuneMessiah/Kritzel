//! Reusable starting profiles. Each option remains an ordinary editable setting.
use crate::{endless::CanvasMode, settings::Settings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    OneNote,
    Goodnotes,
}

/// Keep view-specific choices when the user moves between the document browser
/// and their existing workspace. The editor continues to use ordinary settings.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ViewOptions {
    goodnotes_style: bool,
    tool_row_modern: bool,
    show_notebook_navigation: bool,
    navigation_pages: bool,
    selection_bar_top: bool,
    show_favorites: bool,
    show_page_bar: bool,
    new_notes_endless: bool,
    endless_canvas_mode: crate::endless::CanvasMode,
    page_view: String,
    library_layout: String,
    library_preview: String,
    library_card_size: String,
    eraser_auto_deselect: bool,
    eraser_erases_pens: bool,
    eraser_erases_pencil: bool,
    eraser_erases_marker: bool,
    eraser_erases_tape: bool,
    eraser_erases_text: bool,
    stylus_only: bool,
    tool_bar: crate::tool_bar::ToolBarPresets,
    last_eraser_pixel: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_eraser_mode: Option<crate::eraser::EraserMode>,
    eraser_radius: f64,
    #[serde(flatten)]
    extra: crate::model::Extra,
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self::capture(&Settings::default())
    }
}
impl ViewOptions {
    fn capture(s: &Settings) -> Self {
        Self {
            goodnotes_style: s.goodnotes_style,
            tool_row_modern: s.tool_row_modern,
            show_notebook_navigation: s.show_notebook_navigation,
            navigation_pages: s.navigation_pages,
            selection_bar_top: s.selection_bar_top,
            show_favorites: s.show_favorites,
            show_page_bar: s.show_page_bar,
            new_notes_endless: s.new_notes_endless,
            endless_canvas_mode: s.endless_canvas_mode,
            page_view: s.page_view.clone(),
            library_layout: s.library_layout.clone(),
            library_preview: s.library_preview.clone(),
            library_card_size: s.library_card_size.clone(),
            eraser_auto_deselect: s.eraser_auto_deselect,
            eraser_erases_pens: s.eraser_erases_pens,
            eraser_erases_pencil: s.eraser_erases_pencil,
            eraser_erases_marker: s.eraser_erases_marker,
            eraser_erases_tape: s.eraser_erases_tape,
            eraser_erases_text: s.eraser_erases_text,
            stylus_only: s.stylus_only,
            tool_bar: s.tool_bar.clone(),
            last_eraser_pixel: s.last_eraser_pixel,
            last_eraser_mode: s.last_eraser_mode,
            eraser_radius: s.eraser_radius,
            extra: Default::default(),
        }
    }
    fn swap_settings(&mut self, s: &mut Settings) {
        std::mem::swap(&mut self.goodnotes_style, &mut s.goodnotes_style);
        std::mem::swap(&mut self.tool_row_modern, &mut s.tool_row_modern);
        std::mem::swap(
            &mut self.show_notebook_navigation,
            &mut s.show_notebook_navigation,
        );
        std::mem::swap(&mut self.navigation_pages, &mut s.navigation_pages);
        std::mem::swap(&mut self.selection_bar_top, &mut s.selection_bar_top);
        std::mem::swap(&mut self.show_favorites, &mut s.show_favorites);
        std::mem::swap(&mut self.show_page_bar, &mut s.show_page_bar);
        std::mem::swap(&mut self.new_notes_endless, &mut s.new_notes_endless);
        std::mem::swap(&mut self.endless_canvas_mode, &mut s.endless_canvas_mode);
        std::mem::swap(&mut self.page_view, &mut s.page_view);
        std::mem::swap(&mut self.library_layout, &mut s.library_layout);
        std::mem::swap(&mut self.library_preview, &mut s.library_preview);
        std::mem::swap(&mut self.library_card_size, &mut s.library_card_size);
        std::mem::swap(&mut self.eraser_auto_deselect, &mut s.eraser_auto_deselect);
        std::mem::swap(&mut self.eraser_erases_pens, &mut s.eraser_erases_pens);
        std::mem::swap(&mut self.eraser_erases_pencil, &mut s.eraser_erases_pencil);
        std::mem::swap(&mut self.eraser_erases_marker, &mut s.eraser_erases_marker);
        std::mem::swap(&mut self.eraser_erases_tape, &mut s.eraser_erases_tape);
        std::mem::swap(&mut self.eraser_erases_text, &mut s.eraser_erases_text);
        std::mem::swap(&mut self.stylus_only, &mut s.stylus_only);
        std::mem::swap(&mut self.tool_bar, &mut s.tool_bar);
        std::mem::swap(&mut self.last_eraser_pixel, &mut s.last_eraser_pixel);
        std::mem::swap(&mut self.last_eraser_mode, &mut s.last_eraser_mode);
        std::mem::swap(&mut self.eraser_radius, &mut s.eraser_radius);
    }
}

impl Settings {
    pub fn set_goodnotes_view(&mut self, enabled: bool) {
        if self.goodnotes_view == enabled {
            return;
        }
        self.goodnotes_view = enabled;
        if let Some(mut other) = self.inactive_view_options.take() {
            other.swap_settings(self);
            self.inactive_view_options = Some(other);
        } else {
            self.inactive_view_options = Some(Box::new(ViewOptions::capture(self)));
            if enabled {
                self.library_layout = "cards".into();
                self.library_preview = "format".into();
                self.show_favorites = false;
                self.show_page_bar = false;
                self.tool_row_modern = false;
                self.new_notes_endless = false;
                self.page_view = "scroll".into();
            }
        }
    }
}

impl Profile {
    pub fn apply(self, settings: &mut Settings) {
        let ribbon = self == Self::OneNote;
        settings.set_goodnotes_view(!ribbon);
        settings.one_note_layout = ribbon;
        settings.show_notebook_navigation = ribbon;
        settings.navigation_pages = true;
        settings.goodnotes_style = !ribbon;
        settings.tool_row_modern = false;
        settings.selection_bar_top = ribbon;
        settings.show_favorites = ribbon;
        settings.show_page_bar = ribbon;
        settings.new_notes_endless = ribbon;
        settings.endless_canvas_mode = if ribbon {
            CanvasMode::OneNote
        } else {
            CanvasMode::Free
        };
        settings.page_view = if ribbon { "flip" } else { "scroll" }.into();
        settings.library_layout = if ribbon { "list" } else { "cards" }.into();
        settings.library_preview = if ribbon { "same" } else { "format" }.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_views_restores_individual_choices_after_reload() {
        use crate::eraser::EraserMode;
        let mut s = Settings {
            library_layout: "list".into(),
            show_favorites: true,
            last_eraser_pixel: true,
            ..Default::default()
        };
        s.set_goodnotes_view(true);
        s.eraser_auto_deselect = true;
        s.set_eraser_mode(EraserMode::Standard);
        let mut s: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        s.set_goodnotes_view(false);
        assert!(s.show_favorites);
        assert_eq!(s.library_layout, "list");
        assert_eq!(s.eraser_mode(), EraserMode::Pixel);
        assert!(!s.eraser_auto_deselect);
        s.set_goodnotes_view(true);
        assert!(s.eraser_auto_deselect);
        assert_eq!(s.eraser_mode(), EraserMode::Standard);
        assert_eq!(s.library_layout, "cards");
    }
    #[test]
    fn profiles_configure_existing_options_and_preserve_personal_data() {
        let mut settings = Settings {
            language: "en".into(),
            pen_prediction_ms: 37,
            ui_theme: "sage".into(),
            ..Settings::default()
        };
        settings
            .extra
            .insert("futureOption".into(), serde_json::json!({"keep": true}));
        Profile::OneNote.apply(&mut settings);
        assert!(
            settings.one_note_layout
                && settings.show_notebook_navigation
                && settings.new_notes_endless
        );
        assert_eq!(settings.endless_canvas_mode, CanvasMode::OneNote);
        Profile::Goodnotes.apply(&mut settings);
        assert!(
            !settings.one_note_layout && settings.goodnotes_style && !settings.new_notes_endless
        );
        assert_eq!(settings.page_view, "scroll");
        assert!(settings.goodnotes_view);
        assert_eq!(settings.language, "en");
        assert_eq!(settings.pen_prediction_ms, 37);
        assert_eq!(settings.ui_theme, "sage");
        assert_eq!(settings.extra["futureOption"]["keep"], true);
        let restored: Settings =
            serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
        assert_eq!(restored, settings);
    }
}
