#![allow(dead_code)]

//! Win32 resource loaders (icons, bitmaps, menu icons) and common dialogs (`ChooseColorW`, `ChooseFontW`).

use std::ffi::c_void;
use std::sync::Mutex;

use windows::Win32::Foundation::{COLORREF, HMODULE, HWND};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HBITMAP, HGDIOBJ, LOGFONTW, SelectObject,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Controls::Dialogs::{
    CC_FULLOPEN, CC_RGBINIT, CF_EFFECTS, CF_INITTOLOGFONTSTRUCT, CF_SCREENFONTS, CHOOSECOLORW,
    CHOOSEFONTW, ChooseColorW, ChooseFontW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, HICON, HMENU, IMAGE_BITMAP, IMAGE_ICON, LR_DEFAULTCOLOR,
    LR_SHARED, LoadImageW, MENUITEMINFOW, MIIM_BITMAP, SW_SHOWNORMAL, SetMenuItemInfoW,
};
use windows::core::PCWSTR;

use crate::config::FontInfo;
use crate::resource::{
    IDI_NOFITY_ICON, IDI_NOFITY_ICON2, IDI_NOFITY_ICON3, IDI_NOFITY_ICON4, IDI_NOTIFY_ICON5,
    IDR_MAINFRAME,
};

use super::to_wide;

static CUSTOM_COLORS: Mutex<[COLORREF; 16]> = Mutex::new([COLORREF(0x00FF_FFFF); 16]);

pub fn current_module() -> HMODULE {
    // SAFETY: Passing NULL returns the current executable's HMODULE.
    unsafe { GetModuleHandleW(PCWSTR::null()) }.unwrap_or_default()
}

pub fn load_icon_resource(id: u16, cx: i32, cy: i32) -> Option<HICON> {
    let hinst = current_module();
    // SAFETY: Loading icon resource embedded from `assets/TrafficMonitor.rc`.
    let handle = unsafe {
        LoadImageW(
            hinst,
            PCWSTR(usize::from(id) as *const u16),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR | LR_SHARED,
        )
    }
    .ok()?;
    if handle.is_invalid() {
        None
    } else {
        Some(HICON(handle.0))
    }
}

pub fn load_app_icon() -> HICON {
    load_icon_resource(IDR_MAINFRAME, 32, 32).unwrap_or_default()
}

/// Direct port of upstream 5 tray icons + light/dark auto-adaptation.
pub fn load_notify_icon(selected: u8, auto_adapt: bool, is_light_theme: bool) -> HICON {
    let effective_idx = if auto_adapt && (selected == 0 || selected == 4) {
        if is_light_theme { 4 } else { 0 }
    } else {
        selected
    };
    let id = match effective_idx {
        0 => IDI_NOFITY_ICON,
        1 => IDI_NOFITY_ICON2,
        2 => IDI_NOFITY_ICON3,
        3 => IDI_NOFITY_ICON4,
        _ => IDI_NOTIFY_ICON5,
    };
    load_icon_resource(id, 16, 16)
        .or_else(|| load_icon_resource(IDR_MAINFRAME, 16, 16))
        .unwrap_or_default()
}

pub fn load_bitmap_resource(id: u16) -> Option<HBITMAP> {
    let hinst = current_module();
    // SAFETY: Loading bitmap resource embedded from `assets/TrafficMonitor.rc`.
    let handle = unsafe {
        LoadImageW(
            hinst,
            PCWSTR(usize::from(id) as *const u16),
            IMAGE_BITMAP,
            0,
            0,
            LR_DEFAULTCOLOR | LR_SHARED,
        )
    }
    .ok()?;
    if handle.is_invalid() {
        None
    } else {
        Some(HBITMAP(handle.0))
    }
}

/// Converts an `HICON` into a 32-bit ARGB DIB `HBITMAP` suitable for `MENUITEMINFOW::hbmpItem`.
pub fn icon_to_menu_bitmap(hicon: HICON, size: i32) -> Option<HBITMAP> {
    if hicon.0.is_null() || size <= 0 {
        return None;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    // SAFETY: Creating a 32-bit DIB section and drawing the icon onto it with alpha intact.
    unsafe {
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            return None;
        }
        let Ok(hbmp) = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(hdc);
            return None;
        };
        if !bits.is_null() {
            std::ptr::write_bytes(bits.cast::<u8>(), 0, (size * size * 4) as usize);
        }
        let old = SelectObject(hdc, HGDIOBJ(hbmp.0));
        let _ = DrawIconEx(hdc, 0, 0, hicon, size, size, 0, None, DI_NORMAL);
        let _ = SelectObject(hdc, old);
        let _ = DeleteDC(hdc);
        Some(hbmp)
    }
}

/// Attaches a resource icon to a Win32 menu item (leaks small cached menu bitmaps for process lifetime).
pub fn set_menu_item_icon(hmenu: HMENU, item: u32, by_position: bool, icon_id: u16) {
    let Some(hicon) = load_icon_resource(icon_id, 16, 16) else {
        return;
    };
    set_menu_item_hicon(hmenu, item, by_position, hicon);
}

pub fn set_menu_item_hicon(hmenu: HMENU, item: u32, by_position: bool, hicon: HICON) {
    let Some(hbmp) = icon_to_menu_bitmap(hicon, 16) else {
        return;
    };
    let info = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_BITMAP,
        hbmpItem: hbmp,
        ..Default::default()
    };
    // SAFETY: Setting bitmap icon on a valid menu handle.
    let ok = unsafe { SetMenuItemInfoW(hmenu, item, by_position, &info) }.is_ok();
    if !ok {
        // SAFETY: Free bitmap if setting failed.
        let _ = unsafe { DeleteObject(HGDIOBJ(hbmp.0)) };
    }
}

/// Opens the native Win32 color picker dialog (`ChooseColorW`).
pub fn pick_color_dialog(owner: HWND, initial: u32) -> Option<u32> {
    let mut cust = CUSTOM_COLORS
        .lock()
        .map(|g| *g)
        .unwrap_or([COLORREF(0x00FF_FFFF); 16]);
    let mut cc = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: COLORREF(initial),
        lpCustColors: cust.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    // SAFETY: `cc` points to stack-owned `cust` for the duration of `ChooseColorW`.
    let accepted = unsafe { ChooseColorW(&mut cc) }.as_bool();
    if let Ok(mut guard) = CUSTOM_COLORS.lock() {
        *guard = cust;
    }
    accepted.then_some(cc.rgbResult.0)
}

/// Opens the native Win32 font picker dialog (`ChooseFontW`).
pub fn pick_font_dialog(owner: HWND, initial: &FontInfo, dpi: u32) -> Option<FontInfo> {
    let mut lf = LOGFONTW {
        lfHeight: initial.to_lf_height(dpi),
        lfWeight: if initial.bold { 700 } else { 400 },
        lfItalic: u8::from(initial.italic),
        lfUnderline: u8::from(initial.underline),
        lfStrikeOut: u8::from(initial.strike_out),
        ..Default::default()
    };
    for (dst, src) in lf.lfFaceName.iter_mut().zip(initial.name.encode_utf16()) {
        *dst = src;
    }
    let mut cf = CHOOSEFONTW {
        lStructSize: std::mem::size_of::<CHOOSEFONTW>() as u32,
        hwndOwner: owner,
        lpLogFont: &mut lf,
        Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_EFFECTS,
        ..Default::default()
    };
    // SAFETY: `cf` holds a valid stack pointer to `lf` for the duration of `ChooseFontW`.
    if !unsafe { ChooseFontW(&mut cf) }.as_bool() {
        return None;
    }
    let face_len = lf
        .lfFaceName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(lf.lfFaceName.len());
    let name = String::from_utf16_lossy(&lf.lfFaceName[..face_len]);
    let size = (cf.iPointSize / 10).clamp(5, 72);
    Some(FontInfo {
        name: if name.is_empty() {
            initial.name.clone()
        } else {
            name
        },
        size,
        bold: lf.lfWeight >= 600,
        italic: lf.lfItalic != 0,
        underline: lf.lfUnderline != 0,
        strike_out: lf.lfStrikeOut != 0,
    })
}

pub fn copy_text_to_clipboard(owner: HWND, text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let wide = to_wide(text);
    let byte_len = wide.len() * 2;
    // SAFETY: Standard Win32 clipboard sequence with `GlobalAlloc`/`GlobalLock`/`SetClipboardData`.
    unsafe {
        if OpenClipboard(owner).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem);
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), ptr.cast::<u8>(), byte_len);
            let _ = GlobalUnlock(hmem);
            let ok = SetClipboardData(
                CF_UNICODETEXT,
                windows::Win32::Foundation::HANDLE(hmem.0),
            )
            .is_ok();
            let _ = CloseClipboard();
            return ok;
        }
        let _ = CloseClipboard();
        false
    }
}

pub fn open_url_or_file(target: &str) {
    if target.is_empty() {
        return;
    }
    let verb = to_wide("open");
    let file = to_wide(target);
    // SAFETY: Standard `ShellExecuteW` invocation.
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn destroy_icon_safe(hicon: HICON) {
    if !hicon.0.is_null() {
        // SAFETY: Destroying non-shared HICON.
        let _ = unsafe { DestroyIcon(hicon) };
    }
}
