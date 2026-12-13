//! Direct binding for upstream `IDD_OPTIONS_DIALOG`, `IDD_MAIN_WND_SETTINGS_DIALOG`,
//! and `IDD_GENERAL_SETTINGS_DIALOG` (`OptionsDlg.cpp`, `MainWndSettingsDlg.cpp`, `GeneralSettingsDlg.cpp`).

#[cfg(windows)]
mod win {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{DeleteObject, HBRUSH};
    use windows::Win32::UI::Controls::{
        NMHDR, TCIF_TEXT, TCITEMW, TCM_ADJUSTRECT, TCM_GETCURSEL, TCM_INSERTITEMW, TCM_SETCURSEL,
        TCN_SELCHANGE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateDialogParamW, DialogBoxParamW, EndDialog, GWL_STYLE, GetClientRect, GetDlgItem,
        GetWindowLongW, MoveWindow, SW_HIDE, SW_SHOW, SendMessageW, SetWindowLongW, ShowWindow,
        WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY, WM_INITDIALOG, WM_MOUSEWHEEL, WM_NOTIFY,
        WM_VSCROLL, WS_VSCROLL,
    };
    use windows::core::{PCWSTR, PWSTR};

    use crate::config::{
        AppConfig, DoubleClickAction, HI_CPU, HI_GPU, HI_HDD, HI_MBD, MemoryDisplayMode,
        SpeedUnitSelect,
    };
    use crate::i18n::{available_languages, load_text, translate_dialog};
    use crate::resource::{
        IDC_ALOW_OUT_OF_BORDER_CHECK, IDC_ALWAYS_ON_TOP_CHECK, IDC_APPLY_BUTTON,
        IDC_AUTO_RUN_CHECK, IDC_AUTO_RUN_METHOD_REGESTRY_RADIO,
        IDC_AUTO_RUN_METHOD_TASK_SCHEDULE_RADIO, IDC_BROWSE_BUTTON, IDC_CHECK_NOW_BUTTON,
        IDC_CHECK_UPDATE_CHECK, IDC_CPU_CHECK, IDC_CPU_TEMP_STATIC, IDC_CPU_TEMP_TIP_CHECK,
        IDC_CPU_TEMP_TIP_EDIT, IDC_DISPLAY_TEXT_SETTING_BUTTON, IDC_DOUBLE_CLICK_ACTION_STATIC,
        IDC_DOUBLE_CLICK_COMBO, IDC_EXE_PATH_EDIT, IDC_EXE_PATH_STATIC, IDC_FONT_NAME_EDIT,
        IDC_FONT_SIZE_EDIT, IDC_FONT_SIZE_STATIC, IDC_FONT_STATIC, IDC_FULLSCREEN_HIDE_CHECK,
        IDC_GITEE_RADIO, IDC_GITHUB_RADIO, IDC_GPU_CHECK, IDC_GPU_TEMP_STATIC,
        IDC_GPU_TEMP_TIP_CHECK, IDC_GPU_TEMP_TIP_EDIT, IDC_HDD_CHECK, IDC_HDD_STATIC,
        IDC_HDD_TEMP_TIP_CHECK, IDC_HDD_TIP_EDIT, IDC_HIDE_PERCENTAGE_CHECK, IDC_HIDE_UNIT_CHECK,
        IDC_LANGUAGE_COMBO, IDC_LANGUAGE_STATIC, IDC_LOCK_WINDOW_POS_CHECK, IDC_MBD_CHECK,
        IDC_MBD_TEMP_STATIC, IDC_MBD_TEMP_TIP_CHECK, IDC_MBD_TEMP_TIP_EDIT,
        IDC_MEMORY_DISPLAY_COMBO, IDC_MEMORY_DISPLAY_MODE_STATIC, IDC_MEMORY_USAGE_BACK_STATIC,
        IDC_MEMORY_USAGE_TIP_CHECK, IDC_MEMORY_USAGE_TIP_EDIT, IDC_MILLISECONDS_STATIC,
        IDC_MONITOR_INTERVAL_STATIC, IDC_MONITOR_SPAN_EDIT, IDC_MOUSE_PENETRATE_CHECK,
        IDC_OPEN_CONFIG_PATH_BUTTON, IDC_PLUGIN_MANAGE_BUTTON, IDC_RESET_AUTO_RUN_BUTTON,
        IDC_RESOTRE_SKIN_DEFAULT_BUTTON, IDC_RESTORE_DEFAULT_TIME_SPAN_BUTTON,
        IDC_SAVE_TO_APPDATA_RADIO, IDC_SAVE_TO_PROGRAM_DIR_RADIO, IDC_SELECT_CONNECTIONS_BUTTON,
        IDC_SELECT_CPU_COMBO, IDC_SELECT_CPU_STATIC, IDC_SELECT_HARD_DISK_COMBO,
        IDC_SELECT_HDD_STATIC, IDC_SEPARATE_VALUE_UNIT_CHECK, IDC_SET_FONT_BUTTON,
        IDC_SHOW_ALL_CONNECTION_CHECK, IDC_SHOW_NOTIFY_ICON_CHECK, IDC_SHOW_TOOL_TIP_CHK,
        IDC_SPECIFY_EACH_ITEM_COLOR_CHECK, IDC_SPEED_SHORT_MODE_CHECK2, IDC_SWITCH_UP_DOWN_CHECK,
        IDC_TAB1, IDC_TEXT_COLOR_STATIC, IDC_TODAY_TRAFFIC_BACK_STATIC,
        IDC_TODAY_TRAFFIC_TIP_CHECK, IDC_TODAY_TRAFFIC_TIP_COMBO, IDC_TODAY_TRAFFIC_TIP_EDIT,
        IDC_TXT_COLOR_LABEL_STATIC, IDC_UNIT_BIT_RADIO, IDC_UNIT_BYTE_RADIO, IDC_UNIT_COMBO,
        IDC_UPDATE_SORUCE_STATIC, IDC_USE_CPU_TIME_RADIO, IDC_USE_PDH_RADIO, IDCANCEL,
        IDD_GENERAL_SETTINGS_DIALOG, IDD_MAIN_WND_SETTINGS_DIALOG, IDD_OPTIONS_DIALOG,
        IDD_TASKBAR_SETTINGS_DIALOG, IDOK,
    };
    use crate::skin::SkinFile;
    use crate::ui::dialogs::helpers::{
        COL_C0, COL_L1, COL_L2, COL_L3, COL_L4, COL_R1, COL_R2, COL_R3, combo_get_sel,
        combo_reset_and_fill, get_check, get_dlg_i32, get_dlg_text, handle_mousewheel_scroll,
        handle_vscroll, init_rc_dialog, invalidate_dlg_item, make_static_clickable,
        replace_color_brush, reposition_text_based_controls, set_check, set_dlg_text,
        setup_vertical_scroll,
    };
    use crate::ui::dialogs::sub_dialogs::{
        show_display_text_dialog, show_main_color_dialog, show_select_connections_dialog,
    };
    use crate::ui::dialogs::taskbar_settings;
    use crate::win32::{
        current_module, get_window_dpi, open_url_or_file, pick_color_dialog, pick_font_dialog,
        to_wide,
    };

    pub struct OptionsDraft {
        pub cfg: AppConfig,
        pub initial_tab: usize,
        pub skin: SkinFile,
        pub plugin_items: Vec<(String, String)>,
        pub adapter_names: Vec<String>,
        pub applied: bool,
        pub pages: [HWND; 3],
    }

    thread_local! {
        static DRAFT: RefCell<Option<OptionsDraft>> = const { RefCell::new(None) };
        static MAIN_TAB_BRUSH: RefCell<HBRUSH> = RefCell::new(HBRUSH::default());
        static GEN_SCROLL_Y: RefCell<i32> = const { RefCell::new(0) };
    }

    pub fn with_draft<R>(f: impl FnOnce(&OptionsDraft) -> R) -> Option<R> {
        DRAFT.with(|cell| cell.borrow().as_ref().map(f))
    }

    pub fn with_draft_mut<R>(f: impl FnOnce(&mut OptionsDraft) -> R) -> Option<R> {
        DRAFT.with(|cell| cell.borrow_mut().as_mut().map(f))
    }

    /// Show upstream `COptionsDlg` (`IDD_OPTIONS_DIALOG`) at `initial_tab` (0=Main, 1=Taskbar, 2=General).
    pub fn show_options_dialog(
        owner: HWND,
        cfg: &mut AppConfig,
        skin: &SkinFile,
        plugin_items: &[(String, String)],
        adapter_names: &[String],
        initial_tab: usize,
    ) -> bool {
        DRAFT.with(|cell| {
            *cell.borrow_mut() = Some(OptionsDraft {
                cfg: cfg.clone(),
                initial_tab: initial_tab.min(2),
                skin: skin.clone(),
                plugin_items: plugin_items.to_vec(),
                adapter_names: adapter_names.to_vec(),
                applied: false,
                pages: [HWND::default(); 3],
            });
        });

        // SAFETY: Opening compiled RC modal dialog `IDD_OPTIONS_DIALOG`.
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_OPTIONS_DIALOG) as *const u16),
                owner,
                Some(options_dlg_proc),
                LPARAM(0),
            )
        };

        let result = DRAFT.with(|cell| cell.borrow_mut().take());
        if let Some(draft) = result
            && (ret == IDOK as isize || draft.applied)
        {
            *cfg = draft.cfg;
            cfg.sanitize();
            true
        } else {
            false
        }
    }

    unsafe extern "system" fn options_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                if let Ok(tab) = unsafe { GetDlgItem(hwnd, i32::from(IDC_TAB1)) } {
                    let titles = [
                        load_text("IDS_MAIN_WINDOW_SETTINGS"),
                        load_text("IDS_TASKBAR_WINDOW_SETTINGS"),
                        load_text("IDS_GENERAL_SETTINGS"),
                    ];
                    for (i, t) in titles.iter().enumerate() {
                        let mut w = to_wide(t);
                        let item = TCITEMW {
                            mask: TCIF_TEXT,
                            pszText: PWSTR(w.as_mut_ptr()),
                            ..Default::default()
                        };
                        // SAFETY: Inserting tab item into SysTabControl32.
                        let _ = unsafe {
                            SendMessageW(
                                tab,
                                TCM_INSERTITEMW,
                                WPARAM(i),
                                LPARAM((&item as *const TCITEMW) as isize),
                            )
                        };
                    }

                    // Create the 3 child RC dialogs inside `IDC_TAB1`
                    let hinst = current_module();
                    let p0 = unsafe {
                        CreateDialogParamW(
                            hinst,
                            PCWSTR(usize::from(IDD_MAIN_WND_SETTINGS_DIALOG) as *const u16),
                            hwnd,
                            Some(main_tab_proc),
                            LPARAM(0),
                        )
                    }
                    .unwrap_or_default();
                    let p1 = unsafe {
                        CreateDialogParamW(
                            hinst,
                            PCWSTR(usize::from(IDD_TASKBAR_SETTINGS_DIALOG) as *const u16),
                            hwnd,
                            Some(taskbar_settings::taskbar_tab_proc),
                            LPARAM(0),
                        )
                    }
                    .unwrap_or_default();
                    let p2 = unsafe {
                        CreateDialogParamW(
                            hinst,
                            PCWSTR(usize::from(IDD_GENERAL_SETTINGS_DIALOG) as *const u16),
                            hwnd,
                            Some(general_tab_proc),
                            LPARAM(0),
                        )
                    }
                    .unwrap_or_default();

                    // Enable vertical scrollbar on tall tabs (Taskbar & General)
                    for p in [p1, p2] {
                        if !p.0.is_null() {
                            // SAFETY: Adding WS_VSCROLL to child tab dialog.
                            unsafe {
                                let st = GetWindowLongW(p, GWL_STYLE) as u32;
                                SetWindowLongW(p, GWL_STYLE, (st | WS_VSCROLL.0) as i32);
                            }
                        }
                    }

                    // Compute interior tab display area in parent coordinates
                    unsafe {
                        let mut cr = RECT::default();
                        let _ = GetClientRect(tab, &mut cr);
                        let _ = SendMessageW(
                            tab,
                            TCM_ADJUSTRECT,
                            WPARAM(0),
                            LPARAM((&mut cr as *mut RECT) as isize),
                        );
                        let mut pt = windows::Win32::Foundation::POINT {
                            x: cr.left,
                            y: cr.top,
                        };
                        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(tab, &mut pt);
                        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
                        let rel = RECT {
                            left: pt.x,
                            top: pt.y,
                            right: pt.x + (cr.right - cr.left),
                            bottom: pt.y + (cr.bottom - cr.top),
                        };
                        for p in [p0, p1, p2] {
                            if !p.0.is_null() {
                                let _ = MoveWindow(
                                    p,
                                    rel.left,
                                    rel.top,
                                    (rel.right - rel.left).max(100),
                                    (rel.bottom - rel.top).max(100),
                                    false,
                                );
                            }
                        }
                    }

                    let init_tab = with_draft_mut(|d| {
                        d.pages = [p0, p1, p2];
                        d.initial_tab
                    })
                    .unwrap_or(0);

                    unsafe {
                        let _ = SendMessageW(tab, TCM_SETCURSEL, WPARAM(init_tab), LPARAM(0));
                    }
                    switch_visible_page(init_tab);
                }
                1
            }
            WM_NOTIFY => {
                let nm = unsafe { &*(lparam.0 as *const NMHDR) };
                if nm.idFrom == usize::from(IDC_TAB1) && nm.code == TCN_SELCHANGE {
                    let sel =
                        unsafe { SendMessageW(nm.hwndFrom, TCM_GETCURSEL, WPARAM(0), LPARAM(0)) }
                            .0
                            .max(0) as usize;
                    switch_visible_page(sel);
                    return 1;
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                match id {
                    IDC_APPLY_BUTTON => {
                        collect_all_tabs();
                        with_draft_mut(|d| d.applied = true);
                        1
                    }
                    IDOK => {
                        collect_all_tabs();
                        with_draft_mut(|d| d.applied = true);
                        let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
                        1
                    }
                    IDCANCEL => {
                        let _ = unsafe { EndDialog(hwnd, IDCANCEL as isize) };
                        1
                    }
                    _ => 0,
                }
            }
            _ => 0,
        }
    }

    fn switch_visible_page(active: usize) {
        with_draft(|d| {
            for (i, &p) in d.pages.iter().enumerate() {
                if !p.0.is_null() {
                    // SAFETY: Showing active child tab page and hiding others.
                    let _ = unsafe { ShowWindow(p, if i == active { SW_SHOW } else { SW_HIDE }) };
                }
            }
        });
    }

    fn collect_all_tabs() {
        with_draft_mut(|d| {
            let pages = d.pages;
            if !pages[0].0.is_null() {
                save_main_tab(pages[0], &mut d.cfg);
            }
            if !pages[1].0.is_null() {
                taskbar_settings::save_controls(pages[1], &mut d.cfg);
            }
            if !pages[2].0.is_null() {
                save_general_tab(pages[2], &mut d.cfg);
            }
        });
    }

    // --- Tab 0: IDD_MAIN_WND_SETTINGS_DIALOG ---
    fn load_main_tab(hwnd: HWND, cfg: &AppConfig) {
        let fl = &cfg.floating;
        let p = &fl.public;
        set_dlg_text(hwnd, IDC_FONT_NAME_EDIT, &p.font.name);
        set_dlg_text(hwnd, IDC_FONT_SIZE_EDIT, &p.font.size.to_string());
        set_check(
            hwnd,
            IDC_SPECIFY_EACH_ITEM_COLOR_CHECK,
            p.specify_each_item_color,
        );
        set_check(hwnd, IDC_SWITCH_UP_DOWN_CHECK, fl.swap_up_down);
        set_check(hwnd, IDC_SPEED_SHORT_MODE_CHECK2, p.speed_short_mode);
        set_check(
            hwnd,
            IDC_SEPARATE_VALUE_UNIT_CHECK,
            p.separate_value_unit_with_space,
        );
        set_check(hwnd, IDC_SHOW_TOOL_TIP_CHK, p.show_tool_tip);

        let m0 = load_text("IDS_USAGE_PERCENTAGE");
        let m1 = load_text("IDS_MEMORY_USED");
        let m2 = load_text("IDS_MEMORY_AVAILABLE");
        let mem_idx = match p.memory_display {
            MemoryDisplayMode::Percentage => 0,
            MemoryDisplayMode::Used => 1,
            MemoryDisplayMode::Available => 2,
        };
        combo_reset_and_fill(
            hwnd,
            IDC_MEMORY_DISPLAY_COMBO,
            &[m0.as_str(), m1.as_str(), m2.as_str()],
            mem_idx,
        );

        set_check(hwnd, IDC_UNIT_BYTE_RADIO, p.unit_byte);
        set_check(hwnd, IDC_UNIT_BIT_RADIO, !p.unit_byte);
        let u0 = load_text("IDS_AUTO");
        let u1 = format!("{} KB/s", load_text("IDS_FIXED_AS"));
        let u2 = format!("{} MB/s", load_text("IDS_FIXED_AS"));
        let u_idx = match p.speed_unit {
            SpeedUnitSelect::Auto => 0,
            SpeedUnitSelect::FixedKb => 1,
            SpeedUnitSelect::FixedMb => 2,
        };
        combo_reset_and_fill(
            hwnd,
            IDC_UNIT_COMBO,
            &[u0.as_str(), u1.as_str(), u2.as_str()],
            u_idx,
        );
        set_check(hwnd, IDC_HIDE_UNIT_CHECK, p.hide_unit);
        set_check(hwnd, IDC_HIDE_PERCENTAGE_CHECK, p.hide_percent);

        set_check(hwnd, IDC_ALWAYS_ON_TOP_CHECK, fl.always_on_top);
        set_check(hwnd, IDC_MOUSE_PENETRATE_CHECK, fl.mouse_penetrate);
        set_check(hwnd, IDC_LOCK_WINDOW_POS_CHECK, fl.lock_position);
        set_check(hwnd, IDC_ALOW_OUT_OF_BORDER_CHECK, fl.allow_out_of_border);
        set_check(hwnd, IDC_FULLSCREEN_HIDE_CHECK, fl.hide_on_fullscreen);

        let d0 = load_text("IDS_OPEN_CONNECTION_DETIAL");
        let d1 = load_text("IDS_OPEN_HISTORICAL_TRAFFIC");
        let d2 = load_text("IDS_SHOW_HIDE_MORE_INFO");
        let d3 = load_text("IDS_OPEN_OPTION_SETTINGS");
        let d4 = load_text("IDS_OPEN_TASK_MANAGER");
        let d5 = "打开指定应用程序".to_owned();
        let d6 = load_text("IDS_CHANGE_SKIN");
        let d7 = load_text("IDS_NONE");
        combo_reset_and_fill(
            hwnd,
            IDC_DOUBLE_CLICK_COMBO,
            &[
                d0.as_str(),
                d1.as_str(),
                d2.as_str(),
                d3.as_str(),
                d4.as_str(),
                d5.as_str(),
                d6.as_str(),
                d7.as_str(),
            ],
            p.double_click_action.to_combo_index(),
        );
        set_dlg_text(hwnd, IDC_EXE_PATH_EDIT, &p.double_click_exe);

        MAIN_TAB_BRUSH.with(|b| {
            let _ = replace_color_brush(&mut b.borrow_mut(), fl.primary_text_color());
        });
        invalidate_dlg_item(hwnd, IDC_TEXT_COLOR_STATIC);
    }

    fn save_main_tab(hwnd: HWND, cfg: &mut AppConfig) {
        let fl = &mut cfg.floating;
        let name = get_dlg_text(hwnd, IDC_FONT_NAME_EDIT);
        if !name.trim().is_empty() {
            fl.public.font.name = name.trim().to_owned();
        }
        fl.public.font.size = get_dlg_i32(hwnd, IDC_FONT_SIZE_EDIT, 10).clamp(5, 72);
        fl.public.specify_each_item_color = get_check(hwnd, IDC_SPECIFY_EACH_ITEM_COLOR_CHECK);
        fl.swap_up_down = get_check(hwnd, IDC_SWITCH_UP_DOWN_CHECK);
        fl.public.speed_short_mode = get_check(hwnd, IDC_SPEED_SHORT_MODE_CHECK2);
        fl.public.separate_value_unit_with_space = get_check(hwnd, IDC_SEPARATE_VALUE_UNIT_CHECK);
        fl.public.show_tool_tip = get_check(hwnd, IDC_SHOW_TOOL_TIP_CHK);
        fl.public.memory_display = match combo_get_sel(hwnd, IDC_MEMORY_DISPLAY_COMBO) {
            1 => MemoryDisplayMode::Used,
            2 => MemoryDisplayMode::Available,
            _ => MemoryDisplayMode::Percentage,
        };
        fl.public.unit_byte = get_check(hwnd, IDC_UNIT_BYTE_RADIO);
        fl.public.speed_unit = match combo_get_sel(hwnd, IDC_UNIT_COMBO) {
            1 => SpeedUnitSelect::FixedKb,
            2 => SpeedUnitSelect::FixedMb,
            _ => SpeedUnitSelect::Auto,
        };
        fl.public.hide_unit = get_check(hwnd, IDC_HIDE_UNIT_CHECK);
        fl.public.hide_percent = get_check(hwnd, IDC_HIDE_PERCENTAGE_CHECK);
        fl.always_on_top = get_check(hwnd, IDC_ALWAYS_ON_TOP_CHECK);
        fl.mouse_penetrate = get_check(hwnd, IDC_MOUSE_PENETRATE_CHECK);
        fl.lock_position = get_check(hwnd, IDC_LOCK_WINDOW_POS_CHECK);
        fl.allow_out_of_border = get_check(hwnd, IDC_ALOW_OUT_OF_BORDER_CHECK);
        fl.hide_on_fullscreen = get_check(hwnd, IDC_FULLSCREEN_HIDE_CHECK);
        fl.public.double_click_action =
            DoubleClickAction::from_combo_index(combo_get_sel(hwnd, IDC_DOUBLE_CLICK_COMBO));
        fl.public.double_click_exe = get_dlg_text(hwnd, IDC_EXE_PATH_EDIT);
    }

    unsafe extern "system" fn main_tab_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                translate_dialog(hwnd);
                reposition_main_controls(hwnd);
                make_static_clickable(hwnd, IDC_TEXT_COLOR_STATIC);
                with_draft(|d| load_main_tab(hwnd, &d.cfg));
                1
            }
            WM_CTLCOLORSTATIC => {
                let ctrl = HWND(lparam.0 as *mut _);
                if unsafe { GetDlgItem(hwnd, i32::from(IDC_TEXT_COLOR_STATIC)) }.ok() == Some(ctrl)
                {
                    return MAIN_TAB_BRUSH.with(|b| b.borrow().0 as isize);
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                match id {
                    IDC_SET_FONT_BUTTON => {
                        let dpi = get_window_dpi(hwnd) as u32;
                        with_draft_mut(|d| {
                            if let Some(f) =
                                pick_font_dialog(hwnd, &d.cfg.floating.public.font, dpi)
                            {
                                d.cfg.floating.public.font = f;
                                set_dlg_text(
                                    hwnd,
                                    IDC_FONT_NAME_EDIT,
                                    &d.cfg.floating.public.font.name,
                                );
                                set_dlg_text(
                                    hwnd,
                                    IDC_FONT_SIZE_EDIT,
                                    &d.cfg.floating.public.font.size.to_string(),
                                );
                            }
                        });
                        1
                    }
                    IDC_TEXT_COLOR_STATIC => {
                        with_draft_mut(|d| {
                            if get_check(hwnd, IDC_SPECIFY_EACH_ITEM_COLOR_CHECK) {
                                show_main_color_dialog(hwnd, &mut d.cfg.floating.text_colors);
                            } else if let Some(picked) =
                                pick_color_dialog(hwnd, d.cfg.floating.primary_text_color())
                            {
                                for c in d.cfg.floating.text_colors.values_mut() {
                                    *c = picked;
                                }
                            }
                            let c = d.cfg.floating.primary_text_color();
                            MAIN_TAB_BRUSH.with(|b| {
                                let _ = replace_color_brush(&mut b.borrow_mut(), c);
                            });
                            invalidate_dlg_item(hwnd, IDC_TEXT_COLOR_STATIC);
                        });
                        1
                    }
                    IDC_DISPLAY_TEXT_SETTING_BUTTON => {
                        with_draft_mut(|d| {
                            let _ = show_display_text_dialog(
                                hwnd,
                                true,
                                &mut d.cfg.floating.public.disp_str,
                            );
                        });
                        1
                    }
                    IDC_RESOTRE_SKIN_DEFAULT_BUTTON => {
                        with_draft_mut(|d| {
                            let skin = d.skin.clone();
                            skin.apply_defaults_to_floating(&mut d.cfg.floating);
                            load_main_tab(hwnd, &d.cfg);
                        });
                        1
                    }
                    _ => 0,
                }
            }
            WM_DESTROY => {
                MAIN_TAB_BRUSH.with(|b| {
                    let mut slot = b.borrow_mut();
                    if !slot.0.is_null() {
                        let _ = unsafe { DeleteObject(*slot) };
                        *slot = HBRUSH::default();
                    }
                });
                0
            }
            _ => 0,
        }
    }

    // --- Tab 2: IDD_GENERAL_SETTINGS_DIALOG ---
    const GEN_CONTENT_HEIGHT_96DPI: i32 = 720;

    fn load_general_tab(hwnd: HWND, cfg: &AppConfig) {
        let g = &cfg.general;
        set_check(hwnd, IDC_CHECK_UPDATE_CHECK, g.check_update_when_start);
        set_check(hwnd, IDC_GITHUB_RADIO, g.update_source == 0);
        set_check(hwnd, IDC_GITEE_RADIO, g.update_source != 0);
        set_check(hwnd, IDC_AUTO_RUN_CHECK, g.auto_start);
        set_check(
            hwnd,
            IDC_AUTO_RUN_METHOD_REGESTRY_RADIO,
            !g.auto_run_by_task_scheduler,
        );
        set_check(
            hwnd,
            IDC_AUTO_RUN_METHOD_TASK_SCHEDULE_RADIO,
            g.auto_run_by_task_scheduler,
        );

        let langs = available_languages();
        let mut lang_labels = vec![load_text("IDS_FOLLOWING_SYSTEM")];
        let mut lang_sel = 0usize;
        for (i, l) in langs.iter().enumerate() {
            lang_labels.push(l.display_name.clone());
            if !g.language_bcp47.is_empty() && l.bcp_47.eq_ignore_ascii_case(&g.language_bcp47) {
                lang_sel = i + 1;
            }
        }
        let lang_refs: Vec<&str> = lang_labels.iter().map(String::as_str).collect();
        combo_reset_and_fill(hwnd, IDC_LANGUAGE_COMBO, &lang_refs, lang_sel);

        set_check(hwnd, IDC_SAVE_TO_APPDATA_RADIO, !g.portable_mode);
        set_check(hwnd, IDC_SAVE_TO_PROGRAM_DIR_RADIO, g.portable_mode);
        set_check(hwnd, IDC_SHOW_NOTIFY_ICON_CHECK, g.show_notify_icon);

        let n = &g.notifications;
        set_check(hwnd, IDC_TODAY_TRAFFIC_TIP_CHECK, n.traffic_tip_enable);
        set_dlg_text(
            hwnd,
            IDC_TODAY_TRAFFIC_TIP_EDIT,
            &n.traffic_tip_value.to_string(),
        );
        combo_reset_and_fill(
            hwnd,
            IDC_TODAY_TRAFFIC_TIP_COMBO,
            &["MB", "GB"],
            usize::from(n.traffic_tip_unit.min(1)),
        );
        set_check(hwnd, IDC_MEMORY_USAGE_TIP_CHECK, n.memory_tip_enable);
        set_dlg_text(
            hwnd,
            IDC_MEMORY_USAGE_TIP_EDIT,
            &n.memory_tip_percent.to_string(),
        );
        set_check(hwnd, IDC_CPU_TEMP_TIP_CHECK, n.cpu_temp_tip_enable);
        set_dlg_text(
            hwnd,
            IDC_CPU_TEMP_TIP_EDIT,
            &n.cpu_temp_tip_celsius.to_string(),
        );
        set_check(hwnd, IDC_GPU_TEMP_TIP_CHECK, n.gpu_temp_tip_enable);
        set_dlg_text(
            hwnd,
            IDC_GPU_TEMP_TIP_EDIT,
            &n.gpu_temp_tip_celsius.to_string(),
        );
        set_check(hwnd, IDC_HDD_TEMP_TIP_CHECK, n.hdd_temp_tip_enable);
        set_dlg_text(hwnd, IDC_HDD_TIP_EDIT, &n.hdd_temp_tip_celsius.to_string());
        set_check(hwnd, IDC_MBD_TEMP_TIP_CHECK, n.mainboard_temp_tip_enable);
        set_dlg_text(
            hwnd,
            IDC_MBD_TEMP_TIP_EDIT,
            &n.mainboard_temp_tip_celsius.to_string(),
        );

        set_check(hwnd, IDC_CPU_CHECK, g.is_hardware_enabled(HI_CPU));
        set_check(hwnd, IDC_GPU_CHECK, g.is_hardware_enabled(HI_GPU));
        set_check(hwnd, IDC_HDD_CHECK, g.is_hardware_enabled(HI_HDD));
        set_check(hwnd, IDC_MBD_CHECK, g.is_hardware_enabled(HI_MBD));

        set_check(hwnd, IDC_SHOW_ALL_CONNECTION_CHECK, g.show_all_interface);
        set_check(hwnd, IDC_USE_CPU_TIME_RADIO, !g.cpu_usage_by_pdh);
        set_check(hwnd, IDC_USE_PDH_RADIO, g.cpu_usage_by_pdh);
        set_dlg_text(
            hwnd,
            IDC_MONITOR_SPAN_EDIT,
            &g.refresh_interval_ms.to_string(),
        );
    }

    fn save_general_tab(hwnd: HWND, cfg: &mut AppConfig) {
        let g = &mut cfg.general;
        g.check_update_when_start = get_check(hwnd, IDC_CHECK_UPDATE_CHECK);
        g.update_source = u8::from(get_check(hwnd, IDC_GITEE_RADIO));
        g.auto_start = get_check(hwnd, IDC_AUTO_RUN_CHECK);
        g.auto_run_by_task_scheduler = get_check(hwnd, IDC_AUTO_RUN_METHOD_TASK_SCHEDULE_RADIO);

        let lang_sel = combo_get_sel(hwnd, IDC_LANGUAGE_COMBO);
        let langs = available_languages();
        g.language_bcp47 = if lang_sel == 0 {
            String::new()
        } else {
            langs
                .get(lang_sel - 1)
                .map(|l| l.bcp_47.clone())
                .unwrap_or_default()
        };

        g.portable_mode = get_check(hwnd, IDC_SAVE_TO_PROGRAM_DIR_RADIO);
        g.show_notify_icon = get_check(hwnd, IDC_SHOW_NOTIFY_ICON_CHECK);

        g.notifications.traffic_tip_enable = get_check(hwnd, IDC_TODAY_TRAFFIC_TIP_CHECK);
        g.notifications.traffic_tip_value =
            get_dlg_i32(hwnd, IDC_TODAY_TRAFFIC_TIP_EDIT, 200).max(1) as u64;
        g.notifications.traffic_tip_unit =
            combo_get_sel(hwnd, IDC_TODAY_TRAFFIC_TIP_COMBO).min(1) as u8;
        g.notifications.memory_tip_enable = get_check(hwnd, IDC_MEMORY_USAGE_TIP_CHECK);
        g.notifications.memory_tip_percent =
            get_dlg_i32(hwnd, IDC_MEMORY_USAGE_TIP_EDIT, 80).clamp(1, 100) as u8;
        g.notifications.cpu_temp_tip_enable = get_check(hwnd, IDC_CPU_TEMP_TIP_CHECK);
        g.notifications.cpu_temp_tip_celsius =
            get_dlg_i32(hwnd, IDC_CPU_TEMP_TIP_EDIT, 80).clamp(30, 120) as u8;
        g.notifications.gpu_temp_tip_enable = get_check(hwnd, IDC_GPU_TEMP_TIP_CHECK);
        g.notifications.gpu_temp_tip_celsius =
            get_dlg_i32(hwnd, IDC_GPU_TEMP_TIP_EDIT, 80).clamp(30, 120) as u8;
        g.notifications.hdd_temp_tip_enable = get_check(hwnd, IDC_HDD_TEMP_TIP_CHECK);
        g.notifications.hdd_temp_tip_celsius =
            get_dlg_i32(hwnd, IDC_HDD_TIP_EDIT, 80).clamp(30, 120) as u8;
        g.notifications.mainboard_temp_tip_enable = get_check(hwnd, IDC_MBD_TEMP_TIP_CHECK);
        g.notifications.mainboard_temp_tip_celsius =
            get_dlg_i32(hwnd, IDC_MBD_TEMP_TIP_EDIT, 80).clamp(30, 120) as u8;

        g.set_hardware_enabled(HI_CPU, get_check(hwnd, IDC_CPU_CHECK));
        g.set_hardware_enabled(HI_GPU, get_check(hwnd, IDC_GPU_CHECK));
        g.set_hardware_enabled(HI_HDD, get_check(hwnd, IDC_HDD_CHECK));
        g.set_hardware_enabled(HI_MBD, get_check(hwnd, IDC_MBD_CHECK));

        g.show_all_interface = get_check(hwnd, IDC_SHOW_ALL_CONNECTION_CHECK);
        g.cpu_usage_by_pdh = get_check(hwnd, IDC_USE_PDH_RADIO);
        g.refresh_interval_ms =
            get_dlg_i32(hwnd, IDC_MONITOR_SPAN_EDIT, 1000).clamp(200, 30_000) as u32;
    }

    unsafe extern "system" fn general_tab_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        let content_h = (GEN_CONTENT_HEIGHT_96DPI * get_window_dpi(hwnd)) / 96;
        match msg {
            WM_INITDIALOG => {
                translate_dialog(hwnd);
                reposition_general_controls(hwnd);
                GEN_SCROLL_Y.with(|y| *y.borrow_mut() = 0);
                setup_vertical_scroll(hwnd, content_h);
                with_draft(|d| load_general_tab(hwnd, &d.cfg));
                1
            }
            WM_VSCROLL => {
                GEN_SCROLL_Y.with(|y| handle_vscroll(hwnd, wparam, &mut y.borrow_mut(), content_h));
                1
            }
            WM_MOUSEWHEEL => {
                GEN_SCROLL_Y.with(|y| {
                    handle_mousewheel_scroll(hwnd, wparam, &mut y.borrow_mut(), content_h)
                });
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                match id {
                    IDC_OPEN_CONFIG_PATH_BUTTON => {
                        let dir = AppConfig::data_dir().to_string_lossy().into_owned();
                        open_url_or_file(&dir);
                        1
                    }
                    IDC_RESTORE_DEFAULT_TIME_SPAN_BUTTON => {
                        set_dlg_text(hwnd, IDC_MONITOR_SPAN_EDIT, "1000");
                        1
                    }
                    IDC_SELECT_CONNECTIONS_BUTTON => {
                        with_draft_mut(|d| {
                            let all = d.adapter_names.clone();
                            let _ = show_select_connections_dialog(
                                hwnd,
                                &all,
                                &mut d.cfg.general.connections_hide,
                            );
                        });
                        1
                    }
                    _ => 0,
                }
            }
            _ => 0,
        }
    }

    /// Direct port of `CMainWndSettingsDlg::InitializeControls` (`MainWndSettingsDlg.cpp:36-70`).
    fn reposition_main_controls(hwnd: HWND) {
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_FONT_STATIC, 0),
                (COL_C0, IDC_FONT_NAME_EDIT, 0),
                (COL_R1, IDC_FONT_SIZE_STATIC, 0),
                (COL_R2, IDC_FONT_SIZE_EDIT, 0),
                (COL_R3, IDC_SET_FONT_BUTTON, 16),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L2, IDC_TXT_COLOR_LABEL_STATIC, 0),
                (COL_L1, IDC_TEXT_COLOR_STATIC, 0),
                (COL_C0, IDC_SPECIFY_EACH_ITEM_COLOR_CHECK, 16),
                (COL_R1, IDC_RESOTRE_SKIN_DEFAULT_BUTTON, 16),
            ],
        );
        reposition_text_based_controls(hwnd, &[(COL_L4, IDC_DISPLAY_TEXT_SETTING_BUTTON, 16)]);
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L1, IDC_MEMORY_DISPLAY_MODE_STATIC, 0),
                (COL_C0, IDC_MEMORY_DISPLAY_COMBO, 0),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L1, IDC_DOUBLE_CLICK_ACTION_STATIC, 0),
                (COL_C0, IDC_DOUBLE_CLICK_COMBO, 0),
                (COL_L1, IDC_EXE_PATH_STATIC, 0),
                (COL_C0, IDC_EXE_PATH_EDIT, 0),
                (COL_R1, IDC_BROWSE_BUTTON, 0),
            ],
        );
    }

    /// Direct port of `CGeneralSettingsDlg::InitializeControls` (`GeneralSettingsDlg.cpp:69-134`).
    fn reposition_general_controls(hwnd: HWND) {
        reposition_text_based_controls(hwnd, &[(COL_L4, IDC_CHECK_NOW_BUTTON, 16)]);
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_UPDATE_SORUCE_STATIC, 0),
                (COL_L3, IDC_GITHUB_RADIO, 0),
                (COL_L2, IDC_GITEE_RADIO, 0),
            ],
        );
        reposition_text_based_controls(hwnd, &[(COL_L4, IDC_RESET_AUTO_RUN_BUTTON, 16)]);
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_LANGUAGE_STATIC, 0),
                (COL_L3, IDC_LANGUAGE_COMBO, 0),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_TODAY_TRAFFIC_TIP_CHECK, 24),
                (COL_L3, IDC_TODAY_TRAFFIC_TIP_EDIT, 0),
                (COL_L2, IDC_TODAY_TRAFFIC_TIP_COMBO, 0),
                (COL_L1, IDC_TODAY_TRAFFIC_BACK_STATIC, 0),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_MEMORY_USAGE_TIP_CHECK, 24),
                (COL_L3, IDC_MEMORY_USAGE_TIP_EDIT, 0),
                (COL_L2, IDC_MEMORY_USAGE_BACK_STATIC, 0),
                (COL_L4, IDC_CPU_TEMP_TIP_CHECK, 24),
                (COL_L3, IDC_CPU_TEMP_TIP_EDIT, 0),
                (COL_L2, IDC_CPU_TEMP_STATIC, 0),
                (COL_L4, IDC_GPU_TEMP_TIP_CHECK, 24),
                (COL_L3, IDC_GPU_TEMP_TIP_EDIT, 0),
                (COL_L2, IDC_GPU_TEMP_STATIC, 0),
                (COL_L4, IDC_HDD_TEMP_TIP_CHECK, 24),
                (COL_L3, IDC_HDD_TIP_EDIT, 0),
                (COL_L2, IDC_HDD_STATIC, 0),
                (COL_L4, IDC_MBD_TEMP_TIP_CHECK, 24),
                (COL_L3, IDC_MBD_TEMP_TIP_EDIT, 0),
                (COL_L2, IDC_MBD_TEMP_STATIC, 0),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L1, IDC_SELECT_HDD_STATIC, 0),
                (COL_C0, IDC_SELECT_HARD_DISK_COMBO, 0),
                (COL_L1, IDC_SELECT_CPU_STATIC, 0),
                (COL_C0, IDC_SELECT_CPU_COMBO, 0),
            ],
        );
        reposition_text_based_controls(hwnd, &[(COL_L4, IDC_SELECT_CONNECTIONS_BUTTON, 32)]);
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_MONITOR_INTERVAL_STATIC, 0),
                (COL_L3, IDC_MONITOR_SPAN_EDIT, 0),
                (COL_L2, IDC_MILLISECONDS_STATIC, 0),
                (COL_L1, IDC_RESTORE_DEFAULT_TIME_SPAN_BUTTON, 16),
            ],
        );
        reposition_text_based_controls(hwnd, &[(COL_L4, IDC_PLUGIN_MANAGE_BUTTON, 32)]);
    }
}

#[cfg(windows)]
pub use win::{show_options_dialog, with_draft, with_draft_mut};
