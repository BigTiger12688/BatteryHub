# 上游 v1.1.5 的设备 ID 与 BatteryHub 设备库 v8 对照

> 本页保留 v8 的历史基线。开发分支接入后的核对结果见 [v9 实施与验证](integration.md)和[逐项绑定表](coverage-v9.csv)。

**结论　两批申请表列出的 456 个唯一 VID:PID 中，BatteryHub 有 21 个精确绑定，435 个没有。** 在这 21 个中，14 个 ATK / VXE 的查询与接口基本对应，另外 7 个缺少上游本次处理的特定情况。最先应修的是同编号下的漏读和误读。新增设备时优先选有机主样本、能验证错误回包也会被拒绝的型号。

[逐项清单（CSV）](devices.csv) · [复核脚本](verify.py) · [上游发布说明](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/releases/tag/v1.1.5) · [BatteryHub 设备库 v8](https://github.com/BigTiger12688/BatteryHub/releases/tag/device-library-v8)

## 核查范围

- 北京时间 2026-12-19 00:00 至 12 月 26 日上午核查时。上游默认分支在此期间有 **49 次主线变更**，其中 29 次双父合并。按提交者时间过滤有 68 个提交。按[主线起点到终点](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/compare/2c90c5c0b35dce82df7c3b0258453d1f63767e13...c46ba83205b33097d26b7e22fb43f7fad679c5ec)算有 93 个提交，包含早于 19 日、这几天才合入的 25 个。下文按主线归纳，不重复计算合并内的提交，也不把未合入的 PR 算进去。
- 上游 v1.1.5 于 12 月 23 日 10:24 发布，指向 `c745b8f`。此后到 `c46ba83` 只有两次 README 变动，最后一条为 12 月 24 日 08:14。对照[申请表](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/README.md#L312-L369)、实际驱动和测试。
- 本地以 [BatteryHub 538755a](https://github.com/BigTiger12688/BatteryHub/tree/538755ab9d85e89bf6877b37589b7f7589308779) 为准。下载的 v8 `library.json` 与发布清单、`device-library` 分支 `0b90fd6` 的摘要一致。按规则内部 `product` 或 `id` 比较全部 1,569 条 JSON 对象，和当前主线完全相同。Windows 系统读数、用户自定义配置、实验性匹配和真机表现另计。
- 本次只检查和运行离线测试。上游也说明多数申请尚未用实物验证。下文“确认”只指上游列出的机主证据，不能用来宣称 BatteryHub 已读到该设备。

## 设备数如何核算

| 来源 | 唯一 VID:PID | 有精确规则 | 无精确规则 |
|---|---:|---:|---:|
| [#5153](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/5153) 的设备栏 | 347 | 16 | 331 |
| [#5163](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/5163) 的设备栏 | 109 | 5 | 104 |
| **两批合计** | **456** | **21** | **435** |
| [#5162](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/5162) 单独加入表内的 Nari Essential `1532:051E` | 1 | 0 | 1 |
| **发布版申请表合计** | **457** | **21** | **436** |
| 同期驱动中另外整理的表外 USB 编号 | 30 | 1 | 29 |

第一批标题写 346，第二批写 109。按每次提交前后 `Devices` 列差集得到 347 和 109，两批无交叉。第一批包含已有接收器增加新变体，如 `1915:0723` 的 M3 Pro Max。作者没有逐条解释计数差异，因此保留标题和实列两套口径。接收器、线缆可能各占一个 ID，同一 ID 也可能服务多款产品。

[旧审计](../../upstream-parity-audit.zh-CN.md)的 458 个编号文本包括 `How` 列中用于举例的 `35BB:A00B`。只保留设备栏就是 457 个。按 456、457、487 三种口径筛选 CSV 时，依次选择“范围”中的“两批申请”、再包含“表内单独追加”、最后包含“表外补充”。全部 487 行中 22 行有精确规则。表外仅 `373B:133F` 命中，仍需核对尺寸。未配对的 SCUF `1B1C:3A42` 只识别状态，不应算可读电量。蓝牙型号、接收器内部槽位及复用旧 ID 的其他改动见后文。

## 21 个精确绑定逐项复核

| ID 或设备 | 当前代码能做什么 | 对应上游新增内容及验收条件 |
|---|---|---|
| ATK / VXE 共 14 个，均为 `373B` | 12 个 BitMouse 使用 `FF05:0001`、64/64 和命令 07、0F，2 个 Holtek 使用 `FF10:0001`、65/65/9 和 82 查询。脚本核对了集合、尺寸、命令与字段偏移 | 其中 9 项上游标记为线缆，本地没有标成有线。逐项查 [373B-12DC](../../../device-library/rules/373B-12DC.json) 一类规则，核对“USB 线缆、83%、充电”及拔线后身份。Holtek 无在线设备时，上游可明确报告休眠，本地会过滤该帧。 |
| [1915:0723](../../../device-library/rules/1915-0723.json) | 现有 M3S Pro 接受 8C | M3 Pro Max 回 8E。保留原校验和及偏移，只在接收器路径增加 8E，拒绝 8D、校验错误和截断帧。 |
| [0BDA:4762](../../../device-library/rules/0BDA-4762.json) | [名称判断](../../../src/hid/flow.rs)仅放行 A5 Ultra 两个别名 | 加入精确产品名 G3 Mouse，保留其他同 ID 产品的拒绝条件，单独验证有响应、休眠及回显。 |
| [24AE:1214](../../../device-library/rules/24AE-1214.json) | [监听入口](../../../src/hid/rapoo.rs)只放行 13、16、19 字节 | 另有 7 字节 BB B0 固件。要同时验证集合、帧头、充电时 7F 未知值、旧格式解码和零发送。仅有 fixedLengths 字段仍进不了监听。 |
| [24AE:1423](../../../device-library/rules/24AE-1423.json)、[24AE:4616](../../../device-library/rules/24AE-4616.json) | 当前都只放行 16、19 字节 | 还需支持 13 字节的 07 报告。短包没有尾部身份字段，验证接收器与线缆的历史键，不越界取 PID。 |
| [363C:ED00](../../../device-library/rules/363C-ED00.json) | 已有 AJ200 / AJ200P，128/128 字节 | 上游新增 NearLink，输入 64，输出 64 或 256。保留旧分支，按长度分流，不要只改产品名。 |
| [3770:0300](../../../device-library/rules/3770-0300.json) | Hitscan Hyperlight 走 DriverCore 65 字节 Feature，厂商模板还[排除了该 PID](../../../device-library/rules/auto-mouse-3770.json)的 Compx 路线 | Hitscan 8K 需要 17/17 的 Compx。两种布局应各自验证，模糊匹配时不发送。 |

上游对照见 [known_receivers.cpp](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/known_receivers.cpp#L316-L469)、[Darmoshark](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/darmoshark.cpp#L118-L142)、[MCHOSE](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/mchose.cpp#L133-L145)、[Rapoo](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/rapoo.cpp#L127-L139) 和[模拟设备测试](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/tests/requested_devices_test.cpp)。

## 通用协议能补多少

使用项目自己的 [device_request](../../../examples/device_request.rs) 和 [request_match](../../../src/hid/requests.rs) 离线分类。对 286 个 ID 输入从驱动条件构造的示例集合。未指定的字段采用脚本内的固定样例值，每个 ID 一种输入。CSV 的“离线分类”空白表示没有构造样例，不代表无法读取。分类器不打开硬件，也不自动验证回复内容。

| 样例来源 | 离线结果 | 如何使用 |
|---|---|---|
| 上游 `kKnown` 表 241 项中的 16 个已有编号 | 14 个 `id-only`、1 个 `layout-mismatch`、1 个 `shared-id` | 编号由分类器确认，上表的协议判断还参考了实际 JSON 规则和驱动代码。 |
| 同表另 225 个没有精确绑定的编号 | 193 个 `auto-detect`、32 个 `needs-capture` | [实验性识别](../../../src/hid/autodetect.rs)默认关闭，还要经过用户授权、排除表、同设备多集合冲突和回复验证。32 项中有 17 个 NearLink、11 个 HECATE、3 个 EVision 鼠标和 1 个 Feature 09。 |
| 37 个 SONiX 与 8 个 BY 键盘 | 25 个 SONiX 得到 `pid-add`，另 12 个 SONiX 和 8 个 BY 为 `needs-capture` | 样例假设还存在标准键盘集合。25 项可优先找真实描述符，按 VID 和接口复核，不能直接批量启用。筛选 CSV 的 `pid-add` 可见清单。 |

**为什么 193 不能直接算覆盖**

- 其中 52 个归到 [EVision 键盘](../../../device-library/rules/auto-evision.json)。只有 23 个来自上游 EVision 键盘分支。28 个是鼠标，查询第五字节需要 02 而非 00。另 1 个 IQUNIX `320F:5048` 不回显序号，偏移 9 也没有充电含义。上游机主样本的正确读数是 58%。
- `379A:3904` 的上游模拟帧在偏移 5 为 0，本地 [Compx 模板](../../../device-library/rules/auto-compx.json)要求至少为 1。先验证真实帧，不宜放宽全部 Compx。两个 `258A` 的 Sinowealth 样例还可能被[厂商分组逻辑](../../../src/hid/mice.rs)提前接管。
- `046D:C36D/C0A9/C0A4` 有 HID++ 厂商通配，但 [046D-any](../../../device-library/rules/046D-any.json) 没有[上游有线接口](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/logitech.cpp#L454-L464) `FF43:0301/0302`。这三个未计入上述 193 个。
- 申请表标有确认依据的 13 个 ID 中，11 个没有精确规则，另两个就是 M3 Pro Max 和 G3 Mouse。标注涵盖机主抓包、第三方读数等不同证据。另需分清 `B832:0011` 仅有协议帧、`258A:0138` 只有满电样本、`3654:5055` 只有抓包解码。三者都还缺跨电量验证。

## 优先借鉴的改动

### 第一批先修已有规则

以下均为源码推断的条件性风险。建议先用正反例回放，再由对应设备的机主验证。除了前面的 7 个差异，下面几处影响已有用户。

| 改动 | 在 BatteryHub 应该怎样验证 |
|---|---|
| [Apple 蓝牙输入设备 #4780](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/4780) | [hid.json](../../../device-library/rules/hid.json) 的百分比直读名单只有 `05AC`。若 `004C` 蓝牙输入设备走[通用 HID](../../../src/windows_devices/generic.rs)且声明 0–255、实际报 0–100，原始值 73 会被缩到 28%。限定到对应输入设备和报告，测试 73 原样保留及拔线后伪满电位被排除。保留对其他厂商的缩放。与 AirPods 广播无关。 |
| [Keychron M6 #4887](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/4887) 与 [G98 V3 #4721](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/4721) | [3434:D026](../../../device-library/rules/3434-D026.json) 的鼠标槽只放行 D062 和 D064，缺 D060。应增加槽位值并测试空槽、离线、换槽。[3837:1015](../../../device-library/rules/3837-1015.json) 仅识别 2023，增加 2025，保留 K87 V3，验证 2024 仍被拒。不能把子型号当成新 USB PID。 |
| [VGN #4998](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/4998) 与 [MCHOSE V9 PRO](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/2ce9044) | 对照 [Yongjiaxin 规则](../../../device-library/rules/391D-1A16.json)，限定 Dragonfly 3 SE 的回复头 55 30、AA 30，补 AA 31、AB 30、短包反例。[291D:385D](../../../device-library/rules/291D-385D.json) 现只收状态 2–4 的电量帧。仅该型号考虑状态 0 且电量 1–100，拒绝 0/0 回显，勿改通用 BLK。 |
| [Nari #5162](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/5162) | [1532:051C](../../../device-library/rules/1532-051C.json) 只看偏移 11。上游还判断偏移 9 的 03 放电、05 充电、06 已满。测试两字段冲突与无电压情况，再扩展到 051A 和 051E。 |
| [连接与充电事件 #4724](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/4724) | HECATE `35BB:D3F8/D3F9` 的 USB 充电可不带百分比。无线重连后若首帧为 100%，上游等 2 秒复查，避免将瞬时满电写入历史。测试 100→80 和持续 100 两条路径。[本地提醒](../../../src/alerts.rs)对无有效读数提前返回，补“已报低电→收到可信的新充电状态但无百分比→拔线仍低电”用例。仅有线缆、缓存或超时不能重置提醒。 |

### 第二批按证据补设备

1. **从已有帧的型号试起。** Rapoo `24AE:1205` 有 7 字节被动报告，适合和 1214 一起做。IQUNIX `320F:5048`、iKF `38B1:3411`、NuPhy `19F5:8F01`、HECATE Dual 8K 分别有协议或机主依据。WH80 用不同配置请求，电量在偏移 40，不能套用现有偏移 8 的模板。iKF 的其他四个 PID 单独标注为待验证。
2. **先验证 25 个 SONiX 样例。** 仔细核对键盘集合、接收器接口、报告长度和校验和。已有批量生成器能给出候选也不保证上游所述固件能回答。错误布局、相邻 PID 和没有键盘集合时都要测零误发。两个 65 字节例子 `0C45:FEF9/FEFA` 不能直接套 33 字节规则。
3. **最后处理多轮会话和共用编号。** SCUF 要测试会话释放，GameSir G8+ 要分已配对与未配对服务，`3206` 耳机需验证串口是否存在。`4C4A:4155` 同时见于 Graphite 2 Pro 与 [G435](../../../device-library/rules/4C4A-4155.json)，优先核对版本、集合和身份，不能替换掉 G435 的既有规则。
4. **保留每条规则的证据。** 区分协议推断、机主抓包、本地离线回放、本版本真机试读及长时间监测。可以为后续接入记录来源提交、读数区间、连接方式、拒绝条件和最近一次验证日期。

### 产品与工程

- **解释为什么没有新读数。** [上游 #5071](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/5071)把当前值、上次有效值、未知和断开分开，并记录原因与时间。本地已有 [live / cachedAt](../../../src/lib.rs)、[缓存保护](../../../src/monitor.rs)和[上次电量展示](../../../frontend/src/Devices.tsx)。建议在托盘、详情页和 JSON 一致显示“上次 62% · 8 分钟前 · 接收器未响应”。设备明确报告休眠时才标成休眠。旧值不参与历史、提醒或学习。
- **减少重复通知。** [上游 #5176](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/5176)按版本记住提醒。[本地更新逻辑](../../../src/desktop/updates.rs)会在启动时检查，自动查询发现可用就会通知。软件按通道和版本、设备库按修订分别去重。手动检查仍始终展示结果。
- **避免把不同设备拼成一台。** [现有 HID 合并](../../../src/hid/mod.rs)已考虑不同物理身份。再测同逻辑键且身份缺失的鼠标和耳机不能互借电量、充电位。保留同设备无线和线缆的有效互补。上游 ROG 优先新读数的用例值得保留，单靠名称与类型合并仍会混淆同款设备。
- **查漏跑的测试。** [上游 Makefile](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/Makefile#L358-L360)会检查测试注册。[现有驱动清单测试](../../../tests/driver_inventory.rs)固定了旧清单，测试通过不代表新增 ID 已移植。建议对照实际 CI 入口检查 `frontend/tests/renderer.mjs` 和 `communication.mjs`，再将 ID、正反例和协议变更一并纳入审查。
- **可选体验。** 游戏内低电量浮层可借鉴默认关闭、预览、仅低电、排除设备和鼠标穿透。左右耳与充电盒分显、精简菜单、启动禁用检测已有本地方案。优先保留引导用户前往 Windows 启动设置的做法，不主动改写系统禁用状态。节日皮肤、混音器及 Linux 构建可后排。

## 主线逐提交检查记录

按第一父提交的先后排列，日期和时间均为北京时间。PR 栏的横线表示提交标题没有标注 PR 号。

| 时间 | 提交 | PR | 内容与取舍 |
|---|---|---|---|
| 12-22 22:59 | [5eb0225](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/5eb022580ee040a56bc081ee17b6e14e5c5cd8d0) | #4998 | VGN Dragonfly 3 SE 新增 AA 30 回复。优先补受限兼容。 |
| 12-22 22:59 | [5b6da58](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/5b6da58c8b44bf8d8eca08859c921db1bb18d987) | #4887 | Keychron M6 的 D060 槽位。保留其他槽位的拒绝条件。 |
| 12-22 22:59 | [4bd1f16](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/4bd1f16fc4d03125b617697be7ad76545f39e73c) | #4853 | ROG Omni 休眠槽让位给在线数据。增加混合线缆回放。 |
| 12-22 22:59 | [b83baea](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/b83baea218d04742987a5d9f2f15264b0e3f902c) | #4843 | WH-1000XM6 出现虚假右耳读数时，优先系统单体电量。本地 sony.json 的单体偏好仍允许其他回退。 |
| 12-22 22:59 | [5cd4732](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/5cd4732ce10ef6597d6eabc2dcb2ff28b9f99800) | #4765 | VXE R1 SE Plus 1K 的 373B:133F 已有精确规则。上游接受更宽的报告长度，需核对真实设备。 |
| 12-22 22:59 | [b7d575e](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/b7d575e3e982050577bb2bd1939ed0d821593410) | #5030 | A5 V2 Ultra 在 41E4:1101 上走 USB，和接收器共用身份。还要过滤同 ID 的其他产品名。 |
| 12-22 22:59 | [7d51da2](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/7d51da208a4017d169528e6a96c2a939c8519ffd) | #4823 | Attack Shark G3 Pro 涉及 FA60 与 212C。保留已有 1D57:FA60，核对线缆与同 ID 型号。 |
| 12-22 22:59 | [fabe150](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/fabe150e6608dc64888fffe756351dba94d68c14) | #5018 | JBL Charge 6 的 20E3 是蓝牙型号。需同步更新名称与 jbl.json 的预期型号。 |
| 12-22 22:59 | [ad08c0e](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/ad08c0e2c5bd681b485fb745030c93caef0d6e92) | #5003 | NuPhy WH80 接收器 19F5:8F01 需独立配置请求和校验。 |
| 12-22 22:59 | [910aad2](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/910aad2ffd3425f59c08f01ce08b9459f168a979) | #5013 | Pwnage Symm 3 走 3662:2012。验证直接读取和现有 Compx 链路查询的差异。 |
| 12-22 22:59 | [25eb60c](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/25eb60c366d92b469474a0a184db78f85f7dfe10) | #5070 | iKF 38B1 五个型号，先验证 3411 的异步报告，不推断充电。 |
| 12-22 22:59 | [e60371f](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/e60371ff6eb868fc9269d50afe31c562ca7822cd) | #4995 | Akko 25A7:2420 在键盘集合上使用 Feature。需限定精确布局和两种固件，不读取键盘输入。 |
| 12-22 22:59 | [e709180](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/e709180b4ca97401e47c34a5cc0d1411d6409632) | #4689 | GAMEBOOSTER 四种接收器与线缆组合。与后续九个同类 ID 共测选择字段。 |
| 12-22 22:59 | [25bf403](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/25bf40319eca2ee92300adbfc0f4e9774dd1dff9) | #4721 | G98 V3 子型号和小米鼠标 4 Pro。小米 2717:50FC 注意缓存年龄及首次等待。 |
| 12-22 22:59 | [382dc26](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/382dc26b11b01391410dcb7f9ee927848b333022) | #4726 | SCUF 四个 ID 含一个未配对态。测试超时、断连及会话清理。 |
| 12-22 22:59 | [8a0ee9a](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/8a0ee9adde7a3cab5ef705623036d2648b7b3838) | #5022 | GameSir G8+ BLE 新路径。现有 Cyclone 配置不能直接覆盖未配对 GATT。 |
| 12-22 22:59 | [9ac7923](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/9ac7923e5a7391f2f2b2d5337bb628ae9b6b95ea) | #5009 | Linux 的 Logitech Centurion、G321 和设备容器适配。Windows 版无需移植该后端。 |
| 12-22 22:59 | [a2cd4db](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/a2cd4db1c23dd63c014a398d1d80d6e0c836de1b) | #5010 | Linux 启用 PULSE 3D。保留本地 Windows 被动监听。 |
| 12-22 22:59 | [262a481](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/262a4812b179003673f4b318ba470f543ac4fda9) | #4829 | 批处理构建优先 make。Cargo 项目沿用现有工具链。 |
| 12-22 22:59 | [6ece2d9](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/6ece2d94b6cdcbc32a04030a8b0353827a1673f4) | #4827 | 任务栏重建和菜单打开时的重叠与消息循环。可在本地 Explorer 重启回归中覆盖。 |
| 12-22 22:59 | [13e75df](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/13e75df307f16fd2651f07ab3b2eeaaae053f86d) | #4642 | 韩文补译。按本地词条核对。 |
| 12-22 22:59 | [3a88429](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/3a88429a92dd2b0bfe7f1b4abbfeb054acaca68d) | #4825 | 法文补译与格式统一。按本地词条核对。 |
| 12-22 22:59 | [c3ab7dc](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/c3ab7dced5156933fbc205fc2b5a441daa853d39) | #4715 | 简中音频轮询与面板补译。仅对照已有功能。 |
| 12-22 22:59 | [2970dfa](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/2970dfa5040d9a473872d02e6934e4fcc92639cb) | #5069 | 简中模板短语。适合检查本地占位符。 |
| 12-22 22:59 | [6604f7a](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/6604f7aa823517f89c25680d0a87156b64a0f548) | #4780 | Apple 蓝牙 HID 纠偏、触控板类别、图标电量条开关。先做读数。 |
| 12-22 22:59 | [45c733f](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/45c733fd4f2e25df3a6dbe7c18a6ce107b329e21) | #4839 | PS 蓝牙断连判断和扩展报告。现有 DS4、DualSense 已可被动接收，切换报告模式应保持主动选择。 |
| 12-22 22:59 | [49bfb53](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/49bfb531d8fbf936018dc8b88baaea5c6a27d779) | #4724 | HECATE Dual 8K 及无百分比时的提醒和历史处理。重点防重连虚假满电。 |
| 12-22 23:01 | [18af640](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/18af6407c20cbe22ad2afbcc698ec7ce584468d2) | #4697 | 北通 KP40B 两个 VID、两种 PID。休眠时保留身份，避免误标其他启动状态。 |
| 12-22 23:01 | [45c65bb](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/45c65bb09ec3bad883c2743ed3fbe3cd2393c6cb) | — | 法文占位符修正。适合加入语言包校验。 |
| 12-22 23:06 | [9f3738e](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/9f3738e94ba3c43df3a33f4b9827cd2a6ffe721f) | — | GAMEBOOSTER 测试名称冲突修复。无设备增量。 |
| 12-22 23:06 | [84a59d8](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/84a59d86f82cb2d7eb9daa7fa7268ee2bbad771d) | — | 补齐 CMake 构建的驱动注册。对应本地测试与实际路由一致性检查。 |
| 12-22 23:07 | [045f856](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/045f856d52e4c595c2076147cae58c6b510b2346) | #4664 | Corsair 接收器后方的 2Axx 耳机子型号。当前 flow_bus.rs 仅接收一个类别高字节，需保留其他外设分类。 |
| 12-22 23:07 | [5bcc972](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/5bcc972bc8a8174be7217dc72f2e808154b303bd) | #4869 | Graphite 2 Pro 与 G435 共用编号。先严格分流，再评估单独驱动。 |
| 12-23 01:52 | [b999fc7](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/b999fc787444fec2ca2022030d537906251522d4) | #5071 | 上次有效值、原因与年龄。另有 LF2-v1 扩展充电和电量档位，MX Master 4 严格区分协议百分比与估算。 |
| 12-23 04:09 | [bfb0acf](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/bfb0acf6a4c7f3deb2e16ccaf1d30e4018f66c25) | #5153 | 第一批申请和共享接收器表。借鉴精确集合与静默退避，避免按 VID:PID 跨实物复用缓存。 |
| 12-23 04:10 | [2f24c71](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/2f24c71652484bcb1ee839f3b7a0672cf3e24b83) | — | Nova 5X 的 2264 已在第一批，另加 1038:2255 并更正名称。 |
| 12-23 04:11 | [2ce9044](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/2ce90443eaf60ae6b0dcac78de31f7df80676593) | — | Sora V3 接收器和线缆、Alienware Pro、V9 PRO 电池供电状态。新旧 ID 分开测试。 |
| 12-23 04:14 | [51909d2](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/51909d2ca3c51e1683dd19bfebcda4ea3358173b) | — | 补全测试并检查遗漏注册。可用于当前 Node 与浏览器测试。 |
| 12-23 06:28 | [6ae20ad](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/6ae20adc468ef807848fc44604095aa30a53d14d) | #5154 | 调整 PR 检查触发方式。按本地工作流权限核查，避免无关的构建迁移。 |
| 12-23 06:46 | [d5787c3](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/d5787c3151facd603286f582c06ded311acf7fd9) | — | EWEADN A5 的 258A:0138 改用 Feature 09。只见满电样本，拒绝零填充回显。 |
| 12-23 07:04 | [2c751f9](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/2c751f9b8440b4dd72d5eb8c0dcf9bd4ccfe3a14) | #5162 | 补 Nari 充电与满电信号，再加 051E。051A 已列于第一批。 |
| 12-23 07:09 | [54ae434](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/54ae43427ca23a9fb7793de25684adc0e9c7ea2f) | #5163 | 第二批申请含 ZhuAudio、NearLink、耳机、键盘等。保留各自的接口和回复验证。 |
| 12-23 07:26 | [b6655e8](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/b6655e8161968857a11c72a089adc85a8da9169f) | #5166 | 节日彩蛋。无需影响设备接入进度。 |
| 12-23 08:48 | [3403348](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/34033483a6ab55df3245e7563316344ac81f88ad) | #5167 | 菜单、样式、叠层、启动状态和合并保护。也包含 AULA X9 产品名分流及 Nothing / CMF 单体电量 06，本地 nothing.json 仅有 02、03、04。 |
| 12-23 09:17 | [b4e7225](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/b4e72258e7795e07b4a282bc6f977395b317368a) | #5172 | Linux 包的项目链接修正。无 Windows 驱动变化。 |
| 12-23 09:46 | [55bfcf2](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/55bfcf23211568b98011edd6038b1c8f5c6bd128) | #5176 | 按已提醒版本去重。软件与设备库应分开记录。 |
| 12-23 09:59 | [c745b8f](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/c745b8f81357fd368a506d3080117f50b14d82f7) | #5175 | 其他版本入口跳转 GitHub。可复用发布页，不必自动降级。 |
| 12-24 07:55 | [24317a4](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/24317a4ad32ca31d5a9a86264f3ba30aa928a86d) | — | README 下载量徽章。无运行时变化。 |
| 12-24 08:14 | [c46ba83](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/commit/c46ba83205b33097d26b7e22fb43f7fad679c5ec) | #5232 | README 介绍视频。无运行时变化。 |

## 复核方法

在本报告对应的 BatteryHub 工作区根目录运行。需要 Python 3.9+、Windows Rust 开发环境与包含这几次提交的上游 Git 仓库。将 `$upstream` 改为自己的上游仓库路径即可。脚本使用固定提交读取文件，无需切换分支或接入硬件。下载步骤可省略，省略时去掉 `--release`，只检查源码规则。

```powershell
$upstream = '..\upstream'
git -C $upstream rev-list --count --first-parent 2c90c5c..c46ba83
git -C $upstream rev-list --count 2c90c5c..c46ba83
git -C $upstream rev-list --count --since-as-filter='2026-12-19T00:00:00+08:00' c46ba83
git -C $upstream diff --stat v1.1.5 c46ba83
cargo build --locked --no-default-features --example device_request
gh release download device-library-v8 -R BigTiger12688/BatteryHub --pattern library.json --dir target/audit-v8 --skip-existing
python docs/audits/wdbm-20261226/verify.py $upstream --release target/audit-v8/library.json
git diff --no-index --ignore-cr-at-eol docs/audits/wdbm-20261226/devices.csv target/wdbm-devices.csv
cargo test --locked --no-default-features --lib -- hid::requests::tests:: hid::rapoo::tests:: hid::autodetect::tests::
cargo test --locked --no-default-features --test driver_inventory
```

脚本从固定版本提取申请表、接收器表，检查人工整理的其他驱动映射中 PID 是否出现在对应文件，并验证本报告涉及的具体规则条件。驱动名按源码复核，型号线索由设备栏整理，供筛选用，疑似共用编号时仍应查原文和描述符。键盘样例使用标准键盘集合加厂商集合，默认 SONiX 为接口 2、33 字节，0C45 为接口 3，FEF9 和 FEFA 选用 65 字节。BY 样例取接口 1、20 字节。报告只复核这个版本，升级后不要把脚本中的固定断言当作新版本验收标准。

v8 文件 SHA-256 为 `8fd98cfe7afdbfa1dbf7f1f0cbdd6b4e4ef70b14b818cc14e4522c10a1431239`。本次执行了 10 项定向单元测试和 1 项驱动清单测试，均通过。未运行整套应用回归和设备真机试读。

设备清单和协议依据来自 [krisgfx9 与 WDBM 社区贡献者](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/c46ba83205b33097d26b7e22fb43f7fad679c5ec)。沿用项目[来源说明](../../../NOTICE.md)和 [GPL-3.0-or-later 许可](../../../LICENSE)。
