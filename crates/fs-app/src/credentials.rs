use crate::rdp::{
    auto_login, AUTO_LOGIN, DEFAULT_HEIGHT, DEFAULT_WIDTH, HEIGHT_RANGE, WIDTH_RANGE,
};
use fs_core::{SessionConfig, AUTH_PASSWORD, AUTH_PUBLICKEY, CONNECTION_RDP, CONNECTION_SSH};
use fs_ssh::SshAuth;
use std::net::Ipv6Addr;
use std::str::FromStr;

pub const KEY_PATH: &str = "private_key_path";
const PASSPHRASE: &str = "private_key_passphrase";
const PREFIX: &str = "fsv1:~1~";

// This is deliberately reversible obfuscation, not encryption. Also read the
// original prototype's fsv1:<literal> records without reinterpreting old ciphers.
pub fn encode(password: &str) -> String {
    if password.is_empty() {
        return String::new();
    }
    use std::fmt::Write;
    let mut out = String::from(PREFIX);
    for byte in password.bytes() {
        let _ = write!(&mut out, "{:02x}", byte ^ 0x5a);
    }
    out
}
pub fn decode(saved: &str) -> Option<String> {
    if let Some(text) = saved.strip_prefix(PREFIX) {
        if text.len() % 2 != 0 || !text.is_ascii() {
            return None;
        }
        let bytes = (0..text.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(&text[i..i + 2], 16)
                    .ok()
                    .map(|v| v ^ 0x5a)
            })
            .collect::<Option<Vec<_>>>()?;
        String::from_utf8(bytes).ok()
    } else {
        saved.strip_prefix("fsv1:").map(str::to_owned)
    }
}
pub fn valid_endpoint(s: &SessionConfig) -> Result<(), &'static str> {
    let host = s.host.trim();
    if host.is_empty() {
        return Err("请输入主机或 IP 地址");
    }
    if host.contains(':') {
        let ipv6 = host
            .strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
            .unwrap_or(host);
        if Ipv6Addr::from_str(ipv6).is_err() {
            return Err("主机地址包含端口或非法冒号，请分别填写主机与端口");
        }
    }
    if s.port == 0 {
        return Err("端口应在 1 到 65535 之间");
    }
    Ok(())
}
pub enum Credentials {
    Password,
    KeyPath,
}
pub fn authentication(s: &SessionConfig) -> Result<SshAuth, Credentials> {
    if s.authentication_type == AUTH_PUBLICKEY {
        let path = s
            .extra
            .get(KEY_PATH)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if path.is_empty() {
            return Err(Credentials::KeyPath);
        }
        let passphrase = s
            .extra
            .get(PASSPHRASE)
            .and_then(|v| v.as_str())
            .and_then(decode)
            .filter(|s| !s.is_empty());
        Ok(SshAuth::PrivateKey {
            path: path.into(),
            passphrase,
        })
    } else {
        decode(&s.password)
            .filter(|s| !s.is_empty())
            .map(SshAuth::Password)
            .ok_or(Credentials::Password)
    }
}
pub fn duplicate(mut s: SessionConfig) -> SessionConfig {
    let fresh = SessionConfig::new(&s.parent_id, "", "", s.port, "");
    s.id = fresh.id;
    s.name = format!("{} 副本", s.display_name());
    s.create_time = fresh.create_time;
    s.sort_time = fresh.sort_time;
    s.access_time = 0;
    s
}
pub enum AfterSave {
    Close,
    Connect { replace: Option<u64> },
}
pub struct Form {
    pub session: SessionConfig,
    pub original: SessionConfig,
    pub port: String,
    pub width: String,
    pub height: String,
    pub rdp_auto_login: bool,
    pub demo_rdp: bool,
    pub password: String,
    pub path: String,
    pub passphrase: String,
    pub remember: bool,
    pub error: String,
    pub after_save: AfterSave,
    ssh_snapshot: Option<ProtocolSnapshot>,
    rdp_snapshot: Option<ProtocolSnapshot>,
}

#[derive(Clone)]
struct ProtocolSnapshot {
    session: SessionConfig,
    password: String,
    password_input: String,
    authentication_type: i32,
    path: String,
    passphrase: String,
    terminal_encoding: String,
    port: u16,
    width: i32,
    height: i32,
    custom_size: bool,
    fullscreen: bool,
    drivestoredirect: bool,
    accelerate: bool,
    rdp_auto_login: bool,
}

impl ProtocolSnapshot {
    fn from_form(form: &Form) -> Self {
        Self {
            session: form.session.clone(),
            password: form.session.password.clone(),
            password_input: form.password.clone(),
            authentication_type: form.session.authentication_type,
            path: form.path.clone(),
            passphrase: form.passphrase.clone(),
            terminal_encoding: form.session.terminal_encoding.clone(),
            port: form.port.trim().parse().unwrap_or(form.session.port),
            width: form.width.trim().parse().unwrap_or(form.session.width),
            height: form.height.trim().parse().unwrap_or(form.session.height),
            custom_size: form.session.custom_size,
            fullscreen: form.session.fullscreen,
            drivestoredirect: form.session.drivestoredirect,
            accelerate: form.session.accelerate,
            rdp_auto_login: form.rdp_auto_login,
        }
    }

    fn apply(self, form: &mut Form) {
        form.session.password = self.password;
        form.password = self.password_input;
        form.session.authentication_type = self.authentication_type;
        form.path = self.path;
        form.passphrase = self.passphrase;
        form.session.terminal_encoding = self.terminal_encoding;
        form.port = self.port.to_string();
        form.session.port = self.port;
        form.session.width = self.width;
        form.session.height = self.height;
        form.width = self.width.to_string();
        form.height = self.height.to_string();
        form.session.custom_size = self.custom_size;
        form.session.fullscreen = self.fullscreen;
        form.session.drivestoredirect = self.drivestoredirect;
        form.session.accelerate = self.accelerate;
        form.rdp_auto_login = self.rdp_auto_login;
        form.session.extra = self.session.extra;
    }
}
impl Form {
    pub fn new(session: SessionConfig) -> Self {
        let (width, height) = crate::rdp::dimensions(&session);
        let original = session.clone();
        let mut form = Self {
            port: session.port.to_string(),
            width: width.to_string(),
            height: height.to_string(),
            rdp_auto_login: auto_login(&session),
            demo_rdp: false,
            path: session
                .extra
                .get(KEY_PATH)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned(),
            session,
            original,
            password: String::new(),
            passphrase: String::new(),
            remember: false,
            error: String::new(),
            after_save: AfterSave::Close,
            ssh_snapshot: None,
            rdp_snapshot: None,
        };
        if form.session.is_rdp() {
            form.rdp_snapshot = Some(ProtocolSnapshot::from_form(&form));
        } else {
            form.ssh_snapshot = Some(ProtocolSnapshot::from_form(&form));
        }
        form
    }
    pub fn switch_type(&mut self, kind: i32) {
        if self.session.conection_type == kind || !matches!(kind, CONNECTION_SSH | CONNECTION_RDP) {
            return;
        }
        self.error.clear();
        let old_kind = self.session.conection_type;
        let snapshot = ProtocolSnapshot::from_form(self);
        if old_kind == CONNECTION_SSH {
            self.ssh_snapshot = Some(snapshot);
        } else if old_kind == CONNECTION_RDP {
            self.rdp_snapshot = Some(snapshot);
        }
        self.session.conection_type = kind;
        let cached = if kind == CONNECTION_SSH {
            self.ssh_snapshot.clone()
        } else {
            self.rdp_snapshot.clone()
        };
        let had_cached = cached.is_some();
        if let Some(cached) = cached {
            cached.apply(self);
        } else {
            self.session.authentication_type = AUTH_PASSWORD;
            self.path.clear();
            self.passphrase.clear();
            self.session
                .extra
                .retain(|k, _| !k.starts_with("private_key_"));
            // Never publish credentials from one protocol to the other.
            self.session.password.clear();
            self.password.clear();
        }
        if self.session.is_rdp() {
            if !had_cached && matches!(self.port.trim(), "" | "22") {
                self.port = "3389".into();
            }
            // Legacy SSH sessions can store a terminal grid (e.g. 80 × 24).
            if !WIDTH_RANGE.contains(&self.session.width) {
                self.session.width = DEFAULT_WIDTH;
                self.width = DEFAULT_WIDTH.to_string();
            }
            if !HEIGHT_RANGE.contains(&self.session.height) {
                self.session.height = DEFAULT_HEIGHT;
                self.height = DEFAULT_HEIGHT.to_string();
            }
            if !had_cached {
                self.session.drivestoredirect = false;
            }
        } else if !had_cached && self.port.trim() == "3389" {
            self.port = "22".into();
        }
        self.session.port = self.port.trim().parse().unwrap_or_default();
    }
    pub fn finish(&self) -> Result<SessionConfig, &'static str> {
        let mut s = self.session.clone();
        s.host = s.host.trim().to_string();
        s.user_name = s.user_name.trim().to_string();
        s.port = self.port.trim().parse().unwrap_or(0);
        valid_endpoint(&s)?;
        if s.name.trim().is_empty() {
            s.name = s.host.clone();
        }
        if s.is_rdp() {
            if s.fullscreen {
                let (width, height) = crate::rdp::dimensions(&s);
                s.width = width;
                s.height = height;
            } else if !s.custom_size {
                s.width = DEFAULT_WIDTH;
                s.height = DEFAULT_HEIGHT;
            } else {
                s.width = self
                    .width
                    .trim()
                    .parse()
                    .ok()
                    .filter(|v| WIDTH_RANGE.contains(v))
                    .ok_or("远程桌面宽度应为 640 到 7680 之间的整数")?;
                s.height = self
                    .height
                    .trim()
                    .parse()
                    .ok()
                    .filter(|v| HEIGHT_RANGE.contains(v))
                    .ok_or("远程桌面高度应为 480 到 4320 之间的整数")?;
            }
            s.authentication_type = AUTH_PASSWORD;
            s.extra.retain(|k, _| !k.starts_with("private_key_"));
            s.extra
                .insert(AUTO_LOGIN.into(), self.rdp_auto_login.into());
        }
        if s.authentication_type == AUTH_PUBLICKEY {
            if self.path.trim().is_empty() {
                return Err("请输入私钥文件路径");
            }
            s.extra.insert(KEY_PATH.into(), self.path.trim().into());
            if !self.passphrase.is_empty() {
                s.extra
                    .insert(PASSPHRASE.into(), encode(&self.passphrase).into());
            }
            s.password.clear();
        } else {
            s.authentication_type = AUTH_PASSWORD;
            if !self.password.is_empty() {
                s.password = encode(&self.password);
            }
            s.extra.remove(PASSPHRASE);
        }
        Ok(s)
    }
}
impl Default for Form {
    fn default() -> Self {
        Self::new(SessionConfig::new("root", "", "", 22, ""))
    }
}
