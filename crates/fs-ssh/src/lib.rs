//! Non-blocking SSH backend. Each connection multiplexes shell, exec and SFTP
//! channels on a shared Tokio runtime. The caller only sends commands and polls events.

mod channels;
mod connection;
mod host_key;
mod sftp;
mod shell_buffer;

use std::{fmt, path::PathBuf, time::Duration};

pub use connection::{connect, ConnectionHandle};
pub use host_key::{list_known_hosts, remove_known_host, KnownHostEntry};

/// Maximum PTY output queued for delivery per connection.
pub const SHELL_BUFFER_LIMIT_BYTES: usize = 4 * 1024 * 1024;

pub const PROBE_COMMAND: &str = "echo @@CPU; head -n 1 /proc/stat; echo @@MEM; cat /proc/meminfo; echo @@NET; cat /proc/net/dev; echo @@DISK; df -Pk; echo @@UPTIME; cat /proc/uptime; echo @@LOAD; cat /proc/loadavg; echo @@HOST; hostname; uname -sr; echo @@END";

#[derive(Clone, Debug)]
pub struct SshParams {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: SshAuth,
    pub cols: u16,
    pub rows: u16,
    pub term: String,
    pub connect_timeout: Duration,
    pub keepalive_secs: u32,
    pub host_key_policy: HostKeyPolicy,
    pub known_hosts_path: Option<PathBuf>,
}

impl SshParams {
    pub fn new(host: &str, port: u16, user: &str, password: &str) -> Self {
        Self {
            host: host.into(),
            port,
            user: user.into(),
            auth: SshAuth::Password(password.into()),
            cols: 120,
            rows: 30,
            term: "xterm-256color".into(),
            connect_timeout: Duration::from_secs(15),
            keepalive_secs: 30,
            host_key_policy: HostKeyPolicy::Ask,
            known_hosts_path: None,
        }
    }
}

#[derive(Clone)]
pub enum SshAuth {
    Password(String),
    PrivateKey {
        path: PathBuf,
        passphrase: Option<String>,
    },
}

impl fmt::Debug for SshAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Password(_) => f.write_str("Password(..)"),
            Self::PrivateKey { .. } => f.write_str("PrivateKey { .. }"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKeyPolicy {
    /// Ask the caller before trusting an unknown key, even without a hosts file.
    Ask,
    /// Persist the first key when a file was specified. Without a file, no key is pinned.
    AcceptNew,
    /// Require a matching key in the specified file.
    Strict,
}

#[derive(Clone, Debug, Default)]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_status: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub mode: u32,
    pub modified: Option<u64>,
}

#[derive(Clone, Debug)]
pub enum SftpResponse {
    Home(String),
    List {
        path: String,
        entries: Vec<RemoteEntry>,
    },
    Ok,
    Downloaded {
        local: PathBuf,
        bytes: u64,
    },
    Uploaded {
        remote: String,
        bytes: u64,
    },
}

#[derive(Debug)]
pub enum BackendCommand {
    /// Reply once to HostKeyUnknown. Only an accepted key can be remembered.
    HostKeyDecision {
        accept: bool,
        remember: bool,
    },
    OpenShell {
        cols: u16,
        rows: u16,
        term: String,
    },
    Input(Vec<u8>),
    Resize {
        cols: u16,
        rows: u16,
    },
    Exec {
        req_id: u64,
        command: String,
    },
    SftpHome {
        req_id: u64,
    },
    SftpList {
        req_id: u64,
        path: String,
    },
    SftpMkdir {
        req_id: u64,
        path: String,
    },
    SftpRemoveFile {
        req_id: u64,
        path: String,
    },
    SftpRemoveDir {
        req_id: u64,
        path: String,
    },
    SftpRename {
        req_id: u64,
        from: String,
        to: String,
    },
    SftpDownload {
        req_id: u64,
        remote: String,
        local: PathBuf,
    },
    SftpUpload {
        req_id: u64,
        local: PathBuf,
        remote: String,
    },
    Disconnect,
}

#[derive(Debug)]
pub enum BackendEvent {
    HostKeyUnknown {
        host: String,
        port: u16,
        key_type: String,
        fingerprint: String,
    },
    Connected {
        server_ident: String,
        fingerprint: String,
    },
    ShellOpened,
    ShellData(Vec<u8>),
    ShellClosed {
        reason: Option<String>,
    },
    ExecResult {
        req_id: u64,
        result: Result<ExecOutput, String>,
    },
    SftpResult {
        req_id: u64,
        result: Result<SftpResponse, String>,
    },
    TransferProgress {
        req_id: u64,
        done: u64,
        total: u64,
    },
    Disconnected {
        reason: String,
    },
    Error {
        message: String,
        fatal: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_redacted_debug() {
        let mut params = SshParams::new("localhost", 22, "test", "pw");
        assert_eq!(
            (params.cols, params.rows, params.keepalive_secs),
            (120, 30, 30)
        );
        assert_eq!(params.term, "xterm-256color");
        assert_eq!(params.connect_timeout, Duration::from_secs(15));
        assert_eq!(params.host_key_policy, HostKeyPolicy::Ask);
        assert!(params.known_hosts_path.is_none());
        assert!(!format!("{params:?}").contains("pw"));
        params.auth = SshAuth::PrivateKey {
            path: "test".into(),
            passphrase: Some("pw".into()),
        };
        assert!(!format!("{params:?}").contains("pw"));
    }
}
