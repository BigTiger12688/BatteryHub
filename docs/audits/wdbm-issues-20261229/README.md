# 2026-12-29 设备申请与读取规则对照

本轮从 [Wireless-Device-Battery-Monitor 的申请](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues) 中单独记入 **10 款**。每款都对应一份仍在处理的申请、具体型号和一条本轮在 BatteryHub 新增的读取路径。计数以本次源码和公开资料为准。

| 申请 | 型号 | 设备库规则 | 读取依据 |
| --- | --- | --- | --- |
| [5319](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/5319) | MSI STRIKE PRO WIRELESS | [0DB0:1620](../../../device-library/rules/0DB0-1620.json) | 64 字节状态回复，64%、67% |
| [4970](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4970) | MSI VERSA PRO WIRELESS | [0DB0:1FC6](../../../device-library/rules/0DB0-1FC6.json) | 设备状态和充电标志，26% |
| [4548](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4548) | Lenovo Legion M600s | [17EF:6135](../../../device-library/rules/17EF-6135.json) | 读数和电压，60%、3,867 mV |
| [4790](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4790) | VSPO! GEAR Gaming Keyboard Ver.2 | [19F5:8F10](../../../device-library/rules/19F5-8F10.json) | `38 80` 子命令，77% |
| [5431](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/5431) | 北通 KP20D | [20BC:5159](../../../device-library/rules/20BC-5159.json) | 申请附带的协议示例，83%、84%。[5158](../../../device-library/rules/20BC-5158.json) 同款合计一次 |
| [4439](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4439) | 北通 KP70C | [20BC:5174](../../../device-library/rules/20BC-5174.json) | `02 15` 状态回复，100% |
| [5401](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/5401) | Swiftpoint Z3 | [214E:0032](../../../device-library/rules/214E-0032.json) | 带报告编号的状态，92%、94%、97% |
| [4519](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4519#issuecomment-7897752308) | 达尔优 EK87 Pro | [260D:0037](../../../device-library/rules/260D-0037.json) | 按接收器槽位匹配子设备，充电与拔线两份回复 |
| [5155](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/5155) | HATOR Rockfall 3 Wireless | [379A:0300](../../../device-library/rules/379A-0300.json) | 接口 3、`FF60:0061`、33 字节输入和输出，对照 Sonix 同系列规则 |
| [5281](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/5281) | MelGeek Horus EVA01 | [3854:0302](../../../device-library/rules/3854-0302.json) | 区分状态回复和异步事件，46%、47% |

## 统计范围

- [对照代码](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers)及截至第 5454 号的 4,767 个 Issue、6,549 条评论。提取出 3,796 条有明确硬件编号的申请记录，涉及 1,437 组 VID:PID，其中 3,632 条有接口资料。
- 对照具体型号、接口、请求和回包，检查专用型号表以及通用匹配路径。上表只统计在这次对照中找到读取差异的型号。申请状态、机器人标签或出现相同编号只能提供线索。例如 NuPhy 的通用识别、达尔优接收器的已有读取路径都单独核对。
- [本轮明细](devices.csv)列出 123 份按硬件编号新增的规则。其中 99 组编号在 235 份申请中出现，其余 24 组来自配套连接方式和其他报告。`same_id_issues` 只表示编号相同，`model_issue` 才用于上表计数。共用接收器可能关联不同设备，例如 `3554:FC03` 有 11 份申请。
- 另有 5 份蓝牙规则覆盖 beyerdynamic 的 22 个型号或硬件版本，详见[蓝牙名称匹配测试](../../../src/windows_devices/rfcomm.rs)。MMX 150 wireless 的[接收器规则](../../../device-library/rules/2E50-0035.json)已包含在上述 123 份中。与 [BatteryHub 10d6c53](https://github.com/BigTiger12688/BatteryHub/tree/10d6c53115c4b1a89219e6db2caed9fb33a2e13b) 相比，设备库从 2,033 份增加到 2,161 份。已有的 [Windows 游戏手柄规则](../../../device-library/rules/xbox.json)新增 4 组去重映射，文件数不变。

## 按键盘型号搜索

4 份已有的 SONiX 规则补入可搜索的型号名，保留原来的接收器识别、通信参数和运行时设备名称。这些规则单独记录，不计入新增型号和文件数。

| 名称 | 规则 | 对照申请 |
| --- | --- | --- |
| WEIKAV NUT65 | [342D:E51A](../../../device-library/rules/342D-E51A.json) | [3129](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/3129)、[5416](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/5416) |
| EPOMAKER P75 | [342D:E479](../../../device-library/rules/342D-E479.json) | [2525](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/2525)、[4352](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4352) |
| MonsGeek M1 V5 VIA | [342D:E4C2](../../../device-library/rules/342D-E4C2.json) | [2250](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/2250)、[4931](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4931) |
| ATK YOGO 75 PRO | [373B:11FF](../../../device-library/rules/373B-11FF.json) | [4481](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4481)、[5238](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/5238) |

## beyerdynamic 连接方式

使用蓝牙时，根据对应的蓝牙名称和服务匹配下表。MMX 150 wireless 使用 2.4 GHz 接收器时走 [2E50:0035](../../../device-library/rules/2E50-0035.json) 的 HID 输入报告，型号只计一次。

| 蓝牙配置 | 对应型号 | 数量 |
| --- | --- | ---: |
| [beyerdynamic](../../../device-library/rules/beyerdynamic.json) | AMIRON 100、200、300、ZERO，AVENTHO Y，MMX 100、130、150 wireless | 8 |
| [GAIA](../../../device-library/rules/beyerdynamic-gaia.json) | AVENTHO 100、200、300，MMX 230 wireless | 4 |
| [VERIO](../../../device-library/rules/beyerdynamic-verio.json) | VERIO 200 | 1 |
| [BHP](../../../device-library/rules/beyerdynamic-bhp.json) | Blue BYRD 二代、Blue BYRD ANC 二代、Xelento wireless 二代、Free BYRD | 4 |
| [MIY](../../../device-library/rules/beyerdynamic-miy.json) | Amiron wireless、Aventho wireless、Blue BYRD 初代、Lagoon ANC、Xelento wireless 初代 | 5 |

## 可复查的结果

1. [抓包摘要](captures.csv)记录了 7 个公开附件的 SHA-256、状态命令及回复计数。离线回放共 196 条请求、200 条回复。Swiftpoint 请求对照前 6 字节有效指令，发送时将其余空间置零。表中百分比取自协议样本，硬件版本、连接方式和实际回包决定最终读数。
2. 对相同的 3,796 份输入使用申请分类器，仅传入硬件编号及接口信息。`layout-match` 从 835 条增至 913 条，原有 835 条均保留。分类结果衡量接口匹配，读取还需通过配置中的命令、长度、槽位或校验字段检查。
3. 在仓库根目录运行 `python docs/audits/wdbm-issues-20261229/verify.py` 可复核明细与规则文件。运行 `cargo test --locked --lib hid::flow` 可执行[报文测试](../../../src/hid/flow_request_tests.rs)及相关读取测试，运行 `cargo run --locked --example device_trial -- validate-library` 可检查全库。

### 其他参考资料

明细中的 Halo 行号对应 [HaloBattery 协议文档](https://github.com/HeyOkay/HaloBattery/blob/ee15d11bf5a360d84db7ef44b9a38930b18ec0fb/docs/protocols.md)。另参照 [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol/tree/ef29e64d2cacd845c9a312715c67a10ecea59a43)、[HeadsetControl](https://github.com/Sapd/HeadsetControl/tree/17fc34ffe23904e6396646e036d8133670608d3e)、[Swiftpoint Z3](https://github.com/alsh/swiftpoint-z3-battery/tree/faead00eb6061c041a995568ec54e58df5815ad7)、[AK820 Studio](https://github.com/usharik/ak820-studio)、[ak820-rs](https://github.com/deddroid/ak820-rs/tree/649b8bcfe990a66b0f568cb969bd088cd92e7702) 和 [inzone-mac](https://github.com/HAK5t0n/inzone-mac/tree/af57dd0567ba7275dbd0d0c5f99ae2d03cd7265c) 的协议资料。
