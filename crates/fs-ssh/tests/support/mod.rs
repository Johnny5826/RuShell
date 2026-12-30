mod sftp;

use fs_ssh::{
    BackendCommand as Cmd, BackendEvent as Event, ConnectionHandle, HostKeyPolicy, SshParams,
};
use russh::{
    keys::{Algorithm, HashAlg, PrivateKey, PublicKey},
    server::{self, Auth, Session},
    Channel, ChannelId, Disconnect, Pty,
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    net::TcpListener,
    time::{sleep, timeout},
};

pub fn generate() -> PrivateKey {
    PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()
}

pub async fn start(user_key: Option<PublicKey>) -> (SshParams, String) {
    start_with_upload_mode(user_key, UploadMode::default()).await
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum UploadMode {
    #[default]
    NoOverwrite,
    Overwrite,
    PosixRename,
    FailWrite,
    FailClose,
    FailReplace,
}

pub async fn start_with_upload_mode(
    user_key: Option<PublicKey>,
    upload_mode: UploadMode,
) -> (SshParams, String) {
    start_peer(user_key, upload_mode, None).await
}

pub const BLOCK_BYTES: usize = 32 * 1024;
pub const STREAM_BYTES: usize = 12 * 1024 * 1024;
pub const STREAM_END: &[u8] = b"\0last shell bytes\r\n";

pub async fn streaming_peer() -> (SshParams, String, Arc<AtomicUsize>) {
    let written = Arc::new(AtomicUsize::new(0));
    let (params, fp) = start_peer(None, UploadMode::default(), Some(written.clone())).await;
    (params, fp, written)
}

async fn start_peer(
    user_key: Option<PublicKey>,
    upload_mode: UploadMode,
    written: Option<Arc<AtomicUsize>>,
) -> (SshParams, String) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let mut params = SshParams::new(
        "127.0.0.1",
        listener.local_addr().unwrap().port(),
        "test",
        "pw",
    );
    params.host_key_policy = HostKeyPolicy::AcceptNew;
    let key = generate();
    let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
    let mut config = server::Config::default();
    config.keys.push(key);
    config.auth_rejection_time = Duration::ZERO;
    config.auth_rejection_time_initial = Some(Duration::ZERO);
    config.nodelay = true;
    config.window_size = 32 * 1024 * 1024;
    let config = Arc::new(config);
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let config = config.clone();
            let handler = Peer {
                user_key: user_key.clone(),
                upload_mode,
                written: written.clone(),
                ..Peer::default()
            };
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(config, socket, handler).await {
                    let _ = session.await;
                }
            });
        }
    });
    (params, fingerprint)
}

pub async fn next(conn: &mut ConnectionHandle) -> Event {
    timeout(Duration::from_secs(12), async {
        loop {
            if let Some(event) = conn.try_recv() {
                return event;
            }
            if conn.is_finished() {
                return conn.try_recv().expect("event stream ended prematurely");
            }
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("event timeout")
}

pub async fn connected(params: SshParams, expected: &str) -> ConnectionHandle {
    let mut conn = fs_ssh::connect(params);
    match next(&mut conn).await {
        Event::Connected {
            server_ident,
            fingerprint,
        } => {
            assert!(server_ident.starts_with("SSH-2.0-"));
            assert!(fingerprint == expected && fingerprint.starts_with("SHA256:"));
        }
        Event::Error { message, .. } => panic!("connect failed: {message}"),
        _ => panic!("expected Connected"),
    }
    conn
}

pub async fn ended(mut conn: ConnectionHandle) {
    assert!(matches!(next(&mut conn).await, Event::Disconnected { .. }));
    timeout(Duration::from_secs(2), async {
        while !conn.is_finished() {
            sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    assert!(conn.try_recv().is_none());
    assert!(!conn.send(Cmd::Input(vec![0])));
}

pub async fn disconnect(conn: ConnectionHandle) {
    assert!(conn.send(Cmd::Disconnect));
    ended(conn).await;
}

pub async fn failure(mut conn: ConnectionHandle, expected: &str) {
    match next(&mut conn).await {
        Event::Error {
            message,
            fatal: true,
        } => assert!(message.contains(expected), "{message}"),
        _ => panic!("expected fatal error"),
    }
    ended(conn).await;
}

#[derive(Default)]
struct Peer {
    user_key: Option<PublicKey>,
    upload_mode: UploadMode,
    channels: HashMap<ChannelId, Channel<server::Msg>>,
    shell: Option<ChannelId>,
    written: Option<Arc<AtomicUsize>>,
    files: sftp::Store,
}

impl server::Handler for Peer {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == "test" && password == "pw" {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn auth_publickey(
        &mut self,
        _: &str,
        key: server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(
            if self
                .user_key
                .as_ref()
                .is_some_and(|k| k.key_data() == key.public_key.key_data())
            {
                Auth::Accept
            } else {
                Auth::reject()
            },
        )
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn channel_close(&mut self, id: ChannelId, _: &mut Session) -> Result<(), Self::Error> {
        self.channels.remove(&id);
        Ok(())
    }

    async fn pty_request(
        &mut self,
        id: ChannelId,
        term: &str,
        cols: u32,
        rows: u32,
        x: u32,
        y: u32,
        modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if term == "xterm-256color" && (cols, rows, x, y) == (120, 30, 0, 0) && modes.is_empty() {
            session.channel_success(id)
        } else {
            session.channel_failure(id)
        }
    }

    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.shell = Some(id);
        session.channel_success(id)?;
        if let Some(written) = self.written.take() {
            let channel = self.channels.remove(&id).unwrap();
            tokio::spawn(async move {
                // Channel::data_bytes waits for actual SSH window credit.
                // A session handle alone could queue the whole stream locally.
                for i in 0..STREAM_BYTES / BLOCK_BYTES {
                    let chunk = vec![i as u8; BLOCK_BYTES];
                    let sent = if i % 2 == 0 {
                        channel.data_bytes(chunk).await
                    } else {
                        channel.extended_data_bytes(1, chunk).await
                    };
                    if sent.is_err() {
                        return;
                    }
                    written.fetch_add(BLOCK_BYTES, Ordering::Relaxed);
                }
                let _ = channel.data_bytes(STREAM_END).await;
                let _ = channel.eof().await;
                let _ = channel.exit_status(0).await;
                let _ = channel.close().await;
            });
            return Ok(());
        }
        session.data(id, "ready")
    }

    async fn window_change_request(
        &mut self,
        id: ChannelId,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.extended_data(id, 1, format!("{cols}x{rows}"))
    }

    async fn data(
        &mut self,
        id: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if Some(id) == self.shell {
            if data == b"exit" {
                session.exit_status_request(id, 0)?;
                session.eof(id)?;
                session.close(id)?;
                self.shell = None;
            } else if data == b"status-first" {
                session.exit_status_request(id, 3)?;
                session.data(id, "last output")?;
                session.eof(id)?;
                session.close(id)?;
                self.shell = None;
            } else if data == b"eof-first" || data == b"eof-only" {
                session.eof(id)?;
                self.shell = None;
                // Return from the handler so EOF can be flushed before the exit status.
                if data == b"eof-first" {
                    let handle = session.handle();
                    tokio::spawn(async move {
                        sleep(Duration::from_millis(30)).await;
                        let _ = handle.exit_status_request(id, 9).await;
                        let _ = handle.close(id).await;
                    });
                }
            } else {
                session.data(id, data.to_vec())?;
            }
        }
        Ok(())
    }

    async fn exec_request(
        &mut self,
        id: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if data == b"deny" {
            return session.channel_failure(id);
        }
        session.channel_success(id)?;
        match data {
            b"wait" => return Ok(()),
            b"disconnect" => return session.disconnect(Disconnect::ByApplication, "bye", ""),
            b"large-output" | b"at-limit" | b"mixed-over-limit" => {
                let handle = session.handle();
                let chunk = vec![b'x'; 64 * 1024];
                let chunks = if data == b"large-output" { 257 } else { 128 };
                let extra = data == b"mixed-over-limit";
                tokio::spawn(async move {
                    for _ in 0..chunks {
                        if handle.data(id, chunk.clone()).await.is_err() {
                            return;
                        }
                    }
                    if extra {
                        let _ = handle.extended_data(id, 1, vec![b'!']).await;
                    }
                    let _ = handle.eof(id).await;
                    let _ = handle.exit_status_request(id, 0).await;
                    let _ = handle.close(id).await;
                });
                return Ok(());
            }
            _ => {}
        }
        for chunk in data.chunks(5) {
            session.data(id, chunk.to_vec())?;
        }
        session.extended_data(id, 1, "diagnostic")?;
        session.eof(id)?;
        session.exit_status_request(id, 7)?;
        session.close(id)
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if name != "sftp" {
            return session.channel_failure(id);
        }
        session.channel_success(id)?;
        let channel = self.channels.remove(&id).unwrap();
        russh_sftp::server::run(channel.into_stream(), self.files.session(self.upload_mode)).await;
        Ok(())
    }
}
