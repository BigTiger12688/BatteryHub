<p align="center">
  <img src="icons/128x128.png" width="76" alt="BatteryHub">
</p>

<h1 align="center">BatteryHub</h1>

<p align="center"><strong>简体中文</strong> · <a href="README.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/">🌐 在线文档</a></p>

<p align="center"><strong>一个托盘图标，一眼看清哪台外设该充电。</strong></p>

<p align="center">
  BatteryHub 是一款免费开源的 Windows 无线外设电量监控工具，支持蓝牙和 2.4 GHz 接收器。<br>
  内置驱动收录 <a href="docs/devices.md"><strong>500+ 个设备型号与版本</strong></a>，覆盖键盘、鼠标、耳机、手柄和无线麦克风。<br>
  找不到型号？试试<a href="docs/custom-devices.md"><strong>自定义添加 USB 设备</strong></a>，不用写代码，也不用重装。
</p>

<p align="center">
  <a href="https://github.com/BigTiger12688/BatteryHub/releases/latest"><strong>⬇ 下载 Windows x64 版</strong></a> ·
  <a href="docs/devices.md">🔎 查型号</a> ·
  <a href="docs/help.md">📖 帮助</a> ·
  <a href="src/lang/README.md">🌐 26 种语言</a>
</p>

<p align="center">
  <a href="docs/dashboard.png"><img src="docs/dashboard.png" width="49%" alt="浅色设备总览，六台外设的电量和连接状态"></a>
  <a href="docs/dark.png"><img src="docs/dark.png" width="49%" alt="深色设备总览，麦克风 TX1 剩余 18%，TX2 剩余 96%"></a>
</p>

## 🌟 主要功能

- 🔋 **最低电量优先**　托盘图标始终显示可见设备中最低的在线电量，离线读数不参与比较。
- 🌐 **[支持 26 种界面语言](src/lang/README.md)**　在设置中切换简体中文、繁體中文、English、日本語、한국어、Deutsch、Français 等。[查看英文界面 →](docs/screenshots-en/dashboard.png)
- 🖱️ **悬停查看全部设备**　鼠标移到托盘图标上就能展开列表。已连接的设备排在前面，休眠和离线设备保留上次读数。
- 🎧 **多电池分开显示**　部分耳机能同时查看左耳、右耳和充电盒的电量。猛玛 [LARK A2](docs/lark-a2.md) 的两支麦克风也各有读数。
- 🔔 **三档低电提醒**　默认在 20%、10%、5% 提醒。可以让鼠标提前提醒，单独关闭耳机的低电通知，或设置充电目标。
- 📈 **最长 30 天电量历史**　查看充电记录，对比两台设备的耗电曲线。积累足够数据后，还能估算剩余续航。
- 🧩 **自己接入新设备**　可以自动识别、比对厂商软件读数、导入规则，也可以让自己的 AI 客户端协助验证。
- 🔒 **本地记录，离线可用**　查看电量、历史和帮助都无需注册。软件与设备库独立更新，新增规则可以单独获取。

## 🖥️ 哪台设备最需要充电？

开播前，两支麦克风一支还剩 **96%**，另一支只剩 **18%**。托盘会按 18% 提醒你。悬停就能看到是 **TX1**，不用逐个打开厂商软件。

<p align="center">
  <a href="docs/hover.png"><img src="docs/hover.png" width="40%" alt="浅色托盘悬停列表，显示两支麦克风及耳机各部件的电量"></a>
  <a href="docs/hover-dark.png"><img src="docs/hover-dark.png" width="40%" alt="深色托盘悬停列表，休眠和未连接设备排在后面"></a>
</p>

### 托盘图标怎么看？

同一枚图标会随电量变化。下图从左到右是正常、偏低、不足、紧急和暂无读数。每组左侧是放大图，右侧是 16 像素图标。数字仅用于说明，任务栏上只显示图标。

![托盘电量图标在浅色和深色任务栏的五种状态](docs/tray.png)

## 🚀 开始使用

从 [GitHub Releases](https://github.com/BigTiger12688/BatteryHub/releases/latest) 选择适合你的 Windows x64 版本。

| 下载 | 怎么用 |
| --- | --- |
| 📦 [安装版 · EXE](https://github.com/BigTiger12688/BatteryHub/releases/latest) | 下载以 `-Setup.exe` 结尾的文件，双击运行安装向导，之后从开始菜单打开 BatteryHub。 |
| 🗂️ [便携版 · ZIP](https://github.com/BigTiger12688/BatteryHub/releases/latest) | 下载 `.zip` 文件并解压到单独的文件夹，直接运行 `BatteryHub.exe`。 |

1. 在 Windows 中连接蓝牙设备，或插上 2.4 GHz 接收器。
2. 启动 BatteryHub，唤醒外设，按 `F5` 刷新。
3. 关闭主窗口后，程序会留在托盘。要完全退出，右键单击托盘图标并选择「退出」。

如果系统缺少 [WebView2 运行时](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)，请安装 Evergreen Runtime。

## 🔎 怎么确认我的设备能用？

内置驱动已收录 **[82 个品牌、546 个型号与版本 →](docs/devices.md)**。通用协议还能读取清单之外的设备。先连接、唤醒，再按 `F5`，总览中电量正确就可以直接使用。

| 连接方式 | 如何查看电量 |
| --- | --- |
| 🔵 蓝牙 | 在 Windows 中配对并连接。只要系统能读到标准电量，通常无需单独适配。 |
| 📡 2.4 GHz 接收器 | 插入接收器，切换到对应的无线模式。BatteryHub 会自动匹配内置驱动和设备库。 |
| 🔌 未识别的 USB 外设 | 打开[自定义设备](docs/custom-devices.md)，从可读的 HID 报告中查找电量，核对后保存。 |

同一款设备换用不同接收器、固件或连接方式，能读到的数据可能不同。[查看连接条件与限制 →](src/hid/README.md)

## 🧩 没收录的设备，自己添加

**手边没有新设备也能试。** 打开 **自定义设备 → 试用示例设备**，切换左右耳、充电盒和双麦场景。看看左耳离线后托盘显示谁的电量，再点「用此模板编辑」查看配置。

一份报告最多可以读取 **8 个部件**，每个部件都可以单独设置电量、在线、充电、充满和静音状态。

打开 **自定义设备**，插入接收器，选择设备并点 **自动识别**。如果还不能确定哪个数字代表电量，可以按手头的条件继续。

| 你有什么 | 选择哪个入口 | 下一步 |
| --- | --- | --- |
| 厂商软件或设备屏幕能显示电量 | [厂商软件比对](docs/help.md#厂商软件比对) | 用两个不同电量下的读数比对，排除碰巧相同的数字。 |
| 已有别人分享的规则 | [导入配置](docs/custom-devices.md) | 导入 JSON，核对型号和试读结果。 |
| 有模型服务的 API Key | [内置 AI](docs/ai.md) | 可选 OpenAI Chat Completions、Responses、Anthropic Messages 或 Gemini。 |
| 有能操作本机的 AI 客户端 | [我的 AI 客户端](docs/help.md#我的-ai-客户端) | 复制提示词给客户端，通过本机 CLI 或 MCP 完成验证。 |

<p align="center">
  <a href="docs/custom.png"><img src="docs/custom.png" width="49%" alt="左右耳与充电盒的独立电量和充电状态"></a>
  <a href="docs/custom-dark.png"><img src="docs/custom-dark.png" width="49%" alt="双麦克风的电量、静音和充电状态"></a>
</p>

核对实际电量后，点击 **确认并加入监测**。自定义规则适用于可读取的 USB HID 报告。若厂商软件也没有电量，先看[如何判断设备能否上报电量](docs/help.md#厂商软件不显示电量)，再考虑[固件方案](docs/help.md#编译固件)。

## 📊 提醒与续航

**鼠标剩 30% 就提醒，键盘剩 10% 再提醒。** 点击设备卡片设置单独的低电阈值，或在「设置 → 低电提醒」修改全局三档，查看托盘图标并试发通知。

<p align="center">
  <a href="docs/levels.png"><img src="docs/levels.png" width="49%" alt="浅色低电提醒，三档阈值和托盘图标"></a>
  <a href="docs/levels-dark.png"><img src="docs/levels-dark.png" width="49%" alt="深色低电提醒，三档阈值和通知样式"></a>
</p>

**一次充电能用多久？** 在「电量历史」切换 24 小时、7 天或 30 天，查看充电前后的变化，也可以添加另一台设备一起对比。

<p align="center">
  <a href="docs/history.png"><img src="docs/history.png" width="49%" alt="浅色电量历史，24 小时耗电趋势与充电记录"></a>
  <a href="docs/history-dark.png"><img src="docs/history-dark.png" width="49%" alt="深色电量历史，剩余续航与满电续航估计"></a>
</p>

### 桌面通知

低电时能一眼看到哪台设备需要充电，充满后也能收到提醒。点击卡片直接打开设备详情。卡片跟随软件的浅色或深色主题。

![低电和充满通知的明暗主题对照，左侧浅色，右侧深色](docs/notifications.png)

在「设置 → 低电提醒」选择提醒档位或「已充满」，点击显示器图标即可试发桌面通知。[查看通知设置](docs/help.md#低电和充满时的桌面通知)

## 📚 文档与支持

| 分类 | 入口 |
| --- | --- |
| 📖 日常使用 | [使用帮助](docs/help.md) · [常见问题](docs/help.md#常见问题) · [故障排查](docs/faq.md) |
| 🌐 语言 | [繁體中文](docs/help.zh-TW.md) · [English](docs/help.en.md) · [本地语言包](src/lang/README.md) |
| 🧰 设备接入 | [自定义设备教程](docs/custom-devices.md) · [Feature 示例](docs/custom-device.example.json) · [Input 示例](docs/custom-device.input.json) · [客户端 Skill](skills/batteryhub/SKILL.md) |
| 🛠️ 开发与维护 | [构建、命令行与诊断](docs/development.md) · [本地数据与隐私](docs/development.md#本地数据与隐私) · [软件和设备库更新](docs/update.md) |
| 💬 反馈 | [提交问题或申请适配](https://github.com/BigTiger12688/BatteryHub/issues) · [作者 BigTiger](https://ibigtiger.com/) |

## 🙏 致谢与许可

BatteryHub 是 [BigTiger](https://github.com/BigTiger12688) 独立维护的 Windows Rust 重写版，基于 [krisgfx9/Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13)。感谢[原作者和社区贡献者](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/2c90c5c0b35dce82df7c3b0258453d1f63767e13/README.md#credits)整理的设备协议、型号表与翻译。

本版于 2026-12-20 修改了设备驱动、后台、界面、数据存储和测试，按 [GPL-3.0-or-later](LICENSE) 分发，不提供担保。
