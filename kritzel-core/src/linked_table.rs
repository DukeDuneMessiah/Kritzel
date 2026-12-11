//! Linked tables (wish F21): reads CSV, changes cells and writes back so that delimiters,
//! line endings, BOM and unchanged lines are kept byte for byte. XLSX follows separately.
//!
//! On the page the table is an ordinary image element so older clients at least show it. The image
//! carries the link under `table` ([`TableLink`]); the data is additionally stored as a copy in the notebook
//! (`tables/…`) so the table stays editable even without the source file (browser, another device).
use crate::{
    model::{Element, Image},
    KritzelFile,
};
use serde::{Deserialize, Serialize};

#[path = "linked_table_formula.rs"]
pub mod formula;
#[path = "linked_table_xlsx.rs"]
pub mod xlsx;

/// Readable grid for drawing and the editor.
pub trait Grid {
    fn cell(&self, row: usize, col: usize) -> &str;
    fn row_count(&self) -> usize;
    fn columns(&self) -> usize;
}

/// Linked table of a supported file type.
#[derive(Clone, Debug, PartialEq)]
pub enum Table {
    Csv(Csv),
    Xlsx(Box<xlsx::Xlsx>),
}

/// Is the image a linked table?
pub fn is_table(image: &Image) -> bool {
    image.extra.contains_key("table")
}

/// Tables, charts and Markdown cards are scaled but not rotated or distorted (the text would otherwise be skewed).
pub fn keeps_shape(image: &Image) -> bool {
    is_table(image) || crate::chart::is_chart(image) || crate::markdown_card::is_note(image)
}

/// File type by extension: `xlsx` (also `xlsm`) or `csv`.
pub fn kind_for(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.ends_with(".xlsx") || lower.ends_with(".xlsm") {
        "xlsx"
    } else {
        "csv"
    }
}

impl Table {
    pub fn parse(kind: &str, bytes: &[u8], sheet: Option<&str>) -> Result<Self, String> {
        match kind {
            "xlsx" => xlsx::Xlsx::parse(bytes, sheet).map(|book| Self::Xlsx(Box::new(book))),
            "csv" => Csv::parse(bytes).map(Self::Csv),
            other => Err(format!(
                "Tabellen vom Typ {other} werden noch nicht unterstützt."
            )),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Csv(_) => "csv",
            Self::Xlsx(_) => "xlsx",
        }
    }

    /// Parsed worksheet (XLSX only).
    pub fn sheet(&self) -> Option<&str> {
        match self {
            Self::Csv(_) => None,
            Self::Xlsx(book) => Some(&book.sheet),
        }
    }

    pub fn sheets(&self) -> &[String] {
        match self {
            Self::Csv(_) => &[],
            Self::Xlsx(book) => &book.sheets,
        }
    }

    /// Text for editing a cell: for formulas the formula (`=SUMME(A1:A3)`), otherwise the displayed value.
    pub fn edit_text(&self, row: usize, col: usize) -> String {
        match self {
            Self::Csv(csv) => csv.cell(row, col).to_owned(),
            Self::Xlsx(book) => book.edit_text(row, col),
        }
    }

    /// Cells that are only changed in the originating program (array and shared formulas).
    pub fn locked(&self, row: usize, col: usize) -> bool {
        match self {
            Self::Csv(_) => false,
            Self::Xlsx(book) => book.locked(row, col),
        }
    }

    pub fn set_cell(&mut self, row: usize, col: usize, value: &str) -> bool {
        match self {
            Self::Csv(csv) => csv.set_cell(row, col, value),
            Self::Xlsx(book) => book.set_cell(row, col, value),
        }
    }

    pub fn add_row(&mut self) {
        match self {
            Self::Csv(csv) => csv.add_row(),
            Self::Xlsx(book) => book.add_row(),
        }
    }

    pub fn add_column(&mut self) {
        match self {
            Self::Csv(csv) => csv.add_column(),
            Self::Xlsx(book) => book.add_column(),
        }
    }

    pub fn write(&self) -> Result<Vec<u8>, String> {
        match self {
            Self::Csv(csv) => Ok(csv.write()),
            Self::Xlsx(book) => book.write(),
        }
    }
}

impl Grid for Table {
    fn cell(&self, row: usize, col: usize) -> &str {
        match self {
            Self::Csv(csv) => csv.cell(row, col),
            Self::Xlsx(book) => book.cell(row, col),
        }
    }
    fn row_count(&self) -> usize {
        match self {
            Self::Csv(csv) => csv.rows.len(),
            Self::Xlsx(book) => book.row_count(),
        }
    }
    fn columns(&self) -> usize {
        match self {
            Self::Csv(csv) => csv.columns(),
            Self::Xlsx(book) => book.columns(),
        }
    }
}

impl Grid for Csv {
    fn cell(&self, row: usize, col: usize) -> &str {
        Csv::cell(self, row, col)
    }
    fn row_count(&self) -> usize {
        self.rows.len()
    }
    fn columns(&self) -> usize {
        Csv::columns(self)
    }
}

/// A CSV file with its format.
#[derive(Clone, Debug, PartialEq)]
pub struct Csv {
    pub rows: Vec<Vec<String>>,
    pub delimiter: char,
    /// Line ending of the file ("\r\n" or "\n").
    pub newline: &'static str,
    pub bom: bool,
    /// Did the file end with a line ending?
    pub trailing_newline: bool,
    /// Original text per line; `None` for changed lines.
    raw: Vec<Option<String>>,
}

/// Chooses the delimiter like spreadsheet programs: the most frequent of `;`, `,` and Tab in the first line.
fn detect_delimiter(first: &str) -> char {
    let mut best = (',', 0);
    for candidate in [';', ',', '\t'] {
        let mut count = 0;
        let mut quoted = false;
        for c in first.chars() {
            if c == '"' {
                quoted = !quoted;
            } else if c == candidate && !quoted {
                count += 1;
            }
        }
        if count > best.1 {
            best = (candidate, count);
        }
    }
    best.0
}

/// Splits the text into logical lines (line breaks inside quotes belong to the cell).
fn split_records(text: &str) -> Vec<&str> {
    let mut records = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => quoted = !quoted,
            b'\n' if !quoted => {
                let end = if i > start && bytes[i - 1] == b'\r' {
                    i - 1
                } else {
                    i
                };
                records.push(&text[start..end]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < text.len() {
        records.push(&text[start..]);
    }
    records
}

fn parse_record(line: &str, delimiter: char) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
        } else if c == delimiter {
            cells.push(std::mem::take(&mut cell));
        } else {
            cell.push(c);
        }
    }
    cells.push(cell);
    cells
}

fn write_record(cells: &[String], delimiter: char) -> String {
    cells
        .iter()
        .map(|cell| {
            if cell.contains(delimiter)
                || cell.contains('"')
                || cell.contains('\n')
                || cell.contains('\r')
            {
                format!("\"{}\"", cell.replace('"', "\"\""))
            } else {
                cell.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(&delimiter.to_string())
}

impl Csv {
    /// Reads UTF-8 (with or without BOM). Other encodings are rejected instead of being corrupted.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let bom = bytes.starts_with(b"\xEF\xBB\xBF");
        let text = std::str::from_utf8(if bom { &bytes[3..] } else { bytes })
            .map_err(|_| "Die CSV ist nicht in UTF-8 gespeichert.".to_string())?;
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let trailing_newline = text.ends_with('\n');
        let records = split_records(text);
        let delimiter = detect_delimiter(records.first().copied().unwrap_or(""));
        Ok(Self {
            rows: records.iter().map(|r| parse_record(r, delimiter)).collect(),
            delimiter,
            newline,
            bom,
            trailing_newline,
            raw: records.iter().map(|r| Some((*r).to_owned())).collect(),
        })
    }

    /// New, empty CSV as from Excel with German settings: semicolon, CRLF, header row "Spalte 1" (column 1) ….
    pub fn blank(cols: usize, rows: usize) -> Vec<u8> {
        let cols = cols.max(1);
        let header: Vec<String> = (1..=cols).map(|c| format!("Spalte {c}")).collect();
        let mut text = header.join(";");
        text.push_str("\r\n");
        for _ in 1..rows.max(2) {
            text.push_str(&";".repeat(cols - 1));
            text.push_str("\r\n");
        }
        text.into_bytes()
    }

    pub fn cell(&self, row: usize, col: usize) -> &str {
        self.rows
            .get(row)
            .and_then(|r| r.get(col))
            .map_or("", String::as_str)
    }

    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// Sets a cell; missing rows and columns are created empty. `true` if something has changed.
    pub fn set_cell(&mut self, row: usize, col: usize, value: &str) -> bool {
        if self.cell(row, col) == value {
            return false;
        }
        while self.rows.len() <= row {
            self.rows.push(Vec::new());
            self.raw.push(None);
        }
        let cells = &mut self.rows[row];
        while cells.len() <= col {
            cells.push(String::new());
        }
        cells[col] = value.to_owned();
        self.raw[row] = None;
        true
    }

    /// Appends an empty row.
    pub fn add_row(&mut self) {
        self.rows.push(vec![String::new(); self.columns().max(1)]);
        self.raw.push(None);
    }

    /// Appends an empty column to every row.
    pub fn add_column(&mut self) {
        let columns = self.columns();
        if self.rows.is_empty() {
            self.add_row();
        }
        for (row, raw) in self.rows.iter_mut().zip(&mut self.raw) {
            row.resize(columns + 1, String::new());
            *raw = None;
        }
    }

    /// Writes the file; unchanged lines stay byte for byte as they were.
    pub fn write(&self) -> Vec<u8> {
        let mut out = String::new();
        for (i, row) in self.rows.iter().enumerate() {
            if i > 0 {
                out.push_str(self.newline);
            }
            match self.raw.get(i).and_then(Option::as_deref) {
                Some(raw) => out.push_str(raw),
                None => out.push_str(&write_record(row, self.delimiter)),
            }
        }
        if self.trailing_newline {
            out.push_str(self.newline);
        }
        let mut bytes = Vec::with_capacity(out.len() + 3);
        if self.bom {
            bytes.extend_from_slice(b"\xEF\xBB\xBF");
        }
        bytes.extend_from_slice(out.as_bytes());
        bytes
    }
}

/// Link in the image element under `table`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableLink {
    /// Embedded copy in the notebook, e.g. `tables/tbl1.csv`.
    pub src: String,
    /// Source file on this device; missing if the table is only embedded (browser).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The same file relative to the notebook's folder (with `/`), so the link holds after moving both together
    /// or on another device with the same storage location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    /// File type: `csv` or `xlsx`.
    pub kind: String,
    /// Worksheet of an Excel workbook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// Width of the drawn table in pixels, to keep the same font size after changes.
    pub w: f64,
}

/// Link of an image element, if it is a table.
pub fn link_of(image: &Image) -> Option<TableLink> {
    serde_json::from_value(image.extra.get("table")?.clone()).ok()
}

/// Drawn table as SVG with its size in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub svg: String,
    pub width: f64,
    pub height: f64,
}

const FONT: f64 = 13.0;
const ROW: f64 = 26.0;
const PAD: f64 = 9.0;
const CHAR: f64 = 7.4;
/// Larger tables are truncated on the page; in the editor everything stays visible.
pub const MAX_ROWS: usize = 60;
pub const MAX_COLS: usize = 16;
const MAX_CHARS: usize = 32;
/// Narrowest column, so empty cells are comfortable to hit.
const MIN_COL: f64 = 64.0;

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Truncates cells for the view: first line, at most [`MAX_CHARS`] characters.
pub fn shown(cell: &str) -> String {
    let first = cell.lines().next().unwrap_or("").trim();
    let more = cell.trim().lines().nth(1).is_some();
    if first.chars().count() > MAX_CHARS || more {
        let cut: String = first.chars().take(MAX_CHARS - 1).collect();
        format!("{}…", cut.trim_end())
    } else {
        first.to_owned()
    }
}

/// Number of a cell as displayed (`2,5`, `1.234,5`, `2.5`, `12 %` → 12). `None` for text and empty cells.
pub fn parse_number(cell: &str) -> Option<f64> {
    xlsx::input_number(cell.trim().trim_end_matches('%'))
}

/// Numbers (also with decimal comma, thousands dot or percent unit) are right-aligned.
pub fn numeric(cell: &str) -> bool {
    let t = cell.trim().trim_end_matches('%').trim();
    if t.is_empty() || !t.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let t = t.trim_start_matches(['-', '+', '−']);
    t.chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '\'' | ' ' | '\u{a0}'))
}

/// Measures of a drawn table in table points (before scaling on the page). Drawing as an image and
/// editing on the surface use the same layout so cells lie exactly on top of each other.
#[derive(Clone, Debug, PartialEq)]
pub struct TableLayout {
    /// Shown rows and columns (at most [`MAX_ROWS`] × [`MAX_COLS`]).
    pub rows: usize,
    pub cols: usize,
    pub hidden_rows: usize,
    pub hidden_cols: usize,
    pub widths: Vec<f64>,
    /// Columns whose content consists only of numbers (right-aligned including the header).
    pub numeric_cols: Vec<bool>,
    pub width: f64,
    pub height: f64,
}

/// Row height, font size and padding in table points.
pub const ROW_HEIGHT: f64 = ROW;
pub const FONT_SIZE: f64 = FONT;
pub const CELL_PAD: f64 = PAD;

pub fn layout<G: Grid + ?Sized>(grid: &G) -> TableLayout {
    let rows = grid.row_count().clamp(1, MAX_ROWS);
    let cols = grid.columns().clamp(1, MAX_COLS);
    let hidden_rows = grid.row_count().saturating_sub(MAX_ROWS);
    let hidden_cols = grid.columns().saturating_sub(MAX_COLS);
    let widths: Vec<f64> = (0..cols)
        .map(|c| {
            let chars = (0..rows)
                .map(|r| shown(grid.cell(r, c)).chars().count())
                .max()
                .unwrap_or(0);
            (chars as f64 * CHAR + 2.0 * PAD).max(MIN_COL).ceil()
        })
        .collect();
    let numeric_cols = (0..cols)
        .map(|c| {
            let mut cells = (1..rows)
                .map(|r| grid.cell(r, c))
                .filter(|t| !t.trim().is_empty());
            cells.clone().next().is_some() && cells.all(numeric)
        })
        .collect();
    let width = widths.iter().sum::<f64>().max(120.0);
    let footer = if hidden_rows + hidden_cols > 0 {
        ROW
    } else {
        0.0
    };
    TableLayout {
        rows,
        cols,
        hidden_rows,
        hidden_cols,
        width,
        height: rows as f64 * ROW + footer,
        widths,
        numeric_cols,
    }
}

impl TableLayout {
    /// Left edge of column `col`.
    pub fn col_x(&self, col: usize) -> f64 {
        self.widths.iter().take(col).sum()
    }

    /// Rectangle of a cell in table points: left, top, right, bottom.
    pub fn cell_rect(&self, row: usize, col: usize) -> [f64; 4] {
        let x = self.col_x(col);
        let w = self.widths.get(col).copied().unwrap_or(MIN_COL);
        let y = row as f64 * ROW;
        [x, y, x + w, y + ROW]
    }

    /// Cell under a point in table points.
    pub fn cell_at(&self, x: f64, y: f64) -> Option<(usize, usize)> {
        if x < 0.0 || y < 0.0 || !x.is_finite() || !y.is_finite() {
            return None;
        }
        let row = (y / ROW) as usize;
        if row >= self.rows {
            return None;
        }
        let mut left = 0.0;
        for (col, w) in self.widths.iter().enumerate() {
            if x < left + w {
                return Some((row, col));
            }
            left += w;
        }
        None
    }
}

/// Draws the table with header row, zebra stripes and grid. `font` is the font family in the SVG.
pub fn render_svg<G: Grid + ?Sized>(csv: &G, font: &str) -> Rendered {
    let TableLayout {
        rows,
        cols,
        hidden_rows,
        hidden_cols,
        widths,
        numeric_cols,
        width,
        height,
    } = layout(csv);
    let footer = height - rows as f64 * ROW;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" font-family="{font}" font-size="{FONT}">"##,
        font = escape(font)
    );
    svg.push_str(&format!(
        r##"<rect x="0.5" y="0.5" width="{}" height="{}" rx="6" fill="#FFFFFF"/>"##,
        width - 1.0,
        height - 1.0
    ));
    // Header row rounded at the top, straight at the bottom.
    svg.push_str(&format!(
        r##"<path d="M0.5 {ROW} V6.5 A6 6 0 0 1 6.5 0.5 H{r} A6 6 0 0 1 {e} 6.5 V{ROW} Z" fill="#EDF1F6"/>"##,
        r = width - 6.5,
        e = width - 0.5
    ));
    for r in (2..rows).step_by(2) {
        svg.push_str(&format!(
            r##"<rect x="1" y="{}" width="{}" height="{ROW}" fill="#F7F9FB"/>"##,
            r as f64 * ROW,
            width - 2.0
        ));
    }
    for r in 1..rows + usize::from(footer > 0.0) {
        let y = r as f64 * ROW;
        let color = if r == 1 { "#C3CBD6" } else { "#E3E7EC" };
        svg.push_str(&format!(
            r##"<line x1="0.5" y1="{y}" x2="{}" y2="{y}" stroke="{color}"/>"##,
            width - 0.5
        ));
    }
    let mut x = 0.0;
    for w in &widths[..cols - 1] {
        x += w;
        svg.push_str(&format!(
            r##"<line x1="{x}" y1="0.5" x2="{x}" y2="{}" stroke="#E3E7EC"/>"##,
            rows as f64 * ROW
        ));
    }
    for r in 0..rows {
        let baseline = r as f64 * ROW + ROW / 2.0 + FONT * 0.36;
        let mut left = 0.0;
        for (c, w) in widths.iter().enumerate() {
            let cell = csv.cell(r, c);
            let text = shown(cell);
            if !text.is_empty() {
                let right = if r == 0 {
                    numeric_cols[c]
                } else {
                    numeric(cell)
                };
                let (tx, anchor) = if right {
                    (left + w - PAD, r##" text-anchor="end""##)
                } else {
                    (left + PAD, "")
                };
                let weight = if r == 0 {
                    r##" font-weight="600""##
                } else {
                    ""
                };
                let fill = if r == 0 { "#2B3440" } else { "#1F2328" };
                svg.push_str(&format!(
                    r##"<text x="{tx}" y="{baseline}" fill="{fill}"{weight}{anchor}>{}</text>"##,
                    escape(&text)
                ));
            }
            left += w;
        }
    }
    if footer > 0.0 {
        let mut parts = Vec::new();
        if hidden_rows > 0 {
            parts.push(format!("{hidden_rows} weitere Zeilen"));
        }
        if hidden_cols > 0 {
            parts.push(format!("{hidden_cols} weitere Spalten"));
        }
        svg.push_str(&format!(
            r##"<text x="{PAD}" y="{}" fill="#6B7480" font-style="italic">… {}</text>"##,
            rows as f64 * ROW + ROW / 2.0 + FONT * 0.36,
            parts.join(", ")
        ));
    }
    svg.push_str(&format!(
        r##"<rect x="0.5" y="0.5" width="{}" height="{}" rx="6" fill="none" stroke="#B9C2CD"/></svg>"##,
        width - 1.0,
        height - 1.0
    ));
    Rendered { svg, width, height }
}

fn image_mut<'a>(file: &'a mut KritzelFile, page: &str, id: &str) -> Option<&'a mut Image> {
    file.pages
        .get_mut(page)?
        .elements
        .iter_mut()
        .find_map(|e| match e {
            Element::Image(image) if image.id == id => Some(image),
            _ => None,
        })
}

/// Source of a new table.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub data: Vec<u8>,
    /// `csv` or `xlsx`.
    pub kind: String,
    pub sheet: Option<String>,
    pub path: Option<String>,
    /// Path relative to the notebook folder, see [`relative_path`].
    pub rel: Option<String>,
}

/// Relative path from folder `dir` to file `target` (both absolute), separated by `/`. `None` without a common
/// start (e.g. another drive) or if more than four levels up would be needed.
pub fn relative_path(dir: &std::path::Path, target: &std::path::Path) -> Option<String> {
    use std::path::Component;
    let a: Vec<Component> = dir.components().collect();
    let b: Vec<Component> = target.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let rooted = |c: &Component| matches!(c, Component::Prefix(_) | Component::RootDir);
    // Only the drive or root in common: no sensible relative path.
    if common == 0 || a[..common].iter().all(rooted) {
        return None;
    }
    let up = a.len() - common;
    if up > 4 || common >= b.len() {
        return None;
    }
    let mut parts: Vec<String> = vec!["..".into(); up];
    parts.extend(
        b[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    Some(parts.join("/"))
}

/// Where the source file may be: first the stored path, then relative to the notebook's folder. The host takes the
/// first existing file.
pub fn source_candidates(
    link: &TableLink,
    notebook_dir: Option<&std::path::Path>,
) -> Vec<std::path::PathBuf> {
    candidates(link.path.as_deref(), link.rel.as_deref(), notebook_dir)
}

/// [`source_candidates`] for any linked file.
pub(crate) fn candidates(
    path: Option<&str>,
    rel: Option<&str>,
    notebook_dir: Option<&std::path::Path>,
) -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = path.iter().map(Into::into).collect();
    if let (Some(rel), Some(dir)) = (rel, notebook_dir) {
        let candidate = rel
            .split('/')
            .filter(|part| !part.is_empty())
            .fold(dir.to_path_buf(), |path, part| path.join(part));
        if !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    out
}

/// Inserts a table as an image. `png` is the drawn table with `pixels`, `size` its size in
/// pixels from [`render_svg`]. On paper pages it is shrunk to the page width if needed.
pub fn insert(
    file: &mut KritzelFile,
    page: &str,
    id: &str,
    source: Source,
    png: Vec<u8>,
    pixels: (u32, u32),
    size: (f64, f64),
) -> Result<(), String> {
    crate::assets::insert_image(file, page, id, "png", png, pixels)?;
    let page_ref = file
        .meta
        .pages
        .iter()
        .find(|p| p.id == page)
        .cloned()
        .ok_or("Seite nicht gefunden.")?;
    let scale = if page_ref.endless == Some(true) {
        1.0
    } else {
        (page_ref.w * 0.9 / size.0).min(1.0)
    };
    let src = format!("tables/{id}.{}", source.kind);
    let link = TableLink {
        src: src.clone(),
        path: source.path,
        rel: source.rel,
        kind: source.kind,
        sheet: source.sheet,
        w: size.0,
    };
    let image = image_mut(file, page, id).ok_or("Tabelle nicht gefunden.")?;
    image.w = size.0 * scale;
    image.h = size.1 * scale;
    image.x = ((page_ref.w - image.w) / 2.0).max(0.0);
    image.y = ((page_ref.h - image.h) / 3.0).max(0.0);
    image.extra.insert(
        "table".into(),
        serde_json::to_value(link).map_err(|e| e.to_string())?,
    );
    file.set_entry(&src, source.data);
    Ok(())
}

/// Replaces the data and image of a table under a new file name so undo shows the old state.
/// Position and font size stay; the size follows the content.
pub fn update(
    file: &mut KritzelFile,
    page: &str,
    id: &str,
    data: Vec<u8>,
    png: Vec<u8>,
    size: (f64, f64),
    sheet: Option<String>,
) -> Result<(), String> {
    let kind = image_mut(file, page, id)
        .and_then(|image| link_of(image))
        .ok_or("Das Bild ist keine Tabelle.")?
        .kind;
    let mut version = 2;
    while file.entry(&format!("images/{id}-v{version}.png")).is_some()
        || file
            .entry(&format!("tables/{id}-v{version}.{kind}"))
            .is_some()
    {
        version += 1;
    }
    let name = format!("{id}-v{version}.png");
    let src = format!("tables/{id}-v{version}.{kind}");
    let image = image_mut(file, page, id).ok_or("Tabelle nicht gefunden.")?;
    let mut link = link_of(image).ok_or("Das Bild ist keine Tabelle.")?;
    let k = if link.w > 0.0 { image.w / link.w } else { 1.0 };
    image.w = size.0 * k;
    image.h = size.1 * k;
    image.file = name.clone();
    link.src = src.clone();
    link.w = size.0;
    if sheet.is_some() {
        link.sheet = sheet;
    }
    image.extra.insert(
        "table".into(),
        serde_json::to_value(link).map_err(|e| e.to_string())?,
    );
    file.set_entry(&format!("images/{name}"), png);
    file.set_entry(&src, data);
    Ok(())
}

/// Embedded data of a table.
pub fn data<'a>(file: &'a KritzelFile, link: &TableLink) -> Option<&'a [u8]> {
    file.entry(&link.src)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_files_round_trip_byte_for_byte() {
        for text in [
            "Zeit;Spannung\r\n0;1,5\r\n1;\"2;3\"\r\n".as_bytes(),
            b"a,b\n1,2\n3,\"x\"\"y\"",
            b"\xEF\xBB\xBFName\tWert\nA\t\"mehr\nzeilig\"\n",
        ] {
            let csv = Csv::parse(text).unwrap();
            assert_eq!(csv.write(), text, "{:?}", String::from_utf8_lossy(text));
        }
    }

    #[test]
    fn excel_semicolons_quotes_and_line_endings_survive_an_edit() {
        let text = "Zeit;Spannung;Notiz\r\n0;1,5;\"a;b\"\r\n1;2,0;ok\r\n";
        let mut csv = Csv::parse(text.as_bytes()).unwrap();
        assert_eq!((csv.delimiter, csv.newline), (';', "\r\n"));
        assert_eq!(csv.cell(1, 2), "a;b");
        assert!(csv.set_cell(2, 1, "2,5"));
        assert!(!csv.set_cell(2, 1, "2,5"));
        assert_eq!(
            String::from_utf8(csv.write()).unwrap(),
            "Zeit;Spannung;Notiz\r\n0;1,5;\"a;b\"\r\n1;2,5;ok\r\n"
        );
        csv.set_cell(3, 0, "say \"hi\"");
        assert!(String::from_utf8(csv.write())
            .unwrap()
            .ends_with("\r\n\"say \"\"hi\"\"\"\r\n"));
        assert_eq!(csv.columns(), 3);
        csv.add_column();
        csv.add_row();
        assert_eq!((csv.columns(), csv.rows.len()), (4, 5));
        assert!(String::from_utf8(csv.write())
            .unwrap()
            .starts_with("Zeit;Spannung;Notiz;\r\n"));
    }

    #[test]
    fn non_utf8_files_are_refused_instead_of_damaged() {
        assert!(Csv::parse(b"Gr\xF6sse;1\n").is_err());
    }

    #[test]
    fn rendering_escapes_text_aligns_numbers_and_notes_hidden_rows() {
        let mut text = String::from("Name;Wert\n<a&b>;1.234,5\n");
        for i in 0..70 {
            text.push_str(&format!("z{i};{i}\n"));
        }
        let csv = Csv::parse(text.as_bytes()).unwrap();
        let out = render_svg(&csv, "Inter");
        assert!(out.svg.contains("&lt;a&amp;b&gt;"));
        assert!(out.svg.contains(r#"text-anchor="end">1.234,5<"#));
        assert!(out.svg.contains("12 weitere Zeilen"));
        assert_eq!(out.height, (MAX_ROWS as f64 + 1.0) * ROW);
        assert!(numeric("−3,5 %") && numeric("1'000") && !numeric("Mai 3") && !numeric("-"));
    }

    #[test]
    fn tables_insert_as_images_with_link_and_keep_their_scale_after_edits() {
        let mut file = KritzelFile::new(
            serde_json::from_value(serde_json::json!({"id":"n","title":"T","pages":[{"id":"p","w":400,"h":800,"tpl":"BLANK"}]}))
                .unwrap(),
        );
        let source = Source {
            data: b"a;b\n".to_vec(),
            kind: "csv".into(),
            sheet: None,
            path: Some("/x.csv".into()),
            rel: None,
        };
        insert(
            &mut file,
            "p",
            "tbl1",
            source,
            vec![1],
            (1, 1),
            (800.0, 52.0),
        )
        .unwrap();
        let Element::Image(image) = &file.pages["p"].elements[0] else {
            panic!()
        };
        assert_eq!(image.w, 360.0);
        assert!((image.h - 23.4).abs() < 1e-9);
        let link = link_of(image).unwrap();
        assert_eq!(
            (link.src.as_str(), link.path.as_deref()),
            ("tables/tbl1.csv", Some("/x.csv"))
        );
        assert_eq!(data(&file, &link), Some(&b"a;b\n"[..]));
        update(
            &mut file,
            "p",
            "tbl1",
            b"a;c\n".to_vec(),
            vec![2],
            (400.0, 78.0),
            None,
        )
        .unwrap();
        let Element::Image(image) = &file.pages["p"].elements[0] else {
            panic!()
        };
        assert_eq!((image.w, image.file.as_str()), (180.0, "tbl1-v2.png"));
        assert!((image.h - 35.1).abs() < 1e-9);
        let link = link_of(image).unwrap();
        assert_eq!(data(&file, &link), Some(&b"a;c\n"[..]));
        assert_eq!(
            file.entry("images/tbl1.png"),
            Some(&[1u8][..]),
            "alter Stand bleibt für Rückgängig"
        );
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn layout_finds_cells_and_blank_csv_has_a_header_and_empty_rows() {
        let csv = Csv::parse(&Csv::blank(3, 4)).unwrap();
        assert_eq!((csv.rows.len(), csv.columns()), (4, 3));
        assert_eq!((csv.cell(0, 0), csv.cell(3, 2)), ("Spalte 1", ""));
        let layout = layout(&csv);
        assert_eq!((layout.rows, layout.cols), (4, 3));
        let [l, t, r, b] = layout.cell_rect(2, 1);
        assert_eq!(layout.cell_at((l + r) / 2.0, (t + b) / 2.0), Some((2, 1)));
        assert_eq!(layout.cell_at(layout.width + 1.0, 5.0), None);
        assert_eq!(layout.cell_at(5.0, layout.height + 1.0), None);
        assert!(layout.widths.iter().all(|w| *w >= 64.0));
    }

    #[test]
    fn links_keep_a_path_relative_to_the_notebook_folder() {
        use std::path::Path;
        let dir = Path::new("/home/a/Mathe/01 Kritzel");
        assert_eq!(
            relative_path(dir, Path::new("/home/a/Mathe/01 Kritzel/Messung.csv")).as_deref(),
            Some("Messung.csv")
        );
        assert_eq!(
            relative_path(dir, Path::new("/home/a/Mathe/Messdaten.xlsx")).as_deref(),
            Some("../Messdaten.xlsx")
        );
        assert_eq!(
            relative_path(dir, Path::new("/etc/x.csv")),
            None,
            "nur über die Wurzel"
        );
        let link = TableLink {
            src: "tables/t.csv".into(),
            path: Some("/alt/Messung.csv".into()),
            rel: Some("../Messdaten.xlsx".into()),
            kind: "csv".into(),
            sheet: None,
            w: 100.0,
        };
        let candidates = source_candidates(&link, Some(Path::new("/neu/Mathe/01 Kritzel")));
        assert_eq!(
            candidates,
            [
                Path::new("/alt/Messung.csv").to_path_buf(),
                Path::new("/neu/Mathe/01 Kritzel/../Messdaten.xlsx").to_path_buf()
            ]
        );
    }
}
