# Windows 安装器工作记录

## 2026-12-30 · RuShell 0.1.0 自定义数据目录版

[正式安装器](../../dist/RuShell-Setup-0.1.0.exe) 于 **2026-12-30 01:07:02 UTC** 生成。隔离安装、三个视图和卸载均通过。此节对应当前 `dist`，后续各节为历史记录。

| 文件 | 字节数 | SHA256 |
| --- | ---: | --- |
| `dist/RuShell-Setup-0.1.0.exe` | 73,980,336 | `274BFF0137FED8FA4D92A3A32CD2D1A4119FC65C33BCC85EAFC356201AEF19E8` |
| `dist/payload/RuShell.exe` | 53,664,612 | `1FFB581D1253DBD6A13BCA5840A47C5727403FEA81DF8F9C946C3CE5B8E282A3` |
| `dist/payload/README.md` | 19,044 | `3DBBECC98262265F4B9B67376A6E8914BFD72DEFC684E447F307D094056B2A8F` |
| 安装器内 `payload.bin` | 34,392,590 | `2AEA4CEAAA653762C63B13A121FDD9FD5B714F035DE069D5C2EDABF724A1E947` |

### 构建与负载核对

- 从更名后的 `RuShell` 根目录运行 `.\scripts\build_installer.ps1`，退出 0。使用 Rust 1.101.0、x86_64-pc-windows-gnu、w64devkit 和锁定的离线依赖。命令按约定先设置环境，因写入边界将实际 `CARGO_TARGET_DIR` 切到 `crates/fs-setup/target`，缓存和临时目录也在该目录内。更名后重新编译了依赖和工作区代码，客户端耗时 7 分 10 秒，安装器耗时 3 分 10 秒。脚本无需修改。
- `crates/fs-setup/target/release/fs-app.exe` 于 01:03:51 UTC 生成，与暂存及实装客户端的 SHA256 一致。安装器与同一 release 目录的 `fs-setup.exe` 一致。只读的 `crates/fs-app/target/release/fs-app.exe` 是旧件，未打包或改写。构建前后及回归结束后，341 个输入的路径、长度、修改时间与哈希一致。
- 两端 ProductName 均为 `RuShell`，FileVersion 和 ProductVersion 都为 `0.1.0`。FileDescription 分别为“RuShell 安装程序”和“RuShell 远程连接客户端”。正式包 `--version` 退出 0。两端各 9 帧图标、16 个着色器及安装器内的 logo.png 均与来源匹配，未检测到嵌入式数字签名。
- 逐字节确认安装器含完整 `payload.bin`。用 .NET 独立解码 245 项，其中 164 项经 Deflate 压缩。解包共 69,440,141 字节，含 243 个资源、客户端及 README。每项 SHA256 都与来源和暂存文件一致。暂存仅去掉了与 `gear.png` 同内容的 `settings.png`。README 与根目录原件一致，说明了目录选择优先级、恢复默认、`--demo-view data-dir` 及卸载器 `--purge-data` 不跟随 `data-location.txt` 的边界。
- `cargo test -p fs-setup --release --locked` 通过 20 项，失败 0，忽略 0。`cargo fmt -p fs-setup -- --check` 退出 0。本轮未重跑全工作区测试。

### 私有 HKCU 与安装回归

测试根目录为 `crates/fs-setup/target/verify/data-dir-20261230`，下文 A 为其全新子目录 `A`。使用 GDB 在正式包进入主逻辑前通过 `RegLoadAppKey` 和 `RegOverridePredefKey` 覆盖该进程的 HKCU。每次均检查仅存在于测试配置单元的标记，加载、覆盖、标记检查全为 0。先用 `--version` 验证同一正式包，再核对包哈希。隔离测试进程的用户目录、APPDATA、LOCALAPPDATA、临时目录及数据目录。安装和卸载期间以只读共享方式打开现有桌面和开始菜单链接，拒绝写入和删除。

1. 正式包 `--silent --dir <A> --no-desktop --no-start-menu --no-run` 退出 0，无标准错误、自动启动或新快捷方式。实装共 247 个文件、143,429,149 字节。245 个负载文件逐个匹配，`uninstall.exe` 与正式包相同。`install.json` 的产品、版本、安装时间格式和有序文件列表均通过。私有卸载项 11 个值及类型和软件键 InstallDir 都符合预期。三个客户端退出后重验通过。
2. 各次均启动 `<A>\RuShell.exe` 并显式传入独立的 `--data-dir <临时数据>`。按进程与句柄确认窗口标题为 `RuShell`。窗口出现满 5 秒后均响应，用 `PrintWindow(hwnd, hdc, 2)` 截取 1913 × 1027 PNG，DPI 为 120。三次正常关窗均退出 0，标准错误为空，分别生成独立配置。

| 参数及截图 | 窗口出现后响应检查 | PNG 的 SHA256 |
| --- | ---: | --- |
| [`--demo`](target/installed-gpui-demo.png) | 5,018 ms | `927A5C104D421B4739B43AFB0DD50AA64BEE458AC25F6E710512C56B94F7232B` |
| [`--demo-view settings`](target/installed-gpui-settings.png) | 5,015 ms | `CADD795FD074276B82DA8A36A13E8860EE9A7F5C9CBCD70E8246C0B77421A498` |
| [`--demo-view data-dir`](target/installed-gpui-data-dir.png) | 5,013 ms | `1472A9CDE9E4F52C1F5196E3FF25FEAB99DC10584867C5B6828B2BC4EF89C989` |

Windows PowerShell 的 `-File` 模式受执行策略限制，改用系统 Windows.Media.Ocr API 读取截图，未修改执行策略。结合中文 OCR、源文案和局部逐像素比对，确认设置有“数据目录”“更改…”“恢复默认”“复制”。省略号的三个点及整个按钮区与参考图一致。“更改数据目录”弹窗有当前目录、目标目录、迁移选项、保留原文件说明、取消及更改按钮。对齐窗口边框及路径换行后，终端抽查区域、数据目录标签与三个按钮、弹窗标题、迁移选项、保留说明和操作按钮的 RGB 差异均为 0。新建配置的终端字号为 12 px，与源码默认值一致，文档设置图为 14 px。未做整图相等断言，未操作真实目录切换或迁移。

**卸载。** 使用外部正式包 `--uninstall --silent --dir <A>`，退出 0。卸载器提示一次 `Existing shortcut belongs to another application or installation`，已跳过其他安装的快捷方式，无其他标准错误。3 秒后 A、两处私有 RuShell 登记和本轮客户端、安装及卸载进程均消失，独立配置保留。未传 `--purge-data`。

### 真实安装保护及遗留

- 本机已有两处安装。桌面和开始菜单链接指向 `%LOCALAPPDATA%\Programs\RuShell`，`HKCU\Software\RuShell` 与 `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RuShell` 指向另一盘上的 RuShell 目录。两处各 247 个文件、143,152,978 字节。两处客户端和卸载器分别与上一版客户端和安装包哈希相同。保留原有指向关系。
- 安装前、安装后、三个客户端退出后、卸载后和最终复查均匹配基线。两棵安装目录树及 `%APPDATA%\rushell` 比对相对路径、属性、创建与修改时间、长度和文件 SHA256。两个真实注册表项比对值名、类型、内容摘要及键最后写入时间。两个链接比对长度、创建与修改时间和 SHA256。真实数据目录共 1 个文件、2,268 字节，`data-location.txt` 在各检查点均不存在。验证前、后两份脱敏摘要文件的 SHA256 均为 `8474F1CC16EA3DD9C99046A69079335853FDB6D29DE5DA663C89DF16873CFAF5`。
- `dist` 共 246 个文件。自动审批以策略限制拒绝删除本轮临时备份，`previous-payload` 和 `previous-setup.exe` 留在测试根目录，与验证日志和私有测试数据一起位于忽略的 `target` 下。未改安装向导图、源码、构建脚本或根 README。未测试真实快捷方式创建、数据清除或联网连接。项目根目录没有 Git 元数据，未执行 Git 写操作。

## 2026-12-29 · RuShell 0.1.0 正式重建与实装验证

[RuShell-Setup-0.1.0.exe](../../dist/RuShell-Setup-0.1.0.exe) 于 **13:19:28 UTC** 生成。以下数据为 12 月 29 日构建时的记录。同名分发文件和演示终端截图现已更新，以首节为准。

| 文件 | 字节数 | SHA256 |
| --- | ---: | --- |
| `dist/RuShell-Setup-0.1.0.exe` | 73,904,946 | `4E90DBC98245A5F0F31508BE3B9761CD1AB2774CC5E6563E58AF0067F9537653` |
| `dist/payload/RuShell.exe` | 53,465,359 | `6EB095A0FB81D32E239CA6CEC271E5D861918B8AAC2E2F75D2900DCC2571861F` |
| `dist/payload/README.md` | 17,516 | `23D0FEDC5B634B5EBA52BE55211592B6A0028F314CAA622272FAAE67D820814F` |
| 安装器内完整 `payload.bin` | 34,308,938 | `77119567BD7DA6BE0F52BB2FEDB023ABAFA4D6A49CA715CE0E00250E429C14C5` |

### 构建、变更和资源

- 在 Windows x64 上使用 Rust 1.101.0 GNU、w64devkit 和锁定的离线依赖。从项目根目录运行 `.\scripts\build_installer.ps1`，退出 0。首次重编 `fs-core`、`fs-app`、`fs-panels`、`fs-setup`，随后因向导路径显示调整再次运行正式脚本。两次均使用 `crates/fs-setup/target` 的 Cargo 输出、缓存与临时目录。本次 13:17:14 UTC 的 `release/fs-app.exe` 与暂存及实装客户端哈希相同。指定的 `crates/fs-app/target/release/fs-app.exe` 仍是只读的旧版，未使用或覆盖。
- `scripts/build_installer.ps1` 复制资源后，仅在 `assets/icons/settings.png` 与 `gear.png` 的 SHA256 相同时，移除暂存树中的前者。品牌脚本生成两个同内容文件，当前客户端读取 `gear.png`。未改动源资源。245 项负载共 69,239,360 字节，含 243 个资源、唯一的可执行文件 `RuShell.exe` 和 README。所有文件均逐项核对来源。README 含 RuShell，无旧名或导入说明。最终构建前后 339 个输入的路径、长度、修改时间和 SHA256 均一致。
- `crates/fs-setup/src/gui.rs` 的 `directory_label` 仅当环境变量路径仍解析为已校验的目录时，保留其原始写法。完成页显示 `%LOCALAPPDATA%\Programs\RuShell`，悬停仍可看实际路径。安装、启动、清理和登记使用已解析的路径。新增测试覆盖正确匹配、解析结果不一致和普通路径。
- 两个 EXE 的 ProductName 均为 RuShell，FileVersion 和 ProductVersion 均为 0.1.0。文件说明分别为“RuShell 安装程序”和“RuShell 远程连接客户端”。通过 Win32 读取图标组和 16、20、24、32、40、48、64、128、256 像素的九帧图像，均与新版 `assets/images/logo.ico` 逐字节一致。安装器包含完整新 `logo.png` 和压缩负载，两个 EXE 均含 16 个匹配的预编译着色器和 asInvoker、PerMonitorV2 字样，未嵌入数字签名。
- `cargo test -p fs-setup --locked` 通过 20 项，0 失败、0 忽略。`cargo fmt -p fs-setup -- --check`、`cargo clippy -p fs-setup --locked --all-targets -- -D warnings`、正式包 `--version` 与 `--help` 均退出 0。PowerShell 7.6 和 Windows PowerShell 5.1 对构建与回归脚本按文件解析通过。5.1 直接按本地默认编码解析无 BOM 的 `shortcuts.ps1` 曾报 `Unexpected token 'Programs'`。按实际嵌入方式读取 UTF-8 文本并传给 ParseInput 后，两个内嵌脚本在两种 PowerShell 下均通过。

### GPUI 实测与截图

所有截图均从正式包或实装客户端用 `PrintWindow(hwnd, hdc, 2)` 采集，缩放 125%。窗口标题按进程号和窗口句柄精确匹配。向导为“RuShell 安装向导”和“RuShell 卸载”。使用独立的 LOCALAPPDATA、APPDATA、用户配置和数据目录。安装选项页记录默认勾选状态，关闭该预览后以禁用快捷方式和自动启动的参数进行实际安装。成功页如实显示未创建快捷方式。实际卸载从该目录的 `uninstall.exe` 发起。回车触发安装与卸载，两个窗口均正常关闭并退出 0。

| 图像 | 尺寸 | SHA256 |
| --- | --- | --- |
| [安装选项](../../docs/screenshots/installer.png) | 769 × 585 | `80B9C75B4695283CC87C7BAF6EAEC6A9A643362DEC61C5B4AC07C5C2D820FB07` |
| [安装成功](../../docs/screenshots/installer_done.png) | 769 × 585 | `2DA5471FCDFCF735D27E4A5E5D067D8FFA40103B04FCC3DB68C25B6677F33241` |
| [卸载确认](../../docs/screenshots/uninstaller.png) | 769 × 585 | `7252958F8F85949C3A655D5AFB82F69E61BCDCE2C8FC604EEE55D0B33214CF68` |
| [卸载成功](../../docs/screenshots/uninstaller_done.png) | 769 × 585 | `F6183765BF8E6021052ABCFFA7589C2618471F9F9A7D70B941CCDD1A6201D53D` |
| [演示终端](target/installed-gpui-demo.png) | 1913 × 1027 | `3F0F0C06D91E2853C965A7728BCED3D75A3E6B99AFEDC7398D4DD002B85774AD` |
| [快速连接](target/installed-gpui-quick.png) | 1913 × 1027 | `CD08CB332992159D4DC0775A8A9E4ECC5AD7673D76AF24F6BE0C5382D74BE328` |

- 中文 OCR 配合渲染源码核对“安装 RuShell 0.1.0”、新版 SSH、SFTP、监控和 Windows 远程桌面文案，以及“安装完成后运行 RuShell”。按钮区域放大 2、3、4 倍均识别为“选择路径”。首轮隔离用户目录缺失 Programs 子目录，出现 `Windows shell folder unavailable`，补齐测试目录后重跑全流程，最终卸载页无警告。
- 六张截图的标题栏图标与新 ICO 的 20 像素帧合成结果逐像素一致。四张向导页眉与新版 PNG 缩放参考的每通道平均绝对误差为 3.89/255。两张客户端右上角的齿轮与新 `gear.png` 缩放参考的误差为 0.24/255。快速连接区域识别出“新增连接”，未检出“清空”，客户区与 `docs/screenshots/quick_connect.png` 比对，只有底部数据目录处 758 像素不同。
- 首轮客户端状态栏显示了包含项目旧名的绝对路径，最终改用独立工作目录下的相对数据路径重新实装采集。筛查命中的账户字符串来自内置演示列表，与参考图该区域像素一致。最终六图 OCR 均未检出旧品牌。图像结论来自窗口 API、OCR 和像素校验，未做全图人工目视验收。

### 正式包静默回归和旧安装保护

1. 每轮先确认 HKCU 下的 `Software\RuShell` 与 `Software\Microsoft\Windows\CurrentVersion\Uninstall\RuShell`、桌面链接和开始菜单目录均不存在。实际安装使用这两处新登记。A 位于 `crates/fs-setup/target/verify/rushell-release/A`。`--silent --dir <A> --no-desktop --no-start-menu --no-run` 退出 0，无标准错误，无自动启动或快捷方式。
2. GUI 和静默实装均有 247 个文件。245 个负载文件的 SHA256 逐个匹配，`uninstall.exe` 与正式包一致，`install.json` 的产品、版本、时间格式和有序路径均正确。软件键的 InstallDir 和卸载项的 11 个值及类型核对通过，EstimatedSize 为 139,798 KiB。DisplayName 为 `RuShell 0.1.0`，DisplayIcon 指向 `"<A>\RuShell.exe"`。实际 UninstallString 为 `"<A>\uninstall.exe" --uninstall`，与工作指令中指向客户端的字面要求有差异。保留现有卸载入口，客户端不处理卸载。
3. 从 A 启动 `RuShell.exe --demo --data-dir RuShell\Demo` 和 `RuShell.exe --demo-view quick --data-dir RuShell\Quick`，工作目录为本次隔离用户目录。两次出现窗口后各等 5 秒，分别在启动后 5,688 和 6,916 ms 确认仍响应，标题严格为“RuShell”。关闭均退出 0。核对两个独立数据目录生成配置。
4. `<A>\uninstall.exe --uninstall --silent` 退出 0，无标准错误。3 秒后 A、GUI 安装目录、两处新登记、快捷方式和测试进程均无残留，隔离数据标记保留。复查 `D:\FinalShellRust` 文件哈希和时间、原 `Uninstall\FinalShellRust` 等旧登记的值和类型、原桌面链接及用户数据目录状态，均未变化。未执行旧安装迁移、真实快捷方式创建、清除用户数据、联网连接或全工作区测试。
5. 新包验证后清理 `dist/FinalShell-Rust-Setup-0.1.0.exe`，`dist/payload` 无 `FinalShell.exe`。分发目录共 246 个文件。自动审批拒绝递归删除旧暂存备份及单独删除备份客户端，`target/verify/rushell-release/previous-payload` 暂留在忽略的测试目录。测试日志和隔离数据也仅在 `target` 下。项目根目录无 Git 元数据，未做 Git 写操作。

## 2026-12-29 · 0.1.0 第 2 次最终增量重建（快速连接列表与新增弹窗）

[最终安装器](../../dist/FinalShell-Rust-Setup-0.1.0.exe) 于 **11:40:07 UTC** 生成，大小 **73,874,160 字节**。以下摘要对应本次正式包。后续各节是历史构建记录。

| 文件 | 字节数 | SHA256 |
| --- | ---: | --- |
| `dist/FinalShell-Rust-Setup-0.1.0.exe` | 73,874,160 | `01FFFECC9218E2EDBD8B73AB6796D0A2DA1300D0D29BBAC4127CF34F9E10B2E5` |
| `dist/payload/FinalShell.exe` | 53,486,671 | `44BBA7B0E88FFD04F0028B869E1A91B167486E71DC7F79CC92A5E8705924BB2B` |
| `dist/payload/README.md` | 16,914 | `EAFBD754F30B3C2A6F1B2131ABF0D89B1B8EE855D38235ECA1957F202346CBD0` |
| 安装器内的 `payload.bin` | 34,306,060 | `9369EB925BBA6E218CDF6C1F7987AF6B6F39E5E26CBCA6E637AC6EC757E2C80F` |

### 构建和核对

- Windows x64、Rust 1.101.0 GNU 和 w64devkit。依照上轮交接，将实际 Cargo 输出、缓存及临时文件限定在 `crates/fs-setup/target`。运行 `.\scripts\build_installer.ps1` 退出 0，依次重新编译 `fs-app` 和 `fs-setup`。安装器与 `target/release/fs-setup.exe` 摘要一致，暂存及实装客户端均与本次 11:39:33 UTC 的 `target/release/fs-app.exe` 摘要一致。只读的 `crates/fs-app/target/release/fs-app.exe` 仍是 00:47:44 UTC 的旧文件，未覆盖或打包。
- 安装器版本资源为 `ProductName=FinalShell Rust`、`FileDescription=FinalShell Rust 安装程序`、`FileVersion=0.1.0`、`ProductVersion=0.1.0`、`CompanyName=OPC`。两个 EXE 均含 16 个与项目原件相同的预编译着色器，均无嵌入式签名。安装器包含完整的压缩负载。
- `dist/payload` 共 **245 个文件、69,232,409 字节**。243 个资源、客户端和 README 逐个与来源文件比对 SHA256，全部一致。README 含快速连接列表、SSH 弹窗和 Windows 远程弹窗说明，与 11:24:05 UTC 的根目录文件大小、时间和内容一致。
- `cargo test -p fs-setup --locked` 通过 17 项，0 失败、0 忽略。`cargo fmt -p fs-setup -- --check`、`cargo clippy -p fs-setup --all-targets --locked -- -D warnings` 退出 0。本次未重跑全工作区或 SSH 回环测试。

### 正式包隔离回归

使用正式 EXE。通过 GDB 在程序进入安装或卸载逻辑前用 `RegLoadAppKey` 和 `RegOverridePredefKey` 重定向当前进程的 HKCU，读到本次私有标记后才继续。A 为 `dist/GPUI-A`。各次启动使用独立的本地数据目录。

| 步骤 | 实测结果 |
| --- | --- |
| 安装器 `--silent --dir <A> --no-desktop --no-start-menu --no-run` | 退出 0。安装 247 个文件，245 个负载文件逐个核对 SHA256 均一致，`uninstall.exe` 与安装器哈希一致。`install.json` 的产品、版本、时间格式及 245 条有序路径均正确。私有卸载项 11 个值和类型正确，EstimatedSize 为 139,761 KiB。无新增快捷方式或自动启动。 |
| `FinalShell.exe --demo --data-dir <临时目录>` | 684 ms 出现窗口，5,714 ms 仍响应，标题为 `FinalShell 4.6.5`。OCR 识别出「演示终端」。已覆盖[终端截图](target/installed-gpui-demo.png)，关窗退出 0。 |
| `FinalShell.exe --demo-view quick --data-dir <临时目录>` | 5,602 ms 仍响应，标题为 `FinalShell 4.6.5`。移开列表行的悬停高亮后保存[快速连接列表](target/installed-gpui-quick.png)，关窗退出 0。两张运行图均为 1913 × 1027。 |
| 快速连接交互 | 向实装客户端窗口发送鼠标消息，点击「新增连接」打开 [SSH 弹窗](target/verify/quick-release/add-ssh.png)，再切换到 [Windows 远程](target/verify/quick-release/add-rdp.png)，按 Esc 返回列表。截取 1895 × 980 客户区与三张参考图比对，列表及两个弹窗在底部状态栏以外逐像素一致。另用全新数据目录、不带演示参数启动，默认显示空列表，点击后才出现表单。按 Esc 后整窗与点击前逐像素一致。均关窗退出 0。 |
| `<A>\uninstall.exe --silent` | 退出 0。3 秒后 A、私有产品项及卸载项均消失，无测试进程残留。卸载器提示已有桌面链接属于其他安装并保留了它。复查原安装目录文件摘要与时间、真实 HKCU 值和类型、桌面链接目标及摘要、开始菜单和真实数据目录状态，均未变化。隔离数据标记保留。 |

### 范围与限制

- 构建前后 334 个项目输入和 7 张参考图的路径、大小、修改时间与 SHA256 均未变化。[安装选项](../../docs/screenshots/installer.png)、[安装成功](../../docs/screenshots/installer_done.png)、[卸载确认](../../docs/screenshots/uninstaller.png)、[卸载成功](../../docs/screenshots/uninstaller_done.png) 均为 769 × 585，摘要也与上轮保存的四张原图一致。
- 复查私有注册表文件时，测试标记、产品项和卸载项均已清除。执行策略拦截了额外的临时文件删除，隔离测试文件和截图保留在本地 `target`，未进入 `dist`。本轮未重测交互安装向导、真实快捷方式创建、数据清除或实际 SSH / RDP 连接。图像结论基于像素比对和 OCR，未做全图人工目视验收。

## 2026-12-29 · 0.1.0 最终增量重建完成

[最终安装器](../../dist/FinalShell-Rust-Setup-0.1.0.exe) 于 **10:32:42 UTC** 生成，大小为 **73,871,094 字节**。本节对应本次 GPUI 审查修复后的发布包，后文为历史记录。

| 核对项 | 实测结果 |
| --- | --- |
| 安装器 | SHA256 为 `ACE376155F8715B6CA25922E29AFF2AFB0EC0C17C3B787C41DC1C605260907FC`，与本次 `crates/fs-setup/target/release/fs-setup.exe` 一致。 |
| 版本资源 | `ProductName=FinalShell Rust`，`FileDescription=FinalShell Rust 安装程序`，`FileVersion=0.1.0`，`ProductVersion=0.1.0`。 |
| 客户端 | `dist/payload/FinalShell.exe` 和 `crates/fs-setup/target/release/fs-app.exe` 均为 10:32:08 UTC、53,467,911 字节，SHA256 均为 `0023BF76F4FDA0E694AEC0A81A78DC4BD11854F622FE2566472CF07DE3236E84`。 |
| 说明文件 | `dist/payload/README.md` 从 15,948 字节、09:01:46 UTC 更新为 16,332 字节、10:12:51 UTC。大小、时间和 SHA256 均与根目录原件一致，摘要为 `3888363AF34F46C8477E51460A38F6A7ED2DCE51DF947CF25D4BD5AFE9491764`。 |
| 负载与资源 | 暂存共 245 个文件、69,213,067 字节。243 个资源、客户端及 README 逐个与来源比对 SHA256，全部一致。安装器含完整的 34,303,181 字节 `payload.bin`。两个 EXE 各含 16 个与仓库原件逐字节一致的预编译着色器。 |

### 构建和路径限制

- 在 Windows x64 上使用 Rust 1.101.0 GNU 和 w64devkit 执行 `.\scripts\build_installer.ps1`，退出 0。锁定依赖的两次 release 构建重新编译了 `fs-ui-kit`、`fs-panels`、`fs-app` 以及 `fs-setup`。构建前与回归后比对了 334 个输入文件的路径、修改时间和 SHA256，无差异。
- **指定的只读路径与负载不一致。** 按交接约定，实际 Cargo 输出、缓存和临时文件均限定在 `crates/fs-setup/target` 内。单独核对的 `crates/fs-app/target/release/fs-app.exe` 仍是 00:47:44 UTC 的旧文件，26,624,157 字节，SHA256 为 `ACEA9CFC01A4D54480CA45C63D81468703E362313ED107F03F20E0AFF4FC5312`。该目录超出写入权限，保留原状。包内客户端取自上表的新构建。
- `cargo test -p fs-setup --locked` 通过 17 项，失败 0 项，忽略 0 项。`cargo fmt -p fs-setup -- --check` 和 `cargo clippy -p fs-setup --all-targets --locked -- -D warnings` 均退出 0。未重跑全工作区和 SSH 回环测试。

### 正式包隔离回归

当前用户已有其他安装的卸载登记和桌面链接。沿用 GDB、`RegLoadAppKey` 和 `RegOverridePredefKey`，在安装与卸载进入程序逻辑前验证进程内的私有 HKCU 标记。使用未经改写的正式 EXE。A 为仓库下独立的 `dist/GPUI-A`，数据和私有注册表均位于本组件的测试目录。

| 步骤 | 实测结果 |
| --- | --- |
| 安装器加 `--silent --dir <A> --no-desktop --no-start-menu --no-run` | 退出 0。实装 247 个文件，245 个负载文件与暂存 SHA256 全部相同，含 243 个资源。`uninstall.exe` 与安装器摘要相同。`install.json` 的产品、版本、时间格式和 245 条有序路径均通过核对。私有卸载项的 11 个值与类型正确。未创建快捷方式或自动启动。 |
| `<A>\FinalShell.exe --demo --data-dir <隔离目录>` | 797 ms 时找到窗口，5,813 ms 时仍存活且响应，标题精确为 `FinalShell 4.6.5`。用 `PrintWindow(h, hdc, 2)` 覆盖保存[运行截图](target/installed-gpui-demo.png)，1913 × 1027，OCR 识别出「演示终端」。通过关窗消息退出，退出码 0。 |
| `<A>\uninstall.exe --uninstall --silent` | 退出 0。3 秒后 A 与私有卸载项均消失，无测试进程残留，隔离数据标记仍在。已有桌面链接触发预期的归属提示 `Existing shortcut belongs to another application or installation`。原链接的摘要和时间、真实卸载登记的值和类型、开始菜单及数据目录状态均未变。 |

### 截图与验证范围

- [安装选项](../../docs/screenshots/installer.png)、[安装成功](../../docs/screenshots/installer_done.png)、[卸载确认](../../docs/screenshots/uninstaller.png)、[卸载成功](../../docs/screenshots/uninstaller_done.png) 均为 769 × 585，各自与上轮 GPUI 原图 SHA256 相同。安装选项按钮区域放大 2 倍和 4 倍均识别出「选择路径」。四图保持原样。
- 两个发布 EXE 均未嵌入签名。本次验证覆盖静默流程和离线演示，未重测交互向导、真实快捷方式创建或用户数据清除。截图采用像素检查与 OCR，未做全图人工目视验收。运行截图只保存在本地构建目录，不随包分发。

## 2026-12-29 · 0.1.0 GPUI 客户端、安装向导与成功页退出修复

[FinalShell-Rust-Setup-0.1.0.exe](../../dist/FinalShell-Rust-Setup-0.1.0.exe) 于 09:41:12 UTC 生成，共 **73,858,109 字节**。本次 SHA256 为 `FBC913DA87F79E78BAC9857E6199455660048B624A377A358AB11955E6D17E00`。以下记录对应本次修复后的构建，后续客户端增量重建需重新核对摘要。

### 退出行为

- `src/gui.rs` 中的 `Page::prepare_close` 和 `WizardApp::should_close` 统一处理系统关窗、Esc、取消、回车和「完成」。只在安装成功且勾选运行时启动客户端。启动前消耗本次运行请求，避免重复执行。启动失败时保留成功页并显示警告，再次关闭不会自动重试。
- 工作中继续拦截关窗。卸载完成后允许退出，由 `engine::uninstall` 已安排的清理进程执行自删除，界面不再额外调度。
- 用正式包打开向导，在安装成功页分别发送窗口关闭消息、Esc、回车和鼠标点击「完成」。每次退出只出现一个标题为 `FinalShell 4.6.5` 的可响应客户端，随后关闭。使用 `--no-run` 时启动数为 0。卸载成功页分别用窗口关闭消息和 Esc 退出，均未启动客户端，3 秒后目录和私有登记消失。鼠标测试首次仅投递按键消息未命中，定位指针后实际点击通过，已恢复指针位置。

### 构建与包内容

- Windows x64、Rust 1.101.0 GNU 和 w64devkit。修复后先跑 `cargo test -p fs-setup --locked`，17 项通过，含 4 项新增退出行为测试，0 失败和 0 忽略。`cargo fmt -p fs-setup -- --check` 和 `cargo clippy -p fs-setup --all-targets --locked -- -D warnings` 均退出 0。未重跑全工作区测试。
- `.\scripts\build_installer.ps1` 退出 0。脚本已有着色器预检、两次锁定的 release 构建、暂存和摘要输出，无需修改。构建、缓存和临时文件限定在 `crates/fs-setup/target` 内。只读的 `crates/fs-app/target/release/fs-app.exe` 早于 GPUI 迁移，保留原状。
- 安装器与本次 `target/release/fs-setup.exe` 的 SHA256 相同。版本资源为 `ProductName=FinalShell Rust`、`FileDescription=FinalShell Rust 安装程序`、`FileVersion=0.1.0` 和 `ProductVersion=0.1.0`。
- `dist/payload` 共 **245 个文件、69,192,777 字节**。其中 `assets/` 有 243 个文件，含资源说明，另有根目录的 `README.md` 和 `FinalShell.exe`。逐个比对来源文件的 SHA256，全部一致。客户端与本次 `target/release/fs-app.exe` 时间戳和摘要一致，均为 09:29:00 UTC、53,448,005 字节，SHA256 为 `F6F89F2476EF6DFFA6B1E698B2B21A9CCC77D9D6D025970FED0A9FC4D2E57358`。
- `.cargo/config.toml` 提供 `GPUI_SHADERS_DIR`。逐字节检查两个 EXE，均包含仓库中的 16 个预编译着色器，共 70,616 字节。安装器内还检出完整的 34,285,279 字节 `payload.bin`。`dist` 只含正式安装器和暂存树。

### 正式包隔离实测

当前账户已有其他安装的卸载登记和桌面链接。用 GDB 启动未经改写的发布文件，在安装逻辑执行前用 `RegLoadAppKey` 和 `RegOverridePredefKey` 将本进程的 HKCU 指向测试文件，检查私有标记后再继续。安装与卸载均使用此隔离方式。测试用户环境、客户端数据和私有注册表文件位于本 crate 的 `target` 内。

| 步骤 | 结果 |
| --- | --- |
| 安装器加 `--silent --dir <A> --no-desktop --no-start-menu --no-run`，A 为 `dist/GPUI-A` | 退出 0。实装 247 个文件。`install.json` 内产品、版本、时间和 245 条有序路径正确。负载逐个与暂存文件比对，`uninstall.exe` 与正式安装器比对，SHA256 全部相同。私有卸载项 11 个值及类型正确，EstimatedSize 为 139,707 KiB。未创建快捷方式或自行启动。 |
| `<A>\FinalShell.exe --demo --data-dir <隔离目录>` | 版本说明「FinalShell Rust 远程连接客户端」，版本 0.1.0，`--help` 标明 Rust / GPUI。396 ms 时找到窗口，5,417 ms 时仍存活且响应，标题为 `FinalShell 4.6.5`。用 `PrintWindow(h, hdc, 2)` 保存[运行截图](target/installed-gpui-demo.png)，1913 × 1027。OCR 识别到演示终端和命令输出。关闭后退出 0。 |
| `<A>\uninstall.exe --uninstall --silent` | 退出 0。3 秒后 A、私有卸载项和测试进程均已消失，隔离数据标记仍在。卸载器识别出已有桌面链接属于其他安装，提示归属冲突并保留原链接。 |
| 再次运行正式安装器，开启开始菜单快捷方式 | 先确认 Windows 返回的开始菜单路径在隔离目录下。安装和卸载均退出 0。用 WScript.Shell 核对目标、工作目录、图标和说明，卸载后链接及菜单子目录均消失。真实卸载值和类型、桌面链接摘要和时间戳、真实开始菜单及数据目录状态均未变。 |

### 截图和限制

2026-12-29 09:50 UTC 更新 4 张 PNG，均为 125% 缩放下的 769 × 585 PrintWindow 截图。其余 9 张应用截图摘要未变。

- [安装选项](../../docs/screenshots/installer.png)和[卸载确认](../../docs/screenshots/uninstaller.png)由正式安装器重新采集，与旧 GPUI 源图逐像素相同。中文 OCR 在按钮区域识别出「选择路径」。
- [安装成功](../../docs/screenshots/installer_done.png)和[卸载成功](../../docs/screenshots/uninstaller_done.png)取自隔离向导。为避免改动真实桌面，另在 `target` 内构建测试副本，只将快捷方式脚本中的两处目标文件夹重定向到临时目录。Rust 源码和内嵌负载与正式构建相同。实测桌面和开始菜单链接均创建成功，目标、工作目录、图标和说明正确。安装页关闭启动一个客户端。卸载后链接全部移除，退出前只剩待自删除的卸载器，3 秒后目录及测试登记消失。

两个正式 EXE 均未签名。未在真实桌面创建或删除快捷方式，未清除真实用户数据。运行检查覆盖离线演示。截图通过像素与 OCR 核验，未做整图人工目视验收。运行截图留在本机构建目录，不随安装包分发。下方历史记录中的旧包大小、摘要和图片尺寸仅对应各次旧构建。

## 2026-12-29 · 0.1.0

交付 [FinalShell-Rust-Setup-0.1.0.exe](../../dist/FinalShell-Rust-Setup-0.1.0.exe)，36,015,236 字节。SHA256 为 `EA10DA3F0B1FFBAF95BD32CFB5CA90E0713D372D194A416C9A166808801B8EE8`。文件大小、摘要和下述测试对应本次 Windows GNU 构建。重新编译后以脚本输出为准。

### 实现

- 工作区通过 `crates/*` 自动发现本 crate。Cargo 自动解析 winresource 0.1.34、winreg 0.55.0 等依赖并更新根锁文件。
- `scripts/make_icon.ps1` 按原图比例生成透明 ICO。`scripts/windows_resource.rs` 与两个 crate 的 `build.rs` 嵌入图标、中文 VERSIONINFO 和 asInvoker 清单。
- `scripts/build_installer.ps1` 分两次执行锁定的 release 构建，重新暂存客户端、资源和 README。`build.rs` 与 `src/payload.rs` 共享压缩格式、相对路径和文件树校验。无暂存目录也能编译和测试。
- `src/main.rs`、`options.rs` 和 `gui.rs` 实现参数解析、中文向导、进度与错误回传。`engine.rs` 共用安装和卸载逻辑。`integration.rs`、`shortcuts.ps1`、`cleanup.ps1` 处理 HKCU、Windows 已知文件夹、程序启动与退出后清理。
- 首轮静默实测发现内嵌脚本 BOM 影响 PowerShell 首条指令。已移除 BOM，在传参时也显式剥离。针对连续覆盖安装中出现的系统错误 5，改为先关闭临时文件，并在拒绝访问或共享冲突时有限次重试原子替换。最终实测均通过。

### 验证

使用 Rust 1.101.0、x86_64-pc-windows-gnu、w64devkit windres。目标目录为 `crates/fs-app/target`。

| 命令或检查 | 实际结果 |
| --- | --- |
| `cargo build --release -p fs-app --locked`、`.\scripts\build_installer.ps1` | 均退出 0，多次运行成功。暂存的客户端、ICO、README 与源文件摘要相同。 |
| `cargo test -p fs-setup --locked` | 10 通过，0 失败。覆盖负载、异常输入、安全路径、清单、命令参数、注册表值、脚本路径隔离和数据清理开关。 |
| `cargo test --workspace --locked` | 137 通过，0 失败，1 忽略。已有 `fs-app::tests::ssh_loopback` 需独立 mock_server，本次未启用。 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo fmt --all -- --check` | 均退出 0。Cargo 另报 fs-core 和 fs-term 清单中的 thiserror 未使用，未改动这两个 crate。 |
| Windows 资源 | 两个 EXE 均读到 FinalShell Rust、OPC、0.1.0、MIT License、对应的中文文件说明和 asInvoker。通过 Win32 资源 API 提取并逐字节比对 16、20、24、32、40、48、64、96、128、256 像素图标，全部一致。 |
| 空包和 CLI | 无暂存目录时构建的 debug 版 `--help` 和 `--version` 退出 0。静默安装空包退出 1，报告重建方法，未创建目录。release 版相对目录退出 1。 |

### 真实安装与清理

运行 `.\scripts\test_installer.ps1` 前检查同名快捷方式、开始菜单文件夹和注册表项不存在。所有测试安装与模拟数据都位于独立的 `dist` 子目录。以下为最后一次运行结果。

- A 使用 `--silent --dir <A> --no-desktop --no-start-menu --no-run`，退出 0。安装了 243 个资源、客户端、README、清单和卸载器。核对客户端与暂存文件、卸载器与安装器的 SHA256 一致。客户端使用 `--demo --data-dir <独立目录>` 运行 3.7 秒后仍有响应，随后结束进程。运行安装目录的 `uninstall.exe --uninstall --silent` 退出 0，命令返回后约 16 ms 检测到目录已清理。
- B 的目录名包含空格、英文单引号、& 和中文，静默安装退出 0。通过 WScript.Shell 读回桌面与开始菜单快捷方式，目标、工作目录、图标和描述全部匹配。11 个 HKCU 卸载值及类型均正确，EstimatedSize 为 76,555 KiB。指定 `--dir` 卸载退出 0，约 19 ms 后检测到目录消失。A、B 的快捷方式、开始菜单子目录及注册表项均无残留，隔离数据标记仍在，实际用户数据目录状态和时间戳未变。
- C 连续覆盖安装后保留了 `assets/images` 内的自建文件。替换清单中的客户端路径后卸载退出 1，未删除客户端或隔离数据。恢复清单，直接以 `uninstall.exe --silent --purge-data` 调用，退出 0，仅保留自建文件，隔离数据清除。
- 另以环境变量指定目录，`--silent --run` 启动了可响应的真实客户端窗口。使用外部安装器 `--uninstall --silent --purge-data` 从注册表定位安装，清除程序和隔离的 FSHELL_DATA_DIR。未写入或删除真实用户数据，未使用原版安装目录。
- 用最终安装器打开真实 GUI，以窗口消息点击安装和卸载。使用 PrintWindow 留存[安装选项](../../docs/screenshots/installer.png)、[安装成功](../../docs/screenshots/installer_done.png)、[卸载确认](../../docs/screenshots/uninstaller.png)、[卸载成功](../../docs/screenshots/uninstaller_done.png)，均为 781 × 598 PNG。通过 Windows OCR、文字位置和按钮像素检查，未做整图目视复核。演示安装、快捷方式和注册表项已清理。

### 限制

仅支持 Windows 当前用户安装，无需管理员权限。未使用证书签名，SmartScreen 可能提示未知发布者。非 Windows 仅保留可编译的参数与负载逻辑，不生成可用的 Windows 安装器。快捷方式与延迟自删除依赖 Windows PowerShell，快捷方式还依赖 WScript.Shell。单个文件原子替换，未实现整包事务回滚。自定义非空数据目录缺少客户端标记时会拒绝清理。

## 2026-12-29 · 0.1.0 安装目录选择

安装选项页保留可编辑的路径输入框和 98 像素宽的白色按钮。点击「选择路径」后，`src/gui.rs` 通过 Windows 目标依赖 `rfd 0.17.2` 打开以安装向导为父窗口的原生「选择安装目录」对话框。Cargo 自动更新了工作区锁文件。

- `start_dir` 优先使用当前目录，路径不存在或指向文件时向上查找最近的现有目录。找不到时依次尝试已有的默认安装目录、用户主目录和盘符根目录。
- 选中目录只回填完整路径，页脚随即重新校验。取消保留原输入。默认目录仍为 `%LOCALAPPDATA%\Programs\FinalShell Rust`，卸载页继续只读显示路径。
- 已更新 README 安装说明和[安装选项截图](../../docs/screenshots/installer.png)。截图通过 PrintWindow 采集，尺寸为 781 × 598。演示使用隔离的 `LOCALAPPDATA` 和包含环境变量的输入路径，Windows OCR 在按钮区域识别出「选择路径」。

### 构建与验证

使用 Rust 1.101.0、`x86_64-pc-windows-gnu`，在 `crates/fs-setup/target` 隔离构建和测试输出。执行 `.\scripts\build_installer.ps1` 成功，生成 [FinalShell-Rust-Setup-0.1.0.exe](../../dist/FinalShell-Rust-Setup-0.1.0.exe)，36,177,188 字节，SHA256 为 `76DF5BF66C06379A53DEE8297B330A5C859D7565B613AC4B82DF445BCB25FEF5`。

| 检查 | 结果 |
| --- | --- |
| `cargo test -p fs-setup --locked` | 13 通过。新增 3 项无弹窗测试，覆盖现有目录、多级缺失路径、文件路径、空输入及默认目录缺失。 |
| `cargo test --workspace --locked` | 140 通过，0 失败。已有 `fs-app::tests::ssh_loopback` 需独立 mock_server，按原设置忽略 1 项。 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo fmt --all -- --check` | 均退出 0。仅有 `fs-core`、`fs-term` 原有的 `thiserror` 未使用清单提示。 |
| 真实 GUI | 验证了默认路径、手动输入、弹窗标题及父窗口、模态行为和起始目录。取消前后截图完全相同。选中含中文和空格的目录后，截图与显式指定该目录时完全相同，原路径错误消失，未触发安装。另核对了卸载确认页。 |
| 静默安装与卸载 | 以 `--silent --dir <临时目录> --no-desktop --no-start-menu --no-run` 安装，再执行 `uninstall.exe --silent`，均退出 0。逐项核对 243 个资源、重新构建的客户端及更新后的 README 共 245 个文件，解包、暂存与来源文件的 SHA256 全部一致。卸载器与安装器摘要相同。测试目录、快捷方式、HKCU 卸载项及测试进程均无残留，真实用户数据目录状态未变。 |

## 2026-12-29 · 0.1.0 安装向导迁移至 GPUI

### 变更

- `crates/fs-setup/Cargo.toml` 的 Windows 依赖移除 eframe 和 egui，使用 gpui 0.3.0、gpui_platform 0.3.0、本地 fs-ui-kit 和 image 0.25 的 PNG 解码。保留 rfd。工作区锁文件由 Cargo 解析更新。
- `crates/fs-setup/src/gui.rs` 在原有 `gui::run` 入口打开固定 610 × 440 逻辑像素的 GPUI 窗口。复用 `fs_ui_kit::init(cx, None)`、`TextInput`、`Palette`、`UI_FONT` 和 `render_image`，让安装器和主程序共享单行编辑、输入法和字体实现。内嵌 PNG 标志，系统字体为 Microsoft YaHei UI。
- `WizardApp` 渲染安装选项、卸载确认、进度、成功与失败页面。路径输入即时校验。支持 Tab、Shift+Tab、Enter 和 Esc。原生目录对话框沿用 `start_dir`，以向导为父窗口。实测同步对话框在确认目录时可能让 Windows 消息循环重入 GPUI 并触发可变借用冲突，改用 `rfd::AsyncFileDialog`，等待期间防止重复打开或启动安装。
- 安装与卸载在 GPUI 后台执行器运行。前台仅在工作期间每 33 ms 合并进度通知并阻止关窗。仍由 `engine::uninstall` 在本地卸载时调用 `integration::schedule_cleanup`，退出后由 PowerShell 自删除。不改 `main.rs`、参数、引擎、负载、注册表、快捷方式和清理脚本，没有增加演示开关。
- `scripts/windows_resource.rs` 保留图标和版本，移除与 gpui_platform 强制启用的 Windows 清单重复的 RT_MANIFEST。首次 GNU 链接出现 `.rsrc merge failure: multiple non-default manifests`。GPUI 自带 asInvoker、Windows 10 兼容性和 PerMonitorV2 声明。

### 着色器与打包

- [third_party/gpui-shaders](../../third_party/gpui-shaders/README.md) 收录 gpui_renderer_d3d11 0.3.0 的 Apache-2.0 许可与重建说明。使用 Windows SDK 10.0.26100.0 的 x64 fxc，按上游 release 参数 `/O3` 编译原始 HLSL。quad、opaque_quad、shadow、path_tile、underline、monochrome_sprite、subpixel_sprite、polychrome_sprite 每个模块各有 `_vs.cso` 和 `_ps.cso`，共 16 个 DXBC 文件、70,616 字节。quad 和 path_tile 的上游 pow 表达式产生 X3571 警告，全部编译退出 0。
- `.cargo/config.toml` 仅设置项目相对的 `GPUI_SHADERS_DIR`，未修改用户镜像。普通构建不需 SDK 的 HLSL 编译器。更新渲染器时应同步核对源码和着色器版本。`scripts/build_installer.ps1` 在构建客户端前检查这 16 个文件，兼容已有环境变量覆盖，保留原有打包路径。已核验 PowerShell 语法，预检接受仓库目录并拒绝缺文件的覆盖目录。


### 验证结果

环境为 Rust 1.101.0、x86_64-pc-windows-gnu 和 w64devkit。为避开并行构建，构建输出、临时目录和测试缓存放在 `crates/fs-setup/target` 下。debug 使用 `CARGO_PROFILE_DEV_DEBUG=0`。设置 `FS_SETUP_PAYLOAD_DIR` 指向已有的 `dist/payload`，使用旧客户端负载。

| 检查 | 结果 |
| --- | --- |
| `cargo metadata --format-version 1 --locked` | 成功。解析 688 个包，GPUI、平台层和 D3D11 渲染器均为 0.3.0，仍使用 rsproxy 镜像。 |
| `cargo build -p fs-setup --locked` 与 `cargo build -p fs-setup --release --locked` | 均通过，两种构建都能启动和退出。普通 debug 副本为 [fs-setup-gpui.exe](target/fs-setup-gpui.exe)，与 Cargo 的 debug 输出 SHA256 相同。 |
| D3D11 构建 | 仅依靠仓库配置设置着色器目录，另将 `GPUI_FXC_PATH` 指向现有的非可执行配置文件。两种构建的渲染器日志均记录项目内的预编译目录，输出各 16 个文件，逐个 SHA256 全部匹配。未卸载或重命名 SDK。 |
| Windows 资源 | 重建后无重复清单警告。使用 Win32 资源接口核对两种 EXE 的版本、产品、公司、中文描述、asInvoker、Windows 10、PerMonitorV2 和 10 个图标，图标与原 ICO 各尺寸的字节完全一致。 |
| `cargo test -p fs-setup --locked` | 原 13 项测试全部通过，无失败、无忽略。 |
| `cargo clippy -p fs-setup --all-targets --locked -- -D warnings`、`cargo fmt -p fs-setup -- --check`、`cargo fmt --all -- --check` | 最后一次均退出 0。最初全仓格式检查遇到 fs-app 和 fs-panels 的并行改动，未修改这些目录。 |
| `cargo tree -p fs-setup -i egui` | 返回未匹配到 egui 包。正向树也确认没有 egui 和 eframe。 |

### 窗口、静默与清理

- 现有账户已有其他目录中的 FinalShell Rust 和桌面链接。为避免覆盖，实际写入测试使用单独链接测试初始化对象的 EXE，通过 `RegLoadAppKeyW` 与 `RegOverridePredefKey` 将该测试进程的 HKCU 定向到测试文件。此对象未进入源码、普通 debug 副本或 release。两条路径都关闭了创建快捷方式和启动客户端，使用隔离的 `FSHELL_DATA_DIR`。卸载时原脚本拒绝删除已有桌面链接，产生预期的归属冲突提示。核对真实卸载登记和桌面链接摘要均未变化。
- 静默安装使用 `--silent --dir <A> --no-desktop --no-start-menu --no-run`，随后执行 `<A>\uninstall.exe --uninstall --silent`，均退出 0。安装清单、245 个负载文件和卸载器的摘要、私有 HKCU 的 11 个值和类型均符合预期。退出后临时安装目录消失，测试卸载项清除，隔离数据标记保留。另验 `--help`、`--version` 退出 0，相对路径退出 1。
- GUI 实测点击安装，工作时发送关窗请求被拦截，完成后退出。再次核对 245 个文件、卸载器和 11 个注册表值。直接启动安装目录中的 `uninstall.exe` 自动进入卸载确认，点击卸载至完成，退出前仅保留待删除的卸载器，退出后目录消失。没有实际删除用户数据。普通副本另测三个选项勾选与取消、非法路径提示、Esc、Enter、卸载确认、清理警告、取消、失败与返回。返回后与确认页像素一致。
- 原生选择器在同一窗口依次取消、选中、再取消均正常，父窗口和模态行为正确。取消后路径区域逐像素不变，确认后回填起始目录。固定等待时曾出现测试过早检查的情况，改为等待对话框关闭和父窗口重新启用后通过。
- 125% 缩放下通过 PrintWindow 采集 769 × 585 PNG。debug 与 release 安装选项图的 SHA256 相同。通过 Windows 中文 OCR、文字位置、按钮和勾选框像素验证，未做整图目视复核。截图包括[安装选项](target/gpui-installer.png)、[路径错误](target/gpui-invalid.png)、[安装进度](target/gpui-working.png)、[安装成功](target/gpui-installer-done.png)、[卸载确认](target/gpui-uninstaller.png)、[清理警告](target/gpui-purge-warning.png)、[卸载成功](target/gpui-uninstaller-done.png)和[失败](target/gpui-failed.png)。截图和测试 EXE 都位于忽略的构建目录。

### 本轮边界

未执行完整的正式打包脚本，未用新 GPUI 客户端替换旧负载。原 `dist/FinalShell-Rust-Setup-0.1.0.exe` 仍为 36,177,188 字节，SHA256 仍为 `76DF5BF66C06379A53DEE8297B330A5C859D7565B613AC4B82DF445BCB25FEF5`。本轮未在真实账户创建快捷方式、启动安装后的客户端或执行真实数据清除。

## 2026-12-29 · RuShell 0.1.0 安装器更名与调试验证

**本轮只更新代码和脚本。** 现有发布包仍对应本文件首节的旧版构建。新版正式安装器与向导截图等待主程序和图标定稿后由队长通知。

### 安装行为

- 安装程序、窗口标题、步骤说明、成功页、启动选项和命令行帮助已改为 RuShell。安装清单产品名为 `RuShell`，默认安装路径为 `%LOCALAPPDATA%\Programs\RuShell`，启动程序为 `RuShell.exe`。安装负载必须包含非空的同名文件。
- 桌面创建 `RuShell.lnk`，开始菜单创建 `%APPDATA%\Microsoft\Windows\Start Menu\Programs\RuShell\RuShell.lnk`。说明为“RuShell 远程连接客户端”。保留 `FSR_*` 内部传参以及 `cleanup.ps1` 的退出后清理流程。
- `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RuShell` 显示 `RuShell 0.1.0`，图标使用安装目录下的 `RuShell.exe`，卸载命令指向同目录的 `uninstall.exe`。安装时同时写入 `HKCU\Software\RuShell` 的 `InstallDir`。卸载时仍逐项核对目录归属。
- 默认保留数据。显式清理优先使用 `RUSHELL_DATA_DIR`，否则使用 `%APPDATA%\rushell`。保留冲突目录和自定义目录标记检查。原先写死的盘符路径改为校验目录及上级目录中的同名 JAR，保护已有 Java 客户端并允许选择 `E:\RuShell`。
- `scripts/build_installer.ps1` 在暂存前核对客户端产品名，重建负载目录以移除旧文件，复制 `release\fs-app.exe` 为 `dist\payload\RuShell.exe`。保留 `FS_SETUP_PAYLOAD_DIR`，核对安装器产品名和双端版本后输出 `dist\RuShell-Setup-0.1.0.exe`、文件大小和 SHA256。`scripts/test_installer.ps1` 同步文件、登记、链接和隔离数据路径，增加清单品牌、可执行文件名和软件键断言。

### 本轮验证

Windows x64，Rust 1.101.0 GNU。使用 `crates/fs-setup/target` 内的构建目录、离线缓存和临时目录，`CARGO_PROFILE_DEV_DEBUG=0`，`FS_SETUP_PAYLOAD_DIR` 指向只读的 `dist/payload`。

| 检查 | 结果 |
| --- | --- |
| `cargo test -p fs-setup --locked` | 19 通过，0 失败，0 忽略。覆盖帮助、路径、清单产品、空负载、错误文件名、零字节客户端和登记值等。 |
| `cargo clippy -p fs-setup --all-targets --locked -- -D warnings`、`cargo fmt --all -- --check`、`cargo build -p fs-setup --locked` | 均退出 0。 |
| 调试版 CLI 与资源 | `--version` 输出 `RuShell 0.1.0`，`--help` 展示新文件名和默认路径。产品 `RuShell`、说明“RuShell 安装程序”、公司 `OPC`、版权 `MIT License` 和两项 `0.1.0` 版本均正确。内嵌 PNG 和 ICO 的 16、20、24、32、40、48、64、128、256 像素图像逐字节匹配。 |
| 旧负载拒装 | 先确认内嵌的 245 个条目没有 `RuShell.exe`。静默安装到独立临时路径返回 1，提示缺少有效的 `RuShell.exe` 和重建方法，未创建安装目录。 |
| PowerShell | 构建、回归、快捷方式和延迟清理脚本均通过 Windows PowerShell 5.1 与 PowerShell 7 语法检查。另在临时目录生成两种链接，经 WScript.Shell 读回目标、工作目录、图标和中文描述，全部匹配。移除后两个链接和菜单子目录均消失。 |
| 隔离引擎回归 | 用内容一致的 `engine.rs`、`integration.rs`、`options.rs` 和 `payload.rs`，提供三文件测试负载。仅将内嵌快捷方式脚本的已知文件夹解析重定向到测试树。用 `RegLoadAppKey` 和 `RegOverridePredefKey` 在测试进程验证私有 HKCU 标记后执行。三次安装和卸载均通过，核对清单、11 个卸载值、`InstallDir`、目录归属及清理。分别验证默认保留、清理自定义目录、清理默认目录，均保留非目标数据。 |

### 正式重建

本轮未运行正式打包或实装回归脚本，未改动原有安装、旧登记和文档截图。测试负载中的客户端是占位文件，未验证实际启动或交互向导。队长通知并开放相应写入范围后，执行 `.\scripts\build_installer.ps1`，核对新包和实装客户端，在隔离环境完成安装、启动与卸载回归，重拍安装选项、安装成功、卸载确认、卸载成功四张截图。仅在新包成功生成后按授权处理旧名安装包。

本轮前后逐项比对了 `dist` 下 246 个文件和工作区 `Cargo.lock` 的大小、修改时间及 SHA256，全部一致。

自动审批拒绝了递归删除整个临时验证目录的命令。随后逐项校验并删除 3 个私有注册表文件、4 个模拟配置和 1 个快捷方式目标占位文件。验证程序源码、编译缓存和核对日志留在忽略的 `target/verify/rushell-rename/` 下，未进入分发目录。

## 2026-12-30 · 0.2.0 卸载数据删除防护

- `src/engine.rs` 在显式清理时按非空 RUSHELL_DATA_DIR、默认 APPDATA 下 rushell 的顺序选择目标。按字面值规范化，要求现存本地绝对路径且为普通目录，拒绝盘根、别名、链接及各级重解析点。保留系统目录、程序目录、Java 客户端和工程目录防护。额外检查安装目录及其上下级、运行文件所在目录及其上级、用户和应用数据根目录以及桌面、文档、下载等个人目录。通过 dirs 6 识别重定向的已知文件夹。
- 仅规范化后匹配默认目录时兼容无标记旧数据。其他目录必须有普通、非空、非重解析点的 `.rushell-data` 文件。空目录、仅有 config.json 或 conn 的目录也会拒绝。校验错误与实际删除失败只进入报告警告，继续程序卸载。`src/gui.rs` 按实际状态显示清理结果。
- `src/options.rs` 分离字面路径与环境变量展开。测试发现不存在的受保护路径含混合斜杠时，父目录比较可能漏判，已统一分隔符并补回归。帮助中的安装包名跟随包版本。
- 核查 `integration.rs`、`cleanup.ps1` 和 `shortcuts.ps1`。命令内容固定，用户目录通过 FSR_DIR 传递，使用路径和文件 API，未发现将路径拼入命令文本的情况。原有传参测试通过。
- 安装器 25 项测试通过。新增用例覆盖系统和个人目录、安装及运行目录、标记类型与缺失、旧版默认目录、符号链接及上级重解析点。仅在临时树内执行删除，未运行真实安装或卸载，未清理本机用户数据。

在 Windows x64 GNU、Rust 1.101.0 下使用隔离的临时目录、Cargo 缓存和构建目录。保留指定环境变量，使用 `--target-dir crates/fs-setup/target/security` 限定实际输出。工作区锁文件由 Cargo 自动解析更新。

- `cargo test -p fs-security -p fs-setup -p fs-term --locked` 通过，共 61 项，0 失败。
- `cargo build -p fs-security -p fs-setup -p fs-term --locked` 通过。
- `cargo clippy -p fs-security -p fs-setup -p fs-term --all-targets --locked -- -D warnings` 通过。
- `cargo fmt -p fs-security -p fs-setup -p fs-term -- --check` 通过，`cargo fmt --all -- --check` 通过。
- `cargo check --workspace --locked` 通过。Cargo 对 fs-term 和 fs-core 原有的未使用依赖 thiserror 给出提示。
