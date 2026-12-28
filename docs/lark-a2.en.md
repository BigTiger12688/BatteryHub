# Hollyland LARK A2 wireless microphone

<p align="center"><a href="lark-a2.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/lark-a2.html">🌐 Online docs</a></p>

**Check the transmitters separately.** A plugged-in receiver can have an offline transmitter. Use only live readings from online parts. At startup, wait for a valid sample and check the communication counters in device details.

![One transmitter online](screenshots-en/dashboard.png)

The [scheduled reader](../src/hid/scheduled.rs) uses the HEART_GET query from the [device configuration](../device-library/rules/3547-0411.json) to read the status of both transmitters (TX1 and TX2) from the receiver (RX). The dedicated task starts with a three-second interval. Offline backoff and power policies can extend it. The regular HID scan skips this device. The `BatteryHub.exe --json` command includes the results of the separate query in its output.

## Identifying the interface

The driver accesses only the `FF90:0001` HID collection on USB model `3547:0411`. Both input and output reports must be exactly 64 bytes long, including the report ID `55` in the first byte. Do not prepend an extra zero byte to the buffer passed to the HID API. The camera version (`3547:0412`) does not use this protocol. BatteryHub excludes both products from experimental generic FF90 probing. It also skips devices the user has chosen to ignore and interfaces used for firmware updates.

The only command the driver sends is a status query. Append 57 bytes of `00` to the following sequence to form the full 64-byte output report.

```text
55 AA DD 10 40 00 00
```

The driver skips unrelated or damaged reports during the 750-millisecond input window. If no valid response arrives, the query produces no reading. A timeout never appears as an empty battery in the app.

## Custom decoding

The bundled profile monitors the LARK A2 PC receiver. Custom device sessions do not preload its protocol.

Review the request bytes, approve a single test and check the TX1 and TX2 levels and states. **Periodic monitoring requires a separate confirmation.** You can also download the [LARK A2 profile](custom-device.lark-a2.json) and [replay four sample frames offline](custom-devices.en.md#devices-that-need-a-vendor-query). The generic dual microphone demo uses fictional IDs and cannot be applied directly to hardware.

`3547:0411` permits only the `HEART_GET` request above at a three-second interval. When enabled, the custom profile decodes the same reply collected by the built-in poller. It does not start another polling cycle. Disabling the profile restores built-in decoding. The `3547:0412` camera receiver cannot use this profile.

## Interpreting the response

This example shows the first 23 bytes of a report. The remaining bytes are zero. TX1 is online, unmuted and running on battery at 96%. TX2 is offline. The 96% reading is an example only.

```text
55 BB DD 10 80 00 10 01 00 60 00 00 00 02 01 00 01 00 00 00 00 04 00
```

Offsets start at zero and count from the first byte of the full report.

| Offset | Meaning |
| --- | --- |
| 0–3 | Fixed header `55 BB DD 10` |
| 5–6 | Big-endian payload length, which must be 16–57 bytes |
| 7, 8 | Online flags for TX1 and TX2, respectively. Each is 1 for online or 0 for offline. |
| 9, 10 | Battery percentages for TX1 and TX2, respectively. Each ranges from 0 to 100. |
| 13 | Optional noise reduction level. Values outside 0–3 are ignored. |
| 22 | The mute masks are `01` for TX1 and `02` for TX2. The charging masks are `04` for TX1 and `08` for TX2. |

The `04` at offset 21 in this example has no bearing on the status flags. The `batteries` array keeps a separate entry for each transmitter with the fields `name`, `online`, `percent`, `charging`, `muted` and `full`. For an offline transmitter, `online=false` and `percent=-1`. The driver ignores any stale status bits. For an online transmitter, 0% is a valid reading.

The overall device reading uses the lowest battery level among online transmitters and the charging status of that transmitter. TX1 takes precedence in a tie. When both transmitters are offline, the device reports `connected=false`, `percent=-1` and `charging=false`.

## Verification

The offline tests cover the complete example report, combinations of online and offline transmitters, a valid 0% reading, charging and mute masks, damaged frames and preservation of device state through a JSON round trip.

```powershell
cargo test --lib hid::lark::
cargo test --lib hid::custom::lab::tests::lark_query_profile_replays_the_capture_without_sending_a_command
```

This hardware test sends `HEART_GET` only to matching LARK A2 receivers. It needs no USBPcap driver or administrator rights. The test fails if no valid reply arrives. A valid reply shows the receiver count and the online state, battery level, charging state and mute state of TX1 and TX2. For an offline transmitter, `battery=-1` means no current reading. The receiver can respond even when both transmitters are offline.

```powershell
cargo test --lib hid::lark::tests::attached_lark -- --ignored --nocapture
```
