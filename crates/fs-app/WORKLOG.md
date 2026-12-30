# GPUI 0.3.0 迁移与验收记录

## 当前状态

本次范围内的迁移、联调、回环和九张文档截图已完成。未操作 Git 写入。工作目录缺少 Git 元数据，按文件与构建产物核对。工作区锁文件交由 Cargo 解析。安装程序、面板和后端由各自维护者负责。

## 阶段记录与文件

1. `crates/fs-ui-kit/API.md` 先行约定公开接口。库内 `src/lib.rs` 注册键位和 TTF，`theme.rs` 统一配色及等宽字体，`icons.rs` 缓存 PNG 并转 BGRA。`input.rs` 处理焦点、掩码、IME、光标、选区、剪贴板、提交和取消。附 GPUI 示例的 Apache 许可。删除原来的绘制工具，将背景处理迁入应用。
2. `crates/fs-app/src/main.rs` 和 `view.rs` 负责 GPUI 窗口、尺寸恢复、焦点、快捷键、关闭与定时任务。`app.rs` 持有会话、配置、演示选项和标签状态，`layout.rs` 与 `widgets.rs` 构建各区域和拖动交互。
3. `panels.rs` 按标签保存面板实体和订阅。`connection.rs`、`files.rs`、`demo.rs` 分发 SSH、SFTP、采样和演示数据。`background.rs` 异步解码并缓存背景。`forms.rs`、`sessions.rs`、`dialogs.rs` 和 `rdp/page.rs` 实现表单、会话与 RDP 页面，沿用原有凭据、文件生成和进程抽象。更新了两个包的 Cargo.toml、应用 tests.rs 与 tests/rdp.rs。
4. 更新 `README.md` 和 `docs/ARCHITECTURE.md`。独立数据目录启动程序，使用 PrintWindow 截取九张客户区 PNG。文件位于 `docs/screenshots/` 的 demo、quick_connect、sessions、settings、editor、password_prompt、rdp、rdp_editor、ssh_loopback。
5. 联调中发现的面板 Focusable 引用已由负责成员补齐。组件测试的同名宏冲突已通过显式引用解决。修复了 GPUI 重复 hover 断言、回调生命周期与控件 ID 类型，关闭背景图后停止为解码轮询重绘。RDP 状态栏按客户端进程状态显示。最终构建没有此前的重复 manifest 警告。

## 实际验证结果

在项目根用指定 GNU 环境运行，CARGO_TARGET_DIR 指向 `crates/fs-app/target`，TEMP、TMP 指向其中的 scratch。以下相对日志均位于该 target。

| 命令 | 结果 | 日志 |
| --- | --- | --- |
| `cargo test -p fs-ui-kit` | 5 通过 | kit-again.log |
| `cargo test -p fs-ui-kit -p fs-app` | 应用 41 通过，1 个回环测试默认忽略。组件 5 通过 | final-tests.log |
| `cargo build -p fs-app` | 通过 | final-build.log |
| `cargo clippy -p fs-ui-kit -p fs-app --all-targets -- -D warnings` | 通过 | final-clippy.log |
| `cargo fmt --all -- --check` | 通过 | final-fmt.log |
| `cargo build -p fs-ssh --example mock_server` | 通过 | mockbuild.log |
| `cargo test -p fs-app ssh_loopback -- --ignored --nocapture` | 单独启动 127.0.0.1:2222，1 通过，三次探针约为 0、2.00、4.01 秒 | final-loopback.log |

回环验证了 PTY、Shell 回显、SFTP 增删改名、重名上传下载及字节比对、拒绝登录、重连、访问时间和临时密码。窗口另通过 `--demo-connect` 连接并输入 ls 与 uname -a。验证后已停止专用服务。

真实窗口通过消息输入和截图检查了快速连接回车、Esc、私钥切换、密码掩码、会话搜索及菜单、命令栏发送、终端键入、监控详情、背景开关、主题列表、RDP 关闭重开和编辑保存。真实拖动后的配置读取结果为会话栏 270、左侧监控栏 237、底部面板 298 个逻辑像素。默认截图 1895 × 980 物理像素，按测试机屏幕和缩放自动调整。另检查五个 1282 × 801 物理像素窗口。截图通过 OCR、局部放大、颜色采样和文件校验核对，未逐像素人工目视对比。

## 验证边界

真实 Windows 凭据写入、删除和 mstsc 登录未执行，测试使用模拟启动器和凭据存储。没有使用真实私钥或外部服务器。输入法验证覆盖索引转换与组合提交逻辑，未外接真实 IME 进行手工测试。无待修复的已知构建或测试失败。

## 新会话最终审查（2026-12-29）

本轮复核确认上一轮 GPUI 修复已在当前代码中保留，并完成最后的 Clippy 收尾：

1. 删除 RDP 会话或文件夹时，仅在没有其他标签引用时清理凭据目标与 `.rdp` 文件。
2. 隐藏输入框失去可见焦点时回退到根焦点，避免焦点落在不可见控件上。
3. 设置页面按当前焦点处理 Enter，并在设置焦点不可见时回退根焦点。
4. `Fields` 与 `form_mut` 对缺失或不匹配的表单状态做防御处理。
5. 进度遮罩将比例限制在 0 到 100 的范围内。
6. 轮询节流按实现保持 SSH（含文件传输）或背景解码约 40 ms，仅真实 RDP 子进程约 200 ms，无活动约 220 ms。
7. `Ctrl+Shift+Tab` 支持反向循环，并保留边界回绕。
8. `TextInput` 修复 UTF-8 边界、IME 提交和原生范围处理。本轮另将 `view.rs` 的测试模块移动到文件末尾，测试逻辑未改动。

### 本轮验证

| 命令 | 结果 |
| --- | --- |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过。仅有 `fs-core` 与 `fs-term` 的既有未使用 `thiserror` 清单提示 |
| `cargo test --workspace --locked` | 153 通过，0 失败，1 忽略 |
| `cargo fmt --all -- --check` | 通过 |
| `cargo build -p fs-app --locked` | 通过 |
| `cargo test -p fs-app --locked ssh_loopback -- --ignored --nocapture` | 通过，1 项。使用临时根目录和 `127.0.0.1:2222` mock_server，服务已停止 |

`docs/ARCHITECTURE.md` 第 55、62、77 行已统一为实际轮询优先级和间隔。未手测边界仍包括真实 IME、Windows `CredWriteW`/`CredDeleteW` 写删操作以及真实 `mstsc.exe` 登录。

## 快速连接列表与新增弹窗（2026-12-29）

- `src/sessions.rs` 将表头固定在列表上方，保留最近访问排序、单击选中和双击连接。右上角「新增连接」打开 476 逻辑像素宽的表单。
- `src/app.rs`、`src/connection.rs` 管理 `quick_dialog` 和当前快速标签草稿。`src/dialogs.rs` 在模型中处理弹窗优先级、提交和取消。校验错误留在新增表单内，取消 SSH 密码提示可返回原草稿。切换、移除或激活标签会清除新增弹窗状态。
- `src/forms.rs` 区分新增草稿和会话编辑器的输入目标，复用 SSH、私钥、RDP 控件及「记住密码」。连接按钮只在弹窗底部显示。`src/view.rs` 在关闭弹窗后恢复根视图或终端焦点。
- `src/main.rs`、`src/demo.rs` 和参数解析支持 `--demo-view quick` 列表及 `--demo-view quick-new` 弹窗，沿用四条示例会话。同步更新 `README.md` 与 `docs/ARCHITECTURE.md`。
- `src/tests.rs`、`src/tests/rdp.rs` 覆盖草稿重置、输入分流、校验、嵌套取消、协议切换、记住密码、标签退出和两个演示入口。本地回环测试分别覆盖直接填写 SSH 密码和在密码提示中补填。

### 真实窗口

使用独立临时数据目录，以 `PrintWindow(hwnd, hdc, 2)` 截取 1895 × 980 的客户区，写入 `docs/screenshots/quick_connect.png`、`quick_connect_dialog.png`、`quick_connect_dialog_rdp.png`。通过 OCR、局部放大、像素采样和文件哈希检查。实际点击「新增连接」与 `quick-new` 截图一致。SSH 和 RDP 弹窗中心与客户区中心偏差不超过 0.5 物理像素，遮罩将白底变为 `#D7D7D7`。检查了主机焦点、私钥路径与浏览按钮、RDP 选项和底部「取消」「连接」。

普通启动下按 Enter 保持空列表。新增后空主机回车显示红字，填写主机后回车进入密码提示，Esc 逐层返回。取消、× 和 Esc 关闭后截图与初始页一致。另用 55 条临时会话检查排序、滚动、双击打开密码提示和重启，55 条记录均保留。

在 1280 × 800 客户区切换密码与私钥认证后，主机框可直接输入。切到 Windows 远程显示端口 3389，驱动器重定向默认关、自动登录默认开，两项均可切换。最终构建重新截取的三张图片与文档文件哈希一致。

真实窗口另用「新增连接」连接本地 mock_server。勾选「记住密码」并点击「连接」后进入 Shell，临时会话库写入一条记录，已核对端点、用户名、混淆密码格式及访问时间。

### 验证结果

在项目根目录运行。构建、依赖缓存、临时会话、回环服务根目录和日志均置于 `crates/fs-app/target` 内。下表日志名对应 `target/tmp/` 下的 `.out` 和 `.err` 文件。

| 命令 | 结果 | 日志前缀 |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 通过 | quick-fmt-final |
| `cargo build -p fs-app --locked` | 通过 | quick-build-final |
| `cargo test --workspace --locked` | 156 通过，0 失败，1 个回环测试默认忽略。fs-app 49 通过 | quick-workspace-final |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过。仅有 fs-core 与 fs-term 原有的未使用 thiserror 清单提示 | quick-clippy-final |
| `cargo build -p fs-ssh --example mock_server --locked` | 通过 | quick-mock |
| `cargo test -p fs-app --locked ssh_loopback -- --ignored --nocapture` | 1 通过。使用 127.0.0.1:2222，覆盖 Shell、SFTP、采样、重连和两种新增连接密码提交路径 | quick-loopback |

已关闭本轮演示窗口及回环服务。窗口截图采用 OCR 与像素核对，未做人工目视验收。RDP 使用模拟启动器和凭据存储，未连接真实远程桌面或修改系统凭据。当前目录无 Git 元数据，使用文件哈希核对改动，未执行 Git 写操作。

## RuShell 品牌与主程序体验（2026-12-29）

### 实现

- `src/main.rs`、`src/app.rs`、`src/view.rs` 和相关标签、表单、RDP 模块统一使用 `RuShellApp`。原生标题为 `RuShell`，设置页从 `CARGO_PKG_VERSION` 显示版本，帮助与 `src/demo.rs` 使用新名称、欢迎语和 `rushell-demo` 主机名。`build.rs` 更新客户端文件描述，复用共享的 Windows 资源脚本。
- `../fs-core/src/paths.rs` 使用 `RUSHELL_DATA_DIR` 和系统数据目录下的 `rushell`，保留 `--data-dir` 的优先级。资源覆盖变量统一为 `RUSHELL_ASSETS_DIR`。不自动迁移旧目录，`conn/`、`config.json`、`conection_type` 等保持兼容。
- 删除旧目录复制 API、启动参数和设置、会话侧栏中的操作入口。`src/forms.rs` 的浏览按钮只选择私钥文件。`src/app.rs` 独立提示下载目录不可用并回退到数据目录。`src/sessions.rs` 只保留快速连接标题、右侧新增按钮和按访问时间排列的列表。
- `src/layout.rs` 使用 `gear.png`，加载失败时显示齿轮字符。`src/dialogs.rs` 的 `font_display_name` 用于已选字体和选择列表，保留字重，校正随附的 Consolas 和 Inconsolata 文件名。配置仍使用原文件名。
- `src/tests.rs`、`src/tests/rdp.rs`、`../fs-core/src/lib.rs` 覆盖字体标签与持久化、演示主机与欢迎语、下载目录回退、配置路径及直接读取旧版 RDP 会话。更新项目 README 和 `docs/ARCHITECTURE.md`。

### 验证

在项目根使用 Windows GNU 工具链。构建、缓存、日志和临时数据均在 `crates/fs-app/target/` 下。首次并行工作区测试链接较慢，占用同一构建锁，测试与等待中的 mock 构建均达到 600 秒超时。改为 `CARGO_BUILD_JOBS=1` 顺序重跑。以下日志名对应 `target/tmp/rushell/` 下的 `.out`、`.err` 文件。

| 命令 | 结果 | 日志 |
| --- | --- | --- |
| `cargo test -p fs-app -p fs-core --locked` | 61 项通过，1 项默认忽略 | units |
| `cargo build -p fs-ssh --example mock_server --locked` | 通过 | mock |
| `cargo test -p fs-app --locked ssh_loopback -- --ignored --nocapture` | 1 项通过。覆盖 Shell、采样、SFTP 字节比对、认证失败与重连 | loop |
| `cargo test --workspace --locked` | 158 项通过，0 失败，1 项默认忽略，已单独运行 | workspace-one |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过。Cargo 仍提示 fs-core、fs-term 的清单有未使用的 `thiserror` 依赖 | clippy |
| `cargo fmt --all -- --check` | 通过 | fmt-one |
| `cargo build -p fs-app --locked` | 通过 | build-one |

检查主程序版本资源，产品名为 RuShell，描述为 RuShell 远程连接客户端，版本为 0.1.0，公司为 OPC，版权为 MIT License。`--help` 已列出新数据目录和环境变量。废弃参数以未知参数退出，退出码 1，未创建数据目录。受分工覆盖的代码和文档未检出旧品牌名。

### 真实窗口

使用独立临时工作目录，以 `--demo`、`--demo-view` 和 `--demo-connect` 打开 GPUI 窗口，通过 `PrintWindow` 保留原生标题栏和客户区。更新 `docs/screenshots/` 下的 `demo.png`、`quick_connect.png`、`quick_connect_dialog.png`、`quick_connect_dialog_rdp.png`、`settings.png`、`sessions.png`、`editor.png`、`password_prompt.png`、`rdp.png`、`rdp_editor.png`、`ssh_loopback.png`。SSH 图来自本机 `127.0.0.1:2222` 服务，实际输入 `ls -l`、`uname -a` 和 `pwd`。

11 张图片均为 1895 × 1018，含 38 像素标题栏。逐张核对窗口标题、OCR、齿轮像素区域与文件哈希。六个弹窗的中心偏差不超过半个物理像素，底部主按钮均可见。另测 1280 × 800 客户区的设置页，版本和数据目录均可见。已验证环境变量生效、命令行覆盖、临时目录隔离、单击选中、双击密码提示、SSH/RDP 切换、齿轮打开设置及选择 JetBrainsMono 后保存 `JetBrainsMono.ttf`。

以上为 OCR 和像素检查，未逐图人工目视验收。窗口和回环服务均已关闭。本轮未操作真实的 Windows 凭据或远程桌面登录，也未构建或安装分发包。当前项目目录无 Git 元数据，未执行 Git 写操作。

## 2026-12-30 设置中切换数据目录

- `src/dialogs.rs`、`src/view.rs` 和 `src/app.rs` 接入「更改…」「恢复默认」和二次确认，支持 Esc、关闭、取消与提交。Windows 采用项目已锁定的 `rfd 0.17.2` 设置起始文件夹，GPUI 0.3 的路径选择选项没有该参数。`Cargo.lock` 仅在 fs-app 依赖列表新增一行。其他平台沿用 GPUI。
- `src/data_dir.rs` 的 `request_data_dir` 和 `switch_data_dir` 在预览、提交时分别检查路径与现有数据。迁移复制会话、配置、主机密钥和远程桌面连接文件，不覆盖同名文件，不移动下载内容。目标已有配置或会话时直接加载。检查写入、配置和会话库后再更新指针，失败保留原状态和指针，目标可能保留已复制的文件。
- `apply_settings` 复用启动逻辑刷新主题、字体、背景、遮罩、面板和命令历史。保留运行中的标签和本地文件面板路径。`src/rdp.rs` 仅清理当前数据目录的启动文件。`src/main.rs`、`src/demo.rs` 增加 `--demo-view data-dir`，预置的确认框不会真正提交。
- `src/tests/data_dir.rs`、`src/tests/rdp.rs`、`src/tests.rs` 覆盖切换与重启解析、恢复默认、迁移和同名文件保护、无迁移、已有数据、路径校验、复制和指针失败、配置派生状态、弹窗以及 RDP 旧文件保留。切换测试均使用临时锚点，重启由同一锚点重新解析后进入应用加载流程。

### 验证

| 命令 | 结果 |
| --- | --- |
| `cargo test --workspace --locked` | 171 通过，0 失败，1 默认忽略 |
| `cargo test -p fs-app --locked ssh_loopback -- --ignored --nocapture` | 本机 mock 127.0.0.1:2222，1 通过，服务已关闭 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过，Cargo 仍提示 fs-core 和 fs-term 中已有的未使用依赖 thiserror |
| `cargo fmt --all -- --check` | 通过 |
| `cargo build -p fs-app --locked` | 通过，另核对了 --help |

使用独立数据目录和真实 GPUI 窗口截取 `docs/screenshots/settings.png`、`docs/screenshots/data_dir_dialog.png`，均为 1895 × 1018。PrintWindow 去除窗口外侧黑边并保留 38 像素标题栏。Windows OCR 与像素检查覆盖路径、三个设置按钮、版本、确认说明和底部操作区。设置页路径文字与「更改…」文字之间留有 48 像素空隙，1280 × 800 客户区长路径省略时按钮仍可见。确认框的长路径可换行。

实测 Windows 文件夹选择框从当前目录打开，取消后路径不变。选择已有配置的临时目录显示不覆盖提示，Esc 返回设置。示例确认框勾选区域的蓝色像素从 332 降至 0，提交后显示演示提示。真实目录写入与重启行为由隔离测试覆盖，没有对真实用户数据执行切换。README、架构文档已同步。未改安装器或分发包，未进行真实远程桌面登录。

## 0.2.0 安全加固

- 已更新 workspace 版本和 fs-core 配置、RDP 默认值、数据标记。进行中为凭据集成、SSH 确认和 RDP 授权。随后实现历史、文件传输、清单、演示截图和全量验证。截图受写入范围限制，位于 crates/fs-app/screenshots。
- fs-core 16 项通过。已接入系统凭据、旧格式迁移、保存回滚、数据切换和删除清理，SSH 事件队列及 RDP 请求授权已落盘。正在接入设置和模态框、更新测试；尚未全量构建。
- 已接入历史开关、运行时参数、上传下载同名策略、失败传输记录、数据与安全清单和演示入口。下载通过同目录临时文件和 persist_noclobber 保护并发目标。上传使用后端当前列表再选名，仍存在列表返回与远端写入之间的竞争窗口。正在编译依赖；下一步补传输测试和清单测试、更新发布文档和真实窗口截图，最后验证全工作区。
- 已新增冲突选择、并发下载保护、失败记录上限、按请求号匹配、历史与清理测试。README、ARCHITECTURE、RELEASE 和本地脚本已切换 0.2.0，PowerShell 解析脚本 0 错误。依赖已补齐，构建与测试进行中。
- 在授权的 target/tmp 目录准备实窗截图、回环验证脚本。构建中，仅 fs-core 独立测试已完成，尚待获取 fs-app 和全工作区最终结果。
- 首次 fs-app 测试 69 项通过、0 失败、1 项回环测试按设计忽略。回环测试扩展为拒绝、仅本次接受、记住主机，以及传输自动重命名、询问取消与覆盖后的字节校验。已跟进并行发布工作流的七个附件、SBOM 和构建来源证明。
- 首轮 cargo test --workspace --locked 全绿（包含临时目录的真实 DPAPI 写读和损坏检测），cargo build -p fs-app --locked、cargo build -p fs-ssh --example mock_server --locked 通过。获取真实窗口时首次抓到无效尺寸，改用按进程和标题查找窗口。尚待回环、Clippy、截图验收。
- 11 张 120 DPI 的 PrintWindow 实窗截图已写入 crates/fs-app/screenshots，均为 1895 × 1018。OCR 验证主机指纹、RDP 关闭状态、授权选项、设置版本和清单。首次回环全部通过。全工作区 Clippy 在 fs-term/src/margin.rs:93 报 sliced_string_as_bytes，未改其他成员文件；fs-app 和 fs-core 的 --no-deps 严格检查单独通过。已补延迟事件防护、凭据写入失败强制提示、表单冲突及回滚验证。
- 第二轮工作区测试通过，fs-app 70 项通过、1 项另跑。全工作区 Clippy 重试仍停在 fs-term/src/margin.rs:93。正在补充临时目录真实客户端迁移验证和最终检查。

### 0.2.0 最终验收

- SEC-01 的凭据迁移、表单保存回滚、复制删除和目录迁移，SEC-04 的主机确认与已知主机管理，SEC-03/07 的 RDP 安全默认与连接授权，SEC-02 的命令隐私，SEC-06 的传输策略与失败记录，SEC-08 的数据清单和目录标记均已接入。
- `cargo test --workspace --locked` 通过 213 项，0 失败，其中 fs-app 70 项、fs-core 17 项。唯一默认忽略的测试通过 `cargo test -p fs-app --locked ssh_loopback -- --ignored --nocapture` 另跑，1 项通过。mock 使用 127.0.0.1:2222 及独立目录，运行后已关闭。
- 终端成员更新后，`cargo clippy --workspace --all-targets --locked -- -D warnings` 退出码 0，解决前述临时阻塞。Cargo 仍提示 fs-core 和 fs-term 清单里的 thiserror 未使用。未修改其他成员代码。
- `cargo fmt --all -- --check`、`cargo build -p fs-app --locked`、`git diff --check` 通过。工作区成员和客户端 --help 均为 0.2.0。本地文档链接无缺失，安装脚本通过语法解析。因 dist 不在本次写入范围，未生成安装包。
- Windows 客户端在隔离目录两次启动验证旧记录迁移。会话只留标记，索引含两个键，两个 DPAPI 文件重启前后哈希一致，未检出原文或 fsv1。真实用户数据目录的文件哈希和时间戳无变化，没有生成 secrets 或 data-location.txt。
- 实窗截图位于 `crates/fs-app/screenshots/`，包含 settings、data_dir_dialog、data_security、host_key_dialog、known_hosts、password_prompt、quick_connect_dialog_rdp、quick_param、rdp、rdp_consent 和 rdp_editor。均为 PNG，OCR 与像素检查覆盖设置版本、安全提示及主要操作位置。未写入只读的 docs/screenshots。
- 未实测 macOS 钥匙串、真实 mstsc 登录与 TERMSRV 写删、真实输入法残留。上传以传输前目录为准，服务器并发创建同名文件仍可能发生竞争。未提交 Git。
