use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

pub const HOST_KEY_ASK: &str = "ask";
pub const HOST_KEY_STRICT: &str = "strict";
pub const HOST_KEY_ACCEPT_NEW: &str = "accept_new";
pub const TRANSFER_RENAME: &str = "rename";
pub const TRANSFER_ASK: &str = "ask";
pub const TRANSFER_OVERWRITE: &str = "overwrite";

pub fn normalize_host_key_policy(value: &str) -> &'static str {
    match value {
        HOST_KEY_STRICT => HOST_KEY_STRICT,
        HOST_KEY_ACCEPT_NEW => HOST_KEY_ACCEPT_NEW,
        _ => HOST_KEY_ASK,
    }
}
pub fn normalize_transfer_conflict_policy(value: &str) -> &'static str {
    match value {
        TRANSFER_ASK => TRANSFER_ASK,
        TRANSFER_OVERWRITE => TRANSFER_OVERWRITE,
        _ => TRANSFER_RENAME,
    }
}

static ATOMIC_COUNTER: AtomicU64 = AtomicU64::new(0);

fn empty_vec<T>() -> Vec<T> {
    Vec::new()
}
fn empty_object() -> Value {
    Value::Object(Map::new())
}
fn default_true() -> bool {
    true
}
fn default_three() -> i64 {
    3
}
fn default_font_size() -> f32 {
    12.0
}
fn default_theme() -> String {
    "Default".to_owned()
}
fn default_bg_img() -> String {
    "bg1.jpg".to_owned()
}
fn default_font_en() -> String {
    "DejaVuSansMono.ttf".to_owned()
}
fn default_font_cn() -> String {
    "Microsoft YaHei UI".to_owned()
}
fn default_group_id() -> String {
    "0".to_owned()
}
fn default_quick_commands() -> Vec<QuickCommandGroup> {
    vec![QuickCommandGroup::default()]
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct QuickCommand {
    pub id: String,
    pub name: String,
    #[serde(alias = "cmd")]
    pub command: String,
    pub order: i64,
    pub parent_update_time: i64,
    pub rename_time: i64,
    pub delete_time: i64,
    pub create_time: i64,
    pub modified_time: i64,
    pub sort_time: i64,
    pub parent_id: String,
    pub access_time: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Default for QuickCommand {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            command: String::new(),
            order: 0,
            parent_update_time: 0,
            rename_time: 0,
            delete_time: 0,
            create_time: 0,
            modified_time: 0,
            sort_time: 0,
            parent_id: String::new(),
            access_time: 0,
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct QuickCommandGroup {
    pub id: String,
    pub name: String,
    #[serde(default = "default_group_id")]
    pub parent_id: String,
    pub order: i64,
    pub parent_update_time: i64,
    pub rename_time: i64,
    pub delete_time: i64,
    pub create_time: i64,
    pub modified_time: i64,
    pub sort_time: i64,
    pub access_time: i64,
    pub commands: Vec<QuickCommand>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Default for QuickCommandGroup {
    fn default() -> Self {
        Self {
            id: default_group_id(),
            name: "默认分类".to_owned(),
            parent_id: default_group_id(),
            order: 0,
            parent_update_time: 0,
            rename_time: 0,
            delete_time: 0,
            create_time: 0,
            modified_time: 0,
            sort_time: 0,
            access_time: 0,
            commands: Vec::new(),
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CommandInputConfig {
    #[serde(default = "default_true")]
    pub clean_after_send_command: bool,
    #[serde(default = "default_true")]
    pub ignore_blankl_line: bool,
    #[serde(default = "default_true")]
    pub append_cr: bool,
    pub send_command_key: i32,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Default for CommandInputConfig {
    fn default() -> Self {
        Self {
            clean_after_send_command: true,
            ignore_blankl_line: true,
            append_cr: true,
            send_command_key: 1,
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LayoutConfig {
    pub left_side_bottom_height: f32,
    pub window_bounds_height: f32,
    pub center_bottom_height: f32,
    pub window_maxmized: bool,
    pub window_bounds_width: f32,
    pub window_bounds_x: f32,
    pub window_bounds_y: f32,
    pub command_divider_location: f32,
    pub left_side_width: f32,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            left_side_bottom_height: 140.0,
            window_bounds_height: 830.0,
            center_bottom_height: 250.0,
            window_maxmized: false,
            window_bounds_width: 1550.0,
            window_bounds_x: 0.0,
            window_bounds_y: 0.0,
            command_divider_location: 600.0,
            left_side_width: 153.0,
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppConfig {
    #[serde(default = "default_true")]
    pub close_window_after_connect: bool,
    pub bg_img_blur_level: i32,
    pub command_input_full_path: bool,
    pub show_terminal_help: bool,
    pub pack_trans: bool,
    pub password: String,
    pub select_tab_1: i32,
    pub download_path: String,
    #[serde(default = "empty_vec")]
    pub recent_download_path: Vec<String>,
    #[serde(default = "empty_vec")]
    pub recent_upload_path: Vec<String>,
    pub upload_path: String,
    pub editor_type: i32,
    #[serde(default = "default_group_id")]
    pub selected_cmd_group: String,
    #[serde(default = "default_true")]
    pub show_sidebar: bool,
    pub command_prompt_enable: bool,
    #[serde(default = "empty_vec")]
    pub file_history: Vec<Value>,
    pub close_to_tray: bool,
    #[serde(default = "default_font_en")]
    pub en_font_name: String,
    #[serde(default = "default_font_cn")]
    pub cn_font_name: String,
    #[serde(default = "empty_vec")]
    pub secret_key_list: Vec<Value>,
    pub rltime: i64,
    pub auto_run: bool,
    pub command_input_show_hide: bool,
    #[serde(default = "default_three")]
    pub command_input_cache_expire_time: i64,
    pub editor_window_bounds_x: f64,
    pub editor_window_bounds_y: f64,
    pub editor_window_bounds_width: f64,
    pub editor_window_bounds_height: f64,
    #[serde(default = "empty_object")]
    pub hotkeys2: Value,
    pub right_button_click_action: i32,
    pub center_button_click_action: i32,
    pub user_name: String,
    pub send_command_to_2: i32,
    pub send_command_to_1: i32,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "empty_vec")]
    pub cmd_history: Vec<String>,
    #[serde(default = "default_true")]
    pub save_command_history: bool,
    pub host_key_policy: String,
    pub transfer_conflict_policy: String,
    #[serde(default = "default_true")]
    pub bg_img_enable: bool,
    #[serde(default = "default_quick_commands")]
    pub quick_commands: Vec<QuickCommandGroup>,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_bg_img")]
    pub bg_img: String,
    pub command_input: CommandInputConfig,
    #[serde(default = "empty_vec")]
    pub proxy_list: Vec<Value>,
    #[serde(default = "default_true")]
    pub confirm_close: bool,
    #[serde(default = "empty_vec")]
    pub not_text_editor_extension_names: Vec<String>,
    #[serde(default = "empty_vec")]
    pub recent_bg_img_list: Vec<String>,
    pub layout: LayoutConfig,
    #[serde(default = "empty_object")]
    pub layout_config: Value,
    pub connection_filter: i32,
    pub auto_select_tab: bool,
    #[serde(default = "empty_object")]
    pub sync_config: Value,
    #[serde(default = "empty_vec")]
    pub recent_detect_host: Vec<Value>,
    pub huw: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let download = dirs::download_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self {
            close_window_after_connect: true,
            bg_img_blur_level: 4,
            command_input_full_path: false,
            show_terminal_help: false,
            pack_trans: false,
            password: String::new(),
            select_tab_1: 0,
            download_path: download.clone(),
            recent_download_path: Vec::new(),
            recent_upload_path: Vec::new(),
            upload_path: download,
            editor_type: 0,
            selected_cmd_group: default_group_id(),
            show_sidebar: true,
            command_prompt_enable: false,
            file_history: Vec::new(),
            close_to_tray: false,
            en_font_name: default_font_en(),
            cn_font_name: default_font_cn(),
            secret_key_list: Vec::new(),
            rltime: 0,
            auto_run: false,
            command_input_show_hide: false,
            command_input_cache_expire_time: 3,
            editor_window_bounds_x: 0.0,
            editor_window_bounds_y: 0.0,
            editor_window_bounds_width: 1000.0,
            editor_window_bounds_height: 700.0,
            hotkeys2: empty_object(),
            right_button_click_action: 0,
            center_button_click_action: 0,
            user_name: String::new(),
            send_command_to_2: 0,
            send_command_to_1: 0,
            font_size: 12.0,
            cmd_history: Vec::new(),
            save_command_history: true,
            host_key_policy: HOST_KEY_ASK.into(),
            transfer_conflict_policy: TRANSFER_RENAME.into(),
            bg_img_enable: true,
            quick_commands: vec![QuickCommandGroup::default()],
            theme: default_theme(),
            bg_img: default_bg_img(),
            command_input: CommandInputConfig::default(),
            proxy_list: Vec::new(),
            confirm_close: true,
            not_text_editor_extension_names: Vec::new(),
            recent_bg_img_list: Vec::new(),
            layout: LayoutConfig::default(),
            layout_config: empty_object(),
            connection_filter: 0,
            auto_select_tab: false,
            sync_config: empty_object(),
            recent_detect_host: Vec::new(),
            huw: String::new(),
            extra: Map::new(),
        }
    }
}

pub fn load_config(path: &Path) -> AppConfig {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(_) => return AppConfig::default(),
    };
    parse_config(&text).unwrap_or_else(|_| {
        let backup = path.with_file_name(format!(
            "{}.corrupt.bak",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config.json")
        ));
        let _ = fs::copy(path, backup);
        AppConfig::default()
    })
}

/// A directory switch must not replace an unreadable configuration with defaults.
pub fn try_load_config(path: &Path) -> Result<AppConfig, String> {
    parse_config(&fs::read_to_string(path).map_err(|e| e.to_string())?)
}

fn parse_config(text: &str) -> Result<AppConfig, String> {
    let root: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let object = root.as_object().ok_or("配置文件必须是 JSON 对象")?;
    let known = serde_json::to_value(AppConfig::default())
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let mut accepted = Map::new();
    for (key, value) in object {
        if known.contains_key(key) {
            let value = match key.as_str() {
                "command_input" => sanitize_object::<CommandInputConfig>(value),
                "layout" => sanitize_object::<LayoutConfig>(value),
                "quick_commands" => sanitize_quick_commands(value),
                _ => Some(value.clone()),
            };
            let Some(value) = value else { continue };
            let mut probe = Map::new();
            probe.insert(key.clone(), value.clone());
            if serde_json::from_value::<AppConfig>(Value::Object(probe)).is_ok() {
                accepted.insert(key.clone(), value);
            }
        } else {
            accepted.insert(key.clone(), value.clone());
        }
    }
    let mut config =
        serde_json::from_value::<AppConfig>(Value::Object(accepted)).map_err(|e| e.to_string())?;
    config.host_key_policy = normalize_host_key_policy(&config.host_key_policy).into();
    config.transfer_conflict_policy =
        normalize_transfer_conflict_policy(&config.transfer_conflict_policy).into();
    if !config.save_command_history {
        config.cmd_history.clear();
    }
    Ok(config)
}

fn sanitize_object<T>(value: &Value) -> Option<Value>
where
    T: Serialize + DeserializeOwned + Default,
{
    let object = value.as_object()?;
    let known = serde_json::to_value(T::default())
        .ok()?
        .as_object()?
        .clone();
    let mut accepted = Map::new();
    for (key, value) in object {
        if known.contains_key(key) {
            let mut probe = Map::new();
            probe.insert(key.clone(), value.clone());
            if serde_json::from_value::<T>(Value::Object(probe)).is_ok() {
                accepted.insert(key.clone(), value.clone());
            }
        } else {
            accepted.insert(key.clone(), value.clone());
        }
    }
    Some(Value::Object(accepted))
}

fn sanitize_quick_command(value: &Value) -> Option<Value> {
    sanitize_object::<QuickCommand>(value)
}

fn sanitize_quick_group(value: &Value) -> Option<Value> {
    let object = value.as_object()?;
    let mut transformed = object.clone();
    if let Some(commands) = object.get("commands") {
        if let Some(commands) = commands.as_array() {
            let commands = commands
                .iter()
                .filter_map(sanitize_quick_command)
                .collect::<Vec<_>>();
            transformed.insert("commands".to_owned(), Value::Array(commands));
        } else {
            transformed.remove("commands");
        }
    }
    sanitize_object::<QuickCommandGroup>(&Value::Object(transformed))
}

fn sanitize_quick_commands(value: &Value) -> Option<Value> {
    let commands = value.as_array()?;
    Some(Value::Array(
        commands.iter().filter_map(sanitize_quick_group).collect(),
    ))
}

pub fn save_config(path: &Path, cfg: &AppConfig) -> Result<(), String> {
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    atomic_write_bytes(path, text.as_bytes())
}

pub(crate) fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "config path has no parent".to_owned())?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let id = ATOMIC_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
        ".{}.tmp-{}-{}",
        path.file_name()
            .and_then(|x| x.to_str())
            .unwrap_or("config.json"),
        std::process::id(),
        id,
    ));
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let write_result = (|| {
        use std::io::Write;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        // Never move the old entry aside: a failed replacement must leave it in place.
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_result
}
