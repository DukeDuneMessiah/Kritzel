//! Typed text in exported PDFs, in the fonts the app shows it in.
//!
//! The host hands over the fonts of its text boxes ([`TextFonts`]). Text is shaped the way egui does it on screen (the
//! same fallback font per letter, the same kerning), so every line breaks at the same place. Each font used goes into
//! the file once, reduced to the letters that occur ([`Embedded`]), with their text for searching and copying.
//! Without fonts the caller falls back to the standard font Helvetica, which only has the letters of WinAnsi.
use crate::pdf_overlay::{deflate, fmt, stream};
use crate::text::{FontKey, Measure, RunFont};
use harfrust::{BufferFlags, ShapeOptions, ShaperData, UnicodeBuffer};
use skrifa::raw::{types::Tag, TableProvider};
use skrifa::{FontRef, MetadataProvider};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

/// Content of a font file, shared with the host.
pub type FontBytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// A font of the host.
#[derive(Clone)]
pub struct FontFace {
    pub name: String,
    pub bytes: FontBytes,
    /// Size of its letters relative to the text size (the app draws its symbol fonts smaller).
    pub scale: f64,
}

struct Face {
    font: FontFace,
    shaper: ShaperData,
    units: f64,
    /// Its letters, read once: measuring asks for every letter of a text many times.
    glyphs: HashMap<char, u32>,
}

impl Face {
    /// `None` for a file that cannot be embedded (unreadable or without TrueType outlines).
    fn new(font: FontFace) -> Option<Self> {
        let (shaper, units, glyphs) = {
            let file = FontRef::new((*font.bytes).as_ref()).ok()?;
            file.glyf().ok()?;
            let units = f64::from(file.head().ok()?.units_per_em());
            let glyphs = file
                .charmap()
                .mappings()
                .filter_map(|(c, id)| Some((char::from_u32(c)?, id.to_u32())))
                .filter(|(_, id)| *id != 0)
                .collect();
            (ShaperData::new(&file), units, glyphs)
        };
        (units > 0.0).then_some(Face {
            font,
            shaper,
            units,
            glyphs,
        })
    }

    fn file(&self) -> FontRef<'_> {
        FontRef::new((*self.font.bytes).as_ref()).expect("checked in Face::new")
    }

    /// Width of a glyph in em, without kerning.
    fn advance(&self, file: &FontRef<'_>, glyph: u32) -> f64 {
        let width = file
            .hmtx()
            .ok()
            .and_then(|t| t.advance(skrifa::GlyphId::new(glyph)));
        f64::from(width.unwrap_or(0)) / self.units
    }
}

/// A placed glyph; lengths in em of its font.
struct Glyph {
    id: u32,
    /// The letters it stands for, in the shaped text (empty for a further glyph of the same letters).
    text: Range<usize>,
    advance: f64,
    dx: f64,
    dy: f64,
}

/// Neighbouring glyphs of one font.
struct Run {
    face: usize,
    glyphs: Vec<Glyph>,
}

/// The fonts of the host's text boxes: per kind and weight the font and its fallbacks.
pub struct TextFonts {
    faces: Vec<Face>,
    chains: HashMap<(FontKey, bool), Vec<usize>>,
}

impl std::fmt::Debug for TextFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.faces.iter().map(|face| &face.font.name))
            .finish()
    }
}

impl TextFonts {
    /// `chain` names the fonts for a kind of text and bold or not, the preferred one first. `None` if a kind is left
    /// without any usable font.
    pub fn new(
        faces: impl IntoIterator<Item = FontFace>,
        chain: impl Fn(FontKey, bool) -> Vec<String>,
    ) -> Option<Self> {
        let faces: Vec<Face> = faces.into_iter().filter_map(Face::new).collect();
        let mut chains = HashMap::new();
        for key in FontKey::ALL {
            for bold in [false, true] {
                let found: Vec<usize> = chain(key, bold)
                    .iter()
                    .filter_map(|name| faces.iter().position(|f| f.font.name == *name))
                    .collect();
                if found.is_empty() {
                    return None;
                }
                chains.insert((key, bold), found);
            }
        }
        Some(TextFonts { faces, chains })
    }

    /// The first font that has the letter, otherwise the preferred one (which then shows its empty box).
    fn face_for(&self, chain: &[usize], c: char) -> usize {
        // Tabs and thin spaces are drawn as a space (see `shape_run`).
        let c = if narrow_or_tab(c) { ' ' } else { c };
        chain
            .iter()
            .copied()
            .find(|i| self.faces[*i].glyphs.contains_key(&c))
            .unwrap_or(chain[0])
    }

    fn shape(&self, font: &RunFont, s: &str) -> Vec<Run> {
        let chain = &self.chains[&(font.key, font.bold)];
        let mut parts: Vec<(usize, Range<usize>)> = Vec::new();
        for (at, cluster) in s.grapheme_indices(true) {
            let face = cluster
                .chars()
                .next()
                .map_or(chain[0], |c| self.face_for(chain, c));
            let end = at + cluster.len();
            match parts.last_mut() {
                Some((last, range)) if *last == face => range.end = end,
                _ => parts.push((face, at..end)),
            }
        }
        let last = parts.len().saturating_sub(1);
        parts
            .into_iter()
            .enumerate()
            .map(|(i, (face, range))| {
                let mut flags = BufferFlags::empty();
                if i == 0 {
                    flags |= BufferFlags::BEGINNING_OF_TEXT;
                }
                if i == last {
                    flags |= BufferFlags::END_OF_TEXT;
                }
                Run {
                    face,
                    glyphs: self.shape_run(
                        &self.faces[face],
                        &s[range.clone()],
                        range.start,
                        flags,
                    ),
                }
            })
            .collect()
    }

    /// Shapes `s` with one font; `start` is where it begins in the whole text.
    fn shape_run(&self, face: &Face, s: &str, start: usize, flags: BufferFlags) -> Vec<Glyph> {
        let file = face.file();
        let mut buffer = UnicodeBuffer::new();
        buffer.set_flags(flags);
        buffer.push_str(s);
        buffer.guess_segment_properties();
        let shaped = face
            .shaper
            .shaper(&file)
            .build()
            .shape(buffer, ShapeOptions::new());
        // Where each group of letters that became one or more glyphs starts, and after the last one the end.
        let mut starts: Vec<usize> = shaped
            .glyph_infos()
            .iter()
            .map(|i| i.cluster as usize)
            .collect();
        starts.push(s.len());
        starts.sort_unstable();
        starts.dedup();
        let em = |v: i32| f64::from(v) / face.units;
        let mut previous = None;
        let mut out = Vec::new();
        for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            let at = info.cluster as usize;
            let first = previous != Some(at);
            previous = Some(at);
            let end = starts
                .get(starts.partition_point(|v| *v <= at))
                .copied()
                .unwrap_or(s.len());
            let mut glyph = Glyph {
                id: info.glyph_id,
                text: if first {
                    start + at..start + end
                } else {
                    start + end..start + end
                },
                advance: em(pos.x_advance),
                dx: em(pos.x_offset),
                dy: em(pos.y_offset),
            };
            let c = s[at..].chars().next().unwrap_or(' ');
            if narrow_or_tab(c) {
                // As egui draws them: a tab is four spaces wide, a thin space half a space.
                let space = face.glyphs.get(&' ').copied().unwrap_or(0);
                glyph.id = space;
                glyph.advance = face.advance(&file, space) * if c == '\t' { 4.0 } else { 0.5 };
            } else if glyph.id == 0 && !first {
                // One empty box per missing letter.
                continue;
            }
            out.push(glyph);
        }
        out
    }
}

impl Measure for TextFonts {
    fn width(&self, font: &RunFont, s: &str) -> f64 {
        self.shape(font, s)
            .iter()
            .map(|run| {
                let em: f64 = run.glyphs.iter().map(|g| g.advance).sum();
                em * self.faces[run.face].font.scale * font.size
            })
            .sum()
    }
}

fn narrow_or_tab(c: char) -> bool {
    matches!(c, '\t' | '\u{2009}' | '\u{202F}')
}

/// The glyphs of one font that a file uses. Their number in the file is the position + 1 (0 is the empty box every
/// font starts with). A glyph that stands for different letters gets a number for each of them, so the text stays right.
#[derive(Default)]
struct Subset {
    glyphs: Vec<(u32, String)>,
    numbers: HashMap<(u32, String), usize>,
}

impl Subset {
    fn number(&mut self, glyph: u32, text: &str) -> usize {
        let key = (glyph, text.to_owned());
        if let Some(n) = self.numbers.get(&key) {
            return *n;
        }
        self.glyphs.push(key.clone());
        self.numbers.insert(key, self.glyphs.len());
        self.glyphs.len()
    }
}

/// Fonts of one PDF file: collects what the pages show and writes it at the end.
pub(crate) struct Embedded {
    fonts: Arc<TextFonts>,
    used: BTreeMap<usize, Subset>,
}

/// PDF objects per embedded font (font, its description as a CID font, metrics, file, text of the glyphs).
pub(crate) const FONT_OBJECTS: usize = 5;

impl Embedded {
    pub(crate) fn new(fonts: Arc<TextFonts>) -> Self {
        Embedded {
            fonts,
            used: BTreeMap::new(),
        }
    }

    pub(crate) fn fonts(&self) -> &Arc<TextFonts> {
        &self.fonts
    }

    /// Operators that show `s` from the current text position. The fonts are called `/G<index>`; their indices are
    /// added to `faces` so the page can list them.
    pub(crate) fn show(&mut self, font: &RunFont, s: &str, faces: &mut Vec<usize>) -> String {
        let fonts = self.fonts.clone();
        let mut out = String::new();
        for run in fonts.shape(font, s) {
            let face = &fonts.faces[run.face];
            let file = face.file();
            if !faces.contains(&run.face) {
                faces.push(run.face);
            }
            let subset = self.used.entry(run.face).or_default();
            let size = font.size * face.font.scale;
            let _ = write!(out, "/G{} {} Tf [", run.face, fmt(size));
            // Distance still to move left, in em, and the current height above the baseline.
            let (mut shift, mut rise) = (0.0, 0.0);
            let mut open = false;
            for g in &run.glyphs {
                if (g.dy - rise).abs() > 1e-6 {
                    rise = g.dy;
                    let close = if std::mem::take(&mut open) { ">" } else { "" };
                    let _ = write!(out, "{close}] TJ {} Ts [", fmt(rise * size));
                }
                shift -= g.dx;
                if shift.abs() * 1000.0 >= 0.01 {
                    let close = if std::mem::take(&mut open) { ">" } else { "" };
                    let _ = write!(out, "{close}{} ", fmt(shift * 1000.0));
                    shift = 0.0;
                }
                if !std::mem::replace(&mut open, true) {
                    out.push('<');
                }
                let _ = write!(out, "{:04X}", subset.number(g.id, &s[g.text.clone()]));
                shift += g.dx + face.advance(&file, g.id) - g.advance;
            }
            if open {
                out.push('>');
            }
            if shift.abs() * 1000.0 >= 0.01 {
                let _ = write!(out, "{}", fmt(shift * 1000.0));
            }
            out.push_str("] TJ ");
            if rise != 0.0 {
                out.push_str("0 Ts ");
            }
        }
        out
    }

    /// The objects of font `face` for the numbers `id` to `id + FONT_OBJECTS - 1`.
    pub(crate) fn objects(&self, face: usize, id: usize) -> [Vec<u8>; FONT_OBJECTS] {
        let empty = Subset::default();
        let subset = self.used.get(&face).unwrap_or(&empty);
        let face = &self.fonts.faces[face];
        let file = face.file();
        let glyphs: Vec<u32> = std::iter::once(0)
            .chain(subset.glyphs.iter().map(|(id, _)| *id))
            .collect();
        let program = truetype_subset(&file, &glyphs).unwrap_or_default();
        let name: String = face
            .font
            .name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        let name = format!("{}+{name}", subset_tag(&program));
        let widths: Vec<String> = glyphs
            .iter()
            .map(|g| fmt(face.advance(&file, *g) * 1000.0))
            .collect();
        let per_mille = |v: i16| fmt(f64::from(v) * 1000.0 / face.units);
        let bbox = file.head().map_or_else(
            |_| "0 0 1000 1000".to_string(),
            |h| {
                [h.x_min(), h.y_min(), h.x_max(), h.y_max()]
                    .map(per_mille)
                    .join(" ")
            },
        );
        let (ascent, descent) = file.hhea().map_or_else(
            |_| ("800".to_string(), "-200".to_string()),
            |h| {
                (
                    per_mille(h.ascender().to_i16()),
                    per_mille(h.descender().to_i16()),
                )
            },
        );
        [
            format!(
                "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H \
                 /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>",
                id + 1,
                id + 4
            )
            .into_bytes(),
            format!(
                "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} \
                 /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
                 /FontDescriptor {} 0 R /CIDToGIDMap /Identity /W [0 [{}]] >>",
                id + 2,
                widths.join(" ")
            )
            .into_bytes(),
            format!(
                "<< /Type /FontDescriptor /FontName /{name} /Flags 4 /FontBBox [{bbox}] /ItalicAngle 0 \
                 /Ascent {ascent} /Descent {descent} /CapHeight {ascent} /StemV 80 /FontFile2 {} 0 R >>",
                id + 3
            )
            .into_bytes(),
            stream(
                &format!("/Length1 {} /Filter /FlateDecode", program.len()),
                &deflate(&program),
            ),
            stream(
                "/Filter /FlateDecode",
                &deflate(to_unicode(&subset.glyphs).as_bytes()),
            ),
        ]
    }
}

/// Six capital letters that mark a reduced font; different letters used, different mark.
fn subset_tag(program: &[u8]) -> String {
    let mut hash = program.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
    });
    (0..6)
        .map(|_| {
            let letter = char::from(b'A' + (hash % 26) as u8);
            hash /= 26;
            letter
        })
        .collect()
}

/// Table glyph number → text for searching and copying.
fn to_unicode(glyphs: &[(u32, String)]) -> String {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let rows: Vec<String> = glyphs
        .iter()
        .enumerate()
        .filter(|(_, (_, text))| !text.is_empty())
        .map(|(i, (_, text))| {
            let utf16: String = text.encode_utf16().map(|u| format!("{u:04X}")).collect();
            format!("<{:04X}> <{utf16}>\n", i + 1)
        })
        .collect();
    // At most 100 entries per block.
    for block in rows.chunks(100) {
        let _ = write!(
            out,
            "{} beginbfchar\n{}endbfchar\n",
            block.len(),
            block.concat()
        );
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

/// TrueType file with just these glyphs, numbered in this order (parts of composite glyphs follow after them), and only
/// the tables a PDF needs. Hinting is left out, together with the tables it would need.
fn truetype_subset(file: &FontRef<'_>, glyphs: &[u32]) -> Option<Vec<u8>> {
    let table = |tag: &[u8; 4]| Some(file.table_data(Tag::new(tag))?.as_bytes());
    let (loca, glyf) = (table(b"loca")?, table(b"glyf")?);
    let mut head = table(b"head")?.to_vec();
    let mut hhea = table(b"hhea")?.to_vec();
    let mut maxp = table(b"maxp")?.to_vec();
    if head.len() < 54 || hhea.len() < 36 || maxp.len() < 6 {
        return None;
    }
    let long = u16_at(&head, 50)? != 0;
    let offset = |i: usize| -> Option<usize> {
        if long {
            Some(u32::from_be_bytes(loca.get(i * 4..i * 4 + 4)?.try_into().ok()?) as usize)
        } else {
            Some(usize::from(u16_at(loca, i * 2)?) * 2)
        }
    };
    let hmtx = file.hmtx().ok()?;

    let mut order = glyphs.to_vec();
    let mut parts: HashMap<u32, u16> = HashMap::new();
    let (mut new_loca, mut new_glyf, mut new_hmtx) = (Vec::new(), Vec::new(), Vec::new());
    let mut i = 0;
    while let Some(&id) = order.get(i) {
        new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
        let at = id as usize;
        let data = offset(at)
            .zip(offset(at + 1))
            .and_then(|(a, b)| glyf.get(a..b))
            .unwrap_or_default();
        let copy = copy_glyph(data, |part| {
            *parts.entry(part).or_insert_with(|| {
                order.push(part);
                (order.len() - 1) as u16
            })
        });
        new_glyf.extend_from_slice(&copy.unwrap_or_default());
        new_glyf.resize(new_glyf.len().next_multiple_of(4), 0);
        let glyph = skrifa::GlyphId::new(id);
        new_hmtx.extend_from_slice(&hmtx.advance(glyph).unwrap_or(0).to_be_bytes());
        new_hmtx.extend_from_slice(&hmtx.side_bearing(glyph).unwrap_or(0).to_be_bytes());
        i += 1;
    }
    new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
    let count = u16::try_from(order.len()).ok()?.to_be_bytes();
    head[8..12].fill(0);
    head[50..52].copy_from_slice(&1u16.to_be_bytes());
    hhea[34..36].copy_from_slice(&count);
    maxp[4..6].copy_from_slice(&count);

    let tables: [(&[u8; 4], Vec<u8>); 6] = [
        (b"glyf", new_glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", new_hmtx),
        (b"loca", new_loca),
        (b"maxp", maxp),
    ];
    let sum = |d: &[u8]| {
        d.chunks(4).fold(0u32, |s, c| {
            let mut word = [0; 4];
            word[..c.len()].copy_from_slice(c);
            s.wrapping_add(u32::from_be_bytes(word))
        })
    };
    let mut out = vec![0, 1, 0, 0];
    // Number of tables and the values for a binary search among six of them.
    for v in [6u16, 64, 2, 32] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    let mut at = 12 + 16 * tables.len();
    let mut head_at = 0;
    for (tag, data) in &tables {
        if *tag == b"head" {
            head_at = at;
        }
        out.extend_from_slice(*tag);
        for v in [sum(data), at as u32, data.len() as u32] {
            out.extend_from_slice(&v.to_be_bytes());
        }
        at += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let adjustment = 0xB1B0_AFBAu32.wrapping_sub(sum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&adjustment.to_be_bytes());
    Some(out)
}

/// Copies one glyph without its hinting; `part` returns the new number of a glyph it is composed of.
fn copy_glyph(data: &[u8], mut part: impl FnMut(u32) -> u16) -> Option<Vec<u8>> {
    let contours = u16_at(data, 0)? as i16;
    if contours >= 0 {
        // Header, end points, length of the hinting, hinting, outline.
        let hints = 10 + 2 * contours as usize;
        let outline = hints + 2 + usize::from(u16_at(data, hints)?);
        let mut out = data[..hints].to_vec();
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(data.get(outline..)?);
        return Some(out);
    }
    let mut out = data.get(..10)?.to_vec();
    let mut at = 10;
    loop {
        const WORDS: u16 = 0x0001;
        const SCALE: u16 = 0x0008;
        const MORE: u16 = 0x0020;
        const TWO_SCALES: u16 = 0x0040;
        const MATRIX: u16 = 0x0080;
        const HINTS: u16 = 0x0100;
        let flags = u16_at(data, at)?;
        let id = u16_at(data, at + 2)?;
        let mut rest = if flags & WORDS != 0 { 4 } else { 2 };
        rest += match flags {
            f if f & SCALE != 0 => 2,
            f if f & TWO_SCALES != 0 => 4,
            f if f & MATRIX != 0 => 8,
            _ => 0,
        };
        out.extend_from_slice(&(flags & !HINTS).to_be_bytes());
        out.extend_from_slice(&part(u32::from(id)).to_be_bytes());
        out.extend_from_slice(data.get(at + 4..at + 4 + rest)?);
        at += 4 + rest;
        if flags & MORE == 0 {
            return Some(out);
        }
    }
}

#[cfg(test)]
#[path = "pdf_text_tests.rs"]
mod tests;
