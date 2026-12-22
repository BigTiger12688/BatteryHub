# Battery reporting characteristics · 电量上报特征

[中文开发说明](../docs/development.md) · [English guide](../docs/development.en.md)

设备库只提供可校验的数据。所有驱动共用显示判断。只有同一电芯、硬件版本和报告含义经过核对时，才应复用电压表。不要因为同一品牌、接口或相近电压就套用其他型号的曲线。

A signed model binding may supply optional hints in `power`. The example below is illustrative. Confirm the report semantics and hardware revision before sharing a calibration. A similar voltage, brand or USB interface is insufficient evidence.

```json
{
  "power": {
    "sampleSeconds": 15,
    "stepPercent": 5,
    "chargeSignal": true
  }
}
```

| 字段 / Field | 用途 / Meaning |
| --- | --- |
| `sampleSeconds` | 初始有效采样间隔，1–1799 秒。Initial observation cadence in seconds. Does not change polling. |
| `stepPercent` | 常见非充电下降幅度，1–50 个百分点。A drop-size hint in percentage points. Never rounds the displayed value. |
| `chargeSignal` | 是否有明确充电标志。When omitted, observed start and stop transitions inform confidence. This hint cannot set the live charging flag. |
| `curve` | 型号记录顶层的曲线名。A model-level reference to 21 increasing mV readings at 0%, 5%, …, 100% in the document's `curves`. Only applicable to discharging samples with valid voltage, outside the direct low-alert range. |
| `power.voltageOnly` | 仅有电压时由驱动调用。Irregular discharge points as pairs of mV and tenths of a percent. For example, `[3758,500]` represents 50%. |
| `power.chargeCurve` | 仅用于电压来源。Voltage-only charging calibration with `rising` and `topping` point tables. Use the second table after observing `peakMv` and a fall of at least `dropMv`. |

### 百分比与放电曲线冲突 / Conflicting readings

设备同时上报百分比和电压时，如果放电曲线与上报值相差至少 15 个百分点、把未满读数换算成 100%，或把正常读数降到低电阈值及以下，软件会放弃这次换算。连续放电时，已经采用上报值后，重新进入曲线范围本身也不能让电量回升。15 个百分点相当于表中三个区间，是软件的保守判断，无法用它推断电芯的实际误差。只有电压的设备仍按各自的电压表估算。

When both percentage and voltage are available, BatteryHub skips discharge estimates that differ from the gauge by at least 15 percentage points, turn a partial reading into 100%, or push a normal reading into the low-alert range. Once the gauge is used, re-entering the curve alone cannot raise the reading during continuous discharge. The 15-point guard spans three table intervals and is a display policy. It does not measure cell accuracy. Voltage-only devices still use their own tables.

学习到的采样间隔和下降幅度优先于初始提示。曲线补充驱动的物理测量，不能用来伪造充电状态。已发布的曲线名和内容保持不变。修正时新增曲线并在经验证的型号记录中引用。校验不允许更换已有驱动、命令或型号名称。

Learned intervals and steps take priority over initial hints. Each irregular table needs 2–512 points in increasing voltage order. Percentage values increase or stay flat for discharge and rising tables, and decrease or stay flat for topping tables. Add a new curve name for corrections. Existing protocol routes and commands stay pinned. Only validated snapshots from the signed update path can extend the bundled data.

## 校准来源与复核 / Provenance and checks

- The original fixed-step discharge table is retained from the prior library. Keep its existing hardware references when comparing old and new results. The data comes from the VGN HUB reference implementation. Only a subset of the hardware has been tested locally.
- The irregular voltage tables preserve the former HID++ driver data. Charging and topping values originate from the upstream GPL-3.0 `voltage_charge.h`. See [upstream driver credits](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/src/drivers). The application no longer generates timed percentage ramps for those readings.
- Run `cargo test --locked --lib battery::` and `cargo test --locked --lib hid::custom::catalog::tests`. Compare fresh samples, transitions, sleep, reconnect, low warnings and full charge against independent evidence. The local study reports observed changes, not absolute capacity accuracy.
