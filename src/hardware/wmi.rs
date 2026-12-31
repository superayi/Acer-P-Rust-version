use std::collections::HashMap;
use std::ptr;
use std::thread;
use std::time::Duration;

use windows::core::{w, BSTR, HSTRING, PCWSTR, VARIANT};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoInitializeSecurity, CoSetProxyBlanket,
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayCreateVector, SafeArrayDestroy, SafeArrayUnaccessData,
};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Variant::{VT_ARRAY, VT_UI1};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

use super::power::sync_windows_power_mode;
use super::smbios::resolve_keyboard_hotkey_id;

const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbState {
    pub mode: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub brightness: u8,
    pub speed: u8,
    pub direction: u8,
}

impl Default for RgbState {
    fn default() -> Self {
        Self {
            mode: 3,
            r: 0,
            g: 150,
            b: 255,
            brightness: 100,
            speed: 5,
            direction: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BacklightTimeoutState {
    pub brightness: u8,
    pub timeout_seconds: u8,
}

impl BacklightTimeoutState {
    pub fn is_timeout_enabled(&self) -> bool {
        self.timeout_seconds != 0
    }
}

/// Pure payload builders matching Acer's `AcerGamingFunction` and `APGeAction` WMI protocol.
pub fn build_sensor_input(sensor_id: u32) -> u32 {
    0x0001 | (sensor_id << 8)
}

pub fn build_power_mode_input(mode: u8) -> u64 {
    0x0B | ((mode as u64) << 8)
}

pub fn build_fan_behavior_input(mode: u8) -> u64 {
    0x09 | ((mode as u64) << 16) | ((mode as u64) << 22)
}

pub fn build_cpu_fan_speed_input(speed: u8) -> u64 {
    0x01 | ((speed as u64) << 8)
}

pub fn build_gpu_fan_speed_input(speed: u8) -> u64 {
    0x04 | ((speed as u64) << 8)
}

pub fn build_zone_color_input(r: u8, g: u8, b: u8) -> u64 {
    0x06 | (0x0F << 8) | ((r as u64) << 16) | ((g as u64) << 24) | ((b as u64) << 32)
}

pub fn build_kb_backlight_payload(rgb: RgbState) -> [u8; 16] {
    let mut payload = [0u8; 16];
    payload[0] = rgb.mode;
    payload[1] = rgb.speed;
    payload[2] = rgb.brightness;
    payload[3] = rgb.direction;
    payload[5] = rgb.r;
    payload[6] = rgb.g;
    payload[7] = rgb.b;
    payload[9] = 1;
    payload
}

pub fn build_kb_timeout_get_input(hotkey_id: u8) -> u32 {
    0x0008_0001 | ((hotkey_id as u32) << 8)
}

pub fn build_kb_timeout_set_input(hotkey_id: u8, brightness: u8, off_after_30s: bool) -> u64 {
    let timeout_seconds: u64 = if off_after_30s { 0x1E } else { 0x00 };
    0x0008_0002
        | ((hotkey_id as u64) << 8)
        | ((brightness as u64) << 32)
        | (timeout_seconds << 40)
}

#[derive(Default)]
struct WmiClassCache {
    path: Option<BSTR>,
    class_def: Option<IWbemClassObject>,
    method_in_defs: HashMap<String, Option<IWbemClassObject>>,
}

impl WmiClassCache {
    fn clear(&mut self) {
        self.path = None;
        self.class_def = None;
        self.method_in_defs.clear();
    }
}

pub struct WmiController {
    services: Option<IWbemServices>,
    gaming_cache: WmiClassCache,
    apge_cache: WmiClassCache,
    battery_cache: WmiClassCache,
    kb_hotkey_id: Option<u8>,
    kb_hotkey_resolved: bool,
    pub rgb: RgbState,
    pub custom_cpu_fan_speed: u8,
    pub custom_gpu_fan_speed: u8,
}

impl WmiController {
    pub fn new() -> Self {
        init_com_once();
        Self {
            services: None,
            gaming_cache: WmiClassCache::default(),
            apge_cache: WmiClassCache::default(),
            battery_cache: WmiClassCache::default(),
            kb_hotkey_id: None,
            kb_hotkey_resolved: false,
            rgb: RgbState::default(),
            custom_cpu_fan_speed: 50,
            custom_gpu_fan_speed: 50,
        }
    }

    pub fn reset_connection(&mut self) {
        self.services = None;
        self.gaming_cache.clear();
        self.apge_cache.clear();
        self.battery_cache.clear();
    }

    fn ensure_services(&mut self) -> windows::core::Result<IWbemServices> {
        if let Some(svc) = &self.services {
            return Ok(svc.clone());
        }

        let locator: IWbemLocator =
            unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)? };
        let svc = unsafe {
            locator.ConnectServer(
                &BSTR::from(r"root\WMI"),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            )?
        };

        unsafe {
            CoSetProxyBlanket(
                &svc,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
        }

        self.services = Some(svc.clone());
        Ok(svc)
    }

    fn resolve_instance_path(
        &mut self,
        class_name: &str,
        cache_slot: fn(&mut Self) -> &mut WmiClassCache,
    ) -> windows::core::Result<(IWbemServices, BSTR)> {
        let svc = self.ensure_services()?;
        if let Some(path) = cache_slot(self).path.clone() {
            return Ok((svc, path));
        }

        let query = format!("SELECT * FROM {class_name}");
        let enumerator = match unsafe {
            svc.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
        } {
            Ok(e) => e,
            Err(err) => {
                self.reset_connection();
                return Err(err);
            }
        };

        let mut objs = [None; 1];
        let mut returned = 0u32;
        unsafe { enumerator.Next(WBEM_INFINITE, &mut objs, &mut returned) }.ok()?;
        let Some(obj) = objs[0].take() else {
            return Err(windows::core::Error::from_hresult(
                windows::core::HRESULT(-2147217406), // WBEM_E_NOT_FOUND
            ));
        };

        let mut relpath = VARIANT::default();
        unsafe { obj.Get(w!("__RELPATH"), 0, &mut relpath, None, None)? };
        let path_str = variant_to_bstr(&relpath).ok_or_else(|| {
            windows::core::Error::from_hresult(windows::core::HRESULT(-2147217407))
        })?;
        cache_slot(self).path = Some(path_str.clone());
        Ok((svc, path_str))
    }

    fn exec_method(
        &mut self,
        class_name: &str,
        cache_slot: fn(&mut Self) -> &mut WmiClassCache,
        method_name: &str,
        set_params: impl FnOnce(&IWbemClassObject) -> windows::core::Result<()>,
    ) -> windows::core::Result<IWbemClassObject> {
        let (svc, inst_path) = self.resolve_instance_path(class_name, cache_slot)?;

        // Reuse cached WMI method input definition to avoid GetObject + GetMethod IPC every poll.
        let in_def = if let Some(cached) = cache_slot(self).method_in_defs.get(method_name) {
            cached.clone()
        } else {
            let class_def = if let Some(cd) = cache_slot(self).class_def.clone() {
                cd
            } else {
                let mut cd = None;
                if let Err(err) = unsafe {
                    svc.GetObject(
                        &BSTR::from(class_name),
                        Default::default(),
                        None,
                        Some(&mut cd),
                        None,
                    )
                } {
                    self.reset_connection();
                    return Err(err);
                }
                let cd = cd.ok_or_else(|| {
                    windows::core::Error::from_hresult(windows::core::HRESULT(-2147217406))
                })?;
                cache_slot(self).class_def = Some(cd.clone());
                cd
            };

            let method_h = HSTRING::from(method_name);
            let mut def = None;
            if let Err(err) =
                unsafe { class_def.GetMethod(&method_h, 0, &mut def, ptr::null_mut()) }
            {
                self.reset_connection();
                return Err(err);
            }
            cache_slot(self)
                .method_in_defs
                .insert(method_name.to_owned(), def.clone());
            def
        };

        let in_inst = if let Some(def) = in_def {
            let inst = unsafe { def.SpawnInstance(0)? };
            set_params(&inst)?;
            Some(inst)
        } else {
            None
        };

        let mut out_params = None;
        let res = unsafe {
            svc.ExecMethod(
                &inst_path,
                &BSTR::from(method_name),
                Default::default(),
                None,
                in_inst.as_ref(),
                Some(&mut out_params),
                None,
            )
        };
        if let Err(err) = res {
            self.reset_connection();
            return Err(err);
        }

        out_params.ok_or_else(|| {
            windows::core::Error::from_hresult(windows::core::HRESULT(-2147217407))
        })
    }

    fn send_gaming_u64(&mut self, method: &str, input: u64) -> Option<u64> {
        let out = self
            .exec_method(
                "AcerGamingFunction",
                |s| &mut s.gaming_cache,
                method,
                |in_obj| put_u64(in_obj, w!("gmInput"), input),
            )
            .ok()?;
        get_u64(&out, w!("gmOutput"))
    }

    fn send_gaming_u32(&mut self, method: &str, input: u32) -> Option<u64> {
        let out = self
            .exec_method(
                "AcerGamingFunction",
                |s| &mut s.gaming_cache,
                method,
                |in_obj| put_u32(in_obj, w!("gmInput"), input),
            )
            .ok()?;
        get_u64(&out, w!("gmOutput"))
    }

    fn send_gaming_led_bytes(&mut self, payload: &[u8; 16]) -> bool {
        let Ok(out) = self.exec_method(
            "AcerGamingFunction",
            |s| &mut s.gaming_cache,
            "SetGamingKBBacklight",
            |in_obj| put_u8_array(in_obj, w!("gmInput"), payload),
        ) else {
            return false;
        };
        get_u64(&out, w!("gmOutput")).is_some_and(|v| (v & 0xFF) == 0)
    }

    pub fn get_sensor_reading(&mut self, sensor_id: u32) -> i32 {
        match self.send_gaming_u32("GetGamingSysInfo", build_sensor_input(sensor_id)) {
            Some(raw) if (raw & 0xFF) == 0 => ((raw >> 8) & 0xFFFF) as i32,
            _ => 0,
        }
    }

    pub fn cpu_temp(&mut self) -> i32 {
        self.get_sensor_reading(0x01)
    }

    pub fn gpu_temp(&mut self) -> i32 {
        self.get_sensor_reading(0x0A)
    }

    pub fn cpu_fan_rpm(&mut self) -> i32 {
        self.get_sensor_reading(0x02)
    }

    pub fn gpu_fan_rpm(&mut self) -> i32 {
        self.get_sensor_reading(0x06)
    }

    pub fn set_power_mode(&mut self, mode: u8) -> bool {
        let ok = self
            .send_gaming_u64("SetGamingMiscSetting", build_power_mode_input(mode))
            .is_some_and(|v| (v & 0xFF) == 0);
        sync_windows_power_mode(mode);
        ok
    }

    pub fn set_fan_behavior(&mut self, mode: u8) -> bool {
        let ok = self
            .send_gaming_u64("SetGamingFanBehavior", build_fan_behavior_input(mode))
            .is_some_and(|v| (v & 0xFF) == 0);
        if mode == 0x03 {
            self.set_fan_speed(self.custom_cpu_fan_speed, self.custom_gpu_fan_speed);
        }
        ok
    }

    pub fn set_fan_speed(&mut self, cpu_speed: u8, gpu_speed: u8) -> bool {
        self.custom_cpu_fan_speed = cpu_speed;
        self.custom_gpu_fan_speed = gpu_speed;
        let cpu_ok = self.set_cpu_fan_speed(cpu_speed);
        let gpu_ok = self.set_gpu_fan_speed(gpu_speed);
        cpu_ok && gpu_ok
    }

    pub fn set_cpu_fan_speed(&mut self, speed: u8) -> bool {
        self.custom_cpu_fan_speed = speed;
        self.send_gaming_u64("SetGamingFanSpeed", build_cpu_fan_speed_input(speed))
            .is_some_and(|v| (v & 0xFF) == 0)
    }

    pub fn set_gpu_fan_speed(&mut self, speed: u8) -> bool {
        self.custom_gpu_fan_speed = speed;
        self.send_gaming_u64("SetGamingFanSpeed", build_gpu_fan_speed_input(speed))
            .is_some_and(|v| (v & 0xFF) == 0)
    }

    pub fn set_rgb_mode(&mut self, rgb: RgbState, refresh_static: bool) {
        self.rgb = rgb;
        self.apply_lighting_mode(rgb.mode);
        if rgb.mode == 0 && refresh_static {
            self.apply_lighting_mode(1);
            thread::sleep(Duration::from_millis(100));
            self.apply_lighting_mode(0);
        }
    }

    pub fn set_brightness(&mut self, brightness: u8) {
        self.rgb.brightness = brightness;
        self.apply_lighting_mode(self.rgb.mode);
    }

    pub fn set_speed(&mut self, speed: u8) {
        self.rgb.speed = speed;
        self.apply_lighting_mode(self.rgb.mode);
    }

    fn apply_lighting_mode(&mut self, mode: u8) {
        let _ = self.send_gaming_u64("SetGamingLEDBehavior", 0x07);
        thread::sleep(Duration::from_millis(50));

        if mode != 2 && mode != 3 {
            let zone_payload = build_zone_color_input(self.rgb.r, self.rgb.g, self.rgb.b);
            let _ = self.send_gaming_u64("SetGamingLEDBehavior", zone_payload);
            thread::sleep(Duration::from_millis(20));
        }

        let mut effective = self.rgb;
        effective.mode = mode;
        let payload = build_kb_backlight_payload(effective);
        let _ = self.send_gaming_led_bytes(&payload);
    }

    pub fn get_keyboard_hotkey_id(&mut self) -> Option<u8> {
        if !self.kb_hotkey_resolved {
            self.kb_hotkey_resolved = true;
            self.kb_hotkey_id = resolve_keyboard_hotkey_id();
        }
        self.kb_hotkey_id
    }

    pub fn get_keyboard_backlight_timeout_state(&mut self) -> Option<BacklightTimeoutState> {
        let hotkey_id = self.get_keyboard_hotkey_id()?;
        let out = self
            .exec_method("APGeAction", |s| &mut s.apge_cache, "GetFunction", |in_obj| {
                put_u32(in_obj, w!("uiInput"), build_kb_timeout_get_input(hotkey_id))
            })
            .ok()?;

        let raw = get_u64(&out, w!("uiOutput"))?;
        if (raw & 0xFF) != 0 {
            return None;
        }
        Some(BacklightTimeoutState {
            brightness: ((raw >> 32) & 0xFF) as u8,
            timeout_seconds: ((raw >> 40) & 0xFF) as u8,
        })
    }

    pub fn set_keyboard_backlight_timeout(&mut self, off_after_30s: bool) -> bool {
        let Some(hotkey_id) = self.get_keyboard_hotkey_id() else {
            return false;
        };
        let brightness = match self.get_keyboard_backlight_timeout_state() {
            Some(st) if st.brightness > 0 => st.brightness,
            _ => self.rgb.brightness,
        };

        let Ok(out) =
            self.exec_method("APGeAction", |s| &mut s.apge_cache, "SetFunction", |in_obj| {
                put_u64(
                    in_obj,
                    w!("uiInput"),
                    build_kb_timeout_set_input(hotkey_id, brightness, off_after_30s),
                )
            })
        else {
            return false;
        };

        get_u64(&out, w!("uiOutput")).is_some_and(|v| (v & 0xFF) == 0)
    }

    pub fn is_battery_control_supported(&mut self) -> bool {
        self.resolve_instance_path("BatteryControl", |s| &mut s.battery_cache)
            .is_ok()
    }

    pub fn get_battery_charge_limit(&mut self) -> Option<bool> {
        let out = self
            .exec_method(
                "BatteryControl",
                |s| &mut s.battery_cache,
                "GetBatteryHealthControlStatus",
                |in_obj| put_u8(in_obj, w!("uBatteryNo"), 1),
            )
            .ok()?;
        let status = get_u64(&out, w!("uFunctionStatus"))?;
        Some(status == 1)
    }

    pub fn set_battery_charge_limit(&mut self, enable: bool) -> bool {
        let reserved = [0u8; 5];
        let Ok(out) = self.exec_method(
            "BatteryControl",
            |s| &mut s.battery_cache,
            "SetBatteryHealthControl",
            |in_obj| {
                put_u8(in_obj, w!("uBatteryNo"), 1)?;
                put_u8(in_obj, w!("uFunctionMask"), 1)?;
                put_u8(in_obj, w!("uFunctionStatus"), if enable { 1 } else { 0 })?;
                put_u8_array(in_obj, w!("uReservedIn"), &reserved)
            },
        ) else {
            return false;
        };
        get_u64(&out, w!("uReturn")).is_some_and(|v| v == 0)
    }
}

impl Default for WmiController {
    fn default() -> Self {
        Self::new()
    }
}

fn init_com_once() {
    use std::sync::Once;
    static INIT: Once = Once::new();
    INIT.call_once(|| unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr.is_ok() || hr == RPC_E_CHANGED_MODE {
            let _ = CoInitializeSecurity(
                None,
                -1,
                None,
                None,
                RPC_C_AUTHN_LEVEL_DEFAULT,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
                None,
            );
        }
    });
}

fn put_u8(obj: &IWbemClassObject, name: PCWSTR, value: u8) -> windows::core::Result<()> {
    let var = VARIANT::from(value);
    unsafe { obj.Put(name, 0, &var, 0) }
}

fn put_u32(obj: &IWbemClassObject, name: PCWSTR, value: u32) -> windows::core::Result<()> {
    // WMI COM accepts VT_I4 for CIM_UINT32 parameters reliably across providers.
    let var = VARIANT::from(value as i32);
    unsafe { obj.Put(name, 0, &var, 0) }
}

fn put_u64(obj: &IWbemClassObject, name: PCWSTR, value: u64) -> windows::core::Result<()> {
    // Microsoft WMI COM spec encodes CIM_UINT64 inputs as decimal VT_BSTR strings.
    let var = VARIANT::from(BSTR::from(value.to_string()));
    unsafe { obj.Put(name, 0, &var, 0) }
}

fn put_u8_array(obj: &IWbemClassObject, name: PCWSTR, data: &[u8]) -> windows::core::Result<()> {
    let sa = unsafe { SafeArrayCreateVector(VT_UI1, 0, data.len() as u32) };
    if sa.is_null() {
        return Err(windows::core::Error::from_win32());
    }

    let mut raw_ptr = ptr::null_mut();
    if let Err(e) = unsafe { SafeArrayAccessData(sa, &mut raw_ptr) } {
        unsafe {
            let _ = SafeArrayDestroy(sa);
        }
        return Err(e);
    }

    unsafe {
        ptr::copy_nonoverlapping(data.as_ptr(), raw_ptr.cast::<u8>(), data.len());
        let _ = SafeArrayUnaccessData(sa);
    }

    #[repr(C)]
    struct RawSafeArrayVariant {
        vt: u16,
        reserved1: u16,
        reserved2: u16,
        reserved3: u16,
        parray: *mut SAFEARRAY,
        _pad: usize,
    }
    const {
        assert!(std::mem::size_of::<RawSafeArrayVariant>() == std::mem::size_of::<VARIANT>());
    }

    let raw_var = RawSafeArrayVariant {
        vt: (VT_ARRAY | VT_UI1).0,
        reserved1: 0,
        reserved2: 0,
        reserved3: 0,
        parray: sa,
        _pad: 0,
    };

    // VARIANT::drop invokes VariantClear, which releases `sa`.
    let var: VARIANT = unsafe { std::mem::transmute(raw_var) };
    unsafe { obj.Put(name, 0, &var, 0) }
}

fn variant_to_bstr(var: &VARIANT) -> Option<BSTR> {
    BSTR::try_from(var).ok()
}

fn get_u64(obj: &IWbemClassObject, name: PCWSTR) -> Option<u64> {
    let mut var = VARIANT::default();
    unsafe { obj.Get(name, 0, &mut var, None, None) }.ok()?;
    if let Ok(v) = u64::try_from(&var) {
        return Some(v);
    }
    if let Ok(v) = u32::try_from(&var) {
        return Some(v as u64);
    }
    if let Ok(v) = i32::try_from(&var) {
        return Some(v as u32 as u64);
    }
    if let Ok(v) = u16::try_from(&var) {
        return Some(v as u64);
    }
    BSTR::try_from(&var).ok()?.to_string().parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_all_acer_wmi_payloads() {
        assert_eq!(build_sensor_input(0x01), 0x0101);
        assert_eq!(build_sensor_input(0x0A), 0x0A01);
        assert_eq!(build_power_mode_input(0x05), 0x050B);
        assert_eq!(build_fan_behavior_input(0x03), 0x00C3_0009);
        assert_eq!(build_cpu_fan_speed_input(50), (50 << 8) | 0x01);
        assert_eq!(build_gpu_fan_speed_input(75), (75 << 8) | 0x04);
        assert_eq!(
            build_zone_color_input(255, 0, 128),
            0x06 | (0x0F << 8) | (255u64 << 16) | (128u64 << 32)
        );
        assert_eq!(build_kb_timeout_get_input(0x84), 0x0008_8401);
        assert_eq!(
            build_kb_timeout_set_input(0x84, 100, true),
            0x0000_1E64_0008_8402
        );
        assert_eq!(
            build_kb_timeout_set_input(0x84, 100, false),
            0x0000_0064_0008_8402
        );

        let rgb = RgbState {
            mode: 0,
            r: 255,
            g: 10,
            b: 20,
            brightness: 80,
            speed: 5,
            direction: 0,
        };
        let p = build_kb_backlight_payload(rgb);
        assert_eq!(p[0], 0);
        assert_eq!(p[1], 5);
        assert_eq!(p[2], 80);
        assert_eq!(p[5], 255);
        assert_eq!(p[6], 10);
        assert_eq!(p[7], 20);
        assert_eq!(p[9], 1);
    }
}
