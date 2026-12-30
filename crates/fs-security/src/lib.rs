//! OS-backed storage for RuShell credentials.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Mutex,
};
use zeroize::Zeroizing;

#[cfg(any(windows, target_os = "macos"))]
mod index;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

pub trait SecretStore: Send + Sync {
    fn set(&self, key: &str, secret: &str) -> Result<(), String>;
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn delete(&self, key: &str) -> Result<(), String>;
    fn list_keys(&self) -> Result<Vec<String>, String>;
    fn backend_name(&self) -> &'static str;
    fn available(&self) -> bool;
}

fn validate_key(key: &str) -> Result<(), String> {
    if !(1..=200).contains(&key.len())
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
    {
        return Err("凭据键须为 1 至 200 个英文字母、数字或 . _ : -".into());
    }
    Ok(())
}

pub struct SystemSecretStore {
    dir: PathBuf,
}

impl SystemSecretStore {
    pub fn new(data_root: &Path) -> Result<Self, String> {
        let dir = data_root.join("secrets");
        #[cfg(any(windows, target_os = "macos"))]
        index::init(&dir)?;
        Ok(Self { dir })
    }

    pub fn secrets_dir(&self) -> &Path {
        &self.dir
    }
}

#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(windows)]
use windows as backend;

#[cfg(any(windows, target_os = "macos"))]
impl SecretStore for SystemSecretStore {
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        validate_key(key)?;
        index::update(&self.dir, key, true, || {
            backend::set(&self.dir, key, secret)
        })
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        validate_key(key)?;
        index::check_dir(&self.dir)?;
        backend::get(&self.dir, key)
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        validate_key(key)?;
        index::update(&self.dir, key, false, || backend::delete(&self.dir, key))
    }
    fn list_keys(&self) -> Result<Vec<String>, String> {
        index::check_dir(&self.dir)?;
        Ok(index::read(&self.dir)?.into_iter().collect())
    }
    fn backend_name(&self) -> &'static str {
        backend::NAME
    }
    fn available(&self) -> bool {
        backend::available()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
const UNSUPPORTED: &str = "仅支持 Windows DPAPI 或 macOS 钥匙串";

#[cfg(not(any(windows, target_os = "macos")))]
impl SecretStore for SystemSecretStore {
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Err(UNSUPPORTED.into())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
    fn list_keys(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn backend_name(&self) -> &'static str {
        "不可用"
    }
    fn available(&self) -> bool {
        false
    }
}

#[derive(Default)]
struct Memory {
    entries: BTreeMap<String, Zeroizing<String>>,
    fail_sets: bool,
    fail_gets: bool,
    fail_deletes: bool,
}

/// Deterministic in-memory test double. Never selected as an automatic fallback.
#[derive(Default)]
pub struct MemorySecretStore(Mutex<Memory>);

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Memory> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn fail_sets(&self, fail: bool) {
        self.state().fail_sets = fail;
    }
    pub fn fail_gets(&self, fail: bool) {
        self.state().fail_gets = fail;
    }
    pub fn fail_deletes(&self, fail: bool) {
        self.state().fail_deletes = fail;
    }
    /// Returns plaintext copies for tests only.
    pub fn snapshot(&self) -> BTreeMap<String, String> {
        self.state()
            .entries
            .iter()
            .map(|(k, v)| (k.clone(), v.to_string()))
            .collect()
    }
}

impl SecretStore for MemorySecretStore {
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        validate_key(key)?;
        let mut state = self.state();
        if state.fail_sets {
            return Err("模拟写入凭据失败".into());
        }
        state
            .entries
            .insert(key.to_owned(), Zeroizing::new(secret.to_owned()));
        Ok(())
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        validate_key(key)?;
        let state = self.state();
        if state.fail_gets {
            return Err("模拟读取凭据失败".into());
        }
        Ok(state
            .entries
            .get(key)
            .map(|value| value.as_str().to_owned()))
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        validate_key(key)?;
        let mut state = self.state();
        if state.fail_deletes {
            return Err("模拟删除凭据失败".into());
        }
        state.entries.remove(key);
        Ok(())
    }
    fn list_keys(&self) -> Result<Vec<String>, String> {
        Ok(self.state().entries.keys().cloned().collect())
    }
    fn backend_name(&self) -> &'static str {
        "测试内存"
    }
    fn available(&self) -> bool {
        true
    }
}
