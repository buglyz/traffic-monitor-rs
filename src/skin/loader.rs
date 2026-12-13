//! Direct port of upstream `CSkinFile::Load`, `LoadFromXml`, `LoadFromIni`, and `CSkinManager`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use image::GenericImageView;

use crate::config::{DisplayItem, FontInfo};

use super::{
    LoadedSkinImage, SkinAlignment, SkinFile, SkinInfo, SkinLayout, SkinLayoutInfo, SkinLayoutItem,
    SkinPreviewInfo,
};

const EMBEDDED_DEFAULT_INI: &str = include_str!("../../assets/skins/0默认皮肤/skin.ini");
const EMBEDDED_DEFAULT_BG_S: &[u8] = include_bytes!("../../assets/skins/0默认皮肤/background.png");
const EMBEDDED_DEFAULT_BG_L: &[u8] =
    include_bytes!("../../assets/skins/0默认皮肤/background_l.png");

/// List all valid skin folder names inside `skins_dir` sorted alphabetically (upstream `CSkinManager`).
pub fn list_available_skins(skins_dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(entries) = fs::read_dir(skins_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && (path.join("skin.xml").exists() || path.join("skin.ini").exists())
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
            {
                names.push(name.to_owned());
            }
        }
    }
    names.sort();
    if names.is_empty() {
        names.push("0默认皮肤".to_owned());
    }
    names
}

/// Loads a skin by folder name from `skins_dir`, falling back to embedded `0默认皮肤`.
pub fn load_skin_by_name(skins_dir: &Path, skin_name: &str) -> SkinFile {
    let dir = resolve_skin_dir(skins_dir, skin_name);
    if let Some(skin_dir) = dir {
        let folder_name = skin_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(skin_name)
            .to_owned();
        if let Some(mut skin) = load_skin_from_dir(&skin_dir, folder_name) {
            return skin_with_fallback_images(&mut skin);
        }
    }
    load_embedded_default_skin()
}

fn resolve_skin_dir(skins_dir: &Path, skin_name: &str) -> Option<PathBuf> {
    if !skin_name.is_empty() {
        let exact = skins_dir.join(skin_name);
        if exact.is_dir() && (exact.join("skin.xml").exists() || exact.join("skin.ini").exists()) {
            return Some(exact);
        }
    }
    let default_dir = skins_dir.join("0默认皮肤");
    if default_dir.is_dir() {
        return Some(default_dir);
    }
    // Fall back to first available skin directory
    let list = list_available_skins(skins_dir);
    list.first()
        .map(|first| skins_dir.join(first))
        .filter(|p| p.is_dir())
}

fn load_skin_from_dir(dir: &Path, name: String) -> Option<SkinFile> {
    let xml_path = dir.join("skin.xml");
    let ini_path = dir.join("skin.ini");

    let (info, layout, preview, plugin_map, is_error) = if xml_path.exists() {
        match read_text_auto_encoding(&xml_path) {
            Ok(raw) => match parse_xml_skin(&raw) {
                Some(parsed) => (parsed.0, parsed.1, parsed.2, parsed.3, false),
                None => {
                    let fallback = parse_ini_skin("");
                    (fallback.0, fallback.1, fallback.2, BTreeMap::new(), true)
                }
            },
            Err(_) => return None,
        }
    } else if ini_path.exists() {
        let raw = read_text_auto_encoding(&ini_path).unwrap_or_default();
        let parsed = parse_ini_skin(&raw);
        (parsed.0, parsed.1, parsed.2, BTreeMap::new(), false)
    } else {
        return None;
    };

    // Upstream: try PNG first (background.png & background_l.png), otherwise BMP
    let png_s = decode_image_file(&dir.join("background.png"));
    let png_l = decode_image_file(&dir.join("background_l.png"));
    let (is_png, background_s, background_l) = if png_s.is_some() && png_l.is_some() {
        (true, png_s, png_l)
    } else {
        let bmp_s = decode_image_file(&dir.join("background.bmp")).or(png_s);
        let bmp_l = decode_image_file(&dir.join("background_l.bmp")).or(png_l);
        (false, bmp_s, bmp_l)
    };

    Some(SkinFile {
        name,
        info,
        layout,
        preview,
        plugin_map,
        is_png,
        background_s,
        background_l,
        is_error,
    })
}

fn skin_with_fallback_images(skin: &mut SkinFile) -> SkinFile {
    skin.clone()
}

pub fn load_embedded_default_skin() -> SkinFile {
    let (info, layout, preview) = parse_ini_skin(EMBEDDED_DEFAULT_INI);
    let background_s = decode_image_bytes(EMBEDDED_DEFAULT_BG_S);
    let background_l = decode_image_bytes(EMBEDDED_DEFAULT_BG_L);
    SkinFile {
        name: "0默认皮肤".to_owned(),
        info,
        layout,
        preview,
        plugin_map: BTreeMap::new(),
        is_png: true,
        background_s,
        background_l,
        is_error: false,
    }
}

fn read_text_auto_encoding(path: &Path) -> std::io::Result<String> {
    let bytes = fs::read(path)?;
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let mut units = Vec::with_capacity((bytes.len() - 2) / 2);
        for chunk in bytes[2..].as_chunks::<2>().0 {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        return Ok(String::from_utf16_lossy(&units));
    }
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let mut units = Vec::with_capacity((bytes.len() - 2) / 2);
        for chunk in bytes[2..].as_chunks::<2>().0 {
            units.push(u16::from_be_bytes([chunk[0], chunk[1]]));
        }
        return Ok(String::from_utf16_lossy(&units));
    }
    let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    Ok(String::from_utf8_lossy(slice).into_owned())
}

fn decode_image_file(path: &Path) -> Option<LoadedSkinImage> {
    if !path.exists() {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    decode_image_bytes(&bytes)
}

fn decode_image_bytes(bytes: &[u8]) -> Option<LoadedSkinImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let (width, height) = img.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let rgba = img.to_rgba8().into_raw();
    Some(LoadedSkinImage {
        width,
        height,
        rgba,
    })
}

/// Direct port of `CSkinFile::LoadFromXml` (unscaled 96-DPI coordinates stored; scaled at draw time).
fn parse_xml_skin(
    raw: &str,
) -> Option<(
    SkinInfo,
    SkinLayoutInfo,
    SkinPreviewInfo,
    BTreeMap<String, String>,
)> {
    let doc = roxmltree::Document::parse(raw.trim_start_matches('\u{feff}')).ok()?;
    let root = doc.root_element();

    let mut info = SkinInfo::default();
    let mut layout = SkinLayoutInfo::default();
    let mut preview = SkinPreviewInfo::default();
    let mut plugin_map: BTreeMap<String, String> = BTreeMap::new();
    let mut display_text_raw: BTreeMap<String, String> = BTreeMap::new();

    // First pass: collect <plugin_map> so <layout> and <display_text> can resolve plugin node names regardless of order.
    for child in root.children().filter(|n| n.is_element()) {
        if child.tag_name().name() == "plugin_map" {
            for pnode in child.children().filter(|n| n.is_element()) {
                let k = pnode.tag_name().name().to_owned();
                let v = pnode.text().unwrap_or("").trim().to_owned();
                if !v.is_empty() {
                    plugin_map.insert(k, v);
                }
            }
        }
    }

    for child in root.children().filter(|n| n.is_element()) {
        match child.tag_name().name() {
            "skin" => {
                for item in child.children().filter(|n| n.is_element()) {
                    match item.tag_name().name() {
                        "text_color" => {
                            let txt = item.text().unwrap_or("");
                            info.text_colors = parse_color_list(txt);
                        }
                        "specify_each_item_color" => {
                            info.specify_each_item_color = parse_bool(item.text().unwrap_or("0"));
                        }
                        "skin_author" => {
                            info.skin_author = item.text().unwrap_or("").trim().to_owned();
                        }
                        "font" => {
                            let mut font = FontInfo::default();
                            if let Some(name) = item.attribute("name")
                                && !name.trim().is_empty()
                            {
                                font.name = name.trim().to_owned();
                            }
                            if let Some(sz) = item.attribute("size").and_then(|s| s.parse().ok())
                                && sz > 0
                            {
                                font.size = sz;
                            }
                            if let Some(style) =
                                item.attribute("style").and_then(|s| s.parse::<u32>().ok())
                            {
                                font.set_style_bits(style);
                            }
                            info.font_info = Some(font);
                        }
                        "display_text" => {
                            for dt in item.children().filter(|n| n.is_element()) {
                                display_text_raw.insert(
                                    dt.tag_name().name().to_owned(),
                                    dt.text().unwrap_or("").to_owned(),
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            "layout" => {
                layout.text_height = item_attr_i32(child, "text_height", 20);
                layout.no_label = parse_bool(child.attribute("no_label").unwrap_or("0"));
                for lay in child.children().filter(|n| n.is_element()) {
                    match lay.tag_name().name() {
                        "layout_l" => layout.layout_l = parse_xml_layout(lay, &plugin_map),
                        "layout_s" => layout.layout_s = parse_xml_layout(lay, &plugin_map),
                        _ => {}
                    }
                }
            }
            "preview" => {
                preview.width = item_attr_i32(child, "width", 238);
                preview.height = item_attr_i32(child, "height", 105);
                for p in child.children().filter(|n| n.is_element()) {
                    match p.tag_name().name() {
                        "l" => {
                            preview.l_x = item_attr_i32(p, "x", 0);
                            preview.l_y = item_attr_i32(p, "y", 47);
                        }
                        "s" => {
                            preview.s_x = item_attr_i32(p, "x", 0);
                            preview.s_y = item_attr_i32(p, "y", 0);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    for (node_name, val) in display_text_raw {
        if let Some(di) = DisplayItem::from_xml_node_name(&node_name) {
            info.display_text.insert(di.ini_key_name().to_owned(), val);
        } else if let Some(plugin_id) = plugin_map.get(&node_name) {
            info.display_text.insert(plugin_id.clone(), val);
        }
    }

    Some((info, layout, preview, plugin_map))
}

fn parse_xml_layout(
    node: roxmltree::Node<'_, '_>,
    plugin_map: &BTreeMap<String, String>,
) -> SkinLayout {
    let mut lay = SkinLayout {
        width: item_attr_i32(node, "width", 220),
        height: item_attr_i32(node, "height", 43),
        items: BTreeMap::new(),
        plugin_items: BTreeMap::new(),
    };
    for child in node.children().filter(|n| n.is_element()) {
        let item = SkinLayoutItem {
            x: item_attr_i32(child, "x", 0),
            y: item_attr_i32(child, "y", 0),
            width: item_attr_i32(child, "width", 0),
            align: SkinAlignment::from_int(item_attr_i32(child, "align", 0)),
            show: parse_bool(child.attribute("show").unwrap_or("0")),
        };
        let tag = child.tag_name().name();
        if let Some(di) = DisplayItem::from_xml_node_name(tag) {
            lay.items.insert(di, item);
        } else if let Some(plugin_id) = plugin_map.get(tag) {
            lay.plugin_items.insert(plugin_id.clone(), item);
        }
    }
    lay
}

/// Direct port of `CSkinFile::LoadFromIni` with exact upstream default geometry fallback.
fn parse_ini_skin(raw: &str) -> (SkinInfo, SkinLayoutInfo, SkinPreviewInfo) {
    let mut map: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut section = String::new();
    for line in raw.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            map.insert(
                (section.clone(), k.trim().to_ascii_lowercase()),
                v.trim().to_owned(),
            );
        }
    }

    let get_str = |sec: &str, key: &str| -> Option<String> {
        map.get(&(sec.to_owned(), key.to_owned()))
            .map(|v| unquote_skin_str(v))
    };
    let get_i32 = |sec: &str, key: &str, def: i32| -> i32 {
        map.get(&(sec.to_owned(), key.to_owned()))
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(def)
    };
    let get_bool = |sec: &str, key: &str, def: bool| -> bool {
        map.get(&(sec.to_owned(), key.to_owned()))
            .map(|v| parse_bool(v))
            .unwrap_or(def)
    };

    let mut info = SkinInfo::default();
    if let Some(tc) = map.get(&("skin".to_owned(), "text_color".to_owned())) {
        info.text_colors = parse_color_list(tc);
    }
    info.specify_each_item_color = get_bool("skin", "specify_each_item_color", false);
    info.skin_author = get_str("skin", "skin_author").unwrap_or_else(|| "unknow".to_owned());
    if let Some(fname) = get_str("skin", "font_name")
        && !fname.is_empty()
    {
        let mut font = FontInfo {
            name: fname,
            size: get_i32("skin", "font_size", 10).clamp(5, 72),
            ..FontInfo::default()
        };
        font.set_style_bits(get_i32("skin", "font_style", 0).max(0) as u32);
        info.font_info = Some(font);
    }
    for (di, key) in [
        (DisplayItem::Upload, "up_string"),
        (DisplayItem::Download, "down_string"),
        (DisplayItem::Cpu, "cpu_string"),
        (DisplayItem::Memory, "memory_string"),
    ] {
        if let Some(val) = get_str("skin", key) {
            info.display_text.insert(di.ini_key_name().to_owned(), val);
        }
    }

    let preview = SkinPreviewInfo {
        width: get_i32("layout", "preview_width", 238),
        height: get_i32("layout", "preview_height", 105),
        l_x: get_i32("layout", "preview_x_l", 0),
        l_y: get_i32("layout", "preview_y_l", 47),
        s_x: get_i32("layout", "preview_x_s", 0),
        s_y: get_i32("layout", "preview_y_s", 0),
    };

    let mut layout_l = SkinLayout {
        width: get_i32("layout", "width_l", 220),
        height: get_i32("layout", "height_l", 43),
        items: BTreeMap::new(),
        plugin_items: BTreeMap::new(),
    };
    layout_l.items.insert(
        DisplayItem::Upload,
        SkinLayoutItem {
            x: get_i32("layout", "up_x_l", 6),
            y: get_i32("layout", "up_y_l", 2),
            width: get_i32("layout", "up_width_l", 108),
            align: SkinAlignment::from_int(get_i32("layout", "up_align_l", 0)),
            show: get_bool("layout", "show_up_l", true),
        },
    );
    layout_l.items.insert(
        DisplayItem::Download,
        SkinLayoutItem {
            x: get_i32("layout", "down_x_l", 114),
            y: get_i32("layout", "down_y_l", 2),
            width: get_i32("layout", "down_width_l", 110),
            align: SkinAlignment::from_int(get_i32("layout", "down_align_l", 0)),
            show: get_bool("layout", "show_down_l", true),
        },
    );
    layout_l.items.insert(
        DisplayItem::Cpu,
        SkinLayoutItem {
            x: get_i32("layout", "cpu_x_l", 6),
            y: get_i32("layout", "cpu_y_l", 21),
            width: get_i32("layout", "cpu_width_l", 108),
            align: SkinAlignment::from_int(get_i32("layout", "cpu_align_l", 0)),
            show: get_bool("layout", "show_cpu_l", true),
        },
    );
    layout_l.items.insert(
        DisplayItem::Memory,
        SkinLayoutItem {
            x: get_i32("layout", "memory_x_l", 114),
            y: get_i32("layout", "memory_y_l", 21),
            width: get_i32("layout", "memory_width_l", 110),
            align: SkinAlignment::from_int(get_i32("layout", "memory_align_l", 0)),
            show: get_bool("layout", "show_memory_l", true),
        },
    );

    let mut layout_s = SkinLayout {
        width: get_i32("layout", "width_s", 220),
        height: get_i32("layout", "height_s", 28),
        items: BTreeMap::new(),
        plugin_items: BTreeMap::new(),
    };
    layout_s.items.insert(
        DisplayItem::Upload,
        SkinLayoutItem {
            x: get_i32("layout", "up_x_s", 6),
            y: get_i32("layout", "up_y_s", 4),
            width: get_i32("layout", "up_width_s", 108),
            align: SkinAlignment::from_int(get_i32("layout", "up_align_s", 0)),
            show: get_bool("layout", "show_up_s", true),
        },
    );
    layout_s.items.insert(
        DisplayItem::Download,
        SkinLayoutItem {
            x: get_i32("layout", "down_x_s", 114),
            y: get_i32("layout", "down_y_s", 4),
            width: get_i32("layout", "down_width_s", 110),
            align: SkinAlignment::from_int(get_i32("layout", "down_align_s", 0)),
            show: get_bool("layout", "show_down_s", true),
        },
    );
    layout_s.items.insert(
        DisplayItem::Cpu,
        SkinLayoutItem {
            x: get_i32("layout", "cpu_x_s", 0),
            y: get_i32("layout", "cpu_y_s", 0),
            width: get_i32("layout", "cpu_width_s", 0),
            align: SkinAlignment::from_int(get_i32("layout", "cpu_align_s", 0)),
            show: get_bool("layout", "show_cpu_s", false),
        },
    );
    layout_s.items.insert(
        DisplayItem::Memory,
        SkinLayoutItem {
            x: get_i32("layout", "memory_x_s", 0),
            y: get_i32("layout", "memory_y_s", 0),
            width: get_i32("layout", "memory_width_s", 0),
            align: SkinAlignment::from_int(get_i32("layout", "memory_align_s", 0)),
            show: get_bool("layout", "show_memory_s", false),
        },
    );

    let layout = SkinLayoutInfo {
        text_height: get_i32("layout", "text_height", 20),
        no_label: get_bool("layout", "no_text", false),
        layout_l,
        layout_s,
    };

    (info, layout, preview)
}

fn item_attr_i32(node: roxmltree::Node<'_, '_>, attr: &str, default: i32) -> i32 {
    node.attribute(attr)
        .and_then(|s| s.trim().parse::<i32>().ok())
        .unwrap_or(default)
}

fn parse_bool(raw: &str) -> bool {
    let s = raw.trim();
    s == "1" || s.eq_ignore_ascii_case("true")
}

fn parse_color_list(raw: &str) -> Vec<u32> {
    raw.split(',')
        .filter_map(|s| {
            let t = s.trim();
            if t.is_empty() {
                return None;
            }
            if let Some(hex) = t.strip_prefix('#') {
                parse_hex_rgb(hex)
            } else {
                t.parse::<u32>().ok()
            }
        })
        .collect()
}

fn parse_hex_rgb(hex: &str) -> Option<u32> {
    if hex.len() == 6 && hex.is_ascii() {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(crate::config::colorref(r, g, b))
    } else {
        None
    }
}

fn unquote_skin_str(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1].to_owned()
    } else {
        s.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::colorref;

    #[test]
    fn parses_ini_skin_values_case_insensitively_and_clamps_font_size() {
        let raw = "\u{feff}[SKIN]\nSkin_Author=\"测试作者\"\nFont_Name=\"Arial\"\nFont_Size=999\nFont_Style=3\nText_Color=#112233, 16711680,invalid\nUp_String=\"↑ 上行\"\n[LAYOUT]\nWidth_L=300\nShow_Up_L=FALSE\nUp_Align_L=2\n";

        let (info, layout, preview) = parse_ini_skin(raw);
        let upload = layout.layout_l.items.get(&DisplayItem::Upload);

        assert_eq!(info.skin_author, "测试作者");
        assert_eq!(
            info.font_info.as_ref().map(|font| font.name.as_str()),
            Some("Arial")
        );
        assert_eq!(info.font_info.as_ref().map(|font| font.size), Some(72));
        assert_eq!(info.font_info.as_ref().map(|font| font.bold), Some(true));
        assert_eq!(info.font_info.as_ref().map(|font| font.italic), Some(true));
        assert_eq!(
            info.text_colors,
            vec![colorref(0x11, 0x22, 0x33), 16_711_680]
        );
        assert_eq!(
            info.display_text.get("up_string").map(String::as_str),
            Some("↑ 上行")
        );
        assert_eq!(layout.layout_l.width, 300);
        assert_eq!(upload.map(|item| item.show), Some(false));
        assert_eq!(upload.map(|item| item.align), Some(SkinAlignment::Center));
        assert_eq!(preview.width, 238);
        assert_eq!(preview.height, 105);
    }
}
