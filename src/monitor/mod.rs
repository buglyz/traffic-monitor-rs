pub mod format;
pub mod history;
pub mod network;
pub mod pdh;
pub mod system;
pub mod temperature;

use std::path::Path;

use crate::config::AppConfig;

use self::history::{TrafficHistory, TrafficSummary};
pub use self::network::AdapterInfo as AdapterSnapshot;
use self::network::{AdapterInfo, NetworkMonitor};
use self::pdh::{HardwareMetrics, PdhMonitor};
use self::system::{SystemUsage, SystemUsageMonitor};
use self::temperature::{TemperatureMonitor, TemperatureSnapshot};

/// Complete telemetry snapshot produced on every refresh tick.
#[derive(Debug, Clone, Default)]
pub struct MonitorSnapshot {
    #[allow(dead_code)]
    pub active_adapter_name: String,
    pub up_speed_bps: f64,
    pub down_speed_bps: f64,
    pub system: SystemUsage,
    pub hardware: HardwareMetrics,
    pub temperatures: TemperatureSnapshot,
    pub adapters: Vec<AdapterInfo>,
    pub traffic_summary: TrafficSummary,
}

impl MonitorSnapshot {
    /// Prefer NVML GPU utilization when PDH 3D counter reports zero.
    pub fn gpu_percent(&self) -> f32 {
        if self.hardware.gpu_percent > 0.0 {
            self.hardware.gpu_percent
        } else {
            self.temperatures.nvml_gpu_util.unwrap_or(0.0)
        }
    }
}

/// Aggregated monitor driving network, CPU/RAM, PDH hardware counters, temperatures, and history.
pub struct SystemMonitor {
    network: NetworkMonitor,
    system: SystemUsageMonitor,
    pdh: PdhMonitor,
    temperatures: TemperatureMonitor,
    pub history: TrafficHistory,
    pub latest: MonitorSnapshot,
}

impl SystemMonitor {
    pub fn new(history_path: &Path, enable_temperature: bool) -> Self {
        Self {
            network: NetworkMonitor::new(),
            system: SystemUsageMonitor::new(),
            pdh: PdhMonitor::new(),
            temperatures: TemperatureMonitor::start(enable_temperature),
            history: TrafficHistory::load_from(history_path),
            latest: MonitorSnapshot::default(),
        }
    }

    pub fn tick(&mut self, config: &AppConfig, history_path: &Path) -> &MonitorSnapshot {
        let net = self.network.sample(&config.general.adapter);
        let sys = self.system.sample();
        let hw = self.pdh.sample();
        let temps = if config.general.hardware_monitor_item != 0 {
            self.temperatures.snapshot()
        } else {
            TemperatureSnapshot::default()
        };

        if config.general.record_history {
            self.history
                .record_today(net.up_delta_bytes, net.down_delta_bytes);
            if self.history.should_flush() {
                let _ = self.history.save_to(history_path);
            }
        }

        self.latest = MonitorSnapshot {
            active_adapter_name: net.active_adapter_name,
            up_speed_bps: net.up_speed_bps,
            down_speed_bps: net.down_speed_bps,
            system: sys,
            hardware: hw,
            temperatures: temps,
            adapters: net.adapters,
            traffic_summary: self.history.summary(),
        };
        &self.latest
    }

    pub fn flush_history(&mut self, history_path: &Path) {
        let _ = self.history.save_to(history_path);
    }
}
