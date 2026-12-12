//! Task clip: trims white all around and makes the background transparent.
//! Taken from `renderClip`/`solidAreas` in `clip.ts` (web v79, port of TaskPicker on Android).
//!
//! The PDF module can provide the pixels. The mobile bridges also accept already rendered pixels.

/// Finished clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// RGBA, not premultiplied, row by row.
    pub rgba: Vec<u8>,
    pub px_w: usize,
    pub px_h: usize,
    /// Size in page points.
    pub w: f64,
    pub h: f64,
    /// Position on the task page in page points: x0, y0, x1, y1.
    pub bounds: [f64; 4],
}

#[cfg(feature = "pdf")]
impl Clip {
    /// Like [`Self::png_clipboard`], but `self` is the clip with background. It stays in the notebook as the original
    /// so the background can be toggled afterwards ([`toggle_background`]); `remove_bg` selects the initial version.
    pub fn png_clipboard_choice(
        &self,
        remove_bg: bool,
    ) -> Result<crate::clipboard::Clipboard, String> {
        let original = encode_png(&self.rgba, self.px_w, self.px_h)?;
        if !remove_bg {
            // With background the displayed image itself is the original (no second, identical file in the notebook).
            let mut clipboard = self.clipboard_with(original);
            if let Some(crate::model::Element::Image(image)) = clipboard.elements.first_mut() {
                image
                    .extra
                    .insert(ORIGINAL.into(), image.file.clone().into());
                image.extra.insert(CLEAR.into(), false.into());
            }
            return Ok(clipboard);
        }
        let mut rgba = self.rgba.clone();
        clear_background(&mut rgba, self.px_w, self.px_h);
        if !rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0) {
            return Err("Im Ausschnitt ist kein sichtbarer Inhalt.".into());
        }
        let original_name = "aufgabe-original.png".to_string();
        let mut clipboard = self.clipboard_with(encode_png(&rgba, self.px_w, self.px_h)?);
        if let Some(crate::model::Element::Image(image)) = clipboard.elements.first_mut() {
            image
                .extra
                .insert(ORIGINAL.into(), original_name.clone().into());
            image.extra.insert(CLEAR.into(), true.into());
        }
        clipboard.images.insert(original_name, original);
        Ok(clipboard)
    }

    pub fn png_clipboard(&self) -> Result<crate::clipboard::Clipboard, String> {
        Ok(self.clipboard_with(encode_png(&self.rgba, self.px_w, self.px_h)?))
    }

    /// Clipboard with the clip as the image `aufgabe.png` (content `png`).
    fn clipboard_with(&self, png: Vec<u8>) -> crate::clipboard::Clipboard {
        use crate::model::{Element, Image};
        let name = "aufgabe.png".to_owned();
        crate::clipboard::Clipboard {
            elements: vec![Element::Image(Image {
                id: "aufgabe".into(),
                file: name.clone(),
                x: 0.0,
                y: 0.0,
                w: self.w,
                h: self.h,
                lk: None,
                extra: Default::default(),
            })],
            images: [(name, png)].into(),
            covers: vec![],
        }
    }
}

/// Makes a white background transparent (the color stays, opacity from the distance to white); closed
/// areas without white nearby (photos) stay opaque.
pub(crate) fn clear_background(d: &mut [u8], w: usize, h: usize) {
    let solid = solid_areas(d, w, h);
    for (i, px) in d.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if solid[i] == 1 {
            px[3] = 255;
            continue;
        }
        let (r, g, b) = (px[0] as f64, px[1] as f64, px[2] as f64);
        let a = 255.0 - r.min(g).min(b);
        if a < 12.0 {
            px.copy_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        px[0] = clamp_u8(255.0 - (255.0 - r) * 255.0 / a);
        px[1] = clamp_u8(255.0 - (255.0 - g) * 255.0 / a);
        px[2] = clamp_u8(255.0 - (255.0 - b) * 255.0 / a);
        px[3] = a as u8;
    }
}

/// Image field: file name of the unchanged clip (with background) under `images/`.
pub const ORIGINAL: &str = "clipOriginal";
/// Image field: background of the clip currently removed.
pub const CLEAR: &str = "clipClear";
/// Image field: file name of the cut-out version while the original is displayed. Removing again then takes
/// this file, without computing and without creating another file.
pub const FREE: &str = "clipFree";

/// Does this image have a selectable background (PDF clip, copy frame)? If so: is it removed?
pub fn background_cleared(image: &crate::model::Image) -> Option<bool> {
    image.extra.get(ORIGINAL)?.as_str()?;
    Some(image.extra.get(CLEAR).and_then(serde_json::Value::as_bool) == Some(true))
}

/// State of the toggle "Hintergrund entfernen / zeigen" (remove / show background) for an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Background {
    /// No original stored: an ordinary image or a clip from a notebook before 2026-11-09.
    NoOriginal,
    /// The original is registered, but its file is missing in the notebook.
    OriginalMissing,
    /// The background is visible (the original is displayed).
    Shown,
    /// The background is removed.
    Cleared,
}

/// State of an image; `has_file(name)` tells whether `images/<name>` is in the notebook.
pub fn background(image: &crate::model::Image, has_file: impl Fn(&str) -> bool) -> Background {
    let Some(original) = image
        .extra
        .get(ORIGINAL)
        .and_then(serde_json::Value::as_str)
    else {
        return Background::NoOriginal;
    };
    if !has_file(original) {
        return Background::OriginalMissing;
    }
    match background_cleared(image) {
        Some(true) => Background::Cleared,
        _ => Background::Shown,
    }
}

/// Hint when the background cannot be toggled (grayed-out button, message).
pub fn unavailable_reason(state: Background) -> Option<&'static str> {
    match state {
        Background::NoOriginal => Some(
            "Für dieses Bild ist kein Original gespeichert. Umschalten lässt sich der Hintergrund nur bei \
             PDF-Ausschnitten, die seit dem 09.11.2026 eingefügt wurden.",
        ),
        Background::OriginalMissing => Some("Das Original des Ausschnitts fehlt im Heft."),
        Background::Shown | Background::Cleared => None,
    }
}

/// What is needed for toggling.
#[derive(Clone, Debug, PartialEq)]
pub enum Switch {
    /// Done immediately: the changed image (only file name and fields, no new file).
    Ready(crate::model::Image),
    /// The cut-out version must first be computed from `images/<original>` ([`clear_png`]; takes some tens of
    /// milliseconds for large clips, so not on the UI thread). Then store it as `images/<name>`
    /// and apply [`with_cleared`].
    Compute { original: String, name: String },
}

/// Plans the toggle. Back to the original is always done immediately and remembers the cut-out file;
/// removing takes that one or an already computed version of the original, otherwise it must be computed.
pub fn plan_switch(
    image: &crate::model::Image,
    has_file: impl Fn(&str) -> bool,
) -> Result<Switch, String> {
    let state = background(image, &has_file);
    if let Some(reason) = unavailable_reason(state) {
        return Err(reason.into());
    }
    let original = image
        .extra
        .get(ORIGINAL)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    if state == Background::Cleared {
        let mut next = image.clone();
        if next.file != original {
            next.extra.insert(FREE.into(), next.file.clone().into());
        }
        next.file = original;
        next.extra.insert(CLEAR.into(), false.into());
        return Ok(Switch::Ready(next));
    }
    let stored = image
        .extra
        .get(FREE)
        .and_then(serde_json::Value::as_str)
        .filter(|name| *name != original && has_file(name));
    let derived = cleared_name(&original);
    Ok(match stored {
        Some(name) => Switch::Ready(with_cleared(image, name)),
        None if has_file(&derived) => Switch::Ready(with_cleared(image, &derived)),
        None => Switch::Compute {
            original,
            name: derived,
        },
    })
}

/// File name of the cut-out version for an original. It depends only on the original: the version from
/// the same original is always the same, so no further file is created even after undo and removing again.
pub fn cleared_name(original: &str) -> String {
    let stem = original.rsplit_once('.').map_or(original, |(stem, _)| stem);
    format!("{stem}-frei.png")
}

/// The image shows the cut-out version `name`.
pub fn with_cleared(image: &crate::model::Image, name: &str) -> crate::model::Image {
    let mut next = image.clone();
    next.file = name.to_string();
    next.extra.insert(CLEAR.into(), true.into());
    next.extra.remove(FREE);
    next
}

/// Cut-out version of an original: PNG for the notebook and the pixels (RGBA) for display, so the
/// UI does not have to read the PNG again.
#[cfg(feature = "pdf")]
#[derive(Clone, Debug)]
pub struct Cleared {
    pub png: Vec<u8>,
    pub rgba: Vec<u8>,
    pub w: usize,
    pub h: usize,
}

/// Cuts out the background of an original (PNG), as when inserting without background. Expensive: on a background
/// thread.
#[cfg(feature = "pdf")]
pub fn clear_png(original: &[u8]) -> Result<Cleared, String> {
    let (mut rgba, w, h) = decode_rgba(original)?;
    clear_background(&mut rgba, w, h);
    let png = encode_png(&rgba, w, h)?;
    Ok(Cleared { png, rgba, w, h })
}

/// Toggles the background of image `id` on page `page_id`, all in one go (tests, bridges).
/// Returns whether it is removed afterwards. The UI computes [`Switch::Compute`] in the background instead.
#[cfg(feature = "pdf")]
pub fn toggle_background(
    file: &mut crate::KritzelFile,
    page_id: &str,
    id: &str,
) -> Result<bool, String> {
    let image = file
        .pages
        .get(page_id)
        .and_then(|page| {
            page.elements.iter().find_map(|e| match e {
                crate::model::Element::Image(image) if image.id == id => Some(image.clone()),
                _ => None,
            })
        })
        .ok_or("Ausschnitt nicht gefunden.")?;
    let next = match plan_switch(&image, |name| {
        file.entry(&format!("images/{name}")).is_some()
    })? {
        Switch::Ready(next) => next,
        Switch::Compute { original, name } => {
            let bytes = file
                .entry(&format!("images/{original}"))
                .ok_or("Das Original des Ausschnitts fehlt im Heft.")?;
            let cleared = clear_png(bytes)?;
            file.set_entry(&format!("images/{name}"), cleared.png);
            with_cleared(&image, &name)
        }
    };
    let cleared = background_cleared(&next) == Some(true);
    if let Some(page) = file.pages.get_mut(page_id) {
        for element in &mut page.elements {
            if element.id() == Some(id) {
                *element = crate::model::Element::Image(next.clone());
            }
        }
    }
    Ok(cleared)
}

#[cfg(feature = "pdf")]
fn encode_png(rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(rgba))
            .map_err(|error| {
                format!("Ausschnitt konnte nicht als Bild gespeichert werden: {error}")
            })?;
    }
    Ok(png)
}

/// PNG to RGBA with 8 bits per channel.
#[cfg(feature = "pdf")]
fn decode_rgba(bytes: &[u8]) -> Result<(Vec<u8>, usize, usize), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("Bild kann nicht gelesen werden: {e}"))?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("Bild ist zu gross.")?];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("Bild kann nicht gelesen werden: {e}"))?;
    let (w, h) = (info.width as usize, info.height as usize);
    let buf = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf.to_vec(),
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("Unerwartetes Bildformat.".into()),
    };
    Ok((rgba, w, h))
}

/// Resolution factor as in the web app: long side about 2400 pixels, between 1 and `max_k`.
pub fn scale_for(w: f64, h: f64, max_k: f64) -> f64 {
    (2400.0 / w.max(h)).max(1.0).min(max_k)
}

/// Areas with no white pixel within a radius (r = 2 pixels): there the image stays opaque (photos, areas).
fn solid_areas(px: &[u8], w: usize, h: usize) -> Vec<u8> {
    let n = w * h;
    let r = 2usize;
    let white: Vec<u8> = (0..n)
        .map(|i| u8::from(px[i * 4].min(px[i * 4 + 1]).min(px[i * 4 + 2]) >= 236))
        .collect();
    let mut row_bad = vec![0u8; n];
    for y in 0..h {
        let base = y * w;
        let mut cnt: i32 = (0..r.min(w)).map(|x| white[base + x] as i32).sum();
        for x in 0..w {
            let add = x + r;
            if add < w && white[base + add] == 1 {
                cnt += 1;
            }
            if x > r && white[base + x - r - 1] == 1 {
                cnt -= 1;
            }
            row_bad[base + x] = u8::from(cnt > 0);
        }
    }
    let mut solid = vec![0u8; n];
    for x in 0..w {
        let mut cnt: i32 = (0..r.min(h)).map(|y| row_bad[y * w + x] as i32).sum();
        for y in 0..h {
            let add = y + r;
            if add < h && row_bad[add * w + x] == 1 {
                cnt += 1;
            }
            if y > r && row_bad[(y - r - 1) * w + x] == 1 {
                cnt -= 1;
            }
            solid[y * w + x] = u8::from(cnt == 0);
        }
    }
    solid
}

/// Like `Uint8ClampedArray`: clamp and round to the nearest integer (at .5 to the even one).
fn clamp_u8(v: f64) -> u8 {
    v.clamp(0.0, 255.0).round_ties_even() as u8
}

/// Crops a rendered clip.
///
/// `rgba` = rendered region (white background) with `px_w × px_h` pixels, `k` = pixels per page point,
/// `x0, y0` = top left corner of the region on the page (page points).
pub fn trim(
    rgba: &[u8],
    px_w: usize,
    px_h: usize,
    k: f64,
    x0: f64,
    y0: f64,
    remove_bg: bool,
) -> Option<Clip> {
    let byte_len = px_w.checked_mul(px_h)?.checked_mul(4)?;
    if byte_len == 0
        || rgba.len() < byte_len
        || !k.is_finite()
        || k <= 0.0
        || !x0.is_finite()
        || !y0.is_finite()
    {
        return None;
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (px_w, px_h, None::<usize>, None::<usize>);
    for y in 0..px_h {
        for x in 0..px_w {
            let i = (y * px_w + x) * 4;
            if 255 - rgba[i].min(rgba[i + 1]).min(rgba[i + 2]) >= 12 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = Some(max_x.map_or(x, |m| m.max(x)));
                max_y = Some(max_y.map_or(y, |m| m.max(y)));
            }
        }
    }
    let pad = (6.0 * k).round() as usize;
    let (cx0, cy0, cx1, cy1) = match (max_x, max_y) {
        (Some(mx), Some(my)) => (
            min_x.saturating_sub(pad),
            min_y.saturating_sub(pad),
            (mx + 1).saturating_add(pad).min(px_w),
            (my + 1).saturating_add(pad).min(px_h),
        ),
        _ => (0, 0, px_w, px_h),
    };
    let (cw, ch) = (cx1 - cx0, cy1 - cy0);
    let (w, h) = (cw as f64 / k, ch as f64 / k);
    let bounds = [
        x0 + cx0 as f64 / k,
        y0 + cy0 as f64 / k,
        x0 + cx1 as f64 / k,
        y0 + cy1 as f64 / k,
    ];
    if !w.is_finite() || !h.is_finite() || !bounds.iter().all(|value| value.is_finite()) {
        return None;
    }
    let mut d = Vec::with_capacity(cw * ch * 4);
    for y in cy0..cy1 {
        let s = (y * px_w + cx0) * 4;
        d.extend_from_slice(&rgba[s..s + cw * 4]);
    }
    if remove_bg {
        clear_background(&mut d, cw, ch);
    }
    Some(Clip {
        rgba: d,
        px_w: cw,
        px_h: ch,
        w,
        h,
        bounds,
    })
}
