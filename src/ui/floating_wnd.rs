#[cfg(windows)]
mod win_floating {
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteObject,
        EndPaint, GetMonitorInfoW, HDC, HFONT, InvalidateRect, MONITOR_DEFAULTTONEAREST,
        MONITORINFO, MonitorFromWindow, PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, GWL_EXSTYLE,
        GetClientRect, GetWindowLongW, GetWindowRect, HMENU, HWND_NOTOPMOST, HWND_TOPMOST,
        IDC_ARROW, LWA_ALPHA, LoadCursorW, RegisterClassExW, SC_MOVE, SW_HIDE, SW_SHOWNOACTIVATE,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetLayeredWindowAttributes, SetTimer,
        SetWindowLongW, SetWindowPos, ShowWindow, WM_DESTROY, WM_ERASEBKGND, WM_EXITSIZEMOVE,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_PAINT, WM_RBUTTONUP, WM_SYSCOMMAND, WM_TIMER,
        WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::PCWSTR;

    use crate::config::{AppConfig, DisplayItem};
    use crate::error::{AppError, AppResult};
    use crate::monitor::MonitorSnapshot;
    use crate::monitor::format::{format_freq_mhz, format_item_value, format_temp};
    use crate::plugin::PluginManager;
    use crate::plugin::drawer::GdiPluginDrawer;
    use crate::skin::{SkinAlignment, SkinTheme, XmlSkinLayout, parse_hex_colorref};
    use crate::ui::render::{
        DoubleBuffer, create_font, draw_mini_bar, draw_rounded_panel, draw_skin_bitmap, draw_text,
    };
    use crate::ui::{
        CMD_TOGGLE_FLOATING, TIMER_REFRESH_ID, WM_TRAY_ICON, dispatch_command,
        execute_double_click_action, on_refresh_tick, tray, with_controller, with_controller_mut,
    };
    use crate::win32::to_wide;

    const CLASS_NAME: &str = "TrafficMonitorRSFloatingWnd";
    const HTCAPTION_DRAG: usize = 0x0002;
    const EDGE_SNAP_PX: i32 = 16;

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

            let (width, height) = skin.active_dimensions(cfg.floating.show_more_info);

            let hwnd = CreateWindowExW(
                ex_style,
                PCWSTR(class_wide.as_ptr()),
                PCWSTR(title_wide.as_ptr()),
                WS_POPUP,
                cfg.floating.pos_x,
                cfg.floating.pos_y,
                width,
                height,
                HWND::default(),
                HMENU::default(),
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

    pub fn set_visible(hwnd: HWND, visible: bool) {
        if hwnd.0.is_null() {
            return;
        }
        // SAFETY: Shows or hides floating window without stealing focus.
        unsafe {
            let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    pub fn apply_config(hwnd: HWND, cfg: &AppConfig, skin: &SkinTheme) {
        if hwnd.0.is_null() {
            return;
        }
        let (width, height) = skin.active_dimensions(cfg.floating.show_more_info);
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
                width,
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

    fn snap_window_to_edges(hwnd: HWND) -> Option<(i32, i32)> {
        let mut rect = RECT::default();
        // SAFETY: Reads current window rect and nearest monitor work area for edge snapping.
        unsafe {
            GetWindowRect(hwnd, &mut rect).ok()?;
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
                return Some((rect.left, rect.top));
            }
            let work = mi.rcWork;
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            let mut x = rect.left;
            let mut y = rect.top;

            if (x - work.left).abs() <= EDGE_SNAP_PX {
                x = work.left;
            } else if (work.right - (x + w)).abs() <= EDGE_SNAP_PX {
                x = work.right - w;
            }
            if (y - work.top).abs() <= EDGE_SNAP_PX {
                y = work.top;
            } else if (work.bottom - (y + h)).abs() <= EDGE_SNAP_PX {
                y = work.bottom - h;
            }

            if x != rect.left || y != rect.top {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            Some((x, y))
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
                let snap_enabled =
                    with_controller(|c| c.config.floating.snap_to_screen_edge).unwrap_or(true);
                let pos = if snap_enabled {
                    snap_window_to_edges(hwnd)
                } else {
                    let mut rect = RECT::default();
                    // SAFETY: Reads updated screen coordinates after drag completes.
                    unsafe { GetWindowRect(hwnd, &mut rect) }
                        .ok()
                        .map(|_| (rect.left, rect.top))
                };
                if let Some((x, y)) = pos {
                    with_controller_mut(|ctrl| {
                        ctrl.config.floating.pos_x = x;
                        ctrl.config.floating.pos_y = y;
                        ctrl.save_config();
                    });
                }
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                if let Some(action) = with_controller(|c| c.config.floating.double_click_action) {
                    execute_double_click_action(action);
                }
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
        let mut ps = PAINTSTRUCT::default();
        // SAFETY: `BeginPaint` is paired with `EndPaint` below.
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rect = RECT::default();
        // SAFETY: Reads current client rect.
        let _ = unsafe { GetClientRect(hwnd, &mut rect) };
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;

        with_controller(|ctrl| {
            let cfg = &ctrl.config;
            let skin = &ctrl.skin;
            let snap = &ctrl.monitor.latest;

            if let Some(buf) = DoubleBuffer::new(hdc, width, height) {
                let dc = buf.dc();
                let bg = parse_hex_colorref(&skin.background_color, 0x0029_231F);
                let border = parse_hex_colorref(&skin.border_color, 0x004A_403A);
                let text_col = parse_hex_colorref(&skin.text_color, 0x00F3_EDE6);

                if let Some(bmp) = skin.active_background(cfg.floating.show_more_info) {
                    draw_skin_bitmap(dc, bmp, width, height);
                } else {
                    draw_rounded_panel(dc, width, height, skin.corner_radius, bg, border);
                }

                ctrl.plugin_manager
                    .notify_draw_colors(text_col, text_col, false);

                let font = create_font(&skin.font_name, skin.font_size, true);
                let small_font = create_font(&skin.font_name, (skin.font_size - 1).max(10), false);

                if let Some(ref xml) = skin.xml_layout {
                    paint_xml_layout(dc, font, xml, cfg, skin, snap, &ctrl.plugin_manager);
                } else {
                    paint_builtin_layout(
                        dc,
                        font,
                        small_font,
                        width,
                        height,
                        cfg,
                        skin,
                        snap,
                        &ctrl.plugin_manager,
                    );
                }

                // SAFETY: Destroy fonts created specifically for this paint pass.
                unsafe {
                    let _ = DeleteObject(font);
                    let _ = DeleteObject(small_font);
                }
            }
        });

        // SAFETY: Pairs with `BeginPaint` above.
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    }

    fn paint_xml_layout(
        dc: HDC,
        font: HFONT,
        xml: &XmlSkinLayout,
        cfg: &AppConfig,
        skin: &SkinTheme,
        snap: &MonitorSnapshot,
        plugins: &PluginManager,
    ) {
        let layout = if cfg.floating.show_more_info && !xml.layout_l.items.is_empty() {
            &xml.layout_l
        } else {
            &xml.layout_s
        };
        let default_color = parse_hex_colorref(&skin.text_color, 0x00FF_FFFF);

        for (idx, (node_name, item_rect)) in layout.items.iter().enumerate() {
            if !item_rect.show || item_rect.width <= 0 {
                continue;
            }
            let color = if xml.specify_each_item_color {
                xml.item_colors.get(idx).copied().unwrap_or(default_color)
            } else {
                xml.item_colors.first().copied().unwrap_or(default_color)
            };
            let draw_rect = RECT {
                left: item_rect.x,
                top: item_rect.y,
                right: item_rect.x + item_rect.width,
                bottom: item_rect.y + xml.text_height,
            };

            if let Some(plugin_id) = xml.plugin_map.get(node_name)
                && let Some(p_item) = plugins.find_item_by_id(plugin_id)
            {
                if p_item.is_custom_draw() {
                    let mut drawer = GdiPluginDrawer::new(dc, font);
                    p_item.draw_custom(
                        dc.0,
                        Some(drawer.as_raw_ptr()),
                        item_rect.x,
                        item_rect.y,
                        item_rect.width,
                        xml.text_height,
                        true,
                    );
                } else {
                    let text = if xml.no_label {
                        p_item.value_text()
                    } else {
                        format!("{} {}", p_item.label_text(), p_item.value_text())
                    };
                    draw_aligned_text(dc, font, &text, draw_rect, color, item_rect.align);
                }
                continue;
            }

            let Some(builtin) = DisplayItem::ALL
                .iter()
                .copied()
                .find(|d| d.xml_node_name() == node_name)
            else {
                continue;
            };
            let val = format_item_value(builtin, snap, cfg);
            let text = if xml.no_label {
                val
            } else {
                format!("{} {val}", cfg.label_for(builtin))
            };
            draw_aligned_text(dc, font, &text, draw_rect, color, item_rect.align);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_builtin_layout(
        dc: HDC,
        font: HFONT,
        small_font: HFONT,
        width: i32,
        height: i32,
        cfg: &AppConfig,
        skin: &SkinTheme,
        snap: &MonitorSnapshot,
        plugins: &PluginManager,
    ) {
        let border = parse_hex_colorref(&skin.border_color, 0x004A_403A);
        let up_col = parse_hex_colorref(&skin.up_color, 0x0087_E77E);
        let down_col = parse_hex_colorref(&skin.down_color, 0x00FF_C079);
        let cpu_col = parse_hex_colorref(&skin.cpu_color, 0x0057_A6FF);
        let mem_col = parse_hex_colorref(&skin.memory_color, 0x00FF_A8D2);
        let gpu_col = parse_hex_colorref(&skin.gpu_color, 0x0072_7BFF);
        let disk_col = parse_hex_colorref(&skin.disk_color, 0x00FF_D6A5);
        let text_col = parse_hex_colorref(&skin.text_color, 0x00F3_EDE6);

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

        let cpu_text = format!(
            "{} {}",
            cfg.label_for(DisplayItem::Cpu),
            format_item_value(DisplayItem::Cpu, snap, cfg)
        );
        let mem_text = format!(
            "{} {}",
            cfg.label_for(DisplayItem::Memory),
            format_item_value(DisplayItem::Memory, snap, cfg)
        );
        draw_text(
            dc,
            small_font,
            &cpu_text,
            RECT {
                left: pad,
                top: 26,
                right: half_w - 2,
                bottom: 43,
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
                top: 26,
                right: width - pad,
                bottom: 43,
            },
            mem_col,
            right_flags,
        );

        if cfg.floating.show_more_info && height >= 80 {
            let bar_w = half_w - pad - 4;
            draw_mini_bar(
                dc,
                pad,
                45,
                bar_w,
                3,
                snap.system.cpu_percent,
                border,
                cpu_col,
            );
            draw_mini_bar(
                dc,
                half_w + 4,
                45,
                bar_w,
                3,
                snap.system.memory_percent,
                border,
                mem_col,
            );

            let gpu_text = format!(
                "GPU {} {}",
                format_item_value(DisplayItem::GpuUsage, snap, cfg),
                format_temp(snap.temperatures.gpu_c, cfg.general.temperature_unit)
            );
            let disk_text = format!(
                "磁盘 {} {}",
                format_item_value(DisplayItem::HddUsage, snap, cfg),
                format_temp(snap.temperatures.cpu_c, cfg.general.temperature_unit)
            );
            draw_text(
                dc,
                small_font,
                &gpu_text,
                RECT {
                    left: pad,
                    top: 52,
                    right: half_w + 4,
                    bottom: 68,
                },
                gpu_col,
                left_flags,
            );
            draw_text(
                dc,
                small_font,
                &disk_text,
                RECT {
                    left: half_w + 6,
                    top: 52,
                    right: width - pad,
                    bottom: 68,
                },
                disk_col,
                right_flags,
            );

            let footer = if let Some(first_plugin) = plugins.items.first()
                && !first_plugin.is_custom_draw()
            {
                format!(
                    "{} {} | 今日 {}",
                    first_plugin.label_text(),
                    first_plugin.value_text(),
                    format_item_value(DisplayItem::TodayTraffic, snap, cfg)
                )
            } else {
                format!(
                    "频率 {} | 今日 {}",
                    format_freq_mhz(snap.hardware.cpu_freq_mhz),
                    format_item_value(DisplayItem::TodayTraffic, snap, cfg)
                )
            };
            draw_text(
                dc,
                small_font,
                &footer,
                RECT {
                    left: pad,
                    top: 72,
                    right: width - pad,
                    bottom: height - 4,
                },
                text_col,
                left_flags,
            );
        }
    }

    fn draw_aligned_text(
        dc: HDC,
        font: HFONT,
        text: &str,
        rect: RECT,
        color: u32,
        align: SkinAlignment,
    ) {
        let flags = match align {
            SkinAlignment::Right => DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            SkinAlignment::Center => DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            SkinAlignment::Left | SkinAlignment::Side => DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        };
        draw_text(dc, font, text, rect, color, flags);
    }
}

#[cfg(windows)]
pub use win_floating::*;
