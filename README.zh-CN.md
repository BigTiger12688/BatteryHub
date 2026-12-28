<p align="center"><img src="docs/batteryhub-cover.png" width="100%" alt="BatteryHub · Windows 无线外设电量监测工具"></p>
<h1 align="center">BatteryHub</h1>

<p align="center">
  本项目是独立维护的 <a href="https://github.com/krisgfx9/Wireless-Device-Battery-Monitor">BatteryHub</a> Rust 移植版。原版由 <a href="https://github.com/krisgfx9">krisgfx9</a> 创建，<a href="https://github.com/krisgfx9/Wireless-Device-Battery-Monitor#credits">社区贡献者</a>共同参与开发。
</p>

<p align="center">
  鼠标移到 Windows 托盘，就能看到哪些蓝牙和 2.4 GHz 外设该充电了。<br>
  从设备库的 <strong>1,500 多条可编辑规则</strong>中找到你的设备，查看电量为何变化、预计还能用多久。<br>
  <strong>型号没收录？导入社区配置，或自己添加设备，把配置分享给同款用户。</strong>
</p>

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

<p align="center"><strong>简体中文</strong> · <a href="README.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/">🌐 在线文档</a> · <a href="https://bigtiger12688.github.io/BatteryHub/zh/badges.html" target="_blank" rel="noopener noreferrer" title="进入导航页，点击任意徽章会在新标签页打开">徽章导航 ↗</a></p>

<p align="center">
  <a href="docs/devices.md"><strong>500+ 个型号与版本</strong></a> · <a href="src/lang/README.md">26 种界面语言</a> · 免费开源
</p>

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

<p align="center">
  <a href="docs/social.zh.png"><img src="docs/social.zh.png" width="100%" alt="BatteryHub 托盘浮窗 · 查看无线设备和各部件的电量"></a>
</p>

<p align="center">
  <a href="docs/social-main.zh.png"><img src="docs/social-main.zh.png" width="100%" alt="BatteryHub 主界面 · 设备库未收录的型号也能尝试自定义添加"></a>
</p>

## 🌟 主要功能

| 功能 | 可以做什么 |
| --- | --- |
| 🗂️ **可编辑的设备库** | 按名称或 VID:PID 查找 1,500 多条规则，修改设备匹配条件、电量读取方式，单独导出配置，也能恢复原始规则。 |
| 🍃 **耗电优化** | 空闲时减少主动查询，继续接收设备上报。恢复操作、检测到充电或低电量时，相关设备恢复常规读取频率。 |
| 🧩 **[自定义设备](docs/custom-devices.md)与[配置分享](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell)** | 导入同款配置，在自己的设备上试读。找不到合适的规则，也可以请本机 AI 客户端协助适配，再把验证过的文件分享给其他人。 |
| 🔋 **系统托盘和任务栏** | 每台设备可单独选择显示位置、设计两处图标，直接拖动图标到另一块屏幕的任务栏或桌面。 |
| 🎨 **卡片设计与 50 套配色** | 分别设计总览和托盘弹窗的卡片，也能为每台设备单独排版。USB 抓包固定使用黑绿配色。 |
| 🎮 **游戏模式** | 游戏中继续监测，所有通知弹窗暂停。低电用指示条提醒，也可开启按键查看电量或轻声提示。 |
| ⌨️ **按住看电量** | 在「设置 → 快捷键」指定屏幕和位置。按住显示设备列表，松开即隐藏，鼠标仍可操作下方窗口。 |
| 💊 **灵动岛** | 在屏幕边缘查看电量。可常驻、贴边收起、仅提醒时出现，或只在指定设备低电、充电时常驻。 |
| 🔊 **提示声音** | 普通和游戏模式分别设置，每台设备都可以选内置音、导入自己的文件或静音。 |
| 🎧 **多块电池分别显示** | 左右耳与充电盒、共用接收器的键鼠、多支无线麦克风都能分别查看。自定义配置最多可组合 8 个部件，逐个命名和排序。 |
| 🔍 **[自动学习与智能校准](#-自动学习智能校准与电量分析)** | 对照原始电量、校准值和最终显示值，从采样记录里追溯每次变化的原因。 |
| 📈 **[电量历史与续航预估](#-提醒与续航)** | 对比最长 30 天的耗电曲线。积累足够的有效样本后，在设备总览和托盘浮窗查看预计剩余时间。 |
| 🔔 **按设备提醒** | 自定义三档低电阈值和充电目标，也可以开启预计续航不足 8 小时提醒。 |
| 🔌 **实时 USB 抓包** | 分辨电脑发出的查询和设备返回的报告。可在兼容通道手动发送完整 HID 报告，未开启抓包时也能发送。 |
| 🌐 **[26 种界面语言](src/lang/README.md)与深浅色主题** | 在设置里切换语言，[查看英文界面](docs/screenshots-en/dashboard.png)。无需注册，监测、历史和帮助均可离线使用。 |

## 🗂️ 设备库里可以改什么？

**过去写在程序里的厂商专用读取逻辑，已迁移到独立的 JSON 配置文件。** 设备库可以单独更新。打开内置规则和个人规则，用同一套可视化编辑器就能修改。

1. **找到设备。** 在「设备库」搜索型号或 VID:PID，个人规则排在最前面。多个型号共用硬件 ID 时，还要核对接口和硬件版本。
2. **调整规则。** 除了名称、图标和部件，还能根据协议修改查询数据、电量字段、充电标志、校准参数和轮询间隔。例如，固件更新后充电标志换了位置，就能改动对应字段，再插拔充电线核对状态。
3. **保留或分享。** 复制、导出或分享都会带上当前设置，一条规则只需一个文件。改错了可以重置，删除过的内置规则也能恢复。

点击截图可查看原图。图中的电量、续航和通信统计均为示例。

<p align="center">
  <a href="docs/library.png"><img src="docs/library.png" width="49%" alt="设备库中个人规则排在前面，可按型号或 VID:PID 搜索"></a>
  <a href="docs/rule-editor-dark.png"><img src="docs/rule-editor-dark.png" width="49%" alt="可视化编辑查询报文、部件名称、电量位置和状态标志"></a>
</p>

### 🍃 软件多久会主动查询一次设备？

打开**设备详情 → 通信与节能**，查看近 24 小时的主动查询、设备上报、缓存复用和读取失败次数。「可能唤醒」表示查询后不久设备恢复了读数，移动鼠标也会产生相同现象。

「空闲时降低轮询频率」默认开启。电脑连续 5 分钟没有键鼠操作后，符合条件的设备会减少主动查询。即使耳机正在充电，闲置的鼠标也能单独降低查询频率。支持的规则可以选择自适应、固定间隔或保持常规间隔。历史样本足够后，还可以对比相似使用强度下的放电速度。

<p align="center">
  <a href="docs/power-policy.png"><img src="docs/power-policy.png" width="49%" alt="在设备规则里设置空闲时的查询方式和最短间隔"></a>
  <a href="docs/energy-dark.png"><img src="docs/energy-dark.png" width="49%" alt="设备详情中近 24 小时的查询、上报、缓存和可能唤醒次数"></a>
</p>

### 🔌 USB 抓包 · 对照查询与回复

打开「USB 抓包」，按提示安装 USBPcap 后选择设备，实时查看两个方向的厂商 HID 通信。可以手动停止或设置倒计时，列表保留最近 1,000 条匹配报告。发送功能独立可用，按通道要求填入完整数据，包括适用的报告 ID 和末尾的零。程序不会补零、截断或拆包。未知指令可能更改设备设置，请先确认用途。

<p align="center">
  <a href="docs/usb-capture.png"><img src="docs/usb-capture.png" width="100%" alt="USB 抓包窗口，实时收发记录、64 字节 HID 报文与底部发送区"></a>
</p>

图中回放了两组 64 字节 HID 报文。实线标出电脑发出的查询，虚线标出设备回复。点击查询右侧的箭头可将报文填入发送区，核对后再点「发送」。

## 🧩 自定义设备与配置分享

**一人适配，同款用户都能试用。** BatteryHub 把读取设备电量的方法保存在一份 JSON 配置文件里。导入后就能试读，无需重新编译或重装软件。

### 找同款配置

1. 在[配置分享中心](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell)搜索型号，核对接收器版本和连接方式，下载帖子里的 `.json` 附件。
2. 进入 **设备库 → 导入配置 → 选择文件**，点击 **验证并导入**。核对查询内容，再点 **保存并测试**。
3. 对照设备或厂商软件的读数，确认电量变化和充电状态都正确后再启用监测。

例如，这份 [Hollyland LARK A2 单麦配置](https://github.com/BigTiger12688/BatteryHub/discussions/1) 展示了如何只跟踪一支麦克风。即使型号相同，不同固件或接收器也可能需要不同的配置。

### 没有现成配置？自己添加

如果 USB 设备或接收器能上报电量，打开 **自定义设备**，选中设备，点击 **自动识别 → 复制提示词**。保持 BatteryHub 运行，把提示词交给能在这台电脑上执行命令的 AI 客户端。它可以抓取厂商通信、分析电量字段、生成候选配置，再用实机读数验证。

> [!TIP]
> 自定义设备较为复杂，需要抓取设备通讯数据，建议优先使用AI协助您完成

[让 AI 抓取设备报告](docs/custom-devices.md#让-ai-抓取设备报告) · [手动配置电量与状态](docs/custom-devices.md#为实际设备组合部件) · [厂商软件也不显示电量怎么办？](docs/help.md#厂商软件不显示电量)

也可以点 **申请设备支持**，核对型号和接口信息后再打开 GitHub 草稿。收到配置文件后，回到同一窗口点 **试用候选配置**，用自己的设备验证。

<p align="center">
  <a href="docs/custom-devices.png"><img src="docs/custom-devices.png" width="49%" alt="自定义设备中的自动识别、配置导入与申请设备支持入口"></a>
  <a href="docs/device-request-dark.png"><img src="docs/device-request-dark.png" width="49%" alt="申请设备支持时核对自动填写的型号、VID:PID 和 HID 接口"></a>
</p>

### 把实测成果分享给同款用户

在 **设备库 → 个人规则** 中核对名称，移除个人信息和设备私有标识。点击 **分享**，BatteryHub 会复制单份配置并打开 GitHub 草稿。在附件栏按 **Ctrl+V**，或拖入导出的 JSON 文件，补充你验证过的部件和固件，再发布。

[分享我的配置 →](https://github.com/BigTiger12688/BatteryHub/discussions/new?category=show-and-tell) · [查看导入与分享步骤](docs/custom-devices.md#配置分享中心)

### 自由组合 · 键盘与鼠标、四支麦克风

用 **自定义设备 → 自由组合** 为同一个接收器添加 **1 到 8 个部件**，分别设置名称、顺序、电量和状态。即使电量和充电状态分开上报，也能合在一起查看。托盘显示在线部件中最低的有效电量。

<p align="center">
  <a href="docs/custom.png"><img src="docs/custom.png" width="49%" alt="浅色模式，设备类型为其他，分别显示键盘与鼠标两个自定义部件的电量" title="自由组合 · 键盘与鼠标"></a>
  <a href="docs/custom-dark.png"><img src="docs/custom-dark.png" width="49%" alt="深色模式，分别查看四支无线麦克风 TX1 到 TX4 的电量" title="自由组合 · 四支无线麦克风"></a>
</p>

查看[键鼠分开上报状态的示例](docs/custom-device.multi-report.json)或 [LARK A2 电脑版接收器配置](docs/custom-device.lark-a2.json)。导入和离线回放不会向设备发送命令。实机试读前，请先核对配置中的查询命令。

## 🔍 自动学习、智能校准与电量分析

**鼠标没充电，电量怎么从 65% 涨到了 70%？** 看下图 06:00:35 的采样。鼠标一直上报 65%，电压却从 3.960 V 短暂回升到 3.980 V。按这款设备的曲线换算，电量会升到 70%。BatteryHub 保留了 **65%**，5 秒后电压就回到了原值。

| 功能 | 你能看到什么 |
| --- | --- |
| 🧠 **自动学习** | BatteryHub 在本机学习每块电池的上报间隔、常见变化幅度和充放电速度。左右耳分别上报电量时，也能单独查看各自的规律。 |
| 🎯 **智能校准** | 有匹配的电压曲线和有效读数时，结合电压估算电量。电压回升时等待后续读数确认，设备直接上报低电量时优先显示。 |
| 🔍 **电量分析** | 并排查看原始电量、校准值和最终显示值。点开一条采样，就能看到当时的电压、充电状态和采用该读数的原因。 |
| ⏳ **[预估可用时间](#-提醒与续航)** | 总览和托盘浮窗显示预计剩余时间。「电量历史」还可查看预计满电续航或下次充电时间。 |

<p align="center">
  <a href="docs/analysis.png"><img src="docs/analysis.png" width="49%" alt="浅色电量分析，原始电量 65%，电压校准 70%，最终显示 65%，下方是自动学习结果"></a>
  <a href="docs/analysis-log-dark.png"><img src="docs/analysis-log-dark.png" width="49%" alt="深色采样记录，06:00:35 电压短暂升至 3980 mV，5 秒后回落至 3960 mV"></a>
</p>

上图展示了[回放测试](src/battery/smoothing_tests.rs)中的电压回升场景。充电时，BatteryHub 也不会按时间自动增加百分比，显示 100% 后仍会单独核对充电状态。

**查看自己的读数**　右键点击设备卡片，选择 **电量分析 → 采样记录**。可以只看发生变化的记录，也可以导出 CSV。

[为什么电量和官方应用不一致？](docs/faq.md#为什么电量和官方应用不一致) · [没充电时，电量为什么会回升？](docs/faq.md#为什么在没充电的情况电量会增加)

## 🖥️ 哪台设备最需要充电？

<p align="center">
  <a href="docs/dashboard.png"><img src="docs/dashboard.png" width="49%" alt="浅色设备总览，六台外设的电量和连接状态"></a>
  <a href="docs/dark.png"><img src="docs/dark.png" width="49%" alt="深色设备总览，麦克风 TX1 剩余 96%，TX2 离线"></a>
</p>

再看下方的托盘列表。两支麦克风同时在线，TX1 剩 **18%**，TX2 剩 **96%**。托盘图标按较低的电量显示，悬停就知道该先给哪一支充电。

<p align="center">
  <a href="docs/hover.png"><img src="docs/hover.png" width="40%" alt="浅色托盘悬停列表，显示两支麦克风及耳机各部件的电量"></a>
  <a href="docs/hover-dark.png"><img src="docs/hover-dark.png" width="40%" alt="深色托盘悬停列表，休眠和未连接设备排在后面"></a>
</p>

### 托盘图标怎么看？

下图是默认的经典图标。从左到右依次为正常、偏低、不足、紧急和暂无读数。每组左侧是放大图，右侧是 16 像素图标。

![托盘电量图标在浅色和深色任务栏的五种状态](docs/tray.png)

在 **设置 → 托盘** 选择 **托盘图标** 设置图标数量与样式，选择 **任务栏与屏幕** 调整图标和放置位置，选择 **显示规则** 设置悬停、固定和图标可见性。

打开 **设备设置**，点击目标设备旁边的 **设置此设备**，选择 **仅系统托盘、仅任务栏、两处显示** 或 **跟随全局**，立即生效。比如将鼠标和键盘都设成“仅任务栏”，把键盘拖到副屏任务栏，再把麦克风设为“仅系统托盘”。

- 在 **托盘外观** 和 **任务栏外观** 中分别打开 **设计托盘图标** 和 **设计任务栏图标**。把设备图案、读数、进度条、文字或图片拖进画布，拖动边角缩放，单独修改颜色和字体。可导入 PNG、JPEG 或 WebP，设置中只保留缩放后的像素。重置一侧会保留另一侧的设计和任务栏位置。从设备详情打开设计器时，点 **应用到详情** 后还要保存设备设置。
- 切换到 **位置与大小**，**任务栏位置** 下方的屏幕布局按显示器的实际排列绘制。单击切换到该屏的任务栏，拖到色带调整停靠位置，拖入屏幕内部改为桌面悬浮。方向键微调，按住 Shift 加大步长，Esc 取消拖动。可提前给休眠中的设备选位置。
- **任务栏** 上每个图标都能单独拖动。放到任务栏空位即可嵌入，拖到桌面会悬浮。单击查看设备，右键打开该设备的图标设置，也可从设置里选显示器或重置到主屏。程序会避让检测到的按钮，不会移动 Windows 的应用按钮。目标屏幕没有任务栏、空间不足或系统不允许嵌入时，会暂时悬浮。副屏断开后临时使用主屏。
- **单个图标** 合并所有参与托盘的设备，默认显示最低电量。可在 **电量来源** 中选择优先设备，读数不可用时临时显示其他设备的最低电量。单击打开总览，悬停显示列表。使用 **设计合并图标** 编辑独立的画布。
- **每台设备一个图标** 单独显示读数和悬停详情。只想改键盘时，点设置页里的键盘图标或点 **选择设备设计** 按名称选择。在 **设计对象** 中可随时切换。**设计通用样式** 只影响跟随通用样式的设备。切换到单个图标会保留这些设计。
- **自动显示托盘图标** 默认开启，会尝试将本程序的图标移出 Windows 隐藏菜单。若 Windows 仍将其收起，可手动拖到通知区域。所有设备都移出托盘时，保留一个应用菜单入口。
- **未连接或休眠** 的设备默认仍显示图标。可在托盘设置中分别关闭这两种状态的显示，或在单台设备的 **休眠与离线** 中覆盖全局规则。重新连接或唤醒后恢复原来的显示方式。

### 单独设计一台设备的卡片

1. 右键点总览里的设备，选择 **设计这张卡片**。也可以在 **设置 → 卡片设计** 选择“设备总览”“托盘弹窗”或“悬停详情”，点“指定设备”选择目标。“所有设备”编辑通用样式，选中的设备只用来试排。
2. 给鼠标拖入分段电量环，给耳机拖入分电池读数或历史电量图。点击添加会优先找空位，拖动角点可以缩放。选中 **分电池** 图层后点 **按部件拆分**，能分别摆放左耳、右耳、充电盒或不同麦克风的电量。
3. 点画布空白处，选 **形状 → 图片轮廓**，打开 PNG、WebP、JPEG 或 SVG 文件。卡片按图片塑形，默认保留原有配色。开启 **将图片用作背景** 可以显示原图，也可以点 **上传背景图片**，给轮廓配上另一张图。
4. 在“悬停详情”里可以拖动或删除标题、按钮、连接方式、电池信息、低电提醒和更新时间。点 **只保留卡片** 移除标题和所有按钮。拖动画布右下角调整整个弹窗大小，也可以输入宽度和高度。开启悬停并取消固定浮窗后，将指针移到这台设备的独立图标上查看。
5. 切换设备、标签或页面时会保留本次会话的草稿和撤销记录。点 **应用设计** 或按 Ctrl + S 一次保存全部改动。要让一张卡片重新使用通用样式，选择对应设备和界面，点“恢复跟随”再应用。

### 复用设计、提示声音与游戏模式

**从…复制** 可以沿用内置默认设计、通用设计、其他设备或某个电量区间的画布。新增电量区间和设备状态时会自动复制默认设计。只想给键盘加一版低电样式，可以添加 0–15% 区间，再点电量数字改颜色。若要连同所有区间一起复用，请在目标默认设计中开启 **同时复制全部条件**。总览、托盘弹窗和悬停详情之间可以复用卡片。托盘与任务栏之间也能复制图标。读数、屏幕位置和提醒设置由目标设备保留。

**导出样式** 可以分享托盘、任务栏和卡片设计。卡片样式会附带所选原图，包括暂时被遮盖的背景图。分享前请检查这些图片及其可能包含的元数据。

**设置 → 主题** 提供 25 套浅色与 25 套深色配色，分别记忆选择。包含 [Ferloom 配色页](https://ferloom.lol/batteryhub/) 的 28 套配色、12 套新增配色和 10 套带独立图案的像素风主题。在 **界面动效** 可以跟随系统、减弱或关闭动画。USB 抓包页始终使用黑绿配色。

**设置 → 提示声音** 为普通和游戏模式分别设置音量和默认声音。每台设备还能单独静音、选 6 种内置音之一，或 **导入并使用** 自己的文件。软件在 `%LOCALAPPDATA%\BatteryHub-Rust\sounds` 保留完整副本，原文件移动后仍可播放。

**游戏模式** 位于左侧栏「设备总览」下方，默认关闭。「全屏自动」也会识别全屏视频。游戏中暂停所有通知弹窗、悬停详情和自动更新检查，低电时用屏幕边缘的指示条提醒。游戏提示音和电量浮窗可单独开启。支持按键查看、选择显示器、调整查询频率和查看本局电量变化。退出后恢复桌面布局，最多补发一条仍有效且最紧急的提醒。

## 🚀 开始使用

在 Microsoft Store 安装，或从 [GitHub Releases](https://github.com/BigTiger12688/BatteryHub/releases/latest) 下载安装包或便携版。选择其中一种即可。

| 下载 | 怎么用 |
| --- | --- |
| 🛍️ [微软商店版](https://apps.microsoft.com/detail/9nznk4hhv1z3?hl=zh-CN) | 在商店中选择「获取」或「安装」，后续由 Microsoft Store 管理应用更新。 |
| 📦 [安装版 · EXE](https://bigtiger12688.github.io/BatteryHub/zh/download.html#installer) | 下载以 `-Setup.exe` 结尾的文件，双击运行安装向导，之后从开始菜单打开 BatteryHub。 |
| 🗂️ [便携版 · ZIP](https://bigtiger12688.github.io/BatteryHub/zh/download.html#portable) | 下载 `.zip` 文件并解压到单独的文件夹，保留同级的 `device-library` 文件夹，再运行 `BatteryHub.exe`。 |

1. 在 Windows 中连接蓝牙设备，或插上 2.4 GHz 接收器。
2. 启动 BatteryHub，唤醒外设，按 `F5` 刷新。
3. 关闭主窗口后，程序会留在托盘。要完全退出，右键单击托盘图标并选择「退出」。

如果系统缺少 [WebView2 运行时](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)，请安装 Evergreen Runtime。

### ⚙️ 监控与更新

在 **设置 → 监控与提醒** 调整轮询间隔、通知和历史记录。在 **更新** 中可以分别检查软件和设备库更新。

<p align="center">
  <a href="docs/monitoring.png"><img src="docs/monitoring.png" width="49%" alt="监控与提醒中的轮询频率、通知和本地历史选项"></a>
  <a href="docs/updates-dark.png"><img src="docs/updates-dark.png" width="49%" alt="软件更新和设备库更新的独立检查选项"></a>
</p>

## 🔎 怎么确认我的设备能用？

型号索引列出了 **[82 个品牌、547 个型号与版本 →](docs/devices.md)**。通用协议还能读取清单之外的设备。先连接、唤醒，再按 `F5`，总览中电量正确就可以直接使用。

| 连接方式 | 如何查看电量 |
| --- | --- |
| 🔵 蓝牙 | 在 Windows 中配对并连接。只要系统能读到标准电量，通常无需单独适配。 |
| 📡 2.4 GHz 接收器 | 插入接收器，切换到对应的无线模式。BatteryHub 会自动匹配设备库中的规则。 |
| 🔌 未识别的 USB 外设 | 打开[自定义设备](docs/custom-devices.md)，从可读的 HID 报告中查找电量，核对后保存。 |

同一款设备换用不同接收器、固件或连接方式，能读到的数据可能不同。[查看连接条件与限制 →](src/hid/README.md)

**[AirPods 和 Beats](docs/help.md#airpods-和-beats-电量)** 可通过蓝牙广播读取 10% 一档的电量。已安装兼容的 AAP 桥接驱动且收到有效通知时，可显示 1% 步长的读数。桥接驱动缺失或通道被占用时，仍可使用广播。

## 📊 提醒与续航

**鼠标剩 30% 就提醒，键盘剩 10% 再提醒。** 点击设备卡片设置单独的低电阈值，或在「设置 → 低电提醒」修改全局三档，查看托盘图标并试发通知。

<p align="center">
  <a href="docs/levels.png"><img src="docs/levels.png" width="49%" alt="浅色低电提醒，三档阈值和托盘图标"></a>
  <a href="docs/levels-dark.png"><img src="docs/levels-dark.png" width="49%" alt="深色低电提醒，三档阈值和通知样式"></a>
</p>

**还剩 40%，够用一整天吗？** BatteryHub 会对照近期耗电速度和这块电池过去的充放电周期。如果设备只上报过几次跳变，就会显示「样本不足」。

在 **设置 → 监控与提醒 → 本地历史** 中开启「记录电量变化」，在 **电量历史** 查看「预计剩余」和「预计满电续航」。如果设备多次在相近电量断开后接电，还能看到从满电到断开的实测时长。习惯提前充电也可以从部分放电记录学习「预计下次充电」，在 **电量分析** 查看以往的预测误差。[了解续航估算条件](docs/faq.md#历史记录怎么有空白为什么不显示预计续航)

即使键盘几个月才充一次电，BatteryHub 也会跨月学习。通过多次回测后，可以先看到未来几天的预计耗电范围。

切换 24 小时、7 天或 30 天，查看充电前后的变化，或添加另一台设备对比耗电曲线。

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
| 💬 反馈 | [查看设备申请](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request) · [提交问题](https://github.com/BigTiger12688/BatteryHub/issues) · [作者 BigTiger](https://ibigtiger.com/) |

<p align="center">
  <a href="docs/help.png"><img src="docs/help.png" width="49%" alt="使用帮助中的离线搜索和常见问题"></a>
  <a href="docs/author-dark.png"><img src="docs/author-dark.png" width="49%" alt="关于作者，项目初衷与联系方式"></a>
</p>

## ⭐ 支持 BatteryHub

如果 BatteryHub 帮你少开了几个厂商软件，欢迎在 [GitHub](https://github.com/BigTiger12688/BatteryHub) 点亮 **Star**，让更多人发现它。

如果 BatteryHub 帮到了你，欢迎通过微信、支付宝或 Ko-fi [给 BatteryHub 捐赠](https://bigtiger12688.github.io/BatteryHub/sponsor/?lang=zh-CN)。你的支持让我有更多时间维护这个项目，修复电量误报、改进低电量提醒，并适配更多无线设备。捐赠完全自愿，所有功能均可免费使用。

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
   <a href="https://github.com/wadezyj" title="wadezyj · 💻"><img src="https://avatars.githubusercontent.com/u/3404985?v=4" width="56" height="56" alt="@wadezyj" /></a>
  <a href="https://github.com/tjsky" title="tjsky · 🐛 🤔"><img src="https://avatars.githubusercontent.com/u/7272911?v=4" width="56" height="56" alt="@tjsky" /></a>
  <a href="https://github.com/krisgfx9" title="krisgfx9 · 💻"><img src="https://avatars.githubusercontent.com/u/85200472?v=4" width="56" height="56" alt="@krisgfx9" /></a>
  <a href="https://github.com/starship2018" title="starship2018 · 🤔"><img src="https://avatars.githubusercontent.com/u/42833383?v=4" width="56" height="56" alt="@starship2018" /></a>
  <a href="https://github.com/execbbbr" title="execbbbr · 🤔"><img src="https://avatars.githubusercontent.com/u/93364843?v=4" width="56" height="56" alt="@execbbbr" /></a>
  <a href="https://github.com/OpenDeernet" title="OpenDeernet · 💻"><img src="https://avatars.githubusercontent.com/u/241758973?v=4" width="56" height="56" alt="@OpenDeernet" /></a>
  <a href="https://github.com/pledgerliu" title="pledgerliu · 🤔"><img src="https://avatars.githubusercontent.com/u/76522153?v=4" width="56" height="56" alt="@pledgerliu" /></a>
  <a href="https://github.com/mengshui111" title="mengshui111 · 🤔"><img src="https://avatars.githubusercontent.com/u/216831302?v=4" width="56" height="56" alt="@mengshui111" /></a>
  <br />
  <a href="https://github.com/WEbokk" title="WEbokk · 🤔"><img src="https://avatars.githubusercontent.com/u/99729605?v=4" width="56" height="56" alt="@WEbokk" /></a>
  <a href="https://github.com/evgen662rzn-dotcom" title="evgen662rzn-dotcom · 🤔"><img src="https://avatars.githubusercontent.com/u/269773010?v=4" width="56" height="56" alt="@evgen662rzn-dotcom" /></a>
  <a href="https://github.com/hmh247147133" title="hmh247147133 · 🤔"><img src="https://avatars.githubusercontent.com/u/65748643?v=4" width="56" height="56" alt="@hmh247147133" /></a>
  <a href="https://github.com/youyouren1988" title="youyouren1988 · 🤔"><img src="https://avatars.githubusercontent.com/u/128798441?v=4" width="56" height="56" alt="@youyouren1988" /></a>
</p>
<!-- ALL-CONTRIBUTORS-BADGE:END -->

<p align="center"><a href="CONTRIBUTORS.md">查看全部贡献者及贡献记录 →</a></p>

## 📄 许可

BatteryHub 由 [BigTiger](https://github.com/BigTiger12688) 维护。

本版于 2026-12-20 修改了设备驱动、后台、界面、数据存储和测试，按 [GPL-3.0-or-later](LICENSE) 分发，不提供担保。

[第三方声明](NOTICE.md)
