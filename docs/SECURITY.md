# RuShell 安全说明

## 支持版本与漏洞报告

安全修复面向 **0.2.x** 系列。0.2.0 引入系统凭据存储、SSH 主机密钥首次确认、远程输出限额和更保守的 RDP、文件传输与卸载设置。0.1.x 的 `fsv1:` 仅为可逆混淆，请在升级后检查迁移结果。实际可下载的版本以[官方 Release](https://github.com/Johnny5826/RuShell/releases) 为准。

优先通过 [GitHub Security Advisories 私密报告漏洞](https://github.com/Johnny5826/RuShell/security/advisories/new)。若仓库未开放私密报告，可在 [Issues](https://github.com/Johnny5826/RuShell/issues) 仅说明问题类别并请求私下联系。请勿公开利用细节、真实主机、账号、口令、密钥、会话文件或未脱敏的日志和截图。私下报告请附版本、系统与架构、影响范围、脱敏的复现步骤和预期行为。

## 使用前核对

1. 只连接可信主机。首次连接 SSH 前，通过管理员或独立可信渠道取得主机密钥的 SHA-256 指纹。核对主机、端口、算法与指纹后再接受。指纹不符时停止连接，先确认是否发生换钥。
2. 优先使用最小权限账号和受口令保护的私钥。避免保存高权限密码，在共用设备上关闭命令历史。发送快捷命令或广播前核对全部接收会话。
3. 保持 RDP 自动登录、驱动器重定向关闭。仅在已核实远端身份和共享范围后授权，尤其要复查旧会话的已保存选项。
4. 从官方 Release 下载，按下文核验哈希与构建来源。任何一项不符都应停止安装，不要为运行程序而关闭系统安全防护。

## 威胁模型与控制

RuShell 处理远程主机发送的文本、文件、监控结果和身份信息。这里考虑网络中间人、异常或不可信的远端输出、本机文件泄露、误覆盖、误删和分发文件被替换。安全边界依赖当前操作系统账号、可信的本机环境、仓库维护权限及 GitHub 托管构建环境。能以当前用户身份运行的恶意程序仍可能读取会话或调用系统凭据接口。

| 风险 | 0.2.x 的控制与限制 |
| --- | --- |
| 保存和迁移凭据 | Windows 使用当前用户的 DPAPI 保护 `secrets/` 中的凭据文件，macOS 使用系统钥匙串。新保存的密码和私钥口令不再以明文或 `fsv1:` 写入会话。启动时尝试迁移可识别的旧 `fsv1:` 数据。若迁移失败，请检查提示和存储可用性，必要时重新输入。旧目录、同步副本和备份仍可能保留弱保护数据。 |
| SSH 主机冒充 | 首次连接默认请求确认，严格模式拒绝未知主机。已记录的主机密钥不匹配时拒绝连接。可查看和移除当前数据目录 `known_hosts` 的记录。仅在独立确认换钥后移除对应项并重新核对，勿整体清空以跳过警告。 |
| 远端大量输出 | 交互 Shell 采用 4 MiB 有界缓冲和背压，消费者跟不上时限制继续读取。单个 Exec 请求有 25 秒超时和 8 MiB 输出上限。这些限制不保证远端进程已经停止，也不限制整个应用的内存。 |
| RDP 凭据与本地文件暴露 | 新会话默认关闭自动登录和驱动器重定向。启用高风险选项时，连接前核对授权提示。“记住密码”与自动登录分开控制。授权保存并连接可能在 Windows 凭据管理器中留下 `TERMSRV/` 条目。重定向会让远程会话访问本地驱动器。启动系统客户端仅表示进程已启动。 |
| 命令泄露 | 命令历史默认开启。关闭时清空本地记录，也可单独清空并保留开关状态。含 `{input}` 的快捷命令不将代入值和展开后的命令持久化到历史。模板中的固定文本仍可能写入配置。输入值会原样替换，请核对引号和命令含义。远端 Shell 历史、审计日志、终端回显与剪贴板须分别处理。 |
| 传输覆盖 | 重名时默认自动重命名，也可选择“每次询问”或“覆盖已有文件”。上传按传输前的远端列表选名，并发写入仍可能冲突。只有确认目标和备份后才选覆盖。查看失败记录并检查目标文件是否完整，再决定是否重试。 |

## 本地数据与卸载

在设置的“数据与安全”清单中核对实际数据目录及保存项。配置、会话地址、用户名、私钥路径、命令历史和下载文件都可能敏感。系统凭据保护只覆盖交给它保存的秘密，普通文件仍需依靠目录权限与受保护的备份。

- **选择目录。** 应用依次检查 `--data-dir`、`RUSHELL_DATA_DIR`、默认位置中的 `data-location.txt` 和默认数据目录。Windows 默认位置通常为 `%APPDATA%\rushell`。使用仅当前账号可写的专用目录，避免把共享盘、用户主目录或含其他资料的目录用作数据根目录。
- **切换目录。** 核对新旧目录中的 `config.json`、`conn/`、`known_hosts`、`rdp/`、`secrets/`、`transfers.json` 和 `downloads/`，以及另行设置的下载目录和外部私钥。迁移保留原文件，下载内容和外部私钥不会随目录复制。复制文件到其他账号或计算机并不保证能解密凭据，钥匙串也不会随目录迁移。
- **卸载与手动清理。** Windows 卸载默认保留用户数据。显式 `--purge-data` 只允许清理默认数据目录或带 `.rushell-data` 标记的合格目录，卸载器不跟随 `data-location.txt` 去删除其他路径。标记无法区分目录内混入的个人文件。先备份需要保留的下载和配置，退出客户端，再按之前记录的路径逐一核实自定义目录和遗留副本，手动删除确认属于 RuShell 的内容。不要为绕过检查而补建标记。另行核对钥匙串和 Windows 凭据管理器，避免删除其他应用共用的条目。

## 校验发布文件

[发布工作流](../.github/workflows/release.yml) 使用固定提交的 Actions、Rust 1.101.0 和锁定依赖。常规任务只读仓库，只有标签发布任务取得写入 Release、签发 OIDC 身份和写入构建来源证明的权限。版本标签必须与工作流版本一致。

发布前，`cargo audit` 按 RustSec 公告检查锁文件，`cargo deny` 按工作流中的许可清单检查依赖。当前[审计配置](../.cargo/audit.toml)仅排除 [RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740.html)。锁文件中的 `zbus 6.9.0` 经 Linux 平台依赖引入，CI 逐一确认五个 Windows 和 macOS 目标的依赖树都不含 `zbus`。排除项也影响本地 `cargo audit`，不能据此判断 Linux 构建安全。升级到 `zbus 6.10.0` 或更高修复版本后，或准备新增 Linux 目标前，请撤销例外并重新审计。

每个正式版包含三个 Windows 安装器、两个 macOS 磁盘映像、一个 CycloneDX SBOM 和 `SHA256SUMS.txt`。清单覆盖前六个文件。SBOM 基于 `cargo metadata --locked`，包含工作区及解析出的 Cargo 组件、版本、声明的许可证与依赖关系，可包含其他平台和开发依赖。它不枚举全部系统库、外部工具或非 Cargo 素材，也不构成完整的许可证合规结论。

以 0.2.0 为例，从同一 Release 下载清单和对应安装包。Windows 在下载目录运行以下命令，比对同名文件的完整 SHA-256。

```powershell
Get-FileHash .\RuShell-Setup-0.2.0-x64.exe -Algorithm SHA256
Select-String -SimpleMatch 'RuShell-Setup-0.2.0-x64.exe' .\SHA256SUMS.txt
```

macOS Apple 芯片机型可运行以下命令。

```sh
shasum -a 256 RuShell-0.2.0-macos-arm64.dmg
grep -F 'RuShell-0.2.0-macos-arm64.dmg' SHA256SUMS.txt
```

仅比对同一来源的清单无法排除清单与安装包同时被替换。发布任务为七个附件生成 [GitHub 构建来源证明](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations)，证明由 GitHub 保存。用已登录的 [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) 校验本地文件，限定仓库、工作流和版本标签。第二条命令的文件名可替换为实际下载的 DMG 或 `RuShell-0.2.0-sbom.cdx.json`。

```sh
gh attestation verify SHA256SUMS.txt --repo Johnny5826/RuShell --signer-workflow Johnny5826/RuShell/.github/workflows/release.yml --source-ref refs/tags/v0.2.0
gh attestation verify RuShell-Setup-0.2.0-x64.exe --repo Johnny5826/RuShell --signer-workflow Johnny5826/RuShell/.github/workflows/release.yml --source-ref refs/tags/v0.2.0
```

维护者还可在仓库根目录用 PowerShell 7 运行 `.\scripts\verify_release.ps1 -Tag v0.2.0`，或指定 `-Version 0.2.0`。加上 `-ExpectedCommit` 可比对独立核实的 40 位提交号。脚本流式校验线上附件，不保存、运行安装器或代替上述来源证明检查。证明可以核对产物与构建身份，无法证明源代码或维护者账号没有问题。

## 剩余风险和维护者签名指南

Windows 安装器尚无 Authenticode 签名，SmartScreen 可能提示未知发布者。macOS 应用仅使用 ad-hoc 签名，未经 Apple 公证。以下是后续接入签名的步骤，当前工作流尚未启用这些步骤。

1. **保护签名材料。** 通过仓库设置的 Secrets and variables → Actions 配置 GitHub Secrets，仅让可信发布标签的签名步骤读取所需项。优先使用托管签名服务或不可导出的密钥。不要在仓库、命令输出、缓存或构建产物中保存私钥、口令或公证凭据。任务结束时清理临时钥匙串、证书和凭据文件。
2. **Windows。** 配置代码签名服务身份和证书标识等 Secrets。构建客户端后先签名 `RuShell.exe`，再嵌入安装器并签名最终 EXE。使用 [SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) 指定 `/fd SHA256` 和可信 RFC 3161 时间戳服务（`/tr`、`/td SHA256`），用 `signtool verify /pa /v` 分别验证。若签名或验证失败应阻止发布。
3. **macOS。** 将 Developer ID Application 证书包、导入口令及 App Store Connect API 公证凭据分别保存为受限 Secrets。在临时钥匙串中导入身份，由内向外签名嵌套代码和应用，启用 hardened runtime 和安全时间戳。验证签名，制作并签名 DMG，按 [Apple 公证指南](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) 使用 `xcrun notarytool submit` 和 `--wait`，确认结果为 `Accepted`。再用 `xcrun stapler staple`、`xcrun stapler validate` 和 Gatekeeper 检查最终文件。
4. **固定发布内容。** 在签名、公证和装订完成后再上传构建产物、计算最终 SHA-256 并签发来源证明。任何文件发生变化都需要重新校验。

目前没有独立第三方渗透测试结论。全部终端转义序列、真实输入法（IME）交互、macOS 实机钥匙串的授权与迁移，以及真实外部 SSH/RDP 主机的认证、证书提示、重连和资源访问均未全面动态验收。模拟、回环和静态检查只能覆盖对应场景。
