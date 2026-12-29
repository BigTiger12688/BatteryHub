# 2026-12-29 设备库与品牌检索核对

## 如何复查

从 [a43404b](https://github.com/BigTiger12688/BatteryHub/tree/a43404bea2b6fd4ae36b51a14c81500202c46349) 的 2,161 份规则出发，新增 799 份，合计 2,960 份。本批保留了原有规则文件。按图标分为鼠标 572、键盘 111、耳机 80、手柄 33、麦克风 1、通用电池 2。

[本批规则清单](profiles.tsv)每行对应一个 JSON 文件。`id` 是接口的 VID:PID，`device` 把同一读取路径的接收器、有线连接或硬件变体归组。本批有 652 个分组，其中 46 个沿用了已有编号。一个接收器可能对应多款产品，一款产品也可能有多个固件版本。请分别统计文件、分组和具体型号。

[品牌索引](../../../src/hid/custom/catalog/model_names.tsv)为 714 个编号或系列补充 817 条名称，另从每条配置提取适用的型号。索引只影响显示和检索。搜索时，同一个接收器下的不同品牌各自匹配，品牌词和型号词必须指向同一条名称。个人编辑过的名称保留优先级。

## 与设备申请交叉核对

本轮检查了 [krisgfx9/Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/c46ba83205b33097d26b7e22fb43f7fad679c5ec) 的 948 份新版申请和 2,662 份可提取编号的旧版申请。此前按具体型号统计的 [10 款设备](../wdbm-issues-20261229/README.md) 保持单独记录。

[申请接口回放](request-layouts.tsv)收录了与本轮新增编号重合的 149 份申请，涉及 51 个编号。每个接口依次为接口号、Usage Page、Usage、输入长度、输出长度、Feature 长度，均为十进制。仅记录公开问题号和数字参数，未收录用户名、路径、蓝牙地址和报文内容。

- 43 个编号至少有一份申请满足某条通用读取流程的接口、用法和长度条件。这里还没有判断设备名称、同组接口、版本和报告 ID。
- 按申请机器人的完整条件回放，35 份申请得到 `layout-match`，对应 20 个编号。其余结果分别是 50 份 `id-only`、38 份 `shared-id`、18 份 `layout-mismatch`、5 份 `needs-info`、3 份 `needs-review`。
- 以上统计的是软件能检查的接口条件。设备读数、充电标志与离线行为仍由实际回包决定。同名、同编号或上游标签都不单独作为合并设备或发送查询的依据。

| 申请 | 规则 | 接口差异 |
| --- | --- | --- |
| [5298](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/5298) | [`1038:1624`](../../../device-library/rules/1038-1624.json) | Apex Pro Mini Wireless，读取 FFC1:0001 上的主动报告 |
| [4748](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4748) | [`1038:1646`](../../../device-library/rules/1038-1646.json) | Apex Pro TKL Wireless，使用 FFC0:0001 的输入和输出接口 |
| [1635](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/1635) | [`248A:5B4A`](../../../device-library/rules/248A-5B4A.json) | FF05:0001 上的 9 字节报告可进入被动解析 |
| [4325](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4325) | [`248A:5B4A`](../../../device-library/rules/248A-5B4A.json) | 只有 FF01:0000 的 33 字节厂商接口，不能套用 9 字节规则 |

## 协议资料

清单的 `source`、`file`、`line` 分别对应下表的资料版本、相对路径和行号。每条记录保留一处主要参考，便于回查硬件编号、报文布局和设备型号。搜索名称还参考了 [openrazer/openrazer](https://github.com/openrazer/openrazer/tree/d2ef6275b0a4b8accc30df10993dd0c2ed7f26dd)、设备申请与本项目既有记录。

| 标记 | 资料版本 | 规则文件 |
| --- | --- | ---: |
| `fer` | [ferloom/Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor/tree/c023afc9ad0bcd4cea747b6e31e39ff00ea09537) | 509 |
| `oct` | [sentryCyberSec/Octans](https://github.com/sentryCyberSec/Octans/tree/d1cbb16ccf71083e98f905e0959ddb1ad5e63056) | 99 |
| `my` | [wushuai0802/myfinder-device-battery](https://github.com/wushuai0802/myfinder-device-battery/tree/1ef6b8cf08a551799cd6e92d0a4ae83b6c7d0331) | 71 |
| `halo` | [HeyOkay/HaloBattery](https://github.com/HeyOkay/HaloBattery/tree/ee15d11bf5a360d84db7ef44b9a38930b18ec0fb) | 53 |
| `tray` | [qu1ncky/BatteryTray](https://github.com/qu1ncky/BatteryTray/tree/9f7e6da5298e054c82298232e9c62c8bfd110e6b) | 48 |
| `brim` | [MoFeng2223/BrimDeck](https://github.com/MoFeng2223/BrimDeck/tree/3c2494d965315427f25feaa84560073f6a4c19d6) | 13 |
| `hb` | [DillanCidral/Joule](https://github.com/DillanCidral/Joule/tree/0c6d1ffcf229e0e99bf4a955b7ffb45cdfd39379) | 6 |

## 本地复查

在仓库根目录运行以下命令。报文回放使用内存中的字节序列，申请测试还会反转接口顺序，避免把第一条接口误当作唯一候选。运行时的配置仍然从设备库加载。

```powershell
cargo test --locked --lib -- coverage_tests
cargo run --locked --example device_trial -- validate-library
node --test frontend/tests/device-search.test.mjs
```
