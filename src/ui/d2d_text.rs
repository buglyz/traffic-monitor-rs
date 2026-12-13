//! Pure DirectWrite crisp symmetric grayscale antialiased text renderer (`dwrite.dll` only).
//!
//! Rasterizes DirectWrite `IDWriteTextLayout` glyph runs directly onto our 32-bit premultiplied
//! BGRA DIB via `IDWriteTextRenderer` + `IDWriteGlyphRunAnalysis` — completely eliminating
//! `d2d1.dll`, `d3d11.dll`, `D3D10Warp.dll`, and all GPU driver allocations (~30–40 MB saved)
//! while preserving exact Windows 11 DirectWrite font sharpness and fallback quality.

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::ffi::c_void;

    use windows::Win32::Foundation::{BOOL, RECT};
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_GLYPH_RUN,
        DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_MATRIX, DWRITE_MEASURING_MODE,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
        DWRITE_STRIKETHROUGH, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
        DWRITE_TEXTURE_ALIASED_1x1, DWRITE_TEXTURE_CLEARTYPE_3x1, DWRITE_UNDERLINE,
        DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteInlineObject,
        IDWritePixelSnapping_Impl, IDWriteTextFormat, IDWriteTextRenderer,
        IDWriteTextRenderer_Impl,
    };
    use windows::core::{IUnknown, PCWSTR, Result as WinResult, implement};

    use crate::config::FontInfo;
    use crate::win32::to_wide;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TextHAlign {
        Left,
        Center,
        Right,
    }

    struct DibDrawContext<'a> {
        pixels: &'a mut [u8],
        surface_w: i32,
        surface_h: i32,
        clip: RECT,
        r: u8,
        g: u8,
        b: u8,
        scratch: &'a mut Vec<u8>,
    }

    #[inline]
    fn blend_over_premul(dst: &mut [u8], r: u8, g: u8, b: u8, a: u8) {
        if a == 0 {
            return;
        }
        let sa = u32::from(a);
        let inv = 255 - sa;
        let sb = (u32::from(b) * sa + 127) / 255;
        let sg = (u32::from(g) * sa + 127) / 255;
        let sr = (u32::from(r) * sa + 127) / 255;

        dst[0] = (sb + (u32::from(dst[0]) * inv + 127) / 255).min(255) as u8;
        dst[1] = (sg + (u32::from(dst[1]) * inv + 127) / 255).min(255) as u8;
        dst[2] = (sr + (u32::from(dst[2]) * inv + 127) / 255).min(255) as u8;
        dst[3] = (sa + (u32::from(dst[3]) * inv + 127) / 255).min(255) as u8;
    }

    fn fill_line_clipped(ctx: &mut DibDrawContext<'_>, x0: i32, y0: i32, x1: i32, y1: i32) {
        let cx0 = x0.max(ctx.clip.left).max(0);
        let cy0 = y0.max(ctx.clip.top).max(0);
        let cx1 = x1.min(ctx.clip.right).min(ctx.surface_w);
        let cy1 = y1.min(ctx.clip.bottom).min(ctx.surface_h);
        if cx1 <= cx0 || cy1 <= cy0 {
            return;
        }
        let stride = ctx.surface_w;
        for py in cy0..cy1 {
            for px in cx0..cx1 {
                let idx = ((py * stride + px) * 4) as usize;
                blend_over_premul(&mut ctx.pixels[idx..idx + 4], ctx.r, ctx.g, ctx.b, 255);
            }
        }
    }

    #[implement(IDWriteTextRenderer)]
    struct DibTextRenderer {
        factory: IDWriteFactory,
    }

    impl IDWritePixelSnapping_Impl for DibTextRenderer_Impl {
        fn IsPixelSnappingDisabled(&self, _clientdrawingcontext: *const c_void) -> WinResult<BOOL> {
            Ok(BOOL(0))
        }

        fn GetCurrentTransform(
            &self,
            _clientdrawingcontext: *const c_void,
            transform: *mut DWRITE_MATRIX,
        ) -> WinResult<()> {
            if !transform.is_null() {
                // SAFETY: `transform` is a non-null out pointer provided by DirectWrite.
                unsafe {
                    *transform = DWRITE_MATRIX {
                        m11: 1.0,
                        m12: 0.0,
                        m21: 0.0,
                        m22: 1.0,
                        dx: 0.0,
                        dy: 0.0,
                    };
                }
            }
            Ok(())
        }

        fn GetPixelsPerDip(&self, _clientdrawingcontext: *const c_void) -> WinResult<f32> {
            Ok(1.0)
        }
    }

    impl IDWriteTextRenderer_Impl for DibTextRenderer_Impl {
        fn DrawGlyphRun(
            &self,
            clientdrawingcontext: *const c_void,
            baselineoriginx: f32,
            baselineoriginy: f32,
            measuringmode: DWRITE_MEASURING_MODE,
            glyphrun: *const DWRITE_GLYPH_RUN,
            _glyphrundescription: *const DWRITE_GLYPH_RUN_DESCRIPTION,
            _clientdrawingeffect: Option<&IUnknown>,
        ) -> WinResult<()> {
            if clientdrawingcontext.is_null() || glyphrun.is_null() {
                return Ok(());
            }
            // SAFETY: `clientdrawingcontext` points to our stack-allocated `DibDrawContext` for the
            // duration of `IDWriteTextLayout::Draw`, and `glyphrun` is supplied by DirectWrite.
            let ctx = unsafe { &mut *(clientdrawingcontext as *mut DibDrawContext<'_>) };
            let analysis = unsafe {
                self.factory.CreateGlyphRunAnalysis(
                    glyphrun,
                    1.0,
                    None,
                    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                    measuringmode,
                    baselineoriginx,
                    baselineoriginy,
                )
            }?;

            // Prefer 3x1 symmetric ClearType alpha texture averaged to crisp grayscale coverage;
            // fall back to 1x1 aliased alpha texture for bitmap-only glyphs.
            let mut tex_type = DWRITE_TEXTURE_CLEARTYPE_3x1;
            let mut bpp = 3usize;
            let mut bounds =
                unsafe { analysis.GetAlphaTextureBounds(tex_type) }.unwrap_or_default();
            if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
                tex_type = DWRITE_TEXTURE_ALIASED_1x1;
                bpp = 1;
                bounds = unsafe { analysis.GetAlphaTextureBounds(tex_type) }.unwrap_or_default();
            }

            let bw = bounds.right - bounds.left;
            let bh = bounds.bottom - bounds.top;
            if bw <= 0 || bh <= 0 {
                return Ok(());
            }

            let needed = (bw as usize)
                .saturating_mul(bh as usize)
                .saturating_mul(bpp);
            if ctx.scratch.len() < needed {
                ctx.scratch.resize(needed, 0);
            }
            // SAFETY: `ctx.scratch[..needed]` matches exact bounds * bpp returned by DirectWrite.
            unsafe {
                analysis.CreateAlphaTexture(tex_type, &bounds, &mut ctx.scratch[..needed])?;
            }

            let x0 = bounds.left.max(ctx.clip.left).max(0);
            let y0 = bounds.top.max(ctx.clip.top).max(0);
            let x1 = bounds.right.min(ctx.clip.right).min(ctx.surface_w);
            let y1 = bounds.bottom.min(ctx.clip.bottom).min(ctx.surface_h);
            if x1 <= x0 || y1 <= y0 {
                return Ok(());
            }

            let stride = ctx.surface_w;
            for py in y0..y1 {
                let sy = (py - bounds.top) as usize;
                for px in x0..x1 {
                    let sx = (px - bounds.left) as usize;
                    let cov = if bpp == 3 {
                        let s = (sy * (bw as usize) + sx) * 3;
                        ((u32::from(ctx.scratch[s])
                            + u32::from(ctx.scratch[s + 1])
                            + u32::from(ctx.scratch[s + 2])
                            + 1)
                            / 3) as u8
                    } else {
                        ctx.scratch[sy * (bw as usize) + sx]
                    };
                    if cov > 0 {
                        let d = ((py * stride + px) * 4) as usize;
                        blend_over_premul(&mut ctx.pixels[d..d + 4], ctx.r, ctx.g, ctx.b, cov);
                    }
                }
            }
            Ok(())
        }

        fn DrawUnderline(
            &self,
            clientdrawingcontext: *const c_void,
            baselineoriginx: f32,
            baselineoriginy: f32,
            underline: *const DWRITE_UNDERLINE,
            _clientdrawingeffect: Option<&IUnknown>,
        ) -> WinResult<()> {
            if clientdrawingcontext.is_null() || underline.is_null() {
                return Ok(());
            }
            // SAFETY: Valid draw context & DirectWrite underline descriptor.
            let (ctx, u) = unsafe {
                (
                    &mut *(clientdrawingcontext as *mut DibDrawContext<'_>),
                    &*underline,
                )
            };
            let x0 = baselineoriginx.round() as i32;
            let x1 = (baselineoriginx + u.width).round() as i32;
            let y0 = (baselineoriginy + u.offset).round() as i32;
            let h = u.thickness.round().max(1.0) as i32;
            fill_line_clipped(ctx, x0, y0, x1, y0 + h);
            Ok(())
        }

        fn DrawStrikethrough(
            &self,
            clientdrawingcontext: *const c_void,
            baselineoriginx: f32,
            baselineoriginy: f32,
            strikethrough: *const DWRITE_STRIKETHROUGH,
            _clientdrawingeffect: Option<&IUnknown>,
        ) -> WinResult<()> {
            if clientdrawingcontext.is_null() || strikethrough.is_null() {
                return Ok(());
            }
            // SAFETY: Valid draw context & DirectWrite strikethrough descriptor.
            let (ctx, st) = unsafe {
                (
                    &mut *(clientdrawingcontext as *mut DibDrawContext<'_>),
                    &*strikethrough,
                )
            };
            let x0 = baselineoriginx.round() as i32;
            let x1 = (baselineoriginx + st.width).round() as i32;
            let y0 = (baselineoriginy + st.offset).round() as i32;
            let h = st.thickness.round().max(1.0) as i32;
            fill_line_clipped(ctx, x0, y0, x1, y0 + h);
            Ok(())
        }

        fn DrawInlineObject(
            &self,
            _clientdrawingcontext: *const c_void,
            _originx: f32,
            _originy: f32,
            _inlineobject: Option<&IDWriteInlineObject>,
            _issideways: BOOL,
            _isrighttoleft: BOOL,
            _clientdrawingeffect: Option<&IUnknown>,
        ) -> WinResult<()> {
            Ok(())
        }
    }

    struct DWriteEngine {
        dwrite_factory: IDWriteFactory,
        renderer: IDWriteTextRenderer,
        cached_format_key: String,
        cached_format: Option<IDWriteTextFormat>,
        scratch: Vec<u8>,
    }

    impl DWriteEngine {
        fn try_new() -> Option<Self> {
            // SAFETY: Creating standard shared DirectWrite factory (`dwrite.dll` only, no D2D/D3D).
            let dwrite_factory: IDWriteFactory =
                unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok()?;
            let renderer: IDWriteTextRenderer = DibTextRenderer {
                factory: dwrite_factory.clone(),
            }
            .into();
            Some(Self {
                dwrite_factory,
                renderer,
                cached_format_key: String::new(),
                cached_format: None,
                scratch: Vec::with_capacity(4096),
            })
        }

        fn get_or_create_format(&mut self, font: &FontInfo, dpi: i32) -> Option<IDWriteTextFormat> {
            let eff_dpi = dpi.max(96);
            let px_size = (font.size.clamp(5, 72) as f32) * (eff_dpi as f32) / 72.0;
            let key = format!("{}|{:.2}|{}|{}", font.name, px_size, font.bold, font.italic);
            if self.cached_format_key == key
                && let Some(ref fmt) = self.cached_format
            {
                return Some(fmt.clone());
            }

            let face_w = to_wide(&font.name);
            let locale_w = to_wide("zh-CN");
            let weight = DWRITE_FONT_WEIGHT(if font.bold { 700 } else { 400 });
            let style = if font.italic {
                DWRITE_FONT_STYLE_ITALIC
            } else {
                DWRITE_FONT_STYLE_NORMAL
            };

            // SAFETY: Creating DirectWrite text format with NUL-terminated family & locale strings.
            let fmt = unsafe {
                self.dwrite_factory.CreateTextFormat(
                    PCWSTR(face_w.as_ptr()),
                    None,
                    weight,
                    style,
                    DWRITE_FONT_STRETCH_NORMAL,
                    px_size,
                    PCWSTR(locale_w.as_ptr()),
                )
            }
            .ok()?;

            // SAFETY: Configuring single-line centered paragraph layout matching upstream.
            unsafe {
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }

            self.cached_format_key = key;
            self.cached_format = Some(fmt.clone());
            Some(fmt)
        }

        fn measure_width(&mut self, font: &FontInfo, dpi: i32, text: &str) -> Option<i32> {
            if text.is_empty() {
                return Some(0);
            }
            let fmt = self.get_or_create_format(font, dpi)?;
            let wide: Vec<u16> = text.encode_utf16().collect();
            // SAFETY: Creating unbounded single-line DirectWrite layout for exact width metrics.
            unsafe {
                let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let layout = self
                    .dwrite_factory
                    .CreateTextLayout(&wide, &fmt, 4096.0, 256.0)
                    .ok()?;
                let mut metrics = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut metrics).ok()?;
                Some(metrics.widthIncludingTrailingWhitespace.ceil().max(0.0) as i32)
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn draw_text(
            &mut self,
            pixels: &mut [u8],
            surface_w: i32,
            surface_h: i32,
            font: &FontInfo,
            dpi: i32,
            text: &str,
            rect: RECT,
            colorref: u32,
            align: TextHAlign,
        ) -> bool {
            let rw = (rect.right - rect.left) as f32;
            let rh = (rect.bottom - rect.top) as f32;
            if rw <= 0.0 || rh <= 0.0 || surface_w <= 0 || surface_h <= 0 || text.is_empty() {
                return true;
            }
            let Some(fmt) = self.get_or_create_format(font, dpi) else {
                return false;
            };
            let wide: Vec<u16> = text.encode_utf16().collect();
            if wide.is_empty() {
                return true;
            }

            let dwrite_align = match align {
                TextHAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextHAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextHAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            };

            let r = (colorref & 0xFF) as u8;
            let g = ((colorref >> 8) & 0xFF) as u8;
            let b = ((colorref >> 16) & 0xFF) as u8;

            // SAFETY: Creating DirectWrite text layout and rendering synchronously into our DIB.
            unsafe {
                let _ = fmt.SetTextAlignment(dwrite_align);
                let Ok(layout) = self.dwrite_factory.CreateTextLayout(&wide, &fmt, rw, rh) else {
                    return false;
                };
                if font.underline {
                    let range = DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: wide.len() as u32,
                    };
                    let _ = layout.SetUnderline(true, range);
                }
                if font.strike_out {
                    let range = DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: wide.len() as u32,
                    };
                    let _ = layout.SetStrikethrough(true, range);
                }

                let mut ctx = DibDrawContext {
                    pixels,
                    surface_w,
                    surface_h,
                    clip: rect,
                    r,
                    g,
                    b,
                    scratch: &mut self.scratch,
                };
                let ctx_ptr = (&mut ctx as *mut DibDrawContext<'_>).cast::<c_void>();
                layout
                    .Draw(
                        Some(ctx_ptr),
                        &self.renderer,
                        rect.left as f32,
                        rect.top as f32,
                    )
                    .is_ok()
            }
        }
    }

    thread_local! {
        static ENGINE: RefCell<Option<Option<DWriteEngine>>> = const { RefCell::new(None) };
    }

    fn with_engine<R>(f: impl FnOnce(&mut DWriteEngine) -> R) -> Option<R> {
        ENGINE.with(|cell| {
            let mut guard = cell.borrow_mut();
            if guard.is_none() {
                *guard = Some(DWriteEngine::try_new());
            }
            guard.as_mut().and_then(Option::as_mut).map(f)
        })
    }

    pub fn measure_text_width_dwrite(font: &FontInfo, dpi: i32, text: &str) -> Option<i32> {
        with_engine(|eng| eng.measure_width(font, dpi, text)).flatten()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_dwrite(
        pixels: &mut [u8],
        surface_w: i32,
        surface_h: i32,
        font: &FontInfo,
        dpi: i32,
        text: &str,
        rect: RECT,
        colorref: u32,
        align: TextHAlign,
    ) -> bool {
        with_engine(|eng| {
            eng.draw_text(
                pixels, surface_w, surface_h, font, dpi, text, rect, colorref, align,
            )
        })
        .unwrap_or(false)
    }
}

#[cfg(windows)]
pub use win::{TextHAlign, draw_text_dwrite, measure_text_width_dwrite};
