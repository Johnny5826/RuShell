use crate::connection::{Status, TerminalTab};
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
fn download_path(remote: &str, dir: &Path) -> Result<PathBuf, String> {
    let name = remote.rsplit('/').next().unwrap_or_default();
    if name.is_empty() || name == "." || name == ".." || name.contains(['\\', ':', '\0']) {
        return Err("无效的远程文件名".into());
    }
    fs::create_dir_all(dir).map_err(|e| format!("无法创建下载目录 · {e}"))?;
    Ok(dir.join(unique_name(name, |candidate| {
        dir.join(candidate).symlink_metadata().is_ok()
    })))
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
    pub fn file_action(&mut self, action: FileAction) {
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
        if self.transfer_req.is_some()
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
                let local = match download_path(&remote, &local_dir) {
                    Ok(path) => path,
                    Err(e) => return self.file_error(&e),
                };
                let req_id = self.next_id();
                self.transfer(
                    req_id,
                    TransferDir::Download,
                    local
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into(),
                );
                Cmd::SftpDownload {
                    req_id,
                    remote,
                    local,
                }
            }
            FileAction::UploadRequest { local, remote_dir } => {
                if let Some(parent) = local.parent() {
                    if let Err(e) = fs::create_dir_all(parent) {
                        return self.file_error(&e.to_string());
                    }
                }
                if !local.is_file() {
                    return self.file_error("上传文件不存在");
                }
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
                self.pending_upload = Some(local);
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
                if let Some(local) = self.pending_upload.take() {
                    let source = local.file_name().unwrap_or_default().to_string_lossy();
                    let name = unique_name(&source, |s| entries.iter().any(|e| e.name == s));
                    let req_id = self.next_id();
                    let remote = join_remote(&path, &name);
                    self.transfer(req_id, TransferDir::Upload, name);
                    self.enqueue(Cmd::SftpUpload {
                        req_id,
                        local,
                        remote,
                    });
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
