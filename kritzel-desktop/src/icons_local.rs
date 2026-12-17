//! Icons that do not (yet) come from the web app's icon generator (`icons_gen.rs`): text bar
//! (`texttoolbar.ts`, `IC`) and page view (`icons.ts`, `GLYPH.viewFlip/viewScroll`) of the legacy web app.
//! Line drawings 24 × 24; drawn in white, egui tints them when displayed.

/// Wrapper like the web app's `sv(...)`, but in white and with a fixed size for resvg.
macro_rules! sv {
    ($inner:expr) => {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"##,
            $inner,
            "</svg>"
        )
    };
}

/// Filled Material icons as in Android's `Icons.Default.*`, 24 × 24, in white.
macro_rules! mat {
    ($path:expr) => {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24" fill="#ffffff"><path d=""##,
            $path,
            r##""/></svg>"##
        )
    };
}

/// Line icons of the OneNote view from the prototype, 20 × 20.
macro_rules! sv20 {
    ($inner:expr) => {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 20 20" fill="none" stroke="#ffffff" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round">"##,
            $inner,
            "</svg>"
        )
    };
}

/// Names of the icons in the OneNote ribbon.
#[cfg(test)]
pub const RIBBON: [&str; 74] = [
    "r_undo",
    "r_redo",
    "r_hand",
    "r_lasso",
    "r_text",
    "r_search",
    "r_split",
    "r_full",
    "r_share",
    "r_gear",
    "r_chev",
    "r_chevl",
    "r_chevr",
    "r_plus",
    "r_close",
    "r_min",
    "r_max",
    "r_snip",
    "r_shapes",
    "r_ruler",
    "r_hold",
    "r_math",
    "r_circuit",
    "r_snap",
    "r_snapangle",
    "r_snapobj",
    "r_guides",
    "r_linegrid",
    "r_touch",
    "r_image",
    "r_pdf",
    "r_pdfclip",
    "r_laser",
    "r_comment",
    "r_block",
    "r_table",
    "r_diagram",
    "r_link",
    "r_paste",
    "r_format",
    "r_addpage",
    "r_dup",
    "r_del",
    "r_up",
    "r_down",
    "r_grid",
    "r_side",
    "r_flip",
    "r_scroll",
    "r_fit",
    "r_home",
    "r_endless",
    "r_content",
    "r_eye",
    "r_tape",
    "r_study",
    "r_palette",
    "r_style",
    "r_pen2",
    "r_task",
    "r_folder",
    "r_group",
    "r_lib",
    "r_rotate",
    "r_lock",
    "r_more",
    "r_frame",
    "r_sync",
    "r_unfull",
    "r_calendar",
    "r_screenclip",
    "r_print",
    "r_moon",
    "r_history",
];

pub fn svg(name: &str) -> Option<&'static str> {
    Some(match name {
        // Workspace drawing tools: consistent, rounded outlines with Kritzel's own glyphs.
        "workspace_pages" => sv!(
            r#"<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M10 4v16M5.5 8h2m-2 4h2m-2 4h2"/>"#
        ),
        "workspace_lasso" => sv!(
            r#"<path stroke-dasharray="2.6 2.5" d="M11 18C6 18 2 14 3 9s6-6 11-5 7 4 7 8"/><path d="m11 11 10 4-4.5 1.5-1.8 4.5z"/>"#
        ),
        "workspace_pen" => sv!(
            r#"<path d="m4 19 1.8-5.4L16 3.4a2.7 2.7 0 0 1 3.8 3.8L9.6 17.4 4 19Zm1.8-5.4 3.8 3.8M11 21c2-2.2 3.2-2.6 5-1.7 1.3.7 2.8.6 4-.5"/>"#
        ),
        "workspace_pen_ink" => mat!("M4 19l1.8-5.4L16 3.4a2.7 2.7 0 0 1 3.8 3.8L9.6 17.4Z"),
        "workspace_pencil" => sv!(
            r#"<path d="m3 21 2.2-6.6L15.9 3.7a1.8 1.8 0 0 1 2.5 0l1.9 1.9a1.8 1.8 0 0 1 0 2.5L9.6 18.8 3 21Zm2.2-6.6 4.4 4.4M7.4 16.6l8.2-8.2m-2.2-2.2 4.4 4.4"/>"#
        ),
        "workspace_pencil_ink" => mat!("m5.2 14.4 8.2-8.2 4.4 4.4-8.2 8.2Z"),
        "workspace_marker" => sv!(
            r#"<path d="m5 14 8.9-10.1a2.1 2.1 0 0 1 3-.2l3.5 3.1a2.1 2.1 0 0 1 .2 3L12 19.5H3v-3.2L5 14Zm0 0 7 5.5m-2-11 6.8 6"/>"#
        ),
        "workspace_marker_ink" => mat!("M3 16.3 10 8.5 16.8 14.5 12 19.5H3Z M4 21h9v1.7H4Z"),
        "workspace_eraser" => sv!(
            r#"<path d="m4 13.5 9.4-9.4a2 2 0 0 1 2.8 0l4.5 4.5a2 2 0 0 1 0 2.8L13.1 19H7.5L4 15.5a1.4 1.4 0 0 1 0-2ZM9.5 8l7 7M13 19h7"/>"#
        ),
        "workspace_text" => {
            sv!(r#"<path d="M8 10V8h8v2m-4-2v8m-2 0h4M7 4H4v3m13-3h3v3M4 17v3h3m10 0h3v-3"/>"#)
        }
        "workspace_shapes" => sv!(
            r#"<path d="m3 10 4-6 4 6Z"/><rect x="14" y="4" width="7" height="7" rx="1.4"/><circle cx="12" cy="17.5" r="3.5"/>"#
        ),
        "workspace_blocks" => sv!(
            r#"<rect x="3" y="3" width="18" height="18" rx="4"/><path d="M12 3v18M3 12h18m-5.8 4.5h2.5"/>"#
        ),
        "workspace_image" => sv!(
            r#"<rect x="3" y="4" width="18" height="16" rx="3"/><circle cx="8.5" cy="9" r="1.4"/><path d="m4 17 4-3.5L11 16l4.5-5 4.5 4.5"/>"#
        ),
        "workspace_tape" => sv!(
            r#"<path d="M5 6h14v3a3 3 0 0 0 0 6v3H5v-3a3 3 0 0 0 0-6V6Z"/><path d="M9 12h6" stroke-dasharray="1 2"/>"#
        ),
        "workspace_laser" => sv!(
            r#"<path d="M4.5 15.7 11 9.2a2 2 0 0 1 2.8 0l1 1a2 2 0 0 1 0 2.8l-6.5 6.5a2 2 0 0 1-2.8 0l-1-1a2 2 0 0 1 0-2.8Zm6.5-6.5 3.8 3.8M17.5 6.5l2-2m-4 0V2m4 6h2.5"/>"#
        ),
        "workspace_page_add" => sv!(
            r#"<path d="M13 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9l-6-6Zm0 0v6h6m-7 3v6m-3-3h6"/>"#
        ),
        "mi_Tune" => mat!(
            "M3 17v2h6v-2H3zM3 5v2h10V5H3zm10 16v-2h8v-2h-8v-2h-2v6h2zM7 9v2H3v2h4v2h2V9H7zm14 4v-2H11v2h10zm-6-4h2V7h4V5h-4V3h-2v6z"
        ),
        "mi_OpenWith" => mat!(
            "M10 9h4V6h3l-5-5-5 5h3v3zm-1 1H6V7l-5 5 5 5v-3h3v-4zm14 2l-5-5v3h-3v4h3v3l5-5zm-9 3h-4v3H7l5 5 5-5h-3v-3z"
        ),
        "mi_AutoFixHigh" => mat!(
            "M7.5 5.6L10 7 8.6 4.5 10 2 7.5 3.4 5 2l1.4 2.5L5 7zm12 9.8L17 14l1.4 2.5L17 19l2.5-1.4L22 19l-1.4-2.5L22 14zM22 2l-2.5 1.4L17 2l1.4 2.5L17 7l2.5-1.4L22 7l-1.4-2.5zm-7.63 5.29a.9959.9959 0 00-1.41 0L1.29 18.96c-.39.39-.39 1.02 0 1.41l2.34 2.34c.39.39 1.02.39 1.41 0L16.7 11.05c.39-.39.39-1.02 0-1.41l-2.33-2.35zm-1.03 5.49l-2.12-2.12 2.44-2.44 2.12 2.12-2.44 2.44z"
        ),
        "mi_Gesture" => mat!(
            "M4.59 6.89c.7-.71 1.4-1.35 1.71-1.22.5.2 0 1.03-.3 1.52-.25.42-2.86 3.89-2.86 6.31 0 1.28.48 2.34 1.34 2.98.75.56 1.74.73 2.64.46 1.07-.31 1.95-1.4 3.06-2.77 1.21-1.49 2.83-3.44 4.08-3.44 1.63 0 1.65 1.01 1.76 1.79-3.78.64-5.38 3.67-5.38 5.37 0 1.7 1.44 3.09 3.21 3.09 1.63 0 4.29-1.33 4.69-6.1H21v-2.5h-2.47c-.15-1.65-1.09-4.2-4.03-4.2-2.25 0-4.18 1.91-4.94 2.84-.58.73-2.06 2.48-2.29 2.72-.25.3-.68.84-1.11.84-.45 0-.72-.83-.36-1.92.35-1.09 1.4-2.86 1.85-3.52.78-1.14 1.3-1.92 1.3-3.28C8.95 3.69 7.31 3 6.44 3 5.12 3 3.97 4 3.72 4.25c-.36.36-.66.66-.88.93l1.75 1.71zm9.29 11.66c-.31 0-.74-.26-.74-.72 0-.6.73-2.2 2.87-2.76-.3 2.69-1.43 3.48-2.13 3.48z"
        ),
        "mi_MyLocation" => mat!(
            "M12 8c-2.21 0-4 1.79-4 4s1.79 4 4 4 4-1.79 4-4-1.79-4-4-4zm8.94 3c-.46-4.17-3.77-7.48-7.94-7.94V1h-2v2.06C6.83 3.52 3.52 6.83 3.06 11H1v2h2.06c.46 4.17 3.77 7.48 7.94 7.94V23h2v-2.06c4.17-.46 7.48-3.77 7.94-7.94H23v-2h-2.06zM12 19c-3.87 0-7-3.13-7-7s3.13-7 7-7 7 3.13 7 7-3.13 7-7 7z"
        ),
        "mi_DeleteOutline" => mat!(
            "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM8 9h8v10H8V9zm7.5-5l-1-1h-5l-1 1H5v2h14V4h-3.5z"
        ),
        "mi_ShowChart" => mat!("M3.5 18.49l6-6.01 4 4L22 6.92l-1.41-1.41-7.09 7.97-4-4L2 16.99z"),
        "mi_ArrowForward" => mat!("M12 4l-1.41 1.41L16.17 11H4v2h12.17l-5.58 5.59L12 20l8-8z"),
        "mi_ExpandLess" => mat!("M12 8l-6 6 1.41 1.41L12 10.83l4.59 4.58L18 14z"),
        // Android `Icons.Default.FormatColorFill` without the color bar below it (selection bar: fill shape).
        // Formatting in Markdown notes
        "md_heading" => mat!("M5 4v3h5.5v12h3V7H19V4z"),
        "md_bold" => mat!(
            "M15.6 10.79c.97-.67 1.65-1.77 1.65-2.79 0-2.26-1.75-4-4-4H7v14h7.04c2.09 0 3.71-1.7 3.71-3.79 0-1.52-.86-2.82-2.15-3.42zM10 6.5h3c.83 0 1.5.67 1.5 1.5s-.67 1.5-1.5 1.5h-3v-3zm3.5 9H10v-3h3.5c.83 0 1.5.67 1.5 1.5s-.67 1.5-1.5 1.5z"
        ),
        "md_italic" => mat!("M10 4v3h2.21l-3.42 8H6v3h8v-3h-2.21l3.42-8H18V4z"),
        "md_strike" => mat!("M10 19h4v-3h-4v3zM5 4v3h5v3h4V7h5V4H5zM3 14h18v-2H3v2z"),
        "md_bullets" => mat!(
            "M4 10.5c-.83 0-1.5.67-1.5 1.5s.67 1.5 1.5 1.5 1.5-.67 1.5-1.5-.67-1.5-1.5-1.5zm0-6c-.83 0-1.5.67-1.5 1.5S3.17 7.5 4 7.5 5.5 6.83 5.5 6 4.83 4.5 4 4.5zm0 12c-.83 0-1.5.68-1.5 1.5s.68 1.5 1.5 1.5 1.5-.68 1.5-1.5-.67-1.5-1.5-1.5zM7 19h14v-2H7v2zm0-6h14v-2H7v2zm0-8v2h14V5H7z"
        ),
        "md_numbers" => mat!(
            "M2 17h2v.5H3v1h1v.5H2v1h3v-4H2v1zm1-9h1V4H2v1h1v3zm-1 3h1.8L2 13.1v.9h3v-1H3.2L5 10.9V10H2v1zm5-6v2h14V5H7zm0 14h14v-2H7v2zm0-6h14v-2H7v2z"
        ),
        "md_tasks" => mat!(
            "M19 3H5c-1.11 0-2 .9-2 2v14c0 1.1.89 2 2 2h14c1.11 0 2-.9 2-2V5c0-1.1-.89-2-2-2zm0 16H5V5h14v14zm-9-2l-5-5 1.41-1.41L10 14.17l7.59-7.59L19 8l-9 9z"
        ),
        "md_quote" => mat!("M6 17h3l2-4V7H5v6h3zm8 0h3l2-4V7h-6v6h3z"),
        "md_code" => mat!(
            "M9.4 16.6L4.8 12l4.6-4.6L8 6l-6 6 6 6 1.4-1.4zm5.2 0l4.6-4.6-4.6-4.6L16 6l6 6-6 6-1.4-1.4z"
        ),
        "md_outline" => mat!(
            "M3 9h14V7H3v2zm0 4h14v-2H3v2zm0 4h14v-2H3v2zm16 0h2v-2h-2v2zm0-10v2h2V7h-2zm0 6h2v-2h-2v2z"
        ),
        "md_rule" => mat!("M3 11h18v2H3z"),
        "mi_FormatColorFill" => mat!(
            "M16.56 8.94L7.62 0 6.21 1.41l2.38 2.38-5.15 5.15c-.59.59-.59 1.54 0 2.12l5.5 5.5c.29.29.68.44 1.06.44s.77-.15 1.06-.44l5.5-5.5c.59-.58.59-1.53 0-2.12zM5.21 10L10 5.21 14.79 10H5.21zM19 11.5s-2 2.17-2 3.5c0 1.1.9 2 2 2s2-.9 2-2c0-1.33-2-3.5-2-3.5z"
        ),
        "mi_TouchApp" => mat!(
            "M9 11.24V7.5C9 6.12 10.12 5 11.5 5S14 6.12 14 7.5v3.74c1.21-.81 2-2.18 2-3.74C16 5.01 13.99 3 11.5 3S7 5.01 7 7.5c0 1.56.79 2.93 2 3.74zm9.84 4.63l-4.54-2.26c-.17-.07-.35-.11-.54-.11H13v-6c0-.83-.67-1.5-1.5-1.5S10 6.67 10 7.5v10.74l-3.43-.72c-.08-.01-.15-.03-.24-.03-.31 0-.59.13-.79.33l-.79.8 4.94 4.94c.27.27.65.44 1.06.44h6.79c.75 0 1.33-.55 1.44-1.28l.75-5.27c.01-.07.02-.14.02-.2 0-.62-.38-1.16-.91-1.38z"
        ),
        "mi_CreateNewFolder" => mat!(
            "M20 6h-8l-2-2H4c-1.11 0-1.99.89-1.99 2L2 18c0 1.11.89 2 2 2h16c1.11 0 2-.89 2-2V8c0-1.11-.89-2-2-2zm-1 8h-3v3h-2v-3h-3v-2h3V9h2v3h3v2z"
        ),
        "mi_Edit" => mat!(
            "M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04c.39-.39.39-1.02 0-1.41l-2.34-2.34c-.39-.39-1.02-.39-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z"
        ),
        "mi_VisibilityOff" => mat!(
            "M12 7c2.76 0 5 2.24 5 5 0 .65-.13 1.26-.36 1.83l2.92 2.92c1.51-1.26 2.7-2.89 3.43-4.75-1.73-4.39-6-7.5-11-7.5-1.4 0-2.74.25-3.98.7l2.16 2.16C10.74 7.13 11.35 7 12 7zM2 4.27l2.28 2.28.46.46C3.08 8.3 1.78 10.02 1 12c1.73 4.39 6 7.5 11 7.5 1.55 0 3.03-.3 4.38-.84l.42.42L19.73 22 21 20.73 3.27 3 2 4.27zM7.53 9.8l1.55 1.55c-.05.21-.08.43-.08.65 0 1.66 1.34 3 3 3 .22 0 .44-.03.65-.08l1.55 1.55c-.67.33-1.41.53-2.2.53-2.76 0-5-2.24-5-5 0-.79.2-1.53.53-2.2zm4.31-.78l3.15 3.15.02-.16c0-1.66-1.34-3-3-3l-.17.01z"
        ),
        "mi_Visibility" => mat!(
            "M12 4.5C7 4.5 2.73 7.61 1 12c1.73 4.39 6 7.5 11 7.5s9.27-3.11 11-7.5c-1.73-4.39-6-7.5-11-7.5zM12 17c-2.76 0-5-2.24-5-5s2.24-5 5-5 5 2.24 5 5-2.24 5-5 5zm0-8c-1.66 0-3 1.34-3 3s1.34 3 3 3 3-1.34 3-3-1.34-3-3-3z"
        ),
        "mi_MoreHoriz" => mat!(
            "M6 10c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm12 0c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm-6 0c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2z"
        ),
        "mi_Brush" => mat!(
            "M7 14c-1.66 0-3 1.34-3 3 0 1.31-1.16 2-2 2 .92 1.22 2.49 2 4 2 2.21 0 4-1.79 4-4 0-1.66-1.34-3-3-3zm13.71-9.37l-1.34-1.34c-.39-.39-1.02-.39-1.41 0L9 12.25 11.75 15l8.96-8.96c.39-.39.39-1.02 0-1.41z"
        ),
        "mi_Close" => mat!(
            "M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z"
        ),
        "mi_Check" => mat!("M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z"),
        "mi_Share" => mat!(
            "M18 16.08c-.76 0-1.44.3-1.96.77L8.91 12.7c.05-.23.09-.46.09-.7s-.04-.47-.09-.7l7.05-4.11c.54.5 1.25.81 2.04.81 1.66 0 3-1.34 3-3s-1.34-3-3-3-3 1.34-3 3c0 .24.04.47.09.7L8.04 9.81C7.5 9.31 6.79 9 6 9c-1.66 0-3 1.34-3 3s1.34 3 3 3c.79 0 1.5-.31 2.04-.81l7.12 4.16c-.05.21-.08.43-.08.65 0 1.61 1.31 2.92 2.92 2.92s2.92-1.31 2.92-2.92-1.31-2.92-2.92-2.92z"
        ),
        "mi_Slideshow" => mat!(
            "M10 8v8l5-4-5-4zm9-5H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm0 16H5V5h14v14z"
        ),
        "mi_GridOn" => mat!(
            "M20 2H4c-1.1 0-2 .9-2 2v16c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zM8 20H4v-4h4v4zm0-6H4v-4h4v4zm0-6H4V4h4v4zm6 12h-4v-4h4v4zm0-6h-4v-4h4v4zm0-6h-4V4h4v4zm6 12h-4v-4h4v4zm0-6h-4v-4h4v4zm0-6h-4V4h4v4z"
        ),
        "mi_AttachFile" => mat!(
            "M16.5 6v11.5c0 2.21-1.79 4-4 4s-4-1.79-4-4V5c0-1.38 1.12-2.5 2.5-2.5s2.5 1.12 2.5 2.5v10.5c0 .55-.45 1-1 1s-1-.45-1-1V6H10v9.5c0 1.38 1.12 2.5 2.5 2.5s2.5-1.12 2.5-2.5V5c0-2.21-1.79-4-4-4S7 2.79 7 5v12.5c0 3.04 2.46 5.5 5.5 5.5s5.5-2.46 5.5-5.5V6h-1.5z"
        ),
        "mi_Assignment" => mat!(
            "M19 3h-4.18C14.4 1.84 13.3 1 12 1c-1.3 0-2.4.84-2.82 2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm-7 0c.55 0 1 .45 1 1s-.45 1-1 1-1-.45-1-1 .45-1 1-1zm2 14H7v-2h7v2zm3-4H7v-2h10v2zm0-4H7V7h10v2z"
        ),
        "mi_SaveAlt" => mat!(
            "M19 12v7H5v-7H3v7c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2v-7h-2zm-6 .67l2.59-2.58L17 11.5l-5 5-5-5 1.41-1.41L11 12.67V3h2z"
        ),
        "mi_Bookmarks" => mat!(
            "M19 18l2 1V3c0-1.1-.9-2-2-2H8.99C7.89 1 7 1.9 7 3h10c1.1 0 2 .9 2 2v13zM15 5H5c-1.1 0-2 .9-2 2v16l7-3 7 3V7c0-1.1-.9-2-2-2z"
        ),
        "mi_ZoomIn" => mat!(
            "M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14zm2.5-4h-2v2H9v-2H7V9h2V7h1v2h2v1z"
        ),
        "mi_ZoomOut" => mat!(
            "M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14zM7 9h5v1H7z"
        ),
        "mi_Palette" => mat!(
            "M12 3c-4.97 0-9 4.03-9 9s4.03 9 9 9c.83 0 1.5-.67 1.5-1.5 0-.39-.15-.74-.39-1.01-.23-.26-.38-.61-.38-.99 0-.83.67-1.5 1.5-1.5H16c2.76 0 5-2.24 5-5 0-4.42-4.03-8-9-8zm-5.5 9c-.83 0-1.5-.67-1.5-1.5S5.67 9 6.5 9 8 9.67 8 10.5 7.33 12 6.5 12zm3-4C8.67 8 8 7.33 8 6.5S8.67 5 9.5 5s1.5.67 1.5 1.5S10.33 8 9.5 8zm5 0c-.83 0-1.5-.67-1.5-1.5S13.67 5 14.5 5s1.5.67 1.5 1.5S15.33 8 14.5 8zm3 4c-.83 0-1.5-.67-1.5-1.5S16.67 9 17.5 9s1.5.67 1.5 1.5-.67 1.5-1.5 1.5z"
        ),
        "mi_ContentCopy" => mat!(
            "M16 1H4c-1.1 0-2 .9-2 2v14h2V3h12V1zm3 4H8c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h11c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm0 16H8V7h11v14z"
        ),
        "mi_ContentCut" => mat!(
            "M9.64 7.64c.23-.5.36-1.05.36-1.64 0-2.21-1.79-4-4-4S2 3.79 2 6s1.79 4 4 4c.59 0 1.14-.13 1.64-.36L10 12l-2.36 2.36C7.14 14.13 6.59 14 6 14c-2.21 0-4 1.79-4 4s1.79 4 4 4 4-1.79 4-4c0-.59-.13-1.14-.36-1.64L12 14l7 7h3v-1L9.64 7.64zM6 8c-1.1 0-2-.89-2-2s.9-2 2-2 2 .89 2 2-.9 2-2 2zm0 12c-1.1 0-2-.89-2-2s.9-2 2-2 2 .89 2 2-.9 2-2 2zm6-7.5c-.28 0-.5-.22-.5-.5s.22-.5.5-.5.5.22.5.5-.22.5-.5.5zM19 3l-6 6 2 2 7-7V3z"
        ),
        "mi_ContentPaste" => mat!(
            "M19 2h-4.18C14.4.84 13.3 0 12 0c-1.3 0-2.4.84-2.82 2H5c-1.1 0-2 .9-2 2v16c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zm-7 0c.55 0 1 .45 1 1s-.45 1-1 1-1-.45-1-1 .45-1 1-1zm7 18H5V4h2v3h10V4h2v16z"
        ),
        "mi_ControlPointDuplicate" => mat!(
            "M16 8h-2v3h-3v2h3v3h2v-3h3v-2h-3zM2 12c0-2.79 1.64-5.2 4.01-6.32V3.52C2.52 4.76 0 8.09 0 12s2.52 7.24 6.01 8.48v-2.16C3.64 17.2 2 14.79 2 12zm13-9c-4.96 0-9 4.04-9 9s4.04 9 9 9 9-4.04 9-9-4.04-9-9-9zm0 16c-3.86 0-7-3.14-7-7s3.14-7 7-7 7 3.14 7 7-3.14 7-7 7z"
        ),
        "mi_Lock" => mat!(
            "M18 8h-1V6c0-2.76-2.24-5-5-5S7 3.24 7 6v2H6c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V10c0-1.1-.9-2-2-2zm-6 9c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2zm3.1-9H8.9V6c0-1.71 1.39-3.1 3.1-3.1 1.71 0 3.1 1.39 3.1 3.1v2z"
        ),
        "mi_LockOpen" => mat!(
            "M12 17c1.1 0 2-.9 2-2s-.9-2-2-2-2 .9-2 2 .9 2 2 2zm6-9h-1V6c0-2.76-2.24-5-5-5S7 3.24 7 6h1.9c0-1.71 1.39-3.1 3.1-3.1 1.71 0 3.1 1.39 3.1 3.1v2H6c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V10c0-1.1-.9-2-2-2zm0 12H6V10h12v10z"
        ),
        "mi_RotateRight" => mat!(
            "M15.55 5.55L11 1v3.07C7.06 4.56 4 7.92 4 12s3.05 7.44 7 7.93v-2.02c-2.84-.48-5-2.94-5-5.91s2.16-5.43 5-5.91V10l4.55-4.45zM19.93 11c-.17-1.39-.72-2.73-1.62-3.89l-1.42 1.42c.54.75.88 1.6 1.02 2.47h2.02zM13 17.9v2.02c1.39-.17 2.74-.71 3.9-1.61l-1.44-1.44c-.75.54-1.59.89-2.46 1.03zm3.89-2.42l1.42 1.41c.9-1.16 1.45-2.5 1.62-3.89h-2.02c-.14.87-.48 1.72-1.02 2.48z"
        ),
        "mi_Flip" => mat!(
            "M15 21h2v-2h-2v2zm4-12h2V7h-2v2zM3 5v14c0 1.1.9 2 2 2h4v-2H5V5h4V3H5c-1.1 0-2 .9-2 2zm16-2v2h2c0-1.1-.9-2-2-2zm-8 20h2V1h-2v22zm8-6h2v-2h-2v2zM15 5h2V3h-2v2zm4 8h2v-2h-2v2zm0 8c1.1 0 2-.9 2-2h-2v2z"
        ),
        "mi_LinkOff" => mat!(
            "M17 7h-4v1.9h4c1.71 0 3.1 1.39 3.1 3.1 0 1.43-.98 2.63-2.31 2.98l1.46 1.46C20.88 15.61 22 13.95 22 12c0-2.76-2.24-5-5-5zm-1 4h-2.19l2 2H16zM2 4.27l3.11 3.11C3.29 8.12 2 9.91 2 12c0 2.76 2.24 5 5 5h4v-1.9H7c-1.71 0-3.1-1.39-3.1-3.1 0-1.59 1.21-2.9 2.76-3.07L8.73 11H8v2h2.73L13 15.27V17h1.73l4.01 4L20 19.74 3.27 3 2 4.27z"
        ),
        "mi_FlipToFront" => mat!(
            "M3 13h2v-2H3v2zm0 4h2v-2H3v2zm2 4v-2H3c0 1.1.9 2 2 2zM3 9h2V7H3v2zm12 12h2v-2h-2v2zm4-18H9c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h10c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm0 12H9V5h10v10zm-8 6h2v-2h-2v2zm-4 0h2v-2H7v2z"
        ),
        "mi_FlipToBack" => mat!(
            "M9 7H7v2h2V7zm0 4H7v2h2v-2zm0-8c-1.11 0-2 .9-2 2h2V3zm4 12h-2v2h2v-2zm6-12v2h2c0-1.1-.9-2-2-2zm-6 0h-2v2h2V3zM9 17v-2H7c0 1.1.89 2 2 2zm10-4h2v-2h-2v2zm0-4h2V7h-2v2zm0 8c1.1 0 2-.9 2-2h-2v2zM5 7H3v12c0 1.1.9 2 2 2h12v-2H5V7zm10-2h2V3h-2v2zm0 12h2v-2h-2v2z"
        ),
        "mi_Delete" => {
            mat!("M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z")
        }
        "m_palette" => sv!(
            r#"<path d="M12 3a9 9 0 100 18c1.1 0 2-.9 2-2 0-.5-.2-1-.5-1.3-.3-.3-.5-.8-.5-1.2 0-1.1.9-2 2-2h2.4c2.6 0 4.1-1.8 4.1-4.3C21 6.6 17 3 12 3z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10" cy="7.5" r="1"/><circle cx="14.5" cy="7.5" r="1"/><circle cx="17" cy="11" r="1"/>"#
        ),
        "m_brush" => sv!(
            r#"<path d="M18.5 3.5l2 2-9 9-2.5-2.5z"/><path d="M8.5 13c-2.3 0-3.5 1.6-3.5 3.5 0 1.3-.8 2.2-2 2.7 3.5 1.3 7.5.5 8.2-2.6.4-1.9-1.1-3.6-2.7-3.6z"/>"#
        ),
        "m_more_h" => sv!(
            r#"<circle cx="6" cy="12" r="1.5"/><circle cx="12" cy="12" r="1.5"/><circle cx="18" cy="12" r="1.5"/>"#
        ),
        "t_align_l" => sv!(r#"<path d="M4 6h16M4 10h10M4 14h16M4 18h10"/>"#),
        "t_align_c" => sv!(r#"<path d="M4 6h16M7 10h10M4 14h16M7 18h10"/>"#),
        "t_align_r" => sv!(r#"<path d="M4 6h16M10 10h10M4 14h16M10 18h10"/>"#),
        "t_list" => sv!(
            r##"<circle cx="5" cy="7" r="1.2" fill="#ffffff"/><circle cx="5" cy="12" r="1.2" fill="#ffffff"/><circle cx="5" cy="17" r="1.2" fill="#ffffff"/><path d="M9 7h11M9 12h11M9 17h11"/>"##
        ),
        // Without the web app's yellow stroke: icons are tinted in one color, the bar shows the color.
        "t_highlight" => {
            sv!(r#"<path d="M14.5 4.5l5 5-8 8H6.5v-5z"/><path d="M4 20.5h8" stroke-width="3"/>"#)
        }
        "t_link" => sv!(
            r#"<path d="M10 14a4 4 0 005.7 0l3-3a4 4 0 00-5.7-5.7l-1 1"/><path d="M14 10a4 4 0 00-5.7 0l-3 3a4 4 0 005.7 5.7l1-1"/>"#
        ),
        "t_cut" => sv!(
            r#"<circle cx="6" cy="18" r="2.5"/><circle cx="18" cy="18" r="2.5"/><path d="M7.8 16.3L17 4M16.2 16.3L7 4"/>"#
        ),
        "t_copy" => sv!(
            r#"<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6a1.5 1.5 0 00-1.5-1.5H6A1.5 1.5 0 004.5 6v8A1.5 1.5 0 006 15.5h2.5"/>"#
        ),
        "t_delete" => sv!(
            r#"<path d="M5 7h14M10 7V5h4v2M7 7l1 12.5h8L17 7"/><path d="M10.5 10.5v6M13.5 10.5v6"/>"#
        ),
        "t_border" => {
            sv!(r#"<rect x="4.5" y="4.5" width="15" height="15" rx="1.5" stroke-dasharray="3 2"/>"#)
        }
        "t_more" => sv!(
            r##"<circle cx="12" cy="12" r="9"/><circle cx="8" cy="12" r="1" fill="#ffffff"/><circle cx="12" cy="12" r="1" fill="#ffffff"/><circle cx="16" cy="12" r="1" fill="#ffffff"/>"##
        ),
        "t_indent" => sv!(r#"<path d="M4 6h16M10 10h10M10 14h10M4 18h16M4 9.5l3 2.5-3 2.5"/>"#),
        "t_outdent" => sv!(r#"<path d="M4 6h16M10 10h10M10 14h10M4 18h16M7 9.5l-3 2.5 3 2.5"/>"#),
        "t_done" => sv!(r#"<path d="M5 12.5l4.5 4.5L19 7.5"/>"#),
        // Pages in the notebook: flip (one page, arrow right) / scroll (two pages, arrow down).
        "v_flip" => sv!(
            r#"<path d="M6 3.5h8.5l4 4v12.5a.5.5 0 01-.5.5H6a.5.5 0 01-.5-.5V4a.5.5 0 01.5-.5z"/><path d="M14.5 3.5v4h4"/><path d="M8.5 14h6M12.5 11.5l2.5 2.5-2.5 2.5"/>"#
        ),
        "v_scroll" => sv!(
            r#"<path d="M6.5 2.5v5a.5.5 0 00.5.5h10a.5.5 0 00.5-.5v-5"/><path d="M6.5 21.5V11.5a.5.5 0 01.5-.5h10a.5.5 0 01.5.5v10"/><path d="M12 13.5v5M9.8 16.5l2.2 2.2 2.2-2.2"/>"#
        ),
        "r_undo" => sv20!(r#"<path d="M7.5 4.5 3.5 8.5l4 4M3.5 8.5h9a4 4 0 0 1 0 8H9"/>"#),
        "r_redo" => sv20!(r#"<path d="M12.5 4.5l4 4-4 4M16.5 8.5h-9a4 4 0 0 0 0 8H11"/>"#),
        "r_hand" => sv20!(
            r#"<path d="M7 10.5V4.8a1.2 1.2 0 0 1 2.4 0V9m0-5.6a1.2 1.2 0 0 1 2.4 0V9m0-4.4a1.2 1.2 0 0 1 2.4 0V10m0-3.2a1.2 1.2 0 0 1 2.4 0v6.4a5.3 5.3 0 0 1-5.3 5.3h-1a5 5 0 0 1-4-2L3.3 12.8a1.3 1.3 0 0 1 2-1.6L7 13"/>"#
        ),
        "r_lasso" => sv20!(
            r#"<path d="M5 12.3C3.4 11.3 2.5 9.900 2.5 8.300 2.500 5 5.900 2.500 10.200 2.500s7.700 2.500 7.700 5.800-3.400 5.800-7.700 5.800c-1.200 0-2.300-.2-3.300-.5M5.200 11.900c-1.200 1.500-.7 3 .8 3.600 1.400.6 1.300 2.200-.5 2.200"/>"#
        ),
        "r_text" => sv20!(r#"<path d="M4.500 5V3.800h11V5M10 3.800v12.400M7.700 16.200h4.600"/>"#),
        "r_search" => sv20!(
            r#"<path d="M8.800 3a5.800 5.800 0 1 1 0 11.600A5.800 5.800 0 0 1 8.800 3zM13 13l4 4"/>"#
        ),
        "r_split" => sv20!(
            r#"<path d="M3 4h14v12H3zM10 4v12M5.300 7.500h2.400M5.300 10h2.400M12.300 7.500h2.400"/>"#
        ),
        "r_full" => sv20!(
            r#"<path d="M3.500 7V3.500H7M13 3.500h3.500V7M16.500 13v3.500H13M7 16.500H3.500V13"/>"#
        ),
        "r_share" => {
            sv20!(r#"<path d="M10 12.500V3M6.500 6.200 10 2.800l3.500 3.400M4 11v5h12v-5"/>"#)
        }
        // Gear with eight even teeth (2026-11-19, replaces the jagged star): root circle r 6, tips r 7.9.
        "r_gear" => sv20!(
            r#"<path d="M8.4 4.22L8.63 2.22A7.9 7.9 0 0 1 11.37 2.22L11.6 4.22A6 6 0 0 1 12.95 4.78L14.53 3.53A7.9 7.9 0 0 1 16.47 5.47L15.22 7.05A6 6 0 0 1 15.78 8.4L17.78 8.63A7.9 7.9 0 0 1 17.78 11.37L15.78 11.6A6 6 0 0 1 15.22 12.95L16.47 14.53A7.9 7.9 0 0 1 14.53 16.47L12.95 15.22A6 6 0 0 1 11.6 15.78L11.37 17.78A7.9 7.9 0 0 1 8.63 17.78L8.4 15.78A6 6 0 0 1 7.05 15.22L5.47 16.47A7.9 7.9 0 0 1 3.53 14.53L4.78 12.95A6 6 0 0 1 4.22 11.6L2.22 11.37A7.9 7.9 0 0 1 2.22 8.63L4.22 8.4A6 6 0 0 1 4.78 7.05L3.53 5.47A7.9 7.9 0 0 1 5.47 3.53L7.05 4.78A6 6 0 0 1 8.4 4.22Z"/><circle cx="10" cy="10" r="2.5"/>"#
        ),
        "r_unfull" => sv20!(
            r#"<path d="M7 3.500V7H3.500M13 3.500V7h3.500M16.500 13H13v3.500M3.500 13H7v3.500"/>"#
        ),
        "r_calendar" => sv20!(
            r#"<path d="M3.500 5.500h13v11h-13zM3.500 8.500h13M7 3.500v3M13 3.500v3M6.500 11.500h2v2h-2z"/>"#
        ),
        "r_screenclip" => sv20!(
            r#"<path d="M2.500 3.500h15v10h-15zM7 16.800h6M10 13.500v3.300"/><path d="M5.500 6h9v5h-9z" stroke-dasharray="1.700 1.500"/>"#
        ),
        "r_print" => sv20!(
            r#"<path d="M5.500 7.500V3h9v4.500M5.500 14.500h-2.500v-7h14v7h-2.500M5.500 11.500h9v5.500h-9z"/>"#
        ),
        "r_chev" => sv20!(r#"<path d="M5 7.500l5 5 5-5"/>"#),
        "r_chevl" => sv20!(r#"<path d="M12.500 5l-5 5 5 5"/>"#),
        "r_chevr" => sv20!(r#"<path d="M7.500 5l5 5-5 5"/>"#),
        "r_plus" => sv20!(r#"<path d="M10 3.500v13M3.500 10h13"/>"#),
        "r_close" => sv20!(r#"<path d="M4.500 4.500l11 11M15.500 4.500l-11 11"/>"#),
        "r_min" => sv20!(r#"<path d="M4 10h12"/>"#),
        "r_max" => sv20!(r#"<path d="M4.500 4.500h11v11h-11z"/>"#),
        "r_shapes" => sv20!(
            r#"<path d="M2.800 2.800h8.400v8.400H2.800zM13.200 8.300a4.700 4.700 0 1 1-4.900 4.900"/>"#
        ),
        "r_ruler" => sv20!(
            r#"<path d="M2.500 13.500 13.500 2.500l4 4-11 11zM6 10l1.800 1.800M8.500 7.500l2.700 2.700M11 5l1.800 1.800"/>"#
        ),
        "r_hold" => sv20!(r#"<path d="M3 15c2-4 3-9 5-9s1 7 3 7 1.500-5 3-5M13 3.500h4v4h-4z"/>"#),
        // A resistor between two wires: schematic mode.
        "r_circuit" => sv20!(r#"<path d="M1.500 10H5.500M14.500 10h4M5.500 7h9v6h-9z"/>"#),
        "r_math" => {
            sv20!(r#"<path d="M2.500 11l2-1.200 2.800 6.500L12.500 3.500H18M14 9l4 5M18 9l-4 5"/>"#)
        }
        // Horseshoe magnet: snapping.
        "r_snap" => sv20!(
            r#"<path d="M4.500 3v6.500a5.500 5.500 0 0 0 11 0V3M4.500 6.500h3.500M12 6.500h3.500M4.500 17h3.500M12 17h3.500"/>"#
        ),
        // A corner with its angle arc: the angle lock.
        "r_snapangle" => sv20!(
            r#"<path d="M3 16.500h14M3 16.500 13.500 4.500M9 16.500a6 6 0 0 0-1.800-4.200"/>"#
        ),
        // A frame with the point of another object at its corner: snapping to objects.
        "r_snapobj" => sv20!(
            r#"<path d="M3 3.500h9v9H3zM14.500 14.500a2 2 0 1 0 .01 0M13.600 13.600l-1.600-1.100"/>"#
        ),
        // Two boxes and the dashed line through their centers: guide lines.
        "r_guides" => sv20!(
            r#"<path d="M3 3.500h5v5H3zM12 11.500h5v5h-5zM10 2v2M10 6.500v2M10 11v2M10 15.500v2"/>"#
        ),
        // A line with grid ticks and a point on one of them.
        "r_linegrid" => {
            sv20!(r#"<path d="M2.500 13h15M5 10.500v5M10 10.500v5M15 10.500v5M10 13V3.500"/>"#)
        }
        "r_touch" => sv20!(
            r#"<path d="M8 9V4.500a1.500 1.500 0 0 1 3 0V9l4.300 1a2 2 0 0 1 1.500 2.300l-.8 4.700H8.500L4.800 12.300a1.300 1.300 0 0 1 2-1.700L8 12M13 4c1.500-1.700 3.200-1.700 4.500-.5"/>"#
        ),
        "r_image" => sv20!(
            r#"<path d="M2.800 3.800h14.400v12.400H2.800zM2.800 13.200l4-4 3.500 3.500 2.300-2.200 4.600 4.300M12.700 7a1 1 0 1 0 .01 0"/>"#
        ),
        "r_pdf" => sv20!(
            r#"<path d="M5 2.500h7l3.500 3.500v11.500H5zM12 2.500V6h3.500M7.500 10.500h5M7.500 13.500h5"/>"#
        ),
        "r_pdfclip" => sv20!(
            r#"<path d="M5 2.500h7l3.500 3.500v5M12 2.500V6h3.500M5 2.500v6M3 11h3.500M3 14h3.500v3.500M9.500 11h4v4h4M13.500 15v3"/>"#
        ),
        "r_laser" => sv20!(
            r#"<path d="M3.500 16.500l6.500-6.500M12 5.500a2.500 2.500 0 1 0 0 .01M12 1.500v1.500M18.500 8h-1.500M16.600 3.400l-1.100 1.100M7.400 3.400l1.100 1.100"/>"#
        ),
        "r_comment" => sv20!(r#"<path d="M3 4h14v10H9l-4 3.200V14H3zM10 6.500v5M7.500 9h5"/>"#),
        "r_block" => sv20!(
            r#"<path d="M8 3.500h4a1.500 1.500 0 0 1 0 3v1h5v4.500h-1.200a1.700 1.700 0 1 0 0 3.300H17v2.200H3V7.500h5v-1a1.500 1.500 0 0 1 0-3z"/>"#
        ),
        "r_table" => sv20!(r#"<path d="M3 4h14v12H3zM3 8h14M3 12h14M8 4v12M12.500 4v12"/>"#),
        "r_diagram" => {
            sv20!(r#"<path d="M3.500 3v13.500H17M7 13.500V10M10.500 13.500V6M14 13.500V8.500"/>"#)
        }
        "r_link" => sv20!(
            r#"<path d="M8.500 11.500a3.200 3.200 0 0 0 4.600 0l2.900-2.900a3.200 3.200 0 0 0-4.600-4.600l-.9.900M11.500 8.500a3.200 3.200 0 0 0-4.600 0L4 11.400A3.200 3.200 0 0 0 8.600 16l.9-.9"/>"#
        ),
        "r_paste" => sv20!(r#"<path d="M7.500 4H5v13.500h10V4h-2.500M7.500 2.500h5V5.500h-5z"/>"#),
        "r_format" => sv20!(r#"<path d="M4.500 2.500h7l4 4v11h-11zM8 10.500h4M8 13.500h4"/>"#),
        "r_addpage" => {
            sv20!(r#"<path d="M5 2.500h7l3.500 3.500v11.500H5zM10 8.500v6M7 11.500h6"/>"#)
        }
        "r_dup" => sv20!(r#"<path d="M7 7h10v10.500H7zM13 7V3H3v10.500h4"/>"#),
        "r_del" => sv20!(
            r#"<path d="M3.500 5.500h13M8 5.500V3h4v2.500M5 5.500l.9 12h8.200l.9-12M8.500 8.500v6M11.500 8.500v6"/>"#
        ),
        "r_up" => sv20!(r#"<path d="M10 16.500v-13M4.500 9 10 3.500 15.500 9"/>"#),
        "r_down" => sv20!(r#"<path d="M10 3.500v13M4.500 11l5.500 5.500 5.500-5.500"/>"#),
        "r_grid" => sv20!(r#"<path d="M3 3h6v6H3zM11 3h6v6h-6zM3 11h6v6H3zM11 11h6v6h-6z"/>"#),
        "r_side" => sv20!(r#"<path d="M3 4h14v12H3zM7.500 4v12"/>"#),
        "r_flip" => sv20!(r#"<path d="M4 3h12v14H4zM7.500 10H12.500M10.500 8l2 2-2 2"/>"#),
        "r_scroll" => sv20!(r#"<path d="M5 2.500h10v7H5zM5 12.500h10v5H5zM10 5v2"/>"#),
        "r_fit" => sv20!(r#"<path d="M3 7V3h4M13 3h4v4M17 13v4h-4M7 17H3v-4M7 7h6v6H7z"/>"#),
        "r_home" => sv20!(r#"<path d="M3 9.500 10 3l7 6.500M5 8v8.500h10V8"/>"#),
        "r_endless" => sv20!(
            r#"<path d="M6.200 6.800a3.200 3.200 0 1 0 0 6.400c3 0 4.600-6.400 7.600-6.400a3.200 3.200 0 1 1 0 6.400c-3 0-4.600-6.400-7.600-6.400z"/>"#
        ),
        "r_content" => sv20!(
            r#"<path d="M3 7V3h4M13 3h4v4M17 13v4h-4M7 17H3v-4M6.500 11.500c1.500-3 2.500-3 3.500-1s2 2 3.500-1"/>"#
        ),
        "r_eye" => sv20!(
            r#"<path d="M2 10s3-5.500 8-5.500S18 10 18 10s-3 5.500-8 5.500S2 10 2 10zM10 7.800a2.200 2.200 0 1 0 .01 0"/>"#
        ),
        "r_tape" => sv20!(
            r#"<path d="M2.500 6.500h15v7h-15zM2.500 6.500l1.500 1.750-1.500 1.750 1.500 1.750-1.500 1.750M17.500 6.500 16 8.250 17.500 10 16 11.750l1.500 1.750"/>"#
        ),
        "r_study" => sv20!(
            r#"<path d="M10 4 1.500 8 10 12l8.500-4zM5 10v4c1.500 1.300 3.200 2 5 2s3.500-.7 5-2v-4M18.500 8v5"/>"#
        ),
        "r_palette" => sv20!(
            r#"<path d="M10 2.500a7.500 7.500 0 1 0 0 15c1.300 0 1.800-1 1.300-2-.6-1.200.2-2.500 1.500-2.500H15a2.500 2.500 0 0 0 2.500-2.500C17.500 6 14 2.500 10 2.500zM6.500 8.500h.01M9.500 5.800h.01M13.500 7h.01"/>"#
        ),
        "r_style" => sv20!(r#"<path d="M3 5h14M3 10h14M3 15h14"/>"#),
        "r_pen2" => {
            sv20!(r#"<path d="M3.500 16.500 4.500 13l8-8 2.500 2.500-8 8zM11 6.500 13.500 9"/>"#)
        }
        "r_task" => sv20!(r#"<path d="M4 3h9l3 3v11H4zM7 8h5M7 11h5M7 14h3"/>"#),
        "r_folder" => sv20!(r#"<path d="M2.800 5.500V15.500h14.400V7H9.500L7.800 5.500z"/>"#),
        "r_group" => sv20!(
            r#"<path d="M2.800 6.500h3.700v9.500H2.800zM6.500 8h10.700v8H6.500zM6.500 8l1.500-3.500H17.200V8"/>"#
        ),
        "r_lib" => sv20!(
            r#"<path d="M3.500 3.500h3.500v13H3.500zM8.500 3.500H12v13H8.500zM13 4l3.300-.8 2.400 12.700-3.300.8z"/>"#
        ),
        "r_rotate" => {
            sv20!(r#"<path d="M15.500 6.500A6.800 6.800 0 1 0 16.800 10M16 3v3.800h-3.800"/>"#)
        }
        "r_history" => sv20!(
            r#"<path d="M3.500 10a6.500 6.500 0 1 0 1.900-4.600M3.500 3.500v3.300h3.300M10 6.500V10l2.500 1.800"/>"#
        ),
        "r_moon" => sv20!(
            r#"<path d="M15.500 12.300A6.500 6.500 0 1 1 7.700 4.500a5 5 0 0 0 7.800 7.800z"/>"#
        ),
        "r_lock" => sv20!(r#"<path d="M5 9h10v8H5zM7 9V6.500a3 3 0 0 1 6 0V9"/>"#),
        "r_more" => sv20!(r#"<path d="M4.500 10h.01M10 10h.01M15.500 10h.01"/>"#),
        "r_frame" => sv20!(r#"<path d="M3 3h14v14H3z"/>"#),
        "r_snip" => sv20!(
            r#"<path d="M3 3h12v9" stroke-dasharray="2.2 2.2"/><path d="M3 3v12h7" stroke-dasharray="2.2 2.2"/><circle cx="14" cy="15.5" r="1.6"/><circle cx="17.2" cy="12.6" r="1.6"/><path d="M15.2 14.4l-3.4-3.4M16.1 13.5l-3.6-1.1"/>"#
        ),
        "r_sync" => sv20!(
            r#"<path d="M16 7.500A6.500 6.500 0 0 0 4.300 6M4 12.500A6.500 6.500 0 0 0 15.700 14M4 2.500V6h3.500M16 17.500V14h-3.500"/>"#
        ),
        // Eraser icons for the marker at the hovering pen: pixel (dashed trail) and whole stroke.
        "g_erase_pixel" => sv!(
            r##"<g transform="rotate(45 12 10)"><rect x="8.5" y="2.5" width="7" height="14" rx="2"/><path d="M8.5 10.5h7"/></g><path d="M3.5 21h3M10.5 21h3M17.5 21h3"/>"##
        ),
        "g_erase_stroke" => sv!(
            r##"<g transform="rotate(45 12 10)"><rect x="8.5" y="2.5" width="7" height="14" rx="2"/><path d="M8.5 10.5h7"/></g><path d="M3 21.5c3-3 5 1.5 8-.5s6 1.5 10-1"/>"##
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn alle_symbole_sind_gueltiges_svg() {
        for name in [
            "t_align_l",
            "t_align_c",
            "t_align_r",
            "t_list",
            "t_highlight",
            "t_link",
            "t_cut",
            "t_copy",
            "t_delete",
            "t_border",
            "t_more",
            "t_indent",
            "t_outdent",
            "t_done",
            "v_flip",
            "v_scroll",
        ] {
            let svg = super::svg(name).expect(name);
            resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        for name in super::RIBBON {
            let svg = super::svg(name).expect(name);
            resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}

#[cfg(test)]
mod material_tests {
    /// All `mi_*` icons (Android `Icons.Default.*`) can be parsed and draw something.
    #[test]
    fn material_icons_parse_and_draw_pixels() {
        let src = include_str!("icons_local.rs");
        let names: Vec<&str> = src
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix("\"mi_"))
            .filter_map(|l| l.split('"').next())
            .collect();
        assert!(names.len() >= 25, "{}", names.len());
        for n in names {
            let name = format!("mi_{n}");
            let svg = super::svg(&name).unwrap_or_else(|| panic!("{name} fehlt"));
            let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let mut pix = resvg::tiny_skia::Pixmap::new(48, 48).unwrap();
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::identity(),
                &mut pix.as_mut(),
            );
            let lit = pix.data().chunks(4).filter(|p| p[3] > 0).count();
            assert!(lit > 60, "{name} zeichnet fast nichts ({lit})");
        }
    }
}
