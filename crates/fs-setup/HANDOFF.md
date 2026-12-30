# fs-setup 交接 · RuShell 0.1.0 自定义数据目录版

## 当前总目标与验收标准

用最新客户端及 README 重建安装器，在私有 HKCU 中完成静默安装、三个视图启动截图与卸载，核对现有安装、登记、链接和数据未变。**2026-12-30 01:07:02 UTC 生成的正式包通过本轮验收。**

## 已完成改动清单

| 文件 | 字节数 | SHA256 |
| --- | ---: | --- |
| [dist/RuShell-Setup-0.1.0.exe](../../dist/RuShell-Setup-0.1.0.exe) | 73,980,336 | `274BFF0137FED8FA4D92A3A32CD2D1A4119FC65C33BCC85EAFC356201AEF19E8` |
| `dist/payload/RuShell.exe` | 53,664,612 | `1FFB581D1253DBD6A13BCA5840A47C5727403FEA81DF8F9C946C3CE5B8E282A3` |
| `dist/payload/README.md` | 19,044 | `3DBBECC98262265F4B9B67376A6E8914BFD72DEFC684E447F307D094056B2A8F` |
| 内嵌 `payload.bin` | 34,392,590 | `2AEA4CEAAA653762C63B13A121FDD9FD5B714F035DE069D5C2EDABF724A1E947` |

重新暂存 `dist/payload/assets` 的 243 个资源。[工作记录](WORKLOG.md) 首节有命令、校验范围和截图摘要。三张实装截图为[演示终端](target/installed-gpui-demo.png)、[设置](target/installed-gpui-settings.png)、[更改数据目录](target/installed-gpui-data-dir.png)。未改业务源码、安装器源码、打包脚本、根 README 或 `docs/screenshots`。

## 已运行验证与真实结果

- `.\scripts\build_installer.ps1` 退出 0。安装器版本资源为 RuShell、RuShell 安装程序、0.1.0。两端图标和着色器通过。独立解码 245 项负载共 69,440,141 字节，来源、暂存、压缩负载和实装逐项一致。README 包含自定义数据目录及卸载清理边界。341 个输入在构建前后和回归后未变化。
- `cargo test -p fs-setup --release --locked` 通过 20 项，0 失败、0 忽略。`cargo fmt -p fs-setup -- --check` 和正式包 `--version` 退出 0。
- 正式包 `--silent --dir <A> --no-desktop --no-start-menu --no-run` 退出 0。核对实装 247 个文件、清单、卸载器、私有软件键和 11 个卸载值及类型。实装客户端的 `--demo`、`--demo-view settings` 和 `--demo-view data-dir` 各使用独立 `--data-dir`。显示 5 秒后均响应，标题均为 RuShell，关窗均退出 0。PrintWindow 三图均为 1913 × 1027。OCR 与局部逐像素比对确认数据目录行的“更改…”“恢复默认”“复制”及更改确认弹窗。未执行目录切换或数据迁移。
- 外部正式包 `--uninstall --silent --dir <A>` 退出 0。一次快捷方式归属警告，已有链接受保护。3 秒后 A、私有两键和测试进程无残留，临时配置保留。真实两处安装各 247 个文件，目录、快捷方式及数据文件的哈希与时间、两个 HKCU 项共 12 个值及键时间均无变化。`%APPDATA%\rushell\data-location.txt` 始终未检出。

## 未完成事项与下一步第一条指令

本轮无待执行的构建或测试。未执行签名、真实安装升级、创建真实快捷方式、清除数据、全工作区测试或 Git 提交。复核交付物的只读命令为 `Get-FileHash -Algorithm SHA256 -LiteralPath .\dist\RuShell-Setup-0.1.0.exe, .\dist\payload\RuShell.exe, .\dist\payload\README.md`。

## 关键约束与已排雷结论

- 实际构建输出、Cargo 缓存和临时文件隔离在 `crates/fs-setup/target`。当前包使用其中 `release/fs-app.exe`。只读的 `crates/fs-app/target/release/fs-app.exe` 是旧件。本轮未写入该目录。项目根没有 Git 元数据。
- **真实安装有两份。** 桌面和开始菜单链接指向 `%LOCALAPPDATA%\Programs\RuShell`，两处真实 RuShell 登记共同指向另一盘的安装。保留现状。旧版工作记录中“真实键不存在”的前提已失效。仅指定 `--dir` 仍会写入 HKCU，卸载还会检查快捷方式。
- 本次 A 位于 `crates/fs-setup/target/verify/data-dir-20261230/A`。正式包通过 GDB 在主逻辑前执行 `RegLoadAppKey`、`RegOverridePredefKey` 及私有标记检查，测试用的 APPDATA、LOCALAPPDATA、用户目录和数据均分离，真实链接受只读共享锁保护。验证目录内 `baseline.json` 与 `postflight.json` 均为脱敏摘要，SHA256 一致。自动审批因策略限制拒绝清理 `previous-payload` 和 `previous-setup.exe`，两份备份都留在该验证目录，未进入 `dist`。
