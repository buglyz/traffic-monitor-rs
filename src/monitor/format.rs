//! Direct port of upstream `Common.cpp` formatting routines and `DisplayItem.cpp` value/sample formatters.

use std::fmt::Write as _;

use crate::config::{
    AppConfig, DisplayItem, MemoryDisplayMode, PublicDisplaySettings, SpeedUnit, SpeedUnitSelect,
    TaskbarConfig, TemperatureUnit,
};
use crate::monitor::MonitorSnapshot;

/// Direct port of `CCommon::DataSizeToString` + `/s` suffix rules from `DisplayItem.cpp`.
pub fn format_speed_ex(
    bytes_per_sec: f64,
    unit: SpeedUnit,
    select: SpeedUnitSelect,
    short_mode: bool,
    with_space: bool,
    hide_unit: bool,
) -> String {
    let safe_bps = if bytes_per_sec.is_finite() && bytes_per_sec > 0.0 {
        bytes_per_sec
    } else {
        0.0
    };

    let (base_val, suffixes) = match unit {
        SpeedUnit::BytesPerSec => (
            safe_bps,
            if short_mode {
                ["B/s", "K/s", "M/s", "G/s"]
            } else {
                ["B/s", "KB/s", "MB/s", "GB/s"]
            },
        ),
        SpeedUnit::BitsPerSec => (safe_bps * 8.0, ["b/s", "Kb/s", "Mb/s", "Gb/s"]),
    };

    let (scaled, idx) = match select {
        SpeedUnitSelect::FixedKb => (base_val / 1024.0, 1usize),
        SpeedUnitSelect::FixedMb => (base_val / (1024.0 * 1024.0), 2usize),
        SpeedUnitSelect::Auto => {
            let mut val = base_val;
            let mut i = 0usize;
            while val >= 1024.0 && i + 1 < suffixes.len() {
                val /= 1024.0;
                i += 1;
            }
            (val, i)
        }
    };

    let mut out = String::with_capacity(20);
    if short_mode {
        if idx == 0 || scaled >= 100.0 {
            let _ = write!(out, "{scaled:.0}");
        } else {
            let _ = write!(out, "{scaled:.1}");
        }
    } else if idx == 0 {
        let _ = write!(out, "{scaled:.0}");
    } else if scaled >= 100.0 {
        let _ = write!(out, "{scaled:.1}");
    } else {
        let _ = write!(out, "{scaled:.2}");
    }

    // Matches upstream: only hide unit when fixed unit is selected and hide_unit is true.
    let actually_hide = hide_unit && select != SpeedUnitSelect::Auto;
    if !actually_hide {
        if with_space {
            out.push(' ');
        }
        out.push_str(suffixes[idx]);
    }
    out
}

pub fn format_speed(bytes_per_sec: f64, unit: SpeedUnit, short_mode: bool) -> String {
    format_speed_ex(
        bytes_per_sec,
        unit,
        SpeedUnitSelect::Auto,
        short_mode,
        true,
        false,
    )
}

pub fn format_bytes(bytes: u64) -> String {
    format_bytes_ex(bytes, true)
}

pub fn format_bytes_ex(bytes: u64, with_space: bool) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= 1024.0 && idx + 1 < UNITS.len() {
        val /= 1024.0;
        idx += 1;
    }
    let sep = if with_space { " " } else { "" };
    let mut out = String::with_capacity(20);
    if idx == 0 {
        let _ = write!(out, "{bytes}{sep}B");
    } else if val >= 100.0 {
        let _ = write!(out, "{val:.1}{sep}{}", UNITS[idx]);
    } else {
        let _ = write!(out, "{val:.2}{sep}{}", UNITS[idx]);
    }
    out
}

pub fn format_link_speed(bits_per_sec: u64) -> String {
    if bits_per_sec == 0 || bits_per_sec == u64::MAX {
        return "未知".to_owned();
    }
    if bits_per_sec >= 1_000_000_000 {
        format!("{:.1} Gbps", bits_per_sec as f64 / 1_000_000_000.0)
    } else if bits_per_sec >= 1_000_000 {
        format!("{:.0} Mbps", bits_per_sec as f64 / 1_000_000.0)
    } else if bits_per_sec >= 1_000 {
        format!("{:.0} Kbps", bits_per_sec as f64 / 1_000.0)
    } else {
        format!("{bits_per_sec} bps")
    }
}

#[allow(dead_code)]
pub fn format_percent(pct: f32) -> String {
    format_percent_ex(pct, false, true)
}

pub fn format_percent_ex(pct: f32, hide_percent: bool, with_space: bool) -> String {
    let clamped = if pct.is_finite() {
        pct.clamp(0.0, 100.0)
    } else {
        0.0
    };
    if hide_percent {
        format!("{clamped:.0}")
    } else if with_space {
        format!("{clamped:.0} %")
    } else {
        format!("{clamped:.0}%")
    }
}

pub fn format_freq_mhz_ex(mhz: f32, with_space: bool) -> String {
    if !mhz.is_finite() || mhz <= 0.0 {
        return "--".to_owned();
    }
    let sep = if with_space { " " } else { "" };
    if mhz >= 1000.0 {
        format!("{:.2}{sep}GHz", mhz / 1000.0)
    } else {
        format!("{mhz:.0}{sep}MHz")
    }
}

#[allow(dead_code)]
pub fn format_freq_mhz(mhz: f32) -> String {
    format_freq_mhz_ex(mhz, true)
}

pub fn format_temp_ex(temp_c: Option<f32>, unit: TemperatureUnit, with_space: bool) -> String {
    let Some(c) = temp_c else {
        return "--".to_owned();
    };
    if !c.is_finite() || c <= 0.0 {
        return "--".to_owned();
    }
    let sep = if with_space { " " } else { "" };
    match unit {
        TemperatureUnit::Celsius => format!("{c:.0}{sep}°C"),
        TemperatureUnit::Fahrenheit => {
            let f = c * 1.8 + 32.0;
            format!("{f:.0}{sep}°F")
        }
    }
}

#[allow(dead_code)]
pub fn format_temp(temp_c: Option<f32>, unit: TemperatureUnit) -> String {
    format_temp_ex(temp_c, unit, true)
}

/// Direct port of `CommonDisplayItem::GetItemValueText(bool is_main_window)`.
pub fn format_item_value_for(
    item: DisplayItem,
    snap: &MonitorSnapshot,
    cfg: &AppConfig,
    is_main_window: bool,
) -> String {
    let p: &PublicDisplaySettings = if is_main_window {
        &cfg.floating.public
    } else {
        &cfg.taskbar.public
    };
    let unit = p.speed_unit_base();
    let (up_bps, down_bps) = if is_main_window && cfg.floating.swap_up_down {
        (snap.down_speed_bps, snap.up_speed_bps)
    } else {
        (snap.up_speed_bps, snap.down_speed_bps)
    };

    match item {
        DisplayItem::Upload => format_speed_ex(
            up_bps,
            unit,
            p.speed_unit,
            p.speed_short_mode,
            p.separate_value_unit_with_space,
            p.hide_unit,
        ),
        DisplayItem::Download => format_speed_ex(
            down_bps,
            unit,
            p.speed_unit,
            p.speed_short_mode,
            p.separate_value_unit_with_space,
            p.hide_unit,
        ),
        DisplayItem::TotalSpeed => format_speed_ex(
            snap.up_speed_bps + snap.down_speed_bps,
            unit,
            p.speed_unit,
            p.speed_short_mode,
            p.separate_value_unit_with_space,
            p.hide_unit,
        ),
        DisplayItem::TodayTraffic => format_bytes_ex(
            snap.traffic_summary.today.total_bytes(),
            p.separate_value_unit_with_space,
        ),
        DisplayItem::Cpu => format_percent_ex(
            snap.system.cpu_percent,
            p.hide_percent,
            p.separate_value_unit_with_space,
        ),
        DisplayItem::Memory => match p.memory_display {
            MemoryDisplayMode::Percentage => format_percent_ex(
                snap.system.memory_percent,
                p.hide_percent,
                p.separate_value_unit_with_space,
            ),
            MemoryDisplayMode::Used => format_bytes_ex(
                snap.system.memory_used_bytes,
                p.separate_value_unit_with_space,
            ),
            MemoryDisplayMode::Available => format_bytes_ex(
                snap.system
                    .memory_total_bytes
                    .saturating_sub(snap.system.memory_used_bytes),
                p.separate_value_unit_with_space,
            ),
        },
        DisplayItem::GpuUsage => format_percent_ex(
            snap.gpu_percent(),
            p.hide_percent,
            p.separate_value_unit_with_space,
        ),
        DisplayItem::HddUsage => format_percent_ex(
            snap.hardware.disk_percent,
            p.hide_percent,
            p.separate_value_unit_with_space,
        ),
        DisplayItem::CpuFreq => {
            format_freq_mhz_ex(snap.hardware.cpu_freq_mhz, p.separate_value_unit_with_space)
        }
        DisplayItem::CpuTemp => format_temp_ex(
            snap.temperatures.cpu_c,
            cfg.general.temperature_unit,
            p.separate_value_unit_with_space,
        ),
        DisplayItem::GpuTemp => format_temp_ex(
            snap.temperatures.gpu_c,
            cfg.general.temperature_unit,
            p.separate_value_unit_with_space,
        ),
        DisplayItem::HddTemp => format_temp_ex(
            snap.temperatures.hdd_c,
            cfg.general.temperature_unit,
            p.separate_value_unit_with_space,
        ),
        DisplayItem::MainBoardTemp => format_temp_ex(
            snap.temperatures.mainboard_c,
            cfg.general.temperature_unit,
            p.separate_value_unit_with_space,
        ),
    }
}

/// Direct port of `CommonDisplayItem::GetItemValueSampleText(false)` for taskbar width calculation.
pub fn taskbar_sample_text(item: DisplayItem, tb: &TaskbarConfig, total_mem_bytes: u64) -> String {
    let p = &tb.public;
    match item {
        DisplayItem::Upload | DisplayItem::Download | DisplayItem::TotalSpeed => {
            let digits: String = "8".repeat(tb.digits_number.clamp(3, 7) as usize);
            let hide_unit = p.hide_unit && p.speed_unit != SpeedUnitSelect::Auto;
            let mut s = if p.speed_short_mode {
                if hide_unit {
                    format!("{digits}.")
                } else {
                    format!("{digits}.M/s")
                }
            } else if hide_unit {
                format!("{digits}.8")
            } else {
                format!("{digits}.8MB/s")
            };
            if !hide_unit && p.separate_value_unit_with_space {
                s.push(' ');
            }
            if p.speed_short_mode && !p.unit_byte && !p.hide_unit {
                s.push('b');
            }
            s
        }
        DisplayItem::Cpu | DisplayItem::Memory | DisplayItem::GpuUsage | DisplayItem::HddUsage => {
            if item == DisplayItem::Memory
                && matches!(
                    p.memory_display,
                    MemoryDisplayMode::Used | MemoryDisplayMode::Available
                )
            {
                let total = if total_mem_bytes > 0 {
                    total_mem_bytes
                } else {
                    16 * 1024 * 1024 * 1024
                };
                return format_bytes_ex(total, p.separate_value_unit_with_space);
            }
            let mut s = "100".to_owned();
            if !p.hide_percent {
                if p.separate_value_unit_with_space {
                    s.push_str(" %");
                } else {
                    s.push('%');
                }
            }
            s
        }
        DisplayItem::CpuTemp
        | DisplayItem::GpuTemp
        | DisplayItem::HddTemp
        | DisplayItem::MainBoardTemp => {
            if p.separate_value_unit_with_space {
                "99 °C".to_owned()
            } else {
                "99°C".to_owned()
            }
        }
        DisplayItem::CpuFreq => {
            if p.separate_value_unit_with_space {
                "1.00 GHz".to_owned()
            } else {
                "1.00GHz".to_owned()
            }
        }
        DisplayItem::TodayTraffic => {
            if p.separate_value_unit_with_space {
                "999.99 MB".to_owned()
            } else {
                "999.99MB".to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::system::SystemUsage;

    #[test]
    fn formats_speeds_and_samples() {
        assert_eq!(
            format_speed(512.0, SpeedUnit::BytesPerSec, false),
            "512 B/s"
        );
        assert_eq!(
            format_speed(1536.0, SpeedUnit::BytesPerSec, false),
            "1.50 KB/s"
        );
        assert_eq!(
            format_speed(1536.0, SpeedUnit::BytesPerSec, true),
            "1.5 K/s"
        );
        let tb = TaskbarConfig::default();
        assert_eq!(
            taskbar_sample_text(DisplayItem::Upload, &tb, 0),
            "8888.8MB/s "
        );
        assert_eq!(taskbar_sample_text(DisplayItem::Cpu, &tb, 0), "100 %");
    }

    #[test]
    fn formats_each_memory_display_mode_and_clamps_available_memory() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let mut cfg = AppConfig::default();
        let mut snap = MonitorSnapshot {
            system: SystemUsage {
                cpu_percent: 0.0,
                memory_percent: 42.0,
                memory_used_bytes: 3 * GIB,
                memory_total_bytes: 8 * GIB,
            },
            ..MonitorSnapshot::default()
        };

        cfg.taskbar.public.memory_display = MemoryDisplayMode::Percentage;
        assert_eq!(
            format_item_value_for(DisplayItem::Memory, &snap, &cfg, false),
            "42 %"
        );

        cfg.taskbar.public.memory_display = MemoryDisplayMode::Used;
        assert_eq!(
            format_item_value_for(DisplayItem::Memory, &snap, &cfg, false),
            "3.00 GB"
        );
        assert_eq!(
            taskbar_sample_text(DisplayItem::Memory, &cfg.taskbar, 8 * GIB),
            "8.00 GB"
        );

        cfg.taskbar.public.memory_display = MemoryDisplayMode::Available;
        assert_eq!(
            format_item_value_for(DisplayItem::Memory, &snap, &cfg, false),
            "5.00 GB"
        );
        snap.system.memory_used_bytes = 9 * GIB;
        assert_eq!(
            format_item_value_for(DisplayItem::Memory, &snap, &cfg, false),
            "0 B"
        );
    }
}
