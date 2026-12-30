use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use serde_json::Map;
use serde_json::Value;

pub const AUTH_PASSWORD: i32 = 1;
pub const AUTH_PUBLICKEY: i32 = 2;
pub const CONNECTION_SSH: i32 = 100;
pub const CONNECTION_RDP: i32 = 101;
/// Root sentinel shared by RuShell and the legacy session format.
pub const ROOT_PARENT: &str = "root";

fn empty_object() -> Value {
    Value::Object(serde_json::Map::new())
}
fn empty_vec() -> Vec<Value> {
    Vec::new()
}
fn default_proxy() -> String {
    "0".to_owned()
}
fn default_terminal_encoding() -> String {
    "UTF-8".to_owned()
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct FolderConfig {
    pub parent_update_time: i64,
    pub rename_time: i64,
    pub modified_time: i64,
    pub delete_time: i64,
    pub create_time: i64,
    pub parent_id: String,
    pub sort_time: i64,
    pub name: String,
    pub id: String,
    pub order: i64,
    pub access_time: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SessionConfig {
    pub forwarding_auto_reconnect: bool,
    pub custom_size: bool,
    pub delete_time: i64,
    pub secret_key_id: String,
    pub user_name: String,
    #[serde(default = "empty_object")]
    pub remote_port_forwarding: Value,
    #[serde(default = "default_conection_type")]
    pub conection_type: i32,
    pub sort_time: i64,
    pub description: String,
    #[serde(default = "default_proxy")]
    pub proxy_id: String,
    #[serde(default = "default_authentication_type")]
    pub authentication_type: i32,
    pub drivestoredirect: bool,
    pub delete_key_sequence: i32,
    pub password: String,
    pub modified_time: i64,
    pub host: String,
    pub accelerate: bool,
    pub id: String,
    pub height: i32,
    pub order: i64,
    pub create_time: i64,
    #[serde(default = "empty_vec")]
    pub port_forwarding_list: Vec<Value>,
    pub parent_update_time: i64,
    pub rename_time: i64,
    #[serde(default = "default_backspace_key_sequence")]
    pub backspace_key_sequence: i32,
    pub fullscreen: bool,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_terminal_encoding")]
    pub terminal_encoding: String,
    pub parent_id: String,
    #[serde(default = "default_exec_channel_enable")]
    pub exec_channel_enable: bool,
    pub width: i32,
    pub name: String,
    pub access_time: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn default_conection_type() -> i32 {
    CONNECTION_SSH
}
fn default_authentication_type() -> i32 {
    AUTH_PASSWORD
}
fn default_backspace_key_sequence() -> i32 {
    2
}
fn default_port() -> u16 {
    22
}
fn default_exec_channel_enable() -> bool {
    true
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            forwarding_auto_reconnect: false,
            custom_size: false,
            delete_time: 0,
            secret_key_id: String::new(),
            user_name: String::new(),
            remote_port_forwarding: empty_object(),
            conection_type: CONNECTION_SSH,
            sort_time: 0,
            description: String::new(),
            proxy_id: default_proxy(),
            authentication_type: AUTH_PASSWORD,
            drivestoredirect: false,
            delete_key_sequence: 0,
            password: String::new(),
            modified_time: 0,
            host: String::new(),
            accelerate: false,
            id: String::new(),
            height: 0,
            order: 0,
            create_time: 0,
            port_forwarding_list: empty_vec(),
            parent_update_time: 0,
            rename_time: 0,
            backspace_key_sequence: 2,
            fullscreen: false,
            port: 22,
            terminal_encoding: default_terminal_encoding(),
            parent_id: String::new(),
            exec_channel_enable: true,
            width: 0,
            name: String::new(),
            access_time: 0,
            extra: Map::new(),
        }
    }
}

impl SessionConfig {
    pub fn new(parent_id: &str, name: &str, host: &str, port: u16, user: &str) -> Self {
        let now = chrono_like_now();
        Self {
            parent_id: if parent_id.is_empty() {
                ROOT_PARENT.to_owned()
            } else {
                parent_id.to_owned()
            },
            name: name.to_owned(),
            host: host.to_owned(),
            port,
            user_name: user.to_owned(),
            id: Self::gen_id(),
            create_time: now,
            modified_time: now,
            access_time: now,
            sort_time: now,
            ..Self::default()
        }
    }

    /// Drive redirection and acceleration require an explicit opt-in.
    pub fn new_rdp(parent_id: &str, name: &str, host: &str, user: &str) -> Self {
        Self {
            conection_type: CONNECTION_RDP,
            width: 1920,
            height: 1080,
            custom_size: false,
            fullscreen: false,
            drivestoredirect: false,
            accelerate: false,
            authentication_type: AUTH_PASSWORD,
            ..Self::new(parent_id, name, host, 3389, user)
        }
    }

    pub fn is_rdp(&self) -> bool {
        self.conection_type == CONNECTION_RDP
    }

    pub fn connection_type_label(&self) -> &'static str {
        if self.is_rdp() {
            "Windows 远程"
        } else {
            "SSH"
        }
    }

    pub fn display_name(&self) -> String {
        if self.name.trim().is_empty() {
            self.addr()
        } else {
            self.name.clone()
        }
    }

    pub fn addr(&self) -> String {
        let host = if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let endpoint = format!("{}:{}", host, self.port);
        if self.user_name.is_empty() {
            endpoint
        } else {
            format!("{}@{}", self.user_name, endpoint)
        }
    }

    pub fn gen_id() -> String {
        rand::thread_rng()
            .sample_iter(&Alphanumeric)
            .map(char::from)
            .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            .take(16)
            .collect()
    }

    /// Only historical fsv1 records can be migrated. New credentials live in the OS store.
    pub fn is_legacy_encrypted_password(&self) -> bool {
        !self.password.is_empty() && !self.password.starts_with("fsv1:")
    }

    /// An unknown legacy cipher must be re-entered. Never send it as plaintext.
    pub fn needs_password_input(&self) -> bool {
        self.is_legacy_encrypted_password()
    }
}

fn chrono_like_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}
