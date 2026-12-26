"""Capture only our isolated GPUI test window, never the desktop."""

from pathlib import Path
import ctypes
import json
import os
import subprocess
import sys
import tempfile
import time
import win32gui
import win32process
import win32ui
import psutil
from PIL import Image

user32 = ctypes.windll.user32
user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))


def window_for(pid):
    found = []

    def inspect(hwnd, _):
        if win32process.GetWindowThreadProcessId(hwnd)[
            1
        ] == pid and win32gui.IsWindowVisible(hwnd):
            x, y, r, b = win32gui.GetWindowRect(hwnd)
            if r - x > 500 and b - y > 400:
                found.append(hwnd)

    win32gui.EnumWindows(inspect, None)
    return found[0] if found else None


def capture(hwnd, output):
    left, top, r, b = win32gui.GetWindowRect(hwnd)
    w, h = r - left, b - top
    dc = win32gui.GetWindowDC(hwnd)
    source = win32ui.CreateDCFromHandle(dc)
    memory = source.CreateCompatibleDC()
    bitmap = win32ui.CreateBitmap()
    bitmap.CreateCompatibleBitmap(source, w, h)
    old = memory.SelectObject(bitmap)
    try:
        assert user32.PrintWindow(hwnd, memory.GetSafeHdc(), 2)
        im = Image.frombuffer(
            "RGB", (w, h), bitmap.GetBitmapBits(True), "raw", "BGRX", 0, 1
        )
        im.save(output)
        im.thumbnail((1220, 850))
        im.save(output.with_suffix(".preview.png"))
    finally:
        memory.SelectObject(old)
        win32gui.DeleteObject(bitmap.GetHandle())
        memory.DeleteDC()
        source.DeleteDC()
        win32gui.ReleaseDC(hwnd, dc)


def start(exe, scenario, args):
    root = Path("artifacts/native").resolve()
    root.mkdir(parents=True, exist_ok=True)
    profile = Path(tempfile.mkdtemp(prefix="test-", dir=root))
    (profile / "test-profile").touch()
    (root / "last-test.txt").write_text(str(profile), encoding="utf8")
    env = dict(
        os.environ,
        INKDOWN_NATIVE_DATA=str(profile),
        INKDOWN_NATIVE_SCENARIO=scenario,
        RUST_BACKTRACE="1",
    )
    print(profile, flush=True)
    proc = subprocess.Popen(
        [str(exe), "--inkdown-self-test", *args],
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=(profile / "log.txt").open("wb"),
    )
    return proc, profile


def wait(proc, profile, step, timeout=25):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if proc.poll() is not None:
            for log in ["startup-error.txt", "panic.log", "failed.txt", "log.txt"]:
                if (profile / log).is_file():
                    print(
                        (profile / log).read_text(encoding="utf8", errors="replace")[
                            :1400
                        ]
                    )
            raise RuntimeError(
                f"window exited at step {step}, status {proc.returncode}"
            )
        state = profile / "state.json"
        if state.exists():
            try:
                report = json.loads(state.read_text(encoding="utf8"))
            except (OSError, ValueError):
                time.sleep(0.04)
                continue
            if report["step"] >= step:
                return report
        time.sleep(0.06)
    raise TimeoutError(step)


def run(exe):
    proc, profile = start(exe, "layout", [])
    try:
        for step, label in enumerate(
            [
                "files",
                "outline",
                "split",
                "dark",
                "pdf",
                "preferences",
                "narrow",
                "graphics",
                "quick",
                "menu",
                "drawer",
                "dpi100",
                "dpi125",
                "dpi150",
                "books",
                "books-dark",
                "tags",
                "conflict",
                "replace",
            ]
        ):
            state = wait(proc, profile, step)
            if step in (4, 7, 14, 15):
                start_wait = time.monotonic()
                while time.monotonic() < start_wait + 35:
                    state = wait(proc, profile, step)
                    if (
                        step == 4
                        and state["pdf"]
                        and not state["pdf"][0]
                        and state["pdf"][1] > 0
                    ):
                        break
                    if (
                        step in (14, 15)
                        and not state["graphics"][0]
                        and state["graphics"][1] >= 1
                        and state["tabs"] > 1
                    ):
                        break
                    if (
                        step == 7
                        and not state["graphics"][0]
                        and state["graphics"][1] >= 2
                    ):
                        break
                    time.sleep(0.2)
                else:
                    raise TimeoutError(state)
                assert not (state["pdf"] if step == 4 else state["graphics"])[2], state
            if step in (10, 11, 12, 13, 16):
                until = time.monotonic() + 10
                factor = {11: 1.0, 12: 1.25, 13: 1.50}.get(step)
                while time.monotonic() < until:
                    state = wait(proc, profile, step)
                    if step == 10 and state["drawer"] and state["viewport"][0] < 920:
                        break
                    if step == 16 and state["hits"] == 1:
                        break
                    if factor and state["scale"] == factor:
                        break
                    time.sleep(0.08)
                else:
                    raise TimeoutError(state)
            if step == 17:
                assert state["overlay"] and state["dirty"], state
            print(label, state, flush=True)
            assert not state["error"]
            time.sleep(0.65)
            hwnd = window_for(proc.pid)
            if not hwnd:
                raise RuntimeError("No test window")
            capture(hwnd, profile / (label + ".png"))
            if step == 0:
                modules = [d.path for d in psutil.Process(proc.pid).memory_maps()]
                assert not any(
                    "webview2" in p.lower() or "msedge.dll" in p.lower()
                    for p in modules
                )
                (profile / "modules.txt").write_text(
                    "\n".join(modules), encoding="utf8"
                )
            (profile / f"next-{step}").touch()
        proc.wait(timeout=6)
        assert proc.returncode == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


if __name__ == "__main__":
    run(
        Path(
            sys.argv[1]
            if len(sys.argv) > 1
            else "artifacts/native-target/debug/inkdown-native.exe"
        ).resolve()
    )
