# BatteryHub

[![Windows 构建与测试](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml/badge.svg)](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)

**0.3.0 · 仅支持 Windows x64**　把鼠标移到系统托盘的电池图标上，就能查看鼠标、键盘、耳机、手柄和无线麦克风的电量。图标显示当前可见设备中最低的有效电量。打开主窗口可以查看电量曲线、设置提醒、调整应用音量，或添加自定义设备。

电量驱动、后台监控和命令行用 Rust 实现。桌面端采用 Tauri 2、React 19、TypeScript、HeroUI v3 和 Tailwind CSS 4。程序可独立运行，无需安装原版 BatteryHub。

![BatteryHub 设备总览](docs/dashboard.png)

## 下载与启动

1. 在 [GitHub 发布页](https://github.com/BigTiger12688/BatteryHub/releases)查找所需版本。也可以登录 GitHub，在 [Windows 构建记录](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)选择通过的构建，从 **Artifacts** 下载 `BatteryHub-Windows-x64` 并解压。
2. 安装版运行 `BatteryHub-0.3.0-windows-x64-Setup.exe`，仅为当前用户安装。便携版解压 `BatteryHub-0.3.0-windows-x64.zip` 后运行 `BatteryHub.exe`。两种版本都使用当前用户的数据目录。
3. 桌面窗口需要 **Microsoft Edge WebView2 运行时**。安装包和便携包均未捆绑该运行时。系统缺少时，可从 [Microsoft 官方页面](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)安装 Evergreen Runtime。运行成品无需安装 Rust 或 Node.js。
4. 首次打开会自动扫描。常规设备默认每 60 秒刷新一次，右上角「刷新」可立即读取。只想体验界面时，在程序目录运行 `.\BatteryHub.exe --demo`，使用模拟数据，不查询外设或改写个人监控记录。

## 托盘与设备总览

![托盘图标悬停时的设备电量列表](docs/hover.png)

- **悬停**显示电量列表。点选设备打开详情，点击图钉可让列表在移开鼠标后继续显示。「设置 → 常规」可以关闭悬停、隐藏列表中的百分比或调整低电量图标阈值。
- **左键单击托盘图标**打开主窗口。右键菜单可立即刷新、打开设置、切换固定状态或退出。关闭主窗口会保留后台监控，需要停止时选择「退出 BatteryHub」。
- **设备总览**支持按连接状态筛选，也可以搜索名称、连接方式和图标标记。点击卡片可设置别名、图标颜色、标记、排序和单独提醒。隐藏后可在「已隐藏」中恢复。隐藏的设备不参与最低电量计算，也不显示在悬停列表、提醒和状态文件中。
- **想停止读取某个型号**，请到「设置 → 设备识别」按 VID 和 PID 忽略。该规则会影响具有相同编号的全部 HID 设备。只想收起某一张卡片时，在设备详情中隐藏即可。

## 0.3.0 的设备支持

### 猛玛 Hollyland LARK A2

接入 USB 接收器 `3547:0411` 后，桌面端每 3 秒独立读取一次。TX1 和 TX2 分别显示在线、电量、充电和静音状态。两支都在线时，设备总电量取较低值，并显示该发射器的充电状态。只有一支在线时使用它的读数，两支都离线时显示离线。相机版 `3547:0412` 不适用此协议。详见 [LARK A2 报告格式与测试](docs/lark-a2.md)。

### 自定义设备

从「添加设备」或「自定义设备」进入。没有公开协议时，可以手动记录电量。掌握报告格式后，可以导入 JSON 或填写 USB HID Feature、Input 规则，先用模拟报告检查电量与充电位，再确认「读取一次」。新建或修改的 HID 规则默认停用，实测成功后才能确认启用。每条规则可设 3 至 3600 秒的间隔。

详见 [自定义设备、固定协议模板与限制](docs/custom-devices.md)和[模拟报告的示例配置](docs/custom-device.example.json)。

## 监控与桌面功能

| 入口 | 功能与默认值 |
| --- | --- |
| 设置 → 常规 | 主题可跟随系统或选择深色、浅色。内置 26 种语言选项，缺少译文时可回退至英语，也可[添加本地翻译包](src/lang/README.md)。开机自启默认关闭，开启后使用当前用户的 `BatteryHubRust` 启动项。 |
| 设置 → 监控与提醒 | 常规轮询可设 5 至 3600 秒。低电量阈值默认 20%，分级提醒可在 10% 和 5% 继续提示。可开启充满提醒和预计续航不足 8 小时提醒。续航估算依赖历史记录。 |
| 设备详情 | 低电提醒留空时使用全局值，填 0 关闭。充电目标可设 1% 至 99%，达到目标时提醒，不控制充电。支持的电池会显示满充容量、设计容量和健康度。部分耳机可分别显示左右耳及充电盒的电量。 |
| 电量历史 | 查看最近 24 小时、7 天或 30 天的曲线、充电记录和续航估计。仅记录有效在线读数，通常间隔 30 分钟，充电状态变化时最短间隔 60 秒。数据不足时不推算续航。可清除单台记录，或从设置中清除全部历史。 |
| 电量历史 → 导入旧版记录 | 选择原版中对应的设备，确认后合并最近 30 天的电量记录。原版 `WirelessBattery` 目录及文件保持不变。 |
| 音频控制 | 选择默认输入和输出设备，调整主音量和各应用音量，切换静音。可选择记住应用音量、显示 Windows 媒体会话的封面和播放控制，支持上一首、播放或暂停、下一首。 |
| 设置 → 快捷键 | 全局快捷键默认关闭。启用后按 `Ctrl+Alt+Shift` 加 `M` 切换麦克风静音，`D` 切换输出静音，`V` 打开音频页，`O` 和 `I` 分别轮换输出和输入设备。可指定轮换顺序，为指定设备设置静音或切换快捷键。点击组合键重新录入，`Delete` 清除，`Esc` 取消。 |
| 蓝牙手柄闲置断开 | 默认关闭，可选 10、15、30 或 60 分钟。仅处理可确认蓝牙地址和输入状态的手柄。设备详情可单独设为「空闲时保持连接」。匿名 XInput 槽位和专用接收器不适用。 |
| 设置 → 关于 | 打开数据目录、查看诊断报告、申请设备支持或检查更新。可选每天检查一次。未内置发布公钥的构建仅提供手动下载，程序内安装须通过签名校验并由用户确认。详见[签名与更新说明](docs/update.md)。 |

**怎么看续航估计？** 「预计满电续航」取过去有效放电周期推算值的平均数。「预计剩余」按最近的耗电速度和当前电量估算。使用强度变化时，两者可能相差较大。切换图表时间范围不会改变续航估计。

**什么时候会再次提醒？** 同一轮放电中，每个低电量等级只提醒一次。开始充电或电量高于阈值 10 个百分点以上后，低电量提醒会重置。设备休眠、离线或电量未知时不会发出新提醒。

## 驱动范围与兼容性

Windows 后台使用蓝牙属性、标准 HID 电池用法、电池类接口、Windows.Gaming.Input、XInput 和厂商协议。USB 接收器覆盖部分 Logitech、VGN、Keychron、Razer、SteelSeries、HyperX、Corsair、Jabra、JBL、ROG、Rapoo、CHERRY、ATK、AJAZZ、AULA、MCHOSE、PlayStation 和 8BitDo 型号。请对照 [HID 型号与接口限制](src/hid/README.md)。

以下清单对照上游固定版本的 **143 个驱动源文件**，每行列出原驱动名、Rust 文件路径、移植状态和实现说明。自动测试检查遗漏、重复、文件路径和状态。`ported` 表示对应逻辑已经移植。一个文件可能覆盖多个型号，也可能只提供共享逻辑。具体硬件仍需按产品编号、接口和固件实测。

- [鼠标、键盘、复合接收器、自动识别与事件监听](docs/driver-input.tsv)
- [耳机、游戏手柄和厂商专用协议](docs/driver-audio.tsv)
- [蓝牙、串口、系统电量和手机连接](docs/driver-bt.tsv)
- [HeadsetControl 外部接口](docs/driver-helper.tsv)

部分键盘只通过蓝牙或特定固件报告电量。程序不会自动配对蓝牙设备。AirPods 的广播数据使用近似分档，AAP 模式需要已安装的兼容桥。若需额外的耳机控制功能，可将环境变量 `BATTERYHUB_HEADSETCONTROL` 设为可信本地 `headsetcontrol.exe` 的绝对路径并重启。该程序需自行安装。支持的耳机会在详情中提供对应选项，确认后才应用设置。

## 命令行

在 `BatteryHub.exe` 所在目录打开 PowerShell。桌面模式和命令行使用相同的驱动配置。

```powershell
.\BatteryHub.exe --list
.\BatteryHub.exe --json | ConvertFrom-Json
.\BatteryHub.exe --text
.\BatteryHub.exe --watch 60
.\BatteryHub.exe --demo --json
```

- `--list` 列出单次读数，`--text` 输出适用于状态栏的一行文字，`--json` 输出设备数组。`--watch` 每轮输出一行 JSON 数组，默认间隔 60 秒，可设 5 至 3600 秒。
- `percent=0` 是有效电量，`-1` 表示未知。判断当前电量时请同时检查 `connected` 和 `asleep`。文本中的 `×` 表示离线，`~` 表示休眠或缓存读数。支持分项电量的设备通过 `batteries` 数组提供各部件状态。
- `--history` 打开电量历史，`--tray` 在托盘启动，`--quit` 退出正在运行的监控程序。使用 `--demo --quit` 退出演示实例。`--help` 查看参数，`--version` 查看版本。
- 若没有读数，先唤醒设备，避免多个程序同时查询同一接收器，再运行 `--trace --list` 查看扫描结果并记录耗时。`--dump` 生成诊断报告，`--report` 可选择在记事本查看或同时打开 GitHub 反馈草稿。程序不会自动提交报告。
- `--experimental` 可临时启用受限的实验性探测。该功能默认关闭，可能唤醒设备或短暂影响音频。也可以在「设置 → 设备识别」中控制。

## 存储与隐私

安装版和便携版均将监控数据保存在 `%LOCALAPPDATA%\BatteryHub-Rust\`。正常退出时移除供其他状态栏读取的 `status.json`。卸载会保留个人配置与历史，手动修改或删除文件前请先退出程序。

| 文件 | 用途 |
| --- | --- |
| `settings.json` | 监控设置和设备偏好。开启音量记忆后，还包含应用标识与音量。 |
| `known.json` | 已识别的设备，用于显示断开连接的设备。 |
| `history.json` | 最近 30 天的电量历史和充电记录。 |
| `profiles.json` | 自定义设备和本机读取配置。分享时请导出单条规则。 |
| `trace.log` | 使用 `--trace` 时记录扫描耗时和设备数量。 |

诊断文件位于 `%TEMP%\BatteryHub-Rust-dump.txt`，分享前请检查设备名称和标识。检查更新会访问 GitHub。程序不会上传遥测、个人电量历史或媒体标题。

## 从源码构建

在 **Windows x64** 上准备 [Tauri 的 Windows 构建环境](https://v2.tauri.app/start/prerequisites/)，包括 Visual Studio C++ Build Tools、Windows SDK 和 WebView2。使用稳定版 Rust 的 `x86_64-pc-windows-msvc` 工具链及 Cargo，并安装 Node.js 22.12 或更高的 22.x 版本和 npm。仓库中的 `Cargo.lock` 和 `frontend/package-lock.json` 固定了构建依赖。

先在仓库根目录用 PowerShell 构建前端。默认的 Cargo 构建会嵌入 `frontend/dist` 中的资源。修改前端后，请重新执行前端构建再编译 Rust 程序。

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

仅检查前端类型可以运行 `npm --prefix frontend run check`。`npm --prefix frontend run build` 会执行 TypeScript 检查和 Vite 构建。生成的程序位于 `target\release\BatteryHub.exe`。

打包另需 **PowerShell 7 和 NSIS 3**。在仓库根目录运行 `.\scripts\package.ps1` 即可完整执行依赖安装、前端构建、Rust 检查、测试、发布构建和演示 JSON 自测，并在 `dist\` 生成便携 ZIP、当前用户安装程序及各自的 SHA-256 校验文件。默认脚本不执行 Windows 代码签名。[GitHub Actions 工作流](.github/workflows/build.yml)使用 Node.js 22 和稳定版 Rust 调用[同一打包脚本](scripts/package.ps1)。

## 来源与许可

基于 [krisgfx9/Wireless-Device-Battery-Monitor 的固定源码版本](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13) 重新实现。原作者 krisgfx9 和社区贡献者整理了大量协议、设备表和翻译，详见[上游贡献与协议来源](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/2c90c5c0b35dce82df7c3b0258453d1f63767e13/README.md#credits)。原作也使用 BatteryHub 名称，本仓库由移植者独立维护。

本移植版于 2026-12-20 对原项目进行修改，包含 Rust 驱动与后台、桌面界面、存储格式和测试。按 [GPL-3.0-or-later](LICENSE) 分发，不提供担保。
