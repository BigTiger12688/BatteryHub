# Reading HID battery levels on Windows

Each device stores queries, retry timing and response layouts in [its own rule file](../../device-library/rules). In the [Q10 Max receiver rule](../../device-library/rules/3434-D030.json), `config.endpoints` selects the interface and paired device, and `templates` defines how to request and read levels. Edits are personal overrides. Reset a rule to use the supplied values again.

**Check the path first.** Look up the model and hardware ID in Device library, then confirm the connection and interface. Communication and power separates polling, incoming reports and cache hits. USB capture can compare both directions. Check the report ID and trailing zero bytes. Do not replay commands intended for another product.

![Complete HID reports](../../docs/screenshots-en/usb-capture.png)

<p align="center"><a href="README.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/drivers.html">🌐 Online docs</a></p>

The Rust drivers in this directory are based on the [upstream device protocols and device tables](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/src/drivers). The protocol notes, device IDs and some test data were compiled by krisgfx9 and community contributors. See the [upstream credits and individual protocol files](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/2c90c5c0b35dce82df7c3b0258453d1f63767e13/README.md#credits) for attribution. This port uses the repository’s [GPL-3.0-or-later](../../LICENSE) license.

## Checking whether BatteryHub can read your device

1. Run `.\BatteryHub.exe --dump` in the application directory. Find the receiver or wired device and note its `VID:PID`, HID usage page, usage and Input, Output and Feature report lengths. This HID inventory excludes serial numbers, interface paths, device names and keystrokes.
2. Wake the peripheral and run `.\BatteryHub.exe --list`. If the vendor’s software has the interface open, close it and try again. In Bluetooth mode, BatteryHub can also read battery properties provided by Windows. See [windows_devices](../windows_devices.rs).
3. Run `.\BatteryHub.exe --json` to check the device state. Valid percentages range from 0 to 100. A value of `percent = -1` means no reliable reading is currently available. A value of `connected = false` means the driver detected an offline device. Some receivers report both sleeping and powered-off devices as offline.

### Why can the percentage differ from the vendor app?

One receiver reported 75% and 65% at the same 3995 mV. The matching [library](../../device-library/rules/) curve yields about 74%. The [shared decision logic](../battery.rs) uses observations to confirm changes. See [development and diagnostics](../../docs/development.en.md).

On unambiguous DA and compatible Compx status channels the [desktop app](power.rs) listens for valid replies. After about five seconds without a new sample, it checks the active endpoint separately. A responding receiver may report sleep and power-off identically. In that case the device can appear asleep for up to 30 minutes after its last reading. When the receiver disappears, subsequent scans confirm disconnection.

### Why does the battery stay visible during short pauses?

When a device with a live reading enters sleep, the dashboard and tray retain its level and position for up to 60 seconds. Device details identify the last reading. Cached values cannot trigger alerts or create history samples. Further sleep reports do not extend the deadline. Fresh data replaces the display immediately. After a minute of sleep, the device appears asleep and no longer contributes to the tray minimum. Confirmed disconnections and saved readings loaded at startup get no grace period.

Devices sold under the same name may differ by production batch, receiver or firmware. The table lists a selection of models with battery-reading code. See the linked matching logic for exact product IDs, interfaces and report length requirements. Adding a device name alone cannot make hardware with an incompatible protocol report its battery level.

| Family | Devices and scope | Implementation and limitations |
| --- | --- | --- |
| VGN / VXE | F2 Master, F2 Master+, F1 SE, Y2, Dragonfly 3, V87, V98, N75, V108, S87, N87, Neon and others | [vgn.rs](vgn.rs) matches 108 VID/PID pairs across ten protocol families using the VHUB table. Some models cannot report battery levels while plugged in. |
| Keychron | Link, Link-KM, Ultra-Link, TurboLink, selected M series mice, BM25, Nape Pro, Q10 Max, K5 Max, K8 Max, Q6 Ultra 8K | [endpoints.rs](endpoints.rs) uses 51 06, B2/A4, A7 31 or the Launcher protocol depending on the interface. Keyboard firmware must respond to battery requests. When the receiver confirms that a keyboard is online, it stays online even if the current scan yields no battery reading. |
| Logitech | Selected Unifying, Bolt, LIGHTSPEED and Nano receivers and G series headsets | [logitech.rs](logitech.rs) reads HID++ 1.0 registers and HID++ 2.0 features 1004, 1000, 1001 and 1F20. Percentages calculated from voltage are estimates. |
| Logitech / Sony headsets | G735, G321, G325, G522, PRO X 2, ASTRO A20 X, INZONE H9 II / H5 / Buds | [headsets.rs](headsets.rs) supports the corresponding USB receivers. For INZONE Buds, the main reading is the lower available earbud level. Details show both earbuds and the charging case separately. |
| CHERRY / ATK / VGN / VXE / I-CHIP | Selected MX 3.0S, MX-LP 2.1, V75X, Z87, V100, S99, V98, VXE75 and other keyboards, plus the Redragon M999 receiver | [flow.rs](flow.rs) actively queries Evision wireless keyboards prone to waking up at most once every ten minutes. I-CHIP receivers may return only cached readings. |
| Mice | Selected VXE R1, Redragon, Pulsar, Hitscan, ATK, Attack Shark R11 Ultra, CHERRY XTRFY, Corsair Sabre, Thunderobot, WLMouse, Glorious, LAMZU, Arbiter and VAXEE models | [mice.rs](mice.rs) checks interfaces and reports separately for CompX, BITMOUSE, Holtek, DriverCore and other protocols. Known wired and receiver variants of the same device share an identifier. |
| Rapoo | VT0 / VT1 / VT2 / VT3 / VT3S / VT7 / VT9 and selected Max, Pro and Air versions | [rapoo.rs](rapoo.rs) listens for battery reports on FF00:0002. Each wait lasts up to five seconds, so it may miss reports sent at longer intervals. Older receivers may omit the percentage while charging. |
| AJAZZ / AULA | AJ200 / AJ200P mice, AK820 MAX, F87 Pro V2C, F99 MAX and selected F75 / F87 / F99 keyboards, A7Pro headset | [receivers.rs](receivers.rs) also checks the report layout when devices share an ID. F99 MAX and A7Pro require a matching vendor device name. |
| MCHOSE | Selected A5 Pro / Pro Max and K7 V2 Ultra+ mice and keyboards with a 41E4 receiver | [receivers.rs](receivers.rs) reads mouse Feature reports or status frames with checksums. Some keyboards keep reporting an old value while charging, so BatteryHub hides percentages below 100% during that time. |
| MCHOSE | G7 wireless mouse (2.4 GHz receiver `A8A5:2255`) | [shared.rs](shared.rs) checks the product name `MCHOSE G7` and interface `if2 FF01:0010` to distinguish it from keyboards with the same ID. Battery parsing was checked against [community reports](https://github.com/BigTiger12688/BatteryHub/issues/4). Charging and wake behavior still need hardware testing. |
| DAREU | A84, A980 Pro, EK75 Pro, A950 Wing, EM901X and their receivers | [flow.rs](flow.rs) distinguishes the A84 and Togran multi-slot protocols by interface and report length. [receivers.rs](receivers.rs) reads voltage from the A950 Wing. For the EM901X, Windows must be able to match the model’s Input and Feature report interfaces unambiguously. |
| SteelSeries | Selected Aerox 3/5/9, Prime, Rival, Arctis, Nova and GameBuds models | [vendor.rs](vendor.rs) matches devices by receiver. Some devices report battery levels in steps. |
| Razer | Selected Viper, BlackWidow, BlackShark, Barracuda, Nari and other models | [razer.rs](vendor/razer.rs) reads the HyperSpeed keyboard and mouse slots separately. [flow.rs](flow.rs) enables forwarding only for headset queries and turns it off after the read. |
| HyperX | Selected versions of Cloud II / III, III S, Stinger Core, Flight, Alpha, Pulsefire Haste, Dart and others | [flow.rs](flow.rs) distinguishes HP and Kingston models. For 0951:1718 it performs a preliminary read on the same control channel. For 03F0:0D93 it waits 15 seconds after initial detection before polling and increases the interval after repeated failures. |
| Corsair | Selected VOID headsets and Slipstream receivers using the Bragi protocol | [flow.rs](flow.rs) can read multiple devices on the same receiver separately. |
| Jabra | Selected Evolve headsets and Link receivers, VID 0B0E | [flow.rs](flow.rs) uses the FF00 vendor interface to distinguish direct USB connections from headsets connected through a receiver. DECT base stations are excluded. |
| JBL | Quantum 350, 360, 520, 600, 610, 650, 800, 810, 850, 910, 950 and selected X variants | [flow.rs](flow.rs) distinguishes HIDv1 from FF12 Feature reports. Some models report only the battery level. |
| ASUS ROG / TUF | Selected Azoth, Falchion, Strix Scope, Harpe, Keris, Gladius, Pelta, Delta II, Cetra Open and other models | [rog.rs](vendor/rog.rs) locates readings by interface, report ID and model. For Omni receivers, it checks the pairing table first and skips empty channels. |
| Cooler Master / NZXT / Akko / AJAZZ / MCHOSE | MM712, MM731, Lift Elite, V9 Dash Pro, Dash V9 Ultra, AK992, G3 V2 | [flow.rs](flow.rs) matches by VID, PID and interface. It also reads millivolts for the Lift Elite. The G3 V2 shares one history across wired and receiver connections. |
| PlayStation | DualShock 4, DualSense, DualSense Edge | [Bluetooth polling](playstation.rs) is passive by default. Reduced reports omit battery data. Games can enable full reports, or users can opt in to a calibration read in device recognition settings. |
| Switch Pro / Steam / 8BitDo | 057E:2009 in Switch mode, selected Valve Steam Controllers, 8BitDo Ultimate, Pro, SN30, SF30 and Retro 87 keyboards | [flow.rs](flow.rs) only listens for Switch and Steam reports. For 8BitDo, it handles gamepad status and receiver queries separately. |
| GameSir, Flydigi, BEITONG, MOJHON | Nova, Cyclone, G7, SAPJOY, Vader 5 Pro, Apex 5 / 6 and the KP series | [flow.rs](flow.rs) checks the model, interface and response format. If only a charging flag is available, the battery level stays unknown. |
| Logitech G435 | 046D:0ACB, 046D:0ADF, 4C4A:4155 | [flow.rs](flow.rs) estimates the first two devices’ levels from voltage and the third from Bluetooth calibration and audio duration. 0ACB requires experimental queries. BatteryHub defers reads when it detects audio activity. A query may briefly interrupt both playback and microphone input. |
| Sony PULSE, ASTRO | PULSE Explore, 3D, Gold, Platinum and multiple generations of A20 and A50 | [flow.rs](flow.rs) listens for status reports and shows each PULSE Explore earbud separately. [flow.rs](flow.rs) supports several base stations. |
| AKG, Alienware, Audeze, ENDORFY, Turtle Beach | N9 Hybrid, AW920H, Maxwell, Viro Wireless, Stealth 700 Gen 3 | [flow.rs](flow.rs) uses native USB control reports and reassembles fragments. |
| Other headsets and microphones | AULA, MCHOSE, XIBERIA, ATK, VGN, Poly, MAONO, Fractal, ROCCAT, MOONDROP and others | [flow.rs](flow.rs) and [flow.rs](flow.rs) validate products, reports and responses. Some models provide only a charging state or a battery level in steps. |

## Keyboard and mouse protocols and experimental detection

The [keyboard and mouse driver index](../../docs/driver-input.tsv) lists the Rust module, porting status and known limitations for each upstream source file. A status of `ported` means the main read sequence is implemented. A status of `partial` indicates differences in some variants, report layouts or fallback paths. Individual devices still need hardware testing.

- [shared.rs](shared.rs) handles Rongyuan’s separate keyboard and mouse slots, fragmented RAWM reports and several shared protocols. For 3151 receivers it queries the mouse model only when the keyboard slot is empty. [rapoo.rs](rapoo.rs) handles passive VT series reports separately from VT3SE queries across two interfaces.
- [boards.rs](boards.rs), [gaming.rs](gaming.rs) and [special.rs](special.rs) handle devices from SONiX, NuPhy, Wobkey, Pulsar, Bloody, Finalmouse, Zowie and others, along with their dedicated interfaces.
- [Voltage calibration data](../../device-library/POWER.md) supports irregular discharge, charging and topping curves. Displayed changes require observed readings.
- [safety.rs](safety.rs) handles the ignore list and firmware update interfaces. It records unidentified wireless keyboards and mice during normal enumeration. Viewing this list sends no additional queries.
- Experimental detection in [autodetect.rs](autodetect.rs) is off by default. When enabled, it queries only known report layouts, skips blocked or ambiguous interfaces and increases the polling interval after repeated failures. It saves successful matches by VID, PID and protocol name in `hid-families.tsv` in the data directory. The HID++ module handles unlisted Logitech models separately to avoid sending commands intended for other vendors. Vendor-specific interfaces can have identical layouts but different meanings.

## Can an older app use a library-only update?

Check the actual interface, messages and battery units. An independent rule can add a model that uses capabilities the app already has. Check compatibility before replacing a route or introducing another system transport. Multiple devices can share a hardware ID.

For example, a client with paired GATT profile support can pick up another controller that uses an existing battery query from the signed library. Give the rule a unique `id`, set `key` to the same value and set `fixedSteps` to `true`. List the exact Bluetooth names in `system.names` with lowercase ASCII letters and remove `prefix` and `product`. Keep the request, service, characteristic and polling policy intact. Set `fields` from recorded replies. The app skips known keyboards and mice, unpaired endpoints and ambiguous addresses. Adding names does not start a nearby device scan.

Run the [compatibility check](../../examples/library_compat.rs) from a clean checkout of the **receiving client**. Point it at the candidate library in a separate directory. For an earlier checkout, copy just this example into its `examples` directory. Keep its original code and bundled rules, and use a separate Cargo target directory. Checking a new build against its own data only tests that build.

```powershell
cargo run --locked --example library_compat -- ..\candidate\device-library --explain --require-newer
```

- Compare the versions, rule counts and digests under `bundled` and `candidate`. The `added`, `modified` and `removed` lists identify the changed rules.
- `rulesCompatible` records whether the receiving engine accepts the entire candidate. A rejection returns exit code 2. With `--explain`, the tool checks subsets in memory. `rejectedAlone` lists changes that also fail individually. `remainingTogether` records the result of rechecking all remaining changes together. These checks can take several minutes and leave every rule intact.
- `versionIncreased` is a separate check. With `--require-newer`, compatible rules with an unchanged or lower version return exit code 3. Omit that flag when comparing work in progress.

The check runs offline without touching hardware or publishing an update. Release signing, personal import and physical device readings need separate verification.

## Replay a new rule with JSON

When the existing HID operations cover a device, put its standalone rule in [device-library/rules](../../device-library/rules) and the offline cases in [tests/fixtures/hid-replays](../../tests/fixtures/hid-replays). Only the rule ships with the device library. Start with the [362D:D107 example](../../tests/fixtures/hid-replays/362D-D107.json) and run the following command without connecting a device.

```powershell
cargo test --locked --lib library_replays
```

- Set `layout` to the interface number, hexadecimal usage page and usage, and input, output and feature report lengths in bytes. List interfaces to skip in `rejectLayouts`. The zero-based `flow` index defaults to the first flow.
- In `queries`, list operations and request bytes in execution order. If the rule uses `padOutput`, set it to true here too and give the bytes before padding. Each entry in `cases` supplies replies in order and expects a percentage and charging flag or `"reject"`.
- Use `evidence` to document the origin of the descriptor and bytes, including any synthetic data. Include at least one valid reading and one rejection. Keep keystrokes, serial numbers and personal information out of the fixtures.

The test runs the actual rule decoder and checks the layout, query and reply. Verify import on older clients, automatic updates and physical device behavior separately.

## Verification and retesting

For the Keychron Q10 Max on 2.4 GHz, BatteryHub checks connectivity and battery level separately. Once the Link receiver’s `B2` response confirms the keyboard is online, BatteryHub waits up to 1.3 seconds for `A4`. If that fails, it waits once more for 1.5 seconds. Wired connections and other keyboards retain their original timeouts. As long as `B2` confirms connectivity, a battery timeout alone will not mark the keyboard as asleep. For D030 and D031 receivers, BatteryHub retries once if there is no `B2` response.

For connected devices without a new reading, the monitor retains the previous level. In `status.json`, `cachedAt` is the Unix timestamp of the last successful read in seconds. While `live` is `false`, that cached reading is excluded from the tray minimum, alerts and history samples. In wireless mode, BatteryHub keeps the last Q10 Max reading for up to 30 minutes. Retries after a timeout do not reset the timer.

Hardware tests on Windows verified battery and offline responses from the Dragonfly F2 Master+ and confirmed that the Keychron Link receiver can identify the [Keychron Q10 Max ANSI](https://github.com/Keychron/qmk_firmware/blob/wireless_playground/keyboards/keychron/q10_max/ansi_encoder/info.json) and read its battery level. Other models have yet to be tested individually on physical hardware. Tests cover sample captures published upstream and boundary cases constructed from the protocols. The default unit tests require no connected devices.

```powershell
cargo test --lib hid::
cargo test --lib hid::tests::attached -- --ignored --nocapture
```

The second command sends the same status queries as normal monitoring to matching interfaces on the local machine. These queries do not change firmware, lighting, key mappings or configuration. Each protocol has its own timeout. A full HID scan waits up to 12 seconds and then returns the results collected so far. If a Windows driver stalls in a synchronous call, the next HID scan waits until that call finishes.
