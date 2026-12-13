//! Direct bindings for upstream `IDD_SKIN_DIALOG` (`SkinDlg.cpp` + `CSkinPreviewView.cpp`)
//! and `IDD_PLUGIN_MANAGER_DIALOG` (`PluginManagerDlg.cpp`).

#[cfg(windows)]
mod win {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
        DT_VCENTER, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient,
    };
    use windows::Win32::UI::Controls::{LVM_GETNEXTITEM, LVNI_SELECTED};
    use windows::Win32::UI::WindowsAndMessaging::{
        DialogBoxParamW, EndDialog, GetDlgItem, GetWindowRect, LB_ADDSTRING, LB_GETCURSEL,
        LB_SETCURSEL, LBN_SELCHANGE, MB_ICONINFORMATION, MB_OK, MessageBoxW, SendDlgItemMessageW,
        SendMessageW, WM_COMMAND, WM_INITDIALOG, WM_PAINT,
    };
    use windows::core::PCWSTR;

    use crate::config::{AppConfig, colorref};
    use crate::i18n::load_text;
    use crate::plugin::PluginManager;
    use crate::resource::{
        IDC_LIST1, IDC_NOTIFY_STATIC, IDC_OPEN_PLUGIN_DIR_STATIC, IDC_OPEN_SKIN_DIR_STATIC,
        IDC_OPTINS_BUTTON, IDC_PLUGIN_DEV_GUID_STATIC, IDC_PLUGIN_DOWNLOAD_STATIC,
        IDC_PLUGIN_INFO_BUTTON, IDC_PREVIEW_GROUP_STATIC, IDC_SKIN_AUTO_ADAPT_BUTTON,
        IDC_SKIN_AUTO_ADAPT_CHECK, IDC_SKIN_COURSE_STATIC, IDC_SKIN_DOWNLOAD_STATIC, IDC_SKIN_INFO,
        IDCANCEL, IDD_PLUGIN_MANAGER_DIALOG, IDD_SKIN_DIALOG, IDOK,
    };
    use crate::skin::{SkinAlignment, SkinFile, list_available_skins, load_skin_by_name};
    use crate::ui::dialogs::helpers::{
        get_check, init_rc_dialog, lv_add_row, lv_clear, lv_init_columns, make_static_clickable,
        set_check, set_dlg_text,
    };
    use crate::ui::dialogs::sub_dialogs::show_skin_auto_adapt_dialog;
    use crate::ui::render::{
        create_font_from_info, delete_font, draw_dc_rect_border, draw_dc_text, draw_image_on_dc,
        fill_dc_rect,
    };
    use crate::win32::{current_module, get_window_dpi, open_url_or_file, scale_dpi, to_wide};

    // --- 1. IDD_SKIN_DIALOG + CSkinPreviewView ---
    struct SkinDlgState {
        skins: Vec<String>,
        selected_idx: usize,
        preview_skin: SkinFile,
        auto_adapt: bool,
        dark_skin: String,
        light_skin: String,
    }

    thread_local! {
        static SKIN_STATE: RefCell<Option<SkinDlgState>> = const { RefCell::new(None) };
    }

    pub fn show_skin_dialog(owner: HWND, cfg: &mut AppConfig) -> Option<SkinFile> {
        let skins_dir = AppConfig::skins_dir();
        let skins = list_available_skins(&skins_dir);
        let selected_idx = skins
            .iter()
            .position(|s| s == &cfg.floating.skin_name)
            .unwrap_or(0);
        let initial_name = skins
            .get(selected_idx)
            .cloned()
            .unwrap_or_else(|| "0默认皮肤".to_owned());
        let preview_skin = load_skin_by_name(&skins_dir, &initial_name);

        SKIN_STATE.with(|s| {
            *s.borrow_mut() = Some(SkinDlgState {
                skins,
                selected_idx,
                preview_skin,
                auto_adapt: cfg.floating.skin_auto_adapt,
                dark_skin: cfg.floating.skin_name_dark_mode.clone(),
                light_skin: cfg.floating.skin_name_light_mode.clone(),
            });
        });

        // SAFETY: Opening compiled RC modal dialog `IDD_SKIN_DIALOG`.
        let ret = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_SKIN_DIALOG) as *const u16),
                owner,
                Some(skin_dlg_proc),
                LPARAM(0),
            )
        };

        let st = SKIN_STATE.with(|s| s.borrow_mut().take())?;
        if ret == IDOK as isize {
            cfg.floating.skin_auto_adapt = st.auto_adapt;
            cfg.floating.skin_name_dark_mode = st.dark_skin;
            cfg.floating.skin_name_light_mode = st.light_skin;
            st.preview_skin
                .apply_defaults_to_floating(&mut cfg.floating);
            Some(st.preview_skin)
        } else {
            None
        }
    }

    unsafe extern "system" fn skin_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                make_static_clickable(hwnd, IDC_OPEN_SKIN_DIR_STATIC);
                make_static_clickable(hwnd, IDC_SKIN_DOWNLOAD_STATIC);
                make_static_clickable(hwnd, IDC_SKIN_COURSE_STATIC);
                SKIN_STATE.with(|s| {
                    if let Some(st) = s.borrow().as_ref() {
                        for name in &st.skins {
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
                        unsafe {
                            let _ = SendDlgItemMessageW(
                                hwnd,
                                i32::from(IDC_LIST1),
                                LB_SETCURSEL,
                                WPARAM(st.selected_idx),
                                LPARAM(0),
                            );
                        }
                        set_check(hwnd, IDC_SKIN_AUTO_ADAPT_CHECK, st.auto_adapt);
                        update_skin_info_labels(hwnd, &st.preview_skin);
                    }
                });
                1
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                // SAFETY: Standard WM_PAINT paired with EndPaint; draws skin preview inside groupbox.
                let dc = unsafe { BeginPaint(hwnd, &mut ps) };
                draw_skin_preview_in_group(hwnd, dc);
                unsafe {
                    let _ = EndPaint(hwnd, &ps);
                }
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                match id {
                    IDC_LIST1 if code == LBN_SELCHANGE => {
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
                            SKIN_STATE.with(|s| {
                                if let Some(st) = s.borrow_mut().as_mut()
                                    && let Some(name) = st.skins.get(cur as usize).cloned()
                                {
                                    st.selected_idx = cur as usize;
                                    st.preview_skin =
                                        load_skin_by_name(&AppConfig::skins_dir(), &name);
                                    update_skin_info_labels(hwnd, &st.preview_skin);
                                }
                            });
                            let _ = unsafe { InvalidateRect(hwnd, None, true) };
                        }
                        1
                    }
                    IDC_SKIN_AUTO_ADAPT_CHECK => {
                        let checked = get_check(hwnd, IDC_SKIN_AUTO_ADAPT_CHECK);
                        SKIN_STATE.with(|s| {
                            if let Some(st) = s.borrow_mut().as_mut() {
                                st.auto_adapt = checked;
                            }
                        });
                        1
                    }
                    IDC_SKIN_AUTO_ADAPT_BUTTON => {
                        SKIN_STATE.with(|s| {
                            if let Some(st) = s.borrow_mut().as_mut() {
                                let list = st.skins.clone();
                                let _ = show_skin_auto_adapt_dialog(
                                    hwnd,
                                    &list,
                                    &mut st.dark_skin,
                                    &mut st.light_skin,
                                );
                            }
                        });
                        1
                    }
                    IDC_OPEN_SKIN_DIR_STATIC => {
                        let dir = AppConfig::skins_dir().to_string_lossy().into_owned();
                        open_url_or_file(&dir);
                        1
                    }
                    IDC_SKIN_DOWNLOAD_STATIC => {
                        open_url_or_file("https://github.com/zhongyang219/TrafficMonitorSkin");
                        1
                    }
                    IDC_SKIN_COURSE_STATIC => {
                        open_url_or_file(
                            "https://github.com/zhongyang219/TrafficMonitor/blob/master/%E7%9A%AE%E8%82%A4%E5%88%B6%E4%BD%9C%E6%95%99%E7%A8%8B.md",
                        );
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

    fn update_skin_info_labels(hwnd: HWND, skin: &SkinFile) {
        let author = format!("{}{}", load_text("IDS_SKIN_AUTHOUR"), skin.info.skin_author);
        set_dlg_text(hwnd, IDC_SKIN_INFO, &author);
        let note = if skin.is_error {
            load_text("IDS_SKIN_FILE_ERROR_INFO")
        } else {
            format!(
                "{}x{} / {}x{}",
                skin.layout.layout_s.width,
                skin.layout.layout_s.height,
                skin.layout.layout_l.width,
                skin.layout.layout_l.height
            )
        };
        set_dlg_text(hwnd, IDC_NOTIFY_STATIC, &note);
    }

    /// Direct port of `CSkinFile::DrawPreview` inside `IDC_PREVIEW_GROUP_STATIC`.
    fn draw_skin_preview_in_group(hwnd: HWND, dc: windows::Win32::Graphics::Gdi::HDC) {
        let Ok(group) = (unsafe { GetDlgItem(hwnd, i32::from(IDC_PREVIEW_GROUP_STATIC)) }) else {
            return;
        };
        let mut grc = RECT::default();
        unsafe {
            if GetWindowRect(group, &mut grc).is_err() {
                return;
            }
            let mut tl = POINT {
                x: grc.left,
                y: grc.top,
            };
            let mut br = POINT {
                x: grc.right,
                y: grc.bottom,
            };
            let _ = ScreenToClient(hwnd, &mut tl);
            let _ = ScreenToClient(hwnd, &mut br);
            grc = RECT {
                left: tl.x + 8,
                top: tl.y + 18,
                right: br.x - 8,
                bottom: br.y - 36,
            };
        }
        if grc.right <= grc.left || grc.bottom <= grc.top {
            return;
        }
        let bg = colorref(245, 245, 245);
        fill_dc_rect(dc, grc, bg);
        draw_dc_rect_border(dc, grc, colorref(205, 205, 205));

        let dpi = get_window_dpi(hwnd);
        SKIN_STATE.with(|s| {
            let Some(st) = s.borrow().as_ref().map(|x| x.preview_skin.clone()) else {
                return;
            };
            let font_info = st.info.font_info.clone().unwrap_or_default();
            let font = create_font_from_info(&font_info, dpi);

            let ox = grc.left + 8;
            let oy = grc.top + 6;
            let s_x = ox + scale_dpi(st.preview.s_x, dpi);
            let s_y = oy + scale_dpi(st.preview.s_y, dpi);
            let s_w = scale_dpi(st.layout.layout_s.width, dpi);
            let s_h = scale_dpi(st.layout.layout_s.height, dpi);
            let l_x = ox + scale_dpi(st.preview.l_x, dpi);
            let l_y = oy + scale_dpi(st.preview.l_y, dpi);
            let l_w = scale_dpi(st.layout.layout_l.width, dpi);
            let l_h = scale_dpi(st.layout.layout_l.height, dpi);

            if let Some(bg_s) = &st.background_s {
                draw_image_on_dc(dc, bg_s, s_x, s_y, s_w, s_h, bg);
            } else {
                fill_dc_rect(
                    dc,
                    RECT {
                        left: s_x,
                        top: s_y,
                        right: s_x + s_w,
                        bottom: s_y + s_h,
                    },
                    colorref(225, 225, 225),
                );
            }
            if let Some(bg_l) = &st.background_l {
                draw_image_on_dc(dc, bg_l, l_x, l_y, l_w, l_h, bg);
            } else {
                fill_dc_rect(
                    dc,
                    RECT {
                        left: l_x,
                        top: l_y,
                        right: l_x + l_w,
                        bottom: l_y + l_h,
                    },
                    colorref(225, 225, 225),
                );
            }

            let text_h = st.scaled_text_height(dpi);
            let base = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
            for (lay, px, py) in [
                (&st.layout.layout_s, s_x, s_y),
                (&st.layout.layout_l, l_x, l_y),
            ] {
                for (&di, item) in &lay.items {
                    if !item.show {
                        continue;
                    }
                    let rc = RECT {
                        left: px + scale_dpi(item.x, dpi),
                        top: py + scale_dpi(item.y, dpi),
                        right: px + scale_dpi(item.x + item.width, dpi),
                        bottom: py + scale_dpi(item.y, dpi) + text_h,
                    };
                    let lbl = if st.layout.no_label {
                        String::new()
                    } else {
                        st.info
                            .display_text
                            .get(di.ini_key_name())
                            .cloned()
                            .unwrap_or_else(|| di.default_disp_string(true))
                    };
                    let txt = format!("{lbl}{}", di.main_wnd_sample_text());
                    let align = match item.align {
                        SkinAlignment::Right => DT_RIGHT,
                        SkinAlignment::Center => DT_CENTER,
                        SkinAlignment::Left | SkinAlignment::Side => DT_LEFT,
                    };
                    draw_dc_text(dc, font, &txt, rc, st.preview_color_for(di), base | align);
                }
            }
            delete_font(font);
        });
    }

    // --- 2. IDD_PLUGIN_MANAGER_DIALOG ---
    thread_local! {
        static PLUGIN_PTR: RefCell<usize> = const { RefCell::new(0) };
    }

    pub fn show_plugin_manager_dialog(owner: HWND, plugins: &PluginManager) {
        PLUGIN_PTR.with(|p| *p.borrow_mut() = (plugins as *const PluginManager) as usize);
        // SAFETY: Modal dialog runs synchronously while `plugins` borrow stays alive.
        let _ = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_PLUGIN_MANAGER_DIALOG) as *const u16),
                owner,
                Some(plugin_mgr_dlg_proc),
                LPARAM(0),
            )
        };
        PLUGIN_PTR.with(|p| *p.borrow_mut() = 0);
    }

    fn with_plugins<R>(f: impl FnOnce(&PluginManager) -> R) -> Option<R> {
        let ptr = PLUGIN_PTR.with(|p| *p.borrow());
        if ptr == 0 {
            return None;
        }
        // SAFETY: `ptr` is valid for the duration of `show_plugin_manager_dialog`.
        Some(f(unsafe { &*(ptr as *const PluginManager) }))
    }

    unsafe extern "system" fn plugin_mgr_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                make_static_clickable(hwnd, IDC_OPEN_PLUGIN_DIR_STATIC);
                make_static_clickable(hwnd, IDC_PLUGIN_DOWNLOAD_STATIC);
                make_static_clickable(hwnd, IDC_PLUGIN_DEV_GUID_STATIC);
                if let Ok(lv) = unsafe { GetDlgItem(hwnd, i32::from(IDC_LIST1)) } {
                    lv_init_columns(
                        lv,
                        &[
                            (&load_text("IDS_FILE_NAME"), 110),
                            (&load_text("IDS_PLUGIN_NAME"), 110),
                            (&load_text("IDS_STATUS"), 70),
                            (&load_text("IDS_PLUGIN_API_VERSION"), 65),
                            (&load_text("IDS_PLUGIN_AUTHOR"), 80),
                        ],
                    );
                    lv_clear(lv);
                    with_plugins(|pm| {
                        for (idx, p) in pm.plugins.iter().enumerate() {
                            let api = format!("v{}", p.api_version);
                            lv_add_row(
                                lv,
                                idx as i32,
                                &[
                                    &p.file_name,
                                    p.display_name(),
                                    p.state.label(),
                                    &api,
                                    &p.metadata.author,
                                ],
                            );
                        }
                    });
                }
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                match id {
                    IDC_OPTINS_BUTTON => {
                        if let Ok(lv) = unsafe { GetDlgItem(hwnd, i32::from(IDC_LIST1)) } {
                            let sel = unsafe {
                                SendMessageW(
                                    lv,
                                    LVM_GETNEXTITEM,
                                    WPARAM(usize::MAX),
                                    LPARAM(LVNI_SELECTED as isize),
                                )
                            }
                            .0;
                            if sel >= 0 {
                                with_plugins(|pm| {
                                    let _ = pm.show_plugin_options(sel as usize, hwnd.0);
                                });
                            }
                        }
                        1
                    }
                    IDC_PLUGIN_INFO_BUTTON => {
                        if let Ok(lv) = unsafe { GetDlgItem(hwnd, i32::from(IDC_LIST1)) } {
                            let sel = unsafe {
                                SendMessageW(
                                    lv,
                                    LVM_GETNEXTITEM,
                                    WPARAM(usize::MAX),
                                    LPARAM(LVNI_SELECTED as isize),
                                )
                            }
                            .0;
                            if sel >= 0 {
                                with_plugins(|pm| {
                                    if let Some(p) = pm.plugins.get(sel as usize) {
                                        let msg = format!(
                                            "名称: {}\n文件: {}\n状态: {}\nAPI 版本: v{}\n作者: {}\n版本: {}\n描述: {}\n显示项目数: {}",
                                            p.display_name(),
                                            p.file_name,
                                            p.state.label(),
                                            p.api_version,
                                            p.metadata.author,
                                            p.metadata.version,
                                            p.metadata.description,
                                            p.items.len()
                                        );
                                        let m_w = to_wide(&msg);
                                        let t_w = to_wide(&load_text("IDS_PLUGIN_INFO"));
                                        unsafe {
                                            let _ = MessageBoxW(
                                                hwnd,
                                                PCWSTR(m_w.as_ptr()),
                                                PCWSTR(t_w.as_ptr()),
                                                MB_OK | MB_ICONINFORMATION,
                                            );
                                        }
                                    }
                                });
                            }
                        }
                        1
                    }
                    IDC_OPEN_PLUGIN_DIR_STATIC => {
                        let dir = AppConfig::plugins_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        open_url_or_file(&dir.to_string_lossy());
                        1
                    }
                    IDC_PLUGIN_DOWNLOAD_STATIC => {
                        open_url_or_file("https://github.com/zhongyang219/TrafficMonitorPlugins");
                        1
                    }
                    IDC_PLUGIN_DEV_GUID_STATIC => {
                        open_url_or_file("https://github.com/zhongyang219/TrafficMonitor/wiki");
                        1
                    }
                    IDCANCEL | IDOK => {
                        let _ = unsafe { EndDialog(hwnd, IDCANCEL as isize) };
                        1
                    }
                    _ => 0,
                }
            }
            _ => 0,
        }
    }
}

#[cfg(windows)]
pub use win::{show_plugin_manager_dialog, show_skin_dialog};
