//! Coordinates, scan time and contact limits for native direct readers.

#[derive(Clone, Copy, Debug)]
pub struct Axis {
    min: i32,
    span: f64,
}

impl Axis {
    pub fn new(min: i32, max: i32) -> Option<Self> {
        (max > min).then_some(Self {
            min,
            span: f64::from(max) - f64::from(min),
        })
    }

    pub fn span(self) -> f64 {
        self.span
    }

    pub fn unit(self, value: i32) -> f32 {
        ((f64::from(value) - f64::from(self.min)) / self.span).clamp(0., 1.) as f32
    }
}

/// Affine mapping from the normalized digitizer to the normalized full screen.
/// x' = ax + by + c, y' = dx + ey + f.
#[derive(Clone, Copy, Debug)]
pub struct Calibration([f32; 6]);

impl Default for Calibration {
    fn default() -> Self {
        Self([1., 0., 0., 0., 1., 0.])
    }
}

impl Calibration {
    pub fn new(values: [f32; 6]) -> Option<Self> {
        let [a, b, _, d, e, _] = values;
        (values.iter().all(|v| v.is_finite() && v.abs() <= 4.) && (a * e - b * d).abs() >= 0.01)
            .then_some(Self(values))
    }

    pub fn map(self, [x, y]: [f32; 2]) -> Option<[f32; 2]> {
        let [a, b, c, d, e, f] = self.0;
        let out = [a * x + b * y + c, d * x + e * y + f];
        out.iter().all(|v| (0. ..=1.).contains(v)).then_some(out)
    }
}

/// WCOM4A00, report ID 20. Only use after the VID/PID check in the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WacomReport {
    pub x: u16,
    pub y: u16,
    pub pressure: u16,
    pub scan: u16,
    pub flags: u8,
}

impl WacomReport {
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 22 || bytes[0] != 20 {
            return None;
        }
        let get = |i| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        Some(Self {
            x: get(2),
            y: get(4),
            pressure: get(6),
            scan: get(20),
            flags: bytes[1],
        })
    }
    /// Contact with the tip (bit 0) or the eraser switch (bit 2). In the eraser state the tip bit stays off.
    pub fn down(self) -> bool {
        self.flags & 0x05 != 0
    }
    pub fn near(self) -> bool {
        self.flags & 0x20 != 0 || self.down()
    }
    /// Eraser tool: bit 3 while hovering, bit 2 in contact.
    pub fn eraser(self) -> bool {
        self.flags & 0x0c != 0
    }
    pub fn barrel(self) -> bool {
        self.flags & 2 != 0
    }
    /// Second button. The descriptor names usage 0x5A (bit 4). The pen of this device instead reports it as a tool
    /// change in all recorded reports: 0x20 → 0x00 → 0x28, 0x24 in contact.
    pub fn second_switch(self) -> bool {
        self.flags & 0x1c != 0
    }

    pub fn barrel_buttons(self) -> [bool; 2] {
        if self.near() {
            [self.barrel(), self.second_switch()]
        } else {
            [false; 2]
        }
    }
}

/// 100 µs per hardware tick, 16 bits. Longer gaps start a new
/// time sequence. The receive time stays a separate host measurement.
#[derive(Default)]
pub struct ScanClock {
    last: Option<(u16, f64)>,
    ticks: u64,
}

impl ScanClock {
    pub fn observe(&mut self, tick: u16, arrival_ms: f64) -> Option<f64> {
        let previous = self.last.replace((tick, arrival_ms));
        if let Some((old, arrival)) = previous {
            let delta = tick.wrapping_sub(old);
            if delta <= 1250 && arrival_ms - arrival < 125. {
                self.ticks += u64::from(delta);
                return Some(self.ticks as f64 * 0.1);
            }
            self.ticks = 0;
            return None;
        }
        Some(self.ticks as f64 * 0.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Down,
    Move,
    Up,
    Cancel,
}

/// After losing focus/the device, only draw again once a lifted pen
/// has been seen. A pen that is already pressed down must not start a new stroke.
#[derive(Default)]
pub struct Contact {
    ready: bool,
    down: bool,
}

impl Contact {
    pub fn observe(&mut self, down: bool) -> Option<Edge> {
        if !self.ready {
            self.ready = !down;
            return None;
        }
        match (std::mem::replace(&mut self.down, down), down) {
            (false, true) => Some(Edge::Down),
            (true, true) => Some(Edge::Move),
            (true, false) => Some(Edge::Up),
            (false, false) => None,
        }
    }

    pub fn cancel(&mut self) -> Option<Edge> {
        self.ready = false;
        std::mem::take(&mut self.down).then_some(Edge::Cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_barrel_states_distinguish_both_buttons_and_ignore_out_of_range_flags() {
        let mut report = [0; 22];
        report[0] = 20;
        for (flags, expected) in [
            (0x20, [false, false]),
            (0x22, [true, false]),
            (0x30, [false, true]),
            (0x32, [true, true]),
            (0x12, [false, false]),
            // This is how the recorded pen reports the second button: hovering and in contact.
            (0x28, [false, true]),
            (0x24, [false, true]),
            (0x08, [false, false]),
        ] {
            report[1] = flags;
            assert_eq!(
                WacomReport::decode(&report).unwrap().barrel_buttons(),
                expected,
                "{flags:#x}"
            );
        }
    }

    #[test]
    fn second_switch_contact_counts_as_a_down_eraser_without_the_tip_bit() {
        let mut report = [0; 22];
        report[0] = 20;
        report[1] = 0x24;
        let contact = WacomReport::decode(&report).unwrap();
        assert!(contact.down() && contact.eraser() && contact.near());
        report[1] = 0x28;
        let hover = WacomReport::decode(&report).unwrap();
        assert!(!hover.down() && hover.eraser() && hover.near());
    }

    #[test]
    fn scan_wrap_preserves_the_real_interval_and_pause_breaks_it() {
        let mut clock = ScanClock::default();
        assert_eq!(clock.observe(65500, 100.), Some(0.));
        assert_eq!(clock.observe(39, 106.), Some(7.5));
        assert_eq!(clock.observe(50, 500.), None);
    }

    #[test]
    fn contact_cannot_resume_while_pen_is_already_down() {
        let mut c = Contact::default();
        assert_eq!(c.observe(true), None);
        c.observe(false);
        assert_eq!(c.observe(true), Some(Edge::Down));
        assert_eq!(c.cancel(), Some(Edge::Cancel));
        assert_eq!(c.observe(true), None);
        c.observe(false);
        assert_eq!(c.observe(true), Some(Edge::Down));
        assert_eq!(c.observe(false), Some(Edge::Up));
    }

    #[test]
    fn real_report_decodes_position_pressure_and_scan_separately() {
        let bytes = [
            0x14, 0x21, 0xa0, 0x0e, 0xc3, 0x21, 0x79, 0x0e, 0x11, 0, 0x34, 0x25, 0x66, 0x80, 3,
            0x80, 0, 0, 0, 0, 0x82, 0x92,
        ];
        let r = WacomReport::decode(&bytes).unwrap();
        assert_eq!((r.x, r.y, r.pressure, r.scan), (3744, 8643, 3705, 37506));
        assert!(r.down() && r.near());
        assert!(WacomReport::decode(&bytes[..21]).is_none());
    }
}
