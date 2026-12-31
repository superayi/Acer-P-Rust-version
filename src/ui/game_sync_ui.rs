use std::sync::mpsc::Sender;

use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke, Ui};

use crate::backend::{AppCommand, AppState, RGB_MODE_NAMES};
use crate::game_sync::GameProfile;
use crate::system;
use crate::ui::widgets::{
    bold_font, hairline_divider, panel_box, section_title, setting_row, vscode_button,
    vscode_primary_button, vscode_toggle, BG_CHROME, BORDER_HAIRLINE, TEXT_MUTED, TEXT_SECONDARY,
    VSCODE_BLUE_BRIGHT,
};

const POWER_OPTIONS: [(&str, u8); 5] = [
    ("Quiet", 0x00),
    ("Balanced", 0x01),
    ("Performance", 0x04),
    ("Turbo", 0x05),
    ("Eco", 0x06),
];

const FAN_OPTIONS: [(&str, u8); 3] = [("Auto", 0x01), ("Max", 0x02), ("Custom", 0x03)];

pub struct GameSyncPane {
    selected_exe: Option<String>,
    editing: Option<GameProfile>,
    picking_process: bool,
    running_procs: Vec<String>,
    proc_filter: String,
}

impl Default for GameSyncPane {
    fn default() -> Self {
        Self::new()
    }
}

impl GameSyncPane {
    pub fn new() -> Self {
        Self {
            selected_exe: None,
            editing: None,
            picking_process: false,
            running_procs: Vec::new(),
            proc_filter: String::new(),
        }
    }

    pub fn show_inline(&mut self, ui: &mut Ui, state: &AppState, cmd_tx: &Sender<AppCommand>) {
        // Master Game Sync toggle header
        panel_box(ui, |ui| {
            let status_desc = if !state.game_sync.enabled {
                "Disabled — turn on to switch power, fan, display, and RGB profiles automatically when games launch."
                    .to_string()
            } else if let Some(name) = &state.active_game_name {
                format!("Active — applying profile for {name}")
            } else {
                "Active — monitoring running apps every 3 seconds".to_string()
            };
            setting_row(ui, "Game Sync Monitoring", &status_desc, |ui| {
                let mut enabled = state.game_sync.enabled;
                if vscode_toggle(ui, &mut enabled, true).changed() {
                    let _ = cmd_tx.send(AppCommand::SetGameSyncEnabled(enabled));
                }
            });
        });

        ui.add_space(10.0);

        // VS Code Explorer + Editor split pane
        let total_w = ui.available_width();
        let left_w = 210.0_f32.min(total_w * 0.36);
        let right_w = (total_w - left_w - 10.0).max(200.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;

            // Left Explorer pane
            ui.vertical(|ui| {
                ui.set_width(left_w);
                egui::Frame::new()
                    .fill(BG_CHROME)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(Margin::symmetric(10, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        section_title(ui, "CONFIGURED APPS");
                        ui.add_space(6.0);

                        egui::ScrollArea::vertical()
                            .id_salt("gs_inline_list")
                            .max_height(195.0)
                            .min_scrolled_height(195.0)
                            .show(ui, |ui| {
                                if state.game_sync.profiles.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No apps added yet.")
                                            .size(11.5)
                                            .color(TEXT_MUTED),
                                    );
                                }
                                for prof in &state.game_sync.profiles {
                                    let is_sel = self
                                        .selected_exe
                                        .as_deref()
                                        .is_some_and(|e| e.eq_ignore_ascii_case(&prof.executable_name));
                                    let label = if prof.display_name.is_empty() {
                                        &prof.executable_name
                                    } else {
                                        &prof.display_name
                                    };
                                    if ui.selectable_label(is_sel, label).clicked() {
                                        self.selected_exe = Some(prof.executable_name.clone());
                                        self.editing = Some(prof.clone());
                                        self.picking_process = false;
                                    }
                                }
                            });

                        hairline_divider(ui);
                        let bw = ui.available_width();
                        if vscode_button(ui, "+ Browse for .exe", false, true, bw).clicked()
                            && let Some(exe) = system::browse_for_executable()
                        {
                            self.start_new_profile(exe);
                        }
                        ui.add_space(4.0);
                        if vscode_button(ui, "Pick Running App", false, true, bw).clicked() {
                            self.running_procs = system::list_running_executables();
                            self.proc_filter.clear();
                            self.picking_process = true;
                        }
                    });
            });

            // Right Editor pane
            ui.vertical(|ui| {
                ui.set_width(right_w);
                egui::Frame::new()
                    .fill(BG_CHROME)
                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if self.picking_process {
                            section_title(ui, "SELECT RUNNING PROCESS");
                            ui.add_space(6.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.proc_filter)
                                    .hint_text("Filter process name...")
                                    .desired_width(ui.available_width()),
                            );
                            ui.add_space(6.0);
                            let filter_lower = self.proc_filter.to_lowercase();
                            let mut picked = None;
                            egui::ScrollArea::vertical()
                                .id_salt("gs_inline_proc_picker")
                                .max_height(205.0)
                                .min_scrolled_height(205.0)
                                .show(ui, |ui| {
                                    for proc_name in &self.running_procs {
                                        if !filter_lower.is_empty()
                                            && !proc_name.to_lowercase().contains(&filter_lower)
                                        {
                                            continue;
                                        }
                                        if ui.selectable_label(false, proc_name).clicked() {
                                            picked = Some(proc_name.clone());
                                        }
                                    }
                                });
                            if let Some(exe) = picked {
                                self.start_new_profile(exe);
                                self.picking_process = false;
                            }
                            ui.add_space(6.0);
                            if vscode_button(ui, "Cancel", false, true, 90.0).clicked() {
                                self.picking_process = false;
                            }
                        } else if let Some(prof) = self.editing.as_mut() {
                            ui.horizontal(|ui| {
                                section_title(ui, "PROFILE EDITOR");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        egui::RichText::new(&prof.executable_name)
                                            .font(bold_font(11.5))
                                            .color(VSCODE_BLUE_BRIGHT),
                                    );
                                });
                            });
                            hairline_divider(ui);

                            egui::ScrollArea::vertical()
                                .id_salt("gs_inline_editor")
                                .max_height(210.0)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("Display Name").color(TEXT_SECONDARY));
                                        ui.text_edit_singleline(&mut prof.display_name);
                                    });
                                    ui.add_space(4.0);

                                    let cur_pwr = POWER_OPTIONS
                                        .iter()
                                        .find(|(_, v)| *v == prof.power_mode)
                                        .map(|(n, _)| *n)
                                        .unwrap_or("Balanced");
                                    egui::ComboBox::from_label("Power Mode")
                                        .selected_text(cur_pwr)
                                        .show_ui(ui, |ui| {
                                            for (name, val) in POWER_OPTIONS {
                                                ui.selectable_value(&mut prof.power_mode, val, name);
                                            }
                                        });

                                    let cur_fan = FAN_OPTIONS
                                        .iter()
                                        .find(|(_, v)| *v == prof.fan_mode)
                                        .map(|(n, _)| *n)
                                        .unwrap_or("Auto");
                                    egui::ComboBox::from_label("Fan Mode")
                                        .selected_text(cur_fan)
                                        .show_ui(ui, |ui| {
                                            for (name, val) in FAN_OPTIONS {
                                                ui.selectable_value(&mut prof.fan_mode, val, name);
                                            }
                                        });

                                    if prof.fan_mode == 0x03 {
                                        if prof.cpu_fan_speed < 10 {
                                            prof.cpu_fan_speed = 60;
                                        }
                                        if prof.gpu_fan_speed < 10 {
                                            prof.gpu_fan_speed = 60;
                                        }
                                        ui.add(egui::Slider::new(&mut prof.cpu_fan_speed, 10..=100).text("CPU Fan %"));
                                        ui.add(egui::Slider::new(&mut prof.gpu_fan_speed, 10..=100).text("GPU Fan %"));
                                    }

                                    let max_hz = state.max_hz as i32;
                                    let hz_label = match prof.refresh_rate {
                                        r if r <= 0 => "Don't Change".to_string(),
                                        60 => "60 Hz".to_string(),
                                        r => format!("{r} Hz"),
                                    };
                                    egui::ComboBox::from_label("Refresh Rate")
                                        .selected_text(hz_label)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut prof.refresh_rate, -1, "Don't Change");
                                            ui.selectable_value(&mut prof.refresh_rate, 60, "60 Hz");
                                            ui.selectable_value(&mut prof.refresh_rate, max_hz, format!("{max_hz} Hz (Max)"));
                                        });

                                    let batt_label = match prof.battery_limit {
                                        1 => "Limit to 80%",
                                        0 => "Full Charge (100%)",
                                        _ => "Don't Change",
                                    };
                                    egui::ComboBox::from_label("Battery Limit")
                                        .selected_text(batt_label)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut prof.battery_limit, -1, "Don't Change");
                                            ui.selectable_value(&mut prof.battery_limit, 1, "Limit to 80%");
                                            ui.selectable_value(&mut prof.battery_limit, 0, "Full Charge (100%)");
                                        });

                                    let rgb_label = if prof.rgb_mode < 0 {
                                        "Don't Change"
                                    } else {
                                        RGB_MODE_NAMES
                                            .get(prof.rgb_mode as usize)
                                            .copied()
                                            .unwrap_or("Static")
                                    };
                                    egui::ComboBox::from_label("RGB Mode")
                                        .selected_text(rgb_label)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut prof.rgb_mode, -1, "Don't Change");
                                            for (idx, name) in RGB_MODE_NAMES.iter().enumerate() {
                                                ui.selectable_value(&mut prof.rgb_mode, idx as i32, *name);
                                            }
                                        });

                                    if prof.rgb_mode >= 0 {
                                        if prof.rgb_brightness < 0 {
                                            prof.rgb_brightness = 100;
                                        }
                                        ui.add(egui::Slider::new(&mut prof.rgb_brightness, 0..=100).text("RGB Brightness"));
                                        if prof.rgb_mode > 0 {
                                            if prof.rgb_speed < 1 {
                                                prof.rgb_speed = 50;
                                            }
                                            ui.add(egui::Slider::new(&mut prof.rgb_speed, 1..=100).text("RGB Speed"));
                                        } else {
                                            let mut rgb = [
                                                prof.rgb_r.clamp(0, 255) as u8,
                                                prof.rgb_g.clamp(0, 255) as u8,
                                                prof.rgb_b.clamp(0, 255) as u8,
                                            ];
                                            ui.horizontal(|ui| {
                                                ui.label("Static Color:");
                                                if ui.color_edit_button_srgb(&mut rgb).changed() {
                                                    prof.rgb_r = rgb[0] as i32;
                                                    prof.rgb_g = rgb[1] as i32;
                                                    prof.rgb_b = rgb[2] as i32;
                                                }
                                            });
                                        }
                                    }
                                });

                            hairline_divider(ui);
                            let prof_clone = prof.clone();
                            let mut removed = false;
                            ui.horizontal(|ui| {
                                if vscode_primary_button(ui, "Save Profile", true, 110.0).clicked() {
                                    let _ = cmd_tx.send(AppCommand::UpsertGameProfile(prof_clone.clone()));
                                }
                                if vscode_button(ui, "Remove", false, true, 84.0).clicked() {
                                    let _ = cmd_tx.send(AppCommand::RemoveGameProfile(
                                        prof_clone.executable_name.clone(),
                                    ));
                                    removed = true;
                                }
                            });
                            if removed {
                                self.selected_exe = None;
                                self.editing = None;
                            }
                        } else {
                            ui.vertical_centered(|ui| {
                                ui.add_space(105.0);
                                ui.label(
                                    egui::RichText::new("Select an app on the left or add a new .exe to configure its profile.")
                                        .size(12.0)
                                        .color(Color32::from_rgb(112, 112, 126)),
                                );
                                ui.add_space(105.0);
                            });
                        }
                    });
            });
        });
    }

    fn start_new_profile(&mut self, exe: String) {
        let display = exe
            .strip_suffix(".exe")
            .or_else(|| exe.strip_suffix(".EXE"))
            .unwrap_or(&exe)
            .to_string();
        self.selected_exe = Some(exe.clone());
        self.editing = Some(GameProfile {
            executable_name: exe,
            display_name: display,
            ..Default::default()
        });
    }
}
