use std::collections::BTreeSet;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, LPARAM, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, PostMessageW, RegisterWindowMessageW, TranslateMessage,
    HWND_BROADCAST, MSG, PM_REMOVE, WM_QUIT,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const STARTUP_TASK_NAME: &str = "PredatorControl";

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

pub fn show_me_message_id() -> u32 {
    unsafe { RegisterWindowMessageW(w!("PREDATOR_CONTROL_RS_SHOW_INSTANCE")) }
}

/// Acquires the single-instance mutex. If another Rust instance is already running,
/// optionally broadcasts WM_SHOWME to focus it and returns None.
pub fn acquire_single_instance(show_existing: bool) -> Option<SingleInstanceGuard> {
    let handle = unsafe {
        CreateMutexW(None, false, w!("PredatorControlRs_Unique_System_Mutex"))
    }
    .ok()?;

    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if show_existing {
            let msg = show_me_message_id();
            if msg != 0 {
                unsafe {
                    let _ = PostMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
                }
            }
        }
        unsafe {
            let _ = CloseHandle(handle);
        }
        return None;
    }

    Some(SingleInstanceGuard { handle })
}

pub fn is_startup_enabled() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe_str = exe.to_string_lossy().to_lowercase();
    let Ok(output) = Command::new("schtasks.exe")
        .args(["/Query", "/TN", STARTUP_TASK_NAME, "/XML"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let xml = String::from_utf8_lossy(&output.stdout).to_lowercase();
    xml.contains(&exe_str)
}

pub fn set_startup_enabled(enable: bool) -> bool {
    remove_legacy_run_key();

    if !enable {
        return run_schtasks(&["/Delete", "/TN", STARTUP_TASK_NAME, "/F"]) == Some(0)
            || !is_startup_enabled();
    }

    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let xml = build_startup_task_xml(&current_windows_user(), &exe.to_string_lossy());
    let xml_path = std::env::temp_dir().join("PredatorControlRsStartup.xml");

    // Task Scheduler XML expects UTF-16LE with BOM.
    let mut utf16_bytes = vec![0xFFu8, 0xFEu8];
    for unit in xml.encode_utf16() {
        utf16_bytes.extend_from_slice(&unit.to_le_bytes());
    }

    if std::fs::write(&xml_path, &utf16_bytes).is_err() {
        return false;
    }

    let xml_arg = xml_path.to_string_lossy().to_string();
    let ok = run_schtasks(&["/Create", "/TN", STARTUP_TASK_NAME, "/XML", &xml_arg, "/F"]) == Some(0);
    let _ = std::fs::remove_file(&xml_path);
    ok
}

fn current_windows_user() -> String {
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    let user = std::env::var("USERNAME").unwrap_or_default();
    if domain.is_empty() {
        user
    } else {
        format!("{domain}\\{user}")
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn build_startup_task_xml(user: &str, exe: &str) -> String {
    let user = xml_escape(user);
    let exe = xml_escape(exe);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts Predator Control at logon with administrator rights.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
      <Delay>PT15S</Delay>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>-hidden</Arguments>
    </Exec>
  </Actions>
</Task>"#
    )
}

fn run_schtasks(args: &[&str]) -> Option<i32> {
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .and_then(|o| o.status.code())
}

fn remove_legacy_run_key() {
    let mut hkey = HKEY::default();
    let res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if res.is_ok() {
        unsafe {
            let _ = RegDeleteValueW(hkey, w!("PredatorControl"));
            let _ = RegCloseKey(hkey);
        }
    }
}

pub fn list_running_executables() -> Vec<String> {
    let mut names = BTreeSet::new();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };

    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    if unsafe { Process32FirstW(snap, &mut entry) }.is_ok() {
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if let Ok(name) = String::from_utf16(&entry.szExeFile[..end])
                && !name.is_empty()
            {
                names.insert(name);
            }
            if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
                break;
            }
        }
    }

    unsafe {
        let _ = CloseHandle(snap);
    }

    names.into_iter().collect()
}

pub fn browse_for_executable() -> Option<String> {
    let mut file_buf = vec![0u16; 512];
    let filter: Vec<u16> = "Executables (*.exe)\0*.exe\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path = PathBuf::from(String::from_utf16_lossy(&file_buf[..end]));
        path.file_name().map(|n| n.to_string_lossy().to_string())
    } else {
        None
    }
}

/// Drains any pending Win32 messages on the current thread (for example, `winit`'s
/// deferred `DESTROY_MSG_ID` posted during `Window::drop` after `run_app_on_demand` exits).
pub fn drain_thread_messages() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message != WM_QUIT {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

/// Hints Windows to trim unused pages from this process's working set immediately.
/// Safe to call when hiding to the system tray to minimize resident RAM footprint.
pub fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("PredatorControl");
    let _ = std::fs::create_dir_all(&dir);
    dir
}
