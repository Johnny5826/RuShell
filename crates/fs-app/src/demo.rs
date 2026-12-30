use crate::{
    app::RuShellApp,
    connection::{Status, TerminalTab},
};
use fs_core::{CpuTimes, DiskUsage, MemInfo, NetCounters, ProbeSnapshot, SessionConfig};
use fs_panels::RemoteFileItem;

const PROMPT: &str =
    "\x1b[1;38;2;102;218;158mdemo@localhost\x1b[0m:\x1b[1;38;2;115;185;255m~\x1b[0m$ ";
const LIST:&str="\x1b[1;96mDesktop/   Downloads/   工作区/\x1b[0m   README.md   notes.txt   \x1b[92mstart.sh\x1b[0m";
const UNAME: &str = "Linux rushell-demo 6.6.0 #1 SMP x86_64 GNU/Linux";
impl RuShellApp {
    pub fn add_demo(&mut self, replace: Option<u64>) {
        let session = SessionConfig::new("root", "演示终端", "localhost", 22, "demo");
        let id = replace.unwrap_or_else(|| self.id());
        let mut tab = TerminalTab::new(
            id,
            session,
            &self.paths.download_dir,
            &self.config.cmd_history,
        );
        tab.demo = true;
        tab.status = Status::Connected;
        tab.terminal.feed(format!(
            "\x1b[1;96mWelcome to RuShell\x1b[0m     \x1b[38;2;155;187;210m离线演示  ·  输入 help 查看命令\x1b[0m\r\n\r\n\
             {PROMPT}uname -a\r\n{UNAME}\r\n\
             {PROMPT}pwd\r\n/home/demo\r\n\
             {PROMPT}ls --color\r\n{LIST}\r\n\
             {PROMPT}df -h\r\nFilesystem      Size  Used Avail Use% Mounted on\r\n\
             /dev/vda1       100G   42G   58G  42% /\r\n\
             /dev/vdb1       200G   52G  148G  26% /data\r\n\r\n{PROMPT}"
        ).as_bytes());
        let mut ticks = 0;
        let mut rx = 0;
        let mut tx = 0;
        let now = crate::app::now_secs();
        for i in 0..64 {
            let t = i as f64;
            ticks +=
                (220.0 + 80.0 * (t * 0.4).sin() + 44.0 * t.cos() + ((i * 71) % 87) as f64) as u64;
            rx += (280000.0 + 120000.0 * (t * 0.45).sin() + ((i * 17919) % 90001) as f64) as u64;
            tx += (110000.0 + 40000.0 * (t * 0.28).cos() + ((i * 15373) % 60001) as f64) as u64;
            tab.record_snapshot(
                ProbeSnapshot {
                    hostname: "rushell-demo".into(),
                    kernel: "Linux 6.6.0 x86_64".into(),
                    cpu: CpuTimes {
                        user: ticks,
                        idle: 1000 * (i + 1) - ticks,
                        ..Default::default()
                    },
                    mem: MemInfo {
                        total_kb: 16 * 1024 * 1024,
                        available_kb: (10000000.0
                            + 700000.0 * (0.16 * t).sin()
                            + 240000.0 * (0.38 * t).cos())
                            as u64,
                        swap_total_kb: 2 * 1024 * 1024,
                        swap_free_kb: 2015232,
                        ..Default::default()
                    },
                    net: vec![NetCounters {
                        iface: "eth0".into(),
                        rx_bytes: rx,
                        tx_bytes: tx,
                    }],
                    disks: [("/dev/vda1", "/", 100, 42), ("/dev/vdb1", "/data", 200, 52)]
                        .into_iter()
                        .map(|(dev, mount, total, used)| DiskUsage {
                            filesystem: dev.into(),
                            mount: mount.into(),
                            total_kb: total * 1048576,
                            used_kb: used * 1048576,
                            avail_kb: (total - used) * 1048576,
                        })
                        .collect(),
                    uptime_secs: 324805.0 + 2.0 * t,
                    load: [0.42, 0.38, 0.29],
                },
                now - (63.0 - t) * 2.0,
            );
        }
        tab.monitor.ip = "127.0.0.1".into();
        tab.file_changes.home = Some("/home/demo".into());
        tab.file_changes.list = true;
        tab.files.apply_remote_home("/home/demo");
        tab.files.apply_remote_list(
            "/home/demo",
            [
                ("Desktop", 0),
                ("Downloads", 0),
                ("工作区", 0),
                ("README.md", 2482),
                ("notes.txt", 678),
                ("start.sh", 1024),
            ]
            .into_iter()
            .map(|(name, size)| RemoteFileItem {
                name: name.into(),
                path: format!("/home/demo/{name}"),
                size,
                is_dir: size == 0,
                is_symlink: false,
                modified: Some(1798444800),
            })
            .collect(),
        );
        self.activate(tab, replace);
    }
}
impl TerminalTab {
    pub fn demo_input(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes).replace("\r\n", "\r");
        if text.starts_with('\x1b') {
            return;
        }
        for ch in text.chars() {
            match ch {
                '\r' | '\n' => {
                    self.terminal.feed(b"\r\n");
                    let line = std::mem::take(&mut self.line);
                    let answer=match line.trim(){
                        "clear"=>{self.terminal.reset();""},
                        "exit"=>{self.terminal.feed(b"logout\r\n");self.end(Status::Disconnected,"已退出演示终端".into());break}
                        "help"=>"echo TEXT   help   ls   clear   exit   pwd   uname [-a]   df -h",
                        "ls"|"ls --color"=>LIST,
                        "pwd"=>"/home/demo",
                        "uname"=>"Linux",
                        "uname -a"=>UNAME,
                        "df -h"=>"Filesystem      Size  Used Avail Use% Mounted on\r\n/dev/vda1       100G   42G   58G  42% /\r\n/dev/vdb1       200G   52G  148G  26% /data",
                        ""|"echo"=>"",
                        other=>other.strip_prefix("echo ").unwrap_or("未识别的演示命令，输入 help 查看可用命令"),
                    };
                    if !answer.is_empty() {
                        self.terminal.feed(answer.as_bytes());
                        self.terminal.feed(b"\r\n");
                    }
                    self.terminal.feed(PROMPT.as_bytes());
                }
                '\x7f' | '\x08' => {
                    if let Some(ch) = self.line.pop() {
                        self.terminal.feed(b"\x08 \x08");
                        if !ch.is_ascii() {
                            self.terminal.feed(b"\x08 \x08");
                        }
                    }
                }
                '\x03' => {
                    self.line.clear();
                    self.terminal.feed(format!("^C\r\n{PROMPT}").as_bytes());
                }
                c if !c.is_control() => {
                    self.line.push(c);
                    self.terminal.feed(c.encode_utf8(&mut [0u8; 4]).as_bytes());
                }
                _ => {}
            }
        }
    }
}

impl RuShellApp {
    pub fn demo_view(&mut self, view: &str) -> Result<(), String> {
        if matches!(
            view,
            "quick" | "quick-new" | "quick-rdp" | "sessions" | "editor" | "password"
        ) && self.store.sessions().is_empty()
            && self.store.folders().is_empty()
        {
            let f = self.store.new_folder("root", "开发环境")?;
            let d = self.store.new_folder("root", "办公网络")?;
            self.expanded.extend([f.id.clone(), d.id.clone()]);
            for session in [
                SessionConfig::new(&f.id, "应用服务器", "192.168.10.8", 22, "deploy"),
                SessionConfig::new(&f.id, "数据库", "192.168.10.12", 22, "admin"),
                SessionConfig::new_rdp(&d.id, "演示工作站", "192.168.10.20", "Administrator"),
                SessionConfig::new("root", "本地测试", "127.0.0.1", 2222, "demo"),
            ] {
                self.store.upsert_session(session)?;
            }
            if self.config.quick_commands[0].commands.is_empty() {
                for (name, command) in [
                    ("磁盘空间", "df -h"),
                    ("系统版本", "uname -a"),
                    ("列出文件", "ls --color"),
                ] {
                    self.config.quick_commands[0]
                        .commands
                        .push(fs_core::QuickCommand {
                            name: name.into(),
                            command: command.into(),
                            id: SessionConfig::gen_id(),
                            ..Default::default()
                        });
                }
            }
        }
        let sample = SessionConfig::new("root", "应用服务器", "192.168.10.8", 22, "deploy");
        match view {
            "quick" | "quick-new" | "quick-rdp" => {
                if !self.quick_open() {
                    self.select_tab(self.tab_count());
                }
                if view != "quick" {
                    self.open_quick_dialog();
                    if view == "quick-rdp" {
                        if let Some(f) = self.form_mut(false) {
                            f.switch_type(fs_core::CONNECTION_RDP);
                        }
                    }
                }
            }
            "sessions" => {
                self.show_sessions = true;
                self.add_demo(None);
            }
            "editor" => {
                self.show_sessions = true;
                self.edit(self.store.sessions().first().cloned().unwrap_or(sample));
            }
            "password" => self.password = Some((sample, String::new(), false, None)),
            "settings" => self.settings = true,
            "host-key" => self
                .pending_host_keys
                .push_back(crate::connection::HostKeyPrompt {
                    tab_id: 0,
                    host: "server.example.test".into(),
                    port: 22,
                    key_type: "ssh-ed25519".into(),
                    fingerprint: "SHA256:f2V1XQ0AnqT4WJ3nAh6pQ9Bt3wXCkP6VG0nYwD2kJ4E".into(),
                    remember: true,
                }),
            "quick-param" => self.run_quick_command("grep -F -- '{input}' /var/log/app.log"),
            "rdp-consent" => {
                let mut session =
                    SessionConfig::new_rdp("root", "演示工作站", "192.0.2.30", "Administrator");
                session.drivestoredirect = true;
                session
                    .extra
                    .insert(crate::rdp::AUTO_LOGIN.into(), true.into());
                self.pending_rdp = Some(crate::rdp::PendingRdp {
                    session,
                    replace: None,
                    password: Some(Default::default()),
                    preview: true,
                });
            }
            "data-security" => {
                self.settings = true;
                self.show_inventory();
            }
            "known-hosts" => {
                self.settings = true;
                self.known_hosts = Some(Ok(["server.example.test", "build.example.test"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, host)| fs_ssh::KnownHostEntry {
                        host: host.into(),
                        port: if i == 0 { 22 } else { 2222 },
                        key_type: "ssh-ed25519".into(),
                        fingerprint: if i == 0 {
                            "SHA256:f2V1XQ0AnqT4WJ3nAh6pQ9Bt3wXCkP6VG0nYwD2kJ4E"
                        } else {
                            "SHA256:7aYnmHZI49vJtnQgmGKPm91QJ7GDrR68Q0FwA4aFm9U"
                        }
                        .into(),
                    })
                    .collect()));
            }
            "data-dir" => {
                self.settings = true;
                self.data_dir_dialog = Some(crate::data_dir::DataDirDialog {
                    target: r"D:\RuShellData".into(),
                    existing: false,
                    migrate: true,
                    preview: true,
                });
            }
            "monitor" | "files" => {
                self.show_bottom = true;
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.show_monitor = view == "monitor";
                }
            }
            _ => {}
        }
        Ok(())
    }
}
