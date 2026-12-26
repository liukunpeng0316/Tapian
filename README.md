# 拓片 · Tapian

一款轻量的截图与贴图工具。按下快捷键，框选屏幕上的一块，按回车复制，或按 P 贴在桌面上对照。截图、标注和文字识别都在本机完成。

## Windows x64 预览版

适用于 Windows 10（1703 或更新版本）和 Windows 11 的 x64 桌面。把 `Tapian-0.1.1-preview.6-Windows-x64.zip` 解压到可写的独立文件夹，双击 `Tapian.exe`。程序常驻通知区域，鼠标悬停会显示「拓片便携版」。

**本版变化**　取色、悬停、移动选区和画长线时减少重复绘制，框外误点保留选区和撤销记录。选好位置后在后台保存 PNG，失败可直接重试。超长贴图缩小时保持初始适配比例。

**左键点图标或按 Ctrl + Alt + S**，在鼠标所在显示器上拖动框选。若旧版正在用这个快捷键，请点便携版图标，右键可设置其他组合键。不同便携版共用一个实例，重复启动会唤起截图。

| 想做什么 | Windows 操作 |
| --- | --- |
| 选取范围 | Ctrl+A 选整屏，空格选指针下的窗口，也可点窗口工具再点目标。只选当前显示器内的可见画面 |
| 调整范围 | 拖动内部移动，拖边角调整。方向键移动一个原图像素，Shift+方向键调整上边或右边 |
| 添加标注 | 在工具栏选矩形、箭头、画笔、编号、实色遮挡、马赛克或文字。悬停看提示，点指针回到选区调整 |
| 输入文字 | 点击选区输入或粘贴单行，Enter 确认，Esc 放弃输入。Ctrl+Z 撤销标注，Ctrl+Y 或 Ctrl+Shift+Z 重做 |
| 换色或取色 | 点色块选八种预设色或滴管。点击冻结的原图取色，按 C 取色并复制 HEX，Esc 或右键返回 |
| 导出 | Enter 或 Ctrl+C 复制，P 贴图，Ctrl+S 保存 PNG。右键或 Esc 取消截图。确认保存后请等写入完成，托盘退出也会等待 |
| 识别 | 点「识」识别文字，点二维码图标读取内容。识别成功自动复制，识别中按 Esc 或点击可取消 |
| 翻译 | 核对选区文字后勾选发送确认，点「发送并翻译」。在选区旁看原文和译文，点「复制译文」结束。Esc 取消等待或返回选区 |
| 使用贴图 | 拖动移动，指向目标滚轮缩放，Shift+滚轮调整透明度（20%–100%），双击或右键关闭 |

**右键托盘**可延时 3 秒截图、从剪贴板贴图、录制或恢复截图快捷键、查看内存占用、检查更新或退出。快捷键保存在程序旁的 `Tapian.hotkey`，新组合键注册或保存失败会保留原设置。内存窗口显示整个进程的工作集、最近两分钟曲线和本次峰值，关闭即停止采样。

**隐私与识别**　复制、贴图、保存和识别均使用合成后的选区。请用实色遮挡隐藏敏感信息，马赛克只适合模糊画面。文字识别调用本机 Windows OCR，优先简体中文，其次为繁体中文、英文或系统可用语言。中文识别需要相应的系统语言组件。二维码在本地解码，只复制文本，不自动打开链接。

### Windows 截图翻译

只支持 [DeepSeek 官方接口](https://api-docs.deepseek.com/zh-cn/) 和 `deepseek-flash`。在拓片确认页填写本人的 API Key。首次默认仅本次使用。勾选「记住密钥」后，翻译成功才写入本机当前用户的 Windows 凭据管理器。下次会显示「已保存」，可更换或忘记。换用新密钥时取消勾选即可只用一次，原密钥保留。

每次仍需核对文字、勾选确认并点击发送。只提交预览文字、固定翻译指令和接口必需参数，不附原图、剪贴板或历史记录。部分命令、路径、错误码会用编号代替，收到译文后本机还原。请自行检查敏感信息。API 可能收费，取消等待不保证撤销已提交的费用。程序不自动重试。

翻译优先使用 Windows 英文 OCR，缺少该语言组件时按需使用程序内置的英文识别组件。无须另装识别包。普通「识」按钮仍只在本机识别并复制。[详细用法和验证](windows/translation/README.md)

### Windows 自动更新

**`0.1.1-preview.6` 全新安装默认开启，升级时保留已有设置。** preview.5 可通过托盘检查已发布的更新。右键托盘可查看版本和状态、取消勾选「自动更新」或手动「检查更新」。关闭会取消待安装的包，之后手动检查只提示版本。设置和上次检查时间保存在程序旁的 `Tapian.update`。

- 启动约 1–4 分钟后开始检查，到期才联网。后台每 24 小时最多尝试一次，重启也计时。可随时手查。断网、限流或校验失败时后台不弹窗。
- 预览版接收更高的 Windows x64 预览版和正式版。正式版只接收更高的正式版。只读[本项目 GitHub Releases](https://github.com/liukunpeng0316/Tapian/releases) 最近 100 条记录和对应包，不上传截图、剪贴板、识别内容或快捷键。
- 下载校验完成后，等延时截图、选区、编辑、贴图及工具窗口全部结束，空闲约 5 秒再原位换包。新版接管托盘和原有快捷键后旧进程退出。主动退出会取消待安装更新。无需服务、计划任务或管理员授权。
- 保持原文件名和三个解压文件，使用本机可写的独立文件夹。旧文件保存在同目录的 `Tapian-backup-<版本>-*`。文件被占用或交接失败会尝试回滚。若断电或系统阻拦恢复，退出拓片，备份现状，再把备份目录中的三个原文件放回原路径。保留 `Tapian.hotkey` 和 `Tapian.update`。

**从 preview.2 或更早版本首次升级**　旧版无法自动获取预览包。手动下载并核对新 ZIP，先保存选区、关闭贴图、从托盘退出旧版，备份原目录，再把包内三个文件解压到原目录并启动原路径的 `Tapian.exe`。原快捷方式继续可用。也可在独立目录试用，先退出旧实例以免重复启动唤起旧版截图。

### 在 Windows 上构建

安装 Rust 的 MSVC 工具链、Visual Studio 2022 C++ 桌面生成工具、Windows SDK 和 CMake。首次构建会从固定的上游版本下载 Tesseract、Leptonica 源码及英文 OCR 数据，核对 SHA-256 后静态编译。缓存位于 `build/ocr-static`，可通过 `TAPIAN_OCR_DIR` 指向单独的绝对构建目录。在仓库根目录用 PowerShell 执行：

```powershell
rustup target add x86_64-pc-windows-msvc
cargo test --workspace --locked --target x86_64-pc-windows-msvc
./windows/build.ps1
```

ZIP 会写入 `build/Tapian-<版本>-Windows-x64.zip`。构建脚本会用更新器验包。发布时保留原始英文资产名，标签为 `vX.Y.Z-preview.N`（勾选预发布）或 `vX.Y.Z`（正式版）。只接受 HTTPS 官方发布链接和本仓库的 GitHub 资产跳转，必须有 API SHA-256、匹配大小且 ZIP 不超过 16 MiB。解压只接受根目录的 `Tapian.exe`（x64 和对应版本，≤32 MiB）、`LICENSE`（≤1 MiB）、`THIRD-PARTY-NOTICES.txt`（≤4 MiB）。校验依赖官方仓库和 GitHub，未另设独立签名。[Windows 构建记录](https://github.com/liukunpeng0316/Tapian/actions/workflows/windows.yml)

构建后执行 `./windows/upgrade-test.ps1`，在私有窗口站从临时低版升级到实际 ZIP 并检验等待、回滚、退出及设置。低版在 `build/` 的独立源码副本内改接本地响应并缩短首次等待，发布程序不含测试源。可单独运行 `cargo test -p tapian-windows --locked --target x86_64-pc-windows-msvc live_reference -- --ignored` 联网核对 preview.2 的官方元数据、重定向和 ZIP 摘要，不运行旧包。

本机装有简体中文 OCR 时，可用 `cargo test --workspace --locked --target x86_64-pc-windows-msvc mixed_ocr -- --ignored` 加跑混排识别，再执行 `./windows/isolated.ps1`。后者解包并启动实际程序，使用合成 PNG 替代桌面像素源，在私有窗口站验证剪贴板，再在独立桌面验证连续拖动、窗口图标、保存和 F21–F23 热键。测试目录保存在 `build/`。

对照 preview.5 和本地候选包时，用 PowerShell 7 和 Python 3 在独立测试目录运行以下命令。先把 `$old` 设为原版主程序的路径。每组先预热一轮，计时结果按中位数和第 95 百分位汇总。热键用独立桌面的 WM_HOTKEY 消息，复制用独立窗口站，均以合成图代替物理屏幕。完整测试会保留临时副本和 CSV。

```powershell
$zip = 'build/Tapian-0.1.1-preview.6-Windows-x64.zip'
./windows/performance.ps1 -BaselineExe $old -Archive $zip -Output build/comparison
py -3 windows/tests/performance-summary.py build/comparison
```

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
