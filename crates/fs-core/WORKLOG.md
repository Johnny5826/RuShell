# fs-core 工作记录

## 2026-12-28

- 建立 workspace 根脚手架和 `fs-core` crate，完成颜色、主题、会话、配置、路径和监控指标模块。
- 从旧版资源包提取主题、字体、背景图和顶层图标，提供 `scripts/extract_assets.ps1` 以重复提取。
- 添加项目 README 和架构文档，说明旧版数据兼容边界。
- 已运行资产提取脚本，得到 124 个主题 JSON 文件、22 个字体文件、6 个图片文件和 89 个图标文件。jar 中另有一个主题目录条目，因此主题文件实际为 124 个。
- 验证期间曾短暂遇到其他成员 crate 的嵌套 `[workspace]` 配置，后已恢复为可解析的工作区。
- 遗留：待后续 UI 与 SSH crate 完成后进行跨 crate 联编。

## 2026-12-28 验证补充

- 工作区成员清单已恢复为可解析状态。
- 在 `CARGO_TARGET_DIR=C:\fs-build\core` 下运行 `cargo test -p fs-core`，6 个单元测试和 0 个文档测试全部通过。
- 在同一目标目录运行 `cargo build -p fs-core`，构建通过。当前仅有未使用 `thiserror` 依赖的 Cargo warning，不影响构建。
- 资产脚本重复运行验证通过，当前 assets 中有 124 个主题 JSON、22 个字体、6 个图片和 89 个图标。
- 复核并固定旧版嵌套文件夹的路径为 `conn/<folder_id>/folder.json`，会话写入 `conn/<parent_id>/<id>_connect_config.json`，删除文件夹时递归清理子文件夹。
- 最终再次运行 `cargo test -p fs-core`，6 个测试全部通过，并运行 `cargo build -p fs-core` 通过。

## 2026-12-28 审查修复（fs-core / fs-term）

- `SessionStore` 仅接受安全的 ASCII 字母数字、下划线和连字符 ID，拒绝路径穿越与 root 哨兵删除，校验文件夹父级存在并拒绝自引用/环，加载时按 `modified_time` 去重重复 ID，并在移动、删除和递归删除时清理旧会话文件与孤儿会话。
- 增加 `ROOT_PARENT = "root"`，顶层文件夹和会话统一使用 root 哨兵。`SessionConfig`、`FolderConfig` 保留未知 JSON 字段，密码接口新增 `needs_password_input`，明确不解密旧版 Base64 密文。
- 配置加载改为逐字段容错，非法已知字段回到默认且不写入 `extra`，嵌套 `command_input`、`layout`、`quick_commands` 尽量保留合法兄弟字段。配置和会话文件写入都使用带进程 ID/计数器的临时文件、`sync_all` 和失败清理的原子替换。
- 修复颜色 ASCII 校验、Default 主题颜色、路径环境变量与资产搜索顺序、下载目录创建边界、CPU/内存计数器饱和处理、df 长设备名换行和探测输出 `@@END` 截断检测。
- `fs-term` 对不可映射字符输出 `?`，支持 Ctrl+@，并把深历史读取上限明确限制为 `u16::MAX`。
- 验证：`cargo test -p fs-core -p fs-term`，fs-core 11 个单元测试、fs-term 11 个单元测试、两 crate 文档测试均通过。仅有现存未使用 `thiserror` Cargo warning。
- 第二轮补充：递归扫描与写入目录均限制在 canonical connection root 内，防止符号链接越界；配置嵌套容错会保留 quick command/group 的合法字段，非法已知字段不进入 `extra`。

## 2026-12-30 自定义数据目录

- `src/paths.rs` 为 `AppPaths` 增加固定的 `anchor_dir` 和 `location_file`。启动依次使用命令行、环境变量、锚点中的 `data-location.txt`、默认目录。`resolve_with_anchor` 可注入临时锚点，`rebase` 保留资源目录，并根据目标配置重算下载目录。
- `src/lib.rs` 导出 `read_data_location` 与 `write_data_location`。指针只接受 UTF-8 绝对路径，恢复默认删除指针，重复删除安全。`src/config.rs` 复用同目录临时文件写入、同步和重命名逻辑，替换失败保留原文件。新增 `try_load_config` 供切换时检查目标配置，避免将不可读文件当成空配置。
- `cargo test -p fs-core --locked` 及最终工作区测试中的 fs-core 均为 15 项通过，0 失败。新增 3 项覆盖解析顺序、无效指针、原子替换失败、重复删除和目标下载路径。测试使用临时锚点，不改进程的环境变量或真实指针。
- `cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。Cargo 仍提示已有的未使用依赖 `thiserror`。

## 0.2.0

- 新增命令历史开关、主机密钥和同名传输策略。未知值回退到询问主机密钥、自动重命名。新建或缺字段的会话默认关闭驱动器重定向，保留已有显式配置。
- ensure_dirs 创建 secrets 和 .rushell-data，重复执行不覆盖标记。新增兼容、持久化与幂等测试。
- cargo test -p fs-core --offline 通过 16 项，doc-tests 通过。
- 凭据子目录异常时仍可创建会话目录和标记，由系统存储向 UI 返回不可用错误，避免阻塞启动。新增目录冲突回归。
- 0.2.0 最终验证通过 17 项 fs-core 单元测试、全工作区格式检查、Clippy 和构建。Cargo 仍有原有 thiserror 未使用的清单提示。
