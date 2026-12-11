use std::fmt::Write as _;

use crate::config::SpeedUnit;

/// Format a transfer speed in bytes/sec according to user preferences.
pub fn format_speed(bytes_per_sec: f64, unit: SpeedUnit, short_mode: bool) -> String {
    let safe_bps = if bytes_per_sec.is_finite() && bytes_per_sec > 0.0 {
        bytes_per_sec
    } else {
        0.0
    };

    let (value, suffixes) = match unit {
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

    let mut scaled = value;
    let mut idx = 0usize;
    while scaled >= 1024.0 && idx + 1 < suffixes.len() {
        scaled /= 1024.0;
        idx += 1;
    }

    let mut out = String::with_capacity(16);
    if idx == 0 {
        let _ = write!(out, "{:.0} {}", scaled, suffixes[idx]);
    } else if scaled >= 100.0 {
        let _ = write!(out, "{:.1} {}", scaled, suffixes[idx]);
    } else {
        let _ = write!(out, "{:.2} {}", scaled, suffixes[idx]);
    }
    out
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
    let clamped = if pct.is_finite() {
        pct.clamp(0.0, 100.0)
    } else {
        0.0
    };
    format!("{clamped:.0}%")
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_and_bits_speeds() {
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
            format_speed(1024.0 * 1024.0 * 12.5, SpeedUnit::BytesPerSec, false),
            "12.50 MB/s"
        );
        assert_eq!(
            format_speed(128.0 * 1024.0, SpeedUnit::BitsPerSec, false),
            "1.00 Mb/s"
        );
    }

    #[test]
    fn formats_cumulative_bytes() {
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1024 * 1024 * 3), "3.00 MB");
        assert_eq!(format_bytes(1024 * 1024 * 1024 * 2), "2.00 GB");
    }
}
