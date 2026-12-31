# BatteryHub help

<p align="center"><a href="help.md">简体中文</a> · <strong>English</strong> · <a href="help.zh-TW.md">繁體中文</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/help.html">🌐 Online docs</a></p>

## Quick start

**Check the Dashboard first.** If your device already shows the correct battery level, you can start using BatteryHub right away. You can skip custom profiles, AI setup and extra drivers.

1. Turn on the device. Plug its wireless receiver into your computer or pair and connect it in Windows if you use Bluetooth.
2. Start BatteryHub and accept the Windows administrator prompt. Move the mouse or press a key to wake the device, then open Dashboard and select Refresh.
3. Find the device card and check its name and battery level. Some earbuds report separate levels for the left earbud, right earbud and charging case.
4. If the device is missing, clear your search and check Hidden and Offline. For a USB receiver, try Custom devices next.

**System battery.** On a Windows laptop, tablet or handheld with a built-in battery, the Dashboard shows the combined level reported by Windows. No profile is needed. The card shows **Charging** only when Windows reports active charging. At a charge limit such as 80%, it shows **Plugged in**. Time on external power does not count toward estimated time on battery.

**Pick a view.** Hover over the tray icon or use Dynamic Island at your desk. Enable hold-to-view under Shortcuts for an occasional glance. In a game, limit the edge warning to your controller and headset. Changing cards, shortcuts or displays needs no pairing.

### Check battery levels from the taskbar

Hover over the combined icon to see the list of devices in the tray. Click it for the Dashboard. Individual icons show details for their own devices. If an icon is missing, expand the hidden icons near the clock.

The combined icon uses the lowest valid online reading by default. Pick a preferred device in **Settings → Tray → Tray icons → Battery source**. A slash on the classic battery means there is no current reading. A value marked “Last known” can be out of date if the device is asleep or offline.

Closing the main window keeps BatteryHub running in the tray. To stop monitoring completely, right-click the tray icon and choose **Exit**.

![Five tray icon states](screenshots-en/tray.png)

## Tray, taskbar and card design

### Change only your keyboard’s tray icon

1. In **Settings → Tray → Tray icons**, select **One per device**. Click the keyboard icon in this panel, or open **Choose a device** and search for keyboard or the model name. You can prepare its design while it is asleep.
2. Check the name under **Editing**. Try **Load preset → Digits**, or drag in a device symbol, battery reading, bar or history chart. Drag a corner to resize a layer. Select text to choose a font. Check the icon at actual size, then click **Save design**.
3. **Design shared style** applies only to devices using the shared style. To return to it, select the keyboard and choose **Use shared**. The combined icon has its own design. Switching modes preserves both.

**Icon + bar** shows the remaining charge in a colored bar under the device. **Icon only** fills the available space with the device symbol and changes color at low charge. Choose **Digits** for a numerical reading.

### Keep the mouse on the main display and move the keyboard to a second display

1. Open **Settings → Tray → Device settings** and select **Configure device** beside each device. Set your mouse and keyboard to **Taskbar only** and your microphone to **Tray only**. Select **Both** to show a device in both places.
2. Drag the keyboard icon onto an empty spot on the second taskbar. You can also open **Taskbar and displays**, click **Position** for the keyboard and pick the second display. A drop on the desktop makes the icon float. It also floats temporarily if the target taskbar is full or refuses docking.
3. Click a device icon in **Taskbar and displays** to design its taskbar icon. Use **Copy from…** to reuse another design. The mouse stays in place and the keyboard keeps its separate tray design.

### Show just your custom hover card

1. In **Settings → Tray → Visibility**, enable **Show on hover** and disable **Pin device list**. Under **Device settings → Configure device → Edit hover**, choose **Card only** to remove the title and all buttons.
2. Drag in the connection type, battery information, low alert or update time. Clicking an element looks for free space. Dragging places it where you release it. Select the canvas background and drag the bottom right corner to resize the whole popup.
3. Choose **Apply designs** or press Ctrl + S to save all edited cards. Hover over an individual tray or taskbar icon to check it. The combined icon and pinned panel use the device list.

Right-click a Dashboard card, or focus it and press Shift + F10, then choose **Design this card**. You can also open **Settings → Card designer → Specific device** and pick a device and view. If another device has a design for that view, use **Copy from…** to reuse its layout with readings from the current device.

Select a covered layer from the layer list. Choose **Move to free space** when available. If **Move below and grow** appears, the number shows how much height will be added. Press Ctrl + Z to undo and Ctrl + Y to redo.

### Change the card outline and add decorations

Click an empty area of the canvas in **Card designer** and pick an outline under **Shape**. Choose **Rectangle** and adjust **Radius** to round the corners, or select **Pill**, **Cut corners**, **Ticket**, **Callout**, **Tag** or **Folder**.

1. To shape the card from an image, click **Image outline** and choose a PNG, WebP, JPEG or SVG file in the dialog that opens. BatteryHub trims transparent margins and scales the rest to fill the card, preserving transparent areas and cutouts.
2. If the background is a single color, click **Remove solid background**. This removes matching areas connected to the image edges. For a photo with a busy background, cut out the subject first, then click **Change image** and choose the file with a transparent background.
3. By default, the card keeps its colors and uses only the outline. Turn on **Use image as background** to show the original image.
4. To use a different picture for the background, click **Upload background image** under **Background image** and choose a still image in any of the formats above. Uploading it automatically turns off **Use image as background**. Turning it back on temporarily replaces the background with the outline image. Turn it off to restore your background. To clear the separate image, click **Remove background image**.

Changing the card outline leaves icon designs and decorative shapes unchanged.

Drag a layer from **Decorations** onto the card. Select the layer to move or resize it, then press Ctrl + S to apply the design.

- **Image** accepts PNG, JPEG and WebP. Use **Animated GIF** for GIFs and **SVG image** for vector artwork. Choose a local file when the file picker opens. Images and GIFs can be up to 8 MB each, and SVG files up to 1 MB. If an import fails, try a lower resolution or export a static SVG without scripts, animation or external links.
- **Image fit** controls how artwork fills the layer. **Fit entire image** preserves the whole picture and may leave margins. **Crop to fill** trims the edges to fill the frame. **Stretch** matches the frame and may change the proportions.
- **Divider** supports solid, dashed and dotted lines. Turn on **Vertical line** to separate two columns.
- **Status light** uses symbols to show device status. A lightning bolt means charging, a moon means asleep and a warning triangle means low battery.
- **Battery scale** marks the current percentage with a pointer. With low battery alerts enabled for this device, extra ticks show the alert thresholds. The pointer disappears when the device is asleep, disconnected or reports only levels such as high, medium and low.
- **Text badge** adds a short label such as “Work” or “Spare”. Select the layer, enter the text and choose a color under **Badge background**.
- **Corner frame** draws four corner marks. Drag the frame over a reading, resize it to surround the number and adjust **Border width**.

Use **Copy from…** to reuse a layout and its artwork for another device on this computer. BatteryHub stores artwork locally in the `card-media` folder under its app data directory. Layouts contain only references to those files. If an image is missing, use **Change image** to select it again. Animations respect the reduced motion setting.

### Position the readings for two microphones or earbuds separately

1. Select a device that reports multiple batteries. Select the **Cells** layer in the card designer, or drag one onto the canvas.
2. Choose **Split by component**. TX1 and TX2, for example, become independent layers. Move them separately, change the font size or color, or set **Contents** to **Reading only** or **Status only**. For just one component, pick it under **Battery component**.
3. Layers follow names even if readings arrive in a different order. A missing battery shows a dash. After copying to a device with different component names, choose the matching component in each layer. Splitting requires at least two uniquely named batteries, enough space and available layers.

### Start with a copy and change one detail

1. Select the destination device and canvas. To make the keyboard’s taskbar reading red below 16%, open its taskbar design, choose **Add a battery range**, enter 0 and 15, and select **Create design**. Both endpoints count. The next range can start at 16.
2. New ranges and states start with a copy of **Default design**. Select the number and change its color. To use another design, choose **Copy from…**. Pick the default, a different range, a shared or built-in design, or another device. The example uses the destination’s readings.
3. **Copy to this canvas** keeps the destination range and other conditions. To reuse an entire set, switch to **Default design** on the destination, select a source with conditions and enable **Include all conditions**. Use the menu on the right to inspect each condition. **Copy entire design** replaces the default and all conditions on the destination. You can undo this before saving.
4. Reuse cards across the dashboard, tray list and hover details. Only hover details support a hover title and buttons. You can also copy between tray and taskbar icons. Scaling preserves proportions. The device keeps its position, alert settings and data source.

Choose **Add a device state** for charging, full, asleep or disconnected designs. A matching state takes priority over percentage ranges. Unmatched readings use the default design. Devices reporting low, medium or high levels can use those states. Select an icon layer to switch between **Outline** and **Pixel**.

### Share tray, taskbar and card styles

1. Choose **Export style** for a tray icon, taskbar icon or card to save a JSON file. Files exported from a card or icon editor include the default design, all conditional designs and the images they use. Card styles also include the original images you selected, even a temporarily hidden background. Before sharing, check these images and any metadata they contain.
2. On the other computer, open the matching page or editor, choose **Import style** and select the file. Dashboard cards, tray popups and hover details have separate canvases. For example, import a Dashboard card on the Dashboard canvas.
3. Check the result and choose **Apply designs** in the card editor or **Save design** in the icon editor. If you opened the icon editor from device details, choose **Apply to details** and then save the device details. Styles imported directly on an appearance page take effect when you confirm.

- **Tray defaults** exports the combined icon in **Single icon** mode and the shared style in **One per device** mode. Import in the same mode to keep the other mode and individual device designs intact.
- **Individual device styles** are available under **Settings → Tray → Device settings**. Select a device and export **Tray appearance** or **Taskbar appearance** separately. To copy the mouse’s taskbar style to the keyboard, export from the mouse’s **Taskbar appearance** tab and import on the same tab for the keyboard. The keyboard keeps its tray icon.

### Themes and motion

**Snow** is the default theme. Open **Settings → Themes** and select a theme to switch immediately. Both light and dark themes include pixel art options. Device artwork and sidebar scenes react to battery changes. USB capture stays black and green. **Interface motion** can follow Windows, use full or reduced motion, or turn off. Choose **Try a battery change** to see the result.

From December 31, 2026 through January 7, 2027 (local time), BatteryHub automatically switches to **New Year 2027** only once, on the first normal startup during that period. If you choose another theme afterward, BatteryHub keeps your choice.

### Hold a shortcut to see batteries on your preferred screen

1. Open **Settings → Keyboard shortcuts → Battery quick view**. Enable **Hold to view battery levels** and choose a combination that your games, apps and keyboard layout do not already use. For example, select **Ctrl**, **None** and **Q** to use **Ctrl + Q**. Existing shortcuts with Ctrl + Alt + Shift still work.
2. Choose the primary screen or a specific monitor. Use the nine positions, then fine-tune the horizontal and vertical offsets. Set both to 50% to center the list. You can resize it and hide offline devices.
3. Hold the keys to see the list. Release any of them to hide it. The list leaves focus and mouse clicks with the underlying app. It uses existing readings and cycles through pages if needed. Unplugging the selected monitor temporarily moves the list to the primary screen. Reconnect the monitor to restore its position.

Quick view works during play by default. Keeping only the game overlay shortcut disables quick view. If exclusive fullscreen hides the list, use the Xbox Game Bar overlay described below.

### Show Dynamic Island when you need it

Open **Dynamic Island** below **Game mode** in the sidebar. Choose a screen, an edge and the devices to watch. To follow charging progress or catch a low battery, choose the corresponding visibility option. Only current readings from your selection keep the island visible. You can still receive short alerts for the events you enable.

Choose alerts for connection changes, sleep and wake, charging changes and low battery independently. A confirmed disconnect can still trigger an alert when offline devices are hidden. A single read timeout does not count as a disconnect.

## Alert sounds and game mode

### Choose sounds by alert type and device

1. Open **Settings → Alert sounds**. Normal mode and game mode have separate switches, default sounds and volume controls. In normal mode you can also play a sound at full charge or when you reach a charge target. Game sounds are off by default.
2. Under **Global sounds by alert type**, choose **Droplet** for **Low battery**, **Glass tap** for **Battery critical** and **Woodblock** for **Almost empty**. For each alert type, you can choose **Import and use** to assign a local file, press play to listen, or select **Mute** or **Use default**.
3. Normal mode also supports **Less than 8 hours of battery life remaining**, **Fully charged**, **Likely fully charged** and **Charge target reached**. Game mode plays sounds only for new alerts at the three low-battery levels.
4. Under **Device sounds**, click **Device sounds by alert type** on the right of the keyboard row. Choose **Normal mode** or **Game mode**. For example, in normal mode, mute only **Low battery** on the keyboard and choose **Glass tap** for **Almost empty**. Use the play button on each row to listen. The mouse keeps its own settings.
5. Choose **Inherit sound** on any row to clear that alert’s override. For example, if the keyboard’s **Device default sound** is **Breeze**, choosing **Inherit sound** for **Almost empty** plays **Breeze**. If the keyboard has no default sound of its own, it uses the global **Almost empty** sound.

Alerts stay silent when the mode or notification is off, or when volume is zero. Setting **Device default sound** to **Mute** silences all alerts for that device in that mode. To mute just one alert, unmute the device first, then choose **Mute** on that alert’s row.

**Sound priority** starts with the device’s sound for this alert type, followed by the device default, the global sound for this alert type and finally the mode default. **Inherit sound** uses the next applicable setting. **Mute** keeps the alert silent even when a lower-priority setting has a sound.

If a sound plays in Settings but you don’t hear it during an alert, check that the corresponding notification is on. The eight-hour warning also requires battery history and low-battery notifications. For charging alerts, enable **Also play when full or at the charge target**. If a sound in the library is marked **In use**, change it in the relevant mode, alert type or device settings before deleting the copy.

**Repeat playback** is off by default. Set it separately for normal mode and game mode. Choose 2 to 99 plays per alert and a gap of 0 to 7.9 seconds between plays. Sounds assigned to alert types or devices use the current mode’s volume, count and gap.

Each alert lasts up to 8 seconds, including gaps. For example, a 1-second sound played 3 times with a 0.5-second gap takes 4 seconds. If the final play would go past the limit, it fades out and stops.

The library includes six short sounds. Import WAV, MP3, FLAC, OGG and other supported files up to 12 MB each. BatteryHub keeps a full copy in `%LOCALAPPDATA%\BatteryHub-Rust\sounds`. Moving or deleting the original file won’t affect playback. Alerts use up to the first eight seconds. Demo mode keeps sounds for the current session only.

### Low battery during a game

**BatteryHub Game Bar Widget supports live readings and low-battery warnings in exclusive fullscreen games.** Keep BatteryHub running. The installer, portable and Store editions all work with the same widget.

1. In **Game mode**, follow the guide to install any missing components. You need Xbox Game Bar and BatteryHub Game Bar Widget, but only one copy of BatteryHub.
2. Enable the overlay, the strip or both. Select **Xbox Game Bar** separately for each output. It stays selected until you change it.
3. Before playing, press Win + G. Move and pin **BatteryHub** for readings and **BatteryHub Strip** for warnings. Enable click-through on the toolbar to pass clicks through all pinned widgets. Dismiss Game Bar and test the strip.
4. For warnings alone, turn off the battery overlay, leave the strip on and choose which devices can trigger it. The strip works independently while Game mode is active.

**Game mode** is in the sidebar, just below **Dashboard**. It is off by default. **Auto on full screen** also detects full-screen videos. Monitoring continues. BatteryHub pauses pop-ups, hover details and automatic update checks, even when a battery is almost empty. On exit, it restores the desktop layout and shows at most one pending alert, the most urgent one that still applies.

When you switch windows briefly, BatteryHub waits for two consecutive checks outside full screen before restoring desktop alerts. Turning off game mode manually takes effect immediately. If you use **Disconnect idle Bluetooth devices**, the idle timer pauses during play and starts over when game mode ends. Switching to another app while positioning the overlay cancels the drag so the overlay won't intercept clicks.

- **Low-battery strip** is on by default. Choose which devices trigger it independently of the overlay. Muted devices are excluded. Choose any edge and adjust its position, length and thickness. The three alert levels default to yellow, orange and red. Change each color separately and use **Test strip** to check the result.
- **Xbox Game Bar** provides two independent widgets. Set **Strip output** to Xbox Game Bar and choose **Position strip**. Press Win + G, drag BatteryHub Strip to the screen edge and pin it. Dismiss Game Bar and choose **Test strip** to display it for eight seconds. Game Bar controls placement and margins. Desktop mode can place the strip flush with the edge. During game mode you can hide battery readings and still receive low-battery warnings.
- **Edge indicator displays** is available with the desktop overlay and controls where the low-battery strip appears. Choose **Follow game overlay** to use the same screen as the overlay, or **All displays** to show it on every screen. To show it only on two secondary monitors, choose **Select displays**, select both and deselect any others. If all selected displays are disconnected, the strip appears on the primary display until a selected display reconnects.
- **In-game battery overlay** can stay visible or appear on demand. Enable the overlay shortcut. In always-on mode, press it to hide the overlay and again to restore it. In **On shortcut** mode, tap to show it briefly and tap again to dismiss. Customize the shortcut, devices and opacity. The desktop overlay remembers its monitor and position when you switch outputs. Under **Overlay appearance**, try **Ring gauge**, **Battery bar**, **Segmented bar** or **Minimal digits**, or reuse taskbar designs. Colors follow the theme by default. Choose light, dark or custom text and background colors to override it. The desktop overlay lets clicks pass through. Exclusive full screen may hide it.
- **Background polling** offers **Balanced** and **Low interference** to space out requests to stable devices when adaptive polling is enabled. Low batteries, charging and manual refreshes take priority. Refresh before a game and check each device’s battery change afterwards.

## AirPods and Beats battery levels

Pair and connect your headphones in Windows, then select **Refresh** on the Dashboard. Open the device card and check **Reading source** for each part’s source, reception time and battery step. You can also right-click the card and select **Battery analysis** to see the latest readings.

- **Bluetooth broadcasts (BLE)** need no extra driver. Supported models report in 10% steps, such as 80% followed by 70%. Refreshing more often cannot reveal 76% from that broadcast.
- **Headphone notifications (AAP)** require a Bluetooth Classic connection. BatteryHub automatically detects an installed NTPodsAAP, PodPilotAap or MagicAAP bridge. Valid notifications can provide 1% steps for supported parts. The step describes the smallest increment the headphones report. They decide when to send updates.

**To check the case**, put the earbuds back in, open the lid near the PC and refresh. The case may stop reporting when closed. If the PC has multiple pairs of the same model, BatteryHub skips broadcasts it cannot match to a single pair.

### Check whether notifications are arriving

- **AAP driver not detected, Channel busy or Channel unavailable** — BatteryHub falls back to matching broadcasts when available. If another headphone app is using the channel, try exiting it from its tray menu and reconnecting the headphones. You can keep using broadcasts for an approximate level.
- **Offline** — Check that the headphones are connected to this PC in Windows. The PC may still receive broadcasts if the headphones are only paired or connected to a phone.
- **Waiting for a battery reading or Listening** — Wake the headphones and give them time to report. Once you see **Reading received**, check the source and time for each part. Earbuds and the case may update at different times.

BatteryHub does not include or install AAP drivers. Keep Secure Boot, memory integrity and driver signature enforcement enabled. If Windows blocks a driver, continue using broadcasts.

### Why the battery level and charging status can have different times

Suppose the left earbud reports 76% over AAP. A broadcast then reports 80% and says it’s charging. When levels are close, the default AirPods rule prefers 76% for up to 10 seconds after it arrived and uses the new charging status immediately. **Charging status** then shows its own source or time.

To adjust this behavior, search for AirPods in **Device library**, select **Edit** and expand **Battery report**. Look for **Listen for Bluetooth battery notifications** and **Prefer finer readings**. Listening still requires a compatible AAP driver.

## Do other devices need drivers?

- **Keyboards, mice, headphones and controllers** usually use HID, Bluetooth or controller interfaces already recognized by Windows. Check your connection, receiver and model, then look up the rule in **Device library**. Working keys, audio or game controls do not guarantee that the firmware reports a battery level.
- **Virtual serial ports** are used by some ATK N9 Pro, N9 Ultra, Sony INZONE H7, H9 and Razer Kraken V3 Pro models. Check **Device Manager → Ports (COM & LPT)** for a matching device and warnings. The Kraken also needs its HID interface. BatteryHub skips the serial query while Synapse runs.
- **Companion software** — Phone battery readings depend on a local card from Phone Link. HeadsetControl is optional for some headsets. USBPcap is only needed for USB capture. If a device is missing, check the hardware revision and available interfaces with the manufacturer.

### Does listening use more power?

**Poll less often when idle** is on by default in Settings. After five minutes without keyboard or pointer activity, BatteryHub spaces out active checks. Input resumes normal polling. Detected charging or low levels keep the corresponding checks at their normal rate. Some keyboards and mice can be identified individually. After about a minute of inactivity, BatteryHub pauses their extra requests. It still accepts incoming reports and never assumes a peripheral is asleep solely because it was idle.

Scheduled receivers and custom rules have independent timers. If one device is charging, other idle devices can still be queried less often. Rules that only listen for Input events keep their usual read interval. A Windows request for an Input snapshot counts as an active query. If that request fails and the device sends a report, both operations count.

Expand **Communication and power** in device details. If an extra query channel is available, its minimum interval or paused status appears separately from the scan interval. The last 24 hours count monitoring operations that can be attributed to the device. A handshake with several packets counts as one query. A receiver reporting an offline peripheral is a valid reply. A possible wake means a sleeping device returned a fresh reading shortly after a query. Moving a mouse can produce the same result.

**HID · Grouped by VID:PID** shows session totals for every interface and receiver with that hardware ID. A full enumeration counts a discovery sweep that found the device. Reusing the device list adds nothing. Open attempts count explicit interface opens by the app, with 500 ms or more counted as slow. Active reads request a report, and send calls write to the device. Several calls can belong to one query. These counts cannot measure USB packets or battery drain.

Under **Settings → Device detection**, **Probe history** shows attempts, successes and recent timing by receiver, interface and rule. Refreshing the history reads counters only. To keep regular monitoring, select the receiver under **Probe exclusions** and add it. A local suffix distinguishes identical receivers. If Windows cannot separate them, the list shows **All devices with this VID:PID**. Changing USB ports can change the suffix.

After two consecutive open failures or abnormal attempts, a probe that has yet to succeed waits before retrying, up to five minutes. This delay leaves passive reports, regular battery queries and previously successful routes alone.

Edit a library or personal rule to choose adaptive, fixed or normal polling. Adaptive mode extends the idle interval further only while readings stay stable and independent reports keep arriving. Shared scans honor the shortest required interval. Custom rules that maintain a session keep their usual timing.

If typing or pointer movement stutters, open **Communication and power**, choose **Low interference** under **Query mode** and save. This briefly delays optional background HID queries during continuous input. To check whether those queries contribute to the problem, try **Pause active queries** on supported HID and Bluetooth rules. BLE broadcasts and existing notifications still work. A session requiring a new query to start cannot reconnect while paused. **Devices that only respond to queries may stop updating battery and charging status.** Select **Follow rule** when done. If the rule itself pauses queries, edit it to resume. Explicit tests and captures remain available.

In the rule editor, set **Maximum delay** for low interference (100–3000 ms, default 1200) and **Maximum backoff** (0–120 seconds, default 15). Repeated failures can extend the interval between queries. Set the backoff limit to 0 to disable this extra delay. A slow but valid reply does not trigger backoff. If the link is online but a level is missing, the last reading keeps its original time. It cannot trigger a new alert or extend battery history.

HID and Bluetooth counters cover the current run only. Compare send calls, retries, deferrals, conflicts and failures under similar conditions. Send calls cannot confirm how many requests reached the device. **Copy redacted diagnostics** copies statistics without device paths or raw reports.

Discharge rates use continuous single-battery percentages over the last 30 days. Each mode needs at least six hours of qualifying intervals and a drop of three percentage points. Compare similar workloads. Statistics stay local. Turning history off clears saved communication statistics.

If a device only replies to queries, you may have to wait until the next check to see a new charging state or low battery. To check now, resume active queries first, then use **Refresh** on the dashboard. Refresh can bypass backoff but leaves pauses in place.

Receiving existing Bluetooth broadcasts sends no battery query to the headphones, though scanning uses power on the PC. Active queries can wake a peripheral. Notifications can reduce repeated queries, but connecting, staying connected and reconnecting can also use power. The impact depends on the device and how you use it.

To stop continuous listening, find the rule in **Device library**, select **Edit**, expand **Battery report**, turn off **Listen for Bluetooth battery notifications** and save. Rules with this option may still poll periodically. Increase **Read interval** if needed. Hiding a card only changes visibility and alerts. To stop all monitoring, exit BatteryHub from the system tray.

## Alerts and history

### Low battery and full charge notifications

Desktop cards show the device, the reason for the alert and the current reading. Click the card to open device details, click × to dismiss it or hover to keep it visible longer.

Each online battery is checked separately using the device’s alert settings. If the left earbud is charging at 3% and the right is in use at 5%, you still get a low battery alert for the right earbud. If several alerts fire at once, you see the most urgent one. Click the card to see all parts of the device.

![Low battery and full charge notifications](screenshots-en/notifications.png)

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

Choose the JSON and check the button label. **Open profile** opens a complete library rule. Review the reading steps and select **Add to device library** or confirm replacement. Check the actual battery level on the dashboard. The issue number is optional and gives you a direct link back to the discussion. Saving a file does not confirm a hardware reading. Please reply to the original issue with the battery and charging results, including any errors.

If you see **Validate and import**, follow these steps to test a personal rule.

1. Choose **Request device support → Try a proposed profile**. Use JSON provided by the maintainer on your issue. A standard filename fills in the issue number. If pasting JSON, enter the issue number or URL and select **Validate and import**. If this entry is missing, use **Custom devices → Import profile** and report your findings manually.
2. Connect only the target device. Check the model, VID:PID and profile fingerprint. Choose **Read once**. Vendor queries need separate review and approval. Importing alone sends no commands.
3. Enter the simultaneous reference reading, such as `72%`, `3/4` or `Low`. Check charging and other flags separately. Select **Matches** or **Does not match**. Change one level or charging state and test again, up to 32 rounds. Enter a reference for each part. Preserve bars, labels, sleep and offline states. Choose Matches only after checking each part. Failed reads can also be reported.
4. Expand **Test report** and review the records. Select **Copy and open issue**, paste the report into the original thread and submit it yourself. Your reference text is included. Omit personal information and mention any reconnect problems.
5. Copy your report before closing the window. You can skip saving if you only want to help test. If you choose **Save only**, open **Device library → My rules → Edit → Advanced**. Test the reading before enabling monitoring. Once the official library covers the same receiver and hardware revision, pause monitoring for that personal rule. Check that the matching library rule is enabled and compare its readings. You can keep the personal rule as a backup.

### Let your AI client capture traffic

Select the receiver, choose **Auto-detect → Copy prompt** and give the prompt to a client that can run commands on this PC. Keep BatteryHub running.

Check USBPcap under **My AI client**. Copying the prompt leaves capture idle. The client chooses when to start and stop, read reports, analyze traffic, build a profile and replay it. No manual capture is needed. For an independent check, open the vendor battery page or change one charging state.

Open **Reports and traffic** to view recent data. The client can switch vendor reports on this device without a separate permissions dialog.

If asked for a control, change just one condition, such as plugging in a charger. Let the client capture again and compare. Check the original units, including bars or status labels, without converting them.

If there is no usable trace, the client should distinguish no matching traffic, one-way traffic and unpaired requests. Check whether the vendor utility is reading through this receiver. A single value cannot identify a battery field.

Give the task code only to a trusted client. It can access full vendor reports, traces and notes for this device and may forward them to its model provider. There is no task timer or call quota. Pause, disconnect AI, end the task or exit to invalidate the code. Data already sent cannot be recalled.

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
- **Dual microphones** — In “TX1 only”, the first microphone reads 96% and TX2 is offline. Compare “TX2 at 0%” with “All offline” to see how an empty battery differs from a disconnected one. BatteryHub uses a bundled profile for the actual LARK A2.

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

1. Check USBPcap under **Custom devices** or **My AI client**. If missing, choose **Install USBPcap** and follow the installer. A restart may be needed.
2. BatteryHub requests administrator rights at launch. If USBPcap access fails, exit BatteryHub from the tray, reopen it and accept the Windows prompt.
3. The client checks its permissions and existing traces before starting USBPcap as needed. Keep the receiver connected. Complete any sign-in or device connection prompt in the vendor utility.
4. If asked for a control, change just one condition, such as plugging in a charger. Let the client capture again and compare. Check the original units, including bars or status labels, without converting them.

For counter queries verify three consecutive exchanges. Only echoed one-byte counters incrementing by one are supported, optionally with Sum8, negative sum or XOR8. Review the changing offsets in the approval window. Cancel if the command purpose is uncertain.

**Capture and privacy.** You can repeat captures. Older records rotate out of memory. USBPcap may see other traffic on the same receiver and cannot identify the sending program.

BatteryHub filters events in memory and writes no trace files. Only filtered vendor commands and the replies you selected go to the authorized recipient. They may include device identifiers. Fixed query bytes stay in the profile. Check them before sharing.

The client can test queries corroborated by current USB traffic. Even repeated commands can change settings. Verify their purpose and check fresh readings and charging states for each part before enabling monitoring.

### What if I only see bars or text?

Select the receiver in **Advanced**, then open **Battery settings** or **Build your own**. Choose a reading type for each part. In the **Controller · Input** sample, `02 88` means **8/15 bars, charging**.

- **Battery bars** uses the raw range from empty to full. **Status codes** maps numbers to labels such as Low and Normal. Unlisted codes give no reading.
- **Estimated percentage** shows a linear estimate marked with `~`. Use it only when you know the range.
- For a separate operating status code, open **Encoding, mask and status flags → Use a shared status byte**. Replace the example codes with your device’s values. Sleeping, unknown and error states suppress the reading.

### Connect your own device

If your device works but the Dashboard shows no battery level, BatteryHub can try reading the receiver’s USB interface.

**Identify the right device.** Connect only one device of that model. If you’re unsure of its name, unplug the receiver, select Rescan, reconnect it and rescan. Look for the item that reappears. Devices already managed by Windows or a bundled profile and those with no suitable interface may be absent from this list. You can run Auto-detect again without deleting a disabled personal rule for the same model.

1. Open Custom devices. Under Choose device, find the device and select Auto-detect next to it.
2. BatteryHub checks the battery level reported by Windows and the official device library. If an official rule matches, monitoring starts automatically. Check the Dashboard for the result.
3. A candidate is a number that might represent the battery level. Signal strength and volume can also be percentages. Check the device display or the manufacturer’s app before accepting it.
4. Select the receiver, choose **Auto-detect → Copy prompt** and give the prompt to a client that can run commands on this PC. Keep BatteryHub running.
5. Once you have a candidate rule, select Test again. If the reading matches, choose Confirm and monitor. Repeat the test if the device has reconnected or the rule has changed.

The bundled profile monitors the LARK A2 PC receiver. Custom device sessions do not preload its protocol.

### How can I give AI the manufacturer’s protocol?

Use device notes for model, firmware or sanitized protocol details. Copying the prompt saves notes to the local task. Keep private information and credentials out.

### What if I already have a profile?

**Is the VID:PID missing from your library?** Go to **Device library → Import profile**, choose the JSON file, then select **Open profile**. For a complete library rule, select **Add to device library**. You can add a rule offline, without a signature, a hardware test or an official listing. BatteryHub reads the battery when you connect a matching device.

For an existing ID, check the interface and commands in **Changes** before replacing the rule. Only one reader runs for that device. An enabled personal rule takes priority. If an official update later adds the same ID, your local import stays selected. To switch, edit the rule in **Device library** and select **Use official rule**.

Opening a file sends no commands to the device. Check the model, receiver revision and file source before adding it. Profiles marked as awaiting hardware tests still need confirmation on a real device. A new communication method may require an app update.

**Personal rules** — Import one JSON file of up to 64 KiB. Select **Save and test** or **Read once**. Check each part and its battery level before you select **Enable monitoring**.

Search **Device library** by name or VID:PID. Personal rules appear first. Change the page size or jump to a page at the bottom. Choose **Edit** to see which settings the rule offers, such as reporting steps and the sleep delay. Rules with report templates also let you edit battery offsets, masks and status checks. Changes apply to that rule alone. You can reset edits or restore deleted built-in rules. Copying, exporting or sharing includes current settings.

Open **USB capture**, follow the USBPcap installation prompt and choose your device. Capture runs until you stop it unless you select a 5, 15 or 30 second countdown. The live view keeps the latest 1,000 matching vendor HID reports. Sending works with or without capture. Select an Output or Feature channel and enter one complete hexadecimal report, including its report ID if present and every zero byte. For ID —, enter just the data. The report must match the channel. BatteryHub never pads, truncates, or splits it. Use the arrow beside a compatible outgoing report to load its bytes for review. Leave the separate control SETUP field out of the send box. Send only commands you understand. Unknown commands may change device settings.

In **Device library → My rules**, select **Edit** to rename the device and parts, choose an icon and adjust the read interval. Open **Advanced** to edit reports or queries. **Export profile** saves one JSON file. To remove an unused rule, select **Delete** and check its name and VID:PID. Battery history and exported files are kept. Check it for personal information before selecting **Share**. Press Ctrl+V in the GitHub attachment field, or drag in the exported .json file. Review the title and upload before posting. Use **Import profile → Choose file** to load a shared rule.

## My AI client

Select the receiver, choose **Auto-detect → Copy prompt** and give the prompt to a client that can run commands on this PC. Keep BatteryHub running.

For MCP clients use **Copy MCP config** to connect the tools, then copy the task prompt. Copying the MCP config does not start a device session or capture.

Give the task code only to a trusted client. It can access full vendor reports, traces and notes for this device and may forward them to its model provider. There is no task timer or call quota. Pause, disconnect AI, end the task or exit to invalidate the code. Data already sent cannot be recalled.

The client can test queries corroborated by current USB traffic. Even repeated commands can change settings. Verify their purpose and check fresh readings and charging states for each part before enabling monitoring.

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

**App updates** upgrade BatteryHub and its protocol implementations. **Device library updates** can independently change device matching, report decoding and battery parameters. Neither update flashes device firmware.

1. BatteryHub checks for app and library updates at every launch. Reopening the window from the tray skips this step. In Settings → Updates, check manually or enable periodic checks for either product. The default interval is 24 hours.
2. If you want support for a new device, try updating the library first. When a new version appears, select Download and enable. Once verified, the rules take effect immediately. Refresh the Dashboard without reinstalling BatteryHub.
3. Save your work before selecting Download and install. The “Download installers automatically” option prepares the file in advance, and you still confirm before installation.

If the check fails, visit [GitHub releases](https://github.com/BigTiger12688/BatteryHub/releases). If verification fails, stop the installation. Learn more about [app and library updates](update.en.md).

## Frequently asked questions

### Why does the battery level differ from the manufacturer’s app?

Apps can use different calibration curves and refresh intervals. BatteryHub never adds percentage points based on charging time alone. Right-click the device card and open Battery analysis to compare the raw level, voltage calibration and displayed level.

### Why does the battery level go up when I’m not charging?

A mouse’s voltage can recover at rest, raising the estimated charge. BatteryHub checks subsequent readings before accepting this kind of rise. Open the Sample log to compare readings and charging status before and after the change.

### How can I keep battery levels on a second display during a game?

Assign a hold shortcut under **Settings → Shortcuts**, then choose the secondary display and position. Holding the keys shows existing readings without polling again. Release to hide. For a persistent view use the game overlay. Quick view falls back to the primary display if the second display disconnects.

### Why did Dynamic Island disappear in full screen, and where is the game overlay?

Dynamic Island steps aside when a fullscreen app overlaps it. An exclusive fullscreen game can cover the desktop overlay. **BatteryHub Game Bar Widget supports exclusive fullscreen games.** In Game mode, choose Xbox Game Bar for the output you need. Press Win + G to pin it. Game Bar controls placement. If the game or Windows blocks Game Bar overlays, try borderless mode or a second display.

Game mode checks for Xbox Game Bar first. If it is missing, select **Install Xbox Game Bar**. Once Game Bar is available, select **Install from Microsoft Store** if the battery widget is missing. BatteryHub skips installed components and hides the guide when both are installed. If the Store app is missing, the listing opens in your browser. BatteryHub checks again when you return. The desktop overlay works without either component.

Installer, portable and Store users can install, update or remove BatteryHub Game Bar Widget separately in Game mode. Enable the battery overlay, select Xbox Game Bar, then open the widget. Press Win + G, drag the widget to your screen and pin it. In Always mode the pinned widget keeps showing available live readings on the desktop and in games after you dismiss Game Bar. Enable click-through on the Game Bar toolbar to pass clicks to the game. This affects all pinned widgets. The desktop overlay keeps its own position.

The overlay shortcut registers only while Game mode is active and both the overlay and global shortcuts are enabled. Switching to the desktop in automatic mode can end Game mode and release the shortcut. If settings show a conflict, choose a different combination or retry after the other app releases it. Once registered, the app also checks this combination locally on keyboard activity without recording typed content. Hiding the overlay leaves the low battery edge warning active.

### Why does a saved shortcut stop working during a game?

Check **Disable all shortcuts** and **Keep only the game overlay shortcut in game mode** in Settings → Shortcuts. The latter pauses quick view during play. The overlay shortcut requires both Game mode and the overlay to be active. If another app uses the same keys, choose a different combination.

### Can I limit the edge warning to a mouse and controller?

Select just those devices in the edge warning settings under Game mode. Its device list is independent of the overlay list. The bar shows the most urgent eligible warning and excludes muted devices. Choose the edge, position and color separately. Desktop mode supports multiple displays. In Xbox Game Bar, move and pin BatteryHub Strip independently.

### Why is my PC plugged in but not charging?

Windows reports external power and active charging separately. Battery protection, a charge limit or temperature management can pause charging. Check Windows and the manufacturer’s limits. BatteryHub charge targets only trigger reminders.

### Why won’t a device profile import my card design?

Device profiles describe how to read data. Cards, tray icons and taskbar designs control appearance. Export from the design page, then import on the matching page. Review images, text and icons for personal information before sharing.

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
