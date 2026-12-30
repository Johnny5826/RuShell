use crate::app::{now_secs, RuShellApp};
use crate::credentials::{authentication, valid_endpoint, AfterSave, Credentials, Form};
use crate::rdp::RdpTab;
use fs_core::{parse_probe, SessionConfig};
use fs_panels::{FileManagerState, MonitorData};
use fs_ssh::{
    BackendCommand as Cmd, BackendEvent as Event, ConnectionHandle, HostKeyPolicy, SshAuth,
    SshParams, PROBE_COMMAND,
};
use fs_term::{TermEncoding, Terminal};
use std::{
    collections::HashSet,
    path::Path,
    time::{Duration, Instant},
};

pub struct HostKeyPrompt {
    pub tab_id: u64,
    pub host: String,
    pub port: u16,
    pub key_type: String,
    pub fingerprint: String,
    pub remember: bool,
}

impl HostKeyPrompt {
    pub fn decision(&self, accept: bool) -> Cmd {
        Cmd::HostKeyDecision {
            accept,
            remember: accept && self.remember,
        }
    }
}

const INTERVAL: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Connecting,
    Connected,
    Disconnected,
    Error,
}

/// Batch PTY chunks between ticks. TerminalView owns the only live emulator.
pub struct TerminalOutput {
    pub cols: u16,
    pub rows: u16,
    pub bytes: Vec<u8>,
    pub reset: bool,
    pub encoding: TermEncoding,
}
impl TerminalOutput {
    fn new(encoding: TermEncoding) -> Self {
        Self {
            cols: 120,
            rows: 30,
            bytes: Vec::new(),
            reset: false,
            encoding,
        }
    }
    pub fn feed(&mut self, b: &[u8]) {
        self.bytes.extend_from_slice(b);
    }
    pub fn reset(&mut self) {
        self.bytes.clear();
        self.reset = true;
    }
    fn encode_text(&self, text: &str) -> Vec<u8> {
        if self.encoding == TermEncoding::Utf8 {
            text.as_bytes().to_vec()
        } else {
            Terminal::new(1, 1, 0, self.encoding).encode_text(text)
        }
    }
    #[cfg(test)]
    pub fn contents(&self, offset: usize) -> String {
        let mut emulator = Terminal::new(self.cols, self.rows, 5000, self.encoding);
        emulator.feed(&self.bytes);
        emulator.contents(offset)
    }
}

pub struct TerminalTab {
    pub id: u64,
    pub session: SessionConfig,
    pub rdp: Option<RdpTab>,
    pub demo: bool,
    pub line: String,
    pub terminal: TerminalOutput,
    pub panels: Option<crate::panels::Panels>,
    pub file_changes: crate::files::FileChanges,
    pub snapshots: Vec<(fs_core::ProbeSnapshot, f64)>,
    pub status: Status,
    pub error: Option<String>,
    pub command: String,
    pub files: FileManagerState,
    pub monitor: MonitorData,
    pub show_monitor: bool,
    pub connection: Option<ConnectionHandle>,
    pub host_prompt: Option<HostKeyPrompt>,
    pub shell_requested: bool,
    pub req_id: u64,
    pub probe_req: Option<u64>,
    pub next_probe_at: Instant,
    pub transfer_req: Option<u64>,
    pub list_req: Option<u64>,
    pub pending_ops: HashSet<u64>,
    pub pending_upload: Option<&'static str>,
    pub active_transfer: Option<crate::files::TransferJob>,
    pub conflict: Option<crate::files::TransferJob>,
    pub failures: Vec<crate::files::FailedTransfer>,
    pub refresh_pending: bool,
}
impl TerminalTab {
    pub fn new(id: u64, session: SessionConfig, local: &Path, history: &[String]) -> Self {
        let mut monitor = MonitorData::new();
        monitor.set_cmd_history(history);
        Self {
            id,
            terminal: TerminalOutput::new(TermEncoding::from_name(&session.terminal_encoding)),
            panels: None,
            file_changes: Default::default(),
            snapshots: Vec::new(),
            session,
            rdp: None,
            demo: false,
            line: String::new(),
            status: Status::Connecting,
            error: None,
            command: String::new(),
            files: FileManagerState::new(local.to_owned()),
            monitor,
            show_monitor: false,
            connection: None,
            host_prompt: None,
            shell_requested: false,
            req_id: 1,
            probe_req: None,
            next_probe_at: Instant::now(),
            transfer_req: None,
            list_req: None,
            pending_ops: HashSet::new(),
            pending_upload: None,
            active_transfer: None,
            conflict: None,
            failures: Vec::new(),
            refresh_pending: false,
        }
    }
    pub fn record_snapshot(&mut self, snapshot: fs_core::ProbeSnapshot, at: f64) {
        self.monitor.update(snapshot.clone(), at);
        self.snapshots.push((snapshot, at));
    }
    pub fn next_id(&mut self) -> u64 {
        let id = self.req_id;
        self.req_id += 1;
        id
    }
    pub fn end(&mut self, status: Status, reason: String) {
        if let Some(conn) = self.connection.take() {
            conn.send(Cmd::Disconnect);
        }
        self.abort_transfer(&reason);
        self.status = status;
        self.error = Some(reason);
        self.monitor.reset();
        self.monitor.connected = false;
        self.probe_req = None;
        self.shell_requested = false;
        self.host_prompt = None;
        self.transfer_req = None;
        self.list_req = None;
        self.pending_ops.clear();
        self.pending_upload = None;
        self.refresh_pending = false;
        self.file_changes.home = Some("/".into());
        self.file_changes.message = true;
        self.file_changes.transfer = true;
        self.file_changes.list = false;
        self.snapshots.clear();
        self.files.set_transfer(None);
        self.files.apply_remote_home("/");
        self.files.apply_remote_error("连接已断开");
    }
    pub fn enqueue(&mut self, cmd: Cmd) -> bool {
        if self.rdp.is_some() {
            return false;
        }
        if self.connection.as_ref().is_some_and(|conn| conn.send(cmd)) {
            true
        } else {
            self.end(Status::Disconnected, "SSH 通道已关闭".into());
            false
        }
    }
    pub fn input(&mut self, bytes: Vec<u8>) -> bool {
        if self.rdp.is_some() || self.status != Status::Connected || bytes.is_empty() {
            return false;
        }
        if self.demo {
            self.demo_input(&bytes);
            true
        } else {
            self.enqueue(Cmd::Input(bytes))
        }
    }
    fn probe(&mut self, now: Instant) {
        if self.demo
            || self.status != Status::Connected
            || self.probe_req.is_some()
            || now < self.next_probe_at
        {
            return;
        }
        // fs-ssh owns the 25 s Exec timeout. Never reissue while an id is outstanding.
        let req_id = self.next_id();
        self.next_probe_at = now + INTERVAL;
        if self.enqueue(Cmd::Exec {
            req_id,
            command: PROBE_COMMAND.into(),
        }) {
            self.probe_req = Some(req_id);
        }
    }
    pub(crate) fn handle(&mut self, event: Event, now: Instant) {
        match event {
            Event::HostKeyUnknown {
                host,
                port,
                key_type,
                fingerprint,
            } if self.status == Status::Connecting => {
                self.host_prompt = Some(HostKeyPrompt {
                    tab_id: self.id,
                    host,
                    port,
                    key_type,
                    fingerprint,
                    remember: true,
                });
                self.error = Some("等待确认 SSH 主机密钥…".into());
            }
            Event::Connected { .. }
                if !self.shell_requested && self.status == Status::Connecting =>
            {
                self.shell_requested = true;
                self.enqueue(Cmd::OpenShell {
                    cols: self.terminal.cols,
                    rows: self.terminal.rows,
                    term: "xterm-256color".into(),
                });
            }
            Event::ShellOpened if self.shell_requested && self.status == Status::Connecting => {
                self.status = Status::Connected;
                self.error = None;
                self.home();
                self.next_probe_at = now;
                self.probe(now);
            }
            Event::ShellData(bytes) => {
                self.terminal.feed(&bytes);
            }
            Event::ShellClosed { reason } => self.end(
                Status::Disconnected,
                reason.unwrap_or_else(|| "远程 Shell 已关闭".into()),
            ),
            Event::Disconnected { reason } => self.end(Status::Disconnected, reason),
            Event::Error { message, fatal } => {
                if fatal {
                    self.end(Status::Error, message)
                } else {
                    self.error = Some(message);
                }
            }
            Event::ExecResult { req_id, result } if self.probe_req == Some(req_id) => {
                self.probe_req = None;
                self.next_probe_at = now + INTERVAL;
                match result.and_then(|output| parse_probe(&output.stdout)) {
                    Ok(snapshot) => {
                        self.monitor.ip = self.session.host.clone();
                        self.monitor.connected = true;
                        self.monitor.error = None;
                        self.record_snapshot(snapshot, now_secs());
                    }
                    Err(e) => self.monitor.error = Some(format!("监控采集失败 · {e}")),
                }
            }
            Event::SftpResult { req_id, result } => self.sftp_result(req_id, result),
            Event::TransferProgress {
                req_id,
                done,
                total,
            } if self.transfer_req == Some(req_id) => {
                if let Some(t) = self.files.transfer.as_mut() {
                    self.file_changes.transfer = true;
                    t.done = done;
                    t.total = total;
                }
            }
            _ => {}
        }
    }
    fn poll(&mut self) -> bool {
        let mut changed = false;
        // A busy PTY must leave time for painting and the other connections.
        for _ in 0..256 {
            let Some(event) = self
                .connection
                .as_mut()
                .and_then(ConnectionHandle::try_recv)
            else {
                break;
            };
            changed = true;
            self.handle(event, Instant::now());
        }
        self.probe(Instant::now());
        changed || self.connection.is_none()
    }
}

impl RuShellApp {
    pub fn pump_events(&mut self) -> bool {
        let mut live = false;
        for tab in &mut self.tabs {
            if tab.rdp.is_some() {
                if tab.demo {
                    continue;
                }
                let old = tab.status;
                tab.poll_rdp();
                live |= old != tab.status;
            } else if tab.connection.is_some() {
                let connecting = tab.status == Status::Connecting;
                live |= tab.poll();
                if connecting && tab.status == Status::Connected {
                    // The tab may contain a one-off password or predate a session edit.
                    if let Some(mut saved) = self.store.find_session(&tab.session.id).cloned() {
                        saved.access_time = (now_secs() * 1000.0) as i64;
                        tab.session.access_time = saved.access_time;
                        if let Err(e) = self.store.upsert_session(saved) {
                            tab.error = Some(format!("无法保存最近访问时间 · {e}"));
                        }
                    }
                }
            }
        }
        for tab in &mut self.tabs {
            if let Some(prompt) = tab.host_prompt.take() {
                self.pending_host_keys.push_back(prompt);
                live = true;
            }
        }
        self.pending_host_keys.retain(|p| {
            p.tab_id == 0
                || self
                    .tabs
                    .iter()
                    .any(|t| t.id == p.tab_id && t.status == Status::Connecting)
        });
        self.flush_failures() || live
    }

    pub fn decide_host_key(&mut self, accept: bool) {
        let Some(prompt) = self.pending_host_keys.pop_front() else {
            return;
        };
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.id == prompt.tab_id && t.status == Status::Connecting)
        {
            tab.error = None;
            tab.enqueue(prompt.decision(accept));
            if !accept {
                tab.end(Status::Error, "已拒绝 SSH 主机密钥".into());
            }
        }
    }

    pub fn host_policy(&self) -> HostKeyPolicy {
        use fs_core::config::*;
        match normalize_host_key_policy(&self.config.host_key_policy) {
            HOST_KEY_STRICT => HostKeyPolicy::Strict,
            HOST_KEY_ACCEPT_NEW => HostKeyPolicy::AcceptNew,
            _ => HostKeyPolicy::Ask,
        }
    }
    pub fn connect_session(&mut self, session: SessionConfig, replace: Option<u64>) {
        if session.is_rdp() {
            self.request_rdp_connection(session, replace);
            return;
        }
        if let Err(e) = valid_endpoint(&session) {
            self.notify(e);
            return;
        }
        let auth = match authentication(&session, self.secrets.as_ref()) {
            Ok(auth) => auth,
            Err(Credentials::Password) => {
                self.password = Some((session, String::new(), false, replace));
                return;
            }
            Err(Credentials::SecretError(e)) => {
                self.notify(e);
                return;
            }
            Err(Credentials::KeyPath) => {
                let mut form = Form::new(session);
                form.after_save = AfterSave::Connect { replace };
                self.editor = Some(form);
                self.notify("请输入私钥文件路径");
                return;
            }
        };
        self.connect_ssh(session, replace, auth, self.host_policy());
    }
    pub fn connect_ssh(
        &mut self,
        mut session: SessionConfig,
        replace: Option<u64>,
        auth: SshAuth,
        policy: HostKeyPolicy,
    ) {
        if let Err(e) = valid_endpoint(&session) {
            self.notify(e);
            return;
        }
        // Do not keep legacy/one-off credentials alive on terminal tabs.
        session.password.clear();
        session.extra.remove("private_key_passphrase");
        let mut params = SshParams::new(&session.host, session.port, &session.user_name, "");
        params.auth = auth;
        params.host_key_policy = policy;
        params.known_hosts_path = Some(self.paths.known_hosts_path.clone());
        let id = replace.unwrap_or_else(|| self.id());
        let mut tab = TerminalTab::new(
            id,
            session,
            &self.paths.download_dir,
            &self.config.cmd_history,
        );
        tab.connection = Some(fs_ssh::connect(params));
        self.activate(tab, replace);
    }
    pub fn activate(&mut self, tab: TerminalTab, replace: Option<u64>) {
        if self.quick_open() {
            self.drafts.remove(self.active - self.tabs.len());
        }
        self.active = if let Some(index) = self.tabs.iter().position(|t| Some(t.id) == replace) {
            self.pending_host_keys.retain(|p| Some(p.tab_id) != replace);
            let mut replaced = std::mem::replace(&mut self.tabs[index], tab);
            if replaced.connection.is_some() {
                replaced.end(Status::Disconnected, "已重连".into());
                self.tabs[index].failures.append(&mut replaced.failures);
            }
            if let Some(rdp) = &replaced.rdp {
                self.cleanup_rdp_file(&rdp.rdp_file);
            }
            index
        } else {
            self.tabs.push(tab);
            self.tabs.len() - 1
        };

        self.close_quick_dialog();
        self.focus_terminal = self.tabs[self.active].rdp.is_none();
        self.scroll_to_tab = true;
    }
    pub fn reconnect(&mut self) {
        let Some(tab) = self.current() else { return };
        let id = tab.id;
        if tab.demo && tab.rdp.is_none() {
            self.add_demo(Some(id));
        } else if tab.demo && tab.rdp.is_some() {
            let session = self
                .store
                .find_session(&tab.session.id)
                .unwrap_or(&tab.session)
                .clone();
            self.connect_rdp_with(session, Some(id), true, false);
        } else {
            let session = self
                .store
                .find_session(&tab.session.id)
                .unwrap_or(&tab.session)
                .clone();
            if session.is_rdp() || self.tabs[self.active].stop_rdp() {
                self.connect_session(session, Some(id));
            }
        }
    }
    pub fn send_command(&mut self, command: &str, all: bool, force_cr: bool) -> usize {
        self.dispatch_command(command, all, force_cr, self.config.save_command_history)
    }

    pub fn clear_history(&mut self) {
        self.config.cmd_history.clear();
        self.sync_history();
        self.notify(if self.config.save_command_history {
            "已清空命令历史"
        } else {
            "已关闭并清空命令历史"
        });
        self.save();
    }

    pub fn toggle_history(&mut self) {
        self.config.save_command_history = !self.config.save_command_history;
        if self.config.save_command_history {
            self.save();
        } else {
            self.clear_history();
        }
    }

    fn sync_history(&mut self) {
        for tab in &mut self.tabs {
            tab.monitor.set_cmd_history(&self.config.cmd_history);
        }
        self.idle_monitor.set_cmd_history(&self.config.cmd_history);
    }

    pub fn dispatch_command(
        &mut self,
        command: &str,
        all: bool,
        force_cr: bool,
        record: bool,
    ) -> usize {
        let command = command.trim_end_matches(['\r', '\n']);
        if command.trim().is_empty() {
            return 0;
        }
        if !all && self.quick_open() {
            self.notify("当前页不是终端");
            return 0;
        }
        let mut text = zeroize::Zeroizing::new(command.to_string());
        if force_cr || self.config.command_input.append_cr {
            text.push('\r');
        }
        let mut count = 0;
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if tab.rdp.is_none()
                && (all || index == self.active)
                && tab.input(tab.terminal.encode_text(&text))
            {
                count += 1;
            }
        }
        if count == 0 {
            self.notify("没有已连接的终端");
            return 0;
        }
        if record && self.config.save_command_history {
            let history = &mut self.config.cmd_history;
            history.retain(|c| c != command);
            history.insert(0, command.to_owned());
            history.truncate(200);
            self.sync_history();
            self.save();
        }
        if force_cr || all {
            self.notify(format!("已发送至 {count} 个会话"));
        }
        count
    }
}
