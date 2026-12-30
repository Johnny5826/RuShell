use crate::Rgb;
use serde_json::Value;
use std::{fs, path::Path};

#[derive(Clone, Debug, PartialEq)]
pub struct TerminalTheme {
    pub name: String,
    pub ansi: [Rgb; 16],
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
}

fn number_to_u8(v: &Value) -> Option<u8> {
    if let Some(n) = v.as_u64() {
        return u8::try_from(n).ok();
    }
    if let Some(n) = v.as_i64() {
        return u8::try_from(n).ok();
    }
    let n = v.as_f64()?;
    if (0.0..=1.0).contains(&n) {
        Some((n * 255.0).round() as u8)
    } else {
        None
    }
}

fn rgb_value(v: &Value) -> Option<Rgb> {
    if let Some(s) = v.as_str() {
        return Rgb::from_hex(s);
    }
    let obj = v.as_object()?;
    for key in ["color", "Color", "rgb", "RGB"] {
        if let Some(inner) = obj.get(key) {
            if let Some(rgb) = rgb_value(inner) {
                return Some(rgb);
            }
        }
    }
    let get = |names: &[&str]| names.iter().find_map(|k| obj.get(*k));
    let r = get(&["Red", "red", "r"]).and_then(number_to_u8)?;
    let g = get(&["Green", "green", "g"]).and_then(number_to_u8)?;
    let b = get(&["Blue", "blue", "b"]).and_then(number_to_u8)?;
    Some(Rgb(r, g, b))
}

fn field_color(root: &Value, names: &[&str], fallback: Rgb) -> Rgb {
    names
        .iter()
        .find_map(|n| root.get(*n).and_then(rgb_value))
        .unwrap_or(fallback)
}

impl TerminalTheme {
    pub fn from_json(name: &str, json: &str) -> Result<Self, String> {
        let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let root = root
            .as_object()
            .ok_or_else(|| "theme root must be an object".to_owned())?;
        if !root.contains_key("ansi_color") && !root.contains_key("background_color") {
            return Err("theme has no ansi_color or background_color".to_owned());
        }
        let ansi_value = root
            .get("ansi_color")
            .or_else(|| root.get("ansiColors"))
            .or_else(|| root.get("colors"));
        let defaults = [
            Rgb(0, 0, 0),
            Rgb(205, 0, 0),
            Rgb(0, 205, 0),
            Rgb(205, 205, 0),
            Rgb(0, 0, 238),
            Rgb(205, 0, 205),
            Rgb(0, 205, 205),
            Rgb(229, 229, 229),
            Rgb(127, 127, 127),
            Rgb(255, 0, 0),
            Rgb(0, 255, 0),
            Rgb(255, 255, 0),
            Rgb(92, 92, 255),
            Rgb(255, 0, 255),
            Rgb(0, 255, 255),
            Rgb(255, 255, 255),
        ];
        let mut ansi = defaults;
        if let Some(array) = ansi_value.and_then(Value::as_array) {
            for (i, value) in array.iter().take(16).enumerate() {
                if let Some(rgb) = rgb_value(value) {
                    ansi[i] = rgb;
                }
            }
        }
        let background = field_color(
            &Value::Object(root.clone()),
            &["background_color", "background", "Background Color"],
            Rgb(0, 0, 0),
        );
        let foreground = field_color(
            &Value::Object(root.clone()),
            &["foreground_color", "foreground", "Foreground Color"],
            Rgb(229, 229, 229),
        );
        let cursor = field_color(
            &Value::Object(root.clone()),
            &["cursor_color", "cursor", "Cursor Color"],
            foreground,
        );
        let selection = field_color(
            &Value::Object(root.clone()),
            &["selected_color", "selection", "Selection Color"],
            Rgb(64, 64, 64),
        );
        Ok(Self {
            name: name.to_owned(),
            ansi,
            background,
            foreground,
            cursor,
            selection,
        })
    }

    pub fn load_dir(dir: &Path) -> Vec<Self> {
        let mut entries = fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|e| {
                e.path()
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| x.eq_ignore_ascii_case("json"))
            })
            .collect::<Vec<_>>();
        entries.sort_by_key(|e| e.file_name());
        entries
            .into_iter()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_stem()?.to_string_lossy().into_owned();
                let text = fs::read_to_string(path).ok()?;
                Self::from_json(&name, &text).ok()
            })
            .collect()
    }

    pub fn default_theme() -> Self {
        Self::from_json("Default", r##"{
          "ansi_color":["#555555","#ff2222","#38de21","#ffe50a","#1460d2","#ff005d","#00bbbb","#bbbbbb","#555555","#f40e17","#3bd01d","#edc809","#5555ff","#ff99ff","#6ae3fa","#ffffff"],
          "background_color":"#002945", "cursor_color":"#00d05c", "foreground_color":"#ffffff", "selected_color":"#05609f"
        }"##).expect("built-in theme is valid")
    }
}

pub fn load_builtin_themes(assets_dir: &Path) -> Vec<TerminalTheme> {
    let dir = if assets_dir.file_name().and_then(|x| x.to_str()) == Some("themes") {
        assets_dir.to_path_buf()
    } else {
        assets_dir.join("themes")
    };
    let themes = TerminalTheme::load_dir(&dir);
    if themes.is_empty() {
        vec![TerminalTheme::default_theme()]
    } else {
        themes
    }
}
