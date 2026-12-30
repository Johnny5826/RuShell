mod support;

use fs_ssh::{
    connect, BackendCommand as Cmd, BackendEvent as Event, ConnectionHandle, HostKeyPolicy,
    SftpResponse as Response, SshAuth, SshParams, PROBE_COMMAND,
};
use std::{fs, time::Duration};
use support::*;
use tokio::{io::AsyncReadExt, net::TcpListener, time::timeout};

fn open_shell() -> Cmd {
    Cmd::OpenShell {
        cols: 120,
        rows: 30,
        term: "xterm-256color".into(),
    }
}

#[tokio::test]
async fn shell_exec_and_sftp_share_one_connection() {
    let (params, fingerprint) = start(None).await;
    let mut conn = connected(params, &fingerprint).await;
    assert!(conn.send(Cmd::Input(vec![1])));
    assert!(conn.send(Cmd::Resize { cols: 1, rows: 1 }));
    assert!(conn.send(open_shell()));
    assert!(matches!(next(&mut conn).await, Event::ShellOpened));
    assert!(matches!(next(&mut conn).await, Event::ShellData(data) if data == b"ready"));

    // Leave one channel outstanding while unrelated work completes.
    for (req_id, command) in [(1, "wait"), (2, PROBE_COMMAND), (3, "echo 终端")] {
        assert!(conn.send(Cmd::Exec {
            req_id,
            command: command.into()
        }));
    }
    assert!(conn.send(Cmd::Resize {
        cols: 132,
        rows: 45
    }));
    assert!(conn.send(Cmd::Input(b"hello".to_vec())));
    assert!(conn.send(Cmd::SftpHome { req_id: 4 }));
    let mut seen = [false; 5];
    for _ in 0..seen.len() {
        let index = match next(&mut conn).await {
            Event::ShellData(data) if data == b"132x45" => 0,
            Event::ShellData(data) if data == b"hello" => 1,
            Event::ExecResult {
                req_id: id @ (2 | 3),
                result,
            } => {
                let out = result.unwrap();
                assert_eq!(
                    out.stdout,
                    if id == 2 {
                        PROBE_COMMAND
                    } else {
                        "echo 终端"
                    }
                );
                assert_eq!(out.stderr, "diagnostic");
                assert_eq!(out.exit_status, Some(7));
                id as usize
            }
            Event::SftpResult { req_id: 4, result } => {
                assert!(matches!(result.unwrap(), Response::Home(home) if home == "/home"));
                4
            }
            _ => panic!("unexpected channel event"),
        };
        assert!(!seen[index]);
        seen[index] = true;
    }
    assert!(conn.send(Cmd::Input(b"exit".to_vec())));
    assert!(matches!(next(&mut conn).await, Event::ShellClosed { .. }));
    assert!(conn.send(open_shell()));
    assert!(matches!(next(&mut conn).await, Event::ShellOpened));
    assert!(matches!(next(&mut conn).await, Event::ShellData(data) if data == b"ready"));
    disconnect(conn).await;
}

#[tokio::test]
async fn rejected_requests_are_nonfatal() {
    let (params, fingerprint) = start(None).await;
    let mut conn = connected(params, &fingerprint).await;
    assert!(conn.send(Cmd::OpenShell {
        cols: 40,
        rows: 20,
        term: "deny".into()
    }));
    assert!(matches!(
        next(&mut conn).await,
        Event::Error { fatal: false, .. }
    ));
    assert!(matches!(
        next(&mut conn).await,
        Event::ShellClosed { reason: Some(_) }
    ));
    assert!(conn.send(Cmd::Exec {
        req_id: 7,
        command: "deny".into()
    }));
    assert!(matches!(
        next(&mut conn).await,
        Event::ExecResult {
            req_id: 7,
            result: Err(_)
        }
    ));
    disconnect(conn).await;
}

#[tokio::test]
async fn duplicate_shell_open_reports_nonfatal_error() {
    let (params, fingerprint) = start(None).await;
    let mut conn = connected(params, &fingerprint).await;
    assert!(conn.send(open_shell()));
    assert!(conn.send(open_shell()));
    let mut opened = false;
    let mut rejected = false;
    let mut ready = false;
    for _ in 0..3 {
        match next(&mut conn).await {
            Event::ShellOpened => opened = true,
            Event::ShellData(data) if data == b"ready" => ready = true,
            Event::Error {
                message,
                fatal: false,
            } => {
                assert_eq!(message, "Shell 已经打开或正在打开");
                rejected = true;
            }
            event => panic!("unexpected event: {event:?}"),
        }
    }
    assert!(opened && rejected && ready);
    assert!(conn.send(Cmd::Input(b"exit".to_vec())));
    assert!(matches!(next(&mut conn).await, Event::ShellClosed { .. }));
    disconnect(conn).await;
}

#[tokio::test]
async fn shell_waits_for_exit_status_after_eof() {
    let (params, fingerprint) = start(None).await;
    let mut conn = connected(params, &fingerprint).await;
    assert!(conn.send(open_shell()));
    assert!(matches!(next(&mut conn).await, Event::ShellOpened));
    assert!(matches!(next(&mut conn).await, Event::ShellData(data) if data == b"ready"));
    assert!(conn.send(Cmd::Input(b"eof-first".to_vec())));
    assert!(matches!(
        next(&mut conn).await,
        Event::ShellClosed {
            reason: Some(reason)
        } if reason == "Shell 退出码 9"
    ));
    disconnect(conn).await;
}

#[tokio::test]
async fn shell_eof_without_status_allows_immediate_reopen() {
    let (params, fingerprint) = start(None).await;
    let mut conn = connected(params, &fingerprint).await;
    assert!(conn.send(open_shell()));
    assert!(matches!(next(&mut conn).await, Event::ShellOpened));
    assert!(matches!(next(&mut conn).await, Event::ShellData(data) if data == b"ready"));
    assert!(conn.send(Cmd::Input(b"eof-only".to_vec())));
    assert!(matches!(
        timeout(Duration::from_secs(2), next(&mut conn))
            .await
            .unwrap(),
        Event::ShellClosed { reason: None }
    ));
    assert!(conn.send(open_shell()));
    assert!(matches!(next(&mut conn).await, Event::ShellOpened));
    assert!(matches!(next(&mut conn).await, Event::ShellData(data) if data == b"ready"));
    disconnect(conn).await;
}

#[tokio::test]
async fn exec_limit_counts_stdout_and_stderr_together() {
    let (params, fingerprint) = start(None).await;
    let mut conn = connected(params, &fingerprint).await;
    assert!(conn.send(Cmd::Exec {
        req_id: 1,
        command: "at-limit".into()
    }));
    assert!(matches!(
        next(&mut conn).await,
        Event::ExecResult { req_id: 1, result: Ok(output) }
            if output.stdout.len() == 8 * 1024 * 1024 && output.stderr.is_empty() && output.exit_status == Some(0)
    ));
    assert!(conn.send(Cmd::Exec {
        req_id: 2,
        command: "mixed-over-limit".into()
    }));
    assert!(matches!(
        next(&mut conn).await,
        Event::ExecResult { req_id: 2, result: Err(message) }
            if message == "命令输出超过 8 MiB 上限，已终止"
    ));
    disconnect(conn).await;
}

#[tokio::test]
async fn exec_output_is_bounded_and_connection_survives() {
    let (params, fingerprint) = start(None).await;
    let mut conn = connected(params, &fingerprint).await;
    assert!(conn.send(Cmd::Exec {
        req_id: 1,
        command: "large-output".into(),
    }));
    let event = next(&mut conn).await;
    assert!(matches!(
        event,
        Event::ExecResult {
            req_id: 1,
            result: Err(message)
        } if message == "命令输出超过 8 MiB 上限，已终止"
    ));
    assert!(conn.send(Cmd::Exec {
        req_id: 2,
        command: "after-limit".into(),
    }));
    assert!(matches!(
        next(&mut conn).await,
        Event::ExecResult {
            req_id: 2,
            result: Ok(output)
        } if output.stdout == "after-limit" && output.exit_status == Some(7)
    ));
    disconnect(conn).await;
}

#[tokio::test]
async fn authentication_failure_ends_once() {
    let (mut params, _) = start(None).await;
    params.auth = SshAuth::Password("bad".into());
    failure(connect(params), "认证失败").await;
}

#[tokio::test]
async fn host_policy_persists_and_rejects_changes() {
    let (mut params, fingerprint) = start(None).await;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("state/known_hosts");
    params.known_hosts_path = Some(path.clone());
    params.host_key_policy = HostKeyPolicy::Strict;
    failure(connect(params.clone()), "未知主机密钥").await;
    assert!(!path.exists());
    params.host_key_policy = HostKeyPolicy::AcceptNew;
    disconnect(connected(params.clone(), &fingerprint).await).await;
    params.host_key_policy = HostKeyPolicy::Strict;
    disconnect(connected(params.clone(), &fingerprint).await).await;
    assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 1);
    let other = generate();
    let changed = format!(
        "{}:{} {}\n",
        params.host,
        params.port,
        other.public_key().to_openssh().unwrap()
    );
    fs::write(&path, &changed).unwrap();
    params.host_key_policy = HostKeyPolicy::AcceptNew;
    failure(connect(params), "主机密钥不匹配").await;
    assert!(fs::read_to_string(path).unwrap() == changed);
}

#[tokio::test]
async fn encrypted_key_authentication() {
    use russh::keys::ssh_key::LineEnding;

    let key = generate();
    let (mut params, fingerprint) = start(Some(key.public_key().clone())).await;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("test-key");
    key.encrypt(&mut rand::rng(), "pw")
        .unwrap()
        .write_openssh_file(&path, LineEnding::LF)
        .unwrap();
    params.auth = SshAuth::PrivateKey {
        path,
        passphrase: Some("pw".into()),
    };
    disconnect(connected(params, &fingerprint).await).await;
}

#[tokio::test]
async fn timeout_disconnect_and_drop_interrupt_login() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let mut params = SshParams::new(
        "127.0.0.1",
        listener.local_addr().unwrap().port(),
        "test",
        "pw",
    );
    for action in ["cancel", "drop", "timeout"] {
        if action == "timeout" {
            params.connect_timeout = Duration::from_millis(350);
        }
        let conn = connect(params.clone());
        let (mut socket, _) = timeout(Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut byte = [0];
        timeout(Duration::from_secs(3), socket.read_exact(&mut byte))
            .await
            .unwrap()
            .unwrap();
        match action {
            "cancel" => {
                assert!(conn.send(Cmd::Disconnect));
                ended(conn).await;
            }
            "drop" => drop(conn),
            _ => failure(conn, "超时").await,
        }
        let mut rest = Vec::new();
        timeout(Duration::from_secs(3), socket.read_to_end(&mut rest))
            .await
            .expect("socket left open")
            .unwrap();
    }
}

#[tokio::test]
async fn server_disconnect_is_terminal() {
    let (params, fingerprint) = start(None).await;
    let mut conn = connected(params, &fingerprint).await;
    assert!(conn.send(Cmd::Exec {
        req_id: 1,
        command: "disconnect".into()
    }));
    let mut event = next(&mut conn).await;
    if matches!(event, Event::ExecResult { req_id: 1, .. }) {
        event = next(&mut conn).await;
    }
    assert!(matches!(event, Event::Disconnected { .. }));
    assert!(conn.try_recv().is_none());
}

async fn request(
    conn: &mut ConnectionHandle,
    id: u64,
    cmd: Cmd,
) -> (Result<Response, String>, Vec<(u64, u64)>) {
    assert!(conn.send(cmd));
    let mut progress = Vec::new();
    loop {
        match next(conn).await {
            Event::TransferProgress {
                req_id,
                done,
                total,
            } if req_id == id => progress.push((done, total)),
            Event::SftpResult { req_id, result } if req_id == id => return (result, progress),
            _ => panic!("unexpected SFTP event"),
        }
    }
}

async fn ok(conn: &mut ConnectionHandle, id: u64, cmd: Cmd) {
    assert!(matches!(
        request(conn, id, cmd).await.0.unwrap(),
        Response::Ok
    ));
}

#[tokio::test]
async fn sftp_metadata_mutations_recursive_delete_and_home_fallback() {
    let (params, fingerprint) = start(None).await;
    let mut c = connected(params, &fingerprint).await;
    let (response, _) = request(
        &mut c,
        1,
        Cmd::SftpList {
            req_id: 1,
            path: "//home/.".into(),
        },
    )
    .await;
    let Response::List { path, entries } = response.unwrap() else {
        panic!()
    };
    assert_eq!(path, "/home");
    assert_eq!(
        entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        ["B", "a", "Z"]
    );
    assert!(entries[0].is_dir);
    assert_eq!(entries[2].path, "/home/Z");
    assert_eq!(
        (entries[2].size, entries[2].mode, entries[2].modified),
        (3, 0o100644, Some(5678))
    );
    let (response, _) = request(
        &mut c,
        2,
        Cmd::SftpList {
            req_id: 2,
            path: "/home/B".into(),
        },
    )
    .await;
    let Response::List { entries, .. } = response.unwrap() else {
        panic!()
    };
    assert!(entries[0].is_symlink && !entries[0].is_dir);
    ok(
        &mut c,
        3,
        Cmd::SftpMkdir {
            req_id: 3,
            path: "/home/B/nested".into(),
        },
    )
    .await;
    ok(
        &mut c,
        4,
        Cmd::SftpRename {
            req_id: 4,
            from: "/home/Z".into(),
            to: "/home/B/nested/file".into(),
        },
    )
    .await;
    ok(
        &mut c,
        5,
        Cmd::SftpRemoveFile {
            req_id: 5,
            path: "/home/a".into(),
        },
    )
    .await;
    ok(
        &mut c,
        6,
        Cmd::SftpRemoveDir {
            req_id: 6,
            path: "/home".into(),
        },
    )
    .await;
    assert!(request(
        &mut c,
        7,
        Cmd::SftpList {
            req_id: 7,
            path: "/home".into()
        }
    )
    .await
    .0
    .is_err());
    let home = request(&mut c, 8, Cmd::SftpHome { req_id: 8 })
        .await
        .0
        .unwrap();
    assert!(matches!(home, Response::Home(path) if path == "/"));
    disconnect(c).await;
}

fn check_progress(progress: &[(u64, u64)], size: u64) {
    assert_eq!(progress.first(), Some(&(0, size)));
    assert_eq!(progress.last(), Some(&(size, size)));
    assert!(progress.len() >= 4);
    assert!(progress.iter().all(|p| p.1 == size));
    assert!(progress
        .windows(2)
        .all(|pair| pair[1].0 > pair[0].0 && pair[1].0 - pair[0].0 <= 65536));
}

#[tokio::test]
async fn sftp_transfers_and_failed_download_preserves_destination() {
    let (params, fingerprint) = start(None).await;
    let mut c = connected(params, &fingerprint).await;
    let temp = tempfile::tempdir().unwrap();
    let data: Vec<u8> = (0..=255).cycle().take(150_123).collect();
    let size = data.len() as u64;
    let src = temp.path().join("src");
    let dst = temp.path().join("new/nested/dst");
    fs::write(&src, &data).unwrap();
    let (result, progress) = request(
        &mut c,
        1,
        Cmd::SftpUpload {
            req_id: 1,
            local: src,
            remote: "/home/Z".into(),
        },
    )
    .await;
    assert!(
        matches!(result.unwrap(), Response::Uploaded { remote, bytes } if remote == "/home/Z" && bytes == size)
    );
    check_progress(&progress, size);
    let (result, progress) = request(
        &mut c,
        2,
        Cmd::SftpDownload {
            req_id: 2,
            remote: "/home/Z".into(),
            local: dst.clone(),
        },
    )
    .await;
    assert!(
        matches!(result.unwrap(), Response::Downloaded { local, bytes } if local == dst && bytes == size)
    );
    check_progress(&progress, size);
    assert!(fs::read(&dst).unwrap() == data);

    let (result, _) = request(
        &mut c,
        3,
        Cmd::SftpDownload {
            req_id: 3,
            remote: "/short".into(),
            local: dst.clone(),
        },
    )
    .await;
    assert!(result.is_err());
    assert!(fs::read(&dst).unwrap() == data);
    assert_eq!(fs::read_dir(dst.parent().unwrap()).unwrap().count(), 1);

    let (result, progress) = request(
        &mut c,
        4,
        Cmd::SftpDownload {
            req_id: 4,
            remote: "/home/a".into(),
            local: dst.clone(),
        },
    )
    .await;
    assert!(matches!(
        result.unwrap(),
        Response::Downloaded { bytes: 0, .. }
    ));
    assert_eq!(progress, [(0, 0), (0, 0)]);
    assert!(fs::read(dst).unwrap().is_empty());
    disconnect(c).await;
}

#[tokio::test]
async fn failed_upload_preserves_target_and_cleans_temporary() {
    for mode in [
        UploadMode::FailWrite,
        UploadMode::FailClose,
        UploadMode::FailReplace,
    ] {
        check_upload_replacement(mode).await;
    }
}

#[tokio::test]
async fn upload_replaces_existing_file_with_and_without_server_overwrite() {
    for mode in [
        UploadMode::Overwrite,
        UploadMode::NoOverwrite,
        UploadMode::PosixRename,
    ] {
        check_upload_replacement(mode).await;
    }
}

async fn check_upload_replacement(mode: UploadMode) {
    let (params, fingerprint) = start_with_upload_mode(None, mode).await;
    let mut c = connected(params, &fingerprint).await;
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("src");
    fs::write(&src, b"replacement").unwrap();
    let (result, _) = request(
        &mut c,
        1,
        Cmd::SftpUpload {
            req_id: 1,
            local: src,
            remote: "/home/Z".into(),
        },
    )
    .await;
    let expected: &[u8] = match mode {
        UploadMode::Overwrite | UploadMode::NoOverwrite | UploadMode::PosixRename => {
            assert!(matches!(
                result.unwrap(),
                Response::Uploaded { bytes: 11, .. }
            ));
            b"replacement"
        }
        UploadMode::FailReplace => {
            assert!(result.unwrap_err().contains("原目标已恢复"));
            &[1, 2, 3]
        }
        UploadMode::FailWrite | UploadMode::FailClose => {
            assert!(result.is_err());
            &[1, 2, 3]
        }
    };

    let local = temp.path().join("actual");
    let (result, _) = request(
        &mut c,
        2,
        Cmd::SftpDownload {
            req_id: 2,
            remote: "/home/Z".into(),
            local: local.clone(),
        },
    )
    .await;
    assert!(result.is_ok());
    assert_eq!(fs::read(local).unwrap(), expected);

    let (result, _) = request(
        &mut c,
        3,
        Cmd::SftpList {
            req_id: 3,
            path: "/home".into(),
        },
    )
    .await;
    let Response::List { entries, .. } = result.unwrap() else {
        panic!()
    };
    assert!(entries.iter().all(|entry| !entry.name.contains("fsupload")));
    disconnect(c).await;
}

#[tokio::test]
async fn upload_never_moves_an_existing_directory_aside() {
    let (params, fingerprint) = start(None).await;
    let mut c = connected(params, &fingerprint).await;
    let temp = tempfile::tempdir().unwrap();
    let local = temp.path().join("src");
    fs::write(&local, b"data").unwrap();
    let (result, _) = request(
        &mut c,
        1,
        Cmd::SftpUpload {
            req_id: 1,
            local,
            remote: "/home/B".into(),
        },
    )
    .await;
    assert!(result.is_err());
    let (result, _) = request(
        &mut c,
        2,
        Cmd::SftpList {
            req_id: 2,
            path: "/home".into(),
        },
    )
    .await;
    let Response::List { entries, .. } = result.unwrap() else {
        panic!()
    };
    assert!(entries
        .iter()
        .any(|entry| entry.name == "B" && entry.is_dir));
    assert!(entries.iter().all(|entry| !entry.name.contains("fsupload")));
    disconnect(c).await;
}
