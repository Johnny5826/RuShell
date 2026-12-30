# RuShell

RuShell 是用 Rust 和 GPUI 0.3 构建的远程连接客户端。它在同一窗口管理多标签 SSH 终端、SFTP 文件传输和 Linux 主机监控，也能通过 Windows 远程桌面（RDP）连接工作站。

启动后可双击最近使用的会话，或点右上角「新增连接」。窗口标题只显示 **RuShell**。点顶栏右侧的齿轮打开[设置](docs/screenshots/settings.png)，数据目录下方会显示当前版本（0.1.0）。

![RuShell 离线演示，左侧为主机监控，右侧为终端、文件管理和命令栏](docs/screenshots/demo.png)

## 下载与安装

在 [GitHub Releases](https://github.com/Johnny5826/RuShell/releases) 中找到 `v0.1.0`，按设备选择一个安装包，并下载同一版本的 `SHA256SUMS.txt`。完整文件名、校验方法和构建流程见[发布说明](docs/RELEASE.md)。

| 系统 | 设备 | 安装包后缀 |
| --- | --- | --- |
| Windows | Intel / AMD 64 位 | `-x64.exe` |
| Windows | Intel / AMD 32 位 | `-x86.exe` |
| Windows | ARM64 | `-arm64.exe` |
| macOS | Intel | `-macos-x64.dmg` |
| macOS | Apple 芯片 | `-macos-arm64.dmg` |

### macOS

打开 DMG，将 `RuShell.app` 拖到“应用程序”。应用仅有 ad-hoc 签名，未经 Apple 公证。核对下载来源和 SHA-256 后，首次启动可右键点按应用并选择“打开”。如系统仍阻止启动，可在“系统设置 → 隐私与安全性”中选择“仍要打开”。

### Windows

双击下载的安装器，例如 `RuShell-Setup-0.1.0-x64.exe`。安装范围是当前 Windows 用户，无需管理员权限。安装器未签名，SmartScreen 可能提示未知发布者。请先确认来源并核对 SHA-256。

1. 在[安装向导](docs/screenshots/installer.png)中确认目录，默认是 `%LOCALAPPDATA%\Programs\RuShell`。点击「选择路径」选择任意可写目录（也可直接输入路径）。
2. 选择是否在桌面和开始菜单创建 `RuShell.lnk`，点击「开始安装」。主程序名为 `RuShell.exe`。覆盖安装前请先退出客户端。
3. [安装完成](docs/screenshots/installer_done.png)后点击「完成」。默认启动客户端，可取消勾选「运行 RuShell」。

在 Windows「设置 → 应用 → 已安装的应用」中找到 **RuShell 0.1.0**，或双击安装目录内的 `uninstall.exe`，即可[确认卸载](docs/screenshots/uninstaller.png)。卸载入口写在 `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RuShell`。退出[完成页](docs/screenshots/uninstaller_done.png)后，卸载器自动清理自身和空目录。自行添加的文件会保留。

**默认保留会话、配置和下载。** 只有选中「同时删除用户数据」或指定 `--purge-data` 才会清理默认目录 `%APPDATA%\rushell` 或当前 `RUSHELL_DATA_DIR` 指向的目录。删除不可撤销。卸载器不会跟随 `data-location.txt` 到其他文件夹。只在设置中选择或通过 `--data-dir` 指定的其他目录，以及目录外的下载，需手动清理。

#### 静默安装和卸载

| 参数 | 作用 |
| --- | --- |
| `--silent` | 不显示向导。成功退出码为 0，失败为非 0。标准输出列出路径，错误和警告写入标准错误。 |
| `--dir <路径>` | 指定安装或卸载目录。可用带引号的绝对路径，支持 `%LOCALAPPDATA%` 等环境变量。 |
| `--no-desktop`、`--no-start-menu` | 分别跳过桌面、开始菜单快捷方式。快捷方式创建失败时安装仍可完成。 |
| `--run`、`--no-run` | 安装后启动或不启动。静默安装默认不启动。 |
| `--uninstall` | 切换到卸载模式。运行 `uninstall.exe` 会自动进入此模式。 |
| `--purge-data` | 仅用于卸载，同时删除用户数据。 |
| `--help`、`--version` | 显示帮助、版本并退出。 |

在 PowerShell 中可用 `Start-Process` 等待 GUI 子系统的程序结束并读取退出码。以下两条命令分别演示本地打包后的默认目录安装和卸载，按需单独运行。使用 Release 安装器时请换成下载文件的路径。

```powershell
(Start-Process '.\dist\RuShell-Setup-0.1.0.exe' -ArgumentList '--silent --no-run' -PassThru -Wait).ExitCode
(Start-Process "$env:LOCALAPPDATA\Programs\RuShell\uninstall.exe" -ArgumentList '--uninstall --silent' -PassThru -Wait).ExitCode
```

## 从源码构建

以下 PowerShell 命令在项目根目录执行，适用于已安装 Rust GNU 工具链和 w64devkit 的 Windows 开发机。首次编译 GPUI 的 Direct3D 11 渲染器需要预编译着色器，或 Windows SDK 中的 `fxc.exe`。项目通过 `.cargo/config.toml` 将 `GPUI_SHADERS_DIR` 指向 `third_party/gpui-shaders`。

运行 `.\scripts\build_installer.ps1` 可重建单文件安装器。脚本使用 `windres.exe` 嵌入图标和版本资源，重新暂存 `dist\payload`，将安装器输出到 `dist` 并显示字节数和 SHA256。更换 `assets/images/logo.png` 后可用 `.\scripts\make_icon.ps1` 重新生成多尺寸 ICO。仅在没有现有安装的专用 Windows 测试账户中运行 `.\scripts\test_installer.ps1`，该脚本会真实创建并清理当前用户的快捷方式和注册表卸载项。

开发调试时可以直接启动客户端。

```powershell
Set-Location 'F:\WorkSpace\RuShell'
$env:Path = "$env:USERPROFILE\.cargo\bin;C:\tools\w64devkit\w64devkit\bin;E:\Git\bin;" + $env:Path
$env:CARGO_TARGET_DIR = 'F:\WorkSpace\RuShell\crates\fs-app\target'
$env:CARGO_HTTP_TIMEOUT = '600'
cargo build --locked -p fs-app
cargo test --workspace --locked
$app = Join-Path $env:CARGO_TARGET_DIR 'debug\fs-app.exe'
& $app --demo --data-dir "$env:CARGO_TARGET_DIR\demo-data"
```

去掉 `--demo` 后，启动时默认显示快速连接列表。点击右上角「新增连接」打开表单。指定 `--data-dir` 可以隔离配置、会话、主机密钥记录和默认下载目录。`--help` 列出参数。分发时请把 `assets` 放在可执行文件旁。开发时若该目录不存在，可通过 `RUSHELL_ASSETS_DIR` 指定其他资源目录。

## 界面和操作

| 页面 | 操作 |
| --- | --- |
| [快速连接](docs/screenshots/quick_connect.png) | 新标签页默认只显示已保存的连接，最近访问的排在前面。单击选中，双击连接。表头左侧显示「快速连接」，右侧的「新增连接」打开表单。 |
| [新增连接](docs/screenshots/quick_connect_dialog.png) | 选择 SSH 或 Windows 远程，填写主机、端口和用户名。勾选「记住密码」会保存会话。点击「连接」或按 Enter 提交，点击「取消」、右上角 × 或按 Esc 放弃本次填写。SSH 支持密码和私钥。密码认证留空时会弹出[密码提示](docs/screenshots/password_prompt.png)，沿用「记住密码」的选择，取消提示可回到原表单。 |
| [会话管理](docs/screenshots/sessions.png) | 点击左上角文件夹打开会话树，工具栏可新建会话、新建文件夹或刷新列表。按名称、主机、用户或文件夹搜索。右键可新建子项、编辑、复制会话或确认删除。 |
| [会话编辑](docs/screenshots/editor.png) | 默认使用 SSH，可切换到 [Windows 远程设置](docs/screenshots/rdp_editor.png)。SSH 支持私钥路径和口令、终端编码与备注。密码或口令留空保留原值。SSH 连接时如提示缺少私钥路径，补填并保存后会继续原来的连接或重连。 |
| [设置](docs/screenshots/settings.png) | 点顶栏齿轮，可选 124 个主题、22 款等宽字体和 5 张背景图，调整字号、模糊度、遮罩、面板和关闭确认。字体名称省略 `.ttf` 扩展名。设置自动保存。数据目录一行可复制当前路径、[更改文件夹](docs/screenshots/data_dir_dialog.png)或恢复默认。 |
| 终端和命令 | 命令栏可以发送到当前或所有已连接的终端，自动跳过 RDP 标签。没有终端接收时保留输入。会话树下方可按组维护快捷命令，双击发送。监控栏的命令页可重发历史命令。 |
| 文件和监控 | 下方切换文件管理和服务器监控。支持单文件上传下载、建目录、重命名和删除。拖动分隔条调整宽高。左侧可复制地址、查看系统信息。 |

`--demo` 在本地生成彩色终端、64 个监控采样点及远程文件示例。支持 `help`、`echo`、`ls`、`pwd`、`uname -a`、`df -h`、`clear` 和 `exit`。演示终端不执行系统命令或远程文件操作。截图采用独立的合成会话和本地文件，普通空目录启动不会自动写入这些示例会话。

### 指定演示页面

`--demo-view` 可选 `quick`、`quick-new`、`sessions`、`settings`、`data-dir`、`editor`、`password`、`rdp`、`rdp-edit`、`monitor`、`files`。`data-dir` 展示[更改数据目录](docs/screenshots/data_dir_dialog.png)确认框，点击示例中的「更改」不会切换目录。`quick` 展示快速连接列表，`quick-new` 在列表上打开「新增连接」弹窗，默认选择 SSH。两个快速连接视图、会话树、编辑器和密码提示都会在空会话库中添加示例记录。未指定 `--data-dir` 或 `RUSHELL_DATA_DIR` 时，`--demo-view`、`--demo-connect` 与 RDP 演示使用独立临时目录。单独使用 `--demo` 时沿用常规数据目录。

```powershell
& $app --demo-view quick
& $app --demo-view quick-new
& $app --demo-view sessions
& $app --demo-view settings
& $app --demo-view data-dir
& $app --demo-view monitor
```

## Windows 远程（RDP）

在快速连接列表右上角点击「新增连接」，在弹窗中选择[「Windows 远程」](docs/screenshots/quick_connect_dialog_rdp.png)，填写主机、端口和用户名，点击「连接」。密码可留空。默认关闭驱动器重定向，开启自动登录。

要设置分辨率等选项，点击左上角文件夹，在会话栏点击电脑图标新建，或右键已有会话选择「编辑」。在名称下方把「连接类型」切换为「Windows 远程」，填写主机并保存。双击会话即可打开。

读取旧版数据时按兼容字段 `conection_type` 识别协议。值 `101` 的会话在树、快速列表和标签栏中显示 **RDP** 标记，值 `100` 或缺少此字段时使用 SSH。同一表单分别保留 SSH 和 RDP 的认证信息、端口及协议设置。首次切换时不会带入另一协议的密码和私钥，默认端口在 22 与 3389 之间切换，自定义端口保留。切回时恢复该协议上次填写的设置。

| Windows 远程设置 | 默认值与作用 |
| --- | --- |
| 主机、端口、用户名 | 主机和端口分开填，默认端口 3389。IPv6 可带或不带方括号，生成连接文件时自动补齐。用户名支持 `DOMAIN\user`、`user@domain` 和中文。 |
| 密码 | 可选。编辑同一协议的会话时，留空保留原值。没有可用密码时由 Windows 按需提示输入。旧版密码密文不会交给 Windows，要启用自动登录需重新输入并保存。 |
| 分辨率、全屏显示 | 默认 1920 × 1080。仅在非全屏且勾选「自定义」时校验宽 640–7680、高 480–4320。全屏或取消自定义后，停用的输入框不会阻止保存。 |
| 允许驱动器重定向 | 快速连接和首次从 SSH 切换到 RDP 时默认关闭。编辑已有 RDP 会话保留原值。开启后远程主机可以访问本机驱动器，仅对可信主机开启。 |
| 网络加速 | 默认关闭。开启时 `networkautodetect` 和 `bandwidthautodetect` 同时写为 `1`，关闭时同时写为 `0`。 |
| 自动登录 | 默认开启。仅在有可用密码时尝试写入 Windows 凭据管理器。写入失败会在标签中提示，仍会打开远程桌面。 |
| 备注 | 随会话保存在本机，不写入连接文件。 |

**快速连接中的「记住密码」和「自动登录」相互独立。** 前者保存本地会话和 `fsv1:` 混淆密码。即使不记住密码，启用自动登录并输入密码仍会尝试持久写入当前 Windows 用户的通用凭据 `TERMSRV/<主机>`，非默认端口还会写入 `TERMSRV/<主机>:<端口>`。同名凭据可能被覆盖，同一主机的不同账户和端口可能相互影响。

连接时若关闭自动登录或没有可用密码，应用会尝试清除对应的 `TERMSRV` 凭据。编辑已有 RDP 会话时，关闭自动登录、更换主机或端口、改用 SSH，或更换用户名且未输入新密码，都会在保存成功后尝试清除原目标的凭据。清除失败时会显示提示，Windows 仍可能使用旧凭据。可在 Windows「凭据管理器 → Windows 凭据」中管理对应条目。

应用在数据目录的 `rdp/` 下生成带 BOM 的 UTF-16LE `.rdp` 文件。文件含地址和用户名，不含密码。Windows 自带的 `mstsc.exe` 在独立窗口打开。标签的「已启动」只表示本机客户端进程已启动，登录和连接结果以远程桌面窗口为准。

标签摘要显示启动时的设置。编辑保存后点「重新启动」即可应用新设置。「另存 .rdp 文件」无需重启，直接从最新保存的设置生成文件，放入数据目录的 `downloads/`，遇到重名会另起文件名。没有保存记录时，两项操作都使用标签启动时的配置。关闭最后一个使用该文件的标签、删除未打开的会话或正常退出应用时，会尝试清理 `rdp/<id>.rdp`，保留另存的副本。删除 RDP 会话或包含 RDP 会话的文件夹时，会同时删除对应的 `.rdp` 文件，并清理 Windows 凭据。若主机和端口仍被其他 RDP 会话引用，共享凭据会保留，其他会话的文件不受影响。

[远程桌面标签](docs/screenshots/rdp.png) · [Windows 远程设置](docs/screenshots/rdp_editor.png)

以下两个入口仅将启动时创建的标签标为「演示模式」。演示标签生成本地连接文件，使用模拟启动器。从该标签编辑保存、重新启动都不会写入或删除 Windows 凭据。窗口中另开的真实会话仍会启动 `mstsc.exe`、操作系统凭据并更新最近访问时间。未显式指定 `--data-dir` 或 `RUSHELL_DATA_DIR` 时，演示数据放在系统临时目录下的独立子目录。

```powershell
& $app --demo-rdp --data-dir "$env:CARGO_TARGET_DIR\demo-rdp"
& $app --demo-rdp-edit --data-dir "$env:CARGO_TARGET_DIR\demo-rdp-edit"
```

真实启动仅支持装有远程桌面连接客户端的 Windows。当前验证覆盖文件内容、模拟进程、模拟凭据写入与删除和本机演示界面。尚未端到端验证真实 `mstsc.exe` 登录、系统凭据写入或删除。

## 本地 SSH 联调

在配置了上述环境的两个 PowerShell 窗口中使用独立测试目录。[本地 SSH 实测图](docs/screenshots/ssh_loopback.png) 展示了命令回显、监控和远端列表。第一个窗口运行项目提供的回环服务器。

```powershell
$mockRoot = Join-Path $env:CARGO_TARGET_DIR ("mock-" + [guid]::NewGuid())
cargo run --locked -p fs-ssh --example mock_server -- --port 2222 --root $mockRoot
```

第二个窗口可运行应用层回环测试，或打开原生窗口。测试会在演示服务器中创建、改名和删除临时条目，仅适用于项目提供的 mock 服务。

```powershell
cargo test --locked -p fs-app ssh_loopback -- --ignored --nocapture
$testData = Join-Path $env:CARGO_TARGET_DIR ("ssh-" + [guid]::NewGuid())
& "$env:CARGO_TARGET_DIR\debug\fs-app.exe" --data-dir $testData
```

也可以在上述启动命令末尾添加 `--demo-connect` 自动连接回环服务。手动连接时点击「新增连接」，主机填 `127.0.0.1`，端口填 `2222`，演示用户名和密码均为 `demo`。可输入 `ls` 验证 Shell，在下方查看 SFTP 目录，在左侧观察采样变化。mock 服务每次启动会生成新的主机密钥，示例使用独立数据目录避免与上次的主机记录冲突。真实服务器出现密钥变化时应先核对服务器身份。按 Ctrl+C 结束演示服务。

## 数据目录与兼容性

打开[设置](docs/screenshots/settings.png) → **数据目录** → **更改…**，选择可写文件夹。在[确认框](docs/screenshots/data_dir_dialog.png)中核对当前目录和目标目录，再点「更改」。按 Esc、点 × 或「取消」都不会切换。不能选磁盘根目录、系统目录或当前数据目录的子目录。

- 目标已有 `config.json`，或 `conn/` 下已有会话或文件夹记录时，直接使用目标数据，不合并两边的会话。
- 目标没有这些数据时，默认复制会话、配置、SSH 主机密钥和远程桌面连接文件。保留原目录，跳过目标同名文件和下载内容。取消勾选会以默认配置和空会话库开始。
- 更改立即生效。新会话、后续保存和新生成的 RDP 文件使用新目录。已打开的标签保持运行，原有本地文件面板的路径不变。默认下载目录随数据目录变更，单独配置的下载路径保留。
- **恢复默认** 会再次打开确认框。确认后回到 Windows 默认目录 `%APPDATA%\rushell` 并删除指针。默认目录已有数据时，显示的是该目录原来的会话和配置。

RuShell 将所选文件夹的绝对路径以 UTF-8 纯文本保存到 `%APPDATA%\rushell\data-location.txt`。下次启动的优先级为 **`--data-dir` > `RUSHELL_DATA_DIR` > 指针文件 > 默认目录**。命令行或环境变量仍指定目录时，会覆盖设置中的选择。无法取得系统应用数据目录时，默认目录回退到当前目录下的 `data`。

- `config.json` 保存窗口、主题、面板、快捷命令和最近 200 条去重后的发送记录。命令内容以明文保存，避免通过命令栏或快捷命令发送机密。
- `conn` 下的 `folder.json` 和 `*_connect_config.json` 保存文件夹和会话。根级父节点用 `root`，兼容空字符串。新字段和未知字段由 `fs-core` 的 `extra` 保留。
- `known_hosts` 记录首次接受的 SSH 主机密钥。默认下载目录是数据目录下的 `downloads`，已有配置可以指定其他目录。

**沿用旧版数据**　RuShell 不会在启动时自动迁移旧目录。可在设置中直接选择兼容的旧目录，或将备份的 `conn/` 和 `config.json` 复制到空目录后选择它。会话文件中的 `conection_type` 等字段沿用旧版拼写。`en_font_name` 仍保存带扩展名的文件名，如 `JetBrainsMono.ttf`。复制配置后应确认自定义下载目录与私钥路径仍可用。

**密码和私钥口令的 `fsv1:` 格式仅为可逆的本地混淆，没有加密保护。** 兼容本项目早期直接带前缀的值。旧版密码密文无法解密，需要重新输入。私钥会话使用本地文件路径，应用不会复制私钥文件。

## 快捷键

| 快捷键 | 功能 |
| --- | --- |
| Ctrl+Shift+T | 新建标签页 |
| Ctrl+Shift+W | 关闭当前标签页 |
| Ctrl+Tab | 切换到下一个标签页 |
| Ctrl+Shift+Tab | 切换到上一个标签页 |
| Ctrl+Shift+C | 复制终端选区，右键菜单也可复制 |
| Ctrl+V 或 Ctrl+Shift+V | 粘贴到聚焦的终端 |
| Ctrl+W | 交给 Shell 处理 |
| F11 | 切换全屏 |

## 已知限制

- 启动时枚举显示器并校验上次窗口位置，标题栏明显越界时回退到居中显示。
- 监控依赖 Linux 的 `/proc`、`df -Pk`、`hostname`、`uname` 和 SSH Exec 权限。受限账户的终端和 SFTP 仍可独立工作。
- 文件管理支持单个文件传输，不提供目录递归传输。重名检查基于传输前的目录内容，并发写入仍可能发生竞争。
- mock 仅提供密码认证。私钥路径和口令的配置及认证参数有单测，未对外部私钥服务器做端到端验收。
- 终端显示和中文字体回退主要在 Windows 上验证。当前界面不支持代理、端口转发或云同步。
- 终端聚焦时不支持输入法中文组合上屏。可在命令输入栏输入中文后发送。

[架构和事件流](docs/ARCHITECTURE.md) · [开发与验证记录](crates/fs-app/WORKLOG.md)
