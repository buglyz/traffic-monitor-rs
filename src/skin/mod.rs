use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Decoded BGRA bitmap ready for GDI / alpha compositing.
#[derive(Debug, Clone)]
pub struct SkinBitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Alignment mode matching original `CSkinFile::Alignment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkinAlignment {
    #[default]
    Left,
    Right,
    Center,
    Side,
}

/// Positioning of one item inside a legacy `skin.xml` or `skin.ini` layout.
#[derive(Debug, Clone, Default)]
pub struct SkinLayoutItem {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub align: SkinAlignment,
    pub show: bool,
}

/// Complete layout for either compact (`layout_s`) or extended (`layout_l`) floating window.
#[derive(Debug, Clone, Default)]
pub struct SkinLayout {
    pub width: i32,
    pub height: i32,
    pub items: BTreeMap<String, SkinLayoutItem>,
}

/// Optional explicit layout parsed from original TrafficMonitor `skin.xml` or `skin.ini`.
#[derive(Debug, Clone, Default)]
pub struct XmlSkinLayout {
    pub text_height: i32,
    pub no_label: bool,
    pub layout_s: SkinLayout,
    pub layout_l: SkinLayout,
    pub item_colors: Vec<u32>,
    pub specify_each_item_color: bool,
    pub plugin_map: BTreeMap<String, String>,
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
    pub background_bottom_color: String,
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
    pub background_image_extended: Option<String>,
    #[serde(skip)]
    pub decoded_bg_s: Option<SkinBitmap>,
    #[serde(skip)]
    pub decoded_bg_l: Option<SkinBitmap>,
    #[serde(skip)]
    pub xml_layout: Option<XmlSkinLayout>,
}

impl Default for SkinTheme {
    fn default() -> Self {
        Self::classic_green_builtin()
    }
}

impl SkinTheme {
    /// Original TrafficMonitor signature soft-green rounded skin (`0默认皮肤` visual match).
    pub fn classic_green_builtin() -> Self {
        Self {
            id: "default".to_owned(),
            name: "经典浅绿 (TrafficMonitor 默认)".to_owned(),
            author: "TrafficMonitor-RS".to_owned(),
            width: 248,
            height: 44,
            extended_height: 86,
            font_name: "Microsoft YaHei UI".to_owned(),
            font_size: 13,
            background_color: "#F3FCEB".to_owned(),
            background_bottom_color: "#DCF5CA".to_owned(),
            border_color: "#89C966".to_owned(),
            text_color: "#1B5E20".to_owned(),
            up_color: "#1B5E20".to_owned(),
            down_color: "#1B5E20".to_owned(),
            cpu_color: "#2E7D32".to_owned(),
            memory_color: "#2E7D32".to_owned(),
            gpu_color: "#33691E".to_owned(),
            disk_color: "#33691E".to_owned(),
            corner_radius: 10,
            background_image: None,
            background_image_extended: None,
            decoded_bg_s: None,
            decoded_bg_l: None,
            xml_layout: None,
        }
    }

    pub fn dark_builtin() -> Self {
        Self {
            id: "dark".to_owned(),
            name: "深邃炭黑 (Dark)".to_owned(),
            author: "TrafficMonitor-RS".to_owned(),
            width: 248,
            height: 44,
            extended_height: 86,
            font_name: "Microsoft YaHei UI".to_owned(),
            font_size: 13,
            background_color: "#262A31".to_owned(),
            background_bottom_color: "#1B1F24".to_owned(),
            border_color: "#3F4652".to_owned(),
            text_color: "#E6EDF3".to_owned(),
            up_color: "#7EE787".to_owned(),
            down_color: "#79C0FF".to_owned(),
            cpu_color: "#FFA657".to_owned(),
            memory_color: "#D2A8FF".to_owned(),
            gpu_color: "#FF7B72".to_owned(),
            disk_color: "#A5D6FF".to_owned(),
            corner_radius: 10,
            background_image: None,
            background_image_extended: None,
            decoded_bg_s: None,
            decoded_bg_l: None,
            xml_layout: None,
        }
    }

    pub fn light_builtin() -> Self {
        Self {
            id: "light".to_owned(),
            name: "素雅纯白 (Light)".to_owned(),
            author: "TrafficMonitor-RS".to_owned(),
            width: 248,
            height: 44,
            extended_height: 86,
            font_name: "Microsoft YaHei UI".to_owned(),
            font_size: 13,
            background_color: "#FFFFFF".to_owned(),
            background_bottom_color: "#F1F5F9".to_owned(),
            border_color: "#CBD5E1".to_owned(),
            text_color: "#1E293B".to_owned(),
            up_color: "#15803D".to_owned(),
            down_color: "#0369A1".to_owned(),
            cpu_color: "#C2410C".to_owned(),
            memory_color: "#6D28D9".to_owned(),
            gpu_color: "#B91C1C".to_owned(),
            disk_color: "#0F766E".to_owned(),
            corner_radius: 10,
            background_image: None,
            background_image_extended: None,
            decoded_bg_s: None,
            decoded_bg_l: None,
            xml_layout: None,
        }
    }

    /// List available skins from disk plus built-in themes.
    pub fn list_available(skins_root: &Path) -> Vec<String> {
        let mut names = vec!["default".to_owned(), "light".to_owned(), "dark".to_owned()];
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

    /// Load a skin by directory name, supporting `skin.toml`, `skin.xml`, and legacy `skin.ini`.
    pub fn load(skins_root: &Path, skin_id: &str) -> Self {
        let dir = skins_root.join(skin_id);
        let toml_path = dir.join("skin.toml");
        if toml_path.exists()
            && let Ok(mut theme) = Self::load_toml(&toml_path, skin_id)
        {
            theme.load_backgrounds(&dir);
            return theme;
        }

        let xml_path = dir.join("skin.xml");
        if xml_path.exists()
            && let Ok(mut theme) = Self::load_xml(&xml_path, skin_id)
        {
            theme.load_backgrounds(&dir);
            return theme;
        }

        let ini_path = dir.join("skin.ini");
        if ini_path.exists()
            && let Ok(mut theme) = Self::load_ini(&ini_path, skin_id)
        {
            theme.load_backgrounds(&dir);
            return theme;
        }

        if skin_id.eq_ignore_ascii_case("light") {
            Self::light_builtin()
        } else if skin_id.eq_ignore_ascii_case("dark") {
            Self::dark_builtin()
        } else {
            Self::classic_green_builtin()
        }
    }

    pub fn active_dimensions(&self, show_more: bool) -> (i32, i32) {
        if let Some(ref xml) = self.xml_layout {
            let layout = if show_more && xml.layout_l.width > 0 {
                &xml.layout_l
            } else if xml.layout_s.width > 0 {
                &xml.layout_s
            } else {
                &xml.layout_l
            };
            if layout.width > 0 && layout.height > 0 {
                return (layout.width.clamp(100, 640), layout.height.clamp(24, 480));
            }
        }
        let h = if show_more {
            self.extended_height
        } else {
            self.height
        };
        (self.width, h)
    }

    pub fn active_background(&self, show_more: bool) -> Option<&SkinBitmap> {
        if show_more {
            self.decoded_bg_l.as_ref().or(self.decoded_bg_s.as_ref())
        } else {
            self.decoded_bg_s.as_ref().or(self.decoded_bg_l.as_ref())
        }
    }

    fn load_toml(path: &Path, skin_id: &str) -> AppResult<Self> {
        let raw = fs::read_to_string(path)?;
        let mut theme: Self = toml::from_str(&raw)?;
        theme.id = skin_id.to_owned();
        if theme.background_bottom_color.is_empty() {
            theme.background_bottom_color = theme.background_color.clone();
        }
        theme.width = theme.width.clamp(160, 560);
        theme.height = theme.height.clamp(36, 240);
        theme.extended_height = theme.extended_height.clamp(theme.height, 360);
        Ok(theme)
    }

    /// Parser for original TrafficMonitor legacy `skin.ini` skins (such as `0默认皮肤`).
    fn load_ini(path: &Path, skin_id: &str) -> AppResult<Self> {
        let raw = fs::read_to_string(path)?;
        let mut kv: BTreeMap<String, String> = BTreeMap::new();
        for line in raw.lines() {
            let trimmed = line.trim().trim_start_matches('\u{feff}');
            if trimmed.is_empty() || trimmed.starts_with('[') || trimmed.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let val = v.trim().trim_matches('"').to_owned();
                kv.insert(k.trim().to_ascii_lowercase(), val);
            }
        }

        let mut theme = Self::classic_green_builtin();
        theme.id = skin_id.to_owned();
        theme.name = skin_id.to_owned();
        if let Some(author) = kv.get("skin_author")
            && !author.is_empty()
        {
            theme.author = author.clone();
        }

        let mut layout = XmlSkinLayout {
            text_height: kv
                .get("text_height")
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(20)
                .clamp(12, 64),
            no_label: kv.get("no_text").is_some_and(|v| v == "1"),
            specify_each_item_color: kv.get("specify_each_item_color").is_some_and(|v| v == "1"),
            ..Default::default()
        };

        if let Some(tc) = kv.get("text_color") {
            let colors: Vec<u32> = tc
                .split(',')
                .filter_map(|p| p.trim().parse::<u32>().ok())
                .collect();
            if let Some(&first) = colors.first() {
                let hex = colorref_to_hex(first);
                theme.text_color = hex.clone();
                theme.up_color = hex.clone();
                theme.down_color = hex;
            }
            layout.item_colors = colors;
        }

        if let Some(font) = kv.get("font_name")
            && !font.is_empty()
        {
            theme.font_name = font.clone();
        }
        if let Some(sz) = kv.get("font_size").and_then(|s| s.parse::<i32>().ok()) {
            theme.font_size = ((sz * 4) / 3).clamp(10, 28);
        }

        layout.layout_s = parse_ini_layout_variant(&kv, "s");
        layout.layout_l = parse_ini_layout_variant(&kv, "l");

        detect_background_images(path.parent(), &mut theme);

        if layout.layout_s.width > 0 {
            theme.width = layout.layout_s.width;
            theme.height = layout.layout_s.height;
        }
        if layout.layout_l.height > 0 {
            theme.extended_height = layout.layout_l.height;
        }
        theme.xml_layout = Some(layout);
        Ok(theme)
    }

    /// Full parser for original TrafficMonitor `skin.xml` format.
    fn load_xml(path: &Path, skin_id: &str) -> AppResult<Self> {
        let raw = fs::read_to_string(path)?;
        let doc = roxmltree::Document::parse(&raw)
            .map_err(|e| AppError::Config(format!("invalid skin.xml: {e}")))?;

        let mut theme = Self::classic_green_builtin();
        theme.id = skin_id.to_owned();
        theme.name = skin_id.to_owned();

        let mut xml_layout = XmlSkinLayout {
            text_height: 20,
            ..Default::default()
        };

        if let Some(skin_node) = doc.descendants().find(|n| n.has_tag_name("skin")) {
            for child in skin_node.children().filter(|n| n.is_element()) {
                match child.tag_name().name() {
                    "skin_author" => {
                        if let Some(t) = child.text() {
                            theme.author = t.trim().to_owned();
                        }
                    }
                    "text_color" => {
                        if let Some(t) = child.text() {
                            let colors: Vec<u32> = t
                                .split(',')
                                .filter_map(|part| part.trim().parse::<u32>().ok())
                                .collect();
                            if let Some(&first) = colors.first() {
                                let hex = colorref_to_hex(first);
                                theme.text_color = hex.clone();
                                theme.up_color = hex.clone();
                                theme.down_color = hex;
                            }
                            xml_layout.item_colors = colors;
                        }
                    }
                    "specify_each_item_color" => {
                        xml_layout.specify_each_item_color = child
                            .text()
                            .is_some_and(|t| t.trim() == "1" || t.trim() == "true");
                    }
                    "font" => {
                        if let Some(name) = child.attribute("name")
                            && !name.trim().is_empty()
                        {
                            theme.font_name = name.trim().to_owned();
                        }
                        if let Some(sz) =
                            child.attribute("size").and_then(|s| s.parse::<i32>().ok())
                        {
                            theme.font_size = ((sz * 4) / 3).clamp(10, 28);
                        }
                    }
                    _ => {}
                }
            }
        }

        if let Some(layout_node) = doc.descendants().find(|n| n.has_tag_name("layout")) {
            if let Some(h) = layout_node
                .attribute("text_height")
                .and_then(|s| s.parse::<i32>().ok())
            {
                xml_layout.text_height = h.clamp(12, 64);
            }
            xml_layout.no_label = layout_node
                .attribute("no_label")
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

            if let Some(ls) = layout_node.children().find(|n| n.has_tag_name("layout_s")) {
                xml_layout.layout_s = parse_xml_layout(ls);
            }
            if let Some(ll) = layout_node.children().find(|n| n.has_tag_name("layout_l")) {
                xml_layout.layout_l = parse_xml_layout(ll);
            }
        }

        if let Some(pmap) = doc.descendants().find(|n| n.has_tag_name("plugin_map")) {
            for child in pmap.children().filter(|n| n.is_element()) {
                if let Some(id) = child.text() {
                    xml_layout
                        .plugin_map
                        .insert(child.tag_name().name().to_owned(), id.trim().to_owned());
                }
            }
        }

        detect_background_images(path.parent(), &mut theme);

        if xml_layout.layout_s.width > 0 {
            theme.width = xml_layout.layout_s.width;
            theme.height = xml_layout.layout_s.height;
        }
        if xml_layout.layout_l.height > 0 {
            theme.extended_height = xml_layout.layout_l.height;
        }
        theme.xml_layout = Some(xml_layout);
        Ok(theme)
    }

    fn load_backgrounds(&mut self, dir: &Path) {
        if let Some(ref f) = self.background_image {
            self.decoded_bg_s = decode_bgra_image(&dir.join(f));
        }
        if let Some(ref f) = self.background_image_extended {
            self.decoded_bg_l = decode_bgra_image(&dir.join(f));
        }
    }
}

fn detect_background_images(dir: Option<&Path>, theme: &mut SkinTheme) {
    let Some(dir) = dir else {
        return;
    };
    for candidate in ["background.png", "background.bmp"] {
        if dir.join(candidate).exists() {
            theme.background_image = Some(candidate.to_owned());
            break;
        }
    }
    for candidate in ["background_l.png", "background_l.bmp"] {
        if dir.join(candidate).exists() {
            theme.background_image_extended = Some(candidate.to_owned());
            break;
        }
    }
}

fn parse_ini_layout_variant(kv: &BTreeMap<String, String>, suffix: &str) -> SkinLayout {
    let get_i32 = |key: &str| kv.get(key).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
    let mut layout = SkinLayout {
        width: get_i32(&format!("width_{suffix}")),
        height: get_i32(&format!("height_{suffix}")),
        items: BTreeMap::new(),
    };
    for name in ["up", "down", "cpu", "memory", "gpu", "hdd"] {
        let show = get_i32(&format!("show_{name}_{suffix}")) != 0;
        let align = match get_i32(&format!("{name}_align_{suffix}")) {
            1 => SkinAlignment::Right,
            2 => SkinAlignment::Center,
            3 => SkinAlignment::Side,
            _ => SkinAlignment::Left,
        };
        layout.items.insert(
            name.to_owned(),
            SkinLayoutItem {
                x: get_i32(&format!("{name}_x_{suffix}")),
                y: get_i32(&format!("{name}_y_{suffix}")),
                width: get_i32(&format!("{name}_width_{suffix}")),
                align,
                show,
            },
        );
    }
    layout
}

fn parse_xml_layout(node: roxmltree::Node<'_, '_>) -> SkinLayout {
    let mut layout = SkinLayout {
        width: node
            .attribute("width")
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0),
        height: node
            .attribute("height")
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0),
        items: BTreeMap::new(),
    };
    for child in node.children().filter(|n| n.is_element()) {
        let align = match child.attribute("align").and_then(|s| s.parse::<i32>().ok()) {
            Some(1) => SkinAlignment::Right,
            Some(2) => SkinAlignment::Center,
            Some(3) => SkinAlignment::Side,
            _ => SkinAlignment::Left,
        };
        let item = SkinLayoutItem {
            x: child
                .attribute("x")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            y: child
                .attribute("y")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            width: child
                .attribute("width")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            align,
            show: child
                .attribute("show")
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")),
        };
        layout
            .items
            .insert(child.tag_name().name().to_owned(), item);
    }
    layout
}

fn decode_bgra_image(path: &PathBuf) -> Option<SkinBitmap> {
    let img = image::open(path).ok()?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    for pixel in rgba.pixels() {
        bgra.push(pixel[2]);
        bgra.push(pixel[1]);
        bgra.push(pixel[0]);
        bgra.push(pixel[3]);
    }
    Some(SkinBitmap {
        width,
        height,
        bgra,
    })
}

fn colorref_to_hex(color: u32) -> String {
    let r = color & 0xFF;
    let g = (color >> 8) & 0xFF;
    let b = (color >> 16) & 0xFF;
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Convert a `#RRGGBB` string into a Win32 `COLORREF` (`0x00BBGGRR`), safe for non-ASCII input.
pub fn parse_hex_colorref(hex: &str, fallback: u32) -> u32 {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() != 6 || !trimmed.is_ascii() {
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_handles_non_ascii_safely() {
        assert_eq!(parse_hex_colorref("#112233", 0), 0x0033_2211);
        assert_eq!(parse_hex_colorref("中文颜色", 0x00FF_FFFF), 0x00FF_FFFF);
    }

    #[test]
    fn parses_original_skin_ini_and_xml() {
        let ini = "[skin]\ntext_color=16384\nskin_author=\"zy\"\n[layout]\nwidth_s=232\nheight_s=40\nwidth_l=232\nheight_l=55\nshow_up_l=1\nup_x_l=12\nup_y_l=8\nup_width_l=108\n";
        let dir = std::env::temp_dir().join("tm_skin_ini_test");
        let _ = fs::create_dir_all(&dir);
        let ini_path = dir.join("skin.ini");
        fs::write(&ini_path, ini).unwrap();

        let theme = SkinTheme::load_ini(&ini_path, "0默认皮肤").unwrap();
        assert_eq!(theme.author, "zy");
        assert_eq!(theme.active_dimensions(false), (232, 40));
        assert_eq!(theme.active_dimensions(true), (232, 55));
        let _ = fs::remove_dir_all(&dir);
    }
}
