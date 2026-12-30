# fs-security 工作记录

## 2026-12-30 · 0.2.0 系统凭据库

- 新增 `src/lib.rs`、`src/index.rs`、`src/windows.rs`、`src/macos.rs`、`tests/store.rs`，完整接口在 `API.md`。公开签名与接入约定一致，内存实现只用于测试。系统后端不可用时不会回退到明文。
- 仅允许 1 到 200 个 ASCII 字母、数字或 `._:-`。Windows 使用当前用户 DPAPI、禁止 UI，附加熵由固定版本前缀和键组成，防止不同键的文件相互替换。SHA-256 小写十六进制文件名加 `.bin`，只保存版本头和密文。使用 Zeroizing 清理输入副本，解密结果从系统缓冲直接转为返回值，释放前清零并调用 LocalFree。Windows 文件权限沿用数据目录 ACL。
- `index.json` 只保存键。文件锁串行化读改写，同目录临时文件原子替换。损坏的 JSON、索引缺失、重复项与非法项均有处理。后端与索引不具备跨文件事务性，索引提交失败会单独报错。
- macOS 通过 Command 调用固定路径 `/usr/bin/security`，服务名 `com.johnny5826.rushell`，目录 0700，索引 0600。按约定使用 `-w` 参数，口令可能短暂出现在进程参数中，不记录参数或命令输出。删除本地索引不会删除钥匙串项目。未在本机编译或运行 macOS 分支，其他非 Windows 平台也未实测。
- 工作区原锁文件仅有 sha2 0.11.3。按约定使用 0.10，经 Cargo 解析为 0.10.9。根清单由其他成员维护。
- Windows 的 6 项测试通过，包括真实 DPAPI 往返、覆盖与重开、空值、密文中无测试明文、文件交换与损坏、重复删除、索引容错、并发更新、非法键及内存失败注入。未触碰真实用户凭据。

在 Windows x64 GNU、Rust 1.101.0 下使用隔离的临时目录、Cargo 缓存和构建目录。保留指定环境变量，使用 `--target-dir crates/fs-setup/target/security` 限定实际输出。工作区锁文件由 Cargo 自动解析更新。

- `cargo test -p fs-security -p fs-setup -p fs-term --locked` 通过，共 61 项，0 失败。
- `cargo build -p fs-security -p fs-setup -p fs-term --locked` 通过。
- `cargo clippy -p fs-security -p fs-setup -p fs-term --all-targets --locked -- -D warnings` 通过。
- `cargo fmt -p fs-security -p fs-setup -p fs-term -- --check` 通过，`cargo fmt --all -- --check` 通过。
- `cargo check --workspace --locked` 通过。Cargo 对 fs-term 和 fs-core 原有的未使用依赖 thiserror 给出提示。
