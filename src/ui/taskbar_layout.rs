//! Direct port of upstream `CTaskBarDlg::CalculateWindowSize`, `AddHisToList`,
//! and `CalculateNetspeedPercent` from `TaskBarDlg.cpp`.

use std::collections::{BTreeMap, VecDeque};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::HFONT;

use crate::config::{AppConfig, DisplayItem};
use crate::monitor::format::taskbar_sample_text;
use crate::plugin::PluginManager;
use crate::ui::render::measure_text_width_for_font;
use crate::win32::scale_dpi;

/// Upstream `#define TASKBAR_GRAPH_STEP 5`.
pub const TASKBAR_GRAPH_STEP: usize = 5;

/// Upstream `CommonDisplayItem` for taskbar items (built-in or plugin).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskbarItemKey {
    Builtin(DisplayItem),
    Plugin(String),
}

/// Measured widths and computed target rectangle for one taskbar item.
#[derive(Debug, Clone)]
pub struct MeasuredTaskbarItem {
    pub key: TaskbarItemKey,
    pub label_width: i32,
    pub value_width: i32,
    pub is_double_line: bool,
    pub rect: RECT,
}

impl MeasuredTaskbarItem {
    pub const fn total_width(&self) -> i32 {
        self.label_width + self.value_width
    }

    pub fn max_width(&self) -> i32 {
        self.label_width.max(self.value_width)
    }
}

#[derive(Debug, Clone, Default)]
pub struct TaskbarLayoutResult {
    pub window_width: i32,
    pub window_height: i32,
    pub items: Vec<MeasuredTaskbarItem>,
}

/// Rolling usage history buffer matching `CTaskBarDlg::AddHisToList` + `TryDrawGraph`.
#[derive(Debug, Default)]
pub struct UsageHistoryBuffer {
    series: BTreeMap<TaskbarItemKey, VecDeque<i32>>,
    counts: BTreeMap<TaskbarItemKey, usize>,
}

impl UsageHistoryBuffer {
    pub fn push_sample(&mut self, key: TaskbarItemKey, usage_percent: i32, max_len: usize) {
        let count = self.counts.entry(key.clone()).or_insert(0);
        let list = self.series.entry(key).or_default();

        if (*count).is_multiple_of(TASKBAR_GRAPH_STEP) {
            if let Some(front) = list.front_mut() {
                *front /= TASKBAR_GRAPH_STEP as i32;
            }
            list.push_front(usage_percent);
        } else if let Some(front) = list.front_mut() {
            *front += usage_percent;
        } else {
            list.push_front(usage_percent);
        }

        let cap = max_len.max(2);
        while list.len() > cap {
            let _ = list.pop_back();
        }
        *count += 1;
    }

    /// Returns averaged history values (skipping index 0 which is still accumulating, matching upstream).
    pub fn history_for(&self, key: &TaskbarItemKey) -> Option<&VecDeque<i32>> {
        self.series.get(key)
    }
}

/// Direct port of `CTaskBarDlg::CalculateNetspeedPercent`.
pub fn calculate_netspeed_percent(net_speed_bps: f64, max_bytes: u64) -> i32 {
    if max_bytes == 0 || !net_speed_bps.is_finite() || net_speed_bps <= 0.0 {
        return 0;
    }
    let speed = net_speed_bps as u64;
    if speed >= max_bytes {
        100
    } else {
        ((u128::from(speed) * 100) / u128::from(max_bytes)).min(100) as i32
    }
}

/// Direct port of `CTaskBarDlg::CalculateWindowSize()`.
pub fn calculate_taskbar_layout(
    cfg: &AppConfig,
    plugins: &PluginManager,
    font: HFONT,
    dpi: i32,
    total_mem_bytes: u64,
    taskbar_on_top_or_bottom: bool,
    taskbar_width: i32,
) -> TaskbarLayoutResult {
    let tb = &cfg.taskbar;
    let taskbar_wnd_height = scale_dpi(32, dpi);
    let item_space = scale_dpi(tb.item_space, dpi);
    let v_margin = scale_dpi(tb.vertical_margin, dpi);

    // 1. Collect ordered enabled items (built-in in configured order, followed by enabled plugin items)
    let mut items: Vec<MeasuredTaskbarItem> = Vec::new();
    for di in tb.ordered_active_builtins() {
        let label = tb.public.label_for(di, false);
        let sample = taskbar_sample_text(di, tb, total_mem_bytes);
        items.push(MeasuredTaskbarItem {
            key: TaskbarItemKey::Builtin(di),
            label_width: measure_text_width_for_font(&tb.public.font, dpi, font, &label),
            value_width: measure_text_width_for_font(&tb.public.font, dpi, font, &sample),
            is_double_line: false,
            rect: RECT::default(),
        });
    }

    for entry in &plugins.items {
        if !tb.plugin_display_items.contains(&entry.item_id) {
            continue;
        }
        let (label_w, value_w) = if entry.is_custom_draw() {
            (
                0,
                entry
                    .item_width(std::ptr::null_mut(), dpi)
                    .max(scale_dpi(24, dpi)),
            )
        } else {
            let label = tb
                .public
                .plugin_label_for(&entry.item_id, &entry.label_text());
            let sample = entry.sample_text();
            (
                measure_text_width_for_font(&tb.public.font, dpi, font, &label),
                measure_text_width_for_font(&tb.public.font, dpi, font, &sample),
            )
        };
        items.push(MeasuredTaskbarItem {
            key: TaskbarItemKey::Plugin(entry.item_id.clone()),
            label_width: label_w,
            value_width: value_w,
            is_double_line: false,
            rect: RECT::default(),
        });
    }

    if items.is_empty() {
        let di = DisplayItem::Upload;
        items.push(MeasuredTaskbarItem {
            key: TaskbarItemKey::Builtin(di),
            label_width: measure_text_width_for_font(
                &tb.public.font,
                dpi,
                font,
                &tb.public.label_for(di, false),
            ),
            value_width: measure_text_width_for_font(
                &tb.public.font,
                dpi,
                font,
                &taskbar_sample_text(di, tb, total_mem_bytes),
            ),
            is_double_line: false,
            rect: RECT::default(),
        });
    }

    let horizontal_arrange = tb.horizontal_arrange && taskbar_on_top_or_bottom;
    let mut window_width = 0i32;
    let mut window_height = 0i32;

    if taskbar_on_top_or_bottom {
        window_height = if !horizontal_arrange {
            taskbar_wnd_height
        } else {
            taskbar_wnd_height * 2 / 3
        };

        if horizontal_arrange {
            // Single-row horizontal layout
            let mut cur_x = 0i32;
            for (i, it) in items.iter_mut().enumerate() {
                if i > 0 {
                    cur_x += item_space;
                }
                let tw = it.total_width();
                it.rect = RECT {
                    left: cur_x,
                    top: 0,
                    right: cur_x + tw,
                    bottom: window_height,
                };
                cur_x += tw;
            }
            window_width = cur_x + item_space;
        } else {
            // Standard 2-row paired column layout (exact port of TaskBarDlg.cpp lines 835-916)
            let mut cur_x = item_space;
            let item_h = window_height / 2;
            let y_up = -v_margin / 2;
            let y_down = y_up + item_h + v_margin;

            let mut width0 = 0i32;
            let mut max_width0 = 0i32;
            let mut first_idx: Option<usize> = None;

            for i in 0..items.len() {
                let double_exclusive = match &items[i].key {
                    TaskbarItemKey::Plugin(pid) => plugins
                        .find_item_by_id(pid)
                        .is_some_and(|e| e.is_double_line_exclusive()),
                    TaskbarItemKey::Builtin(_) => false,
                };

                if double_exclusive {
                    if let Some(prev) = first_idx.take() {
                        let col_w = max_width0;
                        items[prev].rect = RECT {
                            left: cur_x,
                            top: 0,
                            right: cur_x + col_w,
                            bottom: window_height,
                        };
                        items[prev].is_double_line = true;
                        cur_x += col_w + item_space;
                    }
                    let col_w = items[i].max_width();
                    items[i].rect = RECT {
                        left: cur_x,
                        top: 0,
                        right: cur_x + col_w,
                        bottom: window_height,
                    };
                    items[i].is_double_line = true;
                    cur_x += col_w + item_space;
                } else {
                    items[i].is_double_line = false;
                    if let Some(prev) = first_idx.take() {
                        let col_w = width0.max(items[i].total_width());
                        items[prev].rect.right = cur_x + col_w;
                        items[i].rect = RECT {
                            left: cur_x,
                            top: y_down,
                            right: cur_x + col_w,
                            bottom: y_down + item_h,
                        };
                        cur_x += col_w + item_space;
                    } else {
                        width0 = items[i].total_width();
                        max_width0 = items[i].max_width();
                        items[i].rect = RECT {
                            left: cur_x,
                            top: y_up,
                            right: cur_x + width0,
                            bottom: y_up + item_h,
                        };
                        first_idx = Some(i);
                    }
                }
            }

            if let Some(prev) = first_idx {
                let col_w = max_width0;
                items[prev].rect = RECT {
                    left: cur_x,
                    top: 0,
                    right: cur_x + col_w,
                    bottom: window_height,
                };
                items[prev].is_double_line = true;
                cur_x += col_w + item_space;
            }
            window_width = cur_x;
        }
    } else {
        // Vertical taskbar on left/right edge of screen (exact port of TaskBarDlg.cpp lines 918-944)
        for it in &items {
            window_width = window_width.max(it.total_width());
        }
        let max_item_w = window_width.min((taskbar_width - scale_dpi(2, dpi)).max(24));
        for it in &mut items {
            let double_exclusive = match &it.key {
                TaskbarItemKey::Plugin(pid) => plugins
                    .find_item_by_id(pid)
                    .is_some_and(|e| e.is_double_line_exclusive()),
                TaskbarItemKey::Builtin(_) => false,
            };
            let item_h = if double_exclusive {
                taskbar_wnd_height
            } else {
                taskbar_wnd_height / 2
            };
            it.rect = RECT {
                left: 0,
                top: window_height,
                right: max_item_w,
                bottom: window_height + item_h,
            };
            window_height += item_h + item_space;
        }
        window_width = max_item_w;
    }

    TaskbarLayoutResult {
        window_width: window_width.max(16),
        window_height: window_height.max(16),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_network_speed_percentage_without_overflow() {
        assert_eq!(calculate_netspeed_percent(0.0, 100), 0);
        assert_eq!(calculate_netspeed_percent(f64::NAN, 100), 0);
        assert_eq!(calculate_netspeed_percent(f64::INFINITY, 100), 0);
        assert_eq!(calculate_netspeed_percent(-1.0, 100), 0);
        assert_eq!(calculate_netspeed_percent(25.0, 0), 0);
        assert_eq!(calculate_netspeed_percent(49.0, 100), 49);
        assert_eq!(calculate_netspeed_percent(101.0, 100), 100);
        assert_eq!(
            calculate_netspeed_percent(900_000_000_000_000_000.0, 1_000_000_000_000_000_000),
            90
        );
    }

    #[test]
    fn usage_history_averages_each_five_samples_and_keeps_series_separate() {
        let first = TaskbarItemKey::Builtin(DisplayItem::Cpu);
        let second = TaskbarItemKey::Builtin(DisplayItem::GpuUsage);
        let mut history = UsageHistoryBuffer::default();

        for value in [5, 10, 15, 20, 25, 9] {
            history.push_sample(first.clone(), value, 8);
        }
        history.push_sample(second.clone(), 70, 8);

        let first_values = history
            .history_for(&first)
            .map(|values| values.iter().copied().collect::<Vec<_>>());
        assert_eq!(first_values, Some(vec![9, 15]));
        assert_eq!(
            history.history_for(&second).map(|values| values[0]),
            Some(70)
        );
    }

    #[test]
    fn usage_history_respects_minimum_capacity() {
        let key = TaskbarItemKey::Builtin(DisplayItem::Cpu);
        let mut history = UsageHistoryBuffer::default();
        for value in 0..20 {
            history.push_sample(key.clone(), value, 1);
        }

        assert_eq!(history.history_for(&key).map(VecDeque::len), Some(2));
    }
}
