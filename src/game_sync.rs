use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::system::app_data_dir;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct GameProfile {
    #[serde(default)]
    pub executable_name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "default_power")]
    pub power_mode: u8,
    #[serde(default = "default_fan")]
    pub fan_mode: u8,
    #[serde(default = "default_neg1")]
    pub cpu_fan_speed: i32,
    #[serde(default = "default_neg1")]
    pub gpu_fan_speed: i32,
    #[serde(default = "default_neg1")]
    pub refresh_rate: i32,
    #[serde(default = "default_neg1")]
    pub battery_limit: i32,
    #[serde(default = "default_neg1")]
    pub rgb_mode: i32,
    #[serde(default = "default_neg1")]
    pub rgb_brightness: i32,
    #[serde(default = "default_neg1")]
    pub rgb_speed: i32,
    #[serde(default = "default_neg1")]
    pub rgb_r: i32,
    #[serde(default = "default_neg1")]
    pub rgb_g: i32,
    #[serde(default = "default_neg1")]
    pub rgb_b: i32,
}

fn default_power() -> u8 {
    0x01
}
fn default_fan() -> u8 {
    0x01
}
fn default_neg1() -> i32 {
    -1
}

impl Default for GameProfile {
    fn default() -> Self {
        Self {
            executable_name: String::new(),
            display_name: String::new(),
            power_mode: 0x04,
            fan_mode: 0x01,
            cpu_fan_speed: 60,
            gpu_fan_speed: 60,
            refresh_rate: -1,
            battery_limit: -1,
            rgb_mode: -1,
            rgb_brightness: 100,
            rgb_speed: 50,
            rgb_r: 0,
            rgb_g: 200,
            rgb_b: 160,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DashboardSnapshot {
    pub power_mode: u8,
    pub fan_mode: u8,
    pub cpu_fan_speed: u8,
    pub gpu_fan_speed: u8,
    pub fan_curve_was_enabled: bool,
    pub refresh_rate: u32,
    pub battery_limit: bool,
    pub rgb_mode: u8,
    pub rgb_brightness: u8,
    pub rgb_speed: u8,
    pub rgb_r: u8,
    pub rgb_g: u8,
    pub rgb_b: u8,
    pub backlight_timeout: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct GameSyncConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub profiles: Vec<GameProfile>,
}

impl GameSyncConfig {
    fn config_path() -> PathBuf {
        app_data_dir().join("game_sync.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn upsert(&mut self, profile: GameProfile) {
        if let Some(existing) = self
            .profiles
            .iter_mut()
            .find(|p| p.executable_name.eq_ignore_ascii_case(&profile.executable_name))
        {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
        self.save();
    }

    pub fn remove(&mut self, exe_name: &str) {
        self.profiles
            .retain(|p| !p.executable_name.eq_ignore_ascii_case(exe_name));
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_csharp_game_sync_json() {
        let json = r#"{
            "Enabled": true,
            "Profiles": [{
                "ExecutableName": "VALORANT-Win64-Shipping.exe",
                "DisplayName": "Valorant",
                "PowerMode": 4,
                "FanMode": 2,
                "CpuFanSpeed": 75,
                "GpuFanSpeed": 80,
                "RefreshRate": 165,
                "BatteryLimit": 1,
                "RgbMode": 0,
                "RgbBrightness": 90,
                "RgbSpeed": 50,
                "RgbR": 255,
                "RgbG": 0,
                "RgbB": 64
            }]
        }"#;
        let cfg: GameSyncConfig = serde_json::from_str(json).unwrap();
        assert!(cfg.enabled);
        assert_eq!(cfg.profiles.len(), 1);
        assert_eq!(cfg.profiles[0].display_name, "Valorant");
        assert_eq!(cfg.profiles[0].power_mode, 4);
    }
}
