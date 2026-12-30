# BatteryHub FAQ

<p align="center"><a href="faq.md">简体中文</a> · <strong>English</strong> · <a href="faq.zh-TW.md">繁體中文</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/faq.html">🌐 Online docs</a></p>

### Why does the battery level differ from the manufacturer’s app?

**The manufacturer’s app may also adjust the reported level.** We once saw three readings at the same time for one Dragonfly F2 Master+ mouse. VGN HUB showed 73% on the web and 74% on the desktop, while BatteryHub showed 75%. Those numbers alone can’t tell us which was closest to the actual remaining charge.

Some devices report a percentage. Others provide only a few bars or a voltage reading. Manufacturers can apply their own calibration curves and spread a change over several screen updates. Rounding and refresh times can also affect what you see.

**Consider a separate charging replay.** The device reports 95% and “charging” every five seconds, with no voltage data. In the late charging stage of the VGN HUB web code we checked, a timer can advance the display from 95% to 99% by one percentage point per minute. The timer supplies the 96%, 97%, 98% and 99% steps.

**With the same input, BatteryHub still showed 95% after four minutes, matching the device.** BatteryHub learns how often each battery reports and how quickly it charges and drains. It uses those patterns to decide when to double-check a sudden change. Elapsed charging time alone never adds percentage points.

To check your own device, right-click its card and open **Battery analysis → Sample log**. Compare **Raw level**, **Voltage calibration** and **Displayed**. BatteryHub uses a voltage estimate only when it has a matching curve and a valid reading. When comparing apps, check the sample times and connection types too.

**Which value should I trust?** A reported 65% and an estimated 91% differ by 26 percentage points. Repetition establishes a difference. Even a matching vendor app may use the same curve. Battery analysis keeps both readings and shows the median offset. ×6 means six distinct levels. Automatic selection changes only when independent full signals and known low triggers repeatedly favor the same input at both ends. Otherwise the configured preference stays in place. Mean absolute error in percentage points (pp) covers just these events. Leave the hardware trigger blank when unknown. Your notification preference is unrelated.

**Can it learn if I recharge at 30%?** Yes. Open Battery analysis → Range learning to see discharge times and later prediction errors for the ranges you use. A percentage alone can teach timing. With voltage and a separate gauge, automatic mode compares passages where both inputs agree near the edges. After at least three passages through the same range, at least three later tests must support a small local correction, capped at two percentage points by default. Large disagreements retain the existing source. Plateaus and possible discharge tails do not confirm full or empty. There is no need to drain the battery.

### Why does the battery level go up when I’m not charging?

**The estimate can rise without the battery gaining charge.** A mouse may draw more power while you move it, lowering its voltage slightly. When it sits idle, the load drops and the voltage can recover. A device or app that estimates charge from voltage may then revise its reading upward.

In one replay, the device reported 65% and no charging three times. Voltage rose from 3.960 V to 3.980 V and then returned to 3.960 V. The calibration curve for that device gave **65% → 70% → 65%**. The raw level stayed the same and the voltage rose only briefly, so BatteryHub displayed **65%** throughout.

BatteryHub waits for fresh readings to confirm a rebound like this. If higher readings persist, it can revise the estimate upward so one low reading doesn’t keep the display too low. A rise alone never changes the status to “Charging.”

**What if the battery really is low?** A direct low reading takes priority. Even if an earlier voltage estimate was higher, BatteryHub won’t delay a low reading to smooth the graph. [See the replay tests for both examples](https://github.com/BigTiger12688/BatteryHub/blob/main/src/battery/smoothing_tests.rs)

**When should I report a problem?** If the same battery repeatedly makes large jumps during normal use, or reads high when nearly empty, please include the model, connection type, sample log around the change and manufacturer’s readings from the same time. These help us check the raw data, calibration curve and display logic.

### How can I keep battery levels on a second display during a game?

Assign a hold shortcut under **Settings → Shortcuts**, then choose the secondary display and position. Holding the keys shows existing readings without polling again. Release to hide. For a persistent view use the game overlay. Quick view falls back to the primary display if the second display disconnects.

### Why did Dynamic Island disappear in full screen, and where is the game overlay?

Dynamic Island steps aside when a fullscreen app overlaps it. An exclusive fullscreen game can cover the desktop overlay. **BatteryHub Game Bar Widget supports exclusive fullscreen games.** In Game mode, choose Xbox Game Bar for the output you need. Press Win + G to pin it. Game Bar controls placement. If the game or Windows blocks Game Bar overlays, try borderless mode or a second display.

Installer, portable and Store users can install, update or remove BatteryHub Game Bar Widget separately in Game mode. Enable the battery overlay, select Xbox Game Bar, then open the widget. Press Win + G, drag the widget to your screen and pin it. In Always mode the pinned widget keeps showing available live readings on the desktop and in games after you dismiss Game Bar. Enable click-through on the Game Bar toolbar to pass clicks to the game. This affects all pinned widgets. The desktop overlay keeps its own position.

### Why does a saved shortcut stop working during a game?

Check **Disable all shortcuts** and **Keep only the game overlay shortcut in game mode** in Settings → Shortcuts. The latter pauses quick view during play. The overlay shortcut requires both Game mode and the overlay to be active. If another app uses the same keys, choose a different combination.

### Can I limit the edge warning to a mouse and controller?

Select just those devices in the edge warning settings under Game mode. Its device list is independent of the overlay list. The bar shows the most urgent eligible warning and excludes muted devices. Choose the edge, position and color separately. Desktop mode supports multiple displays. In Xbox Game Bar, move and pin BatteryHub Strip independently.

### Why is my PC plugged in but not charging?

Windows reports external power and active charging separately. Battery protection, a charge limit or temperature management can pause charging. Check Windows and the manufacturer’s limits. BatteryHub charge targets only trigger reminders.

### Why won’t a device profile import my card design?

Device profiles describe how to read data. Cards, tray icons and taskbar designs control appearance. Export from the design page, then import on the matching page. Review images, text and icons for personal information before sharing.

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

A reported zero is shown as 0%. Missing data is shown as a state or a previous reading. A slash in the tray battery means no current level is available.

### Why does the level jump from 100% to 80%?

Some devices report only steps or update at fixed thresholds. Check whether the manufacturer's app shows the same jumps. Shorter polling may show the next change sooner but cannot add precision to the report.

### Why does my LARK A2 show the level of just one microphone?

Check TX1 and TX2 in device details. The summary uses the only online transmitter or the lower of two online levels. An offline transmitter does not count as 0%. Check power and pairing on the other mic. The supported USB receiver is 3547:0411. Camera model 3547:0412 uses a different protocol.

### Why is there no charging indicator when the cable is connected?

Charge state and battery percentage are separate fields. Some devices report only the level. Others switch to wired mode when plugged in. Check the connection and the device's own indicator. Enable charge detection in a custom rule only when the flag is documented or verified.

### How do I know which device the tray icon represents?

An individual icon belongs to one device. The combined icon defaults to the lowest current charge among devices in the tray. Choose a preferred device under **Settings → Tray → Tray icons → Battery source**. If its reading is unavailable, the lowest valid reading takes over. Sleeping, offline, hidden and cached-only entries are excluded from the minimum.

### Why does the list stay closed when the tray menu closes?

The list stays hidden while the menu is open so it cannot cover Settings or Exit. If the pointer is still on the icon after closing the menu, move it away and back. Pin the list if you want it to stay visible.

### Where is the tray icon and why is there no hover list?

Check the device’s placement and **Sleep and offline** rules under **Settings → Tray → Device settings**. In **Visibility**, turn on **Show on hover** and turn off **Pin device list**. If Windows puts icons in the overflow menu near the clock, check **Show device icons outside overflow** in **One per device** mode or drag them into the notification area. Game mode can temporarily hide the popup and taskbar icons.

### Why did I miss a low-battery notification?

Confirm the reading is current. Check **Settings → Low battery alert**, the device’s mute state and thresholds, and Windows notifications and Do not disturb. Even an almost-empty battery cannot trigger a pop-up in game mode. Check the low-battery strip or enable game sounds under **Settings → Alert sounds**. On exit, only the most urgent pending alert that still applies is delivered. BatteryHub avoids repeating the same alert on each poll.

### Why can I hear a sound when testing but not when the battery is low?

Listening tests the sound and volume. Check the switch and volume for the current mode, the device’s sound in that column and the low-battery notification switch. Game mode plays only new low-battery alerts. Leaving a game does not replay the sound.

### Can I move the original file after importing a sound?

Yes. During normal use BatteryHub saves a complete copy in its app data folder. Find its location under **Settings → Alert sounds → Sound library**. To repair a damaged copy, import a file with the same contents again. Change every mode or device that uses a sound before removing it from the library.

### How should I choose the three warning levels?

Start with 20%, 10% and 5%. For a headset that drains quickly, try 30%, 15% and 8% just on that device. Values must decrease from top to bottom and stay between 1% and 100%. Select a level to see its icon and message. Use the monitor button to try a desktop card.

### Why do the library and update page show different counts?

Device library lists your rules first, followed by built-in protocols and installed model bindings. Updates counts only the independently updatable portion. One receiver can serve multiple devices, and a model can have several hardware revisions.

### How do I capture traffic for one device?

Connect its USB receiver, open **USB capture** in device details, choose a duration and select **Start capture**. For infrequent reports, select **Refresh devices** during capture. This requires USBPcap and administrator access. Only distinguishable USB HID vendor reports are shown. Results stay local. Check for private data before copying.

### Can I add a custom device without knowing how to capture USB traffic?

Setting up a custom device can be complex and requires capturing data exchanged with the device. We recommend starting with AI assistance.

Select the receiver, choose **Auto-detect → Copy prompt** and give the prompt to a client that can run commands on this PC. Keep BatteryHub running.

### Can AI capture reports? Will it record keystrokes?

Yes. The client can access authorized vendor reports and filtered traffic. Ordinary keyboard, mouse and mixed input reports are excluded. Vendor data may still include device identifiers.

Give the task code only to a trusted client. It can access full vendor reports, traces and notes for this device and may forward them to its model provider. There is no task timer or call quota. Pause, disconnect AI, end the task or exit to invalidate the code. Data already sent cannot be recalled.

### Why does every capture show the same level?

The client can capture and label reports. If asked, change just one condition, such as connecting the charging cable. Keep the receiver connected. Identifying the level field also requires a real change in charge.

### The vendor app shows a level but my captures are empty. Which button should I use?

Select the receiver, choose **Auto-detect → Copy prompt** and give the prompt to a client that can run commands on this PC. Keep BatteryHub running.

Check USBPcap under **My AI client**. Copying the prompt leaves capture idle. The client chooses when to start and stop, read reports, analyze traffic, build a profile and replay it. No manual capture is needed. For an independent check, open the vendor battery page or change one charging state.

### Does copying the prompt start a capture?

No. **Available · Idle** means the tools are ready. The page displays traffic counts when the client calls usbCapture. **Disconnect AI** invalidates the task code and stops capture.

### Can AI install USBPcap? How do I install it myself?

Check USBPcap under **Custom devices** or **My AI client**. If missing, choose **Install USBPcap** and follow the installer. A restart may be needed.

USBPcap is a third-party kernel driver. Installation requires administrator rights and may require a restart.

BatteryHub requests administrator rights at launch. If USBPcap access fails, exit BatteryHub from the tray, reopen it and accept the Windows prompt.

### Can AI see traffic from my other USB devices?

No. USBPcap may see other traffic on the same receiver and cannot identify the sending process. BatteryHub filters events in memory, discards unrelated data and writes no trace files. Only vendor commands on the selected interface and the replies you chose go to the authorized recipient. They may include device identifiers.

### Why is the traffic log empty, or why can’t AI propose a query yet?

Check the receiver used by the vendor app, the selected reports and the polling interval. The app may use cached data or an unsupported transport. Observation covers eligible HID interrupt transfers and `GET_REPORT` or `SET_REPORT` on the chosen receiver. If USBPcap access fails, check that the driver is active and BatteryHub is running as administrator.

While observation is authorized, each new query needs two identical requests, each followed by a matching reply. If there are only replies, the command changes each time or the purpose is unclear, ask the vendor for the protocol. Never guess or try unknown commands.

### Why is my receiver missing from automatic detection?

Check for ignored models and active personal rules. A disabled rule for the same model does not block Auto-detect. Keep it if you want. Reconnect the receiver and rescan. The receiver needs an eligible vendor USB HID interface. Bluetooth-only devices and ordinary key input interfaces are ineligible.

### Which receiver should I choose if the names match?

Leave the intended receiver connected, unplug other identical receivers and rescan. Compare the two hexadecimal IDs. If duplicate interfaces remain, stop adding the rule. Avoid guessing between candidates. Recheck the readings after reconnecting the second device.

### Why is confirmation required after a successful test?

A successful test only proves that the rule returned a valid number. Compare it with the real level and, ideally, retest after the battery changes. Test again if the device was unplugged or the candidate or interface changed.

### How do I move a rule to another computer?

In **Device library → My rules**, select **Export profile** and choose where to save the file. Each JSON file contains one rule. Restore it with **Import profile → Choose file**. Review names and queries before sharing.

### Why is my imported configuration rejected?

Paste a single JSON rule. Remove explanations and code fences from chat responses. Use straight double quotes and stay within 65,536 bytes. Check device IDs, report length and battery offset. The simulated samples’ IDs are fictional and cannot be used unchanged on real hardware.

### Can I combine battery and charging fields from different reports?

Yes. One profile can use 1–8 reports on the same interface. Use `report` 0 for the main report and 1 for the first additional report. When the main report holds the level and the second holds the charging bit, set `charge.report` to 1. If a poll fails, check every ID, length and prefix, and the replay order.

### When can AI test a vendor query?

The client can test queries corroborated by current USB traffic. Even repeated commands can change settings. Verify their purpose and check fresh readings and charging states for each part before enabling monitoring.

### Should I import a profile if my LARK A2 already works?

The bundled profile monitors the LARK A2 PC receiver. Custom device sessions do not preload its protocol.

### Why is a personal rule still active after a library update?

An enabled personal rule takes priority. In **Device library**, check the ID, receiver revision and interface, then make sure the matching official rule is enabled. Open **My rules → Edit → Advanced**, choose **Pause monitoring**, then refresh the dashboard and verify the reading. You can keep the personal rule. If you imported a complete library rule with the same ID, edit that rule, compare the changes and select **Use official rule** to switch back.

### Why does the Japanese interface copy an English prompt?

Simplified and Traditional Chinese each copy a Chinese prompt. All other interface languages copy English. The choice follows the current BatteryHub display language. Copy the prompt again after a language change. MCP configuration is JSON. Its commands and argument names remain unchanged.

### How can I restore a task that my AI client cannot find?

Keep BatteryHub running. After pausing or disconnecting, resume or reopen the task and copy the prompt again. Empty reads do not invalidate the task code.

### Can I post the task prompt on GitHub for support?

Keep the prompt private. It contains a local path and a temporary authorization code. If shared accidentally, pause or discard the task immediately and remove the public copy. Share only the device model, connection, app version and a redacted error message.

### Can AI calculate an exact percentage from usage time alone?

Usage time alone cannot establish the actual charge. Backlighting, volume, signal strength and battery age all affect consumption. Check for a sensor and a readable reporting path. If no path exists, see the firmware chapter to assess whether a firmware change is feasible.

### Why can’t I use one firmware image for every keyboard?

Even related keyboards may use different controllers, pin assignments and radios. Verify the board revision, source branch and factory recovery method. The receiver also needs to forward the reading to Windows. Stop before flashing if you cannot verify these details.

### Why are there gaps in history and no runtime estimate?

Check history recording under Settings → Monitoring and alerts. Gaps can occur when a device disconnects, the computer sleeps or the app exits. Let the device discharge normally for a while. A freshly charged battery or a short or flat series of readings may not yield an estimate.

**Time to next charge** learns when you usually plug in. If you regularly use a device from 80% to 25%, BatteryHub can learn that interval without guessing how long the last 25% lasts. Elapsed time includes observed sleep. Time online measures connectivity only. Long gaps, abrupt jumps and spikes when plugging in cannot establish a trend.

Expand **Battery analysis → Runtime forecast** to see days observed, drops and forecast errors. The chart covers up to 30 days. Local summaries for each battery can span up to 730 days, so a keyboard that lasts months between charges can keep learning across chart windows.

**Expected drain** estimates how much charge you might use over the next few days. BatteryHub makes predictions for 1, 3, 7 and 14 days and the time to the next drop. It checks them against later readings. A range needs at least three independent checks at that horizon and a consistent pace of decline. This can work even before your first recharge. For devices reporting bars, you can see how long a level typically lasts once it has been observed repeatedly.

**Time to next charge** needs actual plug-ins. Normally it takes at least six valid recharges and three independent checks. For slow, fine-grained batteries with a verified recent trend, four recharges may suffice. Two must independently fall within the predicted range with errors of at most 10% each. A change in usage or persistent overestimation or underestimation can suspend the forecast.

**Full-charge runtime** uses observed cycles for each battery. A single 100% reading cannot confirm a full charge. For a device that reports 0%, BatteryHub needs at least two cycles from a confirmed or learned full charge to 0% followed by recharging. You do not need to drain the battery on purpose.

Some devices disconnect while still showing a charge. After three similar disconnects followed by charging, BatteryHub checks the endpoints against the observed gauge step and shows **Full charge to disconnect** with the observed percentage. Manually turning off a device can look the same. This measures the time until disconnection. Sleep followed by more use and early top-ups while still connected do not establish an empty battery.

Each cycle needs at least eight new lows. A longest cycle exceeding 1.25 times the shortest prevents an estimate. **Estimated remaining** also requires a recent discharge trend consistent with those cycles. A few sudden changes cannot establish a multi-day runtime.

### Does monitoring continue after I close the window?

Closing the main window leaves BatteryHub running in the tray. To stop monitoring, right-click the tray icon and choose Exit BatteryHub. To prevent it starting at the next sign-in, disable Start with Windows in Settings → General.

### What works offline and what needs a network connection?

Monitoring, history, installed rules and help work offline. BatteryHub checks for updates through Cloudflare and GitHub on startup. GitHub Pages hosts the online docs. Your AI client follows its own network settings.

### Why are there GitHub build files but no available release?

The updater checks GitHub Releases for the selected channel. Drafts and build artifacts are excluded. The device library has its own version and signature.

### What if an update reports a network or verification error?

Check access to update.tiger007.com or GitHub, the Windows clock and proxy settings. Retry when the connection is stable. If a signature or file check fails, keep the installed version and report the error and version. Do not run a file that failed verification.

### Why does the old version still open after an upgrade?

Exit the running copy from the tray, then open the newly downloaded version. Extract the entire portable archive first. Check that shortcuts point to the new folder. Installed and portable builds share local settings and history, so existing preferences normally remain.

### How long before Bluetooth devices disconnect?

In Settings → Monitoring and alerts, choose Never (the default), 10, 15, 30 or 60 minutes. Open an individual device and select Keep connected when idle to exclude it. Only connected devices with a verified identity are eligible. Pairing is preserved. Wake the device or reconnect in Windows Bluetooth settings.

### What if I am typing, watching video or on a call?

Keyboards and mice share the current Windows session’s last input time. Any input restarts both timers. BatteryHub never reads the keys you type. Gamepads use button and stick activity. Headphones, speakers and microphones check playback and recording sessions, including muted active streams. Listening to music alone does not keep the keyboard awake. Missing battery reports never start a disconnect.

### Can I disconnect a 2.4 GHz receiver automatically?

The app has no verified command to disconnect one device on these receivers. Disabling a shared receiver could interrupt other devices. Look for automatic sleep or power saving in the vendor app. The Bluetooth setting leaves USB receivers alone.

### Do I need to reinstall or set up startup again after updating?

Confirm the update as usual. For an administrator account using the previous default installation folder, setup checks the existing installation and destination before moving the app to Program Files. If startup was on, setup replaces the old entry with a sign-in task for your account. If it was off, it stays off. Your desktop and Start menu shortcut choices carry over. Windows may ask for administrator approval during the update.

If you disabled startup in Windows, use a standard account or chose a custom installation folder, setup keeps the existing startup method. Portable copies do not automatically register a task. Settings, history, personal rules and learning data stay in your user profile.

### Why is the startup switch missing after I disabled startup in Windows?

Check Settings → General in BatteryHub. If you disabled startup in Windows, the place to restore it depends on how you installed the app.

- After installation or migration to the default Program Files folder under an administrator account, open Task Scheduler Library and look for the `BatteryHub Login` task for your account. Upgrades preserve a disabled task.
- For a portable copy, a regular custom folder or a standard account, check Windows Settings → Apps → Startup. If you moved a portable copy and the old path is missing, turn startup on again to repair it. Manage third-party startup entries in the tool that created them.

### Will I see a permission prompt every time I sign in?

With startup enabled in the protected installation above, Windows starts BatteryHub in the tray at sign-in. The desktop shortcut can use the same approved task. Switching startup off inside BatteryHub removes the task. A later manual launch may ask for permission again.

Portable copies and installations in regular folders start at sign-in with normal user rights. Features such as USB capture may require elevation. Updates and uninstall may still ask for permission. Leave User Account Control enabled.
