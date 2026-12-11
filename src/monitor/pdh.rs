/// Extended hardware metrics collected via Windows PDH (no administrator rights required).
#[derive(Debug, Clone, Copy, Default)]
pub struct HardwareMetrics {
    pub cpu_freq_mhz: f32,
    pub gpu_percent: f32,
    pub disk_percent: f32,
}

#[cfg(windows)]
mod inner {
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER,
        PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
        PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue, PdhOpenQueryW,
    };
    use windows::core::PCWSTR;

    use super::HardwareMetrics;

    pub struct PdhMonitor {
        query: PDH_HQUERY,
        cpu_freq: Option<PDH_HCOUNTER>,
        cpu_perf_pct: Option<PDH_HCOUNTER>,
        disk_time: Option<PDH_HCOUNTER>,
        gpu_3d: Option<PDH_HCOUNTER>,
    }

    impl PdhMonitor {
        pub fn new() -> Self {
            let mut query = PDH_HQUERY::default();
            // SAFETY: Passing null datasource opens a real-time PDH query handle.
            let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
            if status != 0 {
                return Self {
                    query: PDH_HQUERY::default(),
                    cpu_freq: None,
                    cpu_perf_pct: None,
                    disk_time: None,
                    gpu_3d: None,
                };
            }

            let cpu_freq = add_counter(query, r"\Processor Information(_Total)\Processor Frequency");
            let cpu_perf_pct = add_counter(
                query,
                r"\Processor Information(_Total)\% Processor Performance",
            );
            let disk_time = add_counter(query, r"\PhysicalDisk(_Total)\% Disk Time");
            let gpu_3d = add_counter(query, r"\GPU Engine(*engtype_3D)\Utilization Percentage");

            // Prime the first PDH sample so subsequent reads have valid rate deltas.
            // SAFETY: `query` was opened successfully above.
            let _ = unsafe { PdhCollectQueryData(query) };

            Self {
                query,
                cpu_freq,
                cpu_perf_pct,
                disk_time,
                gpu_3d,
            }
        }

        pub fn sample(&mut self) -> HardwareMetrics {
            if self.query.0.is_null() {
                return HardwareMetrics::default();
            }

            // SAFETY: `self.query` is a valid non-null PDH query handle.
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return HardwareMetrics::default();
            }

            let base_freq = self.cpu_freq.and_then(read_scalar_f64).unwrap_or(0.0);
            let perf_pct = self.cpu_perf_pct.and_then(read_scalar_f64).unwrap_or(100.0);
            let cpu_freq_mhz = if base_freq > 0.0 {
                (base_freq * (perf_pct / 100.0)).max(0.0) as f32
            } else {
                0.0
            };

            let disk_percent = self
                .disk_time
                .and_then(read_scalar_f64)
                .map(|v| v.clamp(0.0, 100.0) as f32)
                .unwrap_or(0.0);

            let gpu_percent = self
                .gpu_3d
                .map(read_wildcard_sum)
                .map(|v| v.clamp(0.0, 100.0) as f32)
                .unwrap_or(0.0);

            HardwareMetrics {
                cpu_freq_mhz,
                gpu_percent,
                disk_percent,
            }
        }
    }

    impl Drop for PdhMonitor {
        fn drop(&mut self) {
            if !self.query.0.is_null() {
                // SAFETY: `self.query` is owned exclusively by this struct and closed once.
                let _ = unsafe { PdhCloseQuery(self.query) };
            }
        }
    }

    fn add_counter(query: PDH_HQUERY, path: &str) -> Option<PDH_HCOUNTER> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut handle = PDH_HCOUNTER::default();
        // SAFETY: `query` is valid and `wide` is NUL-terminated.
        let status = unsafe { PdhAddEnglishCounterW(query, PCWSTR(wide.as_ptr()), 0, &mut handle) };
        (status == 0).then_some(handle)
    }

    fn read_scalar_f64(counter: PDH_HCOUNTER) -> Option<f64> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: `counter` belongs to the active PDH query and `value` is stack-allocated.
        let status = unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut value) };
        if status != 0 {
            return None;
        }
        // SAFETY: `PDH_FMT_DOUBLE` populates `Anonymous.doubleValue`.
        let val = unsafe { value.Anonymous.doubleValue };
        val.is_finite().then_some(val)
    }

    fn read_wildcard_sum(counter: PDH_HCOUNTER) -> f64 {
        let mut buffer_size: u32 = 0;
        let mut item_count: u32 = 0;
        // SAFETY: Querying required buffer size with null output buffer.
        let first = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut buffer_size,
                &mut item_count,
                None,
            )
        };
        if first != PDH_MORE_DATA || buffer_size == 0 {
            return 0.0;
        }

        let mut raw = vec![0u8; buffer_size as usize];
        let ptr = raw.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: `raw` is sized according to `buffer_size` returned by PDH.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut buffer_size,
                &mut item_count,
                Some(ptr),
            )
        };
        if status != 0 || item_count == 0 {
            return 0.0;
        }

        // SAFETY: `ptr` holds `item_count` valid formatted items within `raw`.
        let items = unsafe { std::slice::from_raw_parts(ptr, item_count as usize) };
        let mut sum = 0.0f64;
        for item in items {
            // SAFETY: `PDH_FMT_DOUBLE` populates `doubleValue`.
            let v = unsafe { item.FmtValue.Anonymous.doubleValue };
            if v.is_finite() && v > 0.0 {
                sum += v;
            }
        }
        sum
    }
}

#[cfg(not(windows))]
mod inner {
    use super::HardwareMetrics;

    pub struct PdhMonitor;

    impl PdhMonitor {
        pub fn new() -> Self {
            Self
        }

        pub fn sample(&mut self) -> HardwareMetrics {
            HardwareMetrics::default()
        }
    }
}

pub use inner::PdhMonitor;
