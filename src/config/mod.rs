pub mod autostart;

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// Speed unit display mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpeedUnit {
    #[default]
    BytesPerSec,
    BitsPerSec,
}

/// Network adapter selection mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum AdapterSelection {
    #[default]
    Auto,
    All,
    Specific {
        luid: u64,
        name: String,
    },
}

/// Items that can be displayed on the floating window or taskbar widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayItem {
    Upload,
    Download,
    Cpu,
    Memory,
    Gpu,
    Disk,
    CpuFreq,
}

/// General application settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub auto_start: bool,
    pub refresh_interval_ms: u32,
    pub speed_unit: SpeedUnit,
    pub speed_short_mode: bool,
    pub swap_up_down: bool,
    pub adapter: AdapterSelection,
    pub record_history: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            auto_start: false,
            refresh_interval_ms: 1000,
            speed_unit: SpeedUnit::BytesPerSec,
            speed_short_mode: false,
            swap_up_down: false,
            adapter: AdapterSelection::Auto,
            record_history: true,
        }
    }
}

/// Floating main window settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FloatingConfig {
    pub visible: bool,
    pub always_on_top: bool,
    pub mouse_penetrate: bool,
    pub lock_position: bool,
    pub show_more_info: bool,
    pub opacity: u8,
    pub pos_x: i32,
    pub pos_y: i32,
    pub skin_name: String,
}

impl Default for FloatingConfig {
    fn default() -> Self {
        Self {
            visible: true,
            always_on_top: true,
            mouse_penetrate: false,
            lock_position: false,
            show_more_info: true,
            opacity: 235,
            pos_x: 120,
            pos_y: 120,
            skin_name: "default".to_owned(),
        }
    }
}

/// Taskbar embedded window settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskbarConfig {
    pub enabled: bool,
    pub auto_adapt_theme: bool,
    pub horizontal_arrange: bool,
    pub show_cpu_memory: bool,
    pub show_gpu_disk: bool,
    pub font_name: String,
    pub font_size: i32,
    pub dark_text_color: String,
    pub light_text_color: String,
    pub items: Vec<DisplayItem>,
}

impl Default for TaskbarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_adapt_theme: true,
            horizontal_arrange: false,
            show_cpu_memory: true,
            show_gpu_disk: false,
            font_name: "Segoe UI".to_owned(),
            font_size: 12,
            dark_text_color: "#F3F4F6".to_owned(),
            light_text_color: "#111827".to_owned(),
            items: vec![
                DisplayItem::Upload,
                DisplayItem::Download,
                DisplayItem::Cpu,
                DisplayItem::Memory,
            ],
        }
    }
}

/// Complete persisted application configuration.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub floating: FloatingConfig,
    pub taskbar: TaskbarConfig,
}

impl AppConfig {
    /// Resolve portable data directory next to the executable, falling back to current dir.
    pub fn data_dir() -> PathBuf {
        if let Ok(exe) = std::env::current_exe()
            && let Some(parent) = exe.parent()
        {
            return parent.to_path_buf();
        }
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }

    pub fn config_path() -> PathBuf {
        Self::data_dir().join("config.toml")
    }

    pub fn history_path() -> PathBuf {
        Self::data_dir().join("history_traffic.json")
    }

    pub fn skins_dir() -> PathBuf {
        Self::data_dir().join("skins")
    }

    pub fn load_from(path: &Path) -> AppResult<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        let mut cfg: Self = toml::from_str(&raw)?;
        cfg.sanitize();
        Ok(cfg)
    }

    pub fn save_to(&self, path: &Path) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = toml::to_string_pretty(self)?;
        fs::write(path, encoded)?;
        Ok(())
    }

    pub fn sanitize(&mut self) {
        self.general.refresh_interval_ms = self.general.refresh_interval_ms.clamp(250, 5000);
        self.floating.opacity = self.floating.opacity.clamp(40, 255);
        self.taskbar.font_size = self.taskbar.font_size.clamp(9, 24);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_and_sanitize() {
        let mut cfg = AppConfig::default();
        cfg.general.refresh_interval_ms = 50;
        cfg.floating.opacity = 5;
        cfg.sanitize();
        assert_eq!(cfg.general.refresh_interval_ms, 250);
        assert_eq!(cfg.floating.opacity, 40);

        let serialized = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(parsed.floating.skin_name, "default");
        assert_eq!(parsed.general.speed_unit, SpeedUnit::BytesPerSec);
    }
}
