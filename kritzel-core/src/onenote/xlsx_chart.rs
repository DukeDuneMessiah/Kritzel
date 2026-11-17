//! Charts of an Excel workbook (`xl/charts/chart*.xml`): type and cell range, so the OneNote import can rebuild them as
//! a Kritzel chart ([`crate::chart`]). Only the type and references (`<c:f>`) are read, no styling.
use crate::chart::{ChartKind, Range};
use std::io::Read;

/// Type of an Excel chart in Kritzel. Area and doughnut charts become line and pie respectively.
fn kind_of(tag: &str) -> Option<ChartKind> {
    Some(match tag {
        "scatterChart" | "bubbleChart" => ChartKind::Scatter,
        "lineChart" | "line3DChart" | "areaChart" | "area3DChart" | "radarChart" => ChartKind::Line,
        "barChart" | "bar3DChart" => ChartKind::Bar,
        "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart" => ChartKind::Pie,
        _ => return None,
    })
}

/// Reference `Sheet1!$A$1:$B$3` or `'Mein Blatt'!$A$1` → (sheet, range).
fn parse_ref(text: &str) -> Option<(String, Range)> {
    let (sheet, cells) = text.rsplit_once('!')?;
    let sheet = sheet.trim().trim_matches('\'').replace("''", "'");
    let cells = cells.replace('$', "");
    let (a, b) = cells.split_once(':').unwrap_or((&cells, &cells));
    let a = crate::linked_table::xlsx::cell_ref(a.trim())?;
    let b = crate::linked_table::xlsx::cell_ref(b.trim())?;
    Some((sheet, Range::between(a, b)))
}

fn union(a: Range, b: Range) -> Range {
    Range {
        r0: a.r0.min(b.r0),
        c0: a.c0.min(b.c0),
        r1: a.r1.max(b.r1),
        c1: a.c1.max(b.c1),
    }
}

/// Charts of the workbook that refer to `sheet` (if none is given: all), in file order.
/// Damaged parts are skipped; never an error.
pub fn spreadsheet_charts(xlsx: &[u8], sheet: Option<&str>) -> Vec<(ChartKind, Range)> {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(xlsx)) else {
        return vec![];
    };
    let mut names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| n.starts_with("xl/charts/chart") && n.ends_with(".xml"))
        .collect();
    names.sort_by(|a, b| super::natural_cmp(a, b));
    let mut out = Vec::new();
    for name in names {
        let mut text = String::new();
        let Ok(mut entry) = zip.by_name(&name) else {
            continue;
        };
        // Chart XML is small; more than 8 MB would be a broken or foreign file.
        if entry.size() > 8 << 20 || entry.read_to_string(&mut text).is_err() {
            continue;
        }
        let Ok(doc) = roxmltree::Document::parse(&text) else {
            continue;
        };
        let Some(kind) = doc.descendants().find_map(|n| {
            n.is_element()
                .then(|| kind_of(n.tag_name().name()))
                .flatten()
        }) else {
            continue;
        };
        let mut range: Option<Range> = None;
        for f in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "f")
        {
            let Some((ref_sheet, r)) = f.text().and_then(parse_ref) else {
                continue;
            };
            if sheet.is_some_and(|s| !s.eq_ignore_ascii_case(&ref_sheet)) {
                continue;
            }
            range = Some(range.map_or(r, |old| union(old, r)));
        }
        if let Some(range) = range {
            out.push((kind, range));
        }
    }
    out
}

/// Small workbook as from OneNote "Einfügen › Tabelle › Neue Excel-Tabelle" (Insert › Table › New Excel spreadsheet):
/// measurements A1:B4 and a scatter chart.
#[cfg(any(test, feature = "test-data"))]
pub fn sample_with_chart() -> Vec<u8> {
    use std::io::Write;
    let files = [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="x" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><v>3.5</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="B3"><v>3</v></c></row><row r="4"><c r="A4"><v>4</v></c><c r="B4"><v>5</v></c></row></sheetData></worksheet>"#,
        ),
        (
            "xl/charts/chart1.xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:scatterChart><c:ser><c:xVal><c:numRef><c:f>Sheet1!$A$1:$A$4</c:f></c:numRef></c:xVal><c:yVal><c:numRef><c:f>Sheet1!$B$1:$B$4</c:f></c:numRef></c:yVal></c:ser></c:scatterChart></c:plotArea></c:chart></c:chartSpace>"#,
        ),
    ];
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, text) in files {
        let _ = out.start_file(name, options);
        let _ = out.write_all(text.as_bytes());
    }
    out.finish()
        .map(std::io::Cursor::into_inner)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezuege_mit_blatt_und_dollar() {
        assert_eq!(
            parse_ref("Sheet1!$A$1:$A$3"),
            Some(("Sheet1".into(), Range::between((0, 0), (2, 0))))
        );
        assert_eq!(
            parse_ref("'Mein ''Blatt'!$B$2"),
            Some(("Mein 'Blatt".into(), Range::between((1, 1), (1, 1))))
        );
        assert_eq!(parse_ref("A1"), None);
    }

    #[test]
    fn punktdiagramm_der_mappe_wird_gefunden() {
        let book = sample_with_chart();
        assert_eq!(
            spreadsheet_charts(&book, Some("Sheet1")),
            vec![(ChartKind::Scatter, Range::between((0, 0), (3, 1)))]
        );
        assert!(spreadsheet_charts(&book, Some("Anderes")).is_empty());
        assert!(spreadsheet_charts(b"kein zip", None).is_empty());
    }
}
