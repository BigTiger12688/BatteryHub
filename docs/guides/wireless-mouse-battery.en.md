# How to check a 2.4 GHz wireless mouse battery on Windows

If the pointer moves but the mouse is missing from Windows Bluetooth settings, check the switch underneath. In **2.4G mode**, the mouse usually talks to a USB receiver. Leave it in that mode while checking the battery.

## Identify the active mouse

1. Plug in its receiver and move the mouse to wake it. In **Dashboard**, clear the search field and show all devices.
2. Check the connection type and update time on the mouse card. If you see **Last known**, refresh once after waking it and look for a newer reading.
3. With several receivers attached, note their model and interface details. A generic name like Wireless Mouse may describe more than one device.

![Connection types and battery cards on the Dashboard](../screenshots-en/dashboard.png)

## Look up the receiver ID

Open **Custom devices**, find the receiver and copy its two groups of four hexadecimal digits, such as `3554:F524`. Search for the complete ID in **Device library** and compare the brand, model and connection. The [online device index](../devices.en.md) is another starting point.

A data cable can change the ID Windows sees. For example, the Zaopin Z1 Pro rules use `3554:F524` for the receiver and `3554:F526` for wired operation. When investigating charging, look up the connection in use at the time.

## The device appears without a percentage

- **Only the receiver is online.** Check whether the mouse is asleep or switched to a different computer. Windows can still see the receiver in either case.
- **A new reading shows only a level.** High, medium and low do not give an exact percentage.
- **The model differs.** Review the [profile checklist](import-profiles.en.md) before trying another rule. A shared ID alone cannot tell you which commands a mouse accepts.

Once the reading updates, [put it on the taskbar](taskbar-battery.en.md).
