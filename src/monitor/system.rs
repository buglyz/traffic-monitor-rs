/// Snapshot of CPU utilization and physical memory usage.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemUsage {
    pub cpu_percent: f32,
    pub memory_percent: f32,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
}

/// Stateful CPU and memory sampler using Win32 `GetSystemTimes` and `GlobalMemoryStatusEx`.
#[derive(Default)]
pub struct SystemUsageMonitor {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    initialized: bool,
}

impl SystemUsageMonitor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sample(&mut self) -> SystemUsage {
        let cpu_percent = self.sample_cpu();
        let (memory_percent, memory_used_bytes, memory_total_bytes) = sample_memory();
        SystemUsage {
            cpu_percent,
            memory_percent,
            memory_used_bytes,
            memory_total_bytes,
        }
    }

    #[cfg(windows)]
    fn sample_cpu(&mut self) -> f32 {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::GetSystemTimes;

        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();

        // SAFETY: All three pointers reference valid stack-allocated FILETIME structs.
        let ok = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
        if ok.is_err() {
            return 0.0;
        }

        let idle_u64 = filetime_to_u64(idle);
        let kernel_u64 = filetime_to_u64(kernel);
        let user_u64 = filetime_to_u64(user);

        if !self.initialized {
            self.prev_idle = idle_u64;
            self.prev_kernel = kernel_u64;
            self.prev_user = user_u64;
            self.initialized = true;
            return 0.0;
        }

        let idle_delta = idle_u64.saturating_sub(self.prev_idle);
        let kernel_delta = kernel_u64.saturating_sub(self.prev_kernel);
        let user_delta = user_u64.saturating_sub(self.prev_user);

        self.prev_idle = idle_u64;
        self.prev_kernel = kernel_u64;
        self.prev_user = user_u64;

        // `kernel_delta` includes `idle_delta` on Windows.
        let total = kernel_delta.saturating_add(user_delta);
        if total == 0 {
            return 0.0;
        }
        let busy = total.saturating_sub(idle_delta);
        ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
    }

    #[cfg(not(windows))]
    fn sample_cpu(&mut self) -> f32 {
        0.0
    }
}

#[cfg(windows)]
fn filetime_to_u64(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

#[cfg(windows)]
fn sample_memory() -> (f32, u64, u64) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };

    // SAFETY: `status.dwLength` is initialized to the exact struct size.
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_err() {
        return (0.0, 0, 0);
    }

    let total = status.ullTotalPhys;
    let avail = status.ullAvailPhys;
    let used = total.saturating_sub(avail);
    let pct = if total > 0 {
        ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
    } else {
        status.dwMemoryLoad as f32
    };
    (pct, used, total)
}

#[cfg(not(windows))]
fn sample_memory() -> (f32, u64, u64) {
    (0.0, 0, 0)
}
