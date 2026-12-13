//! Direct port of upstream `TaskBarDlg.cpp`, `Win11TaskbarDlg.cpp`, and `ClassicalTaskbarDlg.cpp`.
//!
//! Preserves verified Windows 11 24H2 visibility (`WS_POPUP + WS_EX_LAYERED + SetParent + UpdateLayeredWindow`).

#[cfg(windows)]
mod win {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        HBRUSH, HFONT, ScreenToClient, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    };
    use windows::Win32::UI::Controls::{
        TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_SETMAXTIPWIDTH,
        TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
        FindWindowExW, FindWindowW, GetWindowRect, HWND_TOP, IDC_ARROW, IsWindow, LoadCursorW,
        MoveWindow, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SendMessageW,
        SetParent, SetWindowPos, ShowWindow, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_MOUSEWHEEL, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };
    use windows::core::PCWSTR;

    use crate::config::{AppConfig, DisplayItem, compute_usage_graph_color};
    use crate::i18n::load_text;
    use crate::monitor::MonitorSnapshot;
    use crate::monitor::format::{format_bytes, format_item_value_for, format_speed_ex};
    use crate::plugin::PluginManager;
    use crate::plugin::abi::{
        MF_TASKBAR_WND, MT_DBCLICKED, MT_LCLICKED, MT_RCLICKED, MT_WHEEL_DOWN, MT_WHEEL_UP,
    };
    use crate::plugin::drawer::GdiPluginDrawer;
    use crate::ui::d2d_text::TextHAlign;
    use crate::ui::render::{LayeredSurface, create_font_from_info, delete_font};
    use crate::ui::taskbar_layout::{
        MeasuredTaskbarItem, TaskbarItemKey, TaskbarLayoutResult, UsageHistoryBuffer,
        calculate_netspeed_percent, calculate_taskbar_layout,
    };
    use crate::win32::{
        current_module, get_window_dpi, is_system_light_theme, is_taskbar_center_align,
        is_taskbar_showing_in_all_displays, is_taskbar_widgets_shown, is_windows_11, scale_dpi,
        secondary_taskbar_handles, to_wide, windows_theme_color,
    };

    const TASKBAR_CLASS: &str = "TrafficMonitorRsTaskbarWnd";

    pub const WM_TASKBAR_RCLICK: u32 = WM_APP + 301;
    pub const WM_TASKBAR_DBLCLK: u32 = WM_APP + 302;
    pub const WM_TASKBAR_PLUGIN_CLICK: u32 = WM_APP + 303;

    #[derive(Clone)]
    struct TaskbarBridge {
        owner_hwnd: HWND,
        plugin_rects: Vec<(String, RECT)>,
        last_clicked_plugin: Option<String>,
        last_mouse_event: Option<(String, i32, i32, i32)>,
    }

    thread_local! {
        static BRIDGE: RefCell<TaskbarBridge> = RefCell::new(TaskbarBridge {
            owner_hwnd: HWND::default(),
            plugin_rects: Vec::new(),
            last_clicked_plugin: None,
            last_mouse_event: None,
        });
    }

    pub fn take_last_clicked_plugin() -> Option<String> {
        BRIDGE
            .try_with(|b| {
                b.try_borrow()
                    .ok()
                    .and_then(|g| g.last_clicked_plugin.clone())
            })
            .ok()
            .flatten()
    }

    pub fn take_last_mouse_event() -> Option<(String, i32, i32, i32)> {
        BRIDGE
            .try_with(|b| {
                b.try_borrow_mut()
                    .ok()
                    .and_then(|mut g| g.last_mouse_event.take())
            })
            .ok()
            .flatten()
    }

    pub struct TaskbarWindow {
        hwnd: HWND,
        tooltip_hwnd: HWND,
        taskbar_hwnd: HWND,
        parent_hwnd: HWND,
        notify_hwnd: HWND,
        start_hwnd: HWND,
        min_hwnd: HWND,
        bar_hwnd: HWND,
        min_orig_rect: Option<RECT>,
        min_left_space: i32,
        min_top_space: i32,
        is_secondary: bool,
        is_win11: bool,
        taskbar_on_top_or_bottom: bool,
        font: HFONT,
        cached_font_key: String,
        surface: Option<LayeredSurface>,
        layout: TaskbarLayoutResult,
        history: UsageHistoryBuffer,
        last_x: i32,
        last_y: i32,
        last_w: i32,
        last_h: i32,
    }

    impl TaskbarWindow {
        pub fn create(owner_hwnd: HWND, cfg: &AppConfig) -> Option<Self> {
            let hinst = current_module();
            let class_w = to_wide(TASKBAR_CLASS);
            // SAFETY: Loading standard arrow cursor.
            let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(taskbar_wnd_proc),
                hInstance: hinst.into(),
                hCursor: cursor,
                hbrBackground: HBRUSH::default(),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            // SAFETY: Registering class (harmless if already registered).
            unsafe {
                let _ = RegisterClassW(&wc);
            }

            let title_w = to_wide("TrafficMonitorTaskbar");
            // SAFETY: Verified Win11 24H2 pattern: `WS_POPUP` + `WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    PCWSTR(class_w.as_ptr()),
                    PCWSTR(title_w.as_ptr()),
                    WS_POPUP,
                    0,
                    0,
                    120,
                    32,
                    None,
                    None,
                    hinst,
                    None,
                )
            }
            .ok()?;

            let tooltip_hwnd = create_tooltip(hwnd);

            let _ = BRIDGE.try_with(|b| {
                if let Ok(mut g) = b.try_borrow_mut() {
                    g.owner_hwnd = owner_hwnd;
                }
            });

            let mut tb = Self {
                hwnd,
                tooltip_hwnd,
                taskbar_hwnd: HWND::default(),
                parent_hwnd: HWND::default(),
                notify_hwnd: HWND::default(),
                start_hwnd: HWND::default(),
                min_hwnd: HWND::default(),
                bar_hwnd: HWND::default(),
                min_orig_rect: None,
                min_left_space: 0,
                min_top_space: 0,
                is_secondary: false,
                is_win11: is_windows_11(),
                taskbar_on_top_or_bottom: true,
                font: HFONT::default(),
                cached_font_key: String::new(),
                surface: None,
                layout: TaskbarLayoutResult::default(),
                history: UsageHistoryBuffer::default(),
                last_x: i32::MIN,
                last_y: i32::MIN,
                last_w: 0,
                last_h: 0,
            };
            tb.attach_to_taskbar(cfg);
            Some(tb)
        }

        pub fn hwnd(&self) -> HWND {
            self.hwnd
        }

        /// Re-attach to taskbar (called at startup, after `TaskbarCreated`, or display changes).
        pub fn attach_to_taskbar(&mut self, cfg: &AppConfig) {
            self.reset_classical_taskbar();
            let (h_tb, is_sec) = find_taskbar_handle(cfg);
            self.taskbar_hwnd = h_tb;
            self.is_secondary = is_sec;
            if h_tb.0.is_null() {
                return;
            }

            if self.is_win11 {
                // Direct port of `CWin11TaskbarDlg::InitTaskbarWnd`
                let notify_cls = to_wide("TrayNotifyWnd");
                let start_cls = to_wide("Start");
                // SAFETY: Finding child windows inside `Shell_TrayWnd`.
                unsafe {
                    self.notify_hwnd = FindWindowExW(
                        h_tb,
                        HWND::default(),
                        PCWSTR(notify_cls.as_ptr()),
                        PCWSTR::null(),
                    )
                    .unwrap_or_default();
                    self.start_hwnd = FindWindowExW(
                        h_tb,
                        HWND::default(),
                        PCWSTR(start_cls.as_ptr()),
                        PCWSTR::null(),
                    )
                    .unwrap_or_default();
                }
                self.parent_hwnd = h_tb;
                self.taskbar_on_top_or_bottom = true;
            } else {
                // Direct port of `CClassicalTaskbarDlg::InitTaskbarWnd`
                let rebar_cls = to_wide("ReBarWindow32");
                let worker_cls = to_wide("WorkerW");
                let min_cls = to_wide("MSTaskSwWClass");
                let min_cls2 = to_wide("MSTaskListWClass");
                // SAFETY: Finding classic taskbar child containers.
                unsafe {
                    let mut bar = FindWindowExW(
                        h_tb,
                        HWND::default(),
                        PCWSTR(rebar_cls.as_ptr()),
                        PCWSTR::null(),
                    )
                    .unwrap_or_default();
                    if bar.0.is_null() {
                        bar = FindWindowExW(
                            h_tb,
                            HWND::default(),
                            PCWSTR(worker_cls.as_ptr()),
                            PCWSTR::null(),
                        )
                        .unwrap_or_default();
                    }
                    let mut min = FindWindowExW(
                        bar,
                        HWND::default(),
                        PCWSTR(min_cls.as_ptr()),
                        PCWSTR::null(),
                    )
                    .unwrap_or_default();
                    if min.0.is_null() {
                        min = FindWindowExW(
                            bar,
                            HWND::default(),
                            PCWSTR(min_cls2.as_ptr()),
                            PCWSTR::null(),
                        )
                        .unwrap_or_default();
                    }
                    self.bar_hwnd = bar;
                    self.min_hwnd = min;
                    self.parent_hwnd = if !bar.0.is_null() { bar } else { h_tb };

                    let mut rc_tb = RECT::default();
                    if GetWindowRect(h_tb, &mut rc_tb).is_ok() {
                        self.taskbar_on_top_or_bottom =
                            (rc_tb.right - rc_tb.left) >= (rc_tb.bottom - rc_tb.top);
                    }
                }
            }

            if !self.parent_hwnd.0.is_null() {
                // SAFETY: Reparenting our popup layered window into `Shell_TrayWnd` (or `ReBarWindow32`).
                let _ = unsafe { SetParent(self.hwnd, self.parent_hwnd) };
            }
            self.last_x = i32::MIN;
        }

        pub fn set_visible(&self, visible: bool) {
            // SAFETY: Show or hide taskbar window without stealing focus.
            unsafe {
                let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }

        /// Direct port of `CTaskBarDlg::ShowInfo` + `CalculateWindowSize` + `AdjustWindowPos`.
        pub fn render(&mut self, cfg: &AppConfig, snap: &MonitorSnapshot, plugins: &PluginManager) {
            if !cfg.taskbar.enabled {
                self.set_visible(false);
                return;
            }
            // SAFETY: Check taskbar HWND is still alive (e.g., explorer restart).
            if self.taskbar_hwnd.0.is_null() || !unsafe { IsWindow(self.taskbar_hwnd) }.as_bool() {
                self.attach_to_taskbar(cfg);
            }
            if self.taskbar_hwnd.0.is_null() {
                return;
            }

            let dpi = get_window_dpi(self.taskbar_hwnd);
            self.ensure_font(cfg, dpi);

            let mut rc_tb = RECT::default();
            // SAFETY: Querying taskbar bounding rect.
            if unsafe { GetWindowRect(self.taskbar_hwnd, &mut rc_tb) }.is_err() {
                return;
            }
            let tb_w = (rc_tb.right - rc_tb.left).max(1);
            let tb_h = (rc_tb.bottom - rc_tb.top).max(1);
            if !self.is_win11 {
                self.taskbar_on_top_or_bottom = tb_w >= tb_h;
            }

            // 1. Exact upstream layout & width measurement
            self.layout = calculate_taskbar_layout(
                cfg,
                plugins,
                self.font,
                dpi,
                snap.system.memory_total_bytes,
                self.taskbar_on_top_or_bottom,
                tb_w,
            );

            let w = self.layout.window_width;
            let h = self.layout.window_height;

            // 2. Position window inside taskbar (exact port of Win11TaskbarDlg / ClassicalTaskbarDlg)
            self.adjust_taskbar_pos(cfg, dpi, rc_tb, w, h);

            // 3. Allocate/resize 32-bit layered surface
            if self
                .surface
                .as_ref()
                .is_none_or(|s| s.width() != w || s.height() != h)
            {
                self.surface = LayeredSurface::new(w, h);
            }

            // 4. Push usage history samples before borrowing surface mutably
            let is_light = is_system_light_theme();
            let graph_color = compute_usage_graph_color(
                cfg.taskbar.status_bar_color,
                cfg.taskbar.graph_color_following_system,
                windows_theme_color(),
                is_light,
            );
            let items_snapshot = self.layout.items.clone();
            let mut plugin_rects = Vec::new();

            for item in &items_snapshot {
                let rw = (item.rect.right - item.rect.left).max(1) as usize;
                match &item.key {
                    TaskbarItemKey::Builtin(di) => {
                        if let Some(pct) = figure_percent_for(*di, snap, cfg)
                            && should_draw_graph_for(*di, cfg)
                            && cfg.taskbar.cm_graph_type
                        {
                            self.history.push_sample(item.key.clone(), pct, rw);
                        }
                    }
                    TaskbarItemKey::Plugin(pid) => {
                        plugin_rects.push((pid.clone(), item.rect));
                        if cfg.taskbar.show_status_bar
                            && cfg.taskbar.cm_graph_type
                            && let Some(entry) = plugins.find_item_by_id(pid)
                            && let Some(val) = entry.resource_usage_graph_value()
                        {
                            let pct = (val * 100.0).round() as i32;
                            self.history.push_sample(item.key.clone(), pct, rw);
                        }
                    }
                }
            }

            let Some(surface) = self.surface.as_mut() else {
                return;
            };

            if cfg.taskbar.transparent_bg {
                surface.clear_transparent(true);
            } else {
                surface.fill_solid(cfg.taskbar.back_color, 255);
            }

            // 5. Render each item (exact port of DrawDisplayItem & DrawPluginItem)
            for item in &items_snapshot {
                match &item.key {
                    TaskbarItemKey::Builtin(di) => {
                        draw_builtin_item(
                            surface,
                            self.font,
                            dpi,
                            *di,
                            item,
                            cfg,
                            snap,
                            &self.history,
                            graph_color,
                        );
                    }
                    TaskbarItemKey::Plugin(pid) => {
                        draw_plugin_item(
                            surface,
                            self.font,
                            dpi,
                            pid,
                            item,
                            cfg,
                            plugins,
                            &self.history,
                            graph_color,
                            is_light,
                        );
                    }
                }
            }

            let _ = BRIDGE.try_with(|b| {
                if let Ok(mut g) = b.try_borrow_mut() {
                    g.plugin_rects = plugin_rects;
                }
            });

            let _ = surface.present(self.hwnd, 255);
            self.set_visible(true);

            // 6. Update mouse tooltip (exact port of CTaskBarDlg::GetMouseTipsInfo)
            if cfg.taskbar.public.show_tool_tip {
                let tip = build_taskbar_tooltip(cfg, snap, plugins);
                update_tooltip_text(self.tooltip_hwnd, self.hwnd, &tip);
            } else {
                update_tooltip_text(self.tooltip_hwnd, self.hwnd, "");
            }
        }

        fn adjust_taskbar_pos(&mut self, cfg: &AppConfig, dpi: i32, rc_tb: RECT, w: i32, h: i32) {
            let tb = &cfg.taskbar;
            let tb_w = rc_tb.right - rc_tb.left;
            let tb_h = rc_tb.bottom - rc_tb.top;

            let (x, y) = if self.is_win11 {
                // Direct port of `CWin11TaskbarDlg::AdjustTaskbarWndPos`
                let mut rc_notify = RECT::default();
                let mut rc_start = RECT::default();
                // SAFETY: Reading `TrayNotifyWnd` and `Start` bounding rectangles.
                unsafe {
                    if !self.notify_hwnd.0.is_null() {
                        let _ = GetWindowRect(self.notify_hwnd, &mut rc_notify);
                    }
                    if !self.start_hwnd.0.is_null() {
                        let _ = GetWindowRect(self.start_hwnd, &mut rc_start);
                    }
                }
                let start_left_rel = rc_start.left - rc_tb.left;
                let start_h = rc_start.bottom - rc_start.top;
                let notify_left_rel = if rc_notify.right > rc_notify.left {
                    rc_notify.left - rc_tb.left
                } else {
                    0
                };

                let center_align = is_taskbar_center_align();
                let widgets_shown = is_taskbar_widgets_shown();

                let mut pos_x = if !tb.tbar_wnd_on_left || !center_align {
                    let notify_x = if notify_left_rel > 0 {
                        notify_left_rel
                    } else if self.is_secondary {
                        tb_w - scale_dpi(88, dpi)
                    } else {
                        tb_w - scale_dpi(tb.taskbar_right_space_win11, dpi)
                    };
                    if tb.avoid_overlap_with_widgets && widgets_shown && !center_align {
                        notify_x - w + 2 - scale_dpi(tb.taskbar_left_space_win11, dpi)
                    } else {
                        notify_x - w + 2
                    }
                } else if tb.tbar_wnd_snap && start_left_rel > w + 4 {
                    start_left_rel - w - 2
                } else if widgets_shown {
                    2 + scale_dpi(tb.taskbar_left_space_win11, dpi)
                } else {
                    2
                };

                pos_x += scale_dpi(tb.window_offset_left, dpi);
                let pos_y = if start_h > 0 && start_h <= tb_h {
                    (start_h - h) / 2 + (tb_h - start_h) + scale_dpi(tb.window_offset_top, dpi)
                } else {
                    (tb_h - h) / 2 + scale_dpi(tb.window_offset_top, dpi)
                };
                (pos_x, pos_y)
            } else {
                // Direct port of `CClassicalTaskbarDlg::AdjustTaskbarWndPos`
                let mut rc_min = RECT::default();
                let mut rc_bar = RECT::default();
                // SAFETY: Reading classic taskbar bar and minimized task list rects.
                unsafe {
                    if !self.min_hwnd.0.is_null() {
                        let _ = GetWindowRect(self.min_hwnd, &mut rc_min);
                    }
                    if !self.bar_hwnd.0.is_null() {
                        let _ = GetWindowRect(self.bar_hwnd, &mut rc_bar);
                    }
                }
                let bar_w = rc_bar.right - rc_bar.left;
                let bar_h = rc_bar.bottom - rc_bar.top;
                let min_w = rc_min.right - rc_min.left;
                let min_h = rc_min.bottom - rc_min.top;

                if self.taskbar_on_top_or_bottom && min_w > w && bar_w > 0 {
                    if self.min_orig_rect.is_none() {
                        self.min_orig_rect = Some(rc_min);
                        self.min_left_space = rc_min.left - rc_bar.left;
                        self.min_top_space = rc_min.top - rc_bar.top;
                    }
                    let px = if !tb.tbar_wnd_on_left {
                        // SAFETY: Shrinking classic task list to reserve right-side slot.
                        let _ = unsafe {
                            MoveWindow(
                                self.min_hwnd,
                                self.min_left_space,
                                0,
                                min_w - w,
                                min_h,
                                true,
                            )
                        };
                        self.min_left_space + min_w - w + 2
                    } else {
                        // SAFETY: Shifting classic task list to reserve left-side slot.
                        let _ = unsafe {
                            MoveWindow(
                                self.min_hwnd,
                                self.min_left_space + w,
                                0,
                                min_w - w,
                                min_h,
                                true,
                            )
                        };
                        self.min_left_space
                    };
                    (px, (bar_h - h) / 2 + scale_dpi(tb.window_offset_top, dpi))
                } else {
                    ((tb_w - w - 8).max(2), (tb_h - h) / 2)
                }
            };

            if x != self.last_x || y != self.last_y || w != self.last_w || h != self.last_h {
                // SAFETY: Positioning our taskbar child window at HWND_TOP so XAML doesn't occlude it.
                let _ = unsafe { SetWindowPos(self.hwnd, HWND_TOP, x, y, w, h, SWP_NOACTIVATE) };
                self.last_x = x;
                self.last_y = y;
                self.last_w = w;
                self.last_h = h;
            }
        }

        fn reset_classical_taskbar(&mut self) {
            if let Some(orig) = self.min_orig_rect.take()
                && !self.min_hwnd.0.is_null()
            {
                let w = orig.right - orig.left;
                let h = orig.bottom - orig.top;
                // SAFETY: Restoring classic taskbar `MSTaskSwWClass` geometry on close/reattach.
                let _ = unsafe {
                    if self.taskbar_on_top_or_bottom {
                        MoveWindow(self.min_hwnd, self.min_left_space, 0, w, h, true)
                    } else {
                        MoveWindow(self.min_hwnd, 0, self.min_top_space, w, h, true)
                    }
                };
            }
        }

        fn ensure_font(&mut self, cfg: &AppConfig, dpi: i32) {
            let f = &cfg.taskbar.public.font;
            let key = format!(
                "{}|{}|{}|{}|{}|{}|{}",
                f.name, f.size, f.bold, f.italic, f.underline, f.strike_out, dpi
            );
            if self.cached_font_key != key || self.font.0.is_null() {
                delete_font(self.font);
                self.font = create_font_from_info(f, dpi);
                self.cached_font_key = key;
            }
        }
    }

    impl Drop for TaskbarWindow {
        fn drop(&mut self) {
            self.reset_classical_taskbar();
            delete_font(self.font);
            if !self.tooltip_hwnd.0.is_null() {
                // SAFETY: Destroying owned tooltip window.
                let _ = unsafe { DestroyWindow(self.tooltip_hwnd) };
            }
            if !self.hwnd.0.is_null() {
                // SAFETY: Destroying owned taskbar window.
                let _ = unsafe { DestroyWindow(self.hwnd) };
            }
        }
    }

    fn find_taskbar_handle(cfg: &AppConfig) -> (HWND, bool) {
        if cfg.taskbar.show_taskbar_wnd_in_secondary_display && is_taskbar_showing_in_all_displays()
        {
            let secs = secondary_taskbar_handles();
            if !secs.is_empty() {
                let idx = cfg.taskbar.secondary_display_index.min(secs.len() - 1);
                if !secs[idx].0.is_null() {
                    return (secs[idx], true);
                }
            }
        }
        let tray_cls = to_wide("Shell_TrayWnd");
        // SAFETY: Finding primary Windows taskbar window.
        let hwnd =
            unsafe { FindWindowW(PCWSTR(tray_cls.as_ptr()), PCWSTR::null()) }.unwrap_or_default();
        (hwnd, false)
    }

    fn should_draw_graph_for(di: DisplayItem, cfg: &AppConfig) -> bool {
        match di {
            DisplayItem::Upload | DisplayItem::Download | DisplayItem::TotalSpeed => {
                cfg.taskbar.show_netspeed_figure
            }
            DisplayItem::Cpu
            | DisplayItem::Memory
            | DisplayItem::GpuUsage
            | DisplayItem::CpuTemp
            | DisplayItem::GpuTemp
            | DisplayItem::HddTemp
            | DisplayItem::MainBoardTemp
            | DisplayItem::HddUsage => cfg.taskbar.show_status_bar,
            DisplayItem::CpuFreq | DisplayItem::TodayTraffic => false,
        }
    }

    fn figure_percent_for(di: DisplayItem, snap: &MonitorSnapshot, cfg: &AppConfig) -> Option<i32> {
        let max_b = cfg.taskbar.netspeed_figure_max_bytes();
        let val = match di {
            DisplayItem::Cpu => snap.system.cpu_percent.round() as i32,
            DisplayItem::Memory => snap.system.memory_percent.round() as i32,
            DisplayItem::GpuUsage => snap.gpu_percent().round() as i32,
            DisplayItem::HddUsage => snap.hardware.disk_percent.round() as i32,
            DisplayItem::CpuTemp => snap.temperatures.cpu_c?.round() as i32,
            DisplayItem::GpuTemp => snap.temperatures.gpu_c?.round() as i32,
            DisplayItem::HddTemp => snap.temperatures.hdd_c?.round() as i32,
            DisplayItem::MainBoardTemp => snap.temperatures.mainboard_c?.round() as i32,
            DisplayItem::Upload => calculate_netspeed_percent(snap.up_speed_bps, max_b),
            DisplayItem::Download => calculate_netspeed_percent(snap.down_speed_bps, max_b),
            DisplayItem::TotalSpeed => {
                calculate_netspeed_percent(snap.up_speed_bps + snap.down_speed_bps, max_b)
            }
            DisplayItem::CpuFreq | DisplayItem::TodayTraffic => return None,
        };
        Some(val.clamp(0, 100))
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_builtin_item(
        surface: &mut LayeredSurface,
        font: HFONT,
        dpi: i32,
        di: DisplayItem,
        measured: &MeasuredTaskbarItem,
        cfg: &AppConfig,
        snap: &MonitorSnapshot,
        history: &UsageHistoryBuffer,
        graph_color: u32,
    ) {
        let rect = measured.rect;
        let colors = cfg.taskbar.colors_for(di);

        // Background status bar or scrolling history graph (exact port of TryDrawStatusBar / TryDrawGraph)
        if should_draw_graph_for(di, cfg)
            && let Some(pct) = figure_percent_for(di, snap, cfg)
        {
            draw_usage_visual(surface, rect, pct, &measured.key, cfg, history, graph_color);
        }

        let (rect_label, rect_value) =
            split_label_value_rects(rect, measured.label_width, measured.is_double_line);

        if measured.label_width > 0 {
            let label = cfg.taskbar.public.label_for(di, false);
            let l_align = if measured.is_double_line {
                TextHAlign::Center
            } else {
                TextHAlign::Left
            };
            surface.draw_text_crisp(
                &cfg.taskbar.public.font,
                dpi,
                font,
                &label,
                rect_label,
                colors.label,
                l_align,
            );
        }

        let val_text = format_item_value_for(di, snap, cfg, false);
        let v_align = if measured.is_double_line {
            TextHAlign::Center
        } else if cfg.taskbar.value_right_align {
            TextHAlign::Right
        } else {
            TextHAlign::Left
        };
        surface.draw_text_crisp(
            &cfg.taskbar.public.font,
            dpi,
            font,
            &val_text,
            rect_value,
            colors.value,
            v_align,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_plugin_item(
        surface: &mut LayeredSurface,
        font: HFONT,
        dpi: i32,
        pid: &str,
        measured: &MeasuredTaskbarItem,
        cfg: &AppConfig,
        plugins: &PluginManager,
        history: &UsageHistoryBuffer,
        graph_color: u32,
        is_light: bool,
    ) {
        let Some(entry) = plugins.find_item_by_id(pid) else {
            return;
        };
        let rect = measured.rect;
        if cfg.taskbar.show_status_bar
            && let Some(val) = entry.resource_usage_graph_value()
        {
            let pct = (val * 100.0).round().clamp(0.0, 100.0) as i32;
            draw_usage_visual(surface, rect, pct, &measured.key, cfg, history, graph_color);
        }

        let colors = cfg.taskbar.primary_colors();
        plugins.notify_draw_colors(colors.label, colors.value, true);

        if entry.is_custom_draw() {
            let dark_mode = !is_light;
            let dc = surface.dc();
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            let mut drawer = GdiPluginDrawer::new(dc, font);
            // SAFETY: Invoking plugin `DrawItem`/`DrawItemEx` onto memory DC with active font and color.
            unsafe {
                let old = SelectObject(dc, font);
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(colors.value));
                entry.draw_custom(
                    dc.0,
                    Some(drawer.as_raw_ptr()),
                    rect.left,
                    rect.top,
                    w,
                    h,
                    dark_mode,
                );
                SelectObject(dc, old);
            }
            surface.restore_opaque_alpha_in_rect(rect.left, rect.top, w, h);
        } else {
            let (rect_label, rect_value) =
                split_label_value_rects(rect, measured.label_width, measured.is_double_line);
            if measured.label_width > 0 {
                let label = cfg
                    .taskbar
                    .public
                    .plugin_label_for(pid, &entry.label_text());
                let l_align = if measured.is_double_line {
                    TextHAlign::Center
                } else {
                    TextHAlign::Left
                };
                surface.draw_text_crisp(
                    &cfg.taskbar.public.font,
                    dpi,
                    font,
                    &label,
                    rect_label,
                    colors.label,
                    l_align,
                );
            }
            let v_align = if measured.is_double_line {
                TextHAlign::Center
            } else if cfg.taskbar.value_right_align {
                TextHAlign::Right
            } else {
                TextHAlign::Left
            };
            surface.draw_text_crisp(
                &cfg.taskbar.public.font,
                dpi,
                font,
                &entry.value_text(),
                rect_value,
                colors.value,
                v_align,
            );
        }
    }

    fn draw_usage_visual(
        surface: &mut LayeredSurface,
        rect: RECT,
        pct: i32,
        key: &TaskbarItemKey,
        cfg: &AppConfig,
        history: &UsageHistoryBuffer,
        graph_color: u32,
    ) {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 0 || h <= 0 {
            return;
        }
        let bar_alpha = if cfg.taskbar.transparent_bg { 170 } else { 255 };
        if cfg.taskbar.show_graph_dashed_box {
            surface.draw_dashed_rect(rect, graph_color, bar_alpha);
        }
        if cfg.taskbar.cm_graph_type {
            // Direct port of `CTaskBarDlg::TryDrawGraph`
            if let Some(list) = history.history_for(key) {
                for (i, &val) in list.iter().enumerate() {
                    if i == 0 {
                        continue;
                    }
                    let col = i as i32;
                    if col >= w {
                        break;
                    }
                    let clamped = val.clamp(0, 100);
                    let line_h = clamped * h / 100;
                    surface.draw_vertical_bar(
                        rect.right - col,
                        rect.bottom,
                        line_h,
                        graph_color,
                        bar_alpha,
                    );
                }
            }
        } else {
            // Direct port of `CTaskBarDlg::TryDrawStatusBar`
            let fill_w = (w * pct.clamp(0, 100)) / 100;
            surface.fill_rect_alpha(rect.left, rect.top, fill_w, h, graph_color, bar_alpha);
        }
    }

    fn split_label_value_rects(rect: RECT, label_width: i32, vertical: bool) -> (RECT, RECT) {
        let mut r_label = rect;
        let mut r_value = rect;
        if !vertical {
            r_label.right = r_label.left + label_width;
            r_value.left = r_label.right;
        } else if label_width != 0 {
            let mid = rect.top + (rect.bottom - rect.top) / 2;
            r_label.bottom = mid;
            r_value.top = mid;
        }
        (r_label, r_value)
    }

    /// Direct port of `CTaskBarDlg::GetMouseTipsInfo`.
    fn build_taskbar_tooltip(
        cfg: &AppConfig,
        snap: &MonitorSnapshot,
        plugins: &PluginManager,
    ) -> String {
        let tb = &cfg.taskbar;
        let p = &tb.public;
        let unit = p.speed_unit_base();
        let mut s = format!(
            "{}: {}\r\n ({}: {}/{}: {})",
            load_text("IDS_TRAFFIC_USED_TODAY"),
            format_bytes(snap.traffic_summary.today.total_bytes()),
            load_text("IDS_UPLOAD"),
            format_bytes(snap.traffic_summary.today.upload_bytes),
            load_text("IDS_DOWNLOAD"),
            format_bytes(snap.traffic_summary.today.download_bytes),
        );
        if !tb.display_items.contains(&DisplayItem::Upload) {
            s.push_str(&format!(
                "\r\n{}: {}",
                load_text("IDS_UPLOAD"),
                format_speed_ex(
                    snap.up_speed_bps,
                    unit,
                    p.speed_unit,
                    p.speed_short_mode,
                    p.separate_value_unit_with_space,
                    false,
                )
            ));
        }
        if !tb.display_items.contains(&DisplayItem::Download) {
            s.push_str(&format!(
                "\r\n{}: {}",
                load_text("IDS_DOWNLOAD"),
                format_speed_ex(
                    snap.down_speed_bps,
                    unit,
                    p.speed_unit,
                    p.speed_short_mode,
                    p.separate_value_unit_with_space,
                    false,
                )
            ));
        }
        if !tb.display_items.contains(&DisplayItem::Cpu) {
            s.push_str(&format!(
                "\r\n{}: {:.0} %",
                load_text("IDS_CPU_USAGE"),
                snap.system.cpu_percent
            ));
        }
        if !tb.display_items.contains(&DisplayItem::Memory) {
            s.push_str(&format!(
                "\r\n{}: {}/{} ({:.0} %)",
                load_text("IDS_MEMORY_USAGE"),
                format_bytes(snap.system.memory_used_bytes),
                format_bytes(snap.system.memory_total_bytes),
                snap.system.memory_percent
            ));
        } else {
            s.push_str(&format!(
                "\r\n{}: {}/{}",
                load_text("IDS_MEMORY_USAGE"),
                format_bytes(snap.system.memory_used_bytes),
                format_bytes(snap.system.memory_total_bytes),
            ));
        }
        if !tb.display_items.contains(&DisplayItem::GpuUsage) && snap.gpu_percent() >= 0.0 {
            s.push_str(&format!(
                "\r\n{}: {:.0} %",
                load_text("IDS_GPU_USAGE"),
                snap.gpu_percent()
            ));
        }
        if !tb.display_items.contains(&DisplayItem::CpuTemp) && snap.temperatures.cpu_c.is_some() {
            s.push_str(&format!(
                "\r\n{}: {}",
                load_text("IDS_CPU_TEMPERATURE"),
                format_item_value_for(DisplayItem::CpuTemp, snap, cfg, false)
            ));
        }
        if !tb.display_items.contains(&DisplayItem::GpuTemp) && snap.temperatures.gpu_c.is_some() {
            s.push_str(&format!(
                "\r\n{}: {}",
                load_text("IDS_GPU_TEMPERATURE"),
                format_item_value_for(DisplayItem::GpuTemp, snap, cfg, false)
            ));
        }
        if !tb.display_items.contains(&DisplayItem::HddUsage) && snap.hardware.disk_percent >= 0.0 {
            s.push_str(&format!(
                "\r\n{}: {:.0} %",
                load_text("IDS_HDD_USAGE"),
                snap.hardware.disk_percent
            ));
        }
        for line in plugins.collect_tooltips() {
            s.push_str("\r\n");
            s.push_str(&line);
        }
        s
    }

    fn create_tooltip(owner: HWND) -> HWND {
        // SAFETY: Standard Win32 tooltip bound to taskbar window.
        unsafe {
            let tt = CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                PCWSTR::null(),
                WS_POPUP
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                        TTS_ALWAYSTIP | TTS_NOPREFIX,
                    ),
                0,
                0,
                0,
                0,
                owner,
                None,
                current_module(),
                None,
            )
            .unwrap_or_default();
            if !tt.0.is_null() {
                let _ = SendMessageW(tt, TTM_SETMAXTIPWIDTH, WPARAM(0), LPARAM(600));
                let mut empty = to_wide("");
                let ti = TTTOOLINFOW {
                    cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
                    uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                    hwnd: owner,
                    uId: owner.0 as usize,
                    lpszText: windows::core::PWSTR(empty.as_mut_ptr()),
                    ..Default::default()
                };
                let _ = SendMessageW(
                    tt,
                    TTM_ADDTOOLW,
                    WPARAM(0),
                    LPARAM((&ti as *const TTTOOLINFOW) as isize),
                );
            }
            tt
        }
    }

    fn update_tooltip_text(tt: HWND, owner: HWND, text: &str) {
        if tt.0.is_null() {
            return;
        }
        let mut wide = to_wide(text);
        let ti = TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: owner,
            uId: owner.0 as usize,
            lpszText: windows::core::PWSTR(wide.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: Synchronous tooltip text update.
        unsafe {
            let _ = SendMessageW(
                tt,
                TTM_UPDATETIPTEXTW,
                WPARAM(0),
                LPARAM((&ti as *const TTTOOLINFOW) as isize),
            );
        }
    }

    fn hit_test_plugin(x: i32, y: i32) -> Option<String> {
        BRIDGE
            .try_with(|b| {
                b.try_borrow().ok().and_then(|g| {
                    g.plugin_rects
                        .iter()
                        .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                        .map(|(id, _)| id.clone())
                })
            })
            .ok()
            .flatten()
    }

    unsafe extern "system" fn taskbar_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let owner = BRIDGE
            .try_with(|b| b.try_borrow().map(|g| g.owner_hwnd).unwrap_or_default())
            .unwrap_or_default();

        match msg {
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some(pid) = hit_test_plugin(x, y) {
                    let _ = BRIDGE.try_with(|b| {
                        if let Ok(mut g) = b.try_borrow_mut() {
                            g.last_mouse_event = Some((pid, MT_LCLICKED, x, y));
                        }
                    });
                    if !owner.0.is_null() {
                        // SAFETY: Forwarding plugin left-click to app controller.
                        let _ = unsafe {
                            SendMessageW(
                                owner,
                                WM_TASKBAR_PLUGIN_CLICK,
                                WPARAM(MF_TASKBAR_WND as usize),
                                LPARAM(hwnd.0 as isize),
                            )
                        };
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some(pid) = hit_test_plugin(x, y) {
                    let _ = BRIDGE.try_with(|b| {
                        if let Ok(mut g) = b.try_borrow_mut() {
                            g.last_mouse_event = Some((pid, MT_DBCLICKED, x, y));
                        }
                    });
                    if !owner.0.is_null() {
                        // SAFETY: Checking whether plugin consumed double-click.
                        let handled = unsafe {
                            SendMessageW(
                                owner,
                                WM_TASKBAR_PLUGIN_CLICK,
                                WPARAM(MF_TASKBAR_WND as usize),
                                LPARAM(hwnd.0 as isize),
                            )
                        };
                        if handled.0 != 0 {
                            return LRESULT(0);
                        }
                    }
                }
                if !owner.0.is_null() {
                    // SAFETY: Forwarding taskbar double-click.
                    let _ = unsafe { SendMessageW(owner, WM_TASKBAR_DBLCLK, WPARAM(0), LPARAM(0)) };
                }
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some(pid) = hit_test_plugin(x, y) {
                    let _ = BRIDGE.try_with(|b| {
                        if let Ok(mut g) = b.try_borrow_mut() {
                            g.last_clicked_plugin = Some(pid.clone());
                            g.last_mouse_event = Some((pid, MT_RCLICKED, x, y));
                        }
                    });
                    if !owner.0.is_null() {
                        // SAFETY: Checking whether plugin consumed right-click.
                        let handled = unsafe {
                            SendMessageW(
                                owner,
                                WM_TASKBAR_PLUGIN_CLICK,
                                WPARAM(MF_TASKBAR_WND as usize),
                                LPARAM(hwnd.0 as isize),
                            )
                        };
                        if handled.0 != 0 {
                            return LRESULT(0);
                        }
                    }
                } else {
                    let _ = BRIDGE.try_with(|b| {
                        if let Ok(mut g) = b.try_borrow_mut() {
                            g.last_clicked_plugin = None;
                        }
                    });
                }
                if !owner.0.is_null() {
                    // SAFETY: Showing `IDR_TASK_BAR_MENU`.
                    let _ = unsafe { SendMessageW(owner, WM_TASKBAR_RCLICK, WPARAM(0), LPARAM(0)) };
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                if delta >= 120 || delta <= -120 {
                    let mut pt = POINT {
                        x: (lparam.0 & 0xFFFF) as i16 as i32,
                        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                    };
                    // SAFETY: Screen to client conversion.
                    let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
                    if let Some(pid) = hit_test_plugin(pt.x, pt.y) {
                        let ev = if delta > 0 {
                            MT_WHEEL_UP
                        } else {
                            MT_WHEEL_DOWN
                        };
                        let _ = BRIDGE.try_with(|b| {
                            if let Ok(mut g) = b.try_borrow_mut() {
                                g.last_mouse_event = Some((pid, ev, pt.x, pt.y));
                            }
                        });
                        if !owner.0.is_null() {
                            // SAFETY: Forwarding wheel event to plugin.
                            let _ = unsafe {
                                SendMessageW(
                                    owner,
                                    WM_TASKBAR_PLUGIN_CLICK,
                                    WPARAM(MF_TASKBAR_WND as usize),
                                    LPARAM(hwnd.0 as isize),
                                )
                            };
                        }
                    }
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                if !owner.0.is_null() {
                    // SAFETY: Forwarding commands to controller.
                    let _ = unsafe { SendMessageW(owner, WM_COMMAND, wparam, lparam) };
                }
                LRESULT(0)
            }
            WM_DESTROY => LRESULT(0),
            // SAFETY: Default window procedure.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }
}

#[cfg(windows)]
pub use win::{
    TaskbarWindow, WM_TASKBAR_DBLCLK, WM_TASKBAR_PLUGIN_CLICK, WM_TASKBAR_RCLICK,
    take_last_clicked_plugin, take_last_mouse_event,
};
