use crate::error::{AppError, AppResult};

#[cfg(windows)]
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(windows)]
const APP_VALUE_NAME: &str = "TrafficMonitorRS";

/// Configure or remove the HKCU Run registry entry for Windows startup.
#[cfg(windows)]
pub fn set_auto_start(enabled: bool) -> AppResult<()> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let subkey_wide = to_wide_null(RUN_SUBKEY);
    let value_wide = to_wide_null(APP_VALUE_NAME);
    let mut hkey = HKEY::default();

    // SAFETY: `subkey_wide` is NUL-terminated and `hkey` receives the opened handle.
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_wide.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if open_status.is_err() {
        return Err(AppError::Win32(format!(
            "RegOpenKeyExW failed: {:?}",
            open_status
        )));
    }

    let result = if enabled {
        let exe_path = std::env::current_exe()?;
        let quoted = format!("\"{}\"", exe_path.display());
        let data_wide = to_wide_null(&quoted);
        let byte_len = data_wide.len() * std::mem::size_of::<u16>();
        // SAFETY: `data_wide` is a valid NUL-terminated UTF-16 buffer for `REG_SZ`.
        let bytes = unsafe { std::slice::from_raw_parts(data_wide.as_ptr().cast::<u8>(), byte_len) };
        // SAFETY: `hkey` is a valid opened key handle with `KEY_SET_VALUE`.
        let status = unsafe {
            RegSetValueExW(
                hkey,
                PCWSTR(value_wide.as_ptr()),
                0,
                REG_SZ,
                Some(bytes),
            )
        };
        if status.is_err() {
            Err(AppError::Win32(format!("RegSetValueExW failed: {:?}", status)))
        } else {
            Ok(())
        }
    } else {
        // SAFETY: `hkey` is valid; missing entry is treated as already disabled.
        let status = unsafe { RegDeleteValueW(hkey, PCWSTR(value_wide.as_ptr())) };
        if status.is_err() && status != ERROR_FILE_NOT_FOUND {
            Err(AppError::Win32(format!(
                "RegDeleteValueW failed: {:?}",
                status
            )))
        } else {
            Ok(())
        }
    };

    // SAFETY: `hkey` was successfully opened above and is closed exactly once here.
    let _ = unsafe { RegCloseKey(hkey) };
    result
}

/// Query whether the HKCU Run entry is currently registered.
#[cfg(windows)]
pub fn is_auto_start_enabled() -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey_wide = to_wide_null(RUN_SUBKEY);
    let value_wide = to_wide_null(APP_VALUE_NAME);
    let mut hkey = HKEY::default();

    // SAFETY: `subkey_wide` is NUL-terminated.
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_wide.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if open_status.is_err() {
        return false;
    }

    // SAFETY: Passing None for data pointers queries existence without writing buffers.
    let query_status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_wide.as_ptr()),
            None,
            None,
            None,
            None,
        )
    };
    // SAFETY: Close valid registry handle.
    let _ = unsafe { RegCloseKey(hkey) };
    query_status.is_ok()
}

#[cfg(windows)]
fn to_wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(not(windows))]
pub fn set_auto_start(_enabled: bool) -> AppResult<()> {
    Err(AppError::Config(
        "auto-start is only supported on Windows".to_owned(),
    ))
}

#[cfg(not(windows))]
pub fn is_auto_start_enabled() -> bool {
    false
}
