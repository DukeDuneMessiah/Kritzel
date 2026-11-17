//! The Windows pointer knows only one side button. This query reads the
//! optional Secondary Barrel Switch from the pen collection's descriptor.
use std::ptr::null_mut;
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::*,
    Foundation::HANDLE,
    UI::Input::{GetRawInputDeviceInfoW, RIDI_PREPARSEDDATA},
};

const DIGITIZER: u16 = 0x0d;
const SECONDARY_BARREL: u16 = 0x5a;

pub(super) fn preparsed_data(handle: HANDLE) -> Option<Vec<usize>> {
    let mut size = 0;
    if unsafe { GetRawInputDeviceInfoW(handle, RIDI_PREPARSEDDATA, null_mut(), &mut size) }
        == u32::MAX
        || !(1..=65536).contains(&size)
    {
        return None;
    }
    let mut data = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
    let result = unsafe {
        GetRawInputDeviceInfoW(
            handle,
            RIDI_PREPARSEDDATA,
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (result != u32::MAX).then_some(data)
}

pub(super) struct SecondaryButton {
    preparsed: Vec<usize>,
    report_ids: Vec<u8>,
    usages: Vec<USAGE_AND_PAGE>,
    pub down: bool,
    wait_release: bool,
}

impl SecondaryButton {
    pub fn new(handle: HANDLE) -> Option<Self> {
        let preparsed = preparsed_data(handle)?;
        let prep = preparsed.as_ptr() as isize;
        let mut caps = HIDP_CAPS::default();
        if unsafe { HidP_GetCaps(prep, &mut caps) } < 0
            || (caps.UsagePage, caps.Usage) != (DIGITIZER, 2)
            || !(1..=1024).contains(&caps.NumberInputButtonCaps)
        {
            return None;
        }
        let mut count = caps.NumberInputButtonCaps;
        let mut buttons = vec![HIDP_BUTTON_CAPS::default(); count as usize];
        if unsafe { HidP_GetButtonCaps(HidP_Input, buttons.as_mut_ptr(), &mut count, prep) } < 0 {
            return None;
        }
        let mut report_ids: Vec<_> = buttons
            .iter()
            .take(count as usize)
            .filter(|cap| {
                cap.UsagePage == DIGITIZER
                    && unsafe {
                        if cap.IsRange {
                            let range = cap.Anonymous.Range;
                            (range.UsageMin..=range.UsageMax).contains(&SECONDARY_BARREL)
                        } else {
                            cap.Anonymous.NotRange.Usage == SECONDARY_BARREL
                        }
                    }
            })
            .map(|cap| cap.ReportID)
            .collect();
        report_ids.sort_unstable();
        report_ids.dedup();
        if report_ids.is_empty() {
            return None;
        }
        let max = unsafe { HidP_MaxUsageListLength(HidP_Input, 0, prep) };
        if !(1..=1024).contains(&max) {
            return None;
        }
        Some(Self {
            preparsed,
            report_ids,
            usages: vec![USAGE_AND_PAGE::default(); max as usize],
            down: false,
            wait_release: false,
        })
    }

    pub fn observe(&mut self, report: &[u8]) -> bool {
        if !report
            .first()
            .is_some_and(|id| self.report_ids.contains(id))
        {
            return false;
        }
        let mut count = self.usages.len() as u32;
        let status = unsafe {
            HidP_GetUsagesEx(
                HidP_Input,
                0,
                self.usages.as_mut_ptr(),
                &mut count,
                self.preparsed.as_ptr() as isize,
                report.as_ptr(),
                report.len() as u32,
            )
        };
        if status < 0 {
            return false;
        }
        let down = self
            .usages
            .iter()
            .take(count as usize)
            .any(|item| (item.UsagePage, item.Usage) == (DIGITIZER, SECONDARY_BARREL));
        if self.wait_release {
            self.wait_release = down;
            return false;
        }
        std::mem::replace(&mut self.down, down) != down
    }

    pub fn reset_after_focus_loss(&mut self) {
        self.wait_release |= std::mem::take(&mut self.down);
    }
}
