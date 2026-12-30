use crate::{
    channels::{wait_success, REQUEST_TIMEOUT},
    connection::{Client, Events},
    BackendEvent as Event, RemoteEntry, SftpResponse as Response,
};
use russh_sftp::{
    client::{error::Error as SftpError, SftpSession},
    protocol::{OpenFlags, StatusCode},
};
use std::{
    io,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{
    fs::{self, File},
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    task,
    time::timeout,
};

pub(crate) enum Operation {
    Home,
    List(String),
    Mkdir(String),
    RemoveFile(String),
    RemoveDir(String),
    Rename(String, String),
    Download(String, PathBuf),
    Upload(PathBuf, String),
}

pub(crate) async fn run(client: Client, events: Events, req_id: u64, op: Operation) {
    let result = match timeout(REQUEST_TIMEOUT, open(&client)).await {
        Err(_) => Err("建立 SFTP 会话超时".into()),
        Ok(Err(e)) => Err(e),
        Ok(Ok(session)) => {
            let result = op.execute(&session, &events, req_id).await;
            let _ = session.close().await;
            result
        }
    };
    let _ = events.send(Event::SftpResult { req_id, result });
}

async fn open(client: &Client) -> Result<SftpSession, String> {
    let mut channel = client
        .channel_open_session()
        .await
        .map_err(|e| format!("打开 SFTP 通道失败: {e}"))?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|e| format!("请求 SFTP 子系统失败: {e}"))?;
    if let Err(e) = wait_success(&mut channel, "SFTP", None).await {
        let _ = channel.close().await;
        return Err(e);
    }
    SftpSession::new(channel.into_stream())
        .await
        .map_err(|e| format!("初始化 SFTP 失败: {e}"))
}

impl Operation {
    async fn execute(
        self,
        session: &SftpSession,
        events: &Events,
        req_id: u64,
    ) -> Result<Response, String> {
        match self {
            Self::Home => {
                let home = session
                    .canonicalize(".")
                    .await
                    .unwrap_or_else(|_| "/".into());
                return Ok(Response::Home(home));
            }
            Self::List(path) => {
                let path = normalize(&path);
                let mut entries = list(session, &path).await?;
                sort_entries(&mut entries);
                return Ok(Response::List { path, entries });
            }
            Self::Mkdir(path) => session
                .create_dir(path)
                .await
                .map_err(|e| format!("SFTP 创建目录失败: {e}"))?,
            Self::RemoveFile(path) => session
                .remove_file(path)
                .await
                .map_err(|e| format!("SFTP 删除文件失败: {e}"))?,
            Self::RemoveDir(path) => remove_tree(session, &path).await?,
            Self::Rename(from, to) => session
                .rename(from, to)
                .await
                .map_err(|e| format!("SFTP 重命名失败: {e}"))?,
            Self::Download(remote, local) => {
                let bytes = download(session, &remote, &local, events, req_id)
                    .await
                    .map_err(|e| format!("SFTP 下载失败: {e}"))?;
                return Ok(Response::Downloaded { local, bytes });
            }
            Self::Upload(local, remote) => {
                let bytes = upload(session, &local, &remote, events, req_id)
                    .await
                    .map_err(|e| format!("SFTP 上传失败: {e}"))?;
                return Ok(Response::Uploaded { remote, bytes });
            }
        }
        Ok(Response::Ok)
    }
}

// SFTP always uses POSIX separators, even on Windows. Keep ".." for the
// remote filesystem to resolve, since a preceding component may be a link.
fn normalize(path: &str) -> String {
    let parts = path
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>();
    if path.starts_with('/') {
        format!("/{}", parts.join("/"))
    } else if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

fn child_path(parent: &str, name: &str) -> Result<String, String> {
    if matches!(name, "" | "." | "..") || name.contains(['/', '\0']) {
        return Err("SFTP 目录返回无效文件名".into());
    }
    Ok(match parent {
        "/" => format!("/{name}"),
        "." => name.into(),
        _ => format!("{parent}/{name}"),
    })
}

async fn list(session: &SftpSession, path: &str) -> Result<Vec<RemoteEntry>, String> {
    let dir = session
        .read_dir(path)
        .await
        .map_err(|e| format!("SFTP 读取目录失败: {e}"))?;
    let mut entries = Vec::new();
    for file in dir {
        let name = file.file_name();
        if matches!(name.as_str(), "." | "..") {
            continue;
        }
        let meta = file.metadata();
        entries.push(RemoteEntry {
            path: child_path(path, &name)?,
            name,
            size: meta.size.unwrap_or_default(),
            is_dir: meta.is_dir(),
            is_symlink: meta.is_symlink(),
            mode: meta.permissions.unwrap_or_default(),
            modified: meta.mtime.map(u64::from),
        });
    }
    Ok(entries)
}

fn sort_entries(entries: &mut [RemoteEntry]) {
    entries
        .sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase(), entry.name.clone()));
}

async fn remove_tree(session: &SftpSession, path: &str) -> Result<(), String> {
    let root = normalize(path);
    if matches!(root.as_str(), "." | "/") || root.split('/').any(|part| part == "..") {
        return Err("SFTP 拒绝递归删除根目录、当前目录或含 .. 的路径".into());
    }
    // Post-order traversal avoids async recursion. Inspect directories with lstat
    // before opening them so a symlink is unlinked instead of traversed.
    let mut stack = vec![(root, false)];
    while let Some((path, visited)) = stack.pop() {
        if visited {
            session
                .remove_dir(path)
                .await
                .map_err(|e| format!("SFTP 删除目录失败: {e}"))?;
            continue;
        }
        let meta = session
            .symlink_metadata(path.as_str())
            .await
            .map_err(|e| format!("SFTP 读取目录属性失败: {e}"))?;
        if meta.is_symlink() {
            session
                .remove_file(path)
                .await
                .map_err(|e| format!("SFTP 删除符号链接失败: {e}"))?;
            continue;
        }
        if !meta.is_dir() {
            return Err("SFTP 递归删除目标不是目录".into());
        }
        let entries = list(session, &path).await?;
        stack.push((path, true));
        for entry in entries {
            if entry.is_dir && !entry.is_symlink {
                stack.push((entry.path, false));
            } else {
                session
                    .remove_file(entry.path)
                    .await
                    .map_err(|e| format!("SFTP 删除子文件失败: {e}"))?;
            }
        }
    }
    Ok(())
}

const CHUNK: usize = 32 * 1024;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temporary_remote_path(remote: &str, tag: &str) -> io::Result<String> {
    // Keep the separator, including the leading slash of a root-level file.
    let (dir, name) = remote.split_at(remote.rfind('/').map_or(0, |i| i + 1));
    if matches!(name, "" | "." | "..") || remote.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "远端目标路径必须指向文件",
        ));
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    // Do not append a suffix to a possibly maximum-length destination name.
    Ok(format!(
        "{dir}.fsupload-{tag}-{}-{stamp}-{}",
        process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

async fn commit_upload(session: &SftpSession, temporary: &str, remote: &str) -> io::Result<()> {
    // Ok(false) means the server did not advertise the atomic rename extension.
    if session.posix_rename(temporary, remote).await? {
        return Ok(());
    }
    let direct_error = match session.rename(temporary, remote).await {
        Ok(()) => return Ok(()),
        Err(SftpError::Status(status)) if status.status_code == StatusCode::Failure => {
            SftpError::Status(status)
        }
        Err(error) => return Err(error.into()),
    };

    // A v3 server can return generic failure for an existing target. Never move
    // a directory (or an unknown file type) aside to make room for an upload.
    let target = session.symlink_metadata(remote).await.map_err(|e| {
        io::Error::other(format!(
            "重命名失败: {direct_error}; 无法确认原目标类型: {e}"
        ))
    })?;
    if !target.is_regular() && !target.is_symlink() {
        return Err(io::Error::other("拒绝替换目录或未知类型的远端目标"));
    }
    let backup = temporary_remote_path(remote, "backup")?;
    session
        .rename(remote, &backup)
        .await
        .map_err(|e| io::Error::other(format!("无法暂存原目标: {e}")))?;
    if let Err(replace_error) = session.rename(temporary, remote).await {
        return match session.rename(&backup, remote).await {
            Ok(()) => Err(io::Error::other(format!(
                "SFTP 替换目标失败，原目标已恢复: {replace_error}"
            ))),
            Err(restore_error) => Err(io::Error::other(format!(
                "SFTP 替换目标失败: {replace_error}; 无法从备份 {backup} 恢复原目标: {restore_error}"
            ))),
        };
    }
    session
        .remove_file(&backup)
        .await
        .map_err(|e| io::Error::other(format!("上传已完成，但清理旧目标备份 {backup} 失败: {e}")))
}

struct Progress<'a> {
    events: &'a Events,
    req_id: u64,
    total: u64,
    last: u64,
}

impl<'a> Progress<'a> {
    fn new(events: &'a Events, req_id: u64, total: u64) -> Self {
        let mut progress = Self {
            events,
            req_id,
            total,
            last: 0,
        };
        progress.emit(0);
        progress
    }

    fn emit(&mut self, done: u64) {
        self.last = done;
        let _ = self.events.send(Event::TransferProgress {
            req_id: self.req_id,
            done,
            total: self.total,
        });
    }

    fn update(&mut self, done: u64) {
        let delta = done - self.last;
        if done != self.total
            && (delta >= 64 * 1024 || (self.total != 0 && delta >= self.total.div_ceil(100)))
        {
            self.emit(done);
        }
    }
}

async fn copy_chunks(
    source: &mut (impl AsyncRead + Unpin),
    destination: &mut (impl AsyncWrite + Unpin),
    progress: &mut Progress<'_>,
) -> io::Result<u64> {
    let mut buffer = vec![0; CHUNK];
    let mut bytes = 0;
    loop {
        let n = source.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        destination.write_all(&buffer[..n]).await?;
        bytes += n as u64;
        progress.update(bytes);
    }
    if bytes < progress.total {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "文件传输提前结束",
        ));
    }
    destination.flush().await?;
    Ok(bytes)
}

async fn download(
    session: &SftpSession,
    remote: &str,
    local: &Path,
    events: &Events,
    req_id: u64,
) -> io::Result<u64> {
    let mut source = session.open(remote).await?;
    let total = match source.metadata().await {
        Ok(meta) => meta.size,
        Err(_) => session
            .metadata(remote)
            .await
            .ok()
            .and_then(|meta| meta.size),
    }
    .unwrap_or_default();
    let dir = local
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_owned();
    fs::create_dir_all(&dir).await?;
    // Keep the original destination intact on failure or cancellation.
    let tmp = task::spawn_blocking(move || tempfile::NamedTempFile::new_in(dir)).await??;
    let (file, path) = tmp.into_parts();
    let mut destination = File::from_std(file);
    let mut progress = Progress::new(events, req_id, total);
    let bytes = copy_chunks(&mut source, &mut destination, &mut progress).await?;
    source.close().await?;
    drop(destination);
    let local = local.to_owned();
    task::spawn_blocking(move || path.persist(local).map_err(|e| e.error)).await??;
    progress.emit(bytes);
    Ok(bytes)
}

async fn upload(
    session: &SftpSession,
    local: &Path,
    remote: &str,
    events: &Events,
    req_id: u64,
) -> io::Result<u64> {
    let mut source = File::open(local).await?;
    let total = source.metadata().await?.len();
    let temporary = temporary_remote_path(remote, "part")?;
    // Only clean up a temporary file that this upload successfully created.
    let mut destination = session
        .open_with_flags(
            &temporary,
            OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
        )
        .await?;
    let result = async {
        let mut progress = Progress::new(events, req_id, total);
        let copied = copy_chunks(&mut source, &mut destination, &mut progress).await;
        // Some servers cannot unlink a still-open file, even after a failed write.
        let closed = destination.close().await;
        let bytes = copied?;
        closed?;
        commit_upload(session, &temporary, remote).await?;
        progress.emit(bytes);
        Ok(bytes)
    }
    .await;
    if result.is_err() {
        // Best effort on reported errors. Cancellation can drop this future.
        let _ = session.remove_file(&temporary).await;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    #[test]
    fn paths_use_posix_separators_and_keep_link_semantics() {
        assert_eq!(normalize(""), ".");
        assert_eq!(normalize("//./"), "/");
        assert_eq!(normalize("//a/./b///"), "/a/b");
        assert_eq!(normalize("./a/link/../b/"), "a/link/../b");
        assert_eq!(child_path("/", "x").unwrap(), "/x");
        assert_eq!(child_path(".", "x").unwrap(), "x");
        assert_eq!(child_path("/a", "项目 1").unwrap(), "/a/项目 1");
        for name in ["", ".", "..", "a/b", "../x", "a\0b"] {
            assert!(child_path("/a", name).is_err());
        }
        for (target, prefix) in [("/file", "/"), ("file", ""), ("/项目/file", "/项目/")] {
            for tag in ["part", "backup"] {
                let path = temporary_remote_path(target, tag).unwrap();
                assert_eq!(path.rfind('/').map_or("", |i| &path[..=i]), prefix);
                assert!(path.contains(&format!(".fsupload-{tag}-")));
                assert_ne!(path, temporary_remote_path(target, tag).unwrap());
            }
        }
        for target in ["", "/", "/dir/", ".", "/dir/..", "/invalid\0name"] {
            assert!(temporary_remote_path(target, "part").is_err());
        }
    }

    #[test]
    fn directories_first_then_case_insensitive() {
        let mut entries = [
            ("Z", false),
            ("b", true),
            ("A", true),
            ("a", false),
            ("B", true),
        ]
        .map(|(name, is_dir)| RemoteEntry {
            name: name.into(),
            path: name.into(),
            size: 0,
            is_dir,
            is_symlink: false,
            mode: 0,
            modified: None,
        });
        sort_entries(&mut entries);
        assert_eq!(entries.map(|e| e.name), ["A", "B", "b", "a", "Z"]);
    }

    #[test]
    fn progress_fires_at_one_percent_or_64_kib() {
        for (total, threshold) in [
            (100_001, 1_001),
            (10_000_000, 65_536),
            (u64::MAX, 65_536),
            (0, 65_536),
        ] {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let mut p = Progress::new(&tx, 41, total);
            p.update(threshold - 1);
            assert!(matches!(
                rx.try_recv(),
                Ok(Event::TransferProgress {
                    req_id: 41,
                    done: 0,
                    ..
                })
            ));
            assert!(rx.try_recv().is_err());
            p.update(threshold);
            assert!(
                matches!(rx.try_recv(), Ok(Event::TransferProgress { done, .. }) if done == threshold)
            );
        }
    }
}
