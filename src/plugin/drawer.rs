#[cfg(windows)]
mod win_drawer {
    use std::ffi::c_void;

    use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        BITMAP, CreateCompatibleDC, CreatePen, CreateSolidBrush, DT_CENTER, DT_LEFT, DT_RIGHT,
        DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, FillRect,
        GetObjectW, GetStockObject, GetTextExtentPoint32W, HBITMAP, HDC, HFONT, IntersectClipRect,
        LineTo, MoveToEx, NULL_BRUSH, PS_DOT, PS_SOLID, RoundRect, SRCCOPY, SelectObject,
        SetBkMode, SetTextColor, StretchBlt, TRANSPARENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON};

    use crate::plugin::abi::{IPluginDrawerRaw, IPluginDrawerVTable, read_wide_ptr};

    /// Rust GDI implementation of `IPluginDrawer` passed to API v8 plugins during `DrawItemEx`.
    #[repr(C)]
    pub struct GdiPluginDrawer {
        raw: IPluginDrawerRaw,
        hdc: HDC,
        font: HFONT,
    }

    static DRAWER_VTABLE: IPluginDrawerVTable = IPluginDrawerVTable {
        get_api_version: drawer_get_api_version,
        draw_window_text: drawer_draw_window_text,
        set_draw_rect: drawer_set_draw_rect,
        fill_rect: drawer_fill_rect,
        draw_rect_outline: drawer_draw_rect_outline,
        draw_bitmap: drawer_draw_bitmap,
        draw_icon: drawer_draw_icon,
        get_text_extent: drawer_get_text_extent,
        draw_line: drawer_draw_line,
        get_hdc: drawer_get_hdc,
    };

    impl GdiPluginDrawer {
        pub fn new(hdc: HDC, font: HFONT) -> Self {
            Self {
                raw: IPluginDrawerRaw {
                    vtable: &DRAWER_VTABLE,
                },
                hdc,
                font,
            }
        }

        pub fn as_raw_ptr(&mut self) -> *mut IPluginDrawerRaw {
            &mut self.raw
        }
    }

    unsafe fn drawer_ref<'a>(this: *mut IPluginDrawerRaw) -> Option<&'a GdiPluginDrawer> {
        if this.is_null() {
            return None;
        }
        // SAFETY: `raw` is the first field of `#[repr(C)] GdiPluginDrawer`.
        Some(unsafe { &*(this.cast::<GdiPluginDrawer>()) })
    }

    unsafe extern "C" fn drawer_get_api_version(_this: *mut IPluginDrawerRaw) -> i32 {
        1
    }

    unsafe extern "C" fn drawer_draw_window_text(
        this: *mut IPluginDrawerRaw,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        text: *const u16,
        color: u32,
        align: i32,
        multi_line: bool,
        _alpha: u8,
    ) {
        // SAFETY: `this` points to a valid stack-owned `GdiPluginDrawer`.
        let Some(d) = (unsafe { drawer_ref(this) }) else {
            return;
        };
        // SAFETY: `text` is a wide C string provided by the plugin.
        let rust_text = unsafe { read_wide_ptr(text) };
        let mut wide: Vec<u16> = rust_text.encode_utf16().collect();
        if wide.is_empty() {
            return;
        }
        let mut flags = match align {
            1 => DT_RIGHT,
            2 => DT_CENTER,
            _ => DT_LEFT,
        };
        if multi_line {
            flags |= DT_WORDBREAK;
        } else {
            flags |= DT_SINGLELINE | DT_VCENTER;
        }
        let mut rect = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        // SAFETY: Draws text onto the active paint HDC and restores original font.
        unsafe {
            let old_font = SelectObject(d.hdc, d.font);
            SetBkMode(d.hdc, TRANSPARENT);
            SetTextColor(d.hdc, COLORREF(color));
            DrawTextW(d.hdc, &mut wide, &mut rect, flags);
            SelectObject(d.hdc, old_font);
        }
    }

    unsafe extern "C" fn drawer_set_draw_rect(
        this: *mut IPluginDrawerRaw,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) {
        // SAFETY: `this` points to `GdiPluginDrawer`.
        let Some(d) = (unsafe { drawer_ref(this) }) else {
            return;
        };
        // SAFETY: Intersects clipping rectangle on active paint HDC.
        unsafe {
            let _ = IntersectClipRect(d.hdc, x, y, x + w, y + h);
        }
    }

    unsafe extern "C" fn drawer_fill_rect(
        this: *mut IPluginDrawerRaw,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
        _alpha: u8,
    ) {
        // SAFETY: `this` points to `GdiPluginDrawer`.
        let Some(d) = (unsafe { drawer_ref(this) }) else {
            return;
        };
        let rect = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        // SAFETY: Creates and immediately frees a solid brush for `FillRect`.
        unsafe {
            let brush = CreateSolidBrush(COLORREF(color));
            FillRect(d.hdc, &rect, brush);
            let _ = DeleteObject(brush);
        }
    }

    unsafe extern "C" fn drawer_draw_rect_outline(
        this: *mut IPluginDrawerRaw,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
        width: i32,
        dot_line: bool,
        _alpha: u8,
        radius: i32,
    ) {
        // SAFETY: `this` points to `GdiPluginDrawer`.
        let Some(d) = (unsafe { drawer_ref(this) }) else {
            return;
        };
        let pen_style = if dot_line { PS_DOT } else { PS_SOLID };
        // SAFETY: Selects temporary pen and null brush, draws outline, restores & frees pen.
        unsafe {
            let pen = CreatePen(pen_style, width.max(1), COLORREF(color));
            let old_pen = SelectObject(d.hdc, pen);
            let old_brush = SelectObject(d.hdc, GetStockObject(NULL_BRUSH));
            let _ = RoundRect(d.hdc, x, y, x + w, y + h, radius, radius);
            SelectObject(d.hdc, old_brush);
            SelectObject(d.hdc, old_pen);
            let _ = DeleteObject(pen);
        }
    }

    unsafe extern "C" fn drawer_draw_bitmap(
        this: *mut IPluginDrawerRaw,
        hbitmap: *mut c_void,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        _stretch_mode: i32,
        _alpha: u8,
    ) {
        if hbitmap.is_null() {
            return;
        }
        // SAFETY: `this` points to `GdiPluginDrawer`.
        let Some(d) = (unsafe { drawer_ref(this) }) else {
            return;
        };
        let bmp_handle = HBITMAP(hbitmap);
        let mut bm = BITMAP::default();
        // SAFETY: Queries source bitmap dimensions and blits via compatible DC.
        unsafe {
            if GetObjectW(
                bmp_handle,
                std::mem::size_of::<BITMAP>() as i32,
                Some((&mut bm as *mut BITMAP).cast::<c_void>()),
            ) == 0
            {
                return;
            }
            let src_dc = CreateCompatibleDC(d.hdc);
            if src_dc.is_invalid() {
                return;
            }
            let old = SelectObject(src_dc, bmp_handle);
            let _ = StretchBlt(
                d.hdc,
                x,
                y,
                w,
                h,
                src_dc,
                0,
                0,
                bm.bmWidth,
                bm.bmHeight,
                SRCCOPY,
            );
            SelectObject(src_dc, old);
            let _ = DeleteDC(src_dc);
        }
    }

    unsafe extern "C" fn drawer_draw_icon(
        this: *mut IPluginDrawerRaw,
        hicon: *mut c_void,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) {
        if hicon.is_null() {
            return;
        }
        // SAFETY: `this` points to `GdiPluginDrawer`.
        let Some(d) = (unsafe { drawer_ref(this) }) else {
            return;
        };
        // SAFETY: Draws plugin-supplied `HICON` onto target HDC.
        unsafe {
            let _ = DrawIconEx(d.hdc, x, y, HICON(hicon), w, h, 0, None, DI_NORMAL);
        }
    }

    unsafe extern "C" fn drawer_get_text_extent(
        this: *mut IPluginDrawerRaw,
        text: *const u16,
        out_w: *mut i32,
        out_h: *mut i32,
    ) {
        // SAFETY: `this` points to `GdiPluginDrawer`.
        let Some(d) = (unsafe { drawer_ref(this) }) else {
            return;
        };
        // SAFETY: `text` is a wide C string provided by the plugin.
        let rust_text = unsafe { read_wide_ptr(text) };
        let wide: Vec<u16> = rust_text.encode_utf16().collect();
        let mut sz = SIZE::default();
        // SAFETY: Measures UTF-16 slice using drawer's active font.
        unsafe {
            let old_font = SelectObject(d.hdc, d.font);
            let _ = GetTextExtentPoint32W(d.hdc, &wide, &mut sz);
            SelectObject(d.hdc, old_font);
            if !out_w.is_null() {
                *out_w = sz.cx;
            }
            if !out_h.is_null() {
                *out_h = sz.cy;
            }
        }
    }

    unsafe extern "C" fn drawer_draw_line(
        this: *mut IPluginDrawerRaw,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        color: u32,
        width: i32,
        dot_line: bool,
        _alpha: u8,
    ) {
        // SAFETY: `this` points to `GdiPluginDrawer`.
        let Some(d) = (unsafe { drawer_ref(this) }) else {
            return;
        };
        let style = if dot_line { PS_DOT } else { PS_SOLID };
        // SAFETY: Creates temporary pen, draws line segment, restores & deletes pen.
        unsafe {
            let pen = CreatePen(style, width.max(1), COLORREF(color));
            let old_pen = SelectObject(d.hdc, pen);
            let _ = MoveToEx(d.hdc, x1, y1, None);
            let _ = LineTo(d.hdc, x2, y2);
            SelectObject(d.hdc, old_pen);
            let _ = DeleteObject(pen);
        }
    }

    unsafe extern "C" fn drawer_get_hdc(this: *mut IPluginDrawerRaw) -> *mut c_void {
        // SAFETY: `this` points to `GdiPluginDrawer`.
        unsafe { drawer_ref(this) }
            .map(|d| d.hdc.0)
            .unwrap_or(std::ptr::null_mut())
    }
}

#[cfg(windows)]
pub use win_drawer::GdiPluginDrawer;
