//! Local demo only. Shell and exec never run host commands.

#[path = "mock_server/commands.rs"]
mod commands;
#[path = "mock_server/selftest.rs"]
mod selftest;
#[path = "mock_server/sftp.rs"]
mod sftp;

use russh::{
    keys::{Algorithm, PrivateKey},
    server::{self, Auth, Server, Session},
    Channel, ChannelId, MethodKind, MethodSet, Pty,
};
use std::{
    collections::HashMap,
    env,
    error::Error,
    io::{self, Write},
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{atomic::AtomicU64, Arc},
    time::Duration,
};
use tokio::net::TcpListener;

type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;
const USAGE: &str = "Usage: mock_server [PORT | --port PORT] [--root DIR] | --selftest";

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let mut port = None;
    let mut root = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("--selftest") if port.is_none() && root.is_none() && args.len() == 0 => {
                return selftest::run().await;
            }
            Some("--root") if root.is_none() => {
                root = Some(PathBuf::from(
                    args.next()
                        .filter(|p| !p.is_empty() && !p.to_string_lossy().starts_with("--"))
                        .ok_or(USAGE)?,
                ));
            }
            Some("--port") if port.is_none() => {
                let value = args.next().ok_or(USAGE)?;
                port = Some(value.to_str().ok_or(USAGE)?.parse::<u16>()?);
            }
            Some(value) if port.is_none() && !value.starts_with('-') => {
                port = Some(value.parse::<u16>()?);
            }
            _ => return Err(USAGE.into()),
        }
    }
    serve(port.unwrap_or(2222), root, false).await
}

async fn serve(port: u16, root: Option<PathBuf>, selftest: bool) -> Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let addr = listener.local_addr()?;
    let default_root = root.is_none();
    let root = std::path::absolute(root.unwrap_or_else(|| env::temp_dir().join("fs-mock-sftp")))?;
    if root.to_string_lossy().contains(['\r', '\n']) {
        return Err("root path must fit on one line".into());
    }
    let mut server = MockServer {
        root: sftp::prepare(&root, default_root)?,
        sample: Arc::default(),
    };
    let mut config = server::Config::default();
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)?;
    let fingerprint = key.fingerprint(russh::keys::HashAlg::Sha256).to_string();
    config.keys.push(key);
    config.methods = MethodSet::from(&[MethodKind::Password][..]);
    config.auth_rejection_time_initial = Some(Duration::ZERO);
    config.nodelay = true;
    let running = server.run_on_socket(Arc::new(config), &listener);
    writeln!(
        io::stdout(),
        "MOCK_SSH_LISTENING {addr} user=demo pass=demo root={}",
        root.display()
    )?;
    io::stdout().flush()?;
    if selftest {
        tokio::select! {
            result = running => {
                result?;
                Err("server stopped during selftest".into())
            }
            result = selftest::check(addr.port(), &fingerprint) => result,
        }
    } else {
        Ok(running.await?)
    }
}

#[derive(Clone)]
struct MockServer {
    root: sftp::SharedRoot,
    sample: Arc<AtomicU64>,
}

impl Server for MockServer {
    type Handler = Peer;

    fn new_client(&mut self, _: Option<SocketAddr>) -> Peer {
        Peer {
            server: self.clone(),
            pending: HashMap::new(),
        }
    }

    fn handle_session_error(&mut self, error: russh::Error) {
        eprintln!("SSH session: {error}");
    }
}

struct Peer {
    server: MockServer,
    pending: HashMap<ChannelId, Channel<server::Msg>>,
}

impl server::Handler for Peer {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == "demo" && password == "demo" {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.pending.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn channel_close(&mut self, id: ChannelId, _: &mut Session) -> Result<(), Self::Error> {
        self.pending.remove(&id);
        Ok(())
    }

    async fn pty_request(
        &mut self,
        id: ChannelId,
        _: &str,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        _: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)
    }

    async fn window_change_request(
        &mut self,
        id: ChannelId,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)
    }

    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let Some(channel) = self.pending.remove(&id) else {
            return session.channel_failure(id);
        };
        session.channel_success(id)?;
        tokio::spawn(async move {
            if let Err(error) = commands::shell(channel).await {
                eprintln!("Shell: {error}");
            }
        });
        Ok(())
    }

    async fn exec_request(
        &mut self,
        id: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.pending.remove(&id).is_none() {
            return session.channel_failure(id);
        }
        session.channel_success(id)?;
        let output = commands::exec(&String::from_utf8_lossy(data), &self.server.sample);
        session.data(id, output)?;
        session.exit_status_request(id, 0)?;
        session.eof(id)?;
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
        let Some(channel) = self.pending.remove(&id) else {
            return session.channel_failure(id);
        };
        session.channel_success(id)?;
        let files = sftp::Files::new(self.server.root.clone());
        russh_sftp::server::run(channel.into_stream(), files).await;
        Ok(())
    }
}
