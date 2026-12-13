//! Direct port of upstream `TrafficMonitorDlg.cpp` + `SkinFile::DrawInfo` floating desktop window.

#[cfg(windows)]
mod win {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, HBRUSH, HFONT, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
        SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    };
    use windows::Win32::UI::Controls::{
        TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_SETMAXTIPWIDTH,
        TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
        GWL_EXSTYLE, GetWindowLongW, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
        LoadCursorW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SendMessageW, SetWindowLongW, SetWindowPos, ShowWindow, WM_APP, WM_COMMAND,
        WM_DESTROY, WM_EXITSIZEMOVE, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL,
        WM_NCLBUTTONDOWN, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::PCWSTR;

    use crate::config::{AppConfig, DisplayItem, colorref};
    use crate::i18n::load_text;
    use crate::monitor::MonitorSnapshot;
    use crate::monitor::format::{format_bytes, format_item_value_for};
    use crate::plugin::PluginManager;
    use crate::plugin::abi::{MT_DBCLICKED, MT_LCLICKED, MT_RCLICKED, MT_WHEEL_DOWN, MT_WHEEL_UP};
    use crate::plugin::drawer::GdiPluginDrawer;

    const MF_MAIN_WND: i32 = 0;
    use crate::skin::SkinFile;
    use crate::ui::render::{LayeredSurface, create_font_from_info, delete_font};
    use crate::win32::{current_module, get_window_dpi, scale_dpi, to_wide};

    const FLOATING_CLASS: &str = "TrafficMonitorRsFloatingWnd";
    const HTCAPTION: usize = 2;

    pub const WM_FLOATING_RCLICK: u32 = WM_APP + 201;
    pub const WM_FLOATING_DBLCLK: u32 = WM_APP + 202;
    pub const WM_FLOATING_MOVED: u32 = WM_APP + 203;
    pub const WM_FLOATING_PLUGIN_CLICK: u32 = WM_APP + 204;

    #[derive(Clone)]
    struct FloatingBridge {
        owner_hwnd: HWND,
        lock_position: bool,
        allow_out_of_border: bool,
        plugin_rects: Vec<(String, RECT)>,
        last_clicked_plugin: Option<String>,
        last_mouse_event: Option<(String, i32, i32, i32)>,
    }

    thread_local! {
        static BRIDGE: RefCell<FloatingBridge> = RefCell::new(FloatingBridge {
            owner_hwnd: HWND::default(),
            lock_position: false,
            allow_out_of_border: false,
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

    pub struct FloatingWindow {
        hwnd: HWND,
        tooltip_hwnd: HWND,
        font: HFONT,
        cached_font_key: String,
        surface: Option<LayeredSurface>,
        last_width: i32,
        last_height: i32,
        hidden_by_fullscreen: bool,
    }

    impl FloatingWindow {
        pub fn create(owner_hwnd: HWND, cfg: &AppConfig, skin: &SkinFile) -> Option<Self> {
            let hinst = current_module();
            let class_w = to_wide(FLOATING_CLASS);
            // SAFETY: Loading standard arrow cursor.
            let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(floating_wnd_proc),
                hInstance: hinst.into(),
                hCursor: cursor,
                hbrBackground: HBRUSH::default(),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            // SAFETY: Registering window class (harmless if already registered).
            unsafe {
                let _ = RegisterClassW(&wc);
            }

            let mut ex_style = WS_EX_LAYERED | WS_EX_TOOLWINDOW;
            if cfg.floating.always_on_top {
                ex_style |= WS_EX_TOPMOST;
            }
            if cfg.floating.mouse_penetrate {
                ex_style |= WS_EX_TRANSPARENT;
            }

            let (w, h) = skin.scaled_window_size(cfg.floating.show_more_info, 96);
            let title_w = to_wide("TrafficMonitor");
            // SAFETY: Creating layered popup window.
            let hwnd = unsafe {
                CreateWindowExW(
                    ex_style,
                    PCWSTR(class_w.as_ptr()),
                    PCWSTR(title_w.as_ptr()),
                    WS_POPUP,
                    cfg.floating.pos_x,
                    cfg.floating.pos_y,
                    w,
                    h,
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
                    g.lock_position = cfg.floating.lock_position;
                    g.allow_out_of_border = cfg.floating.allow_out_of_border;
                }
            });

            let mut win = Self {
                hwnd,
                tooltip_hwnd,
                font: HFONT::default(),
                cached_font_key: String::new(),
                surface: None,
                last_width: 0,
                last_height: 0,
                hidden_by_fullscreen: false,
            };
            win.apply_style(cfg, skin);
            Some(win)
        }

        pub fn hwnd(&self) -> HWND {
            self.hwnd
        }

        pub fn apply_style(&mut self, cfg: &AppConfig, skin: &SkinFile) {
            let _ = BRIDGE.try_with(|b| {
                if let Ok(mut g) = b.try_borrow_mut() {
                    g.lock_position = cfg.floating.lock_position;
                    g.allow_out_of_border = cfg.floating.allow_out_of_border;
                }
            });

            let dpi = get_window_dpi(self.hwnd);
            let (w, h) = skin.scaled_window_size(cfg.floating.show_more_info, dpi);

            // SAFETY: Updating extended styles and Z-order of our own HWND.
            unsafe {
                let mut ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
                ex |= WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0;
                if cfg.floating.mouse_penetrate {
                    ex |= WS_EX_TRANSPARENT.0;
                } else {
                    ex &= !WS_EX_TRANSPARENT.0;
                }
                SetWindowLongW(self.hwnd, GWL_EXSTYLE, ex as i32);

                let z = if cfg.floating.always_on_top {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                };
                let _ = SetWindowPos(self.hwnd, z, 0, 0, w, h, SWP_NOMOVE | SWP_NOACTIVATE);
                if cfg.floating.visible && !self.hidden_by_fullscreen {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                } else {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            if !cfg.floating.allow_out_of_border {
                clamp_window_to_monitor(self.hwnd);
            }
        }

        pub fn set_fullscreen_hidden(&mut self, hidden: bool, cfg: &AppConfig) {
            if self.hidden_by_fullscreen == hidden {
                return;
            }
            self.hidden_by_fullscreen = hidden;
            // SAFETY: Show or hide our floating window without taking focus.
            unsafe {
                if cfg.floating.visible && !hidden {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                } else {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }

        pub fn current_position(&self) -> Option<(i32, i32)> {
            let mut rc = RECT::default();
            // SAFETY: Reading our own window rect.
            unsafe { GetWindowRect(self.hwnd, &mut rc) }.ok()?;
            Some((rc.left, rc.top))
        }

        /// Direct port of `CSkinFile::DrawInfo` + `CSkinFile::DrawItemsInfo` + tooltip update.
        pub fn render(
            &mut self,
            cfg: &AppConfig,
            snap: &MonitorSnapshot,
            skin: &SkinFile,
            plugins: &PluginManager,
        ) {
            if !cfg.floating.visible || self.hidden_by_fullscreen {
                if !cfg.floating.visible {
                    self.surface = None;
                }
                return;
            }
            let dpi = get_window_dpi(self.hwnd);
            let (w, h) = skin.scaled_window_size(cfg.floating.show_more_info, dpi);
            if w <= 0 || h <= 0 {
                return;
            }

            if w != self.last_width || h != self.last_height || self.surface.is_none() {
                self.surface = LayeredSurface::new(w, h);
                self.last_width = w;
                self.last_height = h;
                // SAFETY: Resize window to match skin layout dimensions.
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND::default(),
                        0,
                        0,
                        w,
                        h,
                        SWP_NOMOVE
                            | SWP_NOACTIVATE
                            | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
                    );
                }
            }

            self.ensure_font(cfg, dpi);
            let Some(surface) = self.surface.as_mut() else {
                return;
            };

            surface.clear_transparent(false);
            if let Some(bg) = skin.active_background(cfg.floating.show_more_info) {
                surface.draw_image_stretched(bg, 0, 0, w, h, 255);
            } else {
                surface.fill_solid(colorref(230, 230, 230), 255);
            }

            let layout = skin.active_layout(cfg.floating.show_more_info);
            let text_h = skin.scaled_text_height(dpi);
            let no_label = skin.layout.no_label;

            // Built-in items from skin layout
            for (&di, item_lay) in &layout.items {
                if !item_lay.show {
                    continue;
                }
                let x = scale_dpi(item_lay.x, dpi);
                let y = scale_dpi(item_lay.y, dpi);
                let iw = scale_dpi(item_lay.width, dpi);
                if iw <= 0 {
                    continue;
                }
                let rect = RECT {
                    left: x,
                    top: y,
                    right: x + iw,
                    bottom: y + text_h,
                };
                let label = if no_label {
                    String::new()
                } else {
                    cfg.floating.public.label_for(di, true)
                };
                let value = format_item_value_for(di, snap, cfg, true);
                let color = cfg.floating.text_color_for(di);
                surface.draw_skin_text(
                    &cfg.floating.public.font,
                    dpi,
                    self.font,
                    &label,
                    &value,
                    rect,
                    color,
                    item_lay.align,
                );
            }

            // Plugin items mapped in skin.xml <plugin_map>
            let mut plugin_rects = Vec::new();
            for (plugin_id, item_lay) in &layout.plugin_items {
                if !item_lay.show {
                    continue;
                }
                let Some(entry) = plugins.find_item_by_id(plugin_id) else {
                    continue;
                };
                let x = scale_dpi(item_lay.x, dpi);
                let y = scale_dpi(item_lay.y, dpi);
                let iw = scale_dpi(item_lay.width, dpi);
                if iw <= 0 {
                    continue;
                }
                let rect = RECT {
                    left: x,
                    top: y,
                    right: x + iw,
                    bottom: y + text_h,
                };
                plugin_rects.push((plugin_id.clone(), rect));

                let color = cfg.floating.primary_text_color();
                plugins.notify_draw_colors(color, color, false);
                if entry.is_custom_draw() {
                    let r = (color & 0xFF) as i32;
                    let g = ((color >> 8) & 0xFF) as i32;
                    let b = ((color >> 16) & 0xFF) as i32;
                    let dark_mode = (r + g + b) / 2 >= 128;
                    let dc = surface.dc();
                    let mut drawer = GdiPluginDrawer::new(dc, self.font);
                    // SAFETY: Selecting font and colors before invoking plugin's `DrawItem`/`DrawItemEx`.
                    unsafe {
                        let old = SelectObject(dc, self.font);
                        SetBkMode(dc, TRANSPARENT);
                        SetTextColor(dc, COLORREF(color));
                        entry.draw_custom(
                            dc.0,
                            Some(drawer.as_raw_ptr()),
                            x,
                            y,
                            iw,
                            text_h,
                            dark_mode,
                        );
                        SelectObject(dc, old);
                    }
                    surface.restore_opaque_alpha_in_rect(x, y, iw, text_h);
                } else {
                    let label = if no_label {
                        String::new()
                    } else {
                        cfg.floating
                            .public
                            .plugin_label_for(plugin_id, &entry.label_text())
                    };
                    let value = entry.value_text();
                    surface.draw_skin_text(
                        &cfg.floating.public.font,
                        dpi,
                        self.font,
                        &label,
                        &value,
                        rect,
                        color,
                        item_lay.align,
                    );
                }
            }

            let _ = BRIDGE.try_with(|b| {
                if let Ok(mut g) = b.try_borrow_mut() {
                    g.plugin_rects = plugin_rects;
                }
            });

            let _ = surface.present(self.hwnd, cfg.floating.alpha_byte());

            if cfg.floating.public.show_tool_tip {
                let tip = build_main_tooltip(cfg, snap, plugins);
                update_tooltip_text(self.tooltip_hwnd, self.hwnd, &tip);
            } else {
                update_tooltip_text(self.tooltip_hwnd, self.hwnd, "");
            }
        }

        fn ensure_font(&mut self, cfg: &AppConfig, dpi: i32) {
            let f = &cfg.floating.public.font;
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

    impl Drop for FloatingWindow {
        fn drop(&mut self) {
            delete_font(self.font);
            if !self.tooltip_hwnd.0.is_null() {
                // SAFETY: Destroying tooltip window owned by `FloatingWindow`.
                let _ = unsafe { DestroyWindow(self.tooltip_hwnd) };
            }
            if !self.hwnd.0.is_null() {
                // SAFETY: Destroying floating window owned by `FloatingWindow`.
                let _ = unsafe { DestroyWindow(self.hwnd) };
            }
        }
    }

    /// Direct port of `CTrafficMonitorDlg::GetMouseTipsInfo`.
    fn build_main_tooltip(
        cfg: &AppConfig,
        snap: &MonitorSnapshot,
        plugins: &PluginManager,
    ) -> String {
        let mut s = format!(
            "{}: {}\r\n ({}: {}/{}: {})",
            load_text("IDS_TRAFFIC_USED_TODAY"),
            format_bytes(snap.traffic_summary.today.total_bytes()),
            load_text("IDS_UPLOAD"),
            format_bytes(snap.traffic_summary.today.upload_bytes),
            load_text("IDS_DOWNLOAD"),
            format_bytes(snap.traffic_summary.today.download_bytes),
        );
        if !cfg.floating.show_more_info {
            s.push_str(&format!(
                "\r\n{}: {:.0} %",
                load_text("IDS_CPU_USAGE"),
                snap.system.cpu_percent
            ));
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
        if snap.gpu_percent() >= 0.0 {
            s.push_str(&format!(
                "\r\n{}: {:.0} %",
                load_text("IDS_GPU_USAGE"),
                snap.gpu_percent()
            ));
        }
        if let Some(c) = snap.temperatures.cpu_c {
            s.push_str(&format!(
                "\r\n{}: {}",
                load_text("IDS_CPU_TEMPERATURE"),
                format_item_value_for(DisplayItem::CpuTemp, snap, cfg, true)
            ));
            let _ = c;
        }
        if let Some(_g) = snap.temperatures.gpu_c {
            s.push_str(&format!(
                "\r\n{}: {}",
                load_text("IDS_GPU_TEMPERATURE"),
                format_item_value_for(DisplayItem::GpuTemp, snap, cfg, true)
            ));
        }
        for line in plugins.collect_tooltips() {
            s.push_str("\r\n");
            s.push_str(&line);
        }
        s
    }

    fn create_tooltip(owner: HWND) -> HWND {
        // SAFETY: Standard Win32 tooltip control bound to `owner`.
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
        // SAFETY: Synchronous `TTM_UPDATETIPTEXTW` while `wide` is live on stack.
        unsafe {
            let _ = SendMessageW(
                tt,
                TTM_UPDATETIPTEXTW,
                WPARAM(0),
                LPARAM((&ti as *const TTTOOLINFOW) as isize),
            );
        }
    }

    fn clamp_window_to_monitor(hwnd: HWND) {
        let mut rc = RECT::default();
        // SAFETY: Querying window and monitor work area rects.
        unsafe {
            if GetWindowRect(hwnd, &mut rc).is_err() {
                return;
            }
            let mon = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(mon, &mut mi).as_bool() {
                return;
            }
            let work = mi.rcWork;
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            let mut x = rc.left;
            let mut y = rc.top;
            if x < work.left {
                x = work.left;
            } else if x + w > work.right {
                x = (work.right - w).max(work.left);
            }
            if y < work.top {
                y = work.top;
            } else if y + h > work.bottom {
                y = (work.bottom - h).max(work.top);
            }
            if x != rc.left || y != rc.top {
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE
                        | SWP_NOACTIVATE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
                );
            }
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

    unsafe extern "system" fn floating_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let (owner, locked, allow_out) = BRIDGE
            .try_with(|b| {
                b.try_borrow()
                    .map(|g| (g.owner_hwnd, g.lock_position, g.allow_out_of_border))
                    .unwrap_or((HWND::default(), false, false))
            })
            .unwrap_or((HWND::default(), false, false));

        match msg {
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if hit_test_plugin(x, y).is_none() && !locked {
                    // SAFETY: Standard borderless drag via HTCAPTION.
                    unsafe {
                        let _ = ReleaseCapture();
                        let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION), LPARAM(0));
                    }
                }
                LRESULT(0)
            }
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
                        // SAFETY: Notifying owner of plugin mouse click.
                        let _ = unsafe {
                            SendMessageW(
                                owner,
                                WM_FLOATING_PLUGIN_CLICK,
                                WPARAM(MF_MAIN_WND as usize),
                                LPARAM(hwnd.0 as isize),
                            )
                        };
                    }
                }
                LRESULT(0)
            }
            WM_EXITSIZEMOVE => {
                if !allow_out {
                    clamp_window_to_monitor(hwnd);
                }
                if !owner.0.is_null() {
                    // SAFETY: Notifying owner of new window position.
                    let _ = unsafe { SendMessageW(owner, WM_FLOATING_MOVED, WPARAM(0), LPARAM(0)) };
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
                        // SAFETY: Plugin double-click check.
                        let handled = unsafe {
                            SendMessageW(
                                owner,
                                WM_FLOATING_PLUGIN_CLICK,
                                WPARAM(MF_MAIN_WND as usize),
                                LPARAM(hwnd.0 as isize),
                            )
                        };
                        if handled.0 != 0 {
                            return LRESULT(0);
                        }
                    }
                }
                if !owner.0.is_null() {
                    // SAFETY: Forwarding double-click to app controller.
                    let _ =
                        unsafe { SendMessageW(owner, WM_FLOATING_DBLCLK, WPARAM(0), LPARAM(0)) };
                }
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let hit = hit_test_plugin(x, y);
                if let Some(ref pid) = hit {
                    let _ = BRIDGE.try_with(|b| {
                        if let Ok(mut g) = b.try_borrow_mut() {
                            g.last_clicked_plugin = Some(pid.clone());
                            g.last_mouse_event = Some((pid.clone(), MT_RCLICKED, x, y));
                        }
                    });
                    if !owner.0.is_null() {
                        // SAFETY: Plugin right-click intercept check.
                        let handled = unsafe {
                            SendMessageW(
                                owner,
                                WM_FLOATING_PLUGIN_CLICK,
                                WPARAM(MF_MAIN_WND as usize),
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
                    // SAFETY: Forwarding right-click to app controller to show `IDR_MENU1`.
                    let _ =
                        unsafe { SendMessageW(owner, WM_FLOATING_RCLICK, WPARAM(0), LPARAM(0)) };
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
                    // SAFETY: Converting screen coords to client coords.
                    let _ = unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt) };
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
                                    WM_FLOATING_PLUGIN_CLICK,
                                    WPARAM(MF_MAIN_WND as usize),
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
                    // SAFETY: Forward menu commands to app controller.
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
    FloatingWindow, WM_FLOATING_DBLCLK, WM_FLOATING_MOVED, WM_FLOATING_PLUGIN_CLICK,
    WM_FLOATING_RCLICK, take_last_clicked_plugin, take_last_mouse_event,
};
