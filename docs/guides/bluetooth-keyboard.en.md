# Bluetooth keyboard connected but no battery level in Windows

A keyboard can send keystrokes even when the current connection supplies no battery information. Check the connection and the time of the last reading before removing a pairing.

## Check which computer receives the keys

1. On a multi-device keyboard, select the Bluetooth slot paired with this PC. If the switch offers BT1, BT2 and 2.4G, note the active position.
2. Look at the device in Windows Bluetooth settings. **Paired** means Windows remembers it. Type a few characters in Notepad to check that this PC receives them.
3. Clear the filters in BatteryHub’s **Dashboard** and check hidden and offline entries. Wake the keyboard, refresh once and open its details to check the last battery update.

## Narrow down the missing reading

| What you see | What to check |
| --- | --- |
| Windows has a value but the card shows an old one | Compare names, connections and timestamps. Look for a second card receiving the new readings. |
| Neither shows a level | Check whether the keyboard reports battery data over Bluetooth. A charge indicator on the keyboard can work locally without sending a value to the PC. |
| A reading appears only with the receiver | Follow the [receiver ID check](wireless-mouse-battery.en.md). Bluetooth and USB receivers use different paths. |

## Two entries appear after pairing again

Keep both records for now. If you own two identical keyboards, wake one at a time and watch which card updates. Give each a distinct alias such as Desk or Living room. If you own just one, review alerts and history on the older entry before removing anything.

A keyboard may stay at the same percentage for a long time. Check the [sample log](battery-readings.en.md) to see whether new reports are arriving.
