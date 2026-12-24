# BatteryHub Windows 重写版与原版对照审计

**结论**　先修会把旧读数当作本轮采样的路径，再补设备。AirPods 的特殊问题是监听窗口过短。Rapoo、Sony PULSE 3D 等已有常驻监听，仍会把同一帧交给上层多次。普通 RFCOMM 耳机则应保留短会话和退避，避免频繁占用音频链路。

本报告固定比较 [原版 c46ba83](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/c46ba83205b33097d26b7e22fb43f7fad679c5ec) 和 [Rust 基线 76ce83b](https://github.com/BigTiger12688/BatteryHub/tree/76ce83b5c82404584f78110aa314217ea79e4f8a)。下文的行号、差异和待办均指这两个版本。**本轮工作区新改动另行验收**。这是文档、源代码和规则对照，没有连接这些型号逐台测试。文中的实测均指原作者或其引用的设备拥有者。Linux 只核对范围。

## 本轮改动与复核范围

桌面版复用一个被动广播监听器，按部件记录时间。可订阅的通道有独立会话、空闲释放和退避。重复的缓存读数不再作为新样本参与学习，串口会话还核对接口路径，同一产品有多个候选端口时不猜测。详见[会话与节能策略](development.md#节能与本机-ai-诊断)及[桥接接口调研](airpods-aap.md)。

分段通知、精度竞争、晚到数据和节能调度可用自动化回放复核。接收器或蓝牙设备的实际耗电仍需相同使用条件下做长时间对照。下文提到的其他型号移植和外部驱动真机验收另列，不能由回放推断通过。

## 一、哪些设备也会漏报或反复采样

| 优先级与范围 | 基线证据 | 对用户的影响和建议 |
| --- | --- | --- |
| P0 · AirPods / Beats AAP | 原版 `src/drivers/airpods_aap.cpp:308,404,473,542,614` 三个后端都循环接收，按地址启停。Rust `src/windows_devices/aap.rs:270–328` 读齐即返回，`apple.json` 接收 2700 毫秒、部分结果再等 260 毫秒，成功后间隔 120 秒、有效期 360 秒 | 取下耳机、放回盒内等变化可能落在关闭期间。按已连接的经典蓝牙设备维持会话，断连、规则替换或退出时释放。驱动缺失或独占时退回 BLE，标明来源和精度。 |
| P0 · Fast Pair、Apple BLE | 原版 `ble_adverts.cpp:209–247` 复用监听器。Rust `earbuds.rs::listen` 每轮最多收 2300 毫秒即停止。`best` 的 10 秒是信号竞争窗口，无法补回没收到的包。精确地址缓存 300 秒，轮换地址按连接情况 300 或 90 秒，同一广播源缺失部件最多补 15 秒 | 短时开盒可能完全错过。`read` 只交出 `Parts`，未传递接收时刻。宜复用被动监听，保留每个部件的实际时间，多个同型号无法区分时继续拒绝猜配。 |
| P0 · Galaxy Buds、Nothing / CMF、Sony 蓝牙、Soundcore、Moto Buds、FreeBuds | 原版 `bt_session_gate.h` 与各家驱动的 `closesocket` 表明这是限频短会话。Rust `rfcomm.rs::read`、`sessions.rs::Slot::ready/apply` 与六份规则均为成功间隔 300 秒，失败按 5、10、20、30 分钟退避，300 秒过期 | 保留现有节奏。问题出在 `apply` 检查 `at` 后只把旧部件写回 `group.parts`。同一结果只应采样一次，失败不能延长年龄，恢复后相同百分比的新包仍应接受。 |
| P0 · BLE 主动查询和串口 | 同一 `Slot::apply` 对整机直接克隆。规则中“成功间隔 / 过期”以秒计，Cyclone Pro、Marshall 为 120 / 360，JBL 为 60 / 300，Armor X Pro 为 60 / 600，ATK N9、INZONE、Kraken 相关串口为 5 / 15。Marshall、JBL 经分部件分支 | 每次读取缓存都可能让监测层以为刚刚取得电量。主动 GATT 和串口可以定时读，需区分新结果、等待、失败和过期。建会话还要防 `Key::Serial(pid)` 同型号多端口串号、断开后旧任务晚到。 |
| P0 · 被动 HID | `src/hid/events.rs::configured` 保存 `(Instant, Device)`，返回时只克隆设备。普通监听保留 35 秒，设置 `initialInput` 的 Sony PULSE 3D / Gold / Platinum 无上限。原版 `sony_pulse3d.cpp` 说明其电量变化可能相隔约一小时 | Rapoo、NuPhy Halo96、Inphic、部分 Incott 等可在快速刷新时重放。应按实际帧区分首次交付与重放，Sony 不能套用普通 35 秒窗口。`flow.rs` 的 `retainLevel` 和 `flow_sample.rs` 的候选确认还要分别处理“新充电状态、旧电量”和“候选未确认”。 |
| P0 · FNATIC BOLT、Glorious Model I 2 Wireless | `src/hid/flow.rs::presence` 与 `2F0E-0203.json`、`2F0E-0204.json` 允许接线时沿用最长 900 秒的无线读数。`093A-821D.json` 通过 `powerPeer` 单独判断充电线是否存在 | 插拔线可以更新充电标志，不能重置电量时间。测试时先收到一次真实电量，此后只变化有线设备的枚举状态，检查充电指示和采样时间是否各自正确。 |
| P0 · Logitech G435 旧接收器 | `046D-0ACB.json` 设置启动延迟 15 秒，读成功后等 900 秒。`src/hid/flow_audio.rs:145,152,159` 在未到期、音频占用、读取失败时直接返回缓存。7200 秒参数只用于电压趋势 | 长时间播放可能让旧电量一直显得刚读到。保留静音门控，缓存有界，未读取不能触发学习。另一个 `4C4A:4155` 是用蓝牙和使用时长估算，仍要保留约数标识。 |
| P0 · Phone Link | `src/windows_devices/phonelink.rs::read` 检查卡片修改时间是否超过 3 小时，未识别重复文件版本 | 同一张卡片每分钟读取一次并不代表手机每分钟同步。按文件版本去重，过期或断开照常处理。文件时间只代表卡片更新，不能承诺手机电芯采样时间。 |
| P1 · 操作系统或接收器缓存 | `bluetooth.rs::Group` 读取 Windows PnP 属性。原版 README 的 I-CHIP `056D:C077`、Redragon `320F:226F`、DAREU EM901X、Raigor 均提到固件可能重复旧值 | 只能证明本次读到了属性或接收器回复。没有设备时间戳时标明来源、末次观测时间和适用限制。不能按百分比不变判定过期，也不能承诺每次都是新测量。 |

**影响链路**　`src/lib.rs::Device::live` 依据连接、休眠、`cached_at` 和百分比判断。`src/monitor.rs:659–714,781–848` 会过滤 `replayed`，对通过判断的读数按当前时间保存，并用于提醒、历史和学习。`src/history.rs:309`、`src/battery.rs:765–845` 已有回放保护，缺标志的旧值仍可能通过。实际写入次数受各模块采样条件限制。已有良好示例包括 `src/hid/flow.rs:1801` 和 `src/hid/vendor.rs:119`。仅设置回放标志会保留上一条显示状态，必须另设过期路径。

### 借鉴原版的读数说明

原版 `docs/last-known-battery.md` 的关键是把最近一次查询与最近一次有效电量分开。建议任务栏、托盘、卡片、诊断与快照共用四态。

| 状态 | 何时使用 | 可以据此触发低电提醒或学习吗 |
| --- | --- | --- |
| `current` | 当前有效测量。新包与上次百分比相同也能刷新时间 | 仅新采样，另需通过充电状态、阈值等检查 |
| `last_known` | 仍有可信旧值，显示来源、原因和实际年龄 | 否。旧闪电、旧电压也不能续用 |
| `unknown` | 尚未读到或身份不再可信 | 否，不填 0 或 100 |
| `disconnected` | 明确离线或移除 | 否。一次超时不能证明已经断开 |

原版区分未读、无响应、主动报告休眠、无可用电量、查询失败、非法包、超龄和断开。其 Flow 2 LF2-v1 与确认身份的 MX Master 4 按接收器绑定，超龄窗口取 3 分钟和两倍轮询周期中的较大值，其余取 10 分钟和三倍周期中的较大值。基线 `monitor.rs::Cache/LastReading` 已有保留、物理身份检查与短暂显示保护，但无上述完整原因和年龄字段。接收器移除、换槽、换机、重启不能仅按相同型号沿用旧值。原版也有缓存重用，例如 `jbl_speaker.cpp:460`，不能以写入快照时间代替设备时间。

## 二、设备清单的真实差距

以原版 `README.md` 的全文为准，主表段 166–311 行、申请追加表 312–370 行、硬件记录 371–439 行分开统计。对每段提取大写四位十六进制数对，去重，排除以 `0001:`、`000A:`、`000C:` 和 `FF` 开头的接口（保留 `FFFE:`），再比对基线 `device-library/rules/VID-PID.json` 文件名。

| 段落 | 唯一编号文本 | 存在同名文件 | 无同名文件 |
| --- | ---: | ---: | ---: |
| 主表与导语 | 348 | 308 | 40 |
| 申请追加表 | 458 | 21 | 437 |
| 上游实测记录 | 74 | 65 | 9 |

**这三行不是支持率，不能相加。** 同一编号可重复出现，省略厂商号的缩写和范围没有展开，主表也提到仅用于识别的编号。系统接口、通配规则和不同连接方式会改变结果。基线 1569 份规则文件中包含协议入口和自动识别规则。编号一致并不保证匹配正确的接口。反例是 `3554:FB40` 的 BY 键盘与 IO 鼠标。

实测记录的 9 个缺文件编号中，`0B0E:2E51` 可查 `0B0E-any.json`，`373B:1204` 查 `atk-serial.json`，`3554:F527` 查 `auto-mouse-3554.json`。应优先补验另 6 项的专用路径，包括 SCUF `1B1C:3A41`、Attack Shark G3 Pro 线缆 `1D57:212C`、HECATE `35BB:D3F8/D3F9`、GAMEBOOSTER `36A4:4001` 与 `B6A4:4000`。主表还值得先做小米 `2717:50FC`、Akko、NuPhy、iKF、Pwnage，以及原版 `gamesir_ble.cpp` 的 G8+ 和 `jbl_speaker.cpp` 的 Charge 6。申请追加表中大量型号仅布局相似，先用对应真实帧和负样例核验，避免批量照抄 PID。

### 逐份设备文档对照

首列是原版 `docs/` 下的相对路径，规则编号指向 Rust 的 `device-library/rules/`。表中“有”仅指发现对应代码或规则，文字末尾是建议复测项或缺口。

| 文档 | 基线映射和待验证行为 |
| --- | --- |
| `8bitdo_retro87.md` | `2DC8-202E/2028` 有键盘识别和链路、电量两步查询。202E 同时用于手柄，需分别试断开和接线。不能外推 Retro 18 或 R8。 |
| `airpods-aap.md` | `apple.json`、`aap.rs` 有三类桥和握手，常驻接收差异见第一节。BLE 为 10% 档，AAP 为 1% 单位。桥安装、独占和回退分别验收。 |
| `akko_keyboard_receiver.md` | P1，未找到 `25A7-2420` 专用路径。核对键盘接口 0 的 65 字节 Feature、83 与 FD/FB 两种固件。空闲时保留的 61% 不能刷新历史。 |
| `ardor_fury_v2.md` | `1D57-FA60` 有四档和 45 秒确认保留，`flow_sample.rs` 比较解码档位。未确认的新档不能给旧档续时。 |
| `areson.md` | `25A7-FA07/FA08` 有 17 字节 Feature 和输入回复、十倍换算。复测跨集合配对、校验、超时，FA7B/FA7C 不能套用该比例。 |
| `audeze_maxwell.md` | `3329-4B18` 等有 `pipe`、90 秒开机零值保护和连续空帧提示。复测 ACK 单独到达、长度 0 残留旧值、重新插拔和 USB 优先。 |
| `aula_1a2c_7fff.md` | 原版 S98 的 2.4 GHz 通道未发现可读电量。继续用 Windows 蓝牙属性兜底，不能用相近 `1A2C:8FFF` 代替。 |
| `darkrim.md` | `3654-6901` 指定接口 3、65 字节和 800 毫秒回复窗。有充电位，固件观察到大步跳变，不能承诺 1% 实测精度。 |
| `eweadn.md` | `372E-1026` 等有链路查询和设备信息请求。复核序号错配、E HUB 占用与原始值偏差，别把无链路当电量。 |
| `gamesir_cyclone_pro.md` | `gamesir.json`、`gatt.rs`、`controllers.rs` 已覆盖配对后读 865F。接收器伪满电、FF 仅充电和首次超时需联测。G8+ 是后续另一路径。 |
| `gamesir_sapjoy.md` | `3537-103E/100E/1050` 有 FFA0 请求、地址与 FF 分支。复测空地址不合并、有效地址线缆优先、错误长度拒收。 |
| `hyperx_haste_2.md` | `03F0-0F98/0D97/0AB5` 有链路、最多四次尝试与 6 秒稳定窗。复测开机约 40% 伪值和插线去重。 |
| `hyperx_pulsefire_dart.md` | `0951-16E1` 校验 51 00 00 03 头。51 00 02 EC 05 不能报 5%。线缆 16E2 未获文档验证。 |
| `hyperx_pulsefire_haste.md` | `03F0-028E/048E` 有原版 51 查询，0 和 FF 为未知。需与 Haste 2 分开验证。 |
| `ikf.md` | P1，未找到 `38B1:3411/3412/3418/3419/341A` 专用规则。优先 V11 Pro，跳过 FE 通知，读 0C 回复，不推测充电。 |
| `inphic.md` | `1D57-FA65` 识别 73 与 74 两种型号，走稳定帧监听。首个约 4 秒周期内不保证读齐两帧。 |
| `jbl-flip7-smart-detection.md` | `jbl.json` 有 Flip 7，`gatt.rs::addressed` 先扫描，未见缓存已验证地址的优先尝试。文档标注本地开发，README 与驱动还列出 Charge 6，基线只配 2107。 |
| `keychron_keyboard_firmware/README.md` | `3434-D030/0A50/0A80` 有对应路径。K5/K8 的 A4 依赖特定 QMK 固件，普通用户优先蓝牙。 |
| `keychron_keyboard_firmware/q6_ultra_8k.md` | `3434-D028/1260` 对应另一套 A7 31 协议，原版修改仅限定 ANSI v1.0.4。未执行附件中的补丁或刷写工具。 |
| `machenike.md` | `248A-FF4C/FF4E` 有 21 字节请求、签名、链路条件和同键。基线接收器等待 80 毫秒、超时 700 毫秒，原文为 10 / 200。需复核产品名与断线旧充电位。 |
| `marshall.md` | `marshall.json`、`rfcomm.rs`、`gatt.rs::read_remote` 有 Fast Pair 地址和间隔 2.5 秒的二次读取。首值 100% 不可信，首轮命令可能来不及。 |
| `nuphy-halo96-v2.md` | `19F5-3247`、`flow_sessions.rs::Symbols` 有 500 毫秒序列和可选充电前缀，需定制固件。核验 35 秒过期及拔出。 |
| `nuphy.md` | P1，`19F5-A011` 有线缆读数。未找到 8F01 接收器偏移 40 专用规则和 324A 蓝牙键盘专用分类。线缆接入时接收器可能固定 100%。 |
| `pwnage-symm3.md` | P1，未找到 `3662-2012` 专用规则。`auto-compx` 有类似布局，但会先查链路，不能据此承诺与原版单次 04 一致。 |
| `rapoo.md` | `rapoo.rs`、`events.rs`、`24AE-1417/1233` 等有常驻监听、13/16/19 与旧 7 字节分支。旧格式充电 7F 是未知，CH584 需分开。 |
| `rawm.md` | `1915-2346`、`flow_stream.rs` 可重组分片和 JSON。接收器回复不能代替鼠标回复，勿外推到 373E 的新平台。 |
| `razer_hyperspeed.md` | `1532-02D5` 与 `vendor/razer.rs` 有槽位查询。验收一端睡眠时另一端持续更新、空槽单设备回落、同型号独立接收器。 |
| `royuan_2.4g_keyboard.md` | P1，`3151-4011` 键盘模板仍要求第 4 字节为 0。原文对应固件该字节为 1，且充电位无效。文中十六进制示例与偏移表也有歧义，应以 `tests/receiver_frames_test.cpp` 和实际接口帧校对，勿放宽整个家族。 |
| `vaxee.md` | `3057-1002/2002/1011` 有 5% 档位与独立充电查询。复测充电查询失败保留有效百分比、物理移除立即停止旧连接。 |
| `vgn.md` | `src/hid/vgn.rs` 和各型号规则按家族区分。要逐一验证 HID 报告 ID 偏移、睡眠 FF 与真实零。原文未完成的 Sparklink、bytech、RY 子系列不算已有承诺。 |
| `xiberia-k03s.md` | `36F9-C001` 限产品名、接口和 64 字节集合。状态 00 按充电且百分比未知处理，02 可报电量，不能把查询回显当作 1%。 |
| `zaopin_8k_receiver.md` | `auto-mouse-3554` 有链路 03 后 04、总和校验和电压字段。原版数据来自 Linux，Windows 端还需验证 F527 的布局选择与唤醒。 |

## 三、README 的产品能力和其余文档

| 原版章节或文件 | Rust 基线及建议 |
| --- | --- |
| README 导语、Display、How it works | `src/shell_tray.rs` 为单托盘图标和悬浮窗，`frontend/src/Devices.tsx` 支持别名、隐藏和排序。没有原版嵌入任务栏的多设备条、逐设备托盘、跨屏拖动、游戏叠层、DisplayFusion/MyDockFinder、节日主题等完整方案。P2，先评估多设备常显和同类设备辨识。 |
| Smart Battery Alerts、Battery history & insights | `alerts.rs`、`history/`、`Analysis.tsx`、`History.tsx` 已有多级阈值、分部件提醒、充满、学习、历史和预测。原版默认 20%、追加 10/5、各次重新触发规则和独立警示颜色应按用例对比。不要照搬原版采样密度，保留本地校准、CSV 和原因分析。 |
| Now playing、App volumes、Microphone and headset mute | 基线未见原版系统媒体会话条、逐应用混音和音量记忆、麦克风状态图标与全局快捷键切换输入输出。音频占用检测不具备这些控制能力。P3，按产品定位选做。 |
| Disconnect idle Bluetooth controllers、Headset settings | `idle.rs`、`Settings.tsx`、`Preference.keep_connected` 有可选空闲断连和例外。需实测休眠计时、无法读取输入与多手柄。基线 `headset.rs` 用环境变量指定只读 HeadsetControl，未见原版随包附带及手动灯光、侧音、休眠、提示音、EQ 菜单。 |
| Supported devices、Limitations | 详见第二节。限制表中 C542、KM901、Weltrend、部分 Actions、Lucky65 和其他未获有效帧的接收器要保留限制说明。仅有 USB 或游戏输入不能证明电量可读。主表、限制表和后续稿存在版本差异，例如初代 Haste，需交叉查协议文档。 |
| Install、Build、Updates on Windows、Linux | Rust 用 Tauri、NSIS、便携包、WinGet 和 MSIX，见 `scripts/package.ps1`、`installer/BatteryHub.nsi`、`.github/winget.md`。原版 Inno、Scoop、C++ 构建、GTK/udev、CMake 与 Linux 打包不直接套用。原版体积和内存数字不能用于 Rust。 |
| Command line、`docs/yasb.md` 和 `docs/wireless-battery-yasb.ps1` | `main.rs` 有 list/json/text/dump/report/demo/quit 等模式，`windows_devices.rs` 包含非 HID USB 诊断。原版脚本优先读 `WirelessBattery/status.json`，文件超过 180 秒才回退命令行。Rust `monitor.rs::status/persist/close` 写 `BatteryHub-Rust/status.json` 并在退出时删除，source 值、未知值和额外字段有差异。P1，提供 Rust 路径、稳定字段与单元素/空数组示例，避免第三方工具再轮询一次。 |
| `docs/last-known-battery.md` | 见第一节。P1，补 `state`、`reason`、`last_reading_at`、`reading_age_seconds`。基线 `388D-0002` 有 LF2 签名，尚未见 r3 专用 `batteryBand/chargeState` 对外字段，充满应独立于百分比。 |
| `docs/feature-roadmap.md` | 不能整体视作已发布或未实现。原版 `src/main.cpp:2994–3079` 已有自定义图标、发光、仅显示电量、连接合并、重置和删除。Rust 有重置学习、清历史、忘记设备和部分协议去重。P1，优先允许手动合并与拆分蓝牙/接收器/线缆，保留原始标识并选可信读数，不平均。P2，单台关闭历史和独立图标。资源小组件、振动、历史版本安装、Baseus Eli 10i Fit、Moto GATT 回落等仅按候选项评估。 |
| Translations、`lang/_template.txt` | 原版语言包使用 UTF-8 键值和占位符。Rust `src/lang/README.md` 已列 26 种及本地覆盖，目录不同，语言清单不能代表逐条译文完备。 |
| README 的 Credits、License 及后附 754–777 行 | 已核对协议来源和末尾追加项。`054C-0ECC` 有 PULSE Explore，`36B0-3071/3075` 和 `flow_sessions.rs::pooled` 有 Rainy75 V2 启用后保持句柄。Marshall 和 Audeze 已在上表。IO Aurora / Ergo Pro 8K 的 `3554-FB40` 另有 BY 键盘，需用 17 字节布局单独测试。末尾还补记品牌色、Keychron、AJ159 APEX、Linux 打包。 |
| `CONTRIBUTING.md`、`.github/pull_request_template.md` | 借鉴只读查询、精确布局、绝对超时、协议来源与硬件验证分栏。Rust `src/hid/safety.rs`、`tests/driver_inventory.rs` 可承接。更新测试在隔离环境核对安装范围、取消、失败和重启。 |
| `.github/ISSUE_TEMPLATE/device-request.yml`、`docs/device-bot.md` | Rust `.github/DEVICE_REQUESTS.md`、`scripts/device-request.mjs`、`DeviceTrial.tsx` 已有申请、分类与本机试测。借鉴原版同号归并、维护者核准的候选草稿、加入真实测量后再转正式。不能仅凭 FF60:0061 判 SONiX。 |
| `PRIVACY.md` | 原版描述手动向其站点发送表单。Rust `docs/privacy.md` 另含 GitHub 草稿、AI 本地客户端、设备库和软件更新、学习数据保留，应继续按自身数据流披露。 |
| `docs/releasing.md`、`msix/README.md` | 原版有签名清单、发布草稿和 Store 专属启动设置。Rust `docs/update.md`、`src/update.rs`、`store/README.md` 使用自己的软件与设备库公钥、镜像和 Store 身份。重点复测签名失败、版本回退、安装前复核和 Store 渠道分离。 |
| `LICENSE`、`installer/THIRD_PARTY_NOTICES.txt` | 原版附 GPLv3 正文、HeadsetControl 4.3.0 与 HaloBattery 来源及说明。Rust `Cargo.toml`、`README.zh-CN.md` 标注 GPL-3.0-or-later。本地包和协议来源按实际使用内容分别核对。 |

## 四、最小验收集

1. 在第 0 秒收到 81% 充电，随后只刷新界面、读缓存、重写快照。第 60 秒仍没有新包时，原测量年龄应为 60 秒。进入旧值状态后不沿用闪电。第 75 秒再收到真实 81%，此时才更新时间。
2. 保持 Apple 经典蓝牙连接，分别在首次读取 5 秒和 60 秒后改变充电状态。检查是否收到通知、是否只更新对应部件。再覆盖桥独占、BLE 补位、两个同型号和断开后晚到的包。
3. 用同一被动监听器重复读取同一帧，再送内容相同的新帧，检查只有后者增加一次采样。另测 Sony 仅有 0x80 充电帧、ARDOR 候选档变化、Audio Gate 忙碌和 Phone Link 文件超龄。
4. 取下设备、保留接收器，随后换同型号设备、换槽、拔出接收器和重新启动。监测、托盘、历史、提醒与 JSON 逐项核对。禁止跨设备续用历史读数或学习状态。
5. 新型号至少核对一次真实变化、一次充放电切换或明确无充电位、一次休眠/断开恢复以及相似接口拒收。抓包、模拟回放、原版实测与 Rust 实机通过分别记录。

### 复核范围

原版目录共有 42 份 Markdown，其中 `docs/` 37 份。上表覆盖全部 Markdown、申请表单、许可证与第三方说明，并核对 YASB 附件和语言模板说明。语言资源、工作流、固件补丁、截图和脚本按非文档资产区分，没有运行固件工具或上传数据。代码为针对上述结论的定点核验，并非对全部驱动逐行证明等价。

```powershell
git -C upstream ls-tree -r --name-only c46ba83
git -C upstream show c46ba83:README.md
git -C upstream show c46ba83:docs/last-known-battery.md
git -C BatteryHub show 76ce83b:src/windows_devices/sessions.rs
git -C BatteryHub show 76ce83b:src/hid/events.rs
git -C BatteryHub ls-tree -r --name-only 76ce83b device-library/rules
```
