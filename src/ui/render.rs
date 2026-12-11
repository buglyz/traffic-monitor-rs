#[cfg(windows)]
mod gdi {
    use std::ffi::c_void;

    use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
        BLENDFUNCTION, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
        CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen, CreateSolidBrush,
        DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DeleteDC, DeleteObject,
        DrawTextW, GetDC, HBITMAP, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PS_SOLID, ReleaseDC,
        RoundRect, SRCCOPY, SelectObject, SetBkMode, SetTextColor, StretchDIBits, TRANSPARENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
    use windows::core::PCWSTR;

    use crate::skin::SkinBitmap;
    use crate::win32::to_wide;

    /// Off-screen opaque GDI surface for standard controls/previews.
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
            // SAFETY: `target_dc` is a valid DC for the lifetime of `DoubleBuffer`.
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
            // SAFETY: Blits back and frees GDI objects created in `new`.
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

    /// 32-bit Premultiplied BGRA surface supporting true per-pixel alpha via `UpdateLayeredWindow`.
    pub struct LayeredSurface {
        width: i32,
        height: i32,
        mem_dc: HDC,
        bitmap: HBITMAP,
        old_obj: HGDIOBJ,
        pixels: *mut u8,
        mask_dc: HDC,
        mask_bmp: HBITMAP,
        mask_old: HGDIOBJ,
        mask_pixels: *mut u8,
    }

    impl LayeredSurface {
        pub fn new(width: i32, height: i32) -> Option<Self> {
            if width <= 0 || height <= 0 {
                return None;
            }
            let (mem_dc, bitmap, old_obj, pixels) = create_top_down_dib(width, height)?;
            let Some((mask_dc, mask_bmp, mask_old, mask_pixels)) =
                create_top_down_dib(width, height)
            else {
                // SAFETY: Clean up main DIB if mask DIB fails.
                unsafe {
                    SelectObject(mem_dc, old_obj);
                    let _ = DeleteObject(bitmap);
                    let _ = DeleteDC(mem_dc);
                }
                return None;
            };
            Some(Self {
                width,
                height,
                mem_dc,
                bitmap,
                old_obj,
                pixels,
                mask_dc,
                mask_bmp,
                mask_old,
                mask_pixels,
            })
        }

        pub fn dc(&self) -> HDC {
            self.mem_dc
        }

        fn buf_mut(&mut self) -> &mut [u8] {
            let len = (self.width as usize) * (self.height as usize) * 4;
            // SAFETY: `self.pixels` points to `width * height * 4` bytes owned by `self.bitmap`.
            unsafe { std::slice::from_raw_parts_mut(self.pixels, len) }
        }

        fn mask_buf_mut(&mut self) -> &mut [u8] {
            let len = (self.width as usize) * (self.height as usize) * 4;
            // SAFETY: `self.mask_pixels` points to `width * height * 4` bytes owned by `self.mask_bmp`.
            unsafe { std::slice::from_raw_parts_mut(self.mask_pixels, len) }
        }

        /// Clear entire canvas to transparent (alpha=1 preserves mouse hit-testing while invisible).
        pub fn clear_transparent(&mut self, hit_testable: bool) {
            let buf = self.buf_mut();
            buf.fill(0);
            if hit_testable {
                for px in buf.as_chunks_mut::<4>().0 {
                    px[3] = 1;
                }
            }
        }

        /// Draw an anti-aliased rounded rectangle panel with optional vertical gradient and border.
        #[allow(clippy::too_many_arguments)]
        pub fn fill_rounded_gradient(
            &mut self,
            radius: f32,
            top_colorref: u32,
            bottom_colorref: u32,
            border_colorref: u32,
            alpha: u8,
        ) {
            let w = self.width;
            let h = self.height;
            let r = radius.max(0.0).min((w.min(h) as f32) * 0.5);
            let (tr, tg, tb) = split_colorref(top_colorref);
            let (br, bg, bb) = split_colorref(bottom_colorref);
            let (er, eg, eb) = split_colorref(border_colorref);
            let a_scale = f32::from(alpha) / 255.0;
            let buf = self.buf_mut();

            for y in 0..h {
                let t = if h > 1 {
                    (y as f32) / ((h - 1) as f32)
                } else {
                    0.0
                };
                let fr = lerp_u8(tr, br, t);
                let fg = lerp_u8(tg, bg, t);
                let fb = lerp_u8(tb, bb, t);

                for x in 0..w {
                    let dist =
                        rounded_rect_sdf(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, r);
                    if dist >= 0.75 {
                        continue;
                    }
                    let cov = (0.75 - dist).clamp(0.0, 1.0);
                    let is_border = dist > -1.35;
                    let (pr, pg, pb) = if is_border {
                        (er, eg, eb)
                    } else {
                        (fr, fg, fb)
                    };
                    let pa = (cov * a_scale * 255.0).round().clamp(0.0, 255.0) as u8;
                    let idx = ((y * w + x) * 4) as usize;
                    blend_over_premul(&mut buf[idx..idx + 4], pr, pg, pb, pa);
                }
            }
        }

        /// Draw a decoded RGBA/BGRA skin image stretched to fill the surface with true alpha.
        pub fn draw_skin_image(&mut self, bmp: &SkinBitmap, global_alpha: u8) {
            if bmp.width == 0 || bmp.height == 0 {
                return;
            }
            let w = self.width;
            let h = self.height;
            let sw = bmp.width as usize;
            let sh = bmp.height as usize;
            let buf = self.buf_mut();

            for y in 0..h {
                let sy = ((y as usize) * sh / (h.max(1) as usize)).min(sh - 1);
                for x in 0..w {
                    let sx = ((x as usize) * sw / (w.max(1) as usize)).min(sw - 1);
                    let s_idx = (sy * sw + sx) * 4;
                    if s_idx + 3 >= bmp.bgra.len() {
                        continue;
                    }
                    let b = bmp.bgra[s_idx];
                    let g = bmp.bgra[s_idx + 1];
                    let r = bmp.bgra[s_idx + 2];
                    let a =
                        ((u16::from(bmp.bgra[s_idx + 3]) * u16::from(global_alpha)) / 255) as u8;
                    let d_idx = ((y * w + x) * 4) as usize;
                    blend_over_premul(&mut buf[d_idx..d_idx + 4], r, g, b, a);
                }
            }
        }

        /// Draw a subtle horizontal status/usage bar with alpha blending (safe against <= 0 dims).
        #[allow(clippy::too_many_arguments)]
        pub fn draw_bar(
            &mut self,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            percent: f32,
            track_colorref: u32,
            track_alpha: u8,
            fill_colorref: u32,
            fill_alpha: u8,
        ) {
            if width <= 0 || height <= 0 {
                return;
            }
            let pct = if percent.is_finite() {
                percent.clamp(0.0, 100.0) / 100.0
            } else {
                0.0
            };
            let fill_w = ((width as f32) * pct).round().clamp(0.0, width as f32) as i32;
            self.fill_rect_alpha(x, y, width, height, track_colorref, track_alpha);
            if fill_w > 0 {
                self.fill_rect_alpha(x, y, fill_w, height, fill_colorref, fill_alpha);
            }
        }

        /// Blend a solid colored rectangle over the surface.
        pub fn fill_rect_alpha(
            &mut self,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            colorref: u32,
            alpha: u8,
        ) {
            if width <= 0 || height <= 0 || alpha == 0 {
                return;
            }
            let x0 = x.max(0);
            let y0 = y.max(0);
            let x1 = (x + width).min(self.width);
            let y1 = (y + height).min(self.height);
            if x1 <= x0 || y1 <= y0 {
                return;
            }
            let (r, g, b) = split_colorref(colorref);
            let stride = self.width;
            let buf = self.buf_mut();
            for py in y0..y1 {
                for px in x0..x1 {
                    let idx = ((py * stride + px) * 4) as usize;
                    blend_over_premul(&mut buf[idx..idx + 4], r, g, b, alpha);
                }
            }
        }

        /// Render crisp anti-aliased UTF-8 text with exact per-pixel alpha onto the surface.
        pub fn draw_text_alpha(
            &mut self,
            font: HFONT,
            text: &str,
            rect: RECT,
            colorref: u32,
            flags: DRAW_TEXT_FORMAT,
        ) {
            let x0 = rect.left.max(0);
            let y0 = rect.top.max(0);
            let x1 = rect.right.min(self.width);
            let y1 = rect.bottom.min(self.height);
            if x1 <= x0 || y1 <= y0 || text.is_empty() {
                return;
            }

            let mut wide: Vec<u16> = text.encode_utf16().collect();
            if wide.is_empty() {
                return;
            }

            // Clear only the bounding strip of the mask DIB to black.
            let stride = self.width;
            {
                let mask = self.mask_buf_mut();
                for py in y0..y1 {
                    let start = ((py * stride + x0) * 4) as usize;
                    let end = ((py * stride + x1) * 4) as usize;
                    mask[start..end].fill(0);
                }
            }

            let mut draw_rc = rect;
            // SAFETY: Draws white antialiased glyphs onto black mask DIB, restoring font.
            unsafe {
                let old_font = SelectObject(self.mask_dc, font);
                SetBkMode(self.mask_dc, TRANSPARENT);
                SetTextColor(self.mask_dc, COLORREF(0x00FF_FFFF));
                DrawTextW(self.mask_dc, &mut wide, &mut draw_rc, flags);
                SelectObject(self.mask_dc, old_font);
            }

            let (tr, tg, tb) = split_colorref(colorref);
            let len = (self.width as usize) * (self.height as usize) * 4;
            // SAFETY: `self.pixels` and `self.mask_pixels` belong to distinct DIBs of equal size.
            let (dst, mask) = unsafe {
                (
                    std::slice::from_raw_parts_mut(self.pixels, len),
                    std::slice::from_raw_parts(self.mask_pixels, len),
                )
            };

            for py in y0..y1 {
                for px in x0..x1 {
                    let idx = ((py * stride + px) * 4) as usize;
                    let cov = mask[idx].max(mask[idx + 1]).max(mask[idx + 2]);
                    if cov > 0 {
                        blend_over_premul(&mut dst[idx..idx + 4], tr, tg, tb, cov);
                    }
                }
            }
        }

        /// After a third-party plugin paints via raw GDI onto `self.dc()`, fix zeroed alphas.
        pub fn fixup_plugin_region_alpha(&mut self, rect: RECT) {
            let x0 = rect.left.max(0);
            let y0 = rect.top.max(0);
            let x1 = rect.right.min(self.width);
            let y1 = rect.bottom.min(self.height);
            if x1 <= x0 || y1 <= y0 {
                return;
            }
            let stride = self.width;
            let buf = self.buf_mut();
            for py in y0..y1 {
                for px in x0..x1 {
                    let idx = ((py * stride + px) * 4) as usize;
                    if buf[idx + 3] == 0
                        && (buf[idx] != 0 || buf[idx + 1] != 0 || buf[idx + 2] != 0)
                    {
                        buf[idx + 3] = 255;
                    }
                }
            }
        }

        /// Commit the 32-bit premultiplied surface to a layered HWND via `UpdateLayeredWindow`.
        pub fn commit_to_window(&self, hwnd: HWND, master_alpha: u8) {
            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: master_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            // SAFETY: Commits valid premultiplied 32-bit DIB to layered window `hwnd`.
            unsafe {
                let screen_dc = GetDC(HWND::default());
                let _ = UpdateLayeredWindow(
                    hwnd,
                    screen_dc,
                    None,
                    Some(&sz),
                    self.mem_dc,
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                let _ = ReleaseDC(HWND::default(), screen_dc);
            }
        }
    }

    impl Drop for LayeredSurface {
        fn drop(&mut self) {
            // SAFETY: Releases both DIB sections and compatible DCs created in `new`.
            unsafe {
                SelectObject(self.mem_dc, self.old_obj);
                let _ = DeleteObject(self.bitmap);
                let _ = DeleteDC(self.mem_dc);
                SelectObject(self.mask_dc, self.mask_old);
                let _ = DeleteObject(self.mask_bmp);
                let _ = DeleteDC(self.mask_dc);
            }
        }
    }

    fn create_top_down_dib(width: i32, height: i32) -> Option<(HDC, HBITMAP, HGDIOBJ, *mut u8)> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: Creates a 32-bit top-down DIB section and compatible memory DC.
        unsafe {
            let screen_dc = GetDC(HWND::default());
            let dc = CreateCompatibleDC(screen_dc);
            let _ = ReleaseDC(HWND::default(), screen_dc);
            if dc.is_invalid() {
                return None;
            }
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            if bmp.is_invalid() || bits.is_null() {
                let _ = DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp);
            Some((dc, bmp, old, bits.cast::<u8>()))
        }
    }

    fn split_colorref(c: u32) -> (u8, u8, u8) {
        (
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
        )
    }

    fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    }

    fn rounded_rect_sdf(px: f32, py: f32, w: f32, h: f32, r: f32) -> f32 {
        let cx = (px - w * 0.5).abs() - (w * 0.5 - r);
        let cy = (py - h * 0.5).abs() - (h * 0.5 - r);
        let outside = (cx.max(0.0).powi(2) + cy.max(0.0).powi(2)).sqrt();
        let inside = cx.max(cy).min(0.0);
        outside + inside - r
    }

    fn blend_over_premul(dst: &mut [u8], sr: u8, sg: u8, sb: u8, sa: u8) {
        if sa == 0 || dst.len() < 4 {
            return;
        }
        let inv = 255 - u32::from(sa);
        let s_b = (u32::from(sb) * u32::from(sa) + 127) / 255;
        let s_g = (u32::from(sg) * u32::from(sa) + 127) / 255;
        let s_r = (u32::from(sr) * u32::from(sa) + 127) / 255;

        dst[0] = (s_b + (u32::from(dst[0]) * inv + 127) / 255).min(255) as u8;
        dst[1] = (s_g + (u32::from(dst[1]) * inv + 127) / 255).min(255) as u8;
        dst[2] = (s_r + (u32::from(dst[2]) * inv + 127) / 255).min(255) as u8;
        dst[3] = (u32::from(sa) + (u32::from(dst[3]) * inv + 127) / 255).min(255) as u8;
    }

    /// Draw a rounded rectangle panel on an opaque GDI DC (used in skin preview dialog).
    pub fn draw_rounded_panel(
        hdc: HDC,
        width: i32,
        height: i32,
        radius: i32,
        bg_color: u32,
        border_color: u32,
    ) {
        if width <= 0 || height <= 0 {
            return;
        }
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

    /// Blit a decoded top-down BGRA `SkinBitmap` onto an opaque GDI DC (used in skin preview).
    pub fn draw_skin_bitmap(hdc: HDC, bmp: &SkinBitmap, dst_width: i32, dst_height: i32) {
        if dst_width <= 0 || dst_height <= 0 || bmp.width == 0 || bmp.height == 0 {
            return;
        }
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

    /// Create an antialiased GDI font suitable for alpha-mask compositing (no ClearType fringing).
    pub fn create_alpha_font(face: &str, height: i32, bold: bool) -> HFONT {
        create_font_with_quality(face, height, bold, u32::from(ANTIALIASED_QUALITY.0))
    }

    /// Create a ClearType GDI font for standard opaque controls and dialogs.
    pub fn create_font(face: &str, height: i32, bold: bool) -> HFONT {
        create_font_with_quality(face, height, bold, u32::from(CLEARTYPE_QUALITY.0))
    }

    fn create_font_with_quality(face: &str, height: i32, bold: bool, quality: u32) -> HFONT {
        let wide = to_wide(face);
        let weight = if bold { 600 } else { 400 };
        // SAFETY: `wide` is NUL-terminated.
        unsafe {
            CreateFontW(
                -height.abs().max(8),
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
                quality,
                u32::from(DEFAULT_PITCH.0),
                PCWSTR(wide.as_ptr()),
            )
        }
    }

    /// Draw UTF-8 text on an opaque GDI DC.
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
