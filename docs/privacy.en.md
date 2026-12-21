# BatteryHub Privacy Policy

This policy covers the BatteryHub desktop application for Windows by BigTiger. Effective December 21, 2026.

**You can check battery levels offline without an account.** Routine monitoring runs on your PC. BatteryHub does not automatically send your device list or battery history to the developer. The app does not sell personal information or use advertising trackers or third-party behavioral analytics.

## Information accessed and stored on your PC

- **Devices and battery levels.** To identify Bluetooth devices and USB receivers, display readings and issue alerts, the app reads device names, identifiers, interfaces and connection details from Windows, along with battery levels, charging flags and other device status fields. Monitoring a wireless microphone’s battery does not require audio recording.
- **History and preferences.** The app can save device aliases, last readings, alert thresholds, custom device rules and preferences. When history is enabled, timestamped readings and charging or discharge sessions support charts and runtime estimates. Samples are maintained on a rolling 30-day basis. Storage limits may remove older samples sooner. Last readings and settings are stored separately.
- **Custom devices.** When you start a window comparison, the app uses Windows accessibility APIs to read accessible text in the foreground window locally and extract a battery level. Switch only to the intended battery panel. If you authorize full reports or observe vendor traffic with the optional USBPcap driver, raw reports, commands and replies for the selected device may include identifiers and other vendor data. Traffic records are processed in task memory. Fixed query bytes saved in a rule remain with that rule.

## When information leaves your PC

**Updates and documentation.** Checking for or downloading app and device library updates contacts GitHub and its file delivery services. Online documentation is hosted on GitHub Pages. These services can receive your IP address, request time, requested resource and client information. The documentation site stores your language choice locally in your browser. See the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

**Support and shared profiles.** Opening a prefilled GitHub request sends the model, connection type and device diagnostics in the URL to GitHub. The URL may remain in your browser history. Requests, profiles, attachments and feedback posted to a public repository are publicly visible. Review them first and remove serial numbers, personal paths, credentials and temporary authorization codes. Copying uses the system clipboard, which can sync to other devices if you have enabled that feature.

**Optional AI assistance.** Testing a connection sends a test request to your chosen service. During analysis the service may receive device descriptions, reference levels, notes, tool results and any full reports or traffic you authorize. A configured API key authenticates requests to your chosen service. An external AI client may forward authorized task data to its own model provider. Review its data use and retention terms first. Stopping a task or revoking access prevents further access under that authorization but cannot recall data already sent.

**Contacting the developer.** If you email the developer or request support, the developer uses the contact details and materials you provide to reply, diagnose problems or improve device support. Share only what is necessary to investigate the issue.

## How to access, control and delete data

1. Review your data in the device overview, history and settings. You can disable history, turn off each automatic update check separately or exit from the system tray to stop monitoring.
2. Local settings, history and rules are normally stored under `%LOCALAPPDATA%\BatteryHub-Rust` for the current Windows account. Protect access to your account and files. Windows DPAPI protects saved API keys for the current user. Service URLs and model names are readable.
3. You can delete personal rules or clear AI settings. To remove all local records, select the user data removal option during uninstall or exit the app completely and delete the dedicated data folder above. Back up any rules you wish to keep. Clear exported files and clipboard history separately.
4. Clearing local data does not delete information already held by third parties. Manage posts on GitHub or contact the relevant provider to delete records or revoke a key.

## Contact and changes

To request access, correction or deletion of information you supplied to the developer, email BigTiger at **12688@88.com**. Include a relevant issue link or description. Do not send passwords or API keys. We will update this page and its effective date as features or data practices change.
