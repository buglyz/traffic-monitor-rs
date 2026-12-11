#[cfg(windows)]
mod win_plugin_skin_dialogs {
    use std::cell::{Cell, RefCell};
    use std::fmt::Write as _;

    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, COLOR_WINDOW, CreateSolidBrush, DT_LEFT, DT_SINGLELINE, DT_VCENTER,
        DeleteObject, EndPaint, FillRect, HBRUSH, InvalidateRect, PAINTSTRUCT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BS_GROUPBOX, BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW,
        DefWindowProcW, DestroyWindow, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GetClientRect,
        GetDlgItem, HMENU, IDC_ARROW, LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT, LB_SETCURSEL,
        LBN_SELCHANGE, LBS_NOTIFY, LoadCursorW, RegisterClassExW, SW_SHOW, SendMessageW,
        SetForegroundWindow, SetWindowTextW, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE,
        WM_COMMAND, WM_DESTROY, WM_PAINT, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD,
        WS_EX_CLIENTEDGE, WS_OVERLAPPED, WS_SYSMENU, WS_VISIBLE, WS_VSCROLL,
    };
    use windows::core::PCWSTR;

    use crate::skin::{SkinTheme, parse_hex_colorref};
    use crate::ui::dialogs::helpers::{
        create_child_control, current_hinstance, open_folder_in_explorer,
    };
    use crate::ui::render::{
        DoubleBuffer, create_font, draw_rounded_panel, draw_skin_bitmap, draw_text,
    };
    use crate::ui::{
        apply_settings_to_windows, on_refresh_tick, tray, with_controller, with_controller_mut,
    };
    use crate::win32::to_wide;

    const PLUGIN_CLASS: &str = "TrafficMonitorRSPluginMgrDlg";
    const SKIN_CLASS: &str = "TrafficMonitorRSSkinDlg";
    const SKIN_PREVIEW_CLASS: &str = "TrafficMonitorRSSkinPreview";

    const ID_LIST: usize = 5001;
    const ID_DETAIL: usize = 5002;
    const ID_BTN_PRIMARY: usize = 5003;
    const ID_BTN_SECONDARY: usize = 5004;
    const ID_BTN_FOLDER: usize = 5005;
    const ID_BTN_CLOSE: usize = 5006;
    const ID_SKIN_PREVIEW: usize = 5007;
    const ID_SKIN_AUTHOR: usize = 5008;

    thread_local! {
        static PLUGIN_DLG_HWND: Cell<HWND> = Cell::new(HWND::default());
        static SKIN_DLG_HWND: Cell<HWND> = Cell::new(HWND::default());
        static PREVIEW_SKIN: RefCell<Option<SkinTheme>> = const { RefCell::new(None) };
    }

    /// Show the native TrafficMonitor C++ DLL plugin manager dialog.
    pub fn show_plugin_manager_dialog() {
        let existing = PLUGIN_DLG_HWND.with(Cell::get);
        if !existing.0.is_null() {
            // SAFETY: Brings existing plugin manager window to foreground.
            unsafe {
                let _ = ShowWindow(existing, SW_SHOW);
                let _ = SetForegroundWindow(existing);
            }
            populate_plugin_list(existing);
            return;
        }

        let cls = to_wide(PLUGIN_CLASS);
        let title = to_wide("插件管理 (兼容原版 TrafficMonitor DLL 插件)");
        let hinstance = current_hinstance();
        let icon = with_controller(|c| c.app_icon).unwrap_or_default();

        // SAFETY: Registers window class and constructs plugin manager controls.
        unsafe {
            let cursor = LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(plugin_wnd_proc),
                hInstance: hinstance,
                hIcon: icon,
                hCursor: cursor,
                hbrBackground: HBRUSH((COLOR_WINDOW.0 as usize + 1) as *mut std::ffi::c_void),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                560,
                400,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return;
            };

            let _ = create_child_control(
                hwnd,
                "LISTBOX",
                "",
                WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_BORDER | WINDOW_STYLE(LBS_NOTIFY as u32),
                WS_EX_CLIENTEDGE,
                12,
                12,
                220,
                296,
                ID_LIST,
            );
            let _ = create_child_control(
                hwnd,
                "EDIT",
                "",
                WS_CHILD
                    | WS_VISIBLE
                    | WS_VSCROLL
                    | WS_BORDER
                    | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32),
                WS_EX_CLIENTEDGE,
                244,
                12,
                290,
                296,
                ID_DETAIL,
            );

            let btn = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32);
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "插件选项...",
                btn,
                WINDOW_EX_STYLE(0),
                12,
                320,
                96,
                28,
                ID_BTN_PRIMARY,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "启用 / 禁用",
                btn,
                WINDOW_EX_STYLE(0),
                116,
                320,
                96,
                28,
                ID_BTN_SECONDARY,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "打开 plugins 目录",
                btn,
                WINDOW_EX_STYLE(0),
                220,
                320,
                126,
                28,
                ID_BTN_FOLDER,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "关闭",
                btn,
                WINDOW_EX_STYLE(0),
                450,
                320,
                84,
                28,
                ID_BTN_CLOSE,
            );

            PLUGIN_DLG_HWND.with(|cell| cell.set(hwnd));
            populate_plugin_list(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }

    /// Show the skin selector with live compact + extended preview (matches `selecte_skin.png`).
    pub fn show_skin_dialog() {
        let existing = SKIN_DLG_HWND.with(Cell::get);
        if !existing.0.is_null() {
            // SAFETY: Brings existing skin dialog to foreground.
            unsafe {
                let _ = ShowWindow(existing, SW_SHOW);
                let _ = SetForegroundWindow(existing);
            }
            populate_skin_list(existing);
            return;
        }

        let cls = to_wide(SKIN_CLASS);
        let prev_cls = to_wide(SKIN_PREVIEW_CLASS);
        let title = to_wide("更换皮肤");
        let hinstance = current_hinstance();
        let icon = with_controller(|c| c.app_icon).unwrap_or_default();

        // SAFETY: Registers skin dialog & live preview canvas classes and constructs UI.
        unsafe {
            let cursor = LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(skin_wnd_proc),
                hInstance: hinstance,
                hIcon: icon,
                hCursor: cursor,
                hbrBackground: HBRUSH((COLOR_WINDOW.0 as usize + 1) as *mut std::ffi::c_void),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let pwc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(skin_preview_proc),
                hInstance: hinstance,
                hCursor: cursor,
                lpszClassName: PCWSTR(prev_cls.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&pwc);

            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                480,
                380,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return;
            };

            let _ = create_child_control(
                hwnd,
                "STATIC",
                "选择皮肤:",
                WS_CHILD | WS_VISIBLE,
                WINDOW_EX_STYLE(0),
                14,
                14,
                72,
                20,
                0,
            );
            let _ = create_child_control(
                hwnd,
                "LISTBOX",
                "",
                WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_BORDER | WINDOW_STYLE(LBS_NOTIFY as u32),
                WS_EX_CLIENTEDGE,
                14,
                38,
                146,
                252,
                ID_LIST,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "预览",
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_GROUPBOX as u32),
                WINDOW_EX_STYLE(0),
                172,
                12,
                282,
                244,
                0,
            );
            let _ = create_child_control(
                hwnd,
                SKIN_PREVIEW_CLASS,
                "",
                WS_CHILD | WS_VISIBLE | WS_BORDER,
                WINDOW_EX_STYLE(0),
                184,
                34,
                258,
                208,
                ID_SKIN_PREVIEW,
            );
            let _ = create_child_control(
                hwnd,
                "STATIC",
                "皮肤作者: --",
                WS_CHILD | WS_VISIBLE,
                WINDOW_EX_STYLE(0),
                174,
                266,
                276,
                22,
                ID_SKIN_AUTHOR,
            );

            let btn = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32);
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "打开皮肤目录",
                btn,
                WINDOW_EX_STYLE(0),
                14,
                302,
                114,
                28,
                ID_BTN_FOLDER,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "确定",
                btn,
                WINDOW_EX_STYLE(0),
                270,
                302,
                86,
                28,
                ID_BTN_PRIMARY,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "取消",
                btn,
                WINDOW_EX_STYLE(0),
                368,
                302,
                86,
                28,
                ID_BTN_CLOSE,
            );

            SKIN_DLG_HWND.with(|cell| cell.set(hwnd));
            populate_skin_list(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }

    fn populate_plugin_list(hwnd: HWND) {
        let rows: Vec<String> = with_controller(|ctrl| {
            ctrl.plugin_manager
                .plugins
                .iter()
                .map(|p| format!("{} [{}]", p.display_name(), p.state.label()))
                .collect()
        })
        .unwrap_or_default();

        // SAFETY: Populates child LISTBOX with discovered plugin names.
        unsafe {
            if let Ok(list) = GetDlgItem(hwnd, ID_LIST as i32) {
                let _ = SendMessageW(list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
                for row in &rows {
                    let wide = to_wide(row);
                    let _ = SendMessageW(
                        list,
                        LB_ADDSTRING,
                        WPARAM(0),
                        LPARAM(wide.as_ptr() as isize),
                    );
                }
                if !rows.is_empty() {
                    let _ = SendMessageW(list, LB_SETCURSEL, WPARAM(0), LPARAM(0));
                }
            }
        }
        update_plugin_detail(hwnd);
    }

    fn update_plugin_detail(hwnd: HWND) {
        let sel = selected_index(hwnd);
        let detail = with_controller(|ctrl| {
            if ctrl.plugin_manager.plugins.is_empty() {
                return format!(
                    "未在 plugins 目录发现原版插件 (.dll)。\r\n\r\n\
                     请将 64 位 (x64) TrafficMonitor 插件 DLL 放入：\r\n\
                     {}\r\n\r\n\
                     支持原版 PluginInterface API v1 ~ v8：\r\n\
                     - ITMPlugin / IPluginItem / ITrafficMonitor / IPluginDrawer\r\n\
                     - 文本显示项、自绘项、资源占用条、右键插件命令与原生设置框。",
                    ctrl.plugins_dir.display()
                );
            }
            let Some(p) = sel.and_then(|i| ctrl.plugin_manager.plugins.get(i)) else {
                return "请选择左侧插件查看详情。".to_owned();
            };
            let disabled = ctrl.config.general.disabled_plugins.contains(&p.file_name);
            let mut out = String::new();
            let _ = write!(
                out,
                "插件名称: {}\r\n\
                 文件名称: {}\r\n\
                 文件路径: {}\r\n\
                 当前状态: {} (配置禁用: {})\r\n\
                 API 版本: v{}\r\n\
                 插件版本: {}\r\n\
                 作者: {}\r\n\
                 版权: {}\r\n\
                 主页: {}\r\n\
                 错误码: {}\r\n\
                 描述: {}\r\n\r\n\
                 提供的显示项目 ({}):\r\n",
                p.display_name(),
                p.file_name,
                p.file_path.display(),
                p.state.label(),
                if disabled { "是" } else { "否" },
                p.api_version,
                p.metadata.version,
                p.metadata.author,
                p.metadata.copyright,
                p.metadata.url,
                p.error_code,
                p.metadata.description,
                p.items.len()
            );
            for item in &p.items {
                let _ = write!(
                    out,
                    " - {} (ID: {}, 自绘: {})\r\n",
                    item.item_name,
                    item.item_id,
                    if item.is_custom_draw() { "是" } else { "否" }
                );
            }
            out
        })
        .unwrap_or_default();

        set_control_text(hwnd, ID_DETAIL, &detail);
    }

    fn populate_skin_list(hwnd: HWND) {
        let (skins, current) = with_controller_mut(|ctrl| {
            ctrl.reload_skin_list();
            (
                ctrl.available_skins.clone(),
                ctrl.config.floating.skin_name.clone(),
            )
        })
        .unwrap_or_default();

        let active_idx = skins.iter().position(|s| s == &current).unwrap_or(0);
        // SAFETY: Populates child LISTBOX with available skins.
        unsafe {
            if let Ok(list) = GetDlgItem(hwnd, ID_LIST as i32) {
                let _ = SendMessageW(list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
                for s in &skins {
                    let wide = to_wide(s);
                    let _ = SendMessageW(
                        list,
                        LB_ADDSTRING,
                        WPARAM(0),
                        LPARAM(wide.as_ptr() as isize),
                    );
                }
                if !skins.is_empty() {
                    let _ = SendMessageW(list, LB_SETCURSEL, WPARAM(active_idx), LPARAM(0));
                }
            }
        }
        update_skin_preview(hwnd);
    }

    fn update_skin_preview(hwnd: HWND) {
        let sel = selected_index(hwnd);
        let theme = with_controller(|ctrl| {
            let skin_id = sel.and_then(|i| ctrl.available_skins.get(i))?;
            Some(SkinTheme::load(&ctrl.skins_dir, skin_id))
        })
        .flatten();

        if let Some(t) = theme {
            let author_line = format!("皮肤作者: {}  ({})", t.author, t.name);
            set_control_text(hwnd, ID_SKIN_AUTHOR, &author_line);
            PREVIEW_SKIN.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    *guard = Some(t);
                }
            });
            // SAFETY: Triggers repaint of live skin preview canvas.
            unsafe {
                if let Ok(preview) = GetDlgItem(hwnd, ID_SKIN_PREVIEW as i32) {
                    let _ = InvalidateRect(preview, None, false);
                }
            }
        }
    }

    fn selected_index(hwnd: HWND) -> Option<usize> {
        // SAFETY: Queries current selection index from child LISTBOX.
        unsafe {
            let list = GetDlgItem(hwnd, ID_LIST as i32).ok()?;
            let idx = SendMessageW(list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
            (idx >= 0).then_some(idx as usize)
        }
    }

    fn set_control_text(hwnd: HWND, id: usize, text: &str) {
        let wide = to_wide(text);
        // SAFETY: Updates text of a child control.
        unsafe {
            if let Ok(ctrl) = GetDlgItem(hwnd, id as i32) {
                let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            }
        }
    }

    unsafe extern "system" fn skin_preview_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: Standard BeginPaint/EndPaint pair on preview canvas.
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT::default();
            // SAFETY: Queries preview canvas client dimensions.
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;

            if let Some(buf) = DoubleBuffer::new(hdc, w, h) {
                let dc = buf.dc();
                // SAFETY: Fills preview background with crisp white matching `selecte_skin.png`.
                unsafe {
                    let white = CreateSolidBrush(COLORREF(0x00FF_FFFF));
                    FillRect(dc, &rc, white);
                    let _ = DeleteObject(white);
                }

                PREVIEW_SKIN.with(|cell| {
                    if let Ok(guard) = cell.try_borrow()
                        && let Some(ref skin) = *guard
                    {
                        let bg = parse_hex_colorref(&skin.background_color, 0x00EB_FCF3);
                        let border = parse_hex_colorref(&skin.border_color, 0x0066_C989);
                        let txt = parse_hex_colorref(&skin.text_color, 0x0020_5E1B);
                        let font = create_font(&skin.font_name, 13, false);
                        let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE;

                        // Compact preview box (top)
                        let pw = (w - 20).clamp(160, 236);
                        if let Some(bmp) = skin.active_background(false) {
                            draw_skin_bitmap(dc, bmp, pw, 44);
                        } else {
                            draw_rounded_panel(dc, pw, 44, 8, bg, border);
                        }
                        draw_text(
                            dc,
                            font,
                            "上传: 88.8 KB/s",
                            RECT {
                                left: 10,
                                top: 6,
                                right: pw / 2,
                                bottom: 38,
                            },
                            txt,
                            flags,
                        );
                        draw_text(
                            dc,
                            font,
                            "下载: 88.9 KB/s",
                            RECT {
                                left: pw / 2 + 4,
                                top: 6,
                                right: pw - 6,
                                bottom: 38,
                            },
                            txt,
                            flags,
                        );

                        // Extended preview area (bottom)
                        let y_off = 64;
                        let ext_rc = RECT {
                            left: 0,
                            top: y_off,
                            right: pw,
                            bottom: y_off + 80,
                        };
                        // SAFETY: Draws bottom preview panel box.
                        unsafe {
                            let br = CreateSolidBrush(COLORREF(bg));
                            FillRect(dc, &ext_rc, br);
                            let _ = DeleteObject(br);
                        }
                        draw_text(
                            dc,
                            font,
                            "上传: 88.8 KB/s",
                            RECT {
                                left: 10,
                                top: y_off + 4,
                                right: pw / 2,
                                bottom: y_off + 24,
                            },
                            txt,
                            flags,
                        );
                        draw_text(
                            dc,
                            font,
                            "下载: 88.9 KB/s",
                            RECT {
                                left: pw / 2 + 4,
                                top: y_off + 4,
                                right: pw - 6,
                                bottom: y_off + 24,
                            },
                            txt,
                            flags,
                        );
                        draw_text(
                            dc,
                            font,
                            "CPU: 50%",
                            RECT {
                                left: 10,
                                top: y_off + 28,
                                right: pw / 2,
                                bottom: y_off + 48,
                            },
                            txt,
                            flags,
                        );
                        draw_text(
                            dc,
                            font,
                            "内存: 51%",
                            RECT {
                                left: pw / 2 + 4,
                                top: y_off + 28,
                                right: pw - 6,
                                bottom: y_off + 48,
                            },
                            txt,
                            flags,
                        );
                        draw_text(
                            dc,
                            font,
                            "GPU: 24%  48℃",
                            RECT {
                                left: 10,
                                top: y_off + 52,
                                right: pw - 6,
                                bottom: y_off + 74,
                            },
                            txt,
                            flags,
                        );

                        // SAFETY: Deletes font created for preview paint pass.
                        unsafe {
                            let _ = DeleteObject(font);
                        }
                    }
                });
            }

            // SAFETY: Pairs with BeginPaint.
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        // SAFETY: Standard Win32 default handling.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    unsafe extern "system" fn plugin_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let id = wparam.0 & 0xFFFF;
                let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if id == ID_LIST && notify == LBN_SELCHANGE {
                    update_plugin_detail(hwnd);
                } else if id == ID_BTN_PRIMARY {
                    if let Some(sel) = selected_index(hwnd) {
                        let changed = with_controller(|ctrl| {
                            ctrl.plugin_manager.show_plugin_options(sel, hwnd.0)
                        })
                        .flatten();
                        match changed {
                            Some(true) => on_refresh_tick(),
                            None => tray::show_balloon_notification(
                                "插件选项",
                                "所选插件未提供选项设置对话框。",
                            ),
                            Some(false) => {}
                        }
                    }
                } else if id == ID_BTN_SECONDARY {
                    if let Some(sel) = selected_index(hwnd) {
                        let toggled_name = with_controller_mut(|ctrl| {
                            let file_name = ctrl.plugin_manager.plugins.get(sel)?.file_name.clone();
                            if !ctrl.config.general.disabled_plugins.remove(&file_name) {
                                ctrl.config
                                    .general
                                    .disabled_plugins
                                    .insert(file_name.clone());
                            }
                            ctrl.save_config();
                            Some(file_name)
                        })
                        .flatten();
                        if let Some(name) = toggled_name {
                            tray::show_balloon_notification(
                                "插件状态已更新",
                                &format!("已切换 {name} 启用状态，重启程序后生效。"),
                            );
                            update_plugin_detail(hwnd);
                        }
                    }
                } else if id == ID_BTN_FOLDER {
                    if let Some(dir) = with_controller(|c| c.plugins_dir.clone()) {
                        open_folder_in_explorer(&dir);
                    }
                } else if id == ID_BTN_CLOSE {
                    // SAFETY: Closes plugin manager window.
                    let _ = unsafe { DestroyWindow(hwnd) };
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // SAFETY: Destroys modeless plugin dialog.
                let _ = unsafe { DestroyWindow(hwnd) };
                LRESULT(0)
            }
            WM_DESTROY => {
                PLUGIN_DLG_HWND.with(|cell| cell.set(HWND::default()));
                LRESULT(0)
            }
            _ => {
                // SAFETY: Standard Win32 default handling.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    unsafe extern "system" fn skin_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let id = wparam.0 & 0xFFFF;
                let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if id == ID_LIST && notify == LBN_SELCHANGE {
                    update_skin_preview(hwnd);
                } else if id == ID_BTN_PRIMARY {
                    if let Some(sel) = selected_index(hwnd) {
                        with_controller_mut(|ctrl| {
                            if let Some(skin_id) = ctrl.available_skins.get(sel).cloned() {
                                ctrl.select_skin(&skin_id);
                            }
                        });
                        apply_settings_to_windows();
                    }
                    // SAFETY: Closes skin selector after applying.
                    let _ = unsafe { DestroyWindow(hwnd) };
                } else if id == ID_BTN_FOLDER {
                    if let Some(dir) = with_controller(|c| c.skins_dir.clone()) {
                        open_folder_in_explorer(&dir);
                    }
                } else if id == ID_BTN_CLOSE {
                    // SAFETY: Closes skin selector window.
                    let _ = unsafe { DestroyWindow(hwnd) };
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // SAFETY: Destroys modeless skin dialog.
                let _ = unsafe { DestroyWindow(hwnd) };
                LRESULT(0)
            }
            WM_DESTROY => {
                SKIN_DLG_HWND.with(|cell| cell.set(HWND::default()));
                LRESULT(0)
            }
            _ => {
                // SAFETY: Standard Win32 default handling.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }
}

#[cfg(windows)]
pub use win_plugin_skin_dialogs::{show_plugin_manager_dialog, show_skin_dialog};
