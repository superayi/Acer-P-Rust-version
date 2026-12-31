use windows::core::w;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
    REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, FIRMWARE_TABLE_PROVIDER};

const RSMB_PROVIDER: FIRMWARE_TABLE_PROVIDER = FIRMWARE_TABLE_PROVIDER(0x5253_4D42);

/// Parses Acer's OEM SMBIOS Type 0xAA (170) table to locate the keyboard backlight hotkey ID
/// (function code 0x0008, hotkey byte in 0x81..=0x9F; 0x84 / 132 on PHN16-71).
pub fn parse_smbios_keyboard_hotkey_id(smbios_raw: &[u8]) -> Option<u8> {
    if smbios_raw.len() < 12 {
        return None;
    }

    let mut i = 8usize; // Skip 8-byte RawSMBIOSData header
    while i + 4 <= smbios_raw.len() {
        let table_type = smbios_raw[i];
        let len = smbios_raw[i + 1] as usize;
        if len < 4 || i + len > smbios_raw.len() {
            break;
        }

        if table_type == 0xAA && len >= 18 {
            let mut off = 14usize;
            while off + 4 <= len {
                let key = smbios_raw[i + off];
                let func = u16::from_le_bytes([smbios_raw[i + off + 2], smbios_raw[i + off + 3]]);
                if (0x81..=0x9F).contains(&key) && func == 0x0008 {
                    return Some(key);
                }
                off += 4;
            }
        }

        let mut j = i + len;
        while j + 1 < smbios_raw.len() && !(smbios_raw[j] == 0 && smbios_raw[j + 1] == 0) {
            j += 1;
        }
        i = j + 2;
    }

    None
}

/// Resolves the firmware keyboard backlight hotkey ID from SMBIOS Type 0xAA,
/// falling back to HKLM\SOFTWARE\OEM\AcerAgentService\BK_Hotkey_Number if needed.
pub fn resolve_keyboard_hotkey_id() -> Option<u8> {
    if let Some(id) = read_smbios_hotkey_id() {
        return Some(id);
    }
    read_registry_hotkey_id()
}

fn read_smbios_hotkey_id() -> Option<u8> {
    let size = unsafe { GetSystemFirmwareTable(RSMB_PROVIDER, 0, None) } as usize;
    if size <= 8 {
        return None;
    }
    let mut buf = vec![0u8; size];
    let written = unsafe { GetSystemFirmwareTable(RSMB_PROVIDER, 0, Some(&mut buf)) } as usize;
    if written != size {
        return None;
    }
    parse_smbios_keyboard_hotkey_id(&buf)
}

fn read_registry_hotkey_id() -> Option<u8> {
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\OEM\AcerAgentService"),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if status.is_err() {
        return None;
    }

    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let mut value_type = REG_VALUE_TYPE::default();
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            w!("BK_Hotkey_Number"),
            None,
            Some(&mut value_type),
            Some((&mut value as *mut u32).cast::<u8>()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }

    if res.is_ok() && value_type == REG_DWORD && (0x81..=0x9F).contains(&value) {
        Some(value as u8)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_phn16_71_smbios_type_aa() {
        let mut raw = vec![0u8; 8 + 26 + 2];
        raw[8] = 0xAA;
        raw[9] = 26;
        // Entry 0: 0x64 -> 0x0008 (out of hotkey range)
        raw[8 + 14] = 0x64;
        raw[8 + 16] = 0x08;
        // Entry 1: 0x82 -> 0x0002 (different function)
        raw[8 + 18] = 0x82;
        raw[8 + 20] = 0x02;
        // Entry 2: 0x84 -> 0x0008 (keyboard backlight)
        raw[8 + 22] = 0x84;
        raw[8 + 24] = 0x08;

        assert_eq!(parse_smbios_keyboard_hotkey_id(&raw), Some(0x84));
    }

    #[test]
    fn returns_none_when_type_aa_missing() {
        let raw = vec![0u8; 20];
        assert_eq!(parse_smbios_keyboard_hotkey_id(&raw), None);
    }
}
