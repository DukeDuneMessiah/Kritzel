//! Paper templates against the generator's SVG output (`docs/referenzen/paper-templates/generator/paper_templates.py`).
//! Golden files: `tests/golden/paper/<format>_<orientation>_<style>.svg` (white paper, default spacing).
//! Lines and boxes must match in position, role, width and dashing, dots in position. Size and color
//! of the dots deliberately differ (small light dots as in GoodNotes, `paper::dot_radius`).

use kritzel_core::paper::{self, Mark, Role, PT_PER_MM};

/// A pattern element in mm, as it appears in the SVG: kind, role, width, dashing and coordinates.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    kind: &'static str,
    role: String,
    width: f64,
    dash: Option<(f64, f64)>,
    v: Vec<f64>,
}

/// Value of an attribute; `tag` starts with a space.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
}

fn numbers(text: &str) -> Vec<f64> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect()
}

fn parse_svg(svg: &str) -> Vec<Item> {
    let mut items = Vec::new();
    for tag in svg.split("<path ").skip(1) {
        let tag = format!(" {}", &tag[..tag.find("/>").unwrap()]);
        let tag = tag.as_str();
        let role = attr(tag, "class").unwrap().to_string();
        let width: f64 = attr(tag, "stroke-width").unwrap().parse().unwrap();
        let dash = attr(tag, "stroke-dasharray").map(|d| {
            let n = numbers(d);
            (n[0], n[1])
        });
        let d = attr(tag, "d").unwrap();
        let dot = tag.contains("stroke-linecap");
        for part in d.split('M').filter(|p| !p.is_empty()) {
            let n = numbers(part);
            let (kind, v) = if dot {
                ("dot", vec![n[0], n[1]])
            } else if part.contains('L') {
                ("line", n)
            } else {
                // Mx yhWvHh-Wz
                ("rect", vec![n[0], n[1], n[2], n[3]])
            };
            items.push(Item {
                kind,
                role: role.clone(),
                width: if dot { 0.0 } else { width },
                dash,
                v,
            });
        }
    }
    items
}

fn role(r: Role) -> String {
    match r {
        Role::Line => "line",
        Role::Major => "major",
        Role::Accent => "accent",
    }
    .into()
}

fn ours(tpl: &str, w_mm: f64, h_mm: f64) -> Vec<Item> {
    let mm = |v: f64| v / PT_PER_MM;
    paper::marks(tpl, w_mm * PT_PER_MM, h_mm * PT_PER_MM, 0.0)
        .unwrap()
        .into_iter()
        .map(|m| match m {
            Mark::Line {
                a,
                b,
                role: r,
                width,
                dash,
                ..
            } => Item {
                kind: "line",
                role: role(r),
                width: mm(width),
                dash: dash.map(|d| (mm(d[0]), mm(d[1]))),
                v: vec![mm(a[0]), mm(a[1]), mm(b[0]), mm(b[1])],
            },
            // Dots: only the position counts (see above).
            Mark::Dot { at, .. } => Item {
                kind: "dot",
                role: "major".into(),
                width: 0.0,
                dash: None,
                v: vec![mm(at[0]), mm(at[1])],
            },
            Mark::Rect {
                min,
                size,
                role: r,
                width,
            } => Item {
                kind: "rect",
                role: role(r),
                width: mm(width),
                dash: None,
                v: vec![mm(min[0]), mm(min[1]), mm(size[0]), mm(size[1])],
            },
        })
        .collect()
}

fn same(a: &Item, b: &Item) -> bool {
    // The SVG rounds to three decimals.
    let close = |x: f64, y: f64| (x - y).abs() < 0.0015;
    a.kind == b.kind
        && a.role == b.role
        && close(a.width, b.width)
        && match (a.dash, b.dash) {
            (None, None) => true,
            (Some(x), Some(y)) => close(x.0, y.0) && close(x.1, y.1),
            _ => false,
        }
        && a.v.len() == b.v.len()
        && a.v.iter().zip(&b.v).all(|(x, y)| close(*x, *y))
}

fn size_mm(format: &str, orientation: &str) -> (f64, f64) {
    let (w, h) = match format {
        "A4" => (210.0, 297.0),
        "A5" => (148.0, 210.0),
        "A6" => (105.0, 148.0),
        "Letter" => (215.9, 279.4),
        other => panic!("Format {other}"),
    };
    if orientation == "landscape" {
        (h, w)
    } else {
        (w, h)
    }
}

#[test]
fn every_style_matches_the_generator_svg() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/paper");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let parts: Vec<&str> = name.splitn(3, '_').collect();
        let (w, h) = size_mm(parts[0], parts[1]);
        let tpl = parts[2].to_uppercase().replace('-', "_");
        let expected = parse_svg(&std::fs::read_to_string(&path).unwrap());
        let mut got = ours(&tpl, w, h);
        assert_eq!(expected.len(), got.len(), "{name}: Anzahl der Musterteile");
        for item in &expected {
            let at = got
                .iter()
                .position(|g| same(g, item))
                .unwrap_or_else(|| panic!("{name}: kein passendes Teil für {item:?}"));
            got.swap_remove(at);
        }
        checked += 1;
    }
    assert!(checked >= 20, "nur {checked} Golden-Dateien gefunden");
}

#[test]
fn dots_are_small_and_light_like_goodnotes() {
    let marks = paper::marks("DOTTED", 595.0, 842.0, 0.0).unwrap();
    let Some(Mark::Dot { r, role, .. }) = marks.first().copied() else {
        panic!("Punktraster ohne Punkte");
    };
    // 5 mm spacing → 0.22 mm diameter, light line color.
    assert!((2.0 * r / PT_PER_MM - 0.22).abs() < 1e-9);
    assert_eq!(role, Role::Line);
    // The dot grows with the spacing.
    let wide = paper::marks("DOTTED", 595.0, 842.0, 8.0 * PT_PER_MM).unwrap();
    let Some(Mark::Dot { r: r8, .. }) = wide.first().copied() else {
        panic!()
    };
    assert!((r8 / r - 8.0 / 5.0).abs() < 1e-9);
}
