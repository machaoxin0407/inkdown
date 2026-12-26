"""Send only window-targeted messages to a test process. Never inject global input."""

from pathlib import Path
import os
import importlib
import ctypes
import sys
import time
import json
import subprocess
import win32con as win
import win32gui as gui
import win32process

ui = importlib.import_module("check-native-ui")


def run(exe):
    proc, root = ui.start(exe, "events", [])

    def state():
        return ui.wait(proc, root, 0)

    def snap(label):
        ui.capture(hwnd, root / (label + ".png"))

    def until(label, fn, seconds=6):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            st = state()
            if fn(st):
                print(
                    label,
                    st["title"],
                    st["mode"],
                    st["zoom"],
                    st["side"],
                    st["overlay"],
                    st["error"],
                    flush=True,
                )
                return st
            time.sleep(0.07)
        snap("failed-" + label)
        raise RuntimeError((label, state()))

    def send(code, wparam, lparam):
        assert win32process.GetWindowThreadProcessId(hwnd)[1] == proc.pid
        gui.PostMessage(hwnd, code, wparam, lparam)

    def click(x, y):
        x, y = int(scale * x), int(scale * y)
        where = (x & 65535) | (y << 16)
        send(win.WM_MOUSEMOVE, 0, where)
        time.sleep(0.08)
        send(win.WM_LBUTTONDOWN, 1, where)
        time.sleep(0.05)
        send(win.WM_LBUTTONUP, 0, where)
        time.sleep(0.08)

    def type_string(s):
        for c in s:
            send(win.WM_CHAR, ord(c), 1)
            time.sleep(0.04)

    def escape():
        send(win.WM_KEYDOWN, win.VK_ESCAPE, 0x10001)
        send(win.WM_KEYUP, win.VK_ESCAPE, 0xC0010001)

    def second(path):
        env = dict(
            os.environ, INKDOWN_NATIVE_DATA=str(root), INKDOWN_NATIVE_SCENARIO="events"
        )
        subprocess.run([str(exe), str(path)], env=env, check=True, timeout=8)

    try:
        state()
        hwnd = ui.window_for(proc.pid)
        scale = ctypes.windll.user32.GetDpiForWindow(hwnd) / 96
        left, top, r, b = gui.GetClientRect(hwnd)
        w, h = (r - left) / scale, (b - top) / scale
        print("window", w, h, scale, flush=True)
        time.sleep(0.35)
        click(159, 65)
        until("outline", lambda s: s["side"] == "Outline")
        click(w - 210, 65)
        until("split", lambda s: s["mode"] == "Split")
        click(w - 31, h - 16)
        until("zoom", lambda s: s["zoom"] == 110)
        click(w / 2, 24)
        until("quick", lambda s: s["overlay"])
        type_string("abc")
        time.sleep(0.33)
        snap("quick-input")
        escape()
        until("dismiss", lambda s: not s["overlay"])
        click(w - 28, 65)
        until("menu", lambda s: s["overlay"])
        click(400, 320)
        until("outside", lambda s: not s["overlay"])
        click(291, 65)
        until("settings", lambda s: s["overlay"])
        escape()
        until("dismiss-settings", lambda s: not s["overlay"])
        path = root / "测试 文档 #1.md"
        path.write_text("# 一段中文\n\n正文\n", encoding="utf8")
        second(path)
        until(
            "second-instance",
            lambda s: s["tabs"] == 2 and s["title"].startswith(path.name),
        )
        second(path)
        time.sleep(0.95)
        assert state()["tabs"] == 2
        click(w - 243, 65)
        before = until("edit", lambda s: s["mode"] == "Edit")
        type_string("abc测试")
        until(
            "typing",
            lambda s: s["dirty"] and s["characters"] == before["characters"] + 5,
        )
        snap("edit")
        time.sleep(1.45)
        drafts = list((root / "drafts").glob("*.json"))
        assert len(drafts) == 1
        draft = json.loads(drafts[0].read_text(encoding="utf8"))
        assert draft["content"].startswith("abc测试"), draft["content"]
        send(win.WM_CLOSE, 0, 0)
        until("quit-check", lambda s: s["overlay"])
        snap("unsaved")
        escape()
        until("quit-cancel", lambda s: not s["overlay"] and s["dirty"])
        click(w - 85, 65)
        until("save", lambda s: not s["dirty"])
        assert path.read_text(encoding="utf8").startswith("abc测试")
        assert not list((root / "drafts").glob("*.json"))
        (root / "done").touch()
        proc.wait(timeout=10)
        assert proc.returncode == 0
        print("Native events OK")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


if __name__ == "__main__":
    run(
        Path(
            sys.argv[1]
            if len(sys.argv) > 1
            else "artifacts/native-opt/release/inkdown-native.exe"
        ).resolve()
    )
