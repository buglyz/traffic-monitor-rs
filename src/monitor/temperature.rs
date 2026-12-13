use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Hardware temperature readings in degrees Celsius (`None` means sensor unavailable).
#[derive(Debug, Clone, Copy, Default)]
pub struct TemperatureSnapshot {
    pub cpu_c: Option<f32>,
    pub gpu_c: Option<f32>,
    pub hdd_c: Option<f32>,
    pub mainboard_c: Option<f32>,
    pub nvml_gpu_util: Option<f32>,
}

/// Non-blocking background temperature monitor combining NVML, LHM/OHM WMI, and ACPI WMI.
pub struct TemperatureMonitor {
    latest: Arc<Mutex<TemperatureSnapshot>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    active_wmi: bool,
    active_nvml: bool,
}

impl TemperatureMonitor {
    pub fn start(need_wmi: bool, need_nvml: bool) -> Self {
        let mut monitor = Self {
            latest: Arc::new(Mutex::new(TemperatureSnapshot::default())),
            stop: Arc::new(AtomicBool::new(false)),
            worker: None,
            active_wmi: false,
            active_nvml: false,
        };
        monitor.reconfigure(need_wmi, need_nvml);
        monitor
    }

    pub fn reconfigure(&mut self, need_wmi: bool, need_nvml: bool) {
        if self.active_wmi == need_wmi && self.active_nvml == need_nvml {
            return;
        }
        self.stop_worker();
        self.active_wmi = need_wmi;
        self.active_nvml = need_nvml;
        if let Ok(mut guard) = self.latest.lock() {
            *guard = TemperatureSnapshot::default();
        }
        if !need_wmi && !need_nvml {
            return;
        }
        self.stop = Arc::new(AtomicBool::new(false));
        let latest_bg = Arc::clone(&self.latest);
        let stop_bg = Arc::clone(&self.stop);
        self.worker = thread::Builder::new()
            .name("tm-temp-poller".to_owned())
            .spawn(move || poll_loop(latest_bg, stop_bg, need_wmi, need_nvml))
            .ok();
    }

    fn stop_worker(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    pub fn snapshot(&self) -> TemperatureSnapshot {
        self.latest.lock().map(|g| *g).unwrap_or_default()
    }
}

impl Drop for TemperatureMonitor {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

#[cfg(windows)]
enum CachedWmiSource {
    LhmOhm(wmi::WMIConnection),
    Cimv2(wmi::WMIConnection),
    Acpi(wmi::WMIConnection),
}

#[cfg(windows)]
impl CachedWmiSource {
    fn open(com: wmi::COMLibrary) -> Option<Self> {
        for ns in [r"ROOT\LibreHardwareMonitor", r"ROOT\OpenHardwareMonitor"] {
            if let Ok(conn) = wmi::WMIConnection::with_namespace_path(ns, com) {
                let rows: Result<Vec<WmiHardwareSensor>, _> = conn.raw_query(
                    "SELECT Name, Identifier, Value FROM Sensor WHERE SensorType = 'Temperature'",
                );
                if rows.is_ok_and(|r| !r.is_empty()) {
                    return Some(Self::LhmOhm(conn));
                }
            }
        }
        if let Ok(conn) = wmi::WMIConnection::new(com) {
            let mut probe = TemperatureSnapshot::default();
            query_cimv2_with(&conn, &mut probe);
            if probe.cpu_c.is_some() {
                return Some(Self::Cimv2(conn));
            }
        }
        if let Ok(conn) = wmi::WMIConnection::with_namespace_path(r"ROOT\WMI", com) {
            let mut probe = TemperatureSnapshot::default();
            query_acpi_with(&conn, &mut probe);
            if probe.cpu_c.is_some() {
                return Some(Self::Acpi(conn));
            }
        }
        None
    }

    fn query(&self, snap: &mut TemperatureSnapshot) {
        match self {
            Self::LhmOhm(conn) => query_lhm_or_ohm_with(conn, snap),
            Self::Cimv2(conn) => query_cimv2_with(conn, snap),
            Self::Acpi(conn) => query_acpi_with(conn, snap),
        }
    }
}

#[cfg(windows)]
fn poll_loop(
    latest: Arc<Mutex<TemperatureSnapshot>>,
    stop: Arc<AtomicBool>,
    need_wmi: bool,
    need_nvml: bool,
) {
    let nvml = if need_nvml {
        NvmlProbe::try_load()
    } else {
        None
    };
    let want_wmi = need_wmi || (need_nvml && nvml.is_none());
    let wmi_source = if want_wmi {
        wmi::COMLibrary::new().ok().and_then(CachedWmiSource::open)
    } else {
        None
    };

    while !stop.load(Ordering::Relaxed) {
        let mut snap = TemperatureSnapshot::default();

        if let Some(ref probe) = nvml {
            let (temp, util) = probe.sample();
            snap.gpu_c = temp;
            snap.nvml_gpu_util = util;
        }

        if let Some(ref src) = wmi_source {
            src.query(&mut snap);
        }

        if let Ok(mut guard) = latest.lock() {
            *guard = snap;
        }

        for _ in 0..20 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

#[cfg(not(windows))]
fn poll_loop(
    _latest: Arc<Mutex<TemperatureSnapshot>>,
    _stop: Arc<AtomicBool>,
    _need_wmi: bool,
    _need_nvml: bool,
) {
}

#[cfg(windows)]
#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WmiHardwareSensor {
    name: Option<String>,
    identifier: Option<String>,
    value: Option<f32>,
}

#[cfg(windows)]
#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AcpiThermalZone {
    current_temperature: Option<u32>,
}

#[cfg(windows)]
#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Cimv2ThermalZone {
    temperature: Option<u32>,
    high_precision_temperature: Option<u32>,
}

#[cfg(windows)]
fn query_lhm_or_ohm_with(conn: &wmi::WMIConnection, snap: &mut TemperatureSnapshot) {
    let Ok(rows): Result<Vec<WmiHardwareSensor>, _> = conn
        .raw_query("SELECT Name, Identifier, Value FROM Sensor WHERE SensorType = 'Temperature'")
    else {
        return;
    };
    for row in rows {
        let Some(val) = row.value else {
            continue;
        };
        if !val.is_finite() || !(1.0..=150.0).contains(&val) {
            continue;
        }
        let ident = row.identifier.unwrap_or_default().to_ascii_lowercase();
        let name = row.name.unwrap_or_default().to_ascii_lowercase();

        if ident.contains("cpu") || name.contains("cpu") || name.contains("core") {
            if snap.cpu_c.is_none() || name.contains("package") {
                snap.cpu_c = Some(val);
            }
        } else if ident.contains("gpu") || name.contains("gpu") {
            if snap.gpu_c.is_none() || name.contains("core") {
                snap.gpu_c = Some(val);
            }
        } else if ident.contains("hdd")
            || ident.contains("nvme")
            || ident.contains("ssd")
            || name.contains("drive")
        {
            if snap.hdd_c.is_none() {
                snap.hdd_c = Some(val);
            }
        } else if (ident.contains("lpc") || ident.contains("mainboard") || name.contains("board"))
            && snap.mainboard_c.is_none()
        {
            snap.mainboard_c = Some(val);
        }
    }
}

#[cfg(windows)]
fn query_cimv2_with(conn: &wmi::WMIConnection, snap: &mut TemperatureSnapshot) {
    let Ok(zones): Result<Vec<Cimv2ThermalZone>, _> = conn.raw_query(
        "SELECT Temperature, HighPrecisionTemperature FROM Win32_PerfFormattedData_Counters_ThermalZoneInformation",
    ) else {
        return;
    };
    for zone in zones {
        let celsius = if let Some(hp) = zone.high_precision_temperature
            && hp > 2731
        {
            (hp as f32 / 10.0) - 273.15
        } else if let Some(k) = zone.temperature
            && k > 273
        {
            k as f32 - 273.15
        } else {
            continue;
        };
        if (5.0..=130.0).contains(&celsius) {
            if snap.cpu_c.is_none() {
                snap.cpu_c = Some(celsius);
            } else if snap.mainboard_c.is_none() {
                snap.mainboard_c = Some(celsius);
            }
        }
    }
}

#[cfg(windows)]
fn query_acpi_with(conn: &wmi::WMIConnection, snap: &mut TemperatureSnapshot) {
    let Ok(zones): Result<Vec<AcpiThermalZone>, _> =
        conn.raw_query("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature")
    else {
        return;
    };
    for zone in zones {
        if let Some(raw) = zone.current_temperature {
            let celsius = (raw as f32 / 10.0) - 273.15;
            if (5.0..=130.0).contains(&celsius) {
                if snap.cpu_c.is_none() {
                    snap.cpu_c = Some(celsius);
                } else if snap.mainboard_c.is_none() {
                    snap.mainboard_c = Some(celsius);
                }
            }
        }
    }
}

/// Optional NVIDIA NVML dynamic library probe (zero administrator rights required).
#[cfg(windows)]
struct NvmlProbe {
    module: windows::Win32::Foundation::HMODULE,
    device: *mut std::ffi::c_void,
    fn_get_temp: unsafe extern "C" fn(*mut std::ffi::c_void, u32, *mut u32) -> u32,
    fn_get_util: unsafe extern "C" fn(*mut std::ffi::c_void, *mut NvmlUtilization) -> u32,
    fn_shutdown: unsafe extern "C" fn() -> u32,
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[cfg(windows)]
impl NvmlProbe {
    fn try_load() -> Option<Self> {
        use windows::Win32::Foundation::FreeLibrary;
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        use windows::core::{PCSTR, PCWSTR};

        use crate::win32::to_wide;

        let dll_name = to_wide("nvml.dll");
        // SAFETY: Dynamically loads optional NVIDIA driver DLL if installed on the system.
        let module = unsafe { LoadLibraryW(PCWSTR(dll_name.as_ptr())) }.ok()?;

        // SAFETY: Look up standard C ABI NVML exports and transmute to exact C signatures.
        unsafe {
            let init_sym = GetProcAddress(module, PCSTR(c"nvmlInit_v2".as_ptr().cast()));
            let handle_sym = GetProcAddress(
                module,
                PCSTR(c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast()),
            );
            let temp_sym =
                GetProcAddress(module, PCSTR(c"nvmlDeviceGetTemperature".as_ptr().cast()));
            let util_sym = GetProcAddress(
                module,
                PCSTR(c"nvmlDeviceGetUtilizationRates".as_ptr().cast()),
            );
            let shutdown_sym = GetProcAddress(module, PCSTR(c"nvmlShutdown".as_ptr().cast()));

            let (Some(init_f), Some(handle_f), Some(temp_f), Some(util_f), Some(shut_f)) =
                (init_sym, handle_sym, temp_sym, util_sym, shutdown_sym)
            else {
                let _ = FreeLibrary(module);
                return None;
            };

            let fn_init: unsafe extern "C" fn() -> u32 = std::mem::transmute(init_f);
            let fn_handle: unsafe extern "C" fn(u32, *mut *mut std::ffi::c_void) -> u32 =
                std::mem::transmute(handle_f);
            let fn_get_temp: unsafe extern "C" fn(*mut std::ffi::c_void, u32, *mut u32) -> u32 =
                std::mem::transmute(temp_f);
            let fn_get_util: unsafe extern "C" fn(
                *mut std::ffi::c_void,
                *mut NvmlUtilization,
            ) -> u32 = std::mem::transmute(util_f);
            let fn_shutdown: unsafe extern "C" fn() -> u32 = std::mem::transmute(shut_f);

            if fn_init() != 0 {
                let _ = FreeLibrary(module);
                return None;
            }
            let mut device: *mut std::ffi::c_void = std::ptr::null_mut();
            if fn_handle(0, &mut device) != 0 || device.is_null() {
                let _ = fn_shutdown();
                let _ = FreeLibrary(module);
                return None;
            }

            Some(Self {
                module,
                device,
                fn_get_temp,
                fn_get_util,
                fn_shutdown,
            })
        }
    }

    fn sample(&self) -> (Option<f32>, Option<f32>) {
        let mut temp: u32 = 0;
        let mut util = NvmlUtilization::default();
        // SAFETY: `self.device` is a valid NVML handle obtained during `try_load`.
        let temp_ok = unsafe { (self.fn_get_temp)(self.device, 0, &mut temp) == 0 };
        // SAFETY: `util` is a valid stack struct matching `nvmlUtilization_t`.
        let util_ok = unsafe { (self.fn_get_util)(self.device, &mut util) == 0 };
        (
            temp_ok.then_some(temp as f32),
            util_ok.then_some((util.gpu as f32).clamp(0.0, 100.0)),
        )
    }
}

#[cfg(windows)]
impl Drop for NvmlProbe {
    fn drop(&mut self) {
        use windows::Win32::Foundation::FreeLibrary;
        // SAFETY: Shut down NVML and release library handle loaded in `try_load`.
        unsafe {
            let _ = (self.fn_shutdown)();
            let _ = FreeLibrary(self.module);
        }
    }
}

/// Zero-DLL-overhead GPU temperature probe via `gdi32.dll` (`D3DKMTQueryAdapterInfo`).
/// Uses the exact WDDM kernel IOCTL that Windows 10/11 Task Manager uses for NVIDIA/AMD/Intel
/// GPUs without loading `nvml.dll` (~22 MB) or spawning a background thread.
#[cfg(windows)]
pub fn probe_gpu_temp_d3dkmt() -> Option<f32> {
    use std::ffi::c_void;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{PCSTR, PCWSTR};

    use crate::win32::to_wide;

    const KMTQAITYPE_ADAPTERPERFDATA: u32 = 62;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct D3dKmtAdapterInfo {
        h_adapter: u32,
        luid_low: u32,
        luid_high: i32,
        num_of_sources: u32,
        present_move_regions_preferred: i32,
    }

    #[repr(C)]
    struct D3dKmtEnumAdapters2 {
        num_adapters: u32,
        p_adapters: *mut D3dKmtAdapterInfo,
    }

    #[repr(C)]
    struct D3dKmtQueryAdapterInfo {
        h_adapter: u32,
        kind: u32,
        p_private_driver_data: *mut c_void,
        private_driver_data_size: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct D3dKmtAdapterPerfData {
        physical_adapter_index: u32,
        memory_frequency: u64,
        max_memory_frequency: u64,
        max_memory_frequency_oc: u64,
        memory_bandwidth: u64,
        pcie_bandwidth: u64,
        fan_rpm: u32,
        power: u32,
        temperature: u32,
        power_state_override: u8,
    }

    #[repr(C)]
    struct D3dKmtCloseAdapter {
        h_adapter: u32,
    }

    type FnEnumAdapters2 = unsafe extern "system" fn(*mut D3dKmtEnumAdapters2) -> i32;
    type FnQueryAdapterInfo = unsafe extern "system" fn(*mut D3dKmtQueryAdapterInfo) -> i32;
    type FnCloseAdapter = unsafe extern "system" fn(*const D3dKmtCloseAdapter) -> i32;

    let gdi_w = to_wide("gdi32.dll");
    // SAFETY: `gdi32.dll` is already mapped in every Win32 GUI process; look up WDDM exports.
    unsafe {
        let hmod = GetModuleHandleW(PCWSTR(gdi_w.as_ptr())).ok()?;
        let enum_sym = GetProcAddress(hmod, PCSTR(c"D3DKMTEnumAdapters2".as_ptr().cast()))?;
        let query_sym = GetProcAddress(hmod, PCSTR(c"D3DKMTQueryAdapterInfo".as_ptr().cast()))?;
        let close_sym = GetProcAddress(hmod, PCSTR(c"D3DKMTCloseAdapter".as_ptr().cast()))?;

        let fn_enum: FnEnumAdapters2 = std::mem::transmute(enum_sym);
        let fn_query: FnQueryAdapterInfo = std::mem::transmute(query_sym);
        let fn_close: FnCloseAdapter = std::mem::transmute(close_sym);

        let mut en = D3dKmtEnumAdapters2 {
            num_adapters: 0,
            p_adapters: std::ptr::null_mut(),
        };
        if fn_enum(&mut en) != 0 || en.num_adapters == 0 {
            return None;
        }
        let mut adapters = vec![D3dKmtAdapterInfo::default(); en.num_adapters as usize];
        en.p_adapters = adapters.as_mut_ptr();
        if fn_enum(&mut en) != 0 {
            return None;
        }

        let mut best_temp: Option<f32> = None;
        for info in adapters.iter().take(en.num_adapters as usize) {
            let mut perf = D3dKmtAdapterPerfData::default();
            let mut q = D3dKmtQueryAdapterInfo {
                h_adapter: info.h_adapter,
                kind: KMTQAITYPE_ADAPTERPERFDATA,
                p_private_driver_data: (&mut perf as *mut D3dKmtAdapterPerfData).cast::<c_void>(),
                private_driver_data_size: std::mem::size_of::<D3dKmtAdapterPerfData>() as u32,
            };
            if fn_query(&mut q) == 0 && perf.temperature > 0 {
                let celsius = perf.temperature as f32 / 10.0;
                if (5.0..=130.0).contains(&celsius) && best_temp.is_none_or(|b| celsius > b) {
                    best_temp = Some(celsius);
                }
            }
            let close = D3dKmtCloseAdapter {
                h_adapter: info.h_adapter,
            };
            let _ = fn_close(&close);
        }
        best_temp
    }
}

#[cfg(not(windows))]
pub fn probe_gpu_temp_d3dkmt() -> Option<f32> {
    None
}
