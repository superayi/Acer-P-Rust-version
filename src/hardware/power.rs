use std::sync::OnceLock;

use windows::core::{s, w, GUID};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

const OVERLAY_EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const OVERLAY_BALANCED: GUID = GUID::from_u128(0x00000000_0000_0000_0000_000000000000);
const OVERLAY_PERFORMANCE: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

type PowerSetActiveOverlaySchemeFn = unsafe extern "system" fn(*const GUID) -> u32;

fn overlay_scheme_fn() -> Option<PowerSetActiveOverlaySchemeFn> {
    static FN_PTR: OnceLock<Option<PowerSetActiveOverlaySchemeFn>> = OnceLock::new();
    *FN_PTR.get_or_init(|| unsafe {
        let module = LoadLibraryW(w!("powrprof.dll")).ok()?;
        let proc_addr = GetProcAddress(module, s!("PowerSetActiveOverlayScheme"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            PowerSetActiveOverlaySchemeFn,
        >(proc_addr))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerLineStatus {
    Offline,
    Online,
    Unknown,
}

pub fn get_power_line_status() -> PowerLineStatus {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return PowerLineStatus::Unknown;
    }
    match status.ACLineStatus {
        0 => PowerLineStatus::Offline,
        1 => PowerLineStatus::Online,
        _ => PowerLineStatus::Unknown,
    }
}

pub fn sync_windows_power_mode(acer_mode: u8) {
    let overlay = match acer_mode {
        0x00 | 0x06 => OVERLAY_EFFICIENCY,
        0x04 | 0x05 => OVERLAY_PERFORMANCE,
        _ => OVERLAY_BALANCED,
    };
    if let Some(func) = overlay_scheme_fn() {
        unsafe {
            let _ = func(&overlay);
        }
    }
}

#[derive(Debug, Default)]
pub struct PowerLineDebouncer {
    pub current: Option<bool>,
    pending: Option<bool>,
    ticks: u8,
}

impl PowerLineDebouncer {
    pub fn reset(&mut self) {
        self.current = None;
        self.pending = None;
        self.ticks = 0;
    }

    pub fn update(&mut self, line: PowerLineStatus) -> Option<bool> {
        if line == PowerLineStatus::Unknown {
            self.pending = None;
            self.ticks = 0;
            return self.current;
        }

        let plugged_in = line == PowerLineStatus::Online;
        if self.pending != Some(plugged_in) {
            self.pending = Some(plugged_in);
            self.ticks = 1;
        } else if self.ticks < 2 {
            self.ticks += 1;
        }

        if self.ticks >= 2 {
            self.current = Some(plugged_in);
        }
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounces_power_line_transitions() {
        let mut d = PowerLineDebouncer {
            current: Some(false),
            ..Default::default()
        };

        assert_eq!(d.update(PowerLineStatus::Online), Some(false));
        assert_eq!(d.update(PowerLineStatus::Offline), Some(false));
        assert_eq!(d.update(PowerLineStatus::Online), Some(false));
        assert_eq!(d.update(PowerLineStatus::Online), Some(true));
        assert_eq!(d.update(PowerLineStatus::Unknown), Some(true));

        let mut fresh = PowerLineDebouncer::default();
        assert_eq!(fresh.update(PowerLineStatus::Offline), None);
        assert_eq!(fresh.update(PowerLineStatus::Offline), Some(false));
    }
}
