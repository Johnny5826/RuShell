use super::{commands::PROMPT, Result};
use fs_ssh::{
    connect, BackendCommand as Cmd, BackendEvent as Event, ConnectionHandle, SftpResponse,
    SshParams, PROBE_COMMAND,
};
use tokio::time::{sleep, timeout, Duration};

pub async fn run() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let server = super::serve(0, Some(temp.path().join("fs-mock-sftp")), true);
    timeout(Duration::from_secs(15), server).await??;
    temp.close()?;
    println!("MOCK_SSH_SELFTEST_OK connected shell prompt resize ansi-ls probe sftp-home sftp-list disconnected");
    Ok(())
}

async fn next(conn: &mut ConnectionHandle) -> Result<Event> {
    loop {
        match conn.try_recv() {
            Some(Event::Error { message, .. }) => return Err(message.into()),
            Some(event) => return Ok(event),
            None if conn.is_finished() => return Err("event stream closed".into()),
            None => sleep(Duration::from_millis(2)).await,
        }
    }
}

fn send(conn: &ConnectionHandle, cmd: Cmd) -> Result<()> {
    if !conn.send(cmd) {
        return Err("connection stopped accepting commands".into());
    }
    Ok(())
}

async fn prompt(conn: &mut ConnectionHandle) -> Result<String> {
    let mut output = Vec::new();
    while !output.ends_with(PROMPT.as_bytes()) {
        let Event::ShellData(bytes) = next(conn).await? else {
            return Err("expected shell data".into());
        };
        output.extend(bytes);
    }
    Ok(String::from_utf8(output)?)
}

pub async fn check(port: u16, expected: &str) -> Result<()> {
    let mut conn = connect(SshParams::new("127.0.0.1", port, "demo", "demo"));
    if !matches!(next(&mut conn).await?, Event::HostKeyUnknown { fingerprint, .. } if fingerprint == expected)
    {
        return Err("unexpected mock host key".into());
    }
    send(
        &conn,
        Cmd::HostKeyDecision {
            accept: true,
            remember: false,
        },
    )?;
    if !matches!(next(&mut conn).await?, Event::Connected { .. }) {
        return Err("expected Connected".into());
    }
    send(
        &conn,
        Cmd::OpenShell {
            cols: 100,
            rows: 30,
            term: "xterm-256color".into(),
        },
    )?;
    if !matches!(next(&mut conn).await?, Event::ShellOpened) {
        return Err("expected ShellOpened".into());
    }
    prompt(&mut conn).await?;
    send(
        &conn,
        Cmd::Resize {
            cols: 120,
            rows: 40,
        },
    )?;
    send(&conn, Cmd::Input(b"ls\r".to_vec()))?;
    let listing = prompt(&mut conn).await?;
    if !listing.contains("\x1b[34mprojects/") || !listing.contains("\x1b[32mhello.sh") {
        return Err("missing colored ls output".into());
    }
    send(
        &conn,
        Cmd::Exec {
            req_id: 1,
            command: PROBE_COMMAND.into(),
        },
    )?;
    let Event::ExecResult { req_id: 1, result } = next(&mut conn).await? else {
        return Err("expected ExecResult".into());
    };
    let probe = result?;
    if probe.exit_status != Some(0)
        || !probe.stdout.starts_with("@@CPU\ncpu  ")
        || !probe.stdout.ends_with("\n@@END")
    {
        return Err("invalid probe output or exit status".into());
    }
    send(&conn, Cmd::SftpHome { req_id: 2 })?;
    let Event::SftpResult { req_id: 2, result } = next(&mut conn).await? else {
        return Err("expected SftpHome result".into());
    };
    let SftpResponse::Home(path) = result? else {
        return Err("expected home path".into());
    };
    send(&conn, Cmd::SftpList { req_id: 3, path })?;
    let Event::SftpResult { req_id: 3, result } = next(&mut conn).await? else {
        return Err("expected SftpList result".into());
    };
    let SftpResponse::List { path, entries } = result? else {
        return Err("expected directory entries".into());
    };
    if path != "/"
        || ![
            ("projects", true),
            ("readme.txt", false),
            ("notes.md", false),
        ]
        .iter()
        .all(|&(name, dir)| entries.iter().any(|e| e.name == name && e.is_dir == dir))
    {
        return Err("missing sample files at SFTP root".into());
    }
    send(&conn, Cmd::Input(b"exit\r".to_vec()))?;
    loop {
        match next(&mut conn).await? {
            Event::ShellData(_) => continue,
            Event::ShellClosed { .. } => break,
            _ => return Err("expected ShellClosed".into()),
        }
    }
    send(&conn, Cmd::Disconnect)?;
    if !matches!(next(&mut conn).await?, Event::Disconnected { .. }) {
        return Err("expected Disconnected".into());
    }
    Ok(())
}

#[tokio::test]
async fn client_round_trip() -> Result<()> {
    run().await
}
