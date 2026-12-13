//! Direct port of upstream `SkinFile.h` / `SkinFile.cpp`.

pub mod loader;

use std::collections::BTreeMap;

pub use loader::{list_available_skins, load_skin_by_name};

use crate::config::{DisplayItem, FloatingConfig, FontInfo, colorref};
use crate::win32::scale_dpi;

/// Upstream `CSkinFile::Alignment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkinAlignment {
    #[default]
    Left = 0,
    Right = 1,
    Center = 2,
    Side = 3,
}

impl SkinAlignment {
    pub const fn from_int(v: i32) -> Self {
        match v {
            1 => Self::Right,
            2 => Self::Center,
            3 => Self::Side,
            _ => Self::Left,
        }
    }
}

/// Upstream `CSkinFile::LayoutItem` (stored in 96-DPI units, scaled via `scale_dpi`).
#[derive(Debug, Clone, Copy, Default)]
pub struct SkinLayoutItem {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub align: SkinAlignment,
    pub show: bool,
}

/// Upstream `CSkinFile::Layout`.
#[derive(Debug, Clone, Default)]
pub struct SkinLayout {
    pub width: i32,
    pub height: i32,
    pub items: BTreeMap<DisplayItem, SkinLayoutItem>,
    pub plugin_items: BTreeMap<String, SkinLayoutItem>,
}

/// Upstream `CSkinFile::LayoutInfo`.
#[derive(Debug, Clone)]
pub struct SkinLayoutInfo {
    pub text_height: i32,
    pub no_label: bool,
    pub layout_l: SkinLayout,
    pub layout_s: SkinLayout,
}

impl Default for SkinLayoutInfo {
    fn default() -> Self {
        Self {
            text_height: 20,
            no_label: false,
            layout_l: SkinLayout {
                width: 220,
                height: 43,
                ..SkinLayout::default()
            },
            layout_s: SkinLayout {
                width: 220,
                height: 28,
                ..SkinLayout::default()
            },
        }
    }
}

/// Upstream `CSkinFile::PreviewInfo`.
#[derive(Debug, Clone, Copy)]
pub struct SkinPreviewInfo {
    pub width: i32,
    pub height: i32,
    pub l_x: i32,
    pub l_y: i32,
    pub s_x: i32,
    pub s_y: i32,
}

impl Default for SkinPreviewInfo {
    fn default() -> Self {
        Self {
            width: 238,
            height: 105,
            l_x: 0,
            l_y: 47,
            s_x: 0,
            s_y: 0,
        }
    }
}

/// Upstream `CSkinFile::SkinInfo`.
#[derive(Debug, Clone, Default)]
pub struct SkinInfo {
    pub text_colors: Vec<u32>,
    pub specify_each_item_color: bool,
    pub skin_author: String,
    pub font_info: Option<FontInfo>,
    pub display_text: BTreeMap<String, String>,
}

impl SkinInfo {
    pub fn text_color_at(&self, index: usize) -> u32 {
        self.text_colors
            .get(index)
            .or_else(|| self.text_colors.first())
            .copied()
            .unwrap_or(colorref(255, 255, 255))
    }
}

/// Decoded RGBA image buffer for `background.png/bmp` and `background_l.png/bmp`.
#[derive(Debug, Clone)]
pub struct LoadedSkinImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Complete skin asset matching upstream `CSkinFile`.
#[derive(Debug, Clone)]
pub struct SkinFile {
    pub name: String,
    pub info: SkinInfo,
    pub layout: SkinLayoutInfo,
    pub preview: SkinPreviewInfo,
    #[allow(dead_code)]
    pub plugin_map: BTreeMap<String, String>,
    #[allow(dead_code)]
    pub is_png: bool,
    pub background_s: Option<LoadedSkinImage>,
    pub background_l: Option<LoadedSkinImage>,
    pub is_error: bool,
}

impl SkinFile {
    pub fn active_layout(&self, show_more_info: bool) -> &SkinLayout {
        if show_more_info {
            &self.layout.layout_l
        } else {
            &self.layout.layout_s
        }
    }

    pub fn active_background(&self, show_more_info: bool) -> Option<&LoadedSkinImage> {
        if show_more_info {
            self.background_l.as_ref().or(self.background_s.as_ref())
        } else {
            self.background_s.as_ref().or(self.background_l.as_ref())
        }
    }

    pub fn scaled_window_size(&self, show_more_info: bool, dpi: i32) -> (i32, i32) {
        let lay = self.active_layout(show_more_info);
        (
            scale_dpi(lay.width.max(40), dpi),
            scale_dpi(lay.height.max(16), dpi),
        )
    }

    pub fn scaled_text_height(&self, dpi: i32) -> i32 {
        scale_dpi(self.layout.text_height.max(10), dpi)
    }

    /// Upstream `CSkinManager::SkinSettingDataFronSkin` — applies skin default font, colors, and labels to `FloatingConfig`.
    pub fn apply_defaults_to_floating(&self, floating: &mut FloatingConfig) {
        floating.skin_name = self.name.clone();
        floating.public.specify_each_item_color = self.info.specify_each_item_color;
        if let Some(font) = &self.info.font_info {
            floating.public.font = font.clone();
        } else {
            floating.public.font = FontInfo {
                name: "微软雅黑".to_owned(),
                size: 10,
                ..FontInfo::default()
            };
        }
        if !self.info.text_colors.is_empty() {
            floating.text_colors.clear();
            for (idx, &di) in DisplayItem::ALL.iter().enumerate() {
                floating
                    .text_colors
                    .insert(di, self.info.text_color_at(idx));
            }
        }
        for (k, v) in &self.info.display_text {
            floating.public.disp_str.insert(k.clone(), v.clone());
        }
    }

    /// Resolve text color for a display item from skin defaults.
    pub fn preview_color_for(&self, item: DisplayItem) -> u32 {
        if self.info.specify_each_item_color {
            self.info.text_color_at(item as usize)
        } else {
            self.info.text_color_at(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_official_default_skin() {
        let skin = loader::load_embedded_default_skin();
        assert_eq!(skin.name, "0默认皮肤");
        assert!(skin.is_png);
        assert!(skin.background_s.is_some());
        assert!(skin.background_l.is_some());
        assert_eq!(skin.layout.layout_l.width, 232);
        assert_eq!(skin.layout.layout_l.height, 55);
        assert_eq!(skin.layout.layout_s.width, 232);
        assert_eq!(skin.layout.layout_s.height, 40);
        assert_eq!(skin.info.text_color_at(0), 16384);
    }
}
