# BatteryHub FAQ

<p align="center"><a href="faq.md">简体中文</a> · <strong>English</strong> · <a href="faq.zh-TW.md">繁體中文</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/faq.html">🌐 Online docs</a></p>

### Why does the device work but not appear in the list?

Clear the dashboard search and choose All. Check Hidden and the ignored devices under Settings → Device detection. Wake the device and press F5. For a USB receiver, unplug it and reconnect it once. See which entry appears in Custom devices. A device that reports only input events may provide no battery interface.

### Why can I see a battery level over Bluetooth but not over 2.4 GHz?

The two modes can expose different interfaces to Windows. Select the receiver's wireless channel and check the connection shown on the dashboard. If only Bluetooth reports a level, keep using it or investigate the receiver separately. A Bluetooth reading does not tell you how to query a USB receiver.

### Why does one device appear twice?

A saved Bluetooth entry may remain when you switch to a receiver. Disable one connection and refresh to see which card stays online. Use aliases such as “Bluetooth” and “Receiver”, or hide the unused card. Confirm the device identity before removing an offline entry.

### Why does my keyboard show a previous reading while I am typing?

A receiver can confirm that a keyboard is online before it returns the battery level. Connected with a timestamp means the last reading is being shown while a new one is pending. Press F5 and check the timestamp. If the keyboard repeatedly shows Asleep, note the keyboard, connection, receiver model and times before and after refresh.

### What do Asleep, Offline and Waiting mean?

Asleep means no active reading is available, sometimes because the peripheral is sleeping or missed a query. Offline means no active connection was detected. Waiting means the device was detected but a fresh level has not arrived. Wake it and check the new percentage before deciding whether to charge.

### Is 0% different from no reading?

A reported zero is shown as 0%. Missing data is shown as a state or a previous reading. A slash in the tray battery means no current level is available. Manual comparison accepts 1 through 100 to avoid matching common zero padding in reports.

### Why does the level jump from 100% to 80%?

Some devices report only steps or update at fixed thresholds. Check whether the manufacturer's app shows the same jumps. Shorter polling may show the next change sooner but cannot add precision to the report.

### Why does my LARK A2 show the level of just one microphone?

Check TX1 and TX2 in device details. The summary uses the only online transmitter or the lower of two online levels. An offline transmitter does not count as 0%. Check power and pairing on the other mic. The supported USB receiver is 3547:0411. Camera model 3547:0412 uses a different protocol.

### Why is there no charging indicator when the cable is connected?

Charge state and battery percentage are separate fields. Some devices report only the level. Others switch to wired mode when plugged in. Check the connection and the device's own indicator. Enable charge detection in a custom rule only when the flag is documented or verified.

### How do I know which device the tray icon represents?

Hover over the battery and find the lowest current percentage among online devices. Sleeping, offline, hidden and cached-only entries do not count. Select the device to see its details. Hiding percentages in the pop-up does not change the calculation.

### Why does the list stay closed when the tray menu closes?

The list stays hidden while the menu is open so it cannot cover Settings or Exit. If the pointer is still on the icon after closing the menu, move it away and back. Pin the list if you want it to stay visible.

### Where is the tray icon and why is there no hover list?

Expand hidden icons next to the Windows clock. Open Settings → General and enable Show on hover. If the list is pinned elsewhere, unpin it. Close any other running copies of BatteryHub and try again.

### Why did I miss a low-battery notification?

Confirm that the level is current. Check notifications in Settings → Low battery alert, then look for a muted device or custom thresholds in its details. Check Windows notifications and Do not disturb. The same level is not repeated on every poll. If several thresholds are crossed, the most urgent one takes priority.

### How should I choose the three warning levels?

Start with 20%, 10% and 5%. For a headset that drains quickly, try 30%, 15% and 8% just on that device. Values must decrease from top to bottom and stay between 1% and 100%. Select a level to see its icon and message. Use the monitor button to try a desktop card.

### Can I use the app when the device library has zero rules?

Yes. Windows battery data, built-in drivers and personal rules still work. The count covers supplementary rules only. If the dashboard already shows a valid level, you can skip importing a rule and using AI.

### Can I add a custom device without knowing how to capture USB traffic?

Setting up a custom device can be complex and requires capturing data exchanged with the device. We recommend starting with AI assistance.

In Custom devices, select your receiver and choose Auto-detect. BatteryHub will try to read reports from the device. If the battery field is still unclear, choose Built-in AI or My AI client to help identify it. Verify the test reading against the actual battery level before enabling monitoring.

### Can AI capture reports? Will it record keystrokes?

Yes, AI can capture selected vendor Input or Feature reports. Choose an assistant under **Auto-detect**, open **Full reports → Select reports**, check the recipient and reports, then choose **Allow for this task**. Default sampling returns candidate fields only. Ordinary keystrokes, pointer input and mixed input reports are excluded. Vendor reports may still contain device identifiers.

Built-in AI sends reports to your configured provider. An external client may forward them. Access applies to one recipient per grant. BatteryHub holds up to 24 sets in memory for a task lasting at most 30 minutes. Copy a fresh prompt for an external client after granting or revoking access.

### Why does every capture show the same level?

Repeated reads can only reflect the current state. Label a capture “Unplugged”, connect the charger yourself, check that the same receiver is still reporting, then take another capture labeled “Charging”. Wait for an actual level change to isolate the battery field.

### The vendor app shows a level but my captures are empty. Which button should I use?

**Capture reports** reads a snapshot. If the receiver needs a command first, open **Full reports → Select reports**, check **Include vendor traffic** and grant access. Open the vendor app, label the idle state and select **Capture vendor traffic** without refreshing. Repeat once. Then capture twice more, refreshing the level in the vendor app once within five seconds of starting each capture. Compare the results under **Vendor traffic**. You and AI share six captures, so leave some for verification.

### Why is Include vendor traffic missing?

This option is off by default and requires USBPcap. Ordinary reads and **Capture reports** need no extra driver or administrator privileges. Stop any comparison with the vendor app window and revoke any earlier grant. Under **Built-in AI** or **My AI client**, open **Full reports → Select reports**. Bluetooth-only devices, audio streams and ambiguous vendor HID interfaces are ineligible.

### Can AI install USBPcap? How do I install it myself?

No. Select **USBPcap** at the top of **Custom devices** to check driver status before choosing a device. During a task, open **Full reports → Select reports**. **Install USBPcap** appears only if the driver is missing. Select it and confirm again to start the bundled installer. If the driver is installed but inactive, follow the restart instructions. There is no need to reinstall it.

USBPcap is a third-party kernel driver. Installation requires administrator rights and may require a restart. The USBPcap project does not list Windows 11 as supported. You do not need Wireshark.

The installation prompt grants rights only to the installer. To observe vendor traffic, BatteryHub itself must run as administrator. If USBPcap access fails, right-click the tray icon and choose **Exit BatteryHub**. Right-click BatteryHub.exe or its shortcut and choose **Run as administrator**. Ordinary monitoring needs no administrator rights.

### Can AI see traffic from my other USB devices?

No. USBPcap may see other traffic on the same receiver and cannot identify the sending process. BatteryHub filters events in memory, discards unrelated data and writes no trace files. Only vendor commands on the selected interface and the replies you chose go to the authorized recipient. They may include device identifiers.

### Why is the traffic log empty, or why can’t AI propose a query yet?

Check the receiver used by the vendor app, the selected reports and the timing of the refresh. The app may use cached data or an unsupported transport. Observation covers eligible HID interrupt transfers and `GET_REPORT` or `SET_REPORT` on the chosen receiver. If USBPcap access fails, check that the driver is active and BatteryHub is running as administrator.

While observation is authorized, each new query needs two identical requests, each followed by a matching reply. If there are only replies, the command changes each time or the purpose is unclear, ask the vendor for the protocol. Never guess or try unknown commands.

### Why is my receiver missing from automatic detection?

Check for ignored models and active personal rules. A disabled rule for the same model does not block Auto-detect. Keep it if you want. Reconnect the receiver and rescan. The receiver needs an eligible vendor USB HID interface. Bluetooth-only devices and ordinary key input interfaces are ineligible.

### Which receiver should I choose if the names match?

Leave the intended receiver connected, unplug other identical receivers and rescan. Compare the two hexadecimal IDs. If duplicate interfaces remain, stop adding the rule. Avoid guessing between candidates. Recheck the readings after reconnecting the second device.

### Why can comparison fail even though the vendor app shows a percentage?

Open the battery page for one device. Start comparison, switch to that window within five seconds and keep it visible. Multiple percentages, images or unlabeled numbers may not be readable. Use the manual reference option to enter the current whole-number percentage.

### Can I enter 99% when the device is still at 100%?

Use only the level shown at the moment of sampling. Compare once at 100%, pause and resume when the device actually changes. If several fields still match both readings, wait for another real change.

### Can the reference come from a phone app or a device screen?

Yes, if it is the exact percentage for the same device and battery at the same time. Check the phone is connected to the right peripheral. Comparison cannot work if that connection disconnects the receiver. For earbuds, distinguish the left, right and case batteries.

### Why is confirmation required after a successful test?

A successful test only proves that the rule returned a valid number. Compare it with the real level and, ideally, retest after the battery changes. Test again if five minutes have passed, the device was unplugged or the candidate or interface changed.

### How do I move a rule to another computer?

In Custom devices, copy the configuration from your personal rules. Save it as UTF-8 text. On the other PC, choose Import, paste the text or select the file, check the model and interface, then save, test and enable. Keep credentials and temporary task prompts private.

### Why is my imported configuration rejected?

Paste a single JSON rule. Remove explanations and code fences from chat responses. Use straight double quotes and stay within 65,536 bytes. Check device IDs, report length and battery offset. The simulated samples’ IDs are fictional and cannot be used unchanged on real hardware.

### Can I combine battery and charging fields from different reports?

Yes. One profile can use 1–8 reports on the same interface. Use `report` 0 for the main report and 1 for the first additional report. When the main report holds the level and the second holds the charging bit, set `charge.report` to 1. If a poll fails, check every ID, length and prefix, and the replay order.

### Why approve a query after a successful AI simulation?

Offline replay only checks how device replies decode. Even two matching request and reply pairs cannot establish the command’s purpose by timing alone. Verify the model, firmware, request bytes and purpose before approving a one-time test. Check the actual level and state before separately enabling monitoring. AI cannot approve either step for you. BatteryHub holds traffic in task memory. Fixed query bytes are saved with your profile, so check them before sharing.

### Should I import a profile if my LARK A2 already works?

No. The built-in driver supports `3547:0411`. To customize the fields, use Auto-detect. A matching HID descriptor provides a `HEART_GET` candidate without sending an extra query. Approve a single test, verify the result and authorize monitoring separately. The enabled rule shares the built-in three-second poll. The `0412` camera receiver is incompatible.

### Why is a personal rule still active after a library update?

Personal rules take priority. Pausing one allows Auto-detect to run again but still reserves the model against library use. Copy it for backup and check that the library has an exact model and version match. To switch, remove that personal rule in advanced management, refresh and verify the reading.

### Can I add a device without an API key?

Yes. Detection, comparison, import and testing work locally. If you already have an AI client with local command access, use the external client option. The client may have its own account, billing and network requirements.

### How can I give both AI assistants the same protocol details?

Paste redacted protocol excerpts, sample replies and corresponding readings into the current task’s device notes. Share only material you have permission to provide, up to 12,000 characters. BatteryHub saves the notes to the local task when you start analysis or copy the prompt. Built-in AI sends them to your provider. An external client can retrieve them with `inspect`. If a test has already run, review its results before repeating a query.

### Why does the AI connection test pass but analysis fail?

The test sends a short message. Analysis also requires a tool-capable model and a service that accepts tool schemas. Check the selected API format, tool support, quota and rate limits. Shorten long notes. Never put an API key in the notes.

### What should I do about AI errors 401, 403 or 429?

For 401, check the API address and key. Remove extra spaces or a Bearer prefix. For 403, check whether your account can use the selected model. For 429, check the provider's rate limits and quota. Wait before retrying. Repeated tests may incur charges.

### Why do I need to enter the key again after changing the API address?

Saved credentials are bound to the service address to avoid sending them elsewhere. Verify the domain, port and path before entering a key for that service. Configure credentials again after changing PCs or Windows accounts.

### Why does the Japanese interface copy an English prompt?

Simplified and Traditional Chinese each copy a Chinese prompt. All other interface languages copy English. The choice follows the current BatteryHub display language. Copy the prompt again after a language change. MCP configuration is JSON. Its commands and argument names remain unchanged.

### How can I restore a task that my AI client cannot find?

Keep BatteryHub running and confirm that your client can run commands on this Windows PC. Tasks expire after 30 minutes. Pausing invalidates the old authorization. Reconnect the same device, resume and copy a new prompt. If you moved the portable app, check the executable path in your MCP configuration.

### Can I post the task prompt on GitHub for support?

Keep the prompt private. It contains a local path and a temporary authorization code. If shared accidentally, pause or discard the task immediately and remove the public copy. Share only the device model, connection, app version and a redacted error message.

### Can AI calculate an exact percentage from usage time alone?

Usage time alone cannot establish the actual charge. Backlighting, volume, signal strength and battery age all affect consumption. Check for a sensor and a readable reporting path. If no path exists, see the firmware chapter to assess whether a firmware change is feasible.

### Why can’t I use one firmware image for every keyboard?

Even related keyboards may use different controllers, pin assignments and radios. Verify the board revision, source branch and factory recovery method. The receiver also needs to forward the reading to Windows. Stop before flashing if you cannot verify these details.

### Why are there gaps in history and no runtime estimate?

Check history recording under Settings → Monitoring and alerts. Gaps can occur when a device disconnects, the computer sleeps or the app exits. Let the device discharge normally for a while. A freshly charged battery or a short or flat series of readings may not yield an estimate.

### Does monitoring continue after I close the window?

Closing the main window leaves BatteryHub running in the tray. To stop monitoring, right-click the tray icon and choose Exit BatteryHub. To prevent it starting at the next sign-in, disable Start with Windows in Settings → General.

### What works offline and what needs a network connection?

Monitoring, history, installed rules, window comparison and Help work offline. Automatic checks contact GitHub. Disable app and library checks separately under Settings → Updates. External links and remote models need a network. External AI clients use their own settings.

### Why are there GitHub build files but no available release?

The updater checks GitHub Releases for the selected channel. Drafts and build artifacts are excluded. The device library has its own version and signature.

### What if an update reports a network or verification error?

Check access to GitHub, the Windows clock and proxy settings. Retry when the connection is stable. If a signature or file check fails, keep the installed version and report the error and version. Do not run a file that failed verification.

### Why does the old version still open after an upgrade?

Exit the running copy from the tray, then open the newly downloaded version. Extract the entire portable archive first. Check that shortcuts point to the new folder. Installed and portable builds share local settings and history, so existing preferences normally remain.

### How long before Bluetooth devices disconnect?

In Settings → Monitoring and alerts, choose Never (the default), 10, 15, 30 or 60 minutes. Open an individual device and select Keep connected when idle to exclude it. Only connected devices with a verified identity are eligible. Pairing is preserved. Wake the device or reconnect in Windows Bluetooth settings.

### What if I am typing, watching video or on a call?

Keyboards and mice share the current Windows session’s last input time. Any input restarts both timers. BatteryHub never reads the keys you type. Gamepads use button and stick activity. Headphones, speakers and microphones check playback and recording sessions, including muted active streams. Listening to music alone does not keep the keyboard awake. Missing battery reports never start a disconnect.

### Can I disconnect a 2.4 GHz receiver automatically?

The app has no verified command to disconnect one device on these receivers. Disabling a shared receiver could interrupt other devices. Look for automatic sleep or power saving in the vendor app. The Bluetooth setting leaves USB receivers alone.

### Why is the startup switch missing after I disabled startup in Windows?

Return to BatteryHub and open Settings → General. Select Startup apps to change the Windows setting. If another entry already starts this copy, BatteryHub avoids adding a duplicate. If you moved a portable copy and the old path is missing, switch startup on to repair it. Check indirect launches such as scripts and scheduled tasks in their respective tools.

### Which API format should I choose?

Check the endpoint in the provider’s documentation. Choose OpenAI Chat Completions for /chat/completions, OpenAI Responses for /responses, Anthropic Messages for /messages and Gemini for :generateContent. Verify the URL and model after switching, enter the matching key, test the connection and save.
