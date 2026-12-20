# BatteryHub

[![Build and test](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml/badge.svg)](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)

用 Rust 编写的无线外设电量监视器。在 Windows 任务栏或托盘查看鼠标、键盘、耳机和手柄的电量，点击设备查看趋势、充电记录和续航估计。Linux 提供命令行版。

**当前是独立移植版，尚未覆盖原作的全部设备与功能。** 本程序的界面和内置驱动直接用 Rust 实现，可以在没有原版程序的电脑上运行。开发基准和许可见文末。

![使用模拟数据的 Windows 设备概览](docs/dashboard.png)

![任务栏示例](docs/taskbar.png)

## 快速开始

1. 登录 GitHub，打开 [构建记录](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)，选择最近一次通过的构建，在 Artifacts 下载对应系统的压缩包。也可以按下文从源码构建。
2. Windows 版解压后运行 `BatteryHub.exe`。第一次打开会扫描外设，默认每 60 秒刷新。点击右上角的“刷新”可立即重新读取。
3. 左键点击设备查看历史。右键菜单可改名、隐藏、置顶、单独设置提醒阈值，或从原版导入电量记录。隐藏只影响任务栏、托盘、通知和状态文件，概览仍保留管理入口。
4. 关闭主窗口会继续监控。要完全退出，请在设置或托盘菜单中选择“退出 BatteryHub”。开机启动默认关闭，开启后使用当前用户的 Run 项 `BatteryHubRust`。
5. 若只想体验界面，可运行 `BatteryHub.exe --demo`，不访问外设，不写入个人监控数据。上面的截图来自演示模式。

## 设备与读数

- **Windows** 读取蓝牙设备属性、标准 HID 电池用法、电池类接口、Windows.Gaming.Input 和 XInput。部分耳机可以补充左右耳及充电盒读数。AirPods 广播为近似分档，不能当成高精度测量。
- **USB 接收器** 覆盖部分 Logitech、VGN、Keychron、Razer、SteelSeries、HyperX、Corsair、Jabra、JBL、ROG、Rapoo、CHERRY、ATK、AJAZZ、AULA、MCHOSE、PlayStation、8BitDo 等型号。请对照 [实测情况、具体型号和接口限制](src/hid/README.md)，品牌相同不代表协议兼容。
- **Linux** 优先读取内核 `/sys/class/power_supply` 的设备电池，系统有 `busctl` 时也会检查 UPower 和 BlueZ。Linux 版目前没有桌面界面和厂商 HID 驱动。
- **读数语义** 为 0 的电量是有效值，`-1` 表示未知。`×` 表示离线，`~` 表示休眠或沿用上一次读数。设备离线时系统可能保留旧数值，判断时应同时检查 `connected` 和 `asleep`。部分键盘只通过蓝牙或特定固件提供电量。
- **排查** 可先唤醒设备，再运行 `--list` 和 `--dump`。同时运行多个访问同一接收器的程序可能使查询超时。诊断报告只在本地生成，请在分享前检查内容。

## 桌面功能

| 功能 | 用法 |
| --- | --- |
| 显示 | 从设置选择百分比、紧凑显示、电量环、托盘数字或图标。任务栏空间不足时悬浮在工作区。支持多任务栏、拖动、锁定位置、跟随系统主题和手动切换语言。 |
| 提醒 | 默认 20%，可按设备选 5% 至 40% 或关闭。可在 10%、5% 继续提醒，另有充满提醒和自定义充电目标。充电时或超过阈值 10 个百分点后重置低电提醒。 |
| 历史 | 查看 24 小时、7 天或 30 天的走势。只保存有效的在线数值，正常采样间隔 30 分钟，充电状态变化时至少间隔 60 秒。数据不足时不推算续航。 |
| 迁移 | 在设备菜单选择“从原版导入电量历史”，选定旧设备键后确认。只合并最近 30 天的读数，不改写原版文件。 |
| 音量与媒体 | “应用音量”可调整输出设备及应用音量和静音。可选“显示正在播放”读取 Windows 媒体会话，支持上一首、播放或暂停、下一首。 |
| 快捷键 | 开启后用 Ctrl+Alt+Shift 加 M 切换麦克风静音、H 切换系统输出静音、V 打开混音器。F5 刷新，方向键切换设备与时段，Esc 收起。 |
| 空闲手柄 | 默认关闭。选择 10、15、30、60 分钟后，仅处理可确认蓝牙地址和输入状态的游戏手柄，设备菜单可以单独排除。匿名 XInput 槽位或专用接收器不适用。 |
| 可选耳机扩展 | 将环境变量 `BATTERYHUB_HEADSETCONTROL` 设为自己信任的本地 `headsetcontrol.exe` 的绝对路径，重启程序启用。只有支持的耳机会显示设置选项，只有主动选择命令才更改设备设置。未捆绑该第三方程序。 |

## 命令行

```powershell
.\BatteryHub.exe --list
.\BatteryHub.exe --json
.\BatteryHub.exe --text
.\BatteryHub.exe --watch 60
.\BatteryHub.exe --dump
.\BatteryHub.exe --report
.\BatteryHub.exe --demo --json
.\BatteryHub.exe --tray
.\BatteryHub.exe --quit
```

`--json` 输出单次读取的设备数组，`--watch` 按指定秒数持续输出每行一个数组。Windows PowerShell 里可用 `.\BatteryHub.exe --json | ConvertFrom-Json`。Linux 使用 `./BatteryHub`，可用 `--help` 查看参数。Windows 的 `--report` 打开本地诊断文本，不会替用户提交问题。

## 存储与隐私

Windows 数据保存在 `%LOCALAPPDATA%\BatteryHub-Rust\`，配置为 `settings.json`，历史为 `history.json`，供其他状态栏读取的 `status.json` 会在正常退出时移除。原版目录 `WirelessBattery` 保持独立。文件内有设备标识、名称和时间，请按个人数据保管。程序不会上传遥测、历史或媒体标题。Windows 诊断文件在 `%TEMP%\BatteryHub-Rust-dump.txt`。

## 从源码构建

需要近期稳定版 Rust 和 Cargo。Windows 使用 MSVC 工具链、Visual Studio C++ Build Tools 及 Windows SDK 编译资源。无需安装 Node.js 或 WebView 运行时。

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

Windows 输出为 `target/release/BatteryHub.exe`，Linux 输出为 `target/release/BatteryHub`。在 Windows PowerShell 7 运行 `./scripts/package.ps1` 会执行检查、构建、自测和 ZIP 打包。可执行文件未进行代码签名。

## 当前差异

当前移植还没有上游全部厂商驱动、未知设备实验探测、全部语言、媒体封面及音量记忆、完整的电池健康分析、第三方任务栏适配、自动更新、安装向导和 Linux 托盘界面。多屏布局和不同固件的行为仍需更多实机验证。仓库中的测试包括模拟报文和边界输入，不能替代逐个型号的实机验证。

## 来源与许可

基于 [krisgfx9/Wireless-Device-Battery-Monitor 的固定源码版本](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13) 重新实现。原作者 krisgfx9 和社区贡献者整理了大量协议、设备表和翻译，详见[上游贡献与协议来源](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/2c90c5c0b35dce82df7c3b0258453d1f63767e13/README.md#credits)。原作也使用 BatteryHub 名称，本仓库由移植者独立维护。

Independent Rust port of BatteryHub by krisgfx9 and contributors. Changes made on 2026-12-20 include the Rust implementation, desktop UI, storage formats and tests. Distributed under [GPL-3.0-or-later](LICENSE), without warranty.
