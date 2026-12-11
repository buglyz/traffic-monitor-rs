use std::ffi::c_void;

/// TrafficMonitor C++ ABI: `ITMPlugin::PluginInfoIndex`
pub const TMI_NAME: i32 = 0;
pub const TMI_DESCRIPTION: i32 = 1;
pub const TMI_AUTHOR: i32 = 2;
pub const TMI_COPYRIGHT: i32 = 3;
pub const TMI_VERSION: i32 = 4;
pub const TMI_URL: i32 = 5;

/// TrafficMonitor C++ ABI: `ITMPlugin::OptionReturn`
pub const OR_OPTION_CHANGED: i32 = 0;
#[allow(dead_code)]
pub const OR_OPTION_UNCHANGED: i32 = 1;
pub const OR_OPTION_NOT_PROVIDED: i32 = 2;

/// TrafficMonitor C++ ABI: `ITMPlugin::ExtendedInfoIndex`
pub const EI_LABEL_TEXT_COLOR: i32 = 0;
pub const EI_VALUE_TEXT_COLOR: i32 = 1;
pub const EI_DRAW_TASKBAR_WND: i32 = 2;
pub const EI_CONFIG_DIR: i32 = 17;

/// TrafficMonitor C++ ABI: `IPluginItem::MouseEventType`
pub const MT_LCLICKED: i32 = 0;
pub const MT_RCLICKED: i32 = 1;
pub const MT_DBCLICKED: i32 = 2;
pub const MT_WHEEL_UP: i32 = 3;
pub const MT_WHEEL_DOWN: i32 = 4;

/// TrafficMonitor C++ ABI: `IPluginItem::MouseEventFlag`
pub const MF_TASKBAR_WND: i32 = 1 << 0;

/// TrafficMonitor C++ ABI: `ITrafficMonitor::MonitorItem`
pub const MI_UP: i32 = 0;
pub const MI_DOWN: i32 = 1;
pub const MI_CPU: i32 = 2;
pub const MI_MEMORY: i32 = 3;
pub const MI_GPU_USAGE: i32 = 4;
pub const MI_CPU_TEMP: i32 = 5;
pub const MI_GPU_TEMP: i32 = 6;
pub const MI_HDD_TEMP: i32 = 7;
pub const MI_MAIN_BOARD_TEMP: i32 = 8;
pub const MI_HDD_USAGE: i32 = 9;
pub const MI_CPU_FREQ: i32 = 10;
pub const MI_TODAY_UP_TRAFFIC: i32 = 11;
pub const MI_TODAY_DOWN_TRAFFIC: i32 = 12;

/// TrafficMonitor C++ ABI: `ITMPlugin::MonitorInfo`
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RawMonitorInfo {
    pub up_speed: u64,
    pub down_speed: u64,
    pub cpu_usage: i32,
    pub memory_usage: i32,
    pub gpu_usage: i32,
    pub hdd_usage: i32,
    pub cpu_temperature: i32,
    pub gpu_temperature: i32,
    pub hdd_temperature: i32,
    pub main_board_temperature: i32,
    pub cpu_freq: i32,
}

/// Exact MSVC x64 vtable layout for `IPluginItem` (API v1..v8).
#[repr(C)]
pub struct IPluginItemVTable {
    pub get_item_name: unsafe extern "C" fn(this: *const IPluginItemRaw) -> *const u16,
    pub get_item_id: unsafe extern "C" fn(this: *const IPluginItemRaw) -> *const u16,
    pub get_item_label_text: unsafe extern "C" fn(this: *const IPluginItemRaw) -> *const u16,
    pub get_item_value_text: unsafe extern "C" fn(this: *const IPluginItemRaw) -> *const u16,
    pub get_item_value_sample_text: unsafe extern "C" fn(this: *const IPluginItemRaw) -> *const u16,
    pub is_custom_draw: unsafe extern "C" fn(this: *const IPluginItemRaw) -> bool,
    pub get_item_width: unsafe extern "C" fn(this: *const IPluginItemRaw) -> i32,
    pub draw_item: unsafe extern "C" fn(
        this: *mut IPluginItemRaw,
        hdc: *mut c_void,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        dark_mode: bool,
    ),
    // API v3+
    pub get_item_width_ex:
        unsafe extern "C" fn(this: *const IPluginItemRaw, hdc: *mut c_void) -> i32,
    pub on_mouse_event: unsafe extern "C" fn(
        this: *mut IPluginItemRaw,
        ev_type: i32,
        x: i32,
        y: i32,
        hwnd: *mut c_void,
        flag: i32,
    ) -> i32,
    // API v4+
    pub on_keyboard_event: unsafe extern "C" fn(
        this: *mut IPluginItemRaw,
        key: i32,
        ctrl: bool,
        shift: bool,
        alt: bool,
        hwnd: *mut c_void,
        flag: i32,
    ) -> i32,
    pub on_item_info: unsafe extern "C" fn(
        this: *mut IPluginItemRaw,
        info_type: i32,
        para1: *mut c_void,
        para2: *mut c_void,
    ) -> *mut c_void,
    // API v6+
    pub is_draw_resource_usage_graph: unsafe extern "C" fn(this: *const IPluginItemRaw) -> i32,
    pub get_resource_usage_graph_value: unsafe extern "C" fn(this: *const IPluginItemRaw) -> f32,
    // API v8+
    pub draw_item_ex: unsafe extern "C" fn(
        this: *mut IPluginItemRaw,
        drawer: *mut IPluginDrawerRaw,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        dark_mode: bool,
    ) -> bool,
    pub is_double_line_exclusive: unsafe extern "C" fn(this: *const IPluginItemRaw) -> i32,
}

#[repr(C)]
pub struct IPluginItemRaw {
    pub vtable: *const IPluginItemVTable,
}

/// Exact MSVC x64 vtable layout for `ITMPlugin` (API v1..v8).
#[repr(C)]
pub struct ITMPluginVTable {
    pub get_api_version: unsafe extern "C" fn(this: *const ITMPluginRaw) -> i32,
    pub get_item: unsafe extern "C" fn(this: *mut ITMPluginRaw, index: i32) -> *mut IPluginItemRaw,
    pub data_required: unsafe extern "C" fn(this: *mut ITMPluginRaw),
    pub show_options_dialog:
        unsafe extern "C" fn(this: *mut ITMPluginRaw, hparent: *mut c_void) -> i32,
    pub get_info: unsafe extern "C" fn(this: *mut ITMPluginRaw, index: i32) -> *const u16,
    pub on_monitor_info:
        unsafe extern "C" fn(this: *mut ITMPluginRaw, monitor_info: *const RawMonitorInfo),
    // API v2+
    pub get_tooltip_info: unsafe extern "C" fn(this: *mut ITMPluginRaw) -> *const u16,
    pub on_extended_info:
        unsafe extern "C" fn(this: *mut ITMPluginRaw, index: i32, data: *const u16),
    pub get_plugin_icon: unsafe extern "C" fn(this: *mut ITMPluginRaw) -> *mut c_void,
    // API v5+
    pub get_command_count: unsafe extern "C" fn(this: *mut ITMPluginRaw) -> i32,
    pub get_command_name:
        unsafe extern "C" fn(this: *mut ITMPluginRaw, command_index: i32) -> *const u16,
    pub get_command_icon:
        unsafe extern "C" fn(this: *mut ITMPluginRaw, command_index: i32) -> *mut c_void,
    pub on_plugin_command: unsafe extern "C" fn(
        this: *mut ITMPluginRaw,
        command_index: i32,
        hwnd: *mut c_void,
        para: *mut c_void,
    ),
    pub is_command_checked:
        unsafe extern "C" fn(this: *mut ITMPluginRaw, command_index: i32) -> i32,
    // API v7+
    pub on_initialize:
        unsafe extern "C" fn(this: *mut ITMPluginRaw, app: *mut ITrafficMonitorRaw),
}

#[repr(C)]
pub struct ITMPluginRaw {
    pub vtable: *const ITMPluginVTable,
}

/// Exact MSVC x64 vtable layout for `ITrafficMonitor` (API v1).
#[repr(C)]
pub struct ITrafficMonitorVTable {
    pub get_api_version: unsafe extern "C" fn(this: *mut ITrafficMonitorRaw) -> i32,
    pub get_version: unsafe extern "C" fn(this: *mut ITrafficMonitorRaw) -> *const u16,
    pub get_monitor_value: unsafe extern "C" fn(this: *mut ITrafficMonitorRaw, item: i32) -> f64,
    pub get_monitor_value_string: unsafe extern "C" fn(
        this: *mut ITrafficMonitorRaw,
        item: i32,
        is_main_window: i32,
    ) -> *const u16,
    pub show_notify_message:
        unsafe extern "C" fn(this: *mut ITrafficMonitorRaw, str_msg: *const u16),
    pub get_language_id: unsafe extern "C" fn(this: *const ITrafficMonitorRaw) -> u16,
    pub get_plugin_config_dir: unsafe extern "C" fn(this: *const ITrafficMonitorRaw) -> *const u16,
    pub get_dpi: unsafe extern "C" fn(this: *const ITrafficMonitorRaw, dpi_type: i32) -> i32,
    pub get_theme_color: unsafe extern "C" fn(this: *const ITrafficMonitorRaw) -> u32,
    pub get_string_res: unsafe extern "C" fn(
        this: *mut ITrafficMonitorRaw,
        key: *const u16,
        section: *const u16,
    ) -> *const u16,
    pub get_main_window_hwnd: unsafe extern "C" fn(this: *mut ITrafficMonitorRaw) -> *mut c_void,
    pub get_taskbar_window_hwnd: unsafe extern "C" fn(this: *mut ITrafficMonitorRaw) -> *mut c_void,
}

#[repr(C)]
pub struct ITrafficMonitorRaw {
    pub vtable: *const ITrafficMonitorVTable,
}

/// Exact MSVC x64 vtable layout for `IPluginDrawer` (API v1).
#[repr(C)]
pub struct IPluginDrawerVTable {
    pub get_api_version: unsafe extern "C" fn(this: *mut IPluginDrawerRaw) -> i32,
    pub draw_window_text: unsafe extern "C" fn(
        this: *mut IPluginDrawerRaw,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        text: *const u16,
        color: u32,
        align: i32,
        multi_line: bool,
        alpha: u8,
    ),
    pub set_draw_rect:
        unsafe extern "C" fn(this: *mut IPluginDrawerRaw, x: i32, y: i32, w: i32, h: i32),
    pub fill_rect: unsafe extern "C" fn(
        this: *mut IPluginDrawerRaw,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
        alpha: u8,
    ),
    pub draw_rect_outline: unsafe extern "C" fn(
        this: *mut IPluginDrawerRaw,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
        width: i32,
        dot_line: bool,
        alpha: u8,
        radius: i32,
    ),
    pub draw_bitmap: unsafe extern "C" fn(
        this: *mut IPluginDrawerRaw,
        hbitmap: *mut c_void,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        stretch_mode: i32,
        alpha: u8,
    ),
    pub draw_icon: unsafe extern "C" fn(
        this: *mut IPluginDrawerRaw,
        hicon: *mut c_void,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ),
    pub get_text_extent: unsafe extern "C" fn(
        this: *mut IPluginDrawerRaw,
        text: *const u16,
        out_w: *mut i32,
        out_h: *mut i32,
    ),
    pub draw_line: unsafe extern "C" fn(
        this: *mut IPluginDrawerRaw,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        color: u32,
        width: i32,
        dot_line: bool,
        alpha: u8,
    ),
    pub get_hdc: unsafe extern "C" fn(this: *mut IPluginDrawerRaw) -> *mut c_void,
}

#[repr(C)]
pub struct IPluginDrawerRaw {
    pub vtable: *const IPluginDrawerVTable,
}

/// Exported entry symbol inside every TrafficMonitor C++ plugin DLL.
pub type FnTMPluginGetInstance = unsafe extern "C" fn() -> *mut ITMPluginRaw;

/// Safely read a NUL-terminated UTF-16 C pointer returned by a plugin into a Rust `String`.
///
/// # Safety
/// `ptr` must either be null or point to a valid NUL-terminated UTF-16 string.
pub unsafe fn read_wide_ptr(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    const MAX_LEN: usize = 4096;
    while len < MAX_LEN {
        // SAFETY: Caller guarantees `ptr` is valid up to the terminating NUL.
        let ch = unsafe { *ptr.add(len) };
        if ch == 0 {
            break;
        }
        len += 1;
    }
    // SAFETY: `len` UTF-16 code units before NUL were validated above.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf16_lossy(slice)
}
