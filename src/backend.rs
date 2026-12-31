use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::game_sync::{DashboardSnapshot, GameProfile, GameSyncConfig};
use crate::hardware::display;
use crate::hardware::fan_curve::{self, CurvePoint};
use crate::hardware::power::{self, PowerLineDebouncer, PowerLineStatus};
use crate::hardware::wmi::{RgbState, WmiController};
use crate::settings;
use crate::system;
use crate::tray::TrayHandle;

pub const RGB_MODE_NAMES: [&str; 8] = [
    "Static",
    "Breathing",
    "Neon",
    "Wave",
    "Shifting",
    "Zoom",
    "Meteor",
    "Twinkling",
];

pub const AC_PROFILE_VALUES: [u8; 5] = [0xFF, 0x00, 0x01, 0x04, 0x05];
pub const BATTERY_PROFILE_VALUES: [u8; 4] = [0xFF, 0x00, 0x01, 0x06];

#[derive(Debug, Clone)]
pub struct AppState {
    pub cpu_temp: i32,
    pub gpu_temp: i32,
    pub cpu_rpm: i32,
    pub gpu_rpm: i32,
    pub is_plugged_in: Option<bool>,

    pub power_mode: u8,
    pub auto_power_ac: usize,
    pub auto_power_battery: usize,

    pub fan_mode: u8,
    pub auto_fan_ac: usize,
    pub auto_fan_battery: usize,
    pub cpu_fan_speed: u8,
    pub gpu_fan_speed: u8,
    pub fan_curve_enabled: bool,
    pub cpu_curve: Vec<CurvePoint>,
    pub gpu_curve: Vec<CurvePoint>,
    pub fan_curve_apply_status: Option<(bool, Instant)>,

    pub current_hz: u32,
    pub max_hz: u32,

    pub battery_control_supported: bool,
    pub battery_limit_enabled: bool,

    pub startup_enabled: bool,
    pub startup_error: Option<String>,

    pub rgb_mode: u8,
    pub brightness: u8,
    pub rgb_speed: u8,
    pub rgb_color: [u8; 3],
    pub custom_colors: [[u8; 3]; 16],

    pub backlight_timeout_supported: bool,
    pub backlight_timeout_30s: bool,

    pub game_sync: GameSyncConfig,
    pub active_game_name: Option<String>,
}

impl Default for AppState {
    fn default() -> Self {
        let saved = settings::load_all();
        let max_hz = display::get_max_refresh_rate();
        let current_hz = display::get_current_refresh_rate();
        Self {
            cpu_temp: 0,
            gpu_temp: 0,
            cpu_rpm: 0,
            gpu_rpm: 0,
            is_plugged_in: None,
            power_mode: saved.power,
            auto_power_ac: saved.auto_power_ac,
            auto_power_battery: saved.auto_power_battery,
            fan_mode: saved.fan,
            auto_fan_ac: saved.auto_fan_ac,
            auto_fan_battery: saved.auto_fan_battery,
            cpu_fan_speed: saved.fan_speed_cpu,
            gpu_fan_speed: saved.fan_speed_gpu,
            fan_curve_enabled: saved.fan_curve_enabled && saved.fan == 0x03,
            cpu_curve: saved.cpu_curve,
            gpu_curve: saved.gpu_curve,
            fan_curve_apply_status: None,
            current_hz,
            max_hz,
            battery_control_supported: false,
            battery_limit_enabled: saved.battery_limit,
            startup_enabled: false,
            startup_error: None,
            rgb_mode: saved.rgb_mode,
            brightness: saved.brightness,
            rgb_speed: saved.rgb_speed,
            rgb_color: [saved.rgb_r, saved.rgb_g, saved.rgb_b],
            custom_colors: saved.custom_colors,
            backlight_timeout_supported: false,
            backlight_timeout_30s: saved.backlight_timeout.unwrap_or(false),
            game_sync: GameSyncConfig::load(),
            active_game_name: None,
        }
    }
}

impl AppState {
    pub fn power_label(&self) -> &'static str {
        match self.power_mode {
            0x00 => "Silent",
            0x04 => "Performance",
            0x05 => "Turbo",
            0x06 => "Eco",
            _ => "Balanced",
        }
    }

    pub fn fan_label(&self) -> &'static str {
        match self.fan_mode {
            0x02 => "Max",
            0x03 => "Custom",
            _ => "Auto",
        }
    }
}

#[derive(Debug, Clone)]
pub enum AppCommand {
    SetPowerMode(u8),
    SetAutoPowerAc(usize),
    SetAutoPowerBattery(usize),
    SetFanMode(u8),
    SetAutoFanAc(usize),
    SetAutoFanBattery(usize),
    SetCpuFanSpeed(u8),
    SetGpuFanSpeed(u8),
    SetFanCurveEnabled(bool),
    ApplyFanCurves {
        cpu: Vec<CurvePoint>,
        gpu: Vec<CurvePoint>,
    },
    SetRefreshRate(u32),
    SetBatteryLimit(bool),
    SetStartupEnabled(bool),
    SetRgbMode {
        mode: u8,
        refresh_static: bool,
    },
    SetRgbColor {
        color: [u8; 3],
        custom_colors: [[u8; 3]; 16],
    },
    SaveCustomColors([[u8; 3]; 16]),
    SetBrightness(u8),
    SetRgbSpeed(u8),
    SetBacklightTimeout(bool),
    SetGameSyncEnabled(bool),
    UpsertGameProfile(GameProfile),
    RemoveGameProfile(String),
    RefreshTelemetry,
    PowerLineChanged,
    ResumeFromSleep,
    Shutdown,
}

pub fn map_rgb_speed(slider_pct: u8) -> u8 {
    (((slider_pct as f64) * 9.0 / 100.0).round() as i32).clamp(1, 9) as u8
}

pub fn spawn_backend(
    state: Arc<Mutex<AppState>>,
    tray: Arc<Mutex<Option<TrayHandle>>>,
    is_dashboard_open: Arc<AtomicBool>,
    on_state_changed: Arc<dyn Fn() + Send + Sync>,
) -> Sender<AppCommand> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut worker = BackendWorker::new(state, tray, is_dashboard_open, on_state_changed);
        worker.initialize();
        worker.run_loop(rx);
    });
    tx
}

struct BackendWorker {
    wmi: WmiController,
    state: Arc<Mutex<AppState>>,
    tray: Arc<Mutex<Option<TrayHandle>>>,
    is_dashboard_open: Arc<AtomicBool>,
    on_state_changed: Arc<dyn Fn() + Send + Sync>,
    debouncer: PowerLineDebouncer,
    last_curve_cpu: i32,
    last_curve_gpu: i32,
    last_battery_watchdog: Instant,
    last_tooltip: String,
    is_game_sync_overriding: bool,
    active_game_exe: Option<String>,
    pre_game_snapshot: Option<DashboardSnapshot>,
}

impl BackendWorker {
    fn new(
        state: Arc<Mutex<AppState>>,
        tray: Arc<Mutex<Option<TrayHandle>>>,
        is_dashboard_open: Arc<AtomicBool>,
        on_state_changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            wmi: WmiController::new(),
            state,
            tray,
            is_dashboard_open,
            on_state_changed,
            debouncer: PowerLineDebouncer::default(),
            last_curve_cpu: -1,
            last_curve_gpu: -1,
            last_battery_watchdog: Instant::now(),
            last_tooltip: String::new(),
            is_game_sync_overriding: false,
            active_game_exe: None,
            pre_game_snapshot: None,
        }
    }

    fn notify_ui(&self) {
        if self.is_dashboard_open.load(Ordering::Relaxed) {
            (self.on_state_changed)();
        }
    }

    fn telemetry_interval(&self) -> Duration {
        if self.is_dashboard_open.load(Ordering::Relaxed) {
            return Duration::from_secs(2);
        }
        let curve_active = self
            .state
            .lock()
            .map(|st| st.fan_curve_enabled && st.fan_mode == 0x03)
            .unwrap_or(false);
        if curve_active {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(5)
        }
    }

    fn game_sync_active(&self) -> bool {
        self.state
            .lock()
            .map(|st| st.game_sync.enabled && !st.game_sync.profiles.is_empty())
            .unwrap_or(false)
    }

    fn initialize(&mut self) {
        let saved = settings::load_all();

        // Preload saved custom fan speeds before entering Custom mode so fans don't blip to 50%.
        self.wmi.custom_cpu_fan_speed = saved.fan_speed_cpu;
        self.wmi.custom_gpu_fan_speed = saved.fan_speed_gpu;

        // Apply saved power & fan modes
        self.apply_power_mode(saved.power, false);
        let fan_mode = match saved.fan {
            0x02 => 0x02,
            0x03 => 0x03,
            _ => 0x01,
        };
        self.apply_fan_mode(fan_mode, false);

        if fan_mode == 0x03 && saved.fan_curve_enabled {
            let cpu_t = self.wmi.cpu_temp();
            let gpu_t = self.wmi.gpu_temp();
            let cpu_sp = fan_curve::interpolate(&saved.cpu_curve, cpu_t).clamp(10, 100) as u8;
            let gpu_sp = fan_curve::interpolate(&saved.gpu_curve, gpu_t).clamp(10, 100) as u8;
            let _ = self.wmi.set_fan_speed(cpu_sp, gpu_sp);
            self.last_curve_cpu = cpu_sp as i32;
            self.last_curve_gpu = gpu_sp as i32;
            if let Ok(mut st) = self.state.lock() {
                st.cpu_fan_speed = cpu_sp;
                st.gpu_fan_speed = gpu_sp;
            }
        }

        // Apply saved RGB mode with Static refresh latch
        self.apply_rgb_mode(saved.rgb_mode, true, false);

        // Probe & sync native APGeAction keyboard backlight timeout
        if let Some(live_timeout) = self.wmi.get_keyboard_backlight_timeout_state() {
            let target = match saved.backlight_timeout {
                Some(saved_val) => {
                    let _ = self.wmi.set_keyboard_backlight_timeout(saved_val);
                    saved_val
                }
                None => live_timeout.is_timeout_enabled(),
            };
            if let Ok(mut st) = self.state.lock() {
                st.backlight_timeout_supported = true;
                st.backlight_timeout_30s = target;
            }
        } else if let Ok(mut st) = self.state.lock() {
            st.backlight_timeout_supported = false;
            st.backlight_timeout_30s = false;
        }

        // Probe & sync battery charge limit
        let batt_supported = self.wmi.is_battery_control_supported();
        if batt_supported {
            let _ = self.wmi.set_battery_charge_limit(saved.battery_limit);
        }
        if let Ok(mut st) = self.state.lock() {
            st.battery_control_supported = batt_supported;
            st.battery_limit_enabled = batt_supported && saved.battery_limit;
            st.startup_enabled = system::is_startup_enabled();
        }

        self.poll_telemetry();
        self.notify_ui();
        system::trim_working_set();
    }

    fn run_loop(&mut self, rx: Receiver<AppCommand>) {
        let mut last_telemetry = Instant::now();
        let mut last_game_sync = Instant::now();

        loop {
            let now = Instant::now();
            let mut next_wake = last_telemetry + self.telemetry_interval();
            if self.game_sync_active() {
                let next_gs = last_game_sync + Duration::from_secs(3);
                if next_gs < next_wake {
                    next_wake = next_gs;
                }
            }
            let wait = next_wake.saturating_duration_since(now);

            match rx.recv_timeout(wait) {
                Ok(AppCommand::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(cmd) => {
                    let mut should_exit = false;
                    self.handle_command(cmd, &mut last_telemetry);
                    while let Ok(next_cmd) = rx.try_recv() {
                        if matches!(next_cmd, AppCommand::Shutdown) {
                            should_exit = true;
                            break;
                        }
                        self.handle_command(next_cmd, &mut last_telemetry);
                    }
                    if should_exit {
                        break;
                    }
                    self.notify_ui();
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }

            if last_telemetry.elapsed() >= self.telemetry_interval() {
                last_telemetry = Instant::now();
                self.poll_telemetry();
                self.notify_ui();
            }

            if self.game_sync_active() && last_game_sync.elapsed() >= Duration::from_secs(3) {
                last_game_sync = Instant::now();
                self.poll_game_sync();
            }
        }
    }

    fn handle_command(&mut self, cmd: AppCommand, last_telemetry: &mut Instant) {
        match cmd {
            AppCommand::SetPowerMode(mode) => self.apply_power_mode(mode, true),
            AppCommand::SetAutoPowerAc(idx) => {
                if let Ok(mut st) = self.state.lock() {
                    st.auto_power_ac = idx;
                }
                if !self.is_game_sync_overriding {
                    settings::set_int("AutoPowerAC", idx as i32);
                }
                if self.debouncer.current == Some(true) {
                    self.apply_power_rules(true);
                }
            }
            AppCommand::SetAutoPowerBattery(idx) => {
                if let Ok(mut st) = self.state.lock() {
                    st.auto_power_battery = idx;
                }
                if !self.is_game_sync_overriding {
                    settings::set_int("AutoPowerBattery", idx as i32);
                }
                if self.debouncer.current == Some(false) {
                    self.apply_power_rules(false);
                }
            }
            AppCommand::SetFanMode(mode) => self.apply_fan_mode(mode, true),
            AppCommand::SetAutoFanAc(idx) => {
                if let Ok(mut st) = self.state.lock() {
                    st.auto_fan_ac = idx;
                }
                if !self.is_game_sync_overriding {
                    settings::set_int("AutoFanAC", idx as i32);
                }
                if self.debouncer.current == Some(true) {
                    self.apply_fan_rules(true);
                }
            }
            AppCommand::SetAutoFanBattery(idx) => {
                if let Ok(mut st) = self.state.lock() {
                    st.auto_fan_battery = idx;
                }
                if !self.is_game_sync_overriding {
                    settings::set_int("AutoFanBattery", idx as i32);
                }
                if self.debouncer.current == Some(false) {
                    self.apply_fan_rules(false);
                }
            }
            AppCommand::SetCpuFanSpeed(speed) => {
                let speed = speed.clamp(10, 100);
                let _ = self.wmi.set_cpu_fan_speed(speed);
                if let Ok(mut st) = self.state.lock() {
                    st.cpu_fan_speed = speed;
                }
                if !self.is_game_sync_overriding {
                    settings::set_int("FanSpeedCpu", speed as i32);
                    self.save_fan_speed_for_profile("Cpu", speed);
                }
            }
            AppCommand::SetGpuFanSpeed(speed) => {
                let speed = speed.clamp(10, 100);
                let _ = self.wmi.set_gpu_fan_speed(speed);
                if let Ok(mut st) = self.state.lock() {
                    st.gpu_fan_speed = speed;
                }
                if !self.is_game_sync_overriding {
                    settings::set_int("FanSpeedGpu", speed as i32);
                    self.save_fan_speed_for_profile("Gpu", speed);
                }
            }
            AppCommand::SetFanCurveEnabled(enabled) => {
                self.last_curve_cpu = -1;
                self.last_curve_gpu = -1;
                let (cpu_sp, gpu_sp) = {
                    let mut st = self.state.lock().unwrap();
                    st.fan_curve_enabled = enabled;
                    (st.cpu_fan_speed, st.gpu_fan_speed)
                };
                if !self.is_game_sync_overriding {
                    settings::set_int("FanCurveEnabled", if enabled { 1 } else { 0 });
                }
                if enabled {
                    self.apply_fan_curve();
                } else {
                    let _ = self.wmi.set_fan_speed(cpu_sp, gpu_sp);
                }
            }
            AppCommand::ApplyFanCurves { cpu, gpu } => {
                let cpu = fan_curve::normalize(Some(&cpu));
                let gpu = fan_curve::normalize(Some(&gpu));
                let (cpu_t, gpu_t) = {
                    let st = self.state.lock().unwrap();
                    (st.cpu_temp, st.gpu_temp)
                };
                let cpu_sp = fan_curve::interpolate(&cpu, cpu_t).clamp(10, 100) as u8;
                let gpu_sp = fan_curve::interpolate(&gpu, gpu_t).clamp(10, 100) as u8;
                let ok = self.wmi.set_cpu_fan_speed(cpu_sp) && self.wmi.set_gpu_fan_speed(gpu_sp);

                if let Ok(mut st) = self.state.lock() {
                    st.cpu_curve = cpu.clone();
                    st.gpu_curve = gpu.clone();
                    if ok {
                        st.fan_curve_enabled = true;
                        st.cpu_fan_speed = cpu_sp;
                        st.gpu_fan_speed = gpu_sp;
                    }
                    st.fan_curve_apply_status = Some((ok, Instant::now()));
                }
                if ok {
                    self.last_curve_cpu = cpu_sp as i32;
                    self.last_curve_gpu = gpu_sp as i32;
                    settings::save_curve("CpuCurve", &cpu);
                    settings::save_curve("GpuCurve", &gpu);
                    settings::set_int("FanCurveEnabled", 1);
                }
            }
            AppCommand::SetRefreshRate(hz) => {
                if display::set_refresh_rate(hz)
                    && let Ok(mut st) = self.state.lock()
                {
                    st.current_hz = hz;
                }
            }
            AppCommand::SetBatteryLimit(limit) => {
                if self.wmi.set_battery_charge_limit(limit) {
                    if let Ok(mut st) = self.state.lock() {
                        st.battery_limit_enabled = limit;
                    }
                    if !self.is_game_sync_overriding {
                        settings::set_int("BatteryLimit", if limit { 1 } else { 0 });
                    }
                }
            }
            AppCommand::SetStartupEnabled(wanted) => {
                let ok = system::set_startup_enabled(wanted) && system::is_startup_enabled() == wanted;
                if let Ok(mut st) = self.state.lock() {
                    if ok {
                        st.startup_enabled = wanted;
                        st.startup_error = None;
                    } else {
                        st.startup_enabled = !wanted;
                        st.startup_error = Some(if wanted {
                            "Could not create startup scheduled task (run as Administrator).".into()
                        } else {
                            "Could not remove startup scheduled task.".into()
                        });
                    }
                }
            }
            AppCommand::SetRgbMode { mode, refresh_static } => {
                self.apply_rgb_mode(mode.min(7), refresh_static, true);
            }
            AppCommand::SetRgbColor { color, custom_colors } => {
                if let Ok(mut st) = self.state.lock() {
                    st.rgb_color = color;
                    st.custom_colors = custom_colors;
                }
                settings::save_custom_colors(&custom_colors);
                self.apply_rgb_mode(0, true, true);
            }
            AppCommand::SaveCustomColors(custom_colors) => {
                if let Ok(mut st) = self.state.lock() {
                    st.custom_colors = custom_colors;
                }
                settings::save_custom_colors(&custom_colors);
            }
            AppCommand::SetBrightness(val) => {
                let val = val.min(100);
                self.wmi.set_brightness(val);
                if let Ok(mut st) = self.state.lock() {
                    st.brightness = val;
                }
                if !self.is_game_sync_overriding {
                    settings::set_int("Brightness", val as i32);
                }
            }
            AppCommand::SetRgbSpeed(val) => {
                let val = val.clamp(1, 100);
                self.wmi.set_speed(map_rgb_speed(val));
                if let Ok(mut st) = self.state.lock() {
                    st.rgb_speed = val;
                }
                if !self.is_game_sync_overriding {
                    settings::set_int("RGB_Speed", val as i32);
                }
            }
            AppCommand::SetBacklightTimeout(off_30s) => {
                if self.wmi.set_keyboard_backlight_timeout(off_30s) {
                    if let Ok(mut st) = self.state.lock() {
                        st.backlight_timeout_30s = off_30s;
                    }
                    if !self.is_game_sync_overriding {
                        settings::set_int("RGB_BacklightTimeout", if off_30s { 1 } else { 0 });
                    }
                }
            }
            AppCommand::SetGameSyncEnabled(enabled) => {
                let mut restore_snap = None;
                if let Ok(mut st) = self.state.lock() {
                    st.game_sync.enabled = enabled;
                    st.game_sync.save();
                    if !enabled && self.active_game_exe.is_some() {
                        st.active_game_name = None;
                        self.active_game_exe = None;
                        restore_snap = self.pre_game_snapshot.take();
                    }
                }
                if let Some(snap) = restore_snap {
                    self.restore_snapshot(&snap, false);
                }
            }
            AppCommand::UpsertGameProfile(profile) => {
                if let Ok(mut st) = self.state.lock() {
                    st.game_sync.upsert(profile);
                }
            }
            AppCommand::RemoveGameProfile(exe) => {
                let mut restore_snap = None;
                if let Ok(mut st) = self.state.lock() {
                    st.game_sync.remove(&exe);
                    if self
                        .active_game_exe
                        .as_deref()
                        .is_some_and(|a| a.eq_ignore_ascii_case(&exe))
                    {
                        st.active_game_name = None;
                        self.active_game_exe = None;
                        restore_snap = self.pre_game_snapshot.take();
                    }
                }
                if let Some(snap) = restore_snap {
                    self.restore_snapshot(&snap, false);
                }
            }
            AppCommand::RefreshTelemetry => {
                self.poll_telemetry();
                *last_telemetry = Instant::now();
            }
            AppCommand::PowerLineChanged => {
                self.check_power_line(true);
            }
            AppCommand::ResumeFromSleep => self.resync_after_resume(),
            AppCommand::Shutdown => {}
        }
    }

    fn apply_power_mode(&mut self, mode: u8, remember: bool) {
        let _ = self.wmi.set_power_mode(mode);
        if let Ok(mut st) = self.state.lock() {
            st.power_mode = mode;
        }
        if remember && !self.is_game_sync_overriding {
            settings::set_int("Power", mode as i32);
        }
    }

    fn apply_fan_mode(&mut self, mode: u8, remember: bool) {
        let _ = self.wmi.set_fan_behavior(mode);
        if mode != 0x03 {
            self.last_curve_cpu = -1;
            self.last_curve_gpu = -1;
        }
        if let Ok(mut st) = self.state.lock() {
            st.fan_mode = mode;
        }
        if remember && !self.is_game_sync_overriding {
            settings::set_int("Fan", mode as i32);
        }
    }

    fn apply_rgb_mode(&mut self, mode: u8, refresh_static: bool, remember: bool) {
        let (color, brightness, speed_pct) = {
            let mut st = self.state.lock().unwrap();
            st.rgb_mode = mode;
            (st.rgb_color, st.brightness, st.rgb_speed)
        };
        let rgb = RgbState {
            mode,
            r: color[0],
            g: color[1],
            b: color[2],
            brightness,
            speed: map_rgb_speed(speed_pct),
            direction: 0,
        };
        self.wmi.set_rgb_mode(rgb, refresh_static);

        if remember && !self.is_game_sync_overriding {
            settings::set_int("RGB_Mode", mode as i32);
            if mode == 0 {
                settings::set_int("RGB_R", color[0] as i32);
                settings::set_int("RGB_G", color[1] as i32);
                settings::set_int("RGB_B", color[2] as i32);
            }
        }
    }

    fn check_power_line(&mut self, confirm_with_recheck: bool) -> Option<bool> {
        let prev_plugged = self.debouncer.current;
        let mut confirmed = self.debouncer.update(power::get_power_line_status());
        if confirm_with_recheck && confirmed == prev_plugged {
            thread::sleep(Duration::from_millis(150));
            confirmed = self.debouncer.update(power::get_power_line_status());
        }
        if confirmed != prev_plugged
            && let Some(plugged_in) = confirmed
        {
            self.apply_power_rules(plugged_in);
        }
        if let Ok(mut st) = self.state.lock() {
            st.is_plugged_in = confirmed;
        }
        confirmed
    }

    fn poll_telemetry(&mut self) {
        let confirmed = self.check_power_line(false);
        let dashboard_open = self.is_dashboard_open.load(Ordering::Relaxed);

        let cpu_temp = self.wmi.cpu_temp();
        let gpu_temp = self.wmi.gpu_temp();
        // Skip fan RPM WMI calls while hidden in the tray since RPM is only shown on the dashboard.
        let (cpu_rpm, gpu_rpm) = if dashboard_open {
            (self.wmi.cpu_fan_rpm(), self.wmi.gpu_fan_rpm())
        } else {
            (0, 0)
        };

        let (batt_supported, batt_enabled) = if let Ok(mut st) = self.state.lock() {
            st.cpu_temp = cpu_temp;
            st.gpu_temp = gpu_temp;
            if dashboard_open {
                st.cpu_rpm = cpu_rpm;
                st.gpu_rpm = gpu_rpm;
            }
            st.is_plugged_in = confirmed;
            (st.battery_control_supported, st.battery_limit_enabled)
        } else {
            (false, false)
        };

        // Update system tray hover tooltip only when text actually changed.
        let cpu_txt = if cpu_temp > 0 { format!("{cpu_temp}°C") } else { "N/A".into() };
        let gpu_txt = if gpu_temp > 0 { format!("{gpu_temp}°C") } else { "N/A".into() };
        let tip = format!("Predator Control\nCPU: {cpu_txt}  GPU: {gpu_txt}");
        if tip != self.last_tooltip {
            self.last_tooltip = tip.clone();
            if let Ok(guard) = self.tray.lock()
                && let Some(tray) = guard.as_ref()
            {
                tray.update_tooltip(tip);
            }
        }

        self.apply_fan_curve();

        if self.last_battery_watchdog.elapsed() >= Duration::from_secs(30) {
            self.last_battery_watchdog = Instant::now();
            if batt_supported && batt_enabled && self.wmi.get_battery_charge_limit() == Some(false) {
                let _ = self.wmi.set_battery_charge_limit(true);
            }
        }
    }

    fn apply_fan_curve(&mut self) {
        let (enabled, fan_mode, cpu_t, gpu_t, cpu_curve, gpu_curve) = {
            let st = self.state.lock().unwrap();
            (
                st.fan_curve_enabled,
                st.fan_mode,
                st.cpu_temp,
                st.gpu_temp,
                st.cpu_curve.clone(),
                st.gpu_curve.clone(),
            )
        };
        if !enabled || fan_mode != 0x03 || (cpu_t <= 0 && gpu_t <= 0) {
            return;
        }

        let cpu_speed = fan_curve::interpolate(&cpu_curve, cpu_t).clamp(10, 100);
        let gpu_speed = fan_curve::interpolate(&gpu_curve, gpu_t).clamp(10, 100);

        if cpu_speed != self.last_curve_cpu {
            let _ = self.wmi.set_cpu_fan_speed(cpu_speed as u8);
            self.last_curve_cpu = cpu_speed;
            if let Ok(mut st) = self.state.lock() {
                st.cpu_fan_speed = cpu_speed as u8;
            }
        }
        if gpu_speed != self.last_curve_gpu {
            let _ = self.wmi.set_gpu_fan_speed(gpu_speed as u8);
            self.last_curve_gpu = gpu_speed;
            if let Ok(mut st) = self.state.lock() {
                st.gpu_fan_speed = gpu_speed as u8;
            }
        }
    }

    fn apply_power_rules(&mut self, plugged_in: bool) {
        let (ac_idx, bat_idx, cur_power) = {
            let st = self.state.lock().unwrap();
            (st.auto_power_ac, st.auto_power_battery, st.power_mode)
        };

        if plugged_in {
            if ac_idx > 0 && ac_idx < AC_PROFILE_VALUES.len() {
                self.apply_power_mode(AC_PROFILE_VALUES[ac_idx], true);
            } else if cur_power == 0x06 {
                self.apply_power_mode(0x01, true);
            }
        } else if bat_idx > 0 && bat_idx < BATTERY_PROFILE_VALUES.len() {
            self.apply_power_mode(BATTERY_PROFILE_VALUES[bat_idx], true);
        } else if cur_power == 0x04 || cur_power == 0x05 {
            self.apply_power_mode(0x01, true);
        }

        self.apply_fan_rules(plugged_in);
    }

    fn apply_fan_rules(&mut self, plugged_in: bool) {
        let (idx, curve_enabled, cur_cpu, cur_gpu) = {
            let st = self.state.lock().unwrap();
            (
                if plugged_in { st.auto_fan_ac } else { st.auto_fan_battery },
                st.fan_curve_enabled,
                st.cpu_fan_speed,
                st.gpu_fan_speed,
            )
        };
        if idx == 0 {
            return;
        }
        let fan_mode = match idx {
            1 => 0x01,
            2 => 0x02,
            _ => 0x03,
        };
        self.last_curve_cpu = -1;
        self.last_curve_gpu = -1;
        self.apply_fan_mode(fan_mode, true);

        if fan_mode == 0x03 && !curve_enabled {
            let suffix = if plugged_in { "AC" } else { "Battery" };
            let cpu_sp = settings::get_int(&format!("FanSpeedCpu{suffix}"), cur_cpu as i32, 10, 100) as u8;
            let gpu_sp = settings::get_int(&format!("FanSpeedGpu{suffix}"), cur_gpu as i32, 10, 100) as u8;
            let _ = self.wmi.set_fan_speed(cpu_sp, gpu_sp);
            if let Ok(mut st) = self.state.lock() {
                st.cpu_fan_speed = cpu_sp;
                st.gpu_fan_speed = gpu_sp;
            }
        }
    }

    fn save_fan_speed_for_profile(&self, fan: &str, value: u8) {
        let (plugged, ac_fan, bat_fan) = {
            let st = self.state.lock().unwrap();
            (st.is_plugged_in, st.auto_fan_ac, st.auto_fan_battery)
        };
        if plugged == Some(true) && ac_fan == 3 {
            settings::set_int(&format!("FanSpeed{fan}AC"), value as i32);
        } else if plugged == Some(false) && bat_fan == 3 {
            settings::set_int(&format!("FanSpeed{fan}Battery"), value as i32);
        }
    }

    fn capture_snapshot(&self) -> DashboardSnapshot {
        let st = self.state.lock().unwrap();
        DashboardSnapshot {
            power_mode: st.power_mode,
            fan_mode: st.fan_mode,
            cpu_fan_speed: st.cpu_fan_speed,
            gpu_fan_speed: st.gpu_fan_speed,
            fan_curve_was_enabled: st.fan_curve_enabled,
            refresh_rate: st.current_hz,
            battery_limit: st.battery_limit_enabled,
            rgb_mode: st.rgb_mode,
            rgb_brightness: st.brightness,
            rgb_speed: st.rgb_speed,
            rgb_r: st.rgb_color[0],
            rgb_g: st.rgb_color[1],
            rgb_b: st.rgb_color[2],
            backlight_timeout: st.backlight_timeout_supported.then_some(st.backlight_timeout_30s),
        }
    }

    fn restore_snapshot(&mut self, snap: &DashboardSnapshot, skip_rgb: bool) {
        self.is_game_sync_overriding = true;

        self.apply_power_mode(snap.power_mode, false);
        self.apply_fan_mode(snap.fan_mode, false);

        if snap.fan_mode == 0x03 {
            if let Ok(mut st) = self.state.lock() {
                st.fan_curve_enabled = snap.fan_curve_was_enabled;
                st.cpu_fan_speed = snap.cpu_fan_speed;
                st.gpu_fan_speed = snap.gpu_fan_speed;
            }
            if !snap.fan_curve_was_enabled {
                let _ = self.wmi.set_fan_speed(snap.cpu_fan_speed, snap.gpu_fan_speed);
            }
        }

        if snap.refresh_rate > 0 && display::set_refresh_rate(snap.refresh_rate)
            && let Ok(mut st) = self.state.lock()
        {
            st.current_hz = snap.refresh_rate;
        }

        if self.wmi.set_battery_charge_limit(snap.battery_limit)
            && let Ok(mut st) = self.state.lock()
        {
            st.battery_limit_enabled = snap.battery_limit;
        }

        if !skip_rgb {
            thread::sleep(Duration::from_millis(500));
            if let Ok(mut st) = self.state.lock() {
                st.rgb_mode = snap.rgb_mode;
                st.brightness = snap.rgb_brightness;
                st.rgb_speed = snap.rgb_speed;
                st.rgb_color = [snap.rgb_r, snap.rgb_g, snap.rgb_b];
            }
            self.apply_rgb_mode(snap.rgb_mode, snap.rgb_mode == 0, false);
        }

        if let Some(timeout_30s) = snap.backlight_timeout {
            let _ = self.wmi.set_keyboard_backlight_timeout(timeout_30s);
        }

        self.is_game_sync_overriding = false;
    }

    fn apply_game_profile(&mut self, profile: &GameProfile) {
        self.pre_game_snapshot = Some(self.capture_snapshot());
        self.is_game_sync_overriding = true;

        self.apply_power_mode(profile.power_mode, false);
        self.apply_fan_mode(profile.fan_mode, false);

        if profile.fan_mode == 0x03 {
            if let Ok(mut st) = self.state.lock() {
                st.fan_curve_enabled = false;
            }
            if profile.cpu_fan_speed >= 10 {
                let sp = profile.cpu_fan_speed.clamp(10, 100) as u8;
                let _ = self.wmi.set_cpu_fan_speed(sp);
                if let Ok(mut st) = self.state.lock() {
                    st.cpu_fan_speed = sp;
                }
            }
            if profile.gpu_fan_speed >= 10 {
                let sp = profile.gpu_fan_speed.clamp(10, 100) as u8;
                let _ = self.wmi.set_gpu_fan_speed(sp);
                if let Ok(mut st) = self.state.lock() {
                    st.gpu_fan_speed = sp;
                }
            }
        }

        if profile.refresh_rate > 0 {
            let hz = profile.refresh_rate as u32;
            if display::set_refresh_rate(hz)
                && let Ok(mut st) = self.state.lock()
            {
                st.current_hz = hz;
            }
        }

        if profile.battery_limit >= 0 {
            let lim = profile.battery_limit == 1;
            if self.wmi.set_battery_charge_limit(lim)
                && let Ok(mut st) = self.state.lock()
            {
                st.battery_limit_enabled = lim;
            }
        }

        if profile.rgb_mode >= 0 {
            thread::sleep(Duration::from_millis(500));
            let mode = profile.rgb_mode.clamp(0, 7) as u8;
            if let Ok(mut st) = self.state.lock() {
                st.rgb_mode = mode;
                if profile.rgb_brightness >= 0 {
                    st.brightness = profile.rgb_brightness.clamp(0, 100) as u8;
                }
                if profile.rgb_speed >= 0 {
                    st.rgb_speed = profile.rgb_speed.clamp(1, 100) as u8;
                }
                if profile.rgb_r >= 0 && profile.rgb_g >= 0 && profile.rgb_b >= 0 {
                    st.rgb_color = [
                        profile.rgb_r.clamp(0, 255) as u8,
                        profile.rgb_g.clamp(0, 255) as u8,
                        profile.rgb_b.clamp(0, 255) as u8,
                    ];
                }
            }
            self.apply_rgb_mode(mode, mode == 0, false);
        }

        self.is_game_sync_overriding = false;
    }

    fn poll_game_sync(&mut self) {
        let (enabled, profiles) = {
            let st = self.state.lock().unwrap();
            (st.game_sync.enabled, st.game_sync.profiles.clone())
        };
        if !enabled || profiles.is_empty() {
            return;
        }

        let running = system::list_running_executables();

        if let Some(active_exe) = self.active_game_exe.clone() {
            let still_running = running.iter().any(|r| r.eq_ignore_ascii_case(&active_exe));
            if !still_running {
                self.active_game_exe = None;
                if let Ok(mut st) = self.state.lock() {
                    st.active_game_name = None;
                }
                if let Some(snap) = self.pre_game_snapshot.take() {
                    self.restore_snapshot(&snap, false);
                }
                self.notify_ui();
            }
        } else {
            for profile in &profiles {
                if running
                    .iter()
                    .any(|r| r.eq_ignore_ascii_case(&profile.executable_name))
                {
                    self.active_game_exe = Some(profile.executable_name.clone());
                    if let Ok(mut st) = self.state.lock() {
                        st.active_game_name = Some(if profile.display_name.is_empty() {
                            profile.executable_name.clone()
                        } else {
                            profile.display_name.clone()
                        });
                    }
                    self.apply_game_profile(profile);
                    self.notify_ui();
                    break;
                }
            }
        }
    }

    fn resync_after_resume(&mut self) {
        self.debouncer.reset();
        self.last_curve_cpu = -1;
        self.last_curve_gpu = -1;
        self.wmi.reset_connection();

        let snap = self.capture_snapshot();
        thread::sleep(Duration::from_secs(3));

        let on_battery = power::get_power_line_status() != PowerLineStatus::Online;
        self.restore_snapshot(&snap, on_battery);
        self.notify_ui();
    }
}
