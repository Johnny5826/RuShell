use crate::app::RuShellApp;
use crate::connection::{Status, TerminalTab};
use fs_core::config::{normalize_transfer_conflict_policy, TRANSFER_ASK, TRANSFER_OVERWRITE};
use serde::{Deserialize, Serialize};
use tempfile::{NamedTempFile, TempPath};

const MAX_FAILURES: usize = 50;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FailedTransfer {
    pub direction: String,
    pub local: PathBuf,
    pub remote: String,
    pub error: String,
    pub at_ms: i64,
}

impl FailedTransfer {
    pub fn load(root: &Path) -> Result<Vec<Self>, String> {
        let text = match fs::read(root.join("transfers.json")) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.to_string()),
        };
        let mut items: Vec<Self> = serde_json::from_slice(&text).map_err(|e| e.to_string())?;
        items.truncate(MAX_FAILURES);
        Ok(items)
    }
}

pub struct TransferJob {
    pub direction: TransferDir,
    pub local: PathBuf,
    pub remote: String,
    stage: Option<TempPath>,
}

impl TransferJob {
    fn new(direction: TransferDir, local: PathBuf, remote: String) -> Self {
        Self {
            direction,
            local,
            remote,
            stage: None,
        }
    }
    fn failed(self, error: &str) -> FailedTransfer {
        FailedTransfer {
            direction: match self.direction {
                TransferDir::Download => "download",
                TransferDir::Upload => "upload",
            }
            .into(),
            local: self.local,
            remote: self.remote,
            error: error.chars().take(2048).collect(),
            at_ms: (crate::app::now_secs() * 1000.) as i64,
        }
    }
    // fs-ssh atomically replaces its destination. Stage in the same directory, then
    // publish without replacement even if another writer claimed the name since selection.
    fn prepare_download(&mut self, overwrite: bool) -> Result<PathBuf, String> {
        if overwrite {
            return Ok(self.local.clone());
        }
        let dir = self.local.parent().ok_or("无效的下载目录")?;
        let path = NamedTempFile::new_in(dir)
            .map_err(|e| e.to_string())?
            .into_temp_path();
        let dest = path.to_path_buf();
        self.stage = Some(path);
        Ok(dest)
    }
    fn finish(&mut self) -> Result<(), String> {
        if let Some(path) = self.stage.take() {
            path.persist_noclobber(&self.local)
                .map_err(|e| format!("保存下载失败，未覆盖目标文件 · {}", e.error))?;
        }
        Ok(())
    }
}

impl RuShellApp {
    pub fn pending_conflict(&self) -> Option<&TransferJob> {
        self.tabs.iter().find_map(|t| t.conflict.as_ref())
    }
    pub fn resolve_conflict(&mut self, overwrite: bool) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.conflict.is_some()) {
            if let Some(job) = tab.conflict.take() {
                if overwrite {
                    tab.send_transfer(job, true);
                } else {
                    tab.file_changes.message = true;
                    tab.files.apply_ok("已取消传输");
                }
            }
        }
    }
    pub fn reload_failures(&mut self) {
        self.failed_transfers = FailedTransfer::load(&self.paths.root).unwrap_or_else(|e| {
            self.notify(format!("读取失败传输记录出错 · {e}"));
            Vec::new()
        });
    }
    pub fn flush_failures(&mut self) -> bool {
        let mut changed = false;
        for tab in &mut self.tabs {
            for failure in tab.failures.drain(..) {
                self.failed_transfers.insert(0, failure);
                changed = true;
            }
        }
        if changed {
            self.failed_transfers.truncate(MAX_FAILURES);
            if let Err(e) = self.write_failures() {
                self.notify(format!("保存失败传输记录出错 · {e}"));
            }
        }
        changed
    }
    fn write_failures(&self) -> Result<(), String> {
        let temp = NamedTempFile::new_in(&self.paths.root).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(temp.as_file(), &self.failed_transfers)
            .map_err(|e| e.to_string())?;
        temp.as_file().sync_all().map_err(|e| e.to_string())?;
        temp.persist(self.paths.root.join("transfers.json"))
            .map_err(|e| e.error.to_string())?;
        Ok(())
    }
    pub fn clear_failures(&mut self) {
        if let Err(e) = fs::remove_file(self.paths.root.join("transfers.json")) {
            if e.kind() != std::io::ErrorKind::NotFound {
                self.notify(format!("清除失败传输记录出错 · {e}"));
                return;
            }
        }
        self.failed_transfers.clear();
        self.notify("已清除失败传输记录");
    }
}

use fs_panels::{join_remote, FileAction, RemoteFileItem, TransferDir, TransferView};
use fs_ssh::{BackendCommand as Cmd, SftpResponse};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Only apply remote deltas. Local browsing, path drafts, and selection live in the view.
#[derive(Default)]
pub struct FileChanges {
    pub home: Option<String>,
    pub list: bool,
    pub message: bool,
    pub transfer: bool,
    pub refresh: bool,
    pub local: bool,
}
pub fn unique_name(name: &str, exists: impl Fn(&str) -> bool) -> String {
    if !exists(name) {
        return name.into();
    }
    let (stem, ext) = name
        .rfind('.')
        .filter(|&i| i > 0)
        .map_or((name, ""), |i| name.split_at(i));
    for n in 1u64.. {
        let candidate = format!("{stem} ({n}){ext}");
        if !exists(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}
enum Target {
    Send(String, bool),
    Confirm,
}

fn choose_target(name: &str, policy: &str, exists: impl Fn(&str) -> bool) -> Target {
    match normalize_transfer_conflict_policy(policy) {
        TRANSFER_OVERWRITE => Target::Send(name.into(), true),
        TRANSFER_ASK if exists(name) => Target::Confirm,
        TRANSFER_ASK => Target::Send(name.into(), false),
        _ => Target::Send(unique_name(name, exists), false),
    }
}

fn download_target(remote: &str, dir: &Path, policy: &str) -> Result<Target, String> {
    let name = remote.rsplit('/').next().unwrap_or_default();
    if name.is_empty() || name == "." || name == ".." || name.contains(['\\', ':', '\0']) {
        return Err("无效的远程文件名".into());
    }
    fs::create_dir_all(dir).map_err(|e| format!("无法创建下载目录 · {e}"))?;
    Ok(choose_target(name, policy, |candidate| {
        dir.join(candidate).symlink_metadata().is_ok()
    }))
}

impl TerminalTab {
    fn file_error(&mut self, message: &str) {
        self.file_changes.message = true;
        self.files.apply_remote_error(message);
    }
    pub fn home(&mut self) {
        let req_id = self.next_id();
        self.list_req = Some(req_id);
        self.enqueue(Cmd::SftpHome { req_id });
    }
    fn list(&mut self, path: String) {
        let req_id = self.next_id();
        self.list_req = Some(req_id);
        self.enqueue(Cmd::SftpList { req_id, path });
    }
    fn operation_id(&mut self) -> u64 {
        let id = self.next_id();
        self.pending_ops.insert(id);
        id
    }
    fn refresh(&mut self) {
        if self.list_req.is_none() {
            self.refresh_pending = false;
            self.list(self.files.remote_dir.clone());
        } else {
            self.refresh_pending = true;
        }
    }
    fn transfer(&mut self, req_id: u64, direction: TransferDir, name: String) {
        self.transfer_req = Some(req_id);
        self.file_changes.transfer = true;
        self.files.set_transfer(Some(TransferView {
            name,
            direction,
            active: true,
            done: 0,
            total: 0,
        }));
    }
    fn send_transfer(&mut self, mut job: TransferJob, overwrite: bool) {
        let req_id = self.next_id();
        let remote = job.remote.clone();
        let name = remote.rsplit('/').next().unwrap_or_default().to_owned();
        let (cmd, name) = match job.direction {
            TransferDir::Download => {
                let local = match job.prepare_download(overwrite) {
                    Ok(path) => path,
                    Err(e) => {
                        self.failures.push(job.failed(&e));
                        self.file_error(&e);
                        return;
                    }
                };
                (
                    Cmd::SftpDownload {
                        req_id,
                        remote,
                        local,
                    },
                    job.local
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                )
            }
            TransferDir::Upload => (
                Cmd::SftpUpload {
                    req_id,
                    remote,
                    local: job.local.clone(),
                },
                name,
            ),
        };
        self.transfer(req_id, job.direction, name);
        self.active_transfer = Some(job);
        self.enqueue(cmd);
    }
    pub fn abort_transfer(&mut self, reason: &str) {
        if let Some(job) = self.active_transfer.take() {
            self.failures.push(job.failed(reason));
        }
        self.conflict = None;
    }
    #[cfg(test)]
    pub fn file_action(&mut self, action: FileAction) {
        self.file_action_with_policy(action, fs_core::config::TRANSFER_RENAME);
    }
    pub fn file_action_with_policy(&mut self, action: FileAction, policy: &str) {
        if self.demo {
            self.file_error("离线演示仅展示文件列表");
            return;
        }
        if self.status != Status::Connected {
            self.file_error("SFTP 尚未连接");
            return;
        }
        if self.pending_upload.is_some()
            && matches!(
                action,
                FileAction::RemoteHomeRequest | FileAction::RemoteListRequest(_)
            )
        {
            self.file_error("正在检查上传文件名，请稍候");
            return;
        }
        if (self.transfer_req.is_some() || self.conflict.is_some())
            && matches!(
                action,
                FileAction::UploadRequest { .. } | FileAction::DownloadRequest { .. }
            )
        {
            self.file_error("正在传输文件，请稍候");
            return;
        }
        let cmd = match action {
            FileAction::RemoteHomeRequest => return self.home(),
            FileAction::RemoteListRequest(path) => return self.list(path),
            FileAction::RemoteMkdir { path } => Cmd::SftpMkdir {
                req_id: self.operation_id(),
                path,
            },
            FileAction::RemoteDelete { path, is_dir: true } => Cmd::SftpRemoveDir {
                req_id: self.operation_id(),
                path,
            },
            FileAction::RemoteDelete {
                path,
                is_dir: false,
            } => Cmd::SftpRemoveFile {
                req_id: self.operation_id(),
                path,
            },
            FileAction::RemoteRename { from, to } => Cmd::SftpRename {
                req_id: self.operation_id(),
                from,
                to,
            },
            FileAction::DownloadRequest { remote, local_dir } => {
                let name = remote.rsplit('/').next().unwrap_or_default();
                let mut job = TransferJob::new(TransferDir::Download, local_dir.join(name), remote);
                match download_target(&job.remote, &local_dir, policy) {
                    Ok(Target::Send(name, overwrite)) => {
                        job.local = local_dir.join(name);
                        self.send_transfer(job, overwrite);
                    }
                    Ok(Target::Confirm) => self.conflict = Some(job),
                    Err(e) => {
                        self.failures.push(job.failed(&e));
                        self.file_error(&e);
                    }
                }
                return;
            }
            FileAction::UploadRequest { local, remote_dir } => {
                let name = local.file_name().unwrap_or_default().to_string_lossy();
                let job = TransferJob::new(
                    TransferDir::Upload,
                    local.clone(),
                    join_remote(&remote_dir, &name),
                );
                if !local.is_file() {
                    self.failures.push(job.failed("上传文件不存在"));
                    return self.file_error("上传文件不存在");
                }
                if policy == TRANSFER_OVERWRITE {
                    self.send_transfer(job, true);
                    return;
                }
                self.active_transfer = Some(job);
                // Check the target again, including changes since the last directory listing.
                let req_id = self.next_id();
                self.transfer(
                    req_id,
                    TransferDir::Upload,
                    local
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into(),
                );
                self.pending_upload = Some(normalize_transfer_conflict_policy(policy));
                Cmd::SftpList {
                    req_id,
                    path: remote_dir,
                }
            }
        };
        self.enqueue(cmd);
    }
    pub fn sftp_result(&mut self, id: u64, result: Result<SftpResponse, String>) {
        let is_list = self.list_req == Some(id);
        if is_list {
            self.list_req = None;
        }
        let is_transfer = self.transfer_req == Some(id);
        let is_op = self.pending_ops.remove(&id);
        match result {
            Ok(SftpResponse::Home(path)) if is_list => {
                self.file_changes.home = Some(path.clone());
                self.files.apply_remote_home(&path);
                self.refresh();
            }
            Ok(SftpResponse::List { path, entries }) if is_transfer => {
                if let (Some(policy), Some(mut job)) =
                    (self.pending_upload.take(), self.active_transfer.take())
                {
                    self.transfer_req = None;
                    self.file_changes.transfer = true;
                    self.files.set_transfer(None);
                    let source = job.local.file_name().unwrap_or_default().to_string_lossy();
                    match choose_target(&source, policy, |s| entries.iter().any(|e| e.name == s)) {
                        Target::Confirm => self.conflict = Some(job),
                        Target::Send(name, overwrite) => {
                            job.remote = join_remote(&path, &name);
                            self.send_transfer(job, overwrite);
                        }
                    }
                }
            }
            Ok(SftpResponse::List { path, entries }) if is_list => {
                let entries = entries
                    .into_iter()
                    .map(|e| RemoteFileItem {
                        name: e.name,
                        path: e.path,
                        size: e.size,
                        is_dir: e.is_dir,
                        is_symlink: e.is_symlink,
                        modified: e.modified,
                    })
                    .collect();
                self.file_changes.list = true;
                self.files.apply_remote_list(&path, entries);
                if self.refresh_pending {
                    self.refresh();
                }
            }
            Ok(SftpResponse::Ok) if is_op => {
                self.file_changes.message = true;
                self.files.apply_ok("操作完成");
                self.refresh();
            }
            Ok(response @ (SftpResponse::Downloaded { .. } | SftpResponse::Uploaded { .. }))
                if is_transfer =>
            {
                self.transfer_req = None;
                self.file_changes.transfer = true;
                self.files.set_transfer(None);
                if let Some(mut job) = self.active_transfer.take() {
                    if let Err(e) = job.finish() {
                        self.failures.push(job.failed(&e));
                        self.file_error(&e);
                        return;
                    }
                }
                self.file_changes.refresh = true;
                self.files.refresh_local();
                if matches!(response, SftpResponse::Uploaded { .. }) {
                    self.file_changes.message = true;
                    self.files.apply_ok("上传完成");
                    self.refresh();
                } else {
                    self.file_changes.message = true;
                    self.files.apply_ok("下载完成");
                }
            }
            Err(e) if is_list || is_transfer || is_op => {
                if is_transfer {
                    self.abort_transfer(&e);
                    self.transfer_req = None;
                    self.pending_upload = None;
                    self.file_changes.transfer = true;
                    self.files.set_transfer(None);
                }
                self.file_error(&e);
                if is_list {
                    self.files
                        .remote_path_input
                        .clone_from(&self.files.remote_dir);
                    if self.refresh_pending {
                        self.refresh();
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_name_policy_and_late_download_conflict_do_not_clobber() {
        let exists = |s: &str| s == "report.txt";
        for value in ["rename", "bad"] {
            assert!(
                matches!(choose_target("report.txt",value,exists),Target::Send(name,false) if name=="report (1).txt")
            );
        }
        assert!(matches!(
            choose_target("report.txt", "ask", exists),
            Target::Confirm
        ));
        assert!(matches!(
            choose_target("another.txt", "ask", exists),
            Target::Send(_, false)
        ));
        assert!(
            matches!(choose_target("report.txt","overwrite",exists),Target::Send(name,true) if name=="report.txt")
        );
        let temp = tempfile::tempdir().unwrap();
        let local = temp.path().join("report.txt");
        let mut job = TransferJob::new(TransferDir::Download, local.clone(), "/report.txt".into());
        let stage = job.prepare_download(false).unwrap();
        fs::write(&stage, b"new").unwrap();
        fs::write(&local, b"existing").unwrap();
        assert!(job.finish().is_err());
        assert!(!stage.exists());
        assert_eq!(fs::read(&local).unwrap(), b"existing");
        assert_eq!(job.prepare_download(true).unwrap(), local);
        for bad in ["/..", "/", "/c:stream", "/path\\name"] {
            assert!(download_target(bad, temp.path(), "overwrite").is_err());
        }
    }

    #[test]
    fn transfer_error_is_linked_to_request_and_only_latest_fifty_are_saved() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = RuShellApp::load(crate::app::AppArgs {
            data_dir: Some(temp.path().into()),
            demo: true,
            ..Default::default()
        })
        .unwrap();
        let tab = &mut app.tabs[0];
        for id in 1..=52 {
            tab.active_transfer = Some(TransferJob::new(
                TransferDir::Upload,
                "file.txt".into(),
                format!("/file{id}"),
            ));
            tab.transfer_req = Some(id);
            tab.sftp_result(id + 1, Err("stale".into()));
            assert_eq!(tab.transfer_req, Some(id));
            tab.sftp_result(id, Err("failed".into()));
        }
        assert!(app.flush_failures());
        let items = FailedTransfer::load(temp.path()).unwrap();
        assert_eq!(items.len(), 50);
        assert_eq!(items[0].remote, "/file52");
        assert_eq!(items.last().unwrap().remote, "/file3");
        assert!(items
            .iter()
            .all(|item| item.direction == "upload" && item.error == "failed" && item.at_ms > 0));
        app.clear_failures();
        assert!(FailedTransfer::load(temp.path()).unwrap().is_empty());
        assert!(app.failed_transfers.is_empty());
    }

    #[test]
    fn ask_on_both_sides_can_cancel_or_explicitly_dispatch() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = RuShellApp::load(crate::app::AppArgs {
            data_dir: Some(temp.path().into()),
            demo: true,
            ..Default::default()
        })
        .unwrap();
        let local = temp.path().join("same.txt");
        fs::write(&local, b"old").unwrap();
        let download = FileAction::DownloadRequest {
            remote: "/same.txt".into(),
            local_dir: temp.path().into(),
        };
        let t = &mut app.tabs[0];
        t.demo = false;
        t.file_action_with_policy(download.clone(), "ask");
        assert_eq!(app.dialog_name(), Some("确认覆盖同名文件"));
        app.cancel_dialog();
        assert!(app.pending_conflict().is_none() && app.tabs[0].transfer_req.is_none());
        assert_eq!(fs::read(&local).unwrap(), b"old");
        let t = &mut app.tabs[0];
        t.transfer_req = Some(7);
        t.pending_upload = Some("ask");
        t.active_transfer = Some(TransferJob::new(
            TransferDir::Upload,
            local,
            "/same.txt".into(),
        ));
        t.sftp_result(
            7,
            Ok(SftpResponse::List {
                path: "/".into(),
                entries: vec![fs_ssh::RemoteEntry {
                    name: "same.txt".into(),
                    path: "/same.txt".into(),
                    size: 3,
                    is_dir: false,
                    is_symlink: false,
                    mode: 0,
                    modified: None,
                }],
            }),
        );
        assert_eq!(
            app.pending_conflict().unwrap().direction,
            TransferDir::Upload
        );
        app.cancel_dialog();
        app.tabs[0].file_action_with_policy(download, "ask");
        let next = app.tabs[0].req_id;
        app.submit_form();
        assert!(app.pending_conflict().is_none());
        assert_eq!(app.tabs[0].req_id, next + 1);
        assert!(app.flush_failures()); // no SSH connection in this fixture
        assert_eq!(app.failed_transfers[0].direction, "download");
    }
}
