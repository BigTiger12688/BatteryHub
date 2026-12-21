# BatteryHub help

<p align="center"><a href="help.md">简体中文</a> · <strong>English</strong> · <a href="help.zh-TW.md">繁體中文</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/help.html">🌐 Online docs</a></p>

## Quick start

**Check the Dashboard first.** If your device already shows the correct battery level, you can start using BatteryHub right away. You can skip custom profiles, AI setup and extra drivers.

1. Turn on the device. Plug its wireless receiver into your computer or pair and connect it in Windows if you use Bluetooth.
2. Start BatteryHub and accept the Windows administrator prompt. Move the mouse or press a key to wake the device, then open Dashboard and select Refresh.
3. Find the device card and check its name and battery level. Some earbuds report separate levels for the left earbud, right earbud and charging case.
4. If the device is missing, clear your search and check Hidden and Offline. For a USB receiver, try Custom devices next.

### Check battery levels from the taskbar

Hover over the battery icon in the system tray to see your devices. If you can’t find the icon, click the small arrow near the clock. Select the pin to keep the list on screen.

The tray icon shows the lowest valid battery level among connected devices you haven’t hidden. A slash means there is no current reading. A value marked “Last known” can be out of date if the device is asleep or offline.

Click the tray icon to open the main window. Closing the window keeps BatteryHub running in the tray. To stop monitoring completely, right-click the tray icon and choose Exit.

![Five tray icon states on light and dark taskbars](screenshots-en/tray.png)

## Alerts and history

### Low battery and full charge notifications

Desktop cards show the device, the reason for the alert and the current reading. Click the card to open device details, click × to dismiss it or hover to keep it visible longer.

Each online battery is checked separately using the device’s alert settings. If the left earbud is charging at 3% and the right is in use at 5%, you still get a low battery alert for the right earbud. If several alerts fire at once, you see the most urgent one. Click the card to see all parts of the device.

![Light and dark low battery and full charge notifications](screenshots-en/notifications.png)

In Settings → Low battery alert, select a threshold or Fully charged, then click the monitor icon to send a sample desktop card. To keep alerts in Windows Notification Center, turn on Use Windows notifications under Settings → Monitoring and alerts.

### Change alerts for one device

1. On the Dashboard, select a device card to change its alias, sort order or alerts.
2. Under Low battery alert, select Use defaults, Custom or Mute. For example, if you want more time to charge your mouse, set a higher percentage for just that device.
3. Set a Charge target alert to get a notification when the battery reaches a specific level. Enter `0` to turn it off. This alert cannot stop the device from charging.
4. Select Save. To change the levels for all devices using the defaults, open Low battery alert in Settings.

### See how long a charge lasts

In Settings → Monitoring and alerts, enable Record battery history. Open Battery history and select a device and time range to see discharge and charging patterns. Turning off logging keeps your existing records.

For a custom device, the chart and charging log use a single reading, the lowest valid percentage among its online parts. If the case takes over from the left earbud as the lowest battery, the chart may jump. Keep this in mind when reading runtime estimates.

Battery life estimates need a continuous set of readings while the battery drains. You may see no estimate for a new device, one that was offline for a long time or one that reports only broad levels. Gaming, lighting and changes in use can affect runtime.

## Custom devices

Setting up a custom device can be complex and requires capturing data exchanged with the device. We recommend starting with AI assistance.

### How do I request support for a new device?

1. Right-click the tray icon and choose **Request device support**, or open it from **Custom devices**. [Check existing requests](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request) first. Add your findings to an existing issue for the same model.
2. Select a device and check the brand, exact model and connection. A receiver name can differ from the device model. Choose **Enter model manually** if it is missing. You do not need a packet capture or AI.
3. Remove personal information from the name. **Open GitHub draft** sends the displayed fields to GitHub. Review the draft, sign in and submit to publish it. If fields are empty, use **Copy info** and paste into the device info field.
4. Complete the [request form](https://github.com/BigTiger12688/BatteryHub/issues/new?template=device-request.yml) with the source of your readings, what BatteryHub shows and whether you can test. For example, “The vendor app shows 72% left and 60% right. BatteryHub only shows the left earbud.” If there is no reading, describe what you tried. If HID details are missing, give the device type and explain why.
5. If asked, compare two levels or check what changes when you plug in the charger. Test any proposed profile locally and reply in the issue with your results. Keep raw captures, full logs, serial numbers, addresses and keys private.

**How do I test a proposed profile?**

1. Choose **Request device support → Try a proposed profile**. Use JSON provided by the maintainer on your issue. A standard filename fills in the issue number. If pasting JSON, enter the issue number or URL and select **Validate and import**. If this entry is missing, use **Custom devices → Import profile** and report your findings manually.
2. Connect only the target device. Check the model, VID/PID and profile fingerprint. Choose **Read once**. Vendor queries need separate review and approval. Importing alone sends no commands.
3. Enter the simultaneous reference reading, such as `72%`, `3/4` or `Low`. Check charging and other flags separately. Select **Matches** or **Does not match**. Change one level or charging state and test again, up to 32 rounds. Enter a reference for each part. Preserve bars, labels, sleep and offline states. Choose Matches only after checking each part. Failed reads can also be reported.
4. Expand **Test report** and review the records. Select **Copy and open issue**, paste the report into the original thread and submit it yourself. Your reference text is included. Omit personal information and mention any reconnect problems.
5. Copy before closing. Trials are temporary. Skip saving if you are only testing. To use the profile early, choose **Save only**, then test and enable it in **Custom devices**. Even a paused personal profile reserves the device. Once a published rule covers the same receiver and hardware revision, use **Copy profile** to back it up and remove that personal profile to switch to the official rule.

### How can AI capture device reports?

In **Custom devices**, select your unrecognized receiver, choose **Auto-detect**, then **Built-in AI** or **My AI client**. Sampling returns only candidate fields by default. If the level or charging state remains unclear, you can grant access to selected reports.

1. Open **Full reports → Select reports**. Pick 1–8 reports from one vendor HID interface. Check the recipient and select **Allow for this task**.
2. Enter an observation such as “Mouse=68% charge=0” in **State label (optional)**. Choose **Capture reports**, then **View captures**. Plug the charger in yourself, check that the same receiver is still in use and label another capture.
3. AI can request several Input or Feature snapshots, compare changes, build a profile and replay the data. If only the vendor app shows a level, you can separately allow traffic observation. Review and approve a test before BatteryHub sends a fixed query. Monitoring requires separate confirmation.

**What if my device only shows bars or states?** Check the device or its app. Capture `Pad=2/4 charge=0`, plug it in and capture `Pad=2/4 charge=1`, then wait for a change and capture `Pad=3/4 charge=1`. Keep the same names and units. Open **Compare reports** to review candidates. For low and normal indications use `level=low` and `level=normal`. A voltage such as `V=3810mV` needs calibration before you can estimate a percentage.

**Who receives the reports?** Only your selected recipient. Built-in AI sends reports to your configured provider. An external client may forward them. Ordinary keyboard and pointer input and reports mixed with those inputs are excluded. Vendor data can still contain device identifiers.

A task lasts up to 30 minutes. BatteryHub keeps up to 24 sets of full reports in memory only. Choose **Revoke access** to stop future sharing. Granting or revoking access changes the task code. Copy a new prompt for your external client. Revocation cannot recall data already sent.

### Try setup without a receiver

To pick your own parts, open **Custom devices → Build your own**, or choose **Build your own** under **Try sample devices**. **Device type** defaults to **Other**. You can also choose Mouse, Keyboard, Headset, Controller, Microphone, Speaker or Phone.

Select **Add battery** or enter a name to add a custom part. A profile can contain **one to eight parts**. Give each part a unique name. You can remove parts or change their order.

- **One keyboard** — Choose **Keyboard** and keep just one battery.
- **Keyboard and mouse** — Choose **Other** and add two parts named “Keyboard” and “Mouse”. For a real device, check that the receiver reports both levels on the same interface.
- **Four microphones** — Only **Microphone** shows the **Microphone count** control. Set it to 4 to see TX1 through TX4.
- **Charging case only** — Only **Headset** shows the **Left**, **Right** and **Case** buttons. Select just **Case**. You can add or remove each earbud independently.

### Check the results against known readings

**Try sample devices** includes two sets of fixed reports for checking how the readings change across scenarios.

- **Earbuds and case** — In “Right charging”, the left earbud reads 84%, the right 38% and the case 71%. The sample tray level shows the lowest reading, 38%.
- **Dual microphones** — In “TX1 only”, the first microphone reads 96% and TX2 is offline. Compare “TX2 at 0%” with “All offline” to see how an empty battery differs from a disconnected one. BatteryHub uses a built-in driver for the actual LARK A2.

**Simulated setup passed** means BatteryHub saved and reloaded the profile in memory, tested the readings and verified that monitoring could be enabled. Samples stay out of live monitoring.

### Use the parts with your own device

In **Advanced**, select your receiver and choose **Build your own**. Choose the device type and add batteries or custom parts. You can also select **Edit this template** in a sample. Enter the battery offset, range and status flags for each part from its protocol. Even if you put the keyboard before the mouse in the list, their offsets must match the receiver’s report.

Select **Save and test** and verify each live reading before enabling monitoring. Check the online flag for a disconnected part so its last reading cannot affect the minimum.

### What if levels and states arrive separately?

Combine 1–8 reports from one USB HID interface. For example, the first report may contain keyboard and mouse levels while the second holds connection and charging flags. Ask AI to draft a profile from the protocol, then import and check it. The main report has `report: 0` and the first additional one has `report: 1`. Count offsets from byte 0 of each report.

For offline testing, supply complete data from a single poll, main report first, then additional reports in order. Missing or mismatched replies invalidate the whole poll. Never fill a gap with an older state.

### What if the receiver needs a query first?

Some receivers return a level only after a fixed command. If you have the protocol, ask AI to verify it and prepare a profile with `query`. If only the vendor app shows a level, try observing a possible request.

**Do I need a driver?** Ordinary battery reads and **Capture reports** work without extra drivers. Only vendor traffic observation requires USBPcap. Installing this third-party kernel driver requires administrator privileges and may require a restart. AI cannot install the driver, and installation grants no capture access.

1. Before starting a task, select **USBPcap** at the top of **Custom devices** to check driver status without choosing a device. During a task, revoke any existing grant and open **Full reports → Select reports** under **Built-in AI** or **My AI client**. If the driver is missing, select **Install USBPcap**. The bundled installer starts only after you confirm again. You may cancel at the prompt.
2. BatteryHub requests administrator rights at launch. If USBPcap access fails, exit BatteryHub from the tray, reopen it and accept the Windows prompt.
3. Once the driver is available, choose the replies and check **Include vendor traffic**, which is off by default. Verify the recipient and select **Allow for this task**. Copy a new prompt for an external client.
4. Open **Traffic analysis** and select **Start listening**. Keep the receiver connected and open the device page in the vendor app. Capture stops after repeated traffic or 60 seconds. Run it in the background or select **Stop and analyze** to keep the data so far. Use **State label** for independent readings such as A=72% B=35% charging=1. Capture another level and vary one condition at a time. Use 0 and 1 for off and on. At least two distinct readings are required to find offsets. Verify with a third.
5. Expand **Vendor traffic**. Ask AI to compare idle traffic, polling and state changes, replaying only `IN` replies from the same round offline. With traffic access active, each fixed query needs two identical `OUT` commands, each with a matching reply. Observation and replay never resend commands.

For counter queries verify three consecutive exchanges. Only echoed one-byte counters incrementing by one are supported, optionally with Sum8, negative sum or XOR8. Review the changing offsets in the approval window. Cancel if the command purpose is uncertain.

**You and AI share six traffic captures.** Each capture keeps up to 128 matching reports. USBPcap may see other traffic on the same receiver and cannot identify the sending program.

BatteryHub filters events in memory and writes no trace files. Only filtered vendor commands and the replies you selected go to the authorized recipient. They may include device identifiers. Fixed query bytes stay in the profile. Check them before sharing.

**Repetition alone cannot establish safety.** Verify the purpose, model, interface, bytes and interval before selecting **Review and test**. Check again after the level changes and enable periodic monitoring separately once verified. Decline unknown requests and anything that changes settings, pairs, resets or updates firmware.

### What if I only see bars or text?

Select the receiver in **Advanced**, then open **Battery settings** or **Build your own**. Choose a reading type for each part. In the **Controller · Input** sample, `02 88` means **8/15 bars, charging**.

- **Battery bars** uses the raw range from empty to full. **Status codes** maps numbers to labels such as Low and Normal. Unlisted codes give no reading.
- **Estimated percentage** shows a linear estimate marked with `~`. Use it only when you know the range.
- For a separate operating status code, open **Encoding, mask and status flags → Use a shared status byte**. Replace the example codes with your device’s values. Sleeping, unknown and error states suppress the reading.

### Connect your own device

If your device works but the Dashboard shows no battery level, BatteryHub can try reading the receiver’s USB interface.

**Identify the right device.** Connect only one device of that model. If you’re unsure of its name, unplug the receiver, select Rescan, reconnect it and rescan. Look for the item that reappears. Devices already managed by Windows or a built-in driver and those with no suitable interface may be absent from this list. You can run Auto-detect again without deleting a disabled personal rule for the same model.

1. Open Custom devices. Under Choose device, find the device and select Auto-detect next to it.
2. BatteryHub checks the battery level reported by Windows, built-in drivers and the official device library. If an official rule matches, monitoring starts automatically. Check the Dashboard for the result.
3. A candidate is a number that might represent the battery level. Signal strength and volume can also be percentages. Check the device display or the manufacturer’s app before accepting it.
4. If you’re unsure, choose Built-in AI or My AI client. If the manufacturer’s app shows an exact percentage, you can also use Compare readings to find the battery field locally.
5. Once you have a candidate rule, select Test again. If the reading matches, choose Confirm and monitor. Repeat the test if more than five minutes have passed, the device has reconnected or the rule has changed.

The native driver monitors the LARK A2 PC receiver. Custom device sessions do not preload its protocol.

### How can I give AI the manufacturer’s protocol?

Built-in AI and My AI client share up to 12,000 characters of device notes for this task. Include protocol excerpts and sample replies you have permission to share, labeling the known levels, connection and charging states. Remove serial numbers, personal data, keys and unrelated input first.

Start analysis and Copy prompt both save the notes to the local task. The former sends them to your model provider. The latter lets the external client fetch the notes with `inspect`. Ask AI to review any existing test results first. Full reports require separate permission. Keep them out of shared notes.

### Can I pause while the battery level changes?

Select Pause task. When you reconnect the same device, select Resume. BatteryHub can restore the most recent progress for seven days after you save it. It checks the device when you resume, and you’ll need a fresh test before enabling monitoring. To work on another device, finish or discard the pending task first. Discard task deletes its progress after you confirm. Pausing does not save full reports.

### What if I already have a profile?

Select Import profile and choose a file or paste a trusted profile for the same model and version. Profiles use `JSON` text and have a 65,536-byte limit. Check the device model, choose Save and test or Read once, then select Enable monitoring if the result is correct. Avoid profiles for other models that just look similar.

Use Advanced to review or edit existing rules. Under My rules, select Copy profile to share a rule. Check any custom name for personal details before sharing. See the [custom device guide](custom-devices.en.md) for field descriptions.

## Compare readings

For devices reporting a percentage directly, open the local comparison below the AI options. A single reading can narrow down fields but cannot reveal a query. Compare again after the level changes. BatteryHub tests a unique match. If direct sampling is unavailable, select an AI and authorize vendor traffic. Start listening before connecting in the vendor app. Check the latest capture counts separately from the totals.

A **reference level** is the current percentage you can independently verify in the manufacturer’s app or on the device. BatteryHub reads data from the device at the same time and looks for a field that changes along with that percentage. If the device shows only bars or text, choose the matching reading type in Advanced. Do not convert it to a percentage.

### Choose which parts to compare

1. In **Compare readings**, add only parts whose percentages you can check independently. If the manufacturer’s app shows separate percentages for your keyboard and mouse, add those two names. The next comparison keeps readings for parts with matching names. Collect new readings for parts you add or rename.
2. Select a part, enter its current percentage from the manufacturer’s app and choose Compare once. Repeat when the level changes. Each part needs at least two different readings of its own. A mouse reading cannot count toward the keyboard.
3. BatteryHub tests the parts together once each one matches a distinct, unambiguous field on the same interface. Check every reading before you confirm. If the keyboard and mouse always show the same level, try using one alone for a while so their readings differ.

### Read the manufacturer’s window

Window comparison works only in single-battery mode. Enter readings manually when you select a named part, even if you select only one. If **Compare with window** stays disabled after switching back to a single battery, enter the current percentage and select **Compare once**. A successful match clears the earlier part references and makes window comparison available.

1. For a single battery, leave the parts list empty. If you have already selected parts, choose **Switch to single battery**. Open the device details in the manufacturer’s app. Make sure the window shows one clearly labeled percentage, such as “Battery level 73%”.
2. In BatteryHub, choose Compare readings and select Compare with window. **Switch to the manufacturer’s window within five seconds** and keep it in front until the countdown ends.
3. Once BatteryHub has selected the window, you can use other apps. Leave that window open on the battery page without minimizing it. BatteryHub checks about every 60 seconds and compares again when it sees a different nonzero percentage.
4. Use the device normally and wait for its battery level to change. When only one matching field remains, BatteryHub attempts a test reading. Check the result before enabling monitoring.

BatteryHub uses Windows accessibility features to check visible static text in the selected window locally. It may stop if the window has multiple battery levels, displays the battery as an image, closes or becomes hidden. Select Stop comparison to switch to manual entry.

### Enter a reference level yourself

1. Under Compare readings, expand the option for reading the level on a phone or device screen. If that option is missing, stop the window comparison first.
2. If the manufacturer’s app currently shows 73%, enter `73` and choose Compare once. Use a whole number from 1 to 100 without the percent sign.
3. If the app later shows 69%, enter `69` and choose Compare once again. Any change is useful as long as each number is the actual reading at that moment.
4. Two different readings can still match several fields. Wait for another change and compare again, or pause the task and return later.

Each comparison reads the device at that moment. Entering two different numbers in quick succession cannot simulate a change. Use your own readings in place of the examples.

## Built-in AI

Built-in AI can use local tools to examine candidates for this device, check a documented protocol, submit a proposed rule and try a reading. Only you can approve monitoring.

### Connect your model provider

1. Go to Settings → AI service. Select the API format specified by your provider and a model with tool support. For DeepSeek and compatible endpoints, choose OpenAI Chat Completions.
2. Check the base URL. OpenAI Responses uses `https://api.openai.com/v1`, Anthropic Messages uses `https://api.anthropic.com/v1` and Gemini generateContent uses the default address in Settings. For DeepSeek, use `https://api.deepseek.com`.
3. Enter the model ID in Model name and the provider’s access key in API key. Windows encrypts the saved key for your user account. Enter the key again if you change the address.
4. Select Test connection. If it succeeds, select Save. The test sends a short request without device details. Saving alone does not connect to the service.
5. Return to device detection, choose Built-in AI and select Start analysis. Check any test reading in BatteryHub. If the model needs more evidence, provide real readings or the manufacturer’s protocol details.

**Costs and privacy.** Your provider may charge for both testing and analysis. Analysis sends the selected device name, interface descriptions, candidate readings, relevant tool results and your notes to the provider. Use a trusted service and keep passwords and keys out of notes. Stop analysis prevents follow-up requests. You may still be charged for requests already sent.

Each analysis allows up to six model requests and ten local tool calls. See the [built-in AI setup guide](ai.en.md) for detailed limits, troubleshooting and local model options.

## My AI client

If you already have a desktop AI client that can run local tools, you can skip built-in AI setup. An ordinary browser chat cannot directly operate BatteryHub on your computer.

1. Choose My AI client on the device detection page and leave BatteryHub running.
2. If your client supports MCP, select Copy MCP config and add the service following your client’s instructions. MCP lets an AI client discover and call local tools.
3. Select Copy prompt. The Simplified and Traditional Chinese interfaces copy prompts in their respective languages. All other interface languages use English. Paste the prompt into a trusted client. Even with MCP configured, the prompt identifies this particular device task. Without MCP, a client that can run local commands can follow the prompt to call BatteryHub.
4. Have the client check the protocol evidence and the candidate rule. Review existing results in BatteryHub. If no test has run or the result has expired, approve a test. Verify the result before choosing Confirm and monitor.

The prompt includes a temporary access code. Keep it out of public websites, issue reports and screenshots. Authorization expires 30 minutes after the task was created. Pausing or ending the task also revokes access. After it expires, resume or restart the task in BatteryHub and copy a fresh prompt.

Both AI options can draft queries and replay multiple reports. Profiles with a query require your approval in the desktop app for a live test. BatteryHub tools cannot enable a rule, flash firmware or send arbitrary device commands. Your client may have separate control over your computer. Grant only the permissions needed for this device.

## No battery level in the manufacturer’s app

Check the connection first. The same mouse may provide different information over Bluetooth, its receiver and a charging cable. Some cables only supply power.

- **Bluetooth.** Check the Bluetooth device list in Windows for a percentage, then refresh the Dashboard. Custom USB rules require a readable USB interface.
- **Receiver.** Wake the device and check that the manufacturer’s app matches your model. If the device itself displays an exact percentage, you can use that reading for comparison.
- **Battery bars only.** Keep the original scale. Three bars do not necessarily mean 75%. Avoid estimating a percentage for use as a reference.
- **No independent reading.** Ask the manufacturer whether this model lets a computer read battery data directly over USB and whether it can provide the report format.

### What should I ask the manufacturer?

“Can Windows read the receiver’s battery directly? If it needs a fixed status request, please provide the send type, complete bytes, timeout and minimum interval. For each reply, please include the type, ID, length, prefix, level offsets, ranges, online and charging flags for each part, and an example with known readings.”

A report is a set of data sent from the device to the computer. Reuse a read-only handshake across polls, combine counters and copied parameters, choose queries by reply and join variable fragments. Authentication may require a dedicated driver. If a device never sends battery information, the software has no reading to display.

## Building firmware

**Most users can skip this chapter.** Firmware is software that runs inside your keyboard or receiver. Building creates a file from source code. Flashing writes that file to the hardware. You can install BatteryHub, import rules and use AI without flashing firmware.

### Decide whether to build your own firmware

Proceed only if you can identify the hardware model, board revision, controller and matching source code and know how to restore the original firmware. Devices sold under one name may use different boards. Never flash firmware intended for another model.

### Check the entire path from battery to computer

For a keyboard with a 2.4 GHz receiver, the keyboard must measure the battery level, the wireless protocol must transfer it to the receiver and the receiver must report it to the computer over USB. Changing a keymap alone cannot make a receiver forward battery levels. If the receiver runs closed firmware, try Bluetooth first.

### QMK keyboards

1. Follow the [QMK build guide](https://docs.qmk.fm/newbs_building_firmware) to prepare the environment and identify the keyboard directory and keymap name. Try building an existing configuration first.
2. The command takes the form `qmk compile -kb KEYBOARD -km KEYMAP`. Replace both uppercase placeholders with the actual names. This step only builds the file.
3. Developers can consult the [QMK Raw HID guide](https://docs.qmk.fm/features/rawhid). Enabling Raw HID provides a communication channel. You still need battery sensing hardware, a defined data format in the firmware and support for the computer’s read method.
4. For a custom rule, a receiver can expose a dedicated vendor HID interface that answers read-only Feature or Input queries. Record the report ID, length, battery byte and charging flag. Verify the data at different levels before testing in Advanced. If a fixed query is needed, document request bytes, interval and reply prefix.

### ZMK keyboards

Use the [ZMK battery guide](https://zmk.dev/docs/features/battery) to confirm the board has a battery sensor, then check the [ZMK battery configuration](https://zmk.dev/docs/config/battery) for sensing and Bluetooth reporting. Split keyboards may report only the central half’s level by default. Check which readings the system actually receives before deciding whether to change the firmware.

If you cannot identify the board, lack sensor information or have no recovery plan, stop at research and build checks. Ask the hardware maintainer before proceeding.

## App and device library updates

**App updates** upgrade BatteryHub and its built-in drivers. **Device library updates** add or fix read-only rules for specific models. Neither update flashes device firmware.

1. Open Settings → Updates. Select Check for updates separately under App updates and Device library updates.
2. If you want support for a new device, try updating the library first. When a new version appears, select Download and enable. Once verified, the rules take effect immediately. Refresh the Dashboard without reinstalling BatteryHub.
3. Save your work before selecting Download and install. The “Download installers automatically” option prepares the file in advance, and you still confirm before installation.

If the check fails, visit [GitHub releases](https://github.com/BigTiger12688/BatteryHub/releases). If verification fails, stop the installation. Learn more about [app and library updates](update.en.md).

## Frequently asked questions

### Why can I use my mouse or keyboard but see no battery level?

Movement and key presses may use a different interface from battery data. Check the selected device, receiver and connection type. If several devices of the same model are detected, unplug the extra receivers temporarily. If an interface is busy, note the current level, close the manufacturer’s app and retry.

### How do Hide, Ignore and Remove differ?

- Hide takes a device off the main list and silences its alerts. You can restore it under Hidden.
- Ignore stops queries for all devices with the same vendor and product IDs. This can affect multiple units of one model. Choose Resume polling in the ignore list in Settings to undo it.
- Remove takes the device off the list and keeps its battery history. A connected device may be discovered again.

### Why does the reading stay the same?

Check the card for a “Last known” value, wake the device and refresh. If a new rule always reports the same number, check the manufacturer’s app again. If the reported battery level follows the volume control, disable the rule and repeat the comparison.

### How do I report a problem?

Include your device brand and exact model, connection type, expected and actual readings and steps to reproduce the issue. Remove account details, keys, task codes, serial numbers and private paths from screenshots and diagnostic reports before [opening an issue](https://github.com/BigTiger12688/BatteryHub/issues).

[More frequently asked questions](faq.en.md)
