use serde::{Deserialize, Serialize};

pub const PROBE_COMMAND: &str = "echo @@CPU; head -n 1 /proc/stat; echo @@MEM; cat /proc/meminfo; echo @@NET; cat /proc/net/dev; echo @@DISK; df -Pk; echo @@UPTIME; cat /proc/uptime; echo @@LOAD; cat /proc/loadavg; echo @@HOST; hostname; uname -sr; echo @@END";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CpuTimes {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}
impl CpuTimes {
    pub fn parse(line: &str) -> Option<Self> {
        let mut parts = line.split_whitespace();
        if !parts.next()?.eq_ignore_ascii_case("cpu") {
            return None;
        }
        let values = parts
            .take(8)
            .map(|v| v.parse::<u64>().ok().unwrap_or(0))
            .collect::<Vec<_>>();
        if values.len() < 4 {
            return None;
        }
        Some(Self {
            user: values[0],
            nice: values.get(1).copied().unwrap_or(0),
            system: values.get(2).copied().unwrap_or(0),
            idle: values.get(3).copied().unwrap_or(0),
            iowait: values.get(4).copied().unwrap_or(0),
            irq: values.get(5).copied().unwrap_or(0),
            softirq: values.get(6).copied().unwrap_or(0),
            steal: values.get(7).copied().unwrap_or(0),
        })
    }
    pub fn total(&self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.idle)
            .saturating_add(self.iowait)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }
    pub fn idle_all(&self) -> u64 {
        self.idle.saturating_add(self.iowait)
    }
    pub fn usage_between(prev: &Self, cur: &Self) -> f32 {
        let total = cur.total().saturating_sub(prev.total());
        if total == 0 {
            return 0.0;
        }
        let idle = cur.idle_all().saturating_sub(prev.idle_all());
        ((total.saturating_sub(idle)) as f32 * 100.0 / total as f32).clamp(0.0, 100.0)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct MemInfo {
    pub total_kb: u64,
    pub free_kb: u64,
    pub available_kb: u64,
    pub buffers_kb: u64,
    pub cached_kb: u64,
    pub sreclaimable_kb: u64,
    pub swap_total_kb: u64,
    pub swap_free_kb: u64,
}
impl MemInfo {
    pub fn used_kb(&self) -> u64 {
        if self.available_kb > 0 {
            self.total_kb.saturating_sub(self.available_kb)
        } else {
            self.total_kb.saturating_sub(
                self.free_kb
                    .saturating_add(self.buffers_kb)
                    .saturating_add(self.cached_kb)
                    .saturating_add(self.sreclaimable_kb),
            )
        }
    }
    pub fn swap_used_kb(&self) -> u64 {
        self.swap_total_kb.saturating_sub(self.swap_free_kb)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct NetCounters {
    pub iface: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct DiskUsage {
    pub filesystem: String,
    pub total_kb: u64,
    pub used_kb: u64,
    pub avail_kb: u64,
    pub mount: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ProbeSnapshot {
    pub cpu: CpuTimes,
    pub mem: MemInfo,
    pub net: Vec<NetCounters>,
    pub disks: Vec<DiskUsage>,
    pub uptime_secs: f64,
    pub load: [f32; 3],
    pub hostname: String,
    pub kernel: String,
}

fn parse_mem(text: &str) -> MemInfo {
    let mut m = MemInfo::default();
    for line in text.lines() {
        let mut p = line.split(':');
        let key = p.next().unwrap_or_default().trim();
        let value = p
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "MemTotal" => m.total_kb = value,
            "MemFree" => m.free_kb = value,
            "MemAvailable" => m.available_kb = value,
            "Buffers" => m.buffers_kb = value,
            "Cached" => m.cached_kb = value,
            "SReclaimable" => m.sreclaimable_kb = value,
            "SwapTotal" => m.swap_total_kb = value,
            "SwapFree" => m.swap_free_kb = value,
            _ => {}
        }
    }
    m
}
fn parse_net(text: &str) -> Vec<NetCounters> {
    text.lines()
        .filter_map(|line| {
            let (iface, rest) = line.split_once(':')?;
            let vals = rest.split_whitespace().collect::<Vec<_>>();
            if vals.len() < 9 {
                return None;
            }
            Some(NetCounters {
                iface: iface.trim().to_owned(),
                rx_bytes: vals[0].parse().ok()?,
                tx_bytes: vals[8].parse().ok()?,
            })
        })
        .collect()
}
fn parse_disks(text: &str) -> Vec<DiskUsage> {
    let mut disks = Vec::new();
    let mut pending: Option<Vec<String>> = None;
    for line in text.lines().skip(1) {
        let mut vals = line
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if vals.is_empty() {
            continue;
        }
        if vals.len() == 5 {
            pending = Some(vals);
            continue;
        }
        if let Some(mut prefix) = pending.take() {
            if vals.len() == 1 {
                prefix.append(&mut vals);
                vals = prefix;
            }
        }
        if vals.len() < 6 {
            continue;
        }
        let (Some(total), Some(used), Some(avail)) = (
            vals[1].parse::<u64>().ok(),
            vals[2].parse::<u64>().ok(),
            vals[3].parse::<u64>().ok(),
        ) else {
            continue;
        };
        if total == 0 {
            continue;
        }
        disks.push(DiskUsage {
            filesystem: vals[0].clone(),
            total_kb: total,
            used_kb: used,
            avail_kb: avail,
            mount: vals[5..].join(" "),
        });
    }
    disks
}

pub fn parse_probe(output: &str) -> Result<ProbeSnapshot, String> {
    let normalized = output.replace("\r\n", "\n");
    let mut sections = std::collections::HashMap::<String, String>::new();
    let mut current: Option<String> = None;
    let mut found_end = false;
    for line in normalized.lines() {
        if let Some(marker) = line.trim().strip_prefix("@@") {
            let marker = marker.trim();
            if marker == "END" {
                found_end = true;
                break;
            }
            current = Some(marker.to_owned());
            sections.entry(marker.to_owned()).or_default();
        } else if let Some(key) = current.as_ref() {
            sections.entry(key.clone()).or_default().push_str(line);
            sections.entry(key.clone()).or_default().push('\n');
        }
    }
    if !found_end {
        return Err("probe output is truncated (missing @@END)".to_owned());
    }
    let cpu = sections
        .get("CPU")
        .and_then(|s| s.lines().find_map(CpuTimes::parse))
        .unwrap_or_default();
    let mem = sections
        .get("MEM")
        .map(|s| parse_mem(s))
        .unwrap_or_default();
    let net = sections
        .get("NET")
        .map(|s| parse_net(s))
        .unwrap_or_default();
    let disks = sections
        .get("DISK")
        .map(|s| parse_disks(s))
        .unwrap_or_default();
    let uptime_secs = sections
        .get("UPTIME")
        .and_then(|s| s.split_whitespace().next())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    let mut load = [0.0; 3];
    if let Some(s) = sections.get("LOAD") {
        for (i, val) in s.split_whitespace().take(3).enumerate() {
            load[i] = val.parse().unwrap_or(0.0);
        }
    }
    let mut host_lines = sections
        .get("HOST")
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()))
        .into_iter()
        .flatten();
    let hostname = host_lines.next().unwrap_or_default().trim().to_owned();
    let kernel = host_lines.next().unwrap_or_default().trim().to_owned();
    Ok(ProbeSnapshot {
        cpu,
        mem,
        net,
        disks,
        uptime_secs,
        load,
        hostname,
        kernel,
    })
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
