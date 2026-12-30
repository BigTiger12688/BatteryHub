# Check left, right and case battery levels for AirPods on Windows

Each earbud and the charging case can report at a different time. To decide what needs charging, check the timestamp and source for each part in BatteryHub.

## Get a fresh case reading

1. Connect the AirPods to the PC in Windows Bluetooth settings. Check that they are using the PC, then refresh the BatteryHub **Dashboard** once.
2. Open the earbud card. Under **Reading source**, check the level, time and step for each earbud.
3. Pause playback, put both earbuds in the case and open the lid near the computer. Refresh again. Look for a new timestamp on the case. Closing the lid can stop case reports.

If you have several pairs of the same model, put the others away from the PC. BatteryHub skips ambiguous broadcasts to avoid attributing one pair’s battery to another.

## Why the level jumps from 80% to 70%

| Source | What the report tells you |
| --- | --- |
| Bluetooth broadcast (BLE) | Supported models report in 10% steps. Refreshing more often cannot recover an intermediate 76% from that packet. |
| Headphone notification (AAP) | With a compatible bridge, a Bluetooth Classic connection and a valid notification, some parts report in 1% steps. The earbuds still decide when to update. |

BatteryHub recognizes installed NTPodsAAP, PodPilotAap and MagicAAP bridges. It ships without them. For approximate levels, use broadcasts and leave Windows security features enabled.

## Charging changes before the number does

Suppose the left earbud reports 76% over AAP, then a broadcast says 80% and charging. When readings are close, BatteryHub can briefly keep the finer 76% while showing the new charging state. Check both timestamps to see which message supplied each value.

Learn about [battery analysis](battery-readings.en.md) or [set an alert for your headphones](battery-alerts.en.md).
