#[cfg(windows)]
mod win_taskbar {
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DeleteObject, EndPaint, InvalidateRect,
        PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, FindWindowExW,
        FindWindowW, GetClientRect, GetParent, GetWindowRect, HMENU, HWND_TOP, IDC_ARROW,
        LWA_COLORKEY, LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetParent, SetWindowPos, ShowWindow,
        WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_PAINT, WM_RBUTTONUP, WNDCLASSEXW, WS_CHILD,
        WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    };
    use windows::core::PCWSTR;

    use crate::config::AppConfig;
    use crate::error::{AppError, AppResult};
    use crate::monitor::format::{format_percent, format_speed};
    use crate::skin::parse_hex_colorref;
    use crate::ui::render::{DoubleBuffer, create_font, draw_text, fill_solid};
    use crate::ui::{CMD_SHOW_HISTORY, dispatch_command, tray, with_controller};
    use crate::win32::{is_system_light_theme, is_windows_11, to_wide};

    const CLASS_NAME: &str = "TrafficMonitorRSTaskbarWnd";
    // Transparent color key (magenta) so taskbar widget blends seamlessly on Win10 & Win11.
    const TRANSPARENT_KEY: u32 = 0x00FF_00FF;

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
                160,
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
        unsafe { FindWindowExW(shell_tray, HWND::default(), PCWSTR(class.as_ptr()), PCWSTR::null()) }
            .ok()
            .filter(|h| !h.0.is_null())
    }

    fn compute_desired_width(cfg: &AppConfig) -> i32 {
        let mut columns = 1; // Upload / Download
        if cfg.taskbar.show_cpu_memory {
            columns += 1;
        }
        if cfg.taskbar.show_gpu_disk {
            columns += 1;
        }
        if cfg.taskbar.horizontal_arrange {
            columns * 110
        } else {
            92 + (columns - 1) * 76
        }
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
        let desired_w = compute_desired_width(cfg).min((taskbar_w / 3).max(90));
        let desired_h = (taskbar_h - 4).max(28);
        let top = (taskbar_h - desired_h) / 2;

        // Place immediately to the left of `TrayNotifyWnd` on both Win10 and Win11.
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
            WM_RBUTTONUP => {
                tray::show_context_menu(hwnd);
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                dispatch_command(CMD_SHOW_HISTORY);
                LRESULT(0)
            }
            _ => {
                // SAFETY: Default window procedure.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    fn paint_taskbar(hwnd: HWND) {
        let state = with_controller(|c| (c.config.clone(), c.monitor.latest.clone()));
        let Some((cfg, snap)) = state else {
            return;
        };

        let mut ps = PAINTSTRUCT::default();
        // SAFETY: `BeginPaint` is paired with `EndPaint` below.
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rect = RECT::default();
        // SAFETY: Reads client rectangle of taskbar widget.
        let _ = unsafe { GetClientRect(hwnd, &mut rect) };
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;

        if let Some(buf) = DoubleBuffer::new(hdc, width, height) {
            let dc = buf.dc();
            fill_solid(dc, width, height, TRANSPARENT_KEY);

            let use_light = cfg.taskbar.auto_adapt_theme && is_system_light_theme();
            let text_hex = if use_light {
                &cfg.taskbar.light_text_color
            } else {
                &cfg.taskbar.dark_text_color
            };
            let text_color = parse_hex_colorref(text_hex, if use_light { 0x0011_1111 } else { 0x00F5_F5F5 });
            let font = create_font(&cfg.taskbar.font_name, cfg.taskbar.font_size, false);
            let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE;

            let up_text = format!(
                "↑ {}",
                format_speed(
                    snap.up_speed_bps,
                    cfg.general.speed_unit,
                    cfg.general.speed_short_mode
                )
            );
            let down_text = format!(
                "↓ {}",
                format_speed(
                    snap.down_speed_bps,
                    cfg.general.speed_unit,
                    cfg.general.speed_short_mode
                )
            );

            let (row0_net, row1_net) = if cfg.general.swap_up_down {
                (&down_text, &up_text)
            } else {
                (&up_text, &down_text)
            };

            let mid_y = height / 2;
            let mut col_x = 4;

            // Column 1: Upload & Download speed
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
                flags,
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
                flags,
            );
            col_x += net_col_w + 4;

            // Column 2: CPU & Memory
            if cfg.taskbar.show_cpu_memory && col_x < width {
                let sys_w = 72;
                let cpu_line = format!("CPU {}", format_percent(snap.system.cpu_percent));
                let mem_line = format!("MEM {}", format_percent(snap.system.memory_percent));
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
                    flags,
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
                    flags,
                );
                col_x += sys_w + 4;
            }

            // Column 3: GPU & Disk
            if cfg.taskbar.show_gpu_disk && col_x < width {
                let hw_w = 72;
                let gpu_line = format!("GPU {}", format_percent(snap.hardware.gpu_percent));
                let disk_line = format!("DSK {}", format_percent(snap.hardware.disk_percent));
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
                    flags,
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
                    flags,
                );
            }

            // SAFETY: Clean up GDI font created for this paint pass.
            unsafe {
                let _ = DeleteObject(font);
            }
        }

        // SAFETY: Pairs with `BeginPaint` above.
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    }
}

#[cfg(windows)]
pub use win_taskbar::*;
