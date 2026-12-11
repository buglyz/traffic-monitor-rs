#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::HICON;

/// Encode a Rust `&str` as a NUL-terminated UTF-16 vector for Win32 wide APIs.
pub fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Named-mutex guard ensuring only one application instance runs per user session.
pub struct SingleInstanceGuard {
    #[cfg(windows)]
    handle: HANDLE,
}

impl SingleInstanceGuard {
    #[cfg(windows)]
    pub fn try_acquire(name: &str) -> Option<Self> {
        use windows::Win32::System::Threading::CreateMutexW;
        use windows::core::PCWSTR;

        let wide = to_wide(name);
        // SAFETY: `wide` is NUL-terminated; returned handle is closed on Drop or failure.
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(wide.as_ptr())) }.ok()?;
        // SAFETY: `GetLastError` inspects the immediate result of `CreateMutexW`.
        let last_err = unsafe { GetLastError() };
        if last_err == ERROR_ALREADY_EXISTS {
            // SAFETY: Close duplicate handle before exiting.
            let _ = unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self { handle })
    }

    #[cfg(not(windows))]
    pub fn try_acquire(_name: &str) -> Option<Self> {
        Some(Self {})
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: Handle was created by `CreateMutexW` and owned exclusively by this guard.
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }
}

/// Enable Per-Monitor V2 DPI awareness for crisp rendering on high-DPI displays.
#[cfg(windows)]
pub fn enable_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };

    // SAFETY: Standard process startup call; failure on older Windows builds is harmless.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

#[cfg(not(windows))]
pub fn enable_dpi_awareness() {}

/// Query effective DPI for a window, defaulting to 96.
#[cfg(windows)]
pub fn get_window_dpi(hwnd: HWND) -> i32 {
    use windows::Win32::UI::HiDpi::GetDpiForWindow;

    if hwnd.0.is_null() {
        return 96;
    }
    // SAFETY: Queries DPI of a valid window handle.
    let dpi = unsafe { GetDpiForWindow(hwnd) } as i32;
    if dpi > 0 { dpi } else { 96 }
}

/// Detect whether another foreground application is currently running full-screen.
#[cfg(windows)]
pub fn is_foreground_fullscreen(ignore_hwnd: HWND) -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowRect,
    };

    // SAFETY: Standard read-only Win32 queries on foreground window and monitor geometry.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == ignore_hwnd {
            return false;
        }
        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(fg, &mut class_buf) as usize;
        let class_name = String::from_utf16_lossy(&class_buf[..len]);
        if matches!(
            class_name.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "XamlExplorerHostIslandWindow"
        ) {
            return false;
        }

        let mut fg_rect = RECT::default();
        if GetWindowRect(fg, &mut fg_rect).is_err() {
            return false;
        }
        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        fg_rect.left <= m.left
            && fg_rect.top <= m.top
            && fg_rect.right >= m.right
            && fg_rect.bottom >= m.bottom
    }
}

/// Launch Windows Task Manager (`taskmgr.exe`).
#[cfg(windows)]
pub fn open_task_manager() {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::PCWSTR;

    let verb = to_wide("open");
    let file = to_wide("taskmgr.exe");
    // SAFETY: Launches built-in Windows Task Manager via ShellExecuteW.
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

/// Detect whether the Windows taskbar currently uses the light theme.
#[cfg(windows)]
pub fn is_system_light_theme() -> bool {
    read_registry_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        "SystemUsesLightTheme",
    )
    .is_some_and(|v| v != 0)
}

#[cfg(not(windows))]
pub fn is_system_light_theme() -> bool {
    false
}

/// Detect Windows 11 (build >= 22000) via registry CurrentBuildNumber.
#[cfg(windows)]
pub fn is_windows_11() -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey = to_wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let value_name = to_wide("CurrentBuildNumber");
    let mut hkey = HKEY::default();

    // SAFETY: `subkey` is NUL-terminated.
    if unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    }
    .is_err()
    {
        return false;
    }

    let mut buf = [0u8; 64];
    let mut len = buf.len() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    // SAFETY: `buf` has `len` bytes available and `hkey` is valid.
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        )
    }
    .is_ok();
    // SAFETY: Close opened key.
    let _ = unsafe { RegCloseKey(hkey) };

    if !ok || len < 2 {
        return false;
    }
    let u16_len = (len as usize) / 2;
    let mut wide = Vec::with_capacity(u16_len);
    for chunk in buf[..u16_len * 2].as_chunks::<2>().0 {
        let code = u16::from_le_bytes([chunk[0], chunk[1]]);
        if code == 0 {
            break;
        }
        wide.push(code);
    }
    String::from_utf16_lossy(&wide)
        .trim()
        .parse::<u32>()
        .is_ok_and(|build| build >= 22000)
}

#[cfg(not(windows))]
pub fn is_windows_11() -> bool {
    false
}

#[cfg(windows)]
fn read_registry_dword(subkey: &str, value_name: &str) -> Option<u32> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value_name);
    let mut hkey = HKEY::default();

    // SAFETY: `subkey_w` is NUL-terminated.
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    }
    .is_err()
    {
        return None;
    }

    let mut data: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    // SAFETY: `data` has exact size of u32 and `hkey` is valid.
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_w.as_ptr()),
            None,
            Some(&mut kind),
            Some((&mut data as *mut u32).cast::<u8>()),
            Some(&mut len),
        )
    }
    .is_ok();
    // SAFETY: Close opened key.
    let _ = unsafe { RegCloseKey(hkey) };
    ok.then_some(data)
}

/// Generate a crisp 32x32 application & tray icon at runtime.
#[cfg(windows)]
pub fn create_app_icon() -> HICON {
    use std::ffi::c_void;

    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, ICONINFO};

    const SIZE: usize = 32;
    let mut pixels = vec![0u8; SIZE * SIZE * 4];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let idx = (y * SIZE + x) * 4;
            let dx = x as i32 - 16;
            let dy = y as i32 - 16;
            let in_badge = dx.abs() <= 13 && dy.abs() <= 13 && (dx.abs() + dy.abs()) <= 22;
            if in_badge {
                pixels[idx] = 0x36;
                pixels[idx + 1] = 0x26;
                pixels[idx + 2] = 0x1E;
                pixels[idx + 3] = 0xFF;
            }
        }
    }

    for y in 8..24 {
        let half = if y < 14 { (y - 8) / 2 } else { 1 };
        let cx = 11usize;
        for x in cx.saturating_sub(half)..=(cx + half).min(SIZE - 1) {
            set_bgra(&mut pixels, SIZE, x, y, 0x87, 0xE7, 0x7E, 0xFF);
        }
    }

    for y in 8..24 {
        let half = if y > 18 { (24 - y) / 2 } else { 1 };
        let cx = 21usize;
        for x in cx.saturating_sub(half)..=(cx + half).min(SIZE - 1) {
            set_bgra(&mut pixels, SIZE, x, y, 0xFF, 0xC0, 0x79, 0xFF);
        }
    }

    let mask_bits = [0u8; (SIZE * SIZE) / 8];

    // SAFETY: `pixels` and `mask_bits` match the exact 32x32 bitmap dimensions.
    unsafe {
        let color_bmp = CreateBitmap(
            SIZE as i32,
            SIZE as i32,
            1,
            32,
            Some(pixels.as_ptr().cast::<c_void>()),
        );
        let mask_bmp = CreateBitmap(
            SIZE as i32,
            SIZE as i32,
            1,
            1,
            Some(mask_bits.as_ptr().cast::<c_void>()),
        );
        let info = ICONINFO {
            fIcon: BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        icon
    }
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn set_bgra(buf: &mut [u8], stride: usize, x: usize, y: usize, b: u8, g: u8, r: u8, a: u8) {
    let idx = (y * stride + x) * 4;
    if idx + 3 < buf.len() {
        buf[idx] = b;
        buf[idx + 1] = g;
        buf[idx + 2] = r;
        buf[idx + 3] = a;
    }
}
