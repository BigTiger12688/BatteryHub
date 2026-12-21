# 设备支持申请 · Device support requests

[提交申请 / Request support](https://github.com/BigTiger12688/BatteryHub/issues/new?template=device-request.yml) · [查找同款 / Existing requests](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request) · [English](#english)

## 首次申请

1. 只接入需要测试的接收器，唤醒设备。右键托盘图标 → **申请设备支持**，选择设备。把「Wireless Receiver」一类的通用名称改成产品上的完整型号。写清接收器版本、硬件批次和固件版本（如果知道）。
2. 核对连接方式。2.4 GHz 接收器、蓝牙直连和数据线连接可能用三个不同的协议。检查要提交的内容后，打开 GitHub 草稿。保留设备信息栏里的 VID:PID 和 HID 行。如果缺少这些字段，说明设备类型、接入方式和软件能否识别。找不到设备也能申请。
3. 说明 Windows 或哪款厂商软件能显示电量、实际读数、BatteryHub 显示什么、能否协助试读。没有对照就写明尝试过的方法。**首次申请不要求安装抓包驱动。** 不要公开姓名、账号、蓝牙地址、设备序列号、密钥、任务码、完整日志或原始抓包。

## 需要补测时

机器人只检查你提交的文字，不会连接你的电脑。请在原帖补充情况。修改申请正文会重新分类。一个 VID:PID 可能由多个型号共用，请先核对型号、连接方式和接口。

| 初审结果 | 下一步 |
| --- | --- |
| `needs-info` | 选择设备后用「复制信息」补充接口行。只提供软件版本无法识别接收器。 |
| `bluetooth` | 提供 Windows 蓝牙设置与厂商软件的读数，说明是 BLE 还是经典蓝牙（如知道）。无需 USB 抓包。 |
| `listed` | 已匹配驱动 ID，仍需排查固件、连接模式、同 ID 变种、厂商软件占用等。 |
| `vendor` / `auto-detect` | 有相近的厂商或协议规则。按提示在本机对照测试，异常时关闭实验性探测。 |
| `pid-add` | 有复用现有驱动的线索。等维护者核对后试读，不代表已经支持。 |
| `needs-review` | 多种协议可能共用接口，或存在特殊限制。请提供产品与软件的公开链接。 |
| `needs-capture` | 尚无匹配规则。按下方方法补充对照信息。 |

### 如何提供可验证的证据

先确认厂商软件能在**同一种连接方式**下读取电量。在「自定义设备」里按[教程](../docs/custom-devices.md)进行本机对比。厂商软件自动轮询时，打开电量页等待更新即可。每轮只改变一项，记录同一时刻的真实读数。下表仅为示例。

| 轮次 | 参考读数 | 充电 | 观察结果 |
| --- | --- | --- | --- |
| A | 72% | 否 | 一个候选字段为 72 |
| B | 72% | 是 | 电量字段未变，另一个状态位变化 |
| C | 76% | 是 | 候选字段变为 76 |
| D | 76% | 否 | 状态位恢复，候选字段仍为 76 |

设备只有格数时记录 `2/4`，只有低电与正常时记录原文。多部件请逐个改变状态。用新读数做独立验证，不能把同一组样本既用于推断又当作验证。

如果已完成本机分析，可补充这些**已核实、已脱敏**的内容。不会分析时只需说明能否试测。

- 公开协议或开源驱动链接，或在本机验证过的自定义配置。先检查名称和查询数据中是否有私密字段。
- 接口号、Usage Page、Usage、报告类型、报告 ID、长度、偏移是否包含报告 ID。哪份报告提供哪个部件的数据？
- 已确认的电量字段偏移、掩码、单位、范围、充电和离线状态。只分享必要的字段对照，不上传总线记录。
- 需要主动查询时，请说明经确认的只读查询依据、响应特征、序号与校验规则。无法排除配对、固件和设置写入时停止，不要重放未知指令。

收到候选配置后，先在本机试读，和参考读数比对后再启用。请在原申请回复型号、连接模式、读数、充电变化和断开再连接的结果。没有可读数据的设备可能只能标记为待研究。

## English

Right-click the tray icon, select **Request device support** and choose the device. Check the exact model, receiver revision, firmware if known, and connection mode. Keep the VID:PID and HID lines. If these are missing, give the device type and describe detection. Include a reference reading, its source, the BatteryHub result and whether you can help test. No capture driver is needed to file a request.

The bot compares public metadata with the Windows drivers. It cannot access your computer. An ID or layout match is a lead, not a hardware test. Edit the original issue to rerun the check. Related IDs can cover different hardware.

If more evidence is needed, compare the same connection mode in the vendor utility and [Custom devices](../docs/custom-devices.en.md). Change one thing per sample. For example, record 72% unplugged, 72% charging, 76% charging and 76% unplugged. Keep bars and text states in their original units. Change one component at a time and reserve a new reading for independent verification.

If available, share a public protocol reference, a reviewed profile or sanitized field observations. Include interface, usage, report type and ID, offset convention, units, masks and charging or offline flags. Active polling also needs evidence of a read-only query and matching replies. Never replay unknown commands. Keep full traces, logs, addresses, serial numbers, credentials and task codes private. For Bluetooth, start with Windows and vendor readings instead of a USB trace.

Compare any proposed fix against real readings, charging changes and reconnects before enabling monitoring. Reply in the original issue with the result.

## 维护者 · Maintainers

- 本地初审 / Offline review (Windows, repository root)

```powershell
cargo build --locked --example device_request
node --test scripts/device-request.test.mjs
node scripts/device-request.mjs path/to/issue-body.md
```

- 初审调用项目的 Rust 驱动 ID 和协议匹配逻辑。按 `device:vid-pid` 关联历史申请。只更新机器人的一条评论，保留手动标签。
- 仅维护者在核对后添加 `prepare-patch` 标签，可为明确的 SONiX 或 BY 键盘候选生成 `candidate.patch`。在该次 Actions 运行的 Artifacts 下载。仅生成并检查差异文件，不提交代码，不合并。多解、信息不全或无适配表的情况需要人工分析。
- For a single eligible SONiX or BY keyboard candidate, a maintainer may apply the `prepare-patch` label. Download the diff from Actions. Inspect it in a separate branch, run tests, then arrange a real-device trial. No source is changed automatically.
