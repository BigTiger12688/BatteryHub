# BatteryHub development and diagnostics

<p align="center"><a href="development.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/development.html">🌐 Online docs</a></p>

**Isolate the reading from the display.** Communication and power separates requests, reports and cache hits. Battery analysis shows raw, calibrated and displayed readings and offers a CSV export. Quick view, Dynamic Island and the game overlay use the monitoring results. For a window issue, record the target resolution, display scaling and full-screen mode.

![Communication counters](screenshots-en/energy.png)

[Project home](../README.md) · [Help](help.en.md) · [FAQ](faq.en.md) · [Custom devices](custom-devices.en.md) · [Updates and signing](update.en.md)

## Command line

Open PowerShell in the directory containing `BatteryHub.exe`. This example uses simulated data to check the output format. Remove `--demo` to scan real devices.

```powershell
.\BatteryHub.exe --demo --json | ConvertFrom-Json |
    Where-Object { $_.connected -and -not $_.asleep -and $null -eq $_.cachedAt -and $_.percent -in 0..100 } |
    Select-Object name, via, percent, charging
```

Valid `percent` values range from 0 to 100. A value of `-1` means no reliable percentage is available. When present, `cachedAt` is the Unix timestamp of the last reading in seconds. Headsets, wireless microphones and other devices may report individual components in `batteries`. Check each component’s `online` flag first. See the [JSON field definitions](../src/lib.rs).

| Option | Purpose |
| --- | --- |
| `--list`, `--text`, `--json` | Print a device list, a one-line status summary or a JSON array once. Choose one format per run. |
| `--watch 60` | Print a JSON array on one line after each scan, then wait 60 seconds. The interval can be 5–3600 seconds and defaults to 60. |
| `--tray`, `--history`, `--quit` | Start in the system tray, open battery history or quit the monitor. Use `--demo --quit` to close the demo instance. |
| `--help`, `--version` | Show the [command-line options](../src/main.rs) or the current version. |

## Troubleshooting missing readings

1. Wake the device, check its connection mode and temporarily quit any vendor software that may have exclusive access to the receiver. Run `.\BatteryHub.exe --list`. If you have configured ignore rules, check the device’s VID and PID.
2. Run `.\BatteryHub.exe --trace --list` and check `trace.log` in the data directory for scan times and device counts. Run `.\BatteryHub.exe --dump` to print diagnostics to the terminal and save them to `%TEMP%\BatteryHub-Rust-dump.txt`. Both checks require data from real devices.
3. Check the VID:PID, usage page:usage and report lengths against the [HID compatibility notes](../src/hid/README.en.md). If you still need help, run `.\BatteryHub.exe --report`. You can view the report locally or also open a draft issue on GitHub. Review device names and identifiers before submitting. BatteryHub never submits the issue automatically.

Use `--experimental` to enable limited HID probing for the current run. This option is off by default. Probing may wake peripherals or briefly interrupt audio.

## How BatteryHub determines the displayed level

A **raw reading** comes from the device as a percentage, voltage or level. A **model estimate** uses a voltage curve verified for specific hardware. The **displayed reading** goes through consistency checks before reaching the dashboard, tray, notifications and history samples. Capture and custom profile tests retain the original evidence.

One wireless mouse reported 3,990 mV before idle and 3,995 mV on wake. Both packets indicated 65% and no charging. Independent conversions using the matching curve yielded 73% and 74%. Continuous monitoring held at 73%. This verifies rebound suppression. Measuring actual remaining capacity requires a separate reference.

### Why voltage alone is insufficient

- Terminal voltage can recover after the load drops. Temperature, relaxation time and charge history matter when characterizing a cell. See the [review of open-circuit voltage models](https://www.mdpi.com/1996-1073/15/18/6803).
- Coulomb counting needs an initial charge estimate, current measurements, elapsed time and usable capacity. See the [analysis of accumulated errors](https://www.mdpi.com/1996-1073/14/14/4074) and the [review of model-based estimation](https://www.mdpi.com/1996-1073/16/19/6846) covering Kalman filters. A percentage alone cannot reveal the current or cell parameters.
- The [TI gauge manual](https://www.ti.com/lit/ug/sluua04d/sluua04d.pdf#page=87) describes SMOOTH and RELAX_JUMP_OK for display smoothing and recovery. The [Bluetooth Battery Service specification](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/BAS_v1.1/out/en/index-en.html) permits unknown charge state. Missing flags can conceal charging or a battery change.

### How each battery learns

[One decision path](../src/battery.rs) handles receiver, Bluetooth and custom readings. Each device key and named part has its own observations. Calibration converts millivolts to a candidate when matching data is available. Other readings use the driver's output. Elapsed time never generates charge progress. A rise alone never sets a charging flag.

| Observation | Effect |
| --- | --- |
| Valid sampling intervals | Use the median of the last 17 intervals after collecting at least five. For polled devices this measures the client's sampling cadence |
| Typical drop while off charge | Estimate the step after four observations. Discard returns from brief upward spikes when learning steps |
| Rebounds, wake and cable transitions | Track separately. Small recurring rebounds require longer confirmation. A disconnect from charging updates the flag immediately |
| Voltage noise at a steady level | Helps identify a plug-in surge. Update the charging state immediately and wait for another observation before accepting a large jump |
| Multi-part sets | Confirm readings independently, then apply the selection rule. Removing the lowest part may raise the main reading immediately |

Duplicate samples in the same second, replays, sleep and invalid readings do not count toward learning. Directly reported lows take effect immediately. A voltage dip with unchanged telemetry may need a second observation. A rise normally requires observations in at least three different seconds. The window is 10–30 seconds for substantial corrections, typically 2–10 minutes for small changes and up to 20 minutes for small changes after observed charging or with an explicit normal status. Accept the lowest candidate actually observed over the window. Slow devices still need a fresh reading. A confirmed disconnect or 30 minutes without a reading resets the baseline.

### Comparing readings locally

With history enabled the desktop app saves statistics and up to 32 recent events per part in `battery-study.json`, generally every two minutes and at normal exit. Turning off history removes the file and leaves learning in memory. Clearing history resets the relevant statistics. The report may contain local identifiers. Review before sharing.

```powershell
$study = .\BatteryHub.exe --battery-study | ConvertFrom-Json
$study.batteries | Select-Object device,part,samples,medianSampleSec,medianDrop,nonCharging
$study.batteries[0].recent | Format-Table time,raw,mv,charging,candidate,display,reason
```

`raw` means driver output. Voltage-only devices can already have a driver estimate. Bars and states use sorting ranks, so check `scale`. Compare `candidate` with `display` for the final decision. `nonCharging` counts increases in each series when no charging flag was observed. Null medians indicate insufficient observations. Run `cargo test --locked --lib battery::` for replay and long-run tests. Measuring absolute capacity requires independent instrumentation and complete cycles.

See the [device library calibration reference](../device-library/POWER.md). Tables originate from existing drivers and reference implementations. Hardware verification is still required for specific devices.

## Editing and verifying a device rule

In **Device library**, choose **Edit** and expand the battery report. Export a copy first and record readings during normal use, charging and disconnection. Changes apply to the selected rule and can be reset. Check the hardware ID, interface and outgoing bytes before importing a shared file. Different firmware can share a VID/PID.

| What to check | Where to look |
| --- | --- |
| Interface and reply format | Compare usage page, usage, interface number, report length and report ID. Simple queries and reply layouts live in the same file under `templates`. |
| Handshakes and dynamic requests | In `config.flows`, steps start at zero. Conditions can refer to earlier replies. Each `copy` entry gives the source step, reply offset, destination offset and byte count. Skipped steps retain an empty slot. [Multi-step HID example](../device-library/rules/2DC8-6012.json) |
| Negotiation and fallback | The [audio example](../device-library/rules/sony.json) picks the first matching reply length. Device capabilities take priority over the fallback order. The runtime fills in `XX` in the editor. |
| Multiple batteries | `fields` defines offsets, masks, conversions and charging conditions. Audio codecs convert left, right and case readings into three pairs of level and charging bytes. Missing values use 255. These offsets refer to the decoded report and can differ from raw USB offsets. |

The app ships each [device file](../device-library/rules/) separately. Windows battery providers can supply readings without a device query. Rust handles hardware access, transport, framing, validation and rule execution. A new transport or frame encoding may require a new runtime capability.

Run `cargo test --locked --lib individual_files_import_without_a_protocol_directory` to check that every file exports and imports. On the actual hardware, check that the query works, the charging state changes on cable removal and the last reading survives disconnection.

### Power management and local AI diagnostics

[Idle scheduling](../src/idle.rs) controls query timing only. Both library and personal rules accept a top-level `"powerPolicy":{"mode":"adaptive","idleIntervalSec":30}`. Modes are `adaptive`, `fixed` and `normal`. The idle minimum accepts 3 to 120 seconds. After 300 seconds without input, scheduled receivers and active custom rules use independent timers. A shared scan uses the shortest requested interval. Longer configured periods still apply. Passive Input rules and stateful custom sessions retain their cadence. Extra keyboard or mouse requests may pause after 60 seconds of device inactivity.

Adaptive extensions require five independent reports no more than 60 seconds apart. Ten fresh confirmations over 15 stable minutes allow twice the idle minimum. Twenty over an hour allow four times the minimum, capped at 120 seconds. Charging, near-low readings, recent changes and pending confirmations take priority. A query-only device can report a change only at its next read.

Background HID and Bluetooth queries also accept the following optional fields. Full `powerPolicy` objects still require `mode` and `idleIntervalSec`. Older files use the defaults. Exports omit these optional fields when they match the defaults.

| Field | Default | Behavior |
| --- | --- | --- |
| `interaction` | `normal` | `normal` keeps the schedule. `gentle` briefly defers optional queries during sustained input. `passive` pauses background queries while accepting incoming reports. Devices that require polling may stop updating. |
| `maxDeferralMs` | 1200 | Maximum input-related delay in gentle mode, 100–3000 ms. |
| `backoffSec` | 15 | Maximum extra wait after repeated failures, 0–120 seconds. Zero disables it. Manual and urgent checks bypass this delay. |
| `chargeWatch` | `auto` | With `mode=adaptive`, `auto` accepts verified charge-only updates from native wireless listeners without sending a query. With adaptive polling enabled, shared receivers can bring a planned check forward on a trusted queue hint within the existing query budget. Sleep, busy input, game protection and passive mode take priority. `scheduled` ignores standalone charge hints for both status updates and early queries. Both modes accept complete validated reports and replies and keep normal polling. |

A hint alone cannot confirm a new battery level. Without a supported listener, detection may wait for the next reading. To review this setting before applying it, call `monitorPolicy` with `{"task":"local:system","rule":"<id>","patch":{"powerPolicy":{"chargeWatch":"scheduled"}}}`. Restoring `auto` omits the field from exports.

Use `config.wireless.routes[].link.frame.charging` only for an independently verified charging bit. Never reuse the online bit. Leave the array empty without evidence. This mapping changes status only and preserves the battery sample and its timestamp. The revision script declares `power.chargeWatch` version 1 for library rules with an explicit `chargeWatch` field or nonempty link charging conditions on any route. It retains a compatible predecessor for older clients when available.

The following options apply only to supported HID reads. Activity scheduling and retry timing are independent.

| Field | Default | Behavior |
| --- | --- | --- |
| `preferActivity` | `true` | With adaptive polling and `mode=adaptive`, use activity from a wireless mouse or keyboard to reduce optional idle polling. Passive listening continues without extra probes. |
| `retryMode` | `adaptive` | `configured` disables learning and retains explicit timing choices. Manual, urgent and game-protected reads skip automatic trials. |
| `firstReplyExtraMs` | 0 | Allow a repeatable battery command to reserve 0–1000 ms of its second wait for its first reply. The total deadline stays fixed. Single-attempt, manual, urgent and game-protected reads skip this extension. Zero permits automatic adjustment in `adaptive` and keeps the original timing in `configured`. |
| `lateReplyMs` | 125 | Base allowance of 0–500 ms for a matching late reply before resending. Set both this field and `firstReplyExtraMs` to zero to disable extra listening. |
| `commandGapMs` | 0 | Request 0–250 ms between a confirmed directory reply or a validated personal query step and the next command. Zero follows the mode. The existing deadline limits the actual delay. |

`preferActivity` requires a unique input source. The standard scanner may defer a wireless mouse or keyboard query after prior sleep evidence or repeated reads that recovered after retrying. Natural input can trigger a recheck. Custom polling can extend intervals for stable wireless mice or keyboards with active reads that need no persistent session. Scheduled receivers keep their own timers. Quiet input cannot establish sleep and activity cannot establish a battery level.

Input deferral uses only the time left in a poll. A standard HID scan shares at most three seconds across its devices. The 1,750 ms batch for personal and catalog rules reserves 1,500 ms for setup, writes and replies. If several components share one indivisible command, another active component can still trigger a full response. Pause the shared rule to stop that request for every component.

On Windows, run `python scripts/test-window-memory.py target/release/BatteryHub.exe --idle` with psutil installed to test tray startup, idle release, activation and off-screen recovery in an isolated demo. Compare private bytes across the process tree. Summed working sets count shared pages more than once.

A local device preference can follow the rule, enable low interference for HID or pause active queries. To resume a rule-level pause, edit the rule. Exports exclude local device preferences. Windows session retries use a separate `patch.retry` setting. Pausing Bluetooth affects RFCOMM, AAP and GATT queries. BLE broadcasts and existing notification sessions remain available. Sessions that require an initial query cannot restart while paused. Windows properties, serial ports and system controller APIs remain independent.

[Communication statistics](../src/energy.rs) group operations into five-minute buckets for 24 hours and discharge intervals by day for 30 days. Possible wakes indicate timing alone. The file contains no raw frames, user input or individual learning samples. Call `monitorPolicy` with `diagnostics:true` to inspect the last checkpoint or use `rule` and `patch.powerPolicy` to produce an importable rule.

The optional diagnostics.devices[].screen object covers this session. quietQueries counts isolated idle queries and inputMatches counts nearby Windows idle resets. Timing cannot identify the input source. pausedCycles counts paused scheduler cycles, not packets. deferred counts device-level postponements. lastReason is locked, displayOff, disconnected (Windows session), suspend or inputCorrelation. firstLiveMs is the delay to a fresh reading after resume. A null value means no measurement yet. Never infer disconnection or a battery level from a pause. Do not poll to defeat a pause.

Use the [MCP tool](../src/windows_devices/policy.rs) `monitorPolicy` to list rules and read the last saved statistics. If present, `diagnostics.devices[].transport` includes `sends`, `retries`, `failures`, `slow`, `deferred` and `conflicts` for that run alone. At the checkpoint, `lastDurationMs` is the last measured duration and `backoffMs` is the remaining delay. Compare `paused` and `interaction` with `current.powerPolicy`. Missing measurements are unknown. Send calls cannot establish device receipt.

When `transport.stages[]` is present, separate entries by `stage` (`directory`, `measurement` or `other`). Check `firstTimeouts / firstAttempts` for initial waits. Compare `activeTimeouts / activeAttempts` and `idleTimeouts / idleAttempts` for attempts with attributable input. A zero denominator means there are no samples for that comparison. Timing correlations cannot establish the cause of a timeout.

A late reply accepted before a resend can count toward both `firstTimeouts` and `firstResponses`. Check `lastFirstResponseMs` for the latest matched reply before a resend. Within a stage, `firstReplyExtraMs` shows the milliseconds actually transferred from the second wait to the first on the last command. This may be less than requested. The most recent command spacing appears in `gapMs`. The `trial` flag indicates whether this command tested a new wait or spacing. The `rollbacks` count covers reversions during that run.

Each line is an independent request. The second changes only the specified fields in a file for import. Use an installed library ID or `custom:<id>`. The last two calls apply only to Windows sessions. Check that the rule is enabled and supports the requested operation before probing. Avoid looping probes during monitoring.

```jsonl
{"task":"local:system","diagnostics":true}
{"task":"local:system","rule":"3434:D030","patch":{"powerPolicy":{"interaction":"gentle","maxDeferralMs":900,"backoffSec":20}}}
{"task":"local:system","rule":"apple","patch":{"listen":true,"freshnessSec":10}}
{"task":"local:system","rule":"apple","probe":true}
```

Save `json` using `filename`, import it under Device library or Custom devices as appropriate, review and save. Generating a file leaves the active rule unchanged. A probe only uses the installed rule. Interface enumeration alone cannot establish device compatibility. Compare each part’s `source`, `step` and `at` with optional `statusSource` and `statusAt`. Times are Unix seconds. Step size describes reporting granularity, not accuracy.

## Driver index

The four tables below cover **143 driver source files** in the [pinned upstream revision](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/src/drivers). Each row lists the upstream filename, the Rust file path relative to the repository root, the porting status and the scope of the implementation. Compatibility also depends on the production batch, interface and firmware.

| Driver table | Source files | Coverage |
| --- | ---: | --- |
| [Input devices](driver-input.tsv) | 71 | Mice, keyboards, composite receivers and automatic detection |
| [Audio and controllers](driver-audio.tsv) | 51 | Headsets, game controllers and vendor-specific protocols |
| [Bluetooth and system interfaces](driver-bt.tsv) | 20 | Bluetooth, serial ports, system batteries and Phone Link |
| [External helper](driver-helper.tsv) | 1 | Read-only battery queries through HeadsetControl |

[AirPods and Beats](help.en.md#airpods-and-beats-battery-levels) broadcast approximate levels in 10% steps over BLE. With Bluetooth Classic connected, BatteryHub automatically looks for an installed NTPodsAAP, PodPilotAap or MagicAAP interface. Valid AAP notifications can provide 1% steps. Matching broadcasts remain available if the bridge is missing, busy or fails to return a reading. See the [Windows bridge, signing and redistribution review](airpods-aap.en.md).

To use the optional HeadsetControl helper, set `BATTERYHUB_HEADSETCONTROL` to the absolute path of a trusted local copy of `headsetcontrol.exe` and restart BatteryHub. For new USB HID rules, see the [Feature example](custom-device.example.json) and [Input example](custom-device.input.json). For an example of a built-in protocol, see [LARK A2 report format and tests](lark-a2.en.md).

### Device dependencies

A “driver” in the [device library](../device-library/rules) usually means protocol code inside BatteryHub. This review covered 2,960 rule files, including 27 Windows rules with 33 system flows and all 11 values of `config.flows[].system.transport`. A rule may cover several models or flows. The table lists dependencies. The [device request audit](audits/wdbm-issues-20261229/README.md) lists model names, protocol references and replay results. See the [interface and search audit](audits/device-coverage-20261229/README.md) for hardware IDs, brand references and packet replay instructions.

| Reading path | Requirements and checks |
| --- | --- |
| [HID and receivers](../src/hid/README.en.md) | The other 2,933 rules include vendor protocols and model mappings. Check the [Windows HID interface](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/hid-transports), receiver, VID/PID and firmware. Some Keychron keyboards need firmware that answers battery queries. VGN rules read device reports directly. |
| [`hidUsage`, `batteryClass`](../src/windows_devices/generic.rs) | Windows HID battery fields or the system battery class. The battery class rule only matches QCY H3 Pro (3654:4A55). |
| [`bluetooth`](../src/windows_devices/bluetooth.rs) | Windows Bluetooth properties and [matching broadcasts](../src/windows_devices/earbuds.rs). Pair first and check for a percentage in Windows. |
| [`rfcomm`](../src/windows_devices/rfcomm.rs) | Supported Galaxy Buds, Huawei, Motorola, Nothing, Sony, Soundcore, Marshall and beyerdynamic models need an authenticated Bluetooth Classic connection and matching services. Marshall also reads BLE battery data. [Windows Bluetooth sockets](https://learn.microsoft.com/en-us/windows/win32/bluetooth/bluetooth-and-socket) need no AAP bridge. |
| [`gatt`, `batteryService`](../src/windows_devices/gatt.rs) | Windows BLE services. GameSir Cyclone Pro requires pairing. G8+ supports pairing or an unpaired service when one matching Classic host is connected and one advertisement matches. JBL Flip 7 and Charge 6 require matching model and address. Armor X Pro requires a 045E:0B12 receiver and a unique broadcast target. |
| [`gamingInput`, `xInput`](../src/windows_devices/controllers.rs) | Windows controller APIs. A controller that supplies only broad levels cannot provide a precise percentage through that path. |
| [`serial`](../src/windows_devices/atk_serial.rs) | A free virtual COM port for ATK N9 Pro (373B:11CA, 11CB), N9 Ultra (373B:1203, 1204), Fuxi-H6 and related models (3206:0861, 0871, 0881), Sony INZONE H7/H9 (054C:0E53) or Razer Kraken V3 Pro (1532:052C). Razer also requires HID and skips queries when Synapse runs. Compatible USB CDC devices can use the [Windows serial driver](https://learn.microsoft.com/en-us/windows-hardware/drivers/usbcon/usb-driver-installation-based-on-compatible-ids). Check vendor requirements for other devices. |
| [`adaptiveCard`](../src/windows_devices/phonelink.rs) | Requires a local Start menu card from Phone Link. The reader recognizes connected cards in English or Japanese and marks data older than three hours as asleep. |
| [`accessory`](airpods-aap.en.md) | Only enhanced AAP readings need a separate bridge driver. Apple broadcasts in 10% steps work without it. |
| [HeadsetControl](../src/headset.rs), [USBPcap](../src/hid/custom/assistant/capture/transport.rs) | The former is an optional headset helper. The latter is a driver for USB capture. Ordinary monitoring does not require USBPcap. |
| Unknown models or firmware | Check available interfaces and vendor support. A missing reply alone cannot establish that a driver is missing or provide a battery estimate. |

[`system.polling.listen`](../src/hid/flow_windows.rs) enables notification listening. Only the built-in Apple rule enables it by default. Options include AAP, GATT and the RFCOMM `framed` and passive `scaled` paths. Turning it off still allows periodic queries. [Session management](../src/windows_devices/sessions.rs) uses rule-specific intervals, retries and cache lifetimes. `freshnessSec` governs competing readings at different resolutions for the same part, independently of cache expiry. See [power use and how to stop listening](help.en.md#does-listening-use-more-power).

## Local data and privacy

The installed and portable versions share `%LOCALAPPDATA%\BatteryHub-Rust\`. You can also open this directory from **Settings → About**. Uninstalling BatteryHub leaves your settings and history in place.

| File or directory | Contents |
| --- | --- |
| `settings.json`, `known.json`, `history.json` | Monitoring preferences, known devices and battery history |
| `runtime-learning.json` | Per-battery drain summaries, recharge habits and forecast validation results |
| `status.json` | A snapshot for local status bars, removed when the desktop monitor exits normally |
| `profiles.json`, `pending-device.json` | Custom device rules and a device setup draft you can resume |
| `checks.json`, `updates\` | Update check records, predownloaded app updates and the device library cache |
| `lang\` | [Local language packs](../src/lang/README.en.md) |

### My AI client

Select the receiver, choose **Auto-detect → Copy prompt** and give the prompt to a client that can run commands on this PC. Keep BatteryHub running.

Give the task code only to a trusted client. It can access full vendor reports, traces and notes for this device and may forward them to its model provider. There is no task timer or call quota. Pause, disconnect AI, end the task or exit to invalidate the code. Data already sent cannot be recalled.

## Building from source

BatteryHub targets **Windows x64**. The background monitor and CLI use Rust. The desktop app uses Tauri 2, React 19, TypeScript, HeroUI v3 and Tailwind CSS 4. Follow the [Tauri prerequisites for Windows](https://v2.tauri.app/start/prerequisites/) to install Visual Studio C++ Build Tools, the Windows SDK, the WebView2 Runtime and the stable Rust MSVC toolchain. To match CI, use Node.js 22.x (at least 22.12) and npm.

Run these commands from the repository root. Rustup reads `rust-toolchain.toml` to install the same Rust, Clippy and rustfmt versions used by CI. Other projects keep their default toolchain. After changing the frontend, regenerate `frontend/dist` before building with Cargo so the executable embeds the updated assets.

```powershell
rustup toolchain install --no-self-update
rustc --version
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
.\target\release\BatteryHub.exe --demo --json | ConvertFrom-Json
```

To build the installer, also install PowerShell 7 and NSIS 3, then run `pwsh -File .\scripts\package.ps1`. The [packaging script](../scripts/package.ps1) builds the app, runs the tests, checks the demo JSON output and writes the portable ZIP, installer and their SHA-256 checksum files to `dist\`. Windows code signing is off by default. [GitHub Actions](../.github/workflows/build.yml) runs the same script and names the artifact `BatteryHub-Windows-x64`.

### Check the commit and the portable build

After staging the intended changes, run `node scripts/integration-check.mjs` from the repository root. The check fails if the current worktree contains unstaged changes or untracked files. Review the list, including any partially staged files. Changes in other worktrees produce warnings only. The check never edits or stages files.

Download the `BatteryHub-Windows-x64` artifact from Actions. Extract the ordinary ZIP inside it to a separate folder. From the matching checkout, verify the commit, Git tree, ordinary ZIP and extracted executable. This example uses `dist` for the artifact files and `trial` for the extracted ZIP.

```powershell
node scripts/integration-check.mjs --verify dist trial/BatteryHub.exe
```

Only the Actions artifact includes `integration.json`. Download it from the corresponding workflow in this repository. The manifest does not replace a digital signature.

## Device lifecycle simulation

From the repository root on Windows, run `cargo test --locked --lib lifecycle:: -- --nocapture`. Synthetic reports and virtual time drive the production monitor, scheduler, personal rules and history. These tests send no queries to peripherals. Restart cases use isolated temporary directories.

- The default suite checks ordered transitions, pinned regressions, a day of receiver scheduling and 48 random sequences of 96 steps each.
- Battery level and charge status can have separate timestamps. The suite delivers four overlapping reports in all 24 orders, routing each through a full scan or a notification. For all 384 combinations it checks both fields and sample age against an independent reference after every delivery and verifies the other device's age stays unchanged.
- Run `cargo test --locked --lib independent_clocks_match_reference` to isolate that check. Failures show the order, delivery paths and step. Read the path bits from the least significant bit first, with 0 for a scan and 1 for a notification.
- A random sequence invariant failure prints the seed, zero-based step and a reduced sequence. Use the same commit and seed and enough steps to include the failure.
- The default generator samples the whole event list. Set `BH_LIFECYCLE_PROFILE` to draw about two thirds of events from a focused group and the rest from the full list. These runs cover standard scans, independently scheduled receivers and personal rules. Keep the profile number when replaying a failure. Omit it or use 0 to preserve the original seed sequence.

| ID | Focus | ID | Focus |
| --- | --- | --- | --- |
| 1 | Offline reports, deferrals and valid replies in one scan | 6 | Wrong worker, duplicate and delayed reports |
| 2 | Radio silence, sleep and input wake | 7 | Removal, replacement and late replies |
| 3 | Initial zero, charging and independent reports | 8 | Discrete levels, cached properties and reordering |
| 4 | Partial and reordered components, case alone | 9 | Clear history, hide devices and reset learning |
| 5 | Cable changes and full signals without a new level | 10 | Replacement mixed with late replies and input |

- The PowerShell example replays seed 584. For a longer run, set the seed to 0, runs to 8192 and steps to 256 for 2,097,152 random events.

```powershell
$env:BH_LIFECYCLE_PROFILE = '0'
$env:BH_LIFECYCLE_SEED = '584'
$env:BH_LIFECYCLE_RUNS = '1'
$env:BH_LIFECYCLE_STEPS = '256'
cargo test --locked --lib monitor::lifecycle::generated_sequences -- --nocapture
Remove-Item Env:BH_LIFECYCLE_PROFILE, Env:BH_LIFECYCLE_SEED, Env:BH_LIFECYCLE_RUNS, Env:BH_LIFECYCLE_STEPS
```

Schedule counts measure query admissions. Actual USB traffic, radio power consumption and firmware responses require hardware testing.
