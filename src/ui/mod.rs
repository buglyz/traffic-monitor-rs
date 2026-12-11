pub mod dialogs;
pub mod floating_wnd;
pub mod render;
pub mod taskbar_wnd;
pub mod tray;

#[cfg(windows)]
mod controller {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, DestroyWindow, HICON, PostQuitMessage, WM_APP,
    };

    use crate::config::{AdapterSelection, AppConfig, DoubleClickAction, SpeedUnit, autostart};
    use crate::monitor::SystemMonitor;
    use crate::plugin::{PluginCommandInfo, PluginManager};
    use crate::skin::SkinTheme;
    use crate::win32::{
        create_app_icon, get_window_dpi, is_foreground_fullscreen, is_system_light_theme,
        open_task_manager,
    };

    use super::{dialogs, floating_wnd, taskbar_wnd, tray};

    pub const WM_TRAY_ICON: u32 = WM_APP + 1;
    pub const TIMER_REFRESH_ID: usize = 1001;

    pub const CMD_TOGGLE_FLOATING: u32 = 2001;
    pub const CMD_TOGGLE_TASKBAR: u32 = 2002;
    pub const CMD_TOGGLE_MORE_INFO: u32 = 2003;
    pub const CMD_TOGGLE_ALWAYS_ON_TOP: u32 = 2004;
    pub const CMD_TOGGLE_PENETRATE: u32 = 2005;
    pub const CMD_TOGGLE_LOCK_POS: u32 = 2006;
    pub const CMD_TOGGLE_FULLSCREEN_HIDE: u32 = 2007;
    pub const CMD_TOGGLE_SPEED_UNIT: u32 = 2008;
    pub const CMD_TOGGLE_AUTO_START: u32 = 2009;
    pub const CMD_SHOW_NET_INFO: u32 = 2010;
    pub const CMD_SHOW_HISTORY: u32 = 2011;
    pub const CMD_SHOW_SETTINGS: u32 = 2012;
    pub const CMD_SHOW_SKIN_DLG: u32 = 2013;
    pub const CMD_SHOW_PLUGIN_DLG: u32 = 2014;
    pub const CMD_TB_TOGGLE_NET: u32 = 2020;
    pub const CMD_TB_TOGGLE_CPU_MEM: u32 = 2021;
    pub const CMD_TB_TOGGLE_GPU_DISK: u32 = 2022;
    pub const CMD_TB_TOGGLE_TEMP: u32 = 2023;
    pub const CMD_TB_TOGGLE_EXTRA_TEMP: u32 = 2024;
    pub const CMD_TB_TOGGLE_FREQ_TRAFFIC: u32 = 2025;
    pub const CMD_TB_TOGGLE_GRAPH: u32 = 2026;
    pub const CMD_TB_TOGGLE_HORIZONTAL: u32 = 2027;
    pub const CMD_TB_TOGGLE_COLORFUL: u32 = 2028;
    pub const CMD_TB_TOGGLE_LEFT_POS: u32 = 2029;
    pub const CMD_TB_TOGGLE_TRANSPARENT: u32 = 2030;
    pub const CMD_TB_TOGGLE_RIGHT_ALIGN: u32 = 2031;
    pub const CMD_OPACITY_100: u32 = 2040;
    pub const CMD_OPACITY_80: u32 = 2041;
    pub const CMD_OPACITY_60: u32 = 2042;
    pub const CMD_OPACITY_40: u32 = 2043;
    pub const CMD_EXIT: u32 = 2099;

    pub const CMD_ADAPTER_AUTO: u32 = 2100;
    pub const CMD_ADAPTER_ALL: u32 = 2101;
    pub const CMD_ADAPTER_BASE: u32 = 2200;
    pub const CMD_SKIN_BASE: u32 = 2500;
    pub const CMD_PLUGIN_CMD_BASE: u32 = 2700;

    #[derive(Default)]
    struct AlertCooldown {
        last_traffic_day: String,
        last_memory_alert: Option<Instant>,
        last_cpu_temp_alert: Option<Instant>,
        last_gpu_temp_alert: Option<Instant>,
    }

    pub struct AppController {
        pub config: AppConfig,
        pub config_path: PathBuf,
        pub history_path: PathBuf,
        pub skins_dir: PathBuf,
        pub plugins_dir: PathBuf,
        pub skin: SkinTheme,
        pub monitor: SystemMonitor,
        pub plugin_manager: PluginManager,
        pub floating_hwnd: HWND,
        pub taskbar_hwnd: HWND,
        pub app_icon: HICON,
        pub taskbar_created_msg: u32,
        pub available_skins: Vec<String>,
        pub cached_plugin_commands: Vec<PluginCommandInfo>,
        pub hidden_by_fullscreen: bool,
        alerts: AlertCooldown,
    }

    impl AppController {
        pub fn new(config: AppConfig, config_path: PathBuf, history_path: PathBuf) -> Self {
            let skins_dir = AppConfig::skins_dir();
            let plugins_dir = AppConfig::plugins_dir();
            let plugin_config_dir = AppConfig::plugin_config_dir();
            let available_skins = SkinTheme::list_available(&skins_dir);
            let skin = SkinTheme::load(&skins_dir, &config.floating.skin_name);
            let monitor =
                SystemMonitor::new(&history_path, config.general.enable_hardware_temperature);
            let mut plugin_manager = PluginManager::new(&plugin_config_dir);
            plugin_manager.load_plugins(
                &plugins_dir,
                &plugin_config_dir,
                &config.general.disabled_plugins,
            );
            plugin_manager.set_notify_callback(|msg| {
                tray::show_balloon_notification("插件通知 - TrafficMonitor-RS", msg);
            });

            let app_icon = create_app_icon();
            let taskbar_created_msg = tray::register_taskbar_created_message();

            Self {
                config,
                config_path,
                history_path,
                skins_dir,
                plugins_dir,
                skin,
                monitor,
                plugin_manager,
                floating_hwnd: HWND::default(),
                taskbar_hwnd: HWND::default(),
                app_icon,
                taskbar_created_msg,
                available_skins,
                cached_plugin_commands: Vec::new(),
                hidden_by_fullscreen: false,
                alerts: AlertCooldown::default(),
            }
        }

        pub fn save_config(&self) {
            if let Err(err) = self.config.save_to(&self.config_path) {
                tracing::warn!("failed to save config: {err}");
            }
        }

        pub fn reload_skin_list(&mut self) {
            self.available_skins = SkinTheme::list_available(&self.skins_dir);
        }

        pub fn select_skin(&mut self, skin_id: &str) {
            self.config.floating.skin_name = skin_id.to_owned();
            self.skin = SkinTheme::load(&self.skins_dir, skin_id);
            self.save_config();
        }
    }

    thread_local! {
        static CONTROLLER: RefCell<Option<AppController>> = const { RefCell::new(None) };
    }

    pub fn init_controller(controller: AppController) {
        CONTROLLER.with(|cell| {
            *cell.borrow_mut() = Some(controller);
        });
    }

    pub fn with_controller<R>(f: impl FnOnce(&AppController) -> R) -> Option<R> {
        CONTROLLER.with(|cell| cell.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
    }

    pub fn with_controller_mut<R>(f: impl FnOnce(&mut AppController) -> R) -> Option<R> {
        CONTROLLER.with(|cell| {
            cell.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.as_mut().map(f))
        })
    }

    /// Perform one telemetry sampling tick, update plugins, check threshold alerts, and repaint.
    pub fn on_refresh_tick() {
        let mut pending_alerts: Vec<(String, String)> = Vec::new();

        let state = with_controller_mut(|ctrl| {
            ctrl.monitor.tick(&ctrl.config, &ctrl.history_path);

            let dpi = get_window_dpi(ctrl.floating_hwnd);
            let theme_col = if is_system_light_theme() {
                0x0011_1111
            } else {
                0x00F5_F5F5
            };
            ctrl.plugin_manager.tick_all(
                &ctrl.monitor.latest,
                &ctrl.config,
                ctrl.floating_hwnd.0,
                ctrl.taskbar_hwnd.0,
                dpi,
                theme_col,
            );

            check_threshold_alerts(ctrl, &mut pending_alerts);

            let should_hide_fs = ctrl.config.floating.visible
                && ctrl.config.floating.hide_on_fullscreen
                && is_foreground_fullscreen(ctrl.floating_hwnd);
            let fs_changed = should_hide_fs != ctrl.hidden_by_fullscreen;
            ctrl.hidden_by_fullscreen = should_hide_fs;

            (
                ctrl.floating_hwnd,
                ctrl.taskbar_hwnd,
                ctrl.config.floating.visible && !ctrl.hidden_by_fullscreen,
                ctrl.config.taskbar.enabled,
                fs_changed,
            )
        });

        for (title, body) in pending_alerts {
            tray::show_balloon_notification(&title, &body);
        }

        if let Some((floating_hwnd, taskbar_hwnd, show_float, show_taskbar, fs_changed)) = state {
            if fs_changed {
                floating_wnd::set_visible(floating_hwnd, show_float);
            }
            tray::update_tray_tooltip();
            if show_float && !floating_hwnd.0.is_null() {
                floating_wnd::invalidate(floating_hwnd);
            }
            if show_taskbar {
                taskbar_wnd::ensure_attached_and_invalidate(taskbar_hwnd);
            }
        }
    }

    fn check_threshold_alerts(ctrl: &mut AppController, out: &mut Vec<(String, String)>) {
        let notif = &ctrl.config.general.notifications;
        let snap = &ctrl.monitor.latest;
        let now = Instant::now();
        let cooldown = Duration::from_secs(300);

        if notif.traffic_tip_enable {
            let today_bytes = snap.traffic_summary.today.total_bytes();
            let threshold = notif.traffic_tip_mb.saturating_mul(1024 * 1024);
            let today_tag = chrono::Local::now().format("%Y-%m-%d").to_string();
            if today_bytes >= threshold && ctrl.alerts.last_traffic_day != today_tag {
                ctrl.alerts.last_traffic_day = today_tag;
                out.push((
                    "今日流量提醒".to_owned(),
                    format!("今日已使用流量达到 {} MB 阈值。", notif.traffic_tip_mb),
                ));
            }
        }

        if notif.memory_tip_enable
            && snap.system.memory_percent >= f32::from(notif.memory_tip_percent)
            && ctrl
                .alerts
                .last_memory_alert
                .is_none_or(|t| now.duration_since(t) >= cooldown)
        {
            ctrl.alerts.last_memory_alert = Some(now);
            out.push((
                "内存占用过高提醒".to_owned(),
                format!("当前内存占用率 {:.0}%。", snap.system.memory_percent),
            ));
        }

        if notif.cpu_temp_tip_enable
            && let Some(temp) = snap.temperatures.cpu_c
            && temp >= f32::from(notif.cpu_temp_tip_celsius)
            && ctrl
                .alerts
                .last_cpu_temp_alert
                .is_none_or(|t| now.duration_since(t) >= cooldown)
        {
            ctrl.alerts.last_cpu_temp_alert = Some(now);
            out.push((
                "CPU 温度过高提醒".to_owned(),
                format!("当前 CPU 温度达到 {temp:.0}℃。"),
            ));
        }

        if notif.gpu_temp_tip_enable
            && let Some(temp) = snap.temperatures.gpu_c
            && temp >= f32::from(notif.gpu_temp_tip_celsius)
            && ctrl
                .alerts
                .last_gpu_temp_alert
                .is_none_or(|t| now.duration_since(t) >= cooldown)
        {
            ctrl.alerts.last_gpu_temp_alert = Some(now);
            out.push((
                "显卡温度过高提醒".to_owned(),
                format!("当前显卡温度达到 {temp:.0}℃。"),
            ));
        }
    }

    /// Execute the user-configured double-click action on main or taskbar window.
    pub fn execute_double_click_action(action: DoubleClickAction) {
        match action {
            DoubleClickAction::ConnectionInfo => dispatch_command(CMD_SHOW_NET_INFO),
            DoubleClickAction::HistoryTraffic => dispatch_command(CMD_SHOW_HISTORY),
            DoubleClickAction::ShowMoreInfo => dispatch_command(CMD_TOGGLE_MORE_INFO),
            DoubleClickAction::Options => dispatch_command(CMD_SHOW_SETTINGS),
            DoubleClickAction::TaskManager => open_task_manager(),
            DoubleClickAction::ChangeSkin => dispatch_command(CMD_SHOW_SKIN_DLG),
            DoubleClickAction::None => {}
        }
    }

    /// Apply current configuration to floating window, taskbar widget, and timer.
    pub fn apply_settings_to_windows() {
        let snapshot = with_controller(|ctrl| {
            (
                ctrl.floating_hwnd,
                ctrl.taskbar_hwnd,
                ctrl.config.clone(),
                ctrl.skin.clone(),
            )
        });
        if let Some((floating_hwnd, taskbar_hwnd, cfg, skin)) = snapshot {
            floating_wnd::apply_config(floating_hwnd, &cfg, &skin);
            if cfg.taskbar.enabled && taskbar_hwnd.0.is_null() {
                if let Ok(new_tb) = taskbar_wnd::create(&cfg)
                    && !new_tb.0.is_null()
                {
                    with_controller_mut(|ctrl| {
                        ctrl.taskbar_hwnd = new_tb;
                    });
                }
            } else {
                taskbar_wnd::apply_config(taskbar_hwnd, &cfg);
            }
        }
    }

    /// Handle menu command IDs originating from floating window, taskbar widget, or tray icon.
    pub fn dispatch_command(cmd_id: u32) {
        match cmd_id {
            CMD_TOGGLE_FLOATING => {
                with_controller_mut(|ctrl| {
                    ctrl.config.floating.visible = !ctrl.config.floating.visible;
                    ctrl.hidden_by_fullscreen = false;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TOGGLE_TASKBAR => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.enabled = !ctrl.config.taskbar.enabled;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_NET => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.show_net_speed = !ctrl.config.taskbar.show_net_speed;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_CPU_MEM => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.show_cpu_memory = !ctrl.config.taskbar.show_cpu_memory;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_GPU_DISK => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.show_gpu_disk = !ctrl.config.taskbar.show_gpu_disk;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_TEMP => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.show_temperatures = !ctrl.config.taskbar.show_temperatures;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_EXTRA_TEMP => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.show_extra_temps = !ctrl.config.taskbar.show_extra_temps;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_FREQ_TRAFFIC => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.show_freq_traffic = !ctrl.config.taskbar.show_freq_traffic;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_GRAPH => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.show_resource_graph =
                        !ctrl.config.taskbar.show_resource_graph;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_HORIZONTAL => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.horizontal_arrange =
                        !ctrl.config.taskbar.horizontal_arrange;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_COLORFUL => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.colorful_items = !ctrl.config.taskbar.colorful_items;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_LEFT_POS => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.position_on_left = !ctrl.config.taskbar.position_on_left;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_TRANSPARENT => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.transparent_bg = !ctrl.config.taskbar.transparent_bg;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TB_TOGGLE_RIGHT_ALIGN => {
                with_controller_mut(|ctrl| {
                    ctrl.config.taskbar.value_right_align = !ctrl.config.taskbar.value_right_align;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_OPACITY_100 | CMD_OPACITY_80 | CMD_OPACITY_60 | CMD_OPACITY_40 => {
                let alpha = match cmd_id {
                    CMD_OPACITY_100 => 255,
                    CMD_OPACITY_80 => 204,
                    CMD_OPACITY_60 => 153,
                    _ => 102,
                };
                with_controller_mut(|ctrl| {
                    ctrl.config.floating.opacity = alpha;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TOGGLE_MORE_INFO => {
                with_controller_mut(|ctrl| {
                    ctrl.config.floating.show_more_info = !ctrl.config.floating.show_more_info;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TOGGLE_ALWAYS_ON_TOP => {
                with_controller_mut(|ctrl| {
                    ctrl.config.floating.always_on_top = !ctrl.config.floating.always_on_top;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TOGGLE_PENETRATE => {
                with_controller_mut(|ctrl| {
                    ctrl.config.floating.mouse_penetrate = !ctrl.config.floating.mouse_penetrate;
                    ctrl.save_config();
                });
                apply_settings_to_windows();
            }
            CMD_TOGGLE_LOCK_POS => {
                with_controller_mut(|ctrl| {
                    ctrl.config.floating.lock_position = !ctrl.config.floating.lock_position;
                    ctrl.save_config();
                });
            }
            CMD_TOGGLE_FULLSCREEN_HIDE => {
                with_controller_mut(|ctrl| {
                    ctrl.config.floating.hide_on_fullscreen =
                        !ctrl.config.floating.hide_on_fullscreen;
                    ctrl.save_config();
                });
            }
            CMD_TOGGLE_SPEED_UNIT => {
                with_controller_mut(|ctrl| {
                    ctrl.config.general.speed_unit = match ctrl.config.general.speed_unit {
                        SpeedUnit::BytesPerSec => SpeedUnit::BitsPerSec,
                        SpeedUnit::BitsPerSec => SpeedUnit::BytesPerSec,
                    };
                    ctrl.save_config();
                });
                on_refresh_tick();
            }
            CMD_TOGGLE_AUTO_START => {
                let target =
                    with_controller(|ctrl| !ctrl.config.general.auto_start).unwrap_or(false);
                if autostart::set_auto_start(target).is_ok() {
                    with_controller_mut(|ctrl| {
                        ctrl.config.general.auto_start = target;
                        ctrl.save_config();
                    });
                }
            }
            CMD_ADAPTER_AUTO => {
                with_controller_mut(|ctrl| {
                    ctrl.config.general.adapter = AdapterSelection::Auto;
                    ctrl.save_config();
                });
                on_refresh_tick();
            }
            CMD_ADAPTER_ALL => {
                with_controller_mut(|ctrl| {
                    ctrl.config.general.adapter = AdapterSelection::All;
                    ctrl.save_config();
                });
                on_refresh_tick();
            }
            CMD_SHOW_NET_INFO => dialogs::show_network_info_dialog(),
            CMD_SHOW_HISTORY => dialogs::show_history_dialog(),
            CMD_SHOW_SETTINGS => dialogs::show_settings_dialog(),
            CMD_SHOW_SKIN_DLG => dialogs::show_skin_dialog(),
            CMD_SHOW_PLUGIN_DLG => dialogs::show_plugin_manager_dialog(),
            CMD_EXIT => shutdown_application(),
            id if (CMD_ADAPTER_BASE..CMD_SKIN_BASE).contains(&id) => {
                let idx = (id - CMD_ADAPTER_BASE) as usize;
                with_controller_mut(|ctrl| {
                    if let Some(adapter) = ctrl.monitor.latest.adapters.get(idx) {
                        ctrl.config.general.adapter = AdapterSelection::Specific {
                            luid: adapter.luid,
                            name: adapter.alias.clone(),
                        };
                        ctrl.save_config();
                    }
                });
                on_refresh_tick();
            }
            id if (CMD_SKIN_BASE..CMD_PLUGIN_CMD_BASE).contains(&id) => {
                let idx = (id - CMD_SKIN_BASE) as usize;
                with_controller_mut(|ctrl| {
                    if let Some(skin_id) = ctrl.available_skins.get(idx).cloned() {
                        ctrl.select_skin(&skin_id);
                    }
                });
                apply_settings_to_windows();
            }
            id if id >= CMD_PLUGIN_CMD_BASE => {
                let idx = (id - CMD_PLUGIN_CMD_BASE) as usize;
                let target = with_controller(|ctrl| {
                    ctrl.cached_plugin_commands
                        .get(idx)
                        .map(|c| (c.plugin_index, c.command_index, ctrl.floating_hwnd.0))
                })
                .flatten();
                if let Some((p_idx, c_idx, hwnd_ptr)) = target {
                    with_controller(|ctrl| {
                        ctrl.plugin_manager.invoke_command(p_idx, c_idx, hwnd_ptr);
                    });
                    on_refresh_tick();
                }
            }
            _ => {}
        }
    }

    pub fn shutdown_application() {
        let handles = with_controller_mut(|ctrl| {
            ctrl.monitor.flush_history(&ctrl.history_path);
            ctrl.save_config();
            (ctrl.floating_hwnd, ctrl.taskbar_hwnd, ctrl.app_icon)
        });

        if let Some((floating_hwnd, taskbar_hwnd, icon)) = handles {
            tray::remove_tray_icon(floating_hwnd);
            // SAFETY: Destroy owned windows and icon handle during orderly shutdown.
            unsafe {
                if !taskbar_hwnd.0.is_null() {
                    let _ = DestroyWindow(taskbar_hwnd);
                }
                if !floating_hwnd.0.is_null() {
                    let _ = DestroyWindow(floating_hwnd);
                }
                if !icon.0.is_null() {
                    let _ = DestroyIcon(icon);
                }
                PostQuitMessage(0);
            }
        }
    }
}

#[cfg(windows)]
pub use controller::*;
