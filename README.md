# Acer-P Rust version

A lightweight, native Rust rewrite of [Acer-P-Helper (Predator Control)](https://github.com/supesonly/Acer-P-Helper) for Acer Predator laptops. Built with Rust, `eframe`/`egui`, and direct Win32/WMI APIs, it replaces PredatorSense with a single **~3.1 MB** standalone executable — no .NET runtime, no bloat, and near-zero idle CPU/RAM usage in the system tray.

---

## Features

- **Ultra-Lightweight Tray Footprint** — Starts hidden in the system tray (`-hidden`) without creating a GUI window or OpenGL context until opened, and destroys the dashboard window on close to keep idle CPU (~0%) and RAM minimal.
- **Power Modes** — Quiet, Balanced, Performance, Turbo, and Eco, with automatic AC/Battery profile switching and instant power-line change detection.
- **Fan Control & Custom Curves** — Auto, Max, Custom fixed CPU/GPU speeds, plus an interactive CPU/GPU temperature-to-fan-speed curve editor.
- **Keyboard RGB & Native 30s Backlight Timeout** — 8 lighting modes (Static, Breathing, Neon, Wave, Shifting, Zoom, Meteor, Twinkling), inline Static color picker with 16 persistent custom swatches, brightness/speed sliders, and native **Always On / Off after 30s of inactivity** control via Acer's `APGeAction` WMI + SMBIOS Type `0xAA` (works without PredatorSense installed).
- **Display Refresh Rate** — One-click toggle between 60 Hz and your panel's maximum refresh rate.
- **Battery Charge Limit (80%)** — Hardware battery health limit with automatic 30-second watchdog.
- **Game Sync** — Automatically applies per-game Power, Fan, Display, Battery, and RGB profiles when a configured `.exe` launches, and restores your previous settings when you exit the game.
- **System Tray & Sleep/Resume** — Full hardware control from the right-click tray menu, live CPU/GPU temperature hover tooltip, automatic hardware resync after sleep, and Windows Task Scheduler startup (`Start with Windows`).

---

## Download

Go to the [Releases](../../releases) page and download `predator-control-rs.exe`.

- Double-click to run (it automatically prompts for Administrator rights required by Acer's WMI driver).
- Enable **Start with Windows** in the **System** tab to launch silently into the system tray at logon.
- Click **X** on the dashboard to close it back to the system tray; right-click the tray icon → **Exit** to quit completely.

---

## Requirements

- Acer Predator laptop with Acer's WMI driver (`root\WMI`: `AcerGamingFunction`, `APGeAction`, `BatteryControl`) — **PredatorSense UWP app is not required**
- Windows 10 or Windows 11 (64-bit)
- Administrator privileges (embedded in the application manifest)

> **Tested Hardware:** Verified on **Acer Predator Helios Neo 16 (PHN16-71)**, Windows 11, BIOS V1.20. Other Predator models using Acer's `AcerGamingFunction` WMI interface should also work, though some features (such as battery limit or native backlight timeout) depend on laptop firmware support.

---

## Building from Source

1. Install [Rust (rustup)](https://rustup.rs/) with the `x86_64-pc-windows-msvc` toolchain and Visual Studio Build Tools (Windows 10/11 SDK).
2. Clone this repository and build the optimized release binary:
   ```powershell
   cargo build --release
   ```
3. The standalone executable will be at:
   ```text
   target\release\predator-control-rs.exe
   ```

### Optional CLI Flags

- `-hidden` — Starts directly in the system tray without opening the dashboard (used automatically by the **Start with Windows** scheduled task).
- `--probe` — Runs a read-only hardware WMI/SMBIOS diagnostic readout (CPU/GPU temps, fan RPMs, power line, display Hz, battery limit, keyboard backlight hotkey & timeout state).

---

## Credits & License

Originally inspired by and compatible with the registry/settings format of [Acer-P-Helper](https://github.com/supesonly/Acer-P-Helper) (`PredatorControlApp`).

Licensed under the [MIT License](LICENSE).

## Disclaimer

This software communicates directly with laptop hardware firmware (EC/WMI). Use at your own risk.
