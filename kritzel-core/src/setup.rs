//! Reusable starting profiles. Each option remains an ordinary editable setting.
use crate::{endless::CanvasMode, settings::Settings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    /// Ribbon view with sections and pages, endless notes.
    OneNote,
    /// Classic view with the tool row at the top ("Werkzeugzeile oben") and paper pages.
    TopToolRow,
}

impl Profile {
    pub fn apply(self, settings: &mut Settings) {
        let ribbon = self == Self::OneNote;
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
    fn settings_of_the_removed_workspace_view_open_with_the_top_tool_row() {
        let stored = serde_json::json!({
            "oneNoteLayout": false,
            "goodnotesView": true,
            "goodnotesStyle": false,
            "libraryLayout": "cards",
            "inactiveViewOptions": {"goodnotesStyle": false, "libraryLayout": "list"},
        });
        let mut settings: Settings = serde_json::from_value(stored).unwrap();
        settings.migrate_removed_views();
        assert!(settings.goodnotes_style && !settings.one_note_layout);
        assert_eq!(settings.library_layout, "cards");
        let saved = serde_json::to_value(&settings).unwrap();
        assert!(saved.get("goodnotesView").is_none());
        assert!(saved.get("inactiveViewOptions").is_none());

        // The Ribbon view stays the Ribbon view; without the old key nothing changes.
        for stored in [
            serde_json::json!({"oneNoteLayout": true, "goodnotesView": true}),
            serde_json::json!({"oneNoteLayout": false, "goodnotesStyle": false}),
        ] {
            let mut settings: Settings = serde_json::from_value(stored).unwrap();
            settings.migrate_removed_views();
            assert!(!settings.goodnotes_style);
        }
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
        Profile::TopToolRow.apply(&mut settings);
        assert!(
            !settings.one_note_layout && settings.goodnotes_style && !settings.new_notes_endless
        );
        assert_eq!(settings.page_view, "scroll");
        assert_eq!(settings.language, "en");
        assert_eq!(settings.pen_prediction_ms, 37);
        assert_eq!(settings.ui_theme, "sage");
        assert_eq!(settings.extra["futureOption"]["keep"], true);
        let restored: Settings =
            serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
        assert_eq!(restored, settings);
    }
}
