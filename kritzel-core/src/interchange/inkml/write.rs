//! Writing strokes as InkML: one context (X, Y in millimeters, force F 0–1), one brush per color, width and tool,
//! one trace group per page.

use super::super::builder::Tool;
use super::super::flatten::{self, Item};
use super::super::format::{ExportOptions, Exported, ExportedFile, Exporter, Report};
use super::super::units::{num, xml_escape, PT_PER_MM};
use super::{INKML, PAGE_ANNOTATION};
use crate::KritzelFile;
use std::fmt::Write;

#[derive(PartialEq)]
struct Brush {
    color: [u8; 4],
    width: String,
    highlighter: bool,
}

pub fn export(file: &KritzelFile, options: &ExportOptions) -> Result<Exported, String> {
    let mut report = Report::default();
    let flat = flatten::flatten(file, options, |c| INKML.support(c), &mut report)?;
    let mm = |v: f64| num(v / PT_PER_MM);
    let mut brushes: Vec<Brush> = Vec::new();
    let mut groups = String::new();
    for (index, page) in flat.pages.iter().enumerate() {
        let _ = writeln!(groups, "<traceGroup xml:id=\"page{}\">", index + 1);
        if !page.endless {
            let _ = writeln!(
                groups,
                "<annotation type=\"{PAGE_ANNOTATION}\">{} {}</annotation>",
                num(page.w),
                num(page.h)
            );
        }
        for item in &page.items {
            let Item::Stroke(s) = item else {
                continue;
            };
            if s.points.is_empty() {
                continue;
            }
            let width = s.max_width().max(0.05);
            let brush = Brush {
                color: s.color,
                width: mm(width),
                highlighter: s.tool == Tool::Highlighter,
            };
            let id = match brushes.iter().position(|b| *b == brush) {
                Some(i) => i + 1,
                None => {
                    brushes.push(brush);
                    brushes.len()
                }
            };
            let points: Vec<String> = s
                .points
                .iter()
                .zip(&s.widths)
                .map(|(p, w)| {
                    format!(
                        "{} {} {}",
                        mm(p[0]),
                        mm(p[1]),
                        num((w / width).clamp(0.0, 1.0))
                    )
                })
                .collect();
            let _ = writeln!(
                groups,
                "<trace contextRef=\"#ctx\" brushRef=\"#br{id}\">{}</trace>",
                points.join(", ")
            );
        }
        groups.push_str("</traceGroup>\n");
    }
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ink xmlns=\"http://www.w3.org/2003/InkML\">\n",
    );
    let _ = writeln!(
        out,
        "<annotation type=\"title\">{}</annotation>",
        xml_escape(flat.title)
    );
    out.push_str(
        "<definitions>\n<context xml:id=\"ctx\">\n<inkSource xml:id=\"kritzel\">\n<traceFormat>\n\
         <channel name=\"X\" type=\"decimal\" units=\"mm\"/>\n\
         <channel name=\"Y\" type=\"decimal\" units=\"mm\"/>\n\
         <channel name=\"F\" type=\"decimal\" min=\"0\" max=\"1\"/>\n\
         </traceFormat>\n</inkSource>\n</context>\n",
    );
    for (i, b) in brushes.iter().enumerate() {
        let [r, g, bl, a] = b.color;
        let _ = writeln!(out, "<brush xml:id=\"br{}\">", i + 1);
        let _ = writeln!(
            out,
            "<brushProperty name=\"width\" value=\"{}\" units=\"mm\"/>\n\
             <brushProperty name=\"height\" value=\"{}\" units=\"mm\"/>\n\
             <brushProperty name=\"color\" value=\"#{r:02X}{g:02X}{bl:02X}\"/>",
            b.width, b.width
        );
        if b.highlighter {
            out.push_str(
                "<brushProperty name=\"tip\" value=\"rectangle\"/>\n\
                 <brushProperty name=\"rasterOp\" value=\"maskPen\"/>\n",
            );
        } else {
            out.push_str("<brushProperty name=\"tip\" value=\"ellipse\"/>\n");
        }
        if a < 255 {
            let _ = writeln!(
                out,
                "<brushProperty name=\"transparency\" value=\"{}\"/>",
                num(1.0 - a as f64 / 255.0)
            );
        }
        out.push_str("</brush>\n");
    }
    out.push_str("</definitions>\n");
    out.push_str(&groups);
    out.push_str("</ink>\n");
    Ok(Exported {
        files: vec![ExportedFile {
            suffix: String::new(),
            bytes: out.into_bytes(),
        }],
        report,
    })
}
