//! Charts from linked tables (user request, 2026-11-08, for F21): select a range of a table and make a line,
//! column, scatter or pie chart from it, as in Excel. Like the table, the chart is an image element (older clients
//! show it as an image) with the link under `chart`; when the table data changes, the hosts redraw it. The legacy
//! Android "Diagramm" (an empty coordinate system to draw into) is something else.
use crate::{
    linked_table::{self, Grid, Rendered},
    model::{Element, Image},
    KritzelFile,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChartKind {
    Line,
    Bar,
    Scatter,
    Pie,
}

impl ChartKind {
    pub const ALL: [ChartKind; 4] = [Self::Line, Self::Bar, Self::Scatter, Self::Pie];

    pub fn label(self) -> &'static str {
        match self {
            Self::Line => "Linie",
            Self::Bar => "Säulen",
            Self::Scatter => "Punkte",
            Self::Pie => "Kreis",
        }
    }
}

/// Cell range including the first and last row and column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    pub r0: usize,
    pub c0: usize,
    pub r1: usize,
    pub c1: usize,
}

impl Range {
    /// Range between two cells, in any order.
    pub fn between(a: (usize, usize), b: (usize, usize)) -> Self {
        Self {
            r0: a.0.min(b.0),
            c0: a.1.min(b.1),
            r1: a.0.max(b.0),
            c1: a.1.max(b.1),
        }
    }

    pub fn whole<G: Grid + ?Sized>(grid: &G) -> Self {
        Self {
            r0: 0,
            c0: 0,
            r1: grid.row_count().max(1) - 1,
            c1: grid.columns().max(1) - 1,
        }
    }

    pub fn contains(&self, row: usize, col: usize) -> bool {
        (self.r0..=self.r1).contains(&row) && (self.c0..=self.c1).contains(&col)
    }
}

/// Link in the image element under `chart`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChartLink {
    /// ID of the table element on the same page.
    pub table: String,
    pub range: Range,
    pub kind: ChartKind,
    /// Width of the drawing in points, so the size on the page stays when redrawing.
    pub w: f64,
}

pub fn link_of(image: &Image) -> Option<ChartLink> {
    serde_json::from_value(image.extra.get("chart")?.clone()).ok()
}

pub fn is_chart(image: &Image) -> bool {
    image.extra.contains_key("chart")
}

/// One data series.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: String,
    pub values: Vec<Option<f64>>,
}

/// Data of a range: labels of the first column (as numbers if all are numbers) and series.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartData {
    pub categories: Vec<String>,
    pub x: Option<Vec<Option<f64>>>,
    pub series: Vec<Series>,
}

/// Reads a range like Excel: the first column holds labels, the others are series; a first row with text is the
/// header row with the series names. A single-column range is one series with a running number.
pub fn data<G: Grid + ?Sized>(grid: &G, range: Range) -> Result<ChartData, String> {
    let rows = grid.row_count();
    let cols = grid.columns();
    if rows == 0 || cols == 0 {
        return Err("Die Tabelle ist leer.".into());
    }
    let (r0, r1) = (range.r0.min(rows - 1), range.r1.min(rows - 1));
    let (c0, c1) = (range.c0.min(cols - 1), range.c1.min(cols - 1));
    let labels = c1 > c0;
    let value_cols: Vec<usize> = if labels {
        (c0 + 1..=c1).collect()
    } else {
        vec![c0]
    };
    let text = |r: usize, c: usize| grid.cell(r, c).trim();
    let header = value_cols
        .iter()
        .any(|&c| !text(r0, c).is_empty() && linked_table::parse_number(text(r0, c)).is_none());
    let first = if header { r0 + 1 } else { r0 };
    if first > r1 {
        return Err("Unter der Kopfzeile stehen keine Werte.".into());
    }
    let body: Vec<usize> = (first..=r1).collect();
    let categories: Vec<String> = body
        .iter()
        .enumerate()
        .map(|(i, &r)| {
            if labels {
                text(r, c0).to_owned()
            } else {
                (i + 1).to_string()
            }
        })
        .collect();
    let x = labels
        .then(|| {
            let values: Vec<Option<f64>> = body
                .iter()
                .map(|&r| linked_table::parse_number(text(r, c0)))
                .collect();
            let all = body
                .iter()
                .zip(&values)
                .all(|(&r, v)| v.is_some() || text(r, c0).is_empty());
            (all && values.iter().any(Option::is_some)).then_some(values)
        })
        .flatten();
    let series: Vec<Series> = value_cols
        .iter()
        .enumerate()
        .map(|(i, &c)| Series {
            name: if header && !text(r0, c).is_empty() {
                text(r0, c).to_owned()
            } else {
                format!("Reihe {}", i + 1)
            },
            values: body
                .iter()
                .map(|&r| linked_table::parse_number(text(r, c)))
                .collect(),
        })
        .collect();
    if !series.iter().any(|s| s.values.iter().any(Option::is_some)) {
        return Err("Im gewählten Bereich stehen keine Zahlen.".into());
    }
    Ok(ChartData {
        categories,
        x,
        series,
    })
}

const W: f64 = 480.0;
const H: f64 = 300.0;
const PALETTE: [&str; 6] = [
    "#2563EB", "#F59E0B", "#10B981", "#EF4444", "#8B5CF6", "#06B6D4",
];

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Round division of an axis: step size and first/last tick.
fn nice_ticks(min: f64, max: f64) -> (f64, f64, f64) {
    let (min, max) = if (max - min).abs() < 1e-12 {
        (min - 1.0, max + 1.0)
    } else {
        (min, max)
    };
    let raw = (max - min) / 5.0;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|f| f * mag)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * mag);
    (
        (min / step).floor() * step,
        (max / step).ceil() * step,
        step,
    )
}

/// Number with the decimal separator of the UI language, as many digits as the step size needs.
fn number(value: f64, step: f64) -> String {
    let decimals = if step >= 1.0 {
        0
    } else {
        (-step.log10()).ceil().clamp(0.0, 6.0) as usize
    };
    let text = format!("{value:.decimals$}");
    let text = if text == "-0" { "0".into() } else { text };
    crate::locale::decimal(&text)
}

fn shorten(label: &str, max: usize) -> String {
    if label.chars().count() > max {
        let cut: String = label.chars().take(max - 1).collect();
        format!("{cut}…")
    } else {
        label.to_owned()
    }
}

/// Draws the chart (480 × 300 points) as SVG.
pub fn render_svg(data: &ChartData, kind: ChartKind, font: &str) -> Rendered {
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" font-family="{}" font-size="11"><rect x="0.5" y="0.5" width="{}" height="{}" rx="8" fill="#FFFFFF" stroke="#D5DBE3"/>"##,
        escape(font),
        W - 1.0,
        H - 1.0
    );
    // Legend at the top: series, for a pie chart the labels.
    let legend: Vec<String> = if kind == ChartKind::Pie {
        data.categories.clone()
    } else {
        data.series.iter().map(|s| s.name.clone()).collect()
    };
    let mut lx = 16.0;
    for (i, name) in legend.iter().enumerate().take(8) {
        let name = shorten(name, 18);
        svg.push_str(&format!(
            r##"<rect x="{lx}" y="13" width="10" height="10" rx="2" fill="{}"/><text x="{}" y="22" fill="#3A4350">{}</text>"##,
            PALETTE[i % PALETTE.len()],
            lx + 14.0,
            escape(&name)
        ));
        lx += 26.0 + name.chars().count() as f64 * 6.2;
        if lx > W - 60.0 {
            break;
        }
    }
    if kind == ChartKind::Pie {
        pie(&mut svg, data);
        svg.push_str("</svg>");
        return Rendered {
            svg,
            width: W,
            height: H,
        };
    }
    let (left, right, top, bottom) = (52.0, W - 16.0, 40.0, H - 34.0);
    let values = data
        .series
        .iter()
        .flat_map(|s| s.values.iter().flatten().copied());
    let (mut lo, mut hi) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
        (a.min(v), b.max(v))
    });
    if kind == ChartKind::Bar || lo > 0.0 && lo < hi * 0.5 {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    let (y0, y1, ystep) = nice_ticks(lo, hi);
    let py = |v: f64| bottom - (v - y0) / (y1 - y0) * (bottom - top);
    let mut tick = y0;
    while tick <= y1 + ystep * 0.5 {
        let y = py(tick);
        svg.push_str(&format!(
            r##"<line x1="{left}" y1="{y}" x2="{right}" y2="{y}" stroke="{}"/><text x="{}" y="{}" fill="#6B7480" text-anchor="end">{}</text>"##,
            if tick.abs() < ystep * 1e-6 { "#9AA4B1" } else { "#E6EAEF" },
            left - 6.0,
            y + 4.0,
            number(tick, ystep)
        ));
        tick += ystep;
    }
    let n = data.categories.len().max(1);
    // x position: numbers for scatter and line charts with numbers in the first column, otherwise evenly spaced.
    let numeric_x = matches!(kind, ChartKind::Scatter | ChartKind::Line)
        .then_some(data.x.as_ref())
        .flatten();
    let (x0, x1, xstep) = match numeric_x {
        Some(xs) => {
            let (a, b) = xs
                .iter()
                .flatten()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(*v), b.max(*v))
                });
            nice_ticks(a, b)
        }
        None => (0.0, n as f64, 1.0),
    };
    let px = |i: usize| -> Option<f64> {
        match numeric_x {
            Some(xs) => xs[i].map(|v| left + (v - x0) / (x1 - x0) * (right - left)),
            None => Some(left + (i as f64 + 0.5) / n as f64 * (right - left)),
        }
    };
    if numeric_x.is_some() {
        let mut tick = x0;
        while tick <= x1 + xstep * 0.5 {
            let x = left + (tick - x0) / (x1 - x0) * (right - left);
            svg.push_str(&format!(
                r##"<line x1="{x}" y1="{bottom}" x2="{x}" y2="{}" stroke="#9AA4B1"/><text x="{x}" y="{}" fill="#6B7480" text-anchor="middle">{}</text>"##,
                bottom + 4.0,
                bottom + 17.0,
                number(tick, xstep)
            ));
            tick += xstep;
        }
    } else {
        let every = (n / 10).max(1);
        for (i, label) in data.categories.iter().enumerate().step_by(every) {
            if let Some(x) = px(i) {
                svg.push_str(&format!(
                    r##"<text x="{x}" y="{}" fill="#6B7480" text-anchor="middle">{}</text>"##,
                    bottom + 17.0,
                    escape(&shorten(label, 12))
                ));
            }
        }
    }
    svg.push_str(&format!(
        r##"<line x1="{left}" y1="{top}" x2="{left}" y2="{bottom}" stroke="#9AA4B1"/>"##
    ));
    let count = data.series.len().max(1);
    for (s, series) in data.series.iter().enumerate() {
        let color = PALETTE[s % PALETTE.len()];
        match kind {
            ChartKind::Bar => {
                let slot = (right - left) / n as f64;
                let bar = (slot * 0.7 / count as f64).max(1.0);
                for (i, v) in series.values.iter().enumerate() {
                    let Some(v) = v else { continue };
                    let x = left + i as f64 * slot + slot * 0.15 + s as f64 * bar;
                    let (ya, yb) = (py(v.max(0.0).max(y0)), py(v.min(0.0).max(y0)));
                    svg.push_str(&format!(
                        r##"<rect x="{x}" y="{ya}" width="{}" height="{}" rx="1.5" fill="{color}"/>"##,
                        bar - 1.0,
                        (yb - ya).max(0.5)
                    ));
                }
            }
            ChartKind::Line | ChartKind::Scatter => {
                let points: Vec<Option<(f64, f64)>> = series
                    .values
                    .iter()
                    .enumerate()
                    .map(|(i, v)| Some((px(i)?, py((*v)?))))
                    .collect();
                if kind == ChartKind::Line {
                    // Gaps (empty cells) interrupt the line.
                    for run in points.split(Option::is_none) {
                        let path: Vec<String> = run
                            .iter()
                            .flatten()
                            .map(|(x, y)| format!("{x:.2},{y:.2}"))
                            .collect();
                        if path.len() > 1 {
                            svg.push_str(&format!(
                                r##"<polyline points="{}" fill="none" stroke="{color}" stroke-width="2.2" stroke-linejoin="round" stroke-linecap="round"/>"##,
                                path.join(" ")
                            ));
                        }
                    }
                }
                let radius = if kind == ChartKind::Scatter { 3.6 } else { 2.6 };
                for (x, y) in points.iter().flatten() {
                    svg.push_str(&format!(
                        r##"<circle cx="{x:.2}" cy="{y:.2}" r="{radius}" fill="{color}" stroke="#FFFFFF" stroke-width="1"/>"##
                    ));
                }
            }
            ChartKind::Pie => {}
        }
    }
    svg.push_str("</svg>");
    Rendered {
        svg,
        width: W,
        height: H,
    }
}

/// Pie from the first series; negative and empty values do not count.
fn pie(svg: &mut String, data: &ChartData) {
    let Some(series) = data.series.first() else {
        return;
    };
    let values: Vec<f64> = series
        .values
        .iter()
        .map(|v| v.unwrap_or(0.0).max(0.0))
        .collect();
    let total: f64 = values.iter().sum();
    if total <= 0.0 {
        return;
    }
    let (cx, cy, r) = (
        W / 2.0,
        40.0 + (H - 40.0) / 2.0 - 6.0,
        (H - 40.0) / 2.0 - 16.0,
    );
    let mut angle = -std::f64::consts::FRAC_PI_2;
    for (i, v) in values.iter().enumerate() {
        if *v <= 0.0 {
            continue;
        }
        let sweep = v / total * std::f64::consts::TAU;
        let color = PALETTE[i % PALETTE.len()];
        if sweep >= std::f64::consts::TAU - 1e-9 {
            svg.push_str(&format!(
                r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{color}"/>"##
            ));
        } else {
            let (x0, y0) = (cx + r * angle.cos(), cy + r * angle.sin());
            let end = angle + sweep;
            let (x1, y1) = (cx + r * end.cos(), cy + r * end.sin());
            svg.push_str(&format!(
                r##"<path d="M{cx},{cy} L{x0:.2},{y0:.2} A{r},{r} 0 {} 1 {x1:.2},{y1:.2} Z" fill="{color}" stroke="#FFFFFF" stroke-width="1.5"/>"##,
                u8::from(sweep > std::f64::consts::PI)
            ));
        }
        let mid = angle + sweep / 2.0;
        if sweep > 0.25 {
            svg.push_str(&format!(
                r##"<text x="{:.2}" y="{:.2}" fill="#FFFFFF" font-weight="600" text-anchor="middle">{} %</text>"##,
                cx + r * 0.62 * mid.cos(),
                cy + r * 0.62 * mid.sin() + 4.0,
                number(v / total * 100.0, 1.0)
            ));
        }
        angle += sweep;
    }
}

/// Charts that refer to a table.
pub fn charts_of<'a>(elements: &'a [Element], table: &str) -> Vec<&'a Image> {
    elements
        .iter()
        .filter_map(|e| match e {
            Element::Image(image) if link_of(image).is_some_and(|link| link.table == table) => {
                Some(image)
            }
            _ => None,
        })
        .collect()
}

/// Inserts a drawn chart at `at` (top left corner), with size `size` points.
#[allow(clippy::too_many_arguments)]
pub fn insert(
    file: &mut KritzelFile,
    page: &str,
    id: &str,
    link: ChartLink,
    png: Vec<u8>,
    pixels: (u32, u32),
    size: (f64, f64),
    at: (f64, f64),
) -> Result<(), String> {
    crate::assets::insert_image(file, page, id, "png", png, pixels)?;
    let image = file
        .pages
        .get_mut(page)
        .and_then(|p| {
            p.elements.iter_mut().find_map(|e| match e {
                Element::Image(i) if i.id == id => Some(i),
                _ => None,
            })
        })
        .ok_or("Diagramm nicht gefunden.")?;
    (image.x, image.y, image.w, image.h) = (at.0, at.1, size.0, size.1);
    image.extra.insert(
        "chart".into(),
        serde_json::to_value(link).map_err(|e| e.to_string())?,
    );
    Ok(())
}

/// New image of a chart (new file name so undo shows the old state); size and position stay,
/// `link` may change the type or range.
pub fn update(
    file: &mut KritzelFile,
    page: &str,
    id: &str,
    mut link: ChartLink,
    png: Vec<u8>,
    size: (f64, f64),
) -> Result<(), String> {
    let mut version = 2;
    while file.entry(&format!("images/{id}-v{version}.png")).is_some() {
        version += 1;
    }
    let name = format!("{id}-v{version}.png");
    let image = file
        .pages
        .get_mut(page)
        .and_then(|p| {
            p.elements.iter_mut().find_map(|e| match e {
                Element::Image(i) if i.id == id => Some(i),
                _ => None,
            })
        })
        .ok_or("Diagramm nicht gefunden.")?;
    let old = link_of(image).ok_or("Das Bild ist kein Diagramm.")?;
    let k = if old.w > 0.0 { image.w / old.w } else { 1.0 };
    image.w = size.0 * k;
    image.h = size.1 * k;
    image.file = name.clone();
    link.w = size.0;
    image.extra.insert(
        "chart".into(),
        serde_json::to_value(link).map_err(|e| e.to_string())?,
    );
    file.set_entry(&format!("images/{name}"), png);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linked_table::Csv;

    fn grid(text: &str) -> Csv {
        Csv::parse(text.as_bytes()).unwrap()
    }

    #[test]
    fn ranges_read_like_excel_with_header_labels_and_numeric_x() {
        let csv = grid("Zeit;Spannung;Strom\n0;1,5;12\n0,5;1,62;\n1;1,71;13,9\n");
        let all = data(&csv, Range::whole(&csv)).unwrap();
        assert_eq!(all.categories, ["0", "0,5", "1"]);
        assert_eq!(all.x, Some(vec![Some(0.0), Some(0.5), Some(1.0)]));
        assert_eq!(all.series.len(), 2);
        assert_eq!(all.series[0].name, "Spannung");
        assert_eq!(all.series[1].values, [Some(12.0), None, Some(13.9)]);
        // Only the voltage, without a header row: one series with a running number.
        let one = data(&csv, Range::between((1, 1), (3, 1))).unwrap();
        assert_eq!(
            (one.categories.len(), one.series[0].name.as_str()),
            (3, "Reihe 1")
        );
        assert!(data(&grid("a;b\nx;y\n"), Range::whole(&grid("a;b\nx;y\n"))).is_err());
        assert_eq!(
            Range::between((3, 2), (1, 0)),
            Range {
                r0: 1,
                c0: 0,
                r1: 3,
                c1: 2
            }
        );
    }

    #[test]
    fn every_kind_draws_valid_svg_with_ticks_and_legend() {
        let csv = grid("Monat;Umsatz;Kosten\nJan;10;4\nFeb;12,5;6\nMär;9;7\n");
        let chart = data(&csv, Range::whole(&csv)).unwrap();
        for kind in ChartKind::ALL {
            let out = render_svg(&chart, kind, "Inter");
            assert!(
                out.svg.starts_with("<svg") && out.svg.ends_with("</svg>"),
                "{kind:?}"
            );
            assert!(
                out.svg.contains("Umsatz") || kind == ChartKind::Pie,
                "{kind:?}"
            );
            let doc = out.svg.matches('<').count();
            assert!(doc > 10, "{kind:?}");
        }
        assert!(render_svg(&chart, ChartKind::Bar, "Inter")
            .svg
            .contains("<rect x="));
        assert!(render_svg(&chart, ChartKind::Pie, "Inter")
            .svg
            .contains(" %</text>"));
        assert_eq!(nice_ticks(0.0, 12.5), (0.0, 12.5, 2.5));
        assert_eq!(nice_ticks(0.0, 13.0), (0.0, 15.0, 5.0));
        assert_eq!(number(2.5, 0.5), "2,5");
    }

    #[test]
    fn charts_insert_next_to_the_table_and_keep_their_size_when_redrawn() {
        let mut file = KritzelFile::new(
            serde_json::from_value(serde_json::json!({"id":"n","title":"T","pages":[{"id":"p","w":595,"h":842,"tpl":"BLANK"}]}))
                .unwrap(),
        );
        let link = ChartLink {
            table: "tbl".into(),
            range: Range {
                r0: 0,
                c0: 0,
                r1: 3,
                c1: 2,
            },
            kind: ChartKind::Line,
            w: W,
        };
        insert(
            &mut file,
            "p",
            "ch",
            link.clone(),
            vec![1],
            (1, 1),
            (240.0, 150.0),
            (300.0, 40.0),
        )
        .unwrap();
        let Element::Image(image) = &file.pages["p"].elements[0] else {
            panic!()
        };
        assert_eq!(
            (image.x, image.y, image.w, image.h),
            (300.0, 40.0, 240.0, 150.0)
        );
        assert_eq!(charts_of(&file.pages["p"].elements, "tbl").len(), 1);
        let bar = ChartLink {
            kind: ChartKind::Bar,
            ..link_of(image).unwrap()
        };
        update(&mut file, "p", "ch", bar, vec![2], (W, H)).unwrap();
        let Element::Image(image) = &file.pages["p"].elements[0] else {
            panic!()
        };
        assert_eq!(
            (image.w, image.h, image.file.as_str()),
            (240.0, 150.0, "ch-v2.png")
        );
        assert_eq!(link_of(image).unwrap().kind, ChartKind::Bar);
    }
}
