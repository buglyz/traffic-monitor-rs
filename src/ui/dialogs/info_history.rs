//! Direct bindings for upstream:
//! - `IDD_NETWORK_INFO_DIALOG` (`NetworkInfoDlg.cpp`)
//! - `IDD_HISTORY_TRAFFIC_DIALOG` + `IDD_HISTORY_TRAFFIC_LIST_DIALOG` + `IDD_HISTORY_TRAFFIC_CALENDAR_DIALOG`
//! - `IDD_ABOUTBOX` (`AboutDlg.cpp`)

#[cfg(windows)]
mod win {
    use std::cell::RefCell;

    use chrono::{Datelike, Local, NaiveDate};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BITMAP, BeginPaint, BitBlt, ClientToScreen, CreateCompatibleDC, DT_CENTER, DT_SINGLELINE,
        DT_VCENTER, DeleteDC, EndPaint, GetObjectW, InvalidateRect, PAINTSTRUCT, SRCCOPY,
        ScreenToClient, SelectObject,
    };
    use windows::Win32::UI::Controls::{
        NMHDR, TCIF_TEXT, TCITEMW, TCM_ADJUSTRECT, TCM_GETCURSEL, TCM_INSERTITEMW, TCM_SETCURSEL,
        TCN_SELCHANGE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CBN_SELCHANGE, CreateDialogParamW, DialogBoxParamW, EndDialog, GetClientRect, GetDlgItem,
        MoveWindow, SW_HIDE, SW_SHOW, SendMessageW, ShowWindow, WM_COMMAND, WM_INITDIALOG,
        WM_NOTIFY, WM_PAINT,
    };
    use windows::core::{PCWSTR, PWSTR};

    use crate::config::{FontInfo, colorref};
    use crate::i18n::{load_text, translate_dialog};
    use crate::monitor::AdapterSnapshot;
    use crate::monitor::format::{format_bytes, format_link_speed};
    use crate::monitor::history::{DailyTraffic, HistoryViewType, TrafficHistory};
    use crate::resource::{
        IDB_ABOUT_BACKGROUND_HD, IDC_HISTORY_INFO_LIST, IDC_INDEX_STATIC, IDC_INFO_LIST1,
        IDC_MONTH_COMBO, IDC_MUSICPLAYER2_LINK, IDC_NEXT_BUTTON, IDC_OPENHARDWAREMONITOR_LINK,
        IDC_PREVIOUS_BUTTON, IDC_SIMPLENOTEPAD_LINK, IDC_STATIC_COPYRIGHT, IDC_STATIC_GITEE,
        IDC_STATIC_GITHUB, IDC_STATIC_VERSION, IDC_TAB1, IDC_TINYXML2_LINK, IDC_VIEW_SCALE_COMBO,
        IDC_VIEW_TYPE_COMBO, IDC_YEAR_COMBO, IDCANCEL, IDD_ABOUTBOX,
        IDD_HISTORY_TRAFFIC_CALENDAR_DIALOG, IDD_HISTORY_TRAFFIC_DIALOG,
        IDD_HISTORY_TRAFFIC_LIST_DIALOG, IDD_NETWORK_INFO_DIALOG, IDOK,
    };
    use crate::ui::dialogs::helpers::{
        combo_get_sel, combo_reset_and_fill, init_rc_dialog, lv_add_row, lv_clear, lv_init_columns,
        make_static_clickable, set_dlg_text,
    };
    use crate::ui::render::{
        create_font_from_info, delete_font, draw_dc_rect_border, draw_dc_text, fill_dc_rect,
    };
    use crate::win32::{
        current_module, get_window_dpi, load_bitmap_resource, open_url_or_file, to_wide,
    };

    // Exact upstream 5-tier traffic heatmap colors (`CommonData.h` lines 35-39)
    const TRAFFIC_COLOR_BLUE: u32 = colorref(0, 183, 238);
    const TRAFFIC_COLOR_GREEN: u32 = colorref(128, 194, 105);
    const TRAFFIC_COLOR_YELLOW: u32 = colorref(255, 216, 58);
    const TRAFFIC_COLOR_RED: u32 = colorref(255, 95, 74);
    const TRAFFIC_COLOR_DARK_RED: u32 = colorref(166, 19, 0);

    // --- 1. IDD_NETWORK_INFO_DIALOG ---
    struct NetInfoState {
        adapters: Vec<AdapterSnapshot>,
        index: usize,
        elapsed_secs: u64,
    }

    thread_local! {
        static NET_INFO: RefCell<Option<NetInfoState>> = const { RefCell::new(None) };
    }

    pub fn show_network_info_dialog(
        owner: HWND,
        adapters: &[AdapterSnapshot],
        active_luid: Option<u64>,
        elapsed_secs: u64,
    ) {
        let index = active_luid
            .and_then(|l| adapters.iter().position(|a| a.luid == l))
            .unwrap_or(0);
        NET_INFO.with(|s| {
            *s.borrow_mut() = Some(NetInfoState {
                adapters: adapters.to_vec(),
                index,
                elapsed_secs,
            });
        });
        let _ = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_NETWORK_INFO_DIALOG) as *const u16),
                owner,
                Some(net_info_dlg_proc),
                LPARAM(0),
            )
        };
        NET_INFO.with(|s| *s.borrow_mut() = None);
    }

    unsafe extern "system" fn net_info_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                if let Ok(lv) = unsafe { GetDlgItem(hwnd, i32::from(IDC_INFO_LIST1)) } {
                    lv_init_columns(
                        lv,
                        &[
                            (&load_text("IDS_ITEM"), 135),
                            (&load_text("IDS_VALUE"), 240),
                        ],
                    );
                }
                refresh_net_info(hwnd);
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                match id {
                    IDC_PREVIOUS_BUTTON => {
                        NET_INFO.with(|s| {
                            if let Some(st) = s.borrow_mut().as_mut()
                                && !st.adapters.is_empty()
                            {
                                st.index = if st.index == 0 {
                                    st.adapters.len() - 1
                                } else {
                                    st.index - 1
                                };
                            }
                        });
                        refresh_net_info(hwnd);
                        1
                    }
                    IDC_NEXT_BUTTON => {
                        NET_INFO.with(|s| {
                            if let Some(st) = s.borrow_mut().as_mut()
                                && !st.adapters.is_empty()
                            {
                                st.index = (st.index + 1) % st.adapters.len();
                            }
                        });
                        refresh_net_info(hwnd);
                        1
                    }
                    IDOK | IDCANCEL => {
                        let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
                        1
                    }
                    _ => 0,
                }
            }
            _ => 0,
        }
    }

    fn refresh_net_info(hwnd: HWND) {
        let Ok(lv) = (unsafe { GetDlgItem(hwnd, i32::from(IDC_INFO_LIST1)) }) else {
            return;
        };
        lv_clear(lv);
        NET_INFO.with(|s| {
            let Some(st) = s
                .borrow()
                .as_ref()
                .map(|x| (x.adapters.clone(), x.index, x.elapsed_secs))
            else {
                return;
            };
            let (adapters, idx, elapsed) = st;
            if adapters.is_empty() {
                set_dlg_text(hwnd, IDC_INDEX_STATIC, "0 / 0");
                return;
            }
            let a = &adapters[idx.min(adapters.len() - 1)];
            set_dlg_text(
                hwnd,
                IDC_INDEX_STATIC,
                &format!("{} / {}", idx + 1, adapters.len()),
            );

            let h = elapsed / 3600;
            let m = (elapsed % 3600) / 60;
            let sec = elapsed % 60;
            let rows = [
                (load_text("IDS_INTERFACE_NAME"), a.alias.clone()),
                (
                    load_text("IDS_INTERFACE_DESCRIPTION"),
                    a.description.clone(),
                ),
                (load_text("IDS_SPEED"), format_link_speed(a.link_speed_bps)),
                (
                    load_text("IDS_ADAPTER_PHYSICAL_ADDRESS"),
                    if a.mac.is_empty() {
                        "-".to_owned()
                    } else {
                        a.mac.clone()
                    },
                ),
                (
                    load_text("IDS_IP_ADDRESS"),
                    if a.ipv4.is_empty() {
                        "-".to_owned()
                    } else {
                        a.ipv4.clone()
                    },
                ),
                (
                    load_text("IDS_OPERATIONAL_STATUS"),
                    if a.is_up {
                        load_text("IDS_IF_OPER_STATUS_OPERATIONAL")
                    } else {
                        load_text("IDS_IF_OPER_STATUS_DISCONNECTED")
                    },
                ),
                (load_text("IDS_BYTES_RECEIVED"), format_bytes(a.in_octets)),
                (load_text("IDS_BYTES_SENT"), format_bytes(a.out_octets)),
                (
                    load_text("IDS_PROGRAM_ELAPSED_TIME"),
                    format!("{h}小时{m}分{sec}秒"),
                ),
            ];
            for (r, (k, v)) in rows.iter().enumerate() {
                lv_add_row(lv, r as i32, &[k, v]);
            }
        });
    }

    // --- 2. IDD_HISTORY_TRAFFIC_DIALOG (List Tab + Calendar Heatmap Tab) ---
    struct HistoryDlgState {
        history: TrafficHistory,
        pages: [HWND; 2],
        cal_year: i32,
        cal_month: u32,
    }

    thread_local! {
        static HIST_STATE: RefCell<Option<HistoryDlgState>> = const { RefCell::new(None) };
    }

    pub fn show_history_dialog(owner: HWND, history: &TrafficHistory) {
        let today = Local::now().date_naive();
        HIST_STATE.with(|s| {
            *s.borrow_mut() = Some(HistoryDlgState {
                history: history.clone(),
                pages: [HWND::default(); 2],
                cal_year: today.year(),
                cal_month: today.month(),
            });
        });
        let _ = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_HISTORY_TRAFFIC_DIALOG) as *const u16),
                owner,
                Some(history_host_proc),
                LPARAM(0),
            )
        };
        HIST_STATE.with(|s| *s.borrow_mut() = None);
    }

    unsafe extern "system" fn history_host_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                if let Ok(tab) = unsafe { GetDlgItem(hwnd, i32::from(IDC_TAB1)) } {
                    let titles = [load_text("IDS_LIST_VIEW"), load_text("IDS_CALENDAR_VIEW")];
                    for (i, t) in titles.iter().enumerate() {
                        let mut w = to_wide(t);
                        let item = TCITEMW {
                            mask: TCIF_TEXT,
                            pszText: PWSTR(w.as_mut_ptr()),
                            ..Default::default()
                        };
                        let _ = unsafe {
                            SendMessageW(
                                tab,
                                TCM_INSERTITEMW,
                                WPARAM(i),
                                LPARAM((&item as *const TCITEMW) as isize),
                            )
                        };
                    }

                    let hinst = current_module();
                    let p0 = unsafe {
                        CreateDialogParamW(
                            hinst,
                            PCWSTR(usize::from(IDD_HISTORY_TRAFFIC_LIST_DIALOG) as *const u16),
                            hwnd,
                            Some(history_list_proc),
                            LPARAM(0),
                        )
                    }
                    .unwrap_or_default();
                    let p1 = unsafe {
                        CreateDialogParamW(
                            hinst,
                            PCWSTR(usize::from(IDD_HISTORY_TRAFFIC_CALENDAR_DIALOG) as *const u16),
                            hwnd,
                            Some(history_calendar_proc),
                            LPARAM(0),
                        )
                    }
                    .unwrap_or_default();

                    let mut cr = RECT::default();
                    unsafe {
                        let _ = GetClientRect(tab, &mut cr);
                        let _ = SendMessageW(
                            tab,
                            TCM_ADJUSTRECT,
                            WPARAM(0),
                            LPARAM((&mut cr as *mut RECT) as isize),
                        );
                        let mut pt = POINT {
                            x: cr.left,
                            y: cr.top,
                        };
                        let _ = ClientToScreen(tab, &mut pt);
                        let _ = ScreenToClient(hwnd, &mut pt);
                        let w = (cr.right - cr.left).max(100);
                        let h = (cr.bottom - cr.top).max(100);
                        for p in [p0, p1] {
                            if !p.0.is_null() {
                                let _ = MoveWindow(p, pt.x, pt.y, w, h, false);
                            }
                        }
                        let _ = SendMessageW(tab, TCM_SETCURSEL, WPARAM(0), LPARAM(0));
                        let _ = ShowWindow(p0, SW_SHOW);
                        let _ = ShowWindow(p1, SW_HIDE);
                    }
                    HIST_STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.pages = [p0, p1];
                        }
                    });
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
                    HIST_STATE.with(|s| {
                        if let Some(st) = s.borrow().as_ref() {
                            unsafe {
                                let _ = ShowWindow(
                                    st.pages[0],
                                    if sel == 0 { SW_SHOW } else { SW_HIDE },
                                );
                                let _ = ShowWindow(
                                    st.pages[1],
                                    if sel == 1 { SW_SHOW } else { SW_HIDE },
                                );
                            }
                        }
                    });
                    return 1;
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                if id == IDOK || id == IDCANCEL {
                    let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
                    return 1;
                }
                0
            }
            _ => 0,
        }
    }

    unsafe extern "system" fn history_list_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                translate_dialog(hwnd);
                combo_reset_and_fill(
                    hwnd,
                    IDC_VIEW_TYPE_COMBO,
                    &["日视图", "周视图", "月视图", "季视图", "年视图"],
                    0,
                );
                combo_reset_and_fill(hwnd, IDC_VIEW_SCALE_COMBO, &["线性比例", "对数比例"], 0);
                if let Ok(lv) = unsafe { GetDlgItem(hwnd, i32::from(IDC_HISTORY_INFO_LIST)) } {
                    lv_init_columns(
                        lv,
                        &[
                            (&load_text("IDS_DATE"), 100),
                            (&load_text("IDS_UPLOAD"), 85),
                            (&load_text("IDS_DOWNLOAD"), 85),
                            (&load_text("IDS_TRAFFIC_USED"), 90),
                        ],
                    );
                }
                refresh_history_list(hwnd, 0);
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if id == IDC_VIEW_TYPE_COMBO && code == CBN_SELCHANGE {
                    let sel = combo_get_sel(hwnd, IDC_VIEW_TYPE_COMBO);
                    refresh_history_list(hwnd, sel);
                    return 1;
                }
                0
            }
            _ => 0,
        }
    }

    fn refresh_history_list(hwnd: HWND, view_idx: usize) {
        let Ok(lv) = (unsafe { GetDlgItem(hwnd, i32::from(IDC_HISTORY_INFO_LIST)) }) else {
            return;
        };
        lv_clear(lv);
        let group = match view_idx {
            1 => HistoryViewType::Week,
            2 => HistoryViewType::Month,
            3 => HistoryViewType::Quarter,
            4 => HistoryViewType::Year,
            _ => HistoryViewType::Day,
        };
        HIST_STATE.with(|s| {
            let Some(st) = s.borrow().as_ref().map(|x| x.history.clone()) else {
                return;
            };
            let rows = st.grouped(group, 365);
            for (i, (label, d)) in rows.iter().enumerate() {
                lv_add_row(
                    lv,
                    i as i32,
                    &[
                        label,
                        &format_bytes(d.upload_bytes),
                        &format_bytes(d.download_bytes),
                        &format_bytes(d.total_bytes()),
                    ],
                );
            }
        });
    }

    unsafe extern "system" fn history_calendar_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                translate_dialog(hwnd);
                let today = Local::now().date_naive();
                let cur_y = today.year();
                let years: Vec<String> = ((cur_y - 5)..=cur_y).map(|y| y.to_string()).collect();
                let y_refs: Vec<&str> = years.iter().map(String::as_str).collect();
                combo_reset_and_fill(hwnd, IDC_YEAR_COMBO, &y_refs, years.len() - 1);
                let months = [
                    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
                ];
                combo_reset_and_fill(hwnd, IDC_MONTH_COMBO, &months, (today.month() - 1) as usize);
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                let mut changed = false;
                if (id == IDC_YEAR_COMBO || id == IDC_MONTH_COMBO) && code == CBN_SELCHANGE {
                    let cur_y = Local::now().date_naive().year();
                    let yi = combo_get_sel(hwnd, IDC_YEAR_COMBO) as i32;
                    let mi = (combo_get_sel(hwnd, IDC_MONTH_COMBO) as u32 + 1).clamp(1, 12);
                    HIST_STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.cal_year = (cur_y - 5) + yi;
                            st.cal_month = mi;
                        }
                    });
                    changed = true;
                } else if id == IDC_PREVIOUS_BUTTON {
                    HIST_STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            if st.cal_month == 1 {
                                st.cal_year -= 1;
                                st.cal_month = 12;
                            } else {
                                st.cal_month -= 1;
                            }
                        }
                    });
                    changed = true;
                } else if id == IDC_NEXT_BUTTON {
                    HIST_STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            if st.cal_month == 12 {
                                st.cal_year += 1;
                                st.cal_month = 1;
                            } else {
                                st.cal_month += 1;
                            }
                        }
                    });
                    changed = true;
                }
                if changed {
                    let _ = unsafe { InvalidateRect(hwnd, None, true) };
                    return 1;
                }
                0
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = unsafe { BeginPaint(hwnd, &mut ps) };
                draw_calendar_grid(hwnd, dc);
                unsafe {
                    let _ = EndPaint(hwnd, &ps);
                }
                1
            }
            _ => 0,
        }
    }

    /// Direct port of `CHistoryTrafficCalendarDlg::OnPaint` using exact 5-tier traffic heatmap colors.
    fn draw_calendar_grid(hwnd: HWND, dc: windows::Win32::Graphics::Gdi::HDC) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
        }
        let dpi = get_window_dpi(hwnd);
        let top_offset = (36 * dpi) / 96;
        let pad = (8 * dpi) / 96;
        let grid_w = (rc.right - rc.left - pad * 2).max(70);
        let grid_h = (rc.bottom - rc.top - top_offset - pad).max(60);
        let cell_w = grid_w / 7;
        let header_h = (20 * dpi) / 96;
        let cell_h = ((grid_h - header_h) / 6).max(16);

        let font = create_font_from_info(
            &FontInfo {
                name: "微软雅黑".to_owned(),
                size: 8,
                ..FontInfo::default()
            },
            dpi,
        );
        let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE;

        let weekdays = [
            load_text("IDS_SUNDAY"),
            load_text("IDS_MONDAY"),
            load_text("IDS_TUESDAY"),
            load_text("IDS_WEDNESDAY"),
            load_text("IDS_THURSDAY"),
            load_text("IDS_FRIDAY"),
            load_text("IDS_SATURDAY"),
        ];
        for (i, wd) in weekdays.iter().enumerate() {
            let r = RECT {
                left: pad + (i as i32) * cell_w,
                top: top_offset,
                right: pad + ((i as i32) + 1) * cell_w,
                bottom: top_offset + header_h,
            };
            fill_dc_rect(dc, r, colorref(235, 238, 242));
            draw_dc_text(dc, font, wd, r, colorref(40, 40, 40), flags);
        }

        HIST_STATE.with(|s| {
            let Some((history, year, month)) = s
                .borrow()
                .as_ref()
                .map(|x| (x.history.clone(), x.cal_year, x.cal_month))
            else {
                return;
            };
            let Some(first_day) = NaiveDate::from_ymd_opt(year, month, 1) else {
                return;
            };
            let start_col = first_day.weekday().num_days_from_sunday() as i32;
            let days_in_month = days_in_ym(year, month);

            for day in 1..=days_in_month {
                let slot = start_col + (day as i32 - 1);
                let col = slot % 7;
                let row = slot / 7;
                let cell = RECT {
                    left: pad + col * cell_w,
                    top: top_offset + header_h + row * cell_h,
                    right: pad + (col + 1) * cell_w,
                    bottom: top_offset + header_h + (row + 1) * cell_h,
                };
                let date_key = format!("{year:04}-{month:02}-{day:02}");
                let daily: DailyTraffic = history.daily.get(&date_key).cloned().unwrap_or_default();
                let mb = daily.total_bytes() / (1024 * 1024);
                let bg = if daily.total_bytes() == 0 {
                    colorref(255, 255, 255)
                } else if mb < 128 {
                    TRAFFIC_COLOR_BLUE
                } else if mb < 512 {
                    TRAFFIC_COLOR_GREEN
                } else if mb < 2048 {
                    TRAFFIC_COLOR_YELLOW
                } else if mb < 8192 {
                    TRAFFIC_COLOR_RED
                } else {
                    TRAFFIC_COLOR_DARK_RED
                };
                fill_dc_rect(dc, cell, bg);
                draw_dc_rect_border(dc, cell, colorref(220, 220, 220));
                let fg = if daily.total_bytes() > 0 && mb >= 2048 {
                    colorref(255, 255, 255)
                } else {
                    colorref(20, 20, 20)
                };
                let text = if daily.total_bytes() > 0 {
                    format!("{day} ({})", format_bytes(daily.total_bytes()))
                } else {
                    day.to_string()
                };
                draw_dc_text(dc, font, &text, cell, fg, flags);
            }
        });
        delete_font(font);
    }

    fn days_in_ym(year: i32, month: u32) -> u32 {
        let next = if month == 12 {
            NaiveDate::from_ymd_opt(year + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(year, month + 1, 1)
        };
        let first = NaiveDate::from_ymd_opt(year, month, 1);
        match (first, next) {
            (Some(a), Some(b)) => (b - a).num_days().clamp(28, 31) as u32,
            _ => 30,
        }
    }

    // --- 3. IDD_ABOUTBOX ---
    pub fn show_about_dialog(owner: HWND) {
        let _ = unsafe {
            DialogBoxParamW(
                current_module(),
                PCWSTR(usize::from(IDD_ABOUTBOX) as *const u16),
                owner,
                Some(about_dlg_proc),
                LPARAM(0),
            )
        };
    }

    unsafe extern "system" fn about_dlg_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> isize {
        match msg {
            WM_INITDIALOG => {
                init_rc_dialog(hwnd);
                set_dlg_text(
                    hwnd,
                    IDC_STATIC_VERSION,
                    "TrafficMonitor (Rust Edition) V1.85.1-rs",
                );
                set_dlg_text(
                    hwnd,
                    IDC_STATIC_COPYRIGHT,
                    "Direct Rust port of zhongyang219/TrafficMonitor (MIT)",
                );
                make_static_clickable(hwnd, IDC_STATIC_GITHUB);
                make_static_clickable(hwnd, IDC_STATIC_GITEE);
                make_static_clickable(hwnd, IDC_OPENHARDWAREMONITOR_LINK);
                make_static_clickable(hwnd, IDC_TINYXML2_LINK);
                make_static_clickable(hwnd, IDC_MUSICPLAYER2_LINK);
                make_static_clickable(hwnd, IDC_SIMPLENOTEPAD_LINK);
                1
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = unsafe { BeginPaint(hwnd, &mut ps) };
                if let Some(hbmp) = load_bitmap_resource(IDB_ABOUT_BACKGROUND_HD) {
                    let mut bm = BITMAP::default();
                    unsafe {
                        let _ = GetObjectW(
                            hbmp,
                            std::mem::size_of::<BITMAP>() as i32,
                            Some((&mut bm as *mut BITMAP).cast()),
                        );
                        let mem = CreateCompatibleDC(dc);
                        let old = SelectObject(mem, hbmp);
                        let mut cr = RECT::default();
                        let _ = GetClientRect(hwnd, &mut cr);
                        let _ = BitBlt(dc, 0, 0, cr.right, bm.bmHeight.min(72), mem, 0, 0, SRCCOPY);
                        SelectObject(mem, old);
                        let _ = DeleteDC(mem);
                    }
                }
                unsafe {
                    let _ = EndPaint(hwnd, &ps);
                }
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                match id {
                    IDC_STATIC_GITHUB => {
                        open_url_or_file("https://github.com/zhongyang219/TrafficMonitor");
                        1
                    }
                    IDC_STATIC_GITEE => {
                        open_url_or_file("https://gitee.com/zhongyang219/TrafficMonitor");
                        1
                    }
                    IDC_OPENHARDWAREMONITOR_LINK => {
                        open_url_or_file(
                            "https://github.com/LibreHardwareMonitor/LibreHardwareMonitor",
                        );
                        1
                    }
                    IDC_TINYXML2_LINK => {
                        open_url_or_file("https://github.com/leethomason/tinyxml2");
                        1
                    }
                    IDC_MUSICPLAYER2_LINK => {
                        open_url_or_file("https://github.com/zhongyang219/MusicPlayer2");
                        1
                    }
                    IDC_SIMPLENOTEPAD_LINK => {
                        open_url_or_file("https://github.com/zhongyang219/SimpleNotePad");
                        1
                    }
                    IDOK | IDCANCEL => {
                        let _ = unsafe { EndDialog(hwnd, IDOK as isize) };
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
pub use win::{show_about_dialog, show_history_dialog, show_network_info_dialog};
