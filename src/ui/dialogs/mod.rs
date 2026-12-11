pub mod info_dialogs;
pub mod plugin_skin_dialogs;
pub mod settings_dialog;

#[cfg(windows)]
pub use info_dialogs::{show_history_dialog, show_network_info_dialog};
#[cfg(windows)]
pub use plugin_skin_dialogs::{show_plugin_manager_dialog, show_skin_dialog};
#[cfg(windows)]
pub use settings_dialog::show_settings_dialog;

#[cfg(windows)]
pub(crate) mod helpers {
    use std::cell::Cell;

    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Gdi::HFONT;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, HMENU, SW_SHOWNORMAL, SendMessageW, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_SETFONT,
    };
    use windows::core::PCWSTR;

    use crate::ui::render::create_font;
    use crate::win32::to_wide;

    thread_local! {
        static DIALOG_UI_FONT: Cell<HFONT> = Cell::new(HFONT::default());
    }

    pub fn ui_font() -> HFONT {
        DIALOG_UI_FONT.with(|cell| {
            let existing = cell.get();
            if !existing.0.is_null() {
                return existing;
            }
            let created = create_font("Microsoft YaHei UI", 14, false);
            cell.set(created);
            created
        })
    }

    pub fn current_hinstance() -> HINSTANCE {
        // SAFETY: Queries current module handle.
        unsafe { GetModuleHandleW(PCWSTR::null()) }
            .map(|m| HINSTANCE(m.0))
            .unwrap_or_default()
    }

    pub fn open_folder_in_explorer(path: &std::path::Path) {
        let _ = std::fs::create_dir_all(path);
        let verb = to_wide("open");
        let target = to_wide(&path.to_string_lossy());
        // SAFETY: Opens directory in Windows Explorer via ShellExecuteW.
        unsafe {
            let _ = ShellExecuteW(
                HWND::default(),
                PCWSTR(verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn create_child_control(
        parent: HWND,
        class_name: &str,
        text: &str,
        style: WINDOW_STYLE,
        ex_style: WINDOW_EX_STYLE,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        control_id: usize,
    ) -> HWND {
        let cls = to_wide(class_name);
        let txt = to_wide(text);
        let hinstance = current_hinstance();

        // SAFETY: Creates a standard Win32 child control and applies crisp Microsoft YaHei UI font.
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                PCWSTR(cls.as_ptr()),
                PCWSTR(txt.as_ptr()),
                style,
                x,
                y,
                w,
                h,
                parent,
                HMENU(control_id as *mut std::ffi::c_void),
                hinstance,
                None,
            )
        }
        .unwrap_or_default();

        if !hwnd.0.is_null() {
            let font = ui_font();
            // SAFETY: Applies cached Microsoft YaHei UI font to child control.
            unsafe {
                let _ = SendMessageW(hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            }
        }
        hwnd
    }
}
