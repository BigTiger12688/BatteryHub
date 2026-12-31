# 我的 AI 客户端

<p align="center"><strong>简体中文</strong> · <a href="ai.en.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/ai.html">🌐 在线文档</a></p>

**入口在自定义设备，结果保存在设备库。** 从一个已唤醒的接收器开始。让客户端先检查可读报告，再决定是否观察厂商通信。如果只能证实一只耳机或一支麦克风，就把其余部件标为待验证。退出任务前核对掉线、恢复和充电变化。

![选择要识别的设备](custom-devices.png)

> [!TIP]
> 自定义设备较为复杂，需要抓取设备通讯数据，建议优先使用AI协助您完成

选中接收器，点「自动识别 → 复制提示词」，将提示词交给这台电脑上能运行命令的 AI 客户端。保持 BatteryHub 运行。

在「我的 AI 客户端」查看 USBPcap 状态。复制提示词不启动监听，监听由 AI 按需启动和停止。客户端能反复采集、直接读取报告、分析协议、生成配置和回放验证。无需手动抓包。需要独立对照时，打开厂商电量页或改变一个充电状态。

点击「报告与通信记录」可查看记录。无需另外选择报告或勾选权限，AI 可以自行切换该设备的厂商接口。

可在「设备备注」补充型号、固件或脱敏的协议片段。复制提示词时，备注会保存到本机任务。不要填写私人信息或凭据。

> 请只把任务码交给可信客户端。客户端可读取当前设备的完整厂商报告、通信记录和备注，也可能转发给模型服务商。任务不限时、不限累计调用次数。暂停、断开 AI、结束任务或退出程序会使任务码失效，已发送的数据无法收回。

客户端可直接试读有本次抓包依据的厂商查询。重复出现的命令也可能改变设置，须核实其用途。用新读数核对各部件的电量和充电状态，确认正确再加入监测。

### 怎样采集可对照的读数

客户端先检查授权和已有记录，必要时用 USBPcap 自行监听。请保持接收器连接。厂商工具需要登录或连接设备时，请按提示操作。

如果需要对照，只改变一个条件，例如接上充电线。由客户端采集下一轮并比较变化。百分比、格数和文字状态按设备实际显示核对，不必换算。

如果没有可用记录，客户端应说明是未见收发、只有单向数据，还是收发无法配对。检查厂商软件是否正通过该接收器读取实时电量。仅凭一个数字无法确认字段。

### 厂商没有公开协议时

使用 USBPcap 记录厂商软件与设备之间的查询和回复。客户端可用 `usbCapture` 查看记录并继续监听。

在「自定义设备」或「我的 AI 客户端」查看 USBPcap 状态。若未安装，点「安装 USBPcap」，按向导完成安装，可能需要重启。

USBPcap 可能看到同一接收器的其他通信，无法识别发送程序。BatteryHub 在内存中过滤并丢弃无关事件，不生成通信日志文件。

1. BatteryHub 启动时会请求管理员权限。若无法访问 USBPcap，请从托盘退出 BatteryHub，重新打开并确认 Windows 提示。
2. 客户端先检查授权和已有记录，必要时用 USBPcap 自行监听。请保持接收器连接。厂商工具需要登录或连接设备时，请按提示操作。
3. 如果需要对照，只改变一个条件，例如接上充电线。由客户端采集下一轮并比较变化。百分比、格数和文字状态按设备实际显示核对，不必换算。

详见[观察厂商软件如何查询电量](custom-devices.md#观察厂商软件如何查询电量)。

**对照多种读数**

只在有外部实测依据时，给 capture 或 usbCapture（同步或 action=start）附加 label。例 `L=76% R=3/5 charge=1 level=low mode=status:charging V=3810mV`。限 75 字符，同名同单位，每轮每项一次。AI 标注不构成独立证明。重新 inspect，对比 `live.analysis`（全局报告索引、来源）或 `live.usb.analysis.groups`。occurrence 从 0 开始，只代表顺序。fields 中 matches 是候选数，positions 可能截短。检查大小端、掩码、反向、量程、状态码。多解时改变单一条件，用新一轮排除巧合。电压须有校准依据才能估算。

同一 ID 的主动上报 Input 或同一固定查询的多份 Input，须用互斥的回包前缀区分。例 `A1 ?? 02` 对应 `prefix=[161,0,2]` 和 `prefixMask=[255,0,255]`。掩码可用 0、15、240、255，忽略位填零，至少保留一个完整字节。请求不得使用通配符。

**递增序号查询**。只适用于每次加 1、255 后回到 0 且回复原样带回序号的只读协议。先检查 live.usb.analysis.sequences。AI 提交需要在同一段记录中连续观察三组匹配的请求和回复。识别到递增规律仍需独立核对命令用途。禁止试发、猜测或自动批准。协议不明或需要认证时停止。

query.bytes 用第一组完整请求。query.sequence.offset 是请求序号位置（至少 2），echo 是回包中原样返回序号的位置，须在前缀中标为 ??。报告 ID 的位置为 0。可选的 query.sequence.checksum 含 type（sum8、negSum8 或 xor8）、start 和 offset。计算从 start 到校验字节 offset 之前的值，范围须包含序号，结果取低 8 位。模板校验必须正确。重启后从模板重新计数。

已确认只读的握手可在第一条固定命令设 query.initialize=true，默认每轮等待匹配确认。查看 analysis.dependencies，其中 sourceRequest、request、copies[].sources[].reply 和 replyHeaders 是 [采集序号,事件索引] 线索。核对全部变化字节和 checksumCandidates，不要猜测。query.parameters=[{"report":0,"from":3,"offset":2,"echo":2}] 最多复制 8 字节。report 是前序物理报告编号，from 是字节位置（ID 在 0，from 至少 1），请求目标 offset 至少 2。可选 echo 必须在所有对应回复前缀中设为通配。可选 query.checksum 格式同序号校验，覆盖全部参数。不可混用被动报告。AI 提交要有 USB 观察证据，每个参数在完整轮次中至少有三种不同取值，其中一轮与整个模板一致。回放检查 parameterMismatch。

suggestedSource=observeVendor 建议优先观察厂商通信，不能据此断定必须发送命令。canSample=false 时跳过直接采样，使用 usbCapture 观察厂商通信。每轮核对 analysis.latest.status。empty 时在监听中用厂商软件连接，requestsOnly 核对回包选择，inputOnly 可能是主动上报，unpaired 检查时序。旧配对不能证明本轮成功。

**跨轮会话**。analysis.flows 提供线索。每次连接从握手开始，连续采集多轮。仅在 initialize 上设置 query.sessionPolls（2 至 1024，含首轮），内存仅保留连接和确认回复，电量每轮重新读取。重连、失败、到期后重新握手并重置序号。两轮会话需验证两组独立的连续读数。sequence 和 parameters 可同时使用，写入位置及回显位置分别错开，全部替换后仅用 sequence.checksum 校验。

**条件查询**。query.branch={"report":1,"offset":4,"mask":8,"equals":8,"otherwise":[…]} 表示前序回复对应字节与 mask 按位与后等于 equals 时选 bytes，否则选完整备用模板。两者报告 ID、长度、起始序号相同，至少一个固定命令字节不同。两条路径各验证至少两轮，回放核对续读和分支。

**动态分段**。Input 查询用 query.stream 代替 join。单包变长只填 length、payload 和 minLength。多段时 index、length、count 分别是段号、当段有效数据长度、总段数的字节位置。也可将 count 换成结束标志位置 last 和单比特掩码 lastMask。base 为首段编号 0 或 1，payload 为数据起点，minLength 为合并后最短长度。保留首段头，按段号拼接有效数据。字段放在头部之后、最短长度以内。最多 32 段，合计 256 字节。USB 观察回放用原始记录，手动回放每个 stream 传一份合并结果。不得补齐缺段或拼接不同会话。

分段 Input 回复按逻辑顺序配置完全相同的 query，设 join=true，前缀互斥。首段保留全部字节，后续段去掉 ID 和前缀再追加，字段引用首段编号。到达顺序可变，回放仍按配置顺序传各物理包。跨段多字节字段用独立读数核对大小端。

## 多条查询怎样拼成一次读数？

例如接收器分三次返回电量百分比、另一块电池的格数和两块电池的充电标志。即使报告 ID 相同，BatteryHub 也会按传输类型和命令的完整字节查找重复顺序。开启 USB 观察后，AI 提交多条查询至少需要两轮完整记录。每轮必须在同一段采集的 1400 毫秒内完成。回复冲突、缺包或中间插入其他命令时，该轮不计入证据。试读前仍需核对查询用途和厂商显示的读数。

**用模拟数据试一次。** 在「自定义设备」选择设备，在「设备备注」中只填 `/cycleLab`，复制提示词给自己的 AI 客户端。此时 AI 只能获取模拟任务和指南，无需授权 USB 观察。AI 从随机样本推断配置后，会收到 4 组隐藏测试的评分。通过仅代表能解析这次模拟数据。要分析真实设备，请清空备注后重新开始任务。

**动态协议模拟**。设备备注改为只填 `/dynamicLab`，可测试初始化、动态参数、分段数据和过期回复。只填 `/sessionLab` 可测试跨轮握手复用、序号回绕、条件查询和不定段数。也可向 `cycleLab` 传 `{"mode":"session"}`。三种模拟共用 `cycleLab` 工具。

## 只核对实际使用的部件

为每块电池命名，在状态标注中记录各自的真实读数。每次只改变一个条件，再用另一轮新记录确认。没有独立证据的部件先不要加入。

AI 可以指出还缺哪个部件的证据。如果有公开协议，可在备注中写明报告 ID、字节偏移和状态位定义。模型可先用示例离线演算，再申请试读。请逐个核对部件名、连接状态和在线最低电量。即使最低值一直不变，也要核对其他部件。有关采集、字段顺序和回放方法，见[完整报告抓取](../skills/batteryhub/SKILL.md#完整报告抓取)。

### 如何让 AI 处理需要查询命令的设备

1. 有厂商协议时，核对固件、请求类型、完整字节、回包类型和 ID、长度、固定前缀、等待时间及各部件字段。没有协议时，使用上面的对照记录。开启厂商通信观察后，AI 提交的每条查询都需要至少两次相同的请求和各自匹配的回包。相邻出现不能证明命令的用途。不要把密钥或私有抓包粘贴到备注。
2. AI 可把固定请求写入 `query`，把附加回包列入 `source.reports`。例如电量在主报告、充电状态在第二份报告时，配置中的 `charge.report` 为 `1`。从通信记录回放时只使用同一轮的 `IN` 回包，跳过 `OUT` 命令。也可用公开或合成样本离线核对，尤其要检查单个部件离线、在线 0% 和正在充电。
3. 用 test 反复试读已提交的配置。含 query 且 live.canTestQueries 为 true 时，客户端可直接试读有本次 USB 记录支持的查询。hardwareRead=true 才是新读数。requiresConfirmation 表示需要桌面确认，cached 表示上次结果。用 status 和 audit 复核，用户确认后启用监测。

groups 中 request 和 reply 是 [记录序号,从零开始的事件索引]。constantStart 只表示当前样本相同的开头，不能直接当作前缀。按 next 决定打开设备页、检查接口、重复采样、改变一个状态或独立验证。

## 模型能做什么

| 工具 | 允许的操作 |
| --- | --- |
| `inspect` | 查看型号、部件、报告描述、设备备注、候选规则和已有读数。有完整报告授权时可核对 `live` 的范围与记录。 |
| `sample` | 默认采样只返回筛选后的候选字段。模型不能自行指定参考电量。 |
| `capture` | 只在当前接收方获得授权后读取所选厂商报告的快照，每次 1 到 3 组。不会发送厂商查询命令。 |
| `selectReports` | 用 selectReports 传入 reports 数组，按 inspect.reports 的全局索引选择同一设备同一接口的报告。切换前先结束监听并分析现有数据，切换会清空原接口记录。用相同选择可重新检测 USBPcap。 |
| `exportProfile` | exportProfile 返回目前候选配置的 filename 和 json，可作为 UTF-8 文件保存。不附带任务码、备注或抓包。 |
| `usbCapture` | 仅在 存在 live.usb 时使用 usbCapture。先看 analysis。{} 自适应监听，最长 60 秒，durationMs 可指定 2000 至 60000。action=start 后台启动，status 查看进度，stop 结束并保留数据，analyze 跨轮对比。running 为 false 后查看结果。 |
| `schema` | 查看规则结构、8 位和 16 位电量编码、掩码和每个部件可用的状态位。 |
| `diff` | 按报告位置比对最近两次过滤后的候选值，查看哪些读数发生了变化。 |
| `template` | 按选定部件和已核实的字节位置生成草稿，支持 1 至 8 个任意名称和顺序的部件。跨报告时，`reportIndices` 与 `offsets` 一一对应。 可选的 `fields` 按部件顺序设置格数、状态码、掩码和充电等标志。 |
| `compose` | 将同一接口各报告中独立确认的候选位置与部件名称一一配对，合并为一条规则。 |
| `monitorPolicy` | 用户要求诊断时，用 `{"task":"local:system","diagnostics":true}` 查看已保存的通信统计，不访问设备。按 `diagnostics.devices[].rule` 核对规则。`transport` 只统计该次运行。若有 `transport.stages[]`，分阶段比较活动与空闲时的首次超时占比，说明当前策略和证据局限。用 `rule` 和 `patch.powerPolicy` 生成可导入的副本，保留未指定字段。详见[后台查询与诊断](development.md#节能与本机-ai-诊断)。 |
| `calibration` | 在任务中读取设备校准证据。传入 `profile` 与按时间排列的 `frames` 可离线复算。每帧提供秒级 `time` 与完整报告 `hex`。用 `library` 生成可供核对的设备库配置文件。已监测设备也可执行 `BatteryHub assist calibration offline:VID:PID --json`，将 VID、PID 换成各四位大写十六进制。MCP 使用 `task=offline:VID:PID`。只读本地记录，不访问硬件。共用 ID 可能返回多个电池，按 group 分开核对。 |
| `adaptive` （返回字段） | 没有独立充满或低电信号时，查看 adaptive.bands。raw 和 curve 分别统计每下降一个百分点的秒数和后续预测误差。tests 是预先固定修正后在后续区间上的回测次数。rawMae、curveMae、adjustedMae 仅以区间耗时为参照，不能证明实际容量。plateau 和 tail 是线索，禁止写入 full、low 或 lowAt。先检查 state 和 suggestedSettings。校准选项 validationRuns 为 3–12 次，maxCorrection 为 0–3 个百分点，0 仅观察局部修正，learnEndpoints 控制端点学习。用带 time 和 event 的帧代替 hex 可模拟 sleep 或 offline。对照同一批帧，保留未知字段，不得把个人学习记录写入共享配置。 |
| `replay` | 用 `observed=capture` 或 `observed=usb` 回放本次授权记录，检查 `incompleteReasons` 和读数冲突。也可单独传 `frames` 核对最多 8 组样本。 |
| `cycleLab` | 传 `{}` 取得模拟样本，再传 `{profile}` 评分。不会读写硬件或保存配置。 |
| `audit` | 检查试读部件、读数类型和在线状态。不能证明字段含义。 |
| `validate` | 检查完整规则或候选序号是否符合格式和本次设备范围。候选从 0 开始编号。 |
| `propose` | 附上依据并提交一条候选规则，仍需在本机核对。 |
| `test`  | 用 test 反复试读已提交的配置。含 query 且 live.canTestQueries 为 true 时，客户端可直接试读有本次 USB 记录支持的查询。hardwareRead=true 才是新读数。requiresConfirmation 表示需要桌面确认，cached 表示上次结果。用 status 和 audit 复核，用户确认后启用监测。 |
| `status` | 查看当前进度、试读结果和已授权的抓取记录。 |

USBPcap 提供厂商通信数据，由客户端选择采集时机。复制提示词不会启动监听。usbCapture 的 action=start 采集一轮，action=watch 按窗口连续采集，status 查看进度，stop 结束并保留本轮。停止并等 running=false 后可直接试读。记录在内存中滚动保留，按 seq 追踪新数据，observations 是累计启动数。没有任务倒计时或累计调用额度。空结果可重试，不必重新授权。

复制提示词时，以当前显示语言为准。简体和繁体中文分别使用对应的中文提示词，其余语言统一复制英文。切换语言后请重新复制。
