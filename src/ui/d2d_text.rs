//! Direct2D + DirectWrite crisp grayscale antialiased text renderer.
//! Direct port of upstream `TaskBarDlgDrawCommon.cpp` DirectWrite text layout & rendering,
//! targeting our 32-bit premultiplied BGRA DIB via `ID2D1DCRenderTarget::BindDC`.

#[cfg(windows)]
mod win {
    use std::cell::RefCell;

    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D_POINT_2F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
        D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
        D2D1_RENDER_TARGET_USAGE_NONE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
        ID2D1DCRenderTarget, ID2D1Factory,
    };
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
        DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::{GdiFlush, HDC};
    use windows::core::PCWSTR;

    use crate::config::FontInfo;
    use crate::win32::to_wide;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TextHAlign {
        Left,
        Center,
        Right,
    }

    struct D2dEngine {
        _d2d_factory: ID2D1Factory,
        dwrite_factory: IDWriteFactory,
        dc_rt: ID2D1DCRenderTarget,
        cached_format_key: String,
        cached_format: Option<IDWriteTextFormat>,
    }

    impl D2dEngine {
        fn try_new() -> Option<Self> {
            // SAFETY: Creating standard single-threaded Direct2D factory, shared DirectWrite
            // factory, and premultiplied BGRA DC render target at 1:1 pixel mapping (96 DPI).
            unsafe {
                let d2d_factory: ID2D1Factory =
                    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
                let dwrite_factory: IDWriteFactory =
                    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;

                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    usage: D2D1_RENDER_TARGET_USAGE_NONE,
                    minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
                };
                let dc_rt = d2d_factory.CreateDCRenderTarget(&props).ok()?;
                dc_rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

                Some(Self {
                    _d2d_factory: d2d_factory,
                    dwrite_factory,
                    dc_rt,
                    cached_format_key: String::new(),
                    cached_format: None,
                })
            }
        }

        fn get_or_create_format(&mut self, font: &FontInfo, dpi: i32) -> Option<IDWriteTextFormat> {
            let eff_dpi = dpi.max(96);
            let px_size = (font.size.clamp(5, 72) as f32) * (eff_dpi as f32) / 72.0;
            let key = format!(
                "{}|{:.2}|{}|{}",
                font.name, px_size, font.bold, font.italic
            );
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
            dc: HDC,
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
            if rw <= 0.0 || rh <= 0.0 || text.is_empty() || surface_w <= 0 || surface_h <= 0 {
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

            let bind_rc = RECT {
                left: 0,
                top: 0,
                right: surface_w,
                bottom: surface_h,
            };

            let r = (colorref & 0xFF) as f32 / 255.0;
            let g = ((colorref >> 8) & 0xFF) as f32 / 255.0;
            let b = ((colorref >> 16) & 0xFF) as f32 / 255.0;
            let color = D2D1_COLOR_F { r, g, b, a: 1.0 };

            // SAFETY: Binding Direct2D DC render target to our premultiplied 32-bit DIB and
            // drawing DirectWrite text layout with grayscale subpixel antialiasing.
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

                let _ = GdiFlush();
                if self.dc_rt.BindDC(dc, &bind_rc).is_err() {
                    return false;
                }
                let Ok(brush) = self.dc_rt.CreateSolidColorBrush(&color, None) else {
                    return false;
                };

                self.dc_rt.BeginDraw();
                self.dc_rt
                    .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.dc_rt.DrawTextLayout(
                    D2D_POINT_2F {
                        x: rect.left as f32,
                        y: rect.top as f32,
                    },
                    &layout,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
                self.dc_rt.EndDraw(None, None).is_ok()
            }
        }
    }

    thread_local! {
        static ENGINE: RefCell<Option<Option<D2dEngine>>> = const { RefCell::new(None) };
    }

    fn with_engine<R>(f: impl FnOnce(&mut D2dEngine) -> R) -> Option<R> {
        ENGINE
            .try_with(|cell| {
                let mut guard = cell.try_borrow_mut().ok()?;
                if guard.is_none() {
                    *guard = Some(D2dEngine::try_new());
                }
                guard.as_mut()?.as_mut().map(f)
            })
            .ok()
            .flatten()
    }

    pub fn measure_text_width_dwrite(font: &FontInfo, dpi: i32, text: &str) -> Option<i32> {
        with_engine(|eng| eng.measure_width(font, dpi, text)).flatten()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_dwrite(
        dc: HDC,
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
                dc, surface_w, surface_h, font, dpi, text, rect, colorref, align,
            )
        })
        .unwrap_or(false)
    }
}

#[cfg(windows)]
pub use win::{TextHAlign, draw_text_dwrite, measure_text_width_dwrite};
