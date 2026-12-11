//! Folder colors: base color (0–7) plus accent level (0–4) per folder path, file `_data/_folders.json`.
//! Taken from `foldercolor.ts` (web v79) = `FolderColors.kt` (legacy Android), checked against
//! `kritzel-core/tests/golden/ordnerfarben-kotlin.txt`.

use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const BASE_COUNT: i64 = 8;
pub const STEP_COUNT: i64 = 5;
pub const BASE_NAMES: [&str; 8] = [
    "Blau", "Türkis", "Grün", "Gelb", "Orange", "Rot", "Violett", "Grau",
];
pub const STEP_NAMES: [&str; 5] = ["Grund", "Heller", "Dunkler", "Ton +", "Ton −"];
pub const BASE_RGB: [u32; 8] = [
    0x0A60EE, 0x12A5C4, 0x17875A, 0xE0A800, 0xF08A1C, 0xE5384D, 0x8F4BE0, 0x7A8190,
];
/// Light base colors: lightening halved and limited.
const LIGHT: [bool; 8] = [false, true, false, true, true, false, false, false];
const DH: [f64; 5] = [0.0, 0.0, 0.0, 6.0, -6.0];
const KS: [f64; 5] = [0.0, -0.30, 0.10, 0.17, -0.17];
const DL: [f64; 5] = [0.0, 0.20, -0.20, 0.10, -0.10];
/// Order of the automatic levels: base, darker, lighter, hue −, hue +.
const AUTO_ORDER: [i64; 5] = [0, 2, 1, 4, 3];
/// Tombstones (deleted folders) stay for 90 days so other devices notice the deletion.
pub const GONE_KEEP_MS: i64 = 90 * 24 * 60 * 60 * 1000;

/// Entry of a folder. `extra` = unknown fields (kept).
#[derive(Clone, Debug, PartialEq)]
pub struct FolderEntry {
    pub color: i64,
    pub accent: i64,
    pub t: i64,
    pub gone: bool,
    pub extra: Map<String, Value>,
}

impl FolderEntry {
    pub fn new(color: i64, accent: i64, t: i64) -> Self {
        FolderEntry {
            color,
            accent,
            t,
            gone: false,
            extra: Map::new(),
        }
    }
    fn tombstone(t: i64) -> Self {
        FolderEntry {
            color: -1,
            accent: 0,
            t,
            gone: true,
            extra: Map::new(),
        }
    }
}

pub type Entries = BTreeMap<String, FolderEntry>;

/// Effective color: `base` -1 = the app's default color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tint {
    pub base: i64,
    pub accent: i64,
}

fn round255(x: f64) -> u32 {
    (x * 255.0 + 0.5).floor() as u32
}

/// Color 0xRRGGBB of level `step` (0–4) of base color `base` (0–7).
pub fn shade(base: usize, step: usize) -> u32 {
    shade_rgb(BASE_RGB[base], LIGHT[base], step)
}

/// Brightness from which a palette color counts as light (its lightening is halved, like `LIGHT`). Between the
/// built-in colors: the dark ones reach 0.22, the light ones start at 0.31.
const LIGHT_LUM: f64 = 0.26;

/// Base color `base` (0–7, as stored in `_folders.json`) in a folder palette (setting `folderPalette`, user wish
/// 2026-12-10): the palette's color at this place, repeated if it is shorter. `None` or empty = the built-in colors.
/// Only the display changes; the stored number stays, so other devices and sync are unaffected.
pub fn base_rgb(base: usize, palette: Option<&[u32]>) -> u32 {
    match palette.filter(|p| !p.is_empty()) {
        Some(p) => p[base % p.len()] & 0xFF_FFFF,
        None => BASE_RGB[base % BASE_RGB.len()],
    }
}

/// Number of base colors to choose from: the built-in 8, in a folder palette its colors up to 8 (the stored
/// numbers go to 7).
pub fn base_count(palette: Option<&[u32]>) -> usize {
    match palette.filter(|p| !p.is_empty()) {
        Some(p) => p.len().min(BASE_RGB.len()),
        None => BASE_RGB.len(),
    }
}

/// Like [`shade`] in a folder palette (see [`base_rgb`]).
pub fn shade_in(base: usize, step: usize, palette: Option<&[u32]>) -> u32 {
    match palette.filter(|p| !p.is_empty()) {
        Some(_) => {
            let rgb = base_rgb(base, palette);
            shade_rgb(rgb, lum(rgb) > LIGHT_LUM, step)
        }
        None => shade(base % BASE_RGB.len(), step),
    }
}

/// Name of a base color for hints: the built-in name, in another palette its hex value.
pub fn base_name(base: usize, palette: Option<&[u32]>) -> String {
    match palette.filter(|p| !p.is_empty()) {
        Some(_) => format!("#{:06X}", base_rgb(base, palette)),
        None => BASE_NAMES[base % BASE_NAMES.len()].to_string(),
    }
}

/// Level `step` (0–4) of any color 0xRRGGBB; `light` halves and limits the lightening.
fn shade_rgb(rgb: u32, light: bool, step: usize) -> u32 {
    if step == 0 {
        return rgb;
    }
    let r = ((rgb >> 16) & 255) as f64 / 255.0;
    let g = ((rgb >> 8) & 255) as f64 / 255.0;
    let b = (rgb & 255) as f64 / 255.0;
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((mx + mn) / 2.0, mx - mn);
    let (mut h, mut s) = (0.0, 0.0);
    if d > 0.0 {
        s = d / (1.0 - (2.0 * l - 1.0).abs());
        // `%` as in JavaScript/Kotlin (sign of the dividend)
        h = if mx == r {
            ((g - b) / d) % 6.0
        } else if mx == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h *= 60.0;
        if h < 0.0 {
            h += 360.0;
        }
    }
    let dl0 = DL[step];
    let dl = if light && dl0 > 0.0 { dl0 * 0.5 } else { dl0 };
    let mut h2 = (h + DH[step]) % 360.0;
    if h2 < 0.0 {
        h2 += 360.0;
    }
    let s2 = (s * (1.0 + KS[step])).clamp(0.0, 1.0);
    let mut l2 = (l + dl).clamp(0.12, 0.88);
    if light && l2 > 0.62 && dl > 0.0 {
        l2 = l.max(0.62);
    }
    let c = (1.0 - (2.0 * l2 - 1.0).abs()) * s2;
    let hp = h2 / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let m = l2 - c / 2.0;
    let (rr, gg, bb) = if hp < 1.0 {
        (c, x, 0.0)
    } else if hp < 2.0 {
        (x, c, 0.0)
    } else if hp < 3.0 {
        (0.0, c, x)
    } else if hp < 4.0 {
        (0.0, x, c)
    } else if hp < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (round255(rr + m) << 16) | (round255(gg + m) << 8) | round255(bb + m)
}

fn lin(v8: u32) -> f64 {
    let v = v8 as f64 / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}
fn lum(rgb: u32) -> f64 {
    0.2126 * lin((rgb >> 16) & 255) + 0.7152 * lin((rgb >> 8) & 255) + 0.0722 * lin(rgb & 255)
}
pub fn contrast(a: u32, b: u32) -> f64 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
/// Does the folder dot need a thin border? Yes, if its contrast to the surface is below 3:1.
pub fn needs_ring(rgb: u32, dark: bool) -> bool {
    let surfaces: [u32; 2] = if dark {
        [0x131417, 0x000000]
    } else {
        [0xFFFFFF, 0xF3F4F7]
    };
    surfaces.iter().any(|s| contrast(rgb, *s) < 3.0)
}

fn active(e: Option<&FolderEntry>) -> Option<&FolderEntry> {
    e.filter(|e| !e.gone)
}
fn parent(path: &str) -> Option<&str> {
    path.rfind('/').map(|i| &path[..i])
}
fn chain(path: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut p = Some(path).filter(|p| !p.is_empty());
    while let Some(q) = p {
        out.push(q);
        p = parent(q);
    }
    out
}

/// Own base color, otherwise that of the nearest parent folder with its own color, otherwise -1.
pub fn effective_base(path: &str, entries: &Entries) -> i64 {
    for p in chain(path) {
        if let Some(e) = active(entries.get(p)) {
            if (0..BASE_COUNT).contains(&e.color) {
                return e.color;
            }
        }
    }
    -1
}

/// Comparison as in JavaScript (`<` on strings = UTF-16 units).
fn js_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Automatic level of a subfolder (in order among siblings, alphabetically, case-insensitive). Top-level folders: 0.
pub fn auto_accent<'a>(path: &str, all: impl IntoIterator<Item = &'a str>) -> i64 {
    let Some(par) = parent(path) else { return 0 };
    let mut sibs: BTreeSet<&str> = all.into_iter().filter(|p| parent(p) == Some(par)).collect();
    sibs.insert(path);
    let mut sorted: Vec<&str> = sibs.into_iter().collect();
    sorted.sort_by(|a, b| {
        let (x, y) = (a.to_lowercase(), b.to_lowercase());
        js_cmp(&x, &y).then_with(|| js_cmp(a, b))
    });
    let i = sorted.iter().position(|p| *p == path).unwrap_or(0) as i64;
    AUTO_ORDER[(i % STEP_COUNT) as usize]
}

/// Effective color: base color inherited, accent only from the own entry (otherwise automatic if `all` is given,
/// otherwise 0).
pub fn tint(path: &str, entries: &Entries, all: Option<&[&str]>) -> Tint {
    let accent = match active(entries.get(path)) {
        Some(e) if (0..STEP_COUNT).contains(&e.accent) => e.accent,
        _ => all.map_or(0, |a| auto_accent(path, a.iter().copied())),
    };
    Tint {
        base: effective_base(path, entries),
        accent,
    }
}

/// Color for display; `None` = default color.
pub fn rgb_or_null(t: Tint) -> Option<u32> {
    rgb_or_null_in(t, None)
}

/// Like [`rgb_or_null`] in a folder palette (see [`base_rgb`]).
pub fn rgb_or_null_in(t: Tint, palette: Option<&[u32]>) -> Option<u32> {
    if t.base < 0 && t.accent == 0 {
        None
    } else {
        Some(shade_in(t.base.max(0) as usize, t.accent as usize, palette))
    }
}

pub fn touch_t(old: Option<i64>, now: i64) -> i64 {
    now.max(old.unwrap_or(0) + 1)
}

pub fn set_style(entries: &Entries, path: &str, color: i64, accent: i64, now: i64) -> Entries {
    let mut out = entries.clone();
    let old = entries.get(path);
    out.insert(
        path.to_string(),
        FolderEntry {
            color,
            accent,
            t: touch_t(old.map(|e| e.t), now),
            gone: false,
            extra: old.map(|e| e.extra.clone()).unwrap_or_default(),
        },
    );
    out
}

/// Sets a folder's color directly in `_folders.json` (legacy Android `DocStore.setFolderStyle`). `color` 0–7 or -1
/// (like the parent folder), `accent` 0–4 or -1 (automatic). If the file is missing, it is created; an unreadable
/// file is never overwritten. Returns the new text.
pub fn set_style_text(
    text: Option<&str>,
    path: &str,
    color: i64,
    accent: i64,
    now: i64,
) -> Result<String, String> {
    edit_text(text, now, |e| set_style(e, path, color, accent, now))
}

fn edit_text(
    text: Option<&str>,
    now: i64,
    f: impl FnOnce(&Entries) -> Entries,
) -> Result<String, String> {
    let entries = match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => {
            parse(t).ok_or("_folders.json ist nicht lesbar und wird nicht überschrieben.")?
        }
        None => Entries::new(),
    };
    Ok(serialize(&f(&entries), now, false))
}

/// [`relocate`] directly on the text of `_folders.json`.
pub fn relocate_text(text: Option<&str>, from: &str, to: &str, now: i64) -> Result<String, String> {
    edit_text(text, now, |e| relocate(e, from, to, now))
}

/// [`remove_tree`] directly on the text of `_folders.json`.
pub fn remove_tree_text(text: Option<&str>, path: &str, now: i64) -> Result<String, String> {
    edit_text(text, now, |e| remove_tree(e, path, now))
}

fn in_tree(k: &str, root: &str) -> bool {
    k == root || k.strip_prefix(root).is_some_and(|r| r.starts_with('/'))
}

/// Renames/moves a folder: entries move along, tombstones stay at the old place.
pub fn relocate(entries: &Entries, from: &str, to: &str, now: i64) -> Entries {
    if from == to {
        return entries.clone();
    }
    let mut out = entries.clone();
    for (k, e) in entries {
        if e.gone || !in_tree(k, from) {
            continue;
        }
        let nk = format!("{to}{}", &k[from.len()..]);
        let mut moved = e.clone();
        moved.gone = false;
        moved.t = touch_t(Some(e.t.max(entries.get(&nk).map_or(0, |x| x.t))), now);
        out.insert(nk, moved);
        out.insert(k.clone(), FolderEntry::tombstone(touch_t(Some(e.t), now)));
    }
    out
}

pub fn remove_tree(entries: &Entries, path: &str, now: i64) -> Entries {
    let mut out = entries.clone();
    for (k, e) in entries {
        if !e.gone && in_tree(k, path) {
            out.insert(k.clone(), FolderEntry::tombstone(touch_t(Some(e.t), now)));
        }
    }
    out
}

/// The valid one of two entries: the later change wins; on a tie the live one, then the larger color/accent.
pub fn better<'a>(a: &'a FolderEntry, b: &'a FolderEntry) -> &'a FolderEntry {
    if a.t != b.t {
        return if a.t > b.t { a } else { b };
    }
    if a.gone != b.gone {
        return if a.gone { b } else { a };
    }
    if a.color != b.color {
        return if a.color > b.color { a } else { b };
    }
    if a.accent != b.accent {
        return if a.accent > b.accent { a } else { b };
    }
    a
}

/// Merges two states (per folder the better entry wins, old tombstones are dropped).
pub fn merge(a: &Entries, b: &Entries, now: i64) -> Entries {
    let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    let mut out = Entries::new();
    for k in keys {
        let w = match (a.get(k), b.get(k)) {
            (Some(x), Some(y)) => better(x, y),
            (Some(x), None) | (None, Some(x)) => x,
            (None, None) => continue,
        };
        if w.gone && w.t < now - GONE_KEEP_MS {
            continue;
        }
        out.insert(k.clone(), w.clone());
    }
    out
}

fn trunc(v: Option<&Value>, default: i64) -> i64 {
    v.and_then(Value::as_f64)
        .map_or(default, |x| x.trunc() as i64)
}

/// Reads `_folders.json`. `None` if it is not valid JSON with "folders" (then overwrite nothing).
pub fn parse(text: &str) -> Option<Entries> {
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let folders = root.get("folders")?.as_object()?;
    let mut out = Entries::new();
    for (k, v) in folders {
        let Some(o) = v.as_object() else { continue };
        let mut extra = o.clone();
        for f in ["color", "accent", "t", "gone"] {
            extra.remove(f);
        }
        out.insert(
            k.clone(),
            FolderEntry {
                color: trunc(o.get("color"), -1),
                accent: trunc(o.get("accent"), 0),
                t: trunc(o.get("t"), 0),
                gone: o.get("gone") == Some(&Value::Bool(true)),
                extra,
            },
        );
    }
    Some(out)
}

/// JSON with sorted keys (same content = same text), like `canon` in the web app.
fn canon(v: &Value, out: &mut String) {
    match v {
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon(x, out);
            }
            out.push(']');
        }
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort_by(|a, b| js_cmp(a, b));
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String((*k).clone()).to_string());
                out.push(':');
                canon(&o[*k], out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// Writes `_folders.json`. `keep_all`: do not clean up tombstones.
pub fn serialize(entries: &Entries, now: i64, keep_all: bool) -> String {
    let mut folders = Map::new();
    for (k, e) in entries {
        if !keep_all && e.gone && e.t < now - GONE_KEEP_MS {
            continue;
        }
        let mut o = e.extra.clone();
        o.insert("color".into(), e.color.into());
        o.insert("accent".into(), e.accent.into());
        o.insert("t".into(), e.t.into());
        if e.gone {
            o.insert("gone".into(), true.into());
        }
        folders.insert(k.clone(), Value::Object(o));
    }
    let mut root = Map::new();
    root.insert("v".into(), 1.into());
    root.insert("folders".into(), Value::Object(folders));
    let mut s = String::new();
    canon(&Value::Object(root), &mut s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_folder_palette_the_built_in_colors_stay() {
        for (base, name) in BASE_NAMES.iter().enumerate() {
            for step in 0..STEP_NAMES.len() {
                assert_eq!(shade_in(base, step, None), shade(base, step));
                assert_eq!(shade_in(base, step, Some(&[])), shade(base, step));
            }
            assert_eq!(base_name(base, None), *name);
        }
        // The brightness rule picks exactly the built-in light colors.
        for (rgb, light) in BASE_RGB.iter().zip(LIGHT) {
            assert_eq!(lum(*rgb) > LIGHT_LUM, light, "{rgb:06X}");
        }
    }

    #[test]
    fn a_folder_palette_maps_the_stored_number_onto_its_colors() {
        let palette = [0xFF11_2233, 0xFFF4_A6B7, 0xFF0B_2545];
        assert_eq!(base_rgb(0, Some(&palette)), 0x11_2233, "alpha is dropped");
        assert_eq!(
            base_rgb(4, Some(&palette)),
            0xF4_A6B7,
            "a short palette repeats"
        );
        assert_eq!(shade_in(2, 0, Some(&palette)), 0x0B_2545);
        assert_ne!(
            shade_in(2, 1, Some(&palette)),
            0x0B_2545,
            "levels still differ"
        );
        assert_eq!(base_name(1, Some(&palette)), "#F4A6B7");
        assert_eq!(base_count(Some(&palette)), 3);
        assert_eq!(base_count(Some(&[1; 16])), 8, "the stored numbers go to 7");
        assert_eq!(base_count(None), 8);
        let t = Tint { base: 1, accent: 2 };
        assert_eq!(
            rgb_or_null_in(t, Some(&palette)),
            Some(shade_in(1, 2, Some(&palette)))
        );
        assert_eq!(
            rgb_or_null_in(
                Tint {
                    base: -1,
                    accent: 0
                },
                Some(&palette)
            ),
            None
        );
    }
}
