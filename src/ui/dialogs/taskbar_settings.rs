//! Direct binding for upstream `IDD_TASKBAR_SETTINGS_DIALOG` (`TaskBarSettingsDlg.cpp`).

#[cfg(windows)]
mod win {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{DeleteObject, HBRUSH};
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, GetDlgItem, GetWindowRect, MF_STRING,
        TPM_LEFTALIGN, TPM_RETURNCMD, TrackPopupMenu, WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY,
        WM_INITDIALOG, WM_MOUSEWHEEL, WM_VSCROLL,
    };
    use windows::core::PCWSTR;

    use crate::config::{AppConfig, DoubleClickAction, MemoryDisplayMode, SpeedUnitSelect};
    use crate::i18n::{load_text, translate_dialog};
    use crate::resource::{
        IDC_AUTO_ADAPT_LIGHT_THEME_CHECK, IDC_AUTO_ADAPT_SETTINGS_BUTTON,
        IDC_AUTO_SET_BACK_COLOR_CHECK, IDC_BACK_COLOR_STATIC, IDC_BACKGROUND_TRANSPARENT_CHECK,
        IDC_BROWSE_BUTTON, IDC_CHARACTOR_STATIC, IDC_CM_GRAPH_BAR_RADIO, IDC_CM_GRAPH_PLOT_RADIO,
        IDC_DEFAULT_STYLE_BUTTON, IDC_DIGIT_NUMBER_COMBO, IDC_DISPLAY_TEXT_SETTING_BUTTON,
        IDC_DISPLAY_TO_SHOW_TASKBAR_WND_COMBO, IDC_DISPLAY_TO_SHOW_TASKBAR_WND_STATIC,
        IDC_DOUBLE_CLICK_ACTION_STATIC, IDC_DOUBLE_CLICK_COMBO, IDC_EXE_PATH_EDIT,
        IDC_EXE_PATH_STATIC, IDC_FONT_NAME_EDIT1, IDC_FONT_SIZE_EDIT1, IDC_FONT_SIZE_STATIC,
        IDC_FONT_STATIC, IDC_GDI_RADIO, IDC_GRAPH_DISPLAY_MODE_STATIC, IDC_HIDE_PERCENTAGE_CHECK,
        IDC_HIDE_UNIT_CHECK, IDC_HORIZONTAL_ARRANGE_CHECK, IDC_ITEM_SPACE_EDIT,
        IDC_ITEM_SPACING_STATIC, IDC_MEMORY_DISPLAY_COMBO, IDC_NET_SPEED_FIGURE_MAX_VALUE_EDIT,
        IDC_NET_SPEED_FIGURE_MAX_VALUE_UNIT_COMBO, IDC_NET_SPEED_MAX_VALUE_STATIC,
        IDC_NET_SPEED_WIDTH_STATIC, IDC_PIXELS_STATIC, IDC_PIXELS_STATIC1,
        IDC_SEPARATE_VALUE_UNIT_CHECK, IDC_SET_FONT_BUTTON1, IDC_SET_ORDER_BUTTON,
        IDC_SHOW_DASHED_BOX, IDC_SHOW_NET_SPEED_FIGURE_CHECK, IDC_SHOW_STATUS_BAR_CHECK,
        IDC_SHOW_TOOL_TIP_CHK, IDC_SPECIFY_EACH_ITEM_COLOR_CHECK, IDC_SPEED_SHORT_MODE_CHECK,
        IDC_TASKBAR_WND_ON_LEFT_CHECK, IDC_TEXT_COLOR_STATIC1, IDC_TEXT_COLOR_STATIC2,
        IDC_TEXT_COLOR_STATIC3, IDC_TXT_COLOR_STATIC, IDC_UNIT_BIT_RADIO, IDC_UNIT_BYTE_RADIO,
        IDC_UNIT_COMBO, IDC_USAGE_GRAPH_COLOR_STATIC, IDC_USAGE_GRAPH_FOLLOW_SYSTEM_CHECK,
        IDC_VALUE_RIGHT_ALIGN_CHECK, IDC_VERTICAL_MARGIN_EDIT, IDC_VERTICAL_MARGIN_STATIC,
        IDC_WIN11_SETTINGS_BUTTON, TXT_MEMORY_DISPLAY_MODE,
    };
    use crate::ui::dialogs::helpers::{
        COL_C0, COL_L1, COL_L2, COL_L3, COL_L4, COL_R1, COL_R2, COL_R3, combo_get_sel,
        combo_reset_and_fill, get_check, get_dlg_i32, get_dlg_text, handle_mousewheel_scroll,
        handle_vscroll, invalidate_dlg_item, make_static_clickable, replace_color_brush,
        reposition_text_based_controls, set_check, set_dlg_text, setup_vertical_scroll,
    };
    use crate::ui::dialogs::options::{with_draft, with_draft_mut};
    use crate::ui::dialogs::sub_dialogs::{
        show_auto_adapt_settings_dialog, show_display_text_dialog, show_set_item_order_dialog,
        show_taskbar_color_dialog, show_win11_taskbar_dialog,
    };
    use crate::win32::{
        get_window_dpi, pick_color_dialog, pick_font_dialog, secondary_taskbar_handles, to_wide,
    };

    const CONTENT_HEIGHT_96DPI: i32 = 820;

    struct TabUiState {
        scroll_y: i32,
        text_brush: HBRUSH,
        back_brush: HBRUSH,
        graph_brush: HBRUSH,
    }

    thread_local! {
        static TAB_UI: RefCell<TabUiState> = RefCell::new(TabUiState {
            scroll_y: 0,
            text_brush: HBRUSH::default(),
            back_brush: HBRUSH::default(),
            graph_brush: HBRUSH::default(),
        });
    }

    pub fn load_controls(hwnd: HWND, cfg: &AppConfig) {
        let tb = &cfg.taskbar;
        let p = &tb.public;

        set_dlg_text(hwnd, IDC_FONT_NAME_EDIT1, &p.font.name);
        set_dlg_text(hwnd, IDC_FONT_SIZE_EDIT1, &p.font.size.to_string());
        set_check(
            hwnd,
            IDC_SPECIFY_EACH_ITEM_COLOR_CHECK,
            p.specify_each_item_color,
        );
        set_check(hwnd, IDC_BACKGROUND_TRANSPARENT_CHECK, tb.transparent_bg);
        set_check(
            hwnd,
            IDC_AUTO_SET_BACK_COLOR_CHECK,
            tb.auto_set_background_color,
        );
        set_check(
            hwnd,
            IDC_AUTO_ADAPT_LIGHT_THEME_CHECK,
            tb.auto_adapt_light_theme,
        );

        set_check(hwnd, IDC_SPEED_SHORT_MODE_CHECK, p.speed_short_mode);
        set_check(hwnd, IDC_VALUE_RIGHT_ALIGN_CHECK, tb.value_right_align);
        combo_reset_and_fill(
            hwnd,
            IDC_DIGIT_NUMBER_COMBO,
            &["3", "4", "5", "6", "7"],
            usize::from(tb.digits_number.clamp(3, 7) - 3),
        );
        set_check(hwnd, IDC_HORIZONTAL_ARRANGE_CHECK, tb.horizontal_arrange);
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
        set_dlg_text(hwnd, IDC_ITEM_SPACE_EDIT, &tb.item_space.to_string());
        set_dlg_text(
            hwnd,
            IDC_VERTICAL_MARGIN_EDIT,
            &tb.vertical_margin.to_string(),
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

        set_check(hwnd, IDC_TASKBAR_WND_ON_LEFT_CHECK, tb.tbar_wnd_on_left);
        let sec_count = secondary_taskbar_handles().len();
        let mut disp_names = vec!["主显示器".to_owned()];
        for i in 0..sec_count {
            disp_names.push(format!("副显示器 {}", i + 1));
        }
        let disp_refs: Vec<&str> = disp_names.iter().map(String::as_str).collect();
        let disp_sel = if tb.show_taskbar_wnd_in_secondary_display && sec_count > 0 {
            (tb.secondary_display_index + 1).min(disp_names.len() - 1)
        } else {
            0
        };
        combo_reset_and_fill(
            hwnd,
            IDC_DISPLAY_TO_SHOW_TASKBAR_WND_COMBO,
            &disp_refs,
            disp_sel,
        );

        let d0 = load_text("IDS_OPEN_CONNECTION_DETIAL");
        let d1 = load_text("IDS_OPEN_HISTORICAL_TRAFFIC");
        let d2 = load_text("IDS_SHOW_HIDE_CPU_MEMORY");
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

        set_check(hwnd, IDC_SHOW_STATUS_BAR_CHECK, tb.show_status_bar);
        set_check(hwnd, IDC_SHOW_DASHED_BOX, tb.show_graph_dashed_box);
        set_check(
            hwnd,
            IDC_SHOW_NET_SPEED_FIGURE_CHECK,
            tb.show_netspeed_figure,
        );
        set_dlg_text(
            hwnd,
            IDC_NET_SPEED_FIGURE_MAX_VALUE_EDIT,
            &tb.netspeed_figure_max_value.to_string(),
        );
        combo_reset_and_fill(
            hwnd,
            IDC_NET_SPEED_FIGURE_MAX_VALUE_UNIT_COMBO,
            &["KB", "MB"],
            usize::from(tb.netspeed_figure_max_value_unit.min(1)),
        );
        set_check(
            hwnd,
            IDC_USAGE_GRAPH_FOLLOW_SYSTEM_CHECK,
            tb.graph_color_following_system,
        );
        set_check(hwnd, IDC_CM_GRAPH_BAR_RADIO, !tb.cm_graph_type);
        set_check(hwnd, IDC_CM_GRAPH_PLOT_RADIO, tb.cm_graph_type);
        set_check(hwnd, IDC_GDI_RADIO, true);

        TAB_UI.with(|ui| {
            let mut u = ui.borrow_mut();
            let _ = replace_color_brush(&mut u.text_brush, tb.primary_colors().label);
            let _ = replace_color_brush(&mut u.back_brush, tb.back_color);
            let _ = replace_color_brush(&mut u.graph_brush, tb.status_bar_color);
        });
        invalidate_dlg_item(hwnd, IDC_TEXT_COLOR_STATIC1);
        invalidate_dlg_item(hwnd, IDC_TEXT_COLOR_STATIC2);
        invalidate_dlg_item(hwnd, IDC_TEXT_COLOR_STATIC3);
    }

    pub fn save_controls(hwnd: HWND, cfg: &mut AppConfig) {
        let tb = &mut cfg.taskbar;
        let name = get_dlg_text(hwnd, IDC_FONT_NAME_EDIT1);
        if !name.trim().is_empty() {
            tb.public.font.name = name.trim().to_owned();
        }
        tb.public.font.size = get_dlg_i32(hwnd, IDC_FONT_SIZE_EDIT1, 9).clamp(5, 72);
        tb.public.specify_each_item_color = get_check(hwnd, IDC_SPECIFY_EACH_ITEM_COLOR_CHECK);
        tb.transparent_bg = get_check(hwnd, IDC_BACKGROUND_TRANSPARENT_CHECK);
        tb.auto_set_background_color = get_check(hwnd, IDC_AUTO_SET_BACK_COLOR_CHECK);
        tb.auto_adapt_light_theme = get_check(hwnd, IDC_AUTO_ADAPT_LIGHT_THEME_CHECK);

        tb.public.speed_short_mode = get_check(hwnd, IDC_SPEED_SHORT_MODE_CHECK);
        tb.value_right_align = get_check(hwnd, IDC_VALUE_RIGHT_ALIGN_CHECK);
        tb.digits_number = (combo_get_sel(hwnd, IDC_DIGIT_NUMBER_COMBO) as u8 + 3).clamp(3, 7);
        tb.horizontal_arrange = get_check(hwnd, IDC_HORIZONTAL_ARRANGE_CHECK);
        tb.public.separate_value_unit_with_space = get_check(hwnd, IDC_SEPARATE_VALUE_UNIT_CHECK);
        tb.public.show_tool_tip = get_check(hwnd, IDC_SHOW_TOOL_TIP_CHK);
        tb.public.memory_display = match combo_get_sel(hwnd, IDC_MEMORY_DISPLAY_COMBO) {
            1 => MemoryDisplayMode::Used,
            2 => MemoryDisplayMode::Available,
            _ => MemoryDisplayMode::Percentage,
        };
        tb.item_space = get_dlg_i32(hwnd, IDC_ITEM_SPACE_EDIT, 4).clamp(0, 32);
        tb.vertical_margin = get_dlg_i32(hwnd, IDC_VERTICAL_MARGIN_EDIT, 0).clamp(-10, 10);

        tb.public.unit_byte = get_check(hwnd, IDC_UNIT_BYTE_RADIO);
        tb.public.speed_unit = match combo_get_sel(hwnd, IDC_UNIT_COMBO) {
            1 => SpeedUnitSelect::FixedKb,
            2 => SpeedUnitSelect::FixedMb,
            _ => SpeedUnitSelect::Auto,
        };
        tb.public.hide_unit = get_check(hwnd, IDC_HIDE_UNIT_CHECK);
        tb.public.hide_percent = get_check(hwnd, IDC_HIDE_PERCENTAGE_CHECK);

        tb.tbar_wnd_on_left = get_check(hwnd, IDC_TASKBAR_WND_ON_LEFT_CHECK);
        let disp_sel = combo_get_sel(hwnd, IDC_DISPLAY_TO_SHOW_TASKBAR_WND_COMBO);
        tb.show_taskbar_wnd_in_secondary_display = disp_sel > 0;
        tb.secondary_display_index = disp_sel.saturating_sub(1);

        tb.public.double_click_action =
            DoubleClickAction::from_combo_index(combo_get_sel(hwnd, IDC_DOUBLE_CLICK_COMBO));
        tb.public.double_click_exe = get_dlg_text(hwnd, IDC_EXE_PATH_EDIT);

        tb.show_status_bar = get_check(hwnd, IDC_SHOW_STATUS_BAR_CHECK);
        tb.show_graph_dashed_box = get_check(hwnd, IDC_SHOW_DASHED_BOX);
        tb.show_netspeed_figure = get_check(hwnd, IDC_SHOW_NET_SPEED_FIGURE_CHECK);
        tb.netspeed_figure_max_value =
            get_dlg_i32(hwnd, IDC_NET_SPEED_FIGURE_MAX_VALUE_EDIT, 512).max(1) as u64;
        tb.netspeed_figure_max_value_unit =
            combo_get_sel(hwnd, IDC_NET_SPEED_FIGURE_MAX_VALUE_UNIT_COMBO).min(1) as u8;
        tb.graph_color_following_system = get_check(hwnd, IDC_USAGE_GRAPH_FOLLOW_SYSTEM_CHECK);
        tb.cm_graph_type = get_check(hwnd, IDC_CM_GRAPH_PLOT_RADIO);
    }

    pub unsafe extern "system" fn taskbar_tab_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> isize {
        let content_h = (CONTENT_HEIGHT_96DPI * get_window_dpi(hwnd)) / 96;
        match msg {
            WM_INITDIALOG => {
                translate_dialog(hwnd);
                reposition_taskbar_controls(hwnd);
                make_static_clickable(hwnd, IDC_TEXT_COLOR_STATIC1);
                make_static_clickable(hwnd, IDC_TEXT_COLOR_STATIC2);
                make_static_clickable(hwnd, IDC_TEXT_COLOR_STATIC3);
                TAB_UI.with(|u| u.borrow_mut().scroll_y = 0);
                setup_vertical_scroll(hwnd, content_h);
                with_draft(|d| load_controls(hwnd, &d.cfg));
                1
            }
            WM_VSCROLL => {
                TAB_UI.with(|u| {
                    let mut st = u.borrow_mut();
                    handle_vscroll(hwnd, wparam, &mut st.scroll_y, content_h);
                });
                1
            }
            WM_MOUSEWHEEL => {
                TAB_UI.with(|u| {
                    let mut st = u.borrow_mut();
                    handle_mousewheel_scroll(hwnd, wparam, &mut st.scroll_y, content_h);
                });
                1
            }
            WM_CTLCOLORSTATIC => {
                let ctrl = HWND(lparam.0 as *mut _);
                let c1 = unsafe { GetDlgItem(hwnd, i32::from(IDC_TEXT_COLOR_STATIC1)) }.ok();
                let c2 = unsafe { GetDlgItem(hwnd, i32::from(IDC_TEXT_COLOR_STATIC2)) }.ok();
                let c3 = unsafe { GetDlgItem(hwnd, i32::from(IDC_TEXT_COLOR_STATIC3)) }.ok();
                TAB_UI.with(|u| {
                    let st = u.borrow();
                    if Some(ctrl) == c1 && !st.text_brush.0.is_null() {
                        st.text_brush.0 as isize
                    } else if Some(ctrl) == c2 && !st.back_brush.0.is_null() {
                        st.back_brush.0 as isize
                    } else if Some(ctrl) == c3 && !st.graph_brush.0.is_null() {
                        st.graph_brush.0 as isize
                    } else {
                        0
                    }
                })
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                match id {
                    IDC_SET_FONT_BUTTON1 => {
                        let dpi = get_window_dpi(hwnd) as u32;
                        with_draft_mut(|d| {
                            if let Some(f) = pick_font_dialog(hwnd, &d.cfg.taskbar.public.font, dpi)
                            {
                                d.cfg.taskbar.public.font = f;
                                set_dlg_text(
                                    hwnd,
                                    IDC_FONT_NAME_EDIT1,
                                    &d.cfg.taskbar.public.font.name,
                                );
                                set_dlg_text(
                                    hwnd,
                                    IDC_FONT_SIZE_EDIT1,
                                    &d.cfg.taskbar.public.font.size.to_string(),
                                );
                            }
                        });
                        1
                    }
                    IDC_TEXT_COLOR_STATIC1 => {
                        with_draft_mut(|d| {
                            let specify = get_check(hwnd, IDC_SPECIFY_EACH_ITEM_COLOR_CHECK);
                            if specify {
                                show_taskbar_color_dialog(hwnd, &mut d.cfg.taskbar.text_colors);
                            } else {
                                let cur = d.cfg.taskbar.primary_colors().label;
                                if let Some(picked) = pick_color_dialog(hwnd, cur) {
                                    for c in d.cfg.taskbar.text_colors.values_mut() {
                                        c.label = picked;
                                        c.value = picked;
                                    }
                                }
                            }
                            let c = d.cfg.taskbar.primary_colors().label;
                            TAB_UI.with(|u| {
                                let _ = replace_color_brush(&mut u.borrow_mut().text_brush, c);
                            });
                            invalidate_dlg_item(hwnd, IDC_TEXT_COLOR_STATIC1);
                        });
                        1
                    }
                    IDC_TEXT_COLOR_STATIC2 => {
                        with_draft_mut(|d| {
                            if let Some(picked) = pick_color_dialog(hwnd, d.cfg.taskbar.back_color)
                            {
                                d.cfg.taskbar.back_color = picked;
                                TAB_UI.with(|u| {
                                    let _ =
                                        replace_color_brush(&mut u.borrow_mut().back_brush, picked);
                                });
                                invalidate_dlg_item(hwnd, IDC_TEXT_COLOR_STATIC2);
                            }
                        });
                        1
                    }
                    IDC_TEXT_COLOR_STATIC3 => {
                        with_draft_mut(|d| {
                            if let Some(picked) =
                                pick_color_dialog(hwnd, d.cfg.taskbar.status_bar_color)
                            {
                                d.cfg.taskbar.status_bar_color = picked;
                                TAB_UI.with(|u| {
                                    let _ = replace_color_brush(
                                        &mut u.borrow_mut().graph_brush,
                                        picked,
                                    );
                                });
                                invalidate_dlg_item(hwnd, IDC_TEXT_COLOR_STATIC3);
                            }
                        });
                        1
                    }
                    IDC_DEFAULT_STYLE_BUTTON => {
                        if let Some(idx) = show_preset_popup(hwnd, IDC_DEFAULT_STYLE_BUTTON) {
                            with_draft_mut(|d| {
                                d.cfg.taskbar.apply_preset(idx);
                                load_controls(hwnd, &d.cfg);
                            });
                        }
                        1
                    }
                    IDC_AUTO_ADAPT_SETTINGS_BUTTON => {
                        with_draft_mut(|d| {
                            let _ = show_auto_adapt_settings_dialog(hwnd, &mut d.cfg);
                        });
                        1
                    }
                    IDC_DISPLAY_TEXT_SETTING_BUTTON => {
                        with_draft_mut(|d| {
                            let _ = show_display_text_dialog(
                                hwnd,
                                false,
                                &mut d.cfg.taskbar.public.disp_str,
                            );
                        });
                        1
                    }
                    IDC_SET_ORDER_BUTTON => {
                        with_draft_mut(|d| {
                            let pitems = d.plugin_items.clone();
                            let _ = show_set_item_order_dialog(hwnd, &mut d.cfg, &pitems);
                        });
                        1
                    }
                    IDC_WIN11_SETTINGS_BUTTON => {
                        with_draft_mut(|d| {
                            let _ = show_win11_taskbar_dialog(hwnd, &mut d.cfg);
                        });
                        1
                    }
                    _ => 0,
                }
            }
            WM_DESTROY => {
                TAB_UI.with(|u| {
                    let mut st = u.borrow_mut();
                    let handles = [st.text_brush, st.back_brush, st.graph_brush];
                    st.text_brush = HBRUSH::default();
                    st.back_brush = HBRUSH::default();
                    st.graph_brush = HBRUSH::default();
                    for b in handles {
                        if !b.0.is_null() {
                            // SAFETY: Freeing solid brushes owned by this tab dialog.
                            let _ = unsafe { DeleteObject(b) };
                        }
                    }
                });
                0
            }
            _ => 0,
        }
    }

    fn show_preset_popup(dlg: HWND, btn_id: u16) -> Option<usize> {
        let btn = unsafe { GetDlgItem(dlg, i32::from(btn_id)) }.ok()?;
        let mut rc = RECT::default();
        // SAFETY: Querying button screen position for popup menu alignment.
        unsafe {
            let _ = GetWindowRect(btn, &mut rc);
            let menu = CreatePopupMenu().ok()?;
            let preset_word = load_text("IDS_PRESET");
            for i in 0..4usize {
                let label = format!("{preset_word} {}", i + 1);
                let w = to_wide(&label);
                let _ = AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(w.as_ptr()));
            }
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_RETURNCMD,
                rc.left,
                rc.bottom,
                0,
                dlg,
                None,
            );
            let _ = DestroyMenu(menu);
            if cmd.0 > 0 {
                Some((cmd.0 - 1) as usize)
            } else {
                None
            }
        }
    }

    /// Direct port of `CTaskBarSettingsDlg::InitializeControls` (`TaskBarSettingsDlg.cpp:135-205`).
    fn reposition_taskbar_controls(hwnd: HWND) {
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L1, IDC_FONT_STATIC, 0),
                (COL_C0, IDC_FONT_NAME_EDIT1, 0),
                (COL_R1, IDC_FONT_SIZE_STATIC, 0),
                (COL_R2, IDC_FONT_SIZE_EDIT1, 0),
                (COL_R3, IDC_SET_FONT_BUTTON1, 16),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L2, IDC_TXT_COLOR_STATIC, 0),
                (COL_L1, IDC_TEXT_COLOR_STATIC1, 0),
                (COL_C0, IDC_SPECIFY_EACH_ITEM_COLOR_CHECK, 16),
                (COL_R1, IDC_DEFAULT_STYLE_BUTTON, 16),
                (COL_L2, IDC_BACK_COLOR_STATIC, 0),
                (COL_L1, IDC_TEXT_COLOR_STATIC2, 0),
                (COL_C0, IDC_BACKGROUND_TRANSPARENT_CHECK, 16),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_C0, IDC_AUTO_ADAPT_LIGHT_THEME_CHECK, 16),
                (COL_R1, IDC_AUTO_ADAPT_SETTINGS_BUTTON, 16),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_NET_SPEED_WIDTH_STATIC, 0),
                (COL_L3, IDC_DIGIT_NUMBER_COMBO, 0),
                (COL_L2, IDC_CHARACTOR_STATIC, 0),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L1, TXT_MEMORY_DISPLAY_MODE, 0),
                (COL_C0, IDC_MEMORY_DISPLAY_COMBO, 0),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_ITEM_SPACING_STATIC, 0),
                (COL_L3, IDC_ITEM_SPACE_EDIT, 0),
                (COL_L2, IDC_PIXELS_STATIC, 0),
                (COL_L4, IDC_VERTICAL_MARGIN_STATIC, 0),
                (COL_L3, IDC_VERTICAL_MARGIN_EDIT, 0),
                (COL_L2, IDC_PIXELS_STATIC1, 0),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L1, IDC_DISPLAY_TO_SHOW_TASKBAR_WND_STATIC, 0),
                (COL_C0, IDC_DISPLAY_TO_SHOW_TASKBAR_WND_COMBO, 0),
            ],
        );
        reposition_text_based_controls(hwnd, &[(COL_L4, IDC_WIN11_SETTINGS_BUTTON, 16)]);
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
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_NET_SPEED_MAX_VALUE_STATIC, 0),
                (COL_L3, IDC_NET_SPEED_FIGURE_MAX_VALUE_EDIT, 0),
                (COL_L2, IDC_NET_SPEED_FIGURE_MAX_VALUE_UNIT_COMBO, 0),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L2, IDC_USAGE_GRAPH_COLOR_STATIC, 0),
                (COL_L1, IDC_TEXT_COLOR_STATIC3, 0),
                (COL_C0, IDC_USAGE_GRAPH_FOLLOW_SYSTEM_CHECK, 16),
            ],
        );
        reposition_text_based_controls(
            hwnd,
            &[
                (COL_L4, IDC_GRAPH_DISPLAY_MODE_STATIC, 0),
                (COL_L3, IDC_CM_GRAPH_BAR_RADIO, 16),
                (COL_L2, IDC_CM_GRAPH_PLOT_RADIO, 16),
            ],
        );
    }
}

#[cfg(windows)]
pub use win::{save_controls, taskbar_tab_proc};
