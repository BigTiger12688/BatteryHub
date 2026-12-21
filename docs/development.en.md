# BatteryHub development and diagnostics

<p align="center"><a href="development.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/development.html">🌐 Online docs</a></p>

[Project home](../README.md) · [Help](help.en.md) · [FAQ](faq.en.md) · [Custom devices](custom-devices.en.md) · [Updates and signing](update.en.md)

## Command line

Open PowerShell in the directory containing `BatteryHub.exe`. This example uses simulated data to check the output format. Remove `--demo` to scan real devices.

```powershell
.\BatteryHub.exe --demo --json | ConvertFrom-Json |
    Where-Object { $_.connected -and -not $_.asleep -and $null -eq $_.cachedAt -and $_.percent -in 0..100 } |
    Select-Object name, via, percent, charging
```

Valid `percent` values range from 0 to 100. A value of `-1` means no reliable percentage is available. When present, `cachedAt` is the Unix timestamp of the last reading in seconds. Headsets, wireless microphones and other devices may report individual components in `batteries`. Check each component’s `online` flag first. See the [JSON field definitions](../src/lib.rs).

| Option | Purpose |
| --- | --- |
| `--list`, `--text`, `--json` | Print a device list, a one-line status summary or a JSON array once. Choose one format per run. |
| `--watch 60` | Print a JSON array on one line after each scan, then wait 60 seconds. The interval can be 5–3600 seconds and defaults to 60. |
| `--tray`, `--history`, `--quit` | Start in the system tray, open battery history or quit the monitor. Use `--demo --quit` to close the demo instance. |
| `--help`, `--version` | Show the [command-line options](../src/main.rs) or the current version. |

## Troubleshooting missing readings

1. Wake the device, check its connection mode and temporarily quit any vendor software that may have exclusive access to the receiver. Run `.\BatteryHub.exe --list`. If you have configured ignore rules, check the device’s VID and PID.
2. Run `.\BatteryHub.exe --trace --list` and check `trace.log` in the data directory for scan times and device counts. Run `.\BatteryHub.exe --dump` to print diagnostics to the terminal and save them to `%TEMP%\BatteryHub-Rust-dump.txt`. Both checks require data from real devices.
3. Check the VID, PID, usage page, usage and report lengths against the [HID compatibility notes](../src/hid/README.en.md). If you still need help, run `.\BatteryHub.exe --report`. You can view the report locally or also open a draft issue on GitHub. Review device names and identifiers before submitting. BatteryHub never submits the issue automatically.

Use `--experimental` to enable limited HID probing for the current run. This option is off by default. Probing may wake peripherals or briefly interrupt audio.

## Driver index

The four tables below cover **143 driver source files** in the [pinned upstream revision](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/src/drivers). Each row lists the upstream filename, the Rust file path relative to the repository root, the porting status and the scope of the implementation. Compatibility also depends on the production batch, interface and firmware.

| Driver table | Source files | Coverage |
| --- | ---: | --- |
| [Input devices](driver-input.tsv) | 71 | Mice, keyboards, composite receivers and automatic detection |
| [Audio and controllers](driver-audio.tsv) | 51 | Headsets, game controllers and vendor-specific protocols |
| [Bluetooth and system interfaces](driver-bt.tsv) | 20 | Bluetooth, serial ports, system batteries and Phone Link |
| [External helper](driver-helper.tsv) | 1 | Read-only battery queries through HeadsetControl |

AirPods broadcasts provide approximate battery levels in steps. AAP mode requires a compatible bridge. To use the optional HeadsetControl helper, set `BATTERYHUB_HEADSETCONTROL` to the absolute path of a trusted local copy of `headsetcontrol.exe` and restart BatteryHub. For new USB HID rules, see the [Feature example](custom-device.example.json) and [Input example](custom-device.input.json). For an example of a built-in protocol, see [LARK A2 report format and tests](lark-a2.en.md).

## Local data and privacy

The installed and portable versions share `%LOCALAPPDATA%\BatteryHub-Rust\`. You can also open this directory from **Settings → About**. Uninstalling BatteryHub leaves your settings and history in place.

| File or directory | Contents |
| --- | --- |
| `settings.json`, `known.json`, `history.json` | Monitoring preferences, known devices and battery history |
| `status.json` | A snapshot for local status bars, removed when the desktop monitor exits normally |
| `profiles.json`, `pending-device.json` | Custom device rules and a device setup draft you can resume within seven days |
| `checks.json`, `updates\` | Update check records, predownloaded app updates and the device library cache |
| `lang\` | [Local language packs](../src/lang/README.en.md) |

### My AI client

Select your receiver and choose **Auto-detect → Allow AI capture and copy prompt**. Review the device and report scope. Select **Allow and copy prompt** and paste it into a client that can run local commands. Keep BatteryHub open.

The client can read authorized reports, traces and labels, collect further samples and forward them to its model provider. Access expires 30 minutes after task creation. Pause, end or revoke to stop access sooner. Data already sent cannot be recalled.

## Building from source

BatteryHub targets **Windows x64**. The background monitor and CLI use Rust. The desktop app uses Tauri 2, React 19, TypeScript, HeroUI v3 and Tailwind CSS 4. Follow the [Tauri prerequisites for Windows](https://v2.tauri.app/start/prerequisites/) to install Visual Studio C++ Build Tools, the Windows SDK, the WebView2 Runtime and the stable Rust MSVC toolchain. To match CI, use Node.js 22.x (at least 22.12) and npm.

Run these commands from the repository root. After changing the frontend, regenerate `frontend/dist` before building with Cargo so the executable embeds the updated assets.

```powershell
rustup component add rustfmt clippy
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
.\target\release\BatteryHub.exe --demo --json | ConvertFrom-Json
```

To build the installer, also install PowerShell 7 and NSIS 3, then run `pwsh -File .\scripts\package.ps1`. The [packaging script](../scripts/package.ps1) builds the app, runs the tests, checks the demo JSON output and writes the portable ZIP, installer and their SHA-256 checksum files to `dist\`. Windows code signing is off by default. [GitHub Actions](../.github/workflows/build.yml) runs the same script and names the artifact `BatteryHub-Windows-x64`.
