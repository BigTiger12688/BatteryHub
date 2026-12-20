# BatteryHub

[![Build and test](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml/badge.svg)](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)

用 Rust 编写的无线外设电量监视器。在 Windows 任务栏或托盘查看鼠标、键盘、耳机和手柄的电量，点击设备查看趋势、充电记录、容量和续航估计。本项目仅支持 Windows。

**Windows x64 · Rust 独立移植版**   本程序的界面和内置驱动直接用 Rust 实现，可以在没有原版程序的电脑上运行。开发基准和许可见文末。

![使用模拟数据的 Windows 设备概览](docs/dashboard.png)

![任务栏示例](docs/taskbar.png)

<details><summary>耳机与充电盒分项读数示例</summary>

![左右耳和充电盒的独立电量](docs/earbuds.png)

</details>

## 快速开始

1. 登录 GitHub，打开 [构建记录](https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml)，选择最近一次通过的构建，在 Artifacts 下载 Windows x64 构建产物。也可以按下文从源码构建。
2. 运行名称以 `-Setup.exe` 结尾的当前用户安装向导，或解压便携 ZIP 后运行 `BatteryHub.exe`。第一次打开会扫描外设，默认每 60 秒刷新。点击右上角的“刷新”可立即重新读取。
3. 左键点击设备查看历史。右键菜单可改名、隐藏、置顶、单独设置提醒阈值，或从原版导入电量记录。隐藏只影响任务栏、托盘、通知和状态文件，概览仍保留管理入口。
4. 关闭主窗口会继续监控。要完全退出，请在设置或托盘菜单中选择“退出 BatteryHub”。开机启动默认关闭，开启后使用当前用户的 Run 项 `BatteryHubRust`。
5. 若只想体验界面，可运行 `BatteryHub.exe --demo`，不访问外设，不写入个人监控数据。上面的截图来自演示模式。

## 驱动对照

逐项对照上游 143 个驱动源文件，列出其对应的 Rust 模块和实现范围。每张表的四列为原驱动名、实现路径、移植状态、协议说明。测试会检查遗漏、重复、移植状态和失效的文件链接。一个源文件可能覆盖多个设备，也可能只提供共享逻辑。

- [鼠标、键盘、复合接收器、自动识别与事件监听](docs/driver-input.tsv)
- [耳机、游戏手柄和厂商专用协议](docs/driver-audio.tsv)
- [蓝牙、串口、系统电量和手机连接](docs/driver-bt.tsv)
- [HeadsetControl 外部接口](docs/driver-helper.tsv)

`ported` 指已实现对应逻辑，`partial` 指记录中仍有已知差异。当前清单中 143 项均有对应实现。清单不代表所有固件已通过真机验收。硬件兼容性取决于产品编号、接口布局和固件版本。

## 设备与读数

- **Windows** 读取蓝牙设备属性、标准 HID 电池用法、电池类接口、Windows.Gaming.Input 和 XInput。部分耳机可以补充左右耳及充电盒读数。AirPods 广播为近似分档，不能当成高精度测量。
- **USB 接收器** 覆盖部分 Logitech、VGN、Keychron、Razer、SteelSeries、HyperX、Corsair、Jabra、JBL、ROG、Rapoo、CHERRY、ATK、AJAZZ、AULA、MCHOSE、PlayStation、8BitDo 等型号。请对照 [实测情况、具体型号和接口限制](src/hid/README.md)，品牌相同不代表协议兼容。
- **读数语义** 为 0 的电量是有效值，`-1` 表示未知。`×` 表示离线，`~` 表示休眠或沿用上一次读数。设备离线时系统可能保留旧数值，判断时应同时检查 `connected` 和 `asleep`。部分键盘只通过蓝牙或特定固件提供电量。
- **排查** 可先唤醒设备，再运行 `--list` 和 `--dump`。同时运行多个访问同一接收器的程序可能使查询超时。诊断报告只在本地生成，请在分享前检查内容。

## 桌面功能

| 功能 | 用法 |
| --- | --- |
| 显示 | 从设置选择百分比、紧凑显示、电量环、托盘数字或图标。任务栏空间不足时悬浮在工作区。支持选择显示器、对齐和偏移、拖动锁定、主题、品牌色、单设备配色及短标签。DisplayFusion 与 MyDockFinder 兼容选项默认关闭。 |
| 提醒 | 默认 20%，可按设备选 5% 至 40% 或关闭。可在 10%、5% 继续提醒，另有充满提醒和自定义充电目标。充电时或超过阈值 10 个百分点后重置低电提醒。 |
| 历史 | 查看 24 小时、7 天或 30 天的走势。只保存有效的在线数值，正常采样间隔 30 分钟，充电状态变化时至少间隔 60 秒。数据不足时不推算续航。 |
| 电池详情 | 电池支持容量上报时，按满充容量与设计容量之比计算健康度，显示期间变化。部分耳机还能分别显示左耳、右耳和充电盒。历史满电续航采用过去放电周期的平均值，预计剩余时间按最近的消耗速度计算。两项在使用强度改变时会有差异。 |
| 驱动与诊断 | 可按 VID 和 PID 忽略设备，查看未识别设备，打开支持申请草稿。实验识别额外发送受限型号查询，可能唤醒设备或短时影响音频，默认关闭。 |
| 更新 | 通过 GitHub 检查发布版本，可选每天检查。未内置发布公钥的构建只提供手动下载。详见[签名与更新说明](docs/update.md)。 |
| 迁移 | 在设备菜单选择“从原版导入电量历史”，选定旧设备键后确认。只合并最近 30 天的读数，不改写原版文件。 |
| 音量与媒体 | “应用音量”可调整输出设备及应用音量和静音。可选“显示正在播放”读取 Windows 媒体会话，支持封面、独立悬浮窗、上一首、播放或暂停、下一首。可开启应用音量记忆、麦克风小组件和独立托盘图标。 |
| 快捷键 | 开启后用 Ctrl+Alt+Shift 加 M 切换麦克风静音、D 切换系统输出静音、V 打开混音器，O 和 I 轮换输出和输入设备。可设置单独的静音或默认设备快捷键。选择快捷键后按新组合键，Delete 清除，Esc 取消。F5 刷新，方向键切换设备与时段，Esc 收起。 |
| 空闲手柄 | 默认关闭。选择 10、15、30、60 分钟后，仅处理可确认蓝牙地址和输入状态的游戏手柄，设备菜单可以单独排除。匿名 XInput 槽位或专用接收器不适用。 |
| 可选耳机扩展 | 将环境变量 `BATTERYHUB_HEADSETCONTROL` 设为自己信任的本地 `headsetcontrol.exe` 的绝对路径，重启程序启用。只有支持的耳机会显示设置选项，只有主动选择命令才更改设备设置。未捆绑该第三方程序。 |

界面支持 26 种内置语言和[本地翻译包](src/lang/README.md)。快捷键菜单可按组合键、应用名或英文描述搜索 Windows 和常用软件的快捷键。参考条目来自上游的 hotkey_model.h，运行时还会检查组合键能否注册。

## 命令行

```powershell
.\BatteryHub.exe --history
.\BatteryHub.exe --trace --list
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

`--json` 输出单次读取的设备数组，`--watch` 按指定秒数持续输出每行一个数组。Windows PowerShell 里可用 `.\BatteryHub.exe --json | ConvertFrom-Json`。Windows 的 `--report` 可打开本地诊断文本和 GitHub 设备支持申请草稿，不会替用户提交问题。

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

Windows 输出为 `target/release/BatteryHub.exe`。在 Windows PowerShell 7 运行 `./scripts/package.ps1` 会执行检查、构建、自测并生成便携 ZIP、安装向导和两个文件的 SHA-256。打包需要 NSIS 3。可执行文件未进行代码签名。

## 使用限制

- 设备读数由硬件提供，休眠、同时运行多个厂商程序或缺少专用固件都可能导致查询超时。未配对的蓝牙设备不会被自动配对。部分耳机功能需要单独的 HeadsetControl，AirPods 的 AAP 模式需要已安装的兼容桥。
- 多显示器、自定义任务栏和不同 Windows 版本的桌面布局仍需分别验证。音量记忆启用后会在本地保存音频应用标识与音量。删除设置文件前请先退出程序。
- 设置、快捷键和历史数据使用本程序的独立格式。卸载程序保留个人设置和历史记录。

## 来源与许可

基于 [krisgfx9/Wireless-Device-Battery-Monitor 的固定源码版本](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13) 重新实现。原作者 krisgfx9 和社区贡献者整理了大量协议、设备表和翻译，详见[上游贡献与协议来源](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/2c90c5c0b35dce82df7c3b0258453d1f63767e13/README.md#credits)。原作也使用 BatteryHub 名称，本仓库由移植者独立维护。

Independent Rust port of BatteryHub by krisgfx9 and contributors. Changes made on 2026-12-20 include the Rust implementation, desktop UI, storage formats and tests. Distributed under [GPL-3.0-or-later](LICENSE), without warranty.
