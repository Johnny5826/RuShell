# fs-panels 工作记录

## GPUI 审查修复（2026-12-29）

- `src/terminal/keys.rs` 的 `interpret` 优先使用 Ctrl+Alt 带来的非空、无控制字符的 `key_char`。单字符清除 Ctrl、Alt、Shift 后交给 `encode_key`，多字符交给 `encode_text`。无可打印字符仍按原组合键处理。Ctrl+Shift+C 沿用面板复制命令，不向 Shell 发送输入。
- `src/files/view.rs` 中的 `FileManagerView` 实现 `Focusable`，`src/files/view/layout.rs` 在根容器跟踪焦点。开始编辑时以弱引用保存原焦点。重命名直接切换到删除时先让面板接管焦点。提交、取消、删除结束、刷新和切换目录等路径统一在编辑行关闭后调用 `restore_edit_focus`。GPUI 完成该帧后，若当前控件已卸载或没有焦点，优先恢复仍在渲染的原控件，否则回到面板。正在输入、名称无效或用户已转到其他可见控件时不抢焦点。仅根容器聚焦时处理 Tab、Shift+Tab 和 Enter，沿 GPUI 焦点顺序移动。
- 先用旧实现复现 AltGr+Q 得到 `Char('q')`，修复后断言编码为 `@`。回归测试还覆盖 Shift 参与的符号、组合字符、空值和控制字符、Ctrl+Alt+Q 的 `1B 11` 以及复制快捷键。Windows 隐藏窗口测试 `closing_inline_edits_restores_only_unavailable_focus` 实际派发按键，覆盖无效名称、Esc、重命名与新建提交、刷新、删除确认和取消、切换目录、原路径框隐藏及用户主动转移焦点。
- `cargo test -p fs-panels --locked` 通过，17 项单元测试、8 项集成测试、0 项文档测试。`cargo clippy -p fs-panels --all-targets --locked -- -D warnings`、`cargo fmt --all -- --check`、`cargo build -p fs-panels --locked` 均通过。缓存、临时目录和产物均在本包 `target` 下，离线使用现有依赖，工作区锁文件校验值不变。
- 用临时入口加载 `examples/preview.rs`，在 1200×760 隐藏窗口模拟点击与键盘输入。新建时名称没有串入终端，Esc、Enter、取消、确定和刷新按钮均恢复终端焦点。收到的终端输入依次是 `x`、`y`、`@` 和 `1B 11`。隐藏窗口截图全黑，故直接验证 GPUI 焦点和事件字节，日志在 `target/review-preview-focus3.out`。临时入口已移除。未使用实体德语键盘或连接 SSH/SFTP。

## GPUI 0.3.0 迁移

- `Cargo.toml` 和 `src/lib.rs` 切换到 GPUI、fs-ui-kit，测试和示例使用 gpui_platform。公开契约见 [API.md](API.md)。
- `src/terminal.rs` 的 TerminalView 管理模拟器、滚动、键盘、选择和菜单。画布测量后在 window.defer 回写网格，回写前比较当前尺寸。焦点上下文为 Terminal。应用保留 Ctrl+Shift+T/W 及 Ctrl+Tab。
- `src/terminal/drawing.rs` 使用 GPUI 的字形度量和 ShapedLine，按单元格内容及光标位置缓存行，等样式 ASCII 合并，组合字符和宽字符按格定位。背景图取 ObjectFit::Cover 的居中范围并加 35% 遮罩。
- `src/terminal/keys.rs` 负责按键分类，终端编码仍交给 fs-term。Windows 的 GPUI 已将物理滚轮转换成系统行数，默认每格三行，触摸板按行高累计像素余量。
- `src/files.rs` 保留目录、选择和路径逻辑。 `src/files/view.rs` 管理路径框、远程操作和确认。 `src/files/view/layout.rs` 负责双栏等分、独立虚拟列表、文件图标、操作栏和传输状态。日期采用 UTC。fs-ui-kit 的 TextInput 高 28px，按实际接口订阅 Changed、Submit、Cancel，通过焦点句柄同步路径。
- `src/monitor.rs` 保留 MonitorData 和原计算逻辑。 `src/monitor/view.rs` 包含侧栏和详情实体，`src/monitor/charts.rs` 使用 PathBuilder 实现面积、折线和网络共享刻度。 `src/paint.rs` 提供面板、行、截断文字和进度条。
- `tests/panels.rs` 与各模块内的测试覆盖路径、排序和刷新、错误回退、监控指标与重置、颜色、输入编码、选区、网格和传输操作。Windows 使用 gpui_platform::headless 创建真实实体。原来仅适用于 egui 的网格与绘图断言改为 GPUI 逻辑和预览验证。
- `examples/preview.rs` 是独立的本地示例，不创建 SSH 或 SFTP 连接。可用 `cargo run -p fs-panels --example preview` 查看，支持 `--details`、`--offline`、`--image`、`--narrow`。

## 验证环境

从 fs-panels 执行，CARGO_TARGET_DIR、CARGO_HOME、TEMP 和 TMP 均置于本包 target 内，使用 --locked --offline 保持工作区锁文件只读。此目录及上级工作区未识别到 Git 元数据。

## 最终验证结果

在实际工作区使用 Windows GNU 工具链、GPUI 0.3.0 和 fs-ui-kit 的正式输入框接口，所有构建产物位于本包 target。

- `cargo fmt -p fs-panels --check` 通过。
- `cargo clippy -p fs-panels --locked --offline --all-targets -- -D warnings` 通过，包含示例和测试。
- `cargo build -p fs-panels --locked --offline` 通过。
- `cargo test -p fs-panels --locked --offline` 通过。14 项单元测试和 8 项集成测试成功，文档测试 0 项。两项 Windows 无窗口测试覆盖实体创建、键盘输入事件、网格去重、滚动历史、重置、探针与文件后台更新。
- `cargo tree -p fs-panels --locked --offline -i egui` 找不到 egui。正向树也无 egui，详见 `target/deps-tree.txt`。
- 修复了最初缺少 Focusable 导入、预览聚焦时借用冲突、关闭窗口回调参数和测试动态键名生命周期问题。未修改外部 crate、工作区锁文件或 Git 状态。

## Windows 预览

运行 Cargo 生成的 `target/debug/examples/preview.exe`，使用 PrintWindow(..., 2) 采集实际 GPUI 窗口。通过窗口标题和尺寸排除同一进程的控制台窗口。使用 OCR 和像素分析核查，系统缩放为 125%，常规客户区 1200×760，窄版 600×760。窗口已关闭。

- `target/preview-main.png`、`target/preview-image.png` 展示主题、终端输出、文件和监控。主题背景为 #002945，光标为 #00D05C。图片模式在纹理解码后复核。
- `target/preview-selection.png`、`target/preview-rename.png`、`target/preview-delete.png` 展示整行选择、名称预填和确认行。两栏表头与行对齐，右栏选择底色 #CCE8FF，完成传输仍可见。
- `target/preview-cpu.png`、`target/preview-commands.png`、`target/preview-send.png`、`target/preview-menu.png` 覆盖标签切换、命令重发、终端右键菜单。检测到内存绿线、CPU 红线、网络收发两条曲线和网格。
- `target/preview-details.png`、`target/preview-narrow.png` 用于核查成对卡片与窄屏换行。主机信息与 CPU 位于第一行，内存与网络位于第二行。`target/preview-offline.png` 验证断开连接时的空图、零值及远程占位。
- 预览只用本地回显和虚构探针数据，不执行命令或文件传输。未联调实际 SSH/SFTP、系统剪贴板内容或完整 fs-app。终端接受按键与粘贴，未增加独立 IME 预编辑窗口。原有文件夹整目录传输限制保留。极窄布局的文字按可用宽度截断。

公开 API 和聚焦调用方式见 API.md。当前分配范围内无待修复的构建或测试失败。
