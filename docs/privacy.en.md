# BatteryHub Privacy Policy

This policy covers the BatteryHub desktop application for Windows by BigTiger. Effective December 22, 2026.

**Displays and sharing.** Dynamic Island, tray and taskbar views, shortcut lists and game overlays can show device names, aliases and readings during screen sharing or recording. Hide these views if needed. Review custom text, embedded images, identifiers and query data before sharing designs, profiles or diagnostics. Public GitHub submissions are visible to others.

**You can check battery levels offline without an account.** Routine monitoring runs on your PC. BatteryHub does not automatically send your device list or battery history to the developer. The app does not sell personal information or use advertising trackers or third-party behavioral analytics.

## Information accessed and stored on your PC

- **Devices and battery levels.** To identify Bluetooth devices and USB receivers, display readings and issue alerts, the app reads device names, identifiers, interfaces and connection details from Windows, along with battery levels, charging flags and other device status fields. Monitoring a wireless microphone’s battery does not require audio recording.
- **Keyboard and mouse connectivity.** To avoid showing an active device as offline, the app identifies the source from Windows input headers and briefly keeps its last activity time in memory. This check does not read keystrokes, mouse buttons or coordinates. Activity records are neither saved to disk nor uploaded.
- **History and preferences.** The app can save device aliases, last readings, alert thresholds, custom device rules and preferences. When history is enabled, timestamped readings and charging or discharge sessions support charts and runtime estimates. Samples are maintained on a rolling 30-day basis. Storage limits may remove older samples sooner. Last readings and settings are stored separately. With history enabled the app also stores sampling characteristics, comparison counters and up to 32 recent battery events per part locally. Events are retained for up to 30 days. For long-lasting devices, progress in the current cycle and summaries of up to three recent discharge cycles can span more than the 30-day chart window. Per battery, charging habits use up to ten discharge summaries before validated recharges and ten interrupted segments. They include time by battery level, time online and validation statistics. Daily drain and online time summaries, recent intervals between drops, time spent at each level and forecast errors are stored locally per battery. Runtime learning uses up to 730 days of summaries stored separately from the chart. Range calibration keeps up to 730 days of local timing, validation error, plateau and possible discharge tail summaries per battery. Profile exports exclude these records. Clearing history clears the matching learning records. Turning off history removes the local learning file.
- **Custom devices.** With permission, BatteryHub can read selected reports or observe vendor traffic with USBPcap. Requests and replies may include device identifiers or vendor data. Raw recordings are processed in task memory. Query bytes saved in a profile remain with that profile.

## When information leaves your PC

**Updates and documentation.** BatteryHub checks for app and device library updates at every launch. Launch, periodic and manual checks and downloads may contact [Cloudflare](https://www.cloudflare.com/privacypolicy/) (`update.tiger007.com`), GitHub and its file delivery services. Online documentation is hosted on GitHub Pages. The home and download pages also contact Microsoft to load the Microsoft Store badge. See the [Microsoft Privacy Statement](https://privacy.microsoft.com/en-us/privacystatement). These services can receive your IP address, request time, requested resource and client information. The documentation site stores your language choice locally in your browser. See the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

**Support and shared profiles.** Opening a prefilled GitHub request sends the model, connection type and device diagnostics in the URL to GitHub. The URL may remain in your browser history. Share creates a temporary local JSON file and copies the file to the clipboard. The browser sends GitHub a draft title with the device name, connection and VID:PID. Upload starts when you paste or drop the file on GitHub. Requests, profiles, attachments and feedback posted to a public repository are publicly visible. Review them first and remove serial numbers, personal paths, credentials and temporary authorization codes. Copying uses the system clipboard, which can sync to other devices if you have enabled that feature.

**Local AI clients.** Give the task code only to a trusted client. It can access full vendor reports, traces and notes for this device and may forward them to its model provider. There is no task timer or call quota. Pause, disconnect AI, end the task or exit to invalidate the code. Data already sent cannot be recalled. The client can test queries corroborated by current USB traffic. Even repeated commands can change settings. Verify their purpose and check fresh readings and charging states for each part before enabling monitoring.

**Contacting the developer.** If you email the developer or request support, the developer uses the contact details and materials you provide to reply, diagnose problems or improve device support. Share only what is necessary to investigate the issue.

## How to access, control and delete data

1. Review your data in the device overview, history and settings. You can disable history, turn off each periodic update check separately or exit from the system tray to stop monitoring.
2. Local settings, history and rules are normally stored under `%LOCALAPPDATA%\BatteryHub-Rust` for the current Windows account. Protect access to your account and files.
3. You can delete personal rules. To remove all local records, select the user data removal option during uninstall or exit the app completely and delete the dedicated data folder above. Back up any rules you wish to keep. Clear exported files and clipboard history separately.
4. Clearing local data does not delete information already held by third parties. Manage posts on GitHub or contact the relevant provider to delete records.

## Contact and changes

To request access, correction or deletion of information you supplied to the developer, email BigTiger at **qq331607639@gmail.com**. Include a relevant issue link or description. Do not send passwords or credentials. We will update this page and its effective date as features or data practices change.
