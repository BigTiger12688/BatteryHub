<p align="center"><a href="README.md"><img src="docs/switch-en.svg" width="220" height="52" alt="Switch to English"></a></p>

<p align="center"><img src="docs/batteryhub-cover.png" width="100%" alt="BatteryHub · Windows 无线外设电量监测工具"></p>
<h1 align="center">BatteryHub</h1>

<p align="center">
  本项目是独立维护的 <a href="https://github.com/krisgfx9/Wireless-Device-Battery-Monitor">BatteryHub</a> Rust 移植版。原版由 <a href="https://github.com/krisgfx9">krisgfx9</a> 创建，<a href="https://github.com/krisgfx9/Wireless-Device-Battery-Monitor#credits">社区贡献者</a>共同参与开发。
</p>

<p align="center">
在 Windows 上一起看蓝牙、2.4 GHz 外设和本机电池。<br>
<strong>500+ 型号与版本 · 2,900+ 条可编辑规则 · 26 种语言</strong><br>
没有你的型号？导入社区配置，或自己添加，再分享给用同款设备的人。
</p>

> **🎮 游戏选了「全屏」，桌面电量浮窗却不见了？** 在允许 Xbox Game Bar 叠加的游戏中，BatteryHub Game Bar Widget 支持独占全屏下的电量显示和低电提醒。[全屏和无边框有什么区别？](#-把低电提醒留在游戏边缘) · [获取小组件](https://apps.microsoft.com/detail/9PH2K2WKGSBD?hl=zh-CN)

<!-- github-badges:start -->
<p align="center">
  <a href="https://github.com/BigTiger12688/BatteryHub/releases/latest" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/v/release/BigTiger12688/BatteryHub?style=flat&amp;label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC&amp;logo=github&amp;logoColor=white&amp;color=2563eb" alt="最新正式版"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/download.html" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Windows-x64-2563eb?style=flat" alt="Windows · x64"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/tree/download-stats" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FBigTiger12688%2FBatteryHub%2Fdownload-stats%2Fbadge.json&amp;label=%E4%B8%8B%E8%BD%BD%E9%87%8F&amp;style=flat" alt="GitHub 和 Cloudflare R2 的安装包及便携版下载量"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/stargazers" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/stars/BigTiger12688/BatteryHub?style=flat&amp;label=Stars&amp;logo=github&amp;logoColor=white&amp;color=b45309" alt="GitHub Stars"></a>
  <a href="LICENSE" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E8%AE%B8%E5%8F%AF-GPL--3.0--or--later-475569?style=flat&amp;logo=gnu&amp;logoColor=white" alt="许可 · GPL-3.0-or-later"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/sponsor/?lang=zh-CN" target="_blank" rel="noopener noreferrer" title="使用微信、支付宝或 Ko-fi 给 BatteryHub 捐赠"><img src="https://img.shields.io/badge/%E7%BB%99%20BatteryHub%20%E6%8D%90%E8%B5%A0-be185d?style=flat&amp;logo=githubsponsors&amp;logoColor=white" alt="给 BatteryHub 捐赠"></a>
  <a href="#contributors"><img src="https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fraw.githubusercontent.com%2FBigTiger12688%2FBatteryHub%2Fmain%2F.all-contributorsrc&amp;query=%24.contributors.length&amp;label=All%20Contributors&amp;color=e67e22&amp;style=flat" alt="All Contributors"></a>
</p>
<!-- github-badges:end -->

<p align="center"><a href="https://bigtiger12688.github.io/BatteryHub/">🌐 在线文档</a> · <a href="https://bigtiger12688.github.io/BatteryHub/zh/badges.html" target="_blank" rel="noopener noreferrer" title="进入导航页，点击任意徽章会在新标签页打开">徽章导航 ↗</a></p>

<p align="center">
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/download.html"><strong>⬇ 下载 Windows x64 版</strong></a> ·
  <a href="https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell"><strong>🧩 配置分享中心</strong></a> ·
  <a href="docs/custom-devices.md">自定义设备教程</a> ·
  <a href="https://github.com/BigTiger12688/BatteryHub/issues/new?template=device-request.yml">申请设备支持</a>
</p>

<!-- microsoft-store:start -->
<p align="center">
  <a href="https://apps.microsoft.com/detail/9nznk4hhv1z3?hl=zh-CN">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://get.microsoft.com/images/zh-cn%20light.svg">
      <img src="https://get.microsoft.com/images/zh-cn%20dark.svg" width="220" alt="从 Microsoft Store 下载 BatteryHub">
    </picture>
  </a>
</p>
<!-- microsoft-store:end -->

<!-- intro:start -->
<p align="center"><strong>▶ 72 秒了解 BatteryHub</strong> · <a href="https://bigtiger12688.github.io/BatteryHub/zh/?quality=4k#intro">观看 4K 60 帧原片</a></p>

https://github.com/user-attachments/assets/e32ddace-d324-4802-a5a6-3bf0122f728e
<!-- intro:end -->

[📚 分步教程](docs/guides/index.md) · [📘 Wiki](https://github.com/BigTiger12688/BatteryHub/wiki) · [📋 适配与修复进度](https://github.com/users/BigTiger12688/projects/3) · [🔎 查型号](docs/devices.md) · [💡 常见问题](docs/faq.md)

![Windows 任务栏模式，依次显示充电中的耳机 58%、K8 键盘 18%、鼠标 86%、麦克风 63%、耳机 100%、Q10 键盘 74% 和鼠标 85%](docs/social-taskbar.zh.png)

你可以在任务栏为**每台设备显示一个图标**，也可以在系统托盘选择「**单个图标**」，鼠标悬停即可查看全部设备的电量。

![初雪主题下的悬停弹窗，左侧列出全部七台设备，右侧显示耳机左右耳、充电盒电量和近 24 小时走势](docs/social-hover.zh.png)

[🖥️ 开启任务栏模式](docs/guides/taskbar-battery.md) · [🍃 了解空闲时如何节能](#-减少后台查询随时查看通信统计)

![托盘浮窗与分电池读数](docs/social.zh.png)

![设备总览](docs/social-main.zh.png)

<div align="center">

| 🧩 设备与配置 | 🔋 电量与续航 | 🖥️ 桌面与游戏 | 🔔 提醒与设置 | 🧰 工具与支持 |
| :---: | :---: | :---: | :---: | :---: |
| [🗃️ 设备库](#-找同款配置或自己添加) | [📊 设备总览](#-同一屏看清每块电池) | [🏝️ 灵动岛](#️-灵动岛让变化自己出现) | [🪫 低电提醒](#-分级提醒充电目标单独设) | [✅ 兼容性查询](#-怎么确认我的设备能用) |
| [➕ 自定义设备](#-找同款配置或自己添加) | [🎧 分部件电量](#-同一屏看清每块电池) | [🎮 游戏模式](#-把低电提醒留在游戏边缘) | [⚡ 充满提醒](#-分级提醒充电目标单独设) | [🔬 设备识别](#-排查识别问题) |
| [🤝 配置分享](#-一人适配同款用户也能用) | [💻 本机电池](#-笔记本平板和掌机的本机电池) | [🕹️ 游戏电量浮窗](#-把低电提醒留在游戏边缘) | [🎯 充电目标](#-分级提醒充电目标单独设) | [🙋 申请设备支持](#-没有匹配规则时提交适配申请) |
| [📥 配置导入](#-一人适配同款用户也能用) | [🔍 电量分析](#-电量为什么跳了把三种读数放在一起看) | [⌨️ 快捷键速览](#️-按住看电量松开继续操作) | [🔊 提示声音](#-听声音就知道哪台设备需要充电) | [📦 下载与安装](#-开始使用) |
| [📝 规则编辑](#-从现有规则开始修改) | [🧠 自动学习与校准](#-电量为什么跳了把三种读数放在一起看) | [🎨 卡片设计](#-自己搭一张会随电量变化的卡片) | [🔕 设备静音](#-设备别名顺序和独立偏好) | [🔄 软件与设备库更新](#-软件和设备库分别更新) |
| [🛠️ 高级编辑](#️-在高级编辑器里拆分部件和报告) | [📈 电量历史](#-看看一次充电实际用了多久) | [🖱️ 托盘图标](#️-一个托盘图标或每台设备一个) | [🎛️ 设备偏好](#-设备别名顺序和独立偏好) | [📖 离线帮助](#-离线帮助与诊断) |
| [🤖 AI 辅助](#-让自己的-ai-客户端协助分析) | [⏳ 续航预估](#-看看一次充电实际用了多久) | [🪟 任务栏与多屏](#️-把常用设备放在不同屏幕) | [⏱️ 监控设置](#️-按使用场景调整监控) | [⌨️ 命令行工具](#-离线帮助与诊断) |
| [🔌 USB 抓包](#-查看-usb-请求和回复) | [🍃 通信与节能](#-减少后台查询随时查看通信统计) | [🌈 主题与语言](#️-从初雪开始换一套自己的配色) | [💤 蓝牙闲置断开](#️-按使用场景调整监控) | [📂 数据与诊断](#️-查找本地数据和诊断报告) |

</div>

## 🌟 主要功能

一条规则可以覆盖多个型号，同一型号也可能有多个版本。截图使用默认主题「初雪」和示例数据，实际读数取决于设备、固件和连接方式。

### 🍃 减少后台查询，随时查看通信统计

**鼠标还在用，键盘可以继续休息。** 有些无线设备会被电量查询唤醒。能可靠区分设备输入时，BatteryHub 会分别安排查询。移动鼠标时，闲置的键盘可以继续等待自己的按键或电量上报。

- **空闲时少打扰。** 优先利用设备上报，合并重复查询。把鼠标移到任务栏图标上查看电量时，弹窗直接读取已有数据，不会额外扫描设备。
- **有变化时及时跟进。** 恢复输入、重新连接或收到可靠的充电信号时，可以提前核对电量。没有相应信号的设备仍需定时查询，充电状态可能到下次读取时才更新。
- **查看实际通信次数。** 点开设备卡片里的「通信与节能」，查看过去 24 小时的主动查询、设备上报和跳过查询次数。支持空闲监测的设备还能看到本次运行中因空闲而跳过的次数。跳过查询不会把旧电量记作新采样，次数也不能直接换算成省下的电量。

![设备详情中的通信与节能统计](docs/energy.png)

### 🧩 找同款配置，或自己添加

设备库内置 **2,900 多条可编辑规则**。试试搜索型号、品牌，或者输入接收器的硬件编号，例如 `3547:0411`。同一编号可能对应不同固件，选中后先核对设备和连接方式。个人规则排在前面，可以编辑、分享、导出、复制或删除。

![找同款配置，或自己添加](docs/library.png)

### 🤝 一人适配，同款用户也能用

打开「自定义设备」里的[配置分享中心](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell)，下载同款设备的 JSON。点「导入配置」，核对型号、报告和查询，再用实机试读。想分享自己的成果，在设备库点「分享」，附上导出的文件和实测条件。

![一人适配，同款用户也能用](docs/custom-devices.png)

### 🏝️ 灵动岛，让变化自己出现

把灵动岛放在指定屏幕边缘，选择常驻、仅低电或充电时显示，或只在提醒时出现。休眠、唤醒、断开和充电等提醒可以分别设置。紧凑标签在空间不足时自动换行，主屏全屏游戏时，副屏仍可显示灵动岛。

![灵动岛，让变化自己出现](docs/island.png)

### 🎮 把低电提醒留在游戏边缘

**同样铺满屏幕，为什么有时看不到电量？** 以《英雄联盟》为例，「窗口模式」里可以选「无边框」或「全屏」。两者看起来很像，显示方式却可能不同。

- **无边框全屏**的游戏窗口铺满整个屏幕。一般可以直接用 BatteryHub 的桌面浮窗，无需安装小组件。
- **独占全屏**时，游戏独自控制这块显示器的画面。即使桌面浮窗已置顶，也可能被游戏遮住。

**选了「全屏」就一定是独占全屏吗？** 不一定。[Windows 全屏优化](https://devblogs.microsoft.com/directx/demystifying-full-screen-optimizations/)生效时，即使游戏请求独占全屏，系统也可能改用优化后的无边框模式，让游戏栏等内容叠加显示。要查看这项设置，右键单击游戏本体的 `.exe` 文件，打开「属性 → 兼容性」。注意选项叫「**禁用全屏优化**」，勾选才是关闭优化，未勾选则允许系统使用优化。

**想保留游戏里的「全屏」设置？** 可以先试 [BatteryHub Game Bar Widget](https://apps.microsoft.com/detail/9PH2K2WKGSBD?hl=zh-CN)。安装版、便携版和微软商店版都能用。保持 BatteryHub 运行即可，无需再装一份主程序。

1. 在「游戏模式」中，把游戏电量浮窗或低电指示条的显示方式选为 **Xbox Game Bar**。两项可分别设置，安装引导会跳过已有组件。
2. 赛前按 **Win + G**，打开显示电量的 **BatteryHub** 和负责低电提醒的 **BatteryHub Strip**，按需分别拖动并固定。要让鼠标点击落到游戏中，请在游戏栏顶部开启「启用单击浏览」，此设置影响所有固定的小组件。
3. 收起游戏栏。不想一直看数字，可以关闭电量浮窗，只保留低电指示条。开局前可点「试显指示条」检查效果。

进入游戏后，按 **Win + G** 打开游戏栏，再按一次收起。选择「常驻」时，检查固定的电量数字是否仍然可见。若只启用了指示条，可在赛前用「试显指示条」检查位置。我们在《英雄联盟》「全屏」训练模式中验证了这两种显示方式。若游戏或系统不允许游戏栏叠加，可改用无边框全屏或副屏。游戏期间暂停通知弹窗和自动更新检查。

![把低电提醒留在游戏边缘](docs/game.png)

### ⌨️ 按住看电量，松开继续操作

在「设置 → 快捷键」选好屏幕和位置。按住显示与托盘浮窗一致的电量卡片，松开即隐藏。可以一键停用全部全局快捷键，也可以在游戏中只保留控制电量浮窗的快捷键。

![按住看电量，松开继续操作](docs/keys.png)

### 🎨 自己搭一张会随电量变化的卡片

总览、托盘弹窗和悬停详情可以分别设计。拖放图标、名称、电量条、分电池读数和续航，按电量区间或设备状态切换整套设计。可以从图片提取轮廓，单独上传背景，叠加图片、GIF、SVG 和分割线。托盘、任务栏、卡片样式各自独立导入导出。

![自己搭一张会随电量变化的卡片](docs/studio.png)

### 🔎 电量为什么跳了？把三种读数放在一起看

在设备详情打开「电量分析」，对照设备原始上报、电压校准和最终显示。采样记录能查当时的电压、充电状态及采用该读数的原因。本机会学习不同电池的上报间隔、跳变和充放电规律。电压校准需要匹配曲线和有效数据，无法凭空提高档位读数的精度。

![电量为什么跳了？把三种读数放在一起看](docs/analysis.png)

## 🔋 日常查看与提醒

### 🔋 同一屏看清每块电池

按连接、休眠、未连接筛选，或搜索名称。支持分别上报的耳机可显示左耳、右耳和充电盒，无线麦克风可分开发射器。暂时取不到读数时，留意「上次电量」和更新时间。旧读数不参与托盘最低实时电量比较。

![同一屏看清每块电池](docs/dashboard.png)

### 💻 笔记本、平板和掌机的本机电池

Windows 提供系统电池数据时，本机电池会自动加入总览。有充电上限的电脑可能接通电源却没有充电，两种状态会分开显示。多块内置电池以 Windows 汇总值为准。

![笔记本、平板和掌机的本机电池](docs/host.png)

### 📊 看看一次充电实际用了多久

从时间曲线查看充电起止、耗电速度和记录空白。数据足够时，可在总览和托盘查看剩余时间，在历史中查看满电续航等估算。样本不足时不强行推算。电池健康度需要设备上报设计容量和满充容量。

![看看一次充电实际用了多久](docs/history.png)

### 🖱️ 一个托盘图标，或每台设备一个

单图标可跟随最低实时电量或指定设备。切换为多图标后可以为每台设备选择数字、圆环、电池或设备图标。悬停看列表，单击打开总览，右键访问常用操作。离线和没有读数与真正的低电量分开表示。

![一个托盘图标，或每台设备一个](docs/system-icons.png)

![托盘电量状态](docs/tray.png)

### 🖥️ 把常用设备放在不同屏幕

在「设置 → 托盘 → 任务栏与屏幕」开启「默认显示在任务栏」。鼠标、键盘、耳机等设备可以并排显示图标、百分比和电量条。

**所有设备类型都支持任务栏短标签。** 开启「用短标签区分同类设备」后，设备总览里有多台设备使用相同图标时，BatteryHub 会自动加标签。也可以在「设备设置 → 设置此设备 → 任务栏外观」里手动填写 1 至 3 个英文字母或数字，例如用 F2 和 DF2 区分两只鼠标。即使只有一台设备，手动标签也会显示。自定义图片和分层设计保留原样。

在「设备设置」里可以为每台设备单独选择托盘、任务栏或两处显示。把图标拖到副屏的任务栏上即可嵌入，拖到桌面上则会悬浮。位置和尺寸会按屏幕工作区和 DPI 缩放调整。

![把常用设备放在不同屏幕](docs/taskbar.png)

### 🔔 分级提醒，充电目标单独设

设定三档低电量阈值。每台设备可跟随全局、单独调整或静音。充满提醒与自定充电目标分开，达到目标只会提醒，不会控制充电。可在自定义通知卡片和 Windows 系统通知之间选择。

![分级提醒，充电目标单独设](docs/levels.png)

![低电与充满通知](docs/notifications.png)

### 🔊 听声音就知道哪台设备需要充电

普通模式和游戏模式可用不同的音量和提示音。同一台设备也能按提醒状态选择声音，支持内置音效和导入本地音频。可设循环次数与间隔，单次提醒含间隔最多 8 秒。

![听声音就知道哪台设备需要充电](docs/sound.png)

### 🌨️ 从初雪开始，换一套自己的配色

设置中有 **50 套主题**和动效选项，界面支持 **26 种语言**。本页截图采用默认「初雪」；USB 抓包页保留专用的高对比配色，方便辨认收发方向。

![从初雪开始，换一套自己的配色](docs/themes.png)

### 🧰 设备别名、顺序和独立偏好

点开设备卡片，修改别名、顺序、图标、显示位置、低电阈值或充电目标。只想暂时安静，可以静音该设备。隐藏设备还会暂停它的提醒。

![设备别名、顺序和独立偏好](docs/detail.png)

## 🧩 接入更多设备

### 🧠 让自己的 AI 客户端协助分析

选中 USB 接收器，点「自动识别」，把接入指令交给本机能运行命令的 AI 客户端。它可以按需采集、比较状态变化、生成候选配置并回放。没有硬件时可以练习组合部件。示例通过仅证明规则能运行，保存前还要和真实设备对照。

![让自己的 AI 客户端协助分析](docs/custom.png)

自定义设备较为复杂，需要抓取设备通讯数据，建议优先使用 AI 协助您完成。

### 📝 从现有规则开始修改

打开一条规则，按需调整名称、图标和查询间隔。设备本身能上报变化时，优先保留这种方式。缩短查询间隔可能增加耗电。

![从现有规则开始修改](docs/editor.png)

### 🛠️ 在高级编辑器里拆分部件和报告

在设备库里打开「编辑 → 高级设置」。调整厂商查询、报告匹配、字段、部件名称和通信策略。按实际情况组合耳机、麦克风、键鼠等最多八块电池。只上报格数或文字状态时，保留设备能提供的粒度。保存为个人规则后，先试读再启用。

![在高级编辑器里拆分部件和报告](docs/rule-editor.png)

### 🔌 查看 USB 请求和回复

安装可选的 USBPcap 后选择设备，实时查看 HID 报告。可手动停止或倒计时停止。在支持的通道中，发送完整报告和抓包是独立操作。报告 ID、长度和零字节都要核对。未知指令可能改变设备设置。

![查看 USB 请求和回复](docs/usb-capture.png)

### 🙋 没有匹配规则时，提交适配申请

从「自定义设备」选择「申请设备支持」。核对品牌、完整型号、连接方式和接口信息，移除私人信息后再提交。收到候选配置时导入试读，再到原 Issue 反馈结果，便于确认不同批次的兼容性。

![没有匹配规则时，提交适配申请](docs/device-request.png)

[自定义设备教程](docs/custom-devices.md) · [我的 AI 客户端](docs/ai.md) · [耳机与 AAP](docs/airpods-aap.md) · [无线麦克风实例](docs/lark-a2.md)

## 🚀 开始使用

在 Microsoft Store 安装，或从 [GitHub Releases](https://github.com/BigTiger12688/BatteryHub/releases/latest) 下载安装包或便携版。选择其中一种即可。

| 下载 | 怎么用 |
| --- | --- |
| 🛍️ [微软商店版](https://apps.microsoft.com/detail/9nznk4hhv1z3?hl=zh-CN) | 在商店中选择「获取」或「安装」，后续由 Microsoft Store 管理应用更新。 |
| 📦 [安装版 · EXE](https://bigtiger12688.github.io/BatteryHub/zh/download.html#installer) | 下载以 `-Setup.exe` 结尾的文件，双击运行安装向导，之后从开始菜单打开 BatteryHub。 |
| 🗂️ [便携版 · ZIP](https://bigtiger12688.github.io/BatteryHub/zh/download.html#portable) | 下载 `.zip` 文件并解压到单独的文件夹，保留同级的 `device-library` 文件夹，再运行 `BatteryHub.exe`。 |

[代码签名政策](scripts/docs/download.md#代码签名政策) · BatteryHub 正在申请 SignPath Foundation 的代码签名服务。GitHub 当前发布的 Windows 安装包和主程序尚未签名。

1. 在 Windows 中连接蓝牙设备，或插上 2.4 GHz 接收器。
2. 启动 BatteryHub，唤醒外设，按 `F5` 刷新。
3. 关闭主窗口后，程序会留在托盘。要完全退出，右键单击托盘图标并选择「退出」。

如果系统缺少 [WebView2 运行时](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)，请安装 Evergreen Runtime。

![语言、自启和按类别重置](docs/general.png)

### ⚙️ 按使用场景调整监控

设置常规轮询间隔，空闲时可以降低查询频率。部分协议有独立间隔。支持的蓝牙设备可设置闲置断开，这个选项不会关闭 2.4 GHz 接收器。历史记录和通知也可单独配置。

![按使用场景调整监控](docs/monitoring.png)

### 🔬 排查识别问题

在「设备识别」查看实验性探测记录。探测可能唤醒设备或短暂影响音频，遇到异常可关闭。忽略硬件编号会同时跳过相同 VID 和 PID 的其他设备。只想隐藏一个条目，请在设备详情里设置。

![排查识别问题](docs/identify.png)

### 🔄 软件和设备库分别更新

软件与设备库通过 GitHub 和 Cloudflare R2 分发。设备库更新经过校验后独立启用，已有个人规则保留。商店版由 Microsoft Store 更新应用本身。升级前无需删除本机历史。

开发者可以从 [GitHub Packages](https://github.com/BigTiger12688/BatteryHub/pkgs/container/batteryhub-device-library) 获取指定版本的签名设备库。[查看下载命令与兼容说明](docs/update.md)

![软件和设备库分别更新](docs/updates.png)

## 🔎 怎么确认我的设备能用？

**[搜索设备型号和电量教程 →](https://bigtiger12688.github.io/BatteryHub/zh/models.html)**，也可以[按品牌查看示例](docs/devices.md)。通用协议还能读取清单之外的设备。先连接、唤醒，再按 `F5`，总览中电量正确就可以直接使用。

| 连接方式 | 如何查看电量 |
| --- | --- |
| 🔵 蓝牙 | 在 Windows 中配对并连接。只要系统能读到标准电量，通常无需单独适配。 |
| 📡 2.4 GHz 接收器 | 插入接收器，切换到对应的无线模式。BatteryHub 会自动匹配设备库中的规则。 |
| 🔌 未识别的 USB 外设 | 打开[自定义设备](docs/custom-devices.md)，从可读的 HID 报告中查找电量，核对后保存。 |

同一款设备换用不同接收器、固件或连接方式，能读到的数据可能不同。[查看连接条件与限制 →](src/hid/README.md)

**[AirPods 和 Beats](docs/help.md#airpods-和-beats-电量)** 可通过蓝牙广播读取 10% 一档的电量。已安装兼容的 AAP 桥接驱动且收到有效通知时，可显示 1% 步长的读数。桥接驱动缺失或通道被占用时，仍可使用广播。

## 📚 文档与支持

| 分类 | 入口 |
| --- | --- |
| 📖 日常使用 | [使用帮助](docs/help.md) · [常见问题](docs/help.md#常见问题) · [故障排查](docs/faq.md) |
| 🌐 语言 | [繁體中文](docs/help.zh-TW.md) · [English](docs/help.en.md) · [本地语言包](src/lang/README.md) |
| 🧰 设备接入 | [自定义设备教程](docs/custom-devices.md) · [Feature 示例](docs/custom-device.example.json) · [Input 示例](docs/custom-device.input.json) · [客户端 Skill](skills/batteryhub/SKILL.md) |
| 🛠️ 开发与维护 | [构建、命令行与诊断](docs/development.md) · [本地数据与隐私](docs/development.md#本地数据与隐私) · [软件和设备库更新](docs/update.md) |
| 💬 反馈 | [查看设备申请](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request) · [提交问题](https://github.com/BigTiger12688/BatteryHub/issues) · [作者 BigTiger](https://ibigtiger.com/) |

| 想做什么 | 图文指南 |
| --- | --- |
| 自定义设备与分享 | [找同款配置，或自己添加](https://github.com/BigTiger12688/BatteryHub/wiki/Profiles-zh) |
| 游戏模式、灵动岛和快捷键 | [把低电提醒留在游戏边缘](https://github.com/BigTiger12688/BatteryHub/wiki/Play-zh) |
| 卡片、托盘与任务栏 | [自己搭一张会随电量变化的卡片](https://github.com/BigTiger12688/BatteryHub/wiki/Design-zh) |
| 电量、历史与节能 | [同一屏看清每块电池](https://github.com/BigTiger12688/BatteryHub/wiki/Power-zh) |
| 提醒、声音与设备偏好 | [分级提醒，充电目标单独设](https://github.com/BigTiger12688/BatteryHub/wiki/Alerts-zh) |
| 识别、更新与帮助 | [排查识别问题](https://github.com/BigTiger12688/BatteryHub/wiki/Support-zh) |

### 📖 离线帮助与诊断

打开「使用帮助」搜索常见问题、设备接入和固件说明。开发者还可以用命令行查看文本、JSON 或持续读数。运行 `BatteryHub.exe --help` 查看命令。对外分享诊断时，记得隐去个人路径、设备序列号和临时任务码。

![离线帮助与诊断](docs/help.png)

### 🗂️ 查找本地数据和诊断报告

在「设置 → 关于」中打开数据目录、查看诊断报告或申请设备支持。需要反馈问题时，可以先在本地核对报告，再决定分享哪些内容。

![查找本地数据和诊断报告](docs/about.png)

### 👋 关于作者

「关于作者」里介绍了开发 BatteryHub 的起因，也能找到项目主页、社区入口和作者联系方式。

![关于作者](docs/author.png)

## ⭐ 支持 BatteryHub

如果 BatteryHub 帮你少开了几个厂商软件，欢迎在 [GitHub](https://github.com/BigTiger12688/BatteryHub) 点亮 **Star**，让更多人发现它。

如果 BatteryHub 帮到了你，欢迎通过微信、支付宝或 Ko-fi [给 BatteryHub 捐赠](https://bigtiger12688.github.io/BatteryHub/sponsor/?lang=zh-CN)。你的支持让我有更多时间维护这个项目，修复电量误报、改进低电量提醒，并适配更多无线设备。捐赠完全自愿，所有功能均可免费使用。

![BatteryHub GitHub Star 增长曲线](https://raw.githubusercontent.com/BigTiger12688/BatteryHub/star-history/star-history.svg)

### 推荐给朋友或社区

<p align="center" class="share-links">
  <strong>觉得 BatteryHub 好用？帮我们推荐给更多使用无线外设的朋友吧！</strong><br>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/wechat.html" target="_blank" rel="noopener noreferrer" title="分享到 微信 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E5%BE%AE%E4%BF%A1-078C4D?style=flat&amp;logo=wechat&amp;logoColor=white" alt="分享到 微信"></a>
  <a href="https://connect.qq.com/widget/shareqq/index.html?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;title=BatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%9B%86%E4%B8%AD%E6%98%BE%E7%A4%BA%E6%97%A0%E7%BA%BF%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F&amp;summary=%E9%94%AE%E7%9B%98%E3%80%81%E9%BC%A0%E6%A0%87%E3%80%81%E8%80%B3%E6%9C%BA%EF%BC%8C%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%EF%BC%9FBatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%E5%B0%B1%E8%83%BD%E7%9C%8B%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%AE%9A%E4%B9%89%E6%B7%BB%E5%8A%A0%E8%AE%BE%E5%A4%87%E3%80%82&amp;pics=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.zh.png" target="_blank" rel="noopener noreferrer" title="分享到 QQ · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/QQ-0982C6?style=flat&amp;logo=qq&amp;logoColor=white" alt="分享到 QQ"></a>
  <a href="https://sns.qzone.qq.com/cgi-bin/qzshare/cgi_qzshare_onekey?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;title=BatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%9B%86%E4%B8%AD%E6%98%BE%E7%A4%BA%E6%97%A0%E7%BA%BF%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F&amp;summary=%E9%94%AE%E7%9B%98%E3%80%81%E9%BC%A0%E6%A0%87%E3%80%81%E8%80%B3%E6%9C%BA%EF%BC%8C%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%EF%BC%9FBatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%E5%B0%B1%E8%83%BD%E7%9C%8B%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%AE%9A%E4%B9%89%E6%B7%BB%E5%8A%A0%E8%AE%BE%E5%A4%87%E3%80%82&amp;pics=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.zh.png" target="_blank" rel="noopener noreferrer" title="分享到 QQ空间 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/QQ%E7%A9%BA%E9%97%B4-BC7900?style=flat&amp;logo=qzone&amp;logoColor=white" alt="分享到 QQ空间"></a>
  <a href="https://service.weibo.com/share/share.php?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;title=%E7%94%A8%20BatteryHub%20%E7%9C%8B%E6%97%A0%E7%BA%BF%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%AE%9A%E4%B9%89%E6%B7%BB%E5%8A%A0%E8%AE%BE%E5%A4%87%EF%BC%81&amp;pic=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.zh.png" target="_blank" rel="noopener noreferrer" title="分享到微博 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E5%BE%AE%E5%8D%9A-C52A25?style=flat&amp;logo=sinaweibo&amp;logoColor=white" alt="分享到 微博"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/zhihu.html" target="_blank" rel="noopener noreferrer" title="准备 知乎 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E7%9F%A5%E4%B9%8E-146FE5?style=flat&amp;logo=zhihu&amp;logoColor=white" alt="准备 知乎 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/rednote.html" target="_blank" rel="noopener noreferrer" title="准备 小红书 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E5%B0%8F%E7%BA%A2%E4%B9%A6-DC1645?style=flat&amp;logo=xiaohongshu&amp;logoColor=white" alt="准备 小红书 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/bilibili.html" target="_blank" rel="noopener noreferrer" title="准备 哔哩哔哩 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E5%93%94%E5%93%A9%E5%93%94%E5%93%A9-DA477B?style=flat&amp;logo=bilibili&amp;logoColor=white" alt="准备 哔哩哔哩 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/douyin.html" target="_blank" rel="noopener noreferrer" title="准备 抖音 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E6%8A%96%E9%9F%B3-212121?style=flat&amp;logo=tiktok&amp;logoColor=white" alt="准备 抖音 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/tieba.html" target="_blank" rel="noopener noreferrer" title="准备 百度贴吧 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E7%99%BE%E5%BA%A6%E8%B4%B4%E5%90%A7-214EDB?style=flat&amp;logo=baidu&amp;logoColor=white" alt="准备 百度贴吧 分享草稿"></a>
  <a href="https://www.douban.com/share/service?href=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;name=BatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%9B%86%E4%B8%AD%E6%98%BE%E7%A4%BA%E6%97%A0%E7%BA%BF%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F&amp;text=%E9%94%AE%E7%9B%98%E3%80%81%E9%BC%A0%E6%A0%87%E3%80%81%E8%80%B3%E6%9C%BA%EF%BC%8C%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%EF%BC%9FBatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%E5%B0%B1%E8%83%BD%E7%9C%8B%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%AE%9A%E4%B9%89%E6%B7%BB%E5%8A%A0%E8%AE%BE%E5%A4%87%E3%80%82&amp;image=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.zh.png" target="_blank" rel="noopener noreferrer" title="分享到 豆瓣 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E8%B1%86%E7%93%A3-187739?style=flat&amp;logo=douban&amp;logoColor=white" alt="分享到 豆瓣"></a>
  <a href="https://www.reddit.com/submit?type=LINK&amp;url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;link=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;title=BatteryHub%20%E6%8A%8A%E8%93%9D%E7%89%99%E8%80%B3%E6%9C%BA%E5%92%8C%202.4%20GHz%20%E9%BC%A0%E6%A0%87%E7%9A%84%E7%94%B5%E9%87%8F%E6%94%BE%E8%BF%9B%E5%90%8C%E4%B8%80%E4%B8%AA%20Windows%20%E6%89%98%E7%9B%98%E5%9B%BE%E6%A0%87%EF%BC%8C%E8%BF%98%E8%83%BD%E4%B8%BA%E6%9C%AA%E6%94%B6%E5%BD%95%E7%9A%84%E8%AE%BE%E5%A4%87%E8%87%AA%E5%AE%9A%E4%B9%89%E8%A7%84%E5%88%99" target="_blank" rel="noopener noreferrer" title="分享到Reddit · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Reddit-E44300?style=flat&amp;logo=reddit&amp;logoColor=white" alt="分享到 Reddit"></a>
  <br>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/kuaishou.html" target="_blank" rel="noopener noreferrer" title="准备 快手 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E5%BF%AB%E6%89%8B-DB460E?style=flat" alt="准备 快手 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/discord.html" target="_blank" rel="noopener noreferrer" title="准备 Discord 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Discord-545BE0?style=flat&amp;logo=discord&amp;logoColor=white" alt="准备 Discord 分享草稿"></a>
  <a href="https://twitter.com/intent/tweet?text=%E5%BC%80%E4%BC%9A%E5%89%8D%E7%9C%8B%E4%B8%80%E7%9C%BC%EF%BC%8C%E5%B0%B1%E7%9F%A5%E9%81%93%E8%80%B3%E6%9C%BA%E3%80%81%E9%BC%A0%E6%A0%87%E5%92%8C%E9%94%AE%E7%9B%98%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%E4%BA%86%E3%80%82BatteryHub%20%E6%8A%8A%E8%93%9D%E7%89%99%E5%92%8C%202.4%20GHz%20%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F%E6%94%BE%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%EF%BC%8C%E6%94%AF%E6%8C%81%20500%2B%20%E5%9E%8B%E5%8F%B7%E4%B8%8E%E7%89%88%E6%9C%AC%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%B7%B1%E6%B7%BB%E5%8A%A0%E7%94%B5%E9%87%8F%E8%A7%84%E5%88%99%E3%80%82%E5%85%8D%E8%B4%B9%E5%BC%80%E6%BA%90%E3%80%82&amp;url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="分享到X · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/X-171717?style=flat&amp;logo=x&amp;logoColor=white" alt="分享到 X"></a>
  <a href="https://bsky.app/intent/compose?text=%E5%BC%80%E4%BC%9A%E5%89%8D%E7%9C%8B%E4%B8%80%E7%9C%BC%EF%BC%8C%E5%B0%B1%E7%9F%A5%E9%81%93%E8%80%B3%E6%9C%BA%E3%80%81%E9%BC%A0%E6%A0%87%E5%92%8C%E9%94%AE%E7%9B%98%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%E4%BA%86%E3%80%82BatteryHub%20%E6%8A%8A%E8%93%9D%E7%89%99%E5%92%8C%202.4%20GHz%20%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F%E6%94%BE%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%EF%BC%8C%E6%94%AF%E6%8C%81%20500%2B%20%E5%9E%8B%E5%8F%B7%E4%B8%8E%E7%89%88%E6%9C%AC%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%B7%B1%E6%B7%BB%E5%8A%A0%E7%94%B5%E9%87%8F%E8%A7%84%E5%88%99%E3%80%82%E5%85%8D%E8%B4%B9%E5%BC%80%E6%BA%90%E3%80%82%20https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="分享到Bluesky · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Bluesky-0866CE?style=flat&amp;logo=bluesky&amp;logoColor=white" alt="分享到 Bluesky"></a>
  <a href="https://www.threads.com/intent/post?text=%E9%94%AE%E7%9B%98%E3%80%81%E9%BC%A0%E6%A0%87%E3%80%81%E8%80%B3%E6%9C%BA%EF%BC%8C%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%EF%BC%9FBatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%E5%B0%B1%E8%83%BD%E7%9C%8B%EF%BC%8C%E8%BF%98%E5%8F%AF%E4%BB%A5%E8%87%AA%E5%AE%9A%E4%B9%89%E6%B7%BB%E5%8A%A0%E8%AE%BE%E5%A4%87%E3%80%82%20https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="分享到 Threads · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Threads-252525?style=flat&amp;logo=threads&amp;logoColor=white" alt="分享到 Threads"></a>
  <a href="https://www.linkedin.com/sharing/share-offsite/?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="分享到LinkedIn · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/LinkedIn-0A66C2?style=flat" alt="分享到 LinkedIn"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/instagram.html" target="_blank" rel="noopener noreferrer" title="准备 Instagram 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Instagram-C12C67?style=flat&amp;logo=instagram&amp;logoColor=white" alt="准备 Instagram 分享草稿"></a>
  <a href="https://www.pinterest.com/pin/create/button/?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;media=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.zh.png&amp;description=%E9%94%AE%E7%9B%98%E3%80%81%E9%BC%A0%E6%A0%87%E3%80%81%E8%80%B3%E6%9C%BA%EF%BC%8C%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%EF%BC%9FBatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%E5%B0%B1%E8%83%BD%E7%9C%8B%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%AE%9A%E4%B9%89%E6%B7%BB%E5%8A%A0%E8%AE%BE%E5%A4%87%E3%80%82" target="_blank" rel="noopener noreferrer" title="分享到 Pinterest · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Pinterest-BD0023?style=flat&amp;logo=pinterest&amp;logoColor=white" alt="分享到 Pinterest"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/youtube.html" target="_blank" rel="noopener noreferrer" title="准备 YouTube 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/YouTube-CA0013?style=flat&amp;logo=youtube&amp;logoColor=white" alt="准备 YouTube 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/tiktok.html" target="_blank" rel="noopener noreferrer" title="准备 TikTok 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/TikTok-252525?style=flat&amp;logo=tiktok&amp;logoColor=white" alt="准备 TikTok 分享草稿"></a>
  <br>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/dingtalk.html" target="_blank" rel="noopener noreferrer" title="准备 钉钉 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E9%92%89%E9%92%89-126ADB?style=flat&amp;logo=dingtalk&amp;logoColor=white" alt="准备 钉钉 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/feishu.html" target="_blank" rel="noopener noreferrer" title="准备 飞书 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E9%A3%9E%E4%B9%A6-3567CC?style=flat" alt="准备 飞书 分享草稿"></a>
  <a href="https://teams.microsoft.com/share?href=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;msgText=BatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%9B%86%E4%B8%AD%E6%98%BE%E7%A4%BA%E6%97%A0%E7%BA%BF%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F" target="_blank" rel="noopener noreferrer" title="分享到 Teams · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Teams-5456A4?style=flat" alt="分享到 Teams"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/slack.html" target="_blank" rel="noopener noreferrer" title="准备 Slack 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Slack-571A58?style=flat" alt="准备 Slack 分享草稿"></a>
  <a href="https://t.me/share/url?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;text=%E5%BC%80%E4%BC%9A%E5%89%8D%E7%9C%8B%E4%B8%80%E7%9C%BC%EF%BC%8C%E5%B0%B1%E7%9F%A5%E9%81%93%E8%80%B3%E6%9C%BA%E3%80%81%E9%BC%A0%E6%A0%87%E5%92%8C%E9%94%AE%E7%9B%98%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%E4%BA%86%E3%80%82BatteryHub%20%E6%8A%8A%E8%93%9D%E7%89%99%E5%92%8C%202.4%20GHz%20%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F%E6%94%BE%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%EF%BC%8C%E6%94%AF%E6%8C%81%20500%2B%20%E5%9E%8B%E5%8F%B7%E4%B8%8E%E7%89%88%E6%9C%AC%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%B7%B1%E6%B7%BB%E5%8A%A0%E7%94%B5%E9%87%8F%E8%A7%84%E5%88%99%E3%80%82%E5%85%8D%E8%B4%B9%E5%BC%80%E6%BA%90%E3%80%82" target="_blank" rel="noopener noreferrer" title="分享到Telegram · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Telegram-007AA9?style=flat&amp;logo=telegram&amp;logoColor=white" alt="分享到 Telegram"></a>
  <a href="https://api.whatsapp.com/send?text=%E5%BC%80%E4%BC%9A%E5%89%8D%E7%9C%8B%E4%B8%80%E7%9C%BC%EF%BC%8C%E5%B0%B1%E7%9F%A5%E9%81%93%E8%80%B3%E6%9C%BA%E3%80%81%E9%BC%A0%E6%A0%87%E5%92%8C%E9%94%AE%E7%9B%98%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%E4%BA%86%E3%80%82BatteryHub%20%E6%8A%8A%E8%93%9D%E7%89%99%E5%92%8C%202.4%20GHz%20%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F%E6%94%BE%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%EF%BC%8C%E6%94%AF%E6%8C%81%20500%2B%20%E5%9E%8B%E5%8F%B7%E4%B8%8E%E7%89%88%E6%9C%AC%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%B7%B1%E6%B7%BB%E5%8A%A0%E7%94%B5%E9%87%8F%E8%A7%84%E5%88%99%E3%80%82%E5%85%8D%E8%B4%B9%E5%BC%80%E6%BA%90%E3%80%82%20https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="分享到WhatsApp · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/WhatsApp-087D57?style=flat&amp;logo=whatsapp&amp;logoColor=white" alt="分享到 WhatsApp"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/messenger.html" target="_blank" rel="noopener noreferrer" title="准备 Messenger 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Messenger-1F60DE?style=flat&amp;logo=messenger&amp;logoColor=white" alt="准备 Messenger 分享草稿"></a>
  <a href="https://www.snapchat.com/share?link=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="分享到 Snapchat · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Snapchat-252525?style=flat&amp;logo=snapchat&amp;logoColor=white" alt="分享到 Snapchat"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/signal.html" target="_blank" rel="noopener noreferrer" title="准备 Signal 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Signal-3455BA?style=flat&amp;logo=signal&amp;logoColor=white" alt="准备 Signal 分享草稿"></a>
  <a href="https://social-plugins.line.me/lineit/share?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;text=%E9%94%AE%E7%9B%98%E3%80%81%E9%BC%A0%E6%A0%87%E3%80%81%E8%80%B3%E6%9C%BA%EF%BC%8C%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%EF%BC%9FBatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%E5%B0%B1%E8%83%BD%E7%9C%8B%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%AE%9A%E4%B9%89%E6%B7%BB%E5%8A%A0%E8%AE%BE%E5%A4%87%E3%80%82" target="_blank" rel="noopener noreferrer" title="分享到 LINE · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/LINE-008A45?style=flat&amp;logo=line&amp;logoColor=white" alt="分享到 LINE"></a>
  <a href="https://vk.com/share.php?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;title=BatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%9B%86%E4%B8%AD%E6%98%BE%E7%A4%BA%E6%97%A0%E7%BA%BF%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F&amp;image=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.zh.png" target="_blank" rel="noopener noreferrer" title="分享到 VK · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/VK-1268CF?style=flat&amp;logo=vk&amp;logoColor=white" alt="分享到 VK"></a>
  <br>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/toutiao.html" target="_blank" rel="noopener noreferrer" title="准备 今日头条 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E4%BB%8A%E6%97%A5%E5%A4%B4%E6%9D%A1-D83132?style=flat" alt="准备 今日头条 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/baijiahao.html" target="_blank" rel="noopener noreferrer" title="准备 百家号 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E7%99%BE%E5%AE%B6%E5%8F%B7-2256D7?style=flat&amp;logo=baidu&amp;logoColor=white" alt="准备 百家号 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/juejin.html" target="_blank" rel="noopener noreferrer" title="准备 掘金 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E6%8E%98%E9%87%91-1967E4?style=flat&amp;logo=juejin&amp;logoColor=white" alt="准备 掘金 分享草稿"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/csdn.html" target="_blank" rel="noopener noreferrer" title="准备 CSDN 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/CSDN-C53927?style=flat" alt="准备 CSDN 分享草稿"></a>
  <a href="https://news.ycombinator.com/submitlink?u=https%3A%2F%2Fgithub.com%2FBigTiger12688%2FBatteryHub&amp;t=BatteryHub%20%E2%80%93%20A%20Windows%20tray%20battery%20monitor%20with%20custom%20USB%20HID%20profiles" target="_blank" rel="noopener noreferrer" title="分享到 Hacker News · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Hacker%20News-CE5400?style=flat&amp;logo=ycombinator&amp;logoColor=white" alt="分享到 Hacker News"></a>
  <a href="https://dev.to/new?prefill=---%0Atitle%3A%20BatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%9B%86%E4%B8%AD%E6%98%BE%E7%A4%BA%E8%93%9D%E7%89%99%E5%92%8C%202.4%20GHz%20%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F%0Apublished%3A%20false%0Atags%3A%20opensource%2C%20windows%2C%20rust%0A---%0A%0A%E9%94%AE%E7%9B%98%E3%80%81%E9%BC%A0%E6%A0%87%E3%80%81%E8%80%B3%E6%9C%BA%EF%BC%8C%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%EF%BC%9FBatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%E5%B0%B1%E8%83%BD%E7%9C%8B%EF%BC%8C%E8%BF%98%E5%8F%AF%E4%BB%A5%E8%87%AA%E5%AE%9A%E4%B9%89%E6%B7%BB%E5%8A%A0%E8%AE%BE%E5%A4%87%E3%80%82%0A%0A%E8%87%AA%E5%AE%9A%E4%B9%89%E9%85%8D%E7%BD%AE%E8%83%BD%E6%8A%8A%E5%90%8C%E4%B8%80%E4%BB%BD%E8%AE%BE%E5%A4%87%E6%8A%A5%E5%91%8A%E9%87%8C%E7%9A%84%E5%A4%9A%E5%9D%97%E7%94%B5%E6%B1%A0%E6%8B%86%E5%BC%80%E6%98%BE%E7%A4%BA%EF%BC%8C%E4%BE%8B%E5%A6%82%E5%B7%A6%E8%80%B3%E3%80%81%E5%8F%B3%E8%80%B3%E5%92%8C%E5%85%85%E7%94%B5%E7%9B%92%E3%80%82%E9%85%8D%E7%BD%AE%E5%8F%AF%E4%BB%A5%E5%AF%BC%E5%87%BA%E7%BB%99%E4%BD%BF%E7%94%A8%E7%9B%B8%E5%90%8C%E8%AE%BE%E5%A4%87%E7%9A%84%E4%BA%BA%E3%80%82%0A%0A%21%5BBatteryHub%5D%28https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.zh.png%29%0A%0A%5BGitHub%5D%28https%3A%2F%2Fgithub.com%2FBigTiger12688%2FBatteryHub%29" target="_blank" rel="noopener noreferrer" title="分享到 DEV · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/DEV-171717?style=flat&amp;logo=devdotto&amp;logoColor=white" alt="分享到 DEV"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/zh/share/medium.html" target="_blank" rel="noopener noreferrer" title="准备 Medium 分享草稿 · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Medium-171717?style=flat&amp;logo=medium&amp;logoColor=white" alt="准备 Medium 分享草稿"></a>
  <a href="https://www.tumblr.com/widgets/share/tool?canonicalUrl=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray&amp;title=BatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%9B%86%E4%B8%AD%E6%98%BE%E7%A4%BA%E6%97%A0%E7%BA%BF%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F&amp;caption=%E9%94%AE%E7%9B%98%E3%80%81%E9%BC%A0%E6%A0%87%E3%80%81%E8%80%B3%E6%9C%BA%EF%BC%8C%E5%93%AA%E4%B8%AA%E8%AF%A5%E5%85%85%E7%94%B5%EF%BC%9FBatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%87%8C%E5%B0%B1%E8%83%BD%E7%9C%8B%EF%BC%8C%E8%BF%98%E8%83%BD%E8%87%AA%E5%AE%9A%E4%B9%89%E6%B7%BB%E5%8A%A0%E8%AE%BE%E5%A4%87%E3%80%82" target="_blank" rel="noopener noreferrer" title="分享到 Tumblr · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Tumblr-34465D?style=flat&amp;logo=tumblr&amp;logoColor=white" alt="分享到 Tumblr"></a>
  <a href="https://share.naver.com/web/shareView?url=https%253A%252F%252Fbigtiger12688.github.io%252FBatteryHub%252Fzh%252F%253Fshare%253Dtray&amp;title=BatteryHub%20%E5%9C%A8%20Windows%20%E6%89%98%E7%9B%98%E9%9B%86%E4%B8%AD%E6%98%BE%E7%A4%BA%E6%97%A0%E7%BA%BF%E5%A4%96%E8%AE%BE%E7%94%B5%E9%87%8F" target="_blank" rel="noopener noreferrer" title="分享到 NAVER · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/NAVER-008539?style=flat&amp;logo=naver&amp;logoColor=white" alt="分享到 NAVER"></a>
  <a href="https://www.facebook.com/sharer/sharer.php?u=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fzh%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="分享到 Facebook · 按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Facebook-1764CB?style=flat&amp;logo=facebook&amp;logoColor=white" alt="分享到 Facebook"></a>
</p>

<!-- github-badges:start -->

### 项目动态、构建状态与技术栈

<p align="center">
  <a href="docs/devices.md" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E5%9E%8B%E5%8F%B7%E4%B8%8E%E7%89%88%E6%9C%AC-500%2B-087e65?style=flat&amp;logo=bluetooth&amp;logoColor=white" alt="型号与版本 · 500+"></a>
  <a href="docs/custom-devices.md" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E8%87%AA%E5%AE%9A%E4%B9%89%E8%AE%BE%E5%A4%87-JSON-087e65?style=flat&amp;logo=json&amp;logoColor=white" alt="自定义设备 · JSON"></a>
  <a href="docs/ai.md" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/AI%20%E5%AE%A2%E6%88%B7%E7%AB%AF-%E8%BE%85%E5%8A%A9%E6%8E%A5%E5%85%A5-087e65?style=flat&amp;logo=dependabot&amp;logoColor=white" alt="AI 客户端 · 辅助接入"></a>
  <a href="src/lang/README.md" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E7%95%8C%E9%9D%A2%E8%AF%AD%E8%A8%80-26-087e65?style=flat&amp;logo=googletranslate&amp;logoColor=white" alt="界面语言 · 26"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/%E7%A4%BE%E5%8C%BA-%E9%85%8D%E7%BD%AE%E5%88%86%E4%BA%AB-087e65?style=flat&amp;logo=github&amp;logoColor=white" alt="社区 · 配置分享"></a><br>
  <a href="https://github.com/BigTiger12688/BatteryHub/commits/main/" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/last-commit/BigTiger12688/BatteryHub?style=flat&amp;label=%E6%9C%80%E8%BF%91%E6%8F%90%E4%BA%A4&amp;logo=git&amp;logoColor=white&amp;color=7057c5" alt="最近提交"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/forks" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/forks/BigTiger12688/BatteryHub?style=flat&amp;label=Forks&amp;logo=github&amp;logoColor=white&amp;color=475569" alt="GitHub Forks"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/watchers" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/watchers/BigTiger12688/BatteryHub?style=flat&amp;label=Watchers&amp;logo=github&amp;logoColor=white&amp;color=475569" alt="GitHub Watchers"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/issues" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/issues/BigTiger12688/BatteryHub?style=flat&amp;label=Issues&amp;logo=github&amp;logoColor=white&amp;color=7057c5" alt="待处理议题"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/pulls" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/issues-pr/BigTiger12688/BatteryHub?style=flat&amp;label=PRs&amp;logo=github&amp;logoColor=white&amp;color=7057c5" alt="待审合并请求"></a><br>
  <a href="https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/actions/workflow/status/BigTiger12688/BatteryHub/build.yml?style=flat&amp;label=Windows%20%E6%9E%84%E5%BB%BA&amp;logo=githubactions&amp;logoColor=white&amp;branch=main" alt="Windows 构建"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/actions/workflows/device-requests.yml" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/actions/workflow/status/BigTiger12688/BatteryHub/device-requests.yml?style=flat&amp;label=%E8%AE%BE%E5%A4%87%E5%88%9D%E5%AE%A1&amp;logo=githubactions&amp;logoColor=white&amp;branch=main" alt="设备初审"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/actions/workflows/docs.yml" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/actions/workflow/status/BigTiger12688/BatteryHub/docs.yml?style=flat&amp;label=%E6%96%87%E6%A1%A3%E9%83%A8%E7%BD%B2&amp;logo=githubactions&amp;logoColor=white&amp;branch=main" alt="文档部署"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/graphs/commit-activity" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/commit-activity/m/BigTiger12688/BatteryHub?style=flat&amp;label=%E6%8F%90%E4%BA%A4&amp;logo=git&amp;logoColor=white&amp;color=2563eb" alt="提交频率"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/graphs/contributors" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/github/contributors/BigTiger12688/BatteryHub?style=flat&amp;label=%E8%B4%A1%E7%8C%AE%E8%80%85&amp;logo=github&amp;logoColor=white&amp;color=475569" alt="贡献者"></a><br>
  <a href="Cargo.toml" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Rust-292929?style=flat&amp;logo=rust&amp;logoColor=white" alt="Rust"></a>
  <a href="Cargo.toml" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Tauri-087e92?style=flat&amp;logo=tauri&amp;logoColor=white" alt="Tauri"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/React-166087?style=flat&amp;logo=react&amp;logoColor=white" alt="React"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/TypeScript-3178c6?style=flat&amp;logo=typescript&amp;logoColor=white" alt="TypeScript"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Vite-6545ba?style=flat&amp;logo=vite&amp;logoColor=white" alt="Vite"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/HeroUI-242424?style=flat&amp;logo=heroui&amp;logoColor=white" alt="HeroUI"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Tailwind%20CSS-087e92?style=flat&amp;logo=tailwindcss&amp;logoColor=white" alt="Tailwind CSS"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Lucide-b93838?style=flat&amp;logo=lucide&amp;logoColor=white" alt="Lucide"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="按住 Ctrl 点击或用鼠标中键在新标签页打开"><img src="https://img.shields.io/badge/Motion-292929?style=flat" alt="Motion"></a>
</p>

<!-- github-badges:end -->

<a id="contributors"></a>

## 🙌 社区贡献者

<p align="center">感谢每一位帮助改进 BatteryHub 的朋友。</p>

<!-- ALL-CONTRIBUTORS-BADGE:START -->
<p align="center">
  <a href="https://github.com/BigTiger12688" title="BigTiger12688 · 💻"><img src="https://avatars.githubusercontent.com/u/39852987?v=4" width="56" height="56" alt="@BigTiger12688" /></a>
  <a href="https://github.com/krisgfx9" title="krisgfx9 · 💻"><img src="https://avatars.githubusercontent.com/u/85200472?v=4" width="56" height="56" alt="@krisgfx9" /></a>
  <a href="https://github.com/wadezyj" title="wadezyj · 💻 🐛 ⚠️"><img src="https://avatars.githubusercontent.com/u/3404985?v=4" width="56" height="56" alt="@wadezyj" /></a>
  <a href="https://github.com/tjsky" title="tjsky · 🐛 🤔"><img src="https://avatars.githubusercontent.com/u/7272911?v=4" width="56" height="56" alt="@tjsky" /></a>
  <a href="https://github.com/starship2018" title="starship2018 · 🤔"><img src="https://avatars.githubusercontent.com/u/42833383?v=4" width="56" height="56" alt="@starship2018" /></a>
  <a href="https://github.com/execbbbr" title="execbbbr · 🤔"><img src="https://avatars.githubusercontent.com/u/93364843?v=4" width="56" height="56" alt="@execbbbr" /></a>
  <a href="https://github.com/OpenDeernet" title="OpenDeernet · 💻 ⚠️"><img src="https://avatars.githubusercontent.com/u/241758973?v=4" width="56" height="56" alt="@OpenDeernet" /></a>
  <a href="https://github.com/pledgerliu" title="pledgerliu · 🤔"><img src="https://avatars.githubusercontent.com/u/76522153?v=4" width="56" height="56" alt="@pledgerliu" /></a>
  <br />
  <a href="https://github.com/mengshui111" title="mengshui111 · 🤔"><img src="https://avatars.githubusercontent.com/u/216831302?v=4" width="56" height="56" alt="@mengshui111" /></a>
  <a href="https://github.com/WEbokk" title="WEbokk · 🤔"><img src="https://avatars.githubusercontent.com/u/99729605?v=4" width="56" height="56" alt="@WEbokk" /></a>
  <a href="https://github.com/evgen662rzn-dotcom" title="evgen662rzn-dotcom · 🤔"><img src="https://avatars.githubusercontent.com/u/269773010?v=4" width="56" height="56" alt="@evgen662rzn-dotcom" /></a>
  <a href="https://github.com/hmh247147133" title="hmh247147133 · 🤔"><img src="https://avatars.githubusercontent.com/u/65748643?v=4" width="56" height="56" alt="@hmh247147133" /></a>
  <a href="https://github.com/youyouren1988" title="youyouren1988 · 🤔 ⚠️"><img src="https://avatars.githubusercontent.com/u/128798441?v=4" width="56" height="56" alt="@youyouren1988" /></a>
  <a href="https://github.com/rampageX" title="rampageX · 🤔 ⚠️"><img src="https://avatars.githubusercontent.com/u/994081?v=4" width="56" height="56" alt="@rampageX" /></a>
  <a href="https://github.com/ogalntatsumi-wq" title="ogalntatsumi-wq · 🤔"><img src="https://avatars.githubusercontent.com/u/374833342?v=4" width="56" height="56" alt="@ogalntatsumi-wq" /></a>
  <a href="https://github.com/QiyuanZu1234" title="QiyuanZu1234 · 🤔"><img src="https://avatars.githubusercontent.com/u/54874163?v=4" width="56" height="56" alt="@QiyuanZu1234" /></a>
  <br />
  <a href="https://github.com/MaksimXue" title="MaksimXue · 💡"><img src="https://avatars.githubusercontent.com/u/108639874?v=4" width="56" height="56" alt="@MaksimXue" /></a>
  <a href="https://github.com/Umbrakon" title="Umbrakon · 🤔"><img src="https://avatars.githubusercontent.com/u/31027336?v=4" width="56" height="56" alt="@Umbrakon" /></a>
  <a href="https://github.com/Annnnh1010" title="Annnnh1010 · 🤔 ⚠️"><img src="https://avatars.githubusercontent.com/u/76246787?v=4" width="56" height="56" alt="@Annnnh1010" /></a>
  <a href="https://github.com/VoronUA1" title="VoronUA1 · 🌍 ⚠️"><img src="https://avatars.githubusercontent.com/u/66647299?v=4" width="56" height="56" alt="@VoronUA1" /></a>
  <a href="https://github.com/Taki-Kobayashi" title="Taki-Kobayashi · 🤔"><img src="https://avatars.githubusercontent.com/u/51486522?v=4" width="56" height="56" alt="@Taki-Kobayashi" /></a>
</p>
<!-- ALL-CONTRIBUTORS-BADGE:END -->

<p align="center"><a href="CONTRIBUTORS.md">查看全部贡献者及贡献记录 →</a></p>

## 📄 许可

BatteryHub 由 [BigTiger](https://github.com/BigTiger12688) 维护。

本版于 2026-12-20 修改了设备驱动、后台、界面、数据存储和测试，按 [GPL-3.0-or-later](LICENSE) 分发，不提供担保。

[第三方声明](NOTICE.md)
