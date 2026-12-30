use crate::session::{FolderConfig, SessionConfig, ROOT_PARENT};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static ATOMIC_COUNTER: AtomicU64 = AtomicU64::new(0);

fn is_valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

fn canonical_inside(root: &Path, path: &Path) -> bool {
    let Ok(root) = fs::canonicalize(root) else {
        return false;
    };
    fs::canonicalize(path)
        .ok()
        .is_some_and(|path| path.starts_with(root))
}

#[derive(Clone, Debug)]
pub struct SessionStore {
    root: PathBuf,
    folders: Vec<FolderConfig>,
    sessions: Vec<SessionConfig>,
    pub warnings: Vec<String>,
}

impl SessionStore {
    pub fn load(conn_dir: &Path) -> Result<Self, String> {
        let mut store = Self {
            root: conn_dir.to_path_buf(),
            folders: Vec::new(),
            sessions: Vec::new(),
            warnings: Vec::new(),
        };
        if !conn_dir.exists() {
            return Ok(store);
        }
        if !conn_dir.is_dir() {
            return Err(format!(
                "connection path is not a directory: {}",
                conn_dir.display()
            ));
        }
        let canonical_root = fs::canonicalize(conn_dir).map_err(|e| e.to_string())?;
        let mut stack = vec![conn_dir.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(v) => v,
                Err(e) => {
                    store
                        .warnings
                        .push(format!("cannot read {}: {}", dir.display(), e));
                    continue;
                }
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if fs::canonicalize(&path)
                        .ok()
                        .is_some_and(|path| path.starts_with(&canonical_root))
                    {
                        stack.push(path);
                    }
                    continue;
                }
                let file_name = path
                    .file_name()
                    .and_then(|x| x.to_str())
                    .unwrap_or_default();
                let text = match fs::read_to_string(&path) {
                    Ok(v) => v,
                    Err(e) => {
                        store
                            .warnings
                            .push(format!("cannot read {}: {}", path.display(), e));
                        continue;
                    }
                };
                if file_name.eq_ignore_ascii_case("folder.json") {
                    match serde_json::from_str::<FolderConfig>(&text) {
                        Ok(folder) if is_valid_id(&folder.id) => store.folders.push(folder),
                        Ok(folder) => store.warnings.push(format!(
                            "invalid folder id in {}: {}",
                            path.display(),
                            folder.id
                        )),
                        Err(e) => {
                            store
                                .warnings
                                .push(format!("invalid folder {}: {}", path.display(), e))
                        }
                    }
                } else if file_name.ends_with("_connect_config.json") {
                    match serde_json::from_str::<SessionConfig>(&text) {
                        Ok(session) if is_valid_id(&session.id) => store.sessions.push(session),
                        Ok(session) => store.warnings.push(format!(
                            "invalid session id in {}: {}",
                            path.display(),
                            session.id
                        )),
                        Err(e) => store.warnings.push(format!(
                            "invalid session {}: {}",
                            path.display(),
                            e
                        )),
                    }
                }
            }
        }
        let mut folders: HashMap<String, FolderConfig> = HashMap::new();
        for folder in store.folders.drain(..) {
            if let Some(previous) = folders.get(&folder.id) {
                store.warnings.push(format!(
                    "duplicate folder id {}, keeping newest modified_time",
                    folder.id
                ));
                if folder.modified_time >= previous.modified_time {
                    folders.insert(folder.id.clone(), folder);
                }
            } else {
                folders.insert(folder.id.clone(), folder);
            }
        }
        store.folders = folders.into_values().collect();
        let mut sessions: HashMap<String, SessionConfig> = HashMap::new();
        for session in store.sessions.drain(..) {
            if let Some(previous) = sessions.get(&session.id) {
                store.warnings.push(format!(
                    "duplicate session id {}, keeping newest modified_time",
                    session.id
                ));
                if session.modified_time >= previous.modified_time {
                    sessions.insert(session.id.clone(), session);
                }
            } else {
                sessions.insert(session.id.clone(), session);
            }
        }
        store.sessions = sessions.into_values().collect();
        store.sort_items();
        Ok(store)
    }

    fn sort_items(&mut self) {
        self.folders.sort_by(|a, b| {
            a.order
                .cmp(&b.order)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        self.sessions.sort_by(|a, b| {
            a.order
                .cmp(&b.order)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    pub fn folders(&self) -> &[FolderConfig] {
        &self.folders
    }
    pub fn sessions(&self) -> &[SessionConfig] {
        &self.sessions
    }
    pub fn find_session(&self, id: &str) -> Option<&SessionConfig> {
        self.sessions.iter().find(|s| s.id == id)
    }
    pub fn find_folder(&self, id: &str) -> Option<&FolderConfig> {
        self.folders.iter().find(|f| f.id == id)
    }

    fn folder_dir(&self, folder_id: &str) -> Option<PathBuf> {
        if !is_valid_id(folder_id) {
            return None;
        }
        let path = self.root.join(folder_id);
        self.find_folder(folder_id)
            .filter(|_| canonical_inside(&self.root, &path))
            .map(|_| path)
    }

    fn session_path(&self, session: &SessionConfig) -> Result<PathBuf, String> {
        if !is_valid_id(&session.id) {
            return Err("会话 id 非法".to_owned());
        }
        let dir = if session.parent_id.is_empty() || session.parent_id == ROOT_PARENT {
            self.root.clone()
        } else if !is_valid_id(&session.parent_id) {
            return Err("父文件夹 id 非法".to_owned());
        } else {
            self.folder_dir(&session.parent_id)
                .ok_or_else(|| "文件夹不存在".to_owned())?
        };
        Ok(dir.join(format!("{}_connect_config.json", session.id)))
    }

    fn atomic_write<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
        let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
        let parent = path
            .parent()
            .ok_or_else(|| "target has no parent".to_owned())?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let counter = ATOMIC_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(
            ".{}.tmp-{}-{}",
            path.file_name()
                .and_then(|x| x.to_str())
                .unwrap_or("config"),
            std::process::id(),
            counter
        ));
        let result = (|| {
            let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
            use std::io::Write;
            file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            file.sync_all().map_err(|e| e.to_string())?;
            drop(file);
            if fs::rename(&tmp, path).is_ok() {
                return Ok(());
            }
            if !path.exists() {
                return Err("cannot atomically replace file".to_owned());
            }
            let backup = parent.join(format!(
                ".{}.bak-{}-{}",
                path.file_name()
                    .and_then(|x| x.to_str())
                    .unwrap_or("config"),
                std::process::id(),
                counter
            ));
            fs::rename(path, &backup).map_err(|e| e.to_string())?;
            match fs::rename(&tmp, path) {
                Ok(()) => {
                    let _ = fs::remove_file(backup);
                    Ok(())
                }
                Err(e) => {
                    let _ = fs::rename(&backup, path);
                    Err(e.to_string())
                }
            }
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    pub fn upsert_session(&mut self, mut session: SessionConfig) -> Result<(), String> {
        if session.id.is_empty() {
            session.id = SessionConfig::gen_id();
        }
        if !is_valid_id(&session.id) {
            return Err("会话 id 非法".to_owned());
        }
        if !session.parent_id.is_empty() && session.parent_id != ROOT_PARENT {
            if !is_valid_id(&session.parent_id) {
                return Err("父文件夹 id 非法".to_owned());
            }
            if self.find_folder(&session.parent_id).is_none() {
                return Err("文件夹不存在".to_owned());
            }
        } else {
            session.parent_id = ROOT_PARENT.to_owned();
        }
        session.modified_time = now_millis();
        let old_paths = self.locate_session_paths(&session.id);
        let path = self.session_path(&session)?;
        Self::atomic_write(&path, &session)?;
        let mut remove_error = None;
        for old_path in old_paths {
            if old_path != path {
                if let Err(error) = fs::remove_file(old_path) {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        remove_error = Some(error.to_string());
                    }
                }
            }
        }
        if let Some(existing) = self.sessions.iter_mut().find(|s| s.id == session.id) {
            *existing = session;
        } else {
            self.sessions.push(session);
        }
        self.sort_items();
        remove_error.map_or(Ok(()), Err)
    }

    pub fn upsert_folder(&mut self, mut folder: FolderConfig) -> Result<(), String> {
        if folder.id.is_empty() {
            folder.id = SessionConfig::gen_id();
        }
        if !is_valid_id(&folder.id) {
            return Err("文件夹 id 非法".to_owned());
        }
        if folder.parent_id.is_empty() || folder.parent_id == ROOT_PARENT {
            folder.parent_id = ROOT_PARENT.to_owned();
        } else if !is_valid_id(&folder.parent_id) {
            return Err("父文件夹 id 非法".to_owned());
        } else if self.find_folder(&folder.parent_id).is_none() {
            return Err("父文件夹不存在".to_owned());
        }
        if folder.parent_id == folder.id {
            return Err("文件夹不能挂到自身".to_owned());
        }
        if folder.parent_id != ROOT_PARENT {
            let mut current = folder.parent_id.clone();
            let mut seen = Vec::new();
            loop {
                if current == folder.id {
                    return Err("文件夹层级成环".to_owned());
                }
                if !seen.iter().all(|id| id != &current) {
                    return Err("文件夹层级成环".to_owned());
                }
                seen.push(current.clone());
                let Some(parent) = self.find_folder(&current) else {
                    return Err("父文件夹不存在".to_owned());
                };
                if parent.parent_id.is_empty() || parent.parent_id == ROOT_PARENT {
                    break;
                }
                current = parent.parent_id.clone();
            }
        }
        folder.modified_time = now_millis();
        fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        let folder_dir = self.root.join(&folder.id);
        if folder_dir.exists() && !canonical_inside(&self.root, &folder_dir) {
            return Err("文件夹路径非法".to_owned());
        }
        let path = self.root.join(&folder.id).join("folder.json");
        Self::atomic_write(&path, &folder)?;
        if let Some(existing) = self.folders.iter_mut().find(|f| f.id == folder.id) {
            *existing = folder;
        } else {
            self.folders.push(folder);
        }
        self.sort_items();
        Ok(())
    }

    fn locate_session_paths(&self, id: &str) -> Vec<PathBuf> {
        if !is_valid_id(id) {
            return Vec::new();
        }
        let suffix = format!("{}_connect_config.json", id);
        let mut found = Vec::new();
        let Ok(canonical_root) = fs::canonicalize(&self.root) else {
            return found;
        };
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if fs::canonicalize(&path)
                        .ok()
                        .is_some_and(|path| path.starts_with(&canonical_root))
                    {
                        stack.push(path);
                    }
                } else if path.file_name().and_then(|x| x.to_str()) == Some(suffix.as_str()) {
                    found.push(path);
                }
            }
        }
        found
    }

    fn session_files_with_parents(&self) -> Vec<(PathBuf, Option<String>)> {
        let mut found = Vec::new();
        let Ok(canonical_root) = fs::canonicalize(&self.root) else {
            return found;
        };
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if fs::canonicalize(&path)
                        .ok()
                        .is_some_and(|path| path.starts_with(&canonical_root))
                    {
                        stack.push(path);
                    }
                    continue;
                }
                let is_session = path
                    .file_name()
                    .and_then(|x| x.to_str())
                    .is_some_and(|name| name.ends_with("_connect_config.json"));
                if !is_session {
                    continue;
                }
                let parent = fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| serde_json::from_str::<SessionConfig>(&text).ok())
                    .map(|session| session.parent_id);
                found.push((path, parent));
            }
        }
        found
    }

    pub fn delete_session(&mut self, id: &str) -> Result<(), String> {
        if !is_valid_id(id) {
            return Err("会话 id 非法".to_owned());
        }
        let mut first_error = None;
        for path in self.locate_session_paths(id) {
            if let Err(error) = fs::remove_file(path) {
                if error.kind() != std::io::ErrorKind::NotFound && first_error.is_none() {
                    first_error = Some(error.to_string());
                }
            }
        }
        self.sessions.retain(|s| s.id != id);
        first_error.map_or(Ok(()), Err)
    }

    pub fn delete_folder(&mut self, id: &str) -> Result<(), String> {
        if id.is_empty() || id == ROOT_PARENT || !is_valid_id(id) || self.find_folder(id).is_none()
        {
            return Err("文件夹不存在".to_owned());
        }
        let root = fs::canonicalize(&self.root).map_err(|e| e.to_string())?;
        let target = fs::canonicalize(self.root.join(id)).map_err(|e| e.to_string())?;
        if target == root
            || target
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .is_empty()
            || !target.starts_with(&root)
        {
            return Err("文件夹路径非法".to_owned());
        }

        let mut removed = vec![id.to_owned()];
        loop {
            let more: Vec<String> = self
                .folders
                .iter()
                .filter(|folder| {
                    !removed.iter().any(|item| item == &folder.id)
                        && removed.iter().any(|item| item == &folder.parent_id)
                })
                .map(|folder| folder.id.clone())
                .collect();
            if more.is_empty() {
                break;
            }
            removed.extend(more);
        }

        let mut folder_paths = Vec::new();
        for folder_id in &removed {
            let path = fs::canonicalize(self.root.join(folder_id)).map_err(|e| e.to_string())?;
            if path == root
                || path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .is_empty()
                || !path.starts_with(&root)
            {
                return Err("文件夹路径非法".to_owned());
            }
            folder_paths.push(path);
        }

        let mut first_error = None;
        for (path, parent) in self.session_files_with_parents() {
            if parent
                .as_deref()
                .is_some_and(|parent| removed.iter().any(|item| item == parent))
                && path.parent() == Some(self.root.as_path())
            {
                if let Err(error) = fs::remove_file(path) {
                    if error.kind() != std::io::ErrorKind::NotFound && first_error.is_none() {
                        first_error = Some(error.to_string());
                    }
                }
            }
        }
        for path in folder_paths {
            if let Err(error) = fs::remove_dir_all(path) {
                if error.kind() != std::io::ErrorKind::NotFound && first_error.is_none() {
                    first_error = Some(error.to_string());
                }
            }
        }
        self.folders
            .retain(|folder| !removed.iter().any(|item| item == &folder.id));
        self.sessions
            .retain(|session| !removed.iter().any(|item| item == &session.parent_id));
        first_error.map_or(Ok(()), Err)
    }

    pub fn new_folder(&mut self, parent_id: &str, name: &str) -> Result<FolderConfig, String> {
        let now = now_millis();
        let folder = FolderConfig {
            id: SessionConfig::gen_id(),
            parent_id: if parent_id.is_empty() || parent_id == ROOT_PARENT {
                ROOT_PARENT.to_owned()
            } else if self.find_folder(parent_id).is_some() {
                parent_id.to_owned()
            } else {
                ROOT_PARENT.to_owned()
            },
            name: name.to_owned(),
            create_time: now,
            modified_time: now,
            access_time: now,
            sort_time: now,
            ..FolderConfig::default()
        };
        self.upsert_folder(folder.clone())?;
        Ok(folder)
    }

    pub fn sessions_in_folder(&self, folder_id: &str) -> Vec<&SessionConfig> {
        let top_level = folder_id.is_empty() || folder_id == ROOT_PARENT;
        let mut items = self
            .sessions
            .iter()
            .filter(|session| {
                if top_level {
                    session.parent_id.is_empty() || session.parent_id == ROOT_PARENT
                } else {
                    session.parent_id == folder_id
                }
            })
            .collect::<Vec<_>>();
        items.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.name.cmp(&b.name)));
        items
    }

    pub fn child_folders(&self, parent_id: &str) -> Vec<&FolderConfig> {
        let top_level = parent_id.is_empty() || parent_id == ROOT_PARENT;
        let mut items = self
            .folders
            .iter()
            .filter(|folder| {
                if top_level {
                    folder.parent_id.is_empty() || folder.parent_id == ROOT_PARENT
                } else {
                    folder.parent_id == parent_id
                }
            })
            .collect::<Vec<_>>();
        items.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.name.cmp(&b.name)));
        items
    }
}
