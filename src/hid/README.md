# Windows HID 电量读取

<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/drivers.html">🌐 在线文档</a></p>

**先核对链路。** 在「设备库」查型号与硬件编号，确认连接和接口。再看设备详情中的「通信与节能」，区分主动读取、被动报告与缓存。需要比对收发时，可选用「USB 抓包」。窗口中的报告 ID 和末尾零字节都属于要核对的内容。不要向未知设备重放其他型号的查询。

![完整 HID 报告](../../docs/usb-capture.png)

每个设备的查询命令、重试间隔和回包布局保存在[独立的设备库文件](../../device-library/rules)中。以 [Q10 Max 接收器](../../device-library/rules/3434-D030.json) 为例，`config.endpoints` 选择接口和子设备，`templates` 定义电量查询与解析。编辑设备库中的规则可保存个人修改，恢复默认后重新使用设备库提供的值。

这里的读取规则对应 [上游设备协议实现与设备表](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/src/drivers)。协议说明、设备编号和部分测试数据由 krisgfx9 及社区贡献者整理，出处见[上游致谢与各协议文件](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/2c90c5c0b35dce82df7c3b0258453d1f63767e13/README.md#credits)。本移植遵循仓库的 [GPL-3.0-or-later](../../LICENSE) 许可。

## 如何判断设备能否读取

1. 在程序目录运行 `.\BatteryHub.exe --dump`，找到接收器或有线设备的 `VID:PID`、HID 用法页及用法、输入/输出/特征报告长度。这份 HID 清单不包含序列号、接口路径、设备名称或按键数据。
2. 唤醒外设并运行 `.\BatteryHub.exe --list`。若厂商软件正在占用接口，关闭该软件再试。蓝牙模式还可通过 Windows 系统提供的电量属性读取，见 [windows_devices](../windows_devices.rs)。
3. 使用 `.\BatteryHub.exe --json` 区分状态。有效百分比为 0–100。`percent = -1` 代表当前没有可靠数值。`connected = false` 代表驱动识别到离线状态。部分接收器会把休眠和关机都报告为离线。

### 为什么和厂商显示的电量相差几个百分点？

部分接收器同时上报分档电量和电压。一次记录中相同的 3995 mV 对应过 75% 和 65% 两种原始读数，匹配的[设备库](../../device-library/rules/)曲线换算为约 74%。所有读数都经过[统一判断](../battery.rs)。每次显示变化均有采样依据，详见[开发与诊断](../../docs/development.md)。

对已识别且接口唯一的 DA 和兼容 Compx 状态通道，[桌面端](power.rs)优先接收有效回包。约 5 秒没有新读数时，尝试单独查询活跃的接口。接收器仍有响应但无法区分睡眠和关机时，最近 30 分钟内读到过电量的外设会暂时显示休眠。接收器从系统消失后，连续扫描确认断开。

### 为什么鼠标短暂静止时仍然显示电量？

设备从实时读数转入休眠时，主界面和托盘最多保留 60 秒的电量与排序。期间可以在详情中查看上次电量，缓存不会触发提醒或写入新的历史记录。重复的休眠报告不会延长这段时间。期间恢复读数会立即更新电量，持续休眠则显示「休眠」并退出托盘最低值计算。明确断开连接、首次启动时加载的旧读数不享受这段缓冲。

同名设备的批次、接收器和固件可能不同。下表列出有读取代码的部分型号。确切的产品 ID、接口和报告长度条件以链接中的匹配逻辑为准。新增一行设备名称无法让协议不兼容的硬件上报电量。

| 系列 | 设备和范围 | 实现与限制 |
| --- | --- | --- |
| VGN / VXE | F2 Master、F2 Master+、F1 SE、Y2、Dragonfly 3、V87、V98、N75、V108、S87、N87、Neon 等 | [vgn.rs](vgn.rs) 按 VHUB 表匹配 108 组 VID/PID 和十类协议。部分型号在插线时无法上报电量。 |
| Keychron | Link、Link-KM、Ultra-Link、TurboLink，部分 M 系列鼠标、BM25、Nape Pro、Q10 Max、K5 Max、K8 Max、Q6 Ultra 8K | [endpoints.rs](endpoints.rs) 对不同接口分别使用 51 06、B2/A4、A7 31 或 Launcher 协议。键盘需固件响应电量请求。接收器确认键盘在线时，即使本轮未收到电量也保持在线状态。 |
| Logitech | 部分 Unifying、Bolt、LIGHTSPEED、Nano 接收器及 G 系列耳机 | [logitech.rs](logitech.rs) 通过 HID++ 1.0 寄存器和 2.0 的 1004、1000、1001、1F20 特性读取。电压换算仅为估计。 |
| Logitech / Sony 耳机 | G735、G321、G325、G522、PRO X 2、ASTRO A20 X、INZONE H9 II / H5 / Buds | [headsets.rs](headsets.rs) 支持相应的 USB 接收器。INZONE Buds 展示可用左右耳中较低的值，明细保留左右耳和充电盒。 |
| CHERRY / ATK / VGN / VXE / I-CHIP | 部分 MX 3.0S、MX-LP 2.1、V75X、Z87、V100、S99、V98、VXE75 等键盘，以及 Redragon M999 接收器 | [flow.rs](flow.rs) 对容易被唤醒的 Evision 无线键盘限制为每十分钟最多主动查询一次。I-CHIP 接收器可能只返回缓存值。 |
| 鼠标 | 部分 VXE R1、Redragon、Pulsar、Hitscan、ATK、Attack Shark R11 Ultra、CHERRY XTRFY、Corsair Sabre、Thunderobot、WLMouse、Glorious、LAMZU、Arbiter、VAXEE | [mice.rs](mice.rs) 对 CompX、BITMOUSE、Holtek、DriverCore 等分别校验接口和报告。已知线缆与接收器组合共用设备标识。 |
| 雷柏 Rapoo | VT0 / VT1 / VT2 / VT3 / VT3S / VT7 / VT9 和部分 Max、Pro、Air 版本 | [rapoo.rs](rapoo.rs) 只监听 FF00:0002 上报的电量。每次等待最多 5 秒，报告间隔较长时可能错过。旧版接收器充电时可能无百分比。 |
| 黑爵 AJAZZ / 狼蛛 AULA | AJ200 / AJ200P 鼠标，AK820 MAX、F87 Pro V2C、F99 MAX 及部分 F75 / F87 / F99 键盘，A7Pro 耳机 | [receivers.rs](receivers.rs) 在共用设备编号时额外校验报告布局。F99 MAX 和 A7Pro 要求匹配厂商设备名称。 |
| 迈从 MCHOSE | 部分 A5 Pro / Pro Max、K7 V2 Ultra+ 鼠标及使用 41E4 接收器的键盘 | [receivers.rs](receivers.rs) 读取鼠标特征报告或带校验的状态帧。部分键盘充电时保持旧值，程序会隐藏这一阶段的非满电百分比。 |
| 迈从 MCHOSE | G7 无线鼠标（2.4 GHz 接收器 `A8A5:2255`） | [shared.rs](shared.rs) 按产品名 `MCHOSE G7` 和接口 `if2 FF01:0010` 与共用编号的键盘区分。已用[社区回包](https://github.com/BigTiger12688/BatteryHub/issues/4)核对电量解析，充电状态和休眠唤醒待实机复测。 |
| 达尔优 DAREU | A84、A980 Pro、EK75 Pro、A950 Wing、EM901X 及其对应的接收器 | [flow.rs](flow.rs) 按接口和报告长度区分 A84 和 Togran 多槽协议。 [receivers.rs](receivers.rs) A950 Wing 支持电压读取。EM901X 要求系统能唯一匹配同型号的输入和特征报告接口。 |
| SteelSeries | Aerox 3/5/9、Prime、Rival、Arctis、Nova 系列及 GameBuds 的部分型号 | [vendor.rs](vendor.rs) 按接收器匹配，部分设备提供分档电量。 |
| Razer | 部分 Viper、BlackWidow、BlackShark、Barracuda、Nari 等 | [razer.rs](vendor/razer.rs) 分别读取 HyperSpeed 的键盘和鼠标槽位。[flow.rs](flow.rs) 仅在查询耳机时启用转发，读取结束时关闭。 |
| HyperX | Cloud II / III、III S、Stinger Core、Flight、Alpha、Pulsefire Haste、Dart 等的部分版本 | [flow.rs](flow.rs) 区分 HP 和 Kingston 型号。0951:1718 先在同一控制通道预读，03F0:0D93 首次识别后等待 15 秒再开始查询，连续失败时延长间隔。 |
| Corsair | 部分 VOID 耳机和使用 Bragi 协议的 Slipstream 接收器 | [flow.rs](flow.rs) 可分开读取接收器中的多个子设备。 |
| Jabra | 部分 Evolve 耳机和 Link 接收器，VID 0B0E | [flow.rs](flow.rs) 在 FF00 厂商接口区分 USB 本机和接收器后的耳机。排除 DECT 基站。 |
| JBL | Quantum 350、360、520、600、610、650、800、810、850、910、950 及部分 X 版 | [flow.rs](flow.rs) 区分 HIDv1、FF12 特征报告，部分型号仅上报电量。 |
| ASUS ROG / TUF | 部分 Azoth、Falchion、Strix Scope、Harpe、Keris、Gladius、Pelta、Delta II、Cetra Open 等 | [rog.rs](vendor/rog.rs) 按接口、报告编号及型号区分读数位置。Omni 接收器先查询配对表，空通道不显示设备。 |
| Cooler Master / NZXT / Akko / AJAZZ / MCHOSE | MM712、MM731、Lift Elite、V9 Dash Pro、Dash V9 Ultra、AK992、G3 V2 | [flow.rs](flow.rs) 按 VID、PID 和接口匹配。Lift Elite 同时解析毫伏值，G3 V2 的接收器和线缆共用历史。 |
| PlayStation | DualShock 4、DualSense、DualSense Edge | [蓝牙读取](playstation.rs)默认只监听输入报告。精简报告不含电量，可由游戏启用完整报告，或在设备识别设置中主动允许读取校准报告来切换。 |
| Switch Pro / Steam / 8BitDo | Switch 模式的 057E:2009、部分 Valve Steam Controller、8BitDo Ultimate、Pro、SN30、SF30、Retro 87 键盘 | [flow.rs](flow.rs) Switch 和 Steam 只被动读取。8BitDo 分别处理游戏手柄状态和接收器查询。 |
| 飞智 Direwolf 4 | 2.4 GHz 接收器，XInput 模式，需要已运行的飞智空间站 4.x 服务 | [本机服务](../windows_devices/controller_service.rs)按[设备库规则](../../device-library/rules/flydigi-station.json)读取已连接手柄的档位。只收到充电标志时仅显示充电中。服务不可用时不向模拟 Xbox 接口或主板灯效控制器发送命令。 |
| GameSir、飞智、北通、墨将 | Nova、Cyclone、G7、SAPJOY、Vader 5 Pro、Apex 5 / 6 及 KP 系列 | [flow.rs](flow.rs) 检查型号、接口和应答格式。只返回充电标志时保留未知电量。 |
| Logitech G435 | 046D:0ACB、046D:0ADF、4C4A:4155 | [flow.rs](flow.rs) 前两种使用电压估算，后者根据蓝牙校准和音频时长估算。0ACB 必须开启实验性查询，检查到音频活动时暂缓读取。查询本身可能短暂中断音频和麦克风。 |
| Sony PULSE、ASTRO | PULSE Explore、3D、Gold、Platinum，A20、A50 各代 | [flow.rs](flow.rs) 监听状态，PULSE Explore 分开显示两耳电量。[flow.rs](flow.rs) 支持多种底座。 |
| AKG、Alienware、Audeze、ENDORFY、Turtle Beach | N9 Hybrid、AW920H、Maxwell、Viro Wireless、Stealth 700 Gen 3 | [flow.rs](flow.rs) 使用原生 USB 控制报告并重组分片。 |
| 其他耳机与麦克风 | AULA、MCHOSE、XIBERIA、ATK、VGN、Poly、MAONO、Fractal、ROCCAT、MOONDROP 等 | [flow.rs](flow.rs) 和 [flow.rs](flow.rs) 校验产品、报告与应答。个别型号只能显示充电状态或分档电量。 |

## 键鼠协议与实验性识别

[键鼠驱动清单](../../docs/driver-input.tsv) 按上游源文件记录对应的 Rust 模块、移植状态和已知限制。`ported` 表示已实现主要读取流程，`partial` 表示部分变体、报告布局或回退流程有差异。具体硬件仍需实测。

- [shared.rs](shared.rs) 包含荣源键鼠双槽、RAWM 分片和多个共用协议。3151 接收器仅在键盘槽空闲时查询鼠标型号。单独的 [rapoo.rs](rapoo.rs) 区分 VT 系列被动上报和 VT3SE 双接口查询。
- [boards.rs](boards.rs)、[gaming.rs](gaming.rs) 和 [special.rs](special.rs) 处理 SONiX、NuPhy、Wobkey、Pulsar、Bloody、Finalmouse、Zowie 等设备及其专用接口。
- [电压校准数据](../../device-library/POWER.md)包含不等间隔放电曲线、充电和补电曲线。电量更新以实际读数为依据。
- [safety.rs](safety.rs) 处理忽略列表和固件升级接口，在普通枚举时记录未识别的无线键鼠。仅查看该列表不会额外查询设备。
- [autodetect.rs](autodetect.rs) 的实验性识别默认关闭。启用后仅在已知报告布局上尝试查询，跳过黑名单和有歧义的接口，在多次失败后延长间隔。成功匹配的 VID、PID 和协议名保存在数据目录的 `hid-families.tsv`。罗技未列出的型号由 HID++ 模块单独处理，避免混用其他厂商的命令。厂商自定义接口即便形状相同也可能含义不同。

## 只更新设备库，旧客户端能用吗？

先核对设备接口、报文和电量含义。新增型号沿用客户端已经具备的通信能力时，可以只提交独立规则。更换既有接口、引入新的系统通信方式时，要先查明旧客户端能否安全加载。相同的硬件编号可能对应不同设备。

例如，新蓝牙手柄复用已有的 GATT 电量查询时，支持这一功能的客户端可从签名设备库按完整名称找到它，无需增加厂商分支。规则使用独立的 `id`，`key` 与之相同，`fixedSteps` 为 `true`。在 `system.names` 列出实际蓝牙名称（ASCII 字母小写），去掉 `prefix` 和 `product`。保留原查询、服务、特征值和轮询策略，按实测回包设置 `fields`。系统报告同名键鼠、配对状态不符或地址有歧义时，不能用这条规则发包。新增名称不会启动附近设备扫描。

在**接收更新的版本**的干净源码目录中运行[兼容性检查](../../examples/library_compat.rs)，参数指向另一个目录里的候选设备库。检查早期版本时，可将这份工具单独放进该版本的 `examples` 目录。保留旧版源码和随附规则，使用独立的 Cargo 构建目录。直接在新版源码里检查它自己的库，只能验证新版。

```powershell
cargo run --locked --example library_compat -- ..\candidate\device-library --explain --require-newer
```

- 先看 `bundled` 和 `candidate` 的版本、规则数与摘要。再看 `added`、`modified`、`removed` 中的规则编号。
- `rulesCompatible` 表示完整候选库能否通过该引擎的规则校验。失败时退出码为 2。加上 `--explain` 可在内存中分组复查。`rejectedAlone` 列出单独变更也会失败的编号，`remainingTogether` 表示其余变更一起复查的结果。分组复查可能需要几分钟，不会自动删改任何规则。
- `versionIncreased` 单独检查版本号。使用 `--require-newer` 时，规则通过但版本号没有提高会返回退出码 3。比较开发中的规则时可以省略这个参数。

检查不访问硬件，也不发布更新。完整包还要按发布流程签名，个人导入和真实设备读数需要分别验证。

## 用 JSON 回放新规则

已有 HID 操作足够时，把独立规则放在 [device-library/rules](../../device-library/rules)，把离线用例放在 [tests/fixtures/hid-replays](../../tests/fixtures/hid-replays)。只有前者会随设备库下发。可以照着 [362D:D107 的用例](../../tests/fixtures/hid-replays/362D-D107.json) 编写，运行以下命令，无需插入设备。

```powershell
cargo test --locked --lib library_replays
```

- `layout` 填接口号、十六进制用途页和用途，以及输入、输出、特征报告的字节数。`rejectLayouts` 列出应跳过的接口。`flow` 从 0 开始，默认为第一条。
- `queries` 按执行顺序列出操作和实际请求字节。若规则指定 `padOutput`，此处同样设为 true，填补零前的字节。`cases` 中每个用例按顺序提供回复，并指定电量、充电状态或 `"reject"`。
- `evidence` 标明接口和字节的来源，注明哪些是模拟数据。至少提供一个有效读数和一个拒绝用例。不要提交含按键、序列号或其他个人信息的抓包。

该测试调用实际规则解码器，检查匹配条件、查询和回包。旧版能否导入、能否自动更新、实物是否按该协议响应仍需分别核实。

## 验证与复测

Keychron Q10 Max 的 2.4 GHz 连接和电量分开判断。Link 的 `B2` 确认键盘在线后，`A4` 最多等待 1.3 秒，失败再等一次 1.5 秒。有线和其他键盘保留原有的时间设置。只要 `B2` 确认在线，单独的电量超时就不会触发休眠。未收到 D030 或 D031 接收器的 `B2` 回复时会补查一次。

监控器对已连接但缺少新读数的设备保留上次电量，`status.json` 中的 `cachedAt` 是上次成功读取的 Unix 时间戳（秒）。此时 `live` 为 `false`，上次电量不会参与托盘最低值、提醒或历史采样。Q10 Max 无线模式的上次读数最多保留 30 分钟，超时重试不会重置计时。

Windows 实机验证了 Dragonfly F2 Master+ 的电量与离线回复，以及 Keychron Link 接收器对 [Keychron Q10 Max ANSI](https://github.com/Keychron/qmk_firmware/blob/wireless_playground/keyboards/keychron/q10_max/ansi_encoder/info.json) 的识别与电量读取。其他型号尚未逐一使用实物验证。测试用例覆盖上游公开的捕获样本和按协议构造的边界输入。默认单元测试无需连接设备。

```powershell
cargo test --lib hid::
cargo test --lib hid::tests::attached -- --ignored --nocapture
```

第二条命令会对本机已匹配的接口发出与正常监控相同的状态查询。查询不写入固件、灯光、按键映射或配置。每条协议单独设定等待时间。整个 HID 扫描最多等待 12 秒，超时后返回已取得的结果。如果 Windows 驱动卡在同步调用中，在该调用结束前不会启动下一轮 HID 查询。
