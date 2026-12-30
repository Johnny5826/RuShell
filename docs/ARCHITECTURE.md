# RuShell 桌面端架构

## 模块

| 模块 | 责任 |
| --- | --- |
| `fs-core` | 路径、配置、会话和文件夹持久化、主题、探针解析和指标计算 |
| `fs-term` | 终端状态、滚动历史、选区文本、字符编码和按键编码 |
| `fs-security` | Windows DPAPI 和 macOS 钥匙串的 `SecretStore`，以会话 ID 区分密码与私钥口令 |
| `fs-ssh` | Tokio 运行时、SSH 身份认证和主机密钥、PTY、Exec、SFTP 通道 |
| `fs-panels` | GPUI 实体 `TerminalView`、`FileManagerView`、`MonitorSidebar`、`MonitorPanel`，向父视图发送事件 |
| `fs-ui-kit` | GPUI 共享控件、颜色、字体、图标缓存与 `RenderImage` 通道转换 |
| `fs-app` | 启动、标签生命周期、异步事件泵、命令分发、布局、对话框与演示数据 |
| `fs-setup` | Windows 当前用户安装器、中文向导、静默安装与卸载、文件清单、快捷方式和卸载注册表项 |

## GPUI 0.3 渲染与状态

`main.rs` 加载会话与配置，调用 `gpui_platform::application` 创建应用，在打开窗口前执行 `fs_ui_kit::init`。Windows 通过 DirectWrite 渲染 Microsoft YaHei UI，终端使用随附 TTF，默认 DejaVu Sans Mono。图标按文件名解码并缓存，图标和终端背景在提交 GPUI 前统一从 RGBA 转为 BGRA。

`view.rs` 中的根实体 `AppView` 持有 `RuShellApp` 模型、焦点、输入框和拖动状态。`layout.rs` 组合面板，`sessions.rs` 处理树搜索、快捷命令和快速连接。`forms.rs` 将 `TextInput` 的 Changed、Submit、Cancel 事件映射到模型。单行控件通过 `EntityInputHandler` 接受 IME 组合输入，处理 UTF-16 到 UTF-8 的索引转换。密码框单独映射掩码位置并禁止剪切、复制。控件按键限定在 TextInput 上下文。根视图捕获标签快捷键，普通按键交给焦点实体。

`TitlebarOptions.title` 固定为 `RuShell`。顶栏的设置按钮通过 `IconCache` 读取 `gear.png`，缺失时显示齿轮字符。设置页在数据目录下方显示 `CARGO_PKG_VERSION`。当前字体按钮和 `Picker::Font` 共用 `font_display_name`，去掉 `.ttf` 后缀并保留字重信息。选中状态、配置写入与字体加载均使用原文件名。

`dialogs.rs` 将遮罩、居中卡片和选择列表放在主布局之上，使用鼠标遮挡和独立焦点顺序。切换协议由 `credentials.rs` 保存每个协议的草稿，提交时校验地址、端口、私钥和分辨率。只有保存成功才执行后续连接和旧凭据清理。`demo.rs` 仅在离线演示标签上模拟本地回显，另开的真实 SSH 会话仍走网络后端。

快速连接页的固定表头包含左侧「快速连接」和右侧「新增连接」。`sessions.rs` 将会话按 `access_time` 降序排列，列表可滚动，单击更新 `selected`，双击连接。侧栏工具仅提供新建会话、新建文件夹和刷新。`open_quick_dialog` 重置当前快速标签的 `drafts` 条目，只有 `quick_dialog && quick_open()` 时「新增连接」才参与模态处理。新增和编辑共用 `connection_form`，输入事件分别写入当前草稿和 `editor`。校验失败时错误留在表单内。SSH 密码提示优先显示，取消提示会恢复原草稿。取消新增、切换或移除标签时丢弃本次表单，SSH 和 RDP 进入连接标签时由 `activate` 清除弹窗状态并移除当前草稿。

`panels.rs` 按 SSH 标签创建实体，将 `Subscription` 与面板一起保存在标签上。重连替换标签对象时旧订阅随之释放。文件管理器只应用待处理的远程数据和传输更新，本地浏览和选择由文件视图维护。监控侧栏消费采样，详情面板读取同一批采样的结果。命令、复制和系统信息通过 `SidebarAction` 返回主窗口。

## Windows 分发与卸载

`scripts/build_installer.ps1` 先构建 release 客户端，将其改名为 `RuShell.exe`，连同 `assets/` 和 README 放在 `dist/payload-0.2.0/`，再构建 `fs-setup`，输出 `dist\RuShell-Setup-0.2.0.exe`。两个 crate 的 `build.rs` 共用 `scripts/windows_resource.rs`，通过 winresource 调用 GNU windres，嵌入多尺寸 ICO 和版本信息。`gpui_platform` 提供 asInvoker 清单。安装器自身可直接作为卸载程序。

### 负载

`fs-setup/build.rs` 监听 `FS_SETUP_PAYLOAD_DIR` 和对应目录，未指定环境变量时读取 `../../dist/payload`。本地脚本按版本暂存到 `dist/payload-0.2.0` 并显式传入其路径。文件按相对路径排序，编码到 `OUT_DIR/payload.bin`，由 `include_bytes!` 编进二进制。没有暂存目录时仍生成空包，便于干净检出后编译和测试。运行时若缺少有效的 `RuShell.exe`，会在创建目录前报告重建方法。

所有整数均为小端。头部包含 ASCII 标识 `FSRUSTPAY1` 和 u32 文件数。每条记录依次存储 u32 路径字节数、UTF-8 相对路径、u64 原长、u8 压缩标志、u64 存储长度及内容。标志 0 表示原样存储，1 表示原始 Deflate 流。只有压缩后更小才使用 Deflate。编码器和解码器共享路径校验，拒绝绝对路径、空段、父目录、保留设备名、非法字符、大小写重名和文件与目录冲突。解码器还检查边界、压缩标志和解压长度。

### 安装与卸载

- `options.rs` 解析参数和校验本地绝对路径。`main.rs` 根据文件名、`--uninstall` 和 `--silent` 分流。`gui.rs` 在后台线程调用 `engine::execute`，通过通道回传进度和结果。静默模式直接调用同一函数。
- 默认在 `%LOCALAPPDATA%\Programs\RuShell` 安装。安装会检查可写性、路径别名和重解析点。每个文件先写到同目录临时文件，再原子替换。安装器复制为 `uninstall.exe`，`install.json` 保存产品名、版本、本地安装时间和负载文件列表。覆盖安装会保留用户添加的文件。逐文件替换不提供整次安装的事务回滚。
- `integration.rs` 通过 winreg 写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RuShell`，记录普通和静默卸载命令、版本、图标、大小和日期。快捷方式脚本通过 Windows 已知文件夹定位桌面和开始菜单，使用 WScript.Shell 创建 `RuShell.lnk`。隐藏的 Windows PowerShell 子进程通过环境变量读取路径，脚本不拼接用户输入。链接冲突或创建失败会报告警告。
- 卸载依次使用显式目录、含客户端或清单的当前可执行文件目录、HKCU 安装位置和默认目录。安装清单须与内嵌文件列表一致，删除路径只来自内嵌列表。清单缺失时需要安装位置和两份可执行文件同时匹配。卸载只移除指向本次安装的快捷方式与对应注册项，并从下往上删除空目录。
- 正在运行的卸载器通过 `cleanup.ps1` 等待父进程退出，随后只删除 `uninstall.exe` 和空安装目录。若检测到重新安装的清单则跳过。用户数据默认保留。显式清理会检查与安装目录的重叠，自定义数据目录须含 `.rushell-data` 标记，避免误删无关文件夹。

## 协议分流

`fs-core/src/session.rs` 保留旧版兼容拼写 `conection_type`。缺省为 `CONNECTION_SSH = 100`，`new_rdp` 初始化 `CONNECTION_RDP = 101` 的桌面参数。`Form::switch_type` 用 `ProtocolSnapshot` 分别保留两种协议的端口、认证信息、终端编码和桌面参数。首次切到 RDP 时禁用驱动器重定向，编辑已有 RDP 会话保留原值。快速连接和编辑器共用 `Form::finish`，只对非全屏自定义尺寸校验宽高。`valid_endpoint` 拒绝在主机栏嵌入端口，允许带或不带方括号的 IPv6 地址。

会话树、快速列表和普通重连进入 `connect_session`。这里先调用 `is_rdp()`，识别到 101 就转交 `connect_rdp` 并返回，避免触发 SSH 密码弹窗、私钥补填及网络后端。

## 凭据与授权

`RuShellApp` 持有 `Box<dyn SecretStore>`。启动、刷新、切换数据目录时执行 `migrate_legacy_credentials`。历史 `fsv1:` 仅用于兼容读取，迁移按字段处理，写入成功才移除旧值，失败保留并警告。未知密文不发给服务器。会话存储 `credential_stored`、`passphrase_stored` 两个布尔标记，系统键为 `session.{id}.password` 与 `session.{id}.passphrase`。

`Form::finish` 校验表单，`save_form_credentials` 写系统存储后再更新会话，失败尝试逆序回滚。协议切换时隔离认证输入。临时 SSH 密码直接进入 `SshAuth`。表单和 RDP 授权请求尽力清理输入缓冲，无法保证清零所有 GPUI、输入法或系统副本。测试使用 `MemorySecretStore`。

## Windows 远程桌面生命周期

`request_rdp_connection` 只在启用自动登录时取密码。自动登录和驱动器重定向均默认关闭。开启重定向或有可用自动登录密码时创建 `PendingRdp`，取消不会启动进程。一次性授权不会写入 TERMSRV，连接文件要求输入凭据。明确授权后才会把该次的密码交给 Windows。演示跳过授权和系统凭据操作。

1. `fs-app/src/rdp.rs` 校验端点，在同一标签 ID 下用 `TerminalTab.rdp: Option<RdpTab>` 存储启动时的会话快照、文件路径、凭据说明、时间、错误及进程句柄。初始状态为 `Ready` 和 `Connecting`。
2. `rdp_file_text` 从白名单字段生成 CRLF 文本。主机、用户名移除控制字符，IPv6 端点加方括号。宽高先处理非正值，再限制到合法区间。`accelerate` 同时控制 `networkautodetect` 和 `bandwidthautodetect`，开启写 1，关闭写 0。`rdp_file_bytes` 编码为带 BOM 的 UTF-16LE。文件名只接受 ASCII 字母、数字、下划线和连字符，并规避 Windows 设备名。目录经过规范化检查，`tempfile` 在目标目录原子替换文件。
3. `CredentialStore` 隔离系统凭据写入与删除。`rdp/windows.rs` 按 `wincred.h` 的 C 布局绑定 `Advapi32!CredWriteW` 与 `CredDeleteW`。写入使用 `CRED_TYPE_GENERIC` 和 `CRED_PERSIST_LOCAL_MACHINE`。目标为 `TERMSRV/<host>`，端口非 3389 时追加带端口的目标。密码缓冲区使用 UTF-16LE，长度按字节计算，不计终止符。自动登录关闭或无可用密码时，连接不会修改已有 Windows 凭据。`save_editor` 在保存成功后才清理旧目标，适用于关闭自动登录、切走 RDP、更换主机或端口、修改用户名且未输入新密码。删除时忽略 `ERROR_NOT_FOUND`，其他失败提示用户。命令行、连接文件和状态文本均不包含密码。
4. `SystemRdpLauncher` 通过 `RdpLauncher` 启动 `mstsc.exe` 并返回 `RdpChild`。`mstsc_command` 从 `Path::as_os_str` 取得文件路径，以单个 `OsString` 参数传递，避免有损字符转换。成功转为 `Running` 和 `Connected`，只表示本机客户端进程启动。文件或启动失败转为 `Failed` 和 `Error`。最近访问时间从已保存记录更新，避免持久化单次连接密码。
5. `pump_events` 对前后台 RDP 标签调用 `try_wait`。根实体在只有真实 RDP 子进程需要检测、且没有更高频 SSH 或背景解码工作时约每 200 ms 调度一次轮询。查询失败时保留句柄并设置 `wait_error`，下次查询仍在运行时清除错误，恢复 `Running` 和 `Connected`。进程退出后释放句柄，转为 `Exited(code)` 和 `Disconnected`。关闭失败保留标签供重试，`RdpTab::drop` 兜底终止进程。正常退出复用移除标签逻辑。关闭或替换标签、删除会话时，`cleanup_rdp_file` 确认没有其他标签使用该路径后再尝试删除启动文件。
6. `rdp/page.rs` 展示启动时的设置。重新启动会先关闭原进程，按最新保存的配置重建标签。另存直接按最新保存的配置写入 `downloads/` 并避开重名。两者在没有保存记录时都使用启动快照。`layout.rs` 在 RDP 标签隐藏监控、命令栏、文件面板和 SSH 横幅。输入与广播跳过该标签，不发送探针或 SFTP 请求。
7. `--demo-rdp` 和 `--demo-rdp-edit` 仅标记启动标签的 `TerminalTab.demo`，标题和摘要均显示「演示模式」。演示重启沿用模拟启动器，`edit_rdp_tab` 将演示状态传给编辑表单，避免保存时删除真实凭据。窗口中另开的普通会话仍使用系统启动器、凭据存储和访问时间更新。未指定 `--data-dir` 或 `RUSHELL_DATA_DIR` 时，RDP 演示使用系统临时目录中的独立子目录。

## SSH 连接的生命周期

`host_key_policy` 映射为 `Ask`（默认）、`Strict` 或 `AcceptNew`。后端通过 `HostKeyUnknown` 提供指纹，事件泵按标签 ID 将请求排进 `pending_host_keys`。弹窗优先展示队首，接受或拒绝通过 `HostKeyDecision` 发送，只有记住且接受时写入 `known_hosts`。断开或替换标签清理对应请求。后台标签继续轮询。管理界面按主机、端口、算法和指纹精确删除。

1. `connect_session` 校验地址与端口。密码认证缺少可用密码时打开输入框，私钥认证缺少路径时打开编辑器。参数通过 `fs_ssh::connect` 交给后台任务，标签保持连接中。
2. `pump_events` 逐个轮询活动及后台标签。每次轮询每个标签最多取 256 个事件。根实体通过 `cx.spawn` 调度，存在 SSH 连接（包括文件传输）或背景解码时约每 40 ms 轮询，只有真实 RDP 子进程需要检测时约每 200 ms 轮询，均无活动时每 220 ms 检查配置和提示到期时间。数据变化时才通过 `cx.notify()` 安排重绘。收到 `Connected` 后以当前网格大小和 `xterm-256color` 发送单次 `OpenShell`，由 `shell_requested` 防止重复请求。
3. `ShellOpened` 才把标签改为已连接，同时发出 `SftpHome` 和首个监控 `Exec`。后端对 `ShellData` 使用 4 MiB 字节预算，接收事件时释放额度。数据在两次刷新之间合并，再交给 `TerminalView::feed`。`TerminalEvent::Input` 发送字节，`TerminalEvent::Resize` 更新网格并通知后端。聚焦的终端处理复制和粘贴。
4. 每个标签共享递增的请求号分配器，分别跟踪探针、目录查询和传输请求。监控通过 `Instant` 控制间隔，`probe_req` 有值时禁止再次发送。后端对 Exec 实施 25 秒超时。匹配的结果抵达后清除在途标记，将下一次请求安排在两秒后。成功时解析快照，设置主机地址和连接标记，由 `MonitorData::update` 计算相邻样本的 CPU 和网络速率。
5. `ShellClosed`、`Disconnected` 和致命错误释放句柄、重置监控采样及传输状态，保留命令历史、标签和原因。重连在原标签 ID 上重建终端、文件管理器、连接和请求计数。连接失败不会自动反复登录。

## 文件与命令

`files.rs` 将 `FileAction` 转换为后端命令。Home 先更新当前目录，再列出内容。列表按请求号匹配，旧响应不会覆盖新目录。新建、删除、重命名或上传成功后重查目录，已有目录查询时合并刷新。下载前创建本地目录，上传前重新列出远端目标目录。`transfer_conflict_policy` 默认按 `name (1).ext`、`name (2).ext` 递增。`ask` 保留原请求等待确认，`overwrite` 明确允许替换。下载先写同目录临时文件，在禁止覆盖时用 `persist_noclobber` 发布。远端列表查询与提交之间存在并发窗口。失败时关联请求 ID，按时间倒序原子保存最近 50 条到 `transfers.json`。进度只更新对应传输，上传和下载完成后重置进度并刷新本地列表。

命令栏以各终端的编码生成字节，广播只面向已连接的终端。双击快捷命令和点击监控栏的历史命令时向当前终端发送并附加回车。命令栏及快捷发送成功后更新各监控侧栏的历史并保存配置。终端逐键输入不进入应用命令历史。

关闭 `save_command_history` 会清除配置、所有标签和空闲监控栏中的历史。含 `{input}` 的快捷命令在运行时一次替换全部占位符，仅发往当前标签，跳过历史写入。参数本身不进入配置，远端仍可能记录。

## 窗口和布局

先绘制 36 点顶部栏和 22 点状态栏，再安排会话树和监控侧栏。会话树默认隐藏，展开宽度约 230 点。监控栏默认约 197 点，可在 160 到 320 点之间拖动。命令栏固定在右侧底部，其上方是默认 250 点的可拖动面板。最后由中央面板独占剩余空间。GPUI 的 flex 布局为终端分配剩余空间，分隔条按鼠标位移调整宽高。快速连接页替换右侧整块区域。

窗口默认 1550 × 830，最小 1024 × 640，单位为逻辑点。初始化时从 `cx.displays()` 枚举显示器，位置越界时回退到居中。`observe_window_bounds` 记录正常窗口尺寸、位置及最大化标记。`on_window_should_close` 处理关闭确认并清理连接，应用退出时再检查清理状态。面板和外观设置变更后节流保存，退出时再保存。主题按名称匹配，缺失时回退到 Default。背景图采用单个后台解码任务，复用源图，按模糊级别降采样并应用遮罩。只有 UI 线程上传纹理，失败时继续使用主题色。轮询有 SSH 连接（包括文件传输）或背景解码时约 40 ms。只有真实 RDP 子进程需要检测时约 200 ms，演示 RDP 不参与真实轮询。无活动时使用约 220 ms 的低频唤醒。

## 数据边界

`AppPaths::resolve` 将系统应用数据目录下的 `rushell` 固定为 `anchor_dir`（Windows 为 `%APPDATA%\rushell`，系统目录不可用时回退到当前目录下的 `data`）。依次查找 `--data-dir`、非空 `RUSHELL_DATA_DIR`、锚点中的 `data-location.txt`、锚点本身。指针为 UTF-8 纯文本，去除首尾空白后仅接受绝对路径。启动时不自动迁移旧数据。资源目录按可执行文件旁的 `assets/`、`RUSHELL_ASSETS_DIR`、工作区资源目录、当前目录的 `assets/` 顺序查找。`AppPaths::rebase` 保留锚点、指针和资源目录，按新根目录计算配置、会话、主机密钥及下载路径。

### 运行中切换目录

1. `dialogs.rs` 在设置页提供路径复制、更改和恢复默认。Windows 使用 `rfd` 的异步单选文件夹窗口，以当前根目录为起点。GPUI 0.3 的 `PathPromptOptions` 没有起始目录参数，其他平台使用 GPUI 的目录选择接口。选择后通过 `request_data_dir` 打开模态确认框。恢复默认使用同一流程，目标为锚点。取消不创建目标目录。`--demo-view data-dir` 展示独立示例，提交示例时跳过实际切换。
2. `data_dir.rs` 在选择和提交时都校验路径，解析已存在的父目录，拒绝相同目录、当前根目录的子目录、磁盘根和 Windows 系统目录。非空 `secrets/`、`config.json` 或 `conn/` 下的 `folder.json`、`*_connect_config.json` 表明目标已有数据，直接加载且不提供迁移选项。
3. `switch_data_dir` 检查目标和 `conn/` 可写。选择迁移时保留原文件，递归复制会话、`rdp/` 下的 `.rdp` 文件、`known_hosts`、`secrets/` 和 `transfers.json`，同名文件跳过。`ensure_dirs` 确保 `.rushell-data` 标记存在。新根目录重新初始化系统存储，Windows 读取复制的 DPAPI 密文，macOS 按原键访问钥匙串。配置包含待保存的设置，原默认下载路径调整为新根目录下的 `downloads/`，单独设置的下载路径保留。不复制下载内容和私钥。空目录未选择迁移时立即保存初始配置。
4. 提交前检查配置可读、下载目录可用并加载 `SessionStore`。最后通过同目录临时文件、同步和原子重命名写入指针，回到锚点时删除指针。失败保留当前内存状态和原指针，目标可能留有已经复制的文件。已有配置解析失败时中止切换，避免写回默认值。
5. 成功后替换路径、配置和会话库，复用启动时的 `apply_settings` 更新主题、字体、背景、遮罩、面板和历史，重置选择、搜索和快速连接草稿。`sync_panels` 在下次渲染应用终端样式。运行中的标签、子进程及本地文件面板路径保持不变。关闭标签时仅清理当前数据目录内的 RDP 启动文件。

卸载器的 `--purge-data` 清理范围为默认目录或由环境变量指定且带 `.rushell-data` 标记的目录，不跟随指针清理其他自定义文件夹。

`SessionConfig` 和 `FolderConfig` 通过 `parent_id` 组织。新根节点使用 `"root"`，树查询兼容旧的空字符串。`extra` 保存未建模字段，复制会话会分配新 ID。`private_key_path` 只保存私钥路径，复制会话时凭据同步到新 ID，删除文件夹递归清理所属会话凭据。`layout.extra` 保存 `sessions_width`、`show_bottom`，全局 `extra` 保存 `bg_shade`。

## 界面与验证

[演示终端](screenshots/demo.png) · [快速连接](screenshots/quick_connect.png) · [新增连接](screenshots/quick_connect_dialog.png) · [会话树](screenshots/sessions.png) · [设置](../crates/fs-app/screenshots/settings.png) · [更改数据目录](../crates/fs-app/screenshots/data_dir_dialog.png) · [编辑会话](screenshots/editor.png)

[新增 Windows 远程连接](screenshots/quick_connect_dialog_rdp.png) · [远程桌面标签](screenshots/rdp.png) · [Windows 远程设置](screenshots/rdp_editor.png)

`rdp/tests.rs` 覆盖文件内容、编码、路径与目标名称。`tests/rdp.rs` 用模拟启动器、可控子进程和记录型凭据存储验证旧版会话读取、认证分支、进程清理和混合标签。导出测试验证另存文件采用最新保存的设置，关闭标签后保留导出副本。

`fs-app/src/tests.rs` 使用独立临时目录覆盖表单、布局边界、配置读写、字体显示名、命令、演示和事件分发。`fs-ui-kit` 测试掩码、单行粘贴和图标缓存。界面验收用独立数据目录、`--demo-view` 和真实 Windows 窗口截取 [密码提示](../crates/fs-app/screenshots/password_prompt.png) 等页面。[SSH 回环](screenshots/ssh_loopback.png)使用 `--demo-connect` 连接 `127.0.0.1:2222`。`ssh_loopback` 需要本地 mock 服务，单独运行以避免普通单测访问网络。启动和测试命令见 [README](../README.md)，验收记录见 [WORKLOG](../crates/fs-app/WORKLOG.md)。
