pub mod dialogs;
pub mod floating_wnd;
pub mod render;
pub mod taskbar_wnd;
pub mod tray;

#[cfg(windows)]
mod controller {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, DestroyWindow, HICON, PostQuitMessage, WM_APP,
    };

    use crate::config::{AdapterSelection, AppConfig, SpeedUnit, autostart};
    use crate::monitor::SystemMonitor;
    use crate::skin::SkinTheme;
    use crate::win32::create_app_icon;

    use super::{dialogs, floating_wnd, taskbar_wnd, tray};

    pub const WM_TRAY_ICON: u32 = WM_APP + 1;
    pub const TIMER_REFRESH_ID: usize = 1001;

    pub const CMD_TOGGLE_FLOATING: u32 = 2001;
    pub const CMD_TOGGLE_TASKBAR: u32 = 2002;
    pub const CMD_TOGGLE_MORE_INFO: u32 = 2003;
    pub const CMD_TOGGLE_ALWAYS_ON_TOP: u32 = 2004;
    pub const CMD_TOGGLE_PENETRATE: u32 = 2005;
    pub const CMD_TOGGLE_LOCK_POS: u32 = 2006;
    pub const CMD_TOGGLE_SPEED_UNIT: u32 = 2007;
    pub const CMD_TOGGLE_AUTO_START: u32 = 2008;
    pub const CMD_SHOW_NET_INFO: u32 = 2010;
    pub const CMD_SHOW_HISTORY: u32 = 2011;
    pub const CMD_SHOW_SETTINGS: u32 = 2012;
    pub const CMD_EXIT: u32 = 2099;

    pub const CMD_ADAPTER_AUTO: u32 = 2100;
    pub const CMD_ADAPTER_ALL: u32 = 2101;
    pub const CMD_ADAPTER_BASE: u32 = 2200;
    pub const CMD_SKIN_BASE: u32 = 2500;

    pub struct AppController {
        pub config: AppConfig,
        pub config_path: PathBuf,
        pub history_path: PathBuf,
        pub skins_dir: PathBuf,
        pub skin: SkinTheme,
        pub monitor: SystemMonitor,
        pub floating_hwnd: HWND,
        pub taskbar_hwnd: HWND,
        pub app_icon: HICON,
        pub taskbar_created_msg: u32,
        pub available_skins: Vec<String>,
    }

    impl AppController {
        pub fn new(config: AppConfig, config_path: PathBuf, history_path: PathBuf) -> Self {
            let skins_dir = AppConfig::skins_dir();
            let available_skins = SkinTheme::list_available(&skins_dir);
            let skin = SkinTheme::load(&skins_dir, &config.floating.skin_name);
            let monitor = SystemMonitor::new(&history_path);
            let app_icon = create_app_icon();
            let taskbar_created_msg = tray::register_taskbar_created_message();

            Self {
                config,
                config_path,
                history_path,
                skins_dir,
                skin,
                monitor,
                floating_hwnd: HWND::default(),
                taskbar_hwnd: HWND::default(),
                app_icon,
                taskbar_created_msg,
                available_skins,
            }
        }

        pub fn save_config(&self) {
            if let Err(err) = self.config.save_to(&self.config_path) {
                tracing::warn!("failed to save config: {err}");
            }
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
        CONTROLLER.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
    }

    /// Perform one telemetry sampling tick and schedule repaint for all visible views.
    pub fn on_refresh_tick() {
        let handles = with_controller_mut(|ctrl| {
            ctrl.monitor.tick(&ctrl.config, &ctrl.history_path);
            (
                ctrl.floating_hwnd,
                ctrl.taskbar_hwnd,
                ctrl.config.floating.visible,
                ctrl.config.taskbar.enabled,
            )
        });

        if let Some((floating_hwnd, taskbar_hwnd, show_float, show_taskbar)) = handles {
            tray::update_tray_tooltip();
            if show_float && !floating_hwnd.0.is_null() {
                floating_wnd::invalidate(floating_hwnd);
            }
            if show_taskbar {
                taskbar_wnd::ensure_attached_and_invalidate(taskbar_hwnd);
            }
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
            taskbar_wnd::apply_config(taskbar_hwnd, &cfg);
        }
    }

    /// Handle menu command IDs originating from floating window, taskbar widget, or tray icon.
    pub fn dispatch_command(cmd_id: u32) {
        match cmd_id {
            CMD_TOGGLE_FLOATING => {
                with_controller_mut(|ctrl| {
                    ctrl.config.floating.visible = !ctrl.config.floating.visible;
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
                let target = with_controller(|ctrl| !ctrl.config.general.auto_start).unwrap_or(false);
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
            CMD_SHOW_NET_INFO => {
                dialogs::show_network_info_dialog();
            }
            CMD_SHOW_HISTORY => {
                dialogs::show_history_dialog();
            }
            CMD_SHOW_SETTINGS => {
                dialogs::show_settings_dialog();
            }
            CMD_EXIT => {
                shutdown_application();
            }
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
            id if id >= CMD_SKIN_BASE => {
                let idx = (id - CMD_SKIN_BASE) as usize;
                with_controller_mut(|ctrl| {
                    if let Some(skin_id) = ctrl.available_skins.get(idx).cloned() {
                        ctrl.config.floating.skin_name = skin_id.clone();
                        ctrl.skin = SkinTheme::load(&ctrl.skins_dir, &skin_id);
                        ctrl.save_config();
                    }
                });
                apply_settings_to_windows();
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
