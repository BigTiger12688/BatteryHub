# Add a USB device to BatteryHub

<p align="center"><a href="custom-devices.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/custom-devices.html">🌐 Online docs</a></p>

**Check for a match first.** Search by model or `VID:PID` or download JSON from [Community profiles](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell). Keep the bundled rule. Review the target and queries, test a reading, then enable the profile. To switch back, disable the personal rule and restore the library rule if you previously removed it.

![Components and queries in Advanced](screenshots-en/rule-editor.png)

If the **Dashboard** already shows the right battery level, you can skip this guide. **Custom devices** is for USB peripherals and 2.4 GHz receivers that BatteryHub has yet to recognize. Many of these devices exchange information with Windows using HID (Human Interface Device). Each message from the device is called a *report*. Some reports include a battery reading.

Plug in the receiver and wake the peripheral. BatteryHub first checks Windows battery information and the local copy of its official device library. **If a match is available, you can use the device without setting up AI or finding someone else's profile.** Otherwise, open **Custom devices** and find your device. Choose the approach that fits what you know.

> [!TIP]
> Setting up a custom device can be complex and requires capturing data exchanged with the device. We recommend starting with AI assistance.

| What you have | Where to start |
| --- | --- |
| An unlisted receiver whose reports you want AI to compare | [Let AI capture device reports](#let-ai-capture-device-reports) |
| The vendor app shows a level, but direct reads fail and no protocol is published | [Observe a vendor battery query](#observe-a-vendor-battery-query) |
| You want to choose your own parts and see sample readings | [Build your own set of parts](#build-your-own-set-of-parts) |
| Known battery offsets and flags | [Choose parts for a real device](#choose-parts-for-a-real-device) |
| A receiver needs a query first or splits its reply across reports | [Fixed queries and multiple reports](#fixed-queries-and-multiple-reports) |
| A local AI client | [Client guide](ai.en.md) |
| You want to find a profile for your model or share one you tested | [Community profiles](#community-profiles) |
| A BatteryHub profile for the same model and receiver revision | [Import one profile](#import-one-profile) |
| Protocol documentation, or an interest in trying sample data | [Example 1. Read a percentage](#example-1-read-a-percentage) and [Example 2. Read a battery level](#example-2-read-a-battery-level) |
| A battery gauge with a few bars, without an exact percentage or documentation | [Ask the manufacturer about the report format](#ask-the-manufacturer-about-the-report-format) |

> [!IMPORTANT]

## Let AI capture device reports

Select the receiver, choose **Auto-detect → Copy prompt** and give the prompt to a client that can run commands on this PC. Keep BatteryHub running.

Check USBPcap under **My AI client**. Copying the prompt leaves capture idle. The client chooses when to start and stop, read reports, analyze traffic, build a profile and replay it. No manual capture is needed. For an independent check, open the vendor battery page or change one charging state.

Open **Reports and traffic** to view recent data. The client can switch vendor reports on this device without a separate permissions dialog.

If asked for a control, change just one condition, such as plugging in a charger. Let the client capture again and compare. Check the original units, including bars or status labels, without converting them.

If there is no usable trace, the client should distinguish no matching traffic, one-way traffic and unpaired requests. Check whether the vendor utility is reading through this receiver. A single value cannot identify a battery field.

Give the task code only to a trusted client. It can access full vendor reports, traces and notes for this device and may forward them to its model provider. There is no task timer or call quota. Pause, disconnect AI, end the task or exit to invalidate the code. Data already sent cannot be recalled.

## Observe a vendor battery query

**The vendor app shows a level but a direct read fails?** Some receivers require a query. Compare idle traffic with automatic polling.

**Ordinary battery reads and Capture reports work without USBPcap.** You need the driver only to observe communication between the vendor app and your receiver.

**Before you install.** BatteryHub includes the original USBPcap installer. Installing this third-party kernel driver requires administrator privileges and may require a restart. You can cancel at the prompt. AI cannot install the driver, and installation grants no capture access.

1. Check USBPcap under **Custom devices** or **My AI client**. If missing, choose **Install USBPcap** and follow the installer. A restart may be needed.
2. BatteryHub requests administrator rights at launch. If USBPcap access fails, exit BatteryHub from the tray, reopen it and accept the Windows prompt.
3. The client checks its permissions and existing traces before starting USBPcap as needed. Keep the receiver connected. Complete any sign-in or device connection prompt in the vendor utility.
4. If there is no usable trace, the client should distinguish no matching traffic, one-way traffic and unpaired requests. Check whether the vendor utility is reading through this receiver. A single value cannot identify a battery field.
5. If asked for a control, change just one condition, such as plugging in a charger. Let the client capture again and compare. Check the original units, including bars or status labels, without converting them.
6. **Ask AI to verify the evidence.** Look for periodic requests or those tied to opening the device page and fields that track actual readings. Replay only `IN` replies from the same round offline. While traffic access is active, each fixed query AI proposes needs at least two identical transmissions, each followed by a matching reply. Repetition alone cannot establish safety. If the purpose is unclear, stop and ask the manufacturer.
7. The client can test queries corroborated by current USB traffic. Even repeated commands can change settings. Verify their purpose and check fresh readings and charging states for each part before enabling monitoring.

**Capture and privacy.** You can repeat captures. Older records rotate out of memory. USBPcap may see other traffic on the same receiver and cannot identify the sending process. BatteryHub filters in memory, discards unrelated events and writes no trace log files.

Only the authorized recipient receives filtered vendor commands on the target interface (Output or Set Feature) and selected replies (Input or Get Feature). Audio, ordinary keyboard and pointer data and mixed input reports are excluded. Messages may include device identifiers. Your client may forward them to its provider.

**No matching events?** Confirm the vendor app is using this receiver and check the interface and report IDs. The app may show cached data, or the device may use a different protocol. Never guess commands, change settings or try firmware updates to find a query. Authentication challenges and multi-step requests may need a dedicated driver.

## Test without hardware

### Build your own set of parts

Open **Custom devices → Build your own**, or select **Build your own** under **Try sample devices**. This works without a receiver or network access.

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
3. Go back to the samples and select **Dual microphones**. Compare **TX2 at 0%** with **All offline**. The first has a live 0% reading. The second has no live reading. The first microphone frame uses a LARK A2 reply and sample device IDs. The demo decodes locally. For hardware, use the [bundled profile](lark-a2.en.md) or see the [profile with a query](custom-device.lark-a2.json).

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

BatteryHub uses standard battery readings when Windows provides them. Device library profiles define vendor queries and decoding rules. You can edit and reset bundled profiles separately from **My rules**. The model, USB device revision, interface, report type, ID and length must all match. If the device is busy, returns an invalid value or exposes duplicate interfaces, BatteryHub leaves the reading unavailable. You can disable individual library rules.

BatteryHub uses the bundled library until it installs a signed update. An enabled personal rule takes priority. When you pause it, a matching enabled library rule can resume reading. You can also run **Auto-detect** again. You can keep the personal rule as a backup. Experimental probing continues to skip devices with saved personal rules.

For devices without a known rule, the local assistant checks the value ranges in the device's report descriptor. Without a reference reading, only an individually declared 8-bit vendor-defined value with a range of 0–100 can qualify as a candidate. **Verify that the percentage actually represents battery charge.** Signal strength and volume can also use percentages. Check the reading against the manufacturer's app or the device display before enabling monitoring.

## Get help from AI

Use device notes for model, firmware or sanitized protocol details. Copying the prompt saves notes to the local task. Keep private information and credentials out.

The client can test queries corroborated by current USB traffic. Even repeated commands can change settings. Verify their purpose and check fresh readings and charging states for each part before enabling monitoring.

[My AI client](ai.en.md)

## Step 1. Find the right device

1. In BatteryHub on Windows, select **Add device** or open **Custom devices**.
2. Turn on the peripheral, wake it and plug in the USB receiver. For wireless mice and headsets, look for the **receiver**. A charging cable may supply power only or expose a different product ID.
3. BatteryHub scans automatically. If you just plugged in the receiver, select **Rescan** to refresh the list. If two receivers share a name, leave only the target receiver connected and scan again. Never unplug a device during a firmware update.
4. For a guided task, select **Auto-detect** on the main list. To edit a protocol, **click the device name once** in **Advanced**. BatteryHub groups the interfaces for a model into one entry and fills in the model, usage, IDs and lengths.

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

1. `source` is report `0`. List up to seven additional reports in `source.reports`, starting at index `1`. Specify `type`, `reportId`, `length` and any documented `prefix` for each. They share the same VID:PID, usage page and usage. Every report must supply at least one field.
2. Multiple reports require `source.batteries`. Here the level offsets are 2 and 3 in the main report. Both `online.report` and `charge.report` are `1`, selecting the first additional report. `report` is the **position in this profile**. The device’s `reportId` is a separate number.
3. Count from byte 0, the ID, in each report. Fields within one report cannot share bits. A missing reply, wrong length, ID or prefix invalidates the entire poll. BatteryHub never fills gaps with older data.

### Devices that need a vendor query

The bundled profile monitors the LARK A2 PC receiver. Custom device sessions do not preload its protocol.

The [LARK A2 profile](custom-device.lark-a2.json) targets `3547:0411` on `FF90:0001`. The base interval is three seconds. Scheduling may lengthen it. The receiver gets a fixed 64-byte `HEART_GET` request starting with `55 AA DD 10 40` and padded with zeros. The reply begins with `55 BB DD 10`. Offsets 7 and 8 indicate presence, 9 and 10 hold TX1 and TX2 levels, and 22 holds mute and charging flags. The enabled profile shares the library rule’s polling cycle. The `0412` camera receiver is incompatible.

Try this profile without hardware. Download the JSON above into the folder containing `BatteryHub.exe`. Replay the four replies from the built-in dual microphone example. Expect `isolated` to be true and `levels` to show `96, 18, 0, -1`. The third frame contains an online empty battery. Both transmitters are offline in the fourth. No command reaches the receiver.

```powershell
$profile = Get-Content -LiteralPath '.\custom-device.lark-a2.json' -Raw -Encoding UTF8 | ConvertFrom-Json
$sample = '{"example":"dual-mic"}' | .\BatteryHub.exe profile-lab --stdin | ConvertFrom-Json
$body = @{ profile = $profile; packets = $sample.packets; expected = @(96, 18, 0, -1) }
$body | ConvertTo-Json -Depth 16 -Compress | .\BatteryHub.exe profile-lab --stdin | ConvertFrom-Json |
    Select-Object isolated, levels
```

- Place the request in `source.query` or the corresponding `source.reports[].query`. Choose `output` or `feature` for its `type`. Supply all 2–256 bytes as space-separated uppercase hex pairs in `bytes`, including the request ID and required padding. The reply still uses `input` or `feature` and must specify a fixed `prefix` after its ID.
- `timeoutMs` defaults to 500 and accepts 100–1000. If one request produces several replies, repeat the identical query and timeout on each. The sum for distinct requests must stay within 1400 ms per poll.
- **Use only verified battery or status requests.** Format checks cannot tell whether unknown bytes will change settings. Replay known replies first. Check the model, firmware, bytes and interval before approving a desktop test. Enabling monitoring sends the request periodically. Never guess commands or try pairing, resetting, writing settings or updating firmware. Authentication challenges need a dedicated driver.

**Counter queries** work only for read-only polling with a +1 byte counter wrapping from 255 to 0 and echoed by the device. Check live.usb.analysis.sequences. An AI proposal requires three consecutive matching exchanges in one trace. Independently confirm the command purpose even if the pattern matches. Never probe or approve a request. Stop on ambiguous protocols or authentication challenges.

Use the first complete request for query.bytes. Set query.sequence.offset to the request counter offset (at least 2) and echo to the reply offset marked ?? in the prefix. ID is at 0. Optional query.sequence.checksum has type (sum8, negSum8 or xor8), start and offset. Cover the bytes from start up to but excluding checksum offset, including the counter. Keep the low byte. The template must pass this check. A restart resets the sequence to the template.

For a verified read-only handshake set query.initialize=true on the first fixed command only. By default wait for an ACK every poll. Inspect analysis.dependencies. sourceRequest, request, copies[].sources[].reply and replyHeaders are [trace,event] hints. Verify all changing bytes and alternative checksumCandidates, never guess. Copy at most eight bytes using query.parameters=[{"report":0,"from":3,"offset":2,"echo":2}]. Source report and from are physical slot and byte (ID=0, from>=1). Destination offset>=2. Optional echo must be wildcarded in every reply prefix. Optional query.checksum uses the counter checksum format and covers all parameters. Do not combine with passive reports. AI submission needs USB observation, three distinct values per copied byte across complete polls and one exact template cycle. Check parameterMismatch in replay.

**Multi-poll sessions.** Use analysis.flows as leads only. Capture startup and consecutive polls on each connection. Set query.sessionPolls (2–1024, including startup) only on initialize. The handle and ACK persist in memory, never battery readings. Reconnect, failure or expiry resets the session and counter seed. For two-poll sessions confirm two separate pairs. Combine sequence and parameters at distinct offsets with distinct echoes. Use only sequence.checksum after both substitutions.

**Conditional requests.** With query.branch={"report":1,"offset":4,"mask":8,"equals":8,"otherwise":[…]}, use bytes when (earlier reply byte & mask) matches the equals field. Otherwise use the full alternate template. Keep the same ID, length and counter seed and change at least one fixed command byte. Verify each path twice in complete polls and check replay for resumed sessions and branches.

**Variable Input replies.** Set query.stream instead of join. For a single variable-length packet specify only length, payload and minLength. For fragments, index, length and count are offsets of the fragment number, valid payload size and total count. Alternatively replace count with last and lastMask for a final bit. Set base to 0 or 1, payload to the data start and minLength to the shortest complete size. Retain the first header and append valid payloads in index order. Map fields after the header within minLength. Limit 32 fragments and 256 bytes total. Use observed USB replay for raw transfers, one assembled frame per stream for manual replay. Never fill gaps or splice sessions.

For fragmented Input replies use identical query objects with join=true and disjoint prefixes. Order fragments in the profile, regardless of arrival order. Read fields from the first slot, retaining its full packet then appending each subsequent fragment without ID or prefix. Replay physical packets in profile order. Test multi-byte fields across boundaries in both byte orders against independent controls.
## Choose parts for a real device

1. **Choose the parts.** Go to **Custom devices → Advanced**, select your receiver and choose **Build your own**. Choose a device type, then select **Add battery** or enter a name to add a custom part. Use the arrows to adjust the order. You can also start with **Edit this template** in a sample.
2. **Select a report.** Expand **Receiver and report** and select the actual interface. Check its VID:PID, usage page:usage, report type, ID and total length. Sample IDs, offsets and flags are illustrative. Check the actual protocol for each field. For multiple reports, check each one and the `report` index on status fields.
3. **Set each field.** Suppose the protocol puts the case level at byte 9 and the right earbud at byte 3. Even with Case first in the list, enter `9` for Case and `3` for Right. Count the report ID as byte 0. Expand **Encoding, mask and status flags**. Use the documented mask, byte order and status bits. Leave undocumented flags off. See [Multi-part fields](#multi-part-fields).
4. **Check a known example first.** Paste a complete hexadecimal example into **Test report**. Verify individual readings, connection states and charging indicators. Select **Next** and follow [Save and verify](#save-and-verify). A successful calculation still requires a live test to confirm the receiver actually returns that report.

## Community profiles

[Browse shared profiles](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell) · [Share my profile](https://github.com/BigTiger12688/BatteryHub/discussions/new?category=show-and-tell)

### Use a shared profile

A post marked **[待实测]** or **[Unverified]** still needs a hardware check. Match the model, receiver revision, connection and app version before downloading. A shared VID:PID alone cannot identify the device.

- For **trial profiles** with an issue number, open **Request device support → Try a proposed profile**. Enter the original issue number, check the fingerprint and review the query before reading once. Leave background monitoring off. [Report the result](https://github.com/BigTiger12688/BatteryHub/blob/main/.github/DEVICE_REQUESTS.md) on that issue even if the first read failed.
- Open **complete library rules** from **Device library → Import profile** or **Request device support → Try a proposed profile**. You can add previously unlisted IDs. Back up your edits before replacing a local rule. If an older client reports a missing library entry, update to a build that supports standalone imports. A post marked **[暂停试读]** is on hold.

For a personal profile shared by another user, follow these steps.

1. Search GitHub Discussions for the brand and exact model. Check the receiver revision, connection, VID:PID and report ID. Even the same model can send different data with another receiver.
2. Download the attachment. Go to **Device library → Import profile → Choose file**, then select **Open profile**. You can also paste JSON from a code block.
3. Follow the [import steps](#import-one-profile) for the type of rule you received. Compare the level, charging status and each part with the device display or vendor app. Reply to the original post with the model, connection and outcome. Pause the rule if the readings are incorrect.

### Share your profile

Search **Device library** by name or VID:PID. Personal rules appear first. Change the page size or jump to a page at the bottom. Choose **Edit** to see which settings the rule offers, such as reporting steps and the sleep delay. Rules with report templates also let you edit battery offsets, masks and status checks. Changes apply to that rule alone. You can reset edits or restore deleted built-in rules. Copying, exporting or sharing includes current settings. The exported file includes the device’s read procedure and settings.

Open **USB capture**, follow the USBPcap installation prompt and choose your device. Capture runs until you stop it unless you select a 5, 15 or 30 second countdown. The live view keeps the latest 1,000 matching vendor HID reports. Sending works with or without capture. Select an Output or Feature channel and enter one complete hexadecimal report, including its report ID if present and every zero byte. For ID —, enter just the data. The report must match the channel. BatteryHub never pads, truncates, or splits it. Use the arrow beside a compatible outgoing report to load its bytes for review. Leave the separate control SETUP field out of the send box. Send only commands you understand. Unknown commands may change device settings.

1. In **Device library → My rules**, choose **Edit**. Check the device and part names, icon and interval. The same options appear on AI candidates before enrollment. For a saved rule, **Advanced** opens the report editor. Changing the protocol requires a new test.
2. Remove personal names before sharing. Check the query bytes for private identifiers. Keep sensitive profiles, logs and the full `profiles.json` private.
3. Select **Share** to copy a single file and open a GitHub discussion draft. Check the title, for example `[Profile] Example · 2.4 GHz · 1234:ABCD`. Press **Ctrl+V** in the attachment field. If your browser cannot paste files, drag in the .json saved with **Export profile**. Wait for the upload to finish and review before posting. For an unverified profile, add `[Unverified]` to the title and include version requirements, test steps and the original issue link. For a tested profile, describe the parts and states you checked and any limitations.

## Import one profile

1. Check the **exact device model, receiver revision and connection type**. Models from the same brand can return very different data.
2. Select **Import profile**. Load a UTF-8 JSON file or paste its contents, then select **Open profile**. Import one device at a time. The file limit is 64 KiB. Try importing the [earbud profile](custom-device.earbuds.json) or [microphone profile](custom-device.dual-mic.json).

**Is the VID:PID missing from your library?** Go to **Device library → Import profile**, choose the JSON file, then select **Open profile**. For a complete library rule, select **Add to device library**. You can add a rule offline, without a signature, a hardware test or an official listing. BatteryHub reads the battery when you connect a matching device.

For an existing ID, check the interface and commands in **Changes** before replacing the rule. Only one reader runs for that device. An enabled personal rule takes priority. If an official update later adds the same ID, your local import stays selected. To switch, edit the rule in **Device library** and select **Use official rule**.

Opening a file sends no commands to the device. Check the model, receiver revision and file source before adding it. Profiles marked as awaiting hardware tests still need confirmation on a real device. A new communication method may require an app update.

**Do I need to delete the existing rule first?** No. Check which editor opens when you open the file.

| Editor | Before you confirm | What happens next |
| --- | --- | --- |
| Library rule with a matching ID | Expand **Changes**. Export the local rule first if you want a backup. | The imported rule replaces the whole local rule. You can restore a deleted rule. An identical rule needs no replacement. |
| Personal rule | Check the model, receiver revision and query bytes. An exact match opens the existing record. | A new profile starts disabled. Only one personal rule per VID:PID can be active. Pause the old rule before testing and enabling the new one. |

An active personal rule takes priority. Replacing a library rule leaves the personal rule active. If the library or a local rule changes during review, import the file again to see the latest comparison. If the model or protocol does not match, check the revision with the author. Leave the hardware IDs intact.

**Verify a personal rule after import**

1. Multi-part profiles open in **Find battery level**. Check **Receiver and report**, review each part and use **Test report**. Single-level profiles open in **Verify and enable**. Select **Back**, open **Advanced** and use **Simulate** with a test packet supplied by the author.
2. Before reading the hardware, check that the rule matches the connected device. Importing a profile leaves monitoring off and grants no permissions from the original computer. Exports contain only the name, type, interval and reading rule. They exclude task credentials, test permissions and the enabled state. A profile with `query` includes the request bytes in the export. Review them before use.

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
| VID:PID | `1234:ABCD` | The sample vendor and product IDs. |
| Usage page:usage | `FF00:0001` | Selects one interface on the sample device. |
| Report ID / length | `01` / `4` | Byte 0 is `01`. The entire report is four bytes long. |
| Fixed prefix | `AA` | Requires `AA` immediately after the ID to exclude unrelated replies. |
| Battery offset / mask | `2` / `7F` | Reads byte 2 and ignores the top bit. |
| Minimum / maximum | `0` / `100` | The device already supplies a percentage. |
| Read charging status | On | This sample protocol specifies a charging flag. |
| Charge offset / mask | `3` / `01` | Checks the lowest bit of byte 3. |
| Invert charging flag | Off | A value of 1 means charging. |

`01 AA 4B 01` contains four bytes. Counting starts at zero, so the third byte, `4B`, is at offset 2. Hexadecimal `4B` equals decimal 75.

## Example 2. Read a battery level

[Open the Input sample JSON](custom-device.input.json). This example controller reports 0 to 15 bars and a charging flag in the same byte. Never convert bars or text labels into a reference percentage.

1. In **Advanced**, choose **Controller · Input** or import the sample file.
2. In **Test report**, enter `02 88`. The result updates automatically to **8/15 bars, charging**.
3. Try `02 08`. The level stays at **8/15** and the charging symbol disappears. `02 8F` gives **15/15, charging** and `02 00` gives **0/15**.

| Field | Value in the app | Why |
| --- | --- | --- |
| VID:PID and usage page:usage | `1234:ABCE` and `FF01:0002` | These IDs are illustrative. |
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

After a test read, the assistant shows the actual result. Check every part before selecting **Confirm and monitor**. Other parts can change even if the lowest reading stays the same. The test record stays in the current process. On confirmation, BatteryHub checks that the device path and USB revision still match, then reads the device again. Monitoring starts only after that read and the save both succeed. A failed read, canceled task never enables a personal rule automatically.

## Field reference

### Number formats

- Enter ordinary numbers in decimal. A **Battery offset** of `10` refers to the 11th byte. Protocol documents often call the position an *offset*.
- Use hexadecimal for battery and charging masks, the fixed prefix and test packets. Hex uses the digits 0–9 and letters A–F. Each pair represents one byte. For example, `0A` means 10, `64` means 100 and `FF` means 255. You can separate bytes with spaces. Enter `0x7F` from a specification as `7F` in the form.
- Keep filenames, previews and the JSON consistent. Identifiers use four uppercase hex digits, report IDs use two. For example, `1234:ABCD` is stored as `"vid": "1234", "pid": "ABCD"`. Use spaces between bytes, as in `"prefix": "AA BB"`. Offsets, lengths, levels and intervals are decimal.

### General settings and report selection

The prefix `source.` refers to the `source` object in the JSON file. Values in this table use Example 1.

| Field | Meaning | Where to find it or what to enter |
| --- | --- | --- |
| Device name `name` | Name on the Dashboard | Choose 1–64 characters. Exclude line breaks and other control characters. |
| Device type `kind` | Sets the icon and shortcuts for adding parts. The device’s protocol determines how to read its battery. | `mouse`, `keyboard`, `headset`, `gamepad`, `microphone`, `speaker`, `phone` or `other` |
| Device icon `icon` | Optional, independent of the device type | Choose an icon in **Edit**. When omitted, the type selects the icon. |
| Read interval `intervalSec` | Time between battery checks | 3–3600 seconds. A busy device can delay an individual read. Longer intervals wake devices less often. |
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

> I would like to check this device’s battery on Windows. Does its USB receiver support GetFeature or GetInputReport directly? If a status request is needed, could you provide the send type, complete bytes, timeout and minimum polling interval? Please include the VID:PID, usage page:usage, type, ID, full length including ID and fixed prefix for each reply. Which offsets, masks, ranges and flags represent each battery, connection state and charging status? Could you share sample replies with known battery levels while charging and unplugged?

Some specifications describe only the payload and list the report ID separately. If the first payload byte contains the battery level, the BatteryHub offset is usually `1`. Reconstruct a full sample report and try a simulation. Ask the manufacturer to clarify any remaining gaps.

## Troubleshooting

| Symptom | What to try |
| --- | --- |
| The device is missing from the list | Check the Dashboard for existing support. Connect the USB receiver and check the ignore list. BatteryHub filters out ordinary keyboard and mouse input, Bluetooth interfaces, firmware update ports, reserved models and devices without readable vendor-defined reports. |
| Two devices share a name or multiple interfaces match | Connect only the target receiver and scan again. If one receiver exposes several identical interfaces, BatteryHub cannot distinguish them safely and declines to read. |
| The device is busy or cannot return a report | Wake the device, close any manufacturer utility using it and scan again. Some Input devices only push events and cannot return a `GetInputReport` snapshot. |
| A profile is already enabled | Edit the existing entry or disable it first. Only one rule can be enabled per VID and PID pair. |
| Simulation works but a hardware read fails | Simulation only checks the calculation. Verify the device IDs, report type, length, ID and prefix. Keep protocol checks in place even if removing one would make unrelated data pass. |
| A value is out of range or the report length is wrong | Check byte 0, trailing zeros, decimal and hexadecimal notation, mask and range. Some receivers return special values when disconnected. |

## Local storage

BatteryHub stores up to 64 personal rules in `%LOCALAPPDATA%\BatteryHub-Rust\profiles.json`. Use **Import profile** for downloaded files. Never overwrite the local file with a download. Before sharing a single profile, check its custom name for personal information.

You can save an unfinished task locally. Check the device again when resuming. A draft may include the model, candidate fields and notes. Keep the full data directory private. Full reports and vendor traffic stay in task memory and are excluded from paused task data. Fixed query bytes are saved with the profile.

Profiles cannot run scripts. Opening a file and replaying samples offline send no requests. Adding or replacing a complete library rule can start monitoring a matching device immediately. Review a personal rule’s queries in the desktop app before a live test. Saved personal rules block experimental probing for the same device, even while disabled. Deleting all matching rules removes that protection. Only the authorized recipient can access the selected replies through **Full reports**.
