# BatteryHub Privacy Policy

This policy covers the BatteryHub desktop application for Windows by BigTiger. Effective December 22, 2026.

**You can check battery levels offline without an account.** Routine monitoring runs on your PC. BatteryHub does not automatically send your device list or battery history to the developer. The app does not sell personal information or use advertising trackers or third-party behavioral analytics.

## Information accessed and stored on your PC

- **Devices and battery levels.** To identify Bluetooth devices and USB receivers, display readings and issue alerts, the app reads device names, identifiers, interfaces and connection details from Windows, along with battery levels, charging flags and other device status fields. Monitoring a wireless microphone’s battery does not require audio recording.
- **History and preferences.** The app can save device aliases, last readings, alert thresholds, custom device rules and preferences. When history is enabled, timestamped readings and charging or discharge sessions support charts and runtime estimates. Samples are maintained on a rolling 30-day basis. Storage limits may remove older samples sooner. Last readings and settings are stored separately.
- **Custom devices.** With permission, BatteryHub can read selected reports or observe vendor traffic with USBPcap. Requests and replies may include device identifiers or vendor data. Raw recordings are processed in task memory. Query bytes saved in a profile remain with that profile.

## When information leaves your PC

**Updates and documentation.** Checking for or downloading app and device library updates contacts GitHub and its file delivery services. Online documentation is hosted on GitHub Pages. These services can receive your IP address, request time, requested resource and client information. The documentation site stores your language choice locally in your browser. See the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

**Support and shared profiles.** Opening a prefilled GitHub request sends the model, connection type and device diagnostics in the URL to GitHub. The URL may remain in your browser history. Requests, profiles, attachments and feedback posted to a public repository are publicly visible. Review them first and remove serial numbers, personal paths, credentials and temporary authorization codes. Copying uses the system clipboard, which can sync to other devices if you have enabled that feature.

**Local AI clients.** Sharing a task prompt allows your client to read device information, notes and candidate fields. With additional authorization it can capture full reports and vendor traffic. It may forward data to its model provider. Review the client’s privacy settings. Pausing, ending or revoking access stops further access and cannot recall data already sent.

**Contacting the developer.** If you email the developer or request support, the developer uses the contact details and materials you provide to reply, diagnose problems or improve device support. Share only what is necessary to investigate the issue.

## How to access, control and delete data

1. Review your data in the device overview, history and settings. You can disable history, turn off each automatic update check separately or exit from the system tray to stop monitoring.
2. Local settings, history and rules are normally stored under `%LOCALAPPDATA%\BatteryHub-Rust` for the current Windows account. Protect access to your account and files.
3. You can delete personal rules. To remove all local records, select the user data removal option during uninstall or exit the app completely and delete the dedicated data folder above. Back up any rules you wish to keep. Clear exported files and clipboard history separately.
4. Clearing local data does not delete information already held by third parties. Manage posts on GitHub or contact the relevant provider to delete records.

## Contact and changes

To request access, correction or deletion of information you supplied to the developer, email BigTiger at **12688@88.com**. Include a relevant issue link or description. Do not send passwords or credentials. We will update this page and its effective date as features or data practices change.
