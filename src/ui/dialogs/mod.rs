//! Native Win32 RC dialog bindings — 1:1 port of upstream `TrafficMonitor.rc` dialogs.

pub mod info_history;
pub mod options;
pub mod skin_plugin;
pub mod sub_dialogs;
pub mod taskbar_settings;

#[cfg(windows)]
#[allow(dead_code)]
pub mod helpers {
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, HBRUSH, InvalidateRect};
    use windows::Win32::UI::Controls::{
        LVCF_FMT, LVCF_TEXT, LVCF_WIDTH, LVCFMT_LEFT, LVCOLUMNW, LVIF_TEXT, LVITEMW,
        LVM_DELETEALLITEMS, LVM_INSERTCOLUMNW, LVM_INSERTITEMW, LVM_SETEXTENDEDLISTVIEWSTYLE,
        LVM_SETITEMTEXTW, LVS_EX_FULLROWSELECT, LVS_EX_GRIDLINES, SetScrollInfo,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BM_GETCHECK, BM_SETCHECK, CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL,
        GetClientRect, GetDlgItem, GetWindowTextW, ICON_BIG, ICON_SMALL, SB_LINEDOWN, SB_LINEUP,
        SB_PAGEDOWN, SB_PAGEUP, SB_THUMBPOSITION, SB_THUMBTRACK, SB_VERT, SCROLLINFO, SIF_ALL,
        SIF_POS, ScrollWindow, SendDlgItemMessageW, SendMessageW, SetWindowTextW, WM_SETICON,
    };
    use windows::core::PWSTR;

    use crate::i18n::translate_dialog;
    use crate::win32::{load_app_icon, to_wide};

    pub const BST_UNCHECKED_U: usize = 0;
    pub const BST_CHECKED_U: usize = 1;

    /// Translate all `TXT_*` strings and set the official TrafficMonitor window icon.
    pub fn init_rc_dialog(hwnd: HWND) {
        translate_dialog(hwnd);
        let icon = load_app_icon();
        if !icon.0.is_null() {
            // SAFETY: Setting dialog titlebar icons.
            unsafe {
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL as usize),
                    LPARAM(icon.0 as isize),
                );
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_BIG as usize),
                    LPARAM(icon.0 as isize),
                );
            }
        }
    }

    pub fn set_check(dlg: HWND, id: u16, checked: bool) {
        let state = if checked {
            BST_CHECKED_U
        } else {
            BST_UNCHECKED_U
        };
        // SAFETY: Sending BM_SETCHECK to dialog checkbox/radio control.
        unsafe {
            let _ = SendDlgItemMessageW(dlg, i32::from(id), BM_SETCHECK, WPARAM(state), LPARAM(0));
        }
    }

    pub fn get_check(dlg: HWND, id: u16) -> bool {
        // SAFETY: Querying BM_GETCHECK on dialog checkbox/radio control.
        let res =
            unsafe { SendDlgItemMessageW(dlg, i32::from(id), BM_GETCHECK, WPARAM(0), LPARAM(0)) };
        res.0 as usize == BST_CHECKED_U
    }

    pub fn set_dlg_text(dlg: HWND, id: u16, text: &str) {
        let Ok(ctrl) = (unsafe { GetDlgItem(dlg, i32::from(id)) }) else {
            return;
        };
        let wide = to_wide(text);
        // SAFETY: Valid dialog child control handle.
        let _ = unsafe { SetWindowTextW(ctrl, windows::core::PCWSTR(wide.as_ptr())) };
    }

    pub fn get_dlg_text(dlg: HWND, id: u16) -> String {
        let Ok(ctrl) = (unsafe { GetDlgItem(dlg, i32::from(id)) }) else {
            return String::new();
        };
        let mut buf = [0u16; 512];
        // SAFETY: Reading control text into stack buffer.
        let len = unsafe { GetWindowTextW(ctrl, &mut buf) };
        if len <= 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..len as usize])
        }
    }

    pub fn get_dlg_i32(dlg: HWND, id: u16, default: i32) -> i32 {
        get_dlg_text(dlg, id)
            .trim()
            .parse::<i32>()
            .unwrap_or(default)
    }

    pub fn enable_dlg_item(dlg: HWND, id: u16, enable: bool) {
        if let Ok(ctrl) = unsafe { GetDlgItem(dlg, i32::from(id)) } {
            // SAFETY: Enabling or disabling a child control.
            let _ =
                unsafe { windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(ctrl, enable) };
        }
    }

    pub fn combo_reset_and_fill(dlg: HWND, id: u16, items: &[&str], selected: usize) {
        // SAFETY: Standard Win32 ComboBox population.
        unsafe {
            let _ = SendDlgItemMessageW(dlg, i32::from(id), CB_RESETCONTENT, WPARAM(0), LPARAM(0));
            for item in items {
                let w = to_wide(item);
                let _ = SendDlgItemMessageW(
                    dlg,
                    i32::from(id),
                    CB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(w.as_ptr() as isize),
                );
            }
            let _ = SendDlgItemMessageW(
                dlg,
                i32::from(id),
                CB_SETCURSEL,
                WPARAM(selected),
                LPARAM(0),
            );
        }
    }

    pub fn combo_get_sel(dlg: HWND, id: u16) -> usize {
        // SAFETY: Querying ComboBox current selection.
        let res =
            unsafe { SendDlgItemMessageW(dlg, i32::from(id), CB_GETCURSEL, WPARAM(0), LPARAM(0)) };
        res.0.max(0) as usize
    }

    pub fn lv_init_columns(lv: HWND, cols: &[(&str, i32)]) {
        // SAFETY: Configuring SysListView32 extended styles and columns.
        unsafe {
            let ex = LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES;
            let _ = SendMessageW(
                lv,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                WPARAM(ex as usize),
                LPARAM(ex as isize),
            );
            for (idx, (title, width)) in cols.iter().enumerate() {
                let mut w = to_wide(title);
                let col = LVCOLUMNW {
                    mask: LVCF_FMT | LVCF_WIDTH | LVCF_TEXT,
                    fmt: LVCFMT_LEFT,
                    cx: *width,
                    pszText: PWSTR(w.as_mut_ptr()),
                    ..Default::default()
                };
                let _ = SendMessageW(
                    lv,
                    LVM_INSERTCOLUMNW,
                    WPARAM(idx),
                    LPARAM((&col as *const LVCOLUMNW) as isize),
                );
            }
        }
    }

    pub fn lv_clear(lv: HWND) {
        // SAFETY: Clearing all rows in SysListView32.
        let _ = unsafe { SendMessageW(lv, LVM_DELETEALLITEMS, WPARAM(0), LPARAM(0)) };
    }

    pub fn lv_add_row(lv: HWND, row: i32, cells: &[&str]) {
        let Some(first) = cells.first() else {
            return;
        };
        let mut w0 = to_wide(first);
        let item = LVITEMW {
            mask: LVIF_TEXT,
            iItem: row,
            iSubItem: 0,
            pszText: PWSTR(w0.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: Inserting row and sub-items into valid SysListView32.
        unsafe {
            let inserted = SendMessageW(
                lv,
                LVM_INSERTITEMW,
                WPARAM(0),
                LPARAM((&item as *const LVITEMW) as isize),
            )
            .0 as i32;
            for (sub, text) in cells.iter().enumerate().skip(1) {
                let mut ws = to_wide(text);
                let sub_item = LVITEMW {
                    mask: LVIF_TEXT,
                    iItem: inserted,
                    iSubItem: sub as i32,
                    pszText: PWSTR(ws.as_mut_ptr()),
                    ..Default::default()
                };
                let _ = SendMessageW(
                    lv,
                    LVM_SETITEMTEXTW,
                    WPARAM(inserted as usize),
                    LPARAM((&sub_item as *const LVITEMW) as isize),
                );
            }
        }
    }

    /// Enable vertical scrolling on tall child tab dialogs (`IDD_TASKBAR_SETTINGS_DIALOG` / `IDD_GENERAL_SETTINGS_DIALOG`).
    pub fn setup_vertical_scroll(hwnd: HWND, content_height: i32) {
        let mut rc = RECT::default();
        // SAFETY: Querying visible client area height.
        let _ = unsafe { GetClientRect(hwnd, &mut rc) };
        let page = (rc.bottom - rc.top).max(1);
        let max_v = content_height.max(page);
        let si = SCROLLINFO {
            cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
            fMask: SIF_ALL,
            nMin: 0,
            nMax: max_v,
            nPage: page as u32,
            nPos: 0,
            ..Default::default()
        };
        // SAFETY: Configuring vertical scroll range.
        unsafe {
            SetScrollInfo(hwnd, SB_VERT, &si, true);
        }
    }

    pub fn handle_vscroll(hwnd: HWND, wparam: WPARAM, current_pos: &mut i32, content_height: i32) {
        let mut rc = RECT::default();
        // SAFETY: Getting client height to clamp scroll position.
        let _ = unsafe { GetClientRect(hwnd, &mut rc) };
        let page = (rc.bottom - rc.top).max(1);
        let max_pos = (content_height - page).max(0);
        let code = (wparam.0 & 0xFFFF) as u32;
        let thumb = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
        let new_pos = match code {
            x if x == SB_LINEUP.0 as u32 => (*current_pos - 24).max(0),
            x if x == SB_LINEDOWN.0 as u32 => (*current_pos + 24).min(max_pos),
            x if x == SB_PAGEUP.0 as u32 => (*current_pos - page).max(0),
            x if x == SB_PAGEDOWN.0 as u32 => (*current_pos + page).min(max_pos),
            x if x == SB_THUMBTRACK.0 as u32 || x == SB_THUMBPOSITION.0 as u32 => {
                thumb.clamp(0, max_pos)
            }
            _ => return,
        };
        apply_scroll_pos(hwnd, current_pos, new_pos);
    }

    pub fn handle_mousewheel_scroll(
        hwnd: HWND,
        wparam: WPARAM,
        current_pos: &mut i32,
        content_height: i32,
    ) {
        let mut rc = RECT::default();
        // SAFETY: Getting client height.
        let _ = unsafe { GetClientRect(hwnd, &mut rc) };
        let page = (rc.bottom - rc.top).max(1);
        let max_pos = (content_height - page).max(0);
        let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
        let step = if delta > 0 { -40 } else { 40 };
        let new_pos = (*current_pos + step).clamp(0, max_pos);
        apply_scroll_pos(hwnd, current_pos, new_pos);
    }

    fn apply_scroll_pos(hwnd: HWND, current_pos: &mut i32, new_pos: i32) {
        let dy = *current_pos - new_pos;
        if dy == 0 {
            return;
        }
        *current_pos = new_pos;
        let si = SCROLLINFO {
            cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
            fMask: SIF_POS,
            nPos: new_pos,
            ..Default::default()
        };
        // SAFETY: Scrolling child controls smoothly and updating thumb.
        unsafe {
            SetScrollInfo(hwnd, SB_VERT, &si, true);
            let _ = ScrollWindow(hwnd, 0, dy, None, None);
        }
    }

    /// Make a static color-swatch control clickable (`SS_NOTIFY = 0x0100`).
    pub fn make_static_clickable(dlg: HWND, id: u16) {
        use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetWindowLongW, SetWindowLongW};
        const SS_NOTIFY: u32 = 0x0100;
        if let Ok(ctrl) = unsafe { GetDlgItem(dlg, i32::from(id)) } {
            // SAFETY: Adding SS_NOTIFY so clicking the color box sends STN_CLICKED via WM_COMMAND.
            unsafe {
                let st = GetWindowLongW(ctrl, GWL_STYLE) as u32;
                SetWindowLongW(ctrl, GWL_STYLE, (st | SS_NOTIFY) as i32);
            }
        }
    }

    pub fn replace_color_brush(slot: &mut HBRUSH, colorref: u32) -> HBRUSH {
        if !slot.0.is_null() {
            // SAFETY: Deleting previously allocated solid brush.
            let _ = unsafe { DeleteObject(*slot) };
        }
        // SAFETY: Creating new solid brush for swatch rendering.
        let b = unsafe { CreateSolidBrush(COLORREF(colorref)) };
        *slot = b;
        b
    }

    pub fn invalidate_dlg_item(dlg: HWND, id: u16) {
        if let Ok(ctrl) = unsafe { GetDlgItem(dlg, i32::from(id)) } {
            // SAFETY: Repainting updated color swatch control.
            let _ = unsafe { InvalidateRect(ctrl, None, true) };
        }
    }

    /// Column index constants matching upstream `CBaseDialog::CtrlTextInfo::Col`.
    pub const COL_L4: i32 = -4;
    pub const COL_L3: i32 = -3;
    pub const COL_L2: i32 = -2;
    pub const COL_L1: i32 = -1;
    pub const COL_C0: i32 = 0;
    pub const COL_R1: i32 = 1;
    pub const COL_R2: i32 = 2;
    pub const COL_R3: i32 = 3;

    /// Direct port of `CBaseDialog::RepositionTextBasedControls` from `BaseDialog.cpp`.
    /// Automatically expands translated labels and shifts sibling controls so no text clips.
    pub fn reposition_text_based_controls(dlg: HWND, items: &[(i32, u16, i32)]) {
        use std::collections::BTreeMap;
        use windows::Win32::Foundation::POINT;
        use windows::Win32::Graphics::Gdi::{
            DT_CALCRECT, DrawTextW, GetDC, HFONT, ReleaseDC, ScreenToClient, SelectObject,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowRect, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WM_GETFONT,
        };

        let dpi = crate::win32::get_window_dpi(dlg);
        let center_min_width = (24 * dpi) / 96;

        // SAFETY: Querying dialog font and measuring text extents on dialog DC.
        let dc = unsafe { GetDC(dlg) };
        if dc.is_invalid() {
            return;
        }
        let raw_font = unsafe { SendMessageW(dlg, WM_GETFONT, WPARAM(0), LPARAM(0)) }.0;
        let hfont = HFONT(raw_font as *mut _);
        let old_font = if !hfont.0.is_null() {
            Some(unsafe { SelectObject(dc, hfont) })
        } else {
            None
        };

        let mut col_info: BTreeMap<i32, (i32, i32)> = BTreeMap::new();
        let mut items_info: Vec<(i32, HWND, RECT)> = Vec::with_capacity(items.len());
        let mut center_left = 0i32;
        let mut center_right = i32::MAX;

        for &(col, id, ext_w_96) in items {
            let Ok(ctrl) = (unsafe { GetDlgItem(dlg, i32::from(id)) }) else {
                continue;
            };
            let mut wr = RECT::default();
            if unsafe { GetWindowRect(ctrl, &mut wr) }.is_err() {
                continue;
            }
            let mut tl = POINT {
                x: wr.left,
                y: wr.top,
            };
            let mut br = POINT {
                x: wr.right,
                y: wr.bottom,
            };
            unsafe {
                let _ = ScreenToClient(dlg, &mut tl);
                let _ = ScreenToClient(dlg, &mut br);
            }
            let rect = RECT {
                left: tl.x,
                top: tl.y,
                right: br.x,
                bottom: br.y,
            };
            let mut buf = [0u16; 256];
            let len = unsafe { GetWindowTextW(ctrl, &mut buf) };
            let text_w = if len > 0 {
                let mut tr = RECT::default();
                let _ = unsafe { DrawTextW(dc, &mut buf[..len as usize], &mut tr, DT_CALCRECT) };
                tr.right - tr.left
            } else {
                0
            };
            let ext_px = (ext_w_96 * dpi) / 96;
            let dx = (text_w + ext_px - (rect.right - rect.left)).max(0);
            let entry = col_info.entry(col).or_insert((0, 0));
            if entry.0 < dx {
                entry.0 = dx;
            }
            if col < 0 && center_left < rect.right {
                center_left = rect.right;
            }
            if col > 0 && center_right > rect.left {
                center_right = rect.left;
            }
            if col == 0 {
                if center_left < rect.left {
                    center_left = rect.left;
                }
                if center_right > rect.right {
                    center_right = rect.right;
                }
            }
            items_info.push((col, ctrl, rect));
        }

        if let Some(old) = old_font {
            unsafe {
                SelectObject(dc, old);
            }
        }
        let _ = unsafe { ReleaseDC(dlg, dc) };

        if center_right == i32::MAX {
            let mut cr = RECT::default();
            let _ = unsafe { GetClientRect(dlg, &mut cr) };
            center_right = cr.right - cr.left;
        }

        let mut dx_sum_left = 0i32;
        let mut dx_sum_right = 0i32;
        for (&col, val) in &mut col_info {
            if col < 0 {
                val.1 = dx_sum_left;
                dx_sum_left += val.0;
            } else if col > 0 {
                val.1 = dx_sum_right;
                dx_sum_right += val.0;
            }
        }

        let mut scale = 1.0f32;
        let total_dx = dx_sum_left + dx_sum_right;
        if total_dx > 0 && (center_right - center_left - total_dx) < center_min_width {
            let avail = (center_right - center_left - center_min_width).max(0);
            scale = (avail as f32) / (total_dx as f32);
            dx_sum_left = (dx_sum_left as f32 * scale + 0.5) as i32;
            dx_sum_right = (dx_sum_right as f32 * scale + 0.5) as i32;
        }

        for (col, ctrl, rect) in items_info {
            let (raw_dx, raw_sum) = col_info.get(&col).copied().unwrap_or((0, 0));
            let dx = (raw_dx as f32 * scale + 0.5) as i32;
            let sum_dx = (raw_sum as f32 * scale + 0.5) as i32;
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            let (nx, nw) = if col < 0 {
                (rect.left + sum_dx, w + dx)
            } else if col > 0 {
                (rect.left + sum_dx - dx_sum_right, w + dx)
            } else {
                (
                    rect.left + dx_sum_left,
                    (w - dx_sum_left - dx_sum_right).max(16),
                )
            };
            // SAFETY: Repositioning child control inside valid dialog HWND.
            let _ = unsafe {
                SetWindowPos(
                    ctrl,
                    HWND::default(),
                    nx,
                    rect.top,
                    nw.max(8),
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
        }
    }
}

#[cfg(windows)]
pub use info_history::{show_about_dialog, show_history_dialog, show_network_info_dialog};
#[cfg(windows)]
pub use options::show_options_dialog;
#[cfg(windows)]
pub use skin_plugin::{show_plugin_manager_dialog, show_skin_dialog};
#[cfg(windows)]
pub use sub_dialogs::{show_icon_select_dialog, show_set_item_order_dialog};
