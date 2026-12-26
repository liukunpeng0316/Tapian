# Windows 截图翻译 · DeepSeek

在托盘版按 `Ctrl+Alt+S` 或自己的截图快捷键，框选英文，点「翻译」。选区经标注合成后在本机识别。核对预览文字，按需取消并添加实色遮挡。

1. 只在软件内输入自己的 DeepSeek API Key。不勾选「记住密钥」时只用一次。
2. 需要免填时勾选「记住密钥」。核对接收方和费用提示，勾选发送确认，再点「发送并翻译」。本次翻译成功并通过结果检查后才保存。
3. 在选区旁对照原文并复制译文。下次显示「已保存」时仍需亲自确认发送。Esc 可停止等待或返回选区。已提交的请求仍可能计费。

## 密钥管理

- 使用 Windows 凭据管理器中的专用通用凭据 `Tapian.Translation.DeepSeek.ApiKey.v1`，按[当前用户、当前电脑](https://learn.microsoft.com/windows/win32/api/wincred/ns-wincred-credentialw)保存。密钥不随便携文件夹复制。请勿在不信任的 Windows 账户中勾选。
- 点「更换」输入新密钥。取消勾选「记住新密钥并替换原密钥」即可临时换用一次。取消发送、认证失败、响应无效或保存失败不会先删除旧值。
- 点「忘记」再点「确认忘记」只移除本机记录，不会撤销平台上的密钥。删除软件目录前如需移除本机记录，请先执行此操作。
- 输入框遮蔽密钥，保存后不回填。首次保存或更换失败时，译文仍可复制，卡片会提示「密钥保存失败」。凭据不可读时仍可手动输入并仅用一次。程序不会把密钥写入配置文件、日志、剪贴板或命令行。

## 请求边界

固定向 [DeepSeek 官方接口](https://api-docs.deepseek.com/zh-cn/) `https://api.deepseek.com/chat/completions` 发送非流式 POST。使用 `deepseek-flash`，按[思考模式说明](https://api-docs.deepseek.com/zh-cn/guides/thinking_mode/)设置 `thinking.type` 为 `disabled`。使用系统证书校验，不跟随跳转，不自动重试。分别提示[认证失败、余额不足和请求过于频繁](https://api-docs.deepseek.com/zh-cn/quick_start/error_codes/)等情况。

请求只携带必要认证和模型参数、固定的翻译指令及预览区文字，不附图片、剪贴板或历史记录。部分命令、路径和错误码会用编号代替，得到译文后在本机还原。若编号损坏则拒绝复制。自动保护不能覆盖所有敏感信息。结果只作普通文字显示，程序不执行其中的命令。

## 构建与测试

先按[主说明](../../README.md#在-windows-上构建)准备 Rust、VS 2022、CMake 和 Windows SDK。首次构建会运行 `windows/prepare-ocr.ps1`，下载并校验固定版本的源码和数据。仅在开发机使用构建缓存。英文 OCR 优先使用 Windows 系统组件，缺失时使用内置的静态识别库及英文识别数据。识别子进程按需启动，结束后释放。

| 内置组件 | 上游及许可 |
|---|---|
| Tesseract 5.5.2 | [源码](https://github.com/tesseract-ocr/tesseract/releases/tag/5.5.2) · Apache-2.0 |
| Leptonica 1.87.0 | [源码](https://github.com/DanBloomberg/leptonica/releases/tag/1.87.0) · 随附宽松许可 |
| eng.traineddata | [英文识别数据](https://github.com/tesseract-ocr/tessdata_fast/tree/87416418657359cb625c412a48b6e1d6d41c29bd) · Apache-2.0 |

许可证随 `THIRD-PARTY-NOTICES.txt` 分发。三个更新包文件及其校验规则延续上一版。

在仓库根目录执行 `./windows/translation-test.ps1 -Executable <解压后的程序路径>`。交付程序在合成图模式只预览文字，不访问已保存密钥或提交翻译。加上 `-SkipCredentialChanges` 可跳过会写入、替换和删除测试凭据的用例。临时测试副本在发出请求前核对生产域名、端口及 HTTPS 标志，再切换到本机回环地址，使用独立随机凭据标识和无效占位值。跨进程核验复用、更换、取消、忘记与错误处理，结束时确认测试项已不存在。测试副本不随包分发。模拟结果不能用于判断真实译文质量、价格或延迟。
