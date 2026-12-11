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
        LWA_COLORKEY, LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetParent, SetWindowPos, ShowWindow,
        WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
        WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    };
    use windows::core::PCWSTR;

    use crate::config::{AppConfig, DisplayItem};
    use crate::error::{AppError, AppResult};
    use crate::monitor::format::format_item_value;
    use crate::plugin::abi::{
        MF_TASKBAR_WND, MT_DBCLICKED, MT_LCLICKED, MT_RCLICKED, MT_WHEEL_DOWN, MT_WHEEL_UP,
    };
    use crate::plugin::drawer::GdiPluginDrawer;
    use crate::skin::parse_hex_colorref;
    use crate::ui::render::{DoubleBuffer, create_font, draw_mini_bar, draw_text, fill_solid};
    use crate::ui::{execute_double_click_action, tray, with_controller};
    use crate::win32::{get_window_dpi, is_system_light_theme, is_windows_11, to_wide};

    const CLASS_NAME: &str = "TrafficMonitorRSTaskbarWnd";
    const TRANSPARENT_KEY: u32 = 0x00FF_00FF;

    #[derive(Clone)]
    struct PluginHitRect {
        item_id: String,
        rect: RECT,
    }

    thread_local! {
        static PLUGIN_HIT_RECTS: RefCell<Vec<PluginHitRect>> = const { RefCell::new(Vec::new()) };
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

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW,
                PCWSTR(class_wide.as_ptr()),
                PCWSTR(title_wide.as_ptr()),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                180,
                40,
                taskbar_hwnd,
                HMENU::default(),
                hinstance,
                None,
            )
            .map_err(|e| AppError::Win32(format!("CreateWindowExW(taskbar): {e}")))?;

            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(TRANSPARENT_KEY), 0, LWA_COLORKEY);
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

    fn find_tray_notify_hwnd(shell_tray: HWND) -> Option<HWND> {
        let class = to_wide("TrayNotifyWnd");
        // SAFETY: Queries system tray notification area inside `Shell_TrayWnd`.
        unsafe {
            FindWindowExW(
                shell_tray,
                HWND::default(),
                PCWSTR(class.as_ptr()),
                PCWSTR::null(),
            )
        }
        .ok()
        .filter(|h| !h.0.is_null())
    }

    fn compute_desired_width(hwnd: HWND, cfg: &AppConfig) -> i32 {
        let mut width = 94; // Net up/down column
        if cfg.taskbar.show_cpu_memory {
            width += 76;
        }
        if cfg.taskbar.show_gpu_disk {
            width += 76;
        }
        if cfg.taskbar.show_temperatures {
            width += 76;
        }
        if cfg.taskbar.show_plugins {
            let dpi = get_window_dpi(hwnd);
            let plugin_w: i32 = with_controller(|ctrl| {
                let mut total = 0;
                let mut text_pair_count = 0;
                let mut max_text_col_w = 86i32;
                for item in &ctrl.plugin_manager.items {
                    if item.is_custom_draw() || item.is_double_line_exclusive() {
                        let w = item.item_width(std::ptr::null_mut(), dpi).max(60);
                        total += w + 6;
                    } else {
                        let sample_chars =
                            item.label_text().chars().count() + item.sample_text().chars().count();
                        let estimated_w = ((sample_chars as i32) * 7 + 16).clamp(80, 140);
                        max_text_col_w = max_text_col_w.max(estimated_w);
                        text_pair_count += 1;
                    }
                }
                let text_cols = (text_pair_count + 1) / 2;
                total + text_cols * max_text_col_w
            })
            .unwrap_or(0);
            width += plugin_w;
        }
        width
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

        let taskbar_w = tray_rect.right - tray_rect.left;
        let taskbar_h = (tray_rect.bottom - tray_rect.top).max(32);
        let desired_w = compute_desired_width(hwnd, cfg).min((taskbar_w / 2).max(96));
        let desired_h = (taskbar_h - 4).max(28);
        let top = (taskbar_h - desired_h) / 2;

        let mut left = (taskbar_w - desired_w - 180).max(8);
        if let Some(notify_hwnd) = find_tray_notify_hwnd(shell_tray) {
            let mut notify_rect = RECT::default();
            // SAFETY: Reads screen bounds of `TrayNotifyWnd`.
            if unsafe { GetWindowRect(notify_hwnd, &mut notify_rect) }.is_ok() {
                let notify_left_rel = notify_rect.left - tray_rect.left;
                let extra_gap = if is_windows_11() { 8 } else { 4 };
                left = (notify_left_rel - desired_w - extra_gap).max(8);
            }
        }

        // SAFETY: Positions child window inside `Shell_TrayWnd` without stealing focus.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOP,
                left,
                top,
                desired_w,
                desired_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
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
                fill_solid(dc, width, height, TRANSPARENT_KEY);

                let use_light = cfg.taskbar.auto_adapt_theme && is_system_light_theme();
                let dark_mode = !use_light;
                let text_hex = if use_light {
                    &cfg.taskbar.light_text_color
                } else {
                    &cfg.taskbar.dark_text_color
                };
                let text_color =
                    parse_hex_colorref(text_hex, if use_light { 0x0011_1111 } else { 0x00F5_F5F5 });
                let bar_track = if use_light { 0x00CC_CCCC } else { 0x0040_4040 };
                let bar_fill = if use_light { 0x00D7_7800 } else { 0x0079_C0FF };

                ctrl.plugin_manager
                    .notify_draw_colors(text_color, text_color, true);

                let font = create_font(&cfg.taskbar.font_name, cfg.taskbar.font_size, false);
                let align_flag = if cfg.taskbar.value_right_align {
                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE
                } else {
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE
                };

                let up_text = format!(
                    "{} {}",
                    cfg.label_for(DisplayItem::Upload),
                    format_item_value(DisplayItem::Upload, snap, cfg)
                );
                let down_text = format!(
                    "{} {}",
                    cfg.label_for(DisplayItem::Download),
                    format_item_value(DisplayItem::Download, snap, cfg)
                );
                let (row0_net, row1_net) = if cfg.general.swap_up_down {
                    (&down_text, &up_text)
                } else {
                    (&up_text, &down_text)
                };

                let mid_y = height / 2;
                let mut col_x = 4;

                // Column 1: Network speeds
                let net_col_w = 88;
                draw_text(
                    dc,
                    font,
                    row0_net,
                    RECT {
                        left: col_x,
                        top: 1,
                        right: (col_x + net_col_w).min(width),
                        bottom: mid_y,
                    },
                    text_color,
                    align_flag,
                );
                draw_text(
                    dc,
                    font,
                    row1_net,
                    RECT {
                        left: col_x,
                        top: mid_y,
                        right: (col_x + net_col_w).min(width),
                        bottom: height - 1,
                    },
                    text_color,
                    align_flag,
                );
                col_x += net_col_w + 4;

                // Column 2: CPU & Memory
                if cfg.taskbar.show_cpu_memory && col_x < width {
                    let sys_w = 72;
                    let cpu_line =
                        format!("CPU {}", format_item_value(DisplayItem::Cpu, snap, cfg));
                    let mem_line =
                        format!("MEM {}", format_item_value(DisplayItem::Memory, snap, cfg));
                    if cfg.taskbar.show_resource_graph {
                        draw_mini_bar(
                            dc,
                            col_x,
                            mid_y - 2,
                            sys_w - 4,
                            2,
                            snap.system.cpu_percent,
                            bar_track,
                            bar_fill,
                        );
                        draw_mini_bar(
                            dc,
                            col_x,
                            height - 2,
                            sys_w - 4,
                            2,
                            snap.system.memory_percent,
                            bar_track,
                            bar_fill,
                        );
                    }
                    draw_text(
                        dc,
                        font,
                        &cpu_line,
                        RECT {
                            left: col_x,
                            top: 1,
                            right: (col_x + sys_w).min(width),
                            bottom: mid_y,
                        },
                        text_color,
                        align_flag,
                    );
                    draw_text(
                        dc,
                        font,
                        &mem_line,
                        RECT {
                            left: col_x,
                            top: mid_y,
                            right: (col_x + sys_w).min(width),
                            bottom: height - 1,
                        },
                        text_color,
                        align_flag,
                    );
                    col_x += sys_w + 4;
                }

                // Column 3: GPU & Disk
                if cfg.taskbar.show_gpu_disk && col_x < width {
                    let hw_w = 72;
                    let gpu_line = format!(
                        "GPU {}",
                        format_item_value(DisplayItem::GpuUsage, snap, cfg)
                    );
                    let disk_line = format!(
                        "DSK {}",
                        format_item_value(DisplayItem::HddUsage, snap, cfg)
                    );
                    draw_text(
                        dc,
                        font,
                        &gpu_line,
                        RECT {
                            left: col_x,
                            top: 1,
                            right: (col_x + hw_w).min(width),
                            bottom: mid_y,
                        },
                        text_color,
                        align_flag,
                    );
                    draw_text(
                        dc,
                        font,
                        &disk_line,
                        RECT {
                            left: col_x,
                            top: mid_y,
                            right: (col_x + hw_w).min(width),
                            bottom: height - 1,
                        },
                        text_color,
                        align_flag,
                    );
                    col_x += hw_w + 4;
                }

                // Column 4: CPU & GPU Temperatures
                if cfg.taskbar.show_temperatures && col_x < width {
                    let temp_w = 72;
                    let ct = format!("C {}", format_item_value(DisplayItem::CpuTemp, snap, cfg));
                    let gt = format!("G {}", format_item_value(DisplayItem::GpuTemp, snap, cfg));
                    draw_text(
                        dc,
                        font,
                        &ct,
                        RECT {
                            left: col_x,
                            top: 1,
                            right: (col_x + temp_w).min(width),
                            bottom: mid_y,
                        },
                        text_color,
                        align_flag,
                    );
                    draw_text(
                        dc,
                        font,
                        &gt,
                        RECT {
                            left: col_x,
                            top: mid_y,
                            right: (col_x + temp_w).min(width),
                            bottom: height - 1,
                        },
                        text_color,
                        align_flag,
                    );
                    col_x += temp_w + 4;
                }

                // Plugin items (supports both standard text items and v1-v8 custom-draw plugins)
                if cfg.taskbar.show_plugins && col_x < width {
                    let mut text_row = 0usize;
                    let text_col_w = 82;

                    for p_item in &ctrl.plugin_manager.items {
                        if col_x >= width {
                            break;
                        }
                        if p_item.is_custom_draw() || p_item.is_double_line_exclusive() {
                            if text_row == 1 {
                                col_x += text_col_w + 4;
                                text_row = 0;
                            }
                            let pw = p_item.item_width(dc.0, dpi).max(60).min(width - col_x);
                            let item_rect = RECT {
                                left: col_x,
                                top: 1,
                                right: col_x + pw,
                                bottom: height - 1,
                            };
                            if p_item.is_custom_draw() {
                                let mut drawer = GdiPluginDrawer::new(dc, font);
                                p_item.draw_custom(
                                    dc.0,
                                    Some(drawer.as_raw_ptr()),
                                    item_rect.left,
                                    item_rect.top,
                                    pw,
                                    height - 2,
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
                            col_x += pw + 6;
                        } else {
                            let top = if text_row == 0 { 1 } else { mid_y };
                            let bottom = if text_row == 0 { mid_y } else { height - 1 };
                            let item_rect = RECT {
                                left: col_x,
                                top,
                                right: (col_x + text_col_w).min(width),
                                bottom,
                            };
                            if cfg.taskbar.show_resource_graph
                                && let Some(ratio) = p_item.resource_usage_graph_value()
                            {
                                draw_mini_bar(
                                    dc,
                                    col_x,
                                    bottom - 2,
                                    text_col_w - 4,
                                    2,
                                    ratio * 100.0,
                                    bar_track,
                                    bar_fill,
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
                                col_x += text_col_w + 4;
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
