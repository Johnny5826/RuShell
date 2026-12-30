## 当前总目标与验收标准

完成 fs-panels 的 GPUI 0.3.0 迁移，四个面板实体可集成，构建、测试、全目标 Clippy、格式检查、依赖和窗口验证通过。当前均已完成。

## 已完成改动清单

- `Cargo.toml`、`src/lib.rs` 切换依赖与实体导出，`src/paint.rs` 提供共享布局。
- `src/terminal.rs`、`src/terminal/drawing.rs`、`src/terminal/keys.rs` 实现 TerminalStyle、TerminalView、TerminalEvent、resolve_color、按行缓存、输入和选区。
- `src/files.rs`、`src/files/view.rs`、`src/files/view/layout.rs` 保留 FileManagerState，新增 FileManagerView、双栏虚拟列表、内联操作和 FileAction 派发。
- `src/monitor.rs`、`src/monitor/view.rs`、`src/monitor/charts.rs` 保留 MonitorData，新增 MonitorSidebar、MonitorPanel、历史曲线和 SidebarAction 派发。
- `tests/panels.rs`、`examples/preview.rs` 及模块内部测试覆盖纯逻辑、无窗口实体与 Windows 示例。`API.md` 记录调用约定，`WORKLOG.md` 记录验证。

## 已运行验证与真实结果

`cargo fmt -p fs-panels --check`、`cargo build -p fs-panels`、`cargo test -p fs-panels`、`cargo clippy -p fs-panels --all-targets -- -D warnings` 通过，Cargo 解析依赖时使用 --locked --offline。14 个单元测试和 8 个集成测试全部通过，无遗留失败。`cargo tree -p fs-panels -i egui` 无匹配包，正向依赖树无 egui。12 张窗口截图在 `target/preview-*.png`，已完成 OCR 和像素验证，进程已关闭。

## 未完成事项与下一步第一条指令

包内验收完成，没有阻塞或未完成任务。如需复核，第一步读取 `API.md`、`WORKLOG.md`，第二步查看 `target/preview-main.png` 和 `target/preview-details.png`。无需重复迁移。

## 关键约束与已排雷结论

仅允许写入 fs-panels，故交接文件置于本包根目录。不要改仓库根目录或其他包，不写 Git 或工作区 Cargo.lock。构建输出、临时目录和 Cargo 缓存位于本包 target。GPUI 的按键解析使用静态键名，聚焦实体用 Focusable 获取句柄。截图按 GPUI 窗口标题与客户区尺寸筛选，避免误取控制台。未连接真实后端。