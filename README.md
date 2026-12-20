# BatteryHub

[![Windows 构建与测试](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml/badge.svg)](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)

**0.6.0 开发版 · Windows x64**　把鼠标移到系统托盘的电池图标上，就能查看鼠标、键盘、耳机、手柄和无线麦克风的电量。打开主窗口，可按设备查看历史、设置提醒，或为尚未适配的 USB 设备添加只读规则。

[使用帮助](docs/help.md)　·　[常见问题](docs/faq.md)　·　[繁體中文](docs/help.zh-TW.md)　·　[English](docs/help.en.md)　·　[自定义设备](docs/custom-devices.md)　·　[内置 AI 配置](docs/ai.md)　·　[本机 AI 客户端 Skill](skills/batteryhub/SKILL.md)　·　[软件与设备库更新](docs/update.md)

![BatteryHub 设备总览](docs/dashboard.png)

## 下载与启动

1. 当前为开发版本，未发布正式版。登录 GitHub，选择一次通过的 [Windows 构建](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)，在 **Artifacts** 下载 `BatteryHub-Windows-x64` 并解压。
2. **安装版**运行 `BatteryHub-0.6.0-windows-x64-Setup.exe`，仅为当前用户安装。**便携版**解压 `BatteryHub-0.6.0-windows-x64.zip` 后运行 `BatteryHub.exe`。两者均需 [Microsoft Edge WebView2 运行时](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)，系统缺少时请安装 Evergreen Runtime。运行成品无需安装 Rust 或 Node.js。
3. 启动后自动扫描，常规设备默认每 60 秒刷新一次。可点击「刷新」立即读取。只想体验界面时，在程序目录运行 `.\BatteryHub.exe --demo`，使用模拟数据，不访问外设或改写个人监控记录。

## 托盘与外观

托盘用一个全尺寸电池图标显示**未隐藏设备中最低的有效在线电量**。设备休眠、断开或暂时没有读数时，卡片会提示状态，有上次电量时会单独标明。

![黑白托盘图标在浅色和深色背景下的放大与原尺寸对照](docs/tray.png)

正常状态用填充长度表示电量，暂无读数时显示斜线。在**设置 → 低电提醒**中可修改三档阈值，分别预览实际托盘图案和通知内容。图案同时展示在浅色、深色底色上，预览不会发送通知。修改后自动保存。

| 默认电量 | 档位 | 托盘图案 |
| --- | --- | --- |
| 11% 至 20% | 电量偏低 | 剩余电量和小感叹号 |
| 6% 至 10% | 电量不足 | 居中感叹号 |
| 0% 至 5% | 即将耗尽 | 反色感叹号 |

三个阈值需在 1% 至 100% 之间，从上到下依次降低。一次跨过多档时只提醒最紧急的一档。关闭「低电量通知」后仍可查看图标。两台设备电量相等时，图标采用更紧急的一档。

![三档阈值与托盘效果](docs/levels.png)

![托盘悬停列表](docs/hover.png)

- **悬停**可展开设备列表，点图钉可固定。点击列表中的设备打开详情。左键单击托盘图标打开主窗口，右键可刷新、打开设置、固定或退出。关闭主窗口后会继续监控。
- **设备总览**支持搜索和按连接状态筛选。点击卡片可编辑别名、排序、提醒或隐藏设备。「已隐藏」可恢复显示。想停止查询某个型号时，到「设置 → 设备识别」按 VID 和 PID 忽略，该规则会影响相同编号的所有 HID 设备。
- **设置 → 常规**可选跟随系统、浅色或深色，界面和图标采用黑白灰平面设计，仅「关于作者」的虎头头像保留原色。主窗口、悬停面板、应用程序和安装包共享[同一个矢量标志](frontend/public/batteryhub.svg)。这里也可开启登录后自启、切换显示语言或使用[本地翻译包](src/lang/README.md)。

![BatteryHub 深色外观](docs/dark.png)

## 添加自定义设备

1. 先查看「设备总览」。已有读数时，无需添加规则。找不到 USB 外设时，打开「自定义设备」，接入接收器并点「自动识别」。
2. 如果没有确定的读数，可用「厂商软件比对」，或输入屏幕上看到的电量。等电量变化后再次比对。暂停任务会在本机保留进度 7 天。
3. 也可使用[内置 AI](docs/ai.md)（Chat Completions、Responses、Anthropic Messages、Gemini generateContent），或点「我的 AI 客户端」复制一次提示词给能执行本机命令的客户端。外部工具通过临时任务调用本机 CLI 或 MCP，候选和试读结果会回到 BatteryHub。无需自建服务。
4. 在软件中核对真实读数，点击「确认并加入监测」。已有规则可「导入配置」，详细参数在「高级管理」。自定义规则目前限于可直接查询的 USB HID Feature / Input 报告。需要发送厂商命令或设备不提供电量时，请参考[使用帮助](docs/help.md)。

下列配置使用虚构设备编号，只用于模拟解析。完整步骤、字段和限制见 [GitHub 教程](docs/custom-devices.md)。

| 配置文件 | 模拟报告（十六进制） | 预期结果 |
| --- | --- | --- |
| [HID Feature 示例](docs/custom-device.example.json) | `01 AA 4B 01` | 75%，充电中 |
| [HID Input 示例](docs/custom-device.input.json) | `02 88` | 53%，充电中 |

**猛玛 Hollyland LARK A2** 继续由内置驱动读取，无需添加规则。USB 接收器 `3547:0411` 显示发射器的 `2.4 GHz` 连接，每 3 秒分别刷新 TX1、TX2 的在线、电量、充电和静音状态。设备总电量取在线发射器中的较低值，跟随该发射器的充电状态。相机版 `3547:0412` 不适用。详见 [LARK A2 报告格式与测试](docs/lark-a2.md)。

## 监控与历史

| 入口 | 用法 |
| --- | --- |
| 设置 → 监控与提醒 | 常规轮询间隔 5 至 3600 秒。还可设置充满提醒、续航不足 8 小时提醒，以及支持的蓝牙键鼠、手柄与音频设备的闲置断开时间。 |
| 设备详情 | 可跟随全局阈值、自定义三档或仅静音此设备的低电提醒。充电目标可设 1% 至 99%，只提醒，不控制充电。部分设备还会显示电池健康度、左右耳及充电盒的分项读数。 |
| 电量历史 | 查看 24 小时、7 天或 30 天曲线、充电记录和续航估计。通常每 30 分钟记录一次有效电量，充电状态变化时最短间隔 60 秒。数据不足时不推算续航。 |
| 设置 → AI 服务 | 配置和测试兼容 Chat Completions 工具调用的服务，密钥由当前 Windows 用户加密保存。 |
| 设置 → 更新 | 分别检查 GitHub 软件和设备库。新配置默认每 24 小时检查一次，自动应用已验证的设备库。软件预下载默认关闭，安装需要确认。详见[签名与更新说明](docs/update.md)。 |
| 设置 → 关于 | 打开数据目录、查看诊断、申请设备支持。 |
| 使用帮助、关于作者 | 离线搜索本机帮助，了解开发初衷，按需打开项目与作者主页。 |

## 支持范围

通过 Windows 蓝牙属性、HID、电池类接口、Windows.Gaming.Input、XInput 和厂商协议获取电量。请按型号、产品编号和固件查阅 [HID 兼容性说明](src/hid/README.md)。AirPods 广播电量为近似分档，AAP 模式需要兼容桥。可选的 HeadsetControl 仅查询电量，使用时将 `BATTERYHUB_HEADSETCONTROL` 设置为可信本地 `headsetcontrol.exe` 的绝对路径并重启。

下列清单对照上游 **143 个驱动源文件**，列出相应 Rust 模块和实现范围。文件数不等于实测设备数，硬件兼容性仍需按接口和固件验证。

- [鼠标、键盘、复合接收器与自动识别](docs/driver-input.tsv)
- [耳机、游戏手柄和厂商专用协议](docs/driver-audio.tsv)
- [蓝牙、串口、系统电量和手机连接](docs/driver-bt.tsv)
- [HeadsetControl 只读接口](docs/driver-helper.tsv)

## 命令行与排查

在 `BatteryHub.exe` 所在目录打开 PowerShell。

```powershell
.\BatteryHub.exe --list
.\BatteryHub.exe --json | ConvertFrom-Json
.\BatteryHub.exe --text
.\BatteryHub.exe --watch 60
.\BatteryHub.exe --demo --json
```

- `--list` 列出单次读数，`--text` 输出一行状态文字，`--json` 输出设备数组，`--watch 60` 每轮输出一行 JSON 后等待 60 秒。`percent=0` 是有效电量，`-1` 表示未知。检查 `connected` 和 `asleep` 可排除离线和休眠读数，`batteries` 包含分项状态。
- `--history` 打开电量历史，`--tray` 在托盘启动，`--quit` 退出监控，`--demo --quit` 退出演示实例。`--help` 可查看全部参数。
- 没有读数时，先唤醒设备，避免多个程序同时查询同一接收器。`--trace --list` 会记录扫描耗时，`--dump` 生成本地诊断报告，`--report` 可打开报告和 GitHub 反馈草稿。`--experimental` 临时启用受限探测，可能唤醒设备或短暂影响音频，默认关闭。

## 存储与隐私

安装版和便携版共享 `%LOCALAPPDATA%\BatteryHub-Rust\`。`settings.json` 保存偏好，`known.json` 保存设备列表，`history.json` 保存电量历史，`profiles.json` 保存自定义设备。供其他状态栏读取的 `status.json` 在正常退出时移除。卸载会保留个人配置和历史。

诊断报告位于 `%TEMP%\BatteryHub-Rust-dump.txt`。分享前请检查设备名称和标识。程序不会自动提交诊断报告。检查更新、查看在线教程或反馈问题时会访问 GitHub。内置帮助无需联网。使用模型测试或分析会联系你配置的服务，可能产生费用。分析时所选设备的接口信息、候选电量和备注会提供给该服务。只把带临时授权的提示词交给可信客户端。

## 从源码构建

本项目仅支持 **Windows x64**。驱动、监控和命令行用 Rust 实现，桌面端采用 Tauri 2、React 19、TypeScript、HeroUI v3 和 Tailwind CSS 4。按 [Tauri Windows 环境说明](https://v2.tauri.app/start/prerequisites/)准备 Visual Studio C++ Build Tools、Windows SDK、WebView2、稳定版 Rust MSVC 工具链、Node.js 22.12 以上的 22.x 版本及 npm。

在仓库根目录运行以下命令。Cargo 会嵌入 `frontend/dist`，修改前端后请先重新构建前端。

```powershell
rustup component add rustfmt clippy
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
.\target\release\BatteryHub.exe --demo --json
```

生成的程序在 `target\release\BatteryHub.exe`。另装 **PowerShell 7 和 NSIS 3** 后，运行 [`.\scripts\package.ps1`](scripts/package.ps1) 可完整执行构建、测试和演示 JSON 自测，并在 `dist\` 生成便携 ZIP、安装程序及各自的 SHA-256 校验文件。默认脚本不执行 Windows 代码签名。[GitHub Actions 工作流](.github/workflows/build.yml)使用相同脚本。

## 来源与许可

基于 [krisgfx9/Wireless-Device-Battery-Monitor 的固定源码版本](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13) 重新实现。原作者 krisgfx9 和社区贡献者整理了大量协议、设备表和翻译，详见[上游贡献与协议来源](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/2c90c5c0b35dce82df7c3b0258453d1f63767e13/README.md#credits)。原作也使用 BatteryHub 名称，本仓库由移植者独立维护。

本移植版于 2026-12-20 对原项目进行修改，包含 Rust 驱动与后台、桌面界面、存储格式和测试。按 [GPL-3.0-or-later](LICENSE) 分发，不提供担保。
