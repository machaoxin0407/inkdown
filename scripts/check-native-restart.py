"""Simulate a crash, a moved vault, and repeated native launches in an isolated profile."""

from pathlib import Path
import tempfile
import sys
import time
import json
import os
import subprocess


def run(exe):
    output = Path("artifacts/native").resolve()
    output.mkdir(exist_ok=True, parents=True)
    root = Path(tempfile.mkdtemp(dir=output, prefix="restart-"))
    (root / "test-profile").touch()
    env = dict(
        os.environ,
        INKDOWN_NATIVE_DATA=str(root),
        INKDOWN_NATIVE_SCENARIO="lifecycle",
        RUST_BACKTRACE="1",
    )
    print(root, flush=True)
    old = root / "资料库"
    new = root / "已移动的资料库"
    for i in [1, 2, 3, 4]:
        if i == 2:
            old.rename(new)
            (root / "文件夹" / "有冲突.md").write_text("别处修改", encoding="utf8")
            (root / "文件夹" / "已删除.md").unlink()
        if i == 3:
            # Fail loudly if startup erroneously retries the old path.
            (old / ".inkdown").mkdir(parents=True)
            (old / ".inkdown" / "library.db").write_bytes(b"invalid")
        if i == 4:
            assert (old / ".inkdown" / "library.db").read_bytes() == b"invalid"
        (root / "launch").write_text(str(i), encoding="utf8")
        with (root / f"launch-{i}.log").open("wb") as logs:
            proc = subprocess.Popen(
                [str(exe), "--inkdown-self-test"], env=env, stderr=logs, stdout=logs
            )
        try:
            end = time.monotonic() + 45
            while (
                proc.poll() is None
                and time.monotonic() < end
                and not (root / f"passed-{i}").exists()
            ):
                time.sleep(0.05)
            if not (root / f"passed-{i}").exists():
                for name in (
                    "state.json",
                    "failed.txt",
                    "panic.log",
                    "startup-error.txt",
                    f"launch-{i}.log",
                ):
                    if (root / name).exists():
                        print(
                            (root / name).read_text(encoding="utf8", errors="replace")[
                                :1900
                            ]
                        )
                raise RuntimeError(f"failure on launch {i}")
            if i == 1:
                proc.kill()
            proc.wait(timeout=10)
            assert i == 1 or proc.returncode == 0
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
        session = json.loads((root / "session.json").read_text(encoding="utf8"))
        print(
            f"Launch {i} passed. Vault {session['library']!r} missing {session['unavailable']!r}",
            flush=True,
        )
        assert i != 2 or not session["library"] and session["unavailable"] == str(old)
        assert i < 3 or session["library"] == str(new)
    print("Restart and recovery passed")


if __name__ == "__main__":
    run(
        Path(
            sys.argv[1]
            if len(sys.argv) > 1
            else "artifacts/native-opt/release/inkdown-native.exe"
        ).resolve()
    )
