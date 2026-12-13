//! Direct port of upstream `DisplayItem.h` / `DisplayItem.cpp`.

use serde::{Deserialize, Serialize};

use crate::i18n::load_text;

/// All 13 built-in TrafficMonitor display items in exact upstream `enum DisplayItem` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayItem {
    Upload = 0,
    Download = 1,
    Cpu = 2,
    Memory = 3,
    GpuUsage = 4,
    CpuTemp = 5,
    GpuTemp = 6,
    HddTemp = 7,
    MainBoardTemp = 8,
    HddUsage = 9,
    TotalSpeed = 10,
    CpuFreq = 11,
    TodayTraffic = 12,
}

impl DisplayItem {
    /// Exact upstream `enum DisplayItem` order (0..12).
    pub const ALL: &'static [Self] = &[
        Self::Upload,
        Self::Download,
        Self::Cpu,
        Self::Memory,
        Self::GpuUsage,
        Self::CpuTemp,
        Self::GpuTemp,
        Self::HddTemp,
        Self::MainBoardTemp,
        Self::HddUsage,
        Self::TotalSpeed,
        Self::CpuFreq,
        Self::TodayTraffic,
    ];

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Upload),
            1 => Some(Self::Download),
            2 => Some(Self::Cpu),
            3 => Some(Self::Memory),
            4 => Some(Self::GpuUsage),
            5 => Some(Self::CpuTemp),
            6 => Some(Self::GpuTemp),
            7 => Some(Self::HddTemp),
            8 => Some(Self::MainBoardTemp),
            9 => Some(Self::HddUsage),
            10 => Some(Self::TotalSpeed),
            11 => Some(Self::CpuFreq),
            12 => Some(Self::TodayTraffic),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub const fn bit_mask(self) -> u32 {
        1u32 << (self as u32)
    }

    /// Direct port of `CommonDisplayItem::GetItemName()`.
    pub fn display_name(self) -> String {
        match self {
            Self::Upload => load_text("IDS_UPLOAD"),
            Self::Download => load_text("IDS_DOWNLOAD"),
            Self::TotalSpeed => load_text("IDS_TOTAL_NET_SPEED"),
            Self::Cpu => load_text("IDS_CPU_USAGE"),
            Self::Memory => load_text("IDS_MEMORY_USAGE"),
            Self::GpuUsage => load_text("IDS_GPU_USAGE"),
            Self::CpuTemp => load_text("IDS_CPU_TEMPERATURE"),
            Self::GpuTemp => load_text("IDS_GPU_TEMPERATURE"),
            Self::HddTemp => load_text("IDS_HDD_TEMPERATURE"),
            Self::MainBoardTemp => load_text("IDS_MAINBOARD_TEMPERATURE"),
            Self::HddUsage => load_text("IDS_HDD_USAGE"),
            Self::CpuFreq => load_text("IDS_CPU_FREQ"),
            Self::TodayTraffic => load_text("IDS_TRAFFIC_USED"),
        }
    }

    /// Direct port of `CommonDisplayItem::DefaultString(bool is_main_window)`.
    pub fn default_disp_string(self, is_main_window: bool) -> String {
        match self {
            Self::Upload => {
                if is_main_window {
                    format!("{}: ", load_text("IDS_UPLOAD_DISP"))
                } else {
                    "↑: ".to_owned()
                }
            }
            Self::Download => {
                if is_main_window {
                    format!("{}: ", load_text("IDS_DOWNLOAD_DISP"))
                } else {
                    "↓: ".to_owned()
                }
            }
            Self::TotalSpeed => "↑↓: ".to_owned(),
            Self::TodayTraffic => format!("{}: ", load_text("IDS_TRAFFIC_USED")),
            Self::Cpu | Self::CpuTemp => "CPU: ".to_owned(),
            Self::CpuFreq => format!("{}: ", load_text("IDS_CPU_FREQ")),
            Self::Memory => format!("{}: ", load_text("IDS_MEMORY_DISP")),
            Self::GpuUsage | Self::GpuTemp => format!("{}: ", load_text("IDS_GPU_DISP")),
            Self::HddTemp | Self::HddUsage => format!("{}: ", load_text("IDS_HDD_DISP")),
            Self::MainBoardTemp => format!("{}: ", load_text("IDS_MAINBOARD_DISP")),
        }
    }

    /// Direct port of `CSkinFile::GetDisplayItemXmlNodeName`.
    #[allow(dead_code)]
    pub const fn xml_node_name(self) -> &'static str {
        match self {
            Self::Upload => "up",
            Self::Download => "down",
            Self::TotalSpeed => "total_speed",
            Self::TodayTraffic => "today_traffic",
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::GpuUsage => "gpu",
            Self::CpuTemp => "cpu_temperature",
            Self::GpuTemp => "gpu_temperature",
            Self::HddTemp => "hdd_temperature",
            Self::MainBoardTemp => "main_board_temperature",
            Self::HddUsage => "hdd",
            Self::CpuFreq => "cpu_freq",
        }
    }

    /// Direct port of `CommonDisplayItem::GetItemIniKeyName`.
    pub const fn ini_key_name(self) -> &'static str {
        match self {
            Self::Upload => "up_string",
            Self::Download => "down_string",
            Self::Cpu => "cpu_string",
            Self::Memory => "memory_string",
            Self::GpuUsage => "gpu_string",
            Self::CpuTemp => "cpu_temp_string",
            Self::GpuTemp => "gpu_temp_string",
            Self::HddTemp => "hdd_temp_string",
            Self::MainBoardTemp => "main_board_temp_string",
            Self::HddUsage => "hdd_string",
            Self::TotalSpeed => "total_speed_string",
            Self::CpuFreq => "cpu_freq_string",
            Self::TodayTraffic => "today_traffic_string",
        }
    }

    pub fn from_xml_node_name(name: &str) -> Option<Self> {
        match name {
            "up" => Some(Self::Upload),
            "down" => Some(Self::Download),
            "total_speed" => Some(Self::TotalSpeed),
            "today_traffic" => Some(Self::TodayTraffic),
            "cpu" => Some(Self::Cpu),
            "memory" => Some(Self::Memory),
            "gpu" => Some(Self::GpuUsage),
            "cpu_temperature" | "cpu_temp" => Some(Self::CpuTemp),
            "gpu_temperature" | "gpu_temp" => Some(Self::GpuTemp),
            "hdd_temperature" | "hdd_temp" => Some(Self::HddTemp),
            "main_board_temperature" | "main_board_temp" => Some(Self::MainBoardTemp),
            "hdd" => Some(Self::HddUsage),
            "cpu_freq" => Some(Self::CpuFreq),
            _ => None,
        }
    }

    /// Upstream `CommonDisplayItem::GetItemValueSampleText(true)` for skin preview.
    pub const fn main_wnd_sample_text(self) -> &'static str {
        match self {
            Self::Upload => "88.8 KB/s",
            Self::Download => "88.9 KB/s",
            Self::TotalSpeed => "90 KB/s",
            Self::TodayTraffic => "100 MB",
            Self::Cpu => "50 %",
            Self::Memory => "51 %",
            Self::CpuTemp | Self::GpuTemp | Self::HddTemp | Self::MainBoardTemp => "40 °C",
            Self::CpuFreq => "1.0 GHz",
            Self::GpuUsage | Self::HddUsage => "99 %",
        }
    }
}

/// Hardware temperature monitoring bitmask (`enum HardwareItem`).
pub const HI_CPU: u32 = 1 << 0;
pub const HI_GPU: u32 = 1 << 1;
pub const HI_HDD: u32 = 1 << 2;
pub const HI_MBD: u32 = 1 << 3;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_item_indices_and_xml_names_are_stable() {
        for (index, item) in DisplayItem::ALL.iter().copied().enumerate() {
            assert_eq!(DisplayItem::from_index(index), Some(item));
            assert_eq!(
                DisplayItem::from_xml_node_name(item.xml_node_name()),
                Some(item)
            );
            assert_eq!(item.bit_mask(), 1 << index);
        }

        assert_eq!(DisplayItem::from_index(DisplayItem::ALL.len()), None);
        assert_eq!(DisplayItem::from_xml_node_name("unknown"), None);
    }
}
