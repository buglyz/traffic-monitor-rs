/// Extended hardware metrics collected via Windows PDH (no administrator rights required).
#[derive(Debug, Clone, Copy, Default)]
pub struct HardwareMetrics {
    pub cpu_freq_mhz: f32,
    pub gpu_percent: f32,
    pub disk_percent: f32,
    pub cpu_temp_c: Option<f32>,
}

#[cfg(windows)]
mod inner {
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhGetFormattedCounterValue, PdhOpenQueryW,
    };
    use windows::core::PCWSTR;

    use super::HardwareMetrics;

    pub struct PdhMonitor {
        query: isize,
        cpu_freq: Option<isize>,
        cpu_perf_pct: Option<isize>,
        disk_time: Option<isize>,
        gpu_3d: Option<isize>,
        thermal_hp: Option<isize>,
        thermal_std: Option<isize>,
        active_mask: u8,
    }

    const MASK_CPU_FREQ: u8 = 1 << 0;
    const MASK_DISK: u8 = 1 << 1;
    const MASK_GPU: u8 = 1 << 2;
    const MASK_CPU_TEMP: u8 = 1 << 3;

    impl PdhMonitor {
        pub fn new() -> Self {
            Self {
                query: 0,
                cpu_freq: None,
                cpu_perf_pct: None,
                disk_time: None,
                gpu_3d: None,
                thermal_hp: None,
                thermal_std: None,
                active_mask: 0,
            }
        }

        fn ensure_counters(&mut self, want_mask: u8) {
            if want_mask == self.active_mask {
                return;
            }
            if want_mask == 0 {
                self.close();
                return;
            }
            // Rebuild query with only the actually requested counters to minimize PDH memory/CPU.
            self.close();
            let mut query: isize = 0;
            // SAFETY: Passing null datasource opens a real-time PDH query handle.
            let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
            if status != 0 || query == 0 {
                self.active_mask = want_mask;
                return;
            }

            if (want_mask & MASK_CPU_FREQ) != 0 {
                self.cpu_freq =
                    add_counter(query, r"\Processor Information(_Total)\Processor Frequency");
                self.cpu_perf_pct = add_counter(
                    query,
                    r"\Processor Information(_Total)\% Processor Performance",
                );
            }
            if (want_mask & MASK_DISK) != 0 {
                self.disk_time = add_counter(query, r"\PhysicalDisk(_Total)\% Disk Time");
            }
            if (want_mask & MASK_GPU) != 0 {
                self.gpu_3d =
                    add_counter(query, r"\GPU Engine(*engtype_3D)\Utilization Percentage");
            }
            if (want_mask & MASK_CPU_TEMP) != 0 {
                self.thermal_hp = add_counter(
                    query,
                    r"\Thermal Zone Information(*)\High Precision Temperature",
                );
                self.thermal_std = add_counter(query, r"\Thermal Zone Information(*)\Temperature");
            }

            // Prime the first PDH sample so subsequent reads have valid rate deltas.
            // SAFETY: `query` was opened successfully above.
            let _ = unsafe { PdhCollectQueryData(query) };
            self.query = query;
            self.active_mask = want_mask;
        }

        fn close(&mut self) {
            if self.query != 0 {
                // SAFETY: `self.query` is owned exclusively by this struct and closed once.
                let _ = unsafe { PdhCloseQuery(self.query) };
                self.query = 0;
            }
            self.cpu_freq = None;
            self.cpu_perf_pct = None;
            self.disk_time = None;
            self.gpu_3d = None;
            self.thermal_hp = None;
            self.thermal_std = None;
            self.active_mask = 0;
        }

        pub fn sample(
            &mut self,
            want_cpu_freq: bool,
            want_disk: bool,
            want_gpu: bool,
            want_cpu_temp: bool,
        ) -> HardwareMetrics {
            let mut mask = 0u8;
            if want_cpu_freq {
                mask |= MASK_CPU_FREQ;
            }
            if want_disk {
                mask |= MASK_DISK;
            }
            if want_gpu {
                mask |= MASK_GPU;
            }
            if want_cpu_temp {
                mask |= MASK_CPU_TEMP;
            }
            self.ensure_counters(mask);
            if self.query == 0 {
                return HardwareMetrics::default();
            }

            // SAFETY: `self.query` is a valid non-zero PDH query handle.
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

            let cpu_temp_c = self
                .thermal_hp
                .and_then(|c| read_wildcard_thermal_c(c, true))
                .or_else(|| {
                    self.thermal_std
                        .and_then(|c| read_wildcard_thermal_c(c, false))
                });

            HardwareMetrics {
                cpu_freq_mhz,
                gpu_percent,
                disk_percent,
                cpu_temp_c,
            }
        }
    }

    impl Drop for PdhMonitor {
        fn drop(&mut self) {
            self.close();
        }
    }

    fn add_counter(query: isize, path: &str) -> Option<isize> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut handle: isize = 0;
        // SAFETY: `query` is valid and `wide` is NUL-terminated.
        let status = unsafe { PdhAddEnglishCounterW(query, PCWSTR(wide.as_ptr()), 0, &mut handle) };
        (status == 0 && handle != 0).then_some(handle)
    }

    fn read_scalar_f64(counter: isize) -> Option<f64> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: `counter` belongs to the active PDH query and `value` is stack-allocated.
        let status =
            unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut value) };
        if status != 0 {
            return None;
        }
        // SAFETY: `PDH_FMT_DOUBLE` populates `Anonymous.doubleValue`.
        let val = unsafe { value.Anonymous.doubleValue };
        val.is_finite().then_some(val)
    }

    fn read_wildcard_sum(counter: isize) -> f64 {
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

    fn read_wildcard_thermal_c(counter: isize, high_precision: bool) -> Option<f32> {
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
            return None;
        }
        let mut raw = vec![0u8; buffer_size as usize];
        let ptr = raw.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: `raw` matches `buffer_size` returned by PDH.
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
            return None;
        }
        // SAFETY: `ptr` holds `item_count` valid formatted items within `raw`.
        let items = unsafe { std::slice::from_raw_parts(ptr, item_count as usize) };
        for item in items {
            // SAFETY: `PDH_FMT_DOUBLE` populates `doubleValue`.
            let v = unsafe { item.FmtValue.Anonymous.doubleValue };
            if !v.is_finite() {
                continue;
            }
            let celsius = if high_precision && v > 2731.0 {
                (v as f32 / 10.0) - 273.15
            } else if !high_precision && v > 273.0 {
                v as f32 - 273.15
            } else {
                continue;
            };
            if (5.0..=130.0).contains(&celsius) {
                return Some(celsius);
            }
        }
        None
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

        pub fn sample(
            &mut self,
            _want_cpu_freq: bool,
            _want_disk: bool,
            _want_gpu: bool,
            _want_cpu_temp: bool,
        ) -> HardwareMetrics {
            HardwareMetrics::default()
        }
    }
}

pub use inner::PdhMonitor;
