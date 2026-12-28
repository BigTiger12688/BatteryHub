### beyerdynamic 拜亚动力 · 22 款蓝牙耳机和 MMX 150 wireless 接收器

[下载 Windows 试验版 ZIP](https://github.com/user-attachments/files/36927967/BatteryHub-beyerdynamic-22-33-test.zip) · [MMX 150 接收器测试步骤及反馈入口](https://github.com/BigTiger12688/BatteryHub/issues/33#issuecomment-8150520334) · [配套客户端源码](https://github.com/BigTiger12688/BatteryHub/tree/d172511fc38dc76a12961af09bdfc554a0ecfb23)

**目前试用需要配套的 Windows 试验版客户端。下一个正式版也会内置这些读取功能，届时可直接升级使用。** 这 6 份 JSON 是设备库规则，试验包已包含全部文件，无需手动导入。只把 JSON 复制到现有正式版，无法启用新增的蓝牙读取协议。

退出原版 BatteryHub，将 ZIP 完整解压到新文件夹，保留随包的 `device-library`，再运行 `BatteryHub.exe`。这是未签名的测试构建，当前已通过离线回放，尚待真机验证。

| 设备库规则 | 型号和连接方式 |
| --- | --- |
| [2E50-0035.json](./2E50-0035.json) | **MMX 150 wireless · 2.4 GHz USB 接收器**，仅限 `2E50:0035` |
| [beyerdynamic.json](./beyerdynamic.json) | 蓝牙 · MMX 100 / 130 / 150 wireless、AVENTHO Y、AMIRON 100 / 200 / 300 / ZERO |
| [beyerdynamic-gaia.json](./beyerdynamic-gaia.json) | 蓝牙 · MMX 230 wireless、AVENTHO 100 / 200 / 300 |
| [beyerdynamic-verio.json](./beyerdynamic-verio.json) | 蓝牙 · VERIO 200 |
| [beyerdynamic-miy.json](./beyerdynamic-miy.json) | 蓝牙 · Amiron wireless、Aventho wireless、Blue BYRD 初代、Lagoon ANC、Xelento wireless 初代 |
| [beyerdynamic-bhp.json](./beyerdynamic-bhp.json) | 蓝牙 · Blue BYRD 二代、Blue BYRD ANC 二代、Xelento wireless 二代、Free BYRD |

**MMX 150 wireless 请优先测试 2.4 GHz 接收器。** 先断开电脑与耳机的蓝牙连接，拔掉充电线，确认耳机通过接收器出声。试验版会先尝试读取一次当前输入报告，再监听后续变化。接收器固件是否会上报电量仍待确认，蓝牙读数不能验证 USB 读取。

请在 [#33](https://github.com/BigTiger12688/BatteryHub/issues/33) 回复是否能看到耳机、有没有百分比、数值是否变化即可。其他型号可以在本帖注明型号、连接方式和读数。无需抓包或上传日志。

**English**  
The six JSON files are bundled device-library rules. Use the matching Windows test client for now. The next stable release will also include these readers. Hardware validation is pending. For the MMX 150 wireless, please try the USB receiver alone with Bluetooth disconnected and report the result in [#33](https://github.com/BigTiger12688/BatteryHub/issues/33). No packet capture or logs are needed.

Protocol references · [PairFree](https://github.com/Omega-Destroyer/PairFree/blob/67877f47ebce79ce2893799384f36ee48eb0e36e/docs/beyerdynamic/PROTOCOL.md) · [mmx150d](https://tangled.org/skilet.ro/mmx150d) · [Realtek HID](https://github.com/rtkconnectivity/RTL87x3E-Common-SDK/blob/ae842d07494ac53cf966e34684804baeed86676e/src/sample/bt_audio_trx/usb/app_hid_report_desc.h#L184-L210)

ZIP SHA-256 `F702EC9958B98E44EBCEEAF137B73849A675A237D34CAAD77D88B8C27BB036BC`
