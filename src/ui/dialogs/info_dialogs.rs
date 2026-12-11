#[cfg(windows)]
mod win_info_dialogs {
    use std::cell::Cell;
    use std::fmt::Write as _;

    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_BTNFACE, HBRUSH};
    use windows::Win32::UI::WindowsAndMessaging::{
        BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
        DestroyWindow, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GetDlgItem, HMENU, IDC_ARROW,
        LoadCursorW, RegisterClassExW, SW_SHOW, SetForegroundWindow, SetWindowTextW, ShowWindow,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_DESTROY, WNDCLASSEXW, WS_BORDER,
        WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_OVERLAPPED, WS_SYSMENU, WS_VISIBLE, WS_VSCROLL,
    };
    use windows::core::PCWSTR;

    use crate::config::AppConfig;
    use crate::monitor::format::{
        format_bytes, format_freq_mhz, format_link_speed, format_percent, format_speed, format_temp,
    };
    use crate::monitor::history::HistoryViewType;
    use crate::ui::dialogs::helpers::{create_child_control, current_hinstance};
    use crate::ui::{tray, with_controller, with_controller_mut};
    use crate::win32::to_wide;

    const NET_CLASS: &str = "TrafficMonitorRSNetInfoDlg";
    const HIST_CLASS: &str = "TrafficMonitorRSHistoryDlg";

    const ID_EDIT_CONTENT: usize = 3001;
    const ID_BTN_REFRESH: usize = 3002;
    const ID_BTN_CLOSE: usize = 3003;
    const ID_BTN_CLEAR: usize = 3004;
    const ID_BTN_EXPORT: usize = 3005;
    const ID_BTN_VIEW_DAY: usize = 3010;
    const ID_BTN_VIEW_WEEK: usize = 3011;
    const ID_BTN_VIEW_MONTH: usize = 3012;
    const ID_BTN_VIEW_QUARTER: usize = 3013;
    const ID_BTN_VIEW_YEAR: usize = 3014;

    thread_local! {
        static NET_DLG_HWND: Cell<HWND> = Cell::new(HWND::default());
        static HIST_DLG_HWND: Cell<HWND> = Cell::new(HWND::default());
        static HIST_VIEW: Cell<HistoryViewType> = const { Cell::new(HistoryViewType::Day) };
    }

    pub fn show_network_info_dialog() {
        let existing = NET_DLG_HWND.with(Cell::get);
        if !existing.0.is_null() {
            // SAFETY: Brings existing dialog to foreground and refreshes text.
            unsafe {
                let _ = ShowWindow(existing, SW_SHOW);
                let _ = SetForegroundWindow(existing);
            }
            populate_network_text(existing);
            return;
        }

        let cls = to_wide(NET_CLASS);
        let title = to_wide("网络与硬件详细信息 - TrafficMonitor-RS");
        let hinstance = current_hinstance();
        let icon = with_controller(|c| c.app_icon).unwrap_or_default();

        // SAFETY: Registers dialog class and creates modeless details window.
        unsafe {
            let cursor = LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(net_wnd_proc),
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
                580,
                440,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return;
            };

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
                12,
                12,
                540,
                340,
                ID_EDIT_CONTENT,
            );
            let btn = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32);
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "刷新",
                btn,
                WINDOW_EX_STYLE(0),
                372,
                362,
                84,
                28,
                ID_BTN_REFRESH,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "关闭",
                btn,
                WINDOW_EX_STYLE(0),
                468,
                362,
                84,
                28,
                ID_BTN_CLOSE,
            );

            NET_DLG_HWND.with(|cell| cell.set(hwnd));
            populate_network_text(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }

    pub fn show_history_dialog() {
        let existing = HIST_DLG_HWND.with(Cell::get);
        if !existing.0.is_null() {
            // SAFETY: Brings existing history window to foreground and refreshes text.
            unsafe {
                let _ = ShowWindow(existing, SW_SHOW);
                let _ = SetForegroundWindow(existing);
            }
            populate_history_text(existing);
            return;
        }

        let cls = to_wide(HIST_CLASS);
        let title = to_wide("历史流量统计 - TrafficMonitor-RS");
        let hinstance = current_hinstance();
        let icon = with_controller(|c| c.app_icon).unwrap_or_default();

        // SAFETY: Registers dialog class and creates modeless history window.
        unsafe {
            let cursor = LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(hist_wnd_proc),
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
                450,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return;
            };

            let btn = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32);
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "日视图",
                btn,
                WINDOW_EX_STYLE(0),
                12,
                10,
                68,
                26,
                ID_BTN_VIEW_DAY,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "周视图",
                btn,
                WINDOW_EX_STYLE(0),
                86,
                10,
                68,
                26,
                ID_BTN_VIEW_WEEK,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "月视图",
                btn,
                WINDOW_EX_STYLE(0),
                160,
                10,
                68,
                26,
                ID_BTN_VIEW_MONTH,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "季视图",
                btn,
                WINDOW_EX_STYLE(0),
                234,
                10,
                68,
                26,
                ID_BTN_VIEW_QUARTER,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "年视图",
                btn,
                WINDOW_EX_STYLE(0),
                308,
                10,
                68,
                26,
                ID_BTN_VIEW_YEAR,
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
                12,
                44,
                520,
                316,
                ID_EDIT_CONTENT,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "导出 CSV",
                btn,
                WINDOW_EX_STYLE(0),
                12,
                372,
                84,
                28,
                ID_BTN_EXPORT,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "清空记录",
                btn,
                WINDOW_EX_STYLE(0),
                104,
                372,
                84,
                28,
                ID_BTN_CLEAR,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "刷新",
                btn,
                WINDOW_EX_STYLE(0),
                356,
                372,
                84,
                28,
                ID_BTN_REFRESH,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "关闭",
                btn,
                WINDOW_EX_STYLE(0),
                448,
                372,
                84,
                28,
                ID_BTN_CLOSE,
            );

            HIST_DLG_HWND.with(|cell| cell.set(hwnd));
            populate_history_text(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }

    fn populate_network_text(hwnd: HWND) {
        let text = with_controller(|ctrl| {
            let snap = &ctrl.monitor.latest;
            let unit = ctrl.config.general.speed_unit;
            let t_unit = ctrl.config.general.temperature_unit;
            let mut out = String::with_capacity(1536);
            let _ = write!(
                out,
                "当前监控连接: {}\r\n\
                 实时速度: ↑ {}   ↓ {}   (合计 {})\r\n\
                 系统资源: CPU {} ({}) | 内存 {} ({} / {})\r\n\
                 硬件状态: GPU {} | 硬盘 {} | 温度 CPU {} / GPU {} / 硬盘 {} / 主板 {}\r\n\
                 已加载插件: {} 个 ({} 项显示数据)\r\n\r\n",
                snap.active_adapter_name,
                format_speed(snap.up_speed_bps, unit, false),
                format_speed(snap.down_speed_bps, unit, false),
                format_speed(snap.up_speed_bps + snap.down_speed_bps, unit, false),
                format_percent(snap.system.cpu_percent),
                format_freq_mhz(snap.hardware.cpu_freq_mhz),
                format_percent(snap.system.memory_percent),
                format_bytes(snap.system.memory_used_bytes),
                format_bytes(snap.system.memory_total_bytes),
                format_percent(snap.gpu_percent()),
                format_percent(snap.hardware.disk_percent),
                format_temp(snap.temperatures.cpu_c, t_unit),
                format_temp(snap.temperatures.gpu_c, t_unit),
                format_temp(snap.temperatures.hdd_c, t_unit),
                format_temp(snap.temperatures.mainboard_c, t_unit),
                ctrl.plugin_manager.plugins.len(),
                ctrl.plugin_manager.items.len(),
            );
            let _ = writeln!(out, "已检测到的网络接口 ({}):\r", snap.adapters.len());
            for (idx, ad) in snap.adapters.iter().enumerate() {
                let status = if ad.is_up { "已连接" } else { "未连接" };
                let ip = if ad.ipv4.is_empty() { "--" } else { &ad.ipv4 };
                let _ = write!(
                    out,
                    "------------------------------------------------------\r\n\
                     [{}] {} ({})\r\n\
                     描述: {}\r\n\
                     IPv4: {}   MAC: {}   速率: {}\r\n\
                     实时: ↑ {}   ↓ {}\r\n\
                     开机累计: 发送 {} / 接收 {}\r\n",
                    idx + 1,
                    ad.alias,
                    status,
                    ad.description,
                    ip,
                    ad.mac,
                    format_link_speed(ad.link_speed_bps),
                    format_speed(ad.up_speed_bps, unit, false),
                    format_speed(ad.down_speed_bps, unit, false),
                    format_bytes(ad.out_octets),
                    format_bytes(ad.in_octets),
                );
            }
            out
        })
        .unwrap_or_default();

        set_edit_text(hwnd, &text);
    }

    fn populate_history_text(hwnd: HWND) {
        let view = HIST_VIEW.with(Cell::get);
        let view_title = match view {
            HistoryViewType::Day => "日视图",
            HistoryViewType::Week => "周视图",
            HistoryViewType::Month => "月视图",
            HistoryViewType::Quarter => "季视图",
            HistoryViewType::Year => "年视图",
        };

        let text = with_controller(|ctrl| {
            let sum = ctrl.monitor.history.summary();
            let rows = ctrl.monitor.history.grouped(view, 90);
            let mut out = String::with_capacity(1536);
            let _ = write!(
                out,
                "【汇总统计】\r\n\
                 今日流量: 合计 {} (↑ {} / ↓ {})\r\n\
                 本月流量: 合计 {} (↑ {} / ↓ {})\r\n\
                 今年流量: 合计 {} (↑ {} / ↓ {})\r\n\
                 累计流量: 合计 {} (↑ {} / ↓ {})\r\n\r\n\
                 【{} ({} 条记录)】\r\n\
                 周期           上传            下载            合计\r\n\
                 ------------------------------------------------------------\r\n",
                format_bytes(sum.today.total_bytes()),
                format_bytes(sum.today.upload_bytes),
                format_bytes(sum.today.download_bytes),
                format_bytes(sum.this_month.total_bytes()),
                format_bytes(sum.this_month.upload_bytes),
                format_bytes(sum.this_month.download_bytes),
                format_bytes(sum.this_year.total_bytes()),
                format_bytes(sum.this_year.upload_bytes),
                format_bytes(sum.this_year.download_bytes),
                format_bytes(sum.all_time.total_bytes()),
                format_bytes(sum.all_time.upload_bytes),
                format_bytes(sum.all_time.download_bytes),
                view_title,
                rows.len(),
            );
            for (bucket, item) in rows {
                let _ = write!(
                    out,
                    "{:<14} {:<15} {:<15} {}\r\n",
                    bucket,
                    format_bytes(item.upload_bytes),
                    format_bytes(item.download_bytes),
                    format_bytes(item.total_bytes()),
                );
            }
            out
        })
        .unwrap_or_default();

        set_edit_text(hwnd, &text);
    }

    fn set_edit_text(parent: HWND, text: &str) {
        let wide = to_wide(text);
        // SAFETY: Updates text of the child EDIT control belonging to `parent`.
        unsafe {
            if let Ok(edit) = GetDlgItem(parent, ID_EDIT_CONTENT as i32) {
                let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
            }
        }
    }

    unsafe extern "system" fn net_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let id = wparam.0 & 0xFFFF;
                if id == ID_BTN_REFRESH {
                    populate_network_text(hwnd);
                } else if id == ID_BTN_CLOSE {
                    // SAFETY: Closes dialog on user click.
                    let _ = unsafe { DestroyWindow(hwnd) };
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // SAFETY: Destroys modeless dialog.
                let _ = unsafe { DestroyWindow(hwnd) };
                LRESULT(0)
            }
            WM_DESTROY => {
                NET_DLG_HWND.with(|cell| cell.set(HWND::default()));
                LRESULT(0)
            }
            _ => {
                // SAFETY: Standard Win32 default handling.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    unsafe extern "system" fn hist_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let id = wparam.0 & 0xFFFF;
                match id {
                    ID_BTN_VIEW_DAY => {
                        HIST_VIEW.with(|c| c.set(HistoryViewType::Day));
                        populate_history_text(hwnd);
                    }
                    ID_BTN_VIEW_WEEK => {
                        HIST_VIEW.with(|c| c.set(HistoryViewType::Week));
                        populate_history_text(hwnd);
                    }
                    ID_BTN_VIEW_MONTH => {
                        HIST_VIEW.with(|c| c.set(HistoryViewType::Month));
                        populate_history_text(hwnd);
                    }
                    ID_BTN_VIEW_QUARTER => {
                        HIST_VIEW.with(|c| c.set(HistoryViewType::Quarter));
                        populate_history_text(hwnd);
                    }
                    ID_BTN_VIEW_YEAR => {
                        HIST_VIEW.with(|c| c.set(HistoryViewType::Year));
                        populate_history_text(hwnd);
                    }
                    ID_BTN_REFRESH => populate_history_text(hwnd),
                    ID_BTN_EXPORT => {
                        let out_path = AppConfig::data_dir().join("history_traffic.csv");
                        let ok = with_controller(|ctrl| ctrl.monitor.history.export_csv(&out_path))
                            .is_some_and(|r| r.is_ok());
                        if ok {
                            tray::show_balloon_notification(
                                "历史流量导出成功",
                                &format!("已导出至 {}", out_path.display()),
                            );
                        }
                    }
                    ID_BTN_CLEAR => {
                        with_controller_mut(|ctrl| {
                            ctrl.monitor.history.daily.clear();
                            ctrl.monitor.flush_history(&ctrl.history_path);
                        });
                        populate_history_text(hwnd);
                    }
                    ID_BTN_CLOSE => {
                        // SAFETY: Closes dialog on user click.
                        let _ = unsafe { DestroyWindow(hwnd) };
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // SAFETY: Destroys modeless dialog.
                let _ = unsafe { DestroyWindow(hwnd) };
                LRESULT(0)
            }
            WM_DESTROY => {
                HIST_DLG_HWND.with(|cell| cell.set(HWND::default()));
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
pub use win_info_dialogs::{show_history_dialog, show_network_info_dialog};
