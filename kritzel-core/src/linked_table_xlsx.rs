//! XLSX for linked tables: reads one worksheet and writes back only changed cells. All other
//! parts of the workbook (further sheets, formatting, charts, macros) are copied unchanged; in the changed
//! sheet the rest of the XML text is kept character for character. Formulas with simple math are computed by
//! Kritzel itself (`linked_table_formula.rs`), which writes the new results along; Excel recomputes on the next
//! open anyway (`fullCalcOnLoad`). Shared master cells and array formulas stay locked.
use super::formula::{self, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Write};

/// Formula of a cell.
#[derive(Clone, Debug, PartialEq)]
struct Formula {
    /// File form without `=` (for shared formulas shifted for this cell).
    text: String,
    /// Parsed formula; `None` for array formulas and formulas outside simple math.
    expr: Option<formula::Expr>,
    /// Not editable in Kritzel (master cell of a shared formula, array or data table).
    fixed: bool,
    /// Result stored by Excel.
    cached: Value,
}

/// Position of an element in the XML text.
type Span = std::ops::Range<usize>;

const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// Largest range that is read and displayed.
const MAX_ROWS: usize = 10_000;
const MAX_COLS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    Plain,
    Date { time: bool },
    Percent,
}

/// A worksheet of an XLSX workbook with the changes since reading.
#[derive(Clone, Debug, PartialEq)]
pub struct Xlsx {
    bytes: Vec<u8>,
    workbook: String,
    sheet_path: String,
    sheet_xml: String,
    /// Name of the read sheet and of all sheets of the workbook.
    pub sheet: String,
    pub sheets: Vec<String>,
    rows: Vec<Vec<String>>,
    formulas: HashMap<(usize, usize), Formula>,
    /// Values of the cells for computation (numbers unrounded, dates as serial numbers).
    raw: HashMap<(usize, usize), Value>,
    /// Newly computed formula results that differ from the stored result.
    results: BTreeMap<(usize, usize), Value>,
    /// Formulas added or removed: Excel's calculation chain (`calcChain.xml`) no longer fits.
    formulas_changed: bool,
    /// Style index per existing cell, so changes keep the formatting.
    styles: HashMap<(usize, usize), String>,
    style_kinds: Vec<Style>,
    date1904: bool,
    changes: BTreeMap<(usize, usize), String>,
}

/// The formula computation's access to the sheet.
struct Sheet<'a>(&'a Xlsx);

impl formula::Cells for Sheet<'_> {
    fn raw(&self, row: usize, col: usize) -> Value {
        match self.0.formulas.get(&(row, col)) {
            Some(f) => f.cached.clone(),
            None => self.0.raw.get(&(row, col)).cloned().unwrap_or(Value::Empty),
        }
    }
    fn formula(&self, row: usize, col: usize) -> Option<&formula::Expr> {
        self.0.formulas.get(&(row, col))?.expr.as_ref()
    }
    fn used(&self) -> (usize, usize) {
        (self.0.row_count(), self.0.columns())
    }
}

fn error_code(text: &str) -> &'static str {
    match text {
        "#DIV/0!" => formula::DIV0,
        "#NUM!" => formula::NUM,
        "#N/A" => "#N/A",
        "#REF!" => "#REF!",
        "#NAME?" => "#NAME?",
        "#NULL!" => "#NULL!",
        _ => formula::VALUE,
    }
}

/// Value in the file's format: (`t` attribute, text in `<v>`).
fn value_xml(value: &Value) -> (Option<&'static str>, String) {
    match value {
        Value::Empty => (None, "0".into()),
        Value::Number(n) => (None, format!("{n}")),
        Value::Text(t) => (Some("str"), escape(t)),
        Value::Bool(b) => (Some("b"), if *b { "1" } else { "0" }.into()),
        Value::Error(code) => (Some("e"), escape(code)),
    }
}

/// Start tag of a cell with a new `t` attribute (none for numbers).
fn with_type(start: &str, kind: Option<&str>) -> String {
    let mut out = String::with_capacity(start.len() + 10);
    let mut rest = start;
    // Remove an existing ` t="…"`.
    while let Some(at) = rest.find(" t=\"") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 4..];
        rest = after.find('"').map_or("", |end| &after[end + 1..]);
    }
    out.push_str(rest);
    if let Some(kind) = kind {
        let end = if out.ends_with("/>") {
            out.len() - 2
        } else {
            out.len() - 1
        };
        out.insert_str(end, &format!(r#" t="{kind}""#));
    }
    out
}

/// Replaces the result of an existing formula cell; formula, style and everything else stay.
fn patch_value(element: &str, value: &Value) -> String {
    let Some(tag_end) = element.find('>') else {
        return element.to_owned();
    };
    let (kind, text) = value_xml(value);
    let start = with_type(&element[..=tag_end], kind);
    let body = &element[tag_end + 1..];
    let new_v = format!("<v>{text}</v>");
    let body = if let (Some(a), Some(b)) = (body.find("<v>"), body.find("</v>")) {
        format!("{}{new_v}{}", &body[..a], &body[b + 4..])
    } else if let Some(a) = body.find("<v/>") {
        format!("{}{new_v}{}", &body[..a], &body[a + 4..])
    } else if let Some(a) = body.find("</f>") {
        format!("{}{new_v}{}", &body[..a + 4], &body[a + 4..])
    } else if let Some(f) = body.find("<f") {
        match body[f..].find("/>") {
            Some(e) => format!("{}{new_v}{}", &body[..f + e + 2], &body[f + e + 2..]),
            None => return element.to_owned(),
        }
    } else {
        return element.to_owned();
    };
    format!("{start}{body}")
}

/// Removes elements matched by `hit` (for the calculation chain).
fn remove_elements(xml: &str, hit: impl Fn(roxmltree::Node) -> bool) -> String {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return xml.to_owned();
    };
    let mut ranges: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && hit(*n))
        .map(|n| n.range())
        .collect();
    ranges.sort_by_key(|r| std::cmp::Reverse(r.start));
    let mut out = xml.to_owned();
    for r in ranges {
        out.replace_range(r, "");
    }
    out
}

/// Maximum uncompressed bytes read from a single XML entry in an XLSX archive (defeats ZIP bombs).
const MAX_XML_BYTES: u64 = 32 * 1024 * 1024;

fn read_entry(
    zip: &mut zip::ZipArchive<Cursor<&[u8]>>,
    name: &str,
) -> Result<Option<String>, String> {
    let file = match zip.by_name(name) {
        Ok(file) => file,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_XML_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| format!("{name} ist kein gültiger Text."))?;
    if bytes.len() as u64 > MAX_XML_BYTES {
        return Err("Die Excel-Datei ist zu gross.".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("{name} ist kein gültiger Text."))?;
    Ok(Some(text))
}

fn parse(text: &str) -> Result<roxmltree::Document<'_>, String> {
    roxmltree::Document::parse(text).map_err(|e| format!("Die Excel-Datei ist beschädigt: {e}"))
}

/// `B3` → (2, 1).
pub fn cell_ref(text: &str) -> Option<(usize, usize)> {
    let split = text.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = text.split_at(split);
    if letters.is_empty() || !letters.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let col = letters.chars().try_fold(0usize, |acc, c| {
        acc.checked_mul(26)?
            .checked_add((c.to_ascii_uppercase() as u8 - b'A') as usize + 1)
    })? - 1;
    let row = digits.parse::<usize>().ok()?.checked_sub(1)?;
    Some((row, col))
}

fn ref_name(row: usize, col: usize) -> String {
    let mut name = String::new();
    let mut c = col;
    loop {
        name.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    format!("{name}{}", row + 1)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Text of an `<si>` or `<is>`: all `<t>` except phonetic text (`rPh`).
fn rich_text(node: roxmltree::Node) -> String {
    node.descendants()
        .filter(|n| n.has_tag_name("t") && !n.ancestors().any(|a| a.has_tag_name("rPh")))
        .filter_map(|n| n.text())
        .collect()
}

fn is_date_code(code: &str) -> (bool, bool) {
    let mut plain = String::new();
    let mut quoted = false;
    let mut bracket = false;
    for c in code.chars() {
        match c {
            '"' => quoted = !quoted,
            '[' if !quoted => bracket = true,
            ']' if !quoted => bracket = false,
            c if !quoted && !bracket => plain.push(c.to_ascii_lowercase()),
            _ => {}
        }
    }
    let date = plain.contains('y') || plain.contains('d');
    (date, date && plain.contains('h'))
}

fn style_kinds(styles: Option<&str>) -> Vec<Style> {
    let Some(doc) = styles.and_then(|s| roxmltree::Document::parse(s).ok()) else {
        return Vec::new();
    };
    let custom: HashMap<u32, String> = doc
        .descendants()
        .filter(|n| n.has_tag_name("numFmt"))
        .filter_map(|n| {
            Some((
                n.attribute("numFmtId")?.parse().ok()?,
                n.attribute("formatCode")?.to_owned(),
            ))
        })
        .collect();
    let Some(xfs) = doc.descendants().find(|n| n.has_tag_name("cellXfs")) else {
        return Vec::new();
    };
    xfs.children()
        .filter(|n| n.has_tag_name("xf"))
        .map(|xf| {
            let id: u32 = xf
                .attribute("numFmtId")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            match (id, custom.get(&id)) {
                (9 | 10, _) => Style::Percent,
                (14..=17, _) => Style::Date { time: false },
                (22, _) => Style::Date { time: true },
                (_, Some(code)) if code.contains('%') => Style::Percent,
                (_, Some(code)) => match is_date_code(code) {
                    (true, time) => Style::Date { time },
                    _ => Style::Plain,
                },
                _ => Style::Plain,
            }
        })
        .collect()
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn epoch(date1904: bool) -> i64 {
    if date1904 {
        days_from_civil(1904, 1, 1)
    } else {
        days_from_civil(1899, 12, 30)
    }
}

/// Number as in a spreadsheet, without rounding noise; decimal comma in German (`locale`).
fn show_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    let text = format!("{value:.10}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    // Do not show computation noise like -0.000000000000004 as "-0".
    if text == "-0" {
        return "0".into();
    }
    crate::locale::decimal(text)
}

/// Parses an entered number (`2,5`, `1.234,5`, `2.5`, `-3`). `None` for text.
pub(crate) fn input_number(text: &str) -> Option<f64> {
    let t = text
        .trim()
        .replace(['\u{a0}', ' ', '\''], "")
        .replace('−', "-");
    if t.is_empty()
        || !t.chars().any(|c| c.is_ascii_digit())
        || !t
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+' | 'e' | 'E'))
    {
        return None;
    }
    let t = if t.contains(',') {
        t.replace('.', "").replace(',', ".")
    } else {
        t
    };
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn input_date(text: &str, date1904: bool) -> Option<f64> {
    let (date, time) = match text.trim().split_once(' ') {
        Some((d, t)) => (d, Some(t.trim())),
        None => (text.trim(), None),
    };
    let mut parts = date.split('.');
    let d: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let y: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut serial = (days_from_civil(y, m, d) - epoch(date1904)) as f64;
    if let Some(time) = time {
        let (h, min) = time.split_once(':')?;
        let (h, min): (f64, f64) = (h.parse().ok()?, min.parse().ok()?);
        serial += (h * 60.0 + min) / 1440.0;
    }
    Some(serial)
}

impl Xlsx {
    /// Reads the sheet `sheet` (or the first visible one).
    pub fn parse(bytes: &[u8], sheet: Option<&str>) -> Result<Self, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|_| "Die Datei ist keine Excel-Mappe (XLSX).".to_string())?;
        let workbook = read_entry(&mut zip, "xl/workbook.xml")?
            .ok_or("Die Excel-Mappe hat kein Arbeitsmappen-Verzeichnis.")?;
        let rels = read_entry(&mut zip, "xl/_rels/workbook.xml.rels")?
            .ok_or("Die Excel-Mappe hat keine Blattverweise.")?;
        let (sheets, target, name, date1904) = {
            let doc = parse(&workbook)?;
            let rels = parse(&rels)?;
            let date1904 = doc
                .descendants()
                .find(|n| n.has_tag_name("workbookPr"))
                .and_then(|n| n.attribute("date1904"))
                .is_some_and(|v| v == "1" || v == "true");
            let all: Vec<_> = doc
                .descendants()
                .filter(|n| n.has_tag_name("sheet"))
                .filter_map(|n| {
                    Some((
                        n.attribute("name")?.to_owned(),
                        n.attribute((REL_NS, "id"))?.to_owned(),
                        n.attribute("state").is_some_and(|s| s != "visible"),
                    ))
                })
                .collect();
            let chosen = match sheet {
                Some(wanted) => all.iter().find(|s| s.0 == wanted),
                None => all.iter().find(|s| !s.2).or(all.first()),
            }
            .ok_or("Das Tabellenblatt gibt es in der Mappe nicht.")?;
            let target = rels
                .descendants()
                .find(|n| n.has_tag_name("Relationship") && n.attribute("Id") == Some(&chosen.1))
                .and_then(|n| n.attribute("Target"))
                .ok_or("Das Tabellenblatt hat keinen Verweis.")?;
            let target = match target.strip_prefix('/') {
                Some(absolute) => absolute.to_owned(),
                None => format!("xl/{target}"),
            };
            (
                all.iter().map(|s| s.0.clone()).collect::<Vec<_>>(),
                target,
                chosen.0.clone(),
                date1904,
            )
        };
        let sheet_xml = read_entry(&mut zip, &target)?.ok_or("Das Tabellenblatt fehlt.")?;
        let shared: Vec<String> = match read_entry(&mut zip, "xl/sharedStrings.xml")? {
            Some(text) => parse(&text)?
                .root_element()
                .children()
                .filter(|n| n.has_tag_name("si"))
                .map(rich_text)
                .collect(),
            None => Vec::new(),
        };
        let style_kinds = style_kinds(read_entry(&mut zip, "xl/styles.xml")?.as_deref());
        let mut book = Self {
            bytes: bytes.to_vec(),
            workbook,
            sheet_path: target,
            sheet_xml,
            sheet: name,
            sheets,
            rows: Vec::new(),
            formulas: HashMap::new(),
            raw: HashMap::new(),
            results: BTreeMap::new(),
            formulas_changed: false,
            styles: HashMap::new(),
            style_kinds,
            date1904,
            changes: BTreeMap::new(),
        };
        book.read_cells(&shared)?;
        // If another program (or Kritzel without computation) wrote last, the stored results may be outdated:
        // then show fresh ones right away. The file stays untouched without a change of its own.
        let stale = parse(&book.workbook)?
            .descendants()
            .find(|n| n.has_tag_name("calcPr"))
            .and_then(|n| n.attribute("fullCalcOnLoad"))
            .is_some_and(|v| v == "1" || v == "true");
        if stale {
            book.recalc();
        }
        Ok(book)
    }

    /// Recomputes all formulas and updates the display of the formula cells.
    fn recalc(&mut self) {
        let cells: Vec<_> = self.formulas.keys().copied().collect();
        let results = formula::evaluate_all(&Sheet(self), &cells);
        self.results.clear();
        for ((r, c), result) in results {
            let Some(f) = self.formulas.get(&(r, c)) else {
                continue;
            };
            let value = result.unwrap_or_else(|| f.cached.clone());
            if value != f.cached {
                self.results.insert((r, c), value.clone());
            }
            let text = self.display(&value, (r, c));
            self.put(r, c, text);
        }
    }

    fn display(&self, value: &Value, cell: (usize, usize)) -> String {
        match value {
            Value::Empty => String::new(),
            Value::Number(n) => self.show(
                *n,
                self.style_of(self.styles.get(&cell).map(String::as_str)),
            ),
            Value::Text(t) => t.clone(),
            Value::Bool(b) => if *b { "WAHR" } else { "FALSCH" }.into(),
            Value::Error(code) => formula::error_label(code).into(),
        }
    }

    fn put(&mut self, row: usize, col: usize, text: String) {
        if self.rows.len() <= row {
            self.rows.resize(row + 1, Vec::new());
        }
        let cells = &mut self.rows[row];
        if cells.len() <= col {
            cells.resize(col + 1, String::new());
        }
        cells[col] = text;
    }

    /// Value of an entered cell for computation, as it is stored.
    fn input_value(&self, row: usize, col: usize, text: &str) -> Value {
        if text.trim().is_empty() {
            return Value::Empty;
        }
        match self.number_of(row, col, text) {
            Some(n) => Value::Number(n),
            None => Value::Text(text.to_owned()),
        }
    }

    /// Number of an input depending on the cell format (date, percent, number).
    fn number_of(&self, row: usize, col: usize, value: &str) -> Option<f64> {
        let style = self.styles.get(&(row, col));
        match self.style_of(style.map(String::as_str)) {
            Style::Date { .. } => input_date(value, self.date1904).or_else(|| input_number(value)),
            Style::Percent => value
                .trim()
                .strip_suffix('%')
                .and_then(input_number)
                .map(|v| v / 100.0)
                .or_else(|| input_number(value)),
            Style::Plain => match value.trim().strip_suffix('%') {
                Some(percent) => input_number(percent).map(|v| v / 100.0),
                None => input_number(value),
            },
        }
    }

    fn style_of(&self, style: Option<&str>) -> Style {
        style
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|i| self.style_kinds.get(i).copied())
            .unwrap_or(Style::Plain)
    }

    fn read_cells(&mut self, shared: &[String]) -> Result<(), String> {
        let xml = std::mem::take(&mut self.sheet_xml);
        let doc = parse(&xml)?;
        let mut cells = Vec::new();
        // Used range according to the sheet, so empty rows of a new table appear too.
        let used = doc
            .descendants()
            .find(|n| n.has_tag_name("dimension"))
            .and_then(|n| n.attribute("ref"))
            .and_then(|r| cell_ref(r.rsplit(':').next()?))
            .map(|(r, c)| ((r + 1).min(MAX_ROWS), (c + 1).min(MAX_COLS)));
        let mut next_row = 0;
        // Shared formulas: master cell per ID `si`; dependent cells are shifted accordingly.
        let mut masters: HashMap<String, (usize, usize, String)> = HashMap::new();
        let mut children: Vec<(usize, usize, String, Value)> = Vec::new();
        for row in doc.descendants().filter(|n| n.has_tag_name("row")) {
            let r = row
                .attribute("r")
                .and_then(|v| v.parse::<usize>().ok())
                .map_or(next_row, |v| v.saturating_sub(1));
            next_row = r.saturating_add(1);
            let mut next_col = 0;
            for cell in row.children().filter(|n| n.has_tag_name("c")) {
                let (r, c) = cell
                    .attribute("r")
                    .and_then(cell_ref)
                    .unwrap_or((r, next_col));
                next_col = c.saturating_add(1);
                if r >= MAX_ROWS || c >= MAX_COLS {
                    continue;
                }
                let style = cell.attribute("s");
                if let Some(style) = style {
                    self.styles.insert((r, c), style.to_owned());
                }
                let child = |name: &str| cell.children().find(|n| n.has_tag_name(name));
                let v = child("v").and_then(|n| n.text()).unwrap_or("");
                let raw = match cell.attribute("t") {
                    Some("s") => Value::Text(
                        v.parse::<usize>()
                            .ok()
                            .and_then(|i| shared.get(i).cloned())
                            .unwrap_or_default(),
                    ),
                    Some("inlineStr") => {
                        Value::Text(child("is").map(rich_text).unwrap_or_default())
                    }
                    Some("str") => Value::Text(v.to_owned()),
                    Some("b") => Value::Bool(v == "1"),
                    Some("e") => Value::Error(error_code(v)),
                    _ if v.is_empty() => Value::Empty,
                    _ => v
                        .parse::<f64>()
                        .map_or_else(|_| Value::Text(v.to_owned()), Value::Number),
                };
                match child("f") {
                    Some(f) => {
                        let text = f.text().unwrap_or("").to_owned();
                        let kind = f.attribute("t");
                        let si = f.attribute("si").map(str::to_owned);
                        match (kind, si) {
                            (Some("shared"), Some(si)) if text.trim().is_empty() => {
                                children.push((r, c, si, raw));
                            }
                            (Some("shared"), si) => {
                                if let Some(si) = si {
                                    masters.insert(si, (r, c, text.clone()));
                                }
                                self.formulas.insert(
                                    (r, c),
                                    Formula {
                                        expr: formula::parse(&text),
                                        text,
                                        fixed: true,
                                        cached: raw,
                                    },
                                );
                            }
                            (Some("array" | "dataTable"), _) => {
                                self.formulas.insert(
                                    (r, c),
                                    Formula {
                                        text,
                                        expr: None,
                                        fixed: true,
                                        cached: raw,
                                    },
                                );
                            }
                            _ => {
                                self.formulas.insert(
                                    (r, c),
                                    Formula {
                                        expr: formula::parse(&text),
                                        text,
                                        fixed: false,
                                        cached: raw,
                                    },
                                );
                            }
                        }
                    }
                    None if raw != Value::Empty => {
                        self.raw.insert((r, c), raw);
                    }
                    None => {}
                }
                let text = match cell.attribute("t") {
                    Some("s") => v
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| shared.get(i).cloned())
                        .unwrap_or_default(),
                    Some("inlineStr") => child("is").map(rich_text).unwrap_or_default(),
                    Some("b") => if v == "1" { "WAHR" } else { "FALSCH" }.into(),
                    Some(_) => v.to_owned(),
                    None => match v.parse::<f64>() {
                        Ok(value) => self.show(value, self.style_of(style)),
                        Err(_) => v.to_owned(),
                    },
                };
                cells.push((r, c, text));
            }
        }
        for (r, c, si, cached) in children {
            let text = masters.get(&si).and_then(|(mr, mc, master)| {
                formula::shift(master, r as isize - *mr as isize, c as isize - *mc as isize)
            });
            let expr = text.as_deref().and_then(formula::parse);
            self.formulas.insert(
                (r, c),
                Formula {
                    text: text.unwrap_or_default(),
                    expr,
                    // Without a master cell the formula is unknown: do not overwrite.
                    fixed: !masters.contains_key(&si),
                    cached,
                },
            );
        }
        self.sheet_xml = xml;
        for (r, c, text) in cells {
            if text.is_empty() {
                continue;
            }
            if self.rows.len() <= r {
                self.rows.resize(r + 1, Vec::new());
            }
            let row = &mut self.rows[r];
            if row.len() <= c {
                row.resize(c + 1, String::new());
            }
            row[c] = text;
        }
        if let Some((rows, cols)) = used.filter(|(rows, cols)| rows * cols <= 4096) {
            if self.rows.len() < rows {
                self.rows.resize(rows, Vec::new());
            }
            for row in &mut self.rows {
                if row.len() < cols {
                    row.resize(cols, String::new());
                }
            }
        }
        Ok(())
    }

    fn show(&self, value: f64, style: Style) -> String {
        match style {
            Style::Percent => format!("{} %", show_number(value * 100.0)),
            Style::Date { time } if (0.0..2_958_466.0).contains(&value) => {
                let days = value.floor() as i64;
                let (y, m, d) = civil_from_days(days + epoch(self.date1904));
                let minutes = ((value - value.floor()) * 1440.0).round() as i64;
                if time || minutes > 0 {
                    format!(
                        "{d:02}.{m:02}.{y} {:02}:{:02}",
                        minutes / 60 % 24,
                        minutes % 60
                    )
                } else {
                    format!("{d:02}.{m:02}.{y}")
                }
            }
            _ => show_number(value),
        }
    }

    pub fn cell(&self, row: usize, col: usize) -> &str {
        self.rows
            .get(row)
            .and_then(|r| r.get(col))
            .map_or("", String::as_str)
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// Only editable in Excel: master cells of shared formulas, array formulas and data tables.
    pub fn locked(&self, row: usize, col: usize) -> bool {
        self.formulas.get(&(row, col)).is_some_and(|f| f.fixed)
    }

    /// Is the cell a formula?
    pub fn is_formula(&self, row: usize, col: usize) -> bool {
        self.formulas.contains_key(&(row, col))
    }

    /// Text for editing: for formulas the formula in German (`=SUMME(A1:A3)`).
    pub fn edit_text(&self, row: usize, col: usize) -> String {
        match self.formulas.get(&(row, col)) {
            Some(f) if !f.text.is_empty() => formula::to_local(&f.text),
            _ => self.cell(row, col).to_owned(),
        }
    }

    /// Sets a cell. If the text starts with `=`, it becomes a formula (simple math, otherwise it stays text).
    /// Afterwards all formulas are recomputed.
    pub fn set_cell(&mut self, row: usize, col: usize, value: &str) -> bool {
        if self.locked(row, col) || self.edit_text(row, col) == value {
            return false;
        }
        let parsed = value
            .trim()
            .strip_prefix('=')
            .filter(|body| !body.trim().is_empty())
            .and_then(|_| {
                let text = formula::from_local(value);
                formula::parse(&text).map(|expr| (text, expr))
            });
        let was_formula = self.formulas.remove(&(row, col)).is_some();
        self.results.remove(&(row, col));
        match parsed {
            Some((text, expr)) => {
                self.formulas.insert(
                    (row, col),
                    Formula {
                        text,
                        expr: Some(expr),
                        fixed: false,
                        cached: Value::Empty,
                    },
                );
                self.raw.remove(&(row, col));
                self.formulas_changed = true;
            }
            None => {
                self.formulas_changed |= was_formula;
                let raw = self.input_value(row, col, value);
                if raw == Value::Empty {
                    self.raw.remove(&(row, col));
                } else {
                    self.raw.insert((row, col), raw);
                }
                self.put(row, col, value.to_owned());
            }
        }
        self.changes.insert((row, col), value.to_owned());
        self.recalc();
        true
    }

    pub fn add_row(&mut self) {
        self.rows.push(vec![String::new(); self.columns().max(1)]);
    }

    pub fn add_column(&mut self) {
        let columns = self.columns() + 1;
        if self.rows.is_empty() {
            self.rows.push(Vec::new());
        }
        for row in &mut self.rows {
            row.resize(columns, String::new());
        }
    }

    /// XML of a changed cell; the style stays, numbers, dates and percentages are stored as numbers.
    fn cell_xml(&self, row: usize, col: usize, value: &str) -> String {
        let style = self.styles.get(&(row, col));
        let head = match style {
            Some(s) => format!(r#"<c r="{}" s="{s}""#, ref_name(row, col)),
            None => format!(r#"<c r="{}""#, ref_name(row, col)),
        };
        // Formula entered in Kritzel: formula and computed result.
        if let Some(f) = self.formulas.get(&(row, col)) {
            let result = self.results.get(&(row, col)).unwrap_or(&f.cached);
            let (kind, text) = value_xml(result);
            let kind = kind.map_or(String::new(), |k| format!(r#" t="{k}""#));
            return format!("{head}{kind}><f>{}</f><v>{text}</v></c>", escape(&f.text));
        }
        if value.is_empty() {
            return format!("{head}/>");
        }
        match self.number_of(row, col, value) {
            Some(number) => format!("{head}><v>{number}</v></c>"),
            None => format!(
                r#"{head} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                escape(value)
            ),
        }
    }

    /// Inserts `content` before the end tag; an empty `<x/>` becomes `<x>…</x>`.
    fn insert_into(element: &str, content: &str) -> String {
        if let Some(open) = element.strip_suffix("/>") {
            let name: String = element[1..]
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '/' && *c != '>')
                .collect();
            format!("{}>{content}</{name}>", open.trim_end())
        } else {
            let end = element.rfind("</").unwrap_or(element.len());
            format!("{}{content}{}", &element[..end], &element[end..])
        }
    }

    fn patched_sheet(&self) -> Result<String, String> {
        let xml = &self.sheet_xml;
        let doc = parse(xml)?;
        let data = doc
            .descendants()
            .find(|n| n.has_tag_name("sheetData"))
            .ok_or("Dem Tabellenblatt fehlen die Zelldaten.")?;
        // Rows and cells with their position in the text.
        let mut rows: BTreeMap<usize, (Span, BTreeMap<usize, Span>)> = BTreeMap::new();
        let mut next_row = 0;
        for row in data.children().filter(|n| n.has_tag_name("row")) {
            let r = row
                .attribute("r")
                .and_then(|v| v.parse::<usize>().ok())
                .map_or(next_row, |v| v.saturating_sub(1));
            next_row = r + 1;
            let mut cells = BTreeMap::new();
            let mut next_col = 0;
            for cell in row.children().filter(|n| n.has_tag_name("c")) {
                let (_, c) = cell
                    .attribute("r")
                    .and_then(cell_ref)
                    .unwrap_or((r, next_col));
                next_col = c + 1;
                cells.insert(c, cell.range());
            }
            rows.insert(r, (row.range(), cells));
        }
        // Replacements (range, new text), without overlap.
        let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        // Inputs replace the whole cell; newly computed results only change the value of a formula cell.
        enum Patch<'a> {
            Input(&'a String),
            Result(&'a Value),
        }
        let mut by_row: BTreeMap<usize, Vec<(usize, Patch)>> = BTreeMap::new();
        for ((r, c), value) in &self.changes {
            by_row
                .entry(*r)
                .or_default()
                .push((*c, Patch::Input(value)));
        }
        for ((r, c), value) in &self.results {
            if !self.changes.contains_key(&(*r, *c)) {
                by_row
                    .entry(*r)
                    .or_default()
                    .push((*c, Patch::Result(value)));
            }
        }
        let mut new_rows: BTreeMap<usize, String> = BTreeMap::new();
        for (r, mut changes) in by_row {
            changes.sort_by_key(|(c, _)| *c);
            match rows.get(&r) {
                Some((row_range, cells)) => {
                    // Insert new cells collected before the first larger column or at the end of the row.
                    let mut inserts: BTreeMap<Option<usize>, String> = BTreeMap::new();
                    for (c, patch) in changes {
                        let value = match patch {
                            Patch::Input(value) => value,
                            Patch::Result(result) => {
                                if let Some(range) = cells.get(&c) {
                                    edits.push((
                                        range.clone(),
                                        patch_value(&xml[range.clone()], result),
                                    ));
                                }
                                continue;
                            }
                        };
                        let text = self.cell_xml(r, c, value);
                        match cells.get(&c) {
                            Some(range) => edits.push((range.clone(), text)),
                            None => {
                                let before = cells.range(c + 1..).next().map(|(k, _)| *k);
                                inserts.entry(before).or_default().push_str(&text);
                            }
                        }
                    }
                    for (before, text) in inserts {
                        match before {
                            Some(k) => {
                                let at = cells[&k].start;
                                edits.push((at..at, text));
                            }
                            None => {
                                let element = &xml[row_range.clone()];
                                if element.ends_with("/>") {
                                    edits.push((
                                        row_range.clone(),
                                        Self::insert_into(element, &text),
                                    ));
                                } else {
                                    let at = row_range.start
                                        + element.rfind("</").unwrap_or(element.len());
                                    edits.push((at..at, text));
                                }
                            }
                        }
                    }
                }
                None => {
                    let cells: String = changes
                        .into_iter()
                        .filter_map(|(c, patch)| match patch {
                            Patch::Input(value) => Some(self.cell_xml(r, c, value)),
                            Patch::Result(_) => None,
                        })
                        .collect();
                    if !cells.is_empty() {
                        new_rows.insert(r, format!(r#"<row r="{}">{cells}</row>"#, r + 1));
                    }
                }
            }
        }
        let data_range = data.range();
        let data_text = &xml[data_range.clone()];
        let mut tail = String::new();
        for (r, text) in new_rows {
            match rows.range(r + 1..).next() {
                Some((_, (range, _))) => edits.push((range.start..range.start, text)),
                None => tail.push_str(&text),
            }
        }
        if !tail.is_empty() {
            if data_text.ends_with("/>") {
                edits.push((data_range, Self::insert_into(data_text, &tail)));
            } else {
                let at = data_range.start + data_text.rfind("</").unwrap_or(data_text.len());
                edits.push((at..at, tail));
            }
        }
        // Replace from the back; insertions at the same position keep their order.
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        let mut out = xml.clone();
        for (range, text) in edits.into_iter().rev() {
            out.replace_range(range, &text);
        }
        Ok(out)
    }

    /// Makes Excel recompute all formulas on the next open.
    fn patched_workbook(&self) -> Result<String, String> {
        let doc = parse(&self.workbook)?;
        let root = doc.root_element();
        if let Some(calc) = root.children().find(|n| n.has_tag_name("calcPr")) {
            if calc.attribute("fullCalcOnLoad").is_some() {
                return Ok(self.workbook.clone());
            }
            let range = calc.range();
            let element = &self.workbook[range.clone()];
            let name_end = element
                .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
                .unwrap_or(element.len());
            let mut out = self.workbook.clone();
            out.insert_str(range.start + name_end, r#" fullCalcOnLoad="1""#);
            return Ok(out);
        }
        const AFTER: [&str; 9] = [
            "oleSize",
            "customWorkbookViews",
            "pivotCaches",
            "smartTagPr",
            "smartTagTypes",
            "webPublishing",
            "fileRecoveryPr",
            "webPublishObjects",
            "extLst",
        ];
        let prefix = root
            .tag_name()
            .namespace()
            .and_then(|ns| root.lookup_prefix(ns))
            .unwrap_or("");
        let tag = if prefix.is_empty() {
            r#"<calcPr fullCalcOnLoad="1"/>"#.to_owned()
        } else {
            format!(r#"<{prefix}:calcPr fullCalcOnLoad="1"/>"#)
        };
        let at = match root
            .children()
            .find(|n| n.is_element() && AFTER.contains(&n.tag_name().name()))
        {
            Some(next) => next.range().start,
            None => {
                let range = root.range();
                range.start
                    + self.workbook[range.clone()]
                        .rfind("</")
                        .unwrap_or(range.len())
            }
        };
        let mut out = self.workbook.clone();
        out.insert_str(at, &tag);
        Ok(out)
    }

    /// Writes the workbook. Without changes these are the original bytes.
    pub fn write(&self) -> Result<Vec<u8>, String> {
        if self.changes.is_empty() {
            return Ok(self.bytes.clone());
        }
        let sheet = self.patched_sheet()?;
        let workbook = self.patched_workbook()?;
        let mut zip =
            zip::ZipArchive::new(Cursor::new(self.bytes.as_slice())).map_err(|e| e.to_string())?;
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        // New or removed formulas: Excel's calculation chain no longer fits and would trigger a repair when opening.
        // Without it Excel rebuilds it (`fullCalcOnLoad`).
        let drop_chain = self.formulas_changed;
        let mut patched: HashMap<String, String> = HashMap::new();
        if drop_chain {
            for (name, hit) in [
                ("[Content_Types].xml", "PartName"),
                ("xl/_rels/workbook.xml.rels", "Target"),
            ] {
                let Some(text) = read_entry(&mut zip, name)? else {
                    continue;
                };
                let out = remove_elements(&text, |n| {
                    n.attribute(hit)
                        .is_some_and(|v| v.ends_with("calcChain.xml"))
                });
                patched.insert(name.to_owned(), out);
            }
        }
        for i in 0..zip.len() {
            let file = zip.by_index_raw(i).map_err(|e| e.to_string())?;
            let name = file.name().map_err(|e| e.to_string())?.into_owned();
            if drop_chain && name == "xl/calcChain.xml" {
                continue;
            }
            let replacement = match name.as_str() {
                name if name == self.sheet_path => Some(&sheet),
                "xl/workbook.xml" => Some(&workbook),
                name => patched.get(name),
            };
            match replacement {
                Some(text) => {
                    drop(file);
                    out.start_file(name, options).map_err(|e| e.to_string())?;
                    out.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
                }
                None => out.raw_copy_file(file).map_err(|e| e.to_string())?,
            }
        }
        Ok(out.finish().map_err(|e| e.to_string())?.into_inner())
    }
}

/// New, empty Excel workbook with one sheet "Tabelle1", bold header row "Spalte 1" … and `rows` rows.
pub fn blank(cols: usize, rows: usize) -> Vec<u8> {
    let (cols, rows) = (cols.clamp(1, MAX_COLS), rows.clamp(2, 1000));
    let header: String = (0..cols)
        .map(|c| {
            format!(
                r#"<c r="{}" s="1" t="inlineStr"><is><t>Spalte {}</t></is></c>"#,
                ref_name(0, c),
                c + 1
            )
        })
        .collect();
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:{}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData><row r="1">{header}</row></sheetData><pageMargins left="0.7" right="0.7" top="0.78740157499999996" bottom="0.78740157499999996" header="0.3" footer="0.3"/></worksheet>"#,
        ref_name(rows - 1, cols - 1)
    );
    let files: [(&str, String); 6] = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.into()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.into()),
        ("xl/workbook.xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><bookViews><workbookView/></bookViews><sheets><sheet name="Tabelle1" sheetId="1" r:id="rId1"/></sheets></workbook>"#.into()),
        ("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.into()),
        ("xl/styles.xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font><font><b/><sz val="11"/><name val="Calibri"/><family val="2"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Standard" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#.into()),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in files {
        // A write error into a memory buffer is not possible.
        let _ = out.start_file(name, options);
        let _ = out.write_all(text.as_bytes());
    }
    out.finish().map(Cursor::into_inner).unwrap_or_default()
}

/// Small workbook as from Excel: shared strings, formula, date, percent, second sheet.
#[cfg(any(test, feature = "test-data"))]
pub fn sample() -> Vec<u8> {
    let files = [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Messung" sheetId="1" r:id="rId1"/><sheet name="Notizen" sheetId="2" r:id="rId2"/></sheets><calcPr calcId="191029"/></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="x" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="x" Target="/xl/worksheets/sheet2.xml"/></Relationships>"#,
        ),
        (
            "xl/sharedStrings.xml",
            r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="3" uniqueCount="3"><si><t>Zeit</t></si><si><r><t>Span</t></r><r><t>nung</t></r><rPh><t>x</t></rPh></si><si><t>Datum</t></si></sst>"#,
        ),
        (
            "xl/styles.xml",
            r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="dd/mm/yyyy;@"/></numFmts><cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="10"/></cellXfs></styleSheet>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1" spans="1:3"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row><row r="2"><c r="A2"><v>0.1</v></c><c r="B2"><v>1.5</v></c><c r="C2" s="1"><v>45237</v></c><c r="D2" s="2"><v>0.125</v></c></row><row r="3"><c r="A3"><v>0.30000000000000004</v></c><c r="B3"><f>B2*2</f><v>3</v></c></row></sheetData><pageMargins left="0.7"/></worksheet>"#,
        ),
        (
            "xl/worksheets/sheet2.xml",
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#,
        ),
    ];
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(text.as_bytes()).unwrap();
    }
    out.finish().unwrap().into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(bytes: &[u8], name: &str) -> String {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        read_entry(&mut zip, name).unwrap().unwrap()
    }

    #[test]
    fn reads_shared_rich_text_numbers_dates_percent_and_formulas() {
        let book = Xlsx::parse(&sample(), None).unwrap();
        assert_eq!(book.sheet, "Messung");
        assert_eq!(book.sheets, ["Messung", "Notizen"]);
        assert_eq!(
            [
                book.cell(0, 1),
                book.cell(1, 0),
                book.cell(1, 1),
                book.cell(1, 2),
                book.cell(1, 3)
            ],
            ["Spannung", "0,1", "1,5", "07.11.2023", "12,5 %"]
        );
        assert_eq!((book.cell(2, 0), book.cell(2, 1)), ("0,3", "3"));
        assert!(book.is_formula(2, 1) && !book.locked(2, 1) && !book.is_formula(2, 0));
        assert_eq!(book.edit_text(2, 1), "=B2*2");
        assert_eq!((book.row_count(), book.columns()), (3, 4));
        assert_eq!(cell_ref("AB12"), Some((11, 27)));
        assert_eq!(ref_name(11, 27), "AB12");
        assert!(Xlsx::parse(&sample(), Some("Notizen")).unwrap().row_count() == 0);
        assert!(Xlsx::parse(b"kein zip", None).is_err());
    }

    #[test]
    fn writes_only_changed_cells_and_keeps_the_rest_of_the_workbook() {
        let original = sample();
        let mut book = Xlsx::parse(&original, None).unwrap();
        assert_eq!(book.write().unwrap(), original);
        assert!(!book.set_cell(2, 1, "=B2*2"), "unveränderte Formel");
        assert!(book.set_cell(1, 1, "2,5"));
        assert_eq!(book.cell(2, 1), "5", "B3 = B2*2 sofort neu berechnet");
        assert!(book.set_cell(1, 2, "08.11.2023"));
        assert!(book.set_cell(1, 3, "50 %"));
        assert!(book.set_cell(2, 2, "neu & <gut>"));
        assert!(book.set_cell(0, 5, "F1"));
        assert!(book.set_cell(4, 0, "Zeile 5"));
        let bytes = book.write().unwrap();
        let sheet = entry(&bytes, "xl/worksheets/sheet1.xml");
        assert!(sheet.contains(r#"<c r="B2"><v>2.5</v></c>"#), "{sheet}");
        assert!(sheet.contains(r#"<c r="C2" s="1"><v>45238</v></c>"#));
        assert!(sheet.contains(r#"<c r="D2" s="2"><v>0.5</v></c>"#));
        assert!(sheet.contains(r#"<c r="B3"><f>B2*2</f><v>5</v></c><c r="C3" t="inlineStr"><is><t xml:space="preserve">neu &amp; &lt;gut&gt;</t></is></c></row>"#), "{sheet}");
        assert!(sheet.contains(r#"<c r="F1" t="inlineStr">"#));
        assert!(sheet.contains(r#"</row><row r="5"><c r="A5" t="inlineStr">"#));
        assert!(sheet.ends_with(r#"</sheetData><pageMargins left="0.7"/></worksheet>"#));
        assert!(entry(&bytes, "xl/workbook.xml")
            .contains(r#"<calcPr fullCalcOnLoad="1" calcId="191029"/>"#));
        assert_eq!(
            entry(&bytes, "xl/styles.xml"),
            entry(&original, "xl/styles.xml")
        );
        let again = Xlsx::parse(&bytes, None).unwrap();
        assert_eq!(
            [
                again.cell(1, 1),
                again.cell(1, 2),
                again.cell(1, 3),
                again.cell(2, 2),
                again.cell(4, 0)
            ],
            ["2,5", "08.11.2023", "50 %", "neu & <gut>", "Zeile 5"]
        );
        assert_eq!(again.cell(2, 1), "5");
    }

    /// Workbook with a shared formula, calculation chain and a formula referring to another sheet.
    fn formula_book() -> Vec<u8> {
        let files = [
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.xml" ContentType="a"/><Override PartName="/xl/calcChain.xml" ContentType="b"/></Types>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Rechnung" sheetId="1" r:id="rId1"/></sheets><calcPr calcId="191029"/></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="x" Target="worksheets/sheet1.xml"/><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain" Target="calcChain.xml"/></Relationships>"#,
            ),
            (
                "xl/calcChain.xml",
                r#"<calcChain xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><c r="B1" i="1"/></calcChain>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>2</v></c><c r="B1"><f t="shared" ref="B1:B3" si="0">A1^2</f><v>4</v></c><c r="C1"><f>Notizen!A1*2</f><v>7</v></c></row><row r="2"><c r="A2"><v>3</v></c><c r="B2"><f t="shared" si="0"/><v>9</v></c></row><row r="3"><c r="A3"><v>4</v></c><c r="B3"><f t="shared" si="0"/><v>16</v></c><c r="C3"><f>SUM(B1:B3)/A1</f><v>14.5</v></c></row></sheetData></worksheet>"#,
            ),
        ];
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            out.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(text.as_bytes()).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn formulas_are_recalculated_written_and_typed_in_german() {
        let mut book = Xlsx::parse(&formula_book(), None).unwrap();
        assert_eq!(book.edit_text(1, 1), "=A2^2", "geteilte Formel verschoben");
        assert!(book.locked(0, 1), "Hauptzelle der geteilten Formel");
        assert!(!book.locked(1, 1));
        // Change A2: B2 (shared) and C3 (sum) follow; C1, referring to another sheet, keeps its result.
        assert!(book.set_cell(1, 0, "5"));
        assert_eq!(book.cell(1, 1), "25");
        assert_eq!(book.cell(2, 3 - 1), "22,5", "(4+25+16)/2");
        assert_eq!(book.cell(0, 2), "7");
        // Enter a new formula in German; the display while editing is German again.
        assert!(book.set_cell(3, 0, "=WURZEL(A3)*2,5+SUMME(A1:A3)"));
        assert_eq!(book.cell(3, 0), "16", "2*2,5 + 11");
        assert_eq!(book.edit_text(3, 0), "=WURZEL(A3)*2,5+SUMME(A1:A3)");
        assert!(book.set_cell(3, 1, "=A1/0"));
        assert_eq!(book.cell(3, 1), "#DIV/0!");
        // English works the same way (as in English Excel).
        assert!(book.set_cell(4, 0, "=SQRT(A3)*2.5+SUM(A1:A3)"));
        assert_eq!(book.cell(4, 0), "16");
        assert!(book.set_cell(4, 1, "=POWER(A1,3)/2"));
        assert_eq!(book.cell(4, 1), "4");
        assert_eq!(book.edit_text(4, 1), "=POTENZ(A1;3)/2");
        // An invalid formula stays text.
        assert!(book.set_cell(3, 2, "=A1+"));
        assert_eq!(book.cell(3, 2), "=A1+");
        let bytes = book.write().unwrap();
        let sheet = entry(&bytes, "xl/worksheets/sheet1.xml");
        assert!(
            sheet.contains(r#"<c r="B2"><f t="shared" si="0"/><v>25</v></c>"#),
            "{sheet}"
        );
        assert!(sheet.contains(r#"<c r="C3"><f>SUM(B1:B3)/A1</f><v>22.5</v></c>"#));
        assert!(sheet.contains(r#"<c r="C1"><f>Notizen!A1*2</f><v>7</v></c>"#));
        assert!(sheet.contains(r#"<c r="A4"><f>SQRT(A3)*2.5+SUM(A1:A3)</f><v>16</v></c>"#));
        assert!(sheet.contains(r#"<c r="B4" t="e"><f>A1/0</f><v>#DIV/0!</v></c>"#));
        // Calculation chain removed, Excel rebuilds it.
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
        assert!(zip.by_name("xl/calcChain.xml").is_err());
        assert!(!entry(&bytes, "[Content_Types].xml").contains("calcChain"));
        assert!(!entry(&bytes, "xl/_rels/workbook.xml.rels").contains("calcChain"));
        let again = Xlsx::parse(&bytes, None).unwrap();
        assert_eq!((again.cell(1, 1), again.cell(3, 0)), ("25", "16"));
        // Replace a formula with a value.
        let mut book = again;
        assert!(book.set_cell(3, 0, "1"));
        assert!(!book.is_formula(3, 0));
        assert_eq!(
            patch_value(
                r#"<c r="X1" t="str"><f>A1</f><v>a</v></c>"#,
                &Value::Number(2.0)
            ),
            r#"<c r="X1"><f>A1</f><v>2</v></c>"#
        );
    }

    #[test]
    fn empty_sheets_and_rows_get_their_first_cells() {
        let mut book = Xlsx::parse(&sample(), Some("Notizen")).unwrap();
        book.set_cell(0, 0, "Hallo");
        let bytes = book.write().unwrap();
        assert!(entry(&bytes, "xl/worksheets/sheet2.xml").contains(
            r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t xml:space="preserve">Hallo</t></is></c></row></sheetData>"#
        ));
        assert_eq!(
            Xlsx::insert_into(r#"<row r="2"/>"#, "x"),
            r#"<row r="2">x</row>"#
        );
        assert_eq!(input_number("1.234,5"), Some(1234.5));
        assert_eq!(input_number("12a"), None);
        assert_eq!(show_number(-0.5), "-0,5");
        // Known Excel value: 45000 is 2023-03-15.
        assert_eq!(civil_from_days(45000 + epoch(false)), (2023, 3, 15));
        assert_eq!(input_date("15.03.2023 12:00", false), Some(45000.5));
    }

    #[test]
    fn new_workbooks_open_with_a_header_and_empty_rows_and_take_edits() {
        let bytes = blank(3, 5);
        let mut book = Xlsx::parse(&bytes, None).unwrap();
        assert_eq!((book.row_count(), book.columns()), (5, 3));
        assert_eq!(
            (book.cell(0, 0), book.cell(0, 2), book.cell(4, 2)),
            ("Spalte 1", "Spalte 3", "")
        );
        assert!(book.set_cell(3, 1, "42"));
        let again = Xlsx::parse(&book.write().unwrap(), None).unwrap();
        assert_eq!(again.cell(3, 1), "42");
        assert!(entry(&bytes, "_rels/.rels").contains("officeDocument"));
    }
}
