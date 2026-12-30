use russh::{server, Channel, ChannelMsg};
use std::sync::atomic::{AtomicU64, Ordering};

pub const PROMPT: &str = "demo@mock-server:~$ ";
pub const README: &str = "Welcome to mock-server! Try help, ls -l and the SFTP file browser.";

pub fn exec(command: &str, sample: &AtomicU64) -> String {
    if command.contains("@@CPU") {
        probe(sample.fetch_add(1, Ordering::Relaxed) + 1)
    } else if command.contains("hostname") {
        "mock-server\n".into()
    } else {
        format!("mock: {command}\n")
    }
}

fn probe(n: u64) -> String {
    // Every interval adds 1000 ticks. The change in the wave contributes
    // between -375 and +375 busy ticks, including at the period boundary.
    let phase = n % 16;
    let wave = phase * (16 - phase);
    let busy = 450 * n + 25 * wave;
    let system = busy / 4;
    let user = busy - system - 4 * n;
    let idle = 999 * n - busy;
    let lo = 200_000 + n * 4096;
    let rx = 900_000_000 + n * 524_288;
    let tx = 320_000_000 + n * 98_304;
    format!(
        "@@CPU
cpu  {user} {n} {system} {idle} {n} {n} {n} {n}
@@MEM
MemTotal:       16777216 kB
MemFree:        {free} kB
MemAvailable:   {available} kB
Buffers:        {buffers} kB
Cached:         {cached} kB
SReclaimable:   {reclaim} kB
SwapTotal:      {swap} kB
SwapFree:       {swap_free} kB
@@NET
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: {lo} {lp} 0 0 0 0 0 0 {lo} {lp} 0 0 0 0 0 0
  eth0: {rx} {rp} 0 0 0 0 0 0 {tx} {tp} 0 0 0 0 0 0
@@DISK
Filesystem 1024-blocks Used Available Capacity Mounted on
/dev/vda1 102400000 45000000 57400000 44% /
/dev/vda2 204800000 51200000 153600000 25% /data
@@UPTIME
{uptime}.00 {idle_secs}.00
@@LOAD
0.42 0.35 0.28 1/123 456
@@HOST
mock-server
Linux 6.1.0-mock x86_64
@@END",
        free = 4_300_000 - wave * 4096,
        available = 9_700_000 - wave * 3072,
        buffers = 185_000 + wave * 16,
        cached = 5_100_000 + wave * 1024,
        reclaim = 148_000 + wave * 32,
        swap = 2_097_152 + wave * 4,
        swap_free = 2_021_376 - wave * 64,
        lp = lo / 128,
        rp = rx / 1024,
        tp = tx / 512,
        uptime = 172_800 + 2 * n,
        idle_secs = 92_000 + idle / 500,
    )
}

pub async fn shell(mut channel: Channel<server::Msg>) -> Result<(), russh::Error> {
    channel
        .data_bytes(format!(
            "Welcome to mock-server! Type 'help' for commands.\r\n{PROMPT}"
        ))
        .await?;
    let mut shell = Shell::default();
    loop {
        match channel.wait().await {
            Some(ChannelMsg::Data { data }) => {
                let (output, exit) = shell.input(&data);
                if !output.is_empty() {
                    channel.data_bytes(output).await?;
                }
                if exit {
                    break;
                }
            }
            Some(ChannelMsg::Eof) => break,
            Some(ChannelMsg::Close) | None => return Ok(()),
            _ => {}
        }
    }
    channel.exit_status(0).await?;
    channel.eof().await?;
    channel.close().await
}

#[derive(Default)]
struct Shell {
    line: Vec<u8>,
    after_cr: bool,
}

impl Shell {
    fn input(&mut self, data: &[u8]) -> (Vec<u8>, bool) {
        let mut out = Vec::new();
        for &byte in data {
            let skip_lf = self.after_cr && byte == b'\n';
            self.after_cr = byte == b'\r';
            if skip_lf {
                continue;
            }
            match byte {
                b'\r' | b'\n' => {
                    out.extend_from_slice(b"\r\n");
                    let line = String::from_utf8_lossy(&self.line);
                    let Some(output) = command(line.trim()) else {
                        return (out, true);
                    };
                    self.line.clear();
                    out.extend_from_slice(output.as_bytes());
                    out.extend_from_slice(PROMPT.as_bytes());
                }
                0x03 => {
                    self.line.clear();
                    out.extend_from_slice(b"^C\r\n");
                    out.extend_from_slice(PROMPT.as_bytes());
                }
                0x08 | 0x7f if !self.line.is_empty() => {
                    while self.line.pop().is_some_and(|b| b & 0xc0 == 0x80) {}
                    out.extend_from_slice(b"\x08 \x08");
                }
                0x20..=0x7e | 0x80..=0xff if self.line.len() < 8192 => {
                    self.line.push(byte);
                    out.push(byte);
                }
                _ => {}
            }
        }
        (out, false)
    }
}

fn command(line: &str) -> Option<String> {
    let text = match line {
        "" | "echo" => "",
        "help" => {
            "help  ls  ls -l  ll  pwd  whoami  hostname  uname [-a]  echo TEXT\r\n\
                   cat readme.txt  clear  df -h  date  exit  logout\r\n"
        }
        "ls" => "\x1b[34mprojects/\x1b[0m  notes.md  readme.txt  \x1b[32mhello.sh\x1b[0m\r\n",
        "ls -l" | "ll" => {
            "drwxr-xr-x 2 demo demo 4096 Dec 28 08:00 \x1b[34mprojects/\x1b[0m\r\n\
                            -rw-r--r-- 1 demo demo   48 Dec 28 08:00 notes.md\r\n\
                            -rw-r--r-- 1 demo demo   66 Dec 28 08:00 readme.txt\r\n\
                            -rwxr-xr-x 1 demo demo   32 Dec 28 08:00 \x1b[32mhello.sh\x1b[0m\r\n"
        }
        "pwd" => "/home/demo\r\n",
        "whoami" => "demo\r\n",
        "hostname" => "mock-server\r\n",
        "uname" => "Linux\r\n",
        "uname -a" => "Linux mock-server 6.1.0-mock #1 SMP x86_64 GNU/Linux\r\n",
        "cat readme.txt" => return Some(format!("{README}\r\n")),
        "clear" => "\x1b[2J\x1b[H",
        "df -h" => {
            "Filesystem      Size  Used Avail Use% Mounted on\r\n\
                    /dev/vda1        98G   43G   55G  44% /\r\n\
                    /dev/vda2       196G   49G  147G  25% /data\r\n"
        }
        "date" => "Mon Dec 28 08:00:00 UTC 2026\r\n",
        "exit" | "logout" => return None,
        _ => {
            return Some(match line.strip_prefix("echo ") {
                Some(text) => format!("{text}\r\n"),
                None => format!("sh: {line}: command not found\r\n"),
            })
        }
    };
    Some(text.into())
}

#[test]
fn shell_buffers_utf8_and_coalesces_crlf_across_packets() {
    let mut shell = Shell::default();
    let line = "echo 你好\r".as_bytes();
    let (mut output, _) = shell.input(&line[..6]);
    output.extend(shell.input(&line[6..]).0);
    output.extend(shell.input(b"\nignored\x03pwd\r\n").0);
    let expected =
        format!("echo 你好\r\n你好\r\n{PROMPT}ignored^C\r\n{PROMPT}pwd\r\n/home/demo\r\n{PROMPT}");
    assert_eq!(output, expected.as_bytes());
    assert_eq!(
        shell.input(b"logout\rpwd\r"),
        (b"logout\r\n".to_vec(), true)
    );
}
