# BatteryHub

用 Rust 编写的无线外设电量监视器。Windows 桌面端直接使用 Win32，设备读取和历史记录均在本机完成。

本项目为独立移植，尚未覆盖上游全部驱动和功能。原作由 krisgfx9 和社区贡献者开发，原作也使用 BatteryHub 这一名称。

## 来源与许可

本仓库根据 [krisgfx9/Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13) 的协议实现、设备表、告警与历史规则重新编写。保留上游 [贡献与协议来源](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/2c90c5c0b35dce82df7c3b0258453d1f63767e13/README.md#credits) 和 [GPL-3.0-or-later](LICENSE) 许可。

Independent Rust port of BatteryHub by krisgfx9 and contributors. Changes made on 2026-12-20 include the Rust implementation, desktop UI, storage format and tests. Distributed under the GNU General Public License, version 3 or later, without warranty.
