# RuShell 资源

## 原创图标

`scripts/make_brand_assets.ps1` 使用 Windows 自带的 System.Drawing 绘制 RuShell 应用图标和设置齿轮。脚本不联网，也不读取参考安装中的图片。

| 路径 | 内容 |
| --- | --- |
| `images/logo.png` | 512 × 512 透明底 PNG。蓝色圆角底上的白色 `>_` 表示终端，右上角的信号弧和绿色在线点表示远程连接。 |
| `images/logo.ico` | 从 512 px 原图分别缩放得到 16、20、24、32、40、48、64、128、256 px 九帧。 |
| `icons/gear.png`、`icons/settings.png` | 同一份 128 × 128 透明底八齿齿轮，颜色为 `#2675BF`。保留 `settings.png` 供现有界面加载。 |

在项目根目录运行以下命令，重建四个文件并生成浅色、深色预览板 `crates/fs-panels/target/brand-preview.png`。预览板使用 ICO 内的实际图帧，右下方另有 16 px 应用图标和 18 px 齿轮的四倍放大图。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\make_brand_assets.ps1
```

单独替换 `images/logo.png` 后，可只重建 ICO。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\make_icon.ps1
```

## 本机参考资源

主题、随附的开源字体、背景图和部分图标由 `scripts/extract_assets.ps1` 从本机参考安装（4.6.5 版）提取，用于本地开发和互操作测试。使用这些资源时请遵守原项目及各字体的许可证。

提取脚本会覆盖目标目录中的同名文件，不修改参考安装。重新提取到 `assets` 后，再运行品牌脚本恢复原创图标。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\extract_assets.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\make_brand_assets.ps1
```
