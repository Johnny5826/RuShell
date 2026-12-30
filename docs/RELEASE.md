# RuShell 0.1.0 发布与校验

[目标版本 v0.1.0](https://github.com/Johnny5826/RuShell/releases/tag/v0.1.0) · [构建记录](https://github.com/Johnny5826/RuShell/actions/workflows/release.yml) · [SHA256SUMS.txt](https://github.com/Johnny5826/RuShell/releases/download/v0.1.0/SHA256SUMS.txt)

## 预期附件

| 系统 | Rust 目标 | GitHub 托管环境 | 文件名 |
| --- | --- | --- | --- |
| Windows 64 位 | `x86_64-pc-windows-msvc` | `windows-latest` | `RuShell-Setup-0.1.0-x64.exe` |
| Windows 32 位 | `i686-pc-windows-msvc` | `windows-latest` | `RuShell-Setup-0.1.0-x86.exe` |
| Windows ARM64 | `aarch64-pc-windows-msvc` | `windows-11-arm` | `RuShell-Setup-0.1.0-arm64.exe` |
| macOS Intel | `x86_64-apple-darwin` | `macos-15-intel` | `RuShell-0.1.0-macos-x64.dmg` |
| macOS Apple 芯片 | `aarch64-apple-darwin` | `macos-15` | `RuShell-0.1.0-macos-arm64.dmg` |

第六个附件 `SHA256SUMS.txt` 由发布任务生成，包含上述五个安装包的 SHA-256。GitHub 自动生成的源码归档不在清单内。发布前目标链接可能返回 404。

## 校验下载

从同一个 Release 下载安装包和清单。在下载目录计算文件的 SHA-256，与清单中同名文件的值逐位比对。若不一致，请勿运行。

Windows PowerShell 示例

```powershell
Get-FileHash .\RuShell-Setup-0.1.0-x64.exe -Algorithm SHA256
Select-String -SimpleMatch 'RuShell-Setup-0.1.0-x64.exe' .\SHA256SUMS.txt
```

macOS 终端示例

```sh
shasum -a 256 RuShell-0.1.0-macos-arm64.dmg
grep -F 'RuShell-0.1.0-macos-arm64.dmg' SHA256SUMS.txt
```

Windows 安装器未签名，SmartScreen 可能提示未知发布者。macOS 应用为 ad-hoc 签名，未经 Apple 公证。首次打开步骤见 [README](../README.md#下载与安装)。应用部署目标和 `Info.plist` 指定 macOS 11.0，但 GPUI 0.3.0 的预编译 Metal 着色器使用 macOS 12.0 作为编译目标。macOS 11 上的图形兼容性尚未实机验证。

## 发布流程

1. 确认根目录 `Cargo.toml` 中的工作区版本与 [release.yml](../.github/workflows/release.yml) 的 `VERSION` 一致。运行 `cargo fmt --all -- --check`、`cargo test --workspace --locked` 和 `cargo clippy --workspace --all-targets --locked -- -D warnings`。
2. 在 GitHub Actions 的 Release 工作流中选择分支手动运行，可仅构建和上传五个工作流产物。正式发布由版本提交上的注释标签 `v0.1.0` 触发。工作流只允许标签发布，标签必须与版本一致。已发布的版本应保留原标签。
3. Windows 任务用 MSVC 构建客户端，将 `RuShell.exe`、`assets` 和 `README.md` 放入独立目录，通过 `FS_SETUP_PAYLOAD_DIR` 交给 `fs-setup` 嵌入。两个可执行文件的产品名和版本都要匹配。Direct3D 着色器取自仓库的 `third_party/gpui-shaders`。
4. macOS 任务检查 Metal 工具链，构建客户端后运行 [package_macos.sh](../scripts/package_macos.sh)。脚本校验二进制架构，在可执行文件旁放置 `assets`，生成图标和 `Info.plist`，签名并校验应用，最后制作并验证 DMG。
5. 五个构建任务全部成功后，Ubuntu 任务才会检查文件名、数量和非空条件，计算 SHA-256 并发布正式版。只有此任务拥有 `contents: write`，使用 GitHub 自动提供的令牌。

## 发布后验收

在仓库根目录用 PowerShell 7 运行 [verify_release.ps1](../scripts/verify_release.ps1)。检出版本提交时可用下列命令。若主分支已加入后续文档提交，将 `HEAD` 换成发布时记录的提交号。

```powershell
.\scripts\verify_release.ps1 -Version 0.1.0 -ExpectedCommit (git rev-parse HEAD)
```

脚本通过公开 API 校验版本状态、标签指向、六个附件和 DMG 大小。它流式读取各安装包并核对清单与 GitHub 提供的摘要，不会安装软件。全部通过后，输出的 Markdown 表格可用于记录下载地址、字节数与哈希。
