pub mod format;
pub mod history;
pub mod network;
pub mod pdh;
pub mod system;
pub mod temperature;

use std::path::Path;

use crate::config::{AppConfig, DisplayItem, HI_CPU, HI_GPU, HI_HDD, HI_MBD};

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

fn item_displayed(config: &AppConfig, item: DisplayItem) -> bool {
    (config.taskbar.enabled && config.taskbar.display_items.contains(&item))
        || (config.floating.visible && config.floating.show_more_info)
}

fn temperature_requirements(config: &AppConfig) -> (bool, bool) {
    let hw = config.general.hardware_monitor_item;
    if hw == 0 {
        return (false, false);
    }
    let n = &config.general.notifications;
    let need_wmi = ((hw & HI_CPU) != 0
        && (item_displayed(config, DisplayItem::CpuTemp) || n.cpu_temp_tip_enable))
        || ((hw & HI_HDD) != 0
            && (item_displayed(config, DisplayItem::HddTemp) || n.hdd_temp_tip_enable))
        || ((hw & HI_MBD) != 0
            && (item_displayed(config, DisplayItem::MainBoardTemp)
                || n.mainboard_temp_tip_enable));
    let need_nvml = (hw & HI_GPU) != 0
        && (item_displayed(config, DisplayItem::GpuTemp)
            || item_displayed(config, DisplayItem::GpuUsage)
            || n.gpu_temp_tip_enable);
    (need_wmi, need_nvml)
}

impl SystemMonitor {
    pub fn new(history_path: &Path, config: &AppConfig) -> Self {
        let (need_wmi, need_nvml) = temperature_requirements(config);
        Self {
            network: NetworkMonitor::new(),
            system: SystemUsageMonitor::new(),
            pdh: PdhMonitor::new(),
            temperatures: TemperatureMonitor::start(need_wmi, need_nvml),
            history: TrafficHistory::load_from(history_path),
            latest: MonitorSnapshot::default(),
        }
    }

    pub fn tick(&mut self, config: &AppConfig, history_path: &Path) -> &MonitorSnapshot {
        let net = self.network.sample(&config.general.adapter);
        let sys = self.system.sample();

        let want_cpu_freq = item_displayed(config, DisplayItem::CpuFreq);
        let want_disk = item_displayed(config, DisplayItem::HddUsage);
        let want_gpu = item_displayed(config, DisplayItem::GpuUsage);
        let hw = self.pdh.sample(want_cpu_freq, want_disk, want_gpu);

        let (need_wmi, need_nvml) = temperature_requirements(config);
        self.temperatures.reconfigure(need_wmi, need_nvml);
        let temps = if need_wmi || need_nvml {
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
