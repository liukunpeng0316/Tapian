# 拓片 · Tapian

一款轻量的截图与贴图工具。按下快捷键，框选屏幕上的一块，按回车复制，或按 P 贴在桌面上对照。截图、标注和文字识别都在本机完成。

## Windows x64 预览版

适用于 Windows 10（1703 或更新版本）和 Windows 11 的 x64 桌面。把 ZIP 解压到可写的独立文件夹，双击 `Tapian.exe`。程序常驻通知区域，鼠标悬停会显示「拓片便携版」。

**左键点图标或按 Ctrl + Alt + S**，在鼠标所在显示器上拖动框选。若旧版正在用这个快捷键，请点便携版图标，右键可设置其他组合键。不同便携版共用一个实例，重复启动会唤起截图。

| 想做什么 | Windows 操作 |
| --- | --- |
| 选取范围 | Ctrl+A 选整屏，空格选指针下的窗口，也可点窗口工具再点目标。只选当前显示器内的可见画面 |
| 调整范围 | 拖动内部移动，拖边角调整。方向键移动一个原图像素，Shift+方向键调整上边或右边 |
| 添加标注 | 在工具栏选矩形、箭头、画笔、编号、实色遮挡、马赛克或文字。悬停看提示，点指针回到选区调整 |
| 输入文字 | 点击选区输入或粘贴单行，Enter 确认，Esc 放弃输入。Ctrl+Z 撤销标注，Ctrl+Y 或 Ctrl+Shift+Z 重做 |
| 换色或取色 | 点色块选八种预设色或滴管。点击冻结的原图取色，按 C 取色并复制 HEX，Esc 或右键返回 |
| 导出 | Enter 或 Ctrl+C 复制，P 贴图，Ctrl+S 保存 PNG。右键或 Esc 取消截图 |
| 识别 | 点「识」识别文字，点二维码图标读取内容。识别成功自动复制，识别中按 Esc 或点击可取消 |
| 使用贴图 | 拖动移动，指向目标滚轮缩放，Shift+滚轮调整透明度（20%–100%），双击或右键关闭 |

**右键托盘**可延时 3 秒截图、从剪贴板贴图、录制或恢复截图快捷键、查看内存占用、检查更新或退出。快捷键保存在程序旁的 `Tapian.hotkey`，新组合键注册或保存失败会保留原设置。内存窗口显示整个进程的工作集、最近两分钟曲线和本次峰值，关闭即停止采样。

**隐私与识别**　复制、贴图、保存和识别均使用合成后的选区。请用实色遮挡隐藏敏感信息，马赛克只适合模糊画面。文字识别调用本机 Windows OCR，优先简体中文，其次为繁体中文、英文或系统可用语言。中文识别需要相应的系统语言组件。二维码在本地解码，只复制文本，不自动打开链接。

**更新**　仅点击「检查更新」时读取本项目最近 100 条 GitHub 发布记录，不发送截图或识别内容。只匹配正式版本 `vX.Y.Z` 下同版本的 `Tapian-X.Y.Z-Windows-x64.zip`。有适用更新时先显示说明，确认后交给浏览器下载。程序不会自动安装或覆盖旧版本。

### 在 Windows 上构建

安装 Rust 的 MSVC 工具链及 Visual Studio C++ 桌面生成工具，在仓库根目录用 PowerShell 执行：

```powershell
rustup target add x86_64-pc-windows-msvc
cargo test --workspace --locked --target x86_64-pc-windows-msvc
./windows/build.ps1
```

ZIP 会写入 `build/Tapian-<版本>-Windows-x64.zip`，内含程序和许可文件。[Windows 构建记录](https://github.com/liukunpeng0316/Tapian/actions/workflows/windows.yml)

本机装有简体中文 OCR 时，可用 `cargo test --workspace --locked --target x86_64-pc-windows-msvc -- --include-ignored` 加跑混排识别，再执行 `./windows/isolated.ps1`。后者解包并启动实际程序，使用合成 PNG 替代桌面像素源，在私有窗口站验证剪贴板，再在独立桌面验证窗口、保存和 F21–F23 热键。测试目录保存在 `build/`。

`windows/smoke.ps1` 会读取真实桌面并写入系统剪贴板，只供一次性测试桌面或 CI 使用。

## macOS 安装

macOS 安装包支持 Apple 芯片（M 系列）的 Mac，要求 macOS 14 或更新版本。

1. 从 [GitHub Releases](https://github.com/liukunpeng0316/Tapian/releases/latest) 下载文件名以 `macOS-arm64.zip` 结尾的安装包。
2. 解压，把「拓片.app」拖进「应用程序」，双击打开。拓片的入口在屏幕顶部菜单栏。当前试用包使用本地签名。如果首次打开时 macOS 提示无法验证开发者，确认文件来自上面的发布页后，可以在「系统设置 → 隐私与安全性」选择「仍要打开」。[Apple 操作说明](https://support.apple.com/zh-cn/102445)
3. 点击菜单栏里的取景框图标，按系统提示给「拓片」开启录屏权限。如果系统提示重新打开，请退出拓片后再启动。

从「拾屏」升级时，先右键旧图标并选择「退出拾屏」，再打开拓片。两者使用同一个应用标识；系统设置里已有的授权记录可能仍显示旧名称。

## macOS 第一次截图

| 想做什么 | 操作 |
| --- | --- |
| 开始截图 | 点击菜单栏图标，或按 Control + Option + S |
| 调整范围 | 拖动选区内部移动，拖动边缘或四角缩放 |
| 复制或取消 | 回车复制，右键或 Esc 取消 |
| 把图留在桌面 | 框选后按 P；拖动贴图可移动，双击或右键关闭 |
| 标注或取色 | 在选区旁的工具栏选择文字、箭头、矩形等工具；通过「标注颜色」选色或打开滴管 |
| 更改截图快捷键、检查更新 | 右键菜单栏图标，选择对应菜单项 |

检查更新只在你点击时连接 GitHub。有新版时会显示更新说明，可前往发布页下载。换版本时先退出正在运行的拓片，再用新 App 替换原件。

## 在 macOS 上从源码构建

需要 macOS、含 macOS 15 或更新 SDK 的 Xcode 命令行工具、Rust（Cargo）以及 `rcodesign`。可用 `cargo install apple-codesign --locked` 安装签名工具，并确保 `cargo`、`rcodesign` 在 PATH 中。

```sh
./build.command --check --package
open build/拓片.app
```

`--check` 运行 macOS 回归检查，`--package` 在 `build/` 生成并校验当前架构的 ZIP。Rust 裁剪核心位于 `core/`，AppKit 界面及标注工具位于 `macos/`。首次本地构建会为当前用户生成签名身份；之后构建复用它。其他人从源码自行编译时会生成各自的签名。

## 许可证

[MIT](LICENSE)
