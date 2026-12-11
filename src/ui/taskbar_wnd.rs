#[cfg(windows)]
mod win_taskbar {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteObject, EndPaint,
        InvalidateRect, PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, FindWindowExW,
        FindWindowW, GetClientRect, GetParent, GetWindowRect, HMENU, HWND_TOP, IDC_ARROW,
        LWA_ALPHA, LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetParent, SetWindowPos, ShowWindow,
        WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
        WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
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
    use crate::ui::render::{
        DoubleBuffer, create_font, draw_mini_bar, draw_rounded_panel, draw_text,
    };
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

    /// Create the taskbar child window anchored inside `Shell_TrayWnd` next to `TrayNotifyWnd`.
    pub fn create(cfg: &AppConfig) -> AppResult<HWND> {
        let class_wide = to_wide(CLASS_NAME);
        let title_wide = to_wide("TrafficMonitor-RS-Taskbar");

        // SAFETY: Registers taskbar widget class and creates a layered child of `Shell_TrayWnd`.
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

            // Create as a top-level layered WS_POPUP first, then re-parent into `Shell_TrayWnd`.
            // Directly creating a cross-process WS_CHILD | WS_EX_LAYERED window fails without
            // Win8+ manifest or gets occluded under Win11 24H2 XAML DesktopWindowContentBridge.
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class_wide.as_ptr()),
                PCWSTR(title_wide.as_ptr()),
                WS_POPUP,
                0,
                0,
                280,
                40,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )
            .map_err(|e| AppError::Win32(format!("CreateWindowExW(taskbar): {e}")))?;

            let _ = SetParent(hwnd, taskbar_hwnd);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), cfg.taskbar.opacity, LWA_ALPHA);
            apply_config(hwnd, cfg);
            Ok(hwnd)
        }
    }

    pub fn apply_config(hwnd: HWND, cfg: &AppConfig) {
        if hwnd.0.is_null() {
            return;
        }
        if !cfg.taskbar.enabled {
            // SAFETY: Hide child window when taskbar integration is disabled.
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            return;
        }
        // SAFETY: Update taskbar overlay opacity and reposition inside `Shell_TrayWnd`.
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), cfg.taskbar.opacity, LWA_ALPHA);
        }
        reposition_in_taskbar(hwnd, cfg);
        // SAFETY: Show and repaint taskbar widget.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    /// Re-anchor if Explorer restarted or taskbar resized, then trigger repaint.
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

        // SAFETY: Request repaint.
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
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
            | DisplayItem::TodayTraffic => 86,
            DisplayItem::CpuFreq => 80,
            DisplayItem::Cpu
            | DisplayItem::Memory
            | DisplayItem::GpuUsage
            | DisplayItem::HddUsage => 68,
            DisplayItem::CpuTemp
            | DisplayItem::GpuTemp
            | DisplayItem::HddTemp
            | DisplayItem::MainBoardTemp => 66,
        }
    }

    fn taskbar_short_label(cfg: &AppConfig, item: DisplayItem) -> String {
        if let Some(custom) = cfg.general.custom_labels.get(item.xml_node_name())
            && !custom.is_empty()
        {
            return custom.clone();
        }
        match item {
            DisplayItem::Upload => "↑".to_owned(),
            DisplayItem::Download => "↓".to_owned(),
            DisplayItem::TotalSpeed => "↕".to_owned(),
            DisplayItem::TodayTraffic => "今日".to_owned(),
            DisplayItem::Cpu => "CPU".to_owned(),
            DisplayItem::Memory => "内存".to_owned(),
            DisplayItem::GpuUsage => "GPU".to_owned(),
            DisplayItem::HddUsage => "磁盘".to_owned(),
            DisplayItem::CpuFreq => "主频".to_owned(),
            DisplayItem::CpuTemp => "C温".to_owned(),
            DisplayItem::GpuTemp => "G温".to_owned(),
            DisplayItem::HddTemp => "盘温".to_owned(),
            DisplayItem::MainBoardTemp => "板温".to_owned(),
        }
    }

    fn compute_desired_width(hwnd: HWND, cfg: &AppConfig) -> i32 {
        let dpi = get_window_dpi(hwnd);
        let pad_x = scale_dpi(8, dpi);
        let col_gap = scale_dpi(6, dpi);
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
            // Left anchor (ideal for Win11 centered taskbar, leaves room for Widgets button).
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

        // SAFETY: Positions child window at top of Z-order inside `Shell_TrayWnd` without focus.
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
                // On Win11 23H2/24H2 `TrayNotifyWnd` can report empty or zero-left bounds.
                if notify_w > 16 && notify_left_rel > 80 {
                    return notify_left_rel - desired_w - margin_gap;
                }
            }
        }
        taskbar_w - fallback_right_space - desired_w
    }

    fn item_color(
        item: DisplayItem,
        snap: &MonitorSnapshot,
        cfg: &AppConfig,
        use_light: bool,
        base_text: u32,
    ) -> u32 {
        if !cfg.taskbar.colorful_items {
            return base_text;
        }
        let warn_red = if use_light { 0x001C_1CB9 } else { 0x006B_6BFF };
        match item {
            DisplayItem::Upload => {
                if use_light {
                    0x003D_8015
                } else {
                    0x0087_E77E
                }
            }
            DisplayItem::Download => {
                if use_light {
                    0x00A1_6903
                } else {
                    0x00FF_C079
                }
            }
            DisplayItem::TotalSpeed | DisplayItem::TodayTraffic => base_text,
            DisplayItem::Cpu => {
                if snap.system.cpu_percent >= 85.0 {
                    warn_red
                } else if use_light {
                    0x000C_41C2
                } else {
                    0x0057_A6FF
                }
            }
            DisplayItem::Memory => {
                if snap.system.memory_percent >= 85.0 {
                    warn_red
                } else if use_light {
                    0x00D9_286D
                } else {
                    0x00FF_A8D2
                }
            }
            DisplayItem::GpuUsage => {
                if snap.gpu_percent() >= 85.0 {
                    warn_red
                } else if use_light {
                    0x001C_1CB9
                } else {
                    0x0072_7BFF
                }
            }
            DisplayItem::HddUsage => {
                if snap.hardware.disk_percent >= 85.0 {
                    warn_red
                } else if use_light {
                    0x006E_760F
                } else {
                    0x00FF_D6A5
                }
            }
            DisplayItem::CpuFreq => base_text,
            DisplayItem::CpuTemp => {
                if snap.temperatures.cpu_c.is_some_and(|t| t >= 80.0) {
                    warn_red
                } else if use_light {
                    0x000B_53B4
                } else {
                    0x005C_C4FF
                }
            }
            DisplayItem::GpuTemp => {
                if snap.temperatures.gpu_c.is_some_and(|t| t >= 80.0) {
                    warn_red
                } else if use_light {
                    0x006E_4F0F
                } else {
                    0x009B_E5FF
                }
            }
            DisplayItem::HddTemp => {
                if snap.temperatures.hdd_c.is_some_and(|t| t >= 60.0) {
                    warn_red
                } else {
                    base_text
                }
            }
            DisplayItem::MainBoardTemp => {
                if snap.temperatures.mainboard_c.is_some_and(|t| t >= 75.0) {
                    warn_red
                } else {
                    base_text
                }
            }
        }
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
            cell.borrow()
                .iter()
                .find(|h| {
                    x >= h.rect.left && x <= h.rect.right && y >= h.rect.top && y <= h.rect.bottom
                })
                .map(|h| h.item_id.clone())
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
                paint_taskbar(hwnd);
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

    fn paint_taskbar(hwnd: HWND) {
        let mut ps = PAINTSTRUCT::default();
        // SAFETY: `BeginPaint` is paired with `EndPaint` below.
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rect = RECT::default();
        // SAFETY: Reads client rectangle of taskbar widget.
        let _ = unsafe { GetClientRect(hwnd, &mut rect) };
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let dpi = get_window_dpi(hwnd);

        let mut hit_rects: Vec<PluginHitRect> = Vec::new();

        with_controller(|ctrl| {
            let cfg = &ctrl.config;
            let snap = &ctrl.monitor.latest;

            if let Some(buf) = DoubleBuffer::new(hdc, width, height) {
                let dc = buf.dc();

                let use_light = cfg.taskbar.auto_adapt_theme && is_system_light_theme();
                let dark_mode = !use_light;
                let panel_bg = if use_light { 0x00EE_EEEE } else { 0x0020_2020 };
                let panel_border = if use_light { 0x00D8_D8D8 } else { 0x0034_3434 };
                draw_rounded_panel(dc, width, height, scale_dpi(6, dpi), panel_bg, panel_border);

                let text_hex = if use_light {
                    &cfg.taskbar.light_text_color
                } else {
                    &cfg.taskbar.dark_text_color
                };
                let text_color =
                    parse_hex_colorref(text_hex, if use_light { 0x0011_1111 } else { 0x00F5_F5F5 });
                let bar_track = if use_light { 0x00D4_D4D4 } else { 0x003D_3D3D };
                let bar_fill_default = if use_light { 0x00D7_7800 } else { 0x0079_C0FF };

                ctrl.plugin_manager
                    .notify_draw_colors(text_color, text_color, true);

                let font_px = scale_dpi(cfg.taskbar.font_size, dpi);
                let font = create_font(&cfg.taskbar.font_name, font_px, false);
                let align_flag = if cfg.taskbar.value_right_align {
                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE
                } else {
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE
                };

                let pad_x = scale_dpi(8, dpi);
                let col_gap = scale_dpi(6, dpi);
                let bar_h = scale_dpi(2, dpi).max(2);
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
                        let color = item_color(*item, snap, cfg, use_light, text_color);
                        let label = taskbar_short_label(cfg, *item);
                        let value = format_item_value(*item, snap, cfg);
                        let line = format!("{label} {value}");

                        if cfg.taskbar.show_resource_graph
                            && let Some(pct) = item_usage_percent(*item, snap)
                        {
                            draw_mini_bar(
                                dc,
                                col_x,
                                height - bar_h - 2,
                                col_w - 2,
                                bar_h,
                                pct,
                                bar_track,
                                color,
                            );
                        }
                        draw_text(
                            dc,
                            font,
                            &line,
                            RECT {
                                left: col_x,
                                top: 2,
                                right: col_x + col_w,
                                bottom: height - 2,
                            },
                            color,
                            align_flag,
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

                        // Top row
                        let c0 = item_color(first, snap, cfg, use_light, text_color);
                        let line0 = format!(
                            "{} {}",
                            taskbar_short_label(cfg, first),
                            format_item_value(first, snap, cfg)
                        );
                        if cfg.taskbar.show_resource_graph
                            && let Some(pct) = item_usage_percent(first, snap)
                        {
                            draw_mini_bar(
                                dc,
                                col_x,
                                mid_y - bar_h,
                                col_w - 2,
                                bar_h,
                                pct,
                                bar_track,
                                c0,
                            );
                        }
                        draw_text(
                            dc,
                            font,
                            &line0,
                            RECT {
                                left: col_x,
                                top: 1,
                                right: col_x + col_w,
                                bottom: mid_y,
                            },
                            c0,
                            align_flag,
                        );

                        // Bottom row
                        if let Some(sec) = second {
                            let c1 = item_color(sec, snap, cfg, use_light, text_color);
                            let line1 = format!(
                                "{} {}",
                                taskbar_short_label(cfg, sec),
                                format_item_value(sec, snap, cfg)
                            );
                            if cfg.taskbar.show_resource_graph
                                && let Some(pct) = item_usage_percent(sec, snap)
                            {
                                draw_mini_bar(
                                    dc,
                                    col_x,
                                    height - bar_h - 1,
                                    col_w - 2,
                                    bar_h,
                                    pct,
                                    bar_track,
                                    c1,
                                );
                            }
                            draw_text(
                                dc,
                                font,
                                &line1,
                                RECT {
                                    left: col_x,
                                    top: mid_y,
                                    right: col_x + col_w,
                                    bottom: height - 1,
                                },
                                c1,
                                align_flag,
                            );
                        }

                        col_x += col_w + col_gap;
                        idx += 2;
                    }
                }

                // Plugin items (standard text + v1-v8 custom draw)
                if cfg.taskbar.show_plugins && col_x < width - pad_x {
                    let mut text_row = 0usize;
                    let text_col_w = scale_dpi(84, dpi);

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
                                .item_width(dc.0, dpi)
                                .max(scale_dpi(60, dpi))
                                .min(width - pad_x - col_x);
                            let item_rect = RECT {
                                left: col_x,
                                top: 2,
                                right: col_x + pw,
                                bottom: height - 2,
                            };
                            if p_item.is_custom_draw() {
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
                            } else {
                                let line =
                                    format!("{} {}", p_item.label_text(), p_item.value_text());
                                draw_text(dc, font, &line, item_rect, text_color, align_flag);
                            }
                            hit_rects.push(PluginHitRect {
                                item_id: p_item.item_id.clone(),
                                rect: item_rect,
                            });
                            col_x += pw + col_gap;
                        } else {
                            let top = if text_row == 0 { 1 } else { mid_y };
                            let bottom = if text_row == 0 { mid_y } else { height - 1 };
                            let item_rect = RECT {
                                left: col_x,
                                top,
                                right: (col_x + text_col_w).min(width - pad_x),
                                bottom,
                            };
                            if cfg.taskbar.show_resource_graph
                                && let Some(ratio) = p_item.resource_usage_graph_value()
                            {
                                draw_mini_bar(
                                    dc,
                                    col_x,
                                    bottom - bar_h,
                                    text_col_w - 4,
                                    bar_h,
                                    ratio * 100.0,
                                    bar_track,
                                    bar_fill_default,
                                );
                            }
                            let line = format!("{} {}", p_item.label_text(), p_item.value_text());
                            draw_text(dc, font, &line, item_rect, text_color, align_flag);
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

                // SAFETY: Clean up GDI font created for this paint pass.
                unsafe {
                    let _ = DeleteObject(font);
                }
            }
        });

        PLUGIN_HIT_RECTS.with(|cell| {
            *cell.borrow_mut() = hit_rects;
        });

        // SAFETY: Pairs with `BeginPaint` above.
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    }
}

#[cfg(windows)]
pub use win_taskbar::*;
