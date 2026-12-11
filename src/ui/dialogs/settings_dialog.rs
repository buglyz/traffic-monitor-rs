#[cfg(windows)]
mod win_settings_dialog {
    use std::cell::Cell;

    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_BTNFACE, HBRUSH};
    use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED};
    use windows::Win32::UI::WindowsAndMessaging::{
        BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW,
        CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, ES_NUMBER, GetDlgItem,
        GetWindowTextW, HMENU, IDC_ARROW, LoadCursorW, RegisterClassExW, SW_SHOW, SendMessageW,
        SetForegroundWindow, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND,
        WM_DESTROY, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_OVERLAPPED,
        WS_SYSMENU, WS_VISIBLE,
    };
    use windows::core::PCWSTR;

    use crate::config::{SpeedUnit, TemperatureUnit, autostart};
    use crate::ui::dialogs::helpers::{create_child_control, current_hinstance};
    use crate::ui::{apply_settings_to_windows, with_controller, with_controller_mut};
    use crate::win32::to_wide;

    const SETTINGS_CLASS: &str = "TrafficMonitorRSSettingsDlg";

    const ID_CHK_AUTOSTART: usize = 4001;
    const ID_CHK_RECORD_HIST: usize = 4002;
    const ID_CHK_BITS_UNIT: usize = 4003;
    const ID_CHK_SHORT_UNIT: usize = 4004;
    const ID_CHK_SWAP_UD: usize = 4005;
    const ID_CHK_FAHRENHEIT: usize = 4006;
    const ID_CHK_ENABLE_TEMP: usize = 4007;
    const ID_EDIT_INTERVAL: usize = 4008;

    const ID_CHK_FLOAT_VISIBLE: usize = 4010;
    const ID_CHK_FLOAT_MORE: usize = 4011;
    const ID_CHK_FLOAT_TOPMOST: usize = 4012;
    const ID_CHK_FLOAT_PENETRATE: usize = 4013;
    const ID_CHK_FLOAT_LOCK: usize = 4014;
    const ID_CHK_FLOAT_FS_HIDE: usize = 4015;
    const ID_CHK_FLOAT_SNAP: usize = 4016;
    const ID_EDIT_OPACITY: usize = 4017;

    const ID_CHK_TB_ENABLED: usize = 4020;
    const ID_CHK_TB_AUTO_THEME: usize = 4021;
    const ID_CHK_TB_NET: usize = 4022;
    const ID_CHK_TB_CPU_MEM: usize = 4023;
    const ID_CHK_TB_GPU_DISK: usize = 4024;
    const ID_CHK_TB_TEMP: usize = 4025;
    const ID_CHK_TB_EXTRA_TEMP: usize = 4026;
    const ID_CHK_TB_PLUGINS: usize = 4027;
    const ID_CHK_TB_GRAPH: usize = 4028;
    const ID_CHK_TB_LEFT: usize = 4029;

    const ID_CHK_ALERT_MEM: usize = 4030;
    const ID_CHK_ALERT_CPU_TEMP: usize = 4031;
    const ID_CHK_ALERT_TRAFFIC: usize = 4032;

    const ID_BTN_SAVE: usize = 4090;
    const ID_BTN_CANCEL: usize = 4091;

    thread_local! {
        static SETTINGS_HWND: Cell<HWND> = Cell::new(HWND::default());
    }

    pub fn show_settings_dialog() {
        let existing = SETTINGS_HWND.with(Cell::get);
        if !existing.0.is_null() {
            // SAFETY: Brings existing settings window to foreground.
            unsafe {
                let _ = ShowWindow(existing, SW_SHOW);
                let _ = SetForegroundWindow(existing);
            }
            return;
        }

        let Some(cfg) = with_controller(|c| c.config.clone()) else {
            return;
        };

        let cls = to_wide(SETTINGS_CLASS);
        let title = to_wide("选项设置 - TrafficMonitor-RS");
        let hinstance = current_hinstance();
        let icon = with_controller(|c| c.app_icon).unwrap_or_default();

        // SAFETY: Registers window class and constructs standard native child controls.
        unsafe {
            let cursor = LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(settings_wnd_proc),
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
                460,
                610,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return;
            };

            let chk = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_AUTOCHECKBOX as u32);
            let lbl = WS_CHILD | WS_VISIBLE;
            let edit = WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(ES_NUMBER as u32);

            // Section 1: General
            let _ = create_child_control(
                hwnd,
                "STATIC",
                "【常规与监控设置】",
                lbl,
                WINDOW_EX_STYLE(0),
                16,
                10,
                200,
                18,
                0,
            );
            add_checkbox(
                hwnd,
                "开机自动启动",
                20,
                32,
                185,
                ID_CHK_AUTOSTART,
                cfg.general.auto_start,
                chk,
            );
            add_checkbox(
                hwnd,
                "记录每日历史流量",
                225,
                32,
                185,
                ID_CHK_RECORD_HIST,
                cfg.general.record_history,
                chk,
            );
            add_checkbox(
                hwnd,
                "使用比特单位 (b/s)",
                20,
                56,
                185,
                ID_CHK_BITS_UNIT,
                cfg.general.speed_unit == SpeedUnit::BitsPerSec,
                chk,
            );
            add_checkbox(
                hwnd,
                "简短单位 (K/M/G)",
                225,
                56,
                185,
                ID_CHK_SHORT_UNIT,
                cfg.general.speed_short_mode,
                chk,
            );
            add_checkbox(
                hwnd,
                "交换上传/下载位置",
                20,
                80,
                185,
                ID_CHK_SWAP_UD,
                cfg.general.swap_up_down,
                chk,
            );
            add_checkbox(
                hwnd,
                "温度使用华氏度 (℉)",
                225,
                80,
                185,
                ID_CHK_FAHRENHEIT,
                cfg.general.temperature_unit == TemperatureUnit::Fahrenheit,
                chk,
            );
            add_checkbox(
                hwnd,
                "启用硬件温度监控",
                20,
                104,
                185,
                ID_CHK_ENABLE_TEMP,
                cfg.general.enable_hardware_temperature,
                chk,
            );

            let _ = create_child_control(
                hwnd,
                "STATIC",
                "刷新间隔 (ms):",
                lbl,
                WINDOW_EX_STYLE(0),
                225,
                106,
                95,
                20,
                0,
            );
            let _ = create_child_control(
                hwnd,
                "EDIT",
                &cfg.general.refresh_interval_ms.to_string(),
                edit,
                WS_EX_CLIENTEDGE,
                326,
                102,
                74,
                22,
                ID_EDIT_INTERVAL,
            );

            // Section 2: Floating window
            let _ = create_child_control(
                hwnd,
                "STATIC",
                "【悬浮主窗口】",
                lbl,
                WINDOW_EX_STYLE(0),
                16,
                140,
                200,
                18,
                0,
            );
            add_checkbox(
                hwnd,
                "显示悬浮主窗口",
                20,
                162,
                185,
                ID_CHK_FLOAT_VISIBLE,
                cfg.floating.visible,
                chk,
            );
            add_checkbox(
                hwnd,
                "展开显示更多硬件信息",
                225,
                162,
                195,
                ID_CHK_FLOAT_MORE,
                cfg.floating.show_more_info,
                chk,
            );
            add_checkbox(
                hwnd,
                "总是置顶",
                20,
                186,
                185,
                ID_CHK_FLOAT_TOPMOST,
                cfg.floating.always_on_top,
                chk,
            );
            add_checkbox(
                hwnd,
                "鼠标穿透",
                225,
                186,
                185,
                ID_CHK_FLOAT_PENETRATE,
                cfg.floating.mouse_penetrate,
                chk,
            );
            add_checkbox(
                hwnd,
                "锁定窗口位置",
                20,
                210,
                185,
                ID_CHK_FLOAT_LOCK,
                cfg.floating.lock_position,
                chk,
            );
            add_checkbox(
                hwnd,
                "全屏时自动隐藏",
                225,
                210,
                185,
                ID_CHK_FLOAT_FS_HIDE,
                cfg.floating.hide_on_fullscreen,
                chk,
            );
            add_checkbox(
                hwnd,
                "贴边自动吸附屏幕边缘",
                20,
                234,
                185,
                ID_CHK_FLOAT_SNAP,
                cfg.floating.snap_to_screen_edge,
                chk,
            );

            let _ = create_child_control(
                hwnd,
                "STATIC",
                "不透明度 (40-255):",
                lbl,
                WINDOW_EX_STYLE(0),
                225,
                236,
                110,
                20,
                0,
            );
            let _ = create_child_control(
                hwnd,
                "EDIT",
                &cfg.floating.opacity.to_string(),
                edit,
                WS_EX_CLIENTEDGE,
                340,
                232,
                60,
                22,
                ID_EDIT_OPACITY,
            );

            // Section 3: Taskbar widget
            let _ = create_child_control(
                hwnd,
                "STATIC",
                "【任务栏嵌入窗口】",
                lbl,
                WINDOW_EX_STYLE(0),
                16,
                270,
                220,
                18,
                0,
            );
            add_checkbox(
                hwnd,
                "启用任务栏监控显示",
                20,
                292,
                185,
                ID_CHK_TB_ENABLED,
                cfg.taskbar.enabled,
                chk,
            );
            add_checkbox(
                hwnd,
                "自动适配深浅色主题",
                225,
                292,
                185,
                ID_CHK_TB_AUTO_THEME,
                cfg.taskbar.auto_adapt_theme,
                chk,
            );
            add_checkbox(
                hwnd,
                "显示网速 (上传/下载)",
                20,
                316,
                185,
                ID_CHK_TB_NET,
                cfg.taskbar.show_net_speed,
                chk,
            );
            add_checkbox(
                hwnd,
                "显示 CPU / 内存占用",
                225,
                316,
                185,
                ID_CHK_TB_CPU_MEM,
                cfg.taskbar.show_cpu_memory,
                chk,
            );
            add_checkbox(
                hwnd,
                "显示 GPU / 硬盘占用",
                20,
                340,
                185,
                ID_CHK_TB_GPU_DISK,
                cfg.taskbar.show_gpu_disk,
                chk,
            );
            add_checkbox(
                hwnd,
                "显示 CPU / GPU 温度",
                225,
                340,
                185,
                ID_CHK_TB_TEMP,
                cfg.taskbar.show_temperatures,
                chk,
            );
            add_checkbox(
                hwnd,
                "显示硬盘 / 主板温度",
                20,
                364,
                185,
                ID_CHK_TB_EXTRA_TEMP,
                cfg.taskbar.show_extra_temps,
                chk,
            );
            add_checkbox(
                hwnd,
                "显示已加载插件项目",
                225,
                364,
                185,
                ID_CHK_TB_PLUGINS,
                cfg.taskbar.show_plugins,
                chk,
            );
            add_checkbox(
                hwnd,
                "显示资源占用进度条",
                20,
                388,
                185,
                ID_CHK_TB_GRAPH,
                cfg.taskbar.show_resource_graph,
                chk,
            );
            add_checkbox(
                hwnd,
                "靠任务栏左侧显示",
                225,
                388,
                185,
                ID_CHK_TB_LEFT,
                cfg.taskbar.position_on_left,
                chk,
            );

            // Section 4: Threshold alerts
            let _ = create_child_control(
                hwnd,
                "STATIC",
                "【超限提醒通知】",
                lbl,
                WINDOW_EX_STYLE(0),
                16,
                424,
                220,
                18,
                0,
            );
            add_checkbox(
                hwnd,
                "内存 >= 85% 气泡提醒",
                20,
                446,
                185,
                ID_CHK_ALERT_MEM,
                cfg.general.notifications.memory_tip_enable,
                chk,
            );
            add_checkbox(
                hwnd,
                "CPU >= 85℃ 气泡提醒",
                225,
                446,
                185,
                ID_CHK_ALERT_CPU_TEMP,
                cfg.general.notifications.cpu_temp_tip_enable,
                chk,
            );
            add_checkbox(
                hwnd,
                "今日流量 >= 1GB 提醒",
                20,
                470,
                185,
                ID_CHK_ALERT_TRAFFIC,
                cfg.general.notifications.traffic_tip_enable,
                chk,
            );

            // Footer buttons
            let btn_style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32);
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "保存并应用",
                btn_style,
                WINDOW_EX_STYLE(0),
                232,
                520,
                96,
                30,
                ID_BTN_SAVE,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "取消",
                btn_style,
                WINDOW_EX_STYLE(0),
                340,
                520,
                84,
                30,
                ID_BTN_CANCEL,
            );

            SETTINGS_HWND.with(|cell| cell.set(hwnd));
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn add_checkbox(
        parent: HWND,
        label: &str,
        x: i32,
        y: i32,
        w: i32,
        id: usize,
        checked: bool,
        style: WINDOW_STYLE,
    ) {
        // SAFETY: Creates checkbox child control and sets initial check state.
        let ctrl = unsafe {
            create_child_control(
                parent,
                "BUTTON",
                label,
                style,
                WINDOW_EX_STYLE(0),
                x,
                y,
                w,
                20,
                id,
            )
        };
        if !ctrl.0.is_null() {
            let state = if checked {
                BST_CHECKED.0
            } else {
                BST_UNCHECKED.0
            };
            // SAFETY: Sends `BM_SETCHECK` to the newly created checkbox.
            let _ = unsafe { SendMessageW(ctrl, BM_SETCHECK, WPARAM(state as usize), LPARAM(0)) };
        }
    }

    fn is_checked(parent: HWND, id: usize) -> bool {
        // SAFETY: Queries check state from child checkbox control.
        unsafe {
            let Ok(ctrl) = GetDlgItem(parent, id as i32) else {
                return false;
            };
            SendMessageW(ctrl, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 as u32 == BST_CHECKED.0
        }
    }

    fn read_u32(parent: HWND, id: usize, fallback: u32) -> u32 {
        // SAFETY: Reads UTF-16 text from child EDIT control into fixed stack buffer.
        unsafe {
            let Ok(ctrl) = GetDlgItem(parent, id as i32) else {
                return fallback;
            };
            let mut buf = [0u16; 32];
            let len = GetWindowTextW(ctrl, &mut buf);
            if len <= 0 {
                return fallback;
            }
            String::from_utf16_lossy(&buf[..len as usize])
                .trim()
                .parse::<u32>()
                .unwrap_or(fallback)
        }
    }

    fn save_from_dialog(hwnd: HWND) {
        let auto_start_req = is_checked(hwnd, ID_CHK_AUTOSTART);
        let auto_start_ok = autostart::set_auto_start(auto_start_req).is_ok();

        with_controller_mut(|ctrl| {
            if auto_start_ok {
                ctrl.config.general.auto_start = auto_start_req;
            }
            ctrl.config.general.record_history = is_checked(hwnd, ID_CHK_RECORD_HIST);
            ctrl.config.general.speed_unit = if is_checked(hwnd, ID_CHK_BITS_UNIT) {
                SpeedUnit::BitsPerSec
            } else {
                SpeedUnit::BytesPerSec
            };
            ctrl.config.general.speed_short_mode = is_checked(hwnd, ID_CHK_SHORT_UNIT);
            ctrl.config.general.swap_up_down = is_checked(hwnd, ID_CHK_SWAP_UD);
            ctrl.config.general.temperature_unit = if is_checked(hwnd, ID_CHK_FAHRENHEIT) {
                TemperatureUnit::Fahrenheit
            } else {
                TemperatureUnit::Celsius
            };
            ctrl.config.general.enable_hardware_temperature = is_checked(hwnd, ID_CHK_ENABLE_TEMP);
            ctrl.config.general.refresh_interval_ms = read_u32(
                hwnd,
                ID_EDIT_INTERVAL,
                ctrl.config.general.refresh_interval_ms,
            );

            ctrl.config.floating.visible = is_checked(hwnd, ID_CHK_FLOAT_VISIBLE);
            ctrl.config.floating.show_more_info = is_checked(hwnd, ID_CHK_FLOAT_MORE);
            ctrl.config.floating.always_on_top = is_checked(hwnd, ID_CHK_FLOAT_TOPMOST);
            ctrl.config.floating.mouse_penetrate = is_checked(hwnd, ID_CHK_FLOAT_PENETRATE);
            ctrl.config.floating.lock_position = is_checked(hwnd, ID_CHK_FLOAT_LOCK);
            ctrl.config.floating.hide_on_fullscreen = is_checked(hwnd, ID_CHK_FLOAT_FS_HIDE);
            ctrl.config.floating.snap_to_screen_edge = is_checked(hwnd, ID_CHK_FLOAT_SNAP);
            ctrl.config.floating.opacity = read_u32(
                hwnd,
                ID_EDIT_OPACITY,
                u32::from(ctrl.config.floating.opacity),
            )
            .clamp(40, 255) as u8;

            ctrl.config.taskbar.enabled = is_checked(hwnd, ID_CHK_TB_ENABLED);
            ctrl.config.taskbar.auto_adapt_theme = is_checked(hwnd, ID_CHK_TB_AUTO_THEME);
            ctrl.config.taskbar.show_net_speed = is_checked(hwnd, ID_CHK_TB_NET);
            ctrl.config.taskbar.show_cpu_memory = is_checked(hwnd, ID_CHK_TB_CPU_MEM);
            ctrl.config.taskbar.show_gpu_disk = is_checked(hwnd, ID_CHK_TB_GPU_DISK);
            ctrl.config.taskbar.show_temperatures = is_checked(hwnd, ID_CHK_TB_TEMP);
            ctrl.config.taskbar.show_extra_temps = is_checked(hwnd, ID_CHK_TB_EXTRA_TEMP);
            ctrl.config.taskbar.show_plugins = is_checked(hwnd, ID_CHK_TB_PLUGINS);
            ctrl.config.taskbar.show_resource_graph = is_checked(hwnd, ID_CHK_TB_GRAPH);
            ctrl.config.taskbar.position_on_left = is_checked(hwnd, ID_CHK_TB_LEFT);

            ctrl.config.general.notifications.memory_tip_enable =
                is_checked(hwnd, ID_CHK_ALERT_MEM);
            ctrl.config.general.notifications.cpu_temp_tip_enable =
                is_checked(hwnd, ID_CHK_ALERT_CPU_TEMP);
            ctrl.config.general.notifications.traffic_tip_enable =
                is_checked(hwnd, ID_CHK_ALERT_TRAFFIC);

            ctrl.config.sanitize();
            ctrl.save_config();
        });

        apply_settings_to_windows();
    }

    unsafe extern "system" fn settings_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let id = wparam.0 & 0xFFFF;
                if id == ID_BTN_SAVE {
                    save_from_dialog(hwnd);
                    // SAFETY: Closes settings dialog after applying changes.
                    let _ = unsafe { DestroyWindow(hwnd) };
                } else if id == ID_BTN_CANCEL {
                    // SAFETY: Closes settings dialog without saving.
                    let _ = unsafe { DestroyWindow(hwnd) };
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // SAFETY: Destroys modeless settings dialog.
                let _ = unsafe { DestroyWindow(hwnd) };
                LRESULT(0)
            }
            WM_DESTROY => {
                SETTINGS_HWND.with(|cell| cell.set(HWND::default()));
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
pub use win_settings_dialog::show_settings_dialog;
