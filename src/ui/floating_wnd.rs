#[cfg(windows)]
mod win_floating {
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteObject,
        EndPaint, GetMonitorInfoW, HFONT, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, GWL_EXSTYLE,
        GetWindowLongW, GetWindowRect, HMENU, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, LoadCursorW,
        RegisterClassExW, SC_MOVE, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SendMessageW, SetTimer, SetWindowLongW, SetWindowPos, ShowWindow, WM_DESTROY,
        WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_PAINT, WM_RBUTTONUP,
        WM_SYSCOMMAND, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::PCWSTR;

    use crate::config::{AppConfig, DisplayItem};
    use crate::error::{AppError, AppResult};
    use crate::monitor::MonitorSnapshot;
    use crate::monitor::format::{format_freq_mhz, format_item_value, format_temp};
    use crate::plugin::PluginManager;
    use crate::plugin::drawer::GdiPluginDrawer;
    use crate::skin::{SkinAlignment, SkinTheme, XmlSkinLayout, parse_hex_colorref};
    use crate::ui::render::{LayeredSurface, create_alpha_font};
    use crate::ui::{
        CMD_TOGGLE_FLOATING, TIMER_REFRESH_ID, WM_TRAY_ICON, dispatch_command,
        execute_double_click_action, on_refresh_tick, tray, with_controller, with_controller_mut,
    };
    use crate::win32::{get_window_dpi, to_wide};

    const CLASS_NAME: &str = "TrafficMonitorRSFloatingWnd";
    const HTCAPTION_DRAG: usize = 0x0002;
    const EDGE_SNAP_PX: i32 = 16;

    fn scale_dpi(px_at_96: i32, dpi: i32) -> i32 {
        ((px_at_96 * dpi.max(96)) + 48) / 96
    }

    pub fn create(cfg: &AppConfig, skin: &SkinTheme) -> AppResult<HWND> {
        let class_wide = to_wide(CLASS_NAME);
        let title_wide = to_wide("TrafficMonitor-RS");

        // SAFETY: Registers window class once and creates the per-pixel layered popup window.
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

            let (base_w, base_h) = skin.active_dimensions(cfg.floating.show_more_info);

            let hwnd = CreateWindowExW(
                ex_style,
                PCWSTR(class_wide.as_ptr()),
                PCWSTR(title_wide.as_ptr()),
                WS_POPUP,
                cfg.floating.pos_x,
                cfg.floating.pos_y,
                base_w,
                base_h,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )
            .map_err(|e| AppError::Win32(format!("CreateWindowExW(floating): {e}")))?;

            let dpi = get_window_dpi(hwnd);
            let w = scale_dpi(base_w, dpi);
            let h = scale_dpi(base_h, dpi);
            let z = if cfg.floating.always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            let _ = SetWindowPos(hwnd, z, 0, 0, w, h, SWP_NOMOVE | SWP_NOACTIVATE);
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
        let dpi = get_window_dpi(hwnd);
        let (base_w, base_h) = skin.active_dimensions(cfg.floating.show_more_info);
        let width = scale_dpi(base_w, dpi);
        let height = scale_dpi(base_h, dpi);
        // SAFETY: Updates style flags, z-order, size, and refresh interval on valid hwnd.
        unsafe {
            let mut ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            ex |= WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0;
            if cfg.floating.mouse_penetrate {
                ex |= WS_EX_TRANSPARENT.0;
            } else {
                ex &= !WS_EX_TRANSPARENT.0;
            }
            SetWindowLongW(hwnd, GWL_EXSTYLE, ex as i32);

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
        }
        if cfg.floating.visible {
            render_floating(hwnd);
        }
    }

    pub fn invalidate(hwnd: HWND) {
        if hwnd.0.is_null() {
            return;
        }
        render_floating(hwnd);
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
                let mut ps = PAINTSTRUCT::default();
                // SAFETY: Validates paint region for layered window.
                unsafe {
                    let _ = BeginPaint(hwnd, &mut ps);
                    let _ = EndPaint(hwnd, &ps);
                }
                render_floating(hwnd);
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

    fn render_floating(hwnd: HWND) {
        if hwnd.0.is_null() {
            return;
        }
        let dpi = get_window_dpi(hwnd);

        with_controller(|ctrl| {
            let cfg = &ctrl.config;
            let skin = &ctrl.skin;
            let snap = &ctrl.monitor.latest;

            let (base_w, base_h) = skin.active_dimensions(cfg.floating.show_more_info);
            let width = scale_dpi(base_w, dpi);
            let height = scale_dpi(base_h, dpi);

            let Some(mut surface) = LayeredSurface::new(width, height) else {
                return;
            };
            surface.clear_transparent(false);

            let bg_top = parse_hex_colorref(&skin.background_color, 0x00EB_FCF3);
            let bg_bot = parse_hex_colorref(&skin.background_bottom_color, bg_top);
            let border = parse_hex_colorref(&skin.border_color, 0x0066_C989);
            let text_col = parse_hex_colorref(&skin.text_color, 0x0020_5E1B);

            if let Some(bmp) = skin.active_background(cfg.floating.show_more_info) {
                surface.draw_skin_image(bmp, 255);
            } else {
                let rad = scale_dpi(skin.corner_radius, dpi) as f32;
                surface.fill_rounded_gradient(rad, bg_top, bg_bot, border, 255);
            }

            ctrl.plugin_manager
                .notify_draw_colors(text_col, text_col, false);

            let font_px = scale_dpi(skin.font_size, dpi);
            let small_px = scale_dpi((skin.font_size - 1).max(11), dpi);
            let font = create_alpha_font(&skin.font_name, font_px, false);
            let small_font = create_alpha_font(&skin.font_name, small_px, false);

            if let Some(ref xml) = skin.xml_layout {
                paint_xml_layout(
                    &mut surface,
                    font,
                    xml,
                    dpi,
                    cfg,
                    skin,
                    snap,
                    &ctrl.plugin_manager,
                );
            } else {
                paint_classic_layout(
                    &mut surface,
                    font,
                    small_font,
                    width,
                    height,
                    dpi,
                    cfg,
                    skin,
                    snap,
                    &ctrl.plugin_manager,
                );
            }

            surface.commit_to_window(hwnd, cfg.floating.opacity);

            // SAFETY: Destroy GDI fonts created for this frame.
            unsafe {
                let _ = DeleteObject(font);
                let _ = DeleteObject(small_font);
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_xml_layout(
        surface: &mut LayeredSurface,
        font: HFONT,
        xml: &XmlSkinLayout,
        dpi: i32,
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
        let default_color = parse_hex_colorref(&skin.text_color, 0x0020_5E1B);

        for (idx, (node_name, item_rect)) in layout.items.iter().enumerate() {
            if !item_rect.show || item_rect.width <= 0 {
                continue;
            }
            let color = if xml.specify_each_item_color {
                xml.item_colors.get(idx).copied().unwrap_or(default_color)
            } else {
                xml.item_colors.first().copied().unwrap_or(default_color)
            };
            let x = scale_dpi(item_rect.x, dpi);
            let y = scale_dpi(item_rect.y, dpi);
            let w = scale_dpi(item_rect.width, dpi);
            let h = scale_dpi(xml.text_height, dpi);
            let draw_rect = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };

            if let Some(plugin_id) = xml.plugin_map.get(node_name)
                && let Some(p_item) = plugins.find_item_by_id(plugin_id)
            {
                if p_item.is_custom_draw() {
                    let dc = surface.dc();
                    let mut drawer = GdiPluginDrawer::new(dc, font);
                    p_item.draw_custom(dc.0, Some(drawer.as_raw_ptr()), x, y, w, h, true);
                    surface.fixup_plugin_region_alpha(draw_rect);
                } else {
                    let text = if xml.no_label {
                        p_item.value_text()
                    } else {
                        format!("{}: {}", p_item.label_text(), p_item.value_text())
                    };
                    draw_aligned_text(surface, font, &text, draw_rect, color, item_rect.align);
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
                format!("{}: {val}", classic_floating_label(builtin))
            };
            draw_aligned_text(surface, font, &text, draw_rect, color, item_rect.align);
        }
    }

    fn classic_floating_label(item: DisplayItem) -> &'static str {
        match item {
            DisplayItem::Upload => "上传",
            DisplayItem::Download => "下载",
            DisplayItem::TotalSpeed => "总速",
            DisplayItem::TodayTraffic => "今日",
            DisplayItem::Cpu => "CPU",
            DisplayItem::Memory => "内存",
            DisplayItem::GpuUsage => "GPU",
            DisplayItem::HddUsage => "硬盘",
            DisplayItem::CpuFreq => "主频",
            DisplayItem::CpuTemp => "CPU温度",
            DisplayItem::GpuTemp => "GPU温度",
            DisplayItem::HddTemp => "硬盘温度",
            DisplayItem::MainBoardTemp => "主板温度",
        }
    }

    /// Classic TrafficMonitor floating layout matching original `main.png` aesthetics.
    #[allow(clippy::too_many_arguments)]
    fn paint_classic_layout(
        surface: &mut LayeredSurface,
        font: HFONT,
        small_font: HFONT,
        width: i32,
        height: i32,
        dpi: i32,
        cfg: &AppConfig,
        skin: &SkinTheme,
        snap: &MonitorSnapshot,
        plugins: &PluginManager,
    ) {
        let up_col = parse_hex_colorref(&skin.up_color, 0x0020_5E1B);
        let down_col = parse_hex_colorref(&skin.down_color, 0x0020_5E1B);
        let cpu_col = parse_hex_colorref(&skin.cpu_color, 0x0032_7D2E);
        let mem_col = parse_hex_colorref(&skin.memory_color, 0x0032_7D2E);
        let gpu_col = parse_hex_colorref(&skin.gpu_color, 0x001E_6933);
        let disk_col = parse_hex_colorref(&skin.disk_color, 0x001E_6933);
        let text_col = parse_hex_colorref(&skin.text_color, 0x0020_5E1B);

        let up_text = format!(
            "上传: {}",
            format_item_value(DisplayItem::Upload, snap, cfg)
        );
        let down_text = format!(
            "下载: {}",
            format_item_value(DisplayItem::Download, snap, cfg)
        );
        let (first_net, first_col, second_net, second_col) = if cfg.general.swap_up_down {
            (&down_text, down_col, &up_text, up_col)
        } else {
            (&up_text, up_col, &down_text, down_col)
        };

        let pad = scale_dpi(10, dpi);
        let half_w = width / 2;
        let row_h = scale_dpi(19, dpi);
        let left_flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE;

        if cfg.floating.show_more_info && height >= scale_dpi(72, dpi) {
            let y0 = scale_dpi(5, dpi);
            let y1 = y0 + row_h;
            let y2 = y1 + row_h;
            let y3 = y2 + row_h;

            surface.draw_text_alpha(
                font,
                first_net,
                RECT {
                    left: pad,
                    top: y0,
                    right: half_w - 2,
                    bottom: y0 + row_h,
                },
                first_col,
                left_flags,
            );
            surface.draw_text_alpha(
                font,
                second_net,
                RECT {
                    left: half_w + 2,
                    top: y0,
                    right: width - pad,
                    bottom: y0 + row_h,
                },
                second_col,
                left_flags,
            );

            let cpu_text = format!("CPU: {}", format_item_value(DisplayItem::Cpu, snap, cfg));
            let mem_text = format!(
                "内存: {}",
                format_item_value(DisplayItem::Memory, snap, cfg)
            );
            surface.draw_text_alpha(
                font,
                &cpu_text,
                RECT {
                    left: pad,
                    top: y1,
                    right: half_w - 2,
                    bottom: y1 + row_h,
                },
                cpu_col,
                left_flags,
            );
            surface.draw_text_alpha(
                font,
                &mem_text,
                RECT {
                    left: half_w + 2,
                    top: y1,
                    right: width - pad,
                    bottom: y1 + row_h,
                },
                mem_col,
                left_flags,
            );

            let gpu_text = format!(
                "GPU: {}  {}",
                format_item_value(DisplayItem::GpuUsage, snap, cfg),
                format_temp(snap.temperatures.gpu_c, cfg.general.temperature_unit)
            );
            let disk_text = format!(
                "硬盘: {}  {}",
                format_item_value(DisplayItem::HddUsage, snap, cfg),
                format_temp(snap.temperatures.cpu_c, cfg.general.temperature_unit)
            );
            surface.draw_text_alpha(
                small_font,
                &gpu_text,
                RECT {
                    left: pad,
                    top: y2,
                    right: half_w + 4,
                    bottom: y2 + row_h,
                },
                gpu_col,
                left_flags,
            );
            surface.draw_text_alpha(
                small_font,
                &disk_text,
                RECT {
                    left: half_w + 4,
                    top: y2,
                    right: width - pad,
                    bottom: y2 + row_h,
                },
                disk_col,
                left_flags,
            );

            let footer = if let Some(first_plugin) = plugins.items.first()
                && !first_plugin.is_custom_draw()
            {
                format!(
                    "{}: {} | 今日: {}",
                    first_plugin.label_text(),
                    first_plugin.value_text(),
                    format_item_value(DisplayItem::TodayTraffic, snap, cfg)
                )
            } else {
                format!(
                    "主频: {} | 今日: {}",
                    format_freq_mhz(snap.hardware.cpu_freq_mhz),
                    format_item_value(DisplayItem::TodayTraffic, snap, cfg)
                )
            };
            surface.draw_text_alpha(
                small_font,
                &footer,
                RECT {
                    left: pad,
                    top: y3,
                    right: width - pad,
                    bottom: height - scale_dpi(3, dpi),
                },
                text_col,
                left_flags,
            );
        } else {
            // Compact original 1-row or 2-row floating bar (`上传 / 下载` + `CPU / 内存`)
            let y0 = scale_dpi(3, dpi);
            let y1 = height / 2;
            surface.draw_text_alpha(
                font,
                first_net,
                RECT {
                    left: pad,
                    top: y0,
                    right: half_w - 2,
                    bottom: y1,
                },
                first_col,
                left_flags,
            );
            surface.draw_text_alpha(
                font,
                second_net,
                RECT {
                    left: half_w + 2,
                    top: y0,
                    right: width - pad,
                    bottom: y1,
                },
                second_col,
                left_flags,
            );
            let cpu_text = format!("CPU: {}", format_item_value(DisplayItem::Cpu, snap, cfg));
            let mem_text = format!(
                "内存: {}",
                format_item_value(DisplayItem::Memory, snap, cfg)
            );
            surface.draw_text_alpha(
                font,
                &cpu_text,
                RECT {
                    left: pad,
                    top: y1,
                    right: half_w - 2,
                    bottom: height - scale_dpi(3, dpi),
                },
                cpu_col,
                left_flags,
            );
            surface.draw_text_alpha(
                font,
                &mem_text,
                RECT {
                    left: half_w + 2,
                    top: y1,
                    right: width - pad,
                    bottom: height - scale_dpi(3, dpi),
                },
                mem_col,
                left_flags,
            );
        }
    }

    fn draw_aligned_text(
        surface: &mut LayeredSurface,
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
        surface.draw_text_alpha(font, text, rect, color, flags);
    }
}

#[cfg(windows)]
pub use win_floating::*;
