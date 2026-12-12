//! Color palettes from the legacy Android ColorPalettes.kt, including custom colors.
use crate::settings::Settings;
pub const STANDARD: [u32; 9] = [
    0xff14161a, 0xffe5384d, 0xfff08a1c, 0xfff5c400, 0xff1fb36b, 0xff12b8d8, 0xff2f6bff, 0xffa53fe0,
    0xfff2408f,
];
pub struct Palette {
    pub name: &'static str,
    pub colors: &'static [u32],
}
pub const ALL: &[Palette] = &[
    Palette {
        name: "Standard",
        colors: &STANDARD,
    },
    Palette {
        name: "Wald",
        colors: &[
            0xff14342b, 0xff1f5c3a, 0xff3c8d40, 0xff7cb342, 0xffb7d58c, 0xff5d4037, 0xff8d6e63,
            0xffd7c4a1,
        ],
    },
    Palette {
        name: "Meer",
        colors: &[
            0xff0b2545, 0xff13518c, 0xff1c7ed6, 0xff3db5e6, 0xff8fddeb, 0xff0f8b8d, 0xff2ec4b6,
            0xffcbf3f0,
        ],
    },
    Palette {
        name: "Herbst",
        colors: &[
            0xff5c1a1b, 0xffa4262c, 0xffd9480f, 0xfff08c00, 0xfff2c14e, 0xff8a5a2b, 0xff6b7a2f,
            0xff3e2c23,
        ],
    },
    Palette {
        name: "Sonnenuntergang",
        colors: &[
            0xff2d1b4e, 0xff6a1b9a, 0xffc2185b, 0xfff4511e, 0xffff8f00, 0xffffc107, 0xffffe082,
            0xff37474f,
        ],
    },
    Palette {
        name: "Pastell",
        colors: &[
            0xfff4a6b7, 0xfff7c59f, 0xfff9e79f, 0xffb5e3b0, 0xffa8d8ea, 0xffc3b1e1, 0xffe8c9e8,
            0xffd6d6d6,
        ],
    },
    Palette {
        name: "Neon",
        colors: &[
            0xffff1744, 0xffff9100, 0xffffea00, 0xff00e676, 0xff00e5ff, 0xff2979ff, 0xffd500f9,
            0xffff4081,
        ],
    },
    Palette {
        name: "Erde",
        colors: &[
            0xff3b2f2f, 0xff6f4e37, 0xffa47551, 0xffc9a66b, 0xff8f9779, 0xff5e6b4e, 0xffb35a3c,
            0xffe4d5b7,
        ],
    },
    Palette {
        name: "Graustufen",
        colors: &[
            0xff000000, 0xff2b2b2b, 0xff4d4d4d, 0xff707070, 0xff949494, 0xffb8b8b8, 0xffdadada,
            0xffffffff,
        ],
    },
];
pub const CUSTOM_INDEX: i32 = ALL.len() as i32;
/// At most this many colors per custom palette (as many as fit into the color row of the pen menu, like the legacy
/// Android app).
pub const MAX_COLORS: usize = 16;
/// At most this many custom palettes.
pub const MAX_PALETTES: usize = 24;
/// Name of the first custom palette, as the legacy Android app calls it.
pub const FIRST_CUSTOM_NAME: &str = "Eigene";
/// Name of the custom palette that takes over the former own colors of the tool row (setting `extraColors`).
pub const EXTRA_COLORS_NAME: &str = "Eigene Farben";

/// Custom palette with a name. Colors as signed ARGB like `customColors` (Android `Int`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CustomPalette {
    pub name: String,
    #[serde(deserialize_with = "crate::settings::custom_colors")]
    pub colors: Vec<i64>,
}

impl CustomPalette {
    pub fn argb(&self) -> Vec<u32> {
        self.colors.iter().map(|c| *c as u32).collect()
    }
}

/// Result of an import: new palette and what was dropped.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ImportReport {
    pub slot: usize,
    pub name: String,
    pub colors: usize,
    /// Lines that were not a color (except header, name, columns and comments).
    pub skipped: usize,
    /// Colors beyond [`MAX_COLORS`] or duplicates.
    pub dropped: usize,
}

fn signed(color: u32) -> i64 {
    color as i32 as i64
}

impl Settings {
    /// Number of the selected custom palette, if a custom one is selected. Numbers that are too large point to the last
    /// one (the legacy Android app knows only one and treats every number from `CUSTOM_INDEX` on as "Eigene").
    pub fn custom_slot(&self) -> Option<usize> {
        self.slot_of(self.palette_index)
    }

    /// Like [`Self::custom_slot`] for any palette number (e.g. the marker's).
    pub fn slot_of(&self, index: i32) -> Option<usize> {
        (index >= CUSTOM_INDEX)
            .then(|| ((index - CUSTOM_INDEX) as usize).min(self.custom_palettes().len() - 1))
    }

    /// Different palettes for pens, marker, text boxes, tape and folders switched on (see `separatePalettes`).
    pub fn separate_palettes(&self) -> bool {
        self.separate_palettes_on
            .unwrap_or(self.marker_palette_index.is_some())
    }

    /// The marker's own palette as it applies now: `None` while it uses the pens' (also with the switch off).
    pub fn effective_marker_palette(&self) -> Option<i32> {
        self.marker_palette_index
            .filter(|_| self.separate_palettes())
    }

    /// Palette number of the marker: its own one, otherwise the pens'.
    pub fn marker_palette(&self) -> i32 {
        self.effective_marker_palette()
            .unwrap_or(self.palette_index)
    }

    /// The text boxes' own palette as it applies now: `None` while they use the pens' (also with the switch off).
    pub fn effective_text_palette(&self) -> Option<i32> {
        self.text_palette_index.filter(|_| self.separate_palettes())
    }

    /// Colors of the text boxes' palette (the pens' when they have none of their own).
    pub fn text_palette_colors(&self) -> Vec<u32> {
        self.palette_colors_of(self.effective_text_palette().unwrap_or(self.palette_index))
    }

    /// The tape's own palette as it applies now: `None` while it uses the pens' (also with the switch off).
    pub fn effective_tape_palette(&self) -> Option<i32> {
        self.tape_palette_index.filter(|_| self.separate_palettes())
    }

    /// Colors of the tape's palette (the pens' when it has none of its own).
    pub fn tape_palette_colors(&self) -> Vec<u32> {
        self.palette_colors_of(self.effective_tape_palette().unwrap_or(self.palette_index))
    }

    /// Colors of the folder palette as they apply now; `None` = the built-in folder colors (also with the switch off).
    pub fn folder_palette(&self) -> Option<Vec<u32>> {
        self.folder_palette_index
            .filter(|_| self.separate_palettes())
            .map(|index| self.palette_colors_of(index))
            .filter(|colors| !colors.is_empty())
    }

    /// The comments' own palette as it applies now: `None` while they use the built-in comment colors (also with the
    /// switch off).
    pub fn effective_comment_palette(&self) -> Option<i32> {
        self.comment_palette_index
            .filter(|_| self.separate_palettes())
    }

    /// Colors offered for comments: the chosen palette's, otherwise (also when it is empty) the built-in comment
    /// colors [`crate::comments::PALETTE`].
    pub fn comment_palette_colors(&self) -> Vec<u32> {
        self.effective_comment_palette()
            .map(|index| self.palette_colors_of(index))
            .filter(|colors| !colors.is_empty())
            .unwrap_or_else(|| crate::comments::PALETTE.to_vec())
    }

    /// Colors of the marker's palette (the pens' when it has none of its own).
    pub fn marker_palette_colors(&self) -> Vec<u32> {
        self.palette_colors_of(self.marker_palette())
    }

    /// Mixed color while the marker is chosen: like [`Self::add_custom_color`] for the pens' palette when the marker
    /// follows it; otherwise into the marker's custom palette (or the first one), which the marker then uses. The
    /// pens' palette stays as it is.
    pub fn add_marker_custom_color(&mut self, color: u32) {
        let Some(index) = self.effective_marker_palette() else {
            self.add_custom_color(color);
            return;
        };
        let pens = self.palette_index;
        self.add_custom_color_to(self.slot_of(index).unwrap_or(0), color);
        self.marker_palette_index = Some(self.palette_index);
        self.palette_index = pens;
    }

    /// Moves the former own colors of the tool row (`extraColors`) once into a new custom palette
    /// [`EXTRA_COLORS_NAME`], so none is lost; the chosen palettes stay. With [`MAX_PALETTES`] already there they go
    /// into the first custom palette as far as it has room. `true` if the settings changed.
    pub fn migrate_extra_colors(&mut self) -> bool {
        if self.extra_colors.is_empty() {
            return false;
        }
        let colors: Vec<u32> = self.extra_colors.iter().map(|c| *c as u32).collect();
        let pens = self.palette_index;
        if self
            .new_custom_palette(EXTRA_COLORS_NAME, &colors)
            .is_none()
        {
            for color in colors {
                self.insert_custom_color(0, usize::MAX, color);
            }
        }
        self.palette_index = pens;
        self.extra_colors.clear();
        true
    }

    /// All custom palettes; without a stored list, one "Eigene" from `customColors`.
    pub fn custom_palettes(&self) -> Vec<CustomPalette> {
        if self.custom_palettes.is_empty() {
            vec![CustomPalette {
                name: FIRST_CUSTOM_NAME.into(),
                colors: self.custom_colors.clone(),
            }]
        } else {
            self.custom_palettes.clone()
        }
    }

    /// Creates the list if only `customColors` exists, so it can be changed.
    fn materialize(&mut self) {
        if self.custom_palettes.is_empty() {
            self.custom_palettes = self.custom_palettes();
        }
    }

    /// `customColors` follows the first custom palette (legacy Android app, older versions).
    fn mirror(&mut self) {
        if let Some(first) = self.custom_palettes.first() {
            self.custom_colors = first.colors.clone();
        }
    }

    /// Palette affected by "Hinzufügen" (add) and "Entfernen" (remove): the selected custom one, otherwise the first.
    fn edit_slot(&self) -> usize {
        self.custom_slot().unwrap_or(0)
    }

    pub fn palette_name(&self) -> String {
        match self.custom_slot() {
            Some(slot) => self.custom_palettes()[slot].name.clone(),
            None => ALL[self.palette_index.clamp(0, CUSTOM_INDEX - 1) as usize]
                .name
                .into(),
        }
    }

    pub fn palette_colors(&self) -> Vec<u32> {
        self.palette_colors_of(self.palette_index)
    }

    /// Colors of the palette with this number (built-in or custom, like `palette_index`).
    pub fn palette_colors_of(&self, index: i32) -> Vec<u32> {
        match self.slot_of(index) {
            Some(slot) => self.custom_palettes()[slot].argb(),
            None => ALL[index.clamp(0, CUSTOM_INDEX - 1) as usize]
                .colors
                .to_vec(),
        }
    }

    /// Adds a color at the end of the selected custom palette (otherwise the first) and selects it. A color already
    /// contained stays in its place (like the legacy Android `distinct()`); beyond [`MAX_COLORS`] the oldest is
    /// dropped.
    pub fn add_custom_color(&mut self, color: u32) {
        self.add_custom_color_to(self.edit_slot(), color);
    }

    /// Like [`Self::add_custom_color`] for a specific custom palette.
    pub fn add_custom_color_to(&mut self, slot: usize, color: u32) {
        self.materialize();
        let slot = slot.min(self.custom_palettes.len() - 1);
        let colors = &mut self.custom_palettes[slot].colors;
        let color = signed(color | 0xFF00_0000);
        if !colors.contains(&color) {
            colors.push(color);
        }
        if colors.len() > MAX_COLORS {
            colors.drain(..colors.len() - MAX_COLORS);
        }
        self.palette_index = CUSTOM_INDEX + slot as i32;
        self.mirror();
    }

    pub fn remove_custom_color(&mut self, index: usize) -> bool {
        self.remove_custom_color_from(self.edit_slot(), index)
    }

    pub fn remove_custom_color_from(&mut self, slot: usize, index: usize) -> bool {
        self.materialize();
        let Some(palette) = self.custom_palettes.get_mut(slot) else {
            return false;
        };
        if index >= palette.colors.len() {
            return false;
        }
        palette.colors.remove(index);
        self.mirror();
        true
    }

    /// Changes color `index` of a custom palette to `color` in its place. Refused (`false`) if `color` is already
    /// another color of that palette, so no color is lost by merging two.
    pub fn replace_custom_color(&mut self, slot: usize, index: usize, color: u32) -> bool {
        self.materialize();
        let Some(palette) = self.custom_palettes.get_mut(slot) else {
            return false;
        };
        let color = signed(color | 0xFF00_0000);
        if index >= palette.colors.len()
            || palette
                .colors
                .iter()
                .enumerate()
                .any(|(i, c)| i != index && *c == color)
        {
            return false;
        }
        palette.colors[index] = color;
        self.mirror();
        true
    }

    /// Moves a color within a custom palette (drag and drop). `to` is the position after the move.
    pub fn move_custom_color(&mut self, slot: usize, from: usize, to: usize) -> bool {
        self.materialize();
        let Some(palette) = self.custom_palettes.get_mut(slot) else {
            return false;
        };
        if from >= palette.colors.len() || to >= palette.colors.len() {
            return false;
        }
        let color = palette.colors.remove(from);
        palette.colors.insert(to, color);
        self.mirror();
        true
    }

    /// Inserts a color at position `index` of a custom palette (dropping it between two existing ones). If it is
    /// already inside, it only moves to this position. A full palette ([`MAX_COLORS`]) accepts no new color (`false`).
    /// `index` counts as when dropping: 0 = before the first, length = at the end.
    pub fn insert_custom_color(&mut self, slot: usize, index: usize, color: u32) -> bool {
        self.materialize();
        let Some(palette) = self.custom_palettes.get_mut(slot) else {
            return false;
        };
        let color = signed(color | 0xFF00_0000);
        let mut index = index.min(palette.colors.len());
        if let Some(old) = palette.colors.iter().position(|c| *c == color) {
            palette.colors.remove(old);
            if old < index {
                index -= 1;
            }
        } else if palette.colors.len() >= MAX_COLORS {
            return false;
        }
        palette.colors.insert(index, color);
        self.mirror();
        true
    }

    fn unique_name(&self, wanted: &str, except: Option<usize>) -> String {
        let base = wanted.trim();
        let base = if base.is_empty() { "Palette" } else { base };
        let taken = |name: &str| {
            self.custom_palettes
                .iter()
                .enumerate()
                .any(|(i, p)| Some(i) != except && p.name.eq_ignore_ascii_case(name))
                || ALL.iter().any(|p| p.name.eq_ignore_ascii_case(name))
        };
        if !taken(base) {
            return base.into();
        }
        (2..)
            .map(|n| format!("{base} {n}"))
            .find(|name| !taken(name))
            .unwrap_or_else(|| base.into())
    }

    /// Creates a new custom palette (empty or with `colors`) and selects it. `None` if [`MAX_PALETTES`] already exist.
    pub fn new_custom_palette(&mut self, name: &str, colors: &[u32]) -> Option<usize> {
        self.materialize();
        if self.custom_palettes.len() >= MAX_PALETTES {
            return None;
        }
        let name = self.unique_name(name, None);
        let mut palette = CustomPalette {
            name,
            colors: Vec::new(),
        };
        for color in colors {
            let color = signed(color | 0xFF00_0000);
            if !palette.colors.contains(&color) && palette.colors.len() < MAX_COLORS {
                palette.colors.push(color);
            }
        }
        self.custom_palettes.push(palette);
        let slot = self.custom_palettes.len() - 1;
        self.palette_index = CUSTOM_INDEX + slot as i32;
        self.mirror();
        Some(slot)
    }

    /// Renames a custom palette; the name stays unique (otherwise "Name 2"). An empty name changes nothing.
    pub fn rename_custom_palette(&mut self, slot: usize, name: &str) -> bool {
        self.materialize();
        if slot >= self.custom_palettes.len() || name.trim().is_empty() {
            return false;
        }
        let name = self.unique_name(name, Some(slot));
        self.custom_palettes[slot].name = name;
        true
    }

    /// Deletes a custom palette. The last one stays as an empty "Eigene". The selection moves along.
    pub fn delete_custom_palette(&mut self, slot: usize) -> bool {
        self.materialize();
        if slot >= self.custom_palettes.len() {
            return false;
        }
        let selected = self.custom_slot();
        let marker = self.marker_palette_index.and_then(|i| self.slot_of(i));
        let text = self.text_palette_index.and_then(|i| self.slot_of(i));
        let tape = self.tape_palette_index.and_then(|i| self.slot_of(i));
        let folders = self.folder_palette_index.and_then(|i| self.slot_of(i));
        let comments = self.comment_palette_index.and_then(|i| self.slot_of(i));
        if self.custom_palettes.len() == 1 {
            self.custom_palettes[0] = CustomPalette {
                name: FIRST_CUSTOM_NAME.into(),
                colors: Vec::new(),
            };
        } else {
            self.custom_palettes.remove(slot);
        }
        match selected {
            Some(s) if s == slot => self.palette_index = 0,
            Some(s) if s > slot => self.palette_index -= 1,
            _ => {}
        }
        // The marker's own palette moves along; if it was the deleted one, the marker follows the pens again (the
        // text boxes and the tape too). The same for the folders' and the comments' palette: deleted, they go back to
        // their built-in colors.
        for (own, index) in [
            (marker, &mut self.marker_palette_index),
            (text, &mut self.text_palette_index),
            (tape, &mut self.tape_palette_index),
            (folders, &mut self.folder_palette_index),
            (comments, &mut self.comment_palette_index),
        ] {
            match own {
                Some(s) if s == slot => *index = None,
                Some(s) if s > slot => *index = Some(CUSTOM_INDEX + s as i32 - 1),
                _ => {}
            }
        }
        self.mirror();
        true
    }

    /// Takes over a GIMP palette (`.gpl`, like Xournal++) as a new custom palette and selects it.
    pub fn import_gpl(&mut self, text: &str, fallback_name: &str) -> Result<ImportReport, String> {
        let parsed = from_gpl(text)?;
        let name = parsed
            .name
            .unwrap_or_else(|| fallback_name.trim().to_owned());
        let mut unique = Vec::new();
        for color in &parsed.colors {
            if !unique.contains(color) {
                unique.push(*color);
            }
        }
        let dropped = parsed.colors.len() - unique.len().min(MAX_COLORS);
        let slot = self
            .new_custom_palette(&name, &unique)
            .ok_or_else(|| format!("Höchstens {MAX_PALETTES} eigene Paletten."))?;
        let palette = &self.custom_palettes[slot];
        Ok(ImportReport {
            slot,
            name: palette.name.clone(),
            colors: palette.colors.len(),
            skipped: parsed.skipped,
            dropped,
        })
    }

    /// Custom palette as a GIMP palette (file name, content).
    pub fn export_gpl(&self, slot: usize) -> Option<(String, String)> {
        let palettes = self.custom_palettes();
        let palette = palettes.get(slot)?;
        Some((
            file_name(&palette.name),
            to_gpl(&palette.name, &palette.argb()),
        ))
    }

    /// Built-in palette as a GIMP palette.
    pub fn export_builtin_gpl(index: usize) -> Option<(String, String)> {
        let palette = ALL.get(index)?;
        Some((
            file_name(palette.name),
            to_gpl(palette.name, palette.colors),
        ))
    }
}

/// File name for a palette: name without characters that file systems reject, with `.gpl`.
pub fn file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let clean = clean.trim().trim_matches('.');
    format!("{}.gpl", if clean.is_empty() { "Palette" } else { clean })
}

/// `#RRGGBB` of an ARGB color (opacity does not matter for pen colors).
pub fn hex(color: u32) -> String {
    format!("#{:06X}", color & 0x00FF_FFFF)
}

/// Parses a hex color: `#RGB`, `#RRGGBB`, also without `#` and with spaces. Returns opaque ARGB.
pub fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.trim().trim_start_matches('#').trim();
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = match digits.len() {
        3 => {
            let v = u32::from_str_radix(digits, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
            ((r * 17) << 16) | ((g * 17) << 8) | (b * 17)
        }
        6 => u32::from_str_radix(digits, 16).ok()?,
        _ => return None,
    };
    Some(0xFF00_0000 | rgb)
}

/// Hue 0–360, saturation and value 0–1 → opaque ARGB.
pub fn hsv_to_argb(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(360.0) / 60.0;
    let (s, v) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let byte = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    0xFF00_0000 | byte(r) << 16 | byte(g) << 8 | byte(b)
}

/// ARGB → (hue 0–360, saturation 0–1, value 0–1). Gray has hue 0.
pub fn argb_to_hsv(color: u32) -> (f32, f32, f32) {
    let r = ((color >> 16) & 0xFF) as f32 / 255.0;
    let g = ((color >> 8) & 0xFF) as f32 / 255.0;
    let b = (color & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    (h, s, max)
}

/// GIMP palette as Xournal++ reads and writes it: header `GIMP Palette`, `Name:`, comment, per line `R G B Name`.
pub fn to_gpl(name: &str, colors: &[u32]) -> String {
    let mut out = String::from("GIMP Palette\n");
    let name = name.replace(['\r', '\n'], " ");
    out.push_str(&format!("Name: {}\n#\n", name.trim()));
    for color in colors {
        let (r, g, b) = ((color >> 16) & 0xFF, (color >> 8) & 0xFF, color & 0xFF);
        out.push_str(&format!("{r:>3} {g:>3} {b:>3}\t{}\n", hex(*color)));
    }
    out
}

/// Parsed GIMP palette.
#[derive(Clone, Debug, PartialEq)]
pub struct GplPalette {
    pub name: Option<String>,
    pub colors: Vec<u32>,
    pub skipped: usize,
}

/// Reads a GIMP palette (Xournal++, GIMP, Inkscape, Krita). Tolerates a missing header, Windows line endings, tabs,
/// `Columns:` and comments; lines with `#RRGGBB` instead of three numbers count too. Error only if it has no color.
pub fn from_gpl(text: &str) -> Result<GplPalette, String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut name = None;
    let mut colors = Vec::new();
    let mut skipped = 0;
    for line in text.lines() {
        let line = line.trim();
        let comment = line.starts_with('#')
            && parse_hex(line.split_whitespace().next().unwrap_or("")).is_none();
        if line.is_empty() || comment || line.eq_ignore_ascii_case("GIMP Palette") {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim();
            if key.eq_ignore_ascii_case("Name") {
                let value = value.trim();
                if !value.is_empty() {
                    name = Some(value.to_owned());
                }
                continue;
            }
            if key.eq_ignore_ascii_case("Columns") {
                continue;
            }
        }
        let mut parts = line.split_whitespace();
        let first = parts.next().unwrap_or("");
        if let Some(color) = parse_hex(first).filter(|_| first.starts_with('#')) {
            colors.push(color);
            continue;
        }
        let rgb: Vec<u32> = std::iter::once(first)
            .chain(parts.by_ref().take(2))
            .map_while(|v| v.parse::<u32>().ok().filter(|v| *v <= 255))
            .collect();
        if let [r, g, b] = rgb[..] {
            colors.push(0xFF00_0000 | r << 16 | g << 8 | b);
        } else {
            skipped += 1;
        }
    }
    if colors.is_empty() {
        return Err("Keine Farben gefunden. Erwartet wird eine GIMP-Palette (.gpl), wie Xournal++ sie verwendet.".into());
    }
    Ok(GplPalette {
        name,
        colors,
        skipped,
    })
}

fn palettes_json(s: &Settings) -> Vec<serde_json::Value> {
    s.custom_palettes()
        .iter()
        .map(|p| serde_json::json!({"name": p.name, "colors": p.colors}))
        .collect()
}

pub fn json(settings_json: &str) -> Result<String, String> {
    let s: Settings = serde_json::from_str(settings_json).map_err(|e| e.to_string())?;
    serde_json::to_string(&serde_json::json!({
        "name": s.palette_name(),
        "customIndex": CUSTOM_INDEX,
        "customSlot": s.custom_slot(),
        "colors": s.palette_colors().into_iter().map(|c| c as i32).collect::<Vec<_>>(),
        "palettes": ALL.iter().map(|p| serde_json::json!({
            "name": p.name,
            "colors": p.colors.iter().map(|c| *c as i32).collect::<Vec<_>>()
        })).collect::<Vec<_>>(),
        "custom": palettes_json(&s),
        "maxColors": MAX_COLORS,
    }))
    .map_err(|e| e.to_string())
}

/// Commands for the legacy Android app (UniFFI `palette_command_json`): select, colors, custom palettes, import/export
/// `.gpl`. Response: `{"settings", "palette"}`, on export additionally `"file": {"name","text"}`, on import `"report"`.
pub fn command_json(settings_json: &str, request_json: &str) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    #[serde(tag = "op", rename_all = "snake_case")]
    enum Request {
        Read,
        Select {
            index: i32,
        },
        Add {
            color: i64,
        },
        Remove {
            index: usize,
        },
        NewPalette {
            name: String,
        },
        RenamePalette {
            slot: usize,
            name: String,
        },
        DeletePalette {
            slot: usize,
        },
        ImportGpl {
            text: String,
            name: String,
        },
        ExportGpl {
            slot: usize,
        },
        MoveColor {
            slot: usize,
            from: usize,
            to: usize,
        },
        InsertColor {
            slot: usize,
            index: usize,
            color: i64,
        },
    }
    let mut settings: Settings = serde_json::from_str(settings_json).map_err(|e| e.to_string())?;
    let request: Request = serde_json::from_str(request_json).map_err(|e| e.to_string())?;
    let mut extra = serde_json::Map::new();
    match request {
        Request::Read => {}
        Request::Select { index } => settings.palette_index = index,
        Request::Add { color } => settings.add_custom_color(color as u32),
        Request::Remove { index } => {
            settings.remove_custom_color(index);
        }
        Request::NewPalette { name } => {
            settings
                .new_custom_palette(&name, &[])
                .ok_or_else(|| format!("Höchstens {MAX_PALETTES} eigene Paletten."))?;
        }
        Request::RenamePalette { slot, name } => {
            settings.rename_custom_palette(slot, &name);
        }
        Request::DeletePalette { slot } => {
            settings.delete_custom_palette(slot);
        }
        Request::ImportGpl { text, name } => {
            let report = settings.import_gpl(&text, &name)?;
            extra.insert(
                "report".into(),
                serde_json::to_value(report).map_err(|e| e.to_string())?,
            );
        }
        Request::MoveColor { slot, from, to } => {
            settings.move_custom_color(slot, from, to);
        }
        Request::InsertColor { slot, index, color } => {
            settings.insert_custom_color(slot, index, color as u32);
        }
        Request::ExportGpl { slot } => {
            let (name, text) = settings
                .export_gpl(slot)
                .ok_or_else(|| "Diese Palette gibt es nicht.".to_string())?;
            extra.insert(
                "file".into(),
                serde_json::json!({"name": name, "text": text}),
            );
        }
    }
    let palette: serde_json::Value = serde_json::from_str(&json(
        &serde_json::to_string(&settings).map_err(|e| e.to_string())?,
    )?)
    .map_err(|e| e.to_string())?;
    let mut out = serde_json::Map::new();
    out.insert(
        "settings".into(),
        serde_json::to_value(&settings).map_err(|e| e.to_string())?,
    );
    out.insert("palette".into(), palette);
    out.extend(extra);
    serde_json::to_string(&out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_boxes_follow_the_pens_until_they_get_their_own_palette() {
        let mut s = Settings {
            palette_index: 2,
            ..Default::default()
        };
        assert_eq!(s.text_palette_colors(), ALL[2].colors);
        s.text_palette_index = Some(5);
        s.separate_palettes_on = Some(true);
        assert_eq!(s.text_palette_colors(), ALL[5].colors);
        assert_eq!(
            s.marker_palette_colors(),
            ALL[2].colors,
            "the marker keeps the pens'"
        );
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["textPalette"], 5);
        // Switched off, the text boxes use the pens' palette again; the choice stays stored.
        s.separate_palettes_on = Some(false);
        assert_eq!(s.text_palette_colors(), ALL[2].colors);
        assert_eq!(s.text_palette_index, Some(5));
        // A deleted custom palette of the text boxes: they follow the pens again.
        s.separate_palettes_on = Some(true);
        let slot = s.new_custom_palette("Text", &[0xFF00_00FF]).unwrap();
        s.text_palette_index = Some(CUSTOM_INDEX + slot as i32);
        s.new_custom_palette("Other", &[0xFF00_FF00]).unwrap();
        assert!(s.delete_custom_palette(slot));
        assert_eq!(s.text_palette_index, None);
    }

    #[test]
    fn the_tape_follows_the_pens_until_it_gets_its_own_palette() {
        let mut s = Settings {
            palette_index: 2,
            ..Default::default()
        };
        assert_eq!(s.tape_palette_colors(), ALL[2].colors);
        s.tape_palette_index = Some(6);
        s.separate_palettes_on = Some(true);
        assert_eq!(s.tape_palette_colors(), ALL[6].colors);
        assert_eq!(
            s.text_palette_colors(),
            ALL[2].colors,
            "the text keeps the pens'"
        );
        assert_eq!(serde_json::to_value(&s).unwrap()["tapePalette"], 6);
        // Switched off, the tape uses the pens' palette again; the choice stays stored.
        s.separate_palettes_on = Some(false);
        assert_eq!(s.tape_palette_colors(), ALL[2].colors);
        assert_eq!(s.tape_palette_index, Some(6));
        // A deleted custom palette of the tape: it follows the pens again; a later one moves along.
        s.separate_palettes_on = Some(true);
        let gone = s.new_custom_palette("Tape", &[0xFF00_00FF]).unwrap();
        s.tape_palette_index = Some(CUSTOM_INDEX + gone as i32);
        s.new_custom_palette("Other", &[0xFF00_FF00]).unwrap();
        assert!(s.delete_custom_palette(gone));
        assert_eq!(s.tape_palette_index, None);
    }

    #[test]
    fn comments_keep_their_built_in_colors_until_they_get_their_own_palette() {
        use crate::comments::PALETTE;
        let mut s = Settings {
            palette_index: 2,
            ..Default::default()
        };
        // Everyone starts with the built-in comment colors, not the pens' palette.
        assert_eq!(s.comment_palette_colors(), PALETTE);
        assert!(serde_json::to_value(&s)
            .unwrap()
            .get("commentPalette")
            .is_none());
        s.comment_palette_index = Some(6);
        assert_eq!(
            s.comment_palette_colors(),
            PALETTE,
            "only with the switch on"
        );
        s.separate_palettes_on = Some(true);
        assert_eq!(s.comment_palette_colors(), ALL[6].colors);
        assert_eq!(s.effective_comment_palette(), Some(6));
        assert_eq!(serde_json::to_value(&s).unwrap()["commentPalette"], 6);
        // Switched off: the built-in colors again; the choice stays stored.
        s.separate_palettes_on = Some(false);
        assert_eq!(s.comment_palette_colors(), PALETTE);
        assert_eq!(s.comment_palette_index, Some(6));
        // An empty custom palette shows the built-in colors; a deleted one returns to them, a later one moves along.
        s.separate_palettes_on = Some(true);
        let gone = s.new_custom_palette("Leer", &[]).unwrap();
        s.comment_palette_index = Some(CUSTOM_INDEX + gone as i32);
        assert_eq!(s.comment_palette_colors(), PALETTE);
        let kept = s.new_custom_palette("Kategorien", &[0xFF00_00FF]).unwrap();
        s.comment_palette_index = Some(CUSTOM_INDEX + kept as i32);
        assert_eq!(s.comment_palette_colors(), [0xFF00_00FF]);
        assert!(s.delete_custom_palette(gone));
        assert_eq!(
            s.comment_palette_index,
            Some(CUSTOM_INDEX + kept as i32 - 1)
        );
        assert_eq!(s.comment_palette_colors(), [0xFF00_00FF]);
        assert!(s.delete_custom_palette(kept - 1));
        assert_eq!(s.comment_palette_index, None);
        assert_eq!(s.comment_palette_colors(), PALETTE);
    }

    #[test]
    fn the_marker_follows_the_pens_until_it_gets_its_own_palette() {
        let mut s = Settings {
            palette_index: 2,
            ..Default::default()
        };
        assert_eq!(s.marker_palette(), 2);
        assert_eq!(s.marker_palette_colors(), s.palette_colors());
        s.marker_palette_index = Some(5);
        assert_eq!(s.marker_palette_colors(), ALL[5].colors);
        assert_eq!(s.palette_colors(), ALL[2].colors, "the pens keep theirs");
        // Stored only when set, so older settings stay as they were.
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["markerPalette"], 5);
        s.marker_palette_index = None;
        let json = serde_json::to_value(&s).unwrap();
        assert!(json.get("markerPalette").is_none());
        let back: Settings = serde_json::from_value(json).unwrap();
        assert_eq!(back.marker_palette_index, None);
    }

    #[test]
    fn the_switch_turns_the_own_palettes_off_and_remembers_them() {
        let mut s = Settings {
            palette_index: 2,
            marker_palette_index: Some(5),
            folder_palette_index: Some(CUSTOM_INDEX),
            ..Default::default()
        };
        s.add_custom_color(0xFF12_3456);
        s.palette_index = 2;
        // Never switched: on, because the marker already has its own palette (settings from before the switch).
        assert!(s.separate_palettes());
        assert_eq!(s.marker_palette_colors(), ALL[5].colors);
        assert_eq!(s.folder_palette(), Some(vec![0xFF12_3456]));
        // Off: the marker uses the pens' palette, folders the built-in colors; the choices stay stored.
        s.separate_palettes_on = Some(false);
        assert_eq!(s.effective_marker_palette(), None);
        assert_eq!(s.marker_palette_colors(), ALL[2].colors);
        assert_eq!(s.folder_palette(), None);
        assert_eq!(
            (s.marker_palette_index, s.folder_palette_index),
            (Some(5), Some(CUSTOM_INDEX))
        );
        // A mixed marker color then goes into the pens' palette.
        s.add_marker_custom_color(0xFF00_0007);
        assert_eq!(s.marker_palette_index, Some(5));
        // On again: both come back.
        s.separate_palettes_on = Some(true);
        assert_eq!(s.marker_palette_colors(), ALL[5].colors);
        assert!(s.folder_palette().is_some());
        // Stored only once set; older settings load unchanged.
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert!(json.get("separatePalettes").is_none() && json.get("folderPalette").is_none());
        assert!(!Settings::default().separate_palettes());
        // An empty custom palette shows the built-in folder colors.
        s.new_custom_palette("Leer", &[]).unwrap();
        s.folder_palette_index = Some(CUSTOM_INDEX + 1);
        assert_eq!(s.folder_palette(), None);
    }

    #[test]
    fn deleting_the_folders_palette_returns_to_the_built_in_colors() {
        let mut s = Settings::default();
        for name in ["A", "B"] {
            s.new_custom_palette(name, &[0xFF00_0001]).unwrap();
        }
        s.palette_index = 0;
        s.folder_palette_index = Some(CUSTOM_INDEX + 2);
        s.delete_custom_palette(1);
        assert_eq!(s.folder_palette_index, Some(CUSTOM_INDEX + 1));
        s.delete_custom_palette(1);
        assert_eq!(s.folder_palette_index, None);
    }

    #[test]
    fn a_mixed_marker_color_goes_into_the_markers_palette_only() {
        let mut s = Settings::default();
        s.new_custom_palette("Stifte", &[0xFF00_0001]).unwrap();
        s.new_custom_palette("Marker", &[0xFF00_0002]).unwrap();
        s.palette_index = 3;
        s.marker_palette_index = Some(CUSTOM_INDEX + 2);
        s.add_marker_custom_color(0xFF00_0003);
        assert_eq!(s.palette_index, 3, "the pens' palette stays");
        assert_eq!(s.marker_palette_index, Some(CUSTOM_INDEX + 2));
        assert_eq!(s.marker_palette_colors(), vec![0xFF00_0002, 0xFF00_0003]);
        // A marker on a built-in palette gets the first custom one.
        s.marker_palette_index = Some(4);
        s.add_marker_custom_color(0xFF00_0004);
        assert_eq!(s.marker_palette_index, Some(CUSTOM_INDEX));
        assert_eq!(s.palette_index, 3);
        // A marker following the pens adds like the pens.
        s.marker_palette_index = None;
        s.palette_index = CUSTOM_INDEX + 1;
        s.add_marker_custom_color(0xFF00_0005);
        assert_eq!(s.marker_palette_index, None);
        assert_eq!(s.palette_colors(), vec![0xFF00_0001, 0xFF00_0005]);
    }

    #[test]
    fn deleting_a_palette_moves_the_markers_choice_along() {
        let mut s = Settings::default();
        for name in ["A", "B", "C"] {
            s.new_custom_palette(name, &[]).unwrap();
        }
        // Slots: 0 "Eigene", 1 A, 2 B, 3 C.
        s.palette_index = 0;
        s.marker_palette_index = Some(CUSTOM_INDEX + 3);
        s.delete_custom_palette(1);
        assert_eq!(s.marker_palette_index, Some(CUSTOM_INDEX + 2));
        assert_eq!(s.custom_palettes()[2].name, "C");
        // Deleting the marker's own palette (the last one): it follows the pens again.
        s.delete_custom_palette(2);
        assert_eq!(s.marker_palette_index, None);
        // A built-in choice is untouched.
        s.marker_palette_index = Some(3);
        s.delete_custom_palette(0);
        assert_eq!(s.marker_palette_index, Some(3));
    }

    #[test]
    fn former_own_tool_row_colors_become_a_custom_palette_once() {
        let mut s = Settings {
            palette_index: 2,
            extra_colors: vec![0xFF8A_5A2B_u32 as i32 as i64, 0xFF2E_8B57_u32 as i32 as i64],
            ..Default::default()
        };
        assert!(s.migrate_extra_colors());
        assert!(s.extra_colors.is_empty());
        assert_eq!(s.palette_index, 2, "the chosen palette stays");
        let customs = s.custom_palettes();
        let moved = customs.last().unwrap();
        assert_eq!(moved.name, EXTRA_COLORS_NAME);
        assert_eq!(moved.argb(), vec![0xFF8A_5A2B, 0xFF2E_8B57]);
        assert!(!s.migrate_extra_colors(), "only once");
        assert_eq!(s.custom_palettes().len(), customs.len());
        // No room for another palette: into the first custom one.
        let mut full = Settings::default();
        while full.new_custom_palette("P", &[]).is_some() {}
        full.palette_index = 0;
        full.extra_colors = vec![0xFF12_3456_u32 as i32 as i64];
        assert!(full.migrate_extra_colors());
        assert_eq!(full.custom_palettes()[0].argb(), vec![0xFF12_3456]);
        assert_eq!(full.palette_index, 0);
    }

    #[test]
    fn android_palette_names_colors_and_negative_index_match() {
        let mut s = Settings {
            palette_index: 2,
            ..Default::default()
        };
        assert_eq!(s.palette_name(), "Meer");
        assert_eq!(s.palette_colors()[0], 0xff0b2545);
        s.palette_index = -100;
        assert_eq!(s.palette_colors(), STANDARD);
        assert_eq!(ALL.len(), 9);
        s.palette_index = 99;
        assert_eq!(s.palette_name(), "Eigene");
        assert!(s.palette_colors().is_empty());
    }
    #[test]
    fn custom_colors_deduplicate_keep_last_sixteen_and_roundtrip_signed_argb() {
        let mut s = Settings::default();
        for i in 0..20 {
            s.add_custom_color(0xff000000 + i);
        }
        assert_eq!(s.custom_colors.len(), 16);
        assert_eq!(s.palette_colors()[0], 0xff000004);
        s.add_custom_color(0xff000008);
        assert_eq!(s.palette_colors()[0], 0xff000004);
        assert_eq!(s.custom_colors.len(), 16);
        assert!(s.remove_custom_color(0));
        assert!(!s.remove_custom_color(99));
        let r: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(r.palette_colors(), s.palette_colors());
        assert!(r.custom_colors[0] < 0);
    }

    #[test]
    fn replacing_a_color_keeps_its_place_and_never_merges_two() {
        let mut s = Settings::default();
        let slot = s
            .new_custom_palette("Physik", &[0xff000001, 0xff000002, 0xff000003])
            .unwrap();
        assert!(s.replace_custom_color(slot, 1, 0x0000aa));
        assert_eq!(s.palette_colors(), [0xff000001, 0xff0000aa, 0xff000003]);
        assert!(
            s.replace_custom_color(slot, 1, 0xff0000aa),
            "unchanged color"
        );
        assert!(
            !s.replace_custom_color(slot, 1, 0xff000003),
            "already in the palette"
        );
        assert!(
            !s.replace_custom_color(slot, 3, 0xff000004),
            "no such color"
        );
        assert!(!s.replace_custom_color(9, 0, 0xff000004), "no such palette");
        assert_eq!(s.palette_colors(), [0xff000001, 0xff0000aa, 0xff000003]);
    }

    #[test]
    fn several_custom_palettes_keep_android_custom_colors_in_step() {
        let mut s = Settings {
            custom_colors: vec![0xff112233_u32 as i32 as i64],
            ..Default::default()
        };
        // An existing "Eigene" from customColors becomes the first palette.
        assert_eq!(s.custom_palettes().len(), 1);
        assert_eq!(s.custom_palettes()[0].name, FIRST_CUSTOM_NAME);
        let slot = s
            .new_custom_palette("Physik", &[0xff00ff00, 0xff00ff00, 0x0000ff])
            .unwrap();
        assert_eq!(slot, 1);
        assert_eq!(s.palette_index, CUSTOM_INDEX + 1);
        assert_eq!(s.palette_name(), "Physik");
        // Duplicate colors are dropped, opacity is always full.
        assert_eq!(s.palette_colors(), [0xff00ff00, 0xff0000ff]);
        s.add_custom_color(0xffabcdef);
        assert_eq!(s.palette_colors().len(), 3);
        // customColors only follows the first palette (the legacy Android app only knows that one).
        assert_eq!(s.custom_colors, [0xff112233_u32 as i32 as i64]);
        // An equal name becomes unique, built-in names too.
        let other = s.new_custom_palette("physik", &[]).unwrap();
        assert_eq!(s.custom_palettes()[other].name, "physik 2");
        assert!(s.rename_custom_palette(other, "Meer"));
        assert_eq!(s.custom_palettes()[other].name, "Meer 2");
        assert!(!s.rename_custom_palette(other, "  "));
        // Round trip through JSON.
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.custom_palettes(), s.custom_palettes());
        assert_eq!(back.palette_colors(), s.palette_colors());
    }

    #[test]
    fn deleting_palettes_moves_the_selection_and_keeps_one() {
        let mut s = Settings::default();
        s.new_custom_palette("A", &[0xff000001]).unwrap();
        let b = s.new_custom_palette("B", &[0xff000002]).unwrap();
        assert_eq!(s.custom_slot(), Some(b));
        // A palette before the selected one removed: the selection moves up.
        assert!(s.delete_custom_palette(0));
        assert_eq!(s.palette_name(), "B");
        // The selected one removed: back to the default palette.
        assert!(s.delete_custom_palette(s.custom_slot().unwrap()));
        assert_eq!(s.palette_index, 0);
        // The last one stays as an empty "Eigene".
        assert!(s.delete_custom_palette(0));
        assert_eq!(s.custom_palettes().len(), 1);
        assert!(s.custom_palettes()[0].colors.is_empty());
        assert!(s.custom_colors.is_empty());
        // A number that is too large (legacy Android app) points to the last custom palette.
        s.palette_index = CUSTOM_INDEX + 40;
        assert_eq!(s.custom_slot(), Some(0));
    }

    #[test]
    fn hex_codes_parse_short_long_and_reject_garbage() {
        assert_eq!(parse_hex("#E5384D"), Some(0xffe5384d));
        assert_eq!(parse_hex(" e5384d "), Some(0xffe5384d));
        assert_eq!(parse_hex("#f80"), Some(0xffff8800));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#GG0000"), None);
        assert_eq!(parse_hex(""), None);
        assert_eq!(hex(0xffe5384d), "#E5384D");
        assert_eq!(hex(0x00e5384d), "#E5384D");
    }

    #[test]
    fn hsv_roundtrips_through_argb() {
        for color in [
            0xffe5384d_u32,
            0xff12b8d8,
            0xff000000,
            0xffffffff,
            0xff808080,
            0xff00ff00,
        ] {
            let (h, s, v) = argb_to_hsv(color);
            assert_eq!(hsv_to_argb(h, s, v), color, "{color:08x}");
        }
        assert_eq!(hsv_to_argb(0.0, 1.0, 1.0), 0xffff0000);
        assert_eq!(hsv_to_argb(120.0, 1.0, 1.0), 0xff00ff00);
        assert_eq!(hsv_to_argb(360.0, 1.0, 1.0), 0xffff0000);
    }

    /// Default palette of Xournal++ (`palette.gpl`), as it lies in its configuration folder.
    const XOURNAL: &str = "GIMP Palette\r\nName: Xournal Default Palette\r\n#\r\n0 0 0 Black\r\n0 128 0 Green\r\n\
        0 192 255 Light Blue\r\n0 255 0 Light Green\r\n51 51 204 Blue\r\n128 128 128 Gray\r\n255 0 0 Red\r\n\
        255 0 255 Magenta\r\n255 128 0 Orange\r\n255 255 0 Yellow\r\n255 255 255 White\r\n";

    #[test]
    fn gimp_palettes_from_xournal_import_and_export_roundtrip() {
        let parsed = from_gpl(XOURNAL).unwrap();
        assert_eq!(parsed.name.as_deref(), Some("Xournal Default Palette"));
        assert_eq!(parsed.colors.len(), 11);
        assert_eq!(parsed.colors[2], 0xff00c0ff);
        assert_eq!(parsed.skipped, 0);
        let mut s = Settings::default();
        let report = s.import_gpl(XOURNAL, "palette").unwrap();
        assert_eq!(report.name, "Xournal Default Palette");
        assert_eq!(report.colors, 11);
        assert_eq!(s.palette_name(), "Xournal Default Palette");
        let (file, text) = s.export_gpl(report.slot).unwrap();
        assert_eq!(file, "Xournal Default Palette.gpl");
        assert!(text.starts_with("GIMP Palette\nName: Xournal Default Palette\n#\n"));
        // What Kritzel writes, Kritzel (and Xournal++) reads back exactly the same.
        assert_eq!(from_gpl(&text).unwrap().colors, parsed.colors);
        // Built-in palettes can be exported too.
        let (name, text) = Settings::export_builtin_gpl(1).unwrap();
        assert_eq!(name, "Wald.gpl");
        assert_eq!(from_gpl(&text).unwrap().colors, ALL[1].colors);
    }

    #[test]
    fn gimp_import_is_lenient_but_reports_what_it_skips() {
        let text = "\u{feff}GIMP Palette\nColumns: 4\n# Kommentar\n255 0 0\tRot\nkaputt\n#00FF00 Grün\n300 0 0 zu gross\n";
        let parsed = from_gpl(text).unwrap();
        assert_eq!(parsed.name, None);
        assert_eq!(parsed.colors, [0xffff0000, 0xff00ff00]);
        assert_eq!(parsed.skipped, 2);
        assert!(from_gpl("GIMP Palette\nName: leer\n").is_err());
        // Without a name in the header the file name applies; more than 16 colors are truncated.
        let many: String = (0..20).map(|i| format!("{i} {i} {i}\n")).collect();
        let mut s = Settings::default();
        let report = s.import_gpl(&many, "Graukeil").unwrap();
        assert_eq!(report.name, "Graukeil");
        assert_eq!(report.colors, MAX_COLORS);
        assert_eq!(report.dropped, 4);
        assert_eq!(file_name("a/b:c?"), "a_b_c_.gpl");
    }

    #[test]
    fn palette_commands_for_android_cover_palettes_and_gpl_files() {
        let settings = serde_json::to_string(&Settings::default()).unwrap();
        let out: serde_json::Value = serde_json::from_str(
            &command_json(
                &settings,
                r#"{"op":"import_gpl","text":"GIMP Palette\n1 2 3\n","name":"Klein"}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(out["report"]["name"], "Klein");
        assert_eq!(out["palette"]["name"], "Klein");
        assert_eq!(out["palette"]["custom"].as_array().unwrap().len(), 2);
        let settings = out["settings"].to_string();
        let out: serde_json::Value = serde_json::from_str(
            &command_json(&settings, r#"{"op":"export_gpl","slot":1}"#).unwrap(),
        )
        .unwrap();
        assert_eq!(out["file"]["name"], "Klein.gpl");
        assert!(out["file"]["text"]
            .as_str()
            .unwrap()
            .contains("  1   2   3"));
    }

    #[test]
    fn colors_move_and_insert_between_others() {
        let mut s = Settings::default();
        let slot = s
            .new_custom_palette("Ordnung", &[0xff000001, 0xff000002, 0xff000003])
            .unwrap();
        // Drag the first one to the end.
        assert!(s.move_custom_color(slot, 0, 2));
        assert_eq!(s.palette_colors(), [0xff000002, 0xff000003, 0xff000001]);
        assert!(!s.move_custom_color(slot, 0, 3));
        // Put a new color between the first and the second.
        assert!(s.insert_custom_color(slot, 1, 0xff0000aa));
        assert_eq!(
            s.palette_colors(),
            [0xff000002, 0xff0000aa, 0xff000003, 0xff000001]
        );
        // A color already contained only moves (the position counts as before removing).
        assert!(s.insert_custom_color(slot, 4, 0xff000002));
        assert_eq!(
            s.palette_colors(),
            [0xff0000aa, 0xff000003, 0xff000001, 0xff000002]
        );
        assert!(s.insert_custom_color(slot, 0, 0xff000001));
        assert_eq!(s.palette_colors()[0], 0xff000001);
        // Full palette: no new color, reordering still works.
        let full: Vec<u32> = (0..MAX_COLORS as u32).map(|i| 0xff100000 + i).collect();
        let slot = s.new_custom_palette("Voll", &full).unwrap();
        assert!(!s.insert_custom_color(slot, 3, 0xffabcdef));
        assert!(s.insert_custom_color(slot, 0, 0xff100005));
        assert_eq!(s.palette_colors()[0], 0xff100005);
        // Legacy Android app: the same commands via JSON.
        let settings = serde_json::to_string(&s).unwrap();
        let out: serde_json::Value = serde_json::from_str(
            &command_json(&settings, r#"{"op":"move_color","slot":1,"from":0,"to":1}"#).unwrap(),
        )
        .unwrap();
        let colors = out["settings"]["customPalettes"][1]["colors"]
            .as_array()
            .unwrap();
        assert_eq!(colors[1].as_i64(), Some(0xff000001_u32 as i32 as i64));
    }
}
