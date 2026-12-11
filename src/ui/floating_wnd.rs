#[cfg(windows)]
mod win_floating {
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteObject, EndPaint,
        InvalidateRect, PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, GWL_EXSTYLE,
        GetWindowLongW, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, LWA_ALPHA,
        LoadCursorW, RegisterClassExW, SC_MOVE, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetLayeredWindowAttributes, SetTimer,
        SetWindowLongW, SetWindowPos, ShowWindow, WM_DESTROY, WM_ERASEBKGND, WM_EXITSIZEMOVE,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_PAINT, WM_RBUTTONUP, WM_SYSCOMMAND, WM_TIMER,
        WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::PCWSTR;

    use crate::config::AppConfig;
    use crate::error::{AppError, AppResult};
    use crate::monitor::format::{format_freq_mhz, format_percent, format_speed};
    use crate::skin::{SkinTheme, parse_hex_colorref};
    use crate::ui::render::{
        DoubleBuffer, create_font, draw_mini_bar, draw_rounded_panel, draw_skin_bitmap, draw_text,
    };
    use crate::ui::{
        CMD_SHOW_NET_INFO, CMD_TOGGLE_FLOATING, TIMER_REFRESH_ID, WM_TRAY_ICON, dispatch_command,
        on_refresh_tick, tray, with_controller, with_controller_mut,
    };
    use crate::win32::to_wide;

    const CLASS_NAME: &str = "TrafficMonitorRSFloatingWnd";
    const HTCAPTION_DRAG: usize = 0x0002;

    pub fn create(cfg: &AppConfig, skin: &SkinTheme) -> AppResult<HWND> {
        let class_wide = to_wide(CLASS_NAME);
        let title_wide = to_wide("TrafficMonitor-RS");

        // SAFETY: Registers window class once and creates the layered popup window.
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

            let mut ex_style = WS_EX_TOOLWINDOW | WS_EX_LAYERED;
            if cfg.floating.always_on_top {
                ex_style |= WS_EX_TOPMOST;
            }
            if cfg.floating.mouse_penetrate {
                ex_style |= WS_EX_TRANSPARENT;
            }

            let height = if cfg.floating.show_more_info {
                skin.extended_height
            } else {
                skin.height
            };

            let hwnd = CreateWindowExW(
                ex_style,
                PCWSTR(class_wide.as_ptr()),
                PCWSTR(title_wide.as_ptr()),
                WS_POPUP,
                cfg.floating.pos_x,
                cfg.floating.pos_y,
                skin.width,
                height,
                HWND::default(),
                windows::Win32::UI::WindowsAndMessaging::HMENU::default(),
                hinstance,
                None,
            )
            .map_err(|e| AppError::Win32(format!("CreateWindowExW(floating): {e}")))?;

            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), cfg.floating.opacity, LWA_ALPHA);
            let _ = SetTimer(hwnd, TIMER_REFRESH_ID, cfg.general.refresh_interval_ms, None);

            if cfg.floating.visible {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            Ok(hwnd)
        }
    }

    pub fn apply_config(hwnd: HWND, cfg: &AppConfig, skin: &SkinTheme) {
        if hwnd.0.is_null() {
            return;
        }
        let height = if cfg.floating.show_more_info {
            skin.extended_height
        } else {
            skin.height
        };
        // SAFETY: Updates style flags, opacity, z-order, size, and refresh interval on valid hwnd.
        unsafe {
            let mut ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            ex |= WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0;
            if cfg.floating.mouse_penetrate {
                ex |= WS_EX_TRANSPARENT.0;
            } else {
                ex &= !WS_EX_TRANSPARENT.0;
            }
            SetWindowLongW(hwnd, GWL_EXSTYLE, ex as i32);

            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), cfg.floating.opacity, LWA_ALPHA);
            let z_order = if cfg.floating.always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            let _ = SetWindowPos(
                hwnd,
                z_order,
                0,
                0,
                skin.width,
                height,
                SWP_NOMOVE | SWP_NOACTIVATE,
            );
            let _ = SetTimer(hwnd, TIMER_REFRESH_ID, cfg.general.refresh_interval_ms, None);
            let _ = ShowWindow(
                hwnd,
                if cfg.floating.visible {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_HIDE
                },
            );
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    pub fn invalidate(hwnd: HWND) {
        if hwnd.0.is_null() {
            return;
        }
        // SAFETY: Requests repaint of client area without background flicker.
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let taskbar_created = with_controller(|c| c.taskbar_created_msg).unwrap_or(0);
        if taskbar_created != 0 && msg == taskbar_created {
            if let Some(icon) = with_controller(|c| c.app_icon) {
                tray::add_tray_icon(hwnd, icon);
            }
            return LRESULT(0);
        }

        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_TIMER => {
                if wparam.0 == TIMER_REFRESH_ID {
                    on_refresh_tick();
                }
                LRESULT(0)
            }
            WM_PAINT => {
                paint_floating(hwnd);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let locked = with_controller(|c| c.config.floating.lock_position).unwrap_or(false);
                if !locked {
                    // SAFETY: Initiates standard Win32 window drag on client area click.
                    unsafe {
                        let _ = ReleaseCapture();
                        let _ = SendMessageW(
                            hwnd,
                            WM_SYSCOMMAND,
                            WPARAM(SC_MOVE as usize + HTCAPTION_DRAG),
                            LPARAM(0),
                        );
                    }
                }
                LRESULT(0)
            }
            WM_EXITSIZEMOVE => {
                let mut rect = RECT::default();
                // SAFETY: Reads updated screen coordinates after drag completes.
                if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
                    with_controller_mut(|ctrl| {
                        ctrl.config.floating.pos_x = rect.left;
                        ctrl.config.floating.pos_y = rect.top;
                        ctrl.save_config();
                    });
                }
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                dispatch_command(CMD_SHOW_NET_INFO);
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                tray::show_context_menu(hwnd);
                LRESULT(0)
            }
            WM_TRAY_ICON => {
                let event = (lparam.0 & 0xFFFF) as u32;
                if event == WM_RBUTTONUP {
                    tray::show_context_menu(hwnd);
                } else if event == WM_LBUTTONDBLCLK {
                    dispatch_command(CMD_TOGGLE_FLOATING);
                }
                LRESULT(0)
            }
            WM_DESTROY => LRESULT(0),
            _ => {
                // SAFETY: Default window procedure for unhandled messages.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    fn paint_floating(hwnd: HWND) {
        let state = with_controller(|c| {
            (
                c.config.clone(),
                c.skin.clone(),
                c.monitor.latest.clone(),
            )
        });
        let Some((cfg, skin, snap)) = state else {
            return;
        };

        let mut ps = PAINTSTRUCT::default();
        // SAFETY: `BeginPaint` is always paired with `EndPaint` below.
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rect = RECT::default();
        // SAFETY: Reads current client rect.
        let _ = unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rect)
        };
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;

        if let Some(buf) = DoubleBuffer::new(hdc, width, height) {
            let dc = buf.dc();
            let bg = parse_hex_colorref(&skin.background_color, 0x0029_231F);
            let border = parse_hex_colorref(&skin.border_color, 0x004A_403A);
            let up_col = parse_hex_colorref(&skin.up_color, 0x0087_E77E);
            let down_col = parse_hex_colorref(&skin.down_color, 0x00FF_C079);
            let cpu_col = parse_hex_colorref(&skin.cpu_color, 0x0057_A6FF);
            let mem_col = parse_hex_colorref(&skin.memory_color, 0x00FF_A8D2);
            let gpu_col = parse_hex_colorref(&skin.gpu_color, 0x0072_7BFF);
            let disk_col = parse_hex_colorref(&skin.disk_color, 0x00FF_D6A5);
            let track_col = border;

            if let Some(ref bmp) = skin.decoded_bg {
                draw_skin_bitmap(dc, bmp, width, height);
            } else {
                draw_rounded_panel(dc, width, height, skin.corner_radius, bg, border);
            }

            let font = create_font(&skin.font_name, skin.font_size, true);
            let small_font = create_font(&skin.font_name, (skin.font_size - 1).max(10), false);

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
            let (first_net, first_col, second_net, second_col) = if cfg.general.swap_up_down {
                (&down_text, down_col, &up_text, up_col)
            } else {
                (&up_text, up_col, &down_text, down_col)
            };

            let pad = 10;
            let half_w = width / 2;
            let left_flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE;
            let right_flags = DT_RIGHT | DT_VCENTER | DT_SINGLELINE;

            draw_text(
                dc,
                font,
                first_net,
                RECT {
                    left: pad,
                    top: 6,
                    right: half_w - 2,
                    bottom: 24,
                },
                first_col,
                left_flags,
            );
            draw_text(
                dc,
                font,
                second_net,
                RECT {
                    left: half_w + 2,
                    top: 6,
                    right: width - pad,
                    bottom: 24,
                },
                second_col,
                right_flags,
            );

            let cpu_text = format!("CPU {}", format_percent(snap.system.cpu_percent));
            let mem_text = format!("内存 {}", format_percent(snap.system.memory_percent));
            draw_text(
                dc,
                small_font,
                &cpu_text,
                RECT {
                    left: pad,
                    top: 25,
                    right: half_w - 2,
                    bottom: 42,
                },
                cpu_col,
                left_flags,
            );
            draw_text(
                dc,
                small_font,
                &mem_text,
                RECT {
                    left: half_w + 2,
                    top: 25,
                    right: width - pad,
                    bottom: 42,
                },
                mem_col,
                right_flags,
            );

            if cfg.floating.show_more_info && height >= 70 {
                let bar_w = half_w - pad - 4;
                draw_mini_bar(
                    dc,
                    pad,
                    44,
                    bar_w,
                    3,
                    snap.system.cpu_percent,
                    track_col,
                    cpu_col,
                );
                draw_mini_bar(
                    dc,
                    half_w + 4,
                    44,
                    bar_w,
                    3,
                    snap.system.memory_percent,
                    track_col,
                    mem_col,
                );

                let gpu_text = format!("GPU {}", format_percent(snap.hardware.gpu_percent));
                let disk_text = format!("磁盘 {}", format_percent(snap.hardware.disk_percent));
                draw_text(
                    dc,
                    small_font,
                    &gpu_text,
                    RECT {
                        left: pad,
                        top: 50,
                        right: half_w - 2,
                        bottom: 66,
                    },
                    gpu_col,
                    left_flags,
                );
                draw_text(
                    dc,
                    small_font,
                    &disk_text,
                    RECT {
                        left: half_w + 2,
                        top: 50,
                        right: width - pad,
                        bottom: 66,
                    },
                    disk_col,
                    right_flags,
                );

                let freq_text = format!(
                    "频率 {} | {}",
                    format_freq_mhz(snap.hardware.cpu_freq_mhz),
                    snap.active_adapter_name
                );
                let text_col = parse_hex_colorref(&skin.text_color, 0x00F3_EDE6);
                draw_text(
                    dc,
                    small_font,
                    &freq_text,
                    RECT {
                        left: pad,
                        top: 66,
                        right: width - pad,
                        bottom: height - 4,
                    },
                    text_col,
                    left_flags,
                );
            }

            // SAFETY: Destroy fonts created specifically for this paint pass.
            unsafe {
                let _ = DeleteObject(font);
                let _ = DeleteObject(small_font);
            }
        }

        // SAFETY: Pairs with `BeginPaint` above.
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    }

    #[allow(dead_code)]
    fn _keep_swp_const() {
        let _ = SWP_NOSIZE;
    }
}

#[cfg(windows)]
pub use win_floating::*;
