# BatteryHub 开发与诊断参考

<p align="center"><strong>简体中文</strong> · <a href="development.en.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/development.html">🌐 在线文档</a></p>

**先判断是读数问题还是显示问题。** 设备详情中的「通信与节能」可以区分主动查询、设备上报和缓存。「电量分析」提供原始值、校准值、最终显示及记录导出。快捷键、灵动岛和游戏浮窗共用监测结果。排查单个窗口时，先记录该屏的分辨率、缩放和全屏方式。

![通信记录](energy.png)

[项目首页](../README.zh-CN.md) · [使用帮助](help.md) · [常见问题](faq.md) · [自定义设备](custom-devices.md) · [更新与签名](update.md)

## 命令行

在 `BatteryHub.exe` 所在目录打开 PowerShell。以下示例用模拟数据检查输出格式，去掉 `--demo` 即可扫描真实设备。

```powershell
.\BatteryHub.exe --demo --json | ConvertFrom-Json |
    Where-Object { $_.connected -and -not $_.asleep -and $null -eq $_.cachedAt -and $_.percent -in 0..100 } |
    Select-Object name, via, percent, charging
```

`percent` 的有效范围为 0–100，`-1` 表示没有可靠的百分比。若有 `cachedAt`，其值为上次读数的 Unix 时间戳（秒）。耳机、无线麦克风等设备可在 `batteries` 中提供分项读数，先检查各项的 `online`。详见 [JSON 字段定义](../src/lib.rs)。

| 参数 | 用途 |
| --- | --- |
| `--list`、`--text`、`--json` | 分别输出一次设备列表、单行状态或 JSON 数组。每次选一种格式。 |
| `--watch 60` | 每轮输出一行 JSON 数组，再等待 60 秒。间隔可设 5–3600 秒，默认 60 秒。 |
| `--tray`、`--history`、`--quit` | 分别在托盘启动、打开电量历史或退出监控。用 `--demo --quit` 退出演示实例。 |
| `--help`、`--version` | 查看[命令行参数](../src/main.rs)或当前版本。 |

## 设备没有读数时

1. 唤醒设备，检查连接模式，暂时退出可能独占接收器的厂商软件，运行 `.\BatteryHub.exe --list`。如已设置忽略规则，检查设备的 VID 和 PID。
2. 运行 `.\BatteryHub.exe --trace --list`，在数据目录的 `trace.log` 中查看扫描耗时和设备数量。运行 `.\BatteryHub.exe --dump` 将诊断信息输出到终端并写入 `%TEMP%\BatteryHub-Rust-dump.txt`。这两项排查需要真实设备数据。
3. 对照 [HID 兼容性说明](../src/hid/README.md) 检查 VID:PID、用法页、用法和报告长度。若仍需反馈，运行 `.\BatteryHub.exe --report`，选择只查看本地报告或同时打开 GitHub 反馈草稿。程序不会自动提交，请先检查设备名称和标识。

`--experimental` 可为本次运行开启受限 HID 探测，默认关闭。探测可能唤醒外设或短暂影响音频。

## 电量是怎么得出的

先分清三个值。**原始读数**来自设备报告，可能是百分比、电压或档位。**估算值**来自针对特定硬件验证过的换算曲线。**显示值**经过连续读数确认，供监测界面、托盘、提醒和历史采样使用。抓包和自定义规则试读保留原始证据。

例如，同一只无线鼠标在静置前后分别上报 3,990 mV 和 3,995 mV，原始电量都是 65%，充电标志都为关。按这款硬件的曲线单独换算，结果是 73% 和 74%。连续监测时保持 73%。这说明软件能抑制这次回跳，无法由此证明电芯实际剩余容量恰好为 73%。

### 为什么没有一条通用电压公式

- 负载改变后的端电压会恢复。建立开路电压曲线需要控制静置、温度和充放电历史。[开路电压建模综述](https://www.mdpi.com/1996-1073/15/18/6803) 介绍了这些条件。
- 库仑计量需要初始电量、流过电池的电流、时间和可用容量。[库仑计量误差分析](https://www.mdpi.com/1996-1073/14/14/4074) 讨论了误差如何累积。[电池建模与估算综述](https://www.mdpi.com/1996-1073/16/19/6846) 介绍了卡尔曼滤波等模型方法。只收到一个百分比时，无法据此还原设备内部的电流和电芯参数。
- [TI 电量计技术手册](https://www.ti.com/lit/ug/sluua04d/sluua04d.pdf#page=87) 的 SMOOTH 和 RELAX_JUMP_OK 区分了内部估算与显示平滑。[蓝牙电池服务规范](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/BAS_v1.1/out/en/index-en.html) 允许充电状态未知。因此，缺少充电标志时还要考虑未上报的充电或换电池。

### 每台设备如何学习

[同一个模块](../src/battery.rs)处理所有来源，接收器、蓝牙设备和自定义规则都按设备键和部件名称分别统计。曲线只负责把毫伏换算成候选值。没有匹配的校准数据就沿用驱动读数。算法不会按充电时间生成百分比，也不会根据上涨猜测充电状态。

| 观察项目 | 对显示的影响 |
| --- | --- |
| 有效采样间隔 | 用最近最多 17 个间隔的中位数调整确认时间。至少需要 5 个间隔。轮询型设备测得的是客户端采样节奏 |
| 非充电时常见下降幅度 | 至少观察 4 次后估计步长。刚回弹又落回原位的变化不计作正常下降 |
| 回弹、唤醒、接电、拔线 | 分开统计。频繁的小幅回弹需要更长时间确认，拔线后立即更新充电标志 |
| 同一电量下的电压波动 | 用于识别插线时的电压突升。出现较大突升时先显示充电状态，等待后续读数确认涨幅 |
| 多部件 | 分别确认后再汇总。低电部件下线时，剩余部件可立即成为主读数 |

同一秒重复采样、缓存回放、休眠和无效读数不增加学习样本。明确的低电上报直接采用。只有换算结果下降而原始读数未变时，可等待下一份报告验证电压下陷。暂时升高通常需要至少 3 个不同秒的读数。明显上升的确认窗口为 10 到 30 秒，微小变化通常为 2 到 10 分钟，已有明确充电周期或正常状态时可达 20 分钟。确认后采用这段时间内实际观察到的最低候选。时间只用于等待，低频设备要等到下一份有效读数。确认断开或连续 30 分钟没有读数后重新取基准。

### 在本机核对

开启历史记录后，桌面客户端将学习统计和最近最多 32 个变化事件保存在本机的 `battery-study.json`。常规写入间隔约两分钟，正常退出时也会保存。关闭历史记录会清除这个文件，当前运行期间仍能在内存里学习。清除历史时会清除相应设备的学习记录。报告可能含本机设备标识，分享前请检查。

```powershell
$study = .\BatteryHub.exe --battery-study | ConvertFrom-Json
$study.batteries | Select-Object device,part,samples,medianSampleSec,medianDrop,nonCharging
$study.batteries[0].recent | Format-Table time,raw,mv,charging,candidate,display,reason
```

`raw` 是驱动解码的值。仅上报电压的设备可能已在驱动中换算，档位和状态使用排序值，需结合 `scale` 查看。`candidate` 是本轮候选，`display` 是最终读数。`nonCharging` 对比未观察到充电标志时三者各自的上涨次数。空的中位数表示观察不足。用 `cargo test --locked --lib battery::` 复核回放与长序列测试。验证绝对容量仍需独立电量计和完整充放电数据。

设备库维护者可参考[电量参数说明](../device-library/POWER.md)。内置校准表来自已有驱动及其参考实现，具体硬件需要单独实测。

## 编辑与验证设备库规则

打开 **设备库 → 编辑**，展开「电量报告」。修改前先导出原配置，记录设备在正常使用、充电和断开时的读数。改动只作用于选中的规则，可以恢复默认值。导入外部配置时，请核对硬件标识、接口和发送内容。相同的 VID/PID 可能对应不同固件。

| 要核对的内容 | 在配置中查看 |
| --- | --- |
| 接口与应答格式 | 对照用法页、用法、接口号、报告长度和报告 ID。简单请求和应答布局保存在同一文件的 `templates` 中。 |
| 握手与动态请求 | 展开 `config.flows`。步骤从 0 开始编号，条件可以引用先前的回复。`copy` 按顺序指定来源步骤、回复偏移、写入偏移和字节数。跳过的步骤保留空位。[多步 HID 示例](../device-library/rules/2DC8-6012.json) |
| 协商与回退 | [音频示例](../device-library/rules/sony.json)用首个匹配的回复长度选择分支。优先使用设备返回的能力列表，缺少能力列表时按配置的顺序尝试。界面中的 `XX` 是运行时填入的参数。 |
| 多部件读数 | `fields` 定义取值、掩码、换算和充电条件。音频解码器把左耳、右耳、充电盒依次转换为三对电量与充电标志，缺失值用 255 表示。这里的偏移指解码后的报告，不能直接套用到 USB 原始数据上。 |

每个[设备文件](../device-library/rules/)独立随程序分发。Windows 直接提供电量时无需构造查询包。Rust 负责访问设备、收发、拆帧、校验和执行规则。全新的传输或帧编码仍需增加对应的底层能力。

运行 `cargo test --locked --lib individual_files_import_without_a_protocol_directory` 检查每份文件能否导出并重新导入。随后在真实设备上核对查询是否生效、插拔充电线后状态是否变化、断开时是否保留上次读数。

### 节能与本机 AI 诊断

[空闲调度](../src/idle.rs)只调整查询时机。设备库和个人规则都接受顶层字段 `"powerPolicy":{"mode":"adaptive","idleIntervalSec":30}`。模式支持 `adaptive`、`fixed` 和 `normal`，空闲间隔范围为 3 到 120 秒。连续 300 秒无输入后，定时接收器和自定义主动查询独立计算间隔。常规扫描取在线设备最短的需求间隔，任何策略均保留更长的原间隔。纯被动 Input 和依赖会话的自定义规则维持原频率。部分键鼠静置约 60 秒后可暂停额外查询。

自适应模式要求最近有 5 次连续的独立上报，每次间隔不超过 60 秒。稳定 15 分钟且至少 10 次有效复测后，空闲间隔可加倍。稳定 1 小时且至少 20 次复测后，可增至四倍。上限 120 秒。充电、接近低电阈值、读数刚变化或待复核时优先保留正常检查。只能主动查询的设备仍需等下一轮读取才能发现新状态。

后台 HID 和蓝牙查询还接受以下可选字段。完整的 `powerPolicy` 仍需 `mode` 和 `idleIntervalSec`。旧文件沿用默认值，导出时省略以下等于默认值的字段。

| 字段 | 默认值 | 用途 |
| --- | --- | --- |
| `interaction` | `normal` | `normal` 按原计划查询。`gentle` 在持续输入时短暂推迟非必要查询。`passive` 暂停后台主动查询，继续接收上报。仅靠查询获取电量的设备可能停止更新。 |
| `maxDeferralMs` | 1200 | 低干扰模式下，持续输入最多推迟 100–3000 毫秒。 |
| `backoffSec` | 15 | 连续失败时最多额外等待 0–120 秒。0 关闭退避。手动和紧急检查跳过这项延迟。 |
| `chargeWatch` | `auto` | 在 `mode=adaptive` 下，`auto` 允许原生无线监听单独更新已确认的充电状态，不因此发包。开启自适应轮询后，共享接收器可依据队列中的可信提示在原有查询预算内提前复查。休眠、繁忙输入、游戏保护和被动模式仍优先。`scheduled` 忽略单独的充电提示，不据此更新状态或提前查询。两种模式都接收校验通过的完整上报和查询回复，保留正常调度。 |

充电提示本身不能确认新电量。没有支持的监听通道时，可能要等下次读取才能发现变化。可用 `monitorPolicy` 查看拟议更改 `{"task":"local:system","rule":"<id>","patch":{"powerPolicy":{"chargeWatch":"scheduled"}}}`，其他字段保持原值。改回 `auto` 后，导出时省略此字段。

无线规则的 `config.wireless.routes[].link.frame.charging` 仅用于已证实的独立充电位，不能复用在线位。缺少证据时保留空数组。该映射只更新状态，不刷新电量样本或采样时间。设备库规则显式写入 `chargeWatch` 或在任一路径设置非空链路充电条件时，修订脚本都会声明 `power.chargeWatch` 版本 1，并在有可用旧版时为旧客户端保留回退版本。

以下选项只影响支持相应操作的 HID 读取。活动调度与重试时序分别控制。

| 字段 | 默认值 | 用途 |
| --- | --- | --- |
| `preferActivity` | `true` | 开启自适应轮询且 `mode=adaptive` 时，根据无线键鼠自身的输入记录减少空闲时的非紧急查询。保留被动监听，不增加探测。 |
| `retryMode` | `adaptive` | `configured` 关闭自动学习，保留显式时序设置。手动、紧急和游戏保护期间不做自动试验。 |
| `firstReplyExtraMs` | 0 | 在同一条可重试的电量命令中，从第二次等待调拨 0–1000 毫秒给首次回复。总时限不变，单次查询、手动、紧急及游戏保护读取不延长。0 在 `adaptive` 下允许自动调整，在 `configured` 下保持原时序。 |
| `lateReplyMs` | 125 | 重发前等待匹配回复的基础上限为 0–500 毫秒。若要完全关闭额外等候，把这一项和 `firstReplyExtraMs` 都设为 0。 |
| `commandGapMs` | 0 | 确认接收器目录后或个人规则确认上一步回复后，间隔 0–250 毫秒再发送下一条命令。0 由模式决定。实际间隔仍受原有时限约束。 |

`preferActivity` 要求能把输入唯一对应到设备。常规扫描只对已有休眠证据或多次重试后才读到电量的无线键鼠暂缓查询，自然输入可触发复查。自定义轮询只对读数稳定、主动读取且无需维持会话的无线键鼠延长间隔。定时接收器仍按自己的时钟复查。没有输入不能证明休眠，输入也不能确认电量。

输入避让只使用本轮剩余的时间。常规 HID 扫描共用最多 3 秒的避让时间。个人规则与设备库共用的 1750 毫秒查询窗口会为握手、写入和回复预留 1500 毫秒。遇到多部件接收器时，如果几个部件必须共用同一条请求，只要仍有部件需要查询，接收器就可能继续返回整个数据帧。需要完全停止此类查询时，请在共享规则中暂停。

在 Windows 上，可以用 `python scripts/test-window-memory.py target/release/BatteryHub.exe --idle` 检查托盘启动、隐藏回收、重新激活及屏幕外恢复。脚本依赖 psutil，使用独立的演示窗口。请比较进程树的私有字节，直接相加工作集会重复计入共享页面。

设备详情里的本机设置可跟随规则、为 HID 额外启用低干扰或暂停主动查询。规则已暂停时需修改规则才能恢复。设备设置不随规则导出。Windows 会话的 `patch.retry` 控制会话重试，独立于 HID 退避。 蓝牙暂停覆盖 RFCOMM、AAP 和 GATT 主动查询，保留 BLE 广播与仍有效的通知会话。需要先发起查询的会话在暂停时不会重建。系统属性、串口和手柄系统接口不受这一开关控制。

[通信统计](../src/energy.rs)按设备记录近 24 小时的 5 分钟汇总和近 30 天的逐日放电统计。仅有时间相关性时标记可能唤醒，不推断耗电因果关系。完整通信内容、输入事件和学习中的原始样本不会写入该统计文件。用 `monitorPolicy` 的 `diagnostics:true` 读取最近一次保存的汇总，或传入 `rule` 与 `patch.powerPolicy` 生成可导入的规则。

diagnostics.devices[].screen 仅统计该次运行。quietQueries 是可单独归因的空闲查询次数，inputMatches 是时间相近的系统空闲计时重置次数，无法据此确认输入来源。pausedCycles 记录调度暂停轮次，不能换算为发包量。deferred 记录设备级推迟次数。lastReason 可能是 locked、displayOff、disconnected（Windows 会话断开）、suspend 或 inputCorrelation。firstLiveMs 为恢复后首次有效读数耗时，空值表示尚无测量。不能由暂停推断离线或电量，不要用探测绕开暂停。

用 [MCP 工具](../src/windows_devices/policy.rs) `monitorPolicy` 先列出规则和已保存的统计。若有 `diagnostics.devices[].transport`，其中的 `sends`、`retries`、`failures`、`slow`、`deferred` 和 `conflicts` 只累计保存时该次运行的操作。`lastDurationMs` 是上次耗时，`backoffMs` 是当时剩余的退避时间。`paused` 和 `interaction` 可与规则的 `current.powerPolicy` 对照。缺失表示未计量，发送调用无法证明设备成功接收。

若有 `transport.stages[]`，按 `stage` 分开看目录查询（`directory`）、电量查询（`measurement`）和其他命令（`other`）。先用 `firstTimeouts / firstAttempts` 查看首次等待的超时占比，再比较 `activeTimeouts / activeAttempts` 和 `idleTimeouts / idleAttempts`。无法归因的输入不分组，分母为 0 表示没有可比较的样本。时间相关性不足以确定超时原因。

重发前采纳的迟到回复可以同时计入 `firstTimeouts` 和 `firstResponses`。`lastFirstResponseMs` 是最近一次重发前收到匹配回复的耗时。阶段中的 `firstReplyExtraMs` 是上次实际从第二次等待调给首次等待的毫秒数，可能小于规则设置。`gapMs` 是最近的命令间隔，`trial` 标记该次命令是否试用了新的等待时间或命令间隔，`rollbacks` 记录累计回退次数。

每行都是独立请求。第二行只修改指定字段并保留其余设置，可将 `rule` 换成已安装的设备库 ID 或 `custom:<id>`。最后两行仅用于 Windows 会话。请先确认规则已启用且支持相应操作，避免在监测时循环试读。

```jsonl
{"task":"local:system","diagnostics":true}
{"task":"local:system","rule":"3434:D030","patch":{"powerPolicy":{"interaction":"gentle","maxDeferralMs":900,"backoffSec":20}}}
{"task":"local:system","rule":"apple","patch":{"listen":true,"freshnessSec":10}}
{"task":"local:system","rule":"apple","probe":true}
```

将返回的 `json` 按 `filename` 保存，按规则来源导入设备库或自定义设备，核对后保存。生成文件不会启用规则，试读也不会执行尚未导入的配置。接口存在只能说明 Windows 能枚举它。按部件核对 `source`、`step`、`at` 和独立的 `statusSource`、`statusAt`。时间为 Unix 秒，步长不代表测量误差。

## 驱动索引

四份清单按[上游固定版本](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/src/drivers)的 **143 个驱动源文件**整理。每行列出上游文件名、从仓库根目录起算的 Rust 路径、移植状态与实现范围。兼容性还取决于产品批次、接口和固件。

| 对照表 | 源文件数 | 主要内容 |
| --- | ---: | --- |
| [输入设备](driver-input.tsv) | 71 | 鼠标、键盘、复合接收器、自动识别 |
| [音频与手柄](driver-audio.tsv) | 51 | 耳机、游戏手柄、厂商专用协议 |
| [蓝牙与系统接口](driver-bt.tsv) | 20 | 蓝牙、串口、系统电池、手机连接 |
| [外部辅助程序](driver-helper.tsv) | 1 | HeadsetControl 只读电量查询 |

[AirPods 和 Beats](help.md#airpods-和-beats-电量) 的 BLE 广播按 10% 分档。经典蓝牙连接后，BatteryHub 自动查找本机已有的 NTPodsAAP、PodPilotAap 或 MagicAAP 接口，收到有效的 AAP 电量通知时可显示 1% 步长。未找到驱动、通道忙或读取失败时，仍可采用匹配的广播。详见 [Windows 桥接驱动、签名与分发调研](airpods-aap.md)。

使用可选的 HeadsetControl 时，将环境变量 `BATTERYHUB_HEADSETCONTROL` 设为可信的本机 `headsetcontrol.exe` 绝对路径并重启 BatteryHub。新增 USB HID 规则可参考 [Feature 示例](custom-device.example.json) 和 [Input 示例](custom-device.input.json)。内置协议示例见 [LARK A2 报告格式与测试](lark-a2.md)。

### 设备读取依赖

[设备库](../device-library/rules)中的“驱动”通常指 BatteryHub 内部的协议读取代码。按 JSON 文件统计，本次核对 2,960 份规则，包含 27 份 Windows 规则、33 条系统读取流程，覆盖下表全部 11 种 `config.flows[].system.transport`。同一规则可以对应多个产品或多条流程。读取依赖见下表，新增规则的型号、协议来源和回放结果见[设备申请对照](audits/wdbm-issues-20261229/README.md)。[接口对照和搜索索引](audits/device-coverage-20261229/README.md)列出各批次的编号、品牌线索和报文回放方法。

| 读取方式 | 前提与检查方法 |
| --- | --- |
| [常规 HID 与接收器](../src/hid/README.md) | 其余 2,933 份规则包括厂商协议和型号映射。检查 [Windows HID 接口](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/hid-transports)、接收器、VID/PID 和固件。部分 Keychron 键盘需固件响应电量查询，VGN 规则直接解析设备报告。 |
| [`hidUsage`、`batteryClass`](../src/windows_devices/generic.rs) | 使用系统 HID 电量字段或电池类接口。电池类规则只匹配 QCY H3 Pro（3654:4A55）。 |
| [`bluetooth`](../src/windows_devices/bluetooth.rs) | Windows 蓝牙设备属性和[可匹配的广播](../src/windows_devices/earbuds.rs)。先配对并检查系统是否有百分比。 |
| [`rfcomm`](../src/windows_devices/rfcomm.rs) | Galaxy Buds、华为、摩托罗拉、Nothing、Sony、Soundcore、Marshall 和 beyerdynamic 的对应型号需要已连接且通过认证的经典蓝牙及相应服务。Marshall 还读取 BLE 电量。[Windows 蓝牙套接字](https://learn.microsoft.com/en-us/windows/win32/bluetooth/bluetooth-and-socket)无需 AAP 桥。 |
| [`gatt`、`batteryService`](../src/windows_devices/gatt.rs) | Windows BLE 服务。GameSir Cyclone Pro 需配对。G8+ 可使用已配对服务，或在唯一匹配的经典蓝牙主机在线且广播目标唯一时访问未配对服务。JBL Flip 7 和 Charge 6 需型号及地址匹配。Armor X Pro 需 045E:0B12 接收器和唯一广播目标。 |
| [`gamingInput`、`xInput`](../src/windows_devices/controllers.rs) | Windows 手柄接口。系统只给出高低档位时无法获得逐百分比读数。 |
| [`serial`](../src/windows_devices/atk_serial.rs) | 需要未被占用的虚拟 COM 口。ATK N9 Pro（373B:11CA、11CB）、N9 Ultra（373B:1203、1204）、Fuxi-H6 等（3206:0861、0871、0881）、Sony INZONE H7/H9（054C:0E53）、Razer Kraken V3 Pro（1532:052C）。Razer 另需 HID，Synapse 运行时跳过。符合条件的 USB CDC 设备可用 [Windows 串口驱动](https://learn.microsoft.com/en-us/windows-hardware/drivers/usbcon/usb-driver-installation-based-on-compatible-ids)，其他设备依厂商要求。 |
| [`adaptiveCard`](../src/windows_devices/phonelink.rs) | 依赖“手机连接”生成的本地开始菜单卡片。目前识别英文或日文的已连接格式。文件超过三小时未更新时标记为休眠。 |
| [`accessory`](airpods-aap.md) | 只有 AAP 增强读取需要额外桥接驱动。Apple 的 10% 广播无需该驱动。 |
| [HeadsetControl](../src/headset.rs)、[USBPcap](../src/hid/custom/assistant/capture/transport.rs) | 前者为可选耳机读取程序，后者为 USB 抓包驱动。常规读取无需 USBPcap。 |
| 未知设备或新固件 | 先核对接口和厂商支持情况。没有有效回复时，不能据此认定缺驱动或推算电量。 |

[通知监听](../src/hid/flow_windows.rs)由 `system.polling.listen` 控制。内置规则中仅 Apple 默认开启。可选范围包括 AAP、GATT，以及 RFCOMM 的 `framed` 和 `scaled` 被动通道。关闭后仍可能定时查询。[会话管理](../src/windows_devices/sessions.rs)按规则控制读取间隔、失败重试和缓存期限。`freshnessSec` 用于同一部件不同步长的读数竞争，独立于缓存期限。详见[耗电与关闭方法](help.md#监听会更耗电吗)。

## 本地数据与隐私

安装版与便携版共用 `%LOCALAPPDATA%\BatteryHub-Rust\`，也可从「设置 → 关于」打开。卸载后保留个人配置与历史。

| 文件或目录 | 内容 |
| --- | --- |
| `settings.json`、`known.json`、`history.json` | 监控偏好、已知设备、电量历史 |
| `runtime-learning.json` | 每块电池的长期耗电摘要、充电习惯及预测回测统计 |
| `status.json` | 桌面监控提供给本地状态栏的快照，正常退出时移除 |
| `profiles.json`、`pending-device.json` | 自定义设备规则、可恢复的接入草稿 |
| `checks.json`、`updates\` | 更新检查记录、软件预下载和设备库缓存 |
| `lang\` | [本地翻译包](../src/lang/README.md) |

### 我的 AI 客户端

选中接收器，点「自动识别 → 复制提示词」，将提示词交给这台电脑上能运行命令的 AI 客户端。保持 BatteryHub 运行。

请只把任务码交给可信客户端。客户端可读取当前设备的完整厂商报告、通信记录和备注，也可能转发给模型服务商。任务不限时、不限累计调用次数。暂停、断开 AI、结束任务或退出程序会使任务码失效，已发送的数据无法收回。

## 从源码构建

目标平台为 **Windows x64**。后台与命令行使用 Rust，桌面端采用 Tauri 2、React 19、TypeScript、HeroUI v3 和 Tailwind CSS 4。按 [Tauri Windows 环境说明](https://v2.tauri.app/start/prerequisites/) 安装 Visual Studio C++ Build Tools、Windows SDK、WebView2 运行时和稳定版 Rust MSVC 工具链。建议使用与 CI 一致的 Node.js 22.x（至少 22.12）及 npm。

在仓库根目录运行以下命令。rustup 会按照 `rust-toolchain.toml` 安装与 CI 相同的 Rust、Clippy 和 rustfmt，其他项目的默认版本不变。修改前端后，先重新生成 `frontend/dist`，再用 Cargo 构建嵌入前端资源的程序。

```powershell
rustup toolchain install --no-self-update
rustc --version
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
.\target\release\BatteryHub.exe --demo --json | ConvertFrom-Json
```

需要安装包时，另装 PowerShell 7 和 NSIS 3，执行 `pwsh -File .\scripts\package.ps1`。[打包脚本](../scripts/package.ps1) 会完成构建、测试和演示 JSON 自检，在 `dist\` 生成便携 ZIP、安装程序和对应的 SHA-256 校验文件。默认不执行 Windows 代码签名。[GitHub Actions](../.github/workflows/build.yml) 使用同一脚本，产物名为 `BatteryHub-Windows-x64`。

### 核对提交和便携版

暂存本次要提交的文件后，在仓库根目录运行 `node scripts/integration-check.mjs`。当前工作区仍有未暂存或未跟踪的文件时，检查会返回失败。请逐项确认范围，尤其留意只暂存了一部分的文件。其他工作区有改动时只提示，不会自动添加或修改任何文件。

下载 Actions 的 `BatteryHub-Windows-x64` 产物，将内部的普通 ZIP 解压到单独目录。在对应提交的仓库根目录执行以下命令，核对提交、Git 文件树、普通 ZIP 和解压后的主程序。示例将下载的产物放在 `dist`，将普通 ZIP 解压到 `trial`。

```powershell
node scripts/integration-check.mjs --verify dist trial/BatteryHub.exe
```

校验清单 `integration.json` 仅随 Actions 构建产物提供。请从本仓库对应的工作流下载，校验清单不能代替数字签名。

## 设备生命周期模拟测试

在 Windows 上从仓库根目录运行 `cargo test --locked --lib lifecycle:: -- --nocapture`。模拟器使用虚拟时间和合成报告，运行实际的监测、调度、个人规则和历史处理逻辑。测试不会向外设发送查询，重启测试使用单独的临时目录。

- 默认运行事件组合、固定缺陷复现、一天的接收器调度，以及 48 组各 96 步的随机序列。
- 电量和充电状态可能分别来自不同时间。测试把 4 份交错报告按全部 24 种顺序交付，每份可经完整扫描或实时通知到达。共 384 种组合，每一步都用独立计算的最新电量、充电状态及采样时间核对，并检查其他设备的时间没有被刷新。
- 可单独运行 `cargo test --locked --lib independent_clocks_match_reference`。失败时输出报告顺序、路径和出错步骤。路径从最低位开始读，0 表示完整扫描，1 表示实时通知。
- 随机测试的错误信息包含种子、出错步骤和缩减后的事件序列。使用同一提交和种子复现，步数至少要覆盖出错步骤，步骤从 0 开始。
- 默认使用均匀混合的事件序列。设置 `BH_LIFECYCLE_PROFILE` 后，大约三分之二的事件从指定场景抽取，其余仍从全部事件中抽取。测试同时覆盖常规扫描、独立定时接收器和个人规则。复现时请保留场景编号，省略或设为 0 可重放原有种子序列。

| 编号 | 重点场景 | 编号 | 重点场景 |
| --- | --- | --- | --- |
| 1 | 离线、查询延期与有效回包同时出现 | 6 | 跨来源误投、重复和延迟回包 |
| 2 | 静默、休眠和输入唤醒 | 7 | 删除设备、换机后旧回包到达 |
| 3 | 初始零值、充电与独立上报 | 8 | 档位电量、系统缓存和乱序 |
| 4 | 多部件缺报、顺序调整和仅充电盒在线 | 9 | 清除历史、隐藏设备和重置学习 |
| 5 | 插拔充电线、充满和缺少新电量 | 10 | 换机、旧回包和输入事件交错 |

- 下面的 PowerShell 示例复现种子 584。扩大检查时，设起始种子为 0、组数为 8192、步数为 256，即可顺序运行 2,097,152 个随机事件。

```powershell
$env:BH_LIFECYCLE_PROFILE = '0'
$env:BH_LIFECYCLE_SEED = '584'
$env:BH_LIFECYCLE_RUNS = '1'
$env:BH_LIFECYCLE_STEPS = '256'
cargo test --locked --lib monitor::lifecycle::generated_sequences -- --nocapture
Remove-Item Env:BH_LIFECYCLE_PROFILE, Env:BH_LIFECYCLE_SEED, Env:BH_LIFECYCLE_RUNS, Env:BH_LIFECYCLE_STEPS
```

调度计数表示允许发起查询的次数。实际 USB 传输、无线电耗电和固件响应仍需实机验证。
