use crate::{
    channels::{self, ShellInput},
    host_key::{Decision, Hosts},
    sftp::{self, Operation},
    shell_buffer::ShellBuffer,
    BackendCommand as Command, BackendEvent as Event, HostKeyPolicy, SshAuth, SshParams,
};
use russh::{
    client,
    keys::{self, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate},
    Disconnect,
};
use std::{
    net::{Shutdown, TcpStream},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::Duration,
};
use tokio::{
    runtime::Runtime,
    sync::{mpsc, oneshot, watch},
    task::{self, JoinSet},
    time::{timeout, Instant},
};

pub(crate) type Events = mpsc::UnboundedSender<Event>;
pub(crate) type Client = Arc<client::Handle<Handler>>;

const CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(120);

struct HostKeyAnswer {
    accept: bool,
    remember: bool,
}

struct HostKeyRequest {
    key_type: String,
    fingerprint: String,
    resume: oneshot::Sender<bool>,
}

enum TaskKind {
    Shell(Option<String>),
    Other,
}

struct ActiveShell {
    id: task::Id,
    input: mpsc::UnboundedSender<ShellInput>,
}

pub struct ConnectionHandle {
    commands: mpsc::UnboundedSender<Command>,
    events: mpsc::UnboundedReceiver<Event>,
    stop: watch::Sender<bool>,
    prompted: bool,
    decision: Mutex<Option<oneshot::Sender<HostKeyAnswer>>>,
    shell_open: bool,
    output: Arc<ShellBuffer>,
}

impl ConnectionHandle {
    /// Enqueue without waiting for network I/O. Disconnect also interrupts login.
    pub fn send(&self, cmd: Command) -> bool {
        if *self.stop.borrow() {
            return false;
        }
        match cmd {
            Command::Disconnect => self.stop.send(true).is_ok(),
            Command::HostKeyDecision { accept, remember } => {
                // Never queue an unsolicited decision for a future prompt.
                if self.prompted {
                    let mut slot = self.decision.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(answer) = slot.take() {
                        return answer.send(HostKeyAnswer { accept, remember }).is_ok();
                    }
                }
                !self.commands.is_closed()
            }
            _ => self.commands.send(cmd).is_ok(),
        }
    }

    pub fn try_recv(&mut self) -> Option<Event> {
        if let Ok(event) = self.events.try_recv() {
            match event {
                Event::HostKeyUnknown { .. } => self.prompted = true,
                Event::ShellOpened => self.shell_open = true,
                Event::ShellClosed { .. } => self.shell_open = false,
                _ => {}
            }
            return Some(event);
        }
        // Even if ShellOpened races this poll, data cannot precede it.
        if self.shell_open {
            return self.output.pop().map(Event::ShellData);
        }
        None
    }

    /// Number of PTY bytes currently buffered for delivery by try_recv().
    pub fn pending_shell_bytes(&self) -> usize {
        self.output.len()
    }

    /// Events already queued (including Disconnected) can still be drained.
    pub fn is_finished(&self) -> bool {
        self.events.is_closed()
    }
}

/// Start a connection on the shared runtime. Dropping the handle cancels the connection.
pub fn connect(params: SshParams) -> ConnectionHandle {
    connect_with_confirmation_timeout(params, CONFIRMATION_TIMEOUT)
}

fn connect_with_confirmation_timeout(
    params: SshParams,
    confirmation_timeout: Duration,
) -> ConnectionHandle {
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
    let (commands, incoming) = mpsc::unbounded_channel();
    let (out, events) = mpsc::unbounded_channel();
    let (stop, cancelled) = watch::channel(false);
    let (decision, answer) = oneshot::channel();
    let output = Arc::new(ShellBuffer::default());
    match RUNTIME.get_or_init(|| Runtime::new().map_err(|e| format!("初始化 SSH 运行时失败: {e}")))
    {
        Ok(runtime) => {
            let output = output.clone();
            runtime.spawn(async move {
                let result = run(
                    params,
                    incoming,
                    cancelled,
                    &out,
                    output,
                    answer,
                    confirmation_timeout,
                )
                .await;
                finish(&out, result);
            });
        }
        Err(message) => finish(&out, Err(message.clone())),
    }
    ConnectionHandle {
        commands,
        events,
        stop,
        prompted: false,
        decision: Mutex::new(Some(decision)),
        shell_open: false,
        output,
    }
}

fn finish(events: &Events, result: Result<String, String>) {
    let reason = result.unwrap_or_else(|message| {
        let _ = events.send(Event::Error {
            message: message.clone(),
            fatal: true,
        });
        message
    });
    let _ = events.send(Event::Disconnected { reason });
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum HandshakeError {
    #[error(transparent)]
    Protocol(#[from] russh::Error),
    #[error("{0}")]
    HostKey(String),
}

pub(crate) struct Handler {
    hosts: Hosts,
    request: Option<oneshot::Sender<HostKeyRequest>>,
    fingerprint: String,
    ready: Option<oneshot::Sender<(String, String)>>,
    // The sender drops on all exits of russh's session task, including transport errors.
    _lifetime: oneshot::Sender<()>,
}

impl client::Handler for Handler {
    type Error = HandshakeError;

    async fn check_server_key(
        &mut self,
        presented: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = presented.public_key();
        self.fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        if self.check_key(key.clone()).await? == Decision::Ask {
            let (resume, response) = oneshot::channel();
            let cancelled = || HandshakeError::HostKey("主机密钥确认已取消".into());
            self.request
                .take()
                .ok_or_else(cancelled)?
                .send(HostKeyRequest {
                    key_type: key.algorithm().to_string(),
                    fingerprint: self.fingerprint.clone(),
                    resume,
                })
                .map_err(|_| cancelled())?;
            let remember = response.await.map_err(|_| cancelled())?;
            // Another connection may have pinned a different key during the
            // prompt. Recheck under the same lock even for a one-time trust.
            if remember {
                self.hosts.policy = HostKeyPolicy::AcceptNew;
            }
            self.check_key(key).await?;
        }
        Ok(true)
    }

    async fn kex_done(
        &mut self,
        _: Option<&[u8]>,
        _: &russh::Names,
        session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        if let Some(ready) = self.ready.take() {
            let ident = String::from_utf8_lossy(session.remote_sshid())
                .trim_end()
                .to_owned();
            let _ = ready.send((ident, std::mem::take(&mut self.fingerprint)));
        }
        Ok(())
    }
}

impl Handler {
    async fn check_key(&self, key: keys::PublicKey) -> Result<Decision, HandshakeError> {
        let hosts = self.hosts.clone();
        task::spawn_blocking(move || hosts.check(&key))
            .await
            .map_err(|_| HandshakeError::HostKey("主机密钥校验任务失败".into()))?
            .map_err(HandshakeError::HostKey)
    }
}

// The russh task can outlive a cancelled connect_stream future during key exchange.
// Retain a shutdown handle so a silent peer cannot leave that socket open.
struct SocketGuard(TcpStream);

impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

struct Session {
    client: Client,
    server_ident: String,
    fingerprint: String,
    closed: oneshot::Receiver<()>,
    _socket: SocketGuard,
}

async fn login(
    params: SshParams,
    request: oneshot::Sender<HostKeyRequest>,
) -> Result<Session, String> {
    let mut config = client::Config::default();
    config.keepalive_interval =
        (params.keepalive_secs != 0).then(|| Duration::from_secs(params.keepalive_secs.into()));
    let (ready, identity) = oneshot::channel();
    let (lifetime, closed) = oneshot::channel();
    let handler = Handler {
        hosts: Hosts {
            endpoint: format!("{}:{}", params.host, params.port),
            path: params.known_hosts_path,
            policy: params.host_key_policy,
        },
        request: Some(request),
        fingerprint: String::new(),
        ready: Some(ready),
        _lifetime: lifetime,
    };
    let host = params
        .host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&params.host);
    let tcp = tokio::net::TcpStream::connect((host, params.port))
        .await
        .map_err(|e| format!("TCP 连接失败: {e}"))?;
    let _ = tcp.set_nodelay(true);
    let tcp = tcp
        .into_std()
        .map_err(|e| format!("获取 TCP 连接失败: {e}"))?;
    let socket = SocketGuard(
        tcp.try_clone()
            .map_err(|e| format!("复制 TCP 句柄失败: {e}"))?,
    );
    let tcp =
        tokio::net::TcpStream::from_std(tcp).map_err(|e| format!("注册 TCP 连接失败: {e}"))?;
    let mut client = client::connect_stream(Arc::new(config), tcp, handler)
        .await
        .map_err(|e| format!("SSH 握手失败: {e}"))?;
    let (server_ident, fingerprint) = identity.await.map_err(|_| "未收到 SSH 主机标识")?;
    let auth = match params.auth {
        SshAuth::Password(password) => client.authenticate_password(params.user, password).await,
        SshAuth::PrivateKey { path, passphrase } => {
            let key =
                task::spawn_blocking(move || keys::load_secret_key(path, passphrase.as_deref()))
                    .await
                    .map_err(|_| "读取 SSH 私钥任务失败")?
                    .map_err(|_| "读取 SSH 私钥失败，请检查文件格式和口令")?;
            let hash = if key.algorithm().is_rsa() {
                client
                    .best_supported_rsa_hash()
                    .await
                    .map_err(|e| format!("协商 RSA 签名算法失败: {e}"))?
                    .flatten()
            } else {
                None
            };
            client
                .authenticate_publickey(
                    params.user,
                    PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                )
                .await
        }
    }
    .map_err(|e| format!("SSH 认证失败: {e}"))?;
    if !auth.success() {
        return Err("SSH 认证失败，服务器拒绝登录".into());
    }
    Ok(Session {
        client: Arc::new(client),
        server_ident,
        fingerprint,
        closed,
        _socket: socket,
    })
}

async fn login_with_confirmation(
    params: SshParams,
    events: &Events,
    answer: oneshot::Receiver<HostKeyAnswer>,
    confirmation_timeout: Duration,
) -> Result<Session, String> {
    let budget = params.connect_timeout;
    let host = params.host.clone();
    let port = params.port;
    let (request, prompt) = oneshot::channel();
    let started = Instant::now();
    let login = login(params, request);
    tokio::pin!(login);
    let prompt = tokio::select! {
        result = timeout(budget, &mut login) => return result.map_err(|_| "SSH 连接超时")?,
        Ok(prompt) = prompt => prompt,
    };
    // Pause the network/authentication budget only while awaiting the user.
    // Dropping prompt.resume on any failure also wakes the russh session task.
    let remaining = budget.saturating_sub(started.elapsed());
    events
        .send(Event::HostKeyUnknown {
            host,
            port,
            key_type: prompt.key_type,
            fingerprint: prompt.fingerprint,
        })
        .map_err(|_| "主机密钥确认已取消")?;
    let answer = timeout(confirmation_timeout, answer)
        .await
        .map_err(|_| "主机密钥确认超时")?
        .map_err(|_| "主机密钥确认已取消")?;
    if !answer.accept {
        return Err("已拒绝主机密钥".into());
    }
    prompt
        .resume
        .send(answer.remember)
        .map_err(|_| "主机密钥确认已取消")?;
    timeout(remaining, login)
        .await
        .map_err(|_| "SSH 连接超时")?
}

async fn run(
    params: SshParams,
    mut commands: mpsc::UnboundedReceiver<Command>,
    mut stop: watch::Receiver<bool>,
    events: &Events,
    output: Arc<ShellBuffer>,
    answer: oneshot::Receiver<HostKeyAnswer>,
    confirmation_timeout: Duration,
) -> Result<String, String> {
    let Session {
        client,
        server_ident,
        fingerprint,
        mut closed,
        _socket,
    } = tokio::select! {
        biased;
        _ = stop.changed() => return Ok("已取消连接".into()),
        result = login_with_confirmation(params, events, answer, confirmation_timeout) => result?,
    };
    let _ = events.send(Event::Connected {
        server_ident,
        fingerprint,
    });
    let mut tasks = JoinSet::new();
    let mut shell: Option<ActiveShell> = None;
    let remote_closed = loop {
        tokio::select! {
            biased;
            _ = stop.changed() => break false,
            _ = &mut closed => break true,
            Some(done) = tasks.join_next(), if !tasks.is_empty() => {
                match done {
                    Ok(TaskKind::Shell(reason)) => {
                        // A caller can reopen immediately upon receiving ShellClosed.
                        shell = None;
                        let _ = events.send(Event::ShellClosed { reason });
                    }
                    Ok(TaskKind::Other) => {}
                    Err(error) => {
                        let message = "SSH 子任务异常结束".to_owned();
                        let _ = events.send(Event::Error { message: message.clone(), fatal: false });
                        if shell.as_ref().is_some_and(|active| active.id == error.id()) {
                            shell = None;
                            let _ = events.send(Event::ShellClosed { reason: Some(message) });
                        }
                    }
                }
            }
            command = commands.recv() => {
                let Some(command) = command else { break false };
                dispatch(command, &client, events, &output, &mut tasks, &mut shell);
            }
        }
    };
    commands.close();
    tasks.shutdown().await;
    if !remote_closed {
        let _ = timeout(
            Duration::from_secs(1),
            client.disconnect(Disconnect::ByApplication, "disconnect", ""),
        )
        .await;
    }
    if let Ok(handle) = Arc::try_unwrap(client) {
        if let Ok(Err(e)) = timeout(Duration::from_secs(1), handle).await {
            if remote_closed {
                return Ok(format!("SSH 连接已中断: {e}"));
            }
        }
    }
    Ok(if remote_closed {
        "服务器已断开连接"
    } else {
        "已断开连接"
    }
    .into())
}

fn dispatch(
    command: Command,
    client: &Client,
    events: &Events,
    output: &Arc<ShellBuffer>,
    tasks: &mut JoinSet<TaskKind>,
    shell: &mut Option<ActiveShell>,
) {
    let (req_id, op) = match command {
        Command::OpenShell { cols, rows, term } => {
            if shell.is_none() {
                let (send, recv) = mpsc::unbounded_channel();
                let client = client.clone();
                let events = events.clone();
                let output = output.clone();
                let task = tasks.spawn(async move {
                    let reason = channels::shell(client, &events, &output, recv, cols, rows, term)
                        .await
                        .unwrap_or_else(|message| {
                            let _ = events.send(Event::Error {
                                message: message.clone(),
                                fatal: false,
                            });
                            Some(message)
                        });
                    // Keep the shell slot until its last bytes were delivered.
                    // JoinSet::shutdown cancels this wait on disconnect.
                    output.wait_empty().await;
                    TaskKind::Shell(reason)
                });
                *shell = Some(ActiveShell {
                    id: task.id(),
                    input: send,
                });
            } else {
                let _ = events.send(Event::Error {
                    message: "Shell 已经打开或正在打开".into(),
                    fatal: false,
                });
            }
            return;
        }
        Command::Input(bytes) => {
            if let Some(shell) = shell {
                let _ = shell.input.send(ShellInput::Data(bytes));
            }
            return;
        }
        Command::Resize { cols, rows } => {
            if let Some(shell) = shell {
                let _ = shell.input.send(ShellInput::Resize(cols, rows));
            }
            return;
        }
        Command::Exec { req_id, command } => {
            let client = client.clone();
            let events = events.clone();
            tasks.spawn(async move {
                channels::exec(client, events, req_id, command).await;
                TaskKind::Other
            });
            return;
        }
        Command::Disconnect | Command::HostKeyDecision { .. } => return, // Routed in send().
        Command::SftpHome { req_id } => (req_id, Operation::Home),
        Command::SftpList { req_id, path } => (req_id, Operation::List(path)),
        Command::SftpMkdir { req_id, path } => (req_id, Operation::Mkdir(path)),
        Command::SftpRemoveFile { req_id, path } => (req_id, Operation::RemoveFile(path)),
        Command::SftpRemoveDir { req_id, path } => (req_id, Operation::RemoveDir(path)),
        Command::SftpRename { req_id, from, to } => (req_id, Operation::Rename(from, to)),
        Command::SftpDownload {
            req_id,
            remote,
            local,
        } => (req_id, Operation::Download(remote, local)),
        Command::SftpUpload {
            req_id,
            local,
            remote,
        } => (req_id, Operation::Upload(local, remote)),
    };
    let client = client.clone();
    let events = events.clone();
    tasks.spawn(async move {
        sftp::run(client, events, req_id, op).await;
        TaskKind::Other
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::{keys::Algorithm, server};
    use tokio::net::TcpListener;

    struct Peer;
    impl server::Handler for Peer {
        type Error = russh::Error;
    }

    #[tokio::test]
    async fn confirmation_timeout_fails_once_and_releases_the_socket() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut config = server::Config::default();
        config
            .keys
            .push(keys::PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap());
        let peer = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            if let Ok(session) = server::run_stream(Arc::new(config), tcp, Peer).await {
                let _ = session.await;
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known_hosts");
        let mut params = SshParams::new("127.0.0.1", port, "test", "");
        params.known_hosts_path = Some(path.clone());
        let mut conn = connect_with_confirmation_timeout(params, Duration::from_millis(100));
        timeout(Duration::from_secs(5), async {
            while !conn.is_finished() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            peer.await.unwrap();
        })
        .await
        .expect("confirmation did not terminate");
        assert!(matches!(
            conn.try_recv(),
            Some(Event::HostKeyUnknown { .. })
        ));
        assert!(
            matches!(conn.try_recv(), Some(Event::Error { fatal: true, message }) if message.contains("主机密钥确认超时"))
        );
        assert!(matches!(conn.try_recv(), Some(Event::Disconnected { .. })));
        assert!(conn.try_recv().is_none());
        assert!(!path.exists());
    }
}
