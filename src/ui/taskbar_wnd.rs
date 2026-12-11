#[cfg(windows)]
mod win_taskbar {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteObject, EndPaint,
        PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, FindWindowExW,
        FindWindowW, GetClientRect, GetParent, GetWindowRect, HMENU, HWND_TOP, IDC_ARROW,
        LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        SetParent, SetWindowPos, ShowWindow, WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
        WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::PCWSTR;

    use crate::config::{AppConfig, DisplayItem};
    use crate::error::{AppError, AppResult};
    use crate::monitor::MonitorSnapshot;
    use crate::monitor::format::format_item_value;
    use crate::plugin::abi::{
        MF_TASKBAR_WND, MT_DBCLICKED, MT_LCLICKED, MT_RCLICKED, MT_WHEEL_DOWN, MT_WHEEL_UP,
    };
    use crate::plugin::drawer::GdiPluginDrawer;
    use crate::skin::parse_hex_colorref;
    use crate::ui::render::{LayeredSurface, create_alpha_font};
    use crate::ui::{execute_double_click_action, tray, with_controller};
    use crate::win32::{get_window_dpi, is_system_light_theme, is_windows_11, to_wide};

    const CLASS_NAME: &str = "TrafficMonitorRSTaskbarWnd";

    #[derive(Clone)]
    struct PluginHitRect {
        item_id: String,
        rect: RECT,
    }

    thread_local! {
        static PLUGIN_HIT_RECTS: RefCell<Vec<PluginHitRect>> = const { RefCell::new(Vec::new()) };
    }

    fn scale_dpi(px_at_96: i32, dpi: i32) -> i32 {
        ((px_at_96 * dpi.max(96)) + 48) / 96
    }

    /// Create the taskbar window via WS_POPUP + SetParent(Shell_TrayWnd) for Win10 & Win11 24H2.
    pub fn create(cfg: &AppConfig) -> AppResult<HWND> {
        let class_wide = to_wide(CLASS_NAME);
        let title_wide = to_wide("TrafficMonitor-RS-Taskbar");

        // SAFETY: Registers taskbar widget class and mounts a layered window into `Shell_TrayWnd`.
        unsafe {
            let hmodule = GetModuleHandleW(PCWSTR::null())
                .map_err(|e| AppError::Win32(format!("GetModuleHandleW: {e}")))?;
            let hinstance = HINSTANCE(hmodule.0);
            let cursor = LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default();

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance,
                hCursor: cursor,
                lpszClassName: PCWSTR(class_wide.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let taskbar_hwnd = find_taskbar_hwnd().unwrap_or_default();
            if taskbar_hwnd.0.is_null() {
                return Ok(HWND::default());
            }

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class_wide.as_ptr()),
                PCWSTR(title_wide.as_ptr()),
                WS_POPUP,
                0,
                0,
                320,
                40,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )
            .map_err(|e| AppError::Win32(format!("CreateWindowExW(taskbar): {e}")))?;

            let _ = SetParent(hwnd, taskbar_hwnd);
            apply_config(hwnd, cfg);
            Ok(hwnd)
        }
    }

    pub fn apply_config(hwnd: HWND, cfg: &AppConfig) {
        if hwnd.0.is_null() {
            return;
        }
        if !cfg.taskbar.enabled {
            // SAFETY: Hide taskbar widget when disabled.
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            return;
        }
        reposition_in_taskbar(hwnd, cfg);
        // SAFETY: Show without stealing focus.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        render_taskbar(hwnd);
    }

    /// Re-anchor if Explorer restarted or taskbar resized, then render via UpdateLayeredWindow.
    pub fn ensure_attached_and_invalidate(hwnd: HWND) {
        if hwnd.0.is_null() {
            return;
        }
        let cfg = with_controller(|c| c.config.clone());
        let Some(cfg) = cfg else {
            return;
        };
        if !cfg.taskbar.enabled {
            return;
        }

        if let Some(shell_tray) = find_taskbar_hwnd() {
            // SAFETY: Re-parent if Windows Explorer restarted and created a new `Shell_TrayWnd`.
            unsafe {
                let current_parent = GetParent(hwnd).unwrap_or_default();
                if current_parent != shell_tray {
                    let _ = SetParent(hwnd, shell_tray);
                }
            }
            reposition_in_taskbar(hwnd, &cfg);
        }

        render_taskbar(hwnd);
    }

    fn find_taskbar_hwnd() -> Option<HWND> {
        let class = to_wide("Shell_TrayWnd");
        // SAFETY: Queries top-level Windows taskbar handle.
        unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }
            .ok()
            .filter(|h| !h.0.is_null())
    }

    fn find_child_by_class(parent: HWND, class_name: &str) -> Option<HWND> {
        let class = to_wide(class_name);
        // SAFETY: Queries direct child window inside `Shell_TrayWnd`.
        unsafe {
            FindWindowExW(
                parent,
                HWND::default(),
                PCWSTR(class.as_ptr()),
                PCWSTR::null(),
            )
        }
        .ok()
        .filter(|h| !h.0.is_null())
    }

    fn base_column_width_px(item: DisplayItem) -> i32 {
        match item {
            DisplayItem::Upload
            | DisplayItem::Download
            | DisplayItem::TotalSpeed
            | DisplayItem::TodayTraffic => 90,
            DisplayItem::CpuFreq => 84,
            DisplayItem::Cpu
            | DisplayItem::Memory
            | DisplayItem::GpuUsage
            | DisplayItem::HddUsage => 74,
            DisplayItem::CpuTemp
            | DisplayItem::GpuTemp
            | DisplayItem::HddTemp
            | DisplayItem::MainBoardTemp => 72,
        }
    }

    fn base_label_width_px(item: DisplayItem) -> i32 {
        match item {
            DisplayItem::Upload | DisplayItem::Download | DisplayItem::TotalSpeed => 18,
            DisplayItem::Cpu | DisplayItem::GpuUsage => 32,
            DisplayItem::Memory | DisplayItem::HddUsage | DisplayItem::TodayTraffic => 34,
            DisplayItem::CpuFreq => 34,
            DisplayItem::CpuTemp
            | DisplayItem::GpuTemp
            | DisplayItem::HddTemp
            | DisplayItem::MainBoardTemp => 32,
        }
    }

    fn taskbar_label(cfg: &AppConfig, item: DisplayItem) -> String {
        if let Some(custom) = cfg.general.custom_labels.get(item.xml_node_name())
            && !custom.is_empty()
        {
            return custom.clone();
        }
        match item {
            DisplayItem::Upload => "↑:".to_owned(),
            DisplayItem::Download => "↓:".to_owned(),
            DisplayItem::TotalSpeed => "↕:".to_owned(),
            DisplayItem::TodayTraffic => "今日:".to_owned(),
            DisplayItem::Cpu => "CPU:".to_owned(),
            DisplayItem::Memory => "内存:".to_owned(),
            DisplayItem::GpuUsage => "GPU:".to_owned(),
            DisplayItem::HddUsage => "硬盘:".to_owned(),
            DisplayItem::CpuFreq => "主频:".to_owned(),
            DisplayItem::CpuTemp => "C温:".to_owned(),
            DisplayItem::GpuTemp => "G温:".to_owned(),
            DisplayItem::HddTemp => "盘温:".to_owned(),
            DisplayItem::MainBoardTemp => "板温:".to_owned(),
        }
    }

    fn compute_desired_width(hwnd: HWND, cfg: &AppConfig) -> i32 {
        let dpi = get_window_dpi(hwnd);
        let pad_x = scale_dpi(6, dpi);
        let col_gap = scale_dpi(8, dpi);
        let items = cfg.taskbar.active_builtin_items(cfg.general.swap_up_down);

        let mut width = pad_x * 2;
        if cfg.taskbar.horizontal_arrange {
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    width += col_gap;
                }
                width += scale_dpi(base_column_width_px(*item), dpi);
            }
        } else {
            let mut idx = 0;
            while idx < items.len() {
                if idx > 0 {
                    width += col_gap;
                }
                let w0 = base_column_width_px(items[idx]);
                let w1 = items
                    .get(idx + 1)
                    .map(|it| base_column_width_px(*it))
                    .unwrap_or(0);
                width += scale_dpi(w0.max(w1), dpi);
                idx += 2;
            }
        }

        if cfg.taskbar.show_plugins {
            let plugin_w: i32 = with_controller(|ctrl| {
                let mut total = 0;
                let mut text_pair_count = 0;
                let mut max_text_col_w = scale_dpi(86, dpi);
                for item in &ctrl.plugin_manager.items {
                    if item.is_custom_draw() || item.is_double_line_exclusive() {
                        let w = item
                            .item_width(std::ptr::null_mut(), dpi)
                            .max(scale_dpi(60, dpi));
                        total += w + col_gap;
                    } else {
                        let sample_chars =
                            item.label_text().chars().count() + item.sample_text().chars().count();
                        let estimated_w =
                            scale_dpi(((sample_chars as i32) * 7 + 16).clamp(80, 140), dpi);
                        max_text_col_w = max_text_col_w.max(estimated_w);
                        text_pair_count += 1;
                    }
                }
                let text_cols = (text_pair_count + 1) / 2;
                total + text_cols * (max_text_col_w + col_gap)
            })
            .unwrap_or(0);
            if plugin_w > 0 {
                width += col_gap + plugin_w;
            }
        }

        width.max(scale_dpi(96, dpi))
    }

    fn reposition_in_taskbar(hwnd: HWND, cfg: &AppConfig) {
        let Some(shell_tray) = find_taskbar_hwnd() else {
            return;
        };
        let mut tray_rect = RECT::default();
        // SAFETY: Reads screen bounds of `Shell_TrayWnd`.
        if unsafe { GetWindowRect(shell_tray, &mut tray_rect) }.is_err() {
            return;
        }

        let dpi = get_window_dpi(shell_tray);
        let taskbar_w = (tray_rect.right - tray_rect.left).max(200);
        let taskbar_h = (tray_rect.bottom - tray_rect.top).max(32);
        let desired_w = compute_desired_width(hwnd, cfg).min((taskbar_w * 3 / 5).max(120));
        let desired_h = (taskbar_h - scale_dpi(4, dpi)).max(scale_dpi(28, dpi));
        let top = (taskbar_h - desired_h) / 2;

        let margin_gap = scale_dpi(if is_windows_11() { 8 } else { 4 }, dpi);
        let fallback_right_space = scale_dpi(cfg.taskbar.win11_right_margin_px, dpi);

        let left = if cfg.taskbar.position_on_left {
            let widgets_reserve = if is_windows_11() {
                scale_dpi(160, dpi)
            } else {
                scale_dpi(6, dpi)
            };
            if let Some(start_hwnd) = find_child_by_class(shell_tray, "Start") {
                let mut start_rect = RECT::default();
                // SAFETY: Reads Start button rect inside `Shell_TrayWnd`.
                if unsafe { GetWindowRect(start_hwnd, &mut start_rect) }.is_ok() {
                    let start_left_rel = start_rect.left - tray_rect.left;
                    if start_left_rel > desired_w + widgets_reserve + margin_gap {
                        widgets_reserve
                    } else if start_left_rel > desired_w + margin_gap * 2 {
                        margin_gap
                    } else {
                        compute_right_anchor(
                            shell_tray,
                            tray_rect,
                            taskbar_w,
                            desired_w,
                            margin_gap,
                            fallback_right_space,
                        )
                    }
                } else {
                    widgets_reserve
                }
            } else {
                widgets_reserve
            }
        } else {
            compute_right_anchor(
                shell_tray,
                tray_rect,
                taskbar_w,
                desired_w,
                margin_gap,
                fallback_right_space,
            )
        };

        let clamped_left = left.clamp(4, (taskbar_w - desired_w - 4).max(4));

        // SAFETY: Positions widget at top of Z-order inside `Shell_TrayWnd` without focus.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOP,
                clamped_left,
                top,
                desired_w,
                desired_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn compute_right_anchor(
        shell_tray: HWND,
        tray_rect: RECT,
        taskbar_w: i32,
        desired_w: i32,
        margin_gap: i32,
        fallback_right_space: i32,
    ) -> i32 {
        if let Some(notify_hwnd) = find_child_by_class(shell_tray, "TrayNotifyWnd") {
            let mut notify_rect = RECT::default();
            // SAFETY: Reads screen bounds of `TrayNotifyWnd`.
            if unsafe { GetWindowRect(notify_hwnd, &mut notify_rect) }.is_ok() {
                let notify_w = notify_rect.right - notify_rect.left;
                let notify_left_rel = notify_rect.left - tray_rect.left;
                if notify_w > 16 && notify_left_rel > 80 {
                    return notify_left_rel - desired_w - margin_gap;
                }
            }
        }
        taskbar_w - fallback_right_space - desired_w
    }

    /// Original TrafficMonitor Preset 2 (dark taskbar) & Preset 3 (light taskbar) color palettes.
    fn item_colors(
        item: DisplayItem,
        snap: &MonitorSnapshot,
        cfg: &AppConfig,
        use_light: bool,
        base_text: u32,
    ) -> (u32, u32) {
        let warn_red = if use_light { 0x001C_1CB9 } else { 0x0066_66FF };
        let high_temp = match item {
            DisplayItem::CpuTemp => snap.temperatures.cpu_c.is_some_and(|t| t >= 80.0),
            DisplayItem::GpuTemp => snap.temperatures.gpu_c.is_some_and(|t| t >= 80.0),
            DisplayItem::HddTemp => snap.temperatures.hdd_c.is_some_and(|t| t >= 60.0),
            DisplayItem::MainBoardTemp => snap.temperatures.mainboard_c.is_some_and(|t| t >= 75.0),
            _ => false,
        };
        if !cfg.taskbar.colorful_items {
            return (base_text, if high_temp { warn_red } else { base_text });
        }

        // Matches TrafficMonitor TaskbarDefaultStyle Preset 2 (dark) / Preset 3 (light):
        // colored label + crisp white/black value.
        let label_col = match item {
            DisplayItem::Upload => {
                if use_light {
                    0x0000_7CD5
                } else {
                    0x0045_CD77
                }
            }
            DisplayItem::Download => {
                if use_light {
                    0x0026_A700
                } else {
                    0x004D_F005
                }
            }
            DisplayItem::Cpu => {
                if use_light {
                    0x00D3_6E01
                } else {
                    0x00FD_C933
                }
            }
            DisplayItem::Memory => {
                if use_light {
                    0x00DB_05D7
                } else {
                    0x00FB_AC54
                }
            }
            DisplayItem::GpuUsage => {
                if use_light {
                    0x0011_7B93
                } else {
                    0x00DE_CBFF
                }
            }
            DisplayItem::HddUsage => {
                if use_light {
                    0x0042_0B9C
                } else {
                    0x00FF_BFA0
                }
            }
            DisplayItem::CpuTemp | DisplayItem::GpuTemp => {
                if use_light {
                    0x0002_8E50
                } else {
                    0x00CC_D9AE
                }
            }
            _ => base_text,
        };
        (label_col, if high_temp { warn_red } else { base_text })
    }

    fn item_usage_percent(item: DisplayItem, snap: &MonitorSnapshot) -> Option<f32> {
        match item {
            DisplayItem::Cpu => Some(snap.system.cpu_percent),
            DisplayItem::Memory => Some(snap.system.memory_percent),
            DisplayItem::GpuUsage => Some(snap.gpu_percent()),
            DisplayItem::HddUsage => Some(snap.hardware.disk_percent),
            DisplayItem::CpuTemp => snap
                .temperatures
                .cpu_c
                .map(|c| ((c - 25.0) / 75.0 * 100.0).clamp(0.0, 100.0)),
            DisplayItem::GpuTemp => snap
                .temperatures
                .gpu_c
                .map(|c| ((c - 25.0) / 75.0 * 100.0).clamp(0.0, 100.0)),
            DisplayItem::HddTemp => snap
                .temperatures
                .hdd_c
                .map(|c| ((c - 20.0) / 50.0 * 100.0).clamp(0.0, 100.0)),
            DisplayItem::MainBoardTemp => snap
                .temperatures
                .mainboard_c
                .map(|c| ((c - 20.0) / 65.0 * 100.0).clamp(0.0, 100.0)),
            _ => None,
        }
    }

    fn route_mouse_to_plugin(hwnd: HWND, ev_type: i32, lparam: LPARAM) -> bool {
        let x = (lparam.0 & 0xFFFF) as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
        let hit_id = PLUGIN_HIT_RECTS.with(|cell| {
            cell.try_borrow().ok().and_then(|list| {
                list.iter()
                    .find(|h| {
                        x >= h.rect.left
                            && x <= h.rect.right
                            && y >= h.rect.top
                            && y <= h.rect.bottom
                    })
                    .map(|h| h.item_id.clone())
            })
        });
        let Some(item_id) = hit_id else {
            return false;
        };
        with_controller(|ctrl| {
            ctrl.plugin_manager
                .find_item_by_id(&item_id)
                .is_some_and(|item| item.on_mouse_event(ev_type, x, y, hwnd.0, MF_TASKBAR_WND))
        })
        .unwrap_or(false)
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                // SAFETY: Validates paint region for layered window.
                unsafe {
                    let _ = BeginPaint(hwnd, &mut ps);
                    let _ = EndPaint(hwnd, &ps);
                }
                render_taskbar(hwnd);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let _ = route_mouse_to_plugin(hwnd, MT_LCLICKED, lparam);
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                if !route_mouse_to_plugin(hwnd, MT_RCLICKED, lparam) {
                    tray::show_context_menu(hwnd);
                }
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                if !route_mouse_to_plugin(hwnd, MT_DBCLICKED, lparam)
                    && let Some(action) = with_controller(|c| c.config.taskbar.double_click_action)
                {
                    execute_double_click_action(action);
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let ev = if delta > 0 {
                    MT_WHEEL_UP
                } else {
                    MT_WHEEL_DOWN
                };
                let _ = route_mouse_to_plugin(hwnd, ev, lparam);
                LRESULT(0)
            }
            _ => {
                // SAFETY: Default window procedure.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_taskbar_cell(
        surface: &mut LayeredSurface,
        font: windows::Win32::Graphics::Gdi::HFONT,
        item: DisplayItem,
        rect: RECT,
        dpi: i32,
        cfg: &AppConfig,
        snap: &MonitorSnapshot,
        use_light: bool,
        base_text: u32,
        bar_track: u32,
        bar_fill: u32,
    ) {
        let cell_w = rect.right - rect.left;
        let cell_h = rect.bottom - rect.top;
        if cell_w <= 4 || cell_h <= 4 {
            return;
        }

        let (label_col, value_col) = item_colors(item, snap, cfg, use_light, base_text);
        let label = taskbar_label(cfg, item);
        let value = format_item_value(item, snap, cfg);

        if cfg.taskbar.show_resource_graph
            && let Some(pct) = item_usage_percent(item, snap)
        {
            let bar_h = scale_dpi(2, dpi).max(2);
            surface.draw_bar(
                rect.left,
                rect.bottom - bar_h,
                cell_w,
                bar_h,
                pct,
                bar_track,
                70,
                if pct >= 85.0 { 0x0044_44FF } else { bar_fill },
                190,
            );
        }

        if cfg.taskbar.value_right_align {
            let lbl_w = scale_dpi(base_label_width_px(item), dpi).min(cell_w / 2);
            surface.draw_text_alpha(
                font,
                &label,
                RECT {
                    left: rect.left,
                    top: rect.top,
                    right: rect.left + lbl_w,
                    bottom: rect.bottom,
                },
                label_col,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            surface.draw_text_alpha(
                font,
                &value,
                RECT {
                    left: rect.left + lbl_w,
                    top: rect.top,
                    right: rect.right,
                    bottom: rect.bottom,
                },
                value_col,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
        } else {
            let line = format!("{label} {value}");
            surface.draw_text_alpha(
                font,
                &line,
                rect,
                value_col,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    fn render_taskbar(hwnd: HWND) {
        if hwnd.0.is_null() {
            return;
        }
        let mut rect = RECT::default();
        // SAFETY: Reads client rectangle of taskbar widget.
        let _ = unsafe { GetClientRect(hwnd, &mut rect) };
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width <= 0 || height <= 0 {
            return;
        }
        let dpi = get_window_dpi(hwnd);
        let mut hit_rects: Vec<PluginHitRect> = Vec::new();

        with_controller(|ctrl| {
            let cfg = &ctrl.config;
            let snap = &ctrl.monitor.latest;

            let Some(mut surface) = LayeredSurface::new(width, height) else {
                return;
            };

            let use_light = cfg.taskbar.auto_adapt_theme && is_system_light_theme();
            let dark_mode = !use_light;

            if cfg.taskbar.transparent_bg {
                // True seamless transparency matching original TrafficMonitor taskbar.PNG
                surface.clear_transparent(true);
            } else {
                surface.clear_transparent(false);
                let panel_bg = if use_light { 0x00EE_EEEE } else { 0x0020_2020 };
                let panel_border = if use_light { 0x00D8_D8D8 } else { 0x0034_3434 };
                surface.fill_rounded_gradient(
                    scale_dpi(6, dpi) as f32,
                    panel_bg,
                    panel_bg,
                    panel_border,
                    cfg.taskbar.opacity,
                );
            }

            let text_hex = if use_light {
                &cfg.taskbar.light_text_color
            } else {
                &cfg.taskbar.dark_text_color
            };
            let base_text =
                parse_hex_colorref(text_hex, if use_light { 0x0000_0000 } else { 0x00FF_FFFF });
            // Subtle status bar color matching original TaskbarDefaultStyle
            let bar_track = if use_light { 0x00A5_A5A5 } else { 0x005A_5A5A };
            let bar_fill = if use_light { 0x00D7_7800 } else { 0x00FF_C079 };

            ctrl.plugin_manager
                .notify_draw_colors(base_text, base_text, true);

            let font_px = scale_dpi(cfg.taskbar.font_size, dpi);
            let font = create_alpha_font(&cfg.taskbar.font_name, font_px, false);

            let pad_x = scale_dpi(6, dpi);
            let col_gap = scale_dpi(8, dpi);
            let mid_y = height / 2;
            let mut col_x = pad_x;

            let builtin_items = cfg.taskbar.active_builtin_items(cfg.general.swap_up_down);

            if cfg.taskbar.horizontal_arrange {
                for item in &builtin_items {
                    if col_x >= width - pad_x {
                        break;
                    }
                    let col_w =
                        scale_dpi(base_column_width_px(*item), dpi).min(width - pad_x - col_x);
                    draw_taskbar_cell(
                        &mut surface,
                        font,
                        *item,
                        RECT {
                            left: col_x,
                            top: 2,
                            right: col_x + col_w,
                            bottom: height - 2,
                        },
                        dpi,
                        cfg,
                        snap,
                        use_light,
                        base_text,
                        bar_track,
                        bar_fill,
                    );
                    col_x += col_w + col_gap;
                }
            } else {
                let mut idx = 0;
                while idx < builtin_items.len() && col_x < width - pad_x {
                    let first = builtin_items[idx];
                    let second = builtin_items.get(idx + 1).copied();
                    let base_w = base_column_width_px(first)
                        .max(second.map(base_column_width_px).unwrap_or(0));
                    let col_w = scale_dpi(base_w, dpi).min(width - pad_x - col_x);

                    draw_taskbar_cell(
                        &mut surface,
                        font,
                        first,
                        RECT {
                            left: col_x,
                            top: 1,
                            right: col_x + col_w,
                            bottom: mid_y,
                        },
                        dpi,
                        cfg,
                        snap,
                        use_light,
                        base_text,
                        bar_track,
                        bar_fill,
                    );

                    if let Some(sec) = second {
                        draw_taskbar_cell(
                            &mut surface,
                            font,
                            sec,
                            RECT {
                                left: col_x,
                                top: mid_y,
                                right: col_x + col_w,
                                bottom: height - 1,
                            },
                            dpi,
                            cfg,
                            snap,
                            use_light,
                            base_text,
                            bar_track,
                            bar_fill,
                        );
                    }

                    col_x += col_w + col_gap;
                    idx += 2;
                }
            }

            // Render loaded C++ plugin items (text & custom-draw)
            if cfg.taskbar.show_plugins && col_x < width - pad_x {
                let mut text_row = 0usize;
                let text_col_w = scale_dpi(86, dpi);
                let bar_h = scale_dpi(2, dpi).max(2);

                for p_item in &ctrl.plugin_manager.items {
                    if col_x >= width - pad_x {
                        break;
                    }
                    if p_item.is_custom_draw() || p_item.is_double_line_exclusive() {
                        if text_row == 1 {
                            col_x += text_col_w + col_gap;
                            text_row = 0;
                        }
                        let pw = p_item
                            .item_width(surface.dc().0, dpi)
                            .max(scale_dpi(60, dpi))
                            .min((width - pad_x - col_x).max(0));
                        if pw <= 0 {
                            break;
                        }
                        let item_rect = RECT {
                            left: col_x,
                            top: 2,
                            right: col_x + pw,
                            bottom: height - 2,
                        };
                        if p_item.is_custom_draw() {
                            let dc = surface.dc();
                            let mut drawer = GdiPluginDrawer::new(dc, font);
                            p_item.draw_custom(
                                dc.0,
                                Some(drawer.as_raw_ptr()),
                                item_rect.left,
                                item_rect.top,
                                pw,
                                height - 4,
                                dark_mode,
                            );
                            surface.fixup_plugin_region_alpha(item_rect);
                        } else {
                            let line = format!("{}: {}", p_item.label_text(), p_item.value_text());
                            surface.draw_text_alpha(
                                font,
                                &line,
                                item_rect,
                                base_text,
                                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                            );
                        }
                        hit_rects.push(PluginHitRect {
                            item_id: p_item.item_id.clone(),
                            rect: item_rect,
                        });
                        col_x += pw + col_gap;
                    } else {
                        let top = if text_row == 0 { 1 } else { mid_y };
                        let bottom = if text_row == 0 { mid_y } else { height - 1 };
                        let item_w = text_col_w.min((width - pad_x - col_x).max(0));
                        if item_w <= 4 {
                            break;
                        }
                        let item_rect = RECT {
                            left: col_x,
                            top,
                            right: col_x + item_w,
                            bottom,
                        };
                        if cfg.taskbar.show_resource_graph
                            && let Some(ratio) = p_item.resource_usage_graph_value()
                        {
                            surface.draw_bar(
                                col_x,
                                bottom - bar_h,
                                item_w,
                                bar_h,
                                ratio * 100.0,
                                bar_track,
                                70,
                                bar_fill,
                                190,
                            );
                        }
                        let line = format!("{}: {}", p_item.label_text(), p_item.value_text());
                        surface.draw_text_alpha(
                            font,
                            &line,
                            item_rect,
                            base_text,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        );
                        hit_rects.push(PluginHitRect {
                            item_id: p_item.item_id.clone(),
                            rect: item_rect,
                        });
                        if text_row == 0 {
                            text_row = 1;
                        } else {
                            text_row = 0;
                            col_x += text_col_w + col_gap;
                        }
                    }
                }
            }

            surface.commit_to_window(hwnd, 255);

            // SAFETY: Clean up GDI font created for this frame.
            unsafe {
                let _ = DeleteObject(font);
            }
        });

        PLUGIN_HIT_RECTS.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                *guard = hit_rects;
            }
        });
    }
}

#[cfg(windows)]
pub use win_taskbar::*;
