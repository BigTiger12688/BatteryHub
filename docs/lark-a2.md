# 猛玛 Hollyland LARK A2 无线麦克风

<p align="center"><strong>简体中文</strong> · <a href="lark-a2.en.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/lark-a2.html">🌐 在线文档</a></p>

[定时读取器](../src/hid/scheduled.rs) 按[设备配置](../device-library/rules/3547-0411.json)发送 HEART_GET 查询，读取接收器 RX 报告的两支发射器 TX1 和 TX2。桌面端的独立任务每 3000 毫秒查询一次，常规 HID 扫描会跳过此设备。命令行 `BatteryHub.exe --json` 会合并独立查询的结果。

## 接口识别

仅访问 USB 型号 `3547:0411` 的 `FF90:0001` HID 集合，输入和输出报告长度都必须为 64 字节。长度包括首字节的 Report ID `55`。不要在 HID API 传入的缓冲区前再加一个零字节。相机版 `3547:0412` 不适用此协议。两种产品都不参与实验性的通用 FF90 探测。用户忽略的设备及固件升级接口也会跳过。

唯一发出的命令是查询状态。以下字节后补 57 个 `00`，组成完整的 64 字节输出报告。

```text
55 AA DD 10 40 00 00
```

程序在 750 毫秒的输入等待窗口中跳过无关或损坏的报告。若未获得有效回复，本次查询不产生读数。界面不会把超时解释为电池耗尽。

## 自定义解析

LARK A2 电脑版由设备库规则日常监测。自定义设备不会预填此型号的协议。

先核对请求字节，确认一次试读，再检查 TX1、TX2 的电量和状态。**定时监测需要另行确认。** 也可以下载 [LARK A2 配置](custom-device.lark-a2.json)，先[离线回放四组样例](custom-devices.md#需要厂商查询命令的设备)。普通双麦克风演示使用虚构编号，不能直接用于实物。

`3547:0411` 只允许使用上面的 `HEART_GET` 和 3 秒间隔。启用后，自定义规则解析设备库规则的轮询取得的同一份回包，不会另开一轮定时查询。停用自定义规则后恢复内置解析。相机版 `3547:0412` 不接受此配置。

## 回复与显示

示例的前 23 个字节如下，其余位置补零。TX1 在线，电量 96%，未静音且未充电。TX2 离线。这里的 96% 是协议示例值。

```text
55 BB DD 10 80 00 10 01 00 60 00 00 00 02 01 00 01 00 00 00 00 04 00
```

所有偏移量都从完整报告首字节开始，以 0 为起点。

| 偏移 | 含义 |
| --- | --- |
| 0–3 | 固定头 `55 BB DD 10` |
| 5–6 | 大端负载长度，必须为 16–57 字节 |
| 7、8 | TX1、TX2 的在线位，各自为 1 在线或 0 离线 |
| 9、10 | TX1、TX2 的电量，各自为 0–100 |
| 13 | 可选降噪等级，0–3 以外的值忽略 |
| 22 | TX1、TX2 的静音掩码依次为 `01`、`02`，充电掩码依次为 `04`、`08` |

示例中偏移 21 的 `04` 不参与状态判断。两支发射器的信息分别保留在 `batteries` 数组中。每项有 `name`、`online`、`percent`、`charging`、`muted` 和 `full`。离线时 `online=false` 且 `percent=-1`，忽略可能残留的状态位。在线时 0% 是有效电量。

设备电量采用在线发射器中的较低值，并跟随该发射器的充电状态。电量相同时 TX1 优先。两者均离线时，设备状态为 `connected=false`、`percent=-1`、`charging=false`。

## 验证

离线测试覆盖完整示例、发射器组合、在线零电量、充电和静音掩码、损坏的帧，以及设备写入并读回 JSON 后的状态一致性。

```powershell
cargo test --lib hid::lark::
cargo test --lib hid::custom::lab::tests::lark_query_profile_replays_the_capture_without_sending_a_command
```

下面的硬件测试只向匹配的 LARK A2 接收器发送 `HEART_GET`，无需 USBPcap 或管理员权限。没有有效回包时测试失败。收到有效回包后，测试会显示接收器数量，以及 TX1 和 TX2 的在线状态、电量、充电和静音状态。离线时 `battery=-1` 表示没有当前读数。即使两支发射器都离线，接收器仍可能正常响应。

```powershell
cargo test --lib hid::lark::tests::attached_lark -- --ignored --nocapture
```
