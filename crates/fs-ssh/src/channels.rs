use crate::{
    connection::{Client, Events},
    shell_buffer::ShellBuffer,
    BackendEvent as Event, ExecOutput, SHELL_BUFFER_LIMIT_BYTES,
};
use russh::{client, Channel, ChannelMsg, ChannelReadHalf, ChannelWriteHalf};
use std::time::Duration;
use tokio::{
    sync::mpsc,
    time::{timeout, timeout_at, Instant},
};

type SessionChannel = Channel<client::Msg>;
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
const EXEC_OUTPUT_LIMIT: usize = 8 * 1024 * 1024;
const EXIT_DRAIN: Duration = Duration::from_millis(200);

pub(crate) enum ShellInput {
    Data(Vec<u8>),
    Resize(u16, u16),
}

pub(crate) async fn wait_success(
    channel: &mut SessionChannel,
    request: &str,
    mut early: Option<&mut Vec<u8>>,
) -> Result<(), String> {
    loop {
        match channel.wait().await {
            Some(ChannelMsg::Success) => return Ok(()),
            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                if let Some(early) = early.as_mut() {
                    // The caller cannot consume output until ShellOpened.
                    if data.len() > SHELL_BUFFER_LIMIT_BYTES - early.len() {
                        return Err("Shell 确认前输出超过缓冲上限".into());
                    }
                    early.extend_from_slice(&data);
                }
            }
            Some(ChannelMsg::Failure) => return Err(format!("服务器拒绝 {request} 请求")),
            Some(
                ChannelMsg::Eof
                | ChannelMsg::Close
                | ChannelMsg::ExitSignal { .. }
                | ChannelMsg::ExitStatus { .. },
            )
            | None => return Err(format!("等待 {request} 确认时通道关闭")),
            _ => {}
        }
    }
}

async fn open_shell(
    channel: &mut SessionChannel,
    cols: u16,
    rows: u16,
    term: &str,
) -> Result<Vec<u8>, String> {
    channel
        .request_pty(true, term, cols.into(), rows.into(), 0, 0, &[])
        .await
        .map_err(|e| format!("申请 SSH 终端失败: {e}"))?;
    let mut early = Vec::new();
    wait_success(channel, "PTY", Some(&mut early)).await?;
    channel
        .request_shell(true)
        .await
        .map_err(|e| format!("请求 Shell 失败: {e}"))?;
    wait_success(channel, "Shell", Some(&mut early)).await?;
    Ok(early)
}

pub(crate) async fn shell(
    client: Client,
    events: &Events,
    output: &ShellBuffer,
    mut input: mpsc::UnboundedReceiver<ShellInput>,
    cols: u16,
    rows: u16,
    term: String,
) -> Result<Option<String>, String> {
    let mut channel = timeout(REQUEST_TIMEOUT, client.channel_open_session())
        .await
        .map_err(|_| "打开 Shell 通道超时")?
        .map_err(|e| format!("打开 Shell 通道失败: {e}"))?;
    let setup = timeout(REQUEST_TIMEOUT, open_shell(&mut channel, cols, rows, &term))
        .await
        .unwrap_or_else(|_| Err("等待 Shell 确认超时".into()));
    let early = match setup {
        Ok(bytes) => bytes,
        Err(e) => {
            let _ = channel.close().await;
            return Err(e);
        }
    };
    let _ = events.send(Event::ShellOpened);
    output.push(&early).await;
    drop(early);

    let (mut read, write) = channel.split();
    // A write blocked on the SSH window must not suspend the receive loop.
    let result = tokio::select! {
        reason = read_shell(&mut read, output) => Ok(reason),
        write_result = write_shell(&write, &mut input) => write_result.map(|_| None)
            .map_err(|e| format!("Shell 写入失败: {e}")),
    };
    let _ = write.close().await;
    result
}

async fn read_shell(channel: &mut ChannelReadHalf, output: &ShellBuffer) -> Option<String> {
    let mut reason = None;
    let mut eof = false;
    loop {
        // ChannelReadHalf::wait returns SSH window credit, so stop polling
        // this channel while the UI queue is full. Other channels stay live.
        output.wait_for_space().await;
        // A peer can report exit before sending the final data and EOF.
        // Do not count time spent waiting for the UI against the drain wait.
        let message = if eof || reason.is_some() {
            timeout(EXIT_DRAIN, channel.wait()).await.unwrap_or(None)
        } else {
            channel.wait().await
        };
        let Some(message) = message else {
            break;
        };
        match message {
            ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                output.push(&data).await;
            }
            ChannelMsg::ExitStatus { exit_status } => {
                reason = Some(format!("Shell 退出码 {exit_status}"));
            }
            ChannelMsg::ExitSignal { signal_name, .. } => {
                reason = Some(format!("Shell 收到信号 {signal_name:?}"));
            }
            ChannelMsg::Eof => eof = true,
            ChannelMsg::Close => break,
            _ => {}
        }
        if eof && reason.is_some() {
            break;
        }
    }
    reason
}

async fn write_shell(
    channel: &ChannelWriteHalf<client::Msg>,
    input: &mut mpsc::UnboundedReceiver<ShellInput>,
) -> Result<(), russh::Error> {
    while let Some(message) = input.recv().await {
        match message {
            ShellInput::Data(bytes) => channel.data_bytes(bytes).await?,
            ShellInput::Resize(cols, rows) => {
                channel
                    .window_change(cols.into(), rows.into(), 0, 0)
                    .await?
            }
        }
    }
    Ok(())
}

pub(crate) async fn exec(client: Client, events: Events, req_id: u64, command: String) {
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let result = match timeout_at(deadline, client.channel_open_session()).await {
        Err(_) => Err("打开 Exec 通道超时".into()),
        Ok(Err(e)) => Err(format!("打开 Exec 通道失败: {e}")),
        Ok(Ok(mut channel)) => {
            let result = timeout_at(deadline, collect_exec(&mut channel, command))
                .await
                .unwrap_or_else(|_| Err("Exec 执行超时 (25s)".into()));
            // A congested transport must not postpone the timeout event.
            let _ = timeout_at(deadline, channel.close()).await;
            result
        }
    };
    let _ = events.send(Event::ExecResult { req_id, result });
}

async fn collect_exec(channel: &mut SessionChannel, command: String) -> Result<ExecOutput, String> {
    channel
        .exec(true, command)
        .await
        .map_err(|e| format!("提交 Exec 失败: {e}"))?;
    // No stdin is exposed by this API. Commands reading stdin need an explicit EOF.
    channel
        .eof()
        .await
        .map_err(|e| format!("关闭 Exec 输入失败: {e}"))?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exit_status = None;
    let mut eof = false;
    let mut drain_until = None;
    loop {
        let next = match drain_until {
            None => channel.wait().await,
            Some(end) => timeout_at(end, channel.wait()).await.unwrap_or(None),
        };
        match next {
            Some(ChannelMsg::Data { data }) => {
                append_exec_output(&mut stdout, &data, &stderr)?;
            }
            Some(ChannelMsg::ExtendedData { data, .. }) => {
                append_exec_output(&mut stderr, &data, &stdout)?;
            }
            Some(ChannelMsg::ExitStatus {
                exit_status: status,
            }) => exit_status = Some(status),
            Some(ChannelMsg::Eof) => eof = true,
            None if !eof && exit_status.is_none() => return Err("Exec 通道意外断开".into()),
            Some(ChannelMsg::Close) | None => break,
            Some(ChannelMsg::ExitSignal { signal_name, .. }) => {
                return Err(format!("Exec 收到信号 {signal_name:?}"))
            }
            Some(ChannelMsg::Failure) => return Err("服务器拒绝 Exec 请求".into()),
            _ => {}
        }
        // Servers may send EOF before exit-status, or omit either message.
        if eof && exit_status.is_some() {
            break;
        }
        if (eof || exit_status.is_some()) && drain_until.is_none() {
            drain_until = Some(Instant::now() + EXIT_DRAIN);
        }
    }
    Ok(ExecOutput {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit_status,
    })
}

fn append_exec_output(
    stream: &mut Vec<u8>,
    data: &[u8],
    other_stream: &[u8],
) -> Result<(), String> {
    let used = stream.len().saturating_add(other_stream.len());
    let remaining = EXEC_OUTPUT_LIMIT.saturating_sub(used);
    if data.len() > remaining {
        return Err("命令输出超过 8 MiB 上限，已终止".into());
    }
    stream.extend_from_slice(data);
    Ok(())
}
