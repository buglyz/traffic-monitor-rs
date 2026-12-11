#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod error;
mod monitor;
mod plugin;
mod skin;
mod ui;
mod win32;

fn main() -> anyhow::Result<()> {
    install_panic_hook();
    init_tracing();
    run_platform()
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let log_path = config::AppConfig::data_dir().join("crash.log");
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let msg = format!("[{ts}] panic: {info}\r\n");
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, msg.as_bytes()));
    }));
}

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

#[cfg(windows)]
fn run_platform() -> anyhow::Result<()> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, TranslateMessage,
    };

    use crate::config::{AppConfig, autostart};
    use crate::ui::{
        AppController, floating_wnd, init_controller, on_refresh_tick, taskbar_wnd, tray,
        with_controller_mut,
    };
    use crate::win32::{SingleInstanceGuard, enable_dpi_awareness};

    let _instance_guard = match SingleInstanceGuard::try_acquire("Local\\TrafficMonitorRS_Mutex") {
        Some(guard) => guard,
        None => {
            tracing::info!("TrafficMonitor-RS is already running");
            return Ok(());
        }
    };

    enable_dpi_awareness();

    let config_path = AppConfig::config_path();
    let history_path = AppConfig::history_path();
    let mut cfg = AppConfig::load_from(&config_path).unwrap_or_default();
    cfg.general.auto_start = autostart::is_auto_start_enabled();

    let controller = AppController::new(cfg.clone(), config_path, history_path);
    let skin = controller.skin.clone();
    let icon = controller.app_icon;
    init_controller(controller);

    let floating_hwnd = floating_wnd::create(&cfg, &skin)?;
    let taskbar_hwnd = match taskbar_wnd::create(&cfg) {
        Ok(h) => h,
        Err(err) => {
            tracing::error!("taskbar window creation failed: {err}");
            HWND::default()
        }
    };

    with_controller_mut(|ctrl| {
        ctrl.floating_hwnd = floating_hwnd;
        ctrl.taskbar_hwnd = taskbar_hwnd;
    });

    tray::add_tray_icon(floating_hwnd, icon);
    on_refresh_tick();

    let mut msg = MSG::default();
    // SAFETY: Standard Win32 thread message loop terminates when `GetMessageW` returns <= 0.
    unsafe {
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    Ok(())
}

#[cfg(not(windows))]
fn run_platform() -> anyhow::Result<()> {
    anyhow::bail!("traffic-monitor-rs targets Windows (Win32 API).")
}
