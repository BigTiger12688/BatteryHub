"""Interactive Windows smoke test. Requires pywinauto, pywin32, psutil.

Run with Python 3 and a built BatteryHub.exe path. The default check uses
UI Automation only. Pass --map to check per-display placement without
moving the pointer, or --drag for a real window and cross-screen drag.
Add --tray to verify native tray handles and independent defaults.
Use --visible-tray on Windows 11 with room for all six demo icons to
also verify their actual notification-area positions.
Use --game for manual quiet mode, or --fullscreen to also exercise automatic
activation on each display with a transparent test window owned by the demo.
Run on an unlocked Chinese or English desktop.
"""
import argparse
import ctypes as c
from ctypes import wintypes as w
import os
import re
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from pywinauto import Desktop, mouse
from pywinauto.uia_defines import NoPatternInterfaceError
import win32gui as gui
import win32api
import win32con as con

window = runpy.run_path(str(Path(__file__).with_name("test-window-memory.py")))
owner, wait = window["owner"], window["wait_until"]
host_classes = ("Shell_TrayWnd", "Shell_SecondaryTrayWnd")
keyboard = "Keychron K8 Max"
pointer = "VGN F2 Master"


def controller():
    return window["user"].FindWindowW("BatteryHub.Rust.Demo.LocalTest", None)


def hosts():
    result = []
    gui.EnumWindows(lambda h, _: result.append(h) if gui.GetClassName(h) in host_classes else None, 0)
    return sorted(result, key=lambda h: (gui.GetClassName(h) != host_classes[0], gui.GetWindowRect(h)))


def tray_icons(pid):
    """tray-icon owns one hidden top-level window per live notification icon."""
    handles = set()

    def inspect(hwnd, _):
        if owner(hwnd) == pid and gui.GetClassName(hwnd) == "tray_icon_app":
            handles.add(hwnd)

    gui.EnumWindows(inspect, 0)
    return handles


class NotifyId(c.Structure):
    _fields_ = [("size", w.DWORD), ("window", w.HWND), ("uid", w.UINT), ("guid", c.c_ubyte * 16)]


def visible_positions(pid, expected):
    """Only query this demo's tray windows. A collapsed group shares the chevron rectangle."""
    handles = tray_icons(pid)
    if len(handles) != expected:
        return None
    rect_for = c.windll.shell32.Shell_NotifyIconGetRect
    rect_for.argtypes = [c.POINTER(NotifyId), c.POINTER(w.RECT)]
    rect_for.restype = c.c_long
    host = gui.FindWindow(host_classes[0], None)
    if not host:
        return None
    left, top, right, bottom = gui.GetWindowRect(host)
    positions = set()
    for hwnd in handles:
        # tray-icon uses process-local monotonically increasing IDs.
        # Only a small bounded range can occur in this fresh test process.
        for uid in range(128):
            query, bounds = NotifyId(c.sizeof(NotifyId), hwnd, uid), w.RECT()
            if rect_for(c.byref(query), c.byref(bounds)) != 0:
                continue
            x = (bounds.left + bounds.right) // 2
            y = (bounds.top + bounds.bottom) // 2
            if left <= x < right and top <= y < bottom and bounds.right > bounds.left and bounds.bottom > bounds.top:
                positions.add((x, y))
            break
    return sorted(positions) if len(positions) == expected else None


def badges(pid):
    result = {}

    def inspect(hwnd, _):
        if (owner(hwnd) == pid and gui.IsWindowVisible(hwnd)
                and gui.GetClassName(hwnd) == "BatteryHub.DeviceMeter"):
            title = gui.GetWindowText(hwnd).removeprefix("BatteryHub · ")
            result[title] = (gui.GetParent(hwnd), gui.GetWindowRect(hwnd), hwnd)

    for host in hosts():
        gui.EnumChildWindows(host, inspect, 0)
    gui.EnumWindows(inspect, 0)
    return result


def check_window_drag(pid, handle):
    """Pause midway through a caption drag and reopen the deliberately offset window."""
    user = window["user"]
    work = win32api.GetMonitorInfo(win32api.MonitorFromWindow(handle, 2))["Work"]
    x, y, r, b = gui.GetWindowRect(handle)
    previous = gui.GetCursorPos()
    # Leave the caption grab point on the original monitor, with a quarter
    # of the window past the work area. This also works on negative origins.
    start = ((x + r) // 2, y + round(18 * user.GetDpiForWindow(handle) / 96))
    dx = work[0] - (r - x) // 4 - x
    end = (start[0] + dx, start[1])

    def check_pointer():
        actual = gui.GetCursorPos()
        if actual != end:
            raise RuntimeError(f"Pointer moved during the test: expected {end}, got {actual}")

    try:
        mouse.move(coords=start)
        time.sleep(0.2)
        if owner(handle) != pid or gui.GetAncestor(gui.WindowFromPoint(start), 2) != handle:
            raise RuntimeError("The test window title bar is obscured")
        mouse.press(coords=start)
        try:
            time.sleep(0.1)
            for i in range(1, 25):
                user.SetCursorPos(start[0] + dx * i // 24, start[1])
                time.sleep(0.02)
            time.sleep(0.12)
            paused = gui.GetWindowRect(handle)
            check_pointer()
            assert abs(paused[0] - x - dx) <= 3, (paused, end, start, x, y)
            time.sleep(0.65)
            check_pointer()
            assert gui.GetWindowRect(handle) == paused, "Window moved while the pointer was stationary"
        finally:
            mouse.release(coords=gui.GetCursorPos())
        time.sleep(0.65)
        dropped = gui.GetWindowRect(handle)
        assert abs(dropped[0] - paused[0]) <= 3, (dropped, paused)
        if owner(handle) != pid or not user.PostMessageW(handle, 0x10, 0, 0):
            raise RuntimeError("Could not hide the demo window")
        wait(lambda: not gui.IsWindowVisible(handle), "main window hidden")
        demo = controller()
        if owner(demo) != pid or not user.PostMessageW(demo, 0x8002, 0, 0):
            raise RuntimeError("Could not reopen the demo window")
        wait(lambda: gui.IsWindowVisible(handle), "main window reopened")
        time.sleep(0.4)
        assert gui.GetWindowRect(handle) == dropped
        print("Window held, released and reopened", dropped)
    finally:
        user.SetCursorPos(*previous)
        if owner(handle) == pid:
            user.SetWindowPos(handle, None, x, y, r - x, b - y, 0x14)


def drag(pid, badge, host):
    _, (x, y, r, b), handle = badge
    start = ((x + r) // 2, (y + b) // 2)
    x, y, r, b = gui.GetWindowRect(host)
    target = (x + (r - x) // 5, (y + b) // 2)
    previous = gui.GetCursorPos()
    try:
        mouse.move(coords=start)
        time.sleep(0.2)
        if gui.WindowFromPoint(start) != handle or owner(handle) != pid:
            raise RuntimeError("The test device is obscured")
        mouse.press(coords=start)
        try:
            time.sleep(0.12)
            for i in range(1, 17):
                pos = tuple(a + (b - a) * i // 16 for a, b in zip(start, target))
                window["user"].SetCursorPos(*pos)
                time.sleep(0.035)
            time.sleep(0.2)
        finally:
            mouse.release(coords=target)
        time.sleep(0.7)
        print("Dropped", target, "on", host, gui.GetCursorPos(), badges(pid))
        wait(lambda: badges(pid).get(keyboard, (None,))[0] == host, "secondary taskbar")
    finally:
        window["user"].SetCursorPos(*previous)


def check_popup(pid, expected, other):
    """Hover a taskbar-only device and check the UIA tree of our popup."""
    _, (x, y, r, b), handle = badges(pid)[expected]
    point = ((x + r) // 2, (y + b) // 2)
    if owner(handle) != pid or gui.WindowFromPoint(point) != handle:
        raise RuntimeError("The test device is obscured")
    mouse.move(coords=point)

    def matching_popup():
        candidates = []
        def inspect(h, _):
            if (owner(h) == pid and gui.IsWindowVisible(h)
                    and gui.GetWindowText(h) in ("BatteryHub · 电量", "BatteryHub · Battery")):
                candidates.append(h)
        gui.EnumWindows(inspect, 0)
        for h in candidates:
            view = Desktop(backend="uia").window(handle=h)
            texts = [e.window_text() for e in view.descendants()]
            if (any(expected in s for s in texts)
                    and any(s in ("查看设备详情", "View device details") for s in texts)):
                assert not any(other in s for s in texts), texts
                return h
        return None

    popup = wait(matching_popup, "single-device popup for " + expected)
    print("Single device", expected, gui.GetWindowRect(popup))


def check_fullscreen(pid, main, positions, before):
    """Cover real monitor rectangles without drawing over the desktop or moving the pointer."""
    if owner(main) != pid or gui.GetForegroundWindow() != main:
        raise RuntimeError("The test demo must be in front for --fullscreen")
    dialog = gui.CreateWindowEx(
        con.WS_EX_LAYERED | con.WS_EX_TRANSPARENT | con.WS_EX_TOOLWINDOW,
        "Static", "BatteryHub fullscreen test", con.WS_POPUP, 0, 0, 90, 76, main, 0, 0, None)

    def activated():
        # Cross-thread activation of this owned window can be queued. Keep
        # dispatching messages while waiting, just as during the actual test.
        gui.PumpWaitingMessages()
        return gui.GetForegroundWindow() == dialog and owner(main) == pid

    def active():
        if not activated():
            raise RuntimeError("Test window lost focus during --fullscreen")
        return positions()

    try:
        gui.SetLayeredWindowAttributes(dialog, 0, 0, con.LWA_ALPHA)
        gui.ShowWindow(dialog, con.SW_SHOWNORMAL)
        if gui.GetForegroundWindow() == main:
            gui.SetActiveWindow(dialog)
        wait(activated, "activate test dialog", 2)
        for monitor, _, _ in win32api.EnumDisplayMonitors():
            left, top, right, bottom = win32api.GetMonitorInfo(monitor)["Monitor"]

            def resize(gap):
                active()
                gui.SetWindowPos(dialog, 0, left, top, right - left, bottom - top - gap,
                                 con.SWP_NOACTIVATE | con.SWP_NOZORDER)
                assert gui.GetWindowRect(dialog) == (left, top, right, bottom - gap)

            resize(10)
            # Allow a complete detector cycle to rule out false positives.
            deadline = time.monotonic() + 1.25
            while time.monotonic() < deadline:
                assert active() == before, "near-fullscreen incorrectly entered quiet mode"
                time.sleep(.05)
            resize(0)
            wait(lambda: active() == ({}, []), "hide overlays on fullscreen", 5)
            # A video mode change or short foreground interruption must not
            # restore the pinned window and taskbar badges between samples.
            resize(10)
            deadline = time.monotonic() + .65
            while time.monotonic() < deadline:
                assert active() == ({}, []), "brief focus loss restored desktop widgets"
                time.sleep(.05)
            resize(0)
            deadline = time.monotonic() + 1.25
            while time.monotonic() < deadline:
                assert active() == ({}, []), "transient exit leaked into the game"
                time.sleep(.05)
            resize(10)
            wait(lambda: active() == before, "restore original placements on fullscreen exit", 5)
            print("Automatic fullscreen and restore", (left, top, right, bottom))
    finally:
        if gui.IsWindow(dialog):
            gui.DestroyWindow(dialog)


def check_game(pid, invoke, main, fullscreen):
    """Verify both per-device placements and the pinned panel across quiet mode."""
    def positions():
        panels = []

        def inspect(hwnd, _):
            if (owner(hwnd) == pid and gui.IsWindowVisible(hwnd)
                    and gui.GetWindowText(hwnd) in ("BatteryHub · 电量", "BatteryHub · Battery")):
                panels.append(gui.GetWindowRect(hwnd))

        gui.EnumWindows(inspect, 0)
        return {key: value[:2] for key, value in badges(pid).items()}, panels

    invoke("^(显示规则|Visibility)$", tab=True)
    invoke("^(固定电量列表|Pin device list)$")
    wait(lambda: len(positions()[1]) == 1, "pinned list")
    before = positions()
    assert set(before[0]) == {keyboard, pointer}, before
    invoke("^(游戏模式|Game mode)$")
    invoke("^(始终开启|Always on)$")
    wait(lambda: positions() == ({}, []), "suspend pinned list and taskbar badges")
    toggle = "^(收起桌面浮窗和任务栏图标|Hide desktop widget and taskbar icons)$"
    invoke(toggle)
    wait(lambda: positions() == before, "show overlays in game mode")
    invoke(toggle)
    wait(lambda: positions() == ({}, []), "hide overlays in game mode")
    invoke("^(不开启|Off)$")
    wait(lambda: positions() == before, "restore original positions on exit")
    print("Restored after game mode", before)
    if fullscreen:
        invoke("^(全屏自动|Auto on full screen)$")
        check_fullscreen(pid, main, positions, before)
        invoke("^(不开启|Off)$")


def check(pid, move, layout, tray=False, verify_visibility=False, game=False, fullscreen=False):
    main = wait(lambda: window["main_window"](pid), "demo UI")
    app = Desktop(backend="uia").window(handle=main)

    def invoke(label, tab=False, index=0, menu=False):
        role = "TabItem" if tab else "MenuItem" if menu else "Button"
        element = app.child_window(title_re=label, control_type=role, found_index=index)
        element.wait("exists", timeout=10)
        if owner(main) != pid:
            raise RuntimeError("The demo closed")
        if tab:
            element.select()
        else:
            try:
                element.invoke()
            except (AttributeError, NoPatternInterfaceError):
                try:
                    element.toggle()
                except (AttributeError, NoPatternInterfaceError):
                    # WebView2 maps aria-expanded to ExpandCollapse.
                    pattern = element.wrapper_object().iface_expand_collapse
                    if pattern.CurrentExpandCollapseState == 0:
                        pattern.Expand()
                    else:
                        pattern.Collapse()
        time.sleep(0.35)

    if move:
        app.child_window(title_re="^(设置|Settings)$", control_type="Button").wait("exists", timeout=12)
        check_window_drag(pid, main)
    invoke("^(设置|Settings)$")
    invoke("^(托盘|Tray)$", tab=True)
    placements = "^(设备设置|Device settings)$"
    icons = "^(托盘图标|Tray icons)$"
    invoke(placements, tab=True)
    # Only one device is open at a time. Locate it by its full accessible
    # name, independently of the current order and off-screen controls.
    suffix = r" · (?:设置此设备|Configure device)$"
    names = [m.group(1) for item in app.descendants(control_type="Button")
             if (m := re.match(r"^(.+)" + suffix, item.window_text()))]
    assert pointer in names and keyboard in names, names

    def configure(name):
        invoke("^" + re.escape(name) + suffix)

    taskbar = "^(仅任务栏|Taskbar only)$"
    if tray:
        single = "^(单个图标|Single icon)$"
        individual = "^(每台设备一个图标|One per device)$"
        total = len(names)
        assert total > 2, names
        wait(lambda: len(tray_icons(pid)) == 1, "initial combined tray")
        original_icon = tray_icons(pid)

        def count(expected, reason):
            wait(lambda: len(tray_icons(pid)) == expected, reason)
            current = tray_icons(pid)
            assert original_icon <= current, "permanent menu entry was replaced"
            print("Tray", reason, len(current), sorted(current))
            if verify_visibility and expected > 1:
                locations = wait(lambda: visible_positions(pid, expected), "visible icons: " + reason)
                print("Independent notification area positions", locations)

        invoke(icons, tab=True)
        invoke("^(数字|Digits)$")
        invoke(individual)
        count(total, "separate icons")
        if verify_visibility:
            auto = "^(自动显示托盘图标|Show device icons outside overflow)$"
            invoke(auto)
            invoke(auto)
            count(total, "automatic expansion restored")
        # Go straight to the second device. Then reopen it using its icon,
        # remove the override and verify only that device follows again.
        select = "^(选择设备设计|Choose a device)$"
        keyboard_item = "^" + re.escape(keyboard) + r"\s+(跟随通用|Shared)$"
        invoke(select)
        invoke(keyboard_item, menu=True)
        invoke("^(载入预设|Load preset)$")
        invoke("^(数字|Digits)$", menu=True)
        invoke("^(保存设计|Save design)$")
        invoke("^(设计托盘图标|Design tray icon) · " + re.escape(keyboard) + "$")
        follow = "^(恢复跟随|Use shared)$"
        invoke(follow)
        invoke(follow)
        invoke(select)
        invoke(keyboard_item, menu=True)
        invoke("^(取消设计|Cancel)$")
        count(total, "keyboard follows shared again")
        invoke("^(圆环|Ring)$")
        invoke(single)
        count(1, "back to combined")
        invoke(placements, tab=True)
        configure(keyboard)
        invoke("^(仅系统托盘|Tray only)$")
        count(1, "explicit tray membership")
        invoke(icons, tab=True)
        invoke(individual)
        count(total, "individual again")
        invoke(placements, tab=True)
    configure(pointer)
    invoke(taskbar)
    wait(lambda: pointer in badges(pid), "first badge")
    if tray:
        count(total - 1, "exclude mouse")
    configure(keyboard)
    invoke(taskbar)
    primary = gui.FindWindow(host_classes[0], None)
    wait(lambda: all(badges(pid).get(k, (None,))[0] == primary for k in (pointer, keyboard)),
         "two native taskbar children")
    original = badges(pid)
    if tray:
        count(total - 2, "exclude keyboard")
        invoke(icons, tab=True)
        invoke(single)
        count(1, "only remaining tray devices combined")
        assert badges(pid) == original
        invoke(placements, tab=True)
        configure(keyboard)
    print("Primary", original)
    other = primary
    if layout:
        secondary = [h for h in hosts() if h != primary]
        if not secondary:
            raise RuntimeError("--map requires at least one secondary taskbar")
        invoke("^(位置与大小|Position and size)$")
        for other in secondary:
            output = win32api.GetMonitorInfo(win32api.MonitorFromWindow(other, 2))["Device"]
            number = re.search(r"(\d+)$", output).group(1)
            display = rf"^(显示器|Monitor) {number} · .*%$"
            invoke(display)
            wait(lambda: badges(pid).get(keyboard, (None,))[0] == other, "map to taskbar " + number)
            assert badges(pid)[pointer] == original[pointer]
            print("Mapped keyboard to display", number, badges(pid)[keyboard])
        invoke("^(移到桌面|Move to desktop)$")
        wait(lambda: badges(pid).get(keyboard, (-1,))[0] == 0, "map to desktop")
        assert badges(pid)[pointer] == original[pointer]
        invoke("^(停靠任务栏|Dock on taskbar)$")
        wait(lambda: badges(pid).get(keyboard, (None,))[0] == other, "map back to taskbar")
        assert badges(pid)[pointer] == original[pointer]
    if move:
        other = next((h for h in hosts() if h != primary), None)
        if other is None:
            raise RuntimeError("--drag requires a visible secondary taskbar")
        drag(pid, original[keyboard], other)
        after = badges(pid)
        assert after[pointer] == original[pointer]
        print("Independent placement", after)
        previous = gui.GetCursorPos()
        try:
            check_popup(pid, pointer, keyboard)
            check_popup(pid, keyboard, pointer)
        finally:
            window["user"].SetCursorPos(*previous)
    invoke("^(仅系统托盘|Tray only)$")
    wait(lambda: set(badges(pid)) == {pointer}, "taskbar to tray")
    if tray:
        count(1, "keyboard rejoins combined tray")
    invoke(taskbar)
    wait(lambda: badges(pid).get(keyboard, (None,))[0] == other,
         "restored saved taskbar")
    if game or fullscreen:
        check_game(pid, invoke, main, fullscreen)
    print("PASS")


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--drag", action="store_true")
    mode.add_argument("--map", action="store_true")
    parser.add_argument("--tray", action="store_true")
    parser.add_argument("--visible-tray", action="store_true")
    parser.add_argument("--game", action="store_true",
                        help="Check game mode hiding and restoring all overlays at the same positions")
    parser.add_argument("--fullscreen", action="store_true",
                        help="Also check automatic quiet mode on all monitors (requires foreground)")
    args = parser.parse_args()
    if controller():
        raise RuntimeError("An isolated test demo is already running")
    with tempfile.TemporaryDirectory(prefix="batteryhub-taskbar-", ignore_cleanup_errors=True) as profile:
        binary = args.exe.resolve(strict=True)
        tray = args.tray or args.visible_tray
        if tray:
            # Windows keys icon visibility by full executable path. Isolate
            # that preference as well as WebView2 and demo settings.
            binary = Path(shutil.copyfile(binary, Path(profile) / "BatteryHub.exe"))
        process = subprocess.Popen([str(binary), "--demo"],
                                   env=dict(os.environ, BATTERYHUB_TEST_DEMO="1",
                                            WEBVIEW2_USER_DATA_FOLDER=profile))
        try:
            wait(lambda: owner(controller()) == process.pid, "test controller")
            check(process.pid, args.drag, args.map, tray, args.visible_tray, args.game, args.fullscreen)
        finally:
            if process.poll() is None and owner(controller()) == process.pid:
                window["user"].PostMessageW(controller(), 0x8003, 0, 0)
                process.wait(timeout=15)


if __name__ == "__main__":
    run()
