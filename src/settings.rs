use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_BINARY, REG_DWORD, REG_OPTION_NON_VOLATILE,
    REG_SZ, REG_VALUE_TYPE,
};

use crate::hardware::fan_curve::{self, CurvePoint};

const REG_SUBKEY: PCWSTR = w!(r"SOFTWARE\PredatorControl");

#[derive(Debug, Clone)]
pub struct SavedSettings {
    pub power: u8,
    pub fan: u8,
    pub rgb_mode: u8,
    pub brightness: u8,
    pub rgb_speed: u8,
    pub rgb_r: u8,
    pub rgb_g: u8,
    pub rgb_b: u8,
    pub custom_colors: [[u8; 3]; 16],
    pub backlight_timeout: Option<bool>,
    pub battery_limit: bool,
    pub auto_power_ac: usize,
    pub auto_power_battery: usize,
    pub auto_fan_ac: usize,
    pub auto_fan_battery: usize,
    pub fan_speed_cpu: u8,
    pub fan_speed_gpu: u8,
    pub fan_curve_enabled: bool,
    pub cpu_curve: Vec<CurvePoint>,
    pub gpu_curve: Vec<CurvePoint>,
}

impl Default for SavedSettings {
    fn default() -> Self {
        Self {
            power: 0x01,
            fan: 0x01,
            rgb_mode: 3,
            brightness: 100,
            rgb_speed: 50,
            rgb_r: 0,
            rgb_g: 150,
            rgb_b: 255,
            custom_colors: [[255, 255, 255]; 16],
            backlight_timeout: None,
            battery_limit: false,
            auto_power_ac: 0,
            auto_power_battery: 0,
            auto_fan_ac: 0,
            auto_fan_battery: 0,
            fan_speed_cpu: 50,
            fan_speed_gpu: 50,
            fan_curve_enabled: false,
            cpu_curve: fan_curve::default_curve(),
            gpu_curve: fan_curve::default_curve(),
        }
    }
}

pub fn load_all() -> SavedSettings {
    let mut s = SavedSettings {
        power: get_int("Power", 0x01, 0x00, 0xFF) as u8,
        fan: get_int("Fan", 0x01, 0x00, 0xFF) as u8,
        rgb_mode: get_int("RGB_Mode", 3, 0, 7) as u8,
        brightness: get_int("Brightness", 100, 0, 100) as u8,
        rgb_speed: get_int("RGB_Speed", 50, 1, 100) as u8,
        rgb_r: get_int("RGB_R", 0, 0, 255) as u8,
        rgb_g: get_int("RGB_G", 150, 0, 255) as u8,
        rgb_b: get_int("RGB_B", 255, 0, 255) as u8,
        ..Default::default()
    };
    if let Some(colors) = load_custom_colors() {
        s.custom_colors = colors;
    }
    if has_value("RGB_BacklightTimeout") {
        s.backlight_timeout = Some(get_int("RGB_BacklightTimeout", 0, 0, 1) == 1);
    }
    s.battery_limit = get_int("BatteryLimit", 0, 0, 1) == 1;
    s.auto_power_ac = get_int("AutoPowerAC", 0, 0, 4) as usize;
    s.auto_power_battery = get_int("AutoPowerBattery", 0, 0, 3) as usize;
    s.auto_fan_ac = get_int("AutoFanAC", 0, 0, 3) as usize;
    s.auto_fan_battery = get_int("AutoFanBattery", 0, 0, 3) as usize;
    s.fan_speed_cpu = get_int("FanSpeedCpu", 50, 10, 100) as u8;
    s.fan_speed_gpu = get_int("FanSpeedGpu", 50, 10, 100) as u8;
    s.fan_curve_enabled = get_int("FanCurveEnabled", 0, 0, 1) == 1;
    if let Some(c) = load_curve("CpuCurve") {
        s.cpu_curve = c;
    }
    if let Some(c) = load_curve("GpuCurve") {
        s.gpu_curve = c;
    }
    s
}

fn open_read() -> Option<HKEY> {
    let mut hkey = HKEY::default();
    let res = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, REG_SUBKEY, 0, KEY_READ, &mut hkey) };
    res.is_ok().then_some(hkey)
}

fn open_write() -> Option<HKEY> {
    let mut hkey = HKEY::default();
    let res = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            REG_SUBKEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    res.is_ok().then_some(hkey)
}

pub fn has_value(name: &str) -> bool {
    let Some(hkey) = open_read() else {
        return false;
    };
    let wname = HSTRING::from(name);
    let mut size = 0u32;
    let res = unsafe { RegQueryValueExW(hkey, &wname, None, None, None, Some(&mut size)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res.is_ok()
}

pub fn get_int(name: &str, fallback: i32, min: i32, max: i32) -> i32 {
    let Some(hkey) = open_read() else {
        return fallback.clamp(min, max);
    };
    let wname = HSTRING::from(name);
    let mut val_type = REG_VALUE_TYPE::default();
    let mut dword = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            &wname,
            None,
            Some(&mut val_type),
            Some((&mut dword as *mut u32).cast::<u8>()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }

    if res.is_ok() && val_type == REG_DWORD {
        (dword as i32).clamp(min, max)
    } else if let Some(s) = get_string(name)
        && let Ok(parsed) = s.trim().parse::<i32>()
    {
        parsed.clamp(min, max)
    } else {
        fallback.clamp(min, max)
    }
}

pub fn set_int(name: &str, value: i32) {
    let Some(hkey) = open_write() else {
        return;
    };
    let wname = HSTRING::from(name);
    let bytes = (value as u32).to_le_bytes();
    unsafe {
        let _ = RegSetValueExW(hkey, &wname, 0, REG_DWORD, Some(&bytes));
        let _ = RegCloseKey(hkey);
    }
}

pub fn get_string(name: &str) -> Option<String> {
    let hkey = open_read()?;
    let wname = HSTRING::from(name);
    let mut val_type = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let q1 = unsafe { RegQueryValueExW(hkey, &wname, None, Some(&mut val_type), None, Some(&mut size)) };
    if q1.is_err() || val_type != REG_SZ || size < 2 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf = vec![0u8; size as usize];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            &wname,
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q2.is_err() {
        return None;
    }

    let (chunks, _) = buf.as_chunks::<2>();
    let u16s: Vec<u16> = chunks
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&c| c != 0)
        .collect();
    String::from_utf16(&u16s).ok()
}

pub fn set_string(name: &str, value: &str) {
    let Some(hkey) = open_write() else {
        return;
    };
    let wname = HSTRING::from(name);
    let mut u16s: Vec<u16> = value.encode_utf16().collect();
    u16s.push(0);
    let bytes: Vec<u8> = u16s.into_iter().flat_map(|u| u.to_le_bytes()).collect();
    unsafe {
        let _ = RegSetValueExW(hkey, &wname, 0, REG_SZ, Some(&bytes));
        let _ = RegCloseKey(hkey);
    }
}

pub fn encode_custom_colors(colors: &[[u8; 3]; 16]) -> [u8; 64] {
    let mut out = [0u8; 64];
    for (idx, &[r, g, b]) in colors.iter().enumerate() {
        // Win32 COLORREF is 0x00BBGGRR (matches WinForms ColorDialog.CustomColors)
        let colorref: u32 = (r as u32) | ((g as u32) << 8) | ((b as u32) << 16);
        out[idx * 4..idx * 4 + 4].copy_from_slice(&colorref.to_le_bytes());
    }
    out
}

pub fn decode_custom_colors(data: &[u8]) -> Option<[[u8; 3]; 16]> {
    if data.len() != 64 {
        return None;
    }
    let mut out = [[255u8; 3]; 16];
    for idx in 0..16 {
        let colorref = u32::from_le_bytes([
            data[idx * 4],
            data[idx * 4 + 1],
            data[idx * 4 + 2],
            data[idx * 4 + 3],
        ]);
        out[idx] = [
            (colorref & 0xFF) as u8,
            ((colorref >> 8) & 0xFF) as u8,
            ((colorref >> 16) & 0xFF) as u8,
        ];
    }
    Some(out)
}

pub fn load_custom_colors() -> Option<[[u8; 3]; 16]> {
    let hkey = open_read()?;
    let wname = w!("RGB_CustomColors");
    let mut val_type = REG_VALUE_TYPE::default();
    let mut buf = [0u8; 64];
    let mut size = buf.len() as u32;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            wname,
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if res.is_ok() && val_type == REG_BINARY && size == 64 {
        decode_custom_colors(&buf)
    } else {
        None
    }
}

pub fn save_custom_colors(colors: &[[u8; 3]; 16]) {
    let Some(hkey) = open_write() else {
        return;
    };
    let bytes = encode_custom_colors(colors);
    unsafe {
        let _ = RegSetValueExW(hkey, w!("RGB_CustomColors"), 0, REG_BINARY, Some(&bytes));
        let _ = RegCloseKey(hkey);
    }
}

pub fn serialize_curve(points: &[CurvePoint]) -> String {
    points
        .iter()
        .map(|p| format!("{},{}", p.temp, p.speed))
        .collect::<Vec<_>>()
        .join(";")
}

pub fn parse_curve(raw: &str) -> Option<Vec<CurvePoint>> {
    let mut pts = Vec::new();
    for pair in raw.split(';') {
        let mut parts = pair.split(',');
        if let (Some(x), Some(y)) = (parts.next(), parts.next())
            && let (Ok(tx), Ok(sy)) = (x.trim().parse::<i32>(), y.trim().parse::<i32>())
        {
            pts.push(CurvePoint::new(tx, sy));
        }
    }
    (pts.len() >= 2).then(|| fan_curve::normalize(Some(&pts)))
}

pub fn load_curve(name: &str) -> Option<Vec<CurvePoint>> {
    let s = get_string(name)?;
    parse_curve(&s)
}

pub fn save_curve(name: &str, points: &[CurvePoint]) {
    set_string(name, &serialize_curve(points));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_winforms_custom_colors_binary() {
        let mut colors = [[255, 255, 255]; 16];
        colors[0] = [255, 0, 0];
        colors[1] = [0, 200, 160];
        let encoded = encode_custom_colors(&colors);
        // Matches WinForms COLORREF: Red (255,0,0) -> bytes [255, 0, 0, 0]
        assert_eq!(&encoded[0..4], &[255, 0, 0, 0]);
        assert_eq!(&encoded[4..8], &[0, 200, 160, 0]);
        assert_eq!(decode_custom_colors(&encoded), Some(colors));
    }

    #[test]
    fn roundtrips_curve_strings() {
        let raw = "30,10;45,15;55,30;65,50;72,65;80,80;88,92;100,100";
        let parsed = parse_curve(raw).unwrap();
        assert_eq!(serialize_curve(&parsed), raw);
    }
}
