pub mod autostart;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// Speed unit display base (Bytes/sec vs Bits/sec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpeedUnit {
    #[default]
    BytesPerSec,
    BitsPerSec,
}

/// Fixed or automatic speed scaling mode (matches original TrafficMonitor `SpeedUnit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpeedUnitSelect {
    #[default]
    Auto,
    FixedKb,
    FixedMb,
}

/// Memory display presentation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryDisplayMode {
    #[default]
    Percentage,
    Used,
    Available,
}

/// Temperature display unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TemperatureUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

/// Double-click action on main/taskbar windows (matches original `DoubleClickAction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DoubleClickAction {
    #[default]
    ConnectionInfo,
    HistoryTraffic,
    ShowMoreInfo,
    Options,
    TaskManager,
    ChangeSkin,
    None,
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

/// All 13 built-in TrafficMonitor display items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayItem {
    Upload,
    Download,
    TotalSpeed,
    TodayTraffic,
    Cpu,
    Memory,
    GpuUsage,
    HddUsage,
    CpuFreq,
    CpuTemp,
    GpuTemp,
    HddTemp,
    MainBoardTemp,
}

impl DisplayItem {
    pub const ALL: [Self; 13] = [
        Self::Upload,
        Self::Download,
        Self::TotalSpeed,
        Self::TodayTraffic,
        Self::Cpu,
        Self::Memory,
        Self::GpuUsage,
        Self::HddUsage,
        Self::CpuFreq,
        Self::CpuTemp,
        Self::GpuTemp,
        Self::HddTemp,
        Self::MainBoardTemp,
    ];

    pub fn default_label(self) -> &'static str {
        match self {
            Self::Upload => "上传",
            Self::Download => "下载",
            Self::TotalSpeed => "总速",
            Self::TodayTraffic => "今日",
            Self::Cpu => "CPU",
            Self::Memory => "内存",
            Self::GpuUsage => "GPU",
            Self::HddUsage => "硬盘",
            Self::CpuFreq => "主频",
            Self::CpuTemp => "CPU温度",
            Self::GpuTemp => "GPU温度",
            Self::HddTemp => "硬盘温度",
            Self::MainBoardTemp => "主板温度",
        }
    }

    pub fn xml_node_name(self) -> &'static str {
        match self {
            Self::Upload => "up",
            Self::Download => "down",
            Self::TotalSpeed => "total_speed",
            Self::TodayTraffic => "today_traffic",
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::GpuUsage => "gpu",
            Self::HddUsage => "hdd",
            Self::CpuFreq => "cpu_freq",
            Self::CpuTemp => "cpu_temp",
            Self::GpuTemp => "gpu_temp",
            Self::HddTemp => "hdd_temp",
            Self::MainBoardTemp => "main_board_temp",
        }
    }
}

/// Unified identifier for either a built-in item or a loaded C++ plugin item.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskbarEntry {
    Builtin { item: DisplayItem },
    Plugin { item_id: String },
}

/// Threshold alert notification settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationConfig {
    pub traffic_tip_enable: bool,
    pub traffic_tip_mb: u64,
    pub memory_tip_enable: bool,
    pub memory_tip_percent: u8,
    pub cpu_temp_tip_enable: bool,
    pub cpu_temp_tip_celsius: u8,
    pub gpu_temp_tip_enable: bool,
    pub gpu_temp_tip_celsius: u8,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            traffic_tip_enable: false,
            traffic_tip_mb: 1024,
            memory_tip_enable: false,
            memory_tip_percent: 85,
            cpu_temp_tip_enable: false,
            cpu_temp_tip_celsius: 85,
            gpu_temp_tip_enable: false,
            gpu_temp_tip_celsius: 85,
        }
    }
}

/// General application settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub auto_start: bool,
    pub refresh_interval_ms: u32,
    pub speed_unit: SpeedUnit,
    pub speed_unit_select: SpeedUnitSelect,
    pub speed_short_mode: bool,
    pub separate_value_unit_with_space: bool,
    pub hide_unit: bool,
    pub hide_percent: bool,
    pub swap_up_down: bool,
    pub memory_display_mode: MemoryDisplayMode,
    pub temperature_unit: TemperatureUnit,
    pub enable_hardware_temperature: bool,
    pub adapter: AdapterSelection,
    pub record_history: bool,
    pub disabled_plugins: BTreeSet<String>,
    pub custom_labels: BTreeMap<String, String>,
    pub notifications: NotificationConfig,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            auto_start: false,
            refresh_interval_ms: 1000,
            speed_unit: SpeedUnit::BytesPerSec,
            speed_unit_select: SpeedUnitSelect::Auto,
            speed_short_mode: false,
            separate_value_unit_with_space: true,
            hide_unit: false,
            hide_percent: false,
            swap_up_down: false,
            memory_display_mode: MemoryDisplayMode::Percentage,
            temperature_unit: TemperatureUnit::Celsius,
            enable_hardware_temperature: true,
            adapter: AdapterSelection::Auto,
            record_history: true,
            disabled_plugins: BTreeSet::new(),
            custom_labels: BTreeMap::new(),
            notifications: NotificationConfig::default(),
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
    pub hide_on_fullscreen: bool,
    pub snap_to_screen_edge: bool,
    pub show_more_info: bool,
    pub double_click_action: DoubleClickAction,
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
            hide_on_fullscreen: true,
            snap_to_screen_edge: true,
            show_more_info: true,
            double_click_action: DoubleClickAction::ConnectionInfo,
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
    pub transparent_bg: bool,
    pub colorful_items: bool,
    pub horizontal_arrange: bool,
    pub value_right_align: bool,
    pub position_on_left: bool,
    pub show_resource_graph: bool,
    pub show_net_speed: bool,
    pub show_cpu_memory: bool,
    pub show_gpu_disk: bool,
    pub show_temperatures: bool,
    pub show_extra_temps: bool,
    pub show_freq_traffic: bool,
    pub show_plugins: bool,
    pub double_click_action: DoubleClickAction,
    pub font_name: String,
    pub font_size: i32,
    pub opacity: u8,
    pub win11_right_margin_px: i32,
    pub dark_text_color: String,
    pub light_text_color: String,
    pub items: Vec<TaskbarEntry>,
}

impl Default for TaskbarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_adapt_theme: true,
            transparent_bg: true,
            colorful_items: false,
            horizontal_arrange: false,
            value_right_align: true,
            position_on_left: false,
            show_resource_graph: true,
            show_net_speed: true,
            show_cpu_memory: true,
            show_gpu_disk: true,
            show_temperatures: true,
            show_extra_temps: false,
            show_freq_traffic: false,
            show_plugins: true,
            double_click_action: DoubleClickAction::HistoryTraffic,
            font_name: "Microsoft YaHei UI".to_owned(),
            font_size: 12,
            opacity: 255,
            win11_right_margin_px: 196,
            dark_text_color: "#FFFFFF".to_owned(),
            light_text_color: "#000000".to_owned(),
            items: vec![
                TaskbarEntry::Builtin {
                    item: DisplayItem::Upload,
                },
                TaskbarEntry::Builtin {
                    item: DisplayItem::Download,
                },
                TaskbarEntry::Builtin {
                    item: DisplayItem::Cpu,
                },
                TaskbarEntry::Builtin {
                    item: DisplayItem::Memory,
                },
                TaskbarEntry::Builtin {
                    item: DisplayItem::GpuUsage,
                },
                TaskbarEntry::Builtin {
                    item: DisplayItem::HddUsage,
                },
                TaskbarEntry::Builtin {
                    item: DisplayItem::CpuTemp,
                },
                TaskbarEntry::Builtin {
                    item: DisplayItem::GpuTemp,
                },
            ],
        }
    }
}

impl TaskbarConfig {
    /// Resolve the ordered list of built-in metrics currently enabled on the taskbar.
    pub fn active_builtin_items(&self, swap_up_down: bool) -> Vec<DisplayItem> {
        let mut out = Vec::with_capacity(12);
        if self.show_net_speed {
            if swap_up_down {
                out.push(DisplayItem::Download);
                out.push(DisplayItem::Upload);
            } else {
                out.push(DisplayItem::Upload);
                out.push(DisplayItem::Download);
            }
        }
        if self.show_cpu_memory {
            out.push(DisplayItem::Cpu);
            out.push(DisplayItem::Memory);
        }
        if self.show_gpu_disk {
            out.push(DisplayItem::GpuUsage);
            out.push(DisplayItem::HddUsage);
        }
        if self.show_temperatures {
            out.push(DisplayItem::CpuTemp);
            out.push(DisplayItem::GpuTemp);
        }
        if self.show_extra_temps {
            out.push(DisplayItem::HddTemp);
            out.push(DisplayItem::MainBoardTemp);
        }
        if self.show_freq_traffic {
            out.push(DisplayItem::CpuFreq);
            out.push(DisplayItem::TodayTraffic);
        }
        out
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

    pub fn plugins_dir() -> PathBuf {
        Self::data_dir().join("plugins")
    }

    pub fn plugin_config_dir() -> PathBuf {
        Self::data_dir().join("plugins_config")
    }

    pub fn label_for(&self, item: DisplayItem) -> String {
        self.general
            .custom_labels
            .get(item.xml_node_name())
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| item.default_label().to_owned())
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
        self.taskbar.opacity = self.taskbar.opacity.clamp(80, 255);
        self.taskbar.win11_right_margin_px = self.taskbar.win11_right_margin_px.clamp(80, 480);
        self.general.notifications.memory_tip_percent =
            self.general.notifications.memory_tip_percent.clamp(50, 99);
        self.general.notifications.cpu_temp_tip_celsius = self
            .general
            .notifications
            .cpu_temp_tip_celsius
            .clamp(50, 110);
        self.general.notifications.gpu_temp_tip_celsius = self
            .general
            .notifications
            .gpu_temp_tip_celsius
            .clamp(50, 110);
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
        assert!(parsed.taskbar.show_plugins);

        let items = parsed.taskbar.active_builtin_items(false);
        assert_eq!(
            items,
            vec![
                DisplayItem::Upload,
                DisplayItem::Download,
                DisplayItem::Cpu,
                DisplayItem::Memory,
                DisplayItem::GpuUsage,
                DisplayItem::HddUsage,
                DisplayItem::CpuTemp,
                DisplayItem::GpuTemp,
            ]
        );
    }
}
