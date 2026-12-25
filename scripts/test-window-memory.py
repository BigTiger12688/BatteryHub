"""Measure an isolated --demo session on Windows. Requires Python 3 + psutil.

Run once per build. A demo window appears briefly. No input is synthesized.
Only HWNDs owned by the new demo PID receive window messages. Sum of process
working sets counts shared pages more than once, so report private bytes too.
Pass --idle to check release after the 30-second grace period and reopen,
or --baseline to measure a pre-optimization build at the same intervals.
"""
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import psutil

user = c.WinDLL("user32", use_last_error=True)
user.FindWindowW.restype = w.HWND
user.FindWindowW.argtypes = [w.LPCWSTR, w.LPCWSTR]
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.IsWindowVisible.argtypes = user.IsIconic.argtypes = [w.HWND]
user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
user.ShowWindowAsync.argtypes = [w.HWND, c.c_int]
user.GetWindowRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
user.SetWindowPos.argtypes = [w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT]
user.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)


def owner(hwnd):
    pid = w.DWORD()
    if hwnd:
        user.GetWindowThreadProcessId(hwnd, c.byref(pid))
    return pid.value


def controller():
    return user.FindWindowW("BatteryHub.Rust.Demo", None)


def main_window(pid):
    result = []

    @callback
    def check(hwnd, _):
        if owner(hwnd) == pid:
            title = c.create_unicode_buffer(256)
            user.GetWindowTextW(hwnd, title, len(title))
            if title.value.startswith("BatteryHub · ") and user.IsWindowVisible(hwnd):
                result.append(hwnd)
        return True

    user.EnumWindows(check, 0)
    return result[0] if result else None


def wait_until(probe, label, timeout=15):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        result = probe()
        if result:
            return result
        time.sleep(0.03)
    raise RuntimeError("Timed out waiting for " + label)


def measure(pid, stage):
    time.sleep(5)
    root = psutil.Process(pid)
    processes = [root] + root.children(recursive=True)
    stats = []
    for proc in processes:
        try:
            m = proc.memory_info()
            stats.append((proc.name(), m.rss, m.private))
        except psutil.NoSuchProcess:
            continue
    print(json.dumps(dict(
        stage=stage,
        pid=pid,
        webview2=sum(name.lower() == "msedgewebview2.exe" for name, _, _ in stats),
        sum_working_set_mib=round(sum(row[1] for row in stats) / 2**20, 1),
        private_bytes_mib=round(sum(row[2] for row in stats) / 2**20, 1),
    )), flush=True)


def exercise(binary, profile):
    if controller():
        raise RuntimeError("A separate demo is open. No actions taken.")
    env = dict(os.environ, WEBVIEW2_USER_DATA_FOLDER=profile)
    proc = subprocess.Popen([binary, "--demo", "--tray"], env=env)
    pid = proc.pid
    try:
        wait_until(lambda: owner(controller()) == pid, "test controller")
        measure(pid, "tray")
        start = time.monotonic()
        subprocess.run([binary, "--demo", "--history"], env=env, timeout=10, check=True)
        hwnd = wait_until(lambda: main_window(pid), "visible history window")
        print("visible_ms", round((time.monotonic() - start) * 1000), flush=True)
        measure(pid, "main")
        assert owner(hwnd) == pid and user.PostMessageW(hwnd, 0x10, 0, 0)
        wait_until(lambda: not user.IsWindowVisible(hwnd), "hidden main")
        measure(pid, "hidden")
        if {"--idle", "--baseline"}.intersection(sys.argv[2:]):
            time.sleep(27)
            measure(pid, "idle")
        if "--idle" in sys.argv[2:]:
            assert owner(controller()) == pid and owner(hwnd) != pid
            subprocess.run([binary, "--demo"], env=env, timeout=10, check=True)
            hwnd = wait_until(lambda: main_window(pid), "re-created window")
            time.sleep(1)
            assert owner(hwnd) == pid and user.PostMessageW(hwnd, 0x10, 0, 0)
            wait_until(lambda: not user.IsWindowVisible(hwnd), "hidden again")
        for action in ("hidden", "minimized", "offscreen"):
            if action == "minimized":
                assert owner(hwnd) == pid
                user.ShowWindowAsync(hwnd, 6)
                wait_until(lambda: user.IsIconic(hwnd), "minimize")
            if action == "offscreen":
                assert owner(hwnd) == pid
                user.SetWindowPos(hwnd, None, -20000, -20000, 0, 0, 0x15)
            assert owner(controller()) == pid
            subprocess.run([binary, "--demo"], env=env, timeout=10, check=True)
            wait_until(lambda: user.IsWindowVisible(hwnd) and not user.IsIconic(hwnd), action)
            time.sleep(0.25)
            rect = w.RECT()
            user.GetWindowRect(hwnd, c.byref(rect))
            print(action, "same_visible_hwnd", owner(hwnd) == pid, "x", rect.left, "y", rect.top, flush=True)
            if "--idle" in sys.argv[2:]:
                assert owner(hwnd) == pid and rect.left != -20000 and rect.top != -20000
    finally:
        if proc.poll() is None and owner(controller()) == pid:
            user.PostMessageW(controller(), 0x8003, 0, 0)
            proc.wait(timeout=15)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="BatteryHub-demo-", ignore_cleanup_errors=True) as profile:
        exercise(str(Path(sys.argv[1]).resolve(strict=True)), profile)
        time.sleep(1)
