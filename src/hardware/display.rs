use std::mem::size_of;
use windows::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsW, EnumDisplaySettingsW, CDS_TEST, CDS_UPDATEREGISTRY, DEVMODEW,
    DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH,
    ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE,
};

const DM_INTERLACED: u32 = 0x02;

fn new_devmode() -> DEVMODEW {
    DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    }
}

fn is_same_geometry(a: &DEVMODEW, b: &DEVMODEW) -> bool {
    let flags = unsafe { a.Anonymous2.dmDisplayFlags };
    a.dmPelsWidth == b.dmPelsWidth
        && a.dmPelsHeight == b.dmPelsHeight
        && a.dmBitsPerPel == b.dmBitsPerPel
        && (flags & DM_INTERLACED) == 0
}

pub fn get_current_refresh_rate() -> u32 {
    let mut dm = new_devmode();
    let ok = unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool();
    if ok && dm.dmDisplayFrequency > 0 {
        dm.dmDisplayFrequency
    } else {
        60
    }
}

pub fn get_max_refresh_rate() -> u32 {
    let mut cur = new_devmode();
    if !unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut cur) }.as_bool() {
        return 60;
    }

    let mut max_hz = cur.dmDisplayFrequency.max(60);
    let mut mode_num = 0u32;
    loop {
        let mut dm = new_devmode();
        if !unsafe { EnumDisplaySettingsW(None, ENUM_DISPLAY_SETTINGS_MODE(mode_num), &mut dm) }
            .as_bool()
        {
            break;
        }
        if is_same_geometry(&dm, &cur) && dm.dmDisplayFrequency > max_hz {
            max_hz = dm.dmDisplayFrequency;
        }
        mode_num += 1;
    }
    max_hz
}

pub fn set_refresh_rate(hz: u32) -> bool {
    if hz == 0 {
        return false;
    }

    let mut cur = new_devmode();
    if !unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut cur) }.as_bool() {
        return false;
    }
    if cur.dmDisplayFrequency == hz {
        return true;
    }

    let mut matched = None;
    let mut mode_num = 0u32;
    loop {
        let mut dm = new_devmode();
        if !unsafe { EnumDisplaySettingsW(None, ENUM_DISPLAY_SETTINGS_MODE(mode_num), &mut dm) }
            .as_bool()
        {
            break;
        }
        if is_same_geometry(&dm, &cur) && dm.dmDisplayFrequency == hz {
            matched = Some(dm);
            break;
        }
        mode_num += 1;
    }

    let Some(mut target) = matched else {
        return false;
    };
    target.dmSize = size_of::<DEVMODEW>() as u16;
    target.dmFields = DM_BITSPERPEL | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;

    let test_res = unsafe { ChangeDisplaySettingsW(Some(&target), CDS_TEST) };
    if test_res != DISP_CHANGE_SUCCESSFUL {
        return false;
    }
    unsafe { ChangeDisplaySettingsW(Some(&target), CDS_UPDATEREGISTRY) == DISP_CHANGE_SUCCESSFUL }
}
