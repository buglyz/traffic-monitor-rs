#![allow(dead_code)]

//! Core Win32 layered & GDI rendering primitives for floating window, taskbar window, and skin preview.

#[cfg(windows)]
mod gdi {
    use std::ffi::c_void;

    use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
        BLENDFUNCTION, BitBlt, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC,
        CreateDIBSection, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
        DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
        DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FillRect, GetDC,
        GetTextExtentPoint32W, HBITMAP, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PS_SOLID,
        ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor, StretchDIBits, TRANSPARENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
    use windows::core::PCWSTR;

    use crate::config::FontInfo;
    use crate::skin::{LoadedSkinImage, SkinAlignment};
    use crate::ui::d2d_text::{TextHAlign, draw_text_dwrite, measure_text_width_dwrite};
    use crate::win32::to_wide;

    /// Off-screen opaque GDI surface for standard controls and previews.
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

    struct GdiMaskSurface {
        dc: HDC,
        bmp: HBITMAP,
        old: HGDIOBJ,
        pixels: *mut u8,
    }

    impl Drop for GdiMaskSurface {
        fn drop(&mut self) {
            // SAFETY: Releases GDI mask DIB and DC owned by this fallback buffer.
            unsafe {
                SelectObject(self.dc, self.old);
                let _ = DeleteObject(self.bmp);
                let _ = DeleteDC(self.dc);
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
        mask: Option<GdiMaskSurface>,
    }

    impl LayeredSurface {
        pub fn new(width: i32, height: i32) -> Option<Self> {
            if width <= 0 || height <= 0 {
                return None;
            }
            let (mem_dc, bitmap, old_obj, pixels) = create_top_down_dib(width, height)?;
            Some(Self {
                width,
                height,
                mem_dc,
                bitmap,
                old_obj,
                pixels,
                mask: None,
            })
        }

        pub fn dc(&self) -> HDC {
            self.mem_dc
        }

        pub fn width(&self) -> i32 {
            self.width
        }

        pub fn height(&self) -> i32 {
            self.height
        }

        fn buf_mut(&mut self) -> &mut [u8] {
            let len = (self.width as usize) * (self.height as usize) * 4;
            // SAFETY: `self.pixels` points to `width * height * 4` bytes owned by `self.bitmap`.
            unsafe { std::slice::from_raw_parts_mut(self.pixels, len) }
        }

        fn ensure_mask(&mut self) -> Option<(HDC, *mut u8)> {
            if self.mask.is_none() {
                let (dc, bmp, old, pixels) = create_top_down_dib(self.width, self.height)?;
                self.mask = Some(GdiMaskSurface {
                    dc,
                    bmp,
                    old,
                    pixels,
                });
            }
            self.mask.as_ref().map(|m| (m.dc, m.pixels))
        }

        /// Clear entire canvas to transparent (`hit_testable=true` sets alpha=1 for Win11 taskbar).
        pub fn clear_transparent(&mut self, hit_testable: bool) {
            let buf = self.buf_mut();
            buf.fill(0);
            if hit_testable {
                for px in buf.as_chunks_mut::<4>().0 {
                    px[3] = 1;
                }
            }
        }

        /// Fill entire canvas with opaque color.
        pub fn fill_solid(&mut self, colorref: u32, alpha: u8) {
            let (r, g, b) = split_colorref(colorref);
            let pr = ((u16::from(r) * u16::from(alpha)) / 255) as u8;
            let pg = ((u16::from(g) * u16::from(alpha)) / 255) as u8;
            let pb = ((u16::from(b) * u16::from(alpha)) / 255) as u8;
            let buf = self.buf_mut();
            for px in buf.as_chunks_mut::<4>().0 {
                px[0] = pb;
                px[1] = pg;
                px[2] = pr;
                px[3] = alpha;
            }
        }

        /// Draw decoded RGBA skin image stretched to `(dst_x, dst_y, dst_w, dst_h)` with bilinear filtering.
        pub fn draw_image_stretched(
            &mut self,
            img: &LoadedSkinImage,
            dst_x: i32,
            dst_y: i32,
            dst_w: i32,
            dst_h: i32,
            global_alpha: u8,
        ) {
            if img.width == 0 || img.height == 0 || dst_w <= 0 || dst_h <= 0 {
                return;
            }
            let sw = img.width as usize;
            let sh = img.height as usize;
            let surf_w = self.width;
            let surf_h = self.height;
            let buf = self.buf_mut();

            let x0 = dst_x.max(0);
            let y0 = dst_y.max(0);
            let x1 = (dst_x + dst_w).min(surf_w);
            let y1 = (dst_y + dst_h).min(surf_h);
            if x1 <= x0 || y1 <= y0 {
                return;
            }

            let scale_x = (sw as f32) / (dst_w as f32);
            let scale_y = (sh as f32) / (dst_h as f32);

            for py in y0..y1 {
                let sy_f = ((py - dst_y) as f32 + 0.5) * scale_y - 0.5;
                let sy0 = (sy_f.floor().max(0.0) as usize).min(sh - 1);
                let sy1 = (sy0 + 1).min(sh - 1);
                let fy = (sy_f - sy0 as f32).clamp(0.0, 1.0);

                for px in x0..x1 {
                    let sx_f = ((px - dst_x) as f32 + 0.5) * scale_x - 0.5;
                    let sx0 = (sx_f.floor().max(0.0) as usize).min(sw - 1);
                    let sx1 = (sx0 + 1).min(sw - 1);
                    let fx = (sx_f - sx0 as f32).clamp(0.0, 1.0);

                    let c00 = sample_rgba(&img.rgba, sw, sx0, sy0);
                    let c10 = sample_rgba(&img.rgba, sw, sx1, sy0);
                    let c01 = sample_rgba(&img.rgba, sw, sx0, sy1);
                    let c11 = sample_rgba(&img.rgba, sw, sx1, sy1);

                    let r = bilerp(c00[0], c10[0], c01[0], c11[0], fx, fy);
                    let g = bilerp(c00[1], c10[1], c01[1], c11[1], fx, fy);
                    let b = bilerp(c00[2], c10[2], c01[2], c11[2], fx, fy);
                    let a_raw = bilerp(c00[3], c10[3], c01[3], c11[3], fx, fy);
                    let a = ((u16::from(a_raw) * u16::from(global_alpha)) / 255) as u8;

                    let d_idx = ((py * surf_w + px) * 4) as usize;
                    blend_over_premul(&mut buf[d_idx..d_idx + 4], r, g, b, a);
                }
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

        /// Direct port of `IDrawCommon::DrawRectOutLine(..., dot_line = true)` for taskbar usage graphs.
        pub fn draw_dashed_rect(&mut self, rect: RECT, colorref: u32, alpha: u8) {
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            if w <= 1 || h <= 1 || alpha == 0 {
                return;
            }
            let (r, g, b) = split_colorref(colorref);
            let stride = self.width;
            let max_w = self.width;
            let max_h = self.height;
            let buf = self.buf_mut();

            let mut plot = |px: i32, py: i32| {
                if px >= 0 && py >= 0 && px < max_w && py < max_h {
                    let idx = ((py * stride + px) * 4) as usize;
                    blend_over_premul(&mut buf[idx..idx + 4], r, g, b, alpha);
                }
            };

            let top = rect.top;
            let bottom = rect.bottom - 1;
            let left = rect.left;
            let right = rect.right - 1;

            for x in left..=right {
                if ((x - left) & 1) == 0 {
                    plot(x, top);
                    plot(x, bottom);
                }
            }
            for y in top..=bottom {
                if ((y - top) & 1) == 0 {
                    plot(left, y);
                    plot(right, y);
                }
            }
        }

        /// Direct port of `IDrawCommon::DrawLine(CPoint start_point, int height, COLORREF)` going upward.
        pub fn draw_vertical_bar(
            &mut self,
            x: i32,
            bottom: i32,
            height: i32,
            colorref: u32,
            alpha: u8,
        ) {
            if height <= 0 || x < 0 || x >= self.width || alpha == 0 {
                return;
            }
            let y0 = (bottom - height).max(0);
            let y1 = bottom.min(self.height);
            if y1 <= y0 {
                return;
            }
            let (r, g, b) = split_colorref(colorref);
            let stride = self.width;
            let buf = self.buf_mut();
            for y in y0..y1 {
                let idx = ((y * stride + x) * 4) as usize;
                blend_over_premul(&mut buf[idx..idx + 4], r, g, b, alpha);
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

            let Some((mask_dc, mask_pixels)) = self.ensure_mask() else {
                return;
            };
            let stride = self.width;
            let len = (self.width as usize) * (self.height as usize) * 4;
            {
                // SAFETY: `mask_pixels` points to `len` bytes owned by `self.mask`.
                let mask = unsafe { std::slice::from_raw_parts_mut(mask_pixels, len) };
                for py in y0..y1 {
                    let row_start = ((py * stride + x0) * 4) as usize;
                    let row_end = ((py * stride + x1) * 4) as usize;
                    mask[row_start..row_end].fill(0);
                }
            }

            let mut draw_rect = rect;
            // SAFETY: `mask_dc` and `font` are valid GDI handles.
            unsafe {
                let old_font = SelectObject(mask_dc, font);
                SetBkMode(mask_dc, TRANSPARENT);
                SetTextColor(mask_dc, COLORREF(0x00FF_FFFF));
                let _ = DrawTextW(mask_dc, &mut wide, &mut draw_rect, flags);
                SelectObject(mask_dc, old_font);
            }

            let (r, g, b) = split_colorref(colorref);
            // SAFETY: `pixels` and `mask_pixels` are distinct non-overlapping DIB allocations.
            let (dst, mask) = unsafe {
                (
                    std::slice::from_raw_parts_mut(self.pixels, len),
                    std::slice::from_raw_parts(mask_pixels, len),
                )
            };

            for py in y0..y1 {
                for px in x0..x1 {
                    let idx = ((py * stride + px) * 4) as usize;
                    let cov = mask[idx].max(mask[idx + 1]).max(mask[idx + 2]);
                    if cov > 0 {
                        blend_over_premul(&mut dst[idx..idx + 4], r, g, b, cov);
                    }
                }
            }
        }

        /// Render crisp text using Direct2D + DirectWrite grayscale antialiasing (exact upstream
        /// TaskBarDlgDrawCommon rendering engine), falling back to GDI alpha mask if D2D fails.
        #[allow(clippy::too_many_arguments)]
        pub fn draw_text_crisp(
            &mut self,
            font_info: &FontInfo,
            dpi: i32,
            fallback_font: HFONT,
            text: &str,
            rect: RECT,
            colorref: u32,
            align: TextHAlign,
        ) {
            let w = self.width;
            let h = self.height;
            if draw_text_dwrite(
                self.buf_mut(),
                w,
                h,
                font_info,
                dpi,
                text,
                rect,
                colorref,
                align,
            ) {
                return;
            }
            let h_flag = match align {
                TextHAlign::Left => DT_LEFT,
                TextHAlign::Center => DT_CENTER,
                TextHAlign::Right => DT_RIGHT,
            };
            let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | h_flag;
            self.draw_text_alpha(fallback_font, text, rect, colorref, flags);
        }

        /// Direct port of `CSkinFile::DrawSkinText` (LEFT / RIGHT / CENTER / SIDE) using DirectWrite.
        #[allow(clippy::too_many_arguments)]
        pub fn draw_skin_text(
            &mut self,
            font_info: &FontInfo,
            dpi: i32,
            fallback_font: HFONT,
            label: &str,
            value: &str,
            rect: RECT,
            colorref: u32,
            align: SkinAlignment,
        ) {
            let full = format!("{label}{value}");
            let rect_w = rect.right - rect.left;
            if align == SkinAlignment::Side
                && !label.is_empty()
                && measure_text_width_for_font(font_info, dpi, fallback_font, &full) < rect_w
            {
                self.draw_text_crisp(
                    font_info,
                    dpi,
                    fallback_font,
                    label,
                    rect,
                    colorref,
                    TextHAlign::Left,
                );
                self.draw_text_crisp(
                    font_info,
                    dpi,
                    fallback_font,
                    value,
                    rect,
                    colorref,
                    TextHAlign::Right,
                );
            } else {
                let h_align = match align {
                    SkinAlignment::Right => TextHAlign::Right,
                    SkinAlignment::Center => TextHAlign::Center,
                    SkinAlignment::Left | SkinAlignment::Side => TextHAlign::Left,
                };
                self.draw_text_crisp(
                    font_info,
                    dpi,
                    fallback_font,
                    &full,
                    rect,
                    colorref,
                    h_align,
                );
            }
        }

        /// Fix up zero-alpha pixels inside a region drawn by legacy GDI plugin `DrawItem`.
        pub fn restore_opaque_alpha_in_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
            let x0 = x.max(0);
            let y0 = y.max(0);
            let x1 = (x + w).min(self.width);
            let y1 = (y + h).min(self.height);
            if x1 <= x0 || y1 <= y0 {
                return;
            }
            let stride = self.width;
            let buf = self.buf_mut();
            for py in y0..y1 {
                for px in x0..x1 {
                    let idx = ((py * stride + px) * 4) as usize;
                    if buf[idx + 3] <= 1
                        && (buf[idx] != 0 || buf[idx + 1] != 0 || buf[idx + 2] != 0)
                    {
                        buf[idx + 3] = 255;
                    }
                }
            }
        }

        /// Commit surface pixels to a layered window via `UpdateLayeredWindow`.
        pub fn present(&self, hwnd: HWND, global_alpha: u8) -> bool {
            let sz = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: global_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            // SAFETY: `hwnd` is a layered window and `self.mem_dc` holds a 32-bit premultiplied DIB.
            unsafe {
                let screen_dc = GetDC(HWND::default());
                let res = UpdateLayeredWindow(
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
                res.is_ok()
            }
        }
    }

    impl Drop for LayeredSurface {
        fn drop(&mut self) {
            self.mask = None;
            // SAFETY: Releases main DIB section and memory DC owned by this surface.
            unsafe {
                SelectObject(self.mem_dc, self.old_obj);
                let _ = DeleteObject(self.bitmap);
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }

    /// Create a GDI font directly from upstream `FontInfo` and monitor DPI.
    pub fn create_font_from_info(info: &FontInfo, dpi: i32) -> HFONT {
        let face_w = to_wide(&info.name);
        let height = info.to_lf_height(dpi.max(96) as u32);
        let weight = if info.bold { 700 } else { 400 };
        // SAFETY: `face_w` is NUL-terminated.
        unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                u32::from(info.italic),
                u32::from(info.underline),
                u32::from(info.strike_out),
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                ANTIALIASED_QUALITY.0 as u32,
                DEFAULT_PITCH.0 as u32,
                PCWSTR(face_w.as_ptr()),
            )
        }
    }

    /// Measure text width via DirectWrite (matching `draw_text_crisp`), falling back to GDI.
    pub fn measure_text_width_for_font(
        font_info: &FontInfo,
        dpi: i32,
        fallback_font: HFONT,
        text: &str,
    ) -> i32 {
        measure_text_width_dwrite(font_info, dpi, text)
            .unwrap_or_else(|| measure_text_width(fallback_font, text))
    }

    /// Measure exact text pixel width using `GetTextExtentPoint32W` (GDI fallback).
    pub fn measure_text_width(font: HFONT, text: &str) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: Measuring text extents on a temporary compatible DC.
        unsafe {
            let screen = GetDC(HWND::default());
            let dc = CreateCompatibleDC(screen);
            let _ = ReleaseDC(HWND::default(), screen);
            if dc.is_invalid() {
                return 0;
            }
            let old = SelectObject(dc, font);
            let mut sz = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &wide, &mut sz);
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            sz.cx.max(0)
        }
    }

    pub fn delete_font(font: HFONT) {
        if !font.0.is_null() {
            // SAFETY: Frees GDI font handle created by `CreateFontW`.
            let _ = unsafe { DeleteObject(font) };
        }
    }

    /// Draw a decoded RGBA skin image onto an opaque GDI DC (alpha-blended over `bg_colorref`),
    /// used by `SkinDlg` preview (`CSkinPreviewView`).
    pub fn draw_image_on_dc(
        dc: HDC,
        img: &LoadedSkinImage,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        bg_colorref: u32,
    ) {
        if img.width == 0 || img.height == 0 || w <= 0 || h <= 0 {
            return;
        }
        let (br, bg, bb) = split_colorref(bg_colorref);
        let mut bgra = Vec::with_capacity(img.rgba.len());
        for px in img.rgba.as_chunks::<4>().0 {
            let a = u16::from(px[3]);
            let inv = 255 - a;
            let r = ((u16::from(px[0]) * a + u16::from(br) * inv) / 255) as u8;
            let g = ((u16::from(px[1]) * a + u16::from(bg) * inv) / 255) as u8;
            let b = ((u16::from(px[2]) * a + u16::from(bb) * inv) / 255) as u8;
            bgra.push(b);
            bgra.push(g);
            bgra.push(r);
            bgra.push(255);
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: img.width as i32,
                biHeight: -(img.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `bgra` matches exact dimensions of `bmi`.
        unsafe {
            let _ = StretchDIBits(
                dc,
                x,
                y,
                w,
                h,
                0,
                0,
                img.width as i32,
                img.height as i32,
                Some(bgra.as_ptr().cast::<c_void>()),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }

    pub fn fill_dc_rect(dc: HDC, rect: RECT, colorref: u32) {
        // SAFETY: Standard GDI brush fill.
        unsafe {
            let brush = CreateSolidBrush(COLORREF(colorref));
            let _ = FillRect(dc, &rect, brush);
            let _ = DeleteObject(brush);
        }
    }

    pub fn draw_dc_rect_border(dc: HDC, rect: RECT, colorref: u32) {
        // SAFETY: Standard GDI polyline border.
        unsafe {
            let pen = CreatePen(PS_SOLID, 1, COLORREF(colorref));
            let old_pen = SelectObject(dc, pen);
            let _ = windows::Win32::Graphics::Gdi::MoveToEx(dc, rect.left, rect.top, None);
            let _ = windows::Win32::Graphics::Gdi::LineTo(dc, rect.right - 1, rect.top);
            let _ = windows::Win32::Graphics::Gdi::LineTo(dc, rect.right - 1, rect.bottom - 1);
            let _ = windows::Win32::Graphics::Gdi::LineTo(dc, rect.left, rect.bottom - 1);
            let _ = windows::Win32::Graphics::Gdi::LineTo(dc, rect.left, rect.top);
            SelectObject(dc, old_pen);
            let _ = DeleteObject(pen);
        }
    }

    pub fn draw_dc_text(
        dc: HDC,
        font: HFONT,
        text: &str,
        mut rect: RECT,
        colorref: u32,
        flags: DRAW_TEXT_FORMAT,
    ) {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return;
        }
        // SAFETY: Valid GDI DC and font.
        unsafe {
            let old = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(colorref));
            let _ = DrawTextW(dc, &mut wide, &mut rect, flags);
            SelectObject(dc, old);
        }
    }

    fn create_top_down_dib(width: i32, height: i32) -> Option<(HDC, HBITMAP, HGDIOBJ, *mut u8)> {
        let bmi = BITMAPINFO {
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
        // SAFETY: Creates a 32-bit top-down DIB section.
        unsafe {
            let screen_dc = GetDC(HWND::default());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let _ = ReleaseDC(HWND::default(), screen_dc);
            if mem_dc.is_invalid() {
                return None;
            }
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(mem_dc);
                return None;
            };
            if bits.is_null() {
                let _ = DeleteObject(bitmap);
                let _ = DeleteDC(mem_dc);
                return None;
            }
            let old_obj = SelectObject(mem_dc, bitmap);
            Some((mem_dc, bitmap, old_obj, bits.cast::<u8>()))
        }
    }

    #[inline]
    fn sample_rgba(buf: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
        let idx = (y * w + x) * 4;
        if idx + 3 < buf.len() {
            [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
        } else {
            [0, 0, 0, 0]
        }
    }

    #[inline]
    fn bilerp(c00: u8, c10: u8, c01: u8, c11: u8, fx: f32, fy: f32) -> u8 {
        let top = f32::from(c00) * (1.0 - fx) + f32::from(c10) * fx;
        let bot = f32::from(c01) * (1.0 - fx) + f32::from(c11) * fx;
        (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8
    }

    #[inline]
    fn split_colorref(cr: u32) -> (u8, u8, u8) {
        (
            (cr & 0xFF) as u8,
            ((cr >> 8) & 0xFF) as u8,
            ((cr >> 16) & 0xFF) as u8,
        )
    }

    #[inline]
    fn blend_over_premul(dst: &mut [u8], r: u8, g: u8, b: u8, a: u8) {
        if a == 0 {
            return;
        }
        let a_u = u16::from(a);
        let sr = (u16::from(r) * a_u + 127) / 255;
        let sg = (u16::from(g) * a_u + 127) / 255;
        let sb = (u16::from(b) * a_u + 127) / 255;
        if a == 255 {
            dst[0] = sb as u8;
            dst[1] = sg as u8;
            dst[2] = sr as u8;
            dst[3] = 255;
            return;
        }
        let inv = 255 - a_u;
        dst[0] = (sb + (u16::from(dst[0]) * inv + 127) / 255).min(255) as u8;
        dst[1] = (sg + (u16::from(dst[1]) * inv + 127) / 255).min(255) as u8;
        dst[2] = (sr + (u16::from(dst[2]) * inv + 127) / 255).min(255) as u8;
        dst[3] = (a_u + (u16::from(dst[3]) * inv + 127) / 255).min(255) as u8;
    }
}

#[cfg(windows)]
pub use gdi::{
    LayeredSurface, create_font_from_info, delete_font, draw_dc_rect_border, draw_dc_text,
    draw_image_on_dc, fill_dc_rect, measure_text_width_for_font,
};
