#![allow(dead_code)]

pub mod abi;
pub mod drawer;
pub mod host;

use std::collections::BTreeSet;
use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::AppConfig;
use crate::monitor::MonitorSnapshot;
use crate::win32::to_wide;

use self::abi::{
    EI_CONFIG_DIR, EI_DRAW_TASKBAR_WND, EI_LABEL_TEXT_COLOR, EI_VALUE_TEXT_COLOR,
    FnTMPluginGetInstance, IPluginDrawerRaw, IPluginItemRaw, ITMPluginRaw, OR_OPTION_CHANGED,
    OR_OPTION_NOT_PROVIDED, RawMonitorInfo, TMI_AUTHOR, TMI_COPYRIGHT, TMI_DESCRIPTION, TMI_NAME,
    TMI_URL, TMI_VERSION, read_wide_ptr,
};
use self::host::TrafficMonitorHost;

/// Lifecycle state of a discovered plugin DLL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginState {
    Loaded,
    Disabled,
    ModuleLoadFailed,
    EntryNotFound,
    UnsupportedVersion,
}

impl PluginState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Loaded => "已加载",
            Self::Disabled => "已禁用",
            Self::ModuleLoadFailed => "DLL 加载失败",
            Self::EntryNotFound => "缺少 TMPluginGetInstance",
            Self::UnsupportedVersion => "API 版本不支持",
        }
    }
}

/// Static metadata read from a loaded `ITMPlugin`.
#[derive(Debug, Clone, Default)]
pub struct PluginMetadata {
    pub name: String,
    pub description: String,
    pub author: String,
    pub copyright: String,
    pub version: String,
    pub url: String,
}

/// A command exposed by a plugin via API v5+.
#[derive(Debug, Clone)]
pub struct PluginCommandInfo {
    pub plugin_index: usize,
    pub command_index: i32,
    pub plugin_name: String,
    pub command_name: String,
    pub checked: bool,
}

/// A display item exported by a loaded plugin.
#[derive(Debug, Clone)]
pub struct PluginItemEntry {
    pub api_version: i32,
    pub item_id: String,
    pub item_name: String,
    raw: *mut IPluginItemRaw,
}

impl PluginItemEntry {
    pub fn label_text(&self) -> String {
        if self.raw.is_null() {
            return String::new();
        }
        // SAFETY: `self.raw` belongs to a live loaded plugin module.
        unsafe {
            let vtbl = &*(*self.raw).vtable;
            read_wide_ptr((vtbl.get_item_label_text)(self.raw))
        }
    }

    pub fn value_text(&self) -> String {
        if self.raw.is_null() {
            return String::new();
        }
        // SAFETY: `self.raw` belongs to a live loaded plugin module.
        unsafe {
            let vtbl = &*(*self.raw).vtable;
            read_wide_ptr((vtbl.get_item_value_text)(self.raw))
        }
    }

    pub fn sample_text(&self) -> String {
        if self.raw.is_null() {
            return String::new();
        }
        // SAFETY: `self.raw` belongs to a live loaded plugin module.
        unsafe {
            let vtbl = &*(*self.raw).vtable;
            read_wide_ptr((vtbl.get_item_value_sample_text)(self.raw))
        }
    }

    pub fn is_custom_draw(&self) -> bool {
        if self.raw.is_null() {
            return false;
        }
        // SAFETY: Slot 5 (`IsCustomDraw`) exists in all API versions >= 1.
        unsafe { ((*(*self.raw).vtable).is_custom_draw)(self.raw) }
    }

    pub fn item_width(&self, hdc: *mut c_void, dpi: i32) -> i32 {
        if self.raw.is_null() {
            return 0;
        }
        // SAFETY: `get_item_width_ex` is guarded by `api_version >= 3`.
        unsafe {
            let vtbl = &*(*self.raw).vtable;
            if self.api_version >= 3 && !hdc.is_null() {
                let w = (vtbl.get_item_width_ex)(self.raw, hdc);
                if w > 0 {
                    return w;
                }
            }
            let base = (vtbl.get_item_width)(self.raw);
            if base > 0 {
                (base * dpi.max(96)) / 96
            } else {
                0
            }
        }
    }

    pub fn is_double_line_exclusive(&self) -> bool {
        if self.raw.is_null() || self.api_version < 8 {
            return false;
        }
        // SAFETY: Guarded by `api_version >= 8`.
        unsafe { ((*(*self.raw).vtable).is_double_line_exclusive)(self.raw) != 0 }
    }

    pub fn resource_usage_graph_value(&self) -> Option<f32> {
        if self.raw.is_null() || self.api_version < 6 {
            return None;
        }
        // SAFETY: Guarded by `api_version >= 6`.
        unsafe {
            let vtbl = &*(*self.raw).vtable;
            if (vtbl.is_draw_resource_usage_graph)(self.raw) != 0 {
                let v = (vtbl.get_resource_usage_graph_value)(self.raw);
                if v.is_finite() {
                    return Some(v.clamp(0.0, 1.0));
                }
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_custom(
        &self,
        hdc: *mut c_void,
        drawer: Option<*mut IPluginDrawerRaw>,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        dark_mode: bool,
    ) {
        if self.raw.is_null() {
            return;
        }
        // SAFETY: Calls `DrawItemEx` on v8+ when drawer is provided, falling back to `DrawItem`.
        unsafe {
            let vtbl = &*(*self.raw).vtable;
            if self.api_version >= 8
                && let Some(drawer_ptr) = drawer
                && (vtbl.draw_item_ex)(self.raw, drawer_ptr, x, y, w, h, dark_mode)
            {
                return;
            }
            (vtbl.draw_item)(self.raw, hdc, x, y, w, h, dark_mode);
        }
    }

    pub fn on_mouse_event(
        &self,
        ev_type: i32,
        x: i32,
        y: i32,
        hwnd: *mut c_void,
        flag: i32,
    ) -> bool {
        if self.raw.is_null() || self.api_version < 3 {
            return false;
        }
        // SAFETY: Guarded by `api_version >= 3`.
        unsafe { ((*(*self.raw).vtable).on_mouse_event)(self.raw, ev_type, x, y, hwnd, flag) != 0 }
    }
}

/// Information and handles for one discovered plugin module.
pub struct LoadedPlugin {
    pub file_name: String,
    pub file_path: PathBuf,
    pub state: PluginState,
    pub error_code: u32,
    pub api_version: i32,
    pub metadata: PluginMetadata,
    pub items: Vec<PluginItemEntry>,
    #[cfg(windows)]
    module: windows::Win32::Foundation::HMODULE,
    raw: *mut ITMPluginRaw,
}

impl LoadedPlugin {
    pub fn display_name(&self) -> &str {
        if self.metadata.name.is_empty() {
            &self.file_name
        } else {
            &self.metadata.name
        }
    }
}

/// Manages discovery, loading, telemetry dispatch, and lifetime of native TrafficMonitor plugins.
pub struct PluginManager {
    host: Box<TrafficMonitorHost>,
    pub plugins: Vec<LoadedPlugin>,
    pub items: Vec<PluginItemEntry>,
}

impl PluginManager {
    pub fn new(plugin_config_dir: &Path) -> Self {
        let _ = fs::create_dir_all(plugin_config_dir);
        Self {
            host: TrafficMonitorHost::new(plugin_config_dir),
            plugins: Vec::new(),
            items: Vec::new(),
        }
    }

    pub fn set_notify_callback(&self, cb: impl Fn(&str) + 'static) {
        self.host.set_notify_callback(cb);
    }

    /// Scan `plugins_dir/*.dll` and initialize all enabled TrafficMonitor C++ plugins.
    #[cfg(windows)]
    pub fn load_plugins(
        &mut self,
        plugins_dir: &Path,
        plugin_config_dir: &Path,
        disabled: &BTreeSet<String>,
    ) {
        use windows::Win32::Foundation::{FreeLibrary, GetLastError, HMODULE};
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        use windows::core::{PCSTR, PCWSTR};

        let _ = fs::create_dir_all(plugins_dir);
        let _ = fs::create_dir_all(plugin_config_dir);

        let Ok(entries) = fs::read_dir(plugins_dir) else {
            return;
        };

        let mut dll_paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            })
            .collect();
        dll_paths.sort();

        let mut config_dir_str = plugin_config_dir.to_string_lossy().into_owned();
        if !config_dir_str.ends_with('\\') && !config_dir_str.ends_with('/') {
            config_dir_str.push('\\');
        }
        let config_dir_wide = to_wide(&config_dir_str);

        for path in dll_paths {
            let file_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown.dll")
                .to_owned();

            if disabled.contains(&file_name) {
                self.plugins.push(LoadedPlugin {
                    file_name,
                    file_path: path,
                    state: PluginState::Disabled,
                    error_code: 0,
                    api_version: 0,
                    metadata: PluginMetadata::default(),
                    items: Vec::new(),
                    module: HMODULE::default(),
                    raw: std::ptr::null_mut(),
                });
                continue;
            }

            let path_wide = to_wide(&path.to_string_lossy());
            // SAFETY: Loads user-supplied TrafficMonitor plugin DLL from `plugins/`.
            let module = match unsafe { LoadLibraryW(PCWSTR(path_wide.as_ptr())) } {
                Ok(m) => m,
                Err(_) => {
                    // SAFETY: Reads immediate Win32 error code after failed LoadLibraryW.
                    let err = unsafe { GetLastError().0 };
                    self.plugins.push(LoadedPlugin {
                        file_name,
                        file_path: path,
                        state: PluginState::ModuleLoadFailed,
                        error_code: err,
                        api_version: 0,
                        metadata: PluginMetadata::default(),
                        items: Vec::new(),
                        module: HMODULE::default(),
                        raw: std::ptr::null_mut(),
                    });
                    continue;
                }
            };

            // SAFETY: Looks up standard `TMPluginGetInstance` exported C entry function.
            let entry_sym =
                unsafe { GetProcAddress(module, PCSTR(c"TMPluginGetInstance".as_ptr().cast())) };
            let Some(sym) = entry_sym else {
                // SAFETY: Reads immediate Win32 error and unloads non-plugin DLL.
                let err = unsafe {
                    let e = GetLastError().0;
                    let _ = FreeLibrary(module);
                    e
                };
                self.plugins.push(LoadedPlugin {
                    file_name,
                    file_path: path,
                    state: PluginState::EntryNotFound,
                    error_code: err,
                    api_version: 0,
                    metadata: PluginMetadata::default(),
                    items: Vec::new(),
                    module: HMODULE::default(),
                    raw: std::ptr::null_mut(),
                });
                continue;
            };

            // SAFETY: Transmutes exported entry symbol to `extern "C" fn() -> *mut ITMPluginRaw`.
            let get_instance: FnTMPluginGetInstance = unsafe { std::mem::transmute(sym) };
            // SAFETY: Invokes plugin factory entry point.
            let raw_plugin = unsafe { get_instance() };
            if raw_plugin.is_null() {
                // SAFETY: Unloads module if factory returned null.
                unsafe {
                    let _ = FreeLibrary(module);
                }
                continue;
            }

            let loaded =
                self.register_raw_plugin(file_name, path, module, raw_plugin, &config_dir_wide);
            for item in &loaded.items {
                self.items.push(item.clone());
            }
            self.plugins.push(loaded);
        }
    }

    #[cfg(not(windows))]
    pub fn load_plugins(
        &mut self,
        _plugins_dir: &Path,
        _plugin_config_dir: &Path,
        _disabled: &BTreeSet<String>,
    ) {
    }

    /// Initialize and register an already-instantiated `ITMPluginRaw` pointer.
    pub fn register_raw_plugin(
        &mut self,
        file_name: String,
        file_path: PathBuf,
        #[cfg(windows)] module: windows::Win32::Foundation::HMODULE,
        raw_plugin: *mut ITMPluginRaw,
        config_dir_wide: &[u16],
    ) -> LoadedPlugin {
        // SAFETY: `raw_plugin` is non-null with a valid C++ vtable matching `ITMPlugin`.
        let api_version = unsafe { ((*(*raw_plugin).vtable).get_api_version)(raw_plugin) };
        if api_version <= 0 {
            return LoadedPlugin {
                file_name,
                file_path,
                state: PluginState::UnsupportedVersion,
                error_code: 0,
                api_version,
                metadata: PluginMetadata::default(),
                items: Vec::new(),
                #[cfg(windows)]
                module,
                raw: std::ptr::null_mut(),
            };
        }

        let host_ptr = self.host.as_raw_ptr();
        // SAFETY: Follows original `CPluginManager::LoadPlugins` initialization sequence.
        let (metadata, items) = unsafe {
            let vtbl = &*(*raw_plugin).vtable;
            if api_version >= 7 {
                (vtbl.on_initialize)(raw_plugin, host_ptr);
            }
            if api_version >= 2 {
                (vtbl.on_extended_info)(raw_plugin, EI_CONFIG_DIR, config_dir_wide.as_ptr());
            }

            let meta = PluginMetadata {
                name: read_wide_ptr((vtbl.get_info)(raw_plugin, TMI_NAME)),
                description: read_wide_ptr((vtbl.get_info)(raw_plugin, TMI_DESCRIPTION)),
                author: read_wide_ptr((vtbl.get_info)(raw_plugin, TMI_AUTHOR)),
                copyright: read_wide_ptr((vtbl.get_info)(raw_plugin, TMI_COPYRIGHT)),
                version: read_wide_ptr((vtbl.get_info)(raw_plugin, TMI_VERSION)),
                url: read_wide_ptr((vtbl.get_info)(raw_plugin, TMI_URL)),
            };

            let mut collected = Vec::new();
            let mut idx = 0i32;
            while idx < 64 {
                let item_ptr = (vtbl.get_item)(raw_plugin, idx);
                if item_ptr.is_null() {
                    break;
                }
                let item_vtbl = &*(*item_ptr).vtable;
                let item_id = read_wide_ptr((item_vtbl.get_item_id)(item_ptr));
                let item_name = read_wide_ptr((item_vtbl.get_item_name)(item_ptr));
                collected.push(PluginItemEntry {
                    api_version,
                    item_id,
                    item_name,
                    raw: item_ptr,
                });
                idx += 1;
            }
            (meta, collected)
        };

        LoadedPlugin {
            file_name,
            file_path,
            state: PluginState::Loaded,
            error_code: 0,
            api_version,
            metadata,
            items,
            #[cfg(windows)]
            module,
            raw: raw_plugin,
        }
    }

    /// Push updated telemetry and invoke `DataRequired` + `OnMonitorInfo` on every loaded plugin.
    pub fn tick_all(
        &self,
        snap: &MonitorSnapshot,
        cfg: &AppConfig,
        main_hwnd: *mut c_void,
        taskbar_hwnd: *mut c_void,
        dpi: i32,
        theme_color: u32,
    ) {
        self.host
            .update_context(snap, cfg, main_hwnd, taskbar_hwnd, dpi, theme_color);

        let raw_info = RawMonitorInfo {
            up_speed: snap.up_speed_bps.max(0.0) as u64,
            down_speed: snap.down_speed_bps.max(0.0) as u64,
            cpu_usage: snap.system.cpu_percent.round() as i32,
            memory_usage: snap.system.memory_percent.round() as i32,
            gpu_usage: snap.gpu_percent().round() as i32,
            hdd_usage: snap.hardware.disk_percent.round() as i32,
            cpu_temperature: snap
                .temperatures
                .cpu_c
                .map(|v| v.round() as i32)
                .unwrap_or(-1),
            gpu_temperature: snap
                .temperatures
                .gpu_c
                .map(|v| v.round() as i32)
                .unwrap_or(-1),
            hdd_temperature: snap
                .temperatures
                .hdd_c
                .map(|v| v.round() as i32)
                .unwrap_or(-1),
            main_board_temperature: snap
                .temperatures
                .mainboard_c
                .map(|v| v.round() as i32)
                .unwrap_or(-1),
            cpu_freq: (snap.hardware.cpu_freq_mhz / 1000.0).round() as i32,
        };

        for plugin in &self.plugins {
            if plugin.state != PluginState::Loaded || plugin.raw.is_null() {
                continue;
            }
            // SAFETY: Calls `DataRequired` and `OnMonitorInfo` on live loaded plugins.
            unsafe {
                let vtbl = &*(*plugin.raw).vtable;
                (vtbl.data_required)(plugin.raw);
                (vtbl.on_monitor_info)(plugin.raw, &raw_info);
            }
        }
    }

    /// Broadcast drawing colors and taskbar state to API v2+ plugins before rendering.
    pub fn notify_draw_colors(&self, label_color: u32, value_color: u32, is_taskbar: bool) {
        let label_w = to_wide(&label_color.to_string());
        let value_w = to_wide(&value_color.to_string());
        let tb_w = to_wide(if is_taskbar { "1" } else { "0" });

        for plugin in &self.plugins {
            if plugin.state != PluginState::Loaded || plugin.raw.is_null() || plugin.api_version < 2
            {
                continue;
            }
            // SAFETY: Guarded by `api_version >= 2`.
            unsafe {
                let vtbl = &*(*plugin.raw).vtable;
                (vtbl.on_extended_info)(plugin.raw, EI_LABEL_TEXT_COLOR, label_w.as_ptr());
                (vtbl.on_extended_info)(plugin.raw, EI_VALUE_TEXT_COLOR, value_w.as_ptr());
                (vtbl.on_extended_info)(plugin.raw, EI_DRAW_TASKBAR_WND, tb_w.as_ptr());
            }
        }
    }

    /// Aggregate tooltip lines exported by API v2+ plugins.
    pub fn collect_tooltips(&self) -> Vec<String> {
        let mut out = Vec::new();
        for plugin in &self.plugins {
            if plugin.state != PluginState::Loaded || plugin.raw.is_null() || plugin.api_version < 2
            {
                continue;
            }
            // SAFETY: Guarded by `api_version >= 2`.
            let tip = unsafe {
                let vtbl = &*(*plugin.raw).vtable;
                read_wide_ptr((vtbl.get_tooltip_info)(plugin.raw))
            };
            let trimmed = tip.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_owned());
            }
        }
        out
    }

    /// List all commands exported by API v5+ plugins for context menu integration.
    pub fn collect_commands(&self) -> Vec<PluginCommandInfo> {
        let mut cmds = Vec::new();
        for (p_idx, plugin) in self.plugins.iter().enumerate() {
            if plugin.state != PluginState::Loaded || plugin.raw.is_null() || plugin.api_version < 5
            {
                continue;
            }
            // SAFETY: Guarded by `api_version >= 5`.
            unsafe {
                let vtbl = &*(*plugin.raw).vtable;
                let count = (vtbl.get_command_count)(plugin.raw).clamp(0, 32);
                for c_idx in 0..count {
                    let name = read_wide_ptr((vtbl.get_command_name)(plugin.raw, c_idx));
                    if name.is_empty() {
                        continue;
                    }
                    let checked = (vtbl.is_command_checked)(plugin.raw, c_idx) != 0;
                    cmds.push(PluginCommandInfo {
                        plugin_index: p_idx,
                        command_index: c_idx,
                        plugin_name: plugin.display_name().to_owned(),
                        command_name: name,
                        checked,
                    });
                }
            }
        }
        cmds
    }

    pub fn invoke_command(&self, plugin_index: usize, command_index: i32, hwnd: *mut c_void) {
        let Some(plugin) = self.plugins.get(plugin_index) else {
            return;
        };
        if plugin.state != PluginState::Loaded || plugin.raw.is_null() || plugin.api_version < 5 {
            return;
        }
        // SAFETY: Guarded by `api_version >= 5`.
        unsafe {
            let vtbl = &*(*plugin.raw).vtable;
            (vtbl.on_plugin_command)(plugin.raw, command_index, hwnd, std::ptr::null_mut());
        }
    }

    /// Open a plugin's native options dialog; returns `Ok(true)` if options changed.
    pub fn show_plugin_options(
        &self,
        plugin_index: usize,
        parent_hwnd: *mut c_void,
    ) -> Option<bool> {
        let plugin = self.plugins.get(plugin_index)?;
        if plugin.state != PluginState::Loaded || plugin.raw.is_null() {
            return None;
        }
        // SAFETY: `ShowOptionsDialog` exists on all `ITMPlugin` v1+ instances.
        let ret = unsafe { ((*(*plugin.raw).vtable).show_options_dialog)(plugin.raw, parent_hwnd) };
        if ret == OR_OPTION_NOT_PROVIDED {
            None
        } else {
            Some(ret == OR_OPTION_CHANGED)
        }
    }

    pub fn find_item_by_id(&self, item_id: &str) -> Option<&PluginItemEntry> {
        self.items.iter().find(|it| it.item_id == item_id)
    }

    pub fn plugin_index_by_item_id(&self, item_id: &str) -> Option<usize> {
        self.plugins
            .iter()
            .enumerate()
            .find(|(_, p)| p.items.iter().any(|it| it.item_id == item_id))
            .map(|(idx, _)| idx)
    }

    #[cfg(windows)]
    pub fn plugin_summary_by_item_id(&self, item_id: &str) -> Option<PluginMenuSummary> {
        use windows::Win32::UI::WindowsAndMessaging::HICON;
        let idx = self.plugin_index_by_item_id(item_id)?;
        let plugin = self.plugins.get(idx)?;
        if plugin.state != PluginState::Loaded || plugin.raw.is_null() {
            return None;
        }
        let icon = if plugin.api_version >= 5 {
            // SAFETY: `get_plugin_icon` exists on API v5+ `ITMPlugin` instances.
            let raw_icon = unsafe { ((*(*plugin.raw).vtable).get_plugin_icon)(plugin.raw) };
            if raw_icon.is_null() {
                None
            } else {
                Some(HICON(raw_icon))
            }
        } else {
            None
        };
        Some(PluginMenuSummary {
            plugin_index: idx,
            name: plugin.display_name().to_owned(),
            icon,
        })
    }

    #[cfg(windows)]
    pub fn commands_for_item_id(
        &self,
        item_id: &str,
    ) -> Vec<(String, bool, Option<windows::Win32::UI::WindowsAndMessaging::HICON>)> {
        use windows::Win32::UI::WindowsAndMessaging::HICON;
        let Some(idx) = self.plugin_index_by_item_id(item_id) else {
            return Vec::new();
        };
        let Some(plugin) = self.plugins.get(idx) else {
            return Vec::new();
        };
        if plugin.state != PluginState::Loaded || plugin.raw.is_null() || plugin.api_version < 5 {
            return Vec::new();
        }
        let mut out = Vec::new();
        // SAFETY: Guarded by `api_version >= 5`.
        unsafe {
            let vtbl = &*(*plugin.raw).vtable;
            let count = (vtbl.get_command_count)(plugin.raw).clamp(0, 64);
            for c_idx in 0..count {
                let name = read_wide_ptr((vtbl.get_command_name)(plugin.raw, c_idx));
                if name.is_empty() {
                    continue;
                }
                let checked = (vtbl.is_command_checked)(plugin.raw, c_idx) != 0;
                let raw_icon = (vtbl.get_command_icon)(plugin.raw, c_idx);
                let icon = if raw_icon.is_null() {
                    None
                } else {
                    Some(HICON(raw_icon))
                };
                out.push((name, checked, icon));
            }
        }
        out
    }

    pub fn invoke_command_by_item_id(
        &self,
        item_id: &str,
        command_index: i32,
        hwnd: *mut c_void,
    ) {
        if let Some(idx) = self.plugin_index_by_item_id(item_id) {
            self.invoke_command(idx, command_index, hwnd);
        }
    }

    pub fn show_options_by_item_id(&self, item_id: &str, parent_hwnd: *mut c_void) -> Option<bool> {
        let idx = self.plugin_index_by_item_id(item_id)?;
        self.show_plugin_options(idx, parent_hwnd)
    }
}

#[cfg(windows)]
pub struct PluginMenuSummary {
    pub plugin_index: usize,
    pub name: String,
    pub icon: Option<windows::Win32::UI::WindowsAndMessaging::HICON>,
}

impl Drop for PluginManager {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::FreeLibrary;
            for plugin in &mut self.plugins {
                if !plugin.module.0.is_null() {
                    // SAFETY: Frees every plugin DLL loaded by `LoadLibraryW`.
                    unsafe {
                        let _ = FreeLibrary(plugin.module);
                    }
                    plugin.module = windows::Win32::Foundation::HMODULE::default();
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::atomic::{AtomicI32, Ordering};

    use super::abi::*;
    use super::*;

    static TICK_COUNT: AtomicI32 = AtomicI32::new(0);
    static LAST_CPU_SEEN: AtomicI32 = AtomicI32::new(-1);
    static HOST_VERSION_SEEN: AtomicI32 = AtomicI32::new(-1);

    #[repr(C)]
    struct MockPluginItem {
        raw: IPluginItemRaw,
        name: Vec<u16>,
        id: Vec<u16>,
        label: Vec<u16>,
        value: Vec<u16>,
    }

    unsafe extern "C" fn mock_item_name(this: *const IPluginItemRaw) -> *const u16 {
        unsafe { (*(this.cast::<MockPluginItem>())).name.as_ptr() }
    }
    unsafe extern "C" fn mock_item_id(this: *const IPluginItemRaw) -> *const u16 {
        unsafe { (*(this.cast::<MockPluginItem>())).id.as_ptr() }
    }
    unsafe extern "C" fn mock_item_label(this: *const IPluginItemRaw) -> *const u16 {
        unsafe { (*(this.cast::<MockPluginItem>())).label.as_ptr() }
    }
    unsafe extern "C" fn mock_item_value(this: *const IPluginItemRaw) -> *const u16 {
        unsafe { (*(this.cast::<MockPluginItem>())).value.as_ptr() }
    }
    unsafe extern "C" fn mock_is_custom(_this: *const IPluginItemRaw) -> bool {
        false
    }
    unsafe extern "C" fn mock_width(_this: *const IPluginItemRaw) -> i32 {
        64
    }
    unsafe extern "C" fn mock_draw(
        _this: *mut IPluginItemRaw,
        _hdc: *mut c_void,
        _x: i32,
        _y: i32,
        _w: i32,
        _h: i32,
        _dark: bool,
    ) {
    }
    unsafe extern "C" fn mock_width_ex(_this: *const IPluginItemRaw, _hdc: *mut c_void) -> i32 {
        0
    }
    unsafe extern "C" fn mock_mouse(
        _this: *mut IPluginItemRaw,
        _t: i32,
        _x: i32,
        _y: i32,
        _hwnd: *mut c_void,
        _flag: i32,
    ) -> i32 {
        1
    }
    unsafe extern "C" fn mock_key(
        _this: *mut IPluginItemRaw,
        _k: i32,
        _c: bool,
        _s: bool,
        _a: bool,
        _hwnd: *mut c_void,
        _flag: i32,
    ) -> i32 {
        0
    }
    unsafe extern "C" fn mock_info(
        _this: *mut IPluginItemRaw,
        _t: i32,
        _p1: *mut c_void,
        _p2: *mut c_void,
    ) -> *mut c_void {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn mock_graph_enabled(_this: *const IPluginItemRaw) -> i32 {
        1
    }
    unsafe extern "C" fn mock_graph_val(_this: *const IPluginItemRaw) -> f32 {
        0.75
    }
    unsafe extern "C" fn mock_draw_ex(
        _this: *mut IPluginItemRaw,
        _drawer: *mut IPluginDrawerRaw,
        _x: i32,
        _y: i32,
        _w: i32,
        _h: i32,
        _dark: bool,
    ) -> bool {
        false
    }
    unsafe extern "C" fn mock_double_line(_this: *const IPluginItemRaw) -> i32 {
        0
    }

    static MOCK_ITEM_VTABLE: IPluginItemVTable = IPluginItemVTable {
        get_item_name: mock_item_name,
        get_item_id: mock_item_id,
        get_item_label_text: mock_item_label,
        get_item_value_text: mock_item_value,
        get_item_value_sample_text: mock_item_value,
        is_custom_draw: mock_is_custom,
        get_item_width: mock_width,
        draw_item: mock_draw,
        get_item_width_ex: mock_width_ex,
        on_mouse_event: mock_mouse,
        on_keyboard_event: mock_key,
        on_item_info: mock_info,
        is_draw_resource_usage_graph: mock_graph_enabled,
        get_resource_usage_graph_value: mock_graph_val,
        draw_item_ex: mock_draw_ex,
        is_double_line_exclusive: mock_double_line,
    };

    #[repr(C)]
    struct MockPlugin {
        raw: ITMPluginRaw,
        item: *mut MockPluginItem,
        name: Vec<u16>,
        tip: Vec<u16>,
    }

    unsafe extern "C" fn mock_api_ver(_this: *const ITMPluginRaw) -> i32 {
        8
    }
    unsafe extern "C" fn mock_get_item(this: *mut ITMPluginRaw, idx: i32) -> *mut IPluginItemRaw {
        if idx == 0 {
            unsafe { (*(this.cast::<MockPlugin>())).item.cast::<IPluginItemRaw>() }
        } else {
            std::ptr::null_mut()
        }
    }
    unsafe extern "C" fn mock_data_req(_this: *mut ITMPluginRaw) {
        TICK_COUNT.fetch_add(1, Ordering::SeqCst);
    }
    unsafe extern "C" fn mock_options(_this: *mut ITMPluginRaw, _h: *mut c_void) -> i32 {
        OR_OPTION_NOT_PROVIDED
    }
    unsafe extern "C" fn mock_get_info(this: *mut ITMPluginRaw, idx: i32) -> *const u16 {
        if idx == TMI_NAME {
            unsafe { (*(this.cast::<MockPlugin>())).name.as_ptr() }
        } else {
            std::ptr::null()
        }
    }
    unsafe extern "C" fn mock_on_monitor(_this: *mut ITMPluginRaw, info: *const RawMonitorInfo) {
        if !info.is_null() {
            LAST_CPU_SEEN.store(unsafe { (*info).cpu_usage }, Ordering::SeqCst);
        }
    }
    unsafe extern "C" fn mock_tooltip(this: *mut ITMPluginRaw) -> *const u16 {
        unsafe { (*(this.cast::<MockPlugin>())).tip.as_ptr() }
    }
    unsafe extern "C" fn mock_ext(_this: *mut ITMPluginRaw, _idx: i32, _data: *const u16) {}
    unsafe extern "C" fn mock_icon(_this: *mut ITMPluginRaw) -> *mut c_void {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn mock_cmd_count(_this: *mut ITMPluginRaw) -> i32 {
        0
    }
    unsafe extern "C" fn mock_cmd_name(_this: *mut ITMPluginRaw, _idx: i32) -> *const u16 {
        std::ptr::null()
    }
    unsafe extern "C" fn mock_cmd_icon(_this: *mut ITMPluginRaw, _idx: i32) -> *mut c_void {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn mock_cmd_run(
        _this: *mut ITMPluginRaw,
        _idx: i32,
        _h: *mut c_void,
        _p: *mut c_void,
    ) {
    }
    unsafe extern "C" fn mock_cmd_chk(_this: *mut ITMPluginRaw, _idx: i32) -> i32 {
        0
    }
    unsafe extern "C" fn mock_on_init(_this: *mut ITMPluginRaw, app: *mut ITrafficMonitorRaw) {
        if !app.is_null() {
            let v = unsafe { ((*(*app).vtable).get_api_version)(app) };
            HOST_VERSION_SEEN.store(v, Ordering::SeqCst);
        }
    }

    static MOCK_PLUGIN_VTABLE: ITMPluginVTable = ITMPluginVTable {
        get_api_version: mock_api_ver,
        get_item: mock_get_item,
        data_required: mock_data_req,
        show_options_dialog: mock_options,
        get_info: mock_get_info,
        on_monitor_info: mock_on_monitor,
        get_tooltip_info: mock_tooltip,
        on_extended_info: mock_ext,
        get_plugin_icon: mock_icon,
        get_command_count: mock_cmd_count,
        get_command_name: mock_cmd_name,
        get_command_icon: mock_cmd_icon,
        on_plugin_command: mock_cmd_run,
        is_command_checked: mock_cmd_chk,
        on_initialize: mock_on_init,
    };

    #[test]
    fn verifies_cpp_vtable_abi_roundtrip() {
        let mut item = Box::new(MockPluginItem {
            raw: IPluginItemRaw {
                vtable: &MOCK_ITEM_VTABLE,
            },
            name: to_wide("Weather"),
            id: to_wide("weather_01"),
            label: to_wide("天气"),
            value: to_wide("24℃"),
        });
        let mut plugin = Box::new(MockPlugin {
            raw: ITMPluginRaw {
                vtable: &MOCK_PLUGIN_VTABLE,
            },
            item: &mut *item,
            name: to_wide("MockWeatherPlugin"),
            tip: to_wide("晴 24℃"),
        });

        let mut mgr = PluginManager::new(Path::new("."));
        let cfg_dir_w = to_wide(".\\");
        let loaded = mgr.register_raw_plugin(
            "MockWeather.dll".to_owned(),
            PathBuf::from("MockWeather.dll"),
            #[cfg(windows)]
            windows::Win32::Foundation::HMODULE::default(),
            &mut plugin.raw,
            &cfg_dir_w,
        );
        assert_eq!(loaded.state, PluginState::Loaded);
        assert_eq!(loaded.metadata.name, "MockWeatherPlugin");
        assert_eq!(HOST_VERSION_SEEN.load(Ordering::SeqCst), 1);

        for it in &loaded.items {
            mgr.items.push(it.clone());
        }
        mgr.plugins.push(loaded);

        let mut snap = MonitorSnapshot::default();
        snap.system.cpu_percent = 42.0;
        let cfg = AppConfig::default();
        mgr.tick_all(
            &snap,
            &cfg,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            96,
            0,
        );

        assert!(TICK_COUNT.load(Ordering::SeqCst) >= 1);
        assert_eq!(LAST_CPU_SEEN.load(Ordering::SeqCst), 42);
        assert_eq!(mgr.collect_tooltips(), vec!["晴 24℃".to_owned()]);

        let entry = mgr.find_item_by_id("weather_01").unwrap();
        assert_eq!(entry.label_text(), "天气");
        assert_eq!(entry.value_text(), "24℃");
        assert_eq!(entry.resource_usage_graph_value(), Some(0.75));
        assert!(entry.on_mouse_event(MT_LCLICKED, 10, 10, std::ptr::null_mut(), MF_TASKBAR_WND));
    }
}
