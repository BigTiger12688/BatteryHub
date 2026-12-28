<p align="center"><img src="docs/batteryhub-cover.png" width="100%" alt="BatteryHub · Wireless battery monitor for Windows"></p>
<h1 align="center">BatteryHub</h1>

<p align="center">
  This is an independently maintained Rust port of <a href="https://github.com/krisgfx9/Wireless-Device-Battery-Monitor">BatteryHub</a>, originally created by <a href="https://github.com/krisgfx9">krisgfx9</a> and developed with <a href="https://github.com/krisgfx9/Wireless-Device-Battery-Monitor#credits">community contributors</a>.
</p>

<p align="center">
  See which Bluetooth or 2.4 GHz device needs charging right from the Windows tray.<br>
  Find your device among <strong>1,500+ editable rules</strong>, see why the battery level changed and check how much time you have left.<br>
  <strong>Can’t find your model? Import a community profile or create and share your own.</strong>
</p>

<!-- github-badges:start -->
<p align="center">
  <a href="https://github.com/BigTiger12688/BatteryHub/releases/latest" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/v/release/BigTiger12688/BatteryHub?style=flat&amp;label=release&amp;logo=github&amp;logoColor=white&amp;color=2563eb" alt="Latest release"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/download.html" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Windows-x64-2563eb?style=flat" alt="Windows · x64"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/tree/download-stats" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FBigTiger12688%2FBatteryHub%2Fdownload-stats%2Fbadge.json&amp;label=downloads&amp;style=flat" alt="Installer and portable downloads across GitHub and Cloudflare R2"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/stargazers" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/stars/BigTiger12688/BatteryHub?style=flat&amp;label=Stars&amp;logo=github&amp;logoColor=white&amp;color=b45309" alt="GitHub Stars"></a>
  <a href="LICENSE" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-475569?style=flat&amp;logo=gnu&amp;logoColor=white" alt="license · GPL-3.0-or-later"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/sponsor/?lang=en" target="_blank" rel="noopener noreferrer" title="Donate to BatteryHub with Ko-fi, WeChat or Alipay"><img src="https://img.shields.io/badge/Donate%20to%20BatteryHub-be185d?style=flat&amp;logo=githubsponsors&amp;logoColor=white" alt="Donate to BatteryHub"></a>
  <a href="#contributors"><img src="https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fraw.githubusercontent.com%2FBigTiger12688%2FBatteryHub%2Fmain%2F.all-contributorsrc&amp;query=%24.contributors.length&amp;label=All%20Contributors&amp;color=e67e22&amp;style=flat" alt="All Contributors"></a>
</p>
<!-- github-badges:end -->

<p align="center"><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/">🌐 Online docs</a> · <a href="https://bigtiger12688.github.io/BatteryHub/en/badges.html" target="_blank" rel="noopener noreferrer" title="Open the badge directory, where every link opens in a new tab">Badge links ↗</a></p>

<p align="center">
  <a href="docs/devices.en.md"><strong>500+ models and variants</strong></a> · <a href="src/lang/README.en.md">26 languages</a> · Free and open source
</p>

<p align="center">
  <a href="https://bigtiger12688.github.io/BatteryHub/en/download.html"><strong>⬇ Download for Windows x64</strong></a> ·
  <a href="https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell"><strong>🧩 Community profiles</strong></a> ·
  <a href="docs/custom-devices.en.md">Custom device guide</a> ·
  <a href="https://github.com/BigTiger12688/BatteryHub/issues/new?template=device-request.yml">Request device support</a>
</p>

<!-- microsoft-store:start -->
<p align="center">
  <a href="https://apps.microsoft.com/detail/9nznk4hhv1z3?hl=en-US">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://get.microsoft.com/images/en-us%20light.svg">
      <img src="https://get.microsoft.com/images/en-us%20dark.svg" width="220" alt="Get BatteryHub from Microsoft Store">
    </picture>
  </a>
</p>
<!-- microsoft-store:end -->

<p align="center">
  <a href="docs/social.png"><img src="docs/social.png" width="100%" alt="BatteryHub tray popup showing battery levels for wireless devices and their individual parts"></a>
</p>

<p align="center">
  <a href="docs/social-main.png"><img src="docs/social-main.png" width="100%" alt="BatteryHub dashboard · Add a custom battery profile for an unlisted device"></a>
</p>

## 🌟 Highlights

| Feature | What you can do |
| --- | --- |
| 🗂️ **Editable device library** | Search 1,500+ rules by name or VID:PID. Adjust how a device is recognized and how its battery is read. Export one profile or restore the original. |
| 🍃 **Lower power use while idle** | Cut back on active queries while devices are idle. BatteryHub still listens for incoming reports and resumes regular checks when you return, the battery runs low or charging starts. |
| 🧩 **[Custom devices](docs/custom-devices.en.md) and [profile sharing](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell)** | Import a profile for your receiver, test it on your hardware or create one with your local AI client. Share the working file with other owners. |
| 🔋 **Tray and taskbar icons** | Design separate icons for each device and drag them individually to any display's taskbar or desktop. |
| 🎨 **Card designer and 50 themes** | Design separate dashboard and tray cards for all devices or just one. USB capture keeps its black and green palette. |
| 🎮 **Game mode** | Keep monitoring with pop-ups paused. See a low-battery strip, check levels on demand or opt into a quiet sound. |
| ⌨️ **Hold to check batteries** | Choose a screen and position in **Settings → Keyboard shortcuts**. Hold the keys to see your devices. Release to hide the list. Clicks pass through to the app underneath. |
| 💊 **Dynamic Island** | Check batteries at the edge of your screen. Keep the island visible, tuck it away, show alerts only, or keep it in view while a selected device is low or charging. |
| 🔊 **Alert sounds** | Choose built-in or imported sounds for each device and mode, or mute individual devices. |
| 🎧 **Individual batteries** | Track earbuds and their case, a keyboard and mouse on one receiver, or multiple wireless transmitters. Name and arrange up to eight parts in a custom profile. |
| 🔍 **[Learning and calibration](#-battery-analysis-adaptive-learning-and-smart-calibration)** | Compare raw, calibrated and displayed levels. Check the sample log to see what changed and why. |
| 📈 **[History and runtime](#-alerts-and-battery-life)** | Compare discharge curves over up to 30 days. Once the estimate has enough evidence, check time remaining on the Dashboard and in the tray panel. |
| 🔔 **Per-device alerts** | Adjust three low battery thresholds, set a charge target or get a warning when estimated runtime falls below eight hours. |
| 🔌 **Live USB capture** | Inspect outgoing queries and incoming reports side by side in the log. Send an exact HID report on a compatible channel with or without capture running. |
| 🌐 **[26 languages](src/lang/README.en.md) and light or dark themes** | Switch languages in Settings. [View the Chinese interface](docs/dashboard.png). Monitoring, history and help work offline without an account. |

## 🗂️ Inside the device library

**The device rules that used to be hard-coded in BatteryHub now ship as editable JSON files.** The library updates independently of the app. Use the same editor for a bundled rule and your own profile.

1. **Find your receiver.** Search by model or VID:PID in **Device library**. Personal rules appear first. If several models share an ID, check the interface and hardware revision.
2. **Adjust the rule.** Start with the name, icon and parts. Depending on the protocol, you can also edit query bytes, battery fields, charging flags, calibration and polling intervals. For example, if a firmware revision moves the charging flag, edit the field and check it by plugging and unplugging the charger.
3. **Keep or share it.** Copy, export or share the current rule as a single file. You can reset a bundled rule or restore one you removed.

Click any screenshot below to enlarge it. Battery levels, runtime estimates and communication statistics are examples.

<p align="center">
  <a href="docs/screenshots-en/library.png"><img src="docs/screenshots-en/library.png" width="49%" alt="Device library with personal rules first and search by model or VID:PID"></a>
  <a href="docs/screenshots-en/rule-editor-dark.png"><img src="docs/screenshots-en/rule-editor-dark.png" width="49%" alt="Rule editor with query bytes, component name, battery offset and status flags"></a>
</p>

### 🍃 See how often BatteryHub contacts your device

Open **Device details → Communication and power** to compare active queries, incoming reports, cache use and failed reads over the last 24 hours. A possible wake-up means activity followed a query. Moving the device can produce the same pattern.

Idle polling reduction is on by default. After five minutes without mouse or keyboard input, eligible devices get fewer active queries. A mouse can stay on its idle schedule while another device charges. Choose adaptive, fixed or normal polling for supported rules. Compare discharge rates under similar workloads once enough history is available.

<p align="center">
  <a href="docs/screenshots-en/power-policy.png"><img src="docs/screenshots-en/power-policy.png" width="49%" alt="Idle polling policy and minimum interval for one device"></a>
  <a href="docs/screenshots-en/energy-dark.png"><img src="docs/screenshots-en/energy-dark.png" width="49%" alt="Communication and power showing queries, device reports, cache reads and possible wakes over 24 hours"></a>
</p>

### 🔌 USB capture · Match requests with replies

Open **USB capture** and follow the USBPcap setup prompt for live capture. Select a device to watch matching vendor HID traffic in both directions. Stop manually or use a timer. The log keeps the latest 1,000 matching reports. Sending is separate. Enter the complete report, including any report ID and trailing zeros. BatteryHub never pads, trims or splits it. Only send commands you understand, as they can change device settings.

<p align="center">
  <a href="docs/screenshots-en/usb-capture.png"><img src="docs/screenshots-en/usb-capture.png" width="100%" alt="USB capture with incoming and outgoing 64-byte HID reports and the send panel below"></a>
</p>

This example replays two pairs of 64-byte HID reports. A solid line marks a request from the PC and a dashed line marks the device’s reply. Use the arrow beside a request to load it into the send panel. Review the bytes before you click **Send**.

## 🧩 Custom devices and community profiles

**Set it up once. Share it with anyone who owns the same model.** A profile is a small JSON file that tells BatteryHub how to read a device’s battery. You can try it without rebuilding or reinstalling the app.

### Find a profile for your model

1. Search [Community profiles](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell) for your model. Check the receiver revision and connection type, then download the attached `.json` file.
2. Go to **Device library → Import profile → Choose file**. Select **Validate and import**, review any device queries, then choose **Save and test**.
3. Compare the readings with the device or vendor app as the battery level and charging state change. Enable monitoring once they match.

For example, this [Hollyland LARK A2 profile](https://github.com/BigTiger12688/BatteryHub/discussions/1) tracks a single microphone. Even with the same model name, different receivers or firmware can require different profiles.

### Create a profile for an unlisted device

If your USB device or receiver reports battery data, select it in **Custom devices** and choose **Auto-detect → Copy prompt**. Keep BatteryHub open and give the prompt to an AI client that can run commands on your PC. It can capture traffic from the vendor app, identify battery fields, build a candidate profile and check it against live readings.

> [!TIP]
> Setting up a custom device can be complex and requires capturing data exchanged with the device. We recommend starting with AI assistance.

[Capture device reports with AI](docs/custom-devices.en.md#let-ai-capture-device-reports) · [Configure fields manually](docs/custom-devices.en.md#choose-parts-for-a-real-device) · [What if the vendor app shows no battery level?](docs/help.en.md#no-battery-level-in-the-manufacturers-app)

You can also select **Request device support**. Review the model and interface details before opening the GitHub draft. When you receive a profile, return to this window and select **Try a proposed profile** to test it on your device.

<p align="center">
  <a href="docs/screenshots-en/custom-devices.png"><img src="docs/screenshots-en/custom-devices.png" width="49%" alt="Custom devices with auto-detection, profile import and support requests"></a>
  <a href="docs/screenshots-en/device-request-dark.png"><img src="docs/screenshots-en/device-request-dark.png" width="49%" alt="Review the detected model, VID:PID and HID interfaces before requesting support"></a>
</p>

### Share a profile you’ve tested

Open **Device library → My rules** and remove personal names and private device identifiers. Select **Share** to copy a single profile and open a GitHub draft. Press **Ctrl+V** in the attachment field or drag in the exported JSON file. Mention the parts and firmware you tested, then publish.

[Share your profile →](https://github.com/BigTiger12688/BatteryHub/discussions/new?category=show-and-tell) · [Import and sharing guide](docs/custom-devices.en.md#community-profiles)

### Build your own · Keyboard and mouse / Four microphones

Under **Custom devices → Build your own**, add **one to eight parts** to a receiver. Name and reorder them, then configure battery and status fields for each one. BatteryHub can combine separate reports for charge level and charging state. The tray shows the lowest valid reading among online parts.

<p align="center">
  <a href="docs/screenshots-en/custom.png"><img src="docs/screenshots-en/custom.png" width="49%" alt="Light mode with Other selected and separate batteries named Keyboard and Mouse" title="Build your own · Keyboard and mouse"></a>
  <a href="docs/screenshots-en/custom-dark.png"><img src="docs/screenshots-en/custom-dark.png" width="49%" alt="Dark mode with battery levels for four wireless microphones, TX1 through TX4" title="Build your own · Four wireless microphones"></a>
</p>

Explore the [keyboard and mouse example](docs/custom-device.multi-report.json) or the [LARK A2 PC receiver profile](docs/custom-device.lark-a2.json). Importing a profile and replaying samples send no commands to the device. Review any queries before testing on hardware.

## 🔍 Battery analysis, adaptive learning and smart calibration

**How can a mouse jump from 65% to 70% without charging?** Look at the 06:00:35 sample below. The mouse kept reporting 65%, but its voltage briefly rose from 3.960 V to 3.980 V. On this model’s calibration curve, that translates to 70%. BatteryHub kept showing **65%**. Five seconds later, the voltage was back to 3.960 V.

| Feature | How it works |
| --- | --- |
| 🧠 **Adaptive learning** | BatteryHub learns how often each battery reports, how much the reading usually changes and how fast it charges or drains. It keeps these patterns on your PC, tracking each earbud separately when both report their levels. |
| 🎯 **Smart calibration** | When a matching curve and a valid voltage reading are available, BatteryHub can estimate the charge from voltage. It checks fresh samples before accepting a rebound and gives direct low readings priority. |
| 🔍 **Battery analysis** | Compare the raw level, voltage estimate and displayed percentage side by side. Select a sample to see the voltage, charging status and why BatteryHub chose that reading. |
| ⏳ **[Estimated runtime](#-alerts-and-battery-life)** | Check remaining time on the Dashboard and in the tray panel. Battery history can also estimate full-charge runtime or when you usually recharge. |

<p align="center">
  <a href="docs/screenshots-en/analysis.png"><img src="docs/screenshots-en/analysis.png" width="49%" alt="Battery analysis in light mode showing a raw level of 65%, a voltage estimate of 70%, a displayed level of 65% and learned patterns"></a>
  <a href="docs/screenshots-en/analysis-log-dark.png"><img src="docs/screenshots-en/analysis-log-dark.png" width="49%" alt="Sample log in dark mode showing voltage rising to 3980 mV at 06:00:35 and returning to 3960 mV five seconds later"></a>
</p>

The screenshots illustrate a voltage rebound from a [replay test](src/battery/smoothing_tests.rs). While charging, BatteryHub never adds percentage points just because time has passed. Even at 100%, it checks whether charging has actually stopped.

**Check your own readings**　Right-click a device card and choose **Battery analysis → Sample log**. Filter the log to show only changes or export your samples as CSV.

[Why does the level differ from the manufacturer’s app?](docs/faq.en.md#why-does-the-battery-level-differ-from-the-manufacturers-app) · [Why does the level rise without charging?](docs/faq.en.md#why-does-the-battery-level-go-up-when-im-not-charging)

## 🖥️ Which device needs charging?

<p align="center">
  <a href="docs/screenshots-en/dashboard.png"><img src="docs/screenshots-en/dashboard.png" width="49%" alt="Light dashboard with six devices"></a>
  <a href="docs/screenshots-en/dashboard-dark.png"><img src="docs/screenshots-en/dashboard-dark.png" width="49%" alt="Dark dashboard with one microphone at 96% and the other offline"></a>
</p>

In the tray example below, both microphones are online. TX1 has **18%** left and TX2 has **96%**. The icon reflects the lower reading. Hover to see which one needs charging first.

<p align="center">
  <a href="docs/screenshots-en/hover.png"><img src="docs/screenshots-en/hover.png" width="40%" alt="Tray list with separate earbud and microphone readings"></a>
  <a href="docs/screenshots-en/hover-dark.png"><img src="docs/screenshots-en/hover-dark.png" width="40%" alt="Dark tray list showing offline devices last"></a>
</p>

### Reading the tray icon

The default classic icon changes with the battery level. The five states below are normal, low, critical, almost empty and no reading. Each group pairs an enlarged view with a 16-pixel icon.

![Five battery icon states on light and dark taskbars](docs/screenshots-en/tray.png)

In **Settings → Tray**, choose **Tray icons** for icon count and style, **Taskbar and displays** to design and position taskbar icons, or **Visibility** to manage hover, pinning and icon visibility.

In **Device settings**, click **Configure device** and select **Tray only**, **Taskbar only**, **Both** or **Use defaults** beside each device. Changes apply immediately. For example, set your mouse and keyboard to Taskbar only, drag the keyboard to your second display's taskbar and choose Tray only for your microphone.

- Open **Tray appearance** or **Taskbar appearance**, then choose **Design tray icon** or **Design taskbar icon**. Drag in a device symbol, reading, progress bar, text or picture. Resize layers with their corner handles and edit colors and fonts independently. PNG, JPEG and WebP imports store only resized pixels. Resetting one design preserves the other design and the position. If you started from device details, choose **Apply to details**, then save the device.
- In **Position and size**, the map under **Taskbar position** follows your display layout. Click a screen to use its taskbar. Drag onto the strip to dock or into the screen to float. Nudge with the arrow keys, hold Shift for larger steps or press Esc to cancel a drag. You can set a position while a device is asleep.
- **Taskbar** icons move independently. Drop an icon in a free taskbar area to dock it or on the desktop to float it. Click for device details, or right-click for its icon settings and display selector. BatteryHub avoids detected controls without moving shell buttons. When a taskbar is unavailable, full or refuses embedding, the icon floats temporarily. Disconnecting a display temporarily moves its devices to the primary display.
- **Single icon** combines all tray devices and shows the lowest available charge. Pick a preferred **Battery source** to display it whenever its reading is available. Hover to see the list or click for the overview. Use **Design combined icon** to edit its canvas.
- **One per device** gives each tray device its own reading and hover details. To change just the keyboard, click its icon in the settings panel or select it by name under **Choose a device**. Switch devices under **Editing**. **Design shared style** applies only to devices using that style. Switching to a single icon preserves these designs.
- **Show device icons outside overflow** is on by default. If Windows keeps any BatteryHub icons in the overflow menu, drag them into the notification area. If all devices leave the tray, one entry remains for the application menu.
- **Disconnected and sleeping devices** keep their icons by default. Set each state in **Visibility** or override either setting under **Sleep and offline** for an individual device. The original placement returns when it reconnects or wakes.

### Customize one device card

1. Right-click a Dashboard card and choose **Design this card**. You can also open **Settings → Card designer**, choose **Dashboard**, **Tray popup** or **Hover details**, then **Specific device**. In **All devices**, the selected device supplies sample readings for your shared design.
2. Drag a segmented battery ring onto a mouse card or a history chart onto a headset card. Clicking an element looks for free space. Drag a corner to resize a layer. On a **Cells** layer, choose **Split by component** to position each earbud, the case or each microphone independently.
3. Click an empty area of the canvas and choose **Shape → Image outline**. Select a PNG, WebP, JPEG or SVG file to shape the card while keeping its colors. Choose **Use image as background** to show the original picture or **Upload background image** to fill the outline with a different picture.
4. In **Hover details**, move or delete the title, buttons, connection type, battery information, low alert and update time. Choose **Card only** to remove the title and all controls. Drag the bottom right handle or enter a width and height to resize the whole popup. Enable hover and unpin the panel to see it on the device's own icon.
5. Switching devices, tabs or pages retains drafts and undo history for the current session. Choose **Apply designs** or press Ctrl + S to save all edits. To remove one override, select its device and view, choose **Use shared**, then apply.

### Reusing designs, alert sounds and game mode

**Copy from…** can start from a built-in or shared design, another device or a single condition. New battery ranges and states start with the default design. Try adding a 0–15% range for the keyboard and changing the reading’s color. To reuse the whole set, choose **Include all conditions** on the destination’s default design. Cards can be copied between Dashboard, Tray popup and Hover details. Icons can be copied between the tray and taskbar. The destination keeps its readings, display and alert settings.

Use **Export style** to share tray, taskbar and card designs. Card styles include the original images you selected, even a temporarily hidden background. Before sharing, check these images and any metadata they contain.

**Settings → Themes** remembers one light and one dark palette. Each mode offers 25 palettes. The collection includes [28 Ferloom palettes](https://ferloom.lol/batteryhub/), 12 additional palettes and 10 pixel art themes with individual sprites. Use **Interface motion** to follow Windows, reduce motion or disable it. USB capture stays black and green.

**Settings → Alert sounds** provides separate default sounds and volume controls for normal and game modes. Each device can be muted, use one of six built-in sounds or use **Import and use** to assign a file. BatteryHub keeps a complete copy in `%LOCALAPPDATA%\BatteryHub-Rust\sounds` so you can move the original file.

**Game mode** is in the sidebar, just below **Dashboard**. It is off by default. Automatic mode also detects full-screen videos. BatteryHub stops all pop-ups, hover details and automatic update checks during a game. A small strip at the screen edge signals low batteries. You can enable in-game sounds or a click-through overlay, choose a shortcut and monitor, reduce polling and check battery changes for the session. The desktop layout returns afterwards and at most one pending alert is shown, the most urgent one that still applies.

## 🚀 Getting started

Install from Microsoft Store or choose the installer or portable ZIP from [GitHub Releases](https://github.com/BigTiger12688/BatteryHub/releases/latest). You only need one.

| Download | How to use it |
| --- | --- |
| 🛍️ [Microsoft Store](https://apps.microsoft.com/detail/9nznk4hhv1z3?hl=en-US) | Select **Get** or **Install**. Microsoft Store manages app updates. |
| 📦 [Installer · EXE](https://bigtiger12688.github.io/BatteryHub/en/download.html#installer) | Select the file ending in `-Setup.exe`. Run it and open BatteryHub from the Start menu. |
| 🗂️ [Portable · ZIP](https://bigtiger12688.github.io/BatteryHub/en/download.html#portable) | Download the `.zip` file, extract it to its own folder and keep the `device-library` folder alongside `BatteryHub.exe`. |

1. Connect your Bluetooth device in Windows or plug in its 2.4 GHz receiver.
2. Launch BatteryHub, wake the device and press `F5` to refresh.
3. Close the window to keep monitoring in the tray. To quit, right-click the tray icon and select **Exit**.

If Windows is missing the [WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/), install the Evergreen Runtime.

### ⚙️ Monitoring and updates

Open **Settings → Monitoring and alerts** to adjust polling, notifications and local history. Under **Updates**, you can check the app and the device library separately.

<p align="center">
  <a href="docs/screenshots-en/monitoring.png"><img src="docs/screenshots-en/monitoring.png" width="49%" alt="Polling, notification and local history settings"></a>
  <a href="docs/screenshots-en/updates-dark.png"><img src="docs/screenshots-en/updates-dark.png" width="49%" alt="Separate controls for app and device library updates"></a>
</p>

## 🔎 How do I check compatibility?

The model index lists **[82 brands and 547 models and variants →](docs/devices.en.md)**. Standard protocols can also work with devices outside the index. Connect your device, wake it and press `F5`. If the Dashboard shows the right battery level, you’re ready.

| Connection | How to check the battery |
| --- | --- |
| 🔵 Bluetooth | Pair and connect in Windows. Devices that report standard battery levels often work automatically. |
| 📡 2.4 GHz receiver | Plug in the receiver and select its wireless mode. BatteryHub matches your receiver against the device library. |
| 🔌 Unrecognized USB device | Open [Custom devices](docs/custom-devices.en.md), look for the battery level in readable HID reports and verify it before saving. |

Readings can vary with the receiver, firmware and connection mode. [Check the connection requirements →](src/hid/README.en.md)

**[AirPods and Beats](docs/help.en.md#airpods-and-beats-battery-levels)** can report in 10% steps over Bluetooth. With a compatible AAP bridge installed and valid notifications, BatteryHub can display 1% steps. Broadcast readings remain available if the bridge is busy or missing.

## 📊 Alerts and battery life

**Warn me at 30% for my mouse and 10% for my keyboard.** Select a device card to change its thresholds. Use **Settings → Low battery alert** to see tray icons and try notifications for all three levels.

<p align="center">
  <a href="docs/screenshots-en/levels.png"><img src="docs/screenshots-en/levels.png" width="49%" alt="Three battery thresholds and the tray icon"></a>
  <a href="docs/screenshots-en/levels-dark.png"><img src="docs/screenshots-en/levels-dark.png" width="49%" alt="Low battery settings in dark mode"></a>
</p>

**Will 40% last through the workday?** BatteryHub compares recent drain with previous charge cycles. If the battery only reports a few large jumps, you’ll see “Not enough samples” until it has enough evidence.

Turn on **Record battery history** in **Settings → Monitoring and alerts → Local history**. Open **Battery history** to compare remaining time with full-charge runtime. If a device repeatedly disconnects before reaching 0%, you can see the measured time from a full charge to disconnection. If you normally recharge early, BatteryHub can learn the time to your next charge from partial discharges. Check past prediction errors in **Battery analysis**. [How estimates work](docs/faq.en.md#why-are-there-gaps-in-history-and-no-runtime-estimate)

Even if your keyboard lasts months between charges, BatteryHub keeps learning across months. Once verified against later readings, a short-term drain range can appear before your first recharge.

Switch between 24 hours, 7 days and 30 days to review charging sessions or add a second device to compare discharge curves.

<p align="center">
  <a href="docs/screenshots-en/history.png"><img src="docs/screenshots-en/history.png" width="49%" alt="24-hour discharge curve and charging sessions"></a>
  <a href="docs/screenshots-en/history-dark.png"><img src="docs/screenshots-en/history-dark.png" width="49%" alt="Dark battery history and estimated runtime"></a>
</p>

### Desktop notifications

See which device needs charging and get a reminder when it reaches full charge. Click the card to open device details. Cards follow the light or dark theme of the app.

![Low battery and full charge cards in light and dark themes](docs/screenshots-en/notifications.png)

In Settings → Low battery alert, choose a threshold or Fully charged, then click the monitor icon to send a sample notification. [Notification settings](docs/help.en.md#low-battery-and-full-charge-notifications)

## 📚 Guides and support

| Topic | Links |
| --- | --- |
| 📖 Using BatteryHub | [User guide](docs/help.en.md) · [FAQ](docs/help.en.md#frequently-asked-questions) · [Troubleshooting](docs/faq.en.md) |
| 🌐 Languages | [简体中文](docs/help.md) · [繁體中文](docs/help.zh-TW.md) · [Language packs](src/lang/README.en.md) |
| 🧰 Device profiles | [Custom devices](docs/custom-devices.en.md) · [Feature example](docs/custom-device.example.json) · [Input example](docs/custom-device.input.json) · [Client skill](skills/batteryhub/SKILL.en.md) |
| 🛠️ Development | [Build, CLI and diagnostics](docs/development.en.md) · [Local data and privacy](docs/development.en.md#local-data-and-privacy) · [Updates](docs/update.en.md) |
| 💬 Feedback | [Device requests](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request) · [Report a problem](https://github.com/BigTiger12688/BatteryHub/issues) · [BigTiger](https://ibigtiger.com/) |

<p align="center">
  <a href="docs/screenshots-en/help.png"><img src="docs/screenshots-en/help.png" width="49%" alt="Offline help with search and frequently asked questions"></a>
  <a href="docs/screenshots-en/author-dark.png"><img src="docs/screenshots-en/author-dark.png" width="49%" alt="About the author, the story behind BatteryHub and contact links"></a>
</p>

## ⭐ Support BatteryHub

If BatteryHub saves you a trip to a vendor app, give it a **Star** on [GitHub](https://github.com/BigTiger12688/BatteryHub) to help others find it.

You can [donate to BatteryHub](https://bigtiger12688.github.io/BatteryHub/sponsor/?lang=en) with Ko-fi, WeChat or Alipay. Your support gives me more time to fix inaccurate battery readings, improve low-battery alerts, and add support for more wireless devices. Donations are optional and every feature is free.

### Recommend BatteryHub to a friend or community

<p align="center" class="share-links">
  <strong>Finding BatteryHub useful? Help us spread the word by sharing it with a friend!</strong><br>
  <a href="https://twitter.com/intent/tweet?text=Before%20your%20next%20call%2C%20check%20which%20needs%20charging%20first%3A%20your%20headset%2C%20mouse%20or%20keyboard.%20BatteryHub%20shows%20Bluetooth%20and%202.4%20GHz%20battery%20levels%20in%20the%20Windows%20tray.%20Free%20and%20open%20source%2C%20with%20500%2B%20models%20and%20variants%20plus%20custom%20profiles.&amp;url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="Share on X · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/X-171717?style=flat&amp;logo=x&amp;logoColor=white" alt="Share on X"></a>
  <a href="https://www.threads.com/intent/post?text=Which%20needs%20charging%20first%2C%20your%20mouse%2C%20keyboard%20or%20headset%3F%20BatteryHub%20puts%20battery%20levels%20in%20the%20Windows%20tray%20and%20lets%20you%20add%20custom%20devices.%20https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="Share on Threads · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Threads-252525?style=flat&amp;logo=threads&amp;logoColor=white" alt="Share on Threads"></a>
  <a href="https://www.facebook.com/sharer/sharer.php?u=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="Share on Facebook · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Facebook-1764CB?style=flat&amp;logo=facebook&amp;logoColor=white" alt="Share on Facebook"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/instagram.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Instagram · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Instagram-C12C67?style=flat&amp;logo=instagram&amp;logoColor=white" alt="Prepare a draft for Instagram"></a>
  <a href="https://www.linkedin.com/sharing/share-offsite/?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="Share on LinkedIn · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/LinkedIn-0A66C2?style=flat" alt="Share on LinkedIn"></a>
  <a href="https://bsky.app/intent/compose?text=Before%20your%20next%20call%2C%20check%20which%20needs%20charging%20first%3A%20your%20headset%2C%20mouse%20or%20keyboard.%20BatteryHub%20shows%20Bluetooth%20and%202.4%20GHz%20battery%20levels%20in%20the%20Windows%20tray.%20Free%20and%20open%20source%2C%20with%20500%2B%20models%20and%20variants%20plus%20custom%20profiles.%20https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="Share on Bluesky · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Bluesky-0866CE?style=flat&amp;logo=bluesky&amp;logoColor=white" alt="Share on Bluesky"></a>
  <a href="https://www.pinterest.com/pin/create/button/?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;media=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.png&amp;description=Check%20wireless%20battery%20levels%20in%20one%20Windows%20tray%20icon%20with%20BatteryHub.%20Add%20custom%20devices%20and%20share%20profiles." target="_blank" rel="noopener noreferrer" title="Share on Pinterest · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Pinterest-BD0023?style=flat&amp;logo=pinterest&amp;logoColor=white" alt="Share on Pinterest"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/youtube.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for YouTube · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/YouTube-CA0013?style=flat&amp;logo=youtube&amp;logoColor=white" alt="Prepare a draft for YouTube"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/tiktok.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for TikTok · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/TikTok-252525?style=flat&amp;logo=tiktok&amp;logoColor=white" alt="Prepare a draft for TikTok"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/discord.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Discord · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Discord-545BE0?style=flat&amp;logo=discord&amp;logoColor=white" alt="Prepare a draft for Discord"></a>
  <br>
  <a href="https://api.whatsapp.com/send?text=Before%20your%20next%20call%2C%20check%20which%20needs%20charging%20first%3A%20your%20headset%2C%20mouse%20or%20keyboard.%20BatteryHub%20shows%20Bluetooth%20and%202.4%20GHz%20battery%20levels%20in%20the%20Windows%20tray.%20Free%20and%20open%20source%2C%20with%20500%2B%20models%20and%20variants%20plus%20custom%20profiles.%20https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="Share on WhatsApp · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/WhatsApp-087D57?style=flat&amp;logo=whatsapp&amp;logoColor=white" alt="Share on WhatsApp"></a>
  <a href="https://social-plugins.line.me/lineit/share?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;text=Check%20wireless%20battery%20levels%20in%20one%20Windows%20tray%20icon%20with%20BatteryHub.%20Add%20custom%20devices%20and%20share%20profiles." target="_blank" rel="noopener noreferrer" title="Share on LINE · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/LINE-008A45?style=flat&amp;logo=line&amp;logoColor=white" alt="Share on LINE"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/slack.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Slack · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Slack-571A58?style=flat" alt="Prepare a draft for Slack"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/messenger.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Messenger · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Messenger-1F60DE?style=flat&amp;logo=messenger&amp;logoColor=white" alt="Prepare a draft for Messenger"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/signal.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Signal · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Signal-3455BA?style=flat&amp;logo=signal&amp;logoColor=white" alt="Prepare a draft for Signal"></a>
  <a href="https://www.snapchat.com/share?link=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray" target="_blank" rel="noopener noreferrer" title="Share on Snapchat · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Snapchat-252525?style=flat&amp;logo=snapchat&amp;logoColor=white" alt="Share on Snapchat"></a>
  <a href="https://teams.microsoft.com/share?href=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;msgText=BatteryHub%20monitors%20wireless%20battery%20levels%20in%20the%20Windows%20tray" target="_blank" rel="noopener noreferrer" title="Share on Teams · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Teams-5456A4?style=flat" alt="Share on Teams"></a>
  <a href="https://vk.com/share.php?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;title=BatteryHub%20monitors%20wireless%20battery%20levels%20in%20the%20Windows%20tray&amp;image=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.png" target="_blank" rel="noopener noreferrer" title="Share on VK · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/VK-1268CF?style=flat&amp;logo=vk&amp;logoColor=white" alt="Share on VK"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/wechat.html" target="_blank" rel="noopener noreferrer" title="Share on WeChat · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/WeChat-078C4D?style=flat&amp;logo=wechat&amp;logoColor=white" alt="Share on WeChat"></a>
  <a href="https://connect.qq.com/widget/shareqq/index.html?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;title=BatteryHub%20monitors%20wireless%20battery%20levels%20in%20the%20Windows%20tray&amp;summary=Check%20wireless%20battery%20levels%20in%20one%20Windows%20tray%20icon%20with%20BatteryHub.%20Add%20custom%20devices%20and%20share%20profiles.&amp;pics=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.png" target="_blank" rel="noopener noreferrer" title="Share on QQ · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/QQ-0982C6?style=flat&amp;logo=qq&amp;logoColor=white" alt="Share on QQ"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/rednote.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Rednote · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Rednote-DC1645?style=flat&amp;logo=xiaohongshu&amp;logoColor=white" alt="Prepare a draft for Rednote"></a>
  <br>
  <a href="https://www.reddit.com/submit?type=LINK&amp;url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;link=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;title=BatteryHub%20shows%20Bluetooth%20and%202.4%20GHz%20battery%20levels%20in%20one%20Windows%20tray%20icon%20and%20lets%20you%20add%20profiles%20for%20unlisted%20devices" target="_blank" rel="noopener noreferrer" title="Share on Reddit · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Reddit-E44300?style=flat&amp;logo=reddit&amp;logoColor=white" alt="Share on Reddit"></a>
  <a href="https://news.ycombinator.com/submitlink?u=https%3A%2F%2Fgithub.com%2FBigTiger12688%2FBatteryHub&amp;t=BatteryHub%20%E2%80%93%20A%20Windows%20tray%20battery%20monitor%20with%20custom%20USB%20HID%20profiles" target="_blank" rel="noopener noreferrer" title="Share on Hacker News · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Hacker%20News-CE5400?style=flat&amp;logo=ycombinator&amp;logoColor=white" alt="Share on Hacker News"></a>
  <a href="https://dev.to/new?prefill=---%0Atitle%3A%20BatteryHub%20monitors%20Bluetooth%20and%202.4%20GHz%20batteries%20in%20the%20Windows%20tray%0Apublished%3A%20false%0Atags%3A%20opensource%2C%20windows%2C%20rust%0A---%0A%0AWhich%20needs%20charging%20first%2C%20your%20mouse%2C%20keyboard%20or%20headset%3F%20BatteryHub%20puts%20battery%20levels%20in%20the%20Windows%20tray%20and%20lets%20you%20add%20custom%20devices.%0A%0AOne%20custom%20profile%20can%20map%20separate%20readings%20for%20the%20left%20earbud%2C%20right%20earbud%20and%20case.%20Profiles%20can%20be%20exported%20and%20shared%20with%20other%20owners%20of%20the%20same%20hardware.%0A%0A%21%5BBatteryHub%5D%28https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.png%29%0A%0A%5BGitHub%5D%28https%3A%2F%2Fgithub.com%2FBigTiger12688%2FBatteryHub%29" target="_blank" rel="noopener noreferrer" title="Share on DEV · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/DEV-171717?style=flat&amp;logo=devdotto&amp;logoColor=white" alt="Share on DEV"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/medium.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Medium · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Medium-171717?style=flat&amp;logo=medium&amp;logoColor=white" alt="Prepare a draft for Medium"></a>
  <a href="https://www.tumblr.com/widgets/share/tool?canonicalUrl=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;title=BatteryHub%20monitors%20wireless%20battery%20levels%20in%20the%20Windows%20tray&amp;caption=Check%20wireless%20battery%20levels%20in%20one%20Windows%20tray%20icon%20with%20BatteryHub.%20Add%20custom%20devices%20and%20share%20profiles." target="_blank" rel="noopener noreferrer" title="Share on Tumblr · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Tumblr-34465D?style=flat&amp;logo=tumblr&amp;logoColor=white" alt="Share on Tumblr"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/juejin.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Juejin · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Juejin-1967E4?style=flat&amp;logo=juejin&amp;logoColor=white" alt="Prepare a draft for Juejin"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/csdn.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for CSDN · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/CSDN-C53927?style=flat" alt="Prepare a draft for CSDN"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/dingtalk.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for DingTalk · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/DingTalk-126ADB?style=flat&amp;logo=dingtalk&amp;logoColor=white" alt="Prepare a draft for DingTalk"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/feishu.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Feishu · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Feishu-3567CC?style=flat" alt="Prepare a draft for Feishu"></a>
  <a href="https://share.naver.com/web/shareView?url=https%253A%252F%252Fbigtiger12688.github.io%252FBatteryHub%252Fen%252F%253Fshare%253Dtray&amp;title=BatteryHub%20monitors%20wireless%20battery%20levels%20in%20the%20Windows%20tray" target="_blank" rel="noopener noreferrer" title="Share on NAVER · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/NAVER-008539?style=flat&amp;logo=naver&amp;logoColor=white" alt="Share on NAVER"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/zhihu.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Zhihu · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Zhihu-146FE5?style=flat&amp;logo=zhihu&amp;logoColor=white" alt="Prepare a draft for Zhihu"></a>
  <br>
  <a href="https://t.me/share/url?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;text=Before%20your%20next%20call%2C%20check%20which%20needs%20charging%20first%3A%20your%20headset%2C%20mouse%20or%20keyboard.%20BatteryHub%20shows%20Bluetooth%20and%202.4%20GHz%20battery%20levels%20in%20the%20Windows%20tray.%20Free%20and%20open%20source%2C%20with%20500%2B%20models%20and%20variants%20plus%20custom%20profiles." target="_blank" rel="noopener noreferrer" title="Share on Telegram · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Telegram-007AA9?style=flat&amp;logo=telegram&amp;logoColor=white" alt="Share on Telegram"></a>
  <a href="https://service.weibo.com/share/share.php?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;title=Check%20wireless%20battery%20levels%20in%20the%20Windows%20tray%20with%20BatteryHub.&amp;pic=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.png" target="_blank" rel="noopener noreferrer" title="Share on Weibo · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Weibo-C52A25?style=flat&amp;logo=sinaweibo&amp;logoColor=white" alt="Share on Weibo"></a>
  <a href="https://sns.qzone.qq.com/cgi-bin/qzshare/cgi_qzshare_onekey?url=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;title=BatteryHub%20monitors%20wireless%20battery%20levels%20in%20the%20Windows%20tray&amp;summary=Check%20wireless%20battery%20levels%20in%20one%20Windows%20tray%20icon%20with%20BatteryHub.%20Add%20custom%20devices%20and%20share%20profiles.&amp;pics=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.png" target="_blank" rel="noopener noreferrer" title="Share on Qzone · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Qzone-BC7900?style=flat&amp;logo=qzone&amp;logoColor=white" alt="Share on Qzone"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/bilibili.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Bilibili · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Bilibili-DA477B?style=flat&amp;logo=bilibili&amp;logoColor=white" alt="Prepare a draft for Bilibili"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/tieba.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Baidu Tieba · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Baidu%20Tieba-214EDB?style=flat&amp;logo=baidu&amp;logoColor=white" alt="Prepare a draft for Baidu Tieba"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/douyin.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Douyin · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Douyin-212121?style=flat&amp;logo=tiktok&amp;logoColor=white" alt="Prepare a draft for Douyin"></a>
  <a href="https://www.douban.com/share/service?href=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fen%2F%3Fshare%3Dtray&amp;name=BatteryHub%20monitors%20wireless%20battery%20levels%20in%20the%20Windows%20tray&amp;text=Check%20wireless%20battery%20levels%20in%20one%20Windows%20tray%20icon%20with%20BatteryHub.%20Add%20custom%20devices%20and%20share%20profiles.&amp;image=https%3A%2F%2Fbigtiger12688.github.io%2FBatteryHub%2Fdocs%2Fsocial.png" target="_blank" rel="noopener noreferrer" title="Share on Douban · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Douban-187739?style=flat&amp;logo=douban&amp;logoColor=white" alt="Share on Douban"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/kuaishou.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Kuaishou · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Kuaishou-DB460E?style=flat" alt="Prepare a draft for Kuaishou"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/toutiao.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Toutiao · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Toutiao-D83132?style=flat" alt="Prepare a draft for Toutiao"></a>
  <a href="https://bigtiger12688.github.io/BatteryHub/en/share/baijiahao.html" target="_blank" rel="noopener noreferrer" title="Prepare a draft for Baijiahao · Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Baijiahao-2256D7?style=flat&amp;logo=baidu&amp;logoColor=white" alt="Prepare a draft for Baijiahao"></a>
</p>

<!-- github-badges:start -->

### Project activity, build status and tech stack

<p align="center">
  <a href="docs/devices.en.md" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/models%20%26%20variants-500%2B-087e65?style=flat&amp;logo=bluetooth&amp;logoColor=white" alt="models & variants · 500+"></a>
  <a href="docs/custom-devices.en.md" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/custom%20profiles-JSON-087e65?style=flat&amp;logo=json&amp;logoColor=white" alt="custom profiles · JSON"></a>
  <a href="docs/ai.en.md" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/AI%20client-setup-087e65?style=flat&amp;logo=dependabot&amp;logoColor=white" alt="AI client · setup"></a>
  <a href="src/lang/README.en.md" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/languages-26-087e65?style=flat&amp;logo=googletranslate&amp;logoColor=white" alt="languages · 26"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/community-profiles-087e65?style=flat&amp;logo=github&amp;logoColor=white" alt="community · profiles"></a><br>
  <a href="https://github.com/BigTiger12688/BatteryHub/commits/main/" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/last-commit/BigTiger12688/BatteryHub?style=flat&amp;label=last%20commit&amp;logo=git&amp;logoColor=white&amp;color=7057c5" alt="Most recent commit"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/forks" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/forks/BigTiger12688/BatteryHub?style=flat&amp;label=Forks&amp;logo=github&amp;logoColor=white&amp;color=475569" alt="GitHub Forks"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/watchers" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/watchers/BigTiger12688/BatteryHub?style=flat&amp;label=Watchers&amp;logo=github&amp;logoColor=white&amp;color=475569" alt="GitHub Watchers"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/issues" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/issues/BigTiger12688/BatteryHub?style=flat&amp;label=Issues&amp;logo=github&amp;logoColor=white&amp;color=7057c5" alt="Open issues"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/pulls" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/issues-pr/BigTiger12688/BatteryHub?style=flat&amp;label=PRs&amp;logo=github&amp;logoColor=white&amp;color=7057c5" alt="Open pull requests"></a><br>
  <a href="https://github.com/BigTiger12688/BatteryHub/actions/workflows/build.yml" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/actions/workflow/status/BigTiger12688/BatteryHub/build.yml?style=flat&amp;label=Windows%20CI&amp;logo=githubactions&amp;logoColor=white&amp;branch=main" alt="Windows CI"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/actions/workflows/device-requests.yml" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/actions/workflow/status/BigTiger12688/BatteryHub/device-requests.yml?style=flat&amp;label=triage&amp;logo=githubactions&amp;logoColor=white&amp;branch=main" alt="triage"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/actions/workflows/docs.yml" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/actions/workflow/status/BigTiger12688/BatteryHub/docs.yml?style=flat&amp;label=docs&amp;logo=githubactions&amp;logoColor=white&amp;branch=main" alt="docs"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/graphs/commit-activity" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/commit-activity/m/BigTiger12688/BatteryHub?style=flat&amp;label=commits&amp;logo=git&amp;logoColor=white&amp;color=2563eb" alt="Commit activity"></a>
  <a href="https://github.com/BigTiger12688/BatteryHub/graphs/contributors" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/github/contributors/BigTiger12688/BatteryHub?style=flat&amp;label=contributors&amp;logo=github&amp;logoColor=white&amp;color=475569" alt="Contributors"></a><br>
  <a href="Cargo.toml" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Rust-292929?style=flat&amp;logo=rust&amp;logoColor=white" alt="Rust"></a>
  <a href="Cargo.toml" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Tauri-087e92?style=flat&amp;logo=tauri&amp;logoColor=white" alt="Tauri"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/React-166087?style=flat&amp;logo=react&amp;logoColor=white" alt="React"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/TypeScript-3178c6?style=flat&amp;logo=typescript&amp;logoColor=white" alt="TypeScript"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Vite-6545ba?style=flat&amp;logo=vite&amp;logoColor=white" alt="Vite"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/HeroUI-242424?style=flat&amp;logo=heroui&amp;logoColor=white" alt="HeroUI"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Tailwind%20CSS-087e92?style=flat&amp;logo=tailwindcss&amp;logoColor=white" alt="Tailwind CSS"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Lucide-b93838?style=flat&amp;logo=lucide&amp;logoColor=white" alt="Lucide"></a>
  <a href="frontend/package.json" target="_blank" rel="noopener noreferrer" title="Ctrl-click or middle-click to open in a new tab"><img src="https://img.shields.io/badge/Motion-292929?style=flat" alt="Motion"></a>
</p>

<!-- github-badges:end -->

<a id="contributors"></a>

## 🙌 Community contributors

<p align="center">Thank you to everyone who helps improve BatteryHub.</p>

<!-- ALL-CONTRIBUTORS-BADGE:START -->
<p align="center">
   <a href="https://github.com/wadezyj" title="wadezyj · 💻"><img src="https://avatars.githubusercontent.com/u/3404985?v=4" width="56" height="56" alt="@wadezyj" /></a>
  <a href="https://github.com/tjsky" title="tjsky · 🐛 🤔"><img src="https://avatars.githubusercontent.com/u/7272911?v=4" width="56" height="56" alt="@tjsky" /></a>
  <a href="https://github.com/krisgfx9" title="krisgfx9 · 💻"><img src="https://avatars.githubusercontent.com/u/85200472?v=4" width="56" height="56" alt="@krisgfx9" /></a>
  <a href="https://github.com/starship2018" title="starship2018 · 🤔"><img src="https://avatars.githubusercontent.com/u/42833383?v=4" width="56" height="56" alt="@starship2018" /></a>
  <a href="https://github.com/execbbbr" title="execbbbr · 🤔"><img src="https://avatars.githubusercontent.com/u/93364843?v=4" width="56" height="56" alt="@execbbbr" /></a>
  <a href="https://github.com/OpenDeernet" title="OpenDeernet · 💻"><img src="https://avatars.githubusercontent.com/u/241758973?v=4" width="56" height="56" alt="@OpenDeernet" /></a>
  <a href="https://github.com/pledgerliu" title="pledgerliu · 🤔"><img src="https://avatars.githubusercontent.com/u/76522153?v=4" width="56" height="56" alt="@pledgerliu" /></a>
  <a href="https://github.com/mengshui111" title="mengshui111 · 🤔"><img src="https://avatars.githubusercontent.com/u/216831302?v=4" width="56" height="56" alt="@mengshui111" /></a>
  <br />
  <a href="https://github.com/WEbokk" title="WEbokk · 🤔"><img src="https://avatars.githubusercontent.com/u/99729605?v=4" width="56" height="56" alt="@WEbokk" /></a>
  <a href="https://github.com/evgen662rzn-dotcom" title="evgen662rzn-dotcom · 🤔"><img src="https://avatars.githubusercontent.com/u/269773010?v=4" width="56" height="56" alt="@evgen662rzn-dotcom" /></a>
  <a href="https://github.com/hmh247147133" title="hmh247147133 · 🤔"><img src="https://avatars.githubusercontent.com/u/65748643?v=4" width="56" height="56" alt="@hmh247147133" /></a>
  <a href="https://github.com/youyouren1988" title="youyouren1988 · 🤔"><img src="https://avatars.githubusercontent.com/u/128798441?v=4" width="56" height="56" alt="@youyouren1988" /></a>
</p>
<!-- ALL-CONTRIBUTORS-BADGE:END -->

<p align="center"><a href="CONTRIBUTORS.md">View all contributors and their contributions →</a></p>

## 📄 License

BatteryHub is maintained by [BigTiger](https://github.com/BigTiger12688).

Drivers, background services, interface, data storage and tests were modified on December 20, 2026. Distributed under the [GPL-3.0-or-later](LICENSE) without warranty.

[Third-party notices](NOTICE.md)
