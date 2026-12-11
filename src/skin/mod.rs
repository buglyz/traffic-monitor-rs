use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// Decoded BGRA bitmap ready for GDI blitting.
#[derive(Debug, Clone)]
pub struct SkinBitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Visual configuration for the floating monitor window.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinTheme {
    pub id: String,
    pub name: String,
    pub author: String,
    pub width: i32,
    pub height: i32,
    pub extended_height: i32,
    pub font_name: String,
    pub font_size: i32,
    pub background_color: String,
    pub border_color: String,
    pub text_color: String,
    pub up_color: String,
    pub down_color: String,
    pub cpu_color: String,
    pub memory_color: String,
    pub gpu_color: String,
    pub disk_color: String,
    pub corner_radius: i32,
    pub background_image: Option<String>,
    #[serde(skip)]
    pub decoded_bg: Option<SkinBitmap>,
}

impl Default for SkinTheme {
    fn default() -> Self {
        Self::dark_builtin()
    }
}

impl SkinTheme {
    pub fn dark_builtin() -> Self {
        Self {
            id: "default".to_owned(),
            name: "深邃炭黑 (Default)".to_owned(),
            author: "traffic-monitor-rs".to_owned(),
            width: 230,
            height: 46,
            extended_height: 84,
            font_name: "Segoe UI".to_owned(),
            font_size: 13,
            background_color: "#1F2329".to_owned(),
            border_color: "#3A404A".to_owned(),
            text_color: "#E6EDF3".to_owned(),
            up_color: "#7EE787".to_owned(),
            down_color: "#79C0FF".to_owned(),
            cpu_color: "#FFA657".to_owned(),
            memory_color: "#D2A8FF".to_owned(),
            gpu_color: "#FF7B72".to_owned(),
            disk_color: "#A5D6FF".to_owned(),
            corner_radius: 8,
            background_image: None,
            decoded_bg: None,
        }
    }

    pub fn light_builtin() -> Self {
        Self {
            id: "light".to_owned(),
            name: "素雅浅白 (Light)".to_owned(),
            author: "traffic-monitor-rs".to_owned(),
            width: 230,
            height: 46,
            extended_height: 84,
            font_name: "Segoe UI".to_owned(),
            font_size: 13,
            background_color: "#F8FAFC".to_owned(),
            border_color: "#CBD5E1".to_owned(),
            text_color: "#1E293B".to_owned(),
            up_color: "#15803D".to_owned(),
            down_color: "#0369A1".to_owned(),
            cpu_color: "#C2410C".to_owned(),
            memory_color: "#6D28D9".to_owned(),
            gpu_color: "#B91C1C".to_owned(),
            disk_color: "#0F766E".to_owned(),
            corner_radius: 8,
            background_image: None,
            decoded_bg: None,
        }
    }

    /// List available skins from disk plus built-in fallbacks.
    pub fn list_available(skins_root: &Path) -> Vec<String> {
        let mut names = vec!["default".to_owned(), "light".to_owned()];
        if let Ok(entries) = fs::read_dir(skins_root) {
            for entry in entries.flatten() {
                if entry.path().is_dir()
                    && let Some(name) = entry.file_name().to_str()
                    && !names.iter().any(|existing| existing == name)
                {
                    names.push(name.to_owned());
                }
            }
        }
        names
    }

    /// Load a skin by directory name, supporting `skin.toml` and basic legacy `skin.xml`.
    pub fn load(skins_root: &Path, skin_id: &str) -> Self {
        let dir = skins_root.join(skin_id);
        let toml_path = dir.join("skin.toml");
        if toml_path.exists()
            && let Ok(mut theme) = Self::load_toml(&toml_path, skin_id)
        {
            theme.load_optional_background(&dir);
            return theme;
        }

        let xml_path = dir.join("skin.xml");
        if xml_path.exists()
            && let Ok(mut theme) = Self::load_legacy_xml(&xml_path, skin_id)
        {
            theme.load_optional_background(&dir);
            return theme;
        }

        if skin_id.eq_ignore_ascii_case("light") {
            Self::light_builtin()
        } else {
            Self::dark_builtin()
        }
    }

    fn load_toml(path: &Path, skin_id: &str) -> AppResult<Self> {
        let raw = fs::read_to_string(path)?;
        let mut theme: Self = toml::from_str(&raw)?;
        theme.id = skin_id.to_owned();
        theme.width = theme.width.clamp(160, 520);
        theme.height = theme.height.clamp(36, 200);
        theme.extended_height = theme.extended_height.clamp(theme.height, 300);
        Ok(theme)
    }

    fn load_legacy_xml(path: &Path, skin_id: &str) -> AppResult<Self> {
        let raw = fs::read_to_string(path)?;
        let mut theme = Self::dark_builtin();
        theme.id = skin_id.to_owned();
        theme.name = extract_xml_tag(&raw, "skin_author")
            .map(|author| format!("{skin_id} ({author})"))
            .unwrap_or_else(|| skin_id.to_owned());
        if let Some(color_str) = extract_xml_tag(&raw, "text_color")
            && let Ok(color_val) = color_str.trim().parse::<u32>()
        {
            let r = color_val & 0xFF;
            let g = (color_val >> 8) & 0xFF;
            let b = (color_val >> 16) & 0xFF;
            let hex = format!("#{r:02X}{g:02X}{b:02X}");
            theme.text_color = hex.clone();
            theme.up_color = hex.clone();
            theme.down_color = hex;
        }
        if let Some(font_name) = extract_xml_tag(&raw, "font_name")
            && !font_name.trim().is_empty()
        {
            theme.font_name = font_name.trim().to_owned();
        }
        for candidate in ["background_l.bmp", "background.bmp", "background.png"] {
            if path.parent().is_some_and(|dir| dir.join(candidate).exists()) {
                theme.background_image = Some(candidate.to_owned());
                break;
            }
        }
        Ok(theme)
    }

    fn load_optional_background(&mut self, dir: &Path) {
        let Some(ref file_name) = self.background_image else {
            return;
        };
        let img_path: PathBuf = dir.join(file_name);
        if let Ok(img) = image::open(&img_path) {
            let rgba = img.to_rgba8();
            let (width, height) = rgba.dimensions();
            let mut bgra = Vec::with_capacity((width * height * 4) as usize);
            for pixel in rgba.pixels() {
                bgra.push(pixel[2]);
                bgra.push(pixel[1]);
                bgra.push(pixel[0]);
                bgra.push(pixel[3]);
            }
            self.decoded_bg = Some(SkinBitmap {
                width,
                height,
                bgra,
            });
        }
    }
}

/// Convert a `#RRGGBB` string into a Win32 `COLORREF` (`0x00BBGGRR`).
pub fn parse_hex_colorref(hex: &str, fallback: u32) -> u32 {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() != 6 {
        return fallback;
    }
    let Ok(r) = u8::from_str_radix(&trimmed[0..2], 16) else {
        return fallback;
    };
    let Ok(g) = u8::from_str_radix(&trimmed[2..4], 16) else {
        return fallback;
    };
    let Ok(b) = u8::from_str_radix(&trimmed[4..6], 16) else {
        return fallback;
    };
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(&close)?;
    Some(rest[..end].to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_to_win32_colorref() {
        // #112233 => R=0x11, G=0x22, B=0x33 => COLORREF 0x00332211
        assert_eq!(parse_hex_colorref("#112233", 0), 0x0033_2211);
        assert_eq!(parse_hex_colorref("invalid", 0x00FF_FFFF), 0x00FF_FFFF);
    }

    #[test]
    fn extracts_legacy_xml_tags() {
        let sample = "<skin><text_color>16777215</text_color><font_name>微软雅黑</font_name></skin>";
        assert_eq!(
            extract_xml_tag(sample, "text_color").as_deref(),
            Some("16777215")
        );
        assert_eq!(
            extract_xml_tag(sample, "font_name").as_deref(),
            Some("微软雅黑")
        );
    }
}
