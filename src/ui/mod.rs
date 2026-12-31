pub mod fan_curve_ui;
pub mod game_sync_ui;
pub mod widgets;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, PostMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOP, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOW, WM_CLOSE,
};

use crate::backend::{AppCommand, AppState, RGB_MODE_NAMES};
use crate::tray::TrayHandle;
use crate::ui::fan_curve_ui::FanCurvePane;
use crate::ui::game_sync_ui::GameSyncPane;
use crate::ui::widgets::{
    activity_bar_button, apply_vscode_theme, bold_font, color_swatch_button, hairline_divider,
    metric_box, panel_box, section_title, setting_row, temp_color, vscode_button,
    vscode_primary_button, vscode_slider, vscode_toggle, ActivityIcon, BG_CHROME, BG_EDITOR,
    BG_INPUT, BORDER_CONTROL, BORDER_HAIRLINE, CPU_COLOR, GPU_COLOR, STATUS_GREEN, STATUS_RED,
    STATUS_YELLOW, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, VSCODE_BLUE_BRIGHT,
};

const AC_POWER_LABELS: [&str; 5] = ["Don't Change", "Quiet", "Balanced", "Perf", "Turbo"];
const BAT_POWER_LABELS: [&str; 4] = ["Don't Change", "Quiet", "Balanced", "Eco"];
const AUTO_FAN_LABELS: [&str; 4] = ["Don't Change", "Auto", "Max", "Custom"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorkbenchTab {
    Performance,
    FanCurves,
    Keyboard,
    GameSync,
    System,
}

impl WorkbenchTab {
    const ALL: [Self; 5] = [
        Self::Performance,
        Self::FanCurves,
        Self::Keyboard,
        Self::GameSync,
        Self::System,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::FanCurves => "Fan Curves",
            Self::Keyboard => "Keyboard RGB",
            Self::GameSync => "Game Sync",
            Self::System => "System",
        }
    }

    fn icon(self) -> ActivityIcon {
        match self {
            Self::Performance => ActivityIcon::Performance,
            Self::FanCurves => ActivityIcon::FanCurves,
            Self::Keyboard => ActivityIcon::Keyboard,
            Self::GameSync => ActivityIcon::GameSync,
            Self::System => ActivityIcon::System,
        }
    }
}

pub struct SharedWindowSignals {
    pub show_requested: AtomicBool,
    pub exit_requested: AtomicBool,
    hwnd_raw: AtomicUsize,
    pub egui_ctx: Mutex<Option<egui::Context>>,
}

impl SharedWindowSignals {
    pub fn new() -> Self {
        Self {
            show_requested: AtomicBool::new(false),
            exit_requested: AtomicBool::new(false),
            hwnd_raw: AtomicUsize::new(0),
            egui_ctx: Mutex::new(None),
        }
    }

    pub fn set_hwnd(&self, hwnd: usize) {
        self.hwnd_raw.store(hwnd, Ordering::SeqCst);
    }

    fn hwnd(&self) -> Option<HWND> {
        let raw = self.hwnd_raw.load(Ordering::SeqCst);
        (raw != 0).then_some(HWND(raw as *mut _))
    }

    pub fn hide_window_native(&self) {
        if let Some(hwnd) = self.hwnd() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn request_repaint(&self) {
        if let Ok(guard) = self.egui_ctx.lock()
            && let Some(ctx) = guard.as_ref()
        {
            ctx.request_repaint();
        }
    }

    pub fn request_show(&self) {
        self.show_requested.store(true, Ordering::SeqCst);
        if let Some(hwnd) = self.hwnd() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = SetForegroundWindow(hwnd);
            }
        }
        self.request_repaint();
    }

    pub fn request_exit(&self) {
        self.exit_requested.store(true, Ordering::SeqCst);
        if let Some(hwnd) = self.hwnd() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        self.request_repaint();

        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(250));
            std::process::exit(0);
        });
    }
}

impl Default for SharedWindowSignals {
    fn default() -> Self {
        Self::new()
    }
}

pub struct PredatorApp {
    state: Arc<Mutex<AppState>>,
    cmd_tx: Sender<AppCommand>,
    signals: Arc<SharedWindowSignals>,
    tray: Arc<Mutex<Option<TrayHandle>>>,
    start_hidden: bool,
    applied_initial_visibility: bool,
    really_closing: bool,
    icon_texture: Option<egui::TextureHandle>,

    active_tab: WorkbenchTab,

    cpu_fan_draft: u8,
    gpu_fan_draft: u8,
    brightness_draft: u8,
    rgb_speed_draft: u8,
    last_snap_cpu_fan: u8,
    last_snap_gpu_fan: u8,
    last_snap_brightness: u8,
    last_snap_rgb_speed: u8,
    last_snap_color: [u8; 3],

    color_draft: [u8; 3],
    custom_colors_draft: [[u8; 3]; 16],
    selected_swatch: usize,
    fan_curve_pane: FanCurvePane,
    game_sync_pane: GameSyncPane,
}

impl PredatorApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        state: Arc<Mutex<AppState>>,
        cmd_tx: Sender<AppCommand>,
        signals: Arc<SharedWindowSignals>,
        tray: Arc<Mutex<Option<TrayHandle>>>,
        start_hidden: bool,
        icon_rgba: Option<(Vec<u8>, u32, u32)>,
    ) -> Self {
        apply_vscode_theme(&cc.egui_ctx);

        if let Ok(handle) = cc.window_handle()
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            signals.set_hwnd(win32.hwnd.get() as usize);
        }

        if let Ok(mut guard) = signals.egui_ctx.lock() {
            *guard = Some(cc.egui_ctx.clone());
        }

        let icon_texture = icon_rgba.map(|(rgba, w, h)| {
            let color_img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            cc.egui_ctx
                .load_texture("app_icon", color_img, egui::TextureOptions::LINEAR)
        });

        let snap = state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Self {
            state,
            cmd_tx,
            signals,
            tray,
            start_hidden,
            applied_initial_visibility: false,
            really_closing: false,
            icon_texture,
            active_tab: WorkbenchTab::Performance,
            cpu_fan_draft: snap.cpu_fan_speed,
            gpu_fan_draft: snap.gpu_fan_speed,
            brightness_draft: snap.brightness,
            rgb_speed_draft: snap.rgb_speed,
            last_snap_cpu_fan: snap.cpu_fan_speed,
            last_snap_gpu_fan: snap.gpu_fan_speed,
            last_snap_brightness: snap.brightness,
            last_snap_rgb_speed: snap.rgb_speed,
            last_snap_color: snap.rgb_color,
            color_draft: snap.rgb_color,
            custom_colors_draft: snap.custom_colors,
            selected_swatch: 0,
            fan_curve_pane: FanCurvePane::new(),
            game_sync_pane: GameSyncPane::new(),
        }
    }

    fn hide_to_tray(&self, ctx: &egui::Context) {
        if self.signals.hwnd().is_some() {
            self.signals.hide_window_native();
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }

    fn show_performance_tab(&mut self, ui: &mut Ui, snap: &AppState) {
        let gap = 10.0;
        let half_w = (ui.available_width() - gap) * 0.5;

        // Live CPU / GPU metric tiles
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            metric_box(ui, half_w, "CPU", snap.cpu_temp, snap.cpu_rpm, CPU_COLOR);
            metric_box(ui, half_w, "GPU", snap.gpu_temp, snap.gpu_rpm, GPU_COLOR);
        });

        ui.add_space(10.0);

        // Power Mode panel
        panel_box(ui, |ui| {
            let g = 6.0;
            let col_w = (ui.available_width() - g) * 0.5;
            section_title(ui, "POWER MODE");
            ui.add_space(6.0);

            let plugged = snap.is_plugged_in != Some(false);
            let btn_w = (ui.available_width() - g * 4.0) / 5.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = g;
                for (label, code, enabled) in [
                    ("Quiet", 0x00u8, true),
                    ("Balanced", 0x01, true),
                    ("Performance", 0x04, plugged),
                    ("Turbo", 0x05, plugged),
                    ("Eco", 0x06, !plugged),
                ] {
                    if vscode_button(ui, label, snap.power_mode == code, enabled, btn_w).clicked() {
                        let _ = self.cmd_tx.send(AppCommand::SetPowerMode(code));
                    }
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = g;
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    ui.label(egui::RichText::new("Auto-switch on AC Power").size(11.0).color(TEXT_MUTED));
                    let mut ac_idx = snap.auto_power_ac.min(AC_POWER_LABELS.len() - 1);
                    egui::ComboBox::from_id_salt("cbo_ac_power")
                        .width(col_w)
                        .selected_text(AC_POWER_LABELS[ac_idx])
                        .show_ui(ui, |ui| {
                            for (i, label) in AC_POWER_LABELS.iter().enumerate() {
                                if ui.selectable_value(&mut ac_idx, i, *label).clicked() {
                                    let _ = self.cmd_tx.send(AppCommand::SetAutoPowerAc(i));
                                }
                            }
                        });
                });
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    ui.label(egui::RichText::new("Auto-switch on Battery").size(11.0).color(TEXT_MUTED));
                    let mut bat_idx = snap.auto_power_battery.min(BAT_POWER_LABELS.len() - 1);
                    egui::ComboBox::from_id_salt("cbo_bat_power")
                        .width(col_w)
                        .selected_text(BAT_POWER_LABELS[bat_idx])
                        .show_ui(ui, |ui| {
                            for (i, label) in BAT_POWER_LABELS.iter().enumerate() {
                                if ui.selectable_value(&mut bat_idx, i, *label).clicked() {
                                    let _ = self.cmd_tx.send(AppCommand::SetAutoPowerBattery(i));
                                }
                            }
                        });
                });
            });
        });

        ui.add_space(10.0);

        // Fan Control panel
        panel_box(ui, |ui| {
            let g = 6.0;
            let col_w = (ui.available_width() - g) * 0.5;
            section_title(ui, "FAN CONTROL");
            ui.add_space(6.0);

            let fan_w = (ui.available_width() - g * 2.0) / 3.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = g;
                for (label, code) in [("Auto", 0x01u8), ("Max", 0x02), ("Custom", 0x03)] {
                    if vscode_button(ui, label, snap.fan_mode == code, true, fan_w).clicked() {
                        let _ = self.cmd_tx.send(AppCommand::SetFanMode(code));
                    }
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = g;
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    ui.label(egui::RichText::new("Auto-switch on AC Power").size(11.0).color(TEXT_MUTED));
                    let mut ac_idx = snap.auto_fan_ac.min(AUTO_FAN_LABELS.len() - 1);
                    egui::ComboBox::from_id_salt("cbo_ac_fan")
                        .width(col_w)
                        .selected_text(AUTO_FAN_LABELS[ac_idx])
                        .show_ui(ui, |ui| {
                            for (i, label) in AUTO_FAN_LABELS.iter().enumerate() {
                                if ui.selectable_value(&mut ac_idx, i, *label).clicked() {
                                    let _ = self.cmd_tx.send(AppCommand::SetAutoFanAc(i));
                                }
                            }
                        });
                });
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    ui.label(egui::RichText::new("Auto-switch on Battery").size(11.0).color(TEXT_MUTED));
                    let mut bat_idx = snap.auto_fan_battery.min(AUTO_FAN_LABELS.len() - 1);
                    egui::ComboBox::from_id_salt("cbo_bat_fan")
                        .width(col_w)
                        .selected_text(AUTO_FAN_LABELS[bat_idx])
                        .show_ui(ui, |ui| {
                            for (i, label) in AUTO_FAN_LABELS.iter().enumerate() {
                                if ui.selectable_value(&mut bat_idx, i, *label).clicked() {
                                    let _ = self.cmd_tx.send(AppCommand::SetAutoFanBattery(i));
                                }
                            }
                        });
                });
            });

            if snap.fan_mode == 0x03 {
                hairline_divider(ui);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = g;
                    if vscode_button(ui, "Fixed Speed", !snap.fan_curve_enabled, true, col_w).clicked() {
                        let _ = self.cmd_tx.send(AppCommand::SetFanCurveEnabled(false));
                    }
                    if vscode_button(ui, "Curve Mode  →  Edit", snap.fan_curve_enabled, true, col_w).clicked() {
                        self.active_tab = WorkbenchTab::FanCurves;
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = g;
                    ui.vertical(|ui| {
                        ui.set_width(col_w);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("CPU Fan").size(11.0).color(TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(format!("{}%", self.cpu_fan_draft))
                                        .font(FontId::monospace(11.0))
                                        .color(CPU_COLOR),
                                );
                            });
                        });
                        let resp = vscode_slider(
                            ui,
                            &mut self.cpu_fan_draft,
                            10,
                            100,
                            !snap.fan_curve_enabled,
                            col_w,
                        );
                        if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                            let _ = self.cmd_tx.send(AppCommand::SetCpuFanSpeed(self.cpu_fan_draft));
                        }
                    });
                    ui.vertical(|ui| {
                        ui.set_width(col_w);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("GPU Fan").size(11.0).color(TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(format!("{}%", self.gpu_fan_draft))
                                        .font(FontId::monospace(11.0))
                                        .color(GPU_COLOR),
                                );
                            });
                        });
                        let resp = vscode_slider(
                            ui,
                            &mut self.gpu_fan_draft,
                            10,
                            100,
                            !snap.fan_curve_enabled,
                            col_w,
                        );
                        if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                            let _ = self.cmd_tx.send(AppCommand::SetGpuFanSpeed(self.gpu_fan_draft));
                        }
                    });
                });
            }
        });
    }

    fn show_keyboard_tab(&mut self, ui: &mut Ui, snap: &AppState) {
        let gap = 10.0;
        let left_w = (ui.available_width() - gap) * 0.52;
        let right_w = ui.available_width() - gap - left_w;

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Left column: Mode, Brightness, Speed, Backlight Timeout
            ui.vertical(|ui| {
                ui.set_width(left_w);
                panel_box(ui, |ui| {
                    section_title(ui, "LIGHTING MODE & BRIGHTNESS");
                    ui.add_space(6.0);

                    let mut rgb_idx = (snap.rgb_mode as usize).min(RGB_MODE_NAMES.len() - 1);
                    egui::ComboBox::from_id_salt("cbo_rgb_mode")
                        .width(ui.available_width())
                        .selected_text(RGB_MODE_NAMES[rgb_idx])
                        .show_ui(ui, |ui| {
                            for (i, name) in RGB_MODE_NAMES.iter().enumerate() {
                                if ui.selectable_value(&mut rgb_idx, i, *name).clicked() {
                                    let _ = self.cmd_tx.send(AppCommand::SetRgbMode {
                                        mode: i as u8,
                                        refresh_static: false,
                                    });
                                }
                            }
                        });

                    ui.add_space(10.0);
                    let sw = ui.available_width();
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Brightness").size(11.5).color(TEXT_SECONDARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!("{}%", self.brightness_draft))
                                    .font(FontId::monospace(11.5))
                                    .color(TEXT_PRIMARY),
                            );
                        });
                    });
                    let b_resp = vscode_slider(ui, &mut self.brightness_draft, 0, 100, true, sw);
                    if b_resp.drag_stopped() || (b_resp.changed() && !b_resp.dragged()) {
                        let _ = self.cmd_tx.send(AppCommand::SetBrightness(self.brightness_draft));
                    }

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Effect Speed").size(11.5).color(TEXT_SECONDARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!("{}%", self.rgb_speed_draft))
                                    .font(FontId::monospace(11.5))
                                    .color(if snap.rgb_mode != 0 { TEXT_PRIMARY } else { TEXT_MUTED }),
                            );
                        });
                    });
                    let s_resp =
                        vscode_slider(ui, &mut self.rgb_speed_draft, 1, 100, snap.rgb_mode != 0, sw);
                    if s_resp.drag_stopped() || (s_resp.changed() && !s_resp.dragged()) {
                        let _ = self.cmd_tx.send(AppCommand::SetRgbSpeed(self.rgb_speed_draft));
                    }

                    hairline_divider(ui);

                    let desc = if !snap.backlight_timeout_supported {
                        "Not supported by firmware"
                    } else if snap.backlight_timeout_30s {
                        "Off after 30 seconds of inactivity"
                    } else {
                        "Always on"
                    };
                    setting_row(ui, "Backlight Timeout", desc, |ui| {
                        let mut checked = snap.backlight_timeout_30s;
                        if vscode_toggle(ui, &mut checked, snap.backlight_timeout_supported).changed() {
                            let _ = self.cmd_tx.send(AppCommand::SetBacklightTimeout(checked));
                        }
                    });
                });
            });

            // Right column: Inline Static Color Picker + 16 Saved Swatches
            ui.vertical(|ui| {
                ui.set_width(right_w);
                panel_box(ui, |ui| {
                    ui.horizontal(|ui| {
                        section_title(ui, "STATIC COLOR & SWATCHES");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "#{:02X}{:02X}{:02X}",
                                    self.color_draft[0], self.color_draft[1], self.color_draft[2]
                                ))
                                .font(FontId::monospace(11.0))
                                .color(TEXT_SECONDARY),
                            );
                        });
                    });
                    ui.add_space(6.0);

                    let mut col = Color32::from_rgb(
                        self.color_draft[0],
                        self.color_draft[1],
                        self.color_draft[2],
                    );
                    if egui::color_picker::color_picker_color32(
                        ui,
                        &mut col,
                        egui::color_picker::Alpha::Opaque,
                    ) {
                        self.color_draft = [col.r(), col.g(), col.b()];
                    }

                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("Saved Swatches").size(11.0).color(TEXT_MUTED));
                    ui.add_space(4.0);
                    for row in 0..2 {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            for col_i in 0..8 {
                                let idx = row * 8 + col_i;
                                let resp = color_swatch_button(
                                    ui,
                                    self.custom_colors_draft[idx],
                                    self.selected_swatch == idx,
                                );
                                if resp.clicked() {
                                    self.selected_swatch = idx;
                                    self.color_draft = self.custom_colors_draft[idx];
                                }
                            }
                        });
                    }

                    ui.add_space(8.0);
                    let half = (ui.available_width() - 6.0) * 0.5;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if vscode_button(
                            ui,
                            &format!("Save Swatch #{}", self.selected_swatch + 1),
                            false,
                            true,
                            half,
                        )
                        .clicked()
                        {
                            self.custom_colors_draft[self.selected_swatch] = self.color_draft;
                            let _ = self
                                .cmd_tx
                                .send(AppCommand::SaveCustomColors(self.custom_colors_draft));
                        }
                        if vscode_primary_button(ui, "Apply Static Color", true, half).clicked() {
                            let _ = self.cmd_tx.send(AppCommand::SetRgbColor {
                                color: self.color_draft,
                                custom_colors: self.custom_colors_draft,
                            });
                        }
                    });
                });
            });
        });
    }

    fn show_system_tab(&mut self, ui: &mut Ui, snap: &AppState) {
        panel_box(ui, |ui| {
            section_title(ui, "DISPLAY");
            ui.add_space(6.0);
            setting_row(
                ui,
                "Refresh Rate",
                "Switch between 60 Hz for battery life and your panel's maximum refresh rate.",
                |ui| {
                    let is_60 = snap.current_hz <= 60;
                    if vscode_button(ui, &format!("{} Hz (Max)", snap.max_hz), !is_60, true, 108.0).clicked() {
                        let _ = self.cmd_tx.send(AppCommand::SetRefreshRate(snap.max_hz));
                    }
                    if vscode_button(ui, "60 Hz", is_60, true, 72.0).clicked() {
                        let _ = self.cmd_tx.send(AppCommand::SetRefreshRate(60));
                    }
                },
            );

            hairline_divider(ui);

            section_title(ui, "BATTERY & POWER");
            ui.add_space(6.0);
            let batt_desc = if !snap.battery_control_supported {
                "Battery health charge limit is not supported on this device."
            } else if snap.battery_limit_enabled {
                "Charging stops at 80% to preserve long-term battery health."
            } else {
                "Battery charges to full 100% capacity."
            };
            setting_row(ui, "Battery Charge Limit (80%)", batt_desc, |ui| {
                let mut checked = snap.battery_limit_enabled;
                if vscode_toggle(ui, &mut checked, snap.battery_control_supported).changed() {
                    let _ = self.cmd_tx.send(AppCommand::SetBatteryLimit(checked));
                }
            });

            hairline_divider(ui);

            section_title(ui, "STARTUP");
            ui.add_space(6.0);
            setting_row(
                ui,
                "Start with Windows",
                "Automatically launch Predator Control hidden in the system tray at logon.",
                |ui| {
                    let mut checked = snap.startup_enabled;
                    if vscode_toggle(ui, &mut checked, true).changed() {
                        let _ = self.cmd_tx.send(AppCommand::SetStartupEnabled(checked));
                    }
                },
            );
            if let Some(err) = &snap.startup_error {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(err).size(11.0).color(STATUS_RED));
            }
        });
    }
}

impl eframe::App for PredatorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.signals.exit_requested.load(Ordering::SeqCst) && !self.really_closing {
            self.really_closing = true;
            let _ = self.cmd_tx.send(AppCommand::Shutdown);
            if let Ok(guard) = self.tray.lock()
                && let Some(tray) = guard.as_ref()
            {
                tray.shutdown();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        if self.signals.show_requested.swap(false, Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }

        if !self.applied_initial_visibility {
            self.applied_initial_visibility = true;
            if self.start_hidden {
                self.hide_to_tray(ctx);
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.really_closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_to_tray(ctx);
        }

        let snap = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if snap.cpu_fan_speed != self.last_snap_cpu_fan {
            self.cpu_fan_draft = snap.cpu_fan_speed;
            self.last_snap_cpu_fan = snap.cpu_fan_speed;
        }
        if snap.gpu_fan_speed != self.last_snap_gpu_fan {
            self.gpu_fan_draft = snap.gpu_fan_speed;
            self.last_snap_gpu_fan = snap.gpu_fan_speed;
        }
        if snap.brightness != self.last_snap_brightness {
            self.brightness_draft = snap.brightness;
            self.last_snap_brightness = snap.brightness;
        }
        if snap.rgb_speed != self.last_snap_rgb_speed {
            self.rgb_speed_draft = snap.rgb_speed;
            self.last_snap_rgb_speed = snap.rgb_speed;
        }
        if snap.rgb_color != self.last_snap_color {
            self.color_draft = snap.rgb_color;
            self.last_snap_color = snap.rgb_color;
        }

        // === 1. VS CODE TOP TITLE BAR ===
        egui::TopBottomPanel::top("vscode_title_bar")
            .exact_height(34.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_CHROME)
                    .inner_margin(Margin::symmetric(10, 0)),
            )
            .show(ctx, |ui| {
                let bar_rect = ui.max_rect();
                let drag_resp = ui.interact(bar_rect, egui::Id::new("title_drag"), Sense::drag());
                if drag_resp.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                // Bottom hairline separator
                ui.painter().line_segment(
                    [
                        Pos2::new(bar_rect.left(), bar_rect.bottom() - 0.5),
                        Pos2::new(bar_rect.right(), bar_rect.bottom() - 0.5),
                    ],
                    Stroke::new(1.0_f32, BORDER_HAIRLINE),
                );

                // Centered VS Code command-bar pill ("Predator PHN16-71")
                let pill_w = 270.0_f32.min(bar_rect.width() * 0.42);
                let pill_rect = Rect::from_center_size(bar_rect.center(), Vec2::new(pill_w, 22.0));
                ui.painter().rect(
                    pill_rect,
                    CornerRadius::same(5),
                    BG_INPUT,
                    Stroke::new(1.0_f32, BORDER_CONTROL),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    pill_rect.center(),
                    Align2::CENTER_CENTER,
                    format!("Predator PHN16-71  ·  {}", self.active_tab.title()),
                    FontId::proportional(11.5),
                    TEXT_SECONDARY,
                );

                ui.horizontal_centered(|ui| {
                    if let Some(tex) = &self.icon_texture {
                        ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(16.0, 16.0)));
                    }
                    ui.label(
                        egui::RichText::new("Predator Control")
                            .size(12.0)
                            .color(TEXT_PRIMARY),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;

                        // Close -> Hide to tray
                        let (close_rect, close_resp) =
                            ui.allocate_exact_size(Vec2::new(36.0, 33.0), Sense::click());
                        if close_resp.hovered() {
                            ui.painter().rect_filled(close_rect, 0.0, Color32::from_rgb(200, 48, 52));
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let xc = close_rect.center();
                        let x_col = if close_resp.hovered() { Color32::WHITE } else { TEXT_SECONDARY };
                        ui.painter().line_segment(
                            [Pos2::new(xc.x - 4.5, xc.y - 4.5), Pos2::new(xc.x + 4.5, xc.y + 4.5)],
                            Stroke::new(1.2_f32, x_col),
                        );
                        ui.painter().line_segment(
                            [Pos2::new(xc.x + 4.5, xc.y - 4.5), Pos2::new(xc.x - 4.5, xc.y + 4.5)],
                            Stroke::new(1.2_f32, x_col),
                        );
                        if close_resp.on_hover_text("Hide to system tray").clicked() {
                            self.hide_to_tray(ctx);
                        }

                        // Minimize
                        let (min_rect, min_resp) =
                            ui.allocate_exact_size(Vec2::new(36.0, 33.0), Sense::click());
                        if min_resp.hovered() {
                            ui.painter().rect_filled(min_rect, 0.0, Color32::from_rgb(30, 30, 36));
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let mc = min_rect.center();
                        ui.painter().line_segment(
                            [Pos2::new(mc.x - 5.0, mc.y), Pos2::new(mc.x + 5.0, mc.y)],
                            Stroke::new(1.2_f32, TEXT_SECONDARY),
                        );
                        if min_resp.on_hover_text("Minimize").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                    });
                });
            });

        // === 2. VS CODE BOTTOM STATUS BAR ===
        egui::TopBottomPanel::bottom("vscode_status_bar")
            .exact_height(24.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_CHROME)
                    .inner_margin(Margin::symmetric(10, 0)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(rect.left(), rect.top() + 0.5),
                        Pos2::new(rect.right(), rect.top() + 0.5),
                    ],
                    Stroke::new(1.0_f32, BORDER_HAIRLINE),
                );

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;

                    let cpu_s = if snap.cpu_temp > 0 { format!("CPU {}°C", snap.cpu_temp) } else { "CPU --".into() };
                    let gpu_s = if snap.gpu_temp > 0 { format!("GPU {}°C", snap.gpu_temp) } else { "GPU --".into() };

                    ui.label(egui::RichText::new(cpu_s).size(11.0).color(temp_color(snap.cpu_temp)));
                    ui.label(egui::RichText::new(gpu_s).size(11.0).color(temp_color(snap.gpu_temp)));
                    ui.label(
                        egui::RichText::new(format!("{} · Fan {}", snap.power_label(), snap.fan_label()))
                            .size(11.0)
                            .color(TEXT_SECONDARY),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;

                        ui.label(
                            egui::RichText::new(format!("Rust v{}", env!("CARGO_PKG_VERSION")))
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );

                        if snap.battery_control_supported {
                            let batt_s = if snap.battery_limit_enabled { "Limit 80%" } else { "100%" };
                            ui.label(egui::RichText::new(batt_s).size(11.0).color(TEXT_SECONDARY));
                        }

                        ui.label(
                            egui::RichText::new(format!("{} Hz", snap.current_hz))
                                .size(11.0)
                                .color(TEXT_SECONDARY),
                        );

                        let (pwr_s, pwr_c) = match snap.is_plugged_in {
                            Some(true) => ("AC", STATUS_GREEN),
                            Some(false) => ("Battery", STATUS_YELLOW),
                            None => ("--", TEXT_MUTED),
                        };
                        ui.label(egui::RichText::new(pwr_s).size(11.0).color(pwr_c));
                    });
                });
            });

        // === 3. VS CODE LEFT ACTIVITY BAR ===
        egui::SidePanel::left("vscode_activity_bar")
            .exact_width(48.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(BG_CHROME).inner_margin(Margin::symmetric(0, 6)))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(rect.right() - 0.5, rect.top()),
                        Pos2::new(rect.right() - 0.5, rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, BORDER_HAIRLINE),
                );

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for tab in WorkbenchTab::ALL {
                        if activity_bar_button(ui, tab.icon(), tab.title(), self.active_tab == tab)
                            .clicked()
                        {
                            self.active_tab = tab;
                        }
                    }
                });
            });

        // === 4. MAIN EDITOR WORKBENCH ===
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_EDITOR).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                // Editor Tab Strip (32px)
                let (tab_bar_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 32.0),
                    Sense::hover(),
                );
                ui.painter().rect_filled(tab_bar_rect, 0.0, BG_CHROME);
                ui.painter().line_segment(
                    [
                        Pos2::new(tab_bar_rect.left(), tab_bar_rect.bottom() - 0.5),
                        Pos2::new(tab_bar_rect.right(), tab_bar_rect.bottom() - 0.5),
                    ],
                    Stroke::new(1.0_f32, BORDER_HAIRLINE),
                );

                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(tab_bar_rect), |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for tab in WorkbenchTab::ALL {
                            let is_active = self.active_tab == tab;
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(112.0, 32.0), Sense::click());
                            if is_active {
                                ui.painter().rect_filled(r, 0.0, BG_EDITOR);
                                // Signature VS Code 1px/2px blue top accent bar on active tab
                                ui.painter().rect_filled(
                                    Rect::from_min_max(r.min, Pos2::new(r.right(), r.top() + 2.0)),
                                    0.0,
                                    VSCODE_BLUE_BRIGHT,
                                );
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, 0.0, Color32::from_rgb(16, 16, 20));
                            }
                            ui.painter().line_segment(
                                [Pos2::new(r.right() - 0.5, r.top()), Pos2::new(r.right() - 0.5, r.bottom())],
                                Stroke::new(1.0_f32, BORDER_HAIRLINE),
                            );
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                tab.title(),
                                if is_active {
                                    bold_font(11.5)
                                } else {
                                    FontId::proportional(11.5)
                                },
                                if is_active { TEXT_PRIMARY } else { TEXT_MUTED },
                            );
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                self.active_tab = tab;
                            }
                        }
                    });
                });

                // Breadcrumb row
                egui::Frame::new()
                    .fill(BG_EDITOR)
                    .inner_margin(Margin {
                        left: 14,
                        right: 14,
                        top: 6,
                        bottom: 4,
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(egui::RichText::new("Predator Control").size(11.0).color(TEXT_MUTED));
                            ui.label(egui::RichText::new("›").size(11.0).color(TEXT_MUTED));
                            ui.label(egui::RichText::new("PHN16-71").size(11.0).color(TEXT_MUTED));
                            ui.label(egui::RichText::new("›").size(11.0).color(TEXT_MUTED));
                            ui.label(
                                egui::RichText::new(self.active_tab.title())
                                    .size(11.0)
                                    .color(TEXT_SECONDARY),
                            );
                        });
                    });

                // Scrollable editor body
                egui::Frame::new()
                    .fill(BG_EDITOR)
                    .inner_margin(Margin {
                        left: 14,
                        right: 14,
                        top: 4,
                        bottom: 12,
                    })
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| match self.active_tab {
                                WorkbenchTab::Performance => self.show_performance_tab(ui, &snap),
                                WorkbenchTab::FanCurves => {
                                    self.fan_curve_pane.show_inline(ui, &snap, &self.cmd_tx);
                                }
                                WorkbenchTab::Keyboard => self.show_keyboard_tab(ui, &snap),
                                WorkbenchTab::GameSync => {
                                    self.game_sync_pane.show_inline(ui, &snap, &self.cmd_tx);
                                }
                                WorkbenchTab::System => self.show_system_tab(ui, &snap),
                            });
                    });
            });

        // Subtle 1px outer border around frameless window
        let screen_rect = ctx.screen_rect();
        ctx.debug_painter().rect_stroke(
            Rect::from_min_max(screen_rect.min, screen_rect.max),
            CornerRadius::ZERO,
            Stroke::new(1.0_f32, BORDER_CONTROL),
            StrokeKind::Inside,
        );
    }
}
