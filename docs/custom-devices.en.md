# Add a USB device to BatteryHub

<p align="center"><a href="custom-devices.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/custom-devices.html">🌐 Online docs</a></p>

If the **Dashboard** already shows the right battery level, you can skip this guide. **Custom devices** is for USB peripherals and 2.4 GHz receivers that BatteryHub has yet to recognize. Many of these devices exchange information with Windows using HID (Human Interface Device). Each message from the device is called a *report*. Some reports include a battery reading.

Plug in the receiver and wake the peripheral. BatteryHub first checks Windows battery information, built-in drivers and the local copy of its official device library. **If a match is available, you can use the device without setting up AI or finding someone else's profile.** Otherwise, open **Custom devices** and find your device. Choose the approach that fits what you know.

> [!TIP]
> Setting up a custom device can be complex and requires capturing data exchanged with the device. We recommend starting with AI assistance.

| What you have | Where to start |
| --- | --- |
| An unlisted receiver whose reports you want AI to compare | [Let AI capture device reports](#let-ai-capture-device-reports) |
| The vendor app shows a level, but direct reads fail and no protocol is published | [Observe a vendor battery query](#observe-a-vendor-battery-query) |
| You want to choose your own parts and see sample readings | [Build your own set of parts](#build-your-own-set-of-parts) |
| Separate percentages for each part in the manufacturer's app | [Compare individual parts](#compare-individual-parts) |
| Known battery offsets and flags | [Choose parts for a real device](#choose-parts-for-a-real-device) |
| A receiver needs a query first or splits its reply across reports | [Fixed queries and multiple reports](#fixed-queries-and-multiple-reports) |
| An AI client or access to a model API | [Get help from AI](#get-help-from-ai) |
| An exact percentage in the manufacturer's app or on the device | [Find the battery field with two readings](#find-the-battery-field-with-two-readings) |
| You want to find a profile for your model or share one you tested | [Community profiles](#community-profiles) |
| A BatteryHub profile for the same model and receiver revision | [Import one profile](#import-one-profile) |
| Protocol documentation, or an interest in trying sample data | [Example 1. Read a percentage](#example-1-read-a-percentage) and [Example 2. Read a battery level](#example-2-read-a-battery-level) |
| A battery gauge with a few bars, without an exact percentage or documentation | [Ask the manufacturer about the report format](#ask-the-manufacturer-about-the-report-format) |

> [!IMPORTANT]
> **Find devices** lists interfaces. Finding one does not guarantee a battery reading. Direct comparison needs a USB HID device that returns a current reading. If it needs a command first, consult the vendor protocol or observe automatic battery polling. This USB workflow excludes Bluetooth-only devices. When an Input snapshot fails, Full reports can briefly wait for an incoming event on a vendor-only interface. Infrequent events may be missed during capture and monitoring.

## Let AI capture device reports

Find the receiver under **Custom devices → Choose device**. Select **Auto-detect**, then **Built-in AI** or **My AI client**. **Sampling returns filtered candidate fields by default.** If several values look like a battery percentage or you need charging and connection flags, you can let your chosen assistant read selected reports in full.

> **Check the recipient before granting access.** Built-in AI sends authorized reports to your configured model provider, which may charge for the request. An external client may forward them to its own provider. Ordinary keyboard and pointer input and reports mixed with those inputs are excluded. Vendor reports can still contain device identifiers. Select only what you need.

1. **Choose reports.** Open **Full reports → Select reports**. Pick 1–8 vendor HID reports on one interface. To [observe vendor traffic](#observe-a-vendor-battery-query), opt in separately here. Check the device, recipient and report IDs, then choose **Allow for this task**. Only the selected recipient gets full reports. Granting access changes the task code, so copy a fresh prompt for an external client.
2. **Label an observation.** If the manufacturer’s app shows your mouse at 68% and unplugged, enter “Mouse=68% charge=0” in **State label (optional)**. Select **Capture reports**, then **View captures**. A label takes one line of up to 80 characters and leaves the reading unchanged.
3. **Change one condition.** Plug in the charger yourself. Check that the same wireless receiver is still reporting, then label and capture another set. You can also wait for a real change in battery level. AI can request multiple Input or Feature snapshots and compare bits. You handle physical changes such as plugging in cables, waking a device or switching it off.
4. **Check the result.** Ask AI to replay the received reports offline. If BatteryHub needs to send a fixed command, verify that it only requests battery or status information. Review its bytes before approving a one-time test. Allowing full reports does not send this command. Check each part’s reading and state before separately enabling monitoring.

**What if my device only shows bars or states?** Check the device or its app. Capture `Pad=2/4 charge=0`, plug it in and capture `Pad=2/4 charge=1`, then wait for a change and capture `Pad=3/4 charge=1`. Keep the same names and units. Open **Compare reports** to review candidates. For low and normal indications use `level=low` and `level=normal`. A voltage such as `V=3810mV` needs calibration before you can estimate a percentage.

BatteryHub keeps up to 24 sets of full reports in memory for the current task, which lasts at most 30 minutes. **Revoke access** stops sharing and changes the task code. Revoke access and grant it again if you switch assistants or change the built-in AI service URL. Copy a fresh prompt to continue with an external client. Revocation cannot recall data already sent to a provider or client.

## Observe a vendor battery query

**The vendor app shows a level but a direct read fails?** Some receivers require a query. Compare idle traffic with automatic polling.

**Ordinary battery reads and Capture reports work without USBPcap.** You need the driver only to observe communication between the vendor app and your receiver. Both Built-in AI and My AI client can use this feature.

**Before you install.** BatteryHub includes the original USBPcap installer. Installing this third-party kernel driver requires administrator privileges and may require a restart. You can cancel at the prompt. AI cannot install the driver, and installation grants no capture access.

1. **Check the driver.** Before starting a task, select **USBPcap** at the top of **Custom devices** to check its status without choosing a device. During a task, use **Full reports → Select reports** in either assistant. If the driver is missing, select **Install USBPcap**, review the prompt, confirm again and follow the installer. If installation has finished but the driver is inactive, follow the restart instructions instead of reinstalling it.
2. BatteryHub requests administrator rights at launch. If USBPcap access fails, exit BatteryHub from the tray, reopen it and accept the Windows prompt.
3. **Grant separate access.** Stop any comparison with the vendor app window and revoke any existing report grant. In **Auto-detect**, choose **Built-in AI** or **My AI client** and open **Full reports → Select reports**. Choose the replies, check **Include vendor traffic**, verify the recipient and select **Allow for this task**. Copy a new prompt for an external client.
4. Open **Traffic analysis** and select **Start listening**. Keep the receiver connected and open the device page in the vendor app. Capture stops after repeated traffic or 60 seconds. Run it in the background or select **Stop and analyze** to keep the data so far.
5. Use **State label** for independent readings such as A=72% B=35% charging=1. Capture another level and vary one condition at a time. Use 0 and 1 for off and on. At least two distinct readings are required to find offsets. Verify with a third.
6. **Ask AI to verify the evidence.** Look for periodic requests or those tied to opening the device page and fields that track actual readings. Replay only `IN` replies from the same round offline. While traffic access is active, each fixed query AI proposes needs at least two identical transmissions, each followed by a matching reply. Repetition alone cannot establish safety. If the purpose is unclear, stop and ask the manufacturer.
7. **Test the query.** Observation never resends a command. Check its purpose, receiver, bytes and polling interval before choosing **Review and test**. Compare the result with the vendor app and check again after the battery level changes. Select **Confirm and monitor** only when the readings and states agree. Monitoring will repeat the query periodically.

**Limits and privacy.** You and the selected AI share six traffic captures, separate from the 24 report snapshots. Each capture keeps up to 128 matching reports. USBPcap may see other traffic on the same receiver and cannot identify the sending process. BatteryHub filters in memory, discards unrelated events and writes no trace log files.

Only the authorized recipient receives filtered vendor commands on the target interface (Output or Set Feature) and selected replies (Input or Get Feature). Audio, ordinary keyboard and pointer data and mixed input reports are excluded. Messages may include device identifiers. Built-in AI sends them to your configured provider. An external client may forward them.

**No matching events?** Confirm the vendor app is using this receiver and check the interface and report IDs. The app may show cached data, or the device may use a different protocol. Never guess commands, change settings or try firmware updates to find a query. Authentication challenges and multi-step requests may need a dedicated driver.

## Test without hardware

### Build your own set of parts

Open **Custom devices → Build your own**, or select **Build your own** under **Try sample devices**. This works without a receiver or an AI service.

Choose a **Device type**. The default is **Other**. You can also choose Mouse, Keyboard, Headset, Controller, Microphone, Speaker or Phone. Only Headset shows the Left, Right and Case buttons. Only Microphone shows the microphone count.

**For any type, select Add battery or enter a name and select Add part.** A profile can contain **one to eight parts**. Give each part a unique name. You can remove individual parts and change their order.

| What to try | What to do | What to check in the sample |
| --- | --- | --- |
| One keyboard | Choose **Keyboard**, select **Add battery** and keep just one battery. | The level appears while the battery is online and clears when it goes offline. |
| Keyboard and mouse | Choose **Other**. Enter “Keyboard” and select **Add part**. Repeat with “Mouse”. | Starting from an empty list gives 96% and 84%. When the mouse goes offline, the lowest level rises to 96%. |
| Main and spare batteries | Choose **Controller** or **Speaker** and add two parts named “Main” and “Spare”. | Use the arrows to change the order. Each level stays with its part. |
| Four microphones | Choose **Microphone** and set **Microphone count** to 4. Keep only TX1 through TX4. | With all four online, the levels are 96%, 84%, 72% and 60%. When the last microphone goes offline, the lowest level rises to 72%. |
| Charging case with an optional right earbud | Choose **Headset**, select only **Case**, then add **Right**. | The list grows from one part to two. Select **Right** again to remove it. You can add and remove **Left** independently, too. |

BatteryHub generates sample reports, saves the profile in memory, reloads it, tests the readings and checks that monitoring can be enabled. Sample devices stay out of your dashboard. For real hardware, you choose the names and display order. **The receiver’s protocol determines the battery offsets.**

### Check the sample readings

Under **Try sample devices**, choose an example below. Each uses a fixed set of reports so you can repeat the same test.

| Sample and profile | Select each scenario | Expected tray level |
| --- | --- | --- |
| [Paired gamepads](custom-device.gamepads.json) | P2 charging → P2 sleeping → P1 empty → All offline | 1/4 → 2/4 → 0/4 → No reading |
| [Earbuds and case](custom-device.earbuds.json) | Right charging → Left offline → Fully charged → All offline | 38% → 24% → 100% → No reading |
| [Dual microphones](custom-device.dual-mic.json) | TX1 only → Both online → TX2 at 0% → All offline | 96% → 18% → 0% → No reading |

1. Select **Earbuds and case → Right charging**. Left is at 84%, Right is charging at 38% and Case is at 71%. The tray uses the lowest valid online level, so it shows 38%.
2. Expand **Inspect report and profile**, then select **Edit this template**. In **Test report**, change `26` in `01 AA 54 26 47 07 02 00` to `14`. Hexadecimal `14` means decimal 20. The right earbud should change to 20% while the two other readings stay the same. Now change `07` to `05`. The right earbud goes offline, making the case the lowest at 71%.
3. Go back to the samples and select **Dual microphones**. Compare **TX2 at 0%** with **All offline**. The first has a live 0% reading. The second has no live reading. The first microphone frame uses a LARK A2 reply and sample device IDs. The demo decodes locally. For hardware, use the [built-in driver](lark-a2.en.md) or see the [profile with a query](custom-device.lark-a2.json).

**Two gamepads with one report ID.** In **Try sample devices → Paired gamepads**, switch between charging, sleep, empty and disconnected. Both synthetic reports have ID `09`. `A1 ?? 01` identifies P1 and `A1 ?? 02` identifies P2. `??` skips the rolling counter. The last byte holds bars (mask `70` hex) and status (`03` hex). The [example profile](custom-device.gamepads.json) uses a short passive Input stream and sends no command. Only incoming prefixes allow wildcards. Use distinct selectors and keep at least one full byte. The receiver must report both slots within the same read window, including an offline status for missing pads.

### Repeat the test in PowerShell

Open PowerShell in the folder containing `BatteryHub.exe`. Send `"example":"custom"` to `profile-lab --stdin`. Use `kind` for the [device type](#field-reference) and `components` for the part names and order. The default `kind` is `other`. These examples simulate a keyboard, four microphones, then a charging case with the right earbud.

```powershell
$one = '{"example":"custom","kind":"keyboard","components":["Main"]}'
$keyboard = $one | .\BatteryHub.exe profile-lab --stdin | Out-String | ConvertFrom-Json
$keyboard.levels -join ', '

$four = '{"example":"dual-mic","components":["TX1","TX2","TX3","TX4"]}'
$mics = $four | .\BatteryHub.exe profile-lab --stdin | Out-String | ConvertFrom-Json
$mics.readings[0].batteries | Format-Table name, percent, online, charging, muted
$mics.levels -join ', '

$pair = '{"example":"earbuds","components":["Case","Right"]}'
$parts = $pair | .\BatteryHub.exe profile-lab --stdin | Out-String | ConvertFrom-Json
$parts.readings[0].batteries | Format-Table name, percent, online, charging
$parts.levels -join ', '
```

Expect `96, -1, 100, -1` for the keyboard, `60, 72, 100, -1` for the four mics and `84, 96, 100, -1` for the case and right earbud. The four values show the lowest level with all parts online, the last part offline, all parts fully charged and all parts offline. A value of `-1` means there is no valid reading, as when the keyboard’s only battery goes offline.

Replay any of the three samples without specifying components.

```powershell
$pads = .\BatteryHub.exe profile-lab gamepads | Out-String | ConvertFrom-Json
$pads.levels
$buds = .\BatteryHub.exe profile-lab earbuds | Out-String | ConvertFrom-Json
$buds.levels
$buds.readings[0].batteries
$mic = .\BatteryHub.exe profile-lab dual-mic | Out-String | ConvertFrom-Json
$mic.levels
```

For the fixed examples, expect `38, 24, 100, -1` for earbuds and `96, 18, 0, -1` for microphones. Check that `isolated` is true. The `enabled` flag applies only to the in-memory test.

To check your own profile, use the result of `Get-Content -LiteralPath '.\my-profile.json' -Raw -Encoding UTF8 | ConvertFrom-Json` in place of `$buds.profile`. Supply 1–32 frames in `packets`. Each frame is a complete hex string including the ID, or an array of report strings in profile order. The optional `expected` array checks the lowest level in each frame. The command fails if any value differs.

```powershell
$body = @{
    profile = $buds.profile
    packets = @('01 AA 54 26 47 07 02 00', '01 AA 54 14 47 05 02 00')
    expected = @(38, 71)
}
& {
    $OutputEncoding = [System.Text.UTF8Encoding]::new($false)
    $body | ConvertTo-Json -Depth 16 -Compress | .\BatteryHub.exe profile-lab --stdin | Out-String
}
```

## How automatic detection works

BatteryHub uses standard battery readings when Windows provides them. Built-in drivers handle proprietary protocols for supported models. The official device library contains reviewed, read-only decoding rules stored separately from **My rules**. The model, USB device revision, interface, report type, ID and length must all match. If the device is busy, returns an invalid value or exposes duplicate interfaces, BatteryHub leaves the reading unavailable. You can disable individual library rules.

**Built-in drivers still work when the library is empty.** An empty library says nothing about whether an unsupported model has been tested. A personal rule takes priority over a library rule for the same model. You can run **Auto-detect** again for the same model while the personal rule is paused. To resume automatic monitoring from the library, back up and remove the model’s personal rules.

For devices without a known rule, the local assistant checks the value ranges in the device's report descriptor. Without a reference reading, only an individually declared 8-bit vendor-defined value with a range of 0–100 can qualify as a candidate. **Verify that the percentage actually represents battery charge.** Signal strength and volume can also use percentages. Check the reading against the manufacturer's app or the device display before enabling monitoring.

## Get help from AI

**BatteryHub includes the setup guide.** Each built-in AI request includes it automatically. For a desktop client, authorize the device in BatteryHub and copy the task prompt. You don’t need to attach this page or install a separate Skill. Each task covers one device for up to 30 minutes. Only you can enable monitoring.

During **Auto-detect**, **Built-in AI and My AI client share the current task’s device notes**, up to 12,000 characters. Full reports require separate access. **Keep private raw reports out of these shared notes.** Include only protocol excerpts and sample replies you have permission to share. Label the firmware version, known level and charging state. Remove serial numbers, keys, personal data and unrelated input. Percentages in notes cannot replace independent comparisons.

- With **built-in AI**, configure the service URL, model and API key on this PC, then start the analysis from the device task. The service may receive the product name, interface IDs, candidate readings, notes and rules. Use a trusted service and keep secrets and personal information out of your notes. See [Set up built-in AI](ai.en.md).
- With **My AI client**, copy the generated prompt into a trusted desktop client that can run local commands. An MCP client can use the generated configuration. Alternatively, the client can follow the prompt to run BatteryHub's command-line tools. A regular web chat cannot access these tools directly. Keep the prompt private because it contains a temporary authorization.

**Start analysis** saves notes to the local task before sending them to your model provider. **Copy prompt** also saves the notes to that task. The external client can read them through `inspect`. If the rule has already been tested, review those results first.

For client setup, `assist open` returns the guide in `device.guide`. MCP sends the English guide in `initialize` and the task guide in `inspect` under `guide`. Connecting to MCP alone grants no access to a device.

Both options can [check evidence for each part, combine fields, replay examples locally and request a test read](ai.en.md#what-the-model-can-do). If a profile includes a query, review the command and approve a test in BatteryHub. **The tools cannot enable a rule or read and write arbitrary USB data.** If a desktop client has other ways to control your PC, BatteryHub cannot restrict those tools. Grant only the access needed for the task.

### Read a reference level from the manufacturer's app

Window comparison works only in single-battery mode. For named parts, [compare each reading manually](#compare-individual-parts). If **Compare with window** stays disabled after switching back to a single battery, enter the current percentage and select **Compare once**. A successful match clears previous part references and makes window comparison available.

1. In **Auto-detect → Compare readings**, leave the parts list empty for a single battery. If you have already selected parts, choose **Switch to single battery**. Open the device details in the manufacturer’s app. Make sure only one clearly labeled battery percentage is visible, such as “Battery level 75%”.
2. In BatteryHub, select **Compare readings** and then **Compare with window**. **Switch to the manufacturer's window within 5 seconds.** At the end of the countdown, BatteryHub selects the foreground window and its process. After the first successful check, you can use other apps. Keep the selected window open and unminimized.
3. BatteryHub uses Windows accessibility features locally to read visible, static text outside password fields. It accepts only a single whole-number percentage clearly labeled as a battery level. It does not save the window title, upload the full window text or take screenshots. It checks about once a minute and compares again only when the reading changes to a different nonzero percentage. Select **Stop comparison** at any time.
4. Comparison may stop if the window closes or changes identity, multiple battery levels appear, the task expires or the app draws the level as an image. You can enter the visible percentage yourself. Avoid granting administrator privileges just to keep the comparison running.

## Step 1. Find the right device

1. In BatteryHub on Windows, select **Add device** or open **Custom devices**.
2. Turn on the peripheral, wake it and plug in the USB receiver. For wireless mice and headsets, look for the **receiver**. A charging cable may supply power only or expose a different product ID.
3. BatteryHub scans automatically. If you just plugged in the receiver, select **Rescan** to refresh the list. If two receivers share a name, leave only the target receiver connected and scan again. Never unplug a device during a firmware update.
4. For a guided task, select **Auto-detect** on the main list. For manual comparison, **click the device name once** in **Advanced**. BatteryHub groups the interfaces for a model into one entry and fills in the model, usage, IDs and lengths.

When you select **Read and compare** in **Advanced**, the confirmation dialog shows how many reports BatteryHub will check. Each comparison reads up to 12 vendor-defined reports for the same model, once each. BatteryHub stops if duplicate interfaces make the target ambiguous. If there are more than 12 reports, expand **Choose a specific report (optional)**, use the manufacturer's documentation to select a **Battery report**, then select **Compare only this report**. Repeat both comparisons if you change reports.

| Report type | What Windows does | When to use it |
| --- | --- | --- |
| HID Feature | Reads a feature report once with `GetFeature` | The manufacturer includes the level in status or feature information. |
| HID Input | Reads a single snapshot with `GetInputReport` | The device can return a current status snapshot on request. |

Without a query, Input reads only the selected vendor-defined report. BatteryHub does not listen to a continuous stream of keyboard, mouse or controller events. **Find devices** inspects interface descriptions. Reading the report contents requires selecting the report and confirming the read.

## Fixed queries and multiple reports

**Check how the device returns a reading.** Omit `query` for direct reads. If one receiver returns levels and states separately, list the required reports in one profile. If a reply needs a fixed request, attach the query to that reply. You can use both features together.

### Keyboard and mouse on one receiver

Download the [multi-report keyboard and mouse profile](custom-device.multi-report.json) and import it to inspect its fields. Place the JSON file beside `BatteryHub.exe` to run the offline example below. Its fictional IDs are for offline use only.

```powershell
$profile = Get-Content -LiteralPath '.\custom-device.multi-report.json' -Raw -Encoding UTF8 | ConvertFrom-Json
@{
    profile = $profile
    packets = @(
        @("02 A1 4B 21", "03 B1 03 02"),
        @("02 A1 4B 21", "03 B1 01 02"),
        @("02 A1 00 47", "03 B1 03 01"),
        @("02 A1 0E 63", "03 B1 00 03")
    )
    expected = @(33, 75, 0, -1)
} | ConvertTo-Json -Depth 16 -Compress | .\BatteryHub.exe profile-lab --stdin
```

| Scenario | Levels | States | Expected result |
| --- | --- | --- | --- |
| Both online | `02 A1 4B 21` | `03 B1 03 02` | Keyboard at 75%, mouse charging at 33%. Minimum 33%. |
| Mouse offline | `02 A1 4B 21` | `03 B1 01 02` | Ignore the stale mouse level and charging bit. Minimum 75% from the keyboard. |
| Charging at 0% | `02 A1 00 47` | `03 B1 03 01` | Keyboard charging at 0%, mouse at 71%. Minimum 0%. |
| Both offline | `02 A1 0E 63` | `03 B1 00 03` | No valid readings. The command returns `-1`. |

1. `source` is report `0`. List up to seven additional reports in `source.reports`, starting at index `1`. Specify `type`, `reportId`, `length` and any documented `prefix` for each. They share the same VID, PID, usage page and usage. Every report must supply at least one field.
2. Multiple reports require `source.batteries`. Here the level offsets are 2 and 3 in the main report. Both `online.report` and `charge.report` are `1`, selecting the first additional report. `report` is the **position in this profile**. The device’s `reportId` is a separate number.
3. Count from byte 0, the ID, in each report. Fields within one report cannot share bits. A missing reply, wrong length, ID or prefix invalidates the entire poll. BatteryHub never fills gaps with older data.

### Devices that need a vendor query

The native driver monitors the LARK A2 PC receiver. Custom device sessions do not preload its protocol.

The [LARK A2 profile](custom-device.lark-a2.json) targets `3547:0411` on `FF90:0001`. Every three seconds the receiver gets a fixed 64-byte `HEART_GET` request starting with `55 AA DD 10 40` and padded with zeros. The reply begins with `55 BB DD 10`. Offsets 7 and 8 indicate presence, 9 and 10 hold TX1 and TX2 levels, and 22 holds mute and charging flags. The enabled profile shares the built-in polling cycle. The `0412` camera receiver is incompatible.

Try this profile without hardware. Download the JSON above into the folder containing `BatteryHub.exe`. Replay the four replies from the built-in dual microphone example. Expect `isolated` to be true and `levels` to show `96, 18, 0, -1`. The third frame contains an online empty battery. Both transmitters are offline in the fourth. No command reaches the receiver.

```powershell
$profile = Get-Content -LiteralPath '.\custom-device.lark-a2.json' -Raw -Encoding UTF8 | ConvertFrom-Json
$sample = '{"example":"dual-mic"}' | .\BatteryHub.exe profile-lab --stdin | ConvertFrom-Json
$body = @{ profile = $profile; packets = $sample.packets; expected = @(96, 18, 0, -1) }
$body | ConvertTo-Json -Depth 16 -Compress | .\BatteryHub.exe profile-lab --stdin | ConvertFrom-Json |
    Select-Object isolated, levels
```

- Place the request in `source.query` or the corresponding `source.reports[].query`. Choose `output` or `feature` for its `type`. Supply all 2–256 bytes as decimal numbers in `bytes`, including the request ID and required padding. The reply still uses `input` or `feature` and must specify a fixed `prefix` after its ID.
- `timeoutMs` defaults to 500 and accepts 100–1000. If one request produces several replies, repeat the identical query and timeout on each. The sum for distinct requests must stay within 1400 ms per poll.
- **Use only verified battery or status requests.** Format checks cannot tell whether unknown bytes will change settings. Replay known replies first. Check the model, firmware, bytes and interval before approving a desktop test. Enabling monitoring sends the request periodically. Never guess commands or try pairing, resetting, writing settings or updating firmware. Authentication challenges need a dedicated driver.


**Counter queries** work only for read-only polling with a +1 byte counter wrapping from 255 to 0 and echoed by the device. Check live.usb.analysis.sequences. An AI proposal requires three consecutive matching exchanges in one trace. Independently confirm the command purpose even if the pattern matches. Never probe or approve a request. Stop on ambiguous protocols or authentication challenges.

Use the first complete request for query.bytes. Set query.sequence.offset to the request counter offset (at least 2) and echo to the reply offset marked ?? in the prefix. ID is at 0. Optional query.sequence.checksum has type (sum8, negSum8 or xor8), start and offset. Cover the bytes from start up to but excluding checksum offset, including the counter. Keep the low byte. The template must pass this check. A restart resets the sequence to the template.

For a verified read-only handshake set query.initialize=true on the first fixed command only. By default wait for an ACK every poll. Inspect analysis.dependencies. sourceRequest, request, copies[].sources[].reply and replyHeaders are [trace,event] hints. Verify all changing bytes and alternative checksumCandidates, never guess. Copy at most eight bytes using query.parameters=[{"report":0,"from":3,"offset":2,"echo":2}]. Source report and from are physical slot and byte (ID=0, from>=1). Destination offset>=2. Optional echo must be wildcarded in every reply prefix. Optional query.checksum uses the counter checksum format and covers all parameters. Do not combine with passive reports. AI submission needs USB observation, three distinct values per copied byte across complete polls and one exact template cycle. Check parameterMismatch in replay.

**Multi-poll sessions.** Use analysis.flows as leads only. Capture startup and consecutive polls on each connection. Set query.sessionPolls (2–1024, including startup) only on initialize. The handle and ACK persist in memory, never battery readings. Reconnect, failure or expiry resets the session and counter seed. For two-poll sessions confirm two separate pairs. Combine sequence and parameters at distinct offsets with distinct echoes. Use only sequence.checksum after both substitutions.

**Conditional requests.** With query.branch={"report":1,"offset":4,"mask":8,"equals":8,"otherwise":[…]}, use bytes when (earlier reply byte & mask) matches the equals field. Otherwise use the full alternate template. Keep the same ID, length and counter seed and change at least one fixed command byte. Verify each path twice in complete polls and check replay for resumed sessions and branches.

**Variable Input replies.** Set query.stream instead of join. For a single variable-length packet specify only length, payload and minLength. For fragments, index, length and count are offsets of the fragment number, valid payload size and total count. Alternatively replace count with last and lastMask for a final bit. Set base to 0 or 1, payload to the data start and minLength to the shortest complete size. Retain the first header and append valid payloads in index order. Map fields after the header within minLength. Limit 32 fragments and 256 bytes total. Use observed USB replay for raw transfers, one assembled frame per stream for manual replay. Never fill gaps or splice sessions.

For fragmented Input replies use identical query objects with join=true and disjoint prefixes. Order fragments in the profile, regardless of arrival order. Read fields from the first slot, retaining its full packet then appending each subsequent fragment without ID or prefix. Replay physical packets in profile order. Test multi-byte fields across boundaries in both byte orders against independent controls.
## Compare individual parts

If the manufacturer’s app shows individual percentages, BatteryHub can look for each part in directly readable reports with different IDs on the same interface. If the receiver requires a request first, see [Fixed queries and multiple reports](#fixed-queries-and-multiple-reports).

1. Under **Custom devices**, select **Auto-detect** beside your receiver and open **Compare readings**. Choose a device type and add only parts whose percentages you can check independently. For a shared receiver, choose **Other** and add “Keyboard” and “Mouse”. If a headset reports just the case and the right earbud, choose **Headset** and add only those two.
2. Select a part, enter its current whole-number percentage from 1 to 100 and choose **Compare once**. For a case at 71% and a right earbud at 38%, select Case and compare 71, then select Right and compare 38.
3. Wait for each level to change. **Every part needs at least two distinct readings.** For example, the case might drop from 71% to 69% while the right earbud charges from 38% to 44%. Pause the task if a level takes longer to change. After a list change, the next comparison keeps readings for parts with matching names. Collect new readings for parts you add or rename.
4. When every part has a unique match, BatteryHub combines the fields and reads them together. Check each result before choosing **Confirm and monitor**. Comparison identifies battery levels only. To set connection, charging or mute flags, use the documented bit positions in **Advanced** and test again.

## Find the battery field with two readings

Use this method when a report contains a **whole-number percentage from 1 to 100**. Get both reference values from the manufacturer's app or the device display. Your entries serve only as comparisons. They never become the battery reading on the Dashboard.

### Walk through a comparison

Suppose the headset manufacturer's app shows **75%**.

1. Under **Find battery level**, select **Compare readings**. Enter `75` without the percent sign. Select **Read and compare**, check the device and report count, then select **Compare now**. BatteryHub skips reports the device cannot return. If several positions match, leave them for now.
2. Keep the same device and report selection. Use the headset normally until the app shows a different level, such as **71%**. Wait for the actual reading to change before entering a new number.
3. Enter `71`, select **Read and compare** and confirm again. BatteryHub checks only reports it could read the first time. If exactly one field in the same report matches both readings, the wizard advances to **Verify and enable**. If several positions still match, select **Start over**. Wake the device and retry if a report is temporarily unavailable.
4. [Save and verify](#save-and-verify). Ideally, check a third distinct reading. If the device shows 68% while BatteryHub keeps showing 71%, disable the rule.

If the manufacturer's app locks the device, note its latest reading, close the app and immediately run the comparison. Check the level again before each comparison. Avoid using an old value cached by Windows.

### How BatteryHub finds a match

These numbers are fictional. Ordinary comparison filters locally and shows only possible positions and decoding options. Sharing full reports requires separate permission.

| Sample | Known level | Byte 0 | Byte 1 | Byte 2 | Byte 3 |
| --- | --- | --- | --- | --- | --- |
| First | 75% | Report ID | 170 | **75** | 75 |
| Second | 71% | Report ID | 170 | **71** | 75 |

Bytes 2 and 3 both start at 75. Only byte 2 follows the battery level down to 71, so BatteryHub suggests a **Battery offset** of `2`. **This is still a candidate.** Two matching readings can be a coincidence.

Comparison checks the full byte and the low seven bits, using masks `FF` and `7F` respectively. A device may use the top bit for another status. Never assume it means charging. Consult the protocol if the battery uses four bars, 16 levels, millivolts or multiple bytes. Empty fields often contain zeros, so comparison requires nonzero readings. Monitoring supports a genuine 0%.

## Choose parts for a real device

1. **Choose the parts.** Go to **Custom devices → Advanced**, select your receiver and choose **Build your own**. Choose a device type, then select **Add battery** or enter a name to add a custom part. Use the arrows to adjust the order. You can also start with **Edit this template** in a sample.
2. **Select a report.** Expand **Receiver and report** and select the actual interface. Check its VID, PID, usage page, usage, report type, ID and total length. Sample IDs, offsets and flags are illustrative. Check the actual protocol for each field. For multiple reports, check each one and the `report` index on status fields.
3. **Set each field.** Suppose the protocol puts the case level at byte 9 and the right earbud at byte 3. Even with Case first in the list, enter `9` for Case and `3` for Right. Count the report ID as byte 0. Expand **Encoding, mask and status flags**. Use the documented mask, byte order and status bits. Leave undocumented flags off. See [Multi-part fields](#multi-part-fields).
4. **Check a known example first.** Paste a complete hexadecimal example into **Test report**. Verify individual readings, connection states and charging indicators. Select **Next** and follow [Save and verify](#save-and-verify). A successful calculation still requires a live test to confirm the receiver actually returns that report.

## Community profiles

[Browse shared profiles](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell) · [Share my profile](https://github.com/BigTiger12688/BatteryHub/discussions/new?category=show-and-tell)

### Use a shared profile

1. Search GitHub Discussions for the brand and exact model. Check the receiver revision, connection, VID, PID and report ID. Even the same model can send different data with another receiver.
2. Copy only the JSON code block, from the opening `{` to the final `}`. In BatteryHub, open **Custom devices → Import profile**, paste into **Profile JSON** and select **Validate and import**. You can skip all attachments.
3. Check each part using the [import steps](#import-one-profile). Connect the device, select **Save and test** and compare the readings with the display or vendor app. When the level changes, select **Read once** again. If the profile includes a charging flag, test it with the cable plugged in and unplugged. [Enable monitoring](#save-and-verify) only if the readings agree. Otherwise, keep the rule disabled and reply to the original post with your model, connection and the discrepancy.

### Share a profile you tested

1. Open **Custom devices → My rules**. Select **Copy profile** beside the device you tested. Copy one profile at a time and keep the interface details in `source`.
2. Review the copy in a local text editor. Replace personal names and account details in device and part names with generic labels. Remove serial numbers, device addresses, local paths and keys. A query profile keeps `query.bytes`. If the bytes include identifiers or private data, keep the profile private. Never edit request bytes just to anonymize them. Keep your full `profiles.json` private. Do not upload logs, executables, scripts or archives.
3. Sign in to GitHub and select [Share my profile](https://github.com/BigTiger12688/BatteryHub/discussions/new?category=show-and-tell). Put the brand, model and connection in the title. Fill in the interface details, readings you verified and any untested features. Paste the single JSON object and review it before posting. Your GitHub username is public on the post. Sharing does not automatically add the profile to the official library.

## Import one profile

1. Check the **exact device model, receiver revision and connection type**. Models from the same brand can return very different data.
2. Select **Import profile**. Load a UTF-8 JSON file or paste its contents, then select **Validate and import**. Import one device at a time. The file limit is 64 KiB. Try importing the [earbud profile](custom-device.earbuds.json) or [microphone profile](custom-device.dual-mic.json).
3. Multi-part profiles open in **Find battery level**. Check **Receiver and report**, review each part and use **Test report**. Single-level profiles open in **Verify and enable**. Select **Back**, open **Advanced** and use **Simulate** with a test packet supplied by the author.
4. Before reading the hardware, check that the rule matches the connected device. Importing a profile leaves monitoring off and grants no permissions from the original computer. Exports contain only the name, type, interval and reading rule. They exclude task credentials, test permissions and the enabled state. A profile with `query` includes the request bytes in the export. Review them before use.

## Example 1. Read a percentage

[Open the Feature sample JSON](custom-device.example.json) and select **Download raw file** on GitHub to save it. The IDs are fictional. You can use simulated reports without connecting any hardware.

1. In **Advanced → Choose device**, select **Receiver · Feature**, or load the sample with **Import profile**.
2. Review the fields under **Find battery level** against the table below. Imported values are already filled in.
3. Enter `01 AA 4B 01` in **Test packet (optional)** and select **Simulate**. Expect **75%, charging**.
4. Change the last byte to `00` and try again. The reading stays at 75% and the charging indicator disappears. Try `01 AA 65 00`. BatteryHub should reject 101 as out of range.

| Field | Value in the app | Why |
| --- | --- | --- |
| Name, device type, interval | Sample receiver, headset, 60 seconds | Identifies the device and checks about once a minute. |
| Report type | HID Feature | This example puts the battery level in a feature report. |
| VID / PID | `1234` / `ABCD` | The sample vendor and product IDs. |
| Usage page / usage | `FF00` / `0001` | Selects one interface on the sample device. |
| Report ID / length | `01` / `4` | Byte 0 is `01`. The entire report is four bytes long. |
| Fixed prefix | `AA` | Requires `AA` immediately after the ID to exclude unrelated replies. |
| Battery offset / mask | `2` / `7F` | Reads byte 2 and ignores the top bit. |
| Minimum / maximum | `0` / `100` | The device already supplies a percentage. |
| Read charging status | On | This sample protocol specifies a charging flag. |
| Charge offset / mask | `3` / `01` | Checks the lowest bit of byte 3. |
| Invert charging flag | Off | A value of 1 means charging. |

`01 AA 4B 01` contains four bytes. Counting starts at zero, so the third byte, `4B`, is at offset 2. Hexadecimal `4B` equals decimal 75.

## Example 2. Read a battery level

[Open the Input sample JSON](custom-device.input.json). This example controller reports 0 to 15 bars and a charging flag in the same byte. **Only enter percentages the device actually shows when comparing readings.** Never convert bars or text labels into a reference percentage.

1. In **Advanced**, choose **Controller · Input** or import the sample file.
2. In **Test report**, enter `02 88`. The result updates automatically to **8/15 bars, charging**.
3. Try `02 08`. The level stays at **8/15** and the charging symbol disappears. `02 8F` gives **15/15, charging** and `02 00` gives **0/15**.

| Field | Value in the app | Why |
| --- | --- | --- |
| VID / PID and usage page / usage | `1234` / `ABCE` and `FF01` / `0002` | These IDs are illustrative. |
| Input report ID / length | `02` / `2` | One byte for the ID, another for the data. Leave the prefix blank. |
| Reading type | Battery bars (`bars`) | Set the minimum to `0` and maximum to `15`. |
| Battery offset / mask | `1` / `0F` | The low four bits of `88` give `8`. |
| Charging | Byte `1`, mask `80`, inversion off | The high bit is set in `88` and clear in `08`. |

### Choose a reading type

In **Advanced**, select your receiver. Use **Battery settings** for a single battery or **Build your own** for several. Set **Reading type** for each part.

- **Battery bars** shows how many bars remain. For a four-bar display numbered 0 to 4, set the range to `0` and `4`. A value of `2` shows **2/4**.
- **Status codes** maps each raw value to a label. For example, `1` might mean low and `2` normal. Check your device’s actual codes. Unlisted values give no reading.
- **Estimated percentage** uses a linear scale when the endpoints are known. A raw value of `5` on a scale of 0 to 12 shows **~42%**. The tilde marks an estimate.

If the device reports its operating status separately from the level, open **Encoding, mask and status flags → Use a shared status byte**. Enter the byte position, mask and codes for your model. The preset codes 0 to 4 are examples. This replaces the individual online, charging and full flags. You can still use a separate mute flag. Sleeping, unknown and error states suppress the battery value.

## Save and verify

If you have the manufacturer's documentation, select **Advanced** under **Find battery level**. Expand **Choose a specific report (optional)**, select the report and use the [field reference](#field-reference) to fill in the rule. Select **Next** once the simulation gives the expected result.

1. Replace any fictional sample IDs with your device's actual IDs. Under **Verify and enable**, check the name, type, connection and polling interval. Select **Save and test**, then **Read once**. If the device is unavailable, select **Save only**, connect it later and select **Read once**. **New and edited rules start disabled.** A failed test leaves automatic polling off.
2. Compare the result with the device display or the manufacturer's app. If you configured a charging flag, test both while charging and while unplugged. If connecting the cable changes the USB ID, the wired reading cannot verify the original wireless interface.
3. Once the result is reliable, select **Enable monitoring**, then **Enable**. Return to the **Dashboard** and wait for the next check. BatteryHub marks the device offline if a scheduled read fails, the device is unplugged or the report fails validation.
4. To stop polling, select **Pause monitoring**. Editing an existing entry preserves its local device ID. After editing or disabling a rule, test it again before enabling it. Deleting and recreating the entry assigns a new ID.

### Rules suggested by the assistant

After a test read, the assistant shows the actual result. Check every part before selecting **Confirm and monitor**. Other parts can change even if the lowest reading stays the same. The test record is valid for five minutes in the current process. Repeat the test if it expires. On confirmation, BatteryHub checks that the device path and USB revision still match, then reads the device again. Monitoring starts only after that read and the save both succeed. A failed read, canceled task or end of window comparison never enables a personal rule automatically.

## Field reference

Most users can select a device, compare two readings and verify the result. Use the details below when working from a documented protocol or reviewing a JSON file.

### Number formats

- Enter ordinary numbers in decimal. A **Battery offset** of `10` refers to the 11th byte. Protocol documents often call the position an *offset*.
- Use hexadecimal for battery and charging masks, the fixed prefix and test packets. Hex uses the digits 0–9 and letters A–F. Each pair represents one byte. For example, `0A` means 10, `64` means 100 and `FF` means 255. You can separate bytes with spaces. Enter `0x7F` from a specification as `7F` in the form.
- **All numeric values in JSON are decimal integers.** The form values `FF00`, `7F` and `80` become `65280`, `127` and `128`. In Windows Calculator, switch to **Programmer**, select **HEX**, enter the number and read the **DEC** value.

### General settings and report selection

The prefix `source.` refers to the `source` object in the JSON file. Values in this table use Example 1.

| Field | Meaning | Where to find it or what to enter |
| --- | --- | --- |
| Device name `name` | Name on the Dashboard | Choose 1–64 characters. Exclude line breaks and other control characters. |
| Device type `kind` | Sets the icon and shortcuts for adding parts. The device’s protocol determines how to read its battery. | `mouse`, `keyboard`, `headset`, `gamepad`, `microphone`, `speaker`, `phone` or `other` |
| Read interval `intervalSec` | Time between battery checks | 3–3600 seconds. The desktop app checks for due rules every 3 seconds, so a read may occur slightly later. Longer intervals wake devices less often. |
| Report type `source.type` | How to request the report | Select `feature` or `input` based on the documentation or available reports. |
| Vendor ID `source.vid` | Manufacturer | Filled in from the device, for example `1234`. |
| Product ID `source.pid` | Product within the vendor's range | Filled in from the device, for example `ABCD`. Neither ID may be `0000` or `FFFF`. |
| Usage page `source.usagePage` | Group of functions on the device | Filled in from the device, for example `FF00`. Only vendor-defined pages `FF00` through `FFFF` are allowed. |
| Usage `source.usage` | Specific function within that group | Filled in from the device, for example `0001`. Cannot be `0000`. |
| Report ID `source.reportId` | Report to read on the chosen interface | Use an ID declared by the device, such as `01`. If the device uses unnumbered reports, put `00` in byte 0. |
| Report length `source.length` | Full length Windows provides for this report type | Filled in from the device. Use 2–256 bytes, including byte 0 and any trailing zero padding. |
| Additional reports `source.reports` | Combine replies on one interface | Optionally list 1–7 more. See [Fixed queries and multiple reports](#fixed-queries-and-multiple-reports). |
| Fixed request `query` | Request a specific battery or status reply | Optional. Use only for a verified query when direct reads are insufficient. |

### Multi-part fields

Use `source.batteries` for one to eight parts, including a single battery that reports bars or states. Keep the shared report descriptor and `source.prefix`. Remove `offset`, `mask`, `min`, `max` and `charge` from the top level of `source`. All fields below except `source.connection` belong to a single entry in the array.

| Field | How to use it |
| --- | --- |
| `name` | Use 1–8 parts per profile. Each name must contain 1–24 characters and be unique regardless of case. Choose your own names such as “Keyboard”, “Mouse” or “Main battery”. Each part uses its own `offset` wherever it appears in the array. |
| `report` | The level defaults to report `0`. Each of `status`, `online`, `charge`, `full` and `mute` can set its own `report`. Omitted indices inherit the part’s report. |
| `role` | Optional. Choose `microphone` (repeatable), `Left`, `Right` or `Case`. If omitted, BatteryHub recognizes the names `TX1` through `TX8`, `Left`, `Right` and `Case`. When you rename `TX1` to “Host” in the editor, keep its `microphone` role so it still counts as a microphone. |
| `offset`, `encoding` | Count from the report ID at byte 0. The level must start after the prefix. Default `u8` reads one byte. Use `u16le` or `u16be` for two consecutive bytes in little-endian or big-endian order. |
| `mask`, `min`, `max`, `inverted` | Select contiguous bits. For ordinary percentages use `255`, `0` and `100` in JSON. A full 16-bit mask is `65535`. Set `inverted` to `true` for a reversed scale. |
| `scale`, `states` | Use `percent` (default), `bars`, `estimate` or `state`. For `state`, map codes in `states`, for example `[{"raw":1,"label":"low"},{"raw":2,"label":"normal"}]`. Leave inversion off. |
| `status` | A separate status byte uses `offset`, `mask` and its own `states`. For example `{"offset":3,"mask":255,"states":[{"raw":2,"label":"charging"}]}`. Unlisted values mean unknown. |
| `online`, `charge`, `full`, `mute` | Configure each state separately with `offset`, a single-bit `mask` and optional `inverted`. For example, `"online":{"offset":5,"mask":2}` means the part is online when bit 1 of byte 5 is set, counting bits from 0. Fields cannot share bits. |
| `source.connection` | Optional `usb` or `2.4g` changes the connection label. Both still read the selected USB interface. |

Offline and out-of-range values do not affect the minimum. If the receiver also reports zero for a disconnected part, BatteryHub needs an independent connection flag to distinguish it from an empty battery.

### Decoding rules

| Field | Meaning | What to enter |
| --- | --- | --- |
| Fixed prefix `source.prefix` | Constant bytes that identify the reply | Optional for direct reads. Use up to 16 fixed bytes immediately after the report ID. Form value `AA 0F` becomes `[170,15]` in JSON. Exclude changing values such as battery level or charging status. |
| `source.prefixMask` | Ignore selected parts of a reply prefix | Omit for exact matching. `A1 ?? 02` becomes `prefix: [161,0,2]` with `prefixMask: [255,0,255]`. `A?` uses 240 and `?F` uses 15. Keep at least one exact byte and set ignored bits to zero. |
| Battery offset `source.offset` | Byte containing the level | Byte 0 is reserved for the report ID. Use `1` through `length − 1`, counting the prefix too. |
| Battery mask `source.mask` | Bits holding the level | `FF` selects the whole byte, `7F` the low seven bits and `0F` the low four. Select one contiguous group of bits. BatteryHub shifts higher bits to the right automatically. |
| Minimum `source.min` | Raw value for an empty battery | Usually `0`. Must be less than the maximum. |
| Maximum `source.max` | Raw value for a full battery | Use `100` for percentages. For bars, choose **Battery bars** as in Example 2. |
| Read charging status `source.charge` | Whether to read a separate charging flag | If the flag is undocumented, leave this off and omit the entire `charge` object in JSON. The device may still be charging even without a charging indicator. |
| Charge offset `source.charge.offset` | Byte containing the charging flag | Count as for the battery offset. You can use the same byte if the bits do not overlap. |
| Charge mask `source.charge.mask` | Single bit indicating charging | Choose exactly one of `01`, `02`, `04`, `08`, `10`, `20`, `40` or `80`. |
| Invert charging flag `source.charge.inverted` | Which bit value means charging | Off by default, so 1 means charging. Turn it on or set `true` in JSON only if the protocol specifies that 0 means charging. |
| Test packet | Simulated input for checking the calculation | Include the report ID, fixed prefix and trailing padding. BatteryHub neither saves this packet in the profile nor sends it to the device. |

A mask keeps only the bits you need. With `88`, the mask `0F` keeps the rightmost `8`. The mask `80` tests whether the top bit is set.

The percentage setting scales the masked value to the specified range. A value outside that range gives no reading. If `FF` means unknown, keep it outside the valid range so it cannot appear as a full battery.

## Ask the manufacturer about the report format

Search for the full model name, receiver revision and `HID battery report`. Start with published protocols, developer documentation or existing integration notes. Check whether examples cover the USB receiver or the Bluetooth version. A product page that only lists Windows compatibility provides too little information to identify the fields.

You can send the manufacturer this request.

> I would like to check this device’s battery on Windows. Does its USB receiver support GetFeature or GetInputReport directly? If a status request is needed, could you provide the send type, complete bytes, timeout and minimum polling interval? Please include the VID, PID, usage page, usage, type, ID, full length including ID and fixed prefix for each reply. Which offsets, masks, ranges and flags represent each battery, connection state and charging status? Could you share sample replies with known battery levels while charging and unplugged?

Some specifications describe only the payload and list the report ID separately. If the first payload byte contains the battery level, the BatteryHub offset is usually `1`. Reconstruct a full sample report and try a simulation. Ask the manufacturer to clarify any remaining gaps.

## Troubleshooting

| Symptom | What to try |
| --- | --- |
| The device is missing from the list | Check the Dashboard for existing support. Connect the USB receiver and check the ignore list. BatteryHub filters out ordinary keyboard and mouse input, Bluetooth interfaces, firmware update ports, reserved models and devices without readable vendor-defined reports. |
| Two devices share a name or multiple interfaces match | Connect only the target receiver and scan again. If one receiver exposes several identical interfaces, BatteryHub cannot distinguish them safely and declines to read. |
| The device is busy or cannot return a report | Wake the device, close any manufacturer utility using it and scan again. Some Input devices only push events and cannot return a `GetInputReport` snapshot. |
| A profile is already enabled | Edit the existing entry or disable it first. Only one rule can be enabled per VID and PID pair. |
| Neither comparison finds a match | Check the reference percentages and keep the report ID and type unchanged. If documentation points to another report, select it and repeat both comparisons. Ask the manufacturer about discrete levels, millivolts or proprietary commands. |
| Simulation works but a hardware read fails | Simulation only checks the calculation. Verify the device IDs, report type, length, ID and prefix. Keep protocol checks in place even if removing one would make unrelated data pass. |
| The value stays constant or changes implausibly | Disable the rule. You may have selected a constant, status code or unrelated field. Compare two different known levels and verify with a third. |
| A value is out of range or the report length is wrong | Check byte 0, trailing zeros, decimal and hexadecimal notation, mask and range. Some receivers return special values when disconnected. |

## Local storage

BatteryHub stores up to 64 personal rules in `%LOCALAPPDATA%\BatteryHub-Rust\profiles.json`. Use **Import profile** for downloaded files. Never overwrite the local file with a download. Before sharing a single profile, check its custom name for personal information.

You can save an unfinished task locally. Check the device again when resuming. A draft may include the model, candidate fields, reference percentages and notes. Keep the full data directory private. Full reports and vendor traffic stay in task memory and are excluded from paused task data. Fixed query bytes are saved with the profile.

Profiles cannot run scripts. Importing and offline replay send no requests. Review a query in the desktop app before a live test. Saved rules block experimental probing for the same device, even while disabled. Deleting all matching rules removes that protection. Only the authorized recipient can access the selected replies through **Full reports**.
