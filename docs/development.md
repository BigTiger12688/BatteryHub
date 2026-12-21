# BatteryHub 开发与诊断参考

<p align="center"><strong>简体中文</strong> · <a href="development.en.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/development.html">🌐 在线文档</a></p>

[项目首页](../README.zh-CN.md) · [使用帮助](help.md) · [常见问题](faq.md) · [自定义设备](custom-devices.md) · [更新与签名](update.md)

## 命令行

在 `BatteryHub.exe` 所在目录打开 PowerShell。以下示例用模拟数据检查输出格式，去掉 `--demo` 即可扫描真实设备。

```powershell
.\BatteryHub.exe --demo --json | ConvertFrom-Json |
    Where-Object { $_.connected -and -not $_.asleep -and $null -eq $_.cachedAt -and $_.percent -in 0..100 } |
    Select-Object name, via, percent, charging
```

`percent` 的有效范围为 0–100，`-1` 表示没有可靠的百分比。若有 `cachedAt`，其值为上次读数的 Unix 时间戳（秒）。耳机、无线麦克风等设备可在 `batteries` 中提供分项读数，先检查各项的 `online`。详见 [JSON 字段定义](../src/lib.rs)。

| 参数 | 用途 |
| --- | --- |
| `--list`、`--text`、`--json` | 分别输出一次设备列表、单行状态或 JSON 数组。每次选一种格式。 |
| `--watch 60` | 每轮输出一行 JSON 数组，再等待 60 秒。间隔可设 5–3600 秒，默认 60 秒。 |
| `--tray`、`--history`、`--quit` | 分别在托盘启动、打开电量历史或退出监控。用 `--demo --quit` 退出演示实例。 |
| `--help`、`--version` | 查看[命令行参数](../src/main.rs)或当前版本。 |

## 设备没有读数时

1. 唤醒设备，检查连接模式，暂时退出可能独占接收器的厂商软件，运行 `.\BatteryHub.exe --list`。如已设置忽略规则，检查设备的 VID 和 PID。
2. 运行 `.\BatteryHub.exe --trace --list`，在数据目录的 `trace.log` 中查看扫描耗时和设备数量。运行 `.\BatteryHub.exe --dump` 将诊断信息输出到终端并写入 `%TEMP%\BatteryHub-Rust-dump.txt`。这两项排查需要真实设备数据。
3. 对照 [HID 兼容性说明](../src/hid/README.md) 检查 VID、PID、用法页、用法和报告长度。若仍需反馈，运行 `.\BatteryHub.exe --report`，选择只查看本地报告或同时打开 GitHub 反馈草稿。程序不会自动提交，请先检查设备名称和标识。

`--experimental` 可为本次运行开启受限 HID 探测，默认关闭。探测可能唤醒外设或短暂影响音频。

## 驱动索引

四份清单按[上游固定版本](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/src/drivers)的 **143 个驱动源文件**整理。每行列出上游文件名、从仓库根目录起算的 Rust 路径、移植状态与实现范围。兼容性还取决于产品批次、接口和固件。

| 对照表 | 源文件数 | 主要内容 |
| --- | ---: | --- |
| [输入设备](driver-input.tsv) | 71 | 鼠标、键盘、复合接收器、自动识别 |
| [音频与手柄](driver-audio.tsv) | 51 | 耳机、游戏手柄、厂商专用协议 |
| [蓝牙与系统接口](driver-bt.tsv) | 20 | 蓝牙、串口、系统电池、手机连接 |
| [外部辅助程序](driver-helper.tsv) | 1 | HeadsetControl 只读电量查询 |

AirPods 广播提供近似分档，AAP 模式需要兼容桥。使用可选的 HeadsetControl 时，将环境变量 `BATTERYHUB_HEADSETCONTROL` 设为可信的本机 `headsetcontrol.exe` 绝对路径并重启 BatteryHub。新增 USB HID 规则可参考 [Feature 示例](custom-device.example.json) 和 [Input 示例](custom-device.input.json)。内置协议示例见 [LARK A2 报告格式与测试](lark-a2.md)。

## 本地数据与隐私

安装版与便携版共用 `%LOCALAPPDATA%\BatteryHub-Rust\`，也可从「设置 → 关于」打开。卸载后保留个人配置与历史。

| 文件或目录 | 内容 |
| --- | --- |
| `settings.json`、`known.json`、`history.json` | 监控偏好、已知设备、电量历史 |
| `status.json` | 桌面监控提供给本地状态栏的快照，正常退出时移除 |
| `profiles.json`、`pending-device.json` | 自定义设备规则、可在 7 天内恢复的接入草稿 |
| `ai.json` | 服务地址、模型名和由 Windows DPAPI 按当前用户保护的密钥 |
| `checks.json`、`updates\` | 更新检查记录、软件预下载和设备库缓存 |
| `lang\` | [本地翻译包](../src/lang/README.md) |

内置帮助可离线阅读。更新检查、打开在线文档或反馈草稿会访问 GitHub。请勿公开整个数据目录、API 密钥或含临时授权的提示词。

### AI 接口

> [!TIP]
> 自定义设备较为复杂，需要抓取设备通讯数据，建议优先使用AI协助您完成

「设置 → AI 服务」中填写服务商的基础地址和支持工具调用的模型 ID。程序按[所选格式](../src/ai/settings.rs)补齐请求路径。

| 格式 | 默认基础地址 | 自动追加 |
| --- | --- | --- |
| OpenAI Chat Completions | `https://api.openai.com/v1` | `/chat/completions` |
| OpenAI Responses | `https://api.openai.com/v1` | `/responses` |
| Anthropic Messages | `https://api.anthropic.com/v1` | `/messages` |
| Gemini generateContent | 使用设置中的 Gemini 默认地址 | `/models/{模型 ID}:generateContent` |

测试连接和分析可能产生费用。分析会将所选设备的接口信息、候选电量、备注及相关工具结果发送至指定服务。「完整报告」默认关闭。授权后，仅所选助手能获取指定的厂商 HID 报告。报告可能含设备标识，内置 AI 会把报告发送给所选服务商，外部客户端也可能转发。BatteryHub 将采集记录保存在任务内存中，暂停时不写入草稿。详见[内置 AI 配置与数据范围](ai.md)。

使用自己的 AI 客户端时，从「自定义设备 → 我的 AI 客户端」获取临时任务。运行 `.\BatteryHub.exe assist help` 查看本机命令，MCP 客户端使用 `BatteryHub.exe mcp --stdio`。只向可信客户端提供授权，最终在桌面端确认加入监测。详见[客户端 Skill](../skills/batteryhub/SKILL.md)。

## 从源码构建

目标平台为 **Windows x64**。后台与命令行使用 Rust，桌面端采用 Tauri 2、React 19、TypeScript、HeroUI v3 和 Tailwind CSS 4。按 [Tauri Windows 环境说明](https://v2.tauri.app/start/prerequisites/) 安装 Visual Studio C++ Build Tools、Windows SDK、WebView2 运行时和稳定版 Rust MSVC 工具链。建议使用与 CI 一致的 Node.js 22.x（至少 22.12）及 npm。

在仓库根目录运行以下命令。修改前端后，先重新生成 `frontend/dist`，再用 Cargo 构建嵌入前端资源的程序。

```powershell
rustup component add rustfmt clippy
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
.\target\release\BatteryHub.exe --demo --json | ConvertFrom-Json
```

需要安装包时，另装 PowerShell 7 和 NSIS 3，执行 `pwsh -File .\scripts\package.ps1`。[打包脚本](../scripts/package.ps1) 会完成构建、测试和演示 JSON 自检，在 `dist\` 生成便携 ZIP、安装程序和对应的 SHA-256 校验文件。默认不执行 Windows 代码签名。[GitHub Actions](../.github/workflows/build.yml) 使用同一脚本，产物名为 `BatteryHub-Windows-x64`。
