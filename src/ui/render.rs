#[cfg(windows)]
mod gdi {
    use std::ffi::c_void;

    use windows::Win32::Foundation::{COLORREF, RECT};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
        CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush,
        DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DeleteDC, DeleteObject,
        DrawTextW, FillRect, HBITMAP, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PS_SOLID, RoundRect,
        SRCCOPY, SelectObject, SetBkMode, SetTextColor, StretchDIBits, TRANSPARENT,
    };
    use windows::core::PCWSTR;

    use crate::skin::SkinBitmap;
    use crate::win32::to_wide;

    /// Off-screen GDI surface that blits cleanly onto the target HDC on Drop.
    pub struct DoubleBuffer {
        target_dc: HDC,
        mem_dc: HDC,
        bitmap: HBITMAP,
        old_obj: HGDIOBJ,
        width: i32,
        height: i32,
    }

    impl DoubleBuffer {
        pub fn new(target_dc: HDC, width: i32, height: i32) -> Option<Self> {
            if width <= 0 || height <= 0 {
                return None;
            }
            // SAFETY: `target_dc` is a valid Paint DC for the duration of `DoubleBuffer`.
            unsafe {
                let mem_dc = CreateCompatibleDC(target_dc);
                if mem_dc.is_invalid() {
                    return None;
                }
                let bitmap = CreateCompatibleBitmap(target_dc, width, height);
                if bitmap.is_invalid() {
                    let _ = DeleteDC(mem_dc);
                    return None;
                }
                let old_obj = SelectObject(mem_dc, bitmap);
                Some(Self {
                    target_dc,
                    mem_dc,
                    bitmap,
                    old_obj,
                    width,
                    height,
                })
            }
        }

        pub fn dc(&self) -> HDC {
            self.mem_dc
        }
    }

    impl Drop for DoubleBuffer {
        fn drop(&mut self) {
            // SAFETY: Blit back to target DC and restore/free all GDI objects created in `new`.
            unsafe {
                let _ = BitBlt(
                    self.target_dc,
                    0,
                    0,
                    self.width,
                    self.height,
                    self.mem_dc,
                    0,
                    0,
                    SRCCOPY,
                );
                SelectObject(self.mem_dc, self.old_obj);
                let _ = DeleteObject(self.bitmap);
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }

    /// Fill an entire rectangle with a solid COLORREF.
    pub fn fill_solid(hdc: HDC, width: i32, height: i32, color: u32) {
        let rect = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        // SAFETY: `hdc` is a valid device context and `brush` is deleted after FillRect.
        unsafe {
            let brush = CreateSolidBrush(COLORREF(color));
            FillRect(hdc, &rect, brush);
            let _ = DeleteObject(brush);
        }
    }

    /// Draw a rounded rectangle panel with fill and 1px border.
    pub fn draw_rounded_panel(
        hdc: HDC,
        width: i32,
        height: i32,
        radius: i32,
        bg_color: u32,
        border_color: u32,
    ) {
        // SAFETY: Select temporary pen/brush, draw, restore originals, and delete temporaries.
        unsafe {
            let brush = CreateSolidBrush(COLORREF(bg_color));
            let pen = CreatePen(PS_SOLID, 1, COLORREF(border_color));
            let old_brush = SelectObject(hdc, brush);
            let old_pen = SelectObject(hdc, pen);
            let _ = RoundRect(hdc, 0, 0, width, height, radius, radius);
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(brush);
            let _ = DeleteObject(pen);
        }
    }

    /// Blit a decoded top-down BGRA `SkinBitmap` stretched to fit the target size.
    pub fn draw_skin_bitmap(hdc: HDC, bmp: &SkinBitmap, dst_width: i32, dst_height: i32) {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bmp.width as i32,
                biHeight: -(bmp.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `bmp.bgra` holds `width * height * 4` bytes matching `info.bmiHeader`.
        unsafe {
            StretchDIBits(
                hdc,
                0,
                0,
                dst_width,
                dst_height,
                0,
                0,
                bmp.width as i32,
                bmp.height as i32,
                Some(bmp.bgra.as_ptr().cast::<c_void>()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }

    /// Draw a small horizontal progress bar for CPU/Memory/GPU/Disk telemetry.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_mini_bar(
        hdc: HDC,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        percent: f32,
        track_color: u32,
        fill_color: u32,
    ) {
        let pct = if percent.is_finite() {
            percent.clamp(0.0, 100.0) / 100.0
        } else {
            0.0
        };
        let fill_w = ((width as f32) * pct).round() as i32;
        let track_rect = RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        };
        let fill_rect = RECT {
            left: x,
            top: y,
            right: x + fill_w.clamp(0, width),
            bottom: y + height,
        };

        // SAFETY: Both brushes are deleted immediately after painting.
        unsafe {
            let track_brush = CreateSolidBrush(COLORREF(track_color));
            FillRect(hdc, &track_rect, track_brush);
            let _ = DeleteObject(track_brush);

            if fill_w > 0 {
                let fill_brush = CreateSolidBrush(COLORREF(fill_color));
                FillRect(hdc, &fill_rect, fill_brush);
                let _ = DeleteObject(fill_brush);
            }
        }
    }

    /// Create a ClearType GDI font with the given pixel height and weight.
    pub fn create_font(face: &str, height: i32, bold: bool) -> HFONT {
        let wide = to_wide(face);
        let weight = if bold { 600 } else { 400 };
        // SAFETY: `wide` is NUL-terminated.
        unsafe {
            CreateFontW(
                -height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET.0),
                u32::from(OUT_DEFAULT_PRECIS.0),
                u32::from(CLIP_DEFAULT_PRECIS.0),
                u32::from(CLEARTYPE_QUALITY.0),
                u32::from(DEFAULT_PITCH.0),
                PCWSTR(wide.as_ptr()),
            )
        }
    }

    /// Draw UTF-8 text inside `rect` with the specified font, color, and alignment flags.
    pub fn draw_text(
        hdc: HDC,
        font: HFONT,
        text: &str,
        mut rect: RECT,
        color: u32,
        flags: DRAW_TEXT_FORMAT,
    ) {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return;
        }
        // SAFETY: Select font, draw UTF-16 slice, and restore previous GDI font object.
        unsafe {
            let old_font = SelectObject(hdc, font);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(color));
            DrawTextW(hdc, &mut wide, &mut rect, flags);
            SelectObject(hdc, old_font);
        }
    }
}

#[cfg(windows)]
pub use gdi::*;
