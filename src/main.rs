#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use eframe::egui;
use predator_control_rs::backend::{spawn_backend, AppState};
use predator_control_rs::hardware::{display, power, wmi::WmiController};
use predator_control_rs::system;
use predator_control_rs::tray::{spawn_tray_thread, TrayHandle};
use predator_control_rs::ui::{PredatorApp, SharedWindowSignals};

const EMBEDDED_ICO: &[u8] = include_bytes!("../appicon.ico");

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--probe") {
        run_probe(args.iter().any(|a| a == "--no-pause"));
        return;
    }

    let _instance_guard = match system::acquire_single_instance() {
        Some(g) => g,
        None => return,
    };

    let start_hidden = args.iter().any(|a| a == "-hidden");
    let state = Arc::new(Mutex::new(AppState::default()));
    let signals = Arc::new(SharedWindowSignals::new());
    let tray_slot: Arc<Mutex<Option<TrayHandle>>> = Arc::new(Mutex::new(None));

    let repaint_signals = Arc::clone(&signals);
    let cmd_tx = spawn_backend(
        Arc::clone(&state),
        Arc::clone(&tray_slot),
        Arc::new(move || repaint_signals.request_repaint()),
    );

    let show_signals = Arc::clone(&signals);
    let exit_signals = Arc::clone(&signals);
    let tray_handle = spawn_tray_thread(
        cmd_tx.clone(),
        Arc::clone(&state),
        Arc::new(move || show_signals.request_show()),
        Arc::new(move || exit_signals.request_exit()),
    );
    if let Ok(mut guard) = tray_slot.lock() {
        *guard = Some(tray_handle);
    }

    let icon_rgba = load_icon_rgba();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Predator Control")
        .with_inner_size([760.0, 540.0])
        .with_min_inner_size([660.0, 470.0])
        .with_visible(!start_hidden)
        .with_decorations(false)
        .with_resizable(true);

    if let Some((rgba, width, height)) = &icon_rgba {
        viewport = viewport.with_icon(Arc::new(egui::IconData {
            rgba: rgba.clone(),
            width: *width,
            height: *height,
        }));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let _ = eframe::run_native(
        "Predator Control",
        options,
        Box::new(move |cc| {
            Ok(Box::new(PredatorApp::new(
                cc,
                state,
                cmd_tx,
                signals,
                tray_slot,
                start_hidden,
                icon_rgba,
            )))
        }),
    );
}

fn load_icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory_with_format(EMBEDDED_ICO, image::ImageFormat::Ico).ok()?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some((rgba.into_raw(), width, height))
}

fn run_probe(no_pause: bool) {
    println!("=== Predator Control (Rust) — Read-Only Hardware Probe ===");
    let mut wmi = WmiController::new();
    println!("CPU Temp:       {} C", wmi.cpu_temp());
    println!("GPU Temp:       {} C", wmi.gpu_temp());
    println!("CPU Fan:        {} RPM", wmi.cpu_fan_rpm());
    println!("GPU Fan:        {} RPM", wmi.gpu_fan_rpm());
    println!("Power Line:     {:?}", power::get_power_line_status());
    println!(
        "Display Rate:   {} Hz (Max: {} Hz)",
        display::get_current_refresh_rate(),
        display::get_max_refresh_rate()
    );
    println!("Battery Limit:  {:?}", wmi.get_battery_charge_limit());
    println!("KB Hotkey ID:   {:?}", wmi.get_keyboard_hotkey_id());
    println!(
        "KB Timeout:     {:?}",
        wmi.get_keyboard_backlight_timeout_state()
    );

    if !no_pause {
        print!("Press Enter to exit...");
        let _ = io::stdout().flush();
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
    }
}
