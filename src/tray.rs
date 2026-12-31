use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, LoadIconW, LoadImageW, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu,
    TranslateMessage, HICON, HMENU, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED,
    MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, PBT_APMPOWERSTATUSCHANGE,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP,
    WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK, WM_NULL, WM_POWERBROADCAST, WM_RBUTTONUP,
    WNDCLASSW,
};

use crate::backend::{AppCommand, AppState, RGB_MODE_NAMES};
use crate::system::show_me_message_id;

const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_UPDATE_TIP: u32 = WM_APP + 2;
const WM_SHUTDOWN_TRAY: u32 = WM_APP + 3;

const CMD_POWER_BASE: usize = 100; // + 0,1,4,5,6
const CMD_FAN_BASE: usize = 200; // + 1,2,3
const CMD_DISP_60: usize = 300;
const CMD_DISP_MAX: usize = 301;
const CMD_BATT_80: usize = 400;
const CMD_BATT_100: usize = 401;
const CMD_RGB_BASE: usize = 500; // + 0..7
const CMD_KB_ALWAYS_ON: usize = 520;
const CMD_KB_TIMEOUT_30S: usize = 521;
const CMD_OPEN: usize = 900;
const CMD_EXIT: usize = 901;

struct TrayContext {
    cmd_tx: Sender<AppCommand>,
    state: Arc<Mutex<AppState>>,
    show_me_msg: u32,
    taskbar_created_msg: u32,
    on_show_window: Arc<dyn Fn() + Send + Sync>,
    on_exit_app: Arc<dyn Fn() + Send + Sync>,
    tooltip_text: Mutex<String>,
}

static TRAY_CTX: OnceLock<TrayContext> = OnceLock::new();

#[derive(Clone)]
pub struct TrayHandle {
    hwnd_raw: usize,
}

impl TrayHandle {
    pub fn update_tooltip(&self, text: String) {
        if self.hwnd_raw == 0 {
            return;
        }
        if let Some(ctx) = TRAY_CTX.get()
            && let Ok(mut guard) = ctx.tooltip_text.lock()
        {
            *guard = text;
        }
        unsafe {
            let _ = PostMessageW(
                HWND(self.hwnd_raw as *mut _),
                WM_UPDATE_TIP,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    pub fn shutdown(&self) {
        if self.hwnd_raw == 0 {
            return;
        }
        unsafe {
            let _ = PostMessageW(
                HWND(self.hwnd_raw as *mut _),
                WM_SHUTDOWN_TRAY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

pub fn spawn_tray_thread(
    cmd_tx: Sender<AppCommand>,
    state: Arc<Mutex<AppState>>,
    on_show_window: Arc<dyn Fn() + Send + Sync>,
    on_exit_app: Arc<dyn Fn() + Send + Sync>,
) -> TrayHandle {
    let show_me_msg = show_me_message_id();
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let _ = TRAY_CTX.set(TrayContext {
        cmd_tx,
        state,
        show_me_msg,
        taskbar_created_msg,
        on_show_window,
        on_exit_app,
        tooltip_text: Mutex::new("Predator Control".to_string()),
    });

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<usize>();

    thread::spawn(move || unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("PredatorControlRsTrayClass");

        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!("Predator Control Tray"),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )
        .unwrap_or_default();

        if hwnd.0.is_null() {
            let _ = ready_tx.send(0);
            return;
        }

        let icon = load_tray_icon(hinstance);
        let nid = make_nid(hwnd, Some(icon), "Predator Control");
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);

        let _ = ready_tx.send(hwnd.0 as usize);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let del = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &del);
    });

    let hwnd_raw = ready_rx.recv().unwrap_or(0);
    TrayHandle { hwnd_raw }
}

#[allow(clippy::manual_dangling_ptr)]
unsafe fn load_tray_icon(hinstance: windows::Win32::Foundation::HMODULE) -> HICON {
    // Win32 MAKEINTRESOURCEW(1) intentionally passes integer resource ID 1 as a PCWSTR.
    let loaded = unsafe {
        LoadImageW(
            hinstance,
            PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        )
    };
    if let Ok(handle) = loaded
        && !handle.0.is_null()
    {
        return HICON(handle.0);
    }
    unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default()
}

fn make_nid(hwnd: HWND, icon: Option<HICON>, tip: &str) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_TIP | if icon.is_some() { NIF_ICON } else { Default::default() },
        uCallbackMessage: WM_TRAY_ICON,
        hIcon: icon.unwrap_or_default(),
        ..Default::default()
    };
    let wide: Vec<u16> = tip.encode_utf16().take(127).collect();
    for (dst, &src) in nid.szTip.iter_mut().zip(wide.iter()) {
        *dst = src;
    }
    nid
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(ctx) = TRAY_CTX.get() {
        if msg == ctx.show_me_msg && ctx.show_me_msg != 0 {
            (ctx.on_show_window)();
            return LRESULT(0);
        }

        if msg == ctx.taskbar_created_msg && ctx.taskbar_created_msg != 0 {
            // Re-register tray icon automatically if Windows Explorer restarts.
            unsafe {
                let hinstance = GetModuleHandleW(None).unwrap_or_default();
                let icon = load_tray_icon(hinstance);
                let tip = ctx
                    .tooltip_text
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| "Predator Control".to_string());
                let nid = make_nid(hwnd, Some(icon), &tip);
                let _ = Shell_NotifyIconW(NIM_ADD, &nid);
            }
            return LRESULT(0);
        }

        match msg {
            WM_TRAY_ICON => {
                let event = (lparam.0 as u32) & 0xFFFF;
                if event == WM_LBUTTONDBLCLK {
                    (ctx.on_show_window)();
                } else if event == WM_RBUTTONUP {
                    unsafe { show_context_menu(hwnd, ctx) };
                }
                return LRESULT(0);
            }
            WM_UPDATE_TIP => {
                if let Ok(tip) = ctx.tooltip_text.lock() {
                    let nid = make_nid(hwnd, None, &tip);
                    unsafe {
                        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                    }
                }
                return LRESULT(0);
            }
            WM_SHUTDOWN_TRAY => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            WM_POWERBROADCAST => {
                let evt = wparam.0 as u32;
                if evt == PBT_APMRESUMEAUTOMATIC || evt == PBT_APMRESUMESUSPEND {
                    let _ = ctx.cmd_tx.send(AppCommand::ResumeFromSleep);
                } else if evt == PBT_APMPOWERSTATUSCHANGE {
                    let _ = ctx.cmd_tx.send(AppCommand::PowerLineChanged);
                }
                return LRESULT(1);
            }
            WM_COMMAND => {
                let id = wparam.0 & 0xFFFF;
                handle_menu_command(hwnd, id, ctx);
                return LRESULT(0);
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                return LRESULT(0);
            }
            _ => {}
        }
    }

    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn append_item(menu: HMENU, id: usize, label: &str, checked: bool, enabled: bool) {
    let mut flags = MF_STRING;
    if checked {
        flags |= MF_CHECKED;
    }
    if !enabled {
        flags |= MF_GRAYED;
    }
    let text = HSTRING::from(label);
    unsafe {
        let _ = AppendMenuW(menu, flags, id, &text);
    }
}

fn append_submenu(parent: HMENU, sub: HMENU, label: &str, enabled: bool) {
    let mut flags = MF_POPUP;
    if !enabled {
        flags |= MF_GRAYED;
    }
    let text = HSTRING::from(label);
    unsafe {
        let _ = AppendMenuW(parent, flags, sub.0 as usize, &text);
    }
}

unsafe fn show_context_menu(hwnd: HWND, ctx: &TrayContext) {
    let snapshot = match ctx.state.lock() {
        Ok(s) => s.clone(),
        Err(_) => return,
    };

    let Ok(root) = (unsafe { CreatePopupMenu() }) else {
        return;
    };

    // Power Mode submenu
    if let Ok(sub) = unsafe { CreatePopupMenu() } {
        let plugged = snapshot.is_plugged_in != Some(false);
        append_item(sub, CMD_POWER_BASE, "Quiet", snapshot.power_mode == 0x00, true);
        append_item(sub, CMD_POWER_BASE + 1, "Balanced", snapshot.power_mode == 0x01, true);
        append_item(sub, CMD_POWER_BASE + 4, "Performance", snapshot.power_mode == 0x04, plugged);
        append_item(sub, CMD_POWER_BASE + 5, "Turbo", snapshot.power_mode == 0x05, plugged);
        append_item(sub, CMD_POWER_BASE + 6, "Eco", snapshot.power_mode == 0x06, !plugged);
        append_submenu(root, sub, "Power Mode", true);
    }

    // Fan Mode submenu
    if let Ok(sub) = unsafe { CreatePopupMenu() } {
        append_item(sub, CMD_FAN_BASE + 1, "Auto", snapshot.fan_mode == 0x01, true);
        append_item(sub, CMD_FAN_BASE + 2, "Max", snapshot.fan_mode == 0x02, true);
        append_item(sub, CMD_FAN_BASE + 3, "Custom", snapshot.fan_mode == 0x03, true);
        append_submenu(root, sub, "Fan Mode", true);
    }

    // Display submenu
    if let Ok(sub) = unsafe { CreatePopupMenu() } {
        let is_60 = snapshot.current_hz <= 60;
        append_item(sub, CMD_DISP_60, "60 Hz", is_60, true);
        append_item(sub, CMD_DISP_MAX, &format!("{} Hz", snapshot.max_hz), !is_60, true);
        append_submenu(root, sub, "Display", true);
    }

    // Battery Limit submenu
    if let Ok(sub) = unsafe { CreatePopupMenu() } {
        append_item(
            sub,
            CMD_BATT_80,
            "Limit to 80%",
            snapshot.battery_limit_enabled,
            snapshot.battery_control_supported,
        );
        append_item(
            sub,
            CMD_BATT_100,
            "Full Charge (100%)",
            !snapshot.battery_limit_enabled,
            snapshot.battery_control_supported,
        );
        append_submenu(root, sub, "Battery Limit", snapshot.battery_control_supported);
    }

    // Keyboard RGB submenu
    if let Ok(sub) = unsafe { CreatePopupMenu() } {
        for (i, name) in RGB_MODE_NAMES.iter().enumerate() {
            append_item(sub, CMD_RGB_BASE + i, name, snapshot.rgb_mode as usize == i, true);
        }
        unsafe {
            let _ = AppendMenuW(sub, MF_SEPARATOR, 0, None);
        }
        let kb_ok = snapshot.backlight_timeout_supported;
        append_item(
            sub,
            CMD_KB_ALWAYS_ON,
            "Backlight: Always On",
            kb_ok && !snapshot.backlight_timeout_30s,
            kb_ok,
        );
        append_item(
            sub,
            CMD_KB_TIMEOUT_30S,
            "Backlight: Off After 30s",
            kb_ok && snapshot.backlight_timeout_30s,
            kb_ok,
        );
        append_submenu(root, sub, "Keyboard RGB", true);
    }

    unsafe {
        let _ = AppendMenuW(root, MF_SEPARATOR, 0, None);
    }
    append_item(root, CMD_OPEN, "Open Dashboard", false, true);
    append_item(root, CMD_EXIT, "Exit", false, true);

    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(root, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(root);
    }
}

fn handle_menu_command(tray_hwnd: HWND, id: usize, ctx: &TrayContext) {
    match id {
        id if (CMD_POWER_BASE..=CMD_POWER_BASE + 6).contains(&id) => {
            let _ = ctx.cmd_tx.send(AppCommand::SetPowerMode((id - CMD_POWER_BASE) as u8));
        }
        id if (CMD_FAN_BASE + 1..=CMD_FAN_BASE + 3).contains(&id) => {
            let _ = ctx.cmd_tx.send(AppCommand::SetFanMode((id - CMD_FAN_BASE) as u8));
        }
        CMD_DISP_60 => {
            let _ = ctx.cmd_tx.send(AppCommand::SetRefreshRate(60));
        }
        CMD_DISP_MAX => {
            let max_hz = ctx.state.lock().map(|s| s.max_hz).unwrap_or(165);
            let _ = ctx.cmd_tx.send(AppCommand::SetRefreshRate(max_hz));
        }
        CMD_BATT_80 => {
            let _ = ctx.cmd_tx.send(AppCommand::SetBatteryLimit(true));
        }
        CMD_BATT_100 => {
            let _ = ctx.cmd_tx.send(AppCommand::SetBatteryLimit(false));
        }
        id if (CMD_RGB_BASE..CMD_RGB_BASE + 8).contains(&id) => {
            let _ = ctx.cmd_tx.send(AppCommand::SetRgbMode {
                mode: (id - CMD_RGB_BASE) as u8,
                refresh_static: false,
            });
        }
        CMD_KB_ALWAYS_ON => {
            let _ = ctx.cmd_tx.send(AppCommand::SetBacklightTimeout(false));
        }
        CMD_KB_TIMEOUT_30S => {
            let _ = ctx.cmd_tx.send(AppCommand::SetBacklightTimeout(true));
        }
        CMD_OPEN => (ctx.on_show_window)(),
        CMD_EXIT => {
            let _ = ctx.cmd_tx.send(AppCommand::Shutdown);
            // Delete tray icon immediately so no stale icon remains after exit.
            let del = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: tray_hwnd,
                uID: 1,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &del);
            }
            (ctx.on_exit_app)();
        }
        _ => {}
    }
}
