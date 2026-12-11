#[cfg(windows)]
mod win_tray {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, HMENU, MF_CHECKED,
        MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, RegisterWindowMessageW,
        SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        TrackPopupMenu,
    };
    use windows::core::PCWSTR;

    use crate::config::{AdapterSelection, SpeedUnit};
    use crate::monitor::format::{format_bytes, format_percent, format_speed};
    use crate::ui::{
        CMD_ADAPTER_ALL, CMD_ADAPTER_AUTO, CMD_ADAPTER_BASE, CMD_EXIT, CMD_OPACITY_40,
        CMD_OPACITY_60, CMD_OPACITY_80, CMD_OPACITY_100, CMD_PLUGIN_CMD_BASE, CMD_SHOW_HISTORY,
        CMD_SHOW_NET_INFO, CMD_SHOW_PLUGIN_DLG, CMD_SHOW_SETTINGS, CMD_SHOW_SKIN_DLG,
        CMD_SKIN_BASE, CMD_TB_TOGGLE_COLORFUL, CMD_TB_TOGGLE_CPU_MEM, CMD_TB_TOGGLE_EXTRA_TEMP,
        CMD_TB_TOGGLE_FREQ_TRAFFIC, CMD_TB_TOGGLE_GPU_DISK, CMD_TB_TOGGLE_GRAPH,
        CMD_TB_TOGGLE_HORIZONTAL, CMD_TB_TOGGLE_LEFT_POS, CMD_TB_TOGGLE_NET,
        CMD_TB_TOGGLE_RIGHT_ALIGN, CMD_TB_TOGGLE_TEMP, CMD_TB_TOGGLE_TRANSPARENT,
        CMD_TOGGLE_ALWAYS_ON_TOP, CMD_TOGGLE_AUTO_START, CMD_TOGGLE_FLOATING,
        CMD_TOGGLE_FULLSCREEN_HIDE, CMD_TOGGLE_LOCK_POS, CMD_TOGGLE_MORE_INFO,
        CMD_TOGGLE_PENETRATE, CMD_TOGGLE_SPEED_UNIT, CMD_TOGGLE_TASKBAR, WM_TRAY_ICON,
        dispatch_command, with_controller, with_controller_mut,
    };
    use crate::win32::to_wide;

    const TRAY_UID: u32 = 1;

    pub fn register_taskbar_created_message() -> u32 {
        let name = to_wide("TaskbarCreated");
        // SAFETY: `name` is NUL-terminated.
        unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) }
    }

    pub fn add_tray_icon(hwnd: HWND, icon: HICON) {
        let mut nid = build_base_nid(hwnd, icon);
        write_wide_buf(&mut nid.szTip, "TrafficMonitor-RS");
        // SAFETY: `nid.cbSize` is initialized and `hwnd` is valid.
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
    }

    pub fn update_tray_tooltip() {
        let data = with_controller(|ctrl| {
            let snap = &ctrl.monitor.latest;
            let unit = ctrl.config.general.speed_unit;
            let up = format_speed(snap.up_speed_bps, unit, false);
            let down = format_speed(snap.down_speed_bps, unit, false);
            let cpu = format_percent(snap.system.cpu_percent);
            let mem = format_percent(snap.system.memory_percent);
            let today = format_bytes(snap.traffic_summary.today.total_bytes());
            let mut tip = format!("↑: {up}  ↓: {down}\nCPU: {cpu}  内存: {mem}\n今日流量: {today}");
            let plugin_tips = ctrl.plugin_manager.collect_tooltips();
            if let Some(first) = plugin_tips.first() {
                tip.push('\n');
                tip.push_str(first);
            }
            (ctrl.floating_hwnd, ctrl.app_icon, tip)
        });

        if let Some((hwnd, icon, tip)) = data {
            if hwnd.0.is_null() {
                return;
            }
            let mut nid = build_base_nid(hwnd, icon);
            nid.uFlags = NIF_TIP;
            write_wide_buf(&mut nid.szTip, &tip);
            // SAFETY: Updates tooltip on existing tray icon.
            let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
        }
    }

    /// Show a Windows system tray balloon notification (used for alerts and plugin notifications).
    pub fn show_balloon_notification(title: &str, message: &str) {
        let handles = with_controller(|ctrl| (ctrl.floating_hwnd, ctrl.app_icon));
        let Some((hwnd, icon)) = handles else {
            return;
        };
        if hwnd.0.is_null() {
            return;
        }
        let mut nid = build_base_nid(hwnd, icon);
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;
        write_wide_buf(&mut nid.szInfoTitle, title);
        write_wide_buf(&mut nid.szInfo, message);
        // SAFETY: Triggers Windows tray balloon notification on existing tray icon.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    }

    pub fn remove_tray_icon(hwnd: HWND) {
        if hwnd.0.is_null() {
            return;
        }
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            ..Default::default()
        };
        // SAFETY: Removes tray icon associated with `(hwnd, TRAY_UID)`.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
    }

    /// Display the classic TrafficMonitor right-click context menu matching original `main.png`.
    pub fn show_context_menu(owner: HWND) {
        let snapshot = with_controller_mut(|ctrl| {
            ctrl.reload_skin_list();
            ctrl.cached_plugin_commands = ctrl.plugin_manager.collect_commands();
            (
                ctrl.config.clone(),
                ctrl.monitor.latest.adapters.clone(),
                ctrl.available_skins.clone(),
                ctrl.cached_plugin_commands.clone(),
            )
        });
        let Some((cfg, adapters, skins, plugin_cmds)) = snapshot else {
            return;
        };

        // SAFETY: Creates temporary Win32 popup menus, tracks selection, and destroys menu handle.
        let selected_cmd = unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };

            if let Ok(net_menu) = CreatePopupMenu() {
                let auto_flag = matches!(cfg.general.adapter, AdapterSelection::Auto);
                let all_flag = matches!(cfg.general.adapter, AdapterSelection::All);
                append_check(net_menu, CMD_ADAPTER_AUTO, "自动选择", auto_flag);
                append_check(net_menu, CMD_ADAPTER_ALL, "选择全部", all_flag);
                append_sep(net_menu);
                for (idx, adapter) in adapters.iter().take(24).enumerate() {
                    let checked = matches!(
                        cfg.general.adapter,
                        AdapterSelection::Specific { luid, .. } if luid == adapter.luid
                    );
                    let status = if adapter.is_up { "在线" } else { "离线" };
                    let label = format!("{} [{}]", adapter.alias, status);
                    append_check(net_menu, CMD_ADAPTER_BASE + idx as u32, &label, checked);
                }
                append_submenu(menu, net_menu, "选择网络连接(&S)");
            }

            append_item(menu, CMD_SHOW_NET_INFO, "连接详情(&I)");
            append_sep(menu);

            append_check(
                menu,
                CMD_TOGGLE_ALWAYS_ON_TOP,
                "总是置顶(&T)",
                cfg.floating.always_on_top,
            );
            append_check(
                menu,
                CMD_TOGGLE_PENETRATE,
                "鼠标穿透(&M)",
                cfg.floating.mouse_penetrate,
            );
            append_check(
                menu,
                CMD_TOGGLE_LOCK_POS,
                "锁定窗口位置(&L)",
                cfg.floating.lock_position,
            );
            append_check(
                menu,
                CMD_TOGGLE_MORE_INFO,
                "显示更多信息(&C)",
                cfg.floating.show_more_info,
            );
            append_check(
                menu,
                CMD_TOGGLE_TASKBAR,
                "显示任务栏窗口(&W)",
                cfg.taskbar.enabled,
            );
            append_check(
                menu,
                CMD_TOGGLE_FLOATING,
                "显示主窗口(&H)",
                cfg.floating.visible,
            );

            if let Ok(op_menu) = CreatePopupMenu() {
                let op = cfg.floating.opacity;
                append_check(op_menu, CMD_OPACITY_100, "100%", op >= 240);
                append_check(op_menu, CMD_OPACITY_80, "80%", (180..240).contains(&op));
                append_check(op_menu, CMD_OPACITY_60, "60%", (130..180).contains(&op));
                append_check(op_menu, CMD_OPACITY_40, "40%", op < 130);
                append_submenu(menu, op_menu, "窗口不透明度(&P)");
            }

            if let Ok(tb_menu) = CreatePopupMenu() {
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_NET,
                    "显示网速 (上传/下载)",
                    cfg.taskbar.show_net_speed,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_CPU_MEM,
                    "显示 CPU / 内存",
                    cfg.taskbar.show_cpu_memory,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_GPU_DISK,
                    "显示 GPU / 硬盘",
                    cfg.taskbar.show_gpu_disk,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_TEMP,
                    "显示 CPU / GPU 温度",
                    cfg.taskbar.show_temperatures,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_EXTRA_TEMP,
                    "显示硬盘 / 主板温度",
                    cfg.taskbar.show_extra_temps,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_FREQ_TRAFFIC,
                    "显示 CPU 主频 / 今日流量",
                    cfg.taskbar.show_freq_traffic,
                );
                append_sep(tb_menu);
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_TRANSPARENT,
                    "背景透明 (原版风格)",
                    cfg.taskbar.transparent_bg,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_RIGHT_ALIGN,
                    "数值右对齐",
                    cfg.taskbar.value_right_align,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_GRAPH,
                    "显示资源占用进度条",
                    cfg.taskbar.show_resource_graph,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_COLORFUL,
                    "指定每个项目的颜色",
                    cfg.taskbar.colorful_items,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_HORIZONTAL,
                    "水平排列",
                    cfg.taskbar.horizontal_arrange,
                );
                append_check(
                    tb_menu,
                    CMD_TB_TOGGLE_LEFT_POS,
                    "任务栏窗口显示在左侧",
                    cfg.taskbar.position_on_left,
                );
                append_submenu(menu, tb_menu, "任务栏显示设置");
            }

            append_sep(menu);

            if let Ok(more_menu) = CreatePopupMenu() {
                append_item(more_menu, CMD_SHOW_SKIN_DLG, "更换皮肤(&K)...");
                if let Ok(quick_skin) = CreatePopupMenu() {
                    for (idx, skin_id) in skins.iter().take(32).enumerate() {
                        let checked = cfg.floating.skin_name == *skin_id;
                        append_check(quick_skin, CMD_SKIN_BASE + idx as u32, skin_id, checked);
                    }
                    append_submenu(more_menu, quick_skin, "快速切换皮肤");
                }
                append_item(more_menu, CMD_SHOW_HISTORY, "历史流量统计(&T)...");
                append_item(more_menu, CMD_SHOW_PLUGIN_DLG, "插件管理(&P)...");
                if !plugin_cmds.is_empty()
                    && let Ok(cmd_menu) = CreatePopupMenu()
                {
                    for (idx, cmd) in plugin_cmds.iter().take(48).enumerate() {
                        let label = format!("[{}] {}", cmd.plugin_name, cmd.command_name);
                        append_check(
                            cmd_menu,
                            CMD_PLUGIN_CMD_BASE + idx as u32,
                            &label,
                            cmd.checked,
                        );
                    }
                    append_submenu(more_menu, cmd_menu, "插件命令");
                }
                append_sep(more_menu);
                let unit_label = match cfg.general.speed_unit {
                    SpeedUnit::BytesPerSec => "网速单位: B/s (点击切换 b/s)",
                    SpeedUnit::BitsPerSec => "网速单位: b/s (点击切换 B/s)",
                };
                append_item(more_menu, CMD_TOGGLE_SPEED_UNIT, unit_label);
                append_check(
                    more_menu,
                    CMD_TOGGLE_FULLSCREEN_HIDE,
                    "有程序全屏运行时隐藏主窗口",
                    cfg.floating.hide_on_fullscreen,
                );
                append_check(
                    more_menu,
                    CMD_TOGGLE_AUTO_START,
                    "开机时自动运行",
                    cfg.general.auto_start,
                );
                append_submenu(menu, more_menu, "其他功能(&E)");
            }

            append_item(menu, CMD_SHOW_SETTINGS, "选项(&O)...");
            append_sep(menu);
            append_item(menu, CMD_EXIT, "退出(&X)");

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(owner);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                owner,
                None,
            );
            let _ = DestroyMenu(menu);
            cmd.0 as u32
        };

        if selected_cmd != 0 {
            dispatch_command(selected_cmd);
        }
    }

    fn build_base_nid(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: icon,
            ..Default::default()
        }
    }

    fn write_wide_buf<const N: usize>(dst: &mut [u16; N], text: &str) {
        dst.fill(0);
        for (slot, ch) in dst
            .iter_mut()
            .take(N.saturating_sub(1))
            .zip(text.encode_utf16())
        {
            *slot = ch;
        }
    }

    unsafe fn append_item(menu: HMENU, id: u32, label: &str) {
        let wide = to_wide(label);
        // SAFETY: Caller passes valid `menu`; `wide` is NUL-terminated.
        let _ = unsafe { AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(wide.as_ptr())) };
    }

    unsafe fn append_check(menu: HMENU, id: u32, label: &str, checked: bool) {
        let wide = to_wide(label);
        let flag = if checked {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        // SAFETY: Caller passes valid `menu`; `wide` is NUL-terminated.
        let _ = unsafe { AppendMenuW(menu, flag, id as usize, PCWSTR(wide.as_ptr())) };
    }

    unsafe fn append_submenu(parent: HMENU, child: HMENU, label: &str) {
        let wide = to_wide(label);
        // SAFETY: `child` ownership transfers to `parent` upon successful `AppendMenuW`.
        let _ = unsafe { AppendMenuW(parent, MF_POPUP, child.0 as usize, PCWSTR(wide.as_ptr())) };
    }

    unsafe fn append_sep(menu: HMENU) {
        // SAFETY: Appends visual separator to valid menu handle.
        let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
    }
}

#[cfg(windows)]
pub use win_tray::*;
