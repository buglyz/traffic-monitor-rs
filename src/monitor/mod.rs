pub mod format;
pub mod history;
pub mod network;
pub mod pdh;
pub mod system;

use std::path::Path;

use crate::config::AppConfig;

use self::history::{TrafficHistory, TrafficSummary};
use self::network::{AdapterInfo, NetworkMonitor};
use self::pdh::{HardwareMetrics, PdhMonitor};
use self::system::{SystemUsage, SystemUsageMonitor};

/// Complete telemetry snapshot produced on every refresh tick.
#[derive(Debug, Clone, Default)]
pub struct MonitorSnapshot {
    pub active_adapter_name: String,
    pub up_speed_bps: f64,
    pub down_speed_bps: f64,
    pub system: SystemUsage,
    pub hardware: HardwareMetrics,
    pub adapters: Vec<AdapterInfo>,
    pub traffic_summary: TrafficSummary,
}

/// Aggregated monitor driving network, CPU/RAM, PDH hardware counters, and daily traffic history.
pub struct SystemMonitor {
    network: NetworkMonitor,
    system: SystemUsageMonitor,
    pdh: PdhMonitor,
    pub history: TrafficHistory,
    pub latest: MonitorSnapshot,
}

impl SystemMonitor {
    pub fn new(history_path: &Path) -> Self {
        Self {
            network: NetworkMonitor::new(),
            system: SystemUsageMonitor::new(),
            pdh: PdhMonitor::new(),
            history: TrafficHistory::load_from(history_path),
            latest: MonitorSnapshot::default(),
        }
    }

    pub fn tick(&mut self, config: &AppConfig, history_path: &Path) -> &MonitorSnapshot {
        let net = self.network.sample(&config.general.adapter);
        let sys = self.system.sample();
        let hw = self.pdh.sample();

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
            adapters: net.adapters,
            traffic_summary: self.history.summary(),
        };
        &self.latest
    }

    pub fn flush_history(&mut self, history_path: &Path) {
        let _ = self.history.save_to(history_path);
    }
}
