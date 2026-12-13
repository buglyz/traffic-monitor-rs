pub mod autostart;
pub mod display_item;
pub mod presets;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use display_item::{DisplayItem, HI_CPU, HI_GPU, HI_HDD, HI_MBD};
pub use presets::{TASKBAR_DEFAULT_STYLE_NUM, TaskbarStylePreset, compute_usage_graph_color};

use crate::error::AppResult;

pub const fn colorref(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// Direct port of upstream `FontInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontInfo {
    pub name: String,
    pub size: i32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike_out: bool,
}

impl Default for FontInfo {
    fn default() -> Self {
        Self {
            name: "微软雅黑".to_owned(),
            size: 9,
            bold: false,
            italic: false,
            underline: false,
            strike_out: false,
        }
    }
}

impl FontInfo {
    /// Upstream `FontSizeToLfHeight(int font_size, int dpi)`.
    pub fn to_lf_height(&self, dpi: u32) -> i32 {
        let effective_dpi = if dpi == 0 { 96 } else { dpi } as i32;
        -((self.size.clamp(5, 72) * effective_dpi + 36) / 72)
    }

    #[allow(dead_code)]
    pub fn style_bits(&self) -> u32 {
        let mut bits = 0u32;
        if self.bold {
            bits |= 1 << 0;
        }
        if self.italic {
            bits |= 1 << 1;
        }
        if self.underline {
            bits |= 1 << 2;
        }
        if self.strike_out {
            bits |= 1 << 3;
        }
        bits
    }

    pub fn set_style_bits(&mut self, bits: u32) {
        self.bold = (bits & (1 << 0)) != 0;
        self.italic = (bits & (1 << 1)) != 0;
        self.underline = (bits & (1 << 2)) != 0;
        self.strike_out = (bits & (1 << 3)) != 0;
    }
}

/// Upstream `TaskbarItemColor` (separate label & value colors per display item).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskbarItemColor {
    pub label: u32,
    pub value: u32,
}

impl Default for TaskbarItemColor {
    fn default() -> Self {
        Self {
            label: colorref(255, 255, 255),
            value: colorref(255, 255, 255),
        }
    }
}

/// Speed unit display base (Bytes/sec vs Bits/sec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpeedUnit {
    #[default]
    BytesPerSec,
    BitsPerSec,
}

/// Upstream `enum class SpeedUnit` (AUTO, KBPS, MBPS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpeedUnitSelect {
    #[default]
    Auto,
    FixedKb,
    FixedMb,
}

/// Upstream `enum class MemoryDisplay`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryDisplayMode {
    #[default]
    Percentage,
    Used,
    Available,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TemperatureUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

/// Upstream `enum class DoubleClickAction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DoubleClickAction {
    #[default]
    ConnectionInfo,
    HistoryTraffic,
    ShowMoreInfo,
    Options,
    TaskManager,
    SpecificApp,
    ChangeSkin,
    None,
}

impl DoubleClickAction {
    pub const fn to_combo_index(self) -> usize {
        match self {
            Self::ConnectionInfo => 0,
            Self::HistoryTraffic => 1,
            Self::ShowMoreInfo => 2,
            Self::Options => 3,
            Self::TaskManager => 4,
            Self::SpecificApp => 5,
            Self::ChangeSkin => 6,
            Self::None => 7,
        }
    }

    pub const fn from_combo_index(idx: usize) -> Self {
        match idx {
            0 => Self::ConnectionInfo,
            1 => Self::HistoryTraffic,
            2 => Self::ShowMoreInfo,
            3 => Self::Options,
            4 => Self::TaskManager,
            5 => Self::SpecificApp,
            6 => Self::ChangeSkin,
            _ => Self::None,
        }
    }
}

/// Upstream `enum class HistoryTrafficViewType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HistoryViewType {
    #[default]
    Day,
    Week,
    Month,
    Quarter,
    Year,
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

/// Upstream `PublicSettingData` shared by main window and taskbar window.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PublicDisplaySettings {
    pub specify_each_item_color: bool,
    pub font: FontInfo,
    pub disp_str: BTreeMap<String, String>,
    pub speed_short_mode: bool,
    pub separate_value_unit_with_space: bool,
    pub show_tool_tip: bool,
    pub memory_display: MemoryDisplayMode,
    pub unit_byte: bool,
    pub speed_unit: SpeedUnitSelect,
    pub hide_unit: bool,
    pub hide_percent: bool,
    pub double_click_action: DoubleClickAction,
    pub double_click_exe: String,
}

impl Default for PublicDisplaySettings {
    fn default() -> Self {
        Self {
            specify_each_item_color: false,
            font: FontInfo::default(),
            disp_str: BTreeMap::new(),
            speed_short_mode: false,
            separate_value_unit_with_space: true,
            show_tool_tip: true,
            memory_display: MemoryDisplayMode::Percentage,
            unit_byte: true,
            speed_unit: SpeedUnitSelect::Auto,
            hide_unit: false,
            hide_percent: false,
            double_click_action: DoubleClickAction::ConnectionInfo,
            double_click_exe: String::new(),
        }
    }
}

impl PublicDisplaySettings {
    pub fn label_for(&self, item: DisplayItem, is_main_window: bool) -> String {
        self.disp_str
            .get(item.ini_key_name())
            .cloned()
            .unwrap_or_else(|| item.default_disp_string(is_main_window))
    }

    pub fn plugin_label_for(&self, plugin_id: &str, default_label: &str) -> String {
        self.disp_str
            .get(plugin_id)
            .cloned()
            .unwrap_or_else(|| format!("{default_label} "))
    }

    pub const fn speed_unit_base(&self) -> SpeedUnit {
        if self.unit_byte {
            SpeedUnit::BytesPerSec
        } else {
            SpeedUnit::BitsPerSec
        }
    }
}

/// Threshold alert notification settings (matches `GeneralSettingData` notification section).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationConfig {
    pub traffic_tip_enable: bool,
    pub traffic_tip_value: u64,
    pub traffic_tip_unit: u8, // 0: MB, 1: GB
    pub memory_tip_enable: bool,
    pub memory_tip_percent: u8,
    pub cpu_temp_tip_enable: bool,
    pub cpu_temp_tip_celsius: u8,
    pub gpu_temp_tip_enable: bool,
    pub gpu_temp_tip_celsius: u8,
    pub hdd_temp_tip_enable: bool,
    pub hdd_temp_tip_celsius: u8,
    pub mainboard_temp_tip_enable: bool,
    pub mainboard_temp_tip_celsius: u8,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            traffic_tip_enable: false,
            traffic_tip_value: 200,
            traffic_tip_unit: 0,
            memory_tip_enable: false,
            memory_tip_percent: 80,
            cpu_temp_tip_enable: false,
            cpu_temp_tip_celsius: 80,
            gpu_temp_tip_enable: false,
            gpu_temp_tip_celsius: 80,
            hdd_temp_tip_enable: false,
            hdd_temp_tip_celsius: 80,
            mainboard_temp_tip_enable: false,
            mainboard_temp_tip_celsius: 80,
        }
    }
}

impl NotificationConfig {
    pub const fn traffic_tip_mb(&self) -> u64 {
        if self.traffic_tip_unit == 1 {
            self.traffic_tip_value.saturating_mul(1024)
        } else {
            self.traffic_tip_value
        }
    }
}

/// Direct port of upstream `GeneralSettingData` + global `MainConfigData` fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub check_update_when_start: bool,
    pub update_source: u8, // 0: GitHub, 1: Gitee
    pub auto_start: bool,
    pub auto_run_by_task_scheduler: bool,
    pub show_notify_icon: bool,
    pub notify_icon_selected: u8,
    pub notify_icon_auto_adapt: bool,
    pub language_bcp47: String,
    pub show_all_interface: bool,
    pub cpu_usage_by_pdh: bool,
    pub portable_mode: bool,
    pub refresh_interval_ms: u32,
    pub hardware_monitor_item: u32,
    pub hard_disk_name: String,
    pub cpu_core_name: String,
    pub temperature_unit: TemperatureUnit,
    pub adapter: AdapterSelection,
    pub record_history: bool,
    pub use_log_scale: bool,
    pub history_view_type: HistoryViewType,
    pub sunday_first: bool,
    pub connections_hide: BTreeSet<String>,
    pub disabled_plugins: BTreeSet<String>,
    pub notifications: NotificationConfig,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            check_update_when_start: false,
            update_source: 0,
            auto_start: false,
            auto_run_by_task_scheduler: false,
            show_notify_icon: true,
            notify_icon_selected: 0,
            notify_icon_auto_adapt: true,
            language_bcp47: String::new(),
            show_all_interface: true,
            cpu_usage_by_pdh: false,
            portable_mode: true,
            refresh_interval_ms: 1000,
            hardware_monitor_item: 0,
            hard_disk_name: String::new(),
            cpu_core_name: String::new(),
            temperature_unit: TemperatureUnit::Celsius,
            adapter: AdapterSelection::Auto,
            record_history: true,
            use_log_scale: false,
            history_view_type: HistoryViewType::Day,
            sunday_first: true,
            connections_hide: BTreeSet::new(),
            disabled_plugins: BTreeSet::new(),
            notifications: NotificationConfig::default(),
        }
    }
}

impl GeneralConfig {
    pub const fn is_hardware_enabled(&self, flag: u32) -> bool {
        (self.hardware_monitor_item & flag) != 0
    }

    pub fn set_hardware_enabled(&mut self, flag: u32, enable: bool) {
        if enable {
            self.hardware_monitor_item |= flag;
        } else {
            self.hardware_monitor_item &= !flag;
        }
    }
}

/// Direct port of upstream `MainWndSettingData` + main window `MainConfigData`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FloatingConfig {
    pub visible: bool,
    pub always_on_top: bool,
    pub mouse_penetrate: bool,
    pub lock_position: bool,
    pub hide_on_fullscreen: bool,
    pub allow_out_of_border: bool,
    pub show_more_info: bool,
    pub swap_up_down: bool,
    /// Transparency percentage 0..=100 (matches upstream `m_transparency`).
    pub transparency_percent: u8,
    pub pos_x: i32,
    pub pos_y: i32,
    pub skin_name: String,
    pub skin_auto_adapt: bool,
    pub skin_name_light_mode: String,
    pub skin_name_dark_mode: String,
    pub text_colors: BTreeMap<DisplayItem, u32>,
    pub public: PublicDisplaySettings,
}

impl Default for FloatingConfig {
    fn default() -> Self {
        let mut text_colors = BTreeMap::new();
        for &item in DisplayItem::ALL {
            text_colors.insert(item, colorref(163, 244, 152));
        }
        Self {
            visible: true,
            always_on_top: true,
            mouse_penetrate: false,
            lock_position: false,
            hide_on_fullscreen: true,
            allow_out_of_border: false,
            show_more_info: true,
            swap_up_down: false,
            transparency_percent: 100,
            pos_x: 120,
            pos_y: 120,
            skin_name: "0默认皮肤".to_owned(),
            skin_auto_adapt: false,
            skin_name_light_mode: "默认皮肤2".to_owned(),
            skin_name_dark_mode: "0默认皮肤".to_owned(),
            text_colors,
            public: PublicDisplaySettings {
                font: FontInfo {
                    name: "微软雅黑".to_owned(),
                    size: 10,
                    ..FontInfo::default()
                },
                ..PublicDisplaySettings::default()
            },
        }
    }
}

impl FloatingConfig {
    pub fn alpha_byte(&self) -> u8 {
        ((u16::from(self.transparency_percent.clamp(20, 100)) * 255) / 100) as u8
    }

    pub fn text_color_for(&self, item: DisplayItem) -> u32 {
        if self.public.specify_each_item_color {
            self.text_colors
                .get(&item)
                .copied()
                .unwrap_or_else(|| self.primary_text_color())
        } else {
            self.primary_text_color()
        }
    }

    pub fn primary_text_color(&self) -> u32 {
        self.text_colors
            .get(&DisplayItem::Upload)
            .or_else(|| self.text_colors.values().next())
            .copied()
            .unwrap_or(colorref(255, 255, 255))
    }
}

/// Direct port of upstream `TaskBarSettingData`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskbarConfig {
    pub enabled: bool,
    pub back_color: u32,
    pub transparent_color: u32,
    pub status_bar_color: u32,
    pub transparent_bg: bool,
    pub text_colors: BTreeMap<DisplayItem, TaskbarItemColor>,
    pub auto_adapt_light_theme: bool,
    pub dark_default_style: usize,
    pub light_default_style: usize,
    pub auto_set_background_color: bool,
    pub auto_save_color_to_preset: bool,
    pub presets: [TaskbarStylePreset; TASKBAR_DEFAULT_STYLE_NUM],

    pub display_items: BTreeSet<DisplayItem>,
    pub item_order: Vec<usize>,
    pub plugin_display_items: BTreeSet<String>,

    pub show_taskbar_wnd_in_secondary_display: bool,
    pub secondary_display_index: usize,
    pub value_right_align: bool,
    pub digits_number: u8,
    pub horizontal_arrange: bool,
    pub show_status_bar: bool,
    pub tbar_wnd_on_left: bool,
    pub tbar_wnd_snap: bool,
    pub cm_graph_type: bool,
    pub show_graph_dashed_box: bool,

    pub item_space: i32,
    pub vertical_margin: i32,
    pub window_offset_top: i32,
    pub window_offset_left: i32,
    pub avoid_overlap_with_widgets: bool,
    pub taskbar_left_space_win11: i32,
    pub taskbar_right_space_win11: i32,

    pub show_netspeed_figure: bool,
    pub netspeed_figure_max_value: u64,
    pub netspeed_figure_max_value_unit: u8, // 0: KB, 1: MB
    pub graph_color_following_system: bool,

    pub public: PublicDisplaySettings,
}

impl Default for TaskbarConfig {
    fn default() -> Self {
        let presets = TaskbarStylePreset::default_presets();
        let mut display_items = BTreeSet::new();
        display_items.insert(DisplayItem::Upload);
        display_items.insert(DisplayItem::Download);
        display_items.insert(DisplayItem::Cpu);
        display_items.insert(DisplayItem::Memory);

        Self {
            enabled: true,
            back_color: presets[0].back_color,
            transparent_color: presets[0].transparent_color,
            status_bar_color: presets[0].status_bar_color,
            transparent_bg: true,
            text_colors: presets[0].text_colors.clone(),
            auto_adapt_light_theme: true,
            dark_default_style: 0,
            light_default_style: 3,
            auto_set_background_color: false,
            auto_save_color_to_preset: true,
            presets,

            display_items,
            item_order: (0..DisplayItem::ALL.len()).collect(),
            plugin_display_items: BTreeSet::new(),

            show_taskbar_wnd_in_secondary_display: false,
            secondary_display_index: 0,
            value_right_align: false,
            digits_number: 4,
            horizontal_arrange: false,
            show_status_bar: true,
            tbar_wnd_on_left: false,
            tbar_wnd_snap: false,
            cm_graph_type: false,
            show_graph_dashed_box: true,

            item_space: 4,
            vertical_margin: 0,
            window_offset_top: 0,
            window_offset_left: 0,
            avoid_overlap_with_widgets: false,
            taskbar_left_space_win11: 140,
            taskbar_right_space_win11: 196,

            show_netspeed_figure: false,
            netspeed_figure_max_value: 512,
            netspeed_figure_max_value_unit: 0,
            graph_color_following_system: false,

            public: PublicDisplaySettings {
                font: FontInfo {
                    name: "微软雅黑".to_owned(),
                    size: 9,
                    ..FontInfo::default()
                },
                double_click_action: DoubleClickAction::ConnectionInfo,
                ..PublicDisplaySettings::default()
            },
        }
    }
}

impl TaskbarConfig {
    pub fn netspeed_figure_max_bytes(&self) -> u64 {
        let base = self.netspeed_figure_max_value.max(1);
        if self.netspeed_figure_max_value_unit == 0 {
            base.saturating_mul(1024)
        } else {
            base.saturating_mul(1024 * 1024)
        }
    }

    pub fn apply_preset(&mut self, index: usize) {
        if let Some(preset) = self.presets.get(index).cloned()
            && preset.is_valid()
        {
            self.text_colors = preset.text_colors;
            self.back_color = preset.back_color;
            self.transparent_color = preset.transparent_color;
            self.status_bar_color = preset.status_bar_color;
            self.public.specify_each_item_color = preset.specify_each_item_color;
        }
    }

    pub fn save_current_to_preset(&mut self, index: usize) {
        if index < self.presets.len() {
            let candidate = TaskbarStylePreset {
                text_colors: self.text_colors.clone(),
                back_color: self.back_color,
                transparent_color: self.transparent_color,
                status_bar_color: self.status_bar_color,
                specify_each_item_color: self.public.specify_each_item_color,
            };
            if candidate.is_valid() {
                self.presets[index] = candidate;
            }
        }
    }

    pub fn colors_for(&self, item: DisplayItem) -> TaskbarItemColor {
        if self.public.specify_each_item_color {
            self.text_colors
                .get(&item)
                .copied()
                .unwrap_or_else(|| self.primary_colors())
        } else {
            let primary = self.primary_colors();
            TaskbarItemColor {
                label: primary.label,
                value: primary.label,
            }
        }
    }

    pub fn primary_colors(&self) -> TaskbarItemColor {
        self.text_colors
            .get(&DisplayItem::Upload)
            .or_else(|| self.text_colors.values().next())
            .copied()
            .unwrap_or_default()
    }

    /// Direct port of `CTaskbarItemOrderHelper::NormalizeItemOrder`.
    pub fn normalize_item_order(&mut self) {
        let n = DisplayItem::ALL.len();
        let mut seen = BTreeSet::new();
        let mut clean = Vec::with_capacity(n);
        for &idx in &self.item_order {
            if idx < n && seen.insert(idx) {
                clean.push(idx);
            }
        }
        for idx in 0..n {
            if seen.insert(idx) {
                clean.push(idx);
            }
        }
        self.item_order = clean;
    }

    /// Returns enabled built-in items in the exact configured order.
    pub fn ordered_active_builtins(&self) -> Vec<DisplayItem> {
        let mut out = Vec::new();
        for &idx in &self.item_order {
            if let Some(item) = DisplayItem::from_index(idx)
                && self.display_items.contains(&item)
            {
                out.push(item);
            }
        }
        if out.is_empty() && self.plugin_display_items.is_empty() {
            out.push(DisplayItem::Upload);
        }
        out
    }

    #[allow(dead_code)]
    pub fn toggle_item(&mut self, item: DisplayItem) {
        if self.display_items.contains(&item) {
            self.display_items.remove(&item);
            if self.display_items.is_empty() && self.plugin_display_items.is_empty() {
                self.display_items.insert(DisplayItem::Upload);
            }
        } else {
            self.display_items.insert(item);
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

    pub fn language_dir() -> PathBuf {
        Self::data_dir().join("language")
    }

    pub fn plugins_dir() -> PathBuf {
        Self::data_dir().join("plugins")
    }

    pub fn plugin_config_dir() -> PathBuf {
        Self::data_dir().join("plugins_config")
    }

    pub fn load_from(path: &Path) -> AppResult<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        let mut cfg: Self = toml::from_str(&raw).unwrap_or_default();
        cfg.sanitize();
        Ok(cfg)
    }

    pub fn save_to(&self, path: &Path) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let toml_text = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, toml_text)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn sanitize(&mut self) {
        self.general.refresh_interval_ms = self.general.refresh_interval_ms.clamp(200, 30_000);
        self.floating.transparency_percent = self.floating.transparency_percent.clamp(20, 100);
        self.taskbar.item_space = self.taskbar.item_space.clamp(0, 32);
        self.taskbar.vertical_margin = self.taskbar.vertical_margin.clamp(-10, 10);
        self.taskbar.window_offset_top = self.taskbar.window_offset_top.clamp(-20, 20);
        self.taskbar.window_offset_left = self.taskbar.window_offset_left.clamp(-800, 800);
        self.taskbar.digits_number = self.taskbar.digits_number.clamp(3, 7);
        self.taskbar.dark_default_style = self
            .taskbar
            .dark_default_style
            .min(TASKBAR_DEFAULT_STYLE_NUM - 1);
        self.taskbar.light_default_style = self
            .taskbar
            .light_default_style
            .min(TASKBAR_DEFAULT_STYLE_NUM - 1);
        self.taskbar.normalize_item_order();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_presets() {
        let mut cfg = AppConfig::default();
        cfg.taskbar.apply_preset(1);
        assert!(cfg.taskbar.public.specify_each_item_color);
        cfg.taskbar.apply_preset(2);
        assert_eq!(cfg.taskbar.back_color, colorref(210, 210, 211));
        cfg.sanitize();
        let serialized = toml::to_string(&cfg);
        assert!(serialized.is_ok());
    }

    #[test]
    fn sanitize_clamps_settings_and_repairs_duplicate_item_order() {
        let mut cfg = AppConfig::default();
        cfg.general.refresh_interval_ms = 1;
        cfg.floating.transparency_percent = 101;
        cfg.taskbar.item_space = -1;
        cfg.taskbar.vertical_margin = -99;
        cfg.taskbar.window_offset_top = 99;
        cfg.taskbar.window_offset_left = -900;
        cfg.taskbar.digits_number = 9;
        cfg.taskbar.dark_default_style = usize::MAX;
        cfg.taskbar.light_default_style = 99;
        cfg.taskbar.item_order = vec![5, 5, DisplayItem::ALL.len(), 1];

        cfg.sanitize();

        assert_eq!(cfg.general.refresh_interval_ms, 200);
        assert_eq!(cfg.floating.transparency_percent, 100);
        assert_eq!(cfg.taskbar.item_space, 0);
        assert_eq!(cfg.taskbar.vertical_margin, -10);
        assert_eq!(cfg.taskbar.window_offset_top, 20);
        assert_eq!(cfg.taskbar.window_offset_left, -800);
        assert_eq!(cfg.taskbar.digits_number, 7);
        assert_eq!(
            cfg.taskbar.dark_default_style,
            TASKBAR_DEFAULT_STYLE_NUM - 1
        );
        assert_eq!(
            cfg.taskbar.light_default_style,
            TASKBAR_DEFAULT_STYLE_NUM - 1
        );
        assert_eq!(&cfg.taskbar.item_order[..2], &[5, 1]);
        assert_eq!(cfg.taskbar.item_order.len(), DisplayItem::ALL.len());
        assert_eq!(
            cfg.taskbar
                .item_order
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
                .len(),
            DisplayItem::ALL.len()
        );
    }
}
