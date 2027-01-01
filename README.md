<p align="center"><a href="README.zh-CN.md"><img src="docs/switch-zh-CN.svg" width="220" height="52" alt="切换到简体中文"></a></p>

<p align="center"><img src="docs/batteryhub-cover.png" width="100%" alt="BatteryHub · Wireless battery monitor for Windows"></p>
<h1 align="center">BatteryHub</h1>

<p align="center">
  This is an independently maintained Rust port of <a href="https://github.com/krisgfx9/Wireless-Device-Battery-Monitor">BatteryHub</a>, originally created by <a href="https://github.com/krisgfx9">krisgfx9</a> and developed with <a href="https://github.com/krisgfx9/Wireless-Device-Battery-Monitor#credits">community contributors</a>.
</p>

<p align="center">
Monitor Bluetooth devices, 2.4 GHz receivers and your PC battery together on Windows.<br>
<strong>500+ models and variants · 2,900+ editable rules · 26 languages</strong><br>
Missing a model? Import a community profile or build one and share it with other owners.
</p>

> **🎮 Desktop battery overlay disappears when you choose Fullscreen?** BatteryHub Game Bar Widget supports live readings and low-battery warnings in exclusive fullscreen games that allow Xbox Game Bar overlays. [Fullscreen or borderless?](#-keep-low-battery-warnings-at-the-edge-of-the-game) · [Get the widget](https://apps.microsoft.com/detail/9PH2K2WKGSBD)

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

<p align="center"><a href="https://bigtiger12688.github.io/BatteryHub/">🌐 Online docs</a> · <a href="https://bigtiger12688.github.io/BatteryHub/en/badges.html" target="_blank" rel="noopener noreferrer" title="Open the badge directory, where every link opens in a new tab">Badge links ↗</a></p>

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

<!-- intro:start -->
<p align="center"><strong>▶ See BatteryHub in 72 seconds</strong> · <a href="https://bigtiger12688.github.io/BatteryHub/en/?quality=4k#intro">Watch in 4K at 60 fps</a></p>

https://github.com/user-attachments/assets/208effe7-3f70-43ad-a39c-bbf205f6f6c8
<!-- intro:end -->

[📚 Tutorials](docs/guides/index.en.md) · [📘 Wiki](https://github.com/BigTiger12688/BatteryHub/wiki) · [📋 Device requests & fixes](https://github.com/users/BigTiger12688/projects/3) · [🔎 Find a device](docs/devices.en.md) · [💡 FAQ](docs/faq.en.md)

![Windows taskbar showing a charging headset at 58%, K8 keyboard at 18%, mouse at 86%, microphone at 63%, headphones at 100%, Q10 keyboard at 74% and mouse at 85%](docs/social-taskbar.png)

Show **one taskbar icon per device**, or choose **Single icon** in the system tray and hover over it to see all your battery levels.

![Snow theme hover previews showing all seven devices on the left and separate earbud and case readings with a 24-hour battery chart on the right](docs/social-hover.png)

[🖥️ Set up taskbar mode](docs/guides/taskbar-battery.en.md) · [🍃 How BatteryHub reduces idle polling](#-reduce-polling-and-inspect-device-traffic)

![Tray popup with component readings](docs/social.png)

![Device dashboard](docs/social-main.png)

<div align="center">

| 🧩 Devices & rules | 🔋 Battery | 🖥️ Desktop & games | 🔔 Alerts & setup | 🧰 Tools & help |
| :---: | :---: | :---: | :---: | :---: |
| [🗃️ Device library](#-find-a-profile-or-build-your-own) | [📊 Dashboard](#-every-battery-on-one-dashboard) | [🏝️ Dynamic Island](#️-dynamic-island-brings-changes-into-view) | [🪫 Low battery](#-set-alert-levels-and-charge-targets) | [✅ Compatibility](#-how-do-i-check-compatibility) |
| [➕ Custom rules](#-find-a-profile-or-build-your-own) | [🎧 Components](#-every-battery-on-one-dashboard) | [🎮 Game mode](#-keep-low-battery-warnings-at-the-edge-of-the-game) | [⚡ Full charge](#-set-alert-levels-and-charge-targets) | [🔬 Detection](#-diagnose-detection-problems) |
| [🤝 Profile sharing](#-share-the-work-with-owners-of-the-same-device) | [💻 PC battery](#-include-your-windows-pcs-own-battery) | [🕹️ Game overlay](#-keep-low-battery-warnings-at-the-edge-of-the-game) | [🎯 Charge targets](#-set-alert-levels-and-charge-targets) | [🙋 Device request](#-request-support-for-a-device) |
| [📥 Profile import](#-share-the-work-with-owners-of-the-same-device) | [🔍 Battery analysis](#-see-why-the-percentage-changed) | [⌨️ Quick view key](#️-hold-a-shortcut-to-check-every-battery) | [🔊 Alert sounds](#-recognize-a-device-by-its-sound) | [📦 Installation](#-getting-started) |
| [📝 Rule editor](#-adjust-a-rule-without-rebuilding-it) | [🧠 Calibration](#-see-why-the-percentage-changed) | [🎨 Card designer](#-build-a-card-that-changes-with-the-battery) | [🔕 Mute a device](#-tune-a-single-device) | [🔄 Updates](#-update-the-app-and-library-separately) |
| [🛠️ Advanced rules](#️-edit-queries-and-component-mappings) | [📈 Battery history](#-trace-a-charge-through-your-history) | [🖱️ Tray icons](#️-one-tray-icon-or-one-per-device) | [🎛️ Preferences](#-tune-a-single-device) | [📖 Offline help](#-find-answers-offline) |
| [🤖 AI assistance](#-use-your-own-ai-client) | [⏳ Time left](#-trace-a-charge-through-your-history) | [🪟 Taskbar & screens](#️-arrange-devices-across-displays) | [⏱️ Polling](#️-choose-when-to-poll) | [⌨️ Command line](#-find-answers-offline) |
| [🔌 USB capture](#-inspect-usb-requests-and-replies) | [🍃 Power use](#-reduce-polling-and-inspect-device-traffic) | [🌈 Theme & locale](#️-start-with-snow-and-choose-your-own-palette) | [💤 Idle disconnect](#️-choose-when-to-poll) | [📂 Diagnostics](#️-locate-local-data-and-diagnostic-reports) |

</div>

## 🌟 Highlights

A rule can cover several models, and one model can have multiple revisions. Screens show the default Snow theme and sample data. Actual readings depend on hardware, firmware and connection.

### 🍃 Reduce polling and inspect device traffic

**Keep using your mouse while your keyboard rests.** A battery query can wake some wireless devices. When BatteryHub can reliably tell which device you used, it schedules checks separately. Your keyboard can wait for its next keypress or battery report even while you move the mouse.

- **Fewer requests while idle.** BatteryHub uses incoming reports when available and combines duplicate checks. Hovering over a taskbar icon shows the readings already on hand without starting another device scan.
- **Earlier checks when something changes.** Input, reconnection or a reliable charging signal can bring a check forward. Devices without those signals still need scheduled checks, so charging may only show up at the next reading.
- **See what BatteryHub skipped.** Open a device card and expand **Communication and power** to see queries, device reports and skipped checks over the last 24 hours. Devices with idle monitoring also show how many checks BatteryHub skipped while idle in this session. A skipped check never counts as a fresh battery sample. The count alone cannot tell you how much power you saved.

![Communication and power statistics in device details](docs/screenshots-en/energy.png)

### 🧩 Find a profile or build your own

Search **2,900+ editable rules** by name, brand or a receiver ID such as `3547:0411`. Several revisions can share an ID. Check the model and connection before applying a match. Personal rules appear first, with actions to edit, share, export, copy or delete them.

![Find a profile or build your own](docs/screenshots-en/library.png)

### 🤝 Share the work with owners of the same device

Open [Community profiles](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell) from Custom devices. Download a matching JSON file, import it and review the hardware, reports and queries before testing. To contribute, choose **Share** in the library, attach your export and describe what you tested.

![Share the work with owners of the same device](docs/screenshots-en/custom-devices.png)

### 🏝️ Dynamic Island brings changes into view

Place the island on a display edge. Show it all the time, only while charging or low, or just for alerts. Choose sleep, wake, disconnection and charging alerts separately. Compact labels wrap when space is tight. A fullscreen game on another display can leave the island visible.

![Dynamic Island brings changes into view](docs/screenshots-en/island.png)

### 🎮 Keep low battery warnings at the edge of the game

**Why does the overlay disappear if both modes fill the screen?** In League of Legends, for example, the **Window Mode** menu offers both **Borderless** and **Fullscreen**. They look similar but can handle overlays differently.

- **Borderless fullscreen** fills the display with a window. BatteryHub’s desktop overlay usually works without an extra widget.
- **Exclusive fullscreen** gives the game control of the display. The game can cover even a desktop window set to stay on top.

**Does choosing Fullscreen always mean exclusive fullscreen?** No. When [Windows Fullscreen Optimizations](https://devblogs.microsoft.com/directx/demystifying-full-screen-optimizations/) take effect, Windows can run a game that requests exclusive fullscreen in an optimized borderless mode that allows overlays such as Game Bar. To check the setting, right-click the game’s own `.exe` file and open **Properties → Compatibility**. Checking **Disable fullscreen optimizations** turns the feature off. Leaving it unchecked lets Windows use it.

**Want to keep Fullscreen selected?** Try [BatteryHub Game Bar Widget](https://apps.microsoft.com/detail/9PH2K2WKGSBD). It works with the installer, portable and Microsoft Store editions. Keep BatteryHub running. You only need one copy of the main app.

1. In **Game mode**, select **Xbox Game Bar** for the battery overlay, the low-battery strip or both. The setup guide only offers missing components.
2. Before playing, press **Win + G**. Open **BatteryHub** for live readings and **BatteryHub Strip** for the warning. Drag and pin each separately. Enable click-through on the Game Bar toolbar to let clicks reach the game. This applies to all pinned widgets.
3. Dismiss Game Bar. For a clear screen, turn off the readout and leave the strip enabled. Test the strip before the match.

In the game, press **Win + G** to open Game Bar and press it again to dismiss it. In **Always** mode, check that the pinned readings stay visible. If you only use the strip, test its position before the match. We verified both in League of Legends practice mode with **Fullscreen** selected. If the game or Windows blocks Game Bar overlays, try borderless mode or a second display. Game mode pauses pop-ups and automatic update checks during play.

![Keep low battery warnings at the edge of the game](docs/screenshots-en/game.png)

### ⌨️ Hold a shortcut to check every battery

Choose a display and position in **Settings → Shortcuts**. Hold the shortcut to see the same battery cards as the tray popup. Release it to hide them. You can disable all global shortcuts or keep only the game overlay shortcut during play.

![Hold a shortcut to check every battery](docs/screenshots-en/keys.png)

### 🎨 Build a card that changes with the battery

Design the dashboard, tray popup and hover details separately. Arrange icons, labels, gauges, component readings and runtime. Switch designs by charge range or device state. Trace an outline from an image, upload a background and layer pictures, GIFs, SVGs or dividers. Export and import tray, taskbar and card designs separately.

![Build a card that changes with the battery](docs/screenshots-en/studio.png)

### 🔎 See why the percentage changed

Open **Battery analysis** from a device to compare the raw report, voltage calibration and displayed level. Inspect samples for voltage, charging state and the reason behind each reading. BatteryHub learns reporting intervals, jumps and charge patterns locally for each battery. Voltage calibration needs a matching curve and valid data. A device reporting bars still has limited precision.

![See why the percentage changed](docs/screenshots-en/analysis.png)

## 🔋 Everyday monitoring and alerts

### 🔋 Every battery on one dashboard

Search by name or filter by connection, sleep and offline state. See both earbuds and the case, or individual microphone transmitters, when the device reports them. Check **Last known** and the timestamp when a current reading is unavailable. Stale values never compete for the lowest live tray reading.

![Every battery on one dashboard](docs/screenshots-en/dashboard.png)

### 💻 Include your Windows PC’s own battery

When Windows reports a system battery, laptops, tablets and handheld PCs appear automatically. A charging limit can leave a PC plugged in without charging. Those states are shown separately. Multiple internal batteries use the Windows aggregate.

![Include your Windows PC’s own battery](docs/screenshots-en/host.png)

### 📊 Trace a charge through your history

Follow charging sessions, drain rates and gaps in the timeline. With enough evidence, see remaining time on the dashboard and in the tray, and estimates such as full-charge runtime in history. Estimates stay hidden when evidence is insufficient. Battery health requires reported design and full-charge capacities.

![Trace a charge through your history](docs/screenshots-en/history.png)

### 🖱️ One tray icon or one per device

Follow the lowest live reading or pin a device to a single icon. In per-device mode, pick digits, rings, batteries or device icons. Hover for a list, click for the dashboard and right-click for quick actions. Missing readings and offline states are distinct from a low battery.

![One tray icon or one per device](docs/screenshots-en/system-icons.png)

![Tray states](docs/screenshots-en/tray.png)

### 🖥️ Arrange devices across displays

Turn on **Show on taskbar by default** in **Settings → Tray → Taskbar and displays**. See an icon, percentage and battery bar for each device side by side.

**Short taskbar labels work for every device type.** Turn on **Distinguish similar devices with short labels** to label devices that share an icon in the dashboard. To choose your own, enter up to three letters (A–Z, a–z) or digits in **Device settings → Configure device → Taskbar appearance**. For example, use F2 and DF2 for two mice. A custom label also works for a single device. Custom images and layered designs keep their original appearance.

In **Device settings**, choose the tray, the taskbar or both for each device. Drag an icon onto another monitor’s taskbar to dock it, or onto the desktop to float it. Placement follows the work area and display scaling.

![Arrange devices across displays](docs/screenshots-en/taskbar.png)

### 🔔 Set alert levels and charge targets

Set three warning levels. Each device can inherit the defaults, use its own thresholds or stay muted. Full-charge and custom target alerts are separate. A target only notifies you and cannot stop charging. Choose BatteryHub cards or Windows notifications.

![Set alert levels and charge targets](docs/screenshots-en/levels.png)

![Low and full notifications](docs/screenshots-en/notifications.png)

### 🔊 Recognize a device by its sound

Use separate sounds and volumes for desktop and game mode. Choose a built-in sound or import audio for each device and alert state. Set repeats and spacing. One alert lasts at most eight seconds, including gaps.

![Recognize a device by its sound](docs/screenshots-en/sound.png)

### 🌨️ Start with Snow and choose your own palette

Choose from **50 themes**, motion preferences and **26 interface languages**. Screens here use the default Snow theme. USB capture keeps its own high-contrast colors to distinguish traffic directions.

![Start with Snow and choose your own palette](docs/screenshots-en/themes.png)

### 🧰 Tune a single device

Open a device card to rename it, set its order and icon, change placement, or tune alerts. Mute just that device to keep its readings visible. Hiding also pauses its alerts.

![Tune a single device](docs/screenshots-en/detail.png)

## 🧩 Add more devices

### 🧠 Use your own AI client

Select a USB receiver and choose **Auto-detect**. Give the connection instructions to a local AI client that can run commands. It can collect reports, compare states, propose a profile and replay samples. The practice workspace lets you combine components without hardware. Always compare against the actual device before enabling a candidate.

![Use your own AI client](docs/screenshots-en/custom.png)

Custom setup can involve capturing device traffic. Start with AI assistance if you are unsure.

### 📝 Adjust a rule without rebuilding it

Open a rule to change its name, icon and polling interval. If the device already reports changes on its own, keep those reports enabled. Shorter intervals can cost battery life.

![Adjust a rule without rebuilding it](docs/screenshots-en/editor.png)

### 🛠️ Edit queries and component mappings

Choose **Edit → Advanced** in the library. Adjust queries, report matches, fields, component names and polling. Combine up to eight batteries from earbuds, microphones, keyboards, mice or other equipment. Preserve bars or named states when those are all the device reports. Save a personal rule and test it before enabling it.

![Edit queries and component mappings](docs/screenshots-en/rule-editor.png)

### 🔌 Inspect USB requests and replies

Install the optional USBPcap component and select a device to inspect HID reports live. Stop manually or use a timer. Sending a complete report on a supported channel is independent of capturing. Check the report ID, length and zero bytes. Unknown commands can change device settings.

![Inspect USB requests and replies](docs/screenshots-en/usb-capture.png)

### 🙋 Request support for a device

Open **Request device support** in Custom devices. Confirm the model, connection and interface details and remove personal information before posting. When a candidate is available, import it, test it and report your result in the original issue so different revisions can be checked.

![Request support for a device](docs/screenshots-en/device-request.png)

[Custom device guide](docs/custom-devices.en.md) · [AI client](docs/ai.en.md) · [Earbuds and AAP](docs/airpods-aap.en.md) · [Wireless microphone example](docs/lark-a2.en.md)

## 🚀 Getting started

Install from Microsoft Store or choose the installer or portable ZIP from [GitHub Releases](https://github.com/BigTiger12688/BatteryHub/releases/latest). You only need one.

| Download | How to use it |
| --- | --- |
| 🛍️ [Microsoft Store](https://apps.microsoft.com/detail/9nznk4hhv1z3?hl=en-US) | Select **Get** or **Install**. Microsoft Store manages app updates. |
| 📦 [Installer · EXE](https://bigtiger12688.github.io/BatteryHub/en/download.html#installer) | Select the file ending in `-Setup.exe`. Run it and open BatteryHub from the Start menu. |
| 🗂️ [Portable · ZIP](https://bigtiger12688.github.io/BatteryHub/en/download.html#portable) | Download the `.zip` file, extract it to its own folder and keep the `device-library` folder alongside `BatteryHub.exe`. |

[Code signing policy](scripts/docs/download.en.md#code-signing-policy) · BatteryHub is applying for code signing through the SignPath Foundation. The Windows binaries in the current GitHub release are unsigned.

1. Connect your Bluetooth device in Windows or plug in its 2.4 GHz receiver.
2. Launch BatteryHub, wake the device and press `F5` to refresh.
3. Close the window to keep monitoring in the tray. To quit, right-click the tray icon and select **Exit**.

If Windows is missing the [WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/), install the Evergreen Runtime.

![Language, startup and selective reset](docs/screenshots-en/general.png)

### ⚙️ Choose when to poll

Set the normal polling interval and reduce polling while idle. Some protocols use separate intervals. Optional idle disconnect applies to supported Bluetooth devices and does not turn off a 2.4 GHz receiver. Configure history and notifications independently.

![Choose when to poll](docs/screenshots-en/monitoring.png)

### 🔬 Diagnose detection problems

Review experimental probes under device detection. Probing can wake a device or briefly interrupt audio. Disable it if necessary. Ignoring a VID and PID affects all matching products. To hide one entry, use device details instead.

![Diagnose detection problems](docs/screenshots-en/identify.png)

### 🔄 Update the app and library separately

GitHub and Cloudflare R2 distribute updates. Verified library rules can take effect independently while personal rules remain in place. Microsoft Store manages the app itself for Store installations. Keep your local history when upgrading.

Developers can fetch versioned, signed device libraries from [GitHub Packages](https://github.com/BigTiger12688/BatteryHub/pkgs/container/batteryhub-device-library). [Download commands and compatibility](docs/update.en.md)

![Update the app and library separately](docs/screenshots-en/updates.png)

## 🔎 How do I check compatibility?

**[Search battery guides by model or hardware ID →](https://bigtiger12688.github.io/BatteryHub/en/models.html)** or [browse examples by brand](docs/devices.en.md). Standard protocols can also work with devices outside the index. Connect your device, wake it and press `F5`. If the Dashboard shows the right battery level, you’re ready.

| Connection | How to check the battery |
| --- | --- |
| 🔵 Bluetooth | Pair and connect in Windows. Devices that report standard battery levels often work automatically. |
| 📡 2.4 GHz receiver | Plug in the receiver and select its wireless mode. BatteryHub matches your receiver against the device library. |
| 🔌 Unrecognized USB device | Open [Custom devices](docs/custom-devices.en.md), look for the battery level in readable HID reports and verify it before saving. |

Readings can vary with the receiver, firmware and connection mode. [Check the connection requirements →](src/hid/README.en.md)

**[AirPods and Beats](docs/help.en.md#airpods-and-beats-battery-levels)** can report in 10% steps over Bluetooth. With a compatible AAP bridge installed and valid notifications, BatteryHub can display 1% steps. Broadcast readings remain available if the bridge is busy or missing.

## 📚 Guides and support

| Topic | Links |
| --- | --- |
| 📖 Using BatteryHub | [User guide](docs/help.en.md) · [FAQ](docs/help.en.md#frequently-asked-questions) · [Troubleshooting](docs/faq.en.md) |
| 🌐 Languages | [简体中文](docs/help.md) · [繁體中文](docs/help.zh-TW.md) · [Language packs](src/lang/README.en.md) |
| 🧰 Device profiles | [Custom devices](docs/custom-devices.en.md) · [Feature example](docs/custom-device.example.json) · [Input example](docs/custom-device.input.json) · [Client skill](skills/batteryhub/SKILL.en.md) |
| 🛠️ Development | [Build, CLI and diagnostics](docs/development.en.md) · [Local data and privacy](docs/development.en.md#local-data-and-privacy) · [Updates](docs/update.en.md) |
| 💬 Feedback | [Device requests](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request) · [Report a problem](https://github.com/BigTiger12688/BatteryHub/issues) · [BigTiger](https://ibigtiger.com/) |

| What would you like to do? | Illustrated guide |
| --- | --- |
| Custom devices & sharing | [Find a profile or build your own](https://github.com/BigTiger12688/BatteryHub/wiki/Profiles-en) |
| Game mode, Dynamic Island & shortcuts | [Keep low battery warnings at the edge of the game](https://github.com/BigTiger12688/BatteryHub/wiki/Play-en) |
| Cards, tray & taskbar | [Build a card that changes with the battery](https://github.com/BigTiger12688/BatteryHub/wiki/Design-en) |
| Readings, history & power | [Every battery on one dashboard](https://github.com/BigTiger12688/BatteryHub/wiki/Power-en) |
| Alerts, sound & preferences | [Set alert levels and charge targets](https://github.com/BigTiger12688/BatteryHub/wiki/Alerts-en) |
| Detection, updates & help | [Diagnose detection problems](https://github.com/BigTiger12688/BatteryHub/wiki/Support-en) |

### 📖 Find answers offline

Search Help for troubleshooting, onboarding and firmware guidance. For text, JSON and continuous readings, run `BatteryHub.exe --help` to see the CLI options. Remove private paths, serial numbers and temporary task codes before sharing diagnostics.

![Find answers offline](docs/screenshots-en/help.png)

### 🗂️ Locate local data and diagnostic reports

Go to **Settings → About** to open the data folder, review diagnostics or request support. Check a report for personal details before sharing it.

![Locate local data and diagnostic reports](docs/screenshots-en/about.png)

### 👋 Meet the developer

Open **About the author** for the story behind BatteryHub and links to the project, its community and the developer.

![Meet the developer](docs/screenshots-en/author.png)

## ⭐ Support BatteryHub

If BatteryHub saves you a trip to a vendor app, give it a **Star** on [GitHub](https://github.com/BigTiger12688/BatteryHub) to help others find it.

You can [donate to BatteryHub](https://bigtiger12688.github.io/BatteryHub/sponsor/?lang=en) with Ko-fi, WeChat or Alipay. Your support gives me more time to fix inaccurate battery readings, improve low-battery alerts, and add support for more wireless devices. Donations are optional and every feature is free.

![BatteryHub GitHub Star history](https://raw.githubusercontent.com/BigTiger12688/BatteryHub/star-history/star-history.svg)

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
  <a href="https://github.com/BigTiger12688" title="BigTiger12688 · 💻"><img src="https://avatars.githubusercontent.com/u/39852987?v=4" width="56" height="56" alt="@BigTiger12688" /></a>
  <a href="https://github.com/krisgfx9" title="krisgfx9 · 💻"><img src="https://avatars.githubusercontent.com/u/85200472?v=4" width="56" height="56" alt="@krisgfx9" /></a>
  <a href="https://github.com/wadezyj" title="wadezyj · 💻 🐛 ⚠️"><img src="https://avatars.githubusercontent.com/u/3404985?v=4" width="56" height="56" alt="@wadezyj" /></a>
  <a href="https://github.com/tjsky" title="tjsky · 🐛 🤔"><img src="https://avatars.githubusercontent.com/u/7272911?v=4" width="56" height="56" alt="@tjsky" /></a>
  <a href="https://github.com/starship2018" title="starship2018 · 🤔"><img src="https://avatars.githubusercontent.com/u/42833383?v=4" width="56" height="56" alt="@starship2018" /></a>
  <a href="https://github.com/execbbbr" title="execbbbr · 🤔"><img src="https://avatars.githubusercontent.com/u/93364843?v=4" width="56" height="56" alt="@execbbbr" /></a>
  <a href="https://github.com/OpenDeernet" title="OpenDeernet · 💻 ⚠️"><img src="https://avatars.githubusercontent.com/u/241758973?v=4" width="56" height="56" alt="@OpenDeernet" /></a>
  <a href="https://github.com/pledgerliu" title="pledgerliu · 🤔"><img src="https://avatars.githubusercontent.com/u/76522153?v=4" width="56" height="56" alt="@pledgerliu" /></a>
  <br />
  <a href="https://github.com/mengshui111" title="mengshui111 · 🤔"><img src="https://avatars.githubusercontent.com/u/216831302?v=4" width="56" height="56" alt="@mengshui111" /></a>
  <a href="https://github.com/WEbokk" title="WEbokk · 🤔"><img src="https://avatars.githubusercontent.com/u/99729605?v=4" width="56" height="56" alt="@WEbokk" /></a>
  <a href="https://github.com/evgen662rzn-dotcom" title="evgen662rzn-dotcom · 🤔"><img src="https://avatars.githubusercontent.com/u/269773010?v=4" width="56" height="56" alt="@evgen662rzn-dotcom" /></a>
  <a href="https://github.com/hmh247147133" title="hmh247147133 · 🤔"><img src="https://avatars.githubusercontent.com/u/65748643?v=4" width="56" height="56" alt="@hmh247147133" /></a>
  <a href="https://github.com/youyouren1988" title="youyouren1988 · 🤔 ⚠️"><img src="https://avatars.githubusercontent.com/u/128798441?v=4" width="56" height="56" alt="@youyouren1988" /></a>
  <a href="https://github.com/rampageX" title="rampageX · 🤔 ⚠️"><img src="https://avatars.githubusercontent.com/u/994081?v=4" width="56" height="56" alt="@rampageX" /></a>
  <a href="https://github.com/ogalntatsumi-wq" title="ogalntatsumi-wq · 🤔"><img src="https://avatars.githubusercontent.com/u/374833342?v=4" width="56" height="56" alt="@ogalntatsumi-wq" /></a>
  <a href="https://github.com/QiyuanZu1234" title="QiyuanZu1234 · 🤔"><img src="https://avatars.githubusercontent.com/u/54874163?v=4" width="56" height="56" alt="@QiyuanZu1234" /></a>
  <br />
  <a href="https://github.com/MaksimXue" title="MaksimXue · 💡"><img src="https://avatars.githubusercontent.com/u/108639874?v=4" width="56" height="56" alt="@MaksimXue" /></a>
  <a href="https://github.com/Umbrakon" title="Umbrakon · 🤔"><img src="https://avatars.githubusercontent.com/u/31027336?v=4" width="56" height="56" alt="@Umbrakon" /></a>
  <a href="https://github.com/Annnnh1010" title="Annnnh1010 · 🤔 ⚠️"><img src="https://avatars.githubusercontent.com/u/76246787?v=4" width="56" height="56" alt="@Annnnh1010" /></a>
  <a href="https://github.com/VoronUA1" title="VoronUA1 · 🌍 ⚠️"><img src="https://avatars.githubusercontent.com/u/66647299?v=4" width="56" height="56" alt="@VoronUA1" /></a>
  <a href="https://github.com/Taki-Kobayashi" title="Taki-Kobayashi · 🤔"><img src="https://avatars.githubusercontent.com/u/51486522?v=4" width="56" height="56" alt="@Taki-Kobayashi" /></a>
</p>
<!-- ALL-CONTRIBUTORS-BADGE:END -->

<p align="center"><a href="CONTRIBUTORS.md">View all contributors and their contributions →</a></p>

## 📄 License

BatteryHub is maintained by [BigTiger](https://github.com/BigTiger12688).

Drivers, background services, interface, data storage and tests were modified on December 20, 2026. Distributed under the [GPL-3.0-or-later](LICENSE) without warranty.

[Third-party notices](NOTICE.md)
