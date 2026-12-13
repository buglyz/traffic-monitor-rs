//! Direct port of upstream `StrTable.cpp` and `Common.cpp` menu/dialog translation.
//!
//! Loads `[general]`, `[text]`, and `[menu]` tables from embedded `Simplified_Chinese.ini`
//! and `English.ini` (and optional external `language/*.ini` overrides).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetMenuItemCount, GetMenuItemID, GetMenuStringW, GetSubMenu, GetWindowTextW,
    HMENU, LoadMenuW, MF_BYPOSITION, MF_STRING, ModifyMenuW, SetWindowTextW,
};
use windows::core::PCWSTR;

use crate::win32::{current_module, to_wide};

const EMBEDDED_ZH_CN: &str = include_str!("../assets/language/Simplified_Chinese.ini");
const EMBEDDED_EN_US: &str = include_str!("../assets/language/English.ini");

#[derive(Debug, Clone, Default)]
pub struct LanguageInfo {
    pub display_name: String,
    pub bcp_47: String,
    pub default_font_name: String,
    pub translator: String,
    pub translator_url: String,
}

#[derive(Debug, Default)]
struct StringTables {
    info: LanguageInfo,
    text: HashMap<String, String>,
    menu: HashMap<String, String>,
    available: Vec<LanguageInfo>,
}

static STR_TABLE: OnceLock<RwLock<StringTables>> = OnceLock::new();

fn tables() -> &'static RwLock<StringTables> {
    STR_TABLE.get_or_init(|| {
        let mut st = StringTables::default();
        // Base fallback: English, then Simplified Chinese (matches upstream default + active zh-CN)
        st.load_ini_str(EMBEDDED_EN_US, false);
        let en_info = parse_language_info(EMBEDDED_EN_US);
        st.load_ini_str(EMBEDDED_ZH_CN, true);
        let zh_info = parse_language_info(EMBEDDED_ZH_CN);
        st.available.push(zh_info);
        st.available.push(en_info);
        RwLock::new(st)
    })
}

impl StringTables {
    fn load_ini_str(&mut self, content: &str, update_info: bool) {
        let mut section = String::new();
        for raw in content.lines() {
            let line = raw.trim().trim_start_matches('\u{feff}');
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_ascii_lowercase();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim().to_string();
            let val = unquote_ini_value(v.trim());
            match section.as_str() {
                "general" if update_info => match key.as_str() {
                    "DISPLAY_NAME" => self.info.display_name = val,
                    "BCP_47" => self.info.bcp_47 = val,
                    "DEFAULT_FONT" => self.info.default_font_name = val,
                    "TRANSLATOR" => self.info.translator = val,
                    "TRANSLATOR_URL" => self.info.translator_url = val,
                    _ => {}
                },
                "text" => {
                    self.text.insert(key, val);
                }
                "menu" => {
                    self.menu.insert(key, val);
                }
                _ => {}
            }
        }
    }
}

fn parse_language_info(content: &str) -> LanguageInfo {
    let mut info = LanguageInfo {
        default_font_name: "微软雅黑".to_string(),
        ..LanguageInfo::default()
    };
    let mut in_general = false;
    for raw in content.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_general = line[1..line.len() - 1].eq_ignore_ascii_case("general");
            continue;
        }
        if !in_general {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let val = unquote_ini_value(v.trim());
            match k.trim() {
                "DISPLAY_NAME" => info.display_name = val,
                "BCP_47" => info.bcp_47 = val,
                "DEFAULT_FONT" => info.default_font_name = val,
                "TRANSLATOR" => info.translator = val,
                "TRANSLATOR_URL" => info.translator_url = val,
                _ => {}
            }
        }
    }
    info
}

fn unquote_ini_value(raw: &str) -> String {
    let stripped = if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        &raw[1..raw.len() - 1]
    } else {
        raw
    };
    stripped
        .replace("\\r\\n", "\r\n")
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\"", "\"")
}

/// Initializes language tables with optional external `language/` directory and preferred BCP-47 tag.
pub fn init_language(language_dir: &Path, preferred_bcp47: &str) {
    let Ok(mut guard) = tables().write() else {
        return;
    };
    guard.text.clear();
    guard.menu.clear();
    guard.available.clear();

    // Always load English as base fallback
    guard.load_ini_str(EMBEDDED_EN_US, true);
    let en_info = parse_language_info(EMBEDDED_EN_US);
    let zh_info = parse_language_info(EMBEDDED_ZH_CN);
    guard.available.push(zh_info);
    guard.available.push(en_info);

    let want_en =
        preferred_bcp47.eq_ignore_ascii_case("en-US") || preferred_bcp47.eq_ignore_ascii_case("en");
    if !want_en {
        guard.load_ini_str(EMBEDDED_ZH_CN, true);
    }

    if let Ok(entries) = std::fs::read_dir(language_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("ini") {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(&path) {
                let info = parse_language_info(&content);
                if !info.bcp_47.is_empty()
                    && !guard
                        .available
                        .iter()
                        .any(|x| x.bcp_47.eq_ignore_ascii_case(&info.bcp_47))
                {
                    guard.available.push(info.clone());
                }
                if !preferred_bcp47.is_empty() && info.bcp_47.eq_ignore_ascii_case(preferred_bcp47)
                {
                    guard.load_ini_str(&content, true);
                }
            }
        }
    }
}

pub fn available_languages() -> Vec<LanguageInfo> {
    tables()
        .read()
        .map(|g| g.available.clone())
        .unwrap_or_default()
}

#[allow(dead_code)]
pub fn current_language_info() -> LanguageInfo {
    tables().read().map(|g| g.info.clone()).unwrap_or_default()
}

pub fn load_text(key: &str) -> String {
    tables()
        .read()
        .ok()
        .and_then(|g| g.text.get(key).cloned())
        .unwrap_or_else(|| key.to_string())
}

pub fn load_menu_text(key: &str) -> String {
    tables()
        .read()
        .ok()
        .and_then(|g| {
            g.menu
                .get(key)
                .cloned()
                .or_else(|| g.text.get(key).cloned())
        })
        .unwrap_or_else(|| key.to_string())
}

#[allow(dead_code)]
pub fn load_text_format(key: &str, args: &[&str]) -> String {
    let mut s = load_text(key);
    for (i, arg) in args.iter().enumerate() {
        let placeholder = format!("<%{}%>", i + 1);
        s = s.replace(&placeholder, arg);
    }
    s
}

/// Direct port of `CCommon::LoadMenuResource` + `TranslateMenuItems`.
pub fn load_menu_resource(res_id: u16) -> Option<HMENU> {
    let hinst = current_module();
    // SAFETY: Loading a compiled menu resource from our own executable image.
    let hmenu = unsafe { LoadMenuW(hinst, PCWSTR(usize::from(res_id) as *const u16)) }.ok()?;
    translate_menu(hmenu);
    Some(hmenu)
}

/// Recursively translates every `TXT_*` menu item using `[menu]` string table.
pub fn translate_menu(hmenu: HMENU) {
    // SAFETY: `hmenu` is a valid Win32 menu handle.
    let count = unsafe { GetMenuItemCount(hmenu) };
    if count <= 0 {
        return;
    }
    let mut buf = [0u16; 256];
    for i in 0..count {
        // SAFETY: Querying valid menu item by position.
        let id = unsafe { GetMenuItemID(hmenu, i) };
        // SAFETY: Reading menu string into stack buffer.
        let len = unsafe { GetMenuStringW(hmenu, i as u32, Some(&mut buf), MF_BYPOSITION) };
        if len > 0 {
            let text = String::from_utf16_lossy(&buf[..len as usize]);
            if text.starts_with("TXT_") {
                let translated = load_menu_text(&text);
                let wide = to_wide(&translated);
                let cmd_id = if id == u32::MAX {
                    // Submenu: preserve popup submenu handle by querying it first.
                    // SAFETY: Retrieving submenu handle for popup item.
                    let sub = unsafe { GetSubMenu(hmenu, i) };
                    sub.0 as usize
                } else {
                    id as usize
                };
                let flags = if id == u32::MAX {
                    MF_BYPOSITION | MF_STRING | windows::Win32::UI::WindowsAndMessaging::MF_POPUP
                } else {
                    MF_BYPOSITION | MF_STRING
                };
                // SAFETY: Updating menu text in-place while preserving command ID or submenu handle.
                let _ =
                    unsafe { ModifyMenuW(hmenu, i as u32, flags, cmd_id, PCWSTR(wide.as_ptr())) };
            }
        }
        if id == u32::MAX {
            // SAFETY: Recursively translating popup submenu.
            let sub = unsafe { GetSubMenu(hmenu, i) };
            if !sub.is_invalid() {
                translate_menu(sub);
            }
        }
    }
}

/// Direct port of `CBaseDialog::OnInitDialog` window/child `TXT_*` translation.
pub fn translate_dialog(hwnd: HWND) {
    translate_single_window(hwnd);
    // SAFETY: Enumerating child controls of a valid dialog HWND.
    let _ = unsafe { EnumChildWindows(hwnd, Some(enum_child_translate_proc), LPARAM(0)) };
}

fn translate_single_window(hwnd: HWND) {
    let mut buf = [0u16; 512];
    // SAFETY: Reading window/control text into bounded stack buffer.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return;
    }
    let text = String::from_utf16_lossy(&buf[..len as usize]);
    if text.starts_with("TXT_") {
        let translated = load_text(&text);
        let wide = to_wide(&translated);
        // SAFETY: Setting translated text on valid window handle.
        let _ = unsafe { SetWindowTextW(hwnd, PCWSTR(wide.as_ptr())) };
    }
}

unsafe extern "system" fn enum_child_translate_proc(hwnd: HWND, _lparam: LPARAM) -> BOOL {
    translate_single_window(hwnd);
    BOOL(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_zh_cn_strings() {
        assert_eq!(load_text("IDS_UPLOAD"), "上传");
        assert_eq!(load_text("IDS_DOWNLOAD"), "下载");
        assert_eq!(load_text("IDS_USAGE_PERCENTAGE"), "已使用百分比");
        assert_eq!(load_text("IDS_MEMORY_USED"), "内存已使用");
        assert_eq!(load_text("IDS_MEMORY_AVAILABLE"), "内存可用");
        assert_eq!(load_text("IDS_PRESET"), "预设");
        assert_eq!(load_text("IDS_REFRESH_CONNECTION_LIST"), "刷新网络连接列表");
        assert_eq!(load_text("IDS_AUTHOR"), "作者");
        assert!(!load_menu_text("TXT_OPTIONS").starts_with("TXT_"));
        assert!(!load_text("TXT_TITLE_OPTION").starts_with("TXT_"));
    }
}
