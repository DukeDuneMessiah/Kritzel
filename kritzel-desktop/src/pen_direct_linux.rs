//! Direct reader for Linux. Its own fd and monotonic evdev time ahead of KWin.
use super::*;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::fs::{FileTypeExt, OpenOptionsExt},
    },
    path::Path,
    time::Duration,
};

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const ABS_PRESSURE: u16 = 24;
const BTN_TOOL_PEN: u16 = 0x140;
const BTN_TOOL_RUBBER: u16 = 0x141;
const BTN_TOUCH: u16 = 0x14a;
const BTN_STYLUS: u16 = 0x14b;
const BTN_STYLUS2: u16 = 0x14c;

#[repr(C)]
#[derive(Clone, Copy)]
struct InputEvent {
    stamp: libc::timeval,
    kind: u16,
    code: u16,
    value: i32,
}

#[repr(C)]
#[derive(Default)]
struct AbsInfo {
    value: i32,
    min: i32,
    max: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

fn request(direction: u32, group: u8, number: u32, size: usize) -> libc::c_ulong {
    ((direction << 30) | ((size as u32) << 16) | (u32::from(group) << 8) | number).into()
}

fn ioctl<T>(file: &File, code: libc::c_ulong, data: &mut T) -> io::Result<()> {
    if unsafe { libc::ioctl(file.as_raw_fd(), code, data as *mut T) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn abs(file: &File, axis: u16) -> io::Result<AbsInfo> {
    let mut value = AbsInfo::default();
    ioctl(
        file,
        request(2, b'E', 0x40 + u32::from(axis), size_of::<AbsInfo>()),
        &mut value,
    )?;
    Ok(value)
}
fn keys(file: &File, code: u32) -> io::Result<[u8; 96]> {
    let mut value = [0; 96];
    ioctl(file, request(2, b'E', code, value.len()), &mut value)?;
    Ok(value)
}
fn bit(bits: &[u8], key: u16) -> bool {
    bits[usize::from(key / 8)] & (1 << (key % 8)) != 0
}

struct Evdev {
    axes: [Axis; 3],
    size_mm: [f64; 2],
    xyz: [i32; 3],
    pen: bool,
    eraser: bool,
    down: bool,
    barrel: bool,
    secondary: bool,
    dropped: bool,
}

impl Evdev {
    fn open(file: &File) -> io::Result<Self> {
        if !bit(&keys(file, 0x21)?, BTN_TOOL_PEN) {
            return Err(io::Error::other("Das Gerät ist kein evdev-Stift."));
        }
        let mut clock = libc::CLOCK_MONOTONIC;
        ioctl(
            file,
            request(1, b'E', 0xa0, size_of::<libc::c_int>()),
            &mut clock,
        )?;
        let axes = [
            abs(file, ABS_X)?,
            abs(file, ABS_Y)?,
            abs(file, ABS_PRESSURE)?,
        ];
        let limits = axes.each_ref().map(|axis| Axis::new(axis.min, axis.max));
        let [Some(x), Some(y), Some(p)] = limits else {
            return Err(io::Error::other("Ungültige evdev-Achsen."));
        };
        // The kernel reports units per mm. Model millimeters are slightly larger, see training scale.
        let size = |axis: &AbsInfo, span: f64, fallback: f64| {
            if axis.resolution > 0 {
                span / f64::from(axis.resolution) * (100. / COUNTS_PER_MODEL_MM)
            } else {
                fallback
            }
        };
        let size_mm = [
            size(&axes[0], x.span(), 311.),
            size(&axes[1], y.span(), 194.),
        ];
        let mut state = Self {
            axes: [x, y, p],
            size_mm,
            xyz: axes.map(|a| a.value),
            pen: false,
            eraser: false,
            down: false,
            barrel: false,
            secondary: false,
            dropped: false,
        };
        state.sync_keys(file)?;
        Ok(state)
    }
    fn sync_keys(&mut self, file: &File) -> io::Result<()> {
        let current = keys(file, 0x18)?;
        self.pen = bit(&current, BTN_TOOL_PEN);
        self.eraser = bit(&current, BTN_TOOL_RUBBER);
        self.down = bit(&current, BTN_TOUCH);
        self.barrel = bit(&current, BTN_STYLUS);
        self.secondary = bit(&current, BTN_STYLUS2);
        Ok(())
    }
    fn consume(
        &mut self,
        file: &File,
        event: InputEvent,
        received: Instant,
        now_ms: f64,
    ) -> io::Result<Option<Reading>> {
        let gap = match (event.kind, event.code) {
            (EV_SYN, SYN_DROPPED) => {
                self.dropped = true;
                return Ok(None);
            }
            (EV_SYN, SYN_REPORT) => {
                if self.dropped {
                    self.xyz = [
                        abs(file, ABS_X)?.value,
                        abs(file, ABS_Y)?.value,
                        abs(file, ABS_PRESSURE)?.value,
                    ];
                    self.sync_keys(file)?;
                }
                std::mem::take(&mut self.dropped)
            }
            _ if self.dropped => return Ok(None),
            (EV_ABS, ABS_X) => {
                self.xyz[0] = event.value;
                return Ok(None);
            }
            (EV_ABS, ABS_Y) => {
                self.xyz[1] = event.value;
                return Ok(None);
            }
            (EV_ABS, ABS_PRESSURE) => {
                self.xyz[2] = event.value;
                return Ok(None);
            }
            (EV_KEY, key) => {
                let value = event.value != 0;
                match key {
                    BTN_TOOL_PEN => self.pen = value,
                    BTN_TOOL_RUBBER => self.eraser = value,
                    BTN_TOUCH => self.down = value,
                    BTN_STYLUS => self.barrel = value,
                    BTN_STYLUS2 => self.secondary = value,
                    _ => {}
                }
                return Ok(None);
            }
            _ => return Ok(None),
        };
        let time_ms = event.stamp.tv_sec as f64 * 1000. + event.stamp.tv_usec as f64 * 0.001;
        let age = now_ms - time_ms;
        let captured = if (0. ..=60_000.).contains(&age) {
            received
                .checked_sub(Duration::from_secs_f64(age / 1000.))
                .unwrap_or(received)
        } else {
            received
        };
        Ok(Some(Reading {
            seq: 0,
            unit: [
                self.axes[0].unit(self.xyz[0]),
                self.axes[1].unit(self.xyz[1]),
            ],
            pressure: self.axes[2].unit(self.xyz[2]),
            near: self.pen || self.eraser || self.down,
            down: self.down,
            eraser: self.eraser,
            barrel: self.barrel,
            // The pen can also report the second button as a tool switch to the eraser.
            secondary: self.secondary || self.eraser,
            time_ms,
            received,
            captured,
            gap,
            tail: Trajectory::default(),
        }))
    }
}

enum Device {
    Evdev(Evdev),
    /// The second value: found automatically. The buttons then always run along, also in a window.
    Hidraw(WacomDecoder, bool),
}

fn open_node(path: &Path, hid: bool) -> io::Result<File> {
    let resolved = path.canonicalize()?;
    let prefix = if hid { "hidraw" } else { "event" };
    let parent = Path::new(if hid { "/dev" } else { "/dev/input" });
    let valid = resolved
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix(prefix))
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|v| v.is_ascii_digit()));
    if resolved.parent() != Some(parent)
        || !valid
        || !resolved.metadata()?.file_type().is_char_device()
    {
        return Err(io::Error::other(
            "Erwartet wird ein Stiftgerät unter /dev/input/eventN oder /dev/hidrawN.",
        ));
    }
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(resolved)
}

fn open_wacom(path: &Path) -> io::Result<File> {
    let file = open_node(path, true)?;
    #[repr(C)]
    struct HidInfo {
        bus: u32,
        vendor: i16,
        product: i16,
    }
    let mut info = HidInfo {
        bus: 0,
        vendor: 0,
        product: 0,
    };
    ioctl(&file, request(2, b'H', 3, size_of::<HidInfo>()), &mut info)?;
    if (info.vendor, info.product) != (0x056a, 0x4a00) {
        return Err(io::Error::other("kein WCOM4A00 (056a:4a00)"));
    }
    Ok(file)
}

pub(super) fn button_device() -> Result<Option<File>, String> {
    if let Some(setting) = std::env::var_os("KRITZEL_HIDRAW_BUTTONS") {
        if setting == "off" {
            return Ok(None);
        }
        return open_wacom(Path::new(&setting))
            .map(Some)
            .map_err(|error| format!("Wacom-Stifttasten: {error}"));
    }
    let Ok(nodes) = std::fs::read_dir("/sys/class/hidraw") else {
        return Ok(None);
    };
    let mut unavailable = None;
    for node in nodes.flatten() {
        let Ok(details) = std::fs::read_to_string(node.path().join("device/uevent")) else {
            continue;
        };
        let matches = details.lines().any(|line| {
            line.strip_prefix("HID_ID=")
                .is_some_and(|id| id.to_ascii_uppercase().ends_with(":0000056A:00004A00"))
        });
        if !matches {
            continue;
        }
        let path = Path::new("/dev").join(node.file_name());
        match open_wacom(&path) {
            Ok(file) => return Ok(Some(file)),
            Err(error) => {
                unavailable = Some(format!(
                    "Wacom-Stift: {} ist nicht lesbar ({error}). Tasten und kürzester Stiftweg brauchen die Regel \
                     kritzel-desktop/tools/70-kritzel-stift.rules.",
                    path.display()
                ))
            }
        }
    }
    unavailable.map_or(Ok(None), Err)
}

pub(super) fn start(producer: Producer, button_file: Option<File>) -> Result<ReaderThread, String> {
    #[cfg(feature = "ink-lab")]
    if let Some(path) = std::env::var_os("KRITZEL_INK_LAB_LOG") {
        return replay::start(producer, Path::new(&path));
    }
    if !cfg!(any(target_arch = "x86_64", target_arch = "aarch64")) {
        return Err("Direktleser benötigt Linux x86_64 oder aarch64.".into());
    }
    let hid = std::env::var_os("KRITZEL_HIDRAW_PEN");
    let mut producer = producer;
    let (file, device, label) = if let Some(file) = button_file {
        let axes = match configured_axes()? {
            Some(axes) => axes,
            None => wcom4a00_axes().ok_or("Ungültige WCOM4A00-Achsen.")?,
        };
        let decoder = WacomDecoder::new(axes);
        producer.set_size_mm(decoder.size_mm());
        (
            file,
            Device::Hidraw(decoder, true),
            "Linux hidraw · WCOM4A00",
        )
    } else if let Some(path) = hid {
        let file = open_wacom(Path::new(&path)).map_err(|e| format!("hidraw: {e}"))?;
        let axes = match configured_axes()? {
            Some(axes) => axes,
            None => wcom4a00_axes().ok_or("Für hidraw zuerst KRITZEL_HID_AXES setzen.")?,
        };
        let decoder = WacomDecoder::new(axes);
        producer.set_size_mm(decoder.size_mm());
        (
            file,
            Device::Hidraw(decoder, false),
            "Linux hidraw · WCOM4A00",
        )
    } else {
        let path = std::env::var_os("KRITZEL_EVDEV_PEN").ok_or("Kein evdev-Gerät gewählt.")?;
        let file = open_node(Path::new(&path), false).map_err(|e| format!("evdev: {e}"))?;
        let evdev = Evdev::open(&file).map_err(|e| format!("evdev: {e}"))?;
        producer.set_size_mm(evdev.size_mm);
        (file, Device::Evdev(evdev), "Linux evdev · direkter Stift")
    };
    let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    if fd < 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    let wake = Arc::new(unsafe { OwnedFd::from_raw_fd(fd) });
    let thread_fd = wake.clone();
    let thread = std::thread::Builder::new()
        .name("kritzel-raw-pen".into())
        .spawn(move || {
            crate::native_latency::boost_reader();
            if let Err(error) = run(file, device, &mut producer, &thread_fd) {
                producer.failed(format!("Direktleser: {error}"));
            }
        })
        .map_err(|e| e.to_string())?;
    Ok((
        thread,
        Box::new(move || {
            let value = 1u64;
            unsafe {
                libc::write(
                    wake.as_raw_fd(),
                    std::ptr::from_ref(&value).cast(),
                    size_of::<u64>(),
                );
            }
        }),
        label,
    ))
}

#[cfg(feature = "ink-lab")]
pub(super) fn replay_requested() -> bool {
    std::env::var_os("KRITZEL_INK_LAB_LOG").is_some()
}

#[cfg(feature = "ink-lab")]
#[path = "pen_replay_linux.rs"]
mod replay;

/// Axis limits of the known device, identical to the HID descriptor on Windows.
fn wcom4a00_axes() -> Option<[Axis; 3]> {
    Some([
        Axis::new(0, 30160)?,
        Axis::new(0, 18850)?,
        Axis::new(0, 4095)?,
    ])
}

fn run(
    mut file: File,
    mut device: Device,
    producer: &mut Producer,
    wake: &OwnedFd,
) -> io::Result<()> {
    // The tip on the cursor plane is created right here, when the report arrives.
    let mut tip = crate::cursor_tip_linux::Tip::new(producer.size_mm());
    let mut fds = [
        libc::pollfd {
            fd: file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: wake.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    let mut bytes = [0u8; size_of::<InputEvent>() * 128];
    let mut batch = Vec::with_capacity(128);
    while !producer.stop.load(Ordering::Acquire) {
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if fds[1].revents != 0 {
            break;
        }
        if fds[0].revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
            return Err(io::Error::other("Stiftgerät getrennt."));
        }
        let size = match file.read(&mut bytes) {
            Ok(0) => return Err(io::Error::other("Stiftgerät geschlossen.")),
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(e) => return Err(e),
        };
        let received = Instant::now();
        batch.clear();
        match &mut device {
            Device::Hidraw(decoder, buttons) => {
                if crate::pen_log::enabled() {
                    crate::pen_log::raw(crate::native_latency::monotonic_ms(), &bytes[..size]);
                }
                if *buttons && let Some(report) = WacomReport::decode(&bytes[..size]) {
                    producer.wacom_buttons(report.near(), report.barrel_buttons());
                }
                batch.extend(decoder.decode(&bytes[..size], received));
            }
            Device::Evdev(decoder) => {
                let mut now: libc::timespec = unsafe { std::mem::zeroed() };
                if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) } != 0 {
                    return Err(io::Error::last_os_error());
                }
                let now_ms = now.tv_sec as f64 * 1000. + now.tv_nsec as f64 * 0.000001;
                let (chunks, rest) = bytes[..size].as_chunks::<{ size_of::<InputEvent>() }>();
                if !rest.is_empty() {
                    return Err(io::Error::other("Unvollständiges evdev-Ereignis."));
                }
                for chunk in chunks {
                    let event = unsafe { chunk.as_ptr().cast::<InputEvent>().read_unaligned() };
                    batch.extend(decoder.consume(&file, event, received, now_ms)?);
                }
            }
        }
        producer.publish(&mut batch);
        tip.update(&batch);
    }
    Ok(())
}
