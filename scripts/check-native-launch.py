"""Black-box launch and single-instance tests. No application test mode or UI hooks."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import psutil


def main(exe):
    out = Path("artifacts/native").resolve()
    out.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(prefix="normal-launch-", dir=out) as d:
        base = Path(d)
        profile = base / "profile"
        files = [base / "首篇 笔记.md", base / "第二篇 中文#1.markdown"]
        for p in files:
            p.write_text(
                "# " + p.stem + "\n\n普通启动，不启用测试模式", encoding="utf8"
            )
        original = [p.read_bytes() for p in files]
        env = dict(
            os.environ,
            INKDOWN_NATIVE_DATA=str(profile),
            WEBVIEW2_BROWSER_EXECUTABLE_FOLDER=str(base / "unused"),
            WEBVIEW2_USER_DATA_FOLDER=str(base / "unexpected"),
        )
        env.pop("INKDOWN_NATIVE_SCENARIO", None)
        records = []

        def start(args):
            return subprocess.Popen(
                [str(exe), *map(str, args)],
                env=env,
                cwd=str(base),
                stderr=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
            )

        def verify(proc, expected, active=None):
            until = time.monotonic() + 16
            report = {}
            while time.monotonic() < until:
                if proc.poll() is not None:
                    raise RuntimeError("Primary process stopped")
                try:
                    report = json.loads(
                        (profile / "session.json").read_text(encoding="utf8")
                    )
                except (OSError, ValueError):
                    pass
                if report.get("paths") == [
                    str(p) for p in files[:expected]
                ] and report.get("activePath") == str(
                    files[expected - 1 if active is None else active]
                ):
                    break
                time.sleep(0.1)
            else:
                raise TimeoutError(report)
            app = psutil.Process(proc.pid)
            deps = [mod.path.lower() for mod in app.memory_maps()]
            assert not any(
                "webview2" in dll or "msedge.dll" in dll or "libcef.dll" in dll
                for dll in deps
            )
            assert not any(
                "webview2" in child.name().lower()
                for child in app.children(recursive=True)
            )
            assert not (base / "unexpected").exists()
            assert not any(
                (profile / file).exists()
                for file in [
                    "panic.log",
                    "startup-error.txt",
                    "test-profile",
                    "state.json",
                ]
            )
            records.append(
                {
                    "tabs": len(report["paths"]),
                    "active": Path(report["activePath"]).name,
                    "browserModules": 0,
                }
            )

        def stop(proc):
            if proc.poll() is None:
                # Deliberately stop just this test process after session persistence.
                proc.kill()
            proc.wait(timeout=8)

        proc = start(files[:1])
        try:
            verify(proc, 1)
            # Alternate the expected active document so stale session data can
            # never satisfy the next round before the primary drains its inbox.
            for last in (1, 0, 1, 0, 1):
                for path in (files[1 - last], files[last]):
                    second = start([path])
                    try:
                        assert second.wait(timeout=5) == 0
                    finally:
                        stop(second)
                verify(proc, 2, last)
                assert not list((profile / "inbox").glob("*.json"))
        finally:
            stop(proc)
        time.sleep(0.25)
        (profile / "session.json").rename(profile / "session-saved.json")
        # Write the same state back with formatting so we can detect the next save.
        state = json.loads((profile / "session-saved.json").read_text(encoding="utf8"))
        (profile / "session.json").write_text(
            json.dumps(state, indent=4), encoding="utf8"
        )
        proc = start([])
        try:
            until = time.monotonic() + 16
            while time.monotonic() < until:
                if proc.poll() is not None:
                    raise RuntimeError("Restart failed")
                if "\n" not in (profile / "session.json").read_text(encoding="utf8"):
                    break
                time.sleep(0.12)
            else:
                raise TimeoutError("Session not rewritten")
            verify(proc, 2)
        finally:
            stop(proc)
        assert original == [p.read_bytes() for p in files]
        result = dict(
            executable=hashlib.sha256(exe.read_bytes()).hexdigest(),
            sessions=records,
            sourceUnchanged=True,
        )
        (out / "launch-production.json").write_text(
            json.dumps(result, ensure_ascii=False, indent=2), encoding="utf8"
        )
        print(result, flush=True)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
