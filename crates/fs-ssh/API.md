# fs-ssh 0.2.0 接入说明

本次变更覆盖 SEC-04、SEC-05。下列公共类型、函数和常量均从 `fs_ssh` 根模块导出。

## 握手与主机密钥

`SshParams::new` 默认使用 `HostKeyPolicy::Ask`，`known_hosts_path` 默认是 `None`。调用方应从 `connect(params)` 返回后就开始轮询 `ConnectionHandle::try_recv()`，等待确认时尚未触发 `Connected`。

```rust
pub enum HostKeyPolicy { Ask, AcceptNew, Strict }

// BackendEvent 新增变体
HostKeyUnknown { host: String, port: u16, key_type: String, fingerprint: String }

// BackendCommand 新增变体
HostKeyDecision { accept: bool, remember: bool }
```

所有策略都直接接受已有的匹配记录。目标地址有不同密钥、损坏记录或冲突记录时均拒绝，错误包含「主机密钥不匹配」。未指定文件或找不到该地址时，按下表处理。

| 策略 | 未知密钥 |
| --- | --- |
| `Ask` | 每个连接最多发送一次 `HostKeyUnknown`。展示主机、端口、算法和 SHA256 指纹，等待用户核对后在同一连接上发送 `HostKeyDecision` |
| `AcceptNew` | 指定路径时追加记录，否则仅接受本次连接 |
| `Strict` | 拒绝连接，错误包含「严格主机密钥」 |

| 用户决定 | `accept` | `remember` | 结果 |
| --- | --- | --- | --- |
| 拒绝 | `false` | 任意 | 「已拒绝主机密钥」，不写盘 |
| 仅本次 | `true` | `false` | 接受本次连接，不写盘 |
| 接受并记住 | `true` | `true` | 指定文件时追加。无路径时仅本次生效 |

确认独立计时 120 秒，超时报告「主机密钥确认超时」。等待时间不计入 `connect_timeout`，其余 TCP、握手和认证步骤共用原有超时预算。只处理取到提示后的第一次答复。确认期间不会持有文件锁，接受时重新核对记录，防止并发写入的不同密钥被信任。写入失败会终止握手。拒绝、超时和其他登录错误依次产生一个致命 `Error` 和一个 `Disconnected`。主动 `Disconnect` 取消等待并发出 `Disconnected`，释放句柄也会取消连接。

## 已知主机

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownHostEntry {
    pub host: String,
    pub port: u16,
    pub key_type: String,
    pub fingerprint: String,
}

pub fn list_known_hosts(path: &std::path::Path) -> Result<Vec<KnownHostEntry>, String>;
pub fn remove_known_host(
    path: &std::path::Path,
    host: &str,
    port: u16,
    key_type: &str,
    fingerprint: &str,
) -> Result<bool, String>;
```

这两个函数同步访问文件。每行保存 `<host>:<port> <OpenSSH 公钥>`，按最后一个冒号拆分端口，保留主机名原始拼写，含 IPv6 方括号。算法名如 `ssh-ed25519`，指纹为 SSH `SHA256:` 加 Base64，和握手事件一致。

- 列表按文件顺序返回，略过注释、空行和损坏行。文件不存在时返回空列表。
- 删除应传入列表原样返回的四个字段。完全匹配的重复记录一并删除，其他行和换行符逐字节保留。同目录临时文件写入并同步后原子替换。文件或记录不存在时返回 `Ok(false)`，不会创建文件。
- 读、删、校验和首次追加共用进程内锁。Unix 上新文件和替换文件权限为 `0600`。并发修改的保护范围仅限当前进程。

## Shell 输出背压

```rust
pub const SHELL_BUFFER_LIMIT_BYTES: usize = 4 * 1024 * 1024;
impl ConnectionHandle {
    pub fn pending_shell_bytes(&self) -> usize;
}
```

每条连接有一个独立的 4 MiB 字节队列。`pending_shell_bytes()` 表示当前等待轮询交付的队列字节数，不包含网络栈、russh 通道窗口或正在处理的单条通道消息。队列满时仅读取 Shell 的任务等待，SSH 接收窗口随着停止读取而耗尽。调用方重新轮询后唤醒读取任务。

`try_recv()` 优先取控制事件，随后每次最多交付一个 64 KiB 的 `ShellData`。普通输出和扩展输出按收到的顺序组成连续字节流，块边界可能改变。先交付 `ShellOpened`，正常结束时排空输出再发 `ShellClosed`，此后可立即重开。主动断开或释放句柄会取消阻塞的任务，无需先排空队列。服务端在 PTY 和 Shell 两次请求确认前的累计输出也有 4 MiB 上限，超出时打开失败并报告错误。

控制事件仍通过独立通道交付。`Disconnected` 不必等待 Shell 排空。若需读取断开前已经进入队列的数据，保留句柄继续轮询即可。断开会取消尚未完成的网络读取。`Exec` 继续采用 25 秒总超时及 stdout、stderr 合计 8 MiB 输出上限，SFTP 请求和进度接口保持不变。
