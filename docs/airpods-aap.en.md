# AirPods and Beats battery readings on Windows

[简体中文](airpods-aap.md) · [User guide and troubleshooting](help.en.md#airpods-and-beats-battery-levels)

Check the left earbud, right earbud and case on the dashboard. If one part has no fresh report, do not infer its charge from another. The tray list also shows available component readings.

![Earbud and case readings in the tray](screenshots-en/hover.png)

**Distribution recommendation**　Keep BLE broadcasts available without extra drivers. Detect AAP interfaces that Windows has already loaded. BatteryHub does not bundle, download or install these drivers. Leave Windows security settings in place and use broadcasts if a driver is blocked.

This review covers public source code, release records and maintainer statements as of 2026-12-24. Signing information comes from the maintainers. We did not download binaries, verify binary signatures or install drivers on hardware for this review. Upstream tests cover only the equipment and applications identified by each project.

## Why there are two battery steps

- **BLE broadcasts** — The [Apple rule](../device-library/rules/apple.json) reads proximity advertisements with company ID `0x004C` and type `0x07`. Valid levels range from 0 to 10. Multiplying by 10 gives the percentage. An unknown part does not count as 0%. The [broadcast reader](../src/windows_devices/earbuds.rs) skips ambiguous matches across paired devices of the same model. See the [upstream protocol notes](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/docs/airpods-aap.md).
- **AAP notifications** — Bluetooth Classic carries AAP over L2CAP on PSM `0x1001`. The [bridge client](../src/windows_devices/aap.rs) performs the handshake and requests notifications. Battery messages can report integer levels from 0 to 100 and charging status. A 1% step describes granularity. Accuracy and update frequency depend on the device. See [LibrePods protocol notes](https://github.com/librepods-org/librepods/blob/main/docs/AAP%20Definitions.md).

## Windows bridges

### NTPodsAAP

- **Release and signing** — The [October 1, 2026 nightly release](https://github.com/arctumn/ntpods/releases/tag/nightly) includes the app and drivers. The [Windows guide](https://github.com/arctumn/ntpods/blob/main/windows/README.md) describes test signing at installation and testing on Windows 11 only. The [driver guide](https://github.com/arctumn/ntpods/blob/main/windows/drivers/aap/README.md) reports battery data on real hardware. We found no Microsoft production signature.
- **Compatibility** — The [INF](https://github.com/arctumn/ntpods/blob/main/windows/drivers/aap/NTPodsAAP.inf) targets AMD64 and matches service `74ec2172-0bad-4d01-8f77-997b2be0722a`. The [driver](https://github.com/arctumn/ntpods/blob/main/windows/drivers/aap/Driver.c) requires exclusive access. The NTPods background service may already own the interface. Use broadcasts and leave the other session intact.
- **License** — The [public header](https://github.com/arctumn/ntpods/blob/main/windows/drivers/aap/NTPodsAAP.h) adopts the project license. Sections 4–6 of [GPL version 3](https://github.com/arctumn/ntpods/blob/main/LICENSE) cover redistribution. Any future binary distribution would need to preserve notices and the license and make corresponding source available under its terms.

### PodPilotAap (Earlo)

- **Release and signing** — The [October 22, 2026 Earlo release](https://github.com/kylianxdev/Earlo/releases/tag/v0.5.0) retains the PodPilot interface and lists x64 and ARM64 driver packages. The [driver guide](https://github.com/kylianxdev/Earlo/blob/main/driver/README.md) reports success on real AirPods and describes test signing pending Microsoft signing. Package availability does not establish model coverage.
- **Compatibility** — The [INF](https://github.com/kylianxdev/Earlo/blob/main/driver/PodPilotAap/PodPilotAap.inf) matches service `4715650b-5e9d-4ac2-b898-a4fc0aa5df78`. Check the version, device address and state with [GET_INFO](https://github.com/kylianxdev/Earlo/blob/main/driver/PodPilotAap/Public.h). The [driver](https://github.com/kylianxdev/Earlo/blob/main/driver/PodPilotAap/Driver.c) can return success when the channel is already open. Treat that channel as busy to avoid disconnecting another application.
- **License** — The [project description](https://github.com/kylianxdev/Earlo#readme) expressly includes the driver. The [MIT license](https://github.com/kylianxdev/Earlo/blob/main/LICENSE) permits redistribution with copyright and permission notices intact.

### MagicAAP

- **Release and signing** — The [vendor page](https://magicpods.app/magicaap/) lists an unsigned official build and a community-signed build. We found no confirmed Microsoft production signature or separate driver release history. The [community guide](https://help.magicpods.app/fun-magicaap-community/) warns that Windows security updates from April 2026 onward may block loading. Keep security policies enabled.
- **Compatibility** — A [third-party client](https://github.com/FIocker/aap-head-tracker/blob/main/Program.cs) demonstrates reads and writes through the private interface. Its [hardware test](https://github.com/FIocker/aap-head-tracker#compatibility) covers motion data on AirPods Max 2. Battery readings in BatteryHub still need hardware testing. Multiple clients may compete for the same stream.
- **License** — The [vendor page](https://magicpods.app/magicaap/) provides no explicit redistribution grant for BatteryHub. The third-party client’s open-source license covers its own code.

## Can Windows read 1% steps without another driver?

We found no reproducible way to read these AAP battery notifications using only public Windows user-mode APIs while keeping the native Bluetooth connection. [Microsoft’s Bluetooth socket documentation](https://learn.microsoft.com/en-us/windows/win32/bluetooth/bluetooth-and-socket) lists RFCOMM. [Opening an L2CAP connection by PSM](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/creating-a-l2cap-client-connection-to-a-remote-device) uses a Bluetooth profile driver. Open-source licenses and [Windows kernel driver signing requirements](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/driver-signing) apply independently.

- [AirPods Native](https://github.com/Gumko/airpods-native-win) uses BLE in its driver-free mode. Full AAP rebinds the USB Bluetooth adapter to WinUSB and requires a service and usbip-win2.
- [AirPods Control Tool](https://github.com/leosieltief-sudo/AirPodsControlTool) hands the adapter to WSL2 through usbipd-win to issue control commands. [Microsoft’s USB guide](https://learn.microsoft.com/en-us/windows/wsl/connect-usb) says Windows cannot use that device while WSL has it. This prevents continuous monitoring alongside Windows audio on the same adapter.

## Hardware checks to run

Run `.\BatteryHub.exe --dump` and find the three bridges under `Accessory interfaces`. The `enumerated` flag indicates whether Windows enumeration succeeded. The `available` and `problems` counts reflect candidate interfaces and interfaces with device problems. A candidate may still be busy. Check **Device details → Reading source** for actual AAP readings from the intended headphones.

1. Record the Windows version, Bluetooth adapter, headphone model and firmware. On a PC without a bridge, check for BLE and a 10% step. Open and close the lid and confirm that missing parts do not become 0%.
2. Test AAP only on a PC where Windows already allows a compatible bridge to load. Connect the headphones and check the bridge name, source, reception time and 1% step. A percentage divisible by ten can come from either source.
3. Let another headphone app occupy the bridge before starting BatteryHub. Check that matching broadcasts still work and the first app stays connected. Exit that app normally, reconnect the headphones and check for notifications again.
4. Change the charging state. Check level and status times for each earbud and the case. Disconnect Bluetooth Classic and confirm that old AAP samples do not appear as new notifications.
