#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod error;
mod i18n;
mod monitor;
mod plugin;
mod resource;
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
    use crate::config::{AppConfig, autostart};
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
    let mut cfg = AppConfig::load_from(&config_path).unwrap_or_default();
    cfg.general.auto_start = autostart::is_auto_start_enabled();

    ui::run_app(cfg)?;
    Ok(())
}

#[cfg(not(windows))]
fn run_platform() -> anyhow::Result<()> {
    anyhow::bail!("traffic-monitor-rs targets Windows (Win32 API).")
}
