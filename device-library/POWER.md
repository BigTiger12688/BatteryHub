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

学习到的采样间隔和下降幅度优先于初始提示。曲线补充驱动的物理测量，不能用来伪造充电状态。已发布的曲线名和内容保持不变。修正时新增曲线并在经验证的型号记录中引用。校验不允许更换已有驱动、命令或型号名称。

Learned intervals and steps take priority over initial hints. Each irregular table needs 2–512 points in increasing voltage order. Percentage values increase or stay flat for discharge and rising tables, and decrease or stay flat for topping tables. Add a new curve name for corrections. Existing protocol routes and commands stay pinned. Only validated snapshots from the signed update path can extend the bundled data.

## 读数确认与变化速度 / Confirming changes and learning rates

导出原生设备规则时，放电曲线和电源参数分别保存在 `source.curve` 和 `source.power`。导入时按当前设备库核对。个人规则自行解析电量，即使共用同一个 VID:PID，也不会自动套用另一条规则的曲线。

当设备的原始百分比没变，电压换算结果却突然下降至少 5 个百分点且仍高于低电阈值时，程序会继续核对新报告。确认窗口按上报间隔调整，通常为 20 至 60 秒。每次判定都需要新读数。近期记录优先保留电量变化前后的样本，最后 8 条仍按采样顺序保留。

每块电池独立确认读数。短时切换来源、异常下降或拔线后明显回落时，先保留上次读数，再用不同时间的新报告核对。原始低电读数、充电标志和明确的充满信号优先。档位不插值。原始百分比未变时，单纯的电压回升需要更长的连续观察。只有先在放电曲线的最后一个区间取得读数，且仍在放电、原始值未变，才允许将上限外半个百分点以内的微小波动按曲线顶端处理。

充放电速度分别使用已确认的原始百分比变化，取最近最多 17 个有效区间的每百分点用时中位数，换算成每小时变化。少于 3 个有效区间时显示“样本不足”。休眠、断开和充电状态改变会中断计时。速度仅用于判断跳变，不用于生成新电量。

Native rule exports include the discharge curve and power settings in `source.curve` and `source.power` when present. Imports check them against the installed binding. Personal decoders use their own conversion even if they share a VID:PID with a native rule.

When the raw percentage holds steady and voltage conversion alone drops by at least five percentage points above the low threshold, BatteryHub checks subsequent readings over a 20–60 second window based on report cadence. It needs a fresh reading to confirm the change. Diagnostics retain the latest eight samples and favor transitions when pruning older entries.

Each battery tracks its own evidence. A sudden drop, source change or drop after unplugging may need a second fresh report. Direct low readings, charge flags and explicit full signals take priority. A voltage rebound with an unchanged gauge needs sustained evidence. The upper rounding band extends at most half a percentage point past the curve, only after a reading in its final interval with the same discharging gauge.

Charge and drain rates use the median seconds per percentage point across the last 3–17 valid intervals between confirmed raw gauge changes. Sleep, disconnects and cable changes break the interval. Rates help identify unexpected jumps. They never advance the displayed level on a timer or create intermediate bars.

## 独立读数与曲线复核 / Checking a discharge curve

同一硬件版本的配置只提供换算表。每块电池在本机独立学习，曲线偏差按「电压换算值减去硬件上报值」计算。充电、刚唤醒、插拔过渡、直接低电量和只有电压的样本不参与曲线判定。平稳期指电压和原始档位持续平稳，不能证明设备空闲。判断的是两路读数能否互相印证，不能代替实际容量测试。

- A comparison uses three stable estimates at the same gauge level at least one minute apart. Refreshing the same level replaces its point. Keep at most 12 points for 30 days, bound to the exact discharge table. A restart discards incomplete triplets.
- Evaluate a descending sequence of at least six levels over at least 30 minutes. Require a typical step of at most five points and a span consistent with the steps. The uncertainty band accounts for the gauge step, observed voltage variation at the local curve slope and variation within a triplet.
- A sustained difference marks the pair as divergent. It never determines the winner. In automatic mode an independent fuel gauge takes precedence when explicitly declared. Other devices keep their configured discharge curve where applicable. Invalid voltage, charging and direct low reports remain separate cases.
- Native rules use \`config.calibration\`, personal profiles use \`calibration\`. Options are \`reportedLevel\`, \`curveSource\`, \`preferredSource\` (auto, reported, voltageCurve), \`resolution\`, \`learning\` (comparison learning), \`lowAt\` (known independent low signal threshold), and an optional \`curve\` of 21 strictly increasing mV knots. Use \`source.voltage\`, \`source.low\`, \`source.full\` on personal reports or set them separately on each part. See the MCP schema. Never substitute a personal alert setting.
- Keep up to 24 confirmed events per battery within a year. After charging, wait for two minutes of discharge and repeat confirmation at least ten seconds apart. Each endpoint counts once until the next sustained charge. Compare both inputs at hardware full and known low transitions, recording the preference before observing the result. Each end requires two wins and at least 80% agreement. The better error must be within the uncertainty band and the margin at least eight points and twice the band. These checks cannot certify absolute capacity or accuracy at intermediate levels.
- Each battery learns local timing independently over partial discharges. An uninterrupted traversal of a ten-point band with matched edges, several transitions and a middle reading can train a local residual. The baseline is elapsed-time interpolation between observed edges, never displayed charge. Training uses at least three earlier passes. In automatic mode, validationRuns (3–12, default 3) later tests must support a repeatable reduction in proxy error. maxCorrection (0–3 pp, default 2, zero disables local adjustment) limits the change, tapered at band edges and never beyond the independent reading. Raw and base curve levels over three points apart are excluded from adjustment. Explicit preferences and independent anchor winners take priority.
- learnEndpoints (default true) collects plateau and rapid decline observations. A tail needs a disconnect, a prompt charging reconnect and sustained rise. At least three similar observations are required for either hint. Neither can trigger hardware alerts or label training data. Sleep, gaps and replays do not complete a passage. Only aggregate evidence is reused across restarts, for at most 730 days. The local AI tool returns adaptive fields inside each battery report. Profiles carry options only.
- The analysis CSV keeps the unused estimate in `rejected_curve`. A `source_break` separates a change in measurement source from a real change in discharge rate. Explicit charge signals and direct low readings retain priority.

## 校准来源与复核 / Provenance and checks

- The original fixed-step discharge table is retained from the prior library. Keep its existing hardware references when comparing old and new results. The data comes from the VGN HUB reference implementation. Only a subset of the hardware has been tested locally.
- The irregular voltage tables preserve the former HID++ driver data. Charging and topping values originate from the upstream GPL-3.0 `voltage_charge.h`. See [upstream driver credits](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/src/drivers). The application no longer generates timed percentage ramps for those readings.
- Run `cargo test --locked --lib battery::` and `cargo test --locked --lib hid::custom::catalog::tests`. Compare fresh samples, transitions, sleep, reconnect, low warnings and full charge against independent evidence. The local study reports observed changes, not absolute capacity accuracy.

## 如何核对学习结果 / Checking learned results

- `curveAssessment` 记录曲线来源、可用电压范围、同曲线硬件绑定数和对照记录。绑定数不代表经过实测的设备数。单纯的固定偏差不能判断哪个输入更准确。如果独立的硬件信号不足，且两种输入明显冲突，自动模式保留读数和学习，暂停给出绝对续航时间。
- 自动模式下，只有在连续三个不重叠的有效放电区间中，每段上报值至少下降十个百分点，电压估计却至少上升五个百分点，才会因反向趋势排除曲线。每段至少半小时，需要多次稳定观测。独立端点证据和明确的来源设置优先。短时压降需实际回升才会成为恢复样本，不能推断出负载或电芯容量。
- `runtimeChecks` 对照预测与实际到达学习终点的时间。正偏差表示高估，负偏差表示低估。按最近三次有效周期统计，提前充电不计为耗尽。最近一次误差超过 25%，或最近两次均超过 15% 时，暂缓显示续航并在后台复核。这些数值是保守的工程判据，不能代表实际电池的容量误差。
- 本地只保存硬件标识摘要。相同型号没有可信的序列号、可区分的版本或子设备标识时，无法可靠辨认交换。耗电速度持续显著变化时会重新学习，不会声称已确认换电池。

The local `curveAssessment` includes source, applicable voltage range, matching hardware bindings and independent discharge comparisons. A shared reference table and a steady offset cannot establish absolute charge. Large unresolved differences suspend absolute runtime estimates. Three separate intervals of at least 30 minutes with a reported drop of at least ten points and a curve rise of at least five can disqualify the curve in automatic mode. Explicit preferences and corroborated hardware milestones take precedence.

`runtimeChecks` compares frozen predictions with the time actually observed to the learned endpoint over the last three qualifying cycles. Early charging does not count as exhaustion. Positive bias means overestimation. A relative error above 25% on the last cycle or above 15% on each of the last two suppresses the estimate while checks continue. These are engineering safeguards, not capacity measurements. Identity digests remain local. Without distinguishing hardware evidence, a sustained change in discharge rate prompts relearning but cannot confirm battery replacement.
