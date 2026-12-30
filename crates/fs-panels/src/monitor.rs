mod charts;
mod view;
use fs_core::{format_bytes, CpuTimes, NetCounters, ProbeSnapshot};
use std::collections::VecDeque;
pub use view::{MonitorPanel, MonitorSidebar};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarTab {
    #[default]
    Memory,
    Cpu,
    Commands,
}

#[derive(Clone, Debug)]
pub struct MonitorData {
    pub hostname: String,
    pub ip: String,
    pub kernel: String,
    pub connected: bool,
    pub snapshot: Option<ProbeSnapshot>,
    pub cpu_prev: Option<CpuTimes>,
    pub cpu_usage: f32,
    pub net_rx_rate: f64,
    pub net_tx_rate: f64,
    pub prev_net: Option<Vec<NetCounters>>,
    pub prev_net_at: Option<f64>,
    pub last_update: Option<f64>,
    pub cpu_history: VecDeque<f32>,
    pub mem_history: VecDeque<f32>,
    pub net_rx_history: VecDeque<f64>,
    pub net_tx_history: VecDeque<f64>,
    pub error: Option<String>,
    pub sidebar_tab: SidebarTab,
    pub sync_enabled: bool,
    pub cmd_history: Vec<String>,
}
impl MonitorData {
    pub fn new() -> Self {
        Self {
            hostname: String::new(),
            ip: String::new(),
            kernel: String::new(),
            connected: false,
            snapshot: None,
            cpu_prev: None,
            cpu_usage: 0.0,
            net_rx_rate: 0.0,
            net_tx_rate: 0.0,
            prev_net: None,
            prev_net_at: None,
            last_update: None,
            cpu_history: VecDeque::new(),
            mem_history: VecDeque::new(),
            net_rx_history: VecDeque::new(),
            net_tx_history: VecDeque::new(),
            error: None,
            sidebar_tab: SidebarTab::default(),
            sync_enabled: true,
            cmd_history: Vec::new(),
        }
    }
    pub fn update(&mut self, snapshot: ProbeSnapshot, now_secs: f64) {
        self.connected = true;
        self.hostname = snapshot.hostname.clone();
        self.kernel = snapshot.kernel.clone();
        let mem_pct = if snapshot.mem.total_kb == 0 {
            0.0
        } else {
            snapshot.mem.used_kb() as f32 * 100.0 / snapshot.mem.total_kb as f32
        };
        if let Some(prev) = &self.cpu_prev {
            self.cpu_usage = CpuTimes::usage_between(prev, &snapshot.cpu).clamp(0.0, 100.0);
        }
        let mut rx = 0u64;
        let mut tx = 0u64;
        if let (Some(prev), Some(at)) = (&self.prev_net, self.prev_net_at) {
            let dt = (now_secs - at).max(0.0);
            let dt = if dt <= 0.0 { 1.0 } else { dt };
            for cur in snapshot.net.iter().filter(|n| n.iface != "lo") {
                if let Some(old) = prev.iter().find(|p| p.iface == cur.iface) {
                    rx = rx.saturating_add(cur.rx_bytes.saturating_sub(old.rx_bytes));
                    tx = tx.saturating_add(cur.tx_bytes.saturating_sub(old.tx_bytes));
                }
            }
            self.net_rx_rate = rx as f64 / dt;
            self.net_tx_rate = tx as f64 / dt;
        } else {
            self.net_rx_rate = 0.0;
            self.net_tx_rate = 0.0;
        }
        self.cpu_history.push_back(self.cpu_usage);
        self.mem_history.push_back(mem_pct);
        self.net_rx_history.push_back(self.net_rx_rate);
        self.net_tx_history.push_back(self.net_tx_rate);
        while self.cpu_history.len() > 120 {
            self.cpu_history.pop_front();
        }
        while self.mem_history.len() > 120 {
            self.mem_history.pop_front();
        }
        while self.net_rx_history.len() > 120 {
            self.net_rx_history.pop_front();
        }
        while self.net_tx_history.len() > 120 {
            self.net_tx_history.pop_front();
        }
        self.cpu_prev = Some(snapshot.cpu.clone());
        self.prev_net = Some(snapshot.net.clone());
        self.prev_net_at = Some(now_secs);
        self.last_update = Some(now_secs);
        self.snapshot = Some(snapshot);
    }
    pub fn reset(&mut self) {
        let cmds = self.cmd_history.clone();
        let sync = self.sync_enabled;
        *self = Self::new();
        self.cmd_history = cmds;
        self.sync_enabled = sync;
    }
    pub fn set_cmd_history(&mut self, cmds: &[String]) {
        self.cmd_history = cmds.to_vec();
    }
}
impl Default for MonitorData {
    fn default() -> Self {
        Self::new()
    }
}
#[derive(Clone, Debug)]
pub enum SidebarAction {
    CopyText(String),
    ToggleSync(bool),
    SystemInfo,
    SetTab(SidebarTab),
    SendCommand(String),
}

pub fn format_duration(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "0秒".into();
    }
    let mut n = secs.floor() as u64;
    let days = n / 86400;
    n %= 86400;
    let hours = n / 3600;
    n %= 3600;
    let mins = n / 60;
    let sec = n % 60;
    if days > 0 {
        format!("{days}天 {hours}小时 {mins}分")
    } else if hours > 0 {
        format!("{hours}小时 {mins}分")
    } else if mins > 0 {
        format!("{mins}分 {sec}秒")
    } else {
        format!("{sec}秒")
    }
}
pub fn format_rate(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec <= 0.0 {
        return "0 B/s".into();
    }
    let units = ["B/s", "KB/s", "MB/s", "GB/s", "TB/s"];
    let mut v = bytes_per_sec;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{:.0} {}", v, units[i])
    } else {
        format!("{v:.1} {}", units[i])
    }
}
fn compact_kb(kb: u64) -> String {
    if kb == 0 {
        return "0".into();
    }
    format_bytes(kb.saturating_mul(1024))
        .trim_end_matches('B')
        .replace(' ', "")
}

fn ratio(used: u64, total: u64) -> f32 {
    if total == 0 {
        0.
    } else {
        (used as f32 / total as f32).min(1.)
    }
}

fn load_text(s: &ProbeSnapshot) -> String {
    format!("{:.2}   {:.2}   {:.2}", s.load[0], s.load[1], s.load[2])
}
