# AirPods 和 Beats 的 Windows 电量读取

[English](airpods-aap.en.md) · [使用帮助与排障](help.md#airpods-和-beats-电量)

先在设备总览查看左耳、右耳和充电盒。某个部件没有新报告时，不应把其他部件的读数当作它的电量。托盘列表也会显示可用的分电池读数。

![托盘中的耳机分电池读数](hover.png)

**分发建议**　保留无需额外驱动的 BLE 广播读取，自动识别用户电脑上已正常加载的 AAP 桥接接口。BatteryHub 不捆绑、下载或安装这三种驱动，也无需修改 Windows 安全设置。驱动受阻时继续使用广播。

本次于 2026-12-24 核对公开源码、发布记录和维护者说明。签名状态依据上游说明，未下载或验证二进制签名，未在实机上安装驱动。维护者报告的成功案例仅说明相应项目的测试范围。

## 为什么有两种步长

- **BLE 广播**　[Apple 设备规则](../device-library/rules/apple.json)读取公司标识 `0x004C`、类型 `0x07` 的近场广播。电量字段有效值为 0 到 10，乘以 10 得到百分比。每个部件单独处理，未知值不能当作 0%。[广播匹配代码](../src/windows_devices/earbuds.rs)会跳过多副已配对同型号耳机之间无法区分的广播。参见[上游协议说明](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/docs/airpods-aap.md)。
- **AAP 通知**　经典蓝牙的 L2CAP 通道使用 PSM `0x1001`。连接后，[桥接读取代码](../src/windows_devices/aap.rs)进行握手并请求通知，电量消息可携带 0 到 100 的整数及充电状态。1% 表示上报步长，实际误差和更新频率取决于设备。参见 [LibrePods 的协议记录](https://github.com/librepods-org/librepods/blob/main/docs/AAP%20Definitions.md)。

## 三种桥接驱动

### NTPodsAAP

- **发布与签名**　[2026-10-01 的 nightly 发布](https://github.com/arctumn/ntpods/releases/tag/nightly)包含应用和驱动。[Windows 说明](https://github.com/arctumn/ntpods/blob/main/windows/README.md)称安装时使用测试签名，作者仅在 Windows 11 测试。[驱动说明](https://github.com/arctumn/ntpods/blob/main/windows/drivers/aap/README.md)记录了实机电量通信。未见微软正式签名版本。
- **兼容性**　[INF](https://github.com/arctumn/ntpods/blob/main/windows/drivers/aap/NTPodsAAP.inf)面向 AMD64，匹配 `74ec2172-0bad-4d01-8f77-997b2be0722a` 服务。[驱动](https://github.com/arctumn/ntpods/blob/main/windows/drivers/aap/Driver.c)要求独占访问，NTPods 后台服务可能已经占用接口。此时依靠广播，不能强行断开对方会话。
- **许可**　[接口头文件](https://github.com/arctumn/ntpods/blob/main/windows/drivers/aap/NTPodsAAP.h)明确采用项目许可。[GPL 第 3 版](https://github.com/arctumn/ntpods/blob/main/LICENSE)第 4 至 6 节规定再分发条件。若将来分发驱动二进制，需保留许可和版权声明，并按条款提供对应源码等材料。

### PodPilotAap（Earlo）

- **发布与签名**　[2026-10-22 的 Earlo 发布](https://github.com/kylianxdev/Earlo/releases/tag/v0.5.0)沿用 PodPilot 的驱动接口，并提供 x64、ARM64 驱动包。[驱动说明](https://github.com/kylianxdev/Earlo/blob/main/driver/README.md)称已在真实 AirPods 上工作，现有构建使用测试签名，尚无微软正式签名。提供某架构的包不保证所有机型可用。
- **兼容性**　[INF](https://github.com/kylianxdev/Earlo/blob/main/driver/PodPilotAap/PodPilotAap.inf)匹配 `4715650b-5e9d-4ac2-b898-a4fc0aa5df78` 服务。用 [GET_INFO](https://github.com/kylianxdev/Earlo/blob/main/driver/PodPilotAap/Public.h)核对版本、设备地址和状态。[驱动实现](https://github.com/kylianxdev/Earlo/blob/main/driver/PodPilotAap/Driver.c)在通道已经打开时也可能返回连接成功。遇到已打开的通道应视为占用，避免断开其他程序的连接。
- **许可**　[项目说明](https://github.com/kylianxdev/Earlo#readme)明确包括驱动。[MIT 许可](https://github.com/kylianxdev/Earlo/blob/main/LICENSE)允许再分发，要求保留版权和许可声明。

### MagicAAP

- **发布与签名**　[MagicPods 驱动页](https://magicpods.app/magicaap/)仍列出官方未签名版和社区签名版，未见可核实的微软正式签名或独立驱动更新记录。[社区版说明](https://help.magicpods.app/fun-magicaap-community/)提示，安装 2026 年 4 月及后续安全更新的 Windows 可能阻止加载。请保留系统安全策略。
- **兼容性**　[第三方客户端源码](https://github.com/FIocker/aap-head-tracker/blob/main/Program.cs)展示了通过专用接口读写数据的方式。该项目[报告的实测](https://github.com/FIocker/aap-head-tracker#compatibility)为 AirPods Max 2 的头部运动数据，无法据此推断 BatteryHub 已通过电量实测。多个程序同时读取可能争用数据流。
- **许可**　[厂商页面](https://magicpods.app/magicaap/)未列明允许 BatteryHub 重新分发驱动的条款。第三方客户端的开源许可只涵盖其自身代码。

## 不装额外驱动能否获得 1% 读数

在保留 Windows 原生蓝牙连接的前提下，本次未找到可复现的、仅使用公开 Windows 用户态接口读取上述 AAP 电量通知的方案。[微软的蓝牙套接字文档](https://learn.microsoft.com/en-us/windows/win32/bluetooth/bluetooth-and-socket)只列出 RFCOMM。[按 PSM 建立 L2CAP 连接](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/creating-a-l2cap-client-connection-to-a-remote-device)使用蓝牙配置文件驱动。源码许可也无法替代 [Windows 内核驱动签名要求](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/driver-signing)。

- [AirPods Native](https://github.com/Gumko/airpods-native-win) 的免驱模式读取 BLE。完整 AAP 模式需要将 USB 蓝牙适配器重新绑定到 WinUSB，另用服务和 usbip-win2。
- [AirPods Control Tool](https://github.com/leosieltief-sudo/AirPodsControlTool) 将适配器交给 WSL2 和 usbipd-win 来发送控制命令。[微软的 USB 转接说明](https://learn.microsoft.com/en-us/windows/wsl/connect-usb)指出，转接期间 Windows 不能使用该 USB 设备。这不适合在 Windows 播放音频时持续监测电量。

## 实机复测

运行 `.\BatteryHub.exe --dump`，在 `Accessory interfaces` 中分别查看三个桥接接口。`enumerated` 表示系统枚举是否成功，`available` 和 `problems` 分别是可用候选和异常接口数量。即使发现可用候选，也要在「设备详情 → 读数来源」确认目标耳机实际返回了 AAP 电量，接口仍可能被占用。

1. 记录 Windows 版本、蓝牙适配器、耳机型号和固件。在无桥接驱动的电脑上检查 BLE 来源与 10% 步长。开合盒盖，确认缺失部件不会被记为 0%。
2. 仅在已有兼容桥且系统正常允许加载的电脑上测试 AAP。连接耳机，核对实际桥名、来源、接收时间和 1% 步长。单看百分比是否为 10 的倍数无法判断来源。
3. 让其他耳机软件先占用桥，再启动 BatteryHub。确认它仍能接收可匹配的广播，原软件连接未中断。正常退出其他软件后重连耳机，再检查通知。
4. 切换充电状态，分别核对左右耳和充电盒的电量时间、状态时间。断开经典蓝牙后确认旧 AAP 样本没有被当作新通知。
