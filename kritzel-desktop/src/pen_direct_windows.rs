//! Raw Input on its own message queue. Only the pen TLC; in the background only its side buttons for the screen
//! clip (`RIDEV_INPUTSINK`, `receive_background`).
use super::*;
#[path = "pen_secondary_windows.rs"]
mod secondary;
use secondary::{SecondaryButton, preparsed_data};
use std::{
    collections::HashMap,
    io,
    ptr::{null, null_mut},
    time::Duration,
};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::*,
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::*, WindowsAndMessaging::*},
};

const CLASS: *const u16 = windows_sys::w!("KritzelRawDigitizer");

struct State {
    producer: Producer,
    selected: usize,
    ignored: Vec<usize>,
    decoder: Option<WacomDecoder>,
    override_axes: Option<[Axis; 3]>,
    // GetRawInputData requires DWORD alignment. Capacity is kept for the normal case.
    words: Vec<usize>,
    batch: Vec<Reading>,
    buttons: HashMap<usize, ButtonSource>,
    secondary_down: bool,
    wacom_device: usize,
    wacom_near: bool,
    wacom_down: [bool; 2],
    wacom_wait_release: [bool; 2],
    window: isize,
    trail: Option<crate::ink_trail::TrailHost>,
    trail_failed: bool,
    trail_attempts: u32,
    /// Side buttons while another program is in front (only Wacom report 20, for the screen clip).
    background_down: [bool; 2],
}

enum ButtonSource {
    Wacom,
    Hid(SecondaryButton),
    Unavailable,
}

impl ButtonSource {
    fn detect(handle: HANDLE) -> Self {
        if device_is_wacom(handle) {
            crate::pen_button_diag::log(format_args!(
                "Raw HID: WCOM4A00, Report 20, zwei Seitentasten"
            ));
            Self::Wacom
        } else if let Some(button) = SecondaryButton::new(handle) {
            crate::pen_button_diag::log(format_args!("Raw HID: Pen-Deskriptor mit Usage 0x5A"));
            Self::Hid(button)
        } else {
            crate::pen_button_diag::log(format_args!(
                "Raw HID: Pen-Deskriptor ohne lesbare Usage 0x5A"
            ));
            Self::Unavailable
        }
    }
}

fn device_is_wacom(handle: HANDLE) -> bool {
    let mut info = RID_DEVICE_INFO {
        cbSize: size_of::<RID_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    let mut size = info.cbSize;
    let result = unsafe {
        GetRawInputDeviceInfoW(
            handle,
            RIDI_DEVICEINFO,
            std::ptr::from_mut(&mut info).cast(),
            &mut size,
        )
    };
    if result == u32::MAX || info.dwType != RIM_TYPEHID {
        return false;
    }
    let hid = unsafe { info.Anonymous.hid };
    if (hid.usUsagePage, hid.usUsage) != (0x0d, 0x02) {
        return false;
    }
    if (hid.dwVendorId, hid.dwProductId) == (0x056a, 0x4a00) {
        return true;
    }
    // For the ACPI-integrated device the ID may only be in the instance name.
    let mut name = [0u16; 512];
    let mut len = name.len() as u32;
    let n = unsafe {
        GetRawInputDeviceInfoW(handle, RIDI_DEVICENAME, name.as_mut_ptr().cast(), &mut len)
    };
    n != u32::MAX
        && String::from_utf16_lossy(&name[..(n as usize).min(name.len())])
            .to_ascii_uppercase()
            .contains("HID#WCOM4A00&COL05#")
}

fn axes_from_descriptor(handle: HANDLE) -> Option<[Axis; 3]> {
    let data = preparsed_data(handle)?;
    let prep = data.as_ptr() as isize;
    let mut caps = HIDP_CAPS::default();
    if unsafe { HidP_GetCaps(prep, &mut caps) } < 0 || caps.NumberInputValueCaps == 0 {
        return None;
    }
    let mut len = caps.NumberInputValueCaps;
    let mut values = vec![HIDP_VALUE_CAPS::default(); len as usize];
    if unsafe { HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut len, prep) } < 0 {
        return None;
    }
    let find = |page, usage| {
        values
            .iter()
            .take(len as usize)
            .filter(|v| v.ReportID == 20 && v.UsagePage == page)
            .find_map(|v| {
                let matches = unsafe {
                    if v.IsRange {
                        let r = v.Anonymous.Range;
                        (r.UsageMin..=r.UsageMax).contains(&usage)
                    } else {
                        v.Anonymous.NotRange.Usage == usage
                    }
                };
                matches
                    .then(|| Axis::new(v.LogicalMin, v.LogicalMax))
                    .flatten()
            })
    };
    Some([find(1, 0x30)?, find(1, 0x31)?, find(0x0d, 0x30)?])
}

impl State {
    fn receive(&mut self, lparam: LPARAM) {
        if self.producer.secondary_reset.swap(false, Ordering::AcqRel) {
            for source in self.buttons.values_mut() {
                if let ButtonSource::Hid(button) = source {
                    button.reset_after_focus_loss();
                }
            }
            self.secondary_down = false;
            for (wait, down) in self.wacom_wait_release.iter_mut().zip(self.wacom_down) {
                *wait |= down;
            }
            self.wacom_down = [false; 2];
            self.wacom_near = false;
        }
        let arrival = Instant::now();
        let handle = lparam as HRAWINPUT;
        let header_size = size_of::<RAWINPUTHEADER>() as u32;
        let mut size = (self.words.len() * size_of::<usize>()) as u32;
        let mut count = unsafe {
            GetRawInputData(
                handle,
                RID_INPUT,
                self.words.as_mut_ptr().cast(),
                &mut size,
                header_size,
            )
        };
        if count == u32::MAX {
            let mut needed = 0;
            if unsafe { GetRawInputData(handle, RID_INPUT, null_mut(), &mut needed, header_size) }
                == u32::MAX
                || needed > 65536
            {
                return;
            }
            self.words
                .resize((needed as usize).div_ceil(size_of::<usize>()), 0);
            size = (self.words.len() * size_of::<usize>()) as u32;
            count = unsafe {
                GetRawInputData(
                    handle,
                    RID_INPUT,
                    self.words.as_mut_ptr().cast(),
                    &mut size,
                    header_size,
                )
            };
        }
        if count == u32::MAX || count > size || count < header_size + 8 {
            return;
        }
        let header = unsafe { self.words.as_ptr().cast::<RAWINPUTHEADER>().read() };
        if header.dwType != RIM_TYPEHID {
            return;
        }
        let id = header.hDevice as usize;
        // RAWHID has two DWORDs before the variable-length byte field.
        let start = header_size as usize;
        let bytes =
            unsafe { std::slice::from_raw_parts(self.words.as_ptr().cast::<u8>(), count as usize) };
        let report_size = u32::from_ne_bytes(bytes[start..start + 4].try_into().unwrap()) as usize;
        let reports = u32::from_ne_bytes(bytes[start + 4..start + 8].try_into().unwrap()) as usize;
        if report_size == 0
            || report_size > 1024
            || reports > 128
            || reports * report_size > bytes.len() - start - 8
        {
            return;
        }
        let reports = bytes[start + 8..start + 8 + reports * report_size].chunks_exact(report_size);
        if self.buttons.contains_key(&id) || self.buttons.len() < 64 {
            self.buttons
                .entry(id)
                .or_insert_with(|| ButtonSource::detect(header.hDevice));
            for report in reports.clone() {
                match self.buttons.get_mut(&id) {
                    Some(ButtonSource::Wacom) => {
                        if let Some(report) = WacomReport::decode(report) {
                            self.wacom_device = id;
                            let mut down = report.barrel_buttons();
                            for (down, wait) in down.iter_mut().zip(&mut self.wacom_wait_release) {
                                *wait &= *down;
                                *down &= !*wait;
                            }
                            let near = report.near();
                            if self.wacom_down != down || self.wacom_near != near {
                                crate::pen_button_diag::log(format_args!(
                                    "WCOM4A00 report=20 primary={} secondary={}",
                                    down[0], down[1]
                                ));
                                self.wacom_down = down;
                                self.wacom_near = near;
                                self.producer.wacom_buttons(near, down);
                            }
                        }
                    }
                    Some(ButtonSource::Hid(button)) => {
                        if button.observe(report) {
                            Self::update_secondary(
                                &self.buttons,
                                &mut self.secondary_down,
                                &self.producer,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        if !self.producer.tracks_position || report_size != 22 {
            return;
        }
        if self.selected != 0 && self.selected != id {
            return;
        }
        if crate::pen_log::enabled() {
            for report in reports.clone() {
                crate::pen_log::raw(crate::native_latency::monotonic_ms(), report);
            }
        }
        if self.decoder.is_none() {
            if self.ignored.contains(&id) {
                return;
            }
            if !device_is_wacom(header.hDevice) {
                if self.ignored.len() < 16 {
                    self.ignored.push(id);
                }
                return;
            }
            let Some(axes) = self
                .override_axes
                .or_else(|| axes_from_descriptor(header.hDevice))
            else {
                if self.ignored.len() < 16 {
                    self.ignored.push(id);
                }
                self.producer.failed(
                    "Raw HID: Achsengrenzen fehlen. KRITZEL_HID_AXES kann sie vorgeben.".into(),
                );
                return;
            };
            self.selected = id;
            let decoder = WacomDecoder::new(axes);
            self.producer.set_size_mm(decoder.size_mm());
            self.decoder = Some(decoder);
        }
        self.batch.clear();
        let decoder = self.decoder.as_mut().unwrap();
        for report in reports {
            self.batch.extend(decoder.decode(report, arrival));
        }
        self.producer.publish(&mut self.batch);
        if crate::ink_trail::requested() {
            if self.trail.is_none() && !self.trail_failed {
                self.trail = crate::ink_trail::TrailHost::create(self.window);
                // The main window may not exist yet. There are only a few attempts, no waiting.
                self.trail_attempts += 1;
                self.trail_failed = self.trail.is_none() && self.trail_attempts > 2000;
            }
            if let Some(trail) = &mut self.trail {
                trail.observe(&self.batch, self.producer.size_mm());
            }
        }
    }

    /// Report while another program is in front (`RIM_INPUTSINK`): only read the Wacom side buttons and report their
    /// edges to the screen clip (`screen_clip::background_button`). No points, no trail, nothing into the notebook.
    fn receive_background(&mut self, lparam: LPARAM) {
        let handle = lparam as HRAWINPUT;
        let header_size = size_of::<RAWINPUTHEADER>() as u32;
        let mut needed = 0;
        if unsafe { GetRawInputData(handle, RID_INPUT, null_mut(), &mut needed, header_size) }
            == u32::MAX
            || needed > 65536
            || needed < header_size + 8
        {
            return;
        }
        let words = (needed as usize).div_ceil(size_of::<usize>());
        if self.words.len() < words {
            self.words.resize(words, 0);
        }
        let mut size = (self.words.len() * size_of::<usize>()) as u32;
        let count = unsafe {
            GetRawInputData(
                handle,
                RID_INPUT,
                self.words.as_mut_ptr().cast(),
                &mut size,
                header_size,
            )
        };
        if count == u32::MAX || count > size || count < header_size + 8 {
            return;
        }
        let header = unsafe { self.words.as_ptr().cast::<RAWINPUTHEADER>().read() };
        if header.dwType != RIM_TYPEHID {
            return;
        }
        let id = header.hDevice as usize;
        if !self.buttons.contains_key(&id) && self.buttons.len() >= 64 {
            return;
        }
        // Same detection as in the foreground, so a device is looked up only once.
        if !matches!(
            self.buttons
                .entry(id)
                .or_insert_with(|| ButtonSource::detect(header.hDevice)),
            ButtonSource::Wacom
        ) {
            return;
        }
        let start = header_size as usize;
        let bytes =
            unsafe { std::slice::from_raw_parts(self.words.as_ptr().cast::<u8>(), count as usize) };
        let report_size = u32::from_ne_bytes(bytes[start..start + 4].try_into().unwrap()) as usize;
        let reports = u32::from_ne_bytes(bytes[start + 4..start + 8].try_into().unwrap()) as usize;
        if report_size == 0
            || report_size > 1024
            || reports > 128
            || reports * report_size > bytes.len() - start - 8
        {
            return;
        }
        for report in bytes[start + 8..start + 8 + reports * report_size].chunks_exact(report_size)
        {
            let Some(report) = WacomReport::decode(report) else {
                continue;
            };
            let down = report.barrel_buttons();
            for (index, (&now, before)) in down.iter().zip(&mut self.background_down).enumerate() {
                if now != *before {
                    *before = now;
                    crate::pen_button_diag::log(format_args!(
                        "Hintergrund: Seitentaste {} down={now}",
                        index + 1
                    ));
                    crate::screen_clip::background_button(index, now);
                }
            }
        }
    }

    fn update_secondary(
        buttons: &HashMap<usize, ButtonSource>,
        previous: &mut bool,
        producer: &Producer,
    ) {
        let down = buttons
            .values()
            .any(|source| matches!(source, ButtonSource::Hid(button) if button.down));
        if std::mem::replace(previous, down) != down {
            crate::pen_button_diag::log(format_args!("Raw HID usage=0x5A down={down}"));
            producer.secondary_button(down);
        }
    }
}

unsafe extern "system" fn callback(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut State;
    if message == WM_CLOSE {
        unsafe {
            PostQuitMessage(0);
        }
        return 0;
    }
    if !pointer.is_null() {
        let state = unsafe { &mut *pointer };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // Background reports (`RIDEV_INPUTSINK`) only feed the side buttons of the screen clip.
            if message == WM_INPUT && w & 0xff == RIM_INPUTSINK as usize {
                state.receive_background(l);
            } else if message == WM_INPUT {
                state.background_down = [false; 2];
                state.receive(l);
            }
            if message == crate::ink_trail::TICK_MESSAGE
                && let Some(trail) = &mut state.trail
            {
                trail.tick();
            }
            if message == WM_INPUT_DEVICE_CHANGE && w == GIDC_REMOVAL as usize {
                let device = l as usize;
                state.buttons.remove(&device);
                State::update_secondary(&state.buttons, &mut state.secondary_down, &state.producer);
                if state.wacom_device == device {
                    state.wacom_device = 0;
                    state.wacom_near = false;
                    state.wacom_down = [false; 2];
                    state.wacom_wait_release = [false; 2];
                    state.producer.wacom_buttons(false, [false; 2]);
                }
                if state.selected == device {
                    state.producer.failed("Raw-HID-Stift getrennt.".into());
                    unsafe {
                        PostQuitMessage(0);
                    }
                }
                state.ignored.retain(|&ignored| ignored != device);
            }
        }));
        if result.is_err() {
            state
                .producer
                .failed("Interner Fehler im Raw-HID-Leser.".into());
            unsafe {
                PostQuitMessage(0);
            }
        }
    }
    // For foreground WM_INPUT, DefWindowProc lets Windows release the report.
    unsafe { DefWindowProcW(hwnd, message, w, l) }
}

pub(super) fn start(producer: Producer) -> Result<ReaderThread, String> {
    let override_axes = if producer.tracks_position {
        configured_axes()?
    } else {
        None
    };
    let label = if producer.tracks_position {
        "Windows Raw HID · WCOM4A00"
    } else {
        "Windows Raw HID · Stifttasten"
    };
    let (tx, rx) = std::sync::mpsc::channel::<Result<usize, String>>();
    let thread = std::thread::Builder::new()
        .name("kritzel-raw-pen".into())
        .spawn(move || {
            if producer.tracks_position {
                crate::native_latency::boost_reader();
            }
            let mut state = State {
                producer,
                selected: 0,
                ignored: Vec::with_capacity(8),
                decoder: None,
                override_axes,
                words: vec![0; 256],
                batch: Vec::with_capacity(128),
                buttons: HashMap::new(),
                secondary_down: false,
                wacom_device: 0,
                wacom_near: false,
                wacom_down: [false; 2],
                wacom_wait_release: [false; 2],
                window: 0,
                trail: None,
                trail_failed: false,
                trail_attempts: 0,
                background_down: [false; 2],
            };
            // All HWND operations and the data address stay on this thread.
            unsafe {
                let instance = GetModuleHandleW(null());
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(callback),
                    hInstance: instance,
                    lpszClassName: CLASS,
                    ..Default::default()
                };
                if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                    let _ = tx.send(Err(io::Error::last_os_error().to_string()));
                    return;
                }
                let hwnd = CreateWindowExW(
                    0,
                    CLASS,
                    CLASS,
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    null_mut(),
                    instance,
                    null(),
                );
                if hwnd.is_null() {
                    let _ = tx.send(Err(io::Error::last_os_error().to_string()));
                    return;
                }
                state.window = hwnd as isize;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::from_mut(&mut state) as isize);
                let mut registration = RAWINPUTDEVICE {
                    usUsagePage: 0x0d,
                    usUsage: 0x02,
                    // INPUTSINK: reports also arrive while another program is in front. They only go to
                    // `receive_background` (side buttons for the screen clip), never to drawing.
                    dwFlags: RIDEV_DEVNOTIFY | RIDEV_INPUTSINK,
                    hwndTarget: hwnd,
                };
                let registered =
                    RegisterRawInputDevices(&registration, 1, size_of::<RAWINPUTDEVICE>() as u32)
                        != 0;
                let started = if registered {
                    Ok(hwnd as usize)
                } else {
                    Err(io::Error::last_os_error().to_string())
                };
                if tx.send(started).is_ok() && registered {
                    let mut msg = MSG::default();
                    while !state.producer.stop.load(Ordering::Acquire)
                        && GetMessageW(&mut msg, null_mut(), 0, 0) > 0
                    {
                        DispatchMessageW(&msg);
                    }
                }
                if registered {
                    registration.dwFlags = RIDEV_REMOVE;
                    registration.hwndTarget = null_mut();
                    RegisterRawInputDevices(&registration, 1, size_of::<RAWINPUTDEVICE>() as u32);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DestroyWindow(hwnd);
                UnregisterClassW(CLASS, instance);
            }
        })
        .map_err(|e| e.to_string())?;
    let hwnd = rx
        .recv_timeout(Duration::from_secs(2))
        .map_err(|e| e.to_string())??;
    Ok((
        thread,
        Box::new(move || unsafe {
            PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
        }),
        label,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "benötigt den WCOM4A00-HID-Deskriptor des Acer"]
    fn wacom_descriptor_distinguishes_both_barrel_switches() {
        let item_size = size_of::<RAWINPUTDEVICELIST>() as u32;
        let mut count = 0;
        assert_ne!(
            unsafe { GetRawInputDeviceList(null_mut(), &mut count, item_size) },
            u32::MAX
        );
        let mut devices = vec![RAWINPUTDEVICELIST::default(); count as usize];
        assert_ne!(
            unsafe { GetRawInputDeviceList(devices.as_mut_ptr(), &mut count, item_size) },
            u32::MAX
        );
        let mut button = devices
            .into_iter()
            .filter(|d| d.dwType == RIM_TYPEHID && device_is_wacom(d.hDevice))
            .find_map(|d| SecondaryButton::new(d.hDevice))
            .expect("WCOM4A00 mit zweiter Seitentaste");
        let mut report = [0; 22];
        report[0] = 20;
        report[1] = 0x20;
        assert!(!button.observe(&report));
        report[1] = 0x22;
        assert!(
            !button.observe(&report),
            "erste Seitentaste bleibt getrennt"
        );
        report[1] = 0x30;
        assert!(button.observe(&report), "zweite Seitentaste gedrückt");
        assert!(button.down);
        assert!(
            !button.observe(&report),
            "Wiederholungsberichte sind keine zweite Aktion"
        );
        report[1] = 0x20;
        assert!(button.observe(&report), "zweite Seitentaste losgelassen");
        assert!(!button.down);
        report[1] = 0x30;
        assert!(button.observe(&report));
        button.reset_after_focus_loss();
        assert!(
            !button.observe(&report),
            "gehaltene Taste nach Fokuswechsel"
        );
        report[1] = 0x20;
        assert!(!button.observe(&report));
        report[1] = 0x30;
        assert!(button.observe(&report), "nach Loslassen neu anlernbar");
    }
}
