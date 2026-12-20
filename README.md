# BatteryHub

[![Windows 构建与测试](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml/badge.svg)](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)

**0.4.0 · Windows x64**　把鼠标移到系统托盘的电池图标上，就能查看鼠标、键盘、耳机、手柄和无线麦克风的电量。打开主窗口，可按设备查看历史、设置提醒，或为尚未适配的 USB 设备添加只读规则。

![BatteryHub 设备总览](docs/dashboard.png)

## 下载与启动

1. 从 [GitHub 发布页](https://github.com/BigTiger12688/BatteryHub/releases)下载所需版本。也可登录 GitHub，选择一次通过的 [Windows 构建](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)，在 **Artifacts** 下载 `BatteryHub-Windows-x64` 并解压。
2. **安装版**运行 `BatteryHub-0.4.0-windows-x64-Setup.exe`，仅为当前用户安装。**便携版**解压 `BatteryHub-0.4.0-windows-x64.zip` 后运行 `BatteryHub.exe`。两者均需 [Microsoft Edge WebView2 运行时](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)，系统缺少时请安装 Evergreen Runtime。运行成品无需安装 Rust、Node.js 或原版 BatteryHub。
3. 启动后自动扫描，常规设备默认每 60 秒刷新一次。可点击「刷新」立即读取。只想体验界面时，在程序目录运行 `.\BatteryHub.exe --demo`，使用模拟数据，不访问外设或改写个人监控记录。

## 托盘与外观

托盘用一个全尺寸电池图标显示**未隐藏设备中最低的有效在线电量**。设备休眠、断开或暂时没有读数时，卡片会提示状态，有上次电量时会单独标明。

![黑白托盘图标在浅色和深色背景下的放大与原尺寸对照](docs/tray.png)

电池内的填充长度代表电量。**默认 20% 及以下显示感叹号**，没有有效读数时显示斜线。可在「设置 → 常规 → 低电量图标阈值」修改临界值，低电通知单独设置。

![托盘悬停列表](docs/hover.png)

- **悬停**可展开设备列表，点图钉可固定。点击列表中的设备打开详情。左键单击托盘图标打开主窗口，右键可刷新、打开设置、固定或退出。关闭主窗口后会继续监控。
- **设备总览**支持搜索和按连接状态筛选。点击卡片可编辑别名、排序、提醒或隐藏设备。「已隐藏」可恢复显示。想停止查询某个型号时，到「设置 → 设备识别」按 VID 和 PID 忽略，该规则会影响相同编号的所有 HID 设备。
- **设置 → 常规**可选跟随系统、浅色或深色，界面和图标统一使用黑白灰平面设计。主窗口、悬停面板、应用程序和安装包共享[同一个矢量标志](frontend/public/batteryhub.svg)。这里也可开启登录后自启、切换显示语言或使用[本地翻译包](src/lang/README.md)。

![BatteryHub 深色外观](docs/dark.png)

**从 0.3.0 升级**时，设备别名和深浅色偏好会保留。0.4.0 移除了图标编号、自定义标记和单设备配色，也移除了音频控制、媒体播放、相关全局快捷键及耳机设置命令。耳机电量和麦克风状态仍可查看。

## 添加自定义设备

从「添加设备」或左侧的「自定义设备」进入。向导仅支持厂商自定义的 **USB HID Feature** 和 **HID Input** 报告，使用 Windows 的 `GetFeature` 或 `GetInputReport` 读取。设备若只会主动推送数据，或必须先发送厂商命令，可能无法通过向导适配。

1. 在**选择设备**中点击「查找设备」并选择对应接口，或用「导入配置」载入单份 UTF-8 JSON 文件，最大 8 KiB。程序会排除内置驱动已覆盖的设备、普通键鼠输入、蓝牙和已识别的升级接口。
2. 在**识别电量**中选择「比对读数」，填写设备或厂商软件显示的电量，点击「读取并比对」。等电量变化后再比对一次。此方法仅适用于直接上报 1 至 100 整数百分比的设备。若已掌握协议，可选择「已有协议」填写规则，并用「模拟解析」核对结果。
3. 在**验证并启用**中点击「保存并测试」。自动推荐的位置可能误判，请与实际电量核对，吻合后再确认「启用监测」。新建或编辑后的规则默认停用，修改后需要重新验证。

下列配置使用虚构设备编号，只用于模拟解析。完整步骤、字段和限制见 [GitHub 教程](docs/custom-devices.md)。

| 配置文件 | 模拟报告（十六进制） | 预期结果 |
| --- | --- | --- |
| [HID Feature 示例](docs/custom-device.example.json) | `01 AA 4B 01` | 75%，充电中 |
| [HID Input 示例](docs/custom-device.input.json) | `02 88` | 53%，充电中 |

旧版手动记录和自定义 `heart` 模板保留在本地文件中，0.4.0 跳过这些条目。

**猛玛 Hollyland LARK A2** 继续由内置驱动读取，无需添加规则。USB 接收器 `3547:0411` 显示发射器的 `2.4 GHz` 连接，每 3 秒分别刷新 TX1、TX2 的在线、电量、充电和静音状态。设备总电量取在线发射器中的较低值，跟随该发射器的充电状态。相机版 `3547:0412` 不适用。详见 [LARK A2 报告格式与测试](docs/lark-a2.md)。

## 监控与历史

| 入口 | 用法 |
| --- | --- |
| 设置 → 监控与提醒 | 常规轮询间隔 5 至 3600 秒。默认 20% 提醒，开启分级提醒后可在 10% 和 5% 继续提示。还可设置充满提醒、续航不足 8 小时提醒，以及兼容蓝牙手柄的闲置断开时间。 |
| 设备详情 | 低电提醒留空跟随全局值，填 0 关闭。充电目标可设 1% 至 99%，只提醒，不控制充电。部分设备还会显示电池健康度、左右耳及充电盒的分项读数。 |
| 电量历史 | 查看 24 小时、7 天或 30 天曲线、充电记录和续航估计。通常每 30 分钟记录一次有效电量，充电状态变化时最短间隔 60 秒。数据不足时不推算续航。 |
| 电量历史 → 导入旧版记录 | 选择原版中的设备，确认后合并最近 30 天的记录，原版 `WirelessBattery` 目录保持不变。 |
| 设置 → 关于 | 打开数据目录、查看诊断、申请设备支持或检查更新。可选每天检查，默认关闭。未内置发布公钥的构建仅提供手动下载。详见[签名与更新说明](docs/update.md)。 |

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

诊断报告位于 `%TEMP%\BatteryHub-Rust-dump.txt`。分享前请检查设备名称和标识。程序不会自动提交诊断报告。检查更新、查看在线教程或反馈问题时会访问 GitHub。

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
