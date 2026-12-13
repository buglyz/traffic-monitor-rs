use std::cell::RefCell;
use std::ffi::c_void;
use std::path::Path;

use crate::config::{AppConfig, DisplayItem};
use crate::monitor::MonitorSnapshot;
use crate::monitor::format::{format_bytes, format_item_value_for};
use crate::plugin::abi::{
    ITrafficMonitorRaw, ITrafficMonitorVTable, MI_CPU, MI_CPU_FREQ, MI_CPU_TEMP, MI_DOWN,
    MI_GPU_TEMP, MI_GPU_USAGE, MI_HDD_TEMP, MI_HDD_USAGE, MI_MAIN_BOARD_TEMP, MI_MEMORY,
    MI_TODAY_DOWN_TRAFFIC, MI_TODAY_UP_TRAFFIC, MI_UP, read_wide_ptr,
};
use crate::win32::to_wide;

type NotifyCallback = Box<dyn Fn(&str)>;

/// Rust-owned `ITrafficMonitor` C++ ABI object passed to plugins via `ITMPlugin::OnInitialize`.
#[repr(C)]
pub struct TrafficMonitorHost {
    raw: ITrafficMonitorRaw,
    version_wide: Vec<u16>,
    config_dir_wide: Vec<u16>,
    empty_wide: Vec<u16>,
    value_buf: RefCell<Vec<u16>>,
    snapshot: RefCell<MonitorSnapshot>,
    config: RefCell<AppConfig>,
    main_hwnd: RefCell<*mut c_void>,
    taskbar_hwnd: RefCell<*mut c_void>,
    dpi: RefCell<i32>,
    theme_color: RefCell<u32>,
    notify_cb: RefCell<Option<NotifyCallback>>,
}

static HOST_VTABLE: ITrafficMonitorVTable = ITrafficMonitorVTable {
    get_api_version: host_get_api_version,
    get_version: host_get_version,
    get_monitor_value: host_get_monitor_value,
    get_monitor_value_string: host_get_monitor_value_string,
    show_notify_message: host_show_notify_message,
    get_language_id: host_get_language_id,
    get_plugin_config_dir: host_get_plugin_config_dir,
    get_dpi: host_get_dpi,
    get_theme_color: host_get_theme_color,
    get_string_res: host_get_string_res,
    get_main_window_hwnd: host_get_main_window_hwnd,
    get_taskbar_window_hwnd: host_get_taskbar_window_hwnd,
};

impl TrafficMonitorHost {
    pub fn new(plugin_config_dir: &Path) -> Box<Self> {
        let mut dir_str = plugin_config_dir.to_string_lossy().into_owned();
        if !dir_str.ends_with('\\') && !dir_str.ends_with('/') {
            dir_str.push('\\');
        }
        Box::new(Self {
            raw: ITrafficMonitorRaw {
                vtable: &HOST_VTABLE,
            },
            version_wide: to_wide("1.85.1"),
            config_dir_wide: to_wide(&dir_str),
            empty_wide: vec![0],
            value_buf: RefCell::new(vec![0]),
            snapshot: RefCell::new(MonitorSnapshot::default()),
            config: RefCell::new(AppConfig::default()),
            main_hwnd: RefCell::new(std::ptr::null_mut()),
            taskbar_hwnd: RefCell::new(std::ptr::null_mut()),
            dpi: RefCell::new(96),
            theme_color: RefCell::new(0x00D7_7800),
            notify_cb: RefCell::new(None),
        })
    }

    pub fn as_raw_ptr(&mut self) -> *mut ITrafficMonitorRaw {
        &mut self.raw
    }

    pub fn update_context(
        &self,
        snap: &MonitorSnapshot,
        cfg: &AppConfig,
        main_hwnd: *mut c_void,
        taskbar_hwnd: *mut c_void,
        dpi: i32,
        theme_color: u32,
    ) {
        if let Ok(mut s) = self.snapshot.try_borrow_mut() {
            *s = snap.clone();
        }
        if let Ok(mut c) = self.config.try_borrow_mut() {
            *c = cfg.clone();
        }
        if let Ok(mut h) = self.main_hwnd.try_borrow_mut() {
            *h = main_hwnd;
        }
        if let Ok(mut h) = self.taskbar_hwnd.try_borrow_mut() {
            *h = taskbar_hwnd;
        }
        if let Ok(mut d) = self.dpi.try_borrow_mut() {
            *d = dpi.max(96);
        }
        if let Ok(mut col) = self.theme_color.try_borrow_mut() {
            *col = theme_color;
        }
    }

    #[allow(dead_code)]
    pub fn set_notify_callback(&self, cb: impl Fn(&str) + 'static) {
        if let Ok(mut slot) = self.notify_cb.try_borrow_mut() {
            *slot = Some(Box::new(cb));
        }
    }
}

unsafe fn host_ref<'a>(this: *const ITrafficMonitorRaw) -> Option<&'a TrafficMonitorHost> {
    if this.is_null() {
        return None;
    }
    // SAFETY: `raw` is the first field of `#[repr(C)] TrafficMonitorHost`.
    Some(unsafe { &*(this.cast::<TrafficMonitorHost>()) })
}

unsafe extern "C" fn host_get_api_version(_this: *mut ITrafficMonitorRaw) -> i32 {
    1
}

unsafe extern "C" fn host_get_version(this: *mut ITrafficMonitorRaw) -> *const u16 {
    // SAFETY: `this` points to `TrafficMonitorHost`.
    unsafe { host_ref(this) }
        .map(|h| h.version_wide.as_ptr())
        .unwrap_or(std::ptr::null())
}

unsafe extern "C" fn host_get_monitor_value(this: *mut ITrafficMonitorRaw, item: i32) -> f64 {
    // SAFETY: `this` points to `TrafficMonitorHost`.
    let Some(host) = (unsafe { host_ref(this) }) else {
        return 0.0;
    };
    let Ok(snap) = host.snapshot.try_borrow() else {
        return 0.0;
    };
    match item {
        MI_UP => snap.up_speed_bps,
        MI_DOWN => snap.down_speed_bps,
        MI_CPU => f64::from(snap.system.cpu_percent),
        MI_MEMORY => f64::from(snap.system.memory_percent),
        MI_GPU_USAGE => f64::from(snap.gpu_percent()),
        MI_CPU_TEMP => f64::from(snap.temperatures.cpu_c.unwrap_or(-1.0)),
        MI_GPU_TEMP => f64::from(snap.temperatures.gpu_c.unwrap_or(-1.0)),
        MI_HDD_TEMP => f64::from(snap.temperatures.hdd_c.unwrap_or(-1.0)),
        MI_MAIN_BOARD_TEMP => f64::from(snap.temperatures.mainboard_c.unwrap_or(-1.0)),
        MI_HDD_USAGE => f64::from(snap.hardware.disk_percent),
        MI_CPU_FREQ => f64::from(snap.hardware.cpu_freq_mhz / 1000.0),
        MI_TODAY_UP_TRAFFIC => snap.traffic_summary.today.upload_bytes as f64,
        MI_TODAY_DOWN_TRAFFIC => snap.traffic_summary.today.download_bytes as f64,
        _ => 0.0,
    }
}

unsafe extern "C" fn host_get_monitor_value_string(
    this: *mut ITrafficMonitorRaw,
    item: i32,
    is_main_window: i32,
) -> *const u16 {
    // SAFETY: `this` points to `TrafficMonitorHost`.
    let Some(host) = (unsafe { host_ref(this) }) else {
        return std::ptr::null();
    };
    let (Ok(snap), Ok(cfg)) = (host.snapshot.try_borrow(), host.config.try_borrow()) else {
        return host.empty_wide.as_ptr();
    };
    let main_wnd = is_main_window != 0;
    let formatted = match item {
        MI_UP => format_item_value_for(DisplayItem::Upload, &snap, &cfg, main_wnd),
        MI_DOWN => format_item_value_for(DisplayItem::Download, &snap, &cfg, main_wnd),
        MI_CPU => format_item_value_for(DisplayItem::Cpu, &snap, &cfg, main_wnd),
        MI_MEMORY => format_item_value_for(DisplayItem::Memory, &snap, &cfg, main_wnd),
        MI_GPU_USAGE => format_item_value_for(DisplayItem::GpuUsage, &snap, &cfg, main_wnd),
        MI_CPU_TEMP => format_item_value_for(DisplayItem::CpuTemp, &snap, &cfg, main_wnd),
        MI_GPU_TEMP => format_item_value_for(DisplayItem::GpuTemp, &snap, &cfg, main_wnd),
        MI_HDD_TEMP => format_item_value_for(DisplayItem::HddTemp, &snap, &cfg, main_wnd),
        MI_MAIN_BOARD_TEMP => {
            format_item_value_for(DisplayItem::MainBoardTemp, &snap, &cfg, main_wnd)
        }
        MI_HDD_USAGE => format_item_value_for(DisplayItem::HddUsage, &snap, &cfg, main_wnd),
        MI_CPU_FREQ => format_item_value_for(DisplayItem::CpuFreq, &snap, &cfg, main_wnd),
        MI_TODAY_UP_TRAFFIC => format_bytes(snap.traffic_summary.today.upload_bytes),
        MI_TODAY_DOWN_TRAFFIC => format_bytes(snap.traffic_summary.today.download_bytes),
        _ => String::new(),
    };

    if let Ok(mut buf) = host.value_buf.try_borrow_mut() {
        *buf = to_wide(&formatted);
        return buf.as_ptr();
    }
    host.empty_wide.as_ptr()
}

unsafe extern "C" fn host_show_notify_message(this: *mut ITrafficMonitorRaw, str_msg: *const u16) {
    // SAFETY: `this` points to `TrafficMonitorHost` and `str_msg` is a wide C string.
    let Some(host) = (unsafe { host_ref(this) }) else {
        return;
    };
    // SAFETY: `str_msg` is passed by the plugin following `ITrafficMonitor` contract.
    let msg = unsafe { read_wide_ptr(str_msg) };
    if msg.is_empty() {
        return;
    }
    if let Ok(cb) = host.notify_cb.try_borrow()
        && let Some(ref f) = *cb
    {
        f(&msg);
    }
}

unsafe extern "C" fn host_get_language_id(_this: *const ITrafficMonitorRaw) -> u16 {
    2052 // zh-CN LCID
}

unsafe extern "C" fn host_get_plugin_config_dir(this: *const ITrafficMonitorRaw) -> *const u16 {
    // SAFETY: `this` points to `TrafficMonitorHost`.
    unsafe { host_ref(this) }
        .map(|h| h.config_dir_wide.as_ptr())
        .unwrap_or(std::ptr::null())
}

unsafe extern "C" fn host_get_dpi(this: *const ITrafficMonitorRaw, _dpi_type: i32) -> i32 {
    // SAFETY: `this` points to `TrafficMonitorHost`.
    unsafe { host_ref(this) }
        .and_then(|h| h.dpi.try_borrow().ok().map(|d| *d))
        .unwrap_or(96)
}

unsafe extern "C" fn host_get_theme_color(this: *const ITrafficMonitorRaw) -> u32 {
    // SAFETY: `this` points to `TrafficMonitorHost`.
    unsafe { host_ref(this) }
        .and_then(|h| h.theme_color.try_borrow().ok().map(|c| *c))
        .unwrap_or(0x00D7_7800)
}

unsafe extern "C" fn host_get_string_res(
    this: *mut ITrafficMonitorRaw,
    key: *const u16,
    section: *const u16,
) -> *const u16 {
    // SAFETY: `this` points to `TrafficMonitorHost`.
    let Some(host) = (unsafe { host_ref(this) }) else {
        return std::ptr::null();
    };
    // SAFETY: `key` and `section` are NUL-terminated UTF-16 pointers from the plugin.
    let key_s = unsafe { read_wide_ptr(key) };
    let sec_s = unsafe { read_wide_ptr(section) };
    let val = if sec_s.eq_ignore_ascii_case("menu") {
        crate::i18n::load_menu_text(&key_s)
    } else {
        crate::i18n::load_text(&key_s)
    };
    if let Ok(mut buf) = host.value_buf.try_borrow_mut() {
        *buf = to_wide(&val);
        return buf.as_ptr();
    }
    host.empty_wide.as_ptr()
}

unsafe extern "C" fn host_get_main_window_hwnd(this: *mut ITrafficMonitorRaw) -> *mut c_void {
    // SAFETY: `this` points to `TrafficMonitorHost`.
    unsafe { host_ref(this) }
        .and_then(|h| h.main_hwnd.try_borrow().ok().map(|p| *p))
        .unwrap_or(std::ptr::null_mut())
}

unsafe extern "C" fn host_get_taskbar_window_hwnd(this: *mut ITrafficMonitorRaw) -> *mut c_void {
    // SAFETY: `this` points to `TrafficMonitorHost`.
    unsafe { host_ref(this) }
        .and_then(|h| h.taskbar_hwnd.try_borrow().ok().map(|p| *p))
        .unwrap_or(std::ptr::null_mut())
}
