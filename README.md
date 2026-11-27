# 拓片 · Tapian

一款轻量的截图与贴图工具。按下快捷键，框选屏幕上的一块，按回车复制，或按 P 贴在桌面上对照。截图、标注和文字识别都在本机完成。

## Windows x64 预览版

在 Windows 10（1703 或更新版本）或 Windows 11 的 x64 桌面上，解压 Windows ZIP 后双击 `Tapian.exe`。左键点击通知区域里的取景框图标，或按 **Ctrl + Alt + S**，然后在鼠标所在显示器上拖动框选。松手后可以拖动选区或调整边角。按 **Enter** 复制，**P** 贴图，**Esc** 或右键取消；也可以点击选区旁的操作按钮。贴图能拖动、滚轮缩放，双击或右键关闭。右键托盘图标可退出应用。

Windows 预览版使用 Win32 界面并复用 Rust 裁剪核心。下面介绍的标注、OCR、可配置快捷键、内存记录与在线更新目前仅在 macOS 版提供。Windows 预览包使用独立分支的构建产物，本轮未加入 macOS 的正式 Release。

### 在 Windows 上构建

安装 Rust 的 MSVC 工具链及 Visual Studio C++ 桌面生成工具，在仓库根目录用 PowerShell 执行：

```powershell
rustup target add x86_64-pc-windows-msvc
cargo test --workspace --locked --target x86_64-pc-windows-msvc
./windows/build.ps1
```

ZIP 会写入 `build/Tapian-<版本>-Windows-x64.zip`。独立分支的 Windows 工作流也会构建并验证这个压缩包。[Windows 构建记录](https://github.com/liukunpeng0316/Tapian/actions/workflows/windows.yml?query=branch%3Awindows%2Fpreview-x64)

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
