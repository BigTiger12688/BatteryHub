// Exact messages from the desktop, assistant, AI provider, device rules and updater.
// Device names, model output and arbitrary diagnostic text are not translation keys.
export const runtimeLabels: Record<string, string> = {
  "此接口不支持直接采样，请授权观察厂商通信。": "Direct sampling is unavailable. Authorize vendor traffic observation to capture reports.",
  "请采集完整会话并验证续读、递增序号及每条条件分支，每条分支至少出现两次。": "Capture complete sessions. Verify continuation, counters and at least two polls for each branch.",
  "会话轮数须为 2 至 1024 且只能配置在初始化握手上": "Set 2–1024 polls on the initialization command only.",
  "动态分段需要独立的 Input 查询和有效的序号、长度及结束标记": "Use a separate Input query with valid index, length and termination fields.",
  "条件分支须读取前序回复，备选查询需保留报告 ID、长度和序号起点，并至少改变一个固定命令字节": "Use an earlier reply and an alternate command with the same report ID, length and counter seed but at least one different fixed command byte.",
  "动态参数需要至少三组不同取值的完整通信，并包含与模板一致的一轮。": "Capture three distinct values per parameter in complete cycles, including a full template match.",
  "动态参数只能引用前序回复，不能修改报告 ID、命令字或重复写入同一位置": "Copy from earlier replies only. Keep the report ID and command fixed and use unique parameter offsets.",
  "动态校验必须覆盖所有参数并匹配查询模板": "The checksum must cover all parameters and match the query template.",
  "动态查询的每一步均需配置查询命令": "Each step of a dynamic poll requires a query.",
  "初始化握手必须是第一条独立查询且仅有一份回复": "Initialization requires a single response to the first fixed query.",
  "分段合并至少需要两份可区分的回复": "Configure at least two distinct fragments.",
  "仅 Input 回复可按分段合并": "Only Input reports can be joined.",
  "当前任务仅允许模拟测试。": "This task only allows simulation.",
  "请先抓到至少两轮顺序一致、回包完整的连续查询，单轮不超过 1400 毫秒。": "Capture two complete cycles in the same order, each within 1400 ms.",
  "序号偏移至少为 2，回显位置须为通配字节，校验值须与模板一致": "Use a counter offset of at least 2 and a wildcard echo byte. Check the template checksum.",
  "递增序号查询需在同一轮中连续抓到三组匹配的请求和回显。": "Capture three consecutive requests with matching counter echoes in one trace.",
  "设备备注不能超过 12,000 个字符，请精简后重试。": "Shorten the notes to 12,000 characters or fewer.",
  "设备备注格式错误": "Invalid device notes.",
  "各部件需要来自同一设备的同一接口": "All parts must belong to one HID collection on the same device.",
  "请按配置顺序提供 1 至 8 份报告": "Provide 1–8 reports in profile order.",
  "该设备已由标准电量接口管理": "This device already uses the standard battery interface.",
  "请在桌面核对并确认当前厂商查询指令": "Review and approve the current vendor command in the desktop app.",
  "报告长度、ID 或用途与设备声明不符，已停止读取": "Reading stopped. The report length, ID or usage does not match the HID descriptor.",
  "报告列表需要按部件顺序填写，并以主报告开头": "List reports in part order, starting with the primary report.",
  "同一接口最多组合 8 份报告，多报告需使用部件列表": "Use up to 8 reports per HID collection. Multiple reports require a list of parts.",
  "前缀掩码须与前缀等长，至少保留一个完整字节，忽略的位须填零": "Match the prefix length, keep one complete byte and zero all ignored bits.",
  "查询需指定包含 ID 的 2 至 256 字节、100 至 1000 毫秒超时和非空回包前缀": "Include 2–256 bytes with the report ID, a timeout of 100–1000 ms and a reply prefix.",
  "同一查询的超时必须一致": "Set the same timeout for identical queries.",
  "一轮查询的累计等待时间不能超过 1400 毫秒": "Total wait time per round cannot exceed 1400 ms.",
  "共享读取需使用内置驱动的报告类型和轮询间隔": "Use the same report type and polling interval as the built-in driver.",
  "无法区分重复报告，请检查报告 ID、查询和回包前缀": "Duplicate reports. Check the report ID, query and reply prefix.",
  "查询的报告 ID、长度或用途不符合设备声明": "The query ID, length or usage does not match the HID descriptor.",
  "无法读取查询回包": "Cannot read the query reply.",
  "无法打开查询接口": "Cannot open the query interface.",
  "无法发送 Output 查询": "Cannot send the Output query.",
  "无法发送 Feature 查询": "Cannot send the Feature query.",
  "未完整发送查询": "The query was only partially sent.",
  "请先在桌面核对并授权当前配置的厂商查询": "Review and allow this profile’s vendor queries in the desktop app first.",
  "每个部件至少两次不同参考电量，在同一接口中分别找到唯一字段": "Each part matched a unique field in the same HID collection at two or more different levels.",
  "无法显示通知示例，请重新打开设置。": "Cannot show a sample alert. Reopen Settings to try again.",
  "部件数量应为 1 至 8 个": "Add one to eight parts.",
  "部件名称需为 1 至 24 个字符，不能含控制字符或重复": "Use unique names of 1–24 characters with no control characters.",
  "请在单电量字段和多部件列表中选择一种": "Choose either a single level or a list of parts.",
  "电量格数须为 1 至 100 格": "Use between 1 and 100 bars.",
  "状态映射不能反向计算": "State codes cannot use an inverted range.",
  "状态映射须包含 1 至 32 个状态码": "Map 1 to 32 state codes.",
  "独立状态码不能与在线、充电或充满标志同时配置": "Use either a status code or separate online, charging and full flags.",
  "状态码掩码需为非零连续位": "Use a nonzero mask with consecutive bits for status codes.",
  "状态码须在量程内且不能重复": "Keep codes within the range and use each code only once.",
  "仅状态模式可配置状态码": "Only the state mode accepts a code map.",
  "状态掩码只能包含一位": "A status mask can contain only one bit.",
  "电量或状态位超出报告范围、占用前缀或与其他字段重叠": "A battery or status field is outside the report or overlaps the header or another field.",
  "没有有效的在线部件读数，请唤醒设备后重试": "No valid live reading. Wake the device and try again.",
  "部件电量或状态已变化，请重新试读后确认": "A battery level or status changed. Test again before confirming.",
  "请选择设备部件": "Select a part.",
  "字段引用了不存在的报告": "A field references a missing report.",
  "多份报告请使用 batteries 指定每个部件的电量和状态": "Use batteries for each part’s level and status when combining reports.",
  "每份报告必须至少提供一个电量或状态字段": "Each report must supply at least one level or status field.",
  "本次收到的报告数量与配置不符": "The number of reports does not match the profile.",
  "请输入 1 至 32 组十六进制报告": "Enter 1 to 32 sets of hex reports.",
  "设备部件与本次比对不一致": "The selected parts differ from this comparison.",
  "多部件请分别比对参考电量": "Compare each part with its own reference level.",
  "未知的示例设备": "Unknown sample device.",
  "请输入 1 至 32 份十六进制报告": "Provide 1 to 32 hex reports.",
  "未能恢复测试设备": "Unable to reload the sample device.",
  "试读前不应允许启用": "Activation must require a successful test.",
  "回放电量与预期不符。{e}": "Unexpected replay result. {e}",
  "无法识别 Windows 启动应用状态": "Cannot read the Windows startup status.",
  "无法识别启动项": "Cannot read the startup entry.",
  "无法识别程序路径": "Cannot read the application path.",
  "请在 Windows 启动应用中管理此项": "Manage this entry in Windows Startup apps.",
  "程序路径过长，无法设置开机启动": "The application path is too long for Windows startup.",
  "启动项已更改，请刷新后重试": "The startup entry changed. Refresh and try again.",
  "设备记录过大，无法暂存": "This device record is too large to save for later.",
  "设备接口已变化或存在同型号设备，请重新选择。":
    "The device interface changed or another device of the same model is connected. Select the device again.",
  "没有可比对的报告": "No reports are available for comparison.",
  "未匹配到参考电量，暂时无法确定读取位置。":
    "No fields matched the reference level. The battery field is still unknown.",
  "已比对 {percent}% 的参考读数": "Compared with a reference reading of {percent}%.",
  "本机找到 {n} 个候选字段，尚未确认电量":
    "Local scan · Candidate fields {n} · Battery level unconfirmed",
  "候选字段不存在": "The selected candidate field no longer exists.",
  "该规则超出本次授权的设备或接口": "This rule targets a device or interface outside the scope of this task.",
  "请给出具体的协议或比对依据": "Specify the protocol details or comparison results that support this rule.",
  "已校验候选规则，等待实机试读": "The proposed rule passed validation. Test it on the device next.",
  "请先抓到至少两次相同查询及对应回包，再提交厂商查询。": "Capture the same query and its matching reply at least twice before proposing a vendor query.",
  "USBPcap 安装包校验失败。": "USBPcap installer verification failed.",
  "无法启动 USBPcap 安装程序。": "Could not launch the USBPcap installer.",
  "已取消 USBPcap 安装。": "USBPcap installation canceled.",
  "USBPcap 安装程序正在运行。": "The USBPcap installer is already running.",
  "USBPcap 数据格式无效，请重新抓取。": "USBPcap returned invalid data. Try capturing again.",
  "无法唯一确认所选 USB HID 接口。": "The selected USB HID interface could not be uniquely identified.",
  "USB 抓取范围无效，请重新选择报告。": "The USB capture scope is invalid. Select the reports again.",
  "未检测到 USBPcap 驱动。": "The USBPcap driver was not detected.",
  "USBPcap 需要管理员权限。": "USBPcap requires administrator privileges.",
  "USBPcap 正在使用或无法打开。": "USBPcap is in use or could not be opened.",
  "无法唯一定位 USB 设备或设备连接已变化。": "The USB device could not be uniquely identified or its connection changed.",
  "USBPcap 读取失败，请检查驱动。": "USBPcap could not read traffic. Check the driver.",
  "USB 采集已取消。": "USB capture canceled.",
  "USB 数据量过大，请缩短采集时间。": "Too much USB data. Try a shorter capture.",
  "USB 采集参数无效。": "Invalid USB capture parameters.",
  "同一 USB 接口有多个无法区分的报告，请使用普通采样。": "Reports on this USB interface cannot be distinguished. Use regular capture instead.",
  "请先在桌面授权抓取厂商通信。": "Allow vendor traffic capture in the desktop app first.",
  "本次 USB 采集次数已用完。": "This task has reached its USB capture limit.",
  "正在抓取厂商通信，请稍后重试。": "A vendor traffic capture is in progress. Try again later.",
  "设备读取超时": "The device read timed out.",
  "请先在桌面授权所选报告。": "Authorize the selected reports in the desktop app first.",
  "只能采集本次已授权的报告。": "Only reports authorized for this task can be captured.",
  "本次完整报告采样次数已用完。": "This task has reached its full report capture limit.",
  "当前报告无法直接读取，请在桌面确认查询后试读。": "This report needs a query. Review and approve a test in the desktop app.",
  "请先撤销当前完整报告授权。": "Revoke current access to full reports first.",
  "请选择同一接口的 1 到 8 份报告。": "Select 1–8 reports on a single interface.",
  "采样说明最多 80 个字符，不能换行。": "Use a single line of up to 80 characters for the state label.",
  "请从状态标注中移除设备路径、反斜杠和 HID#。": "Remove device paths, backslashes and HID# from the state label.",
  "请先停止窗口比对。": "Stop comparing window readings first.",
  "分析资料过长，请减少所选报告和采集组数，或精简设备备注后重试。": "Too much data for analysis. Select fewer reports, capture fewer sets or shorten the device notes and try again.",
  "AI 服务地址已变更，请撤销后重新授权。": "The AI endpoint changed. Revoke access and authorize again.",
  "还没有候选规则": "No rule has been proposed yet.",
  "请先试读并核对电量": "Test the rule and verify the battery level first.",
  "已收到有效回复，请核对实际电量":
    "The device returned a valid response. Check it against the actual battery level.",
  "设备任务不可用": "The device task is unavailable.",
  "任务已过期或已取消，请在 BatteryHub 重新授权。":
    "The task expired or was canceled. Grant access again in BatteryHub.",
  "任务编号无效": "Invalid task ID.",
  "工具参数必须是对象": "Tool arguments must be an object.",
  "工具参数超出范围": "Tool arguments are outside the allowed range.",
  "工具未开放": "This tool is unavailable.",
  "本次工具次数已用完，请重新授权。": "The tool call limit has been reached. Grant access again to continue.",
  "本次试读次数已达上限": "This task has reached its limit for test readings.",
  "参考电量需在 1 到 100 之间": "The reference level must be between 1% and 100%.",
  "同一设备多次参考电量变化，仅此字段匹配":
    "Only this field matched the changing reference levels on the same device.",
  "复核值与参考值不一致，请检查所选设备。":
    "The verification reading differs from the reference. Check the selected device.",
  "暂时不能确定唯一字段，等待电量发生变化。":
    "There is no unique match yet. Waiting for the battery level to change.",
  "本机客户端可接手，授权在任务创建 30 分钟后失效":
    "Your local AI client can now take over. Access expires 30 minutes after the task starts.",
  "请先结束当前任务": "End the current task first.",
  "没有可恢复的近七天任务": "There is no task to resume from the last 7 days.",
  "系统或内置驱动已管理此设备，请查看设备总览。":
    "Windows or a built-in driver already monitors this device. Check the dashboard.",
  "请暂时断开其他同型号设备后重试。": "Disconnect other devices of the same model and try again.",
  "已有个人规则，请在设备列表管理。": "This device already has a personal rule. Manage it in the device list.",
  "没有符合要求的只读接口。": "No eligible read-only interface was found.",
  "设备特征不再匹配，无法恢复。": "The device no longer matches the saved task. Unable to resume.",
  "已检查系统、内置驱动和本地设备库": "Checked Windows, built-in drivers and the local device library.",
  "已恢复进度，启用前需要重新试读": "Progress restored. Test the reading again before enabling monitoring.",
  "已匹配官方设备库，软件会自动监测。": "A device library rule matched. Monitoring will start automatically.",
  "仅发现一个声明为百分比的字段，请对照设备或厂商软件确认。":
    "Only one field reports a percentage. Verify it against the device or the manufacturer’s app.",
  "正在调用已配置的模型": "Contacting the configured model…",
  "任务已切换": "The active task changed.",
  "请输入参考电量": "Enter a reference battery level.",
  "已停止窗口比对": "Window comparison stopped.",
  "候选结果已变化，请重新核对。": "The proposed result changed. Check it again.",
  "未知的设备任务操作": "Unknown device task action.",

  "没有找到唯一的可见电量百分比，请显示厂商软件的电量页后重试。":
    "No single visible battery percentage was found. Open the battery page in the manufacturer’s app and try again.",
  "目标窗口已关闭、隐藏或变更，已停止比对。":
    "Comparison stopped because the selected window closed, became hidden or changed.",
  "无法安全读取该窗口，请使用厂商软件显示的百分比进行比对。":
    "BatteryHub can’t safely read this window. Enter the percentage shown in the manufacturer’s app instead.",
  "已绑定选定窗口，仅在本机比对电量。": "Window selected. Battery levels are compared on this computer only.",
  "参考读数为 0%，等待非零电量后再比对。":
    "The reference reading is 0%. Waiting for a nonzero level before comparing.",
  "已在比对窗口电量": "BatteryHub is already comparing readings from a window.",
  "请在 5 秒内切换到厂商软件显示电量的窗口。":
    "Switch to the battery window in the manufacturer’s app within 5 seconds.",

  "无效的任务编号": "Invalid task ID.",
  "等待 BatteryHub 响应超时": "BatteryHub did not respond in time.",
  "无法连接本机任务，请在 BatteryHub 重新复制提示词。":
    "Unable to connect to the local task. Copy the prompt again in BatteryHub.",

  "已有 AI 任务正在运行，请等待完成或取消。": "Another AI task is running. Wait for it to finish or cancel it.",
  "本次 AI 任务已取消。": "AI task canceled.",
  "AI 任务超过 3 分钟，已停止。": "The AI task stopped after reaching the 3-minute limit.",
  "已达到 6 次模型请求上限，请核对当前进度。":
    "The limit of 6 model requests was reached. Review progress before continuing.",
  "服务商已报告累计使用至少 32,000 个 token，已停止下一次请求。":
    "The provider reported at least 32,000 tokens used. Further requests have stopped.",
  "不支持此 AI 操作。": "This AI action is unsupported.",
  "请重新选择要分析的设备。": "Select the device to analyze again.",

  "请填写 HTTPS 服务地址，不含密钥、用户名、查询参数或片段。本机服务可用 HTTP。":
    "Enter an HTTPS URL without an API key, username, query or fragment. Local services may use HTTP.",
  "无法读取 AI 设置，请清除后重新填写。": "Unable to read AI settings. Clear them and enter them again.",
  "无法使用此密钥，请用当前 Windows 账号重新填写。":
    "Unable to use this key. Re-enter it under your current Windows account.",
  "无法保存 AI 设置，请检查本地目录权限。": "Unable to save AI settings. Check the local folder permissions.",
  "不支持此 AI 接口格式。": "This AI API format is not supported.",
  "请填写服务商提供的模型 ID。": "Enter the model ID from your provider.",
  "接口地址与所选格式不匹配，请核对 API 地址。": "The API URL does not match the selected format.",
  "请检查 AI 设置的填写格式。": "Check the format of the AI settings.",
  "AI 设置格式有误。": "Invalid AI settings format.",
  "请填写服务商提供的模型 ID，例如 gpt-4o-mini。":
    "Enter the model ID from your provider, such as gpt-4o-mini.",
  "地址或接口格式已更改，请重新输入 API Key。若改用无密钥本机服务，请先清除旧设置。":
    "The URL or API format changed. Re-enter your API key. To switch to a local service without a key, clear the old settings first.",
  "请先填写 API Key。": "Enter your API key first.",
  "密钥格式有误，请检查密钥、模型名和地址是否分别填写。":
    "Invalid API key format. Check that the key, model name and URL are in separate fields.",
  "无法清除本地 AI 设置，请检查文件权限。": "Unable to clear local AI settings. Check the file permissions.",

  "服务未返回有效回复，请检查接口格式、地址、模型名称和工具调用支持。":
    "Invalid response. Check the API format, URL, model name and support for tool calling.",
  "回复包含不适合显示或执行的内容，已停止本次 AI 任务。":
    "The AI task stopped because the response contained content that could not be safely displayed or executed.",
  "本次资料或回复过长，已停止。请精简设备备注后重试。":
    "The input or response was too long. Shorten the device notes and try again.",
  "无法启动 AI 网络组件。": "Unable to start the AI network service.",
  "模型地址无效。": "Invalid model service URL.",
  "请检查密钥格式。": "Check the API key format.",
  "服务要求跳转，已阻止。请直接填写可信的最终服务地址。":
    "The service requested a redirect. BatteryHub blocked it. Enter the trusted final URL directly.",
  "服务拒绝访问，请核对 API Key 和模型权限。": "Access denied. Check your API key and model permissions.",
  "服务账户余额不足，请检查服务商计费设置。":
    "Your account has insufficient credit. Check billing with your provider.",
  "未找到接口或模型，请核对服务地址和模型名称。":
    "The endpoint or model was not found. Check the URL and model name.",
  "服务限流或额度不足，本次不会自动重试。":
    "The provider’s rate limit or quota was reached. BatteryHub won’t retry automatically.",
  "模型服务暂时不可用，请稍后再试。": "The model service is temporarily unavailable. Try again later.",
  "服务拒绝了请求，请核对模型名称、地址及工具调用支持。":
    "The service rejected the request. Check the model name, URL and support for tool calling.",
  "模型达到单次输出上限，请精简备注或选择支持简短回复的模型。":
    "The model reached its response limit. Shorten the notes or choose a model that supports shorter replies.",
  "资料包含密钥或会话标识，已阻止发送。":
    "BatteryHub blocked the request because it contained a key or session ID.",
  "连接成功": "Connected.",
  "本地工具配置无效。": "Invalid local tool configuration.",
  "已达到 10 次工具调用上限，未执行后续操作。":
    "The limit of 10 tool calls was reached. No further actions were taken.",
  "本次仅可采样一次、提交一个候选并在提交后试读一次。请核对当前结果。":
    "Only one sample, one proposed rule and one subsequent test are allowed. Check the current result.",
  "请求超时，已停止本次连接。": "The connection timed out.",
  "无法安全连接模型服务，请检查地址、网络和证书。":
    "Unable to connect securely to the model service. Check the URL, network and certificate.",

  "profiles.json 解析失败，原文件已保留。{e}":
    "Unable to parse profiles.json. The original file was preserved. {e}",
  "保存配置失败。{e}": "Unable to save the profile. {e}",
  "配置格式错误。{e}": "Invalid profile format. {e}",
  "请先选择设备": "Choose a device first.",

  "此设备已有内置或标准电量支持，请先查看设备总览":
    "BatteryHub already supports this device through a built-in driver or a standard battery interface. Check the dashboard first.",
  "设备或规则已变化，请重新测试": "The device or rule changed. Test it again.",
  "请指定目标设备的厂商编号与产品编号": "Specify the device’s vendor ID and product ID.",
  "设备声明的报告过多，请按协议导入配置":
    "The device lists too many reports. Import a profile based on its protocol.",
  "没有可安全读取的厂商数值报告": "No vendor-defined reports with safe numeric fields were found.",
  "此设备已匹配官方规则，请先停用该规则": "This device already matches a library rule. Disable that rule first.",
  "设备正在使用个人规则": "The device uses a personal rule.",
  "未匹配已验证的官方规则，可尝试只读比对": "No verified library rule matched. Try a read-only comparison.",
  "规则与选中的设备不一致": "The rule does not match the selected device.",
  "仅可确认最近五分钟内实测成功的同一规则":
    "Use the exact rule you successfully tested on this device within the last 5 minutes.",
  "所选报告含按钮或不支持的输入字段": "The selected report contains buttons or unsupported input fields.",
  "请在桌面端确认启用": "Confirm activation in the desktop app.",
  "请先测试当前设备和规则": "Test the current device and rule first.",
  "待确认设备过多，请稍后重试": "Too many devices are awaiting confirmation. Try again later.",

  "设备库文件过大": "The device library file is too large.",
  "设备库格式无效": "Invalid device library format.",
  "设备库版本或规则数量无效": "Invalid device library version or rule count.",
  "设备库规则标识、版本或目标冲突": "Conflicting device library rule ID, version or target.",
  "设备库停用列表无法读取": "Unable to read the list of disabled device library rules.",
  "设备库暂不可用": "The device library is temporarily unavailable.",
  "请选择设备库规则": "Choose a device library rule.",
  "设备库规则不存在": "The device library rule no longer exists.",
  "设备库停用列表过大": "The list of disabled device library rules is too large.",
  "设备型号、版本或规则状态已变化": "The device model, version or rule status changed.",

  "接收器确认键盘在线，暂未收到新的电量读数。":
    "The receiver confirms the keyboard is online. Waiting for a new battery reading.",

  "接收器在线，未连接到鼠标。设备可能已休眠。":
    "The receiver is online but the mouse is disconnected. It may be asleep.",

  "请重新插拔 USB 接收器": "Unplug the USB receiver and plug it back in.",

  "等待音频暂停后读取电量": "Waiting for audio to pause before reading the battery level.",
  "根据电压上升推测正在充电": "Rising voltage suggests the battery is charging.",
  "上次蓝牙读数": "Last Bluetooth reading",
  "根据蓝牙读数和音频使用时长估算": "Estimated from the Bluetooth reading and audio playback time.",
  "请先通过蓝牙连接一次耳机以校准估算": "Connect the headset via Bluetooth once to calibrate the estimate.",

  "未验证更新签名，无法预下载。":
    "The update signature is unverified. The installer can’t be downloaded in advance.",
  "安装包长度或 SHA-256 校验失败。": "The installer failed the size or SHA-256 check.",
  "此版本没有可验证的更新签名，请前往 GitHub 发布页。":
    "This version has no verifiable update signature. Visit the GitHub releases page.",
  "系统时间异常": "The system clock is incorrect.",
  "写入后的安装包未通过复核。": "The saved installer failed verification.",
  "无效的更新目录。": "Invalid update folder.",
  "更新失败，{e}": "Update failed. {e}",
  "无法解析 GitHub 发布信息。": "Unable to read the GitHub release information.",
  "GitHub 上缺少安装包或校验文件。": "The installer or verification file is missing from GitHub.",
  "下载地址格式错误。": "Invalid download URL.",
  "拒绝非 GitHub 发布资源的重定向。": "Blocked a redirect outside GitHub release assets.",
  "GitHub 返回 HTTP {status}。": "GitHub returned HTTP {status}.",
  "更新下载超时。": "The update download timed out.",
  "下载内容超过允许的大小。": "The download exceeds the size limit.",

  "设备库缺少版本号。": "The device library version is missing.",
  "设备库清单大小无效。": "Invalid device library manifest size.",
  "设备库签名长度错误。": "Invalid device library signature length.",
  "设备库清单签名无效。": "Invalid device library manifest signature.",
  "设备库清单格式错误。": "Invalid device library manifest format.",
  "设备库清单字段无效。": "The device library manifest contains invalid fields.",
  "设备库文件长度或 SHA-256 校验失败。": "The device library file failed the size or SHA-256 check.",
  "设备库内容与已签名清单不匹配。": "The device library does not match its signed manifest.",
  "拒绝安装旧版设备库。": "Installation of an older device library was blocked.",
  "设备库同一版本出现了不同内容。": "The same device library version has conflicting contents.",
  "设备库缓存的签名记录均已损坏，无法确认已安装版本。":
    "All cached device library signatures are corrupt. The installed version cannot be verified.",
  "设备库暂不可用。": "The device library is temporarily unavailable.",
  "设备库缓存已损坏，请重新下载已签名的设备库。":
    "The device library cache is corrupt. Download the signed library again.",
  "此构建未配置设备库验证公钥。": "This build has no public key for verifying the device library.",
  "缺少设备库清单签名。": "The device library manifest signature is missing.",
  "内置设备库编码无效。": "Invalid encoding in the built-in device library.",
  "设备库与同版本内置内容不一致。": "The device library differs from the built-in copy of the same version.",
  "缺少设备库文件。": "The device library file is missing.",

  "本次设备读取失败，稍后将重试": "Failed to read devices. BatteryHub will retry shortly.",
  "设备已移除": "The device has been removed.",
  "无效的设置": "Invalid settings.",
  "无效的配置项 {k}": "Unknown setting “{k}”.",
  "无效的设备设置": "Invalid device settings.",
  "无效的设备配置项 {k}": "Unknown device setting “{k}”.",
  "演示模式不访问硬件或写入配置": "Demo mode does not access hardware or save settings.",
  "请在主窗口操作": "Use the main window for this action.",
  "演示模式不会使用设备、密钥或模型。": "Demo mode does not access devices, API keys or models.",
  "未知助手操作": "Unknown assistant action.",
  "请选择设备": "Choose a device.",
  "只能移除未连接的设备": "Only offline devices can be removed.",
  "此操作需要退出演示模式": "Exit demo mode to use this action.",
  "Windows 目录不可用": "The Windows folder is unavailable.",
  "请先确认安装版本": "Confirm the version to install first.",
  "请重新检查版本": "Check the version again.",
  "未知操作": "Unknown action.",

  "更新检查正在进行中": "An update check is already in progress.",
  "BatteryHub 有新版本": "A new version of BatteryHub is available",
  "设备库可更新": "Device library update available",
  "请在设置的「更新」页面查看。": "Open Settings → Updates for details.",
  "请重新检查更新并核对版本": "Check for updates again and verify the version.",
  "版本已变化，请重新检查": "The version changed. Check for updates again.",
  "请重新检查并确认版本": "Check again and confirm the version.",

  "未收录的帮助链接": "Unknown help link.",
  "无法打开默认浏览器": "Unable to open the default browser.",

  "三级电量必须在 1% 至 100% 之间，且一级大于二级、二级大于三级":
    "Set three decreasing battery thresholds between 1% and 100%.",

  "只读模式 · {e}": "Read-only · {e}",
}

// Each dynamic backend message has one field. Match the whole message and
// only interpolate the field after translating its fixed text.
const templates = Object.keys(runtimeLabels).flatMap((key) => {
  const token = key.match(/\{(?:percent|n|status|k|e)\}/)?.[0]
  if (!token) return []
  const [prefix, suffix] = key.split(token)
  return [{ key, token, prefix, suffix }]
})

export function localizeRuntime(text: string, t: (key: string) => string): string {
  // Monitor startup errors use this English prefix, even in Chinese mode.
  if (text.startsWith("Read-only · ")) text = "只读模式 · " + text.slice("Read-only · ".length)
  for (const { key, token, prefix, suffix } of templates) {
    if (!text.startsWith(prefix) || !text.endsWith(suffix)) continue
    const value = text.slice(prefix.length, text.length - suffix.length)
    if (!value || (token !== "{e}" && token !== "{k}" && !/^\d+$/.test(value))) continue
    const translated = t(key)
    const template = translated.includes(token) ? translated : runtimeLabels[key]
    return template.replace(token, () => value)
  }
  return t(text)
}
