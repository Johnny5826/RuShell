mod view;
use std::{
    cmp::Ordering,
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
pub use view::FileManagerView;

#[derive(Clone, Debug)]
pub struct RemoteFileItem {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub modified: Option<u64>,
}
#[derive(Clone, Debug)]
pub struct LocalEntry {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
    pub modified: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferDir {
    Download,
    Upload,
}
#[derive(Clone, Debug)]
pub struct TransferView {
    pub name: String,
    pub done: u64,
    pub total: u64,
    pub direction: TransferDir,
    pub active: bool,
}
#[derive(Clone, Debug)]
pub enum FileAction {
    RemoteHomeRequest,
    RemoteListRequest(String),
    RemoteMkdir { path: String },
    RemoteDelete { path: String, is_dir: bool },
    RemoteRename { from: String, to: String },
    DownloadRequest { remote: String, local_dir: PathBuf },
    UploadRequest { local: PathBuf, remote_dir: String },
}

pub struct FileManagerState {
    pub local_dir: PathBuf,
    pub local_entries: Vec<LocalEntry>,
    pub local_selected: Option<usize>,
    pub remote_dir: String,
    pub remote_entries: Vec<RemoteFileItem>,
    pub remote_selected: Option<usize>,
    pub remote_loaded: bool,
    pub remote_path_input: String,
    pub error: Option<String>,
    pub status: Option<String>,
    pub transfer: Option<TransferView>,
    local_path_input: String,
    new_folder_input: Option<String>,
    rename_input: Option<String>,
    pending_delete: Option<usize>,
}
impl FileManagerState {
    pub fn new(local_dir: PathBuf) -> Self {
        let fallback = dirs_fallback();
        let mut this = Self {
            local_dir: fallback,
            local_entries: Vec::new(),
            local_selected: None,
            remote_dir: "/".into(),
            remote_entries: Vec::new(),
            remote_selected: None,
            remote_loaded: false,
            remote_path_input: "/".into(),
            error: None,
            status: None,
            transfer: None,
            local_path_input: String::new(),
            new_folder_input: None,
            rename_input: None,
            pending_delete: None,
        };
        if local_dir.is_dir() {
            this.cd_local(local_dir);
        } else {
            this.refresh_local();
            this.local_path_input = this.local_dir.to_string_lossy().into_owned();
        }
        this
    }
    pub fn refresh_local(&mut self) {
        self.error = None;
        let selected_path = self
            .local_selected
            .and_then(|i| self.local_entries.get(i))
            .map(|e| e.path.clone());
        let entries = match fs::read_dir(&self.local_dir) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(format!("无法读取本地目录: {e}"));
                return;
            }
        };
        let mut result = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(v) => v,
                Err(e) => {
                    self.error = Some(format!("读取目录项失败: {e}"));
                    continue;
                }
            };
            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(v) => v,
                Err(_) => continue,
            };
            let modified = meta.modified().ok().and_then(unix_secs);
            result.push(LocalEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                path,
                size: if meta.is_file() { meta.len() } else { 0 },
                is_dir: meta.is_dir(),
                modified,
            });
        }
        result.sort_by(|a, b| entry_cmp(a.is_dir, &a.name, b.is_dir, &b.name));
        self.local_entries = result;
        self.local_selected =
            selected_path.and_then(|path| self.local_entries.iter().position(|e| e.path == path));
    }
    pub fn cd_local(&mut self, path: PathBuf) {
        if !path.is_dir() {
            self.error = Some(format!("本地目录不存在: {}", path.display()));
            return;
        }
        self.local_dir = path;
        self.local_path_input = self.local_dir.to_string_lossy().into_owned();
        self.local_selected = None;
        self.error = None;
        self.refresh_local();
    }
    fn cancel_edit(&mut self) {
        self.new_folder_input = None;
        self.rename_input = None;
        self.pending_delete = None;
    }
    pub fn apply_remote_home(&mut self, home: &str) {
        self.cancel_edit();
        self.remote_dir = if home.trim().is_empty() {
            "/".into()
        } else {
            home.into()
        };
        self.remote_path_input = self.remote_dir.clone();
        self.remote_loaded = false;
        self.remote_entries.clear();
        self.remote_selected = None;
        self.error = None;
        self.status = None;
    }
    pub fn apply_remote_list(&mut self, path: &str, mut entries: Vec<RemoteFileItem>) {
        let selected_path = self
            .remote_selected
            .and_then(|i| self.remote_entries.get(i))
            .map(|e| e.path.clone());
        entries.sort_by(|a, b| entry_cmp(a.is_dir, &a.name, b.is_dir, &b.name));
        if self.remote_dir != path {
            self.cancel_edit();
        }
        self.remote_dir = if path.is_empty() {
            "/".into()
        } else {
            path.into()
        };
        self.remote_path_input = self.remote_dir.clone();
        self.remote_entries = entries;
        self.remote_loaded = true;
        self.remote_selected =
            selected_path.and_then(|p| self.remote_entries.iter().position(|e| e.path == p));
        self.error = None;
        self.status = None;
        self.pending_delete = None;
        if self.remote_selected.is_none() {
            self.rename_input = None;
        }
    }
    pub fn apply_remote_error(&mut self, msg: &str) {
        self.remote_path_input = self.remote_dir.clone();
        self.error = Some(msg.to_owned());
    }
    pub fn apply_ok(&mut self, msg: &str) {
        self.status = Some(msg.to_owned());
        self.error = None;
        self.cancel_edit();
    }
    pub fn set_transfer(&mut self, t: Option<TransferView>) {
        self.transfer = t;
    }
    pub fn set_download_dir(&mut self, _dir: PathBuf) {}
}
fn dirs_fallback() -> PathBuf {
    dirs_home()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}
fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
}
fn unix_secs(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}
fn entry_cmp(ad: bool, an: &str, bd: bool, bn: &str) -> Ordering {
    bd.cmp(&ad)
        .then_with(|| an.to_lowercase().cmp(&bn.to_lowercase()))
        .then_with(|| an.cmp(bn))
}

pub fn remote_parent(path: &str) -> String {
    let p = path.trim();
    if p.is_empty() || p == "/" {
        return "/".into();
    }
    let trimmed = p.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".into();
    }
    match trimmed.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => trimmed[..i].to_owned(),
        None => "/".into(),
    }
}
pub fn join_remote(dir: &str, name: &str) -> String {
    let name = name.trim_matches('/');
    if name.is_empty() {
        return if dir.is_empty() {
            "/".into()
        } else {
            dir.into()
        };
    }
    let d = if dir.is_empty() {
        "/"
    } else {
        dir.trim_end_matches('/')
    };
    if d == "/" {
        format!("/{name}")
    } else {
        format!("{d}/{name}")
    }
}
// UTC, using a March-based Gregorian year so leap days fall at the end.
// Reducing to a 400-year cycle keeps the arithmetic bounded even for u64::MAX.
fn format_modified(time: Option<u64>) -> String {
    let Some(seconds) = time else {
        return "-".into();
    };
    let days = (seconds / 86400 + 719468) % 146097;
    let year = (days - days / 1460 + days / 36524 - days / 146096) / 365;
    let day_of_year = days - (365 * year + year / 4 - year / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = (march_month + 2) % 12 + 1;
    format!(
        "{month:02}-{day:02} {:02}:{:02}",
        seconds / 3600 % 24,
        seconds / 60 % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modified_dates_are_utc_and_leap_year_aware() {
        assert_eq!(format_modified(None), "-");
        assert_eq!(format_modified(Some(0)), "01-01 00:00");
        assert_eq!(format_modified(Some(951782400)), "02-29 00:00");
        assert_eq!(format_modified(Some(1704067199)), "12-31 23:59");
        assert_eq!(format_modified(Some(4107542400)), "03-01 00:00");
        assert_eq!(format_modified(Some(u64::MAX)).len(), 11);
    }
}
