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
use self::temperature::{TemperatureMonitor, TemperatureSnapshot, probe_gpu_temp_d3dkmt};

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
    d3dkmt_gpu_temp_c: Option<f32>,
    d3dkmt_ticks: u32,
    pdh_temp_ticks: u32,
    pub history: TrafficHistory,
    pub latest: MonitorSnapshot,
}

fn item_displayed(config: &AppConfig, item: DisplayItem) -> bool {
    (config.taskbar.enabled && config.taskbar.display_items.contains(&item))
        || (config.floating.visible && config.floating.show_more_info)
}

fn wants_cpu_temp(config: &AppConfig) -> bool {
    (config.general.hardware_monitor_item & HI_CPU) != 0
        && (item_displayed(config, DisplayItem::CpuTemp)
            || config.general.notifications.cpu_temp_tip_enable)
}

fn wants_gpu_temp(config: &AppConfig) -> bool {
    (config.general.hardware_monitor_item & HI_GPU) != 0
        && (item_displayed(config, DisplayItem::GpuTemp)
            || config.general.notifications.gpu_temp_tip_enable)
}

fn wants_hdd_or_mbd_temp(config: &AppConfig) -> bool {
    let hw = config.general.hardware_monitor_item;
    let n = &config.general.notifications;
    ((hw & HI_HDD) != 0 && (item_displayed(config, DisplayItem::HddTemp) || n.hdd_temp_tip_enable))
        || ((hw & HI_MBD) != 0
            && (item_displayed(config, DisplayItem::MainBoardTemp) || n.mainboard_temp_tip_enable))
}

impl SystemMonitor {
    pub fn new(history_path: &Path, _config: &AppConfig) -> Self {
        Self {
            network: NetworkMonitor::new(),
            system: SystemUsageMonitor::new(),
            pdh: PdhMonitor::new(),
            temperatures: TemperatureMonitor::start(false, false),
            d3dkmt_gpu_temp_c: None,
            d3dkmt_ticks: 0,
            pdh_temp_ticks: 0,
            history: TrafficHistory::load_from(history_path),
            latest: MonitorSnapshot::default(),
        }
    }

    pub fn tick(&mut self, config: &AppConfig, history_path: &Path) -> &MonitorSnapshot {
        let net = self.network.sample(&config.general.adapter);
        let sys = self.system.sample();

        let want_cpu_freq = item_displayed(config, DisplayItem::CpuFreq);
        let want_disk = item_displayed(config, DisplayItem::HddUsage);
        let want_gpu_util = item_displayed(config, DisplayItem::GpuUsage);
        let want_cpu_temp = wants_cpu_temp(config);
        let want_gpu_temp = wants_gpu_temp(config);

        let hw = self
            .pdh
            .sample(want_cpu_freq, want_disk, want_gpu_util, want_cpu_temp);

        // Zero-DLL GPU temperature via gdi32.dll D3DKMT (sampled every 2 ticks, ~2s).
        if want_gpu_temp {
            if self.d3dkmt_ticks.is_multiple_of(2) {
                self.d3dkmt_gpu_temp_c = probe_gpu_temp_d3dkmt();
            }
            self.d3dkmt_ticks = self.d3dkmt_ticks.wrapping_add(1);
        } else {
            self.d3dkmt_gpu_temp_c = None;
            self.d3dkmt_ticks = 0;
        }

        if want_cpu_temp {
            self.pdh_temp_ticks = self.pdh_temp_ticks.saturating_add(1);
        } else {
            self.pdh_temp_ticks = 0;
        }

        // Only engage heavy WMI / NVML background poller when lightweight PDH + D3DKMT cannot
        // supply the requested sensors (HDD/Mainboard temps, or legacy GPU/CPU without counters).
        let need_wmi = wants_hdd_or_mbd_temp(config)
            || (want_cpu_temp && hw.cpu_temp_c.is_none() && self.pdh_temp_ticks >= 2);
        let need_nvml = want_gpu_temp && self.d3dkmt_gpu_temp_c.is_none();
        self.temperatures.reconfigure(need_wmi, need_nvml);

        let mut temps = if need_wmi || need_nvml {
            self.temperatures.snapshot()
        } else {
            TemperatureSnapshot::default()
        };
        if temps.cpu_c.is_none() {
            temps.cpu_c = hw.cpu_temp_c;
        }
        if temps.gpu_c.is_none() {
            temps.gpu_c = self.d3dkmt_gpu_temp_c;
        }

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
