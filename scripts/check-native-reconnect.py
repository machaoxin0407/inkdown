"""Exercise watched root replacement and reconnect on a private temporary tree."""

from contextlib import closing
from pathlib import Path
import importlib
import json
import sqlite3
import sys
import tempfile
import time

ui = importlib.import_module("check-native-ui")


def run(exe):
    base = Path("artifacts/native").resolve()
    base.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="watch-", dir=base) as fixture:
        tree = Path(fixture)
        folder = tree / "移动 工作区"
        folder.mkdir()
        first = folder / "原稿.md"
        first.write_text("原来的内容", encoding="utf8")
        proc, profile = ui.start(exe, "events", [str(folder)])

        def documents():
            try:
                db = next((profile / "indexes").glob("*.db"))
                with closing(
                    sqlite3.connect(db.as_uri() + "?mode=ro", uri=True, timeout=0.5)
                ) as con:
                    return dict(con.execute("SELECT path, body FROM docs"))
            except (StopIteration, sqlite3.OperationalError):
                return {}

        def wait_for(expected, seconds=5):
            start = time.monotonic()
            while time.monotonic() - start < seconds:
                assert proc.poll() is None
                state = ui.wait(proc, profile, 0)
                if (
                    documents() == expected
                    and set(state.get("files") or []) == set(expected)
                    and state["error"] is None
                ):
                    elapsed = round(time.monotonic() - start, 3)
                    print(sorted(expected), elapsed, flush=True)
                    return elapsed
                time.sleep(0.1)
            raise AssertionError((expected, documents(), ui.wait(proc, profile, 0)))

        try:
            ui.wait(proc, profile, 0)
            wait_for({"原稿.md": "原来的内容"})
            first.write_text("监听确认", encoding="utf8")
            initial = wait_for({"原稿.md": "监听确认"})
            detached = folder.rename(tree / "移走的旧目录")
            folder.mkdir()
            (folder / "新稿.md").write_text("替换目录", encoding="utf8")
            current = {"新稿.md": "替换目录"}
            replaced = wait_for(current, 14)
            (detached / "不应收录.md").write_text("旧目录", encoding="utf8")
            (folder / "后续.md").write_text("重新监听", encoding="utf8")
            current["后续.md"] = "重新监听"
            resumed = wait_for(current)
            # Stay unavailable over at least one 10-second health check.
            offline = folder.rename(tree / "断开")
            time.sleep(11.5)
            missing = ui.wait(proc, profile, 0)
            assert missing["error"] and not missing["files"], missing
            (offline / "后续.md").write_text("离线改动", encoding="utf8")
            offline.rename(folder)
            current["后续.md"] = "离线改动"
            connected = wait_for(current, 15)
            (folder / "新稿.md").rename(folder / "改名.md")
            current["改名.md"] = current.pop("新稿.md")
            renamed = wait_for(current)
            assert (detached / "原稿.md").read_text(encoding="utf8") == "监听确认"
            report = dict(
                initialSeconds=initial,
                replacementSeconds=replaced,
                newWatcherSeconds=resumed,
                reconnectedSeconds=connected,
                renameSeconds=renamed,
                detachedExcluded=True,
                treeUpdated=True,
                disconnectNoticeCleared=True,
            )
            (profile.parent / "reconnect.json").write_text(
                json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf8"
            )
            print(report, flush=True)
            (profile / "done").touch()
            proc.wait(timeout=8)
            assert proc.returncode == 0
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve())
