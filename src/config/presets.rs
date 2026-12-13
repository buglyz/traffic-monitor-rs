//! Direct port of upstream `TaskbarDefaultStyle.cpp` and `CommonData.cpp` color helpers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{DisplayItem, TaskbarItemColor, colorref};

pub const TASKBAR_DEFAULT_STYLE_NUM: usize = 4;

/// Preset indices that default to light-mode colors (upstream: `i == 2 || i == 3`).
pub const fn is_default_light_style(index: usize) -> bool {
    index == 2 || index == 3
}

/// Upstream `TaskBarStyleData` (one of 4 customizable taskbar color presets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskbarStylePreset {
    pub text_colors: BTreeMap<DisplayItem, TaskbarItemColor>,
    pub back_color: u32,
    pub transparent_color: u32,
    pub status_bar_color: u32,
    pub specify_each_item_color: bool,
}

impl TaskbarStylePreset {
    /// Upstream `CTaskbarDefaultStyle::LoadConfig` exact default preset values (Presets 1..4).
    pub fn default_presets() -> [Self; TASKBAR_DEFAULT_STYLE_NUM] {
        [
            Self::preset_default(0),
            Self::preset_default(1),
            Self::preset_default(2),
            Self::preset_default(3),
        ]
    }

    pub fn preset_default(index: usize) -> Self {
        let light = is_default_light_style(index);
        let default_text = if light {
            colorref(0, 0, 0)
        } else {
            colorref(255, 255, 255)
        };
        let default_back = if light {
            colorref(210, 210, 211)
        } else {
            colorref(0, 0, 0)
        };
        let default_status = if light {
            colorref(165, 165, 165)
        } else {
            0x005A_5A5A
        };

        let mut text_colors = BTreeMap::new();
        let specify = match index {
            1 => {
                // Exact upstream Preset 2 (dark colorful):
                // L"4574711,16777215,5107653,16777215,16632499,16777215,16494036,16777215,
                //   14601983,16777215,16760992,10221779,13425662,16777215,4574711,16777215,"
                let pairs: &[(u32, u32)] = &[
                    (4_574_711, 16_777_215),
                    (5_107_653, 16_777_215),
                    (16_632_499, 16_777_215),
                    (16_494_036, 16_777_215),
                    (14_601_983, 16_777_215),
                    (16_760_992, 10_221_779),
                    (13_425_662, 16_777_215),
                    (4_574_711, 16_777_215),
                ];
                populate_preset_colors(&mut text_colors, pairs, default_text);
                true
            }
            2 => {
                // Exact upstream Preset 3 (light colorful):
                // L"31957,0,2533120,0,13857281,0,14354551,0,1145775,0,4328380,0,167504,0,31957,0,"
                let pairs: &[(u32, u32)] = &[
                    (31_957, 0),
                    (2_533_120, 0),
                    (13_857_281, 0),
                    (14_354_551, 0),
                    (1_145_775, 0),
                    (4_328_380, 0),
                    (167_504, 0),
                    (31_957, 0),
                ];
                populate_preset_colors(&mut text_colors, pairs, default_text);
                true
            }
            _ => {
                for &item in DisplayItem::ALL {
                    text_colors.insert(
                        item,
                        TaskbarItemColor {
                            label: default_text,
                            value: default_text,
                        },
                    );
                }
                false
            }
        };

        Self {
            text_colors,
            back_color: default_back,
            transparent_color: default_back,
            status_bar_color: default_status,
            specify_each_item_color: specify,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.text_colors
            .values()
            .any(|c| c.label != self.back_color || c.value != self.back_color)
    }
}

fn populate_preset_colors(
    map: &mut BTreeMap<DisplayItem, TaskbarItemColor>,
    pairs: &[(u32, u32)],
    fallback: u32,
) {
    // Upstream order in DisplayItem enum:
    // UP(0), DOWN(1), CPU(2), MEMORY(3), GPU_USAGE(4), CPU_TEMP(5), GPU_TEMP(6),
    // HDD_TEMP(7), MAIN_BOARD_TEMP(8), HDD_USAGE(9), TOTAL_SPEED(10), CPU_FREQ(11), TODAY_TRAFFIC(12)
    for (idx, &item) in DisplayItem::ALL.iter().enumerate() {
        let (label, value) = pairs
            .get(idx)
            .copied()
            .unwrap_or_else(|| pairs.first().copied().unwrap_or((fallback, fallback)));
        map.insert(item, TaskbarItemColor { label, value });
    }
}

/// Direct port of `TaskBarSettingData::GetUsageGraphColor` using RGB <-> HSL conversion.
pub fn compute_usage_graph_color(
    status_bar_color: u32,
    follow_system: bool,
    theme_color: u32,
    is_light_theme: bool,
) -> u32 {
    if !follow_system {
        return status_bar_color;
    }
    let (h, s, _l) = rgb_to_hsl(theme_color);
    let target_l = if is_light_theme { 0.7 } else { 0.4 };
    hsl_to_rgb(h, target_l, s)
}

fn rgb_to_hsl(cr: u32) -> (f64, f64, f64) {
    let r = (cr & 0xFF) as f64 / 255.0;
    let g = ((cr >> 8) & 0xFF) as f64 / 255.0;
    let b = ((cr >> 16) & 0xFF) as f64 / 255.0;
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let l = (max_c + min_c) / 2.0;
    if (max_c - min_c).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max_c - min_c;
    let s = if l > 0.5 {
        d / (2.0 - max_c - min_c)
    } else {
        d / (max_c + min_c)
    };
    let mut h = if (max_c - r).abs() < f64::EPSILON {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max_c - g).abs() < f64::EPSILON {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f64, l: f64, s: f64) -> u32 {
    if s.abs() < f64::EPSILON {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return colorref(v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let r = (hue_to_rgb(p, q, h + 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    let g = (hue_to_rgb(p, q, h) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue_to_rgb(p, q, h - 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    colorref(r, g, b)
}

fn hue_to_rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 0.5 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}
