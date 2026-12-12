//! Windows part of the screen clip (`screen_clip.rs`): Kritzel takes the screenshot itself and lets the user drag the
//! frame in its own window, so the clip lands in the notebook directly (the Snipping Tool only reaches the clipboard).
//!
//! - Screenshot: GDI `BitBlt` of the whole virtual desktop (all monitors), in a thread. When the clip is started from Kritzel
//!   itself, its own windows are excluded from the capture (`WDA_EXCLUDEFROMCAPTURE`, Windows 10 2004 and later)
//!   instead of minimizing them, so the program behind is captured without waiting for an animation.
//! - Frame: a borderless, topmost egui viewport over all monitors shows the frozen screenshot; the hint with the
//!   cancel button sits on the monitor under the pointer.
//! - Listener thread with a message-only window: Ctrl+Alt+K (`RegisterHotKey`, switched on and off from the settings
//!   while running) and requests of a second start with `--screen-clip` (`forward`). It blocks in `GetMessageW`.

use super::Outcome;
use eframe::egui;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW, EnumWindows,
    FindWindowExW, FindWindowW, GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowRect,
    GetWindowThreadProcessId, HWND_MESSAGE, HWND_TOPMOST, IsWindowVisible, MSG, PostMessageW,
    RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SWP_SHOWWINDOW, SetForegroundWindow, SetWindowDisplayAffinity, SetWindowPos,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP, WM_HOTKEY, WNDCLASSW,
};

/// Class of the listener's message-only window; a second start finds the running Kritzel by it.
const CLASS: &str = "KritzelScreenClip";
/// A second start asks for a clip.
const WM_CLIP: u32 = WM_APP + 1;
/// Switch Ctrl+Alt+K on (`wParam` 1) or off (0); `RegisterHotKey` belongs to the listener's thread.
const WM_SET_HOTKEY: u32 = WM_APP + 2;
const HOTKEY_ID: i32 = 1;
/// Title of the frame window, used to place it over the monitor.
const TITLE: &str = "Kritzel Bildschirmausschnitt";

/// The listener's window, 0 until it runs.
static LISTENER: AtomicIsize = AtomicIsize::new(0);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn wake() {
    if let Some(ctx) = super::WAKE.get() {
        ctx.request_repaint();
    }
}

/// Starts the listener thread (once per process).
pub(super) fn listen() {
    let _ = std::thread::Builder::new()
        .name("kritzel-ausschnitt-taste".into())
        .spawn(|| {
            let class = wide(CLASS);
            // SAFETY: class and window of this thread; the pointers live until the end of the thread.
            unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(DefWindowProcW),
                    hInstance: instance,
                    lpszClassName: class.as_ptr(),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                );
                if hwnd.is_null() {
                    return;
                }
                LISTENER.store(hwnd as isize, Ordering::Release);
                wake();
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    match msg.message {
                        WM_HOTKEY | WM_CLIP => {
                            super::request();
                            wake();
                        }
                        WM_SET_HOTKEY if msg.wParam != 0 => {
                            let key = u32::from(b'K');
                            if RegisterHotKey(hwnd, HOTKEY_ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, key)
                                == 0
                            {
                                crate::pen_button_diag::log(format_args!(
                                    "Strg+Alt+K ist schon belegt; Bildschirmausschnitt nur über Menü und Stifttaste."
                                ));
                            }
                        }
                        WM_SET_HOTKEY => {
                            UnregisterHotKey(hwnd, HOTKEY_ID);
                        }
                        _ => {
                            DispatchMessageW(&msg);
                        }
                    }
                }
            }
        });
}

/// Ctrl+Alt+K on or off. `false` while the listener is not running yet (the app asks again in the next frame).
pub(super) fn set_hotkey(on: bool) -> bool {
    let hwnd = LISTENER.load(Ordering::Acquire);
    // SAFETY: posting to our own message-only window.
    hwnd != 0 && unsafe { PostMessageW(hwnd as HWND, WM_SET_HOTKEY, usize::from(on), 0) } != 0
}

/// Hands the request of this start (`--screen-clip`) to a running Kritzel and lets it come to the front.
pub(super) fn forward() -> bool {
    let class = wide(CLASS);
    // SAFETY: looking up a window by class and posting a message without pointers.
    unsafe {
        let hwnd = FindWindowExW(
            HWND_MESSAGE,
            std::ptr::null_mut(),
            class.as_ptr(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 {
            AllowSetForegroundWindow(pid);
        }
        PostMessageW(hwnd, WM_CLIP, 0, 0) != 0
    }
}

/// Screenshot of all monitors (the virtual desktop).
pub(super) struct Shot {
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    /// What the frame window shows: the screenshot, scaled down if it is larger than a GPU texture may be.
    image: egui::ColorImage,
    /// Virtual desktop in pixels (left, top, width, height); the frame window goes there.
    monitor: [i32; 4],
    /// Monitor under the pointer in pixels relative to `monitor` (left, top, width, height): the hint goes there.
    hint: [i32; 4],
}

pub(super) struct Overlay {
    shot: Shot,
    texture: Option<egui::TextureHandle>,
    from: Option<egui::Pos2>,
    to: egui::Pos2,
    /// The window has been brought to the front once.
    focused: bool,
}

pub(super) enum Stage {
    /// Screenshot in a thread; Kritzel's windows in `excluded` are hidden from the capture until it arrives.
    Capturing {
        rx: mpsc::Receiver<Result<Shot, String>>,
        excluded: Vec<isize>,
    },
    Framing(Box<Overlay>),
    /// Cutting out and PNG in a thread.
    Encoding(mpsc::Receiver<Result<Outcome, String>>),
}

pub(super) enum Step {
    Busy(Stage),
    Done(Result<Outcome, String>),
    /// No screenshot possible; the caller falls back to the Snipping Tool.
    CaptureFailed(String),
}

impl Stage {
    /// Starts the screenshot. `hide`: started from Kritzel, so its own windows stay out of the picture.
    pub(super) fn capture(ctx: &egui::Context, hide: bool) -> Self {
        let excluded = if hide {
            exclude_own_windows()
        } else {
            Vec::new()
        };
        let wait = !excluded.is_empty();
        let max_side = ctx.input(|i| i.max_texture_side);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        // If the thread cannot start, `tx` is dropped: the next frame sees "disconnected" and restores the windows.
        let _ = std::thread::Builder::new()
            .name("kritzel-bildschirmfoto".into())
            .spawn(move || {
                if wait {
                    // The compositor applies the exclusion with its next frame.
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                let _ = tx.send(capture(max_side));
                ctx.request_repaint();
            });
        Self::Capturing { rx, excluded }
    }

    pub(super) fn advance(self, ctx: &egui::Context) -> Step {
        match self {
            Self::Capturing { rx, excluded } => {
                let result = match rx.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => {
                        return Step::Busy(Self::Capturing { rx, excluded });
                    }
                    Ok(result) => result,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Err("Bildschirmfoto fehlgeschlagen.".into())
                    }
                };
                restore(&excluded);
                match result {
                    Ok(shot) => Step::Busy(Self::Framing(Box::new(Overlay {
                        shot,
                        texture: None,
                        from: None,
                        to: egui::Pos2::ZERO,
                        focused: false,
                    }))),
                    Err(error) => Step::CaptureFailed(error),
                }
            }
            Self::Framing(mut overlay) => match show(ctx, &mut overlay) {
                Frame::Open => Step::Busy(Self::Framing(overlay)),
                Frame::Cancel => Step::Done(Err("Ausschnitt abgebrochen.".into())),
                Frame::Chosen(rect, scale) => {
                    let (tx, rx) = mpsc::channel();
                    let ctx = ctx.clone();
                    let shot = overlay.shot;
                    let spawned = std::thread::Builder::new()
                        .name("kritzel-ausschnitt-png".into())
                        .spawn(move || {
                            let _ = tx.send(cut(&shot, rect, scale));
                            ctx.request_repaint();
                        });
                    match spawned {
                        Ok(_) => Step::Busy(Self::Encoding(rx)),
                        Err(e) => Step::Done(Err(e.to_string())),
                    }
                }
            },
            Self::Encoding(rx) => match rx.try_recv() {
                Ok(result) => Step::Done(result),
                Err(mpsc::TryRecvError::Empty) => Step::Busy(Self::Encoding(rx)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Step::Done(Err("Ausschnitt abgebrochen.".into()))
                }
            },
        }
    }
}

/// Hides Kritzel's visible top-level windows from screen captures. Returns those it could hide (none on Windows
/// before 10 2004: then Kritzel shows up in the screenshot, which is still usable).
fn exclude_own_windows() -> Vec<isize> {
    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> i32 {
        // SAFETY: `list` is the vector passed below, alive during `EnumWindows`.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == GetCurrentProcessId()
                && IsWindowVisible(hwnd) != 0
                && SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0
            {
                (*(list as *mut Vec<isize>)).push(hwnd as isize);
            }
        }
        1
    }
    let mut list: Vec<isize> = Vec::new();
    // SAFETY: the callback only touches `list`.
    unsafe {
        EnumWindows(Some(each), std::ptr::from_mut(&mut list) as LPARAM);
    }
    list
}

fn restore(windows: &[isize]) {
    for &hwnd in windows {
        // SAFETY: windows of this process found by `exclude_own_windows`; a closed one just fails.
        unsafe {
            SetWindowDisplayAffinity(hwnd as HWND, WDA_NONE);
        }
    }
}

/// Screenshot of all monitors, in pixels (user feedback 2026-12-12: a clip started from Kritzel only reached the
/// monitor Kritzel was on). `max_side`: largest texture the frame window can show.
fn capture(max_side: usize) -> Result<Shot, String> {
    // SAFETY: GDI calls with objects created and released here; the buffer matches the bitmap size.
    unsafe {
        let (left, top, w, h) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        if w <= 0 || h <= 0 {
            return Err("Bildschirm nicht gefunden.".into());
        }
        // The hint goes on the monitor the user works on; without it, on the whole desktop.
        let mut hint = [0, 0, w, h];
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
            let RECT {
                left: l,
                top: t,
                right: r,
                bottom: b,
            } = info.rcMonitor;
            hint = [l - left, t - top, r - l, b - t];
        }
        let screen = GetDC(std::ptr::null_mut());
        let mem = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bitmap);
        let copied = BitBlt(mem, 0, 0, w, h, screen, left, top, SRCCOPY) != 0;
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut rgba = vec![0u8; w as usize * h as usize * 4];
        let rows = GetDIBits(
            mem,
            bitmap,
            0,
            h as u32,
            rgba.as_mut_ptr().cast(),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        SelectObject(mem, old);
        DeleteObject(bitmap);
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        if !copied || rows != h {
            return Err("Bildschirmfoto fehlgeschlagen.".into());
        }
        // GDI delivers BGRX.
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            px[3] = 255;
        }
        let image = preview(&rgba, w as u32, h as u32, max_side);
        Ok(Shot {
            rgba,
            w: w as u32,
            h: h as u32,
            image,
            monitor: [left, top, w, h],
            hint,
        })
    }
}

/// The screenshot as a texture image, scaled down to `max_side` if needed (several monitors side by side can be wider
/// than the GPU allows). Only the picture in the frame window gets smaller: the clip is cut from the full screenshot.
fn preview(rgba: &[u8], w: u32, h: u32, max_side: usize) -> egui::ColorImage {
    let max_side = max_side.max(1) as u32;
    if w <= max_side && h <= max_side {
        return egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba);
    }
    let f = max_side as f64 / w.max(h) as f64;
    let (sw, sh) = (
        ((w as f64 * f) as u32).clamp(1, max_side),
        ((h as f64 * f) as u32).clamp(1, max_side),
    );
    let full = image::RgbaImage::from_raw(w, h, rgba.to_vec()).expect("Puffer passt zum Bild");
    let small = image::imageops::thumbnail(&full, sw, sh);
    egui::ColorImage::from_rgba_unmultiplied([sw as usize, sh as usize], small.as_raw())
}

/// Cuts out the frame and stores it as PNG (thread).
fn cut(shot: &Shot, rect: [u32; 4], scale: f32) -> Result<Outcome, String> {
    let rgba = kritzel_core::screen_clip::crop_rgba(&shot.rgba, shot.w, rect);
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &rgba,
        rect[2],
        rect[3],
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|e| format!("Ausschnitt kann nicht gespeichert werden: {e}"))?;
    Ok(Outcome::Image { png, scale })
}

enum Frame {
    Open,
    Cancel,
    /// Pixels `[x, y, w, h]` and pixels per screen point.
    Chosen([u32; 4], f32),
}

/// Lays the frame window exactly over all monitors (in pixels, whatever the scaling) and brings it to the front once.
/// Checked every frame while the frame is open: on monitors with different scaling, Windows changes the window's DPI
/// once it covers them and the window library resizes it; it is then laid over them again (a few cheap calls, only
/// during a clip). `false` while the window does not exist yet.
fn place([x, y, w, h]: [i32; 4], focus: bool) -> bool {
    let title = wide(TITLE);
    // SAFETY: a window of this process, found by its own title.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return false;
        }
        let mut now: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut now);
        if [
            now.left,
            now.top,
            now.right - now.left,
            now.bottom - now.top,
        ] != [x, y, w, h]
        {
            SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
        }
        if focus {
            SetForegroundWindow(hwnd);
        }
        true
    }
}

/// Window with the frozen screenshot; drag the frame with pen, finger or mouse. Esc or the button cancels.
fn show(ctx: &egui::Context, overlay: &mut Overlay) -> Frame {
    let id = egui::ViewportId::from_hash_of("kritzel_screen_clip");
    let builder = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_inner_size([480.0, 320.0]);
    ctx.show_viewport_immediate(id, builder, |ui, _class| {
        let ctx = ui.ctx().clone();
        if place(overlay.shot.monitor, !overlay.focused) {
            overlay.focused = true;
        } else {
            ctx.request_repaint();
        }
        let texture = overlay
            .texture
            .get_or_insert_with(|| {
                ctx.load_texture(
                    "kritzel_screen_clip",
                    std::mem::take(&mut overlay.shot.image),
                    egui::TextureOptions::LINEAR,
                )
            })
            .clone();
        if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
            return Frame::Cancel;
        }
        let full = ui.max_rect();
        let p = kritzel_core::screen_clip::fit(
            overlay.shot.w,
            overlay.shot.h,
            full.width(),
            full.height(),
        );
        let placed = egui::Rect::from_min_max(
            full.min + egui::vec2(p[0], p[1]),
            full.min + egui::vec2(p[2], p[3]),
        );
        let painter = ui.painter().clone();
        painter.rect_filled(full, 0.0, egui::Color32::BLACK);
        painter.image(
            texture.id(),
            placed,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        let response = ui.interact(
            full,
            ui.scope_id().with("kritzel_screen_clip_area"),
            egui::Sense::drag(),
        );
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        if response.drag_started()
            && let Some(pos) = response.interact_pointer_pos()
        {
            overlay.from = Some(pos);
            overlay.to = pos;
        }
        if response.dragged()
            && let Some(pos) = response.interact_pointer_pos()
        {
            overlay.to = pos;
        }
        let shade = egui::Color32::from_black_alpha(110);
        match overlay
            .from
            .map(|a| egui::Rect::from_two_pos(a, overlay.to))
        {
            Some(sel) => {
                let sel = sel.intersect(full);
                for r in [
                    egui::Rect::from_min_max(full.min, egui::pos2(full.max.x, sel.min.y)),
                    egui::Rect::from_min_max(egui::pos2(full.min.x, sel.max.y), full.max),
                    egui::Rect::from_min_max(
                        egui::pos2(full.min.x, sel.min.y),
                        egui::pos2(sel.min.x, sel.max.y),
                    ),
                    egui::Rect::from_min_max(
                        egui::pos2(sel.max.x, sel.min.y),
                        egui::pos2(full.max.x, sel.max.y),
                    ),
                ] {
                    painter.rect_filled(r, 0.0, shade);
                }
                painter.rect_stroke(
                    sel,
                    0.0,
                    egui::Stroke::new(2.0, egui::Color32::from_rgb(0x3b, 0x82, 0xf6)),
                    egui::StrokeKind::Outside,
                );
            }
            None => {
                painter.rect_filled(full, 0.0, shade);
            }
        }
        // Hint and cancel at the top centre of the monitor under the pointer (Esc needs the keyboard, the button does
        // not; 48 px for the pen). The window starts at the desktop's top left corner, pixels map linearly to points.
        let ppp = ctx.pixels_per_point();
        let [hx, hy, hw, _] = overlay.shot.hint;
        let hint_at =
            full.min + egui::vec2((hx as f32 + hw as f32 / 2.0) / ppp, hy as f32 / ppp + 18.0);
        let mut cancel = false;
        egui::Area::new(ui.scope_id().with("kritzel_screen_clip_hint"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(hint_at)
            .show(&ctx, |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(0x1f, 0x29, 0x37))
                    .corner_radius(egui::CornerRadius::same(18))
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(crate::i18n::t(
                                    "Rahmen um den Ausschnitt ziehen",
                                ))
                                .color(egui::Color32::WHITE)
                                .size(16.0),
                            );
                            ui.add_space(12.0);
                            cancel = ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(crate::i18n::t("Abbrechen")).size(16.0),
                                    )
                                    .min_size(egui::vec2(96.0, 40.0)),
                                )
                                .clicked();
                        });
                    });
            });
        if cancel {
            return Frame::Cancel;
        }
        if response.drag_stopped()
            && let Some(a) = overlay.from.take()
        {
            let b = overlay.to;
            let rel = |q: egui::Pos2| (q.x - full.min.x, q.y - full.min.y);
            if let Some(rect) = kritzel_core::screen_clip::selection_pixels(
                rel(a),
                rel(b),
                p,
                overlay.shot.w,
                overlay.shot.h,
            ) {
                let scale = overlay.shot.w as f32 / (p[2] - p[0]).max(1.0);
                return Frame::Chosen(rect, scale);
            }
        }
        Frame::Open
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cut_out_frame_is_a_png_with_its_scale() {
        let rgba: Vec<u8> = (0..40 * 30)
            .flat_map(|i| [(i % 40) as u8, (i / 40) as u8, 7, 255])
            .collect();
        let shot = Shot {
            image: egui::ColorImage::from_rgba_unmultiplied([40, 30], &rgba),
            rgba,
            w: 40,
            h: 30,
            monitor: [0, 0, 40, 30],
            hint: [0, 0, 40, 30],
        };
        let Ok(Outcome::Image { png, scale }) = cut(&shot, [10, 5, 20, 10], 1.5) else {
            panic!("no image");
        };
        assert_eq!(scale, 1.5);
        let back = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(back.dimensions(), (20, 10));
        assert_eq!(back.get_pixel(0, 0).0, [10, 5, 7, 255]);
    }

    /// Monitors side by side can be wider than a texture: the picture in the frame window shrinks with its aspect
    /// ratio, a screenshot that fits stays as it is.
    #[test]
    fn a_desktop_wider_than_a_texture_gets_a_smaller_preview() {
        let rgba = vec![200u8; 40 * 10 * 4];
        assert_eq!(preview(&rgba, 40, 10, 64).size, [40, 10]);
        assert_eq!(preview(&rgba, 40, 10, 20).size, [20, 5]);
    }

    /// Manual check on the device: takes a real screenshot of all monitors.
    /// `cargo test -p kritzel-desktop --lib screen_clip_real_capture -- --ignored --nocapture`
    #[test]
    #[ignore = "reads the screen"]
    fn screen_clip_real_capture() {
        let shot = capture(8192).unwrap();
        eprintln!(
            "Bildschirmfoto {} × {} bei {:?}, Hinweis auf {:?}",
            shot.w, shot.h, shot.monitor, shot.hint
        );
        assert!(shot.rgba.iter().skip(3).step_by(4).all(|&a| a == 255));
    }
}
