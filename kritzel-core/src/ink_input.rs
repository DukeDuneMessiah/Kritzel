//! Platform-neutral rules at the boundary between input and the drawing core.
//! No platform clock, no thread and no additional temporal smoothing.

/// Unwraps a 32-bit millisecond clock (Wayland/Windows) across its overflow.
/// Packets delivered backwards do not change the last valid state.
#[derive(Default, Debug)]
pub struct MillisecondClock {
    last: Option<u32>,
    elapsed: u64,
}

impl MillisecondClock {
    pub fn observe(&mut self, tick: u32) -> Option<f64> {
        if let Some(last) = self.last {
            let delta = tick.wrapping_sub(last);
            if delta > i32::MAX as u32 {
                return None;
            }
            self.elapsed += u64::from(delta);
        } else {
            self.elapsed = u64::from(tick);
        }
        self.last = Some(tick);
        Some(self.elapsed as f64)
    }
}

/// Uses fine intervals only as long as they match the independent coarse
/// clock. Absolute offsets between the two clocks do not matter.
#[derive(Default)]
pub struct IntervalClock {
    last: Option<(Option<f64>, Option<f64>)>,
    elapsed_ms: f64,
}

impl IntervalClock {
    pub fn observe(&mut self, fine: Option<f64>, coarse: Option<f64>) -> Option<f64> {
        let (old_fine, old_coarse) = match self.last.replace((fine, coarse)) {
            Some(old) => old,
            None => return (fine.is_some() || coarse.is_some()).then_some(0.),
        };
        let delta = |now: Option<f64>, old: Option<f64>| {
            now.zip(old)
                .map(|(n, o)| n - o)
                .filter(|v| v.is_finite() && *v >= 0.)
        };
        let tick = delta(coarse, old_coarse);
        let step = delta(fine, old_fine)
            .filter(|v| *v > 0. && tick.is_none_or(|t| (*v - t).abs() <= 20.))
            .or(tick)?;
        self.elapsed_ms += step;
        Some(self.elapsed_ms)
    }
}

/// Maps a device's time onto the host clock. Reports arrive irregularly, sometimes bundled. The smallest gap
/// between arrival and device time stands for the shortest transport path. That way we still know when a delayed
/// report was really sampled. The minimum may rise slowly so clock drift does not pin it.
#[derive(Default, Clone, Copy, Debug)]
pub struct ClockSync {
    offset: Option<f64>,
    last_device: f64,
}

impl ClockSync {
    const DRIFT_PER_MS: f64 = 0.000_5;

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Estimated sampling time on the host clock, never later than the arrival.
    pub fn observe(&mut self, device_ms: f64, arrival_ms: f64) -> f64 {
        if !device_ms.is_finite() || !arrival_ms.is_finite() {
            return arrival_ms;
        }
        let measured = arrival_ms - device_ms;
        let elapsed = (device_ms - self.last_device).max(0.);
        self.last_device = device_ms;
        let offset = self.offset.map_or(measured, |old| {
            measured.min(old + elapsed * Self::DRIFT_PER_MS)
        });
        self.offset = Some(offset);
        device_ms + offset
    }
}

/// No invented sample period for duplicate/backward real timestamps.
/// The historical 7.5 ms fallback applies only to sources without timestamps.
pub fn prediction_delta_ms(now: Option<f64>, previous: Option<f64>) -> Option<f64> {
    match (now, previous) {
        (None, None) => Some(7.5),
        (Some(now), Some(previous)) => {
            let delta = now - previous;
            (delta.is_finite() && delta > 0. && delta <= 125.).then_some(delta)
        }
        _ => None,
    }
}

/// Bounded, reusable handover buffer. Synchronization belongs to the host.
/// On overflow the whole incomplete section is discarded. The receiver
/// must abort the current contact: never connect points across a gap.
pub struct InputBuffer<T> {
    values: Vec<T>,
    capacity: usize,
    overflowed: bool,
}

impl<T> InputBuffer<T> {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0);
        Self {
            values: Vec::with_capacity(capacity),
            capacity,
            overflowed: false,
        }
    }

    /// `false` means: the contact must rest until the next valid down boundary.
    pub fn push(&mut self, value: T) -> bool {
        if self.overflowed {
            return false;
        }
        if self.values.len() == self.capacity {
            self.values.clear();
            self.overflowed = true;
            return false;
        }
        self.values.push(value);
        true
    }

    /// Swaps memory instead of copying points under a host lock.
    /// `output` is replaced; `true` reports an aborted section.
    pub fn take_into(&mut self, output: &mut Vec<T>) -> bool {
        output.clear();
        if output.capacity() < self.capacity {
            output.reserve(self.capacity);
        }
        std::mem::swap(output, &mut self.values);
        std::mem::take(&mut self.overflowed)
    }

    pub fn discard(&mut self) {
        self.values.clear();
        self.overflowed = false;
    }
}

#[cfg(test)]
mod clock_sync_tests {
    use super::ClockSync;

    #[test]
    fn late_reports_keep_their_scan_time() {
        let mut sync = ClockSync::default();
        assert_eq!(sync.observe(0., 103.), 103.);
        // The next report arrives faster: 7.5 ms of device time after only 5 ms.
        assert_eq!(sync.observe(7.5, 108.), 108.);
        // A 15 ms arrival gap belongs to the transport only. The sampling stays on the grid.
        let scan = sync.observe(15., 123.);
        assert!((scan - 115.5).abs() < 0.01, "{scan}");
    }

    #[test]
    fn invalid_times_fall_back_to_the_arrival_and_drift_is_followed() {
        let mut sync = ClockSync::default();
        assert_eq!(sync.observe(f64::NAN, 5.), 5.);
        sync.observe(0., 100.);
        let mut scan = 0.;
        for i in 1..=20_000 {
            let device = f64::from(i) * 7.5;
            scan = sync.observe(device, device + 112.);
        }
        assert!((scan - (150_000. + 112.)).abs() < 0.1, "{scan}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fine_clock_offset_is_irrelevant_but_jump_uses_tick_delta() {
        let mut c = IntervalClock::default();
        assert_eq!(c.observe(Some(10_000.), Some(100.)), Some(0.));
        assert_eq!(c.observe(Some(10_007.5), Some(100.)), Some(7.5));
        assert_eq!(c.observe(Some(11_000.), Some(116.)), Some(23.5));
        assert_eq!(c.observe(Some(10_023.5), Some(116.)), Some(23.5));
    }

    #[test]
    fn clock_wraps_without_a_fifty_day_prediction_jump() {
        let mut clock = MillisecondClock::default();
        let start = clock.observe(u32::MAX - 4).unwrap();
        assert_eq!(clock.observe(3), Some(start + 8.));
        assert_eq!(clock.observe(2), None);
        assert_eq!(clock.observe(4), Some(start + 9.));
        assert_eq!(clock.observe(4), Some(start + 9.));
    }

    #[test]
    fn invalid_or_missing_device_times_do_not_fabricate_velocity() {
        assert_eq!(prediction_delta_ms(Some(12.5), Some(5.)), Some(7.5));
        assert_eq!(prediction_delta_ms(None, None), Some(7.5));
        for pair in [
            (Some(5.), Some(5.)),
            (Some(4.), Some(5.)),
            (Some(200.), Some(5.)),
            (Some(f64::NAN), Some(5.)),
            (Some(5.), None),
            (None, Some(5.)),
        ] {
            assert_eq!(prediction_delta_ms(pair.0, pair.1), None);
        }
    }

    #[test]
    fn overflow_is_a_discontinuity_not_a_line_through_missing_points() {
        let mut buffer = InputBuffer::new(2);
        let mut output = Vec::with_capacity(2);
        assert!(buffer.push(1));
        assert!(buffer.push(2));
        assert!(!buffer.push(3));
        assert!(!buffer.push(4));
        assert!(buffer.take_into(&mut output));
        assert!(output.is_empty());
        assert!(buffer.push(5));
        assert!(!buffer.take_into(&mut output));
        assert_eq!(output, [5]);
    }

    #[test]
    fn producer_retains_every_sample_while_consumer_is_busy() {
        use std::sync::{Arc, Mutex};
        let buffer = Arc::new(Mutex::new(InputBuffer::new(4096)));
        let producer = buffer.clone();
        std::thread::spawn(move || {
            for i in 0..1000 {
                assert!(producer.lock().unwrap().push(i));
            }
        })
        .join()
        .unwrap();
        let mut output = Vec::with_capacity(4096);
        assert!(!buffer.lock().unwrap().take_into(&mut output));
        assert_eq!(output, (0..1000).collect::<Vec<_>>());
    }
}
