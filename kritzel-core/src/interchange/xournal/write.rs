//! Writing a notebook as `.xopp` (gzip-compressed XML, `fileversion="4"`).

use super::super::builder::Tool;
use super::super::flatten::{self, Background, FlatStroke, Item};
use super::super::format::{ExportOptions, Exported, ExportedFile, Exporter, Report};
use super::super::units::{self, num, xml_escape};
use super::{BG_SUFFIX, XOURNAL};
use crate::KritzelFile;
use std::fmt::Write;

/// Xournal++ background style for a Kritzel template, and whether that is exact.
fn style(template: &str) -> (&'static str, bool) {
    match template {
        "BLANK" => ("plain", true),
        "LINED" => ("lined", true),
        "RULED_NARROW" | "RULED_WIDE" | "LEGAL" | "CORNELL" | "CHECKLIST" | "HANDWRITING" => {
            ("lined", false)
        }
        "GRID" => ("graph", true),
        "SQUARED" | "GRAPH_MM" => ("graph", false),
        "DOTS" => ("dotted", true),
        "DOTTED" => ("dotted", false),
        "ISOMETRIC" => ("isodotted", true),
        "MUSIC" | "GUITAR_TAB" => ("staves", false),
        _ => ("plain", false),
    }
}

fn stroke(out: &mut String, s: &FlatStroke) {
    let (tool, alpha) = match s.tool {
        // Xournal++ stores its highlighter at half opacity.
        Tool::Highlighter => ("highlighter", 0x7f),
        _ => ("pen", s.color[3]),
    };
    let [r, g, b, _] = s.color;
    let mut points = s.points.clone();
    let mut widths = s.widths.clone();
    // A dot: Xournal++ draws strokes from two points on.
    if points.len() == 1 {
        points.push(points[0]);
        widths.push(widths[0]);
    }
    let mut width = num(s.max_width().max(0.1));
    if !s.uniform() && s.tool != Tool::Highlighter {
        // Nominal width, then one width per point except the last.
        for w in &widths[..widths.len() - 1] {
            width.push(' ');
            width.push_str(&num(*w));
        }
    }
    let _ = write!(
        out,
        "<stroke tool=\"{tool}\" color=\"{}\" width=\"{width}\" capStyle=\"round\">",
        units::hex_rgba([r, g, b, alpha])
    );
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{} {}", num(p[0]), num(p[1]));
    }
    out.push_str("</stroke>\n");
}

pub fn export(file: &KritzelFile, options: &ExportOptions) -> Result<Exported, String> {
    let mut report = Report::default();
    let flat = flatten::flatten(file, options, |c| XOURNAL.support(c), &mut report)?;
    let mut out = String::from("<?xml version=\"1.0\" standalone=\"no\"?>\n");
    out.push_str("<xournal creator=\"Kritzel\" fileversion=\"4\">\n");
    let _ = writeln!(out, "<title>{}</title>", xml_escape(flat.title));
    let mut files = Vec::new();
    // Xournal++ holds one background PDF per file.
    let mut pdf: Option<&str> = None;
    let mut approximated = false;
    let mut rotated = false;
    for page in &flat.pages {
        let _ = writeln!(
            out,
            "<page width=\"{}\" height=\"{}\">",
            num(page.w),
            num(page.h)
        );
        let paper = |out: &mut String, template: &str, color: Option<u32>| -> bool {
            let (name, exact) = style(template);
            let [_, r, g, b] = color.unwrap_or(0xFF_FFFF).to_be_bytes();
            let _ = writeln!(
                out,
                "<background type=\"solid\" color=\"{}\" style=\"{name}\"/>",
                units::hex_rgba([r, g, b, 255])
            );
            exact
        };
        match &page.background {
            Background::Paper(p) => approximated |= !paper(&mut out, &p.template, p.color),
            Background::Pdf { source, index } => match pdf {
                None => match flat.pdf(source) {
                    Some(bytes) => {
                        pdf = Some(source);
                        files.push(ExportedFile {
                            suffix: BG_SUFFIX.into(),
                            bytes: bytes.to_vec(),
                        });
                        let _ = writeln!(
                            out,
                            "<background type=\"pdf\" domain=\"attach\" filename=\"bg.pdf\" pageno=\"{}\"/>",
                            index + 1
                        );
                    }
                    None => {
                        paper(&mut out, "BLANK", None);
                        report.note("Eine Hintergrund-PDF fehlt im Heft; die Seite ist leer.");
                    }
                },
                Some(used) if used == source => {
                    let _ = writeln!(out, "<background type=\"pdf\" pageno=\"{}\"/>", index + 1);
                }
                Some(_) => {
                    paper(&mut out, "BLANK", None);
                    report.note(
                        "Xournal++ kennt nur eine Hintergrund-PDF pro Datei; Seiten aus weiteren PDFs sind ohne Hintergrund.",
                    );
                }
            },
        }
        out.push_str("<layer>\n");
        for item in &page.items {
            match item {
                Item::Stroke(s) => stroke(&mut out, s),
                Item::Text(t) => {
                    let [r, g, b, a] = t.color;
                    let _ = writeln!(
                        out,
                        "<text font=\"Sans\" size=\"{}\" x=\"{}\" y=\"{}\" color=\"{}\">{}</text>",
                        num(t.size),
                        num(t.x),
                        num(t.y),
                        units::hex_rgba([r, g, b, a]),
                        xml_escape(&t.text)
                    );
                }
                Item::Image(i) => {
                    let [x, y, w, h] = i.rect;
                    rotated |= i.rotation.abs() > 1e-6;
                    let _ = writeln!(
                        out,
                        "<image left=\"{}\" top=\"{}\" right=\"{}\" bottom=\"{}\">{}</image>",
                        num(x),
                        num(y),
                        num(x + w),
                        num(y + h),
                        units::base64_encode(&i.bytes)
                    );
                }
                // Not produced: Xournal++ declares no shapes or other elements as native.
                Item::Shape(_) | Item::Native(_) => {}
            }
        }
        out.push_str("</layer>\n</page>\n");
    }
    out.push_str("</xournal>\n");
    if approximated {
        report.note("Papiervorlagen: als ähnliche Xournal++-Vorlage");
    }
    if rotated {
        report.note("Gedrehte Bilder wurden ungedreht exportiert.");
    }
    files.insert(
        0,
        ExportedFile {
            suffix: String::new(),
            bytes: units::gzip(out.as_bytes()),
        },
    );
    Ok(Exported { files, report })
}
