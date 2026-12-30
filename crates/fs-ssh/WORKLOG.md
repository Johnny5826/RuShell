# fs-ssh 开发记录

## 2026-12-30 · 0.2.0 主机密钥确认与 Shell 背压

公开类型、函数签名、事件顺序及接入细节见 [API.md](API.md)。下文 2026-12-28 各节记录历史行为，其中关于无界 Shell 输出及默认信任新主机的描述已由本次变更取代。

- SEC-04 由 `src/lib.rs`、`src/connection.rs` 和 `src/host_key.rs` 实现。默认 `Ask`，握手在认证之前等待一次答复，120 秒确认时间独立于连接超时。拒绝和超时只报告一次致命错误，主动取消会释放握手。接受时在进程内锁下再次核对文件，避免并发确认覆盖已有记录。列出和精确删除支持带方括号或裸写的 IPv6，删除通过同目录临时文件原子替换。
- SEC-05 由 `src/shell_buffer.rs`、`src/channels.rs` 和 `src/connection.rs` 实现。4 MiB 字节队列满后暂停读取 Shell 通道，每次轮询优先交付控制事件，随后单次最多取 64 KiB 并唤醒读端。正常退出先排空再报告 `ShellClosed`。断开会取消阻塞任务。Exec 仍限 25 秒和合计 8 MiB。`src/sftp.rs` 仅适配请求确认函数，沿用原 SFTP 行为。
- `tests/loopback.rs` 和 `tests/support/mod.rs` 覆盖并发确认、仅本次、拒绝、取消、确认期间密钥变化、记录损坏、12 MiB 普通与扩展输出交替传输、远端停写、满缓冲时 Exec/SFTP 控制事件优先、断开及退出码先于尾部数据。单测还覆盖真实握手确认超时、合并消息跨越上限、精确删除与原始字节保留。示例自测核对本次生成的主机指纹再确认。

在 Windows 工作区根目录验证。首次 `--locked` 遇到并行清单与锁文件不同步，已运行 Cargo 离线检查，未手工编辑根锁文件。部分早期命令在 600000 ms 处超时。先用本 crate 的独立目录验证，再保留指定的 `CARGO_TARGET_DIR=crates/fs-app/target` 并把中间构建目录放在 `crates/fs-ssh/target` 下复核。最终结果如下。

| 验证 | 结果 |
| --- | --- |
| `cargo test -p fs-ssh --locked` | 11 项单测、24 项回环通过，文档测试 0，失败 0，忽略 0 |
| `cargo test -p fs-ssh --example mock_server --locked` | 3 项通过 |
| `cargo build -p fs-ssh --example mock_server --locked` | 通过 |
| `cargo clippy -p fs-ssh --all-targets --locked -- -D warnings` | 通过 |
| `cargo fmt --all -- --check` 和 `cargo fmt -p fs-ssh -- --check` | 均通过 |
| 串行回环复跑和示例 `--selftest` | 24 项再次通过，示例输出 `MOCK_SSH_SELFTEST_OK` |

共 38 项不同测试通过。本次仅验证本机 russh 回环和模拟服务器。Unix 新文件权限断言受 `cfg(unix)` 保护，未在本机执行。已知主机锁只在进程内生效。4 MiB 指应用层 Shell 队列，协议窗口和当前读取块另计。

## 2026-12-28 历史记录

2026-12-28，Windows x86_64-pc-windows-gnu，Rust / Cargo 1.101.0。

## 交付与接口

- `src/lib.rs` 定义参数、认证、命令、事件、Exec 与 SFTP 返回类型，导出 `connect` 与 `ConnectionHandle`。公开名称、字段、签名、默认值均与约定一致。`PROBE_COMMAND` 的 226 个字符已与任务文本逐字符核对。
- `SshAuth` 手写 `Debug`，只显示认证方式，避免调试输出泄露认证内容。对调用端仍实现 `Clone + Debug`。
- `src/connection.rs` 懒初始化共享 Tokio 运行时。超时覆盖 TCP、SSH 握手及认证。支持密码、带可选口令的私钥、保活与登录期间取消。先停止子任务，再发唯一一次 `Disconnected`。登录失败先发一次致命错误。`is_finished()` 为真时仍能取出已排队的事件。
- `src/host_key.rs` 在握手时计算 SHA256 指纹并校验主机。记录使用约定的 `host:port` 和 OpenSSH 公钥字段。首次接受时自动建目录、追加记录，校验和追加在进程内互斥。已有记录不匹配或记录损坏时拒绝连接。
- `src/channels.rs` 等待 PTY 和 Shell 请求确认，分离 Shell 读写。每个 Exec 独立开通道，整个请求限时 25 秒，分开收集标准输出与错误输出。两条输出流合计最多保留 8 MiB，超出时关闭 Exec 通道并返回错误。EOF 与退出码先后抵达时最多额外等待 200 毫秒，仍受总时限约束。
- `src/sftp.rs` 每个请求独立开 SFTP 会话。实现主目录探测、列目录、创建、删除、改名及双向传输。目录优先，名称排序忽略大小写。递归删除按后序遍历处理，符号链接只解除链接。传输按 32 KiB 分块，进度在开始、每增加至少 64 KiB 或 1% 以及完成时发送。下载和上传都先写同目录临时文件，成功关闭后再替换目标。上传先尝试服务端重命名覆盖，失败时暂存原目标并在替换失败时恢复，错误路径尽力清理临时文件。
- `src/connection.rs` 将 Shell 任务纳入 JoinSet 类型标记。Shell 正在打开、存活或等待收尾时重复 OpenShell 会发非致命错误，旧任务完成后才接受新的 Shell。
- `tests/loopback.rs`、`tests/support/mod.rs`、`tests/support/sftp.rs` 使用临时回环端口和内存 SFTP 文件树。新增覆盖重复 Shell、EOF 先于退出码、Exec 输出上限后复用连接、上传覆盖旧文件和失败上传保留旧文件。所有测试密钥由库在运行时随机生成。加密私钥登录仅使用测试临时目录，测试结束自动清理。
- `.gitignore` 仅忽略本 crate 的 `/target/`。没有修改工作区根文件或其他 crate，没有执行 Git 写入。

## 第二轮审查修复记录

2026-12-28 最终复核。公开命令、事件、字段和方法签名均未改变。本轮基线为 7 项单测、13 项回环、3 项示例测试。严格 Clippy 首次报出两处多余的可变引用和一处多余的返回语句，已修复。新增断言在旧实现中复现了根目录临时路径丢失前导斜杠，以及上传失败后同名目录被移走的问题。

| 范围 | 最终行为 | 验证 |
| --- | --- | --- |
| 上传写入与清理 | `src/sftp.rs` 在目标目录排他创建 `.fsupload-part-*`，保留根目录和相对路径。写入出错时也先等关闭请求完成，再尽力删除本次创建的临时文件。创建失败时不删除同名文件 | 路径单测覆盖根目录、相对路径、中文目录及无效目标。回环模拟写入失败和关闭失败，检查旧文件内容及目录中无上传残留 |
| 上传覆盖 | 优先使用服务端声明的 `posix-rename` 扩展。未声明时尝试普通重命名。仅遇到 SFTP 通用失败且 `lstat` 确认目标为普通文件或符号链接时才暂存旧目标。替换失败尝试恢复，恢复或清理备份失败时错误中包含备份路径 | `tests/support/sftp.rs` 默认与示例一样拒绝覆盖。回环另测允许直接覆盖、仅支持扩展覆盖、暂存后替换失败并恢复、同名目录保持原位 |
| Exec 输出 | `src/channels.rs` 按 stdout 和 stderr 合计的原始字节数计量。恰好 8 MiB 可成功。超出时尝试关闭该通道，`ExecResult.result` 返回 `Err("命令输出超过 8 MiB 上限，已终止")`，不返回截断文本，不保证远端进程已退出 | 回环覆盖恰好 8 MiB、额外 1 字节 stderr 触发超限，以及大量输出超限后在同一连接再次执行成功 |
| Shell 结束 | 收到 EOF 或 Close 后最多等 200 ms，读端先结束则提前收尾。`ShellClosed.reason` 有状态时为 `Some("Shell 退出码 N")`，有信号时包含信号名，无状态时为 `None`。打开或写入出错会先发非致命错误，关闭原因保留错误消息 | `tests/support/mod.rs` 先发 EOF 并返回，独立任务约 30 ms 后再发退出码。回环检查完整退出原因、仅 EOF 时关闭并可立即重开 |
| 重复打开 | `src/connection.rs` 按任务 ID 跟踪 Shell。重复 `OpenShell` 发 `Error { fatal: false, .. }`，原 Shell 继续工作。连接管理器先清空状态，再发 `ShellClosed`，避免立即重开时误报重复 | 回环验证重复请求、原 Shell 退出、关闭后重开与拒绝请求 |
| 主机记录锁 | `src/host_key.rs` 用 `PoisonError::into_inner` 取回互斥锁守卫，重新读取和校验记录 | 代码复核及主机策略测试通过，未人为触发锁中毒 |

### 第二轮最终验证

在 `crates/fs-ssh` 运行。构建、临时文件和离线 Cargo 缓存都位于本 crate 的 `target` 下。Cargo 每条命令超时 600000 ms，除格式检查外使用 `--locked` 保护工作区锁文件。测试密钥在运行时随机生成。

| 命令 | 最终结果 |
| --- | --- |
| `cargo test -p fs-ssh --locked` | 7 项单测、17 项回环全部通过，文档测试 0，失败 0，忽略 0 |
| `cargo test -p fs-ssh --example mock_server --locked` | 3 项通过，失败 0，忽略 0 |
| `cargo build -p fs-ssh --example mock_server --locked` | 通过 |
| `cargo fmt -p fs-ssh -- --check` | 已运行 `cargo fmt -p fs-ssh`，复查通过 |
| `cargo clippy -p fs-ssh --all-targets --locked -- -D warnings` | 通过，无警告 |
| `cargo test -p fs-ssh --locked --test loopback -- --test-threads=1` | 17 项再次通过，不重复计数 |
| `cargo run -p fs-ssh --locked --example mock_server -- --selftest` | 输出 `MOCK_SSH_SELFTEST_OK`，退出码 0 |

共 27 项不同测试通过。17 项回环由原 9 项、上次新增 4 项及本次新增 4 项组成。示例自测覆盖连接、Shell、模拟探测、SFTP 主目录与列表。上传覆盖和故障注入使用本机内存回环服务器，未连接外部 OpenSSH 主机。

**遗留限制**  `ShellData` 仍经无界事件队列发送，调用方长期不读时可能积压。普通 SFTP 的备份回退不是原子替换，原路径存在短暂空档。强制取消或断连可能留下临时文件或备份。未模拟网络中断、恢复原目标再次失败或清理备份失败。

## 依赖

`Cargo.toml` 声明与本次工作区实际解析结果如下。

| 依赖 | 声明 | 实测版本 | 特性 |
| --- | --- | --- | --- |
| russh | 0.67.1 | 0.67.1 | 关闭默认特性，启用 ring、flate2、cipher-aes-ctr、cipher-aes-gcm、kex-dh、kex-ecdh、key-ecdsa、key-rsa、key-encryption、hash-sha1 |
| russh-sftp | 4.0.0 | 4.0.0 | 默认 |
| tokio | 1 | 1.55.1 | rt-multi-thread、macros、sync、time、net、io-util、fs |
| thiserror | 2 | 2.0.27 | 默认 |
| tempfile | 3 | 3.27.0 | 默认，用于下载临时文件和测试 |
| rand | 0.10 | 0.10.5 | 默认，仅测试直接使用 |

通过 russh 的导出使用 ssh-key 0.7.1 的类型与指纹 API，删除原来的独立 ssh-key 0.6、base64、sha2、async-trait 声明。`cargo tree --locked -p fs-ssh` 确认使用 ring 0.17.14，本 crate 的依赖树没有 aws-lc-rs、OpenSSL、cmake 或 nasm，也没有依赖其他业务 crate。

## 首轮验证（历史结果）

在 `crates/fs-ssh` 设置指定工具路径，`CARGO_TARGET_DIR` 指向本目录的 `target`，`TEMP`、`TMP`、临时 `CARGO_HOME` 同样位于该目录下。网络超时配置为 600 秒。使用 `--locked` 防止写根锁文件。

首次工作区检查曾被 `fs-panels/Cargo.toml:12` 的语法错误阻塞。先在本 crate 的临时工作区直接引用源码确认依赖可编译，耗时 1 分 36 秒。后续工作区恢复，以下正式验证均在实际项目执行。

| 命令 | 结果 |
| --- | --- |
| `cargo check -p fs-ssh --locked` | 通过 |
| `cargo fmt -p fs-ssh -- --check` | 通过 |
| `cargo clippy -p fs-ssh --locked --all-targets -- -D warnings` | 通过，无警告 |
| `cargo test -p fs-ssh --locked` | 单测 7 通过，回环集成 9 通过，0 失败，0 忽略，文档测试 0 |
| `cargo test -p fs-ssh --locked --test loopback -- --test-threads=1` | 9 通过，0 失败，0 忽略 |

单测覆盖默认值与脱敏、主机文件生成和匹配、策略分支、路径与排序、进度阈值。回环测试覆盖认证成功与失败、指纹与主机变化、握手超时与取消、服务端断开、Shell 开关和重开、输入与调整窗口、并行 Exec 与 SFTP、请求被拒、目录递归操作、150123 字节双向传输、空文件和提前 EOF 时保护原文件。

另在临时验证工程 `target/verify` 运行 `cargo test --offline -p fs-ssh --test timeout`，1 通过，测试耗时 25.13 秒。服务器保持 Exec 通道不返回，客户端准时报告超时，同一连接随后成功执行第二条命令。该检查未计入常规 16 项测试。

## 已知限制

- 回环验证使用 russh 服务端和 Ed25519，未连接外部 OpenSSH 主机、未跑应用 UI，也未验证其他密钥算法的互操作性。探测命令在回环中按原文回显，未验证真实 Linux 主机上的指标内容。
- 按契约，`AcceptNew` 未指定文件时直接接受，不跨连接固定主机密钥。严格模式要求指定文件且有匹配记录。文件格式仅支持本项目的地址格式，进程间未加文件锁。
- SFTP 使用 UTF-8 文本路径。递归删除拒绝根目录、当前目录和含 `..` 的路径。上传和下载使用同目录临时文件，强制取消或异常断连时无法保证远端清理。下载无法取得大小时进度总量为 0。
- 每个请求占用独立通道，并发上限取决于服务器。事件队列仍是无界通道，ShellData 高速输出且调用方长期不轮询时可能积压。Exec 单命令输出已限制为 8 MiB，ShellData 的有界合并或背压留待后续设计。
- 当前项目路径的 Git 查询返回 `not a git repository`，没有可用的 Git 差异统计。

## 2026-12-28 本地演示 SSH 服务器

在工作区或本 crate 目录运行 `cargo run -p fs-ssh --example mock_server -- --port 2222`。默认仅监听 `127.0.0.1:2222`，用户名和密码均为 `demo`，Ctrl+C 退出。首行 `MOCK_SSH_LISTENING 127.0.0.1:<实际端口> user=demo pass=demo root=<目录>` 立即刷新到标准输出。位置参数 `0` 和 `--port 0` 均可分配临时端口。

- `examples/mock_server.rs` 负责命令行、监听、密码认证、每次启动生成的 Ed25519 主机密钥和通道分派。并发连接共享 SFTP 根目录与探测计数器。
- `examples/mock_server/commands.rs` 实现模拟 Shell、彩色列表、分包输入、Ctrl+C 和 Exec 探测。命令不会交给本机 Shell 执行。
- `examples/mock_server/sftp.rs` 将远端 `/` 映射到本地目录。默认使用系统临时目录下的 `fs-mock-sftp`，只补齐缺失的 `readme.txt`、`notes.md`、`projects/plan.txt` 和 `projects/hello.sh`。可以追加 `--root <dir>` 指定目录，新建或空目录会初始化样例，非空自定义目录保持原布局。
- `examples/mock_server/selftest.rs` 提供 `cargo run -p fs-ssh --example mock_server -- --selftest`。自测在同一进程内启动服务器，独立使用临时目录和随机端口，完成后断开连接并退出。
- 只增加示例代码和本记录，沿用已有依赖。公开 API、`src` 和 `tests` 未改动。

### 示例首次联调（历史结果）

构建和验证使用本 crate 的 `target`、临时目录及离线 Cargo 缓存。工作区命令加 `--locked`。

| 检查 | 结果 |
| --- | --- |
| `cargo build -p fs-ssh --example mock_server` | 成功 |
| `cargo test -p fs-ssh` | 7 项单测和 9 项回环集成测试通过，0 失败 |
| `cargo test -p fs-ssh --example mock_server` | 3 项通过，覆盖跨包 UTF-8、CRLF 与中断，SFTP 路径及句柄校验，真实客户端往返 |
| `cargo fmt -p fs-ssh -- --check` 和 `cargo clippy -p fs-ssh --all-targets -- -D warnings` | 均通过 |
| `--selftest` | `MOCK_SSH_SELFTEST_OK connected shell prompt resize ansi-ls probe sftp-home sftp-list disconnected` |

使用 PowerShell `Start-Process` 分别重定向标准输出和错误输出，等待就绪行后由临时客户端通过 `fs_ssh::connect` 访问独立进程。最终完整联调监听 `127.0.0.1:51485`，另测默认端口 2222、位置参数 0、带空格的目录、非空自定义目录和默认目录保留已有文件。

- TCP 读到 SSH 标识后提前断开，错误用户名和错误密码均被拒绝，后续合法连接正常。8 个附加客户端并发执行 Exec 及 SFTP 列表，断开后原连接仍可执行命令。测试故意断连时标准错误记录了 `Disconnected` 和 `early eof`。
- 直接引用 `fs-core/src/metrics.rs` 的 `parse_probe` 和 `CpuTimes::usage_between` 解析 33 次采样，相邻 CPU 使用率为 7.5% 至 82.5%。内存总量 16 GiB，两个网卡的收发量和运行时间递增，两个挂载点、负载、主机名与内核字段通过断言。
- 跨客户端上传和下载 150123 字节，逐字节一致。中文目录、改名、删除文件、129 项分页列目录及递归删除通过。12 个涉及上级目录、反斜杠、盘符、数据流、Windows 目录联接或根目录改名的请求均被拒绝。
- 终端向服务器进程发送 Ctrl+C 后确认退出。各次后台验证均关闭进程，最终本构建运行中的示例进程数为 0。

### 使用边界

- 主机密钥只在进程存活期间有效。`fs-app` 会保存已知主机指纹，重启后复用相同地址及端口可能触发主机密钥变化提示。反复联调可用 `--port 0` 取得新端口。
- 仅供可信本机演示。Shell 列表、日期及指标均为模拟数据，Shell 列表不随 SFTP 文件变化。SFTP 写入和删除会实际修改指定目录，拒绝 `..`、符号链接和 Windows 重解析点，不支持链接创建及权限修改。目录应由本机可信用户控制，未隔离其他本地进程并发替换文件或目录的行为。
- 本轮通过 Windows 回环连接验证，未启动 `fs-app` 图形界面，未连接外网 SSH 主机。
