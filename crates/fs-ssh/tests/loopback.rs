mod support;

use fs_ssh::{
    connect, list_known_hosts, remove_known_host, BackendCommand as Cmd, BackendEvent as Event,
    ConnectionHandle, HostKeyPolicy, SftpResponse as Response, SshAuth, SshParams, PROBE_COMMAND,
    SHELL_BUFFER_LIMIT_BYTES,
};
use std::{
    fs,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use support::*;
use tokio::{
    io::AsyncReadExt,
    net::TcpListener,
    time::{sleep, timeout},
};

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
    let mut seen = [false; 3];
    let mut shell_output = Vec::new();
    while !seen.iter().all(|&done| done) || shell_output.len() < b"132x45hello".len() {
        let index = match next(&mut conn).await {
            Event::ShellData(data) => {
                shell_output.extend(data);
                assert!(b"132x45hello".starts_with(&shell_output));
                continue;
            }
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
                id as usize - 2
            }
            Event::SftpResult { req_id: 4, result } => {
                assert!(matches!(result.unwrap(), Response::Home(home) if home == "/home"));
                2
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

async fn full_shell() -> (ConnectionHandle, Arc<AtomicUsize>) {
    let (params, fp, written) = streaming_peer().await;
    let mut conn = connected(params, &fp).await;
    assert_eq!(conn.pending_shell_bytes(), 0);
    assert!(conn.send(open_shell()));
    assert!(matches!(next(&mut conn).await, Event::ShellOpened));
    // Observe only the byte counter. No events are polled during the stall.
    timeout(Duration::from_secs(12), async {
        loop {
            let pending = conn.pending_shell_bytes();
            assert!(pending <= SHELL_BUFFER_LIMIT_BYTES);
            if pending == SHELL_BUFFER_LIMIT_BYTES && written.load(Ordering::Relaxed) > pending {
                break;
            }
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("shell did not fill its buffer");
    (conn, written)
}

#[tokio::test]
async fn full_shell_backpressures_peer_but_not_exec_or_sftp_and_delivers_every_byte() {
    let (mut conn, written) = full_shell().await;
    assert!(conn.send(Cmd::Exec {
        req_id: 101,
        command: "still-alive".into()
    }));
    assert!(conn.send(Cmd::SftpHome { req_id: 102 }));
    sleep(Duration::from_millis(200)).await;
    let stalled = written.load(Ordering::Relaxed);
    assert!(stalled < STREAM_BYTES);
    sleep(Duration::from_millis(150)).await;
    assert_eq!(written.load(Ordering::Relaxed), stalled);
    assert_eq!(conn.pending_shell_bytes(), SHELL_BUFFER_LIMIT_BYTES);
    let mut exec = false;
    let mut sftp = false;
    for _ in 0..2 {
        match next(&mut conn).await {
            Event::ExecResult {
                req_id: 101,
                result: Ok(out),
            } => exec = out.stdout == "still-alive",
            Event::SftpResult {
                req_id: 102,
                result: Ok(Response::Home(home)),
            } => sftp = home == "/home",
            _ => panic!("control event delayed by a full shell"),
        }
    }
    assert!(exec && sftp);
    assert_eq!(conn.pending_shell_bytes(), SHELL_BUFFER_LIMIT_BYTES);
    let mut offset = 0;
    loop {
        match next(&mut conn).await {
            Event::ShellData(data) => {
                assert!(!data.is_empty() && data.len() <= 64 * 1024);
                let mut bytes = data.as_slice();
                while !bytes.is_empty() {
                    let n = if offset < STREAM_BYTES {
                        let n = bytes.len().min(BLOCK_BYTES - offset % BLOCK_BYTES);
                        let expected = (offset / BLOCK_BYTES) as u8;
                        assert!(
                            bytes[..n].iter().all(|&byte| byte == expected),
                            "corruption at block {offset}"
                        );
                        n
                    } else {
                        let start = offset - STREAM_BYTES;
                        assert_eq!(bytes, &STREAM_END[start..start + bytes.len()]);
                        bytes.len()
                    };
                    offset += n;
                    bytes = &bytes[n..];
                }
                assert!(conn.pending_shell_bytes() <= SHELL_BUFFER_LIMIT_BYTES);
            }
            Event::ShellClosed { reason } => {
                assert_eq!(reason.as_deref(), Some("Shell 退出码 0"));
                break;
            }
            _ => panic!("unexpected event while draining the shell"),
        }
    }
    assert_eq!(written.load(Ordering::Relaxed), STREAM_BYTES);
    assert_eq!(offset, STREAM_BYTES + STREAM_END.len());
    assert_eq!(conn.pending_shell_bytes(), 0);
    disconnect(conn).await;
}

#[tokio::test]
async fn disconnect_cancels_a_full_shell_without_polling() {
    let (mut conn, _) = full_shell().await;
    assert!(conn.send(Cmd::Disconnect));
    timeout(Duration::from_secs(3), async {
        while !conn.is_finished() {
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("blocked shell reader outlived disconnect");
    assert!(matches!(conn.try_recv(), Some(Event::Disconnected { .. })));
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
async fn shell_status_before_last_output_still_drains_before_close() {
    let (params, fingerprint) = start(None).await;
    let mut conn = connected(params, &fingerprint).await;
    assert!(conn.send(open_shell()));
    assert!(matches!(next(&mut conn).await, Event::ShellOpened));
    assert!(matches!(next(&mut conn).await, Event::ShellData(data) if data == b"ready"));
    assert!(conn.send(Cmd::Input(b"status-first".to_vec())));
    timeout(Duration::from_secs(3), async {
        while conn.pending_shell_bytes() != b"last output".len() {
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("missing final output after exit status");
    assert!(matches!(next(&mut conn).await, Event::ShellData(data) if data == b"last output"));
    assert!(
        matches!(next(&mut conn).await, Event::ShellClosed { reason: Some(reason) } if reason == "Shell 退出码 3")
    );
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

async fn prompted(params: &SshParams, expected: &str) -> ConnectionHandle {
    let mut conn = connect(params.clone());
    // An unsolicited answer must not pre-authorize the next prompt.
    assert!(conn.send(Cmd::HostKeyDecision {
        accept: true,
        remember: true
    }));
    assert!(matches!(next(&mut conn).await, Event::HostKeyUnknown {
        host, port, key_type, fingerprint,
    } if host == params.host && port == params.port && key_type == "ssh-ed25519" && fingerprint == expected));
    conn
}

async fn accept(mut conn: ConnectionHandle, remember: bool, expected: &str) -> ConnectionHandle {
    assert!(conn.send(Cmd::HostKeyDecision {
        accept: true,
        remember
    }));
    assert!(conn.send(Cmd::HostKeyDecision {
        accept: false,
        remember: false
    }));
    assert!(
        matches!(next(&mut conn).await, Event::Connected { fingerprint, .. } if fingerprint == expected)
    );
    conn
}

#[tokio::test]
async fn ask_remember_reconnect_and_remove() {
    let (mut params, fp) = start(None).await;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("nested/known_hosts");
    params.known_hosts_path = Some(path.clone());
    params.host_key_policy = HostKeyPolicy::Ask;
    let first = prompted(&params, &fp).await;
    let second = prompted(&params, &fp).await;
    assert!(!path.exists());
    disconnect(accept(first, true, &fp).await).await;
    disconnect(accept(second, true, &fp).await).await;
    disconnect(connected(params.clone(), &fp).await).await;
    let entries = list_known_hosts(&path).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].host, params.host);
    assert_eq!(entries[0].port, params.port);
    assert_eq!(entries[0].fingerprint, fp);
    assert!(remove_known_host(&path, &params.host, params.port, "ssh-ed25519", &fp).unwrap());
    disconnect(prompted(&params, &fp).await).await;
}

#[tokio::test]
async fn ask_once_does_not_pin_and_confirmation_has_its_own_timeout() {
    let (mut params, fp) = start(None).await;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("known_hosts");
    params.known_hosts_path = Some(path.clone());
    params.host_key_policy = HostKeyPolicy::Ask;
    params.connect_timeout = Duration::from_secs(1);
    let mut conn = prompted(&params, &fp).await;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(conn.try_recv().is_none());
    disconnect(accept(conn, false, &fp).await).await;
    disconnect(accept(prompted(&params, &fp).await, false, &fp).await).await;
    assert!(!path.exists());
    params.known_hosts_path = None;
    disconnect(accept(prompted(&params, &fp).await, true, &fp).await).await;
    params.host_key_policy = HostKeyPolicy::Strict;
    failure(connect(params), "严格主机密钥").await;
}

#[tokio::test]
async fn ask_reject_and_disconnect_do_not_pin() {
    let (mut params, fp) = start(None).await;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("known_hosts");
    params.known_hosts_path = Some(path.clone());
    params.host_key_policy = HostKeyPolicy::Ask;
    let conn = prompted(&params, &fp).await;
    assert!(conn.send(Cmd::HostKeyDecision {
        accept: false,
        remember: true
    }));
    failure(conn, "已拒绝主机密钥").await;
    let conn = prompted(&params, &fp).await;
    timeout(Duration::from_secs(2), disconnect(conn))
        .await
        .unwrap();
    assert!(!path.exists());
}

#[tokio::test]
async fn ask_rechecks_after_prompt_and_fails_closed_on_corruption() {
    let (mut params, fp) = start(None).await;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("known_hosts");
    params.known_hosts_path = Some(path.clone());
    params.host_key_policy = HostKeyPolicy::Ask;
    for remember in [false, true] {
        fs::write(&path, []).unwrap();
        let conn = prompted(&params, &fp).await;
        let changed = format!(
            "{}:{} {}\n",
            params.host,
            params.port,
            generate().public_key().to_openssh().unwrap()
        );
        fs::write(&path, &changed).unwrap();
        assert!(conn.send(Cmd::HostKeyDecision {
            accept: true,
            remember
        }));
        failure(conn, "主机密钥不匹配").await;
        failure(connect(params.clone()), "主机密钥不匹配").await;
        assert!(fs::read_to_string(&path).unwrap() == changed);
    }
    fs::write(&path, format!("{}:{} damaged", params.host, params.port)).unwrap();
    failure(connect(params), "主机密钥不匹配").await;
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
