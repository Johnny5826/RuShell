use crate::app::RuShellApp;
use crate::rdp::{
    auto_login, AUTO_LOGIN, DEFAULT_HEIGHT, DEFAULT_WIDTH, HEIGHT_RANGE, WIDTH_RANGE,
};
use fs_core::SessionStore;
use fs_core::{SessionConfig, AUTH_PASSWORD, AUTH_PUBLICKEY, CONNECTION_RDP, CONNECTION_SSH};
use fs_security::SecretStore;
use fs_ssh::SshAuth;
use std::net::Ipv6Addr;
use std::str::FromStr;
use zeroize::{Zeroize, Zeroizing};

// A failed OS store initialization must not prevent startup or silently downgrade a save.
#[cfg(not(test))]
struct Unavailable(String);
#[cfg(not(test))]
impl SecretStore for Unavailable {
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Err(self.0.clone())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn list_keys(&self) -> Result<Vec<String>, String> {
        Err(self.0.clone())
    }
    fn backend_name(&self) -> &'static str {
        "系统凭据存储不可用"
    }
    fn available(&self) -> bool {
        false
    }
}

#[cfg(not(test))]
pub fn open_secrets(root: &std::path::Path) -> Box<dyn SecretStore> {
    match fs_security::SystemSecretStore::new(root) {
        Ok(store) => Box::new(store),
        Err(e) => Box::new(Unavailable(e)),
    }
}
#[cfg(test)]
pub fn open_secrets(_: &std::path::Path) -> Box<dyn SecretStore> {
    Box::new(fs_security::MemorySecretStore::new())
}

pub const KEY_PATH: &str = "private_key_path";
const PASSPHRASE: &str = "private_key_passphrase";
const PREFIX: &str = "fsv1:~1~";

pub const PASSWORD_STORED: &str = "credential_stored";
pub const PASSPHRASE_STORED: &str = "passphrase_stored";
pub fn password_key(id: &str) -> String {
    format!("session.{id}.password")
}
pub fn passphrase_key(id: &str) -> String {
    format!("session.{id}.passphrase")
}

/// Read the two historical encodings only. Never interpret unknown ciphertext as a password.
pub fn decode_legacy_fsv1(saved: &str) -> Option<String> {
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
#[derive(Debug)]
pub enum Credentials {
    Password,
    KeyPath,
    SecretError(String),
}

fn legacy(s: &SessionConfig, key_pair: bool) -> Option<String> {
    let value = if key_pair {
        s.extra.get(PASSPHRASE)?.as_str()?
    } else {
        &s.password
    };
    decode_legacy_fsv1(value).filter(|value| !value.is_empty())
}

fn read_secret(
    s: &SessionConfig,
    secrets: &dyn SecretStore,
    key_pair: bool,
) -> Result<Option<String>, String> {
    let key = if key_pair {
        passphrase_key(&s.id)
    } else {
        password_key(&s.id)
    };
    let value = secrets
        .get(&key)
        .map_err(|e| format!("读取系统凭据失败 · {e}"))?;
    Ok(value
        .filter(|v| !v.is_empty())
        .or_else(|| legacy(s, key_pair)))
}

pub fn saved_password(
    s: &SessionConfig,
    secrets: &dyn SecretStore,
) -> Result<Option<String>, String> {
    read_secret(s, secrets, false)
}

pub fn authentication(
    s: &SessionConfig,
    secrets: &dyn SecretStore,
) -> Result<SshAuth, Credentials> {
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
        let passphrase = read_secret(s, secrets, true).map_err(Credentials::SecretError)?;
        Ok(SshAuth::PrivateKey {
            path: path.into(),
            passphrase,
        })
    } else {
        saved_password(s, secrets)
            .map_err(Credentials::SecretError)?
            .map(SshAuth::Password)
            .ok_or(Credentials::Password)
    }
}

pub(crate) fn mark(session: &mut SessionConfig, key_pair: bool, stored: bool) {
    let flag = if key_pair {
        session.extra.remove(PASSPHRASE);
        PASSPHRASE_STORED
    } else {
        session.password.zeroize();
        PASSWORD_STORED
    };
    if stored {
        session.extra.insert(flag.into(), true.into());
    } else {
        session.extra.remove(flag);
    }
}

fn migrate_session(
    store: &mut SessionStore,
    secrets: &dyn SecretStore,
    session: &mut SessionConfig,
) -> Vec<String> {
    let mut warnings = vec![];
    let mut updated = session.clone();
    for (key_pair, key) in [
        (false, password_key(&session.id)),
        (true, passphrase_key(&session.id)),
    ] {
        let Some(value) = legacy(session, key_pair).map(Zeroizing::new) else {
            continue;
        };
        // If a previous run wrote the secret but could not update JSON, prefer the store.
        let result = secrets
            .get(&key)
            .and_then(|existing| match existing.map(Zeroizing::new) {
                Some(value) if !value.is_empty() => Ok(()),
                _ => secrets.set(&key, &value),
            });
        match result {
            Ok(()) => mark(&mut updated, key_pair, true),
            Err(e) => warnings.push(format!("凭据迁移失败，已保留原记录 · {e}")),
        }
    }
    if updated != *session {
        if let Err(e) = store.upsert_session(updated.clone()) {
            warnings.push(format!("凭据已迁移，更新会话失败 · {e}"));
        } else {
            *session = updated;
        }
    }
    warnings
}

pub fn migrate_legacy_credentials(
    store: &mut SessionStore,
    secrets: &dyn SecretStore,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for mut session in store.sessions().to_vec() {
        if session.password.starts_with("fsv1:") || session.extra.contains_key(PASSPHRASE) {
            warnings.extend(migrate_session(store, secrets, &mut session));
        }
    }
    warnings
}

#[derive(Clone, Copy)]
enum Change<'a> {
    Keep,
    Remove,
    Set(&'a str),
}

fn update_secret(secrets: &dyn SecretStore, key: &str, change: Change) -> Result<(), String> {
    match change {
        Change::Keep => Ok(()),
        Change::Remove => secrets.delete(key),
        Change::Set(value) => secrets.set(key, value),
    }
}

// Stage both changes before writing JSON. Reverse any successful writes on the first error.
fn persist(
    store: &mut SessionStore,
    secrets: &dyn SecretStore,
    mut session: SessionConfig,
    password: Change,
    passphrase: Change,
) -> Result<SessionConfig, String> {
    let mut undo: Vec<(String, Option<Zeroizing<String>>)> = Vec::new();
    let result = (|| {
        for (key_pair, key, change) in [
            (false, password_key(&session.id), password),
            (true, passphrase_key(&session.id), passphrase),
        ] {
            let old_value = legacy(&session, key_pair).map(Zeroizing::new);
            let change = match change {
                Change::Keep => match old_value.as_ref() {
                    Some(value) => Change::Set(value),
                    None => continue,
                },
                change => change,
            };
            let previous = secrets.get(&key)?.map(Zeroizing::new);
            if !(matches!(change, Change::Remove) && previous.is_none()) {
                update_secret(secrets, &key, change)?;
                undo.push((key, previous));
            }
            mark(&mut session, key_pair, matches!(change, Change::Set(_)));
        }
        store.upsert_session(session.clone())
    })();
    if let Err(error) = result {
        let mut message = format!("保存会话或系统凭据失败 · {error}");
        for (key, previous) in undo.into_iter().rev() {
            let revert = previous
                .as_ref()
                .map_or(Change::Remove, |value| Change::Set(value));
            if let Err(e) = update_secret(secrets, &key, revert) {
                message.push_str(&format!("，凭据回滚失败 · {e}"));
            }
        }
        return Err(message);
    }
    Ok(session)
}

pub fn save_form_credentials(
    store: &mut SessionStore,
    secrets: &dyn SecretStore,
    form: &Form,
    session: SessionConfig,
) -> Result<SessionConfig, String> {
    let switched = form.original.conection_type != session.conection_type
        && store.find_session(&session.id).is_some();
    let public_key = session.authentication_type == AUTH_PUBLICKEY;
    fn change(input: &str, relevant: bool, remove: bool) -> Change<'_> {
        if relevant && !input.is_empty() {
            Change::Set(input)
        } else if remove {
            Change::Remove
        } else {
            Change::Keep
        }
    }
    let password = change(&form.password, !public_key, switched || form.clear_password);
    let passphrase = change(
        &form.passphrase,
        public_key,
        switched || form.clear_passphrase,
    );
    persist(store, secrets, session, password, passphrase)
}

impl RuShellApp {
    pub fn save_prompt_password(
        &mut self,
        session: SessionConfig,
        password: &str,
    ) -> Result<SessionConfig, String> {
        persist(
            &mut self.store,
            self.secrets.as_ref(),
            session,
            Change::Set(password),
            Change::Keep,
        )
    }

    pub fn duplicate_session(
        &mut self,
        mut session: SessionConfig,
    ) -> Result<SessionConfig, String> {
        let secrets = self.secrets.as_ref();
        let warnings = migrate_session(&mut self.store, secrets, &mut session);
        if !warnings.is_empty() {
            return Err(warnings.join("，"));
        }
        let password = read_secret(&session, secrets, false)?.map(Zeroizing::new);
        let passphrase = read_secret(&session, secrets, true)?.map(Zeroizing::new);
        let mut copy = duplicate(session);
        mark(&mut copy, false, false);
        mark(&mut copy, true, false);
        persist(
            &mut self.store,
            secrets,
            copy,
            password
                .as_ref()
                .map_or(Change::Keep, |value| Change::Set(value)),
            passphrase
                .as_ref()
                .map_or(Change::Keep, |value| Change::Set(value)),
        )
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
    pub clear_password: bool,
    pub clear_passphrase: bool,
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
    password_input: Zeroizing<String>,
    clear_password: bool,
    clear_passphrase: bool,
    authentication_type: i32,
    path: String,
    passphrase: Zeroizing<String>,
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
            password_input: Zeroizing::new(form.password.clone()),
            clear_password: form.clear_password,
            clear_passphrase: form.clear_passphrase,
            authentication_type: form.session.authentication_type,
            path: form.path.clone(),
            passphrase: Zeroizing::new(form.passphrase.clone()),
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
        form.password.zeroize();
        form.passphrase.zeroize();
        form.password = self.password_input.to_string();
        form.clear_password = self.clear_password;
        form.clear_passphrase = self.clear_passphrase;
        form.session.authentication_type = self.authentication_type;
        form.path = self.path;
        form.passphrase = self.passphrase.to_string();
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
            clear_password: false,
            clear_passphrase: false,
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
            self.clear_password = false;
            self.clear_passphrase = false;
            self.rdp_auto_login = false;
            self.passphrase.zeroize();
            self.session.extra.remove(PASSWORD_STORED);
            self.session.extra.remove(PASSPHRASE_STORED);
            self.session
                .extra
                .retain(|k, _| !k.starts_with("private_key_"));
            // Never publish credentials from one protocol to the other.
            self.session.password.clear();
            self.password.zeroize();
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
        if (self.clear_password && !self.password.is_empty())
            || (self.clear_passphrase && !self.passphrase.is_empty())
        {
            return Err("清除凭据时请将对应输入框留空，或取消勾选清除");
        }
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
        } else {
            s.authentication_type = AUTH_PASSWORD;
        }
        Ok(s)
    }
}
impl Default for Form {
    fn default() -> Self {
        Self::new(SessionConfig::new("root", "", "", 22, ""))
    }
}

impl Drop for Form {
    fn drop(&mut self) {
        // Best effort only. GPUI TextInput, IME and platform buffers are outside our control.
        self.password.zeroize();
        self.passphrase.zeroize();
    }
}
