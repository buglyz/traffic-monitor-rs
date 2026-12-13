//! Direct bindings for all secondary configuration RC dialogs:
//! - `IDD_DISPLAY_TEXT_SETTINGS_DIALOG`
//! - `IDD_SELECT_ORDER_DIALOG` (taskbar item visibility & ordering with owner-drawn checkboxes)
//! - `IDD_MAIN_COLOR_DIALOG` / `IDD_TASKBAR_COLOR_DIALOG`
//! - `IDD_WIN11_TASKBAR_SETTING_DLG`
//! - `IDD_ATUO_ADAPT_SETTING_DIALOG` / `IDD_SKIN_AUTO_ADAPT_DLG`
//! - `IDD_ICON_SELECT_DIALOG`
//! - `IDD_SELECT_CONNECTIONS_DIALOG`

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CreateSolidBrush, DFC_BUTTON, DFCS_BUTTONCHECK, DFCS_CHECKED, DeleteObject,
        DrawFrameControl, FillRect, InvalidateRect, SetBkMode, SetTextColor, TRANSPARENT,
    };
    use windows::Win32::UI::Controls::{
        DRAWITEMSTRUCT, LVM_GETNEXTITEM, LVNI_SELECTED, NM_DBLCLK, NMHDR,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CBN_SELCHANGE, DialogBoxParamW, EndDialog, GetDlgItem, LB_ADDSTRING, LB_GETCURSEL,
        LB_RESETCONTENT, LB_SETCURSEL, LBN_DBLCLK, STM_SETIMAGE, SendDlgItemMessageW, SendMessageW,
        WM_COMMAND, WM_DRAWITEM, WM_INITDIALOG, WM_NOTIFY,
    };
    use windows::core::PCWSTR;

    use crate::config::{AppConfig, DisplayItem, TaskbarItemColor};
    use crate::i18n::load_text;
    use crate::resource::{
        IDB_NOTIFY_ICON_PREVIEW, IDB_NOTIFY_ICON_PREVIEW_LIGHT, IDC_AUTO_ADAPT_CHECK,
        IDC_AUTO_SAVE_TO_PRESET_CHECK, IDC_AVOID_OVERLAP_RIGHT_WIDGETS_CHECK, IDC_COMBO1,
        IDC_DARK_MODE_DEFAULT_STYLE_COMBO, IDC_DARK_MODE_SKIN_COMBO, IDC_HORIZONTAL_OFFSET_STATIC,
        IDC_ICON_PREVIEW, IDC_LIGHT_MODE_DEFAULT_STYLE_COMBO, IDC_LIGHT_MODE_SKIN_COMBO, IDC_LIST1,
        IDC_MOVE_DOWN_BUTTON, IDC_MOVE_UP_BUTTON, IDC_PIXEL_STATIC, IDC_PIXEL_STATIC1,
        IDC_PIXEL_STATIC2, IDC_RESTORE_DEFAULT_BUTTON, IDC_TASKBAR_WND_SNAP_CHECK,
        IDC_VERTICAL_OFFSET_STATIC, IDC_WIDGET_WIDTH_STATIC, IDC_WIDTET_WIDTH_EDIT,
        IDC_WINDOW_OFFSET_LEFT_EDIT, IDC_WINDOW_OFFSET_TOP_EDIT, IDCANCEL,
        IDD_ATUO_ADAPT_SETTING_DIALOG, IDD_DISPLAY_TEXT_SETTINGS_DIALOG, IDD_ICON_SELECT_DIALOG,
        IDD_MAIN_COLOR_DIALOG, IDD_SELECT_CONNECTIONS_DIALOG, IDD_SELECT_ORDER_DIALOG,
        IDD_SKIN_AUTO_ADAPT_DLG, IDD_TASKBAR_COLOR_DIALOG, IDD_WIN11_TASKBAR_SETTING_DLG, IDOK,
    };
    use crate::ui::dialogs::helpers::{
        COL_L2, COL_L3, COL_L4, combo_get_sel, combo_reset_and_fill, get_check, get_dlg_i32,
        init_rc_dialog, lv_add_row, lv_clear, lv_init_columns, reposition_text_based_controls,
        set_check, set_dlg_text,
    };
    use crate::win32::{
        current_module, is_system_light_theme, load_bitmap_resource, pick_color_dialog, to_wide,
    };

    // --- 1. IDD_WIN11_TASKBAR_SETTING_DLG ---
    thread_local! {
        static WIN11_STATE: RefCell<Option<AppConfig>> = const { RefCell::new(None) };
    }

    pub fn show_win11_taskbar_dialog(owner: HWND, cfg: &mut AppConfig) -> bool {
        WIN11_STATE.with(|s| *s.borrow_mut() = Some(cfg.clone()));
        // SAFETY: Opening compiled RC dialog template `IDD_WIN11_TASKBAR_SETTING_DLG`.
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_WIN11_TASKBAR_SETTING_DLG) as *const u16),
                owner,
                Some(win11_dlg_proc),
                LPARAM(0),
            )
        };
        if ret == IDOK as isize {
            if let Some(updated) = WIN11_STATE.with(|s| s.borrow_mut().take()) {
                *cfg = updated;
            }
            true
        } else {
            WIN11_STATE.with(|s| *s.borrow_mut() = None);
            false
        }
    }

    unsafe extern "system" fn win11_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                reposition_text_based_controls(
                    hwnd,
                    &[
                        (COL_L4, IDC_VERTICAL_OFFSET_STATIC, 0),
                        (COL_L3, IDC_WINDOW_OFFSET_TOP_EDIT, 0),
                        (COL_L2, IDC_PIXEL_STATIC, 0),
                        (COL_L4, IDC_HORIZONTAL_OFFSET_STATIC, 0),
                        (COL_L3, IDC_WINDOW_OFFSET_LEFT_EDIT, 0),
                        (COL_L2, IDC_PIXEL_STATIC1, 0),
                    ],
                );
                reposition_text_based_controls(
                    hwnd,
                    &[
                        (COL_L4, IDC_WIDGET_WIDTH_STATIC, 0),
                        (COL_L3, IDC_WIDTET_WIDTH_EDIT, 0),
                        (COL_L2, IDC_PIXEL_STATIC2, 0),
                    ],
                );
                WIN11_STATE.with(|s| {
                    if let Some(cfg) = s.borrow().as_ref() {
                        set_check(hwnd, IDC_TASKBAR_WND_SNAP_CHECK, cfg.taskbar.tbar_wnd_snap);
                        set_dlg_text(
                            hwnd,
                            IDC_WINDOW_OFFSET_TOP_EDIT,
                            &cfg.taskbar.window_offset_top.to_string(),
                        );
                        set_dlg_text(
                            hwnd,
                            IDC_WINDOW_OFFSET_LEFT_EDIT,
                            &cfg.taskbar.window_offset_left.to_string(),
                        );
                        set_check(
                            hwnd,
                            IDC_AVOID_OVERLAP_RIGHT_WIDGETS_CHECK,
                            cfg.taskbar.avoid_overlap_with_widgets,
                        );
                        set_dlg_text(
                            hwnd,
                            IDC_WIDTET_WIDTH_EDIT,
                            &cfg.taskbar.taskbar_left_space_win11.to_string(),
                        );
                    }
                });
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                match id {
                    IDC_RESTORE_DEFAULT_BUTTON => {
                        set_check(hwnd, IDC_TASKBAR_WND_SNAP_CHECK, false);
                        set_dlg_text(hwnd, IDC_WINDOW_OFFSET_TOP_EDIT, "0");
                        set_dlg_text(hwnd, IDC_WINDOW_OFFSET_LEFT_EDIT, "0");
                        set_check(hwnd, IDC_AVOID_OVERLAP_RIGHT_WIDGETS_CHECK, false);
                        set_dlg_text(hwnd, IDC_WIDTET_WIDTH_EDIT, "140");
                        1
                    }
                    IDOK => {
                        WIN11_STATE.with(|s| {
                            if let Some(cfg) = s.borrow_mut().as_mut() {
                                cfg.taskbar.tbar_wnd_snap =
                                    get_check(hwnd, IDC_TASKBAR_WND_SNAP_CHECK);
                                cfg.taskbar.window_offset_top =
                                    get_dlg_i32(hwnd, IDC_WINDOW_OFFSET_TOP_EDIT, 0).clamp(-20, 20);
                                cfg.taskbar.window_offset_left =
                                    get_dlg_i32(hwnd, IDC_WINDOW_OFFSET_LEFT_EDIT, 0)
                                        .clamp(-800, 800);
                                cfg.taskbar.avoid_overlap_with_widgets =
                                    get_check(hwnd, IDC_AVOID_OVERLAP_RIGHT_WIDGETS_CHECK);
                                cfg.taskbar.taskbar_left_space_win11 =
                                    get_dlg_i32(hwnd, IDC_WIDTET_WIDTH_EDIT, 140).clamp(0, 600);
                            }
                        });
                        // SAFETY: Closing modal dialog.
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

    // --- 2. IDD_ATUO_ADAPT_SETTING_DIALOG ---
    thread_local! {
        static ADAPT_STATE: RefCell<(usize, usize, bool)> = const { RefCell::new((0, 3, true)) };
    }

    pub fn show_auto_adapt_settings_dialog(owner: HWND, cfg: &mut AppConfig) -> bool {
        ADAPT_STATE.with(|s| {
            *s.borrow_mut() = (
                cfg.taskbar.dark_default_style,
                cfg.taskbar.light_default_style,
                cfg.taskbar.auto_save_color_to_preset,
            );
        });
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_ATUO_ADAPT_SETTING_DIALOG) as *const u16),
                owner,
                Some(auto_adapt_dlg_proc),
                LPARAM(0),
            )
        };
        if ret == IDOK as isize {
            let (d, l, save) = ADAPT_STATE.with(|s| *s.borrow());
            cfg.taskbar.dark_default_style = d;
            cfg.taskbar.light_default_style = l;
            cfg.taskbar.auto_save_color_to_preset = save;
            true
        } else {
            false
        }
    }

    unsafe extern "system" fn auto_adapt_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                let pw = load_text("IDS_PRESET");
                let p1 = format!("{pw} 1");
                let p2 = format!("{pw} 2");
                let p3 = format!("{pw} 3");
                let p4 = format!("{pw} 4");
                let items = [p1.as_str(), p2.as_str(), p3.as_str(), p4.as_str()];
                let (d, l, save) = ADAPT_STATE.with(|s| *s.borrow());
                combo_reset_and_fill(hwnd, IDC_DARK_MODE_DEFAULT_STYLE_COMBO, &items, d);
                combo_reset_and_fill(hwnd, IDC_LIGHT_MODE_DEFAULT_STYLE_COMBO, &items, l);
                set_check(hwnd, IDC_AUTO_SAVE_TO_PRESET_CHECK, save);
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                if id == IDOK {
                    let d = combo_get_sel(hwnd, IDC_DARK_MODE_DEFAULT_STYLE_COMBO).min(3);
                    let l = combo_get_sel(hwnd, IDC_LIGHT_MODE_DEFAULT_STYLE_COMBO).min(3);
                    let save = get_check(hwnd, IDC_AUTO_SAVE_TO_PRESET_CHECK);
                    ADAPT_STATE.with(|s| *s.borrow_mut() = (d, l, save));
                    let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
                    return 1;
                } else if id == IDCANCEL {
                    let _ = unsafe { EndDialog(hwnd, IDCANCEL as isize) };
                    return 1;
                }
                0
            }
            _ => 0,
        }
    }

    // --- 3. IDD_SKIN_AUTO_ADAPT_DLG ---
    thread_local! {
        static SKIN_ADAPT_STATE: RefCell<(Vec<String>, String, String)> =
            const { RefCell::new((Vec::new(), String::new(), String::new())) };
    }

    pub fn show_skin_auto_adapt_dialog(
        owner: HWND,
        skins: &[String],
        dark_skin: &mut String,
        light_skin: &mut String,
    ) -> bool {
        SKIN_ADAPT_STATE.with(|s| {
            *s.borrow_mut() = (skins.to_vec(), dark_skin.clone(), light_skin.clone());
        });
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_SKIN_AUTO_ADAPT_DLG) as *const u16),
                owner,
                Some(skin_adapt_dlg_proc),
                LPARAM(0),
            )
        };
        if ret == IDOK as isize {
            SKIN_ADAPT_STATE.with(|s| {
                let g = s.borrow();
                *dark_skin = g.1.clone();
                *light_skin = g.2.clone();
            });
            true
        } else {
            false
        }
    }

    unsafe extern "system" fn skin_adapt_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                SKIN_ADAPT_STATE.with(|s| {
                    let g = s.borrow();
                    let refs: Vec<&str> = g.0.iter().map(String::as_str).collect();
                    let d_idx = g.0.iter().position(|x| x == &g.1).unwrap_or(0);
                    let l_idx = g.0.iter().position(|x| x == &g.2).unwrap_or(0);
                    combo_reset_and_fill(hwnd, IDC_DARK_MODE_SKIN_COMBO, &refs, d_idx);
                    combo_reset_and_fill(hwnd, IDC_LIGHT_MODE_SKIN_COMBO, &refs, l_idx);
                });
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                if id == IDOK {
                    let di = combo_get_sel(hwnd, IDC_DARK_MODE_SKIN_COMBO);
                    let li = combo_get_sel(hwnd, IDC_LIGHT_MODE_SKIN_COMBO);
                    SKIN_ADAPT_STATE.with(|s| {
                        let mut g = s.borrow_mut();
                        if let Some(d) = g.0.get(di).cloned() {
                            g.1 = d;
                        }
                        if let Some(l) = g.0.get(li).cloned() {
                            g.2 = l;
                        }
                    });
                    let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
                    return 1;
                } else if id == IDCANCEL {
                    let _ = unsafe { EndDialog(hwnd, IDCANCEL as isize) };
                    return 1;
                }
                0
            }
            _ => 0,
        }
    }

    // --- 4. IDD_ICON_SELECT_DIALOG ---
    thread_local! {
        static ICON_SEL_STATE: RefCell<(u8, bool)> = const { RefCell::new((0, true)) };
    }

    pub fn show_icon_select_dialog(owner: HWND, cfg: &mut AppConfig) -> bool {
        ICON_SEL_STATE.with(|s| {
            *s.borrow_mut() = (
                cfg.general.notify_icon_selected,
                cfg.general.notify_icon_auto_adapt,
            );
        });
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_ICON_SELECT_DIALOG) as *const u16),
                owner,
                Some(icon_select_dlg_proc),
                LPARAM(0),
            )
        };
        if ret == IDOK as isize {
            let (sel, adapt) = ICON_SEL_STATE.with(|s| *s.borrow());
            cfg.general.notify_icon_selected = sel;
            cfg.general.notify_icon_auto_adapt = adapt;
            true
        } else {
            false
        }
    }

    unsafe extern "system" fn icon_select_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                let def = load_text("IDS_DEFAULT_ICON");
                let icon_lbl = load_text("IDS_ICON");
                let i1 = format!("{icon_lbl} 1");
                let i2 = format!("{icon_lbl} 2");
                let i3 = format!("{icon_lbl} 3");
                let i4 = format!("{icon_lbl} 4");
                let items = [
                    def.as_str(),
                    i1.as_str(),
                    i2.as_str(),
                    i3.as_str(),
                    i4.as_str(),
                ];
                let (sel, adapt) = ICON_SEL_STATE.with(|s| *s.borrow());
                combo_reset_and_fill(hwnd, IDC_COMBO1, &items, usize::from(sel).min(4));
                set_check(hwnd, IDC_AUTO_ADAPT_CHECK, adapt);
                let bmp_id = if is_system_light_theme() {
                    IDB_NOTIFY_ICON_PREVIEW_LIGHT
                } else {
                    IDB_NOTIFY_ICON_PREVIEW
                };
                if let Some(hbmp) = load_bitmap_resource(bmp_id) {
                    // SAFETY: Setting official preview bitmap on `IDC_ICON_PREVIEW`.
                    unsafe {
                        let _ = SendDlgItemMessageW(
                            hwnd,
                            i32::from(IDC_ICON_PREVIEW),
                            STM_SETIMAGE,
                            WPARAM(0), // IMAGE_BITMAP = 0
                            LPARAM(hbmp.0 as isize),
                        );
                    }
                }
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if id == IDC_COMBO1 && code == CBN_SELCHANGE {
                    return 1;
                }
                if id == IDOK {
                    let sel = combo_get_sel(hwnd, IDC_COMBO1).min(4) as u8;
                    let adapt = get_check(hwnd, IDC_AUTO_ADAPT_CHECK);
                    ICON_SEL_STATE.with(|s| *s.borrow_mut() = (sel, adapt));
                    let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
                    return 1;
                } else if id == IDCANCEL {
                    let _ = unsafe { EndDialog(hwnd, IDCANCEL as isize) };
                    return 1;
                }
                0
            }
            _ => 0,
        }
    }

    // --- 5. IDD_SELECT_ORDER_DIALOG (Taskbar Display Settings + Item Ordering) ---
    #[derive(Clone)]
    struct OrderEntry {
        label: String,
        checked: bool,
        builtin_idx: Option<usize>,
        plugin_id: Option<String>,
    }

    thread_local! {
        static ORDER_STATE: RefCell<Vec<OrderEntry>> = const { RefCell::new(Vec::new()) };
    }

    pub fn show_set_item_order_dialog(
        owner: HWND,
        cfg: &mut AppConfig,
        plugin_items: &[(String, String)],
    ) -> bool {
        let mut entries = Vec::new();
        for &idx in &cfg.taskbar.item_order {
            if let Some(di) = DisplayItem::from_index(idx) {
                entries.push(OrderEntry {
                    label: di.display_name(),
                    checked: cfg.taskbar.display_items.contains(&di),
                    builtin_idx: Some(idx),
                    plugin_id: None,
                });
            }
        }
        for (pid, name) in plugin_items {
            entries.push(OrderEntry {
                label: format!("[插件] {name}"),
                checked: cfg.taskbar.plugin_display_items.contains(pid),
                builtin_idx: None,
                plugin_id: Some(pid.clone()),
            });
        }

        ORDER_STATE.with(|s| *s.borrow_mut() = entries);
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_SELECT_ORDER_DIALOG) as *const u16),
                owner,
                Some(order_dlg_proc),
                LPARAM(0),
            )
        };
        if ret == IDOK as isize {
            ORDER_STATE.with(|s| {
                let list = s.borrow();
                let mut new_order = Vec::new();
                let mut new_builtins = BTreeSet::new();
                let mut new_plugins = BTreeSet::new();
                for e in list.iter() {
                    if let Some(idx) = e.builtin_idx {
                        new_order.push(idx);
                        if e.checked
                            && let Some(di) = DisplayItem::from_index(idx)
                        {
                            new_builtins.insert(di);
                        }
                    } else if let Some(pid) = &e.plugin_id
                        && e.checked
                    {
                        new_plugins.insert(pid.clone());
                    }
                }
                if new_builtins.is_empty() && new_plugins.is_empty() {
                    new_builtins.insert(DisplayItem::Upload);
                }
                cfg.taskbar.item_order = new_order;
                cfg.taskbar.display_items = new_builtins;
                cfg.taskbar.plugin_display_items = new_plugins;
                cfg.taskbar.normalize_item_order();
            });
            true
        } else {
            false
        }
    }

    fn refill_order_listbox(dlg: HWND, sel: usize) {
        // SAFETY: Populating owner-drawn listbox with current `ORDER_STATE`.
        unsafe {
            let _ = SendDlgItemMessageW(
                dlg,
                i32::from(IDC_LIST1),
                LB_RESETCONTENT,
                WPARAM(0),
                LPARAM(0),
            );
            ORDER_STATE.with(|s| {
                for entry in s.borrow().iter() {
                    let w = to_wide(&entry.label);
                    let _ = SendDlgItemMessageW(
                        dlg,
                        i32::from(IDC_LIST1),
                        LB_ADDSTRING,
                        WPARAM(0),
                        LPARAM(w.as_ptr() as isize),
                    );
                }
            });
            let _ = SendDlgItemMessageW(
                dlg,
                i32::from(IDC_LIST1),
                LB_SETCURSEL,
                WPARAM(sel),
                LPARAM(0),
            );
        }
    }

    unsafe extern "system" fn order_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                refill_order_listbox(hwnd, 0);
                1
            }
            WM_DRAWITEM => {
                // SAFETY: `lparam` points to `DRAWITEMSTRUCT` during `WM_DRAWITEM`.
                let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
                if dis.CtlID == u32::from(IDC_LIST1) && dis.itemID != u32::MAX {
                    let idx = dis.itemID as usize;
                    let item = ORDER_STATE.with(|s| s.borrow().get(idx).cloned());
                    if let Some(entry) = item {
                        draw_checklist_row(dis, &entry.label, entry.checked);
                    }
                    return 1;
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                let cur = unsafe {
                    SendDlgItemMessageW(
                        hwnd,
                        i32::from(IDC_LIST1),
                        LB_GETCURSEL,
                        WPARAM(0),
                        LPARAM(0),
                    )
                }
                .0;
                match id {
                    IDC_LIST1 if code == LBN_DBLCLK => {
                        if cur >= 0 {
                            ORDER_STATE.with(|s| {
                                if let Some(e) = s.borrow_mut().get_mut(cur as usize) {
                                    e.checked = !e.checked;
                                }
                            });
                            if let Ok(lb) = unsafe { GetDlgItem(hwnd, i32::from(IDC_LIST1)) } {
                                let _ = unsafe { InvalidateRect(lb, None, true) };
                            }
                        }
                        1
                    }
                    IDC_MOVE_UP_BUTTON => {
                        if cur > 0 {
                            let idx = cur as usize;
                            ORDER_STATE.with(|s| s.borrow_mut().swap(idx - 1, idx));
                            refill_order_listbox(hwnd, idx - 1);
                        }
                        1
                    }
                    IDC_MOVE_DOWN_BUTTON => {
                        let len = ORDER_STATE.with(|s| s.borrow().len());
                        if cur >= 0 && (cur as usize) + 1 < len {
                            let idx = cur as usize;
                            ORDER_STATE.with(|s| s.borrow_mut().swap(idx, idx + 1));
                            refill_order_listbox(hwnd, idx + 1);
                        }
                        1
                    }
                    IDC_RESTORE_DEFAULT_BUTTON => {
                        ORDER_STATE.with(|s| {
                            let mut list = s.borrow_mut();
                            list.sort_by_key(|e| e.builtin_idx.unwrap_or(1000));
                            for e in list.iter_mut() {
                                if let Some(idx) = e.builtin_idx {
                                    e.checked = idx <= 3;
                                }
                            }
                        });
                        refill_order_listbox(hwnd, 0);
                        1
                    }
                    IDOK => {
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

    // --- 6. IDD_SELECT_CONNECTIONS_DIALOG ---
    thread_local! {
        static CONN_HIDE_STATE: RefCell<Vec<(String, bool)>> = const { RefCell::new(Vec::new()) };
    }

    pub fn show_select_connections_dialog(
        owner: HWND,
        all_adapters: &[String],
        hidden_set: &mut BTreeSet<String>,
    ) -> bool {
        let entries: Vec<(String, bool)> = all_adapters
            .iter()
            .map(|name| (name.clone(), !hidden_set.contains(name)))
            .collect();
        CONN_HIDE_STATE.with(|s| *s.borrow_mut() = entries);
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_SELECT_CONNECTIONS_DIALOG) as *const u16),
                owner,
                Some(conn_hide_dlg_proc),
                LPARAM(0),
            )
        };
        if ret == IDOK as isize {
            hidden_set.clear();
            CONN_HIDE_STATE.with(|s| {
                for (name, shown) in s.borrow().iter() {
                    if !shown {
                        hidden_set.insert(name.clone());
                    }
                }
            });
            true
        } else {
            false
        }
    }

    unsafe extern "system" fn conn_hide_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                CONN_HIDE_STATE.with(|s| {
                    for (name, _) in s.borrow().iter() {
                        let w = to_wide(name);
                        unsafe {
                            let _ = SendDlgItemMessageW(
                                hwnd,
                                i32::from(IDC_LIST1),
                                LB_ADDSTRING,
                                WPARAM(0),
                                LPARAM(w.as_ptr() as isize),
                            );
                        }
                    }
                });
                1
            }
            WM_DRAWITEM => {
                let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
                if dis.CtlID == u32::from(IDC_LIST1) && dis.itemID != u32::MAX {
                    let idx = dis.itemID as usize;
                    if let Some((name, checked)) =
                        CONN_HIDE_STATE.with(|s| s.borrow().get(idx).cloned())
                    {
                        draw_checklist_row(dis, &name, checked);
                    }
                    return 1;
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if id == IDC_LIST1 && code == LBN_DBLCLK {
                    let cur = unsafe {
                        SendDlgItemMessageW(
                            hwnd,
                            i32::from(IDC_LIST1),
                            LB_GETCURSEL,
                            WPARAM(0),
                            LPARAM(0),
                        )
                    }
                    .0;
                    if cur >= 0 {
                        CONN_HIDE_STATE.with(|s| {
                            if let Some(e) = s.borrow_mut().get_mut(cur as usize) {
                                e.1 = !e.1;
                            }
                        });
                        if let Ok(lb) = unsafe { GetDlgItem(hwnd, i32::from(IDC_LIST1)) } {
                            let _ = unsafe { InvalidateRect(lb, None, true) };
                        }
                    }
                    return 1;
                }
                if id == IDOK {
                    let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
                    return 1;
                } else if id == IDCANCEL {
                    let _ = unsafe { EndDialog(hwnd, IDCANCEL as isize) };
                    return 1;
                }
                0
            }
            _ => 0,
        }
    }

    // --- 7. IDD_MAIN_COLOR_DIALOG & IDD_TASKBAR_COLOR_DIALOG ---
    thread_local! {
        static MAIN_COLORS_STATE: RefCell<BTreeMap<DisplayItem, u32>> = const { RefCell::new(BTreeMap::new()) };
        static TB_COLORS_STATE: RefCell<BTreeMap<DisplayItem, TaskbarItemColor>> = const { RefCell::new(BTreeMap::new()) };
    }

    pub fn show_main_color_dialog(owner: HWND, colors: &mut BTreeMap<DisplayItem, u32>) -> bool {
        MAIN_COLORS_STATE.with(|s| *s.borrow_mut() = colors.clone());
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_MAIN_COLOR_DIALOG) as *const u16),
                owner,
                Some(main_color_dlg_proc),
                LPARAM(0),
            )
        };
        if ret == IDOK as isize {
            MAIN_COLORS_STATE.with(|s| *colors = s.borrow().clone());
            true
        } else {
            false
        }
    }

    unsafe extern "system" fn main_color_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                if let Ok(lv) = unsafe { GetDlgItem(hwnd, i32::from(IDC_LIST1)) } {
                    lv_init_columns(lv, &[(&load_text("IDS_ITEM"), 130), ("RGB", 110)]);
                    refresh_main_color_list(lv);
                }
                1
            }
            WM_NOTIFY => {
                let nm = unsafe { &*(lparam.0 as *const NMHDR) };
                if nm.idFrom == usize::from(IDC_LIST1) && nm.code == NM_DBLCLK {
                    let sel = unsafe {
                        SendMessageW(
                            nm.hwndFrom,
                            LVM_GETNEXTITEM,
                            WPARAM(usize::MAX),
                            LPARAM(LVNI_SELECTED as isize),
                        )
                    }
                    .0;
                    if let Some(di) = DisplayItem::from_index(sel.max(0) as usize) {
                        let cur = MAIN_COLORS_STATE
                            .with(|s| s.borrow().get(&di).copied().unwrap_or(0x00FF_FFFF));
                        if let Some(picked) = pick_color_dialog(hwnd, cur) {
                            MAIN_COLORS_STATE.with(|s| {
                                s.borrow_mut().insert(di, picked);
                            });
                            refresh_main_color_list(nm.hwndFrom);
                        }
                    }
                    return 1;
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                if id == IDOK {
                    let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
                    return 1;
                } else if id == IDCANCEL {
                    let _ = unsafe { EndDialog(hwnd, IDCANCEL as isize) };
                    return 1;
                }
                0
            }
            _ => 0,
        }
    }

    fn refresh_main_color_list(lv: HWND) {
        lv_clear(lv);
        MAIN_COLORS_STATE.with(|s| {
            let map = s.borrow();
            for (idx, &di) in DisplayItem::ALL.iter().enumerate() {
                let c = map.get(&di).copied().unwrap_or(0x00FF_FFFF);
                let hex = format!(
                    "#{:02X}{:02X}{:02X}",
                    c & 0xFF,
                    (c >> 8) & 0xFF,
                    (c >> 16) & 0xFF
                );
                lv_add_row(lv, idx as i32, &[&di.display_name(), &hex]);
            }
        });
    }

    pub fn show_taskbar_color_dialog(
        owner: HWND,
        colors: &mut BTreeMap<DisplayItem, TaskbarItemColor>,
    ) -> bool {
        TB_COLORS_STATE.with(|s| *s.borrow_mut() = colors.clone());
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_TASKBAR_COLOR_DIALOG) as *const u16),
                owner,
                Some(tb_color_dlg_proc),
                LPARAM(0),
            )
        };
        if ret == IDOK as isize {
            TB_COLORS_STATE.with(|s| *colors = s.borrow().clone());
            true
        } else {
            false
        }
    }

    unsafe extern "system" fn tb_color_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                if let Ok(lv) = unsafe { GetDlgItem(hwnd, i32::from(IDC_LIST1)) } {
                    lv_init_columns(
                        lv,
                        &[(&load_text("IDS_ITEM"), 130), ("颜色 (双击修改)", 110)],
                    );
                    refresh_tb_color_list(lv);
                }
                1
            }
            WM_NOTIFY => {
                let nm = unsafe { &*(lparam.0 as *const NMHDR) };
                if nm.idFrom == usize::from(IDC_LIST1) && nm.code == NM_DBLCLK {
                    let sel = unsafe {
                        SendMessageW(
                            nm.hwndFrom,
                            LVM_GETNEXTITEM,
                            WPARAM(usize::MAX),
                            LPARAM(LVNI_SELECTED as isize),
                        )
                    }
                    .0;
                    if sel >= 0 {
                        let di_idx = (sel as usize) / 2;
                        let is_val = (sel as usize) % 2 == 1;
                        if let Some(di) = DisplayItem::from_index(di_idx) {
                            let cur = TB_COLORS_STATE.with(|s| {
                                let c = s.borrow().get(&di).copied().unwrap_or_default();
                                if is_val { c.value } else { c.label }
                            });
                            if let Some(picked) = pick_color_dialog(hwnd, cur) {
                                TB_COLORS_STATE.with(|s| {
                                    let mut map = s.borrow_mut();
                                    let entry = map.entry(di).or_default();
                                    if is_val {
                                        entry.value = picked;
                                    } else {
                                        entry.label = picked;
                                    }
                                });
                                refresh_tb_color_list(nm.hwndFrom);
                            }
                        }
                    }
                    return 1;
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                if id == IDOK {
                    let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
                    return 1;
                } else if id == IDCANCEL {
                    let _ = unsafe { EndDialog(hwnd, IDCANCEL as isize) };
                    return 1;
                }
                0
            }
            _ => 0,
        }
    }

    fn refresh_tb_color_list(lv: HWND) {
        lv_clear(lv);
        TB_COLORS_STATE.with(|s| {
            let map = s.borrow();
            let mut row = 0i32;
            for &di in DisplayItem::ALL {
                let c = map.get(&di).copied().unwrap_or_default();
                let l_hex = format!(
                    "#{:02X}{:02X}{:02X}",
                    c.label & 0xFF,
                    (c.label >> 8) & 0xFF,
                    (c.label >> 16) & 0xFF
                );
                let v_hex = format!(
                    "#{:02X}{:02X}{:02X}",
                    c.value & 0xFF,
                    (c.value >> 8) & 0xFF,
                    (c.value >> 16) & 0xFF
                );
                lv_add_row(lv, row, &[&format!("{} (标签)", di.display_name()), &l_hex]);
                row += 1;
                lv_add_row(lv, row, &[&format!("{} (数值)", di.display_name()), &v_hex]);
                row += 1;
            }
        });
    }

    // --- 8. IDD_DISPLAY_TEXT_SETTINGS_DIALOG ---
    thread_local! {
        static DISP_TEXT_STATE: RefCell<(bool, BTreeMap<String, String>)> =
            const { RefCell::new((false, BTreeMap::new())) };
    }

    pub fn show_display_text_dialog(
        owner: HWND,
        is_main_window: bool,
        disp_str: &mut BTreeMap<String, String>,
    ) -> bool {
        DISP_TEXT_STATE.with(|s| *s.borrow_mut() = (is_main_window, disp_str.clone()));
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_DISPLAY_TEXT_SETTINGS_DIALOG) as *const u16),
                owner,
                Some(disp_text_dlg_proc),
                LPARAM(0),
            )
        };
        if ret == IDOK as isize {
            DISP_TEXT_STATE.with(|s| *disp_str = s.borrow().1.clone());
            true
        } else {
            false
        }
    }

    unsafe extern "system" fn disp_text_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                if let Ok(lv) = unsafe { GetDlgItem(hwnd, i32::from(IDC_LIST1)) } {
                    lv_init_columns(lv, &[(&load_text("IDS_ITEM"), 120), ("显示文本", 140)]);
                    refresh_disp_text_list(lv);
                }
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                match id {
                    IDC_RESTORE_DEFAULT_BUTTON => {
                        DISP_TEXT_STATE.with(|s| s.borrow_mut().1.clear());
                        if let Ok(lv) = unsafe { GetDlgItem(hwnd, i32::from(IDC_LIST1)) } {
                            refresh_disp_text_list(lv);
                        }
                        1
                    }
                    IDOK => {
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

    fn refresh_disp_text_list(lv: HWND) {
        lv_clear(lv);
        DISP_TEXT_STATE.with(|s| {
            let (is_main, map) = &*s.borrow();
            for (idx, &di) in DisplayItem::ALL.iter().enumerate() {
                let text = map
                    .get(di.ini_key_name())
                    .cloned()
                    .unwrap_or_else(|| di.default_disp_string(*is_main));
                lv_add_row(lv, idx as i32, &[&di.display_name(), &text]);
            }
        });
    }

    /// Owner-draw helper for MFC `CCheckListBox` (`LBS_OWNERDRAWFIXED`) controls in RC templates.
    fn draw_checklist_row(dis: &DRAWITEMSTRUCT, label: &str, checked: bool) {
        let selected = (dis.itemState.0 & 1) != 0; // ODS_SELECTED
        let bg = if selected { 0x00D7_7800 } else { 0x00FF_FFFF };
        let fg = if selected { 0x00FF_FFFF } else { 0x0000_0000 };
        // SAFETY: Standard Win32 owner-draw painting inside `WM_DRAWITEM`.
        unsafe {
            let brush = CreateSolidBrush(COLORREF(bg));
            let _ = FillRect(dis.hDC, &dis.rcItem, brush);
            let _ = DeleteObject(brush);

            let h = (dis.rcItem.bottom - dis.rcItem.top).max(14);
            let box_sz = (h - 4).clamp(11, 15);
            let box_top = dis.rcItem.top + (h - box_sz) / 2;
            let mut cb_rc = RECT {
                left: dis.rcItem.left + 4,
                top: box_top,
                right: dis.rcItem.left + 4 + box_sz,
                bottom: box_top + box_sz,
            };
            let state = DFCS_BUTTONCHECK
                | if checked {
                    DFCS_CHECKED
                } else {
                    windows::Win32::Graphics::Gdi::DFCS_STATE(0)
                };
            let _ = DrawFrameControl(dis.hDC, &mut cb_rc, DFC_BUTTON, state);

            SetBkMode(dis.hDC, TRANSPARENT);
            SetTextColor(dis.hDC, COLORREF(fg));
            let mut text_rc = RECT {
                left: cb_rc.right + 6,
                top: dis.rcItem.top,
                right: dis.rcItem.right - 2,
                bottom: dis.rcItem.bottom,
            };
            let mut wide: Vec<u16> = label.encode_utf16().collect();
            let _ = windows::Win32::Graphics::Gdi::DrawTextW(
                dis.hDC,
                &mut wide,
                &mut text_rc,
                windows::Win32::Graphics::Gdi::DT_LEFT
                    | windows::Win32::Graphics::Gdi::DT_VCENTER
                    | windows::Win32::Graphics::Gdi::DT_SINGLELINE
                    | windows::Win32::Graphics::Gdi::DT_NOPREFIX,
            );
        }
    }
}

#[cfg(windows)]
pub use win::{
    show_auto_adapt_settings_dialog, show_display_text_dialog, show_icon_select_dialog,
    show_main_color_dialog, show_select_connections_dialog, show_set_item_order_dialog,
    show_skin_auto_adapt_dialog, show_taskbar_color_dialog, show_win11_taskbar_dialog,
};
