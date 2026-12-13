pub mod d2d_text;
pub mod dialogs;
pub mod floating_wnd;
pub mod render;
pub mod taskbar_layout;
pub mod taskbar_wnd;
pub mod tray;

#[cfg(windows)]
mod app {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::time::Instant;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Controls::{
        ICC_LISTVIEW_CLASSES, ICC_STANDARD_CLASSES, ICC_TAB_CLASSES, INITCOMMONCONTROLSEX,
        InitCommonControlsEx,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
        MB_ICONINFORMATION, MB_OK, MSG, MessageBoxW, PostQuitMessage, RegisterClassW,
        RegisterWindowMessageW, SetTimer, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE, WM_LBUTTONDBLCLK, WM_RBUTTONUP, WM_SETTINGCHANGE,
        WM_TIMER, WNDCLASSW,
    };
    use windows::core::PCWSTR;

    use crate::config::{AdapterSelection, AppConfig, DoubleClickAction, autostart};
    use crate::error::AppResult;
    use crate::i18n::{init_language, load_text};
    use crate::monitor::SystemMonitor;
    use crate::monitor::format::{format_bytes, format_speed};
    use crate::plugin::PluginManager;
    use crate::resource::{
        ID_ALOW_OUT_OF_BORDER, ID_ALWAYS_ON_TOP, ID_APP_ABOUT, ID_APP_EXIT, ID_CHANGE_NOTIFY_ICON,
        ID_CHANGE_SKIN, ID_CHECK_UPDATE, ID_DISPLAY_SETTINGS, ID_FREQUENTY_ASKED_QUESTIONS,
        ID_HELP, ID_LOCK_WINDOW_POS, ID_MOUSE_PENETRATE, ID_NETWORK_INFO, ID_OPEN_TASK_MANAGER,
        ID_OPTIONS, ID_OPTIONS2, ID_PLUGIN_MANAGE, ID_REFRESH_CONNECTION_LIST,
        ID_SELECT_ALL_CONNECTION, ID_SELETE_CONNECTION, ID_SHOW_CPU_MEMORY, ID_SHOW_MAIN_WND,
        ID_SHOW_TASK_BAR_WND, ID_TRAFFIC_HISTORY, ID_TRANSPARENCY_40, ID_TRANSPARENCY_60,
        ID_TRANSPARENCY_80, ID_TRANSPARENCY_100, ID_UPDATE_LOG,
    };
    use crate::skin::{SkinFile, load_skin_by_name};
    use crate::ui::dialogs::{
        show_about_dialog, show_history_dialog, show_icon_select_dialog, show_network_info_dialog,
        show_options_dialog, show_plugin_manager_dialog, show_set_item_order_dialog,
        show_skin_dialog,
    };
    use crate::ui::floating_wnd::{
        FloatingWindow, WM_FLOATING_DBLCLK, WM_FLOATING_MOVED, WM_FLOATING_PLUGIN_CLICK,
        WM_FLOATING_RCLICK,
    };
    use crate::ui::taskbar_wnd::{
        TaskbarWindow, WM_TASKBAR_DBLCLK, WM_TASKBAR_PLUGIN_CLICK, WM_TASKBAR_RCLICK,
    };
    use crate::ui::tray::{
        CMD_ADAPTER_BASE, CMD_ADAPTER_MAX, CMD_PLUGIN_CMD_BASE, CMD_PLUGIN_CMD_MAX,
        CMD_PLUGIN_CTX_DETAIL, CMD_PLUGIN_CTX_OPTIONS, TrayIcon, WM_TRAY_CALLBACK,
        show_main_context_menu, show_taskbar_context_menu,
    };
    use crate::win32::{
        current_module, get_window_dpi, is_foreground_fullscreen, is_system_light_theme,
        open_task_manager, open_url_or_file, to_wide, trim_working_set, windows_theme_color,
    };

    const CONTROLLER_CLASS: &str = "TrafficMonitorRsController";
    const REFRESH_TIMER_ID: usize = 1;

    #[derive(Default)]
    struct AlertState {
        traffic_notified: bool,
        mem_notified_at: Option<Instant>,
        cpu_temp_notified_at: Option<Instant>,
        gpu_temp_notified_at: Option<Instant>,
        hdd_temp_notified_at: Option<Instant>,
        mbd_temp_notified_at: Option<Instant>,
    }

    struct AppController {
        hwnd: HWND,
        config_path: PathBuf,
        history_path: PathBuf,
        cfg: AppConfig,
        skin: SkinFile,
        monitor: SystemMonitor,
        plugins: PluginManager,
        floating: Option<FloatingWindow>,
        taskbar: Option<TaskbarWindow>,
        tray: Option<TrayIcon>,
        started_at: Instant,
        last_light_theme: bool,
        taskbar_created_msg: u32,
        last_context_plugin: Option<String>,
        alerts: AlertState,
    }

    thread_local! {
        static APP: RefCell<Option<AppController>> = const { RefCell::new(None) };
    }

    pub fn run_app(mut cfg: AppConfig) -> AppResult<()> {
        init_common_controls();
        init_language(&AppConfig::language_dir(), &cfg.general.language_bcp47);

        let hinst = current_module();
        let class_w = to_wide(CONTROLLER_CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(controller_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        // SAFETY: Registering hidden controller window class.
        unsafe {
            let _ = RegisterClassW(&wc);
        }

        let title_w = to_wide("TrafficMonitorRS");
        // SAFETY: Creating hidden message-only controller window.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                hinst,
                None,
            )
        }
        .map_err(|e| crate::error::AppError::Win32(e.to_string()))?;

        let taskbar_created_w = to_wide("TaskbarCreated");
        // SAFETY: Registering Explorer taskbar recreation broadcast message.
        let taskbar_created_msg =
            unsafe { RegisterWindowMessageW(PCWSTR(taskbar_created_w.as_ptr())) };

        let light = is_system_light_theme();
        if cfg.taskbar.auto_adapt_light_theme {
            let preset_idx = if light {
                cfg.taskbar.light_default_style
            } else {
                cfg.taskbar.dark_default_style
            };
            cfg.taskbar.apply_preset(preset_idx);
        }
        if cfg.floating.skin_auto_adapt {
            cfg.floating.skin_name = if light {
                cfg.floating.skin_name_light_mode.clone()
            } else {
                cfg.floating.skin_name_dark_mode.clone()
            };
        }

        let skin = load_skin_by_name(&AppConfig::skins_dir(), &cfg.floating.skin_name);
        let config_path = AppConfig::config_path();
        let history_path = AppConfig::history_path();
        let monitor = SystemMonitor::new(&history_path, &cfg);

        let plugin_cfg_dir = AppConfig::plugin_config_dir();
        let mut plugins = PluginManager::new(&plugin_cfg_dir);
        plugins.load_plugins(
            &AppConfig::plugins_dir(),
            &plugin_cfg_dir,
            &cfg.general.disabled_plugins,
        );

        let floating = FloatingWindow::create(hwnd, &cfg, &skin);
        let taskbar = TaskbarWindow::create(hwnd, &cfg);
        let tray = Some(TrayIcon::new(hwnd, &cfg));

        let mut controller = AppController {
            hwnd,
            config_path,
            history_path,
            cfg,
            skin,
            monitor,
            plugins,
            floating,
            taskbar,
            tray,
            started_at: Instant::now(),
            last_light_theme: light,
            taskbar_created_msg,
            last_context_plugin: None,
            alerts: AlertState::default(),
        };
        controller.tick_and_render();
        trim_working_set();

        let interval = controller.cfg.general.refresh_interval_ms;
        APP.with(|cell| *cell.borrow_mut() = Some(controller));

        // SAFETY: Starting periodic monitor timer.
        unsafe {
            let _ = SetTimer(hwnd, REFRESH_TIMER_ID, interval, None);
        }

        // Standard Win32 message loop
        let mut msg = MSG::default();
        // SAFETY: Main thread message pump.
        unsafe {
            while GetMessageW(&mut msg, HWND::default(), 0, 0).into() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = KillTimer(hwnd, REFRESH_TIMER_ID);
            let _ = DestroyWindow(hwnd);
        }

        APP.with(|cell| {
            if let Some(mut app) = cell.borrow_mut().take() {
                app.monitor.flush_history(&app.history_path);
                let _ = app.cfg.save_to(&app.config_path);
            }
        });
        Ok(())
    }

    fn init_common_controls() {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_TAB_CLASSES | ICC_STANDARD_CLASSES,
        };
        // SAFETY: Initializing Win32 Common Controls v6.
        unsafe {
            let _ = InitCommonControlsEx(&icc);
        }
    }

    impl AppController {
        fn tick_and_render(&mut self) {
            self.check_theme_change();
            let snap = self.monitor.tick(&self.cfg, &self.history_path).clone();

            let main_hwnd = self
                .floating
                .as_ref()
                .map(|w| w.hwnd().0)
                .unwrap_or(std::ptr::null_mut());
            let tb_hwnd = self
                .taskbar
                .as_ref()
                .map(|w| w.hwnd().0)
                .unwrap_or(std::ptr::null_mut());
            let dpi = self
                .floating
                .as_ref()
                .map(|w| get_window_dpi(w.hwnd()))
                .unwrap_or(96);
            self.plugins.tick_all(
                &snap,
                &self.cfg,
                main_hwnd,
                tb_hwnd,
                dpi,
                windows_theme_color(),
            );

            if let Some(fl) = self.floating.as_mut() {
                if self.cfg.floating.hide_on_fullscreen {
                    let fs = is_foreground_fullscreen(fl.hwnd());
                    fl.set_fullscreen_hidden(fs, &self.cfg);
                } else {
                    fl.set_fullscreen_hidden(false, &self.cfg);
                }
                fl.render(&self.cfg, &snap, &self.skin, &self.plugins);
            }

            if let Some(tb) = self.taskbar.as_mut() {
                tb.render(&self.cfg, &snap, &self.plugins);
            }

            if let Some(tray) = self.tray.as_ref() {
                let unit = self.cfg.floating.public.speed_unit_base();
                let tip = format!(
                    "TrafficMonitor\n↑ {}  ↓ {}\nCPU {:.0}%  内存 {:.0}%",
                    format_speed(snap.up_speed_bps, unit, false),
                    format_speed(snap.down_speed_bps, unit, false),
                    snap.system.cpu_percent,
                    snap.system.memory_percent
                );
                tray.update_tooltip(&tip);
            }

            self.check_notifications(&snap);
        }

        fn check_theme_change(&mut self) {
            let light = is_system_light_theme();
            if light == self.last_light_theme {
                return;
            }
            self.last_light_theme = light;

            if self.cfg.taskbar.auto_adapt_light_theme {
                let idx = if light {
                    self.cfg.taskbar.light_default_style
                } else {
                    self.cfg.taskbar.dark_default_style
                };
                self.cfg.taskbar.apply_preset(idx);
            }
            if self.cfg.floating.skin_auto_adapt {
                let target = if light {
                    self.cfg.floating.skin_name_light_mode.clone()
                } else {
                    self.cfg.floating.skin_name_dark_mode.clone()
                };
                self.skin = load_skin_by_name(&AppConfig::skins_dir(), &target);
                self.skin.apply_defaults_to_floating(&mut self.cfg.floating);
                if let Some(fl) = self.floating.as_mut() {
                    fl.apply_style(&self.cfg, &self.skin);
                }
            }
            if let Some(tray) = self.tray.as_mut() {
                tray.refresh_icon(&self.cfg);
            }
        }

        fn check_notifications(&mut self, snap: &crate::monitor::MonitorSnapshot) {
            let Some(tray) = self.tray.as_ref() else {
                return;
            };
            let n = &self.cfg.general.notifications;
            let title = load_text("IDS_NOTIFY");
            let now = Instant::now();
            let cooldown = std::time::Duration::from_secs(300);

            if n.traffic_tip_enable && !self.alerts.traffic_notified {
                let used_mb = snap.traffic_summary.today.total_bytes() / (1024 * 1024);
                if used_mb >= n.traffic_tip_mb() {
                    self.alerts.traffic_notified = true;
                    tray.show_balloon(
                        &title,
                        &format!(
                            "{} {}",
                            load_text("IDS_TODAY_TRAFFIC_EXCEED"),
                            format_bytes(snap.traffic_summary.today.total_bytes())
                        ),
                    );
                }
            }

            if n.memory_tip_enable
                && snap.system.memory_percent >= f32::from(n.memory_tip_percent)
                && self
                    .alerts
                    .mem_notified_at
                    .is_none_or(|t| now.duration_since(t) >= cooldown)
            {
                self.alerts.mem_notified_at = Some(now);
                tray.show_balloon(
                    &title,
                    &format!(
                        "{} {:.0}%",
                        load_text("IDS_MEMORY_UDAGE_EXCEED"),
                        snap.system.memory_percent
                    ),
                );
            }

            let temp_checks = [
                (
                    n.cpu_temp_tip_enable,
                    snap.temperatures.cpu_c,
                    n.cpu_temp_tip_celsius,
                    &mut self.alerts.cpu_temp_notified_at,
                    "CPU",
                ),
                (
                    n.gpu_temp_tip_enable,
                    snap.temperatures.gpu_c,
                    n.gpu_temp_tip_celsius,
                    &mut self.alerts.gpu_temp_notified_at,
                    "GPU",
                ),
                (
                    n.hdd_temp_tip_enable,
                    snap.temperatures.hdd_c,
                    n.hdd_temp_tip_celsius,
                    &mut self.alerts.hdd_temp_notified_at,
                    "硬盘",
                ),
                (
                    n.mainboard_temp_tip_enable,
                    snap.temperatures.mainboard_c,
                    n.mainboard_temp_tip_celsius,
                    &mut self.alerts.mbd_temp_notified_at,
                    "主板",
                ),
            ];
            for (en, val, limit, last_at, name) in temp_checks {
                if en
                    && let Some(c) = val
                    && c >= f32::from(limit)
                    && last_at.is_none_or(|t| now.duration_since(t) >= cooldown)
                {
                    *last_at = Some(now);
                    tray.show_balloon(&title, &format!("{name} 温度已达到 {c:.0} °C"));
                }
            }
        }

        fn apply_config_and_save(&mut self) {
            self.cfg.sanitize();
            if self.cfg.taskbar.auto_adapt_light_theme && self.cfg.taskbar.auto_save_color_to_preset
            {
                let idx = if is_system_light_theme() {
                    self.cfg.taskbar.light_default_style
                } else {
                    self.cfg.taskbar.dark_default_style
                };
                self.cfg.taskbar.save_current_to_preset(idx);
            }
            let _ = autostart::set_auto_start(self.cfg.general.auto_start);
            let _ = self.cfg.save_to(&self.config_path);

            if let Some(fl) = self.floating.as_mut() {
                fl.apply_style(&self.cfg, &self.skin);
            }
            if let Some(tb) = self.taskbar.as_mut() {
                tb.attach_to_taskbar(&self.cfg);
            }
            if let Some(tray) = self.tray.as_mut() {
                tray.set_visible(self.cfg.general.show_notify_icon, "TrafficMonitor");
                tray.refresh_icon(&self.cfg);
            }
            // SAFETY: Refreshing timer interval on config update.
            unsafe {
                let _ = SetTimer(
                    self.hwnd,
                    REFRESH_TIMER_ID,
                    self.cfg.general.refresh_interval_ms,
                    None,
                );
            }
            self.tick_and_render();
        }

        fn execute_double_click(&mut self, action: DoubleClickAction, exe: &str) {
            match action {
                DoubleClickAction::ConnectionInfo => {
                    self.handle_command(u32::from(ID_NETWORK_INFO))
                }
                DoubleClickAction::HistoryTraffic => {
                    self.handle_command(u32::from(ID_TRAFFIC_HISTORY))
                }
                DoubleClickAction::ShowMoreInfo => {
                    self.handle_command(u32::from(ID_SHOW_CPU_MEMORY))
                }
                DoubleClickAction::Options => self.handle_command(u32::from(ID_OPTIONS)),
                DoubleClickAction::TaskManager => open_task_manager(),
                DoubleClickAction::SpecificApp => open_url_or_file(exe),
                DoubleClickAction::ChangeSkin => self.handle_command(u32::from(ID_CHANGE_SKIN)),
                DoubleClickAction::None => {}
            }
        }

        fn handle_command(&mut self, cmd: u32) {
            // Dynamic adapter selection
            if (CMD_ADAPTER_BASE..=CMD_ADAPTER_MAX).contains(&cmd) {
                let idx = (cmd - CMD_ADAPTER_BASE) as usize;
                if let Some(ad) = self.monitor.latest.adapters.get(idx) {
                    self.cfg.general.adapter = AdapterSelection::Specific {
                        luid: ad.luid,
                        name: ad.alias.clone(),
                    };
                    self.apply_config_and_save();
                }
                return;
            }

            // Dynamic plugin commands
            if (CMD_PLUGIN_CMD_BASE..=CMD_PLUGIN_CMD_MAX).contains(&cmd) {
                let c_idx = (cmd - CMD_PLUGIN_CMD_BASE) as i32;
                if let Some(pid) = self.last_context_plugin.clone() {
                    self.plugins
                        .invoke_command_by_item_id(&pid, c_idx, self.hwnd.0);
                    self.tick_and_render();
                }
                return;
            }

            if cmd == CMD_PLUGIN_CTX_OPTIONS {
                if let Some(pid) = self.last_context_plugin.clone()
                    && self
                        .plugins
                        .show_options_by_item_id(&pid, self.hwnd.0)
                        .unwrap_or(false)
                {
                    self.tick_and_render();
                }
                return;
            }

            if cmd == CMD_PLUGIN_CTX_DETAIL {
                if let Some(pid) = self.last_context_plugin.clone()
                    && let Some(idx) = self.plugins.plugin_index_by_item_id(&pid)
                    && let Some(p) = self.plugins.plugins.get(idx)
                {
                    let info = format!(
                        "名称: {}\n文件: {}\nAPI: v{}\n作者: {}\n版本: {}\n描述: {}",
                        p.display_name(),
                        p.file_name,
                        p.api_version,
                        p.metadata.author,
                        p.metadata.version,
                        p.metadata.description
                    );
                    let m = to_wide(&info);
                    let t = to_wide(&load_text("IDS_PLUGIN_INFO"));
                    // SAFETY: Showing plugin metadata message box.
                    unsafe {
                        let _ = MessageBoxW(
                            self.hwnd,
                            PCWSTR(m.as_ptr()),
                            PCWSTR(t.as_ptr()),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                }
                return;
            }

            match cmd as u16 {
                ID_SELETE_CONNECTION => {
                    self.cfg.general.adapter = AdapterSelection::Auto;
                    self.apply_config_and_save();
                }
                ID_SELECT_ALL_CONNECTION => {
                    self.cfg.general.adapter = AdapterSelection::All;
                    self.apply_config_and_save();
                }
                ID_REFRESH_CONNECTION_LIST => {
                    self.tick_and_render();
                }
                ID_NETWORK_INFO => {
                    let active_luid = match &self.cfg.general.adapter {
                        AdapterSelection::Specific { luid, .. } => Some(*luid),
                        _ => None,
                    };
                    show_network_info_dialog(
                        self.hwnd,
                        &self.monitor.latest.adapters,
                        active_luid,
                        self.started_at.elapsed().as_secs(),
                    );
                    trim_working_set();
                }
                ID_ALWAYS_ON_TOP => {
                    self.cfg.floating.always_on_top = !self.cfg.floating.always_on_top;
                    self.apply_config_and_save();
                }
                ID_MOUSE_PENETRATE => {
                    self.cfg.floating.mouse_penetrate = !self.cfg.floating.mouse_penetrate;
                    self.apply_config_and_save();
                }
                ID_LOCK_WINDOW_POS => {
                    self.cfg.floating.lock_position = !self.cfg.floating.lock_position;
                    self.apply_config_and_save();
                }
                ID_SHOW_CPU_MEMORY => {
                    self.cfg.floating.show_more_info = !self.cfg.floating.show_more_info;
                    self.apply_config_and_save();
                }
                ID_SHOW_TASK_BAR_WND => {
                    self.cfg.taskbar.enabled = !self.cfg.taskbar.enabled;
                    self.apply_config_and_save();
                }
                ID_SHOW_MAIN_WND => {
                    self.cfg.floating.visible = !self.cfg.floating.visible;
                    self.apply_config_and_save();
                }
                ID_ALOW_OUT_OF_BORDER => {
                    self.cfg.floating.allow_out_of_border = !self.cfg.floating.allow_out_of_border;
                    self.apply_config_and_save();
                }
                ID_TRANSPARENCY_100 => {
                    self.cfg.floating.transparency_percent = 100;
                    self.apply_config_and_save();
                }
                ID_TRANSPARENCY_80 => {
                    self.cfg.floating.transparency_percent = 80;
                    self.apply_config_and_save();
                }
                ID_TRANSPARENCY_60 => {
                    self.cfg.floating.transparency_percent = 60;
                    self.apply_config_and_save();
                }
                ID_TRANSPARENCY_40 => {
                    self.cfg.floating.transparency_percent = 40;
                    self.apply_config_and_save();
                }
                ID_CHANGE_SKIN => {
                    if let Some(new_skin) = show_skin_dialog(self.hwnd, &mut self.cfg) {
                        self.skin = new_skin;
                        self.apply_config_and_save();
                    }
                    trim_working_set();
                }
                ID_CHANGE_NOTIFY_ICON => {
                    if show_icon_select_dialog(self.hwnd, &mut self.cfg) {
                        self.apply_config_and_save();
                    }
                    trim_working_set();
                }
                ID_TRAFFIC_HISTORY => {
                    show_history_dialog(self.hwnd, &self.monitor.history);
                    trim_working_set();
                }
                ID_PLUGIN_MANAGE => {
                    show_plugin_manager_dialog(self.hwnd, &self.plugins);
                    self.tick_and_render();
                    trim_working_set();
                }
                ID_DISPLAY_SETTINGS => {
                    let pitems: Vec<(String, String)> = self
                        .plugins
                        .items
                        .iter()
                        .map(|i| (i.item_id.clone(), i.item_name.clone()))
                        .collect();
                    if show_set_item_order_dialog(self.hwnd, &mut self.cfg, &pitems) {
                        self.apply_config_and_save();
                    }
                    trim_working_set();
                }
                ID_OPTIONS | ID_OPTIONS2 => {
                    let init_tab = if cmd as u16 == ID_OPTIONS2 { 1 } else { 0 };
                    let pitems: Vec<(String, String)> = self
                        .plugins
                        .items
                        .iter()
                        .map(|i| (i.item_id.clone(), i.item_name.clone()))
                        .collect();
                    let adapter_names: Vec<String> = self
                        .monitor
                        .latest
                        .adapters
                        .iter()
                        .map(|a| a.description.clone())
                        .collect();
                    if show_options_dialog(
                        self.hwnd,
                        &mut self.cfg,
                        &self.skin,
                        &pitems,
                        &adapter_names,
                        init_tab,
                    ) {
                        self.apply_config_and_save();
                    }
                    trim_working_set();
                }
                ID_OPEN_TASK_MANAGER => open_task_manager(),
                ID_HELP => open_url_or_file(
                    "https://github.com/zhongyang219/TrafficMonitor/blob/master/Help.md",
                ),
                ID_FREQUENTY_ASKED_QUESTIONS => {
                    open_url_or_file("https://github.com/zhongyang219/TrafficMonitor/wiki")
                }
                ID_UPDATE_LOG => open_url_or_file(
                    "https://github.com/zhongyang219/TrafficMonitor/blob/master/UpdateLog/update_log.md",
                ),
                ID_CHECK_UPDATE => {
                    open_url_or_file("https://github.com/buglyz/traffic-monitor-rs/releases")
                }
                ID_APP_ABOUT => show_about_dialog(self.hwnd),
                ID_APP_EXIT => {
                    // SAFETY: Terminating main message loop cleanly.
                    unsafe { PostQuitMessage(0) };
                }
                _ => {}
            }
        }
    }

    unsafe extern "system" fn controller_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let is_tb_created = APP
            .try_with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| {
                        g.as_ref()
                            .map(|a| a.taskbar_created_msg != 0 && a.taskbar_created_msg == msg)
                    })
                    .unwrap_or(false)
            })
            .unwrap_or(false);

        if is_tb_created {
            let _ = APP.try_with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut()
                    && let Some(app) = g.as_mut()
                {
                    if let Some(tray) = app.tray.as_mut() {
                        tray.reinstall(&app.cfg, "TrafficMonitor");
                    }
                    if let Some(tb) = app.taskbar.as_mut() {
                        tb.attach_to_taskbar(&app.cfg);
                    }
                }
            });
            return LRESULT(0);
        }

        match msg {
            WM_TIMER if wparam.0 == REFRESH_TIMER_ID => {
                let _ = APP.try_with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut()
                        && let Some(app) = g.as_mut()
                    {
                        app.tick_and_render();
                    }
                });
                LRESULT(0)
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
                let _ = APP.try_with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut()
                        && let Some(app) = g.as_mut()
                    {
                        if let Some(tb) = app.taskbar.as_mut() {
                            tb.attach_to_taskbar(&app.cfg);
                        }
                        app.tick_and_render();
                    }
                });
                LRESULT(0)
            }
            WM_TRAY_CALLBACK => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                if ev == WM_RBUTTONUP {
                    let _ = APP.try_with(|cell| {
                        if let Ok(mut g) = cell.try_borrow_mut()
                            && let Some(app) = g.as_mut()
                        {
                            app.last_context_plugin = None;
                            show_main_context_menu(
                                hwnd,
                                &app.cfg,
                                &app.monitor.latest.adapters,
                                &app.plugins,
                                None,
                            );
                        }
                    });
                } else if ev == WM_LBUTTONDBLCLK {
                    let _ = APP.try_with(|cell| {
                        if let Ok(mut g) = cell.try_borrow_mut()
                            && let Some(app) = g.as_mut()
                        {
                            app.cfg.floating.visible = !app.cfg.floating.visible;
                            app.apply_config_and_save();
                        }
                    });
                }
                LRESULT(0)
            }
            WM_FLOATING_RCLICK => {
                let clicked = crate::ui::floating_wnd::take_last_clicked_plugin();
                let _ = APP.try_with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut()
                        && let Some(app) = g.as_mut()
                    {
                        app.last_context_plugin = clicked.clone();
                        show_main_context_menu(
                            hwnd,
                            &app.cfg,
                            &app.monitor.latest.adapters,
                            &app.plugins,
                            clicked.as_deref(),
                        );
                    }
                });
                LRESULT(0)
            }
            WM_TASKBAR_RCLICK => {
                let clicked = crate::ui::taskbar_wnd::take_last_clicked_plugin();
                let _ = APP.try_with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut()
                        && let Some(app) = g.as_mut()
                    {
                        app.last_context_plugin = clicked.clone();
                        show_taskbar_context_menu(
                            hwnd,
                            &app.cfg,
                            &app.monitor.latest.adapters,
                            &app.plugins,
                            clicked.as_deref(),
                        );
                    }
                });
                LRESULT(0)
            }
            WM_FLOATING_DBLCLK => {
                let _ = APP.try_with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut()
                        && let Some(app) = g.as_mut()
                    {
                        let act = app.cfg.floating.public.double_click_action;
                        let exe = app.cfg.floating.public.double_click_exe.clone();
                        app.execute_double_click(act, &exe);
                    }
                });
                LRESULT(0)
            }
            WM_TASKBAR_DBLCLK => {
                let _ = APP.try_with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut()
                        && let Some(app) = g.as_mut()
                    {
                        let act = app.cfg.taskbar.public.double_click_action;
                        let exe = app.cfg.taskbar.public.double_click_exe.clone();
                        app.execute_double_click(act, &exe);
                    }
                });
                LRESULT(0)
            }
            WM_FLOATING_MOVED => {
                let _ = APP.try_with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut()
                        && let Some(app) = g.as_mut()
                        && let Some(fl) = app.floating.as_ref()
                        && let Some((x, y)) = fl.current_position()
                    {
                        app.cfg.floating.pos_x = x;
                        app.cfg.floating.pos_y = y;
                        let _ = app.cfg.save_to(&app.config_path);
                    }
                });
                LRESULT(0)
            }
            WM_FLOATING_PLUGIN_CLICK | WM_TASKBAR_PLUGIN_CLICK => {
                let ev = if msg == WM_FLOATING_PLUGIN_CLICK {
                    crate::ui::floating_wnd::take_last_mouse_event()
                } else {
                    crate::ui::taskbar_wnd::take_last_mouse_event()
                };
                let mut handled = 0isize;
                if let Some((pid, mtype, x, y)) = ev {
                    let _ = APP.try_with(|cell| {
                        if let Ok(g) = cell.try_borrow()
                            && let Some(app) = g.as_ref()
                            && let Some(entry) = app.plugins.find_item_by_id(&pid)
                            && entry.on_mouse_event(
                                mtype,
                                x,
                                y,
                                lparam.0 as *mut std::ffi::c_void,
                                wparam.0 as i32,
                            )
                        {
                            handled = 1;
                        }
                    });
                }
                LRESULT(handled)
            }
            WM_COMMAND => {
                let cmd = (wparam.0 & 0xFFFF) as u32;
                let _ = APP.try_with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut()
                        && let Some(app) = g.as_mut()
                    {
                        app.handle_command(cmd);
                    }
                });
                LRESULT(0)
            }
            WM_DESTROY => {
                // SAFETY: Closing main message loop.
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            // SAFETY: Default window procedure.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }
}

#[cfg(windows)]
pub use app::run_app;

#[cfg(not(windows))]
pub fn run_app(_cfg: crate::config::AppConfig) -> crate::error::AppResult<()> {
    Ok(())
}
