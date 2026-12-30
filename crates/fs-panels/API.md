# fs-panels · GPUI 0.3.0

所有下列类型从同名模块和包根导出。宿主先调用一次 `fs_ui_kit::init`，用 `cx.new` 保留实体，通过 `cx.subscribe` 接收事件。布局给每个实体的父容器明确宽高，伸缩区加 `min_w_0().min_h_0()`。面板不启动 SSH 或 SFTP。以下更新方法末尾的 `cx` 均为 `&mut Context<Self>`。

## terminal

- `TerminalStyle { theme: fs_core::TerminalTheme, font_family: gpui::SharedString, bold_font_family: gpui::SharedString, font_size: f32, background_image: Option<Arc<gpui::RenderImage>> }` 支持 Clone 和 Default。
- `TerminalView::new(terminal: fs_term::Terminal, style: TerminalStyle, cx)` 实现 Render、Focusable、EventEmitter<TerminalEvent>。方法有 `feed(&[u8], cx)`、`set_style(TerminalStyle, cx)`、`reset(cx)`、`scroll_to_bottom(cx)`、`cols() -> u16`、`rows() -> u16`、`focus(&self, &mut Window, &mut App)`。
- 订阅 `TerminalEvent::Input(Vec<u8>)` 和 `Resize { cols: u16, rows: u16 }`。连接时可读取当前网格，后续只在尺寸改变时发送 Resize。宿主可引入 `gpui::Focusable` 后调用 `window.focus(&terminal.focus_handle(cx), cx)`，避免同时借用实体读引用和可变 App。终端上下文为 `Terminal`，保留 Ctrl+Shift+T/W 与 Ctrl+Tab 给宿主。复制和粘贴在终端内完成。
- `resolve_color(CellColor, &TerminalTheme, is_fg: bool, bold: bool, dim: bool) -> gpui::Rgba`。

## files

- `FileManagerView::new(local_dir: PathBuf, cx)` 实现 Render、EventEmitter<FileAction>。方法有 `apply_remote_home(&str, cx)`、`apply_remote_list(&str, Vec<RemoteFileItem>, cx)`、`apply_remote_error(&str, cx)`、`apply_ok(&str, cx)`、`set_transfer(Option<TransferView>, cx)`、`refresh_local(cx)`、`state() -> &FileManagerState`。
- 原有 `FileAction`、`RemoteFileItem`、`LocalEntry`、`TransferDir`、`TransferView`、`FileManagerState`、`remote_parent`、`join_remote` 保持。宿主提供远程主目录和首次列表，收到列表后开启远程操作。

## monitor

- `MonitorSidebar::new(history: &[String], cx)` 实现 Render、EventEmitter<SidebarAction>。方法有 `update_snapshot(fs_core::ProbeSnapshot, ip: &str, now_secs: f64, cx)`、`set_connected(ip: &str, connected: bool, cx)`、`reset(cx)`、`set_cmd_history(&[String], cx)`、`set_error(Option<&str>, cx)`、`data() -> &MonitorData`。
- `SidebarAction::{ToggleSync(bool), CopyText(String), SystemInfo, SetTab(SidebarTab), SendCommand(String)}`。侧栏自行更新同步和标签状态。宿主处理复制、打开详情和重发命令。
- `MonitorPanel::new(cx)` 实现 Render。调用 `update(data: MonitorData, cx)` 传入侧栏 `data().clone()`。保留 `MonitorData`、`SidebarTab`、`format_duration`、`format_rate`。