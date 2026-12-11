#[cfg(windows)]
mod win_plugin_skin_dialogs {
    use std::cell::Cell;
    use std::fmt::Write as _;

    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_BTNFACE, HBRUSH};
    use windows::Win32::UI::WindowsAndMessaging::{
        BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
        DestroyWindow, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GetDlgItem, HMENU, IDC_ARROW,
        LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT, LB_SETCURSEL, LBN_SELCHANGE, LBS_NOTIFY,
        LoadCursorW, RegisterClassExW, SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowTextW,
        ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_DESTROY, WNDCLASSEXW,
        WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_OVERLAPPED, WS_SYSMENU, WS_VISIBLE,
        WS_VSCROLL,
    };
    use windows::core::PCWSTR;

    use crate::skin::SkinTheme;
    use crate::ui::dialogs::helpers::{
        create_child_control, current_hinstance, open_folder_in_explorer,
    };
    use crate::ui::{
        apply_settings_to_windows, on_refresh_tick, tray, with_controller, with_controller_mut,
    };
    use crate::win32::to_wide;

    const PLUGIN_CLASS: &str = "TrafficMonitorRSPluginMgrDlg";
    const SKIN_CLASS: &str = "TrafficMonitorRSSkinDlg";

    const ID_LIST: usize = 5001;
    const ID_DETAIL: usize = 5002;
    const ID_BTN_PRIMARY: usize = 5003;
    const ID_BTN_SECONDARY: usize = 5004;
    const ID_BTN_FOLDER: usize = 5005;
    const ID_BTN_CLOSE: usize = 5006;

    thread_local! {
        static PLUGIN_DLG_HWND: Cell<HWND> = Cell::new(HWND::default());
        static SKIN_DLG_HWND: Cell<HWND> = Cell::new(HWND::default());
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
                hbrBackground: HBRUSH((COLOR_BTNFACE.0 as usize + 1) as *mut std::ffi::c_void),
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

    /// Show the skin selector dialog supporting `skin.xml` and `skin.toml`.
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
        let title = to_wide("更换皮肤 (支持原版 skin.xml 与 skin.toml)");
        let hinstance = current_hinstance();
        let icon = with_controller(|c| c.app_icon).unwrap_or_default();

        // SAFETY: Registers window class and constructs skin selector controls.
        unsafe {
            let cursor = LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(skin_wnd_proc),
                hInstance: hinstance,
                hIcon: icon,
                hCursor: cursor,
                hbrBackground: HBRUSH((COLOR_BTNFACE.0 as usize + 1) as *mut std::ffi::c_void),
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
                480,
                340,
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
                180,
                238,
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
                204,
                12,
                250,
                238,
                ID_DETAIL,
            );

            let btn = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32);
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "应用皮肤",
                btn,
                WINDOW_EX_STYLE(0),
                12,
                262,
                92,
                28,
                ID_BTN_PRIMARY,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "打开 skins 目录",
                btn,
                WINDOW_EX_STYLE(0),
                114,
                262,
                118,
                28,
                ID_BTN_FOLDER,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "关闭",
                btn,
                WINDOW_EX_STYLE(0),
                370,
                262,
                84,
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

        set_detail_text(hwnd, &detail);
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
        update_skin_detail(hwnd);
    }

    fn update_skin_detail(hwnd: HWND) {
        let sel = selected_index(hwnd);
        let detail = with_controller(|ctrl| {
            let Some(skin_id) = sel.and_then(|i| ctrl.available_skins.get(i)) else {
                return "请选择左侧皮肤。".to_owned();
            };
            let theme = SkinTheme::load(&ctrl.skins_dir, skin_id);
            let (ws, hs) = theme.active_dimensions(false);
            let (wl, hl) = theme.active_dimensions(true);
            let kind = if theme.xml_layout.is_some() {
                "原版 TrafficMonitor skin.xml"
            } else {
                "TOML / 内置皮肤"
            };
            format!(
                "皮肤 ID: {}\r\n\
                 名称: {}\r\n\
                 作者: {}\r\n\
                 格式: {}\r\n\
                 字体: {} ({}px)\r\n\
                 紧凑尺寸: {} x {}\r\n\
                 展开尺寸: {} x {}\r\n\
                 背景图: {}",
                theme.id,
                theme.name,
                theme.author,
                kind,
                theme.font_name,
                theme.font_size,
                ws,
                hs,
                wl,
                hl,
                theme.background_image.as_deref().unwrap_or("矢量圆角面板")
            )
        })
        .unwrap_or_default();
        set_detail_text(hwnd, &detail);
    }

    fn selected_index(hwnd: HWND) -> Option<usize> {
        // SAFETY: Queries current selection index from child LISTBOX.
        unsafe {
            let list = GetDlgItem(hwnd, ID_LIST as i32).ok()?;
            let idx = SendMessageW(list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
            (idx >= 0).then_some(idx as usize)
        }
    }

    fn set_detail_text(hwnd: HWND, text: &str) {
        let wide = to_wide(text);
        // SAFETY: Updates readonly detail text box.
        unsafe {
            if let Ok(edit) = GetDlgItem(hwnd, ID_DETAIL as i32) {
                let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
            }
        }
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
                    update_skin_detail(hwnd);
                } else if id == ID_BTN_PRIMARY {
                    if let Some(sel) = selected_index(hwnd) {
                        with_controller_mut(|ctrl| {
                            if let Some(skin_id) = ctrl.available_skins.get(sel).cloned() {
                                ctrl.select_skin(&skin_id);
                            }
                        });
                        apply_settings_to_windows();
                    }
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
