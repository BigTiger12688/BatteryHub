<p align="center">
  <img src="icons/128x128.png" width="76" alt="BatteryHub">
</p>

<h1 align="center">BatteryHub</h1>

<p align="center"><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/">🌐 Online docs</a></p>

<p align="center"><strong>One tray icon tells you which wireless device needs a charge.</strong></p>

<p align="center">
  BatteryHub is a free Windows battery monitor for Bluetooth and 2.4 GHz wireless devices.<br>
  Built-in drivers cover <a href="docs/devices.en.md"><strong>500+ models and variants</strong></a> across keyboards, mice, headphones, controllers and wireless microphones.<br>
  Can’t find yours? Try <a href="docs/custom-devices.en.md"><strong>adding a custom USB device</strong></a> without writing code or reinstalling.
</p>

<p align="center">
  <a href="https://github.com/BigTiger12688/BatteryHub/releases/latest"><strong>⬇ Windows x64</strong></a> ·
  <a href="docs/devices.en.md">🔎 Find a model</a> ·
  <a href="docs/help.en.md">📖 Help</a> ·
  <a href="src/lang/README.en.md">🌐 26 languages</a>
</p>

<p align="center">
  <a href="docs/screenshots-en/dashboard.png"><img src="docs/screenshots-en/dashboard.png" width="49%" alt="Light dashboard with six devices"></a>
  <a href="docs/screenshots-en/dashboard-dark.png"><img src="docs/screenshots-en/dashboard-dark.png" width="49%" alt="Dark dashboard with two microphone battery levels"></a>
</p>

## 🌟 Highlights

- 🔋 **Lowest battery first**　The tray icon tracks the lowest current reading among visible, connected devices. Old readings never trigger a low battery warning.
- 🌐 **[26 interface languages](src/lang/README.en.md)**　Switch between English, Chinese, Japanese, Korean, German, French, Spanish and more in Settings. [See the Chinese interface](docs/dashboard.png).
- 🖱️ **Hover for details**　Connected devices appear first. Sleeping and offline devices keep their last known readings.
- 🎧 **Separate batteries**　Check individual earbuds and the case on supported models. Both transmitters on the [Hollyland LARK A2](docs/lark-a2.en.md) get their own readings.
- 🔔 **Three alert levels**　Start with 20%, 10% and 5%. Get earlier alerts for your mouse, turn them off for your headphones or set a charging target.
- 📈 **Up to 30 days of history**　Review charging sessions, compare two devices and estimate remaining runtime from your discharge history.
- 🧩 **Custom USB devices**　Try automatic detection, compare readings with the manufacturer's app, import a profile or ask your own AI client to help verify a rule.
- 🔒 **Works offline**　Monitor devices, check your history and read the guide without an account. The app and device library update independently.

## 🖥️ Which device needs charging?

Just before you go live, one microphone has **96%** left and the other has **18%**. The tray icon reflects the lower reading. Hover to see that it’s **TX1**.

<p align="center">
  <a href="docs/screenshots-en/hover.png"><img src="docs/screenshots-en/hover.png" width="40%" alt="Tray list with separate earbud and microphone readings"></a>
  <a href="docs/screenshots-en/hover-dark.png"><img src="docs/screenshots-en/hover-dark.png" width="40%" alt="Dark tray list showing offline devices last"></a>
</p>

### Reading the tray icon

One icon changes with the battery level. The five states below are normal, low, critical, almost empty and no reading. Each group pairs an enlarged view with a 16-pixel icon. The numbers are captions and never appear on the taskbar.

![Five battery icon states on light and dark taskbars](docs/screenshots-en/tray.png)

## 🚀 Getting started

Choose a Windows x64 download from [GitHub Releases](https://github.com/BigTiger12688/BatteryHub/releases/latest).

| Download | How to use it |
| --- | --- |
| 📦 [Installer · EXE](https://github.com/BigTiger12688/BatteryHub/releases/latest) | Select the file ending in `-Setup.exe`. Run it and open BatteryHub from the Start menu. |
| 🗂️ [Portable · ZIP](https://github.com/BigTiger12688/BatteryHub/releases/latest) | Download the `.zip` file, extract it to its own folder and run `BatteryHub.exe`. |

1. Connect your Bluetooth device in Windows or plug in its 2.4 GHz receiver.
2. Launch BatteryHub, wake the device and press `F5` to refresh.
3. Close the window to keep monitoring in the tray. To quit, right-click the tray icon and select **Exit**.

If Windows is missing the [WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/), install the Evergreen Runtime.

## 🔎 How do I check compatibility?

The built-in drivers cover **[82 brands and 546 models and variants →](docs/devices.en.md)**. Standard protocols can also work with devices outside the index. Connect your device, wake it and press `F5`. If the Dashboard shows the right battery level, you’re ready.

| Connection | How to check the battery |
| --- | --- |
| 🔵 Bluetooth | Pair and connect in Windows. Devices that report standard battery levels often work automatically. |
| 📡 2.4 GHz receiver | Plug in the receiver and select its wireless mode. BatteryHub checks its built-in drivers and device library. |
| 🔌 Unrecognized USB device | Open [Custom devices](docs/custom-devices.en.md), look for the battery level in readable HID reports and verify it before saving. |

Readings can vary with the receiver, firmware and connection mode. [Check the connection requirements →](src/hid/README.en.md)

## 🧩 Add an unlisted device

**No spare hardware?** Open **Custom devices → Try sample devices**. Switch between earbuds with a charging case and two wireless microphones. Watch the tray level change as parts go offline, then open the template in the editor.

A custom profile can read up to **eight batteries from one report**. Each part can have its own connection, charging, full and mute indicators.

Open **Custom devices**, plug in your receiver, select it and start **Auto-detect**. If the battery field is still unclear, choose the option that matches what you have.

| What you have | Where to start | Next step |
| --- | --- | --- |
| A reading on a screen or in the manufacturer's app | [Compare readings](docs/help.en.md#compare-readings) | Compare two different levels to rule out a coincidental match. |
| A shared profile | [Import a profile](docs/custom-devices.en.md) | Import the JSON, confirm the model and test the reading. |
| An API key | [Built-in AI](docs/ai.en.md) | Choose OpenAI Chat Completions, Responses, Anthropic Messages or Gemini. |
| An AI client with access to your computer | [My AI client](docs/help.en.md#my-ai-client) | Copy the prompt and let the client use the local CLI or MCP tools. |

<p align="center">
  <a href="docs/screenshots-en/custom.png"><img src="docs/screenshots-en/custom.png" width="49%" alt="Left and right earbud levels and the charging case"></a>
  <a href="docs/screenshots-en/custom-dark.png"><img src="docs/screenshots-en/custom-dark.png" width="49%" alt="Two wireless microphones with independent mute and charging status"></a>
</p>

Confirm the reading before turning on monitoring. Custom profiles require a readable USB HID report. If the manufacturer’s app has no reading, [check what the hardware reports](docs/help.en.md#no-battery-level-in-the-manufacturers-app) before exploring [firmware options](docs/help.en.md#building-firmware).

## 📊 Alerts and battery life

**Warn me at 30% for my mouse and 10% for my keyboard.** Select a device card to change its thresholds. Use **Settings → Low battery alert** to see tray icons and try notifications for all three levels.

<p align="center">
  <a href="docs/screenshots-en/levels.png"><img src="docs/screenshots-en/levels.png" width="49%" alt="Three battery thresholds and the tray icon"></a>
  <a href="docs/screenshots-en/levels-dark.png"><img src="docs/screenshots-en/levels-dark.png" width="49%" alt="Low battery settings in dark mode"></a>
</p>

**How long does a charge last?** Open Battery history to review 24 hours, 7 days or 30 days. Add a second device to compare their discharge curves.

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
| 💬 Feedback | [Report a problem or request a device](https://github.com/BigTiger12688/BatteryHub/issues) · [BigTiger](https://ibigtiger.com/) |

## 🙏 Credits and license

[BigTiger](https://github.com/BigTiger12688) maintains this Windows rewrite in Rust, based on [krisgfx9/Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13). Thanks to the [original author and contributors](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/2c90c5c0b35dce82df7c3b0258453d1f63767e13/README.md#credits) for the protocols, model lists and translations.

Drivers, background services, interface, data storage and tests were modified on December 20, 2026. Distributed under the [GPL-3.0-or-later](LICENSE) without warranty.
