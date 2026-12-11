#[cfg(windows)]
mod win_settings_dialog {
    use std::cell::{Cell, RefCell};

    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
    use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED};
    use windows::Win32::UI::WindowsAndMessaging::{
        BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_GROUPBOX, BS_PUSHBUTTON, CS_HREDRAW,
        CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, ES_NUMBER,
        GetDlgItem, GetWindowTextW, HMENU, IDC_ARROW, LoadCursorW, RegisterClassExW, SW_HIDE,
        SW_SHOW, SendMessageW, SetForegroundWindow, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_CLOSE, WM_COMMAND, WM_DESTROY, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD,
        WS_EX_CLIENTEDGE, WS_OVERLAPPED, WS_SYSMENU, WS_VISIBLE,
    };
    use windows::core::PCWSTR;

    use crate::config::{SpeedUnit, TemperatureUnit, autostart};
    use crate::ui::dialogs::helpers::{create_child_control, current_hinstance};
    use crate::ui::dialogs::show_skin_dialog;
    use crate::ui::{apply_settings_to_windows, with_controller, with_controller_mut};
    use crate::win32::to_wide;

    const SETTINGS_CLASS: &str = "TrafficMonitorRSSettingsDlg";

    const ID_TAB_MAIN: usize = 4001;
    const ID_TAB_TASKBAR: usize = 4002;
    const ID_TAB_GENERAL: usize = 4003;

    // Tab 0: Main floating window
    const ID_CHK_FLOAT_VISIBLE: usize = 4101;
    const ID_CHK_FLOAT_MORE: usize = 4102;
    const ID_CHK_FLOAT_TOPMOST: usize = 4103;
    const ID_CHK_FLOAT_PENETRATE: usize = 4104;
    const ID_CHK_FLOAT_LOCK: usize = 4105;
    const ID_CHK_FLOAT_FS_HIDE: usize = 4106;
    const ID_CHK_FLOAT_SNAP: usize = 4107;
    const ID_EDIT_OPACITY: usize = 4108;
    const ID_BTN_OPEN_SKIN: usize = 4109;
    const ID_CHK_BITS_UNIT: usize = 4110;
    const ID_CHK_SHORT_UNIT: usize = 4111;
    const ID_CHK_SWAP_UD: usize = 4112;
    const ID_CHK_SPACE_SEP: usize = 4113;

    // Tab 1: Taskbar window
    const ID_CHK_TB_ENABLED: usize = 4201;
    const ID_CHK_TB_AUTO_THEME: usize = 4202;
    const ID_CHK_TB_TRANSPARENT: usize = 4203;
    const ID_CHK_TB_COLORFUL: usize = 4204;
    const ID_CHK_TB_NET: usize = 4205;
    const ID_CHK_TB_CPU_MEM: usize = 4206;
    const ID_CHK_TB_GPU_DISK: usize = 4207;
    const ID_CHK_TB_TEMP: usize = 4208;
    const ID_CHK_TB_EXTRA_TEMP: usize = 4209;
    const ID_CHK_TB_FREQ_TRAFFIC: usize = 4210;
    const ID_CHK_TB_PLUGINS: usize = 4211;
    const ID_CHK_TB_GRAPH: usize = 4212;
    const ID_CHK_TB_RIGHT_ALIGN: usize = 4213;
    const ID_CHK_TB_HORIZONTAL: usize = 4214;
    const ID_CHK_TB_LEFT: usize = 4215;
    const ID_EDIT_TB_FONT_SIZE: usize = 4216;

    // Tab 2: General
    const ID_CHK_AUTOSTART: usize = 4301;
    const ID_CHK_RECORD_HIST: usize = 4302;
    const ID_CHK_ENABLE_TEMP: usize = 4303;
    const ID_CHK_FAHRENHEIT: usize = 4304;
    const ID_EDIT_INTERVAL: usize = 4305;
    const ID_CHK_ALERT_MEM: usize = 4306;
    const ID_CHK_ALERT_CPU_TEMP: usize = 4307;
    const ID_CHK_ALERT_TRAFFIC: usize = 4308;

    const ID_BTN_OK: usize = 4901;
    const ID_BTN_CANCEL: usize = 4902;
    const ID_BTN_APPLY: usize = 4903;

    #[derive(Default)]
    struct TabPages {
        page_controls: [Vec<HWND>; 3],
        active_tab: usize,
    }

    thread_local! {
        static SETTINGS_HWND: Cell<HWND> = Cell::new(HWND::default());
        static TAB_PAGES: RefCell<TabPages> = RefCell::new(TabPages::default());
    }

    /// Show the 3-tab options dialog modeled directly after TrafficMonitor `option.jpg`.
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
        let title = to_wide("选项设置");
        let hinstance = current_hinstance();
        let icon = with_controller(|c| c.app_icon).unwrap_or_default();

        // SAFETY: Registers window class and constructs 3-tab native Win32 options UI.
        unsafe {
            let cursor = LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(settings_wnd_proc),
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
                530,
                495,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return;
            };

            let btn = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32);
            let chk = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_AUTOCHECKBOX as u32);
            let grp = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_GROUPBOX as u32);
            let lbl = WS_CHILD | WS_VISIBLE;
            let edit = WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(ES_NUMBER as u32);

            // Top 3 classic TrafficMonitor tab buttons: 主窗口设置 | 任务栏窗口设置 | 常规设置
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "主窗口设置",
                btn,
                WINDOW_EX_STYLE(0),
                14,
                10,
                104,
                28,
                ID_TAB_MAIN,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "任务栏窗口设置",
                btn,
                WINDOW_EX_STYLE(0),
                120,
                10,
                124,
                28,
                ID_TAB_TASKBAR,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "常规设置",
                btn,
                WINDOW_EX_STYLE(0),
                246,
                10,
                96,
                28,
                ID_TAB_GENERAL,
            );

            let mut pages: [Vec<HWND>; 3] = [Vec::new(), Vec::new(), Vec::new()];

            // ===== Tab 0: 主窗口设置 =====
            pages[0].push(create_child_control(
                hwnd,
                "BUTTON",
                "外观与皮肤",
                grp,
                WINDOW_EX_STYLE(0),
                14,
                46,
                486,
                104,
                0,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "显示悬浮主窗口",
                28,
                70,
                180,
                ID_CHK_FLOAT_VISIBLE,
                cfg.floating.visible,
                chk,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "显示更多信息 (GPU/硬盘/温度)",
                226,
                70,
                250,
                ID_CHK_FLOAT_MORE,
                cfg.floating.show_more_info,
                chk,
            ));
            pages[0].push(create_child_control(
                hwnd,
                "STATIC",
                "窗口不透明度 (40-255):",
                lbl,
                WINDOW_EX_STYLE(0),
                28,
                106,
                148,
                20,
                0,
            ));
            pages[0].push(create_child_control(
                hwnd,
                "EDIT",
                &cfg.floating.opacity.to_string(),
                edit,
                WS_EX_CLIENTEDGE,
                180,
                103,
                66,
                24,
                ID_EDIT_OPACITY,
            ));
            pages[0].push(create_child_control(
                hwnd,
                "BUTTON",
                "更换皮肤(K)...",
                btn,
                WINDOW_EX_STYLE(0),
                270,
                102,
                124,
                26,
                ID_BTN_OPEN_SKIN,
            ));

            pages[0].push(create_child_control(
                hwnd,
                "BUTTON",
                "窗口行为",
                grp,
                WINDOW_EX_STYLE(0),
                14,
                160,
                486,
                108,
                0,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "总是置顶",
                28,
                184,
                175,
                ID_CHK_FLOAT_TOPMOST,
                cfg.floating.always_on_top,
                chk,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "鼠标穿透",
                226,
                184,
                175,
                ID_CHK_FLOAT_PENETRATE,
                cfg.floating.mouse_penetrate,
                chk,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "锁定窗口位置",
                28,
                212,
                175,
                ID_CHK_FLOAT_LOCK,
                cfg.floating.lock_position,
                chk,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "有程序全屏时自动隐藏",
                226,
                212,
                220,
                ID_CHK_FLOAT_FS_HIDE,
                cfg.floating.hide_on_fullscreen,
                chk,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "贴边自动吸附屏幕边缘",
                28,
                240,
                220,
                ID_CHK_FLOAT_SNAP,
                cfg.floating.snap_to_screen_edge,
                chk,
            ));

            pages[0].push(create_child_control(
                hwnd,
                "BUTTON",
                "网速与单位格式",
                grp,
                WINDOW_EX_STYLE(0),
                14,
                278,
                486,
                110,
                0,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "网速单位使用 b (比特/秒)",
                28,
                304,
                200,
                ID_CHK_BITS_UNIT,
                cfg.general.speed_unit == SpeedUnit::BitsPerSec,
                chk,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "网速显示简洁模式 (K/M/G)",
                246,
                304,
                220,
                ID_CHK_SHORT_UNIT,
                cfg.general.speed_short_mode,
                chk,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "交换上传和下载的位置",
                28,
                334,
                200,
                ID_CHK_SWAP_UD,
                cfg.general.swap_up_down,
                chk,
            ));
            pages[0].push(add_checkbox(
                hwnd,
                "数值和单位用空格分隔",
                246,
                334,
                220,
                ID_CHK_SPACE_SEP,
                cfg.general.separate_value_unit_with_space,
                chk,
            ));

            // ===== Tab 1: 任务栏窗口设置 (matches option.jpg) =====
            pages[1].push(create_child_control(
                hwnd,
                "BUTTON",
                "颜色和字体",
                grp,
                WINDOW_EX_STYLE(0),
                14,
                46,
                486,
                126,
                0,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "启用任务栏窗口显示",
                28,
                70,
                190,
                ID_CHK_TB_ENABLED,
                cfg.taskbar.enabled,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "背景透明 (融入任务栏)",
                240,
                70,
                220,
                ID_CHK_TB_TRANSPARENT,
                cfg.taskbar.transparent_bg,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "自动适应 Windows 深/浅色主题",
                28,
                98,
                220,
                ID_CHK_TB_AUTO_THEME,
                cfg.taskbar.auto_adapt_theme,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "指定每个项目的颜色 (彩色)",
                240,
                98,
                220,
                ID_CHK_TB_COLORFUL,
                cfg.taskbar.colorful_items,
                chk,
            ));
            pages[1].push(create_child_control(
                hwnd,
                "STATIC",
                "字体大小 (9-24):",
                lbl,
                WINDOW_EX_STYLE(0),
                28,
                132,
                114,
                20,
                0,
            ));
            pages[1].push(create_child_control(
                hwnd,
                "EDIT",
                &cfg.taskbar.font_size.to_string(),
                edit,
                WS_EX_CLIENTEDGE,
                146,
                129,
                58,
                24,
                ID_EDIT_TB_FONT_SIZE,
            ));

            pages[1].push(create_child_control(
                hwnd,
                "BUTTON",
                "任务栏显示项目",
                grp,
                WINDOW_EX_STYLE(0),
                14,
                182,
                486,
                112,
                0,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "网速 (上传 / 下载)",
                28,
                206,
                180,
                ID_CHK_TB_NET,
                cfg.taskbar.show_net_speed,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "CPU / 内存利用率",
                240,
                206,
                200,
                ID_CHK_TB_CPU_MEM,
                cfg.taskbar.show_cpu_memory,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "GPU / 硬盘利用率",
                28,
                234,
                180,
                ID_CHK_TB_GPU_DISK,
                cfg.taskbar.show_gpu_disk,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "CPU / GPU 温度",
                240,
                234,
                200,
                ID_CHK_TB_TEMP,
                cfg.taskbar.show_temperatures,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "硬盘 / 主板温度",
                28,
                262,
                180,
                ID_CHK_TB_EXTRA_TEMP,
                cfg.taskbar.show_extra_temps,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "CPU 主频 / 今日流量",
                240,
                262,
                200,
                ID_CHK_TB_FREQ_TRAFFIC,
                cfg.taskbar.show_freq_traffic,
                chk,
            ));

            pages[1].push(create_child_control(
                hwnd,
                "BUTTON",
                "排版与位置",
                grp,
                WINDOW_EX_STYLE(0),
                14,
                304,
                486,
                86,
                0,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "数值右对齐",
                28,
                328,
                140,
                ID_CHK_TB_RIGHT_ALIGN,
                cfg.taskbar.value_right_align,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "水平单行排列",
                180,
                328,
                140,
                ID_CHK_TB_HORIZONTAL,
                cfg.taskbar.horizontal_arrange,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "显示资源占用条",
                336,
                328,
                150,
                ID_CHK_TB_GRAPH,
                cfg.taskbar.show_resource_graph,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "显示在任务栏左侧 (Win11 适用)",
                28,
                356,
                230,
                ID_CHK_TB_LEFT,
                cfg.taskbar.position_on_left,
                chk,
            ));
            pages[1].push(add_checkbox(
                hwnd,
                "显示已加载插件项目",
                276,
                356,
                200,
                ID_CHK_TB_PLUGINS,
                cfg.taskbar.show_plugins,
                chk,
            ));

            // ===== Tab 2: 常规设置 =====
            pages[2].push(create_child_control(
                hwnd,
                "BUTTON",
                "应用与采集设置",
                grp,
                WINDOW_EX_STYLE(0),
                14,
                46,
                486,
                152,
                0,
            ));
            pages[2].push(add_checkbox(
                hwnd,
                "开机时自动运行",
                28,
                72,
                200,
                ID_CHK_AUTOSTART,
                cfg.general.auto_start,
                chk,
            ));
            pages[2].push(add_checkbox(
                hwnd,
                "自动记录每日历史流量",
                246,
                72,
                220,
                ID_CHK_RECORD_HIST,
                cfg.general.record_history,
                chk,
            ));
            pages[2].push(add_checkbox(
                hwnd,
                "启用硬件温度监控",
                28,
                102,
                200,
                ID_CHK_ENABLE_TEMP,
                cfg.general.enable_hardware_temperature,
                chk,
            ));
            pages[2].push(add_checkbox(
                hwnd,
                "温度使用华氏度 (℉)",
                246,
                102,
                220,
                ID_CHK_FAHRENHEIT,
                cfg.general.temperature_unit == TemperatureUnit::Fahrenheit,
                chk,
            ));
            pages[2].push(create_child_control(
                hwnd,
                "STATIC",
                "数据刷新间隔 (ms, 250-5000):",
                lbl,
                WINDOW_EX_STYLE(0),
                28,
                140,
                195,
                20,
                0,
            ));
            pages[2].push(create_child_control(
                hwnd,
                "EDIT",
                &cfg.general.refresh_interval_ms.to_string(),
                edit,
                WS_EX_CLIENTEDGE,
                230,
                137,
                80,
                24,
                ID_EDIT_INTERVAL,
            ));

            pages[2].push(create_child_control(
                hwnd,
                "BUTTON",
                "通知消息",
                grp,
                WINDOW_EX_STYLE(0),
                14,
                210,
                486,
                124,
                0,
            ));
            pages[2].push(add_checkbox(
                hwnd,
                "内存利用率达到 85% 时弹出气泡通知",
                28,
                238,
                360,
                ID_CHK_ALERT_MEM,
                cfg.general.notifications.memory_tip_enable,
                chk,
            ));
            pages[2].push(add_checkbox(
                hwnd,
                "CPU 温度达到 85℃ 时弹出气泡通知",
                28,
                268,
                360,
                ID_CHK_ALERT_CPU_TEMP,
                cfg.general.notifications.cpu_temp_tip_enable,
                chk,
            ));
            pages[2].push(add_checkbox(
                hwnd,
                "今日流量达到 1024 MB 时弹出气泡通知",
                28,
                298,
                360,
                ID_CHK_ALERT_TRAFFIC,
                cfg.general.notifications.traffic_tip_enable,
                chk,
            ));

            // Footer buttons matching original TrafficMonitor: 确定 / 取消 / 应用
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "确定",
                btn,
                WINDOW_EX_STYLE(0),
                220,
                412,
                86,
                30,
                ID_BTN_OK,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "取消",
                btn,
                WINDOW_EX_STYLE(0),
                316,
                412,
                86,
                30,
                ID_BTN_CANCEL,
            );
            let _ = create_child_control(
                hwnd,
                "BUTTON",
                "应用",
                btn,
                WINDOW_EX_STYLE(0),
                412,
                412,
                86,
                30,
                ID_BTN_APPLY,
            );

            TAB_PAGES.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    guard.page_controls = pages;
                    guard.active_tab = 1;
                }
            });
            switch_tab(1); // Open directly on 任务栏窗口设置 (matching option.jpg)

            SETTINGS_HWND.with(|cell| cell.set(hwnd));
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }

    fn switch_tab(tab_index: usize) {
        TAB_PAGES.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                guard.active_tab = tab_index.min(2);
                for (idx, controls) in guard.page_controls.iter().enumerate() {
                    let cmd = if idx == guard.active_tab {
                        SW_SHOW
                    } else {
                        SW_HIDE
                    };
                    for &ctrl in controls {
                        if !ctrl.0.is_null() {
                            // SAFETY: Shows/hides child controls belonging to the active tab page.
                            unsafe {
                                let _ = ShowWindow(ctrl, cmd);
                            }
                        }
                    }
                }
            }
        });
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
    ) -> HWND {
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
                22,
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
        ctrl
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
            ctrl.config.general.separate_value_unit_with_space = is_checked(hwnd, ID_CHK_SPACE_SEP);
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
            ctrl.config.taskbar.transparent_bg = is_checked(hwnd, ID_CHK_TB_TRANSPARENT);
            ctrl.config.taskbar.colorful_items = is_checked(hwnd, ID_CHK_TB_COLORFUL);
            ctrl.config.taskbar.show_net_speed = is_checked(hwnd, ID_CHK_TB_NET);
            ctrl.config.taskbar.show_cpu_memory = is_checked(hwnd, ID_CHK_TB_CPU_MEM);
            ctrl.config.taskbar.show_gpu_disk = is_checked(hwnd, ID_CHK_TB_GPU_DISK);
            ctrl.config.taskbar.show_temperatures = is_checked(hwnd, ID_CHK_TB_TEMP);
            ctrl.config.taskbar.show_extra_temps = is_checked(hwnd, ID_CHK_TB_EXTRA_TEMP);
            ctrl.config.taskbar.show_freq_traffic = is_checked(hwnd, ID_CHK_TB_FREQ_TRAFFIC);
            ctrl.config.taskbar.show_plugins = is_checked(hwnd, ID_CHK_TB_PLUGINS);
            ctrl.config.taskbar.show_resource_graph = is_checked(hwnd, ID_CHK_TB_GRAPH);
            ctrl.config.taskbar.value_right_align = is_checked(hwnd, ID_CHK_TB_RIGHT_ALIGN);
            ctrl.config.taskbar.horizontal_arrange = is_checked(hwnd, ID_CHK_TB_HORIZONTAL);
            ctrl.config.taskbar.position_on_left = is_checked(hwnd, ID_CHK_TB_LEFT);
            ctrl.config.taskbar.font_size = read_u32(
                hwnd,
                ID_EDIT_TB_FONT_SIZE,
                ctrl.config.taskbar.font_size.max(9) as u32,
            )
            .clamp(9, 24) as i32;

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
                match id {
                    ID_TAB_MAIN => switch_tab(0),
                    ID_TAB_TASKBAR => switch_tab(1),
                    ID_TAB_GENERAL => switch_tab(2),
                    ID_BTN_OPEN_SKIN => show_skin_dialog(),
                    ID_BTN_APPLY => save_from_dialog(hwnd),
                    ID_BTN_OK => {
                        save_from_dialog(hwnd);
                        // SAFETY: Closes settings dialog after applying changes.
                        let _ = unsafe { DestroyWindow(hwnd) };
                    }
                    ID_BTN_CANCEL => {
                        // SAFETY: Closes settings dialog without saving.
                        let _ = unsafe { DestroyWindow(hwnd) };
                    }
                    _ => {}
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
                TAB_PAGES.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        *guard = TabPages::default();
                    }
                });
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
