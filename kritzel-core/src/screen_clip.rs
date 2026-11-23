//! Screen clip rules that do not depend on the platform (the desktop part is `kritzel-desktop/src/screen_clip.rs`):
//! mapping a frame dragged over a frozen screenshot to pixels, cutting it out, and how the clip gets into the notebook
//! (as large as it was on screen, background switchable right away like a PDF clip).

use crate::model::{Element, Image};
use crate::KritzelFile;

/// Smallest frame in pixels; anything smaller counts as a tap and cancels.
pub const MIN_SIDE: u32 = 6;

/// Placement of the screenshot in the window: as large as possible, aspect ratio kept, centred. `[x0, y0, x1, y1]`.
/// If the window has the size of the screen (the normal case), the screenshot lies on it pixel for pixel.
pub fn fit(img_w: u32, img_h: u32, win_w: f32, win_h: f32) -> [f32; 4] {
    if img_w == 0 || img_h == 0 || win_w <= 0.0 || win_h <= 0.0 {
        return [0.0, 0.0, win_w.max(0.0), win_h.max(0.0)];
    }
    let k = (win_w / img_w as f32).min(win_h / img_h as f32);
    let (w, h) = (img_w as f32 * k, img_h as f32 * k);
    let (x, y) = ((win_w - w) / 2.0, (win_h - h) / 2.0);
    [x, y, x + w, y + h]
}

/// Maps a frame between two window points to screenshot pixels (`[x, y, w, h]`), clipped to the screenshot.
/// `None` if smaller than [`MIN_SIDE`] (a tap without dragging).
pub fn selection_pixels(
    a: (f32, f32),
    b: (f32, f32),
    placed: [f32; 4],
    img_w: u32,
    img_h: u32,
) -> Option<[u32; 4]> {
    let (pw, ph) = (placed[2] - placed[0], placed[3] - placed[1]);
    if pw <= 0.0 || ph <= 0.0 || img_w == 0 || img_h == 0 {
        return None;
    }
    let to_px = |x: f32, y: f32| {
        (
            ((x - placed[0]) / pw * img_w as f32).clamp(0.0, img_w as f32),
            ((y - placed[1]) / ph * img_h as f32).clamp(0.0, img_h as f32),
        )
    };
    let (ax, ay) = to_px(a.0, a.1);
    let (bx, by) = to_px(b.0, b.1);
    let (x0, y0) = (ax.min(bx).floor() as u32, ay.min(by).floor() as u32);
    let (x1, y1) = (ax.max(bx).ceil() as u32, ay.max(by).ceil() as u32);
    let (w, h) = (x1.min(img_w) - x0, y1.min(img_h) - y0);
    (w >= MIN_SIDE && h >= MIN_SIDE).then_some([x0, y0, w, h])
}

/// Cuts pixels `[x, y, w, h]` out of an RGBA image (row by row, `img_w` wide).
pub fn crop_rgba(rgba: &[u8], img_w: u32, rect: [u32; 4]) -> Vec<u8> {
    let [x, y, w, h] = rect.map(|v| v as usize);
    let stride = img_w as usize * 4;
    let mut out = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        let start = row * stride + x * 4;
        if let Some(line) = rgba.get(start..start + w * 4) {
            out.extend_from_slice(line);
        }
    }
    out
}

/// Size in the notebook: as large as on screen (screen points ≈ page points, `scale` = pixels per screen point), at
/// most like an inserted image (80 % of the page width, 70 % of its height, see [`crate::assets::insert_image`]).
pub fn page_size(px: (u32, u32), scale: f32, page: (f64, f64)) -> (f64, f64) {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale as f64
    } else {
        1.0
    };
    let (w, h) = (px.0 as f64 / scale, px.1 as f64 / scale);
    let k = (page.0 * 0.8 / w).min(page.1 * 0.7 / h).min(1.0);
    (w * k, h * k)
}

/// Inserts the clip as image `id` on page `page`: as large as on screen and centred on the page, with the image itself
/// kept as the original so that "remove background" switches right away ([`crate::clip`]). Returns the new image.
pub fn insert(
    file: &mut KritzelFile,
    page: &str,
    id: &str,
    png: Vec<u8>,
    px: (u32, u32),
    scale: f32,
) -> Result<Image, String> {
    let (page_w, page_h) = file
        .meta
        .pages
        .iter()
        .find(|p| p.id == page)
        .map(|p| (p.w, p.h))
        .ok_or("Seite nicht gefunden.")?;
    crate::assets::insert_image(file, page, id, "png", png, px)?;
    let (w, h) = page_size(px, scale, (page_w, page_h));
    let image = file
        .pages
        .get_mut(page)
        .and_then(|p| p.elements.last_mut())
        .and_then(|e| match e {
            Element::Image(image) if image.id == id => Some(image),
            _ => None,
        })
        .ok_or("Ausschnitt nicht eingefügt.")?;
    image.x += (image.w - w) / 2.0;
    image.y += (image.h - h) / 2.0;
    image.w = w;
    image.h = h;
    image
        .extra
        .insert(crate::clip::ORIGINAL.into(), image.file.clone().into());
    image.extra.insert(crate::clip::CLEAR.into(), false.into());
    Ok(image.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_size_window_maps_points_to_pixels() {
        let placed = fit(1920, 1080, 1920.0, 1080.0);
        assert_eq!(placed, [0.0, 0.0, 1920.0, 1080.0]);
        assert_eq!(
            selection_pixels((300.0, 200.0), (100.0, 50.0), placed, 1920, 1080),
            Some([100, 50, 200, 150])
        );
        // Dragged past the edge: clipped.
        assert_eq!(
            selection_pixels((1900.0, 1000.0), (2500.0, 1300.0), placed, 1920, 1080),
            Some([1900, 1000, 20, 80])
        );
        // A tap cancels.
        assert_eq!(
            selection_pixels((10.0, 10.0), (12.0, 12.0), placed, 1920, 1080),
            None
        );
    }

    #[test]
    fn scaled_screen_maps_window_points_to_physical_pixels() {
        // 150 %: window 1280×720 points, screenshot 1920×1080 pixels.
        let placed = fit(1920, 1080, 1280.0, 720.0);
        assert_eq!(
            selection_pixels((100.0, 100.0), (200.0, 300.0), placed, 1920, 1080),
            Some([150, 150, 150, 300])
        );
    }

    #[test]
    fn letterboxed_screenshot_is_centered() {
        let placed = fit(100, 100, 300.0, 200.0);
        assert_eq!(placed, [50.0, 0.0, 250.0, 200.0]);
        assert_eq!(
            selection_pixels((0.0, 0.0), (150.0, 100.0), placed, 100, 100),
            Some([0, 0, 50, 50])
        );
    }

    #[test]
    fn crop_takes_the_right_rows_and_columns() {
        // 3×2, every pixel carries its index.
        let rgba: Vec<u8> = (0..6u8).flat_map(|i| [i, i, i, 255]).collect();
        assert_eq!(
            crop_rgba(&rgba, 3, [1, 0, 2, 2]),
            [1, 1, 1, 255, 2, 2, 2, 255, 4, 4, 4, 255, 5, 5, 5, 255]
        );
    }

    #[test]
    fn page_size_follows_screen_points_and_stays_on_the_page() {
        assert_eq!(page_size((300, 150), 1.5, (595.0, 842.0)), (200.0, 100.0));
        let (w, h) = page_size((3000, 1000), 1.0, (595.0, 842.0));
        assert!((w - 476.0).abs() < 1e-9 && (h - 476.0 / 3.0).abs() < 1e-9);
        assert_eq!(
            page_size((300, 150), f32::NAN, (595.0, 842.0)),
            (300.0, 150.0)
        );
    }

    #[test]
    fn inserted_clip_can_switch_its_background_right_away() {
        let mut file = KritzelFile::new(
            serde_json::from_str(
                r#"{"id":"doc","pages":[{"id":"p1","w":600,"h":800,"tpl":"BLANK"}]}"#,
            )
            .unwrap(),
        );
        file.pages
            .insert("p1".into(), crate::model::Page::default());
        let png = b"\x89PNG\r\n\x1a\nnot decoded".to_vec();
        let image = insert(&mut file, "p1", "scr1", png, (300, 150), 1.5).unwrap();
        assert_eq!((image.w, image.h), (200.0, 100.0));
        let (pw, ph) = (file.meta.pages[0].w, file.meta.pages[0].h);
        assert!((image.x + image.w / 2.0 - pw / 2.0).abs() < 1e-9);
        assert!((image.y + image.h / 2.0 - ph / 2.0).abs() < 1e-9);
        let state = crate::clip::background(&image, |name| {
            file.entry(&format!("images/{name}")).is_some()
        });
        assert_eq!(state, crate::clip::Background::Shown);
    }
}
