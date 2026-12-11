use std::fmt::Write as _;

use crate::config::{
    AppConfig, DisplayItem, MemoryDisplayMode, SpeedUnit, SpeedUnitSelect, TemperatureUnit,
};
use crate::monitor::MonitorSnapshot;

/// Format a transfer speed in bytes/sec according to all TrafficMonitor formatting flags.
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
                ["B", "K", "M", "G"]
            } else {
                ["B/s", "KB/s", "MB/s", "GB/s"]
            },
        ),
        SpeedUnit::BitsPerSec => (
            safe_bps * 8.0,
            if short_mode {
                ["b", "Kb", "Mb", "Gb"]
            } else {
                ["b/s", "Kb/s", "Mb/s", "Gb/s"]
            },
        ),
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

    let mut out = String::with_capacity(16);
    if idx == 0 {
        let _ = write!(out, "{scaled:.0}");
    } else if scaled >= 100.0 {
        let _ = write!(out, "{scaled:.1}");
    } else {
        let _ = write!(out, "{scaled:.2}");
    }

    if !hide_unit {
        if with_space {
            out.push(' ');
        }
        out.push_str(suffixes[idx]);
    }
    out
}

/// Convenience formatter used by quick displays and tooltips.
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

/// Format cumulative byte count into human-readable units.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= 1024.0 && idx + 1 < UNITS.len() {
        val /= 1024.0;
        idx += 1;
    }
    let mut out = String::with_capacity(16);
    if idx == 0 {
        let _ = write!(out, "{bytes} B");
    } else if val >= 100.0 {
        let _ = write!(out, "{val:.1} {}", UNITS[idx]);
    } else {
        let _ = write!(out, "{val:.2} {}", UNITS[idx]);
    }
    out
}

/// Format link speed in bits/sec (from Windows MIB_IF_ROW2).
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

/// Format percentage clamped to [0, 100].
pub fn format_percent(pct: f32) -> String {
    format_percent_ex(pct, false)
}

pub fn format_percent_ex(pct: f32, hide_percent: bool) -> String {
    let clamped = if pct.is_finite() {
        pct.clamp(0.0, 100.0)
    } else {
        0.0
    };
    if hide_percent {
        format!("{clamped:.0}")
    } else {
        format!("{clamped:.0}%")
    }
}

/// Format CPU frequency from MHz into GHz.
pub fn format_freq_mhz(mhz: f32) -> String {
    if !mhz.is_finite() || mhz <= 0.0 {
        return "--".to_owned();
    }
    if mhz >= 1000.0 {
        format!("{:.2} GHz", mhz / 1000.0)
    } else {
        format!("{mhz:.0} MHz")
    }
}

/// Format hardware temperature in Celsius or Fahrenheit.
pub fn format_temp(temp_c: Option<f32>, unit: TemperatureUnit) -> String {
    let Some(c) = temp_c else {
        return "--".to_owned();
    };
    if !c.is_finite() || c <= 0.0 {
        return "--".to_owned();
    }
    match unit {
        TemperatureUnit::Celsius => format!("{c:.0}℃"),
        TemperatureUnit::Fahrenheit => {
            let f = c * 1.8 + 32.0;
            format!("{f:.0}℉")
        }
    }
}

/// Format any built-in `DisplayItem` value string using current `AppConfig` preferences.
pub fn format_item_value(item: DisplayItem, snap: &MonitorSnapshot, cfg: &AppConfig) -> String {
    let g = &cfg.general;
    match item {
        DisplayItem::Upload => format_speed_ex(
            snap.up_speed_bps,
            g.speed_unit,
            g.speed_unit_select,
            g.speed_short_mode,
            g.separate_value_unit_with_space,
            g.hide_unit,
        ),
        DisplayItem::Download => format_speed_ex(
            snap.down_speed_bps,
            g.speed_unit,
            g.speed_unit_select,
            g.speed_short_mode,
            g.separate_value_unit_with_space,
            g.hide_unit,
        ),
        DisplayItem::TotalSpeed => format_speed_ex(
            snap.up_speed_bps + snap.down_speed_bps,
            g.speed_unit,
            g.speed_unit_select,
            g.speed_short_mode,
            g.separate_value_unit_with_space,
            g.hide_unit,
        ),
        DisplayItem::TodayTraffic => format_bytes(snap.traffic_summary.today.total_bytes()),
        DisplayItem::Cpu => format_percent_ex(snap.system.cpu_percent, g.hide_percent),
        DisplayItem::Memory => match g.memory_display_mode {
            MemoryDisplayMode::Percentage => {
                format_percent_ex(snap.system.memory_percent, g.hide_percent)
            }
            MemoryDisplayMode::Used => format_bytes(snap.system.memory_used_bytes),
            MemoryDisplayMode::Available => format_bytes(
                snap.system
                    .memory_total_bytes
                    .saturating_sub(snap.system.memory_used_bytes),
            ),
        },
        DisplayItem::GpuUsage => format_percent_ex(snap.gpu_percent(), g.hide_percent),
        DisplayItem::HddUsage => format_percent_ex(snap.hardware.disk_percent, g.hide_percent),
        DisplayItem::CpuFreq => format_freq_mhz(snap.hardware.cpu_freq_mhz),
        DisplayItem::CpuTemp => format_temp(snap.temperatures.cpu_c, g.temperature_unit),
        DisplayItem::GpuTemp => format_temp(snap.temperatures.gpu_c, g.temperature_unit),
        DisplayItem::HddTemp => format_temp(snap.temperatures.hdd_c, g.temperature_unit),
        DisplayItem::MainBoardTemp => format_temp(snap.temperatures.mainboard_c, g.temperature_unit),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_bits_and_fixed_units() {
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
            "1.50 K"
        );
        assert_eq!(
            format_speed_ex(
                1024.0 * 1024.0 * 2.0,
                SpeedUnit::BytesPerSec,
                SpeedUnitSelect::FixedKb,
                false,
                false,
                false,
            ),
            "2048.0KB/s"
        );
        assert_eq!(
            format_speed(128.0 * 1024.0, SpeedUnit::BitsPerSec, false),
            "1.00 Mb/s"
        );
    }

    #[test]
    fn formats_temperatures() {
        assert_eq!(format_temp(Some(60.0), TemperatureUnit::Celsius), "60℃");
        assert_eq!(format_temp(Some(60.0), TemperatureUnit::Fahrenheit), "140℉");
        assert_eq!(format_temp(None, TemperatureUnit::Celsius), "--");
    }
}
