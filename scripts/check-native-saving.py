"""Measure autosave and conflict protection against an isolated native notebook."""

from pathlib import Path
import importlib
import json
import os
import subprocess
import sys
import time
import win32con as win
import win32gui as gui
import win32process

ui = importlib.import_module("check-native-ui")


def run(exe):
    # Generate a real native vault, then restart on just one ordinary-sized note.
    proc, root = ui.start(exe, "workflow", [])
    try:
        proc.wait(timeout=60)
        assert proc.returncode == 0 and (root / "passed").exists()
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    (root / "state.json").rename(root / "workflow.json")
    session = json.loads((root / "session.json").read_text(encoding="utf8"))
    note = next((root / "笔记库").rglob("重命名.md"))
    session.update(
        paths=[str(note)],
        activePath=str(note),
        positions=[dict(path=str(note), mode="Edit")],
    )
    (root / "session.json").write_text(
        json.dumps(session, ensure_ascii=False), encoding="utf8"
    )
    env = dict(
        os.environ, INKDOWN_NATIVE_DATA=str(root), INKDOWN_NATIVE_SCENARIO="events"
    )
    proc = subprocess.Popen([str(exe), "--inkdown-self-test"], env=env)
    try:
        initial = ui.wait(proc, root, 0)
        assert not initial["overlay"] and initial["mode"] == "Edit", initial
        hwnd = ui.window_for(proc.pid)

        def type_one():
            assert win32process.GetWindowThreadProcessId(hwnd)[1] == proc.pid
            gui.PostMessage(hwnd, win.WM_CHAR, ord("测"), 1)

        start = time.monotonic()
        changed = None
        count = 0
        while time.monotonic() - start < 11.25:
            type_one()
            count += 1
            time.sleep(0.23)
            if changed is None and "测" in note.read_text(encoding="utf8"):
                changed = time.monotonic() - start
        assert changed and 9.5 < changed < 11.15, (changed, ui.wait(proc, root, 0))
        stop = time.monotonic()
        while (
            note.read_text(encoding="utf8").count("测") != count
            and time.monotonic() - stop < 4
        ):
            time.sleep(0.05)
        delay = time.monotonic() - stop + 0.23
        assert note.read_text(encoding="utf8").count("测") == count
        assert 1.8 < delay < 3.2, delay
        type_one()
        time.sleep(0.38)
        note.write_text("新磁盘版本", encoding="utf8")
        time.sleep(2.9)
        state = ui.wait(proc, root, 0)
        assert state["dirty"] and note.read_text(encoding="utf8") == "新磁盘版本", state
        snapshots = [
            json.loads(p.read_text(encoding="utf8"))
            for p in (root / "drafts").glob("*.json")
        ]
        assert any(d["content"].count("测") == count + 1 for d in snapshots)
        report = dict(
            continuousSaveSeconds=round(changed, 3),
            idleSaveSeconds=round(delay, 3),
            characters=count,
            externalEditPreserved=True,
            draftRetained=True,
        )
        (root.parent / "autosave.json").write_text(
            json.dumps(report, indent=2), encoding="utf8"
        )
        print(report, flush=True)
        (root / "done").touch()
        proc.wait(timeout=8)
        assert proc.returncode == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve())
