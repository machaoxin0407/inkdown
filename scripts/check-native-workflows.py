"""End-to-end regression tests using a temporary native profile."""

import importlib
import json
from pathlib import Path
import sys
import time
import fitz

ui = importlib.import_module("check-native-ui")


def run(exe, scenario="workflow"):
    proc, root = ui.start(exe, scenario, [])
    try:
        last = -1
        until = time.monotonic() + 120
        while proc.poll() is None and time.monotonic() < until:
            if (root / "state.json").exists():
                report = json.loads((root / "state.json").read_text(encoding="utf8"))
                if report["step"] != last:
                    print(
                        "step",
                        report["step"],
                        report["title"],
                        report["tabs"],
                        report["dirty"],
                        report["error"],
                        flush=True,
                    )
                    last = report["step"]
            time.sleep(0.095)
        if not (root / "passed").is_file():
            for name in [
                "state.json",
                "startup-error.txt",
                "panic.log",
                "log.txt",
                "failed.txt",
            ]:
                if (root / name).exists():
                    print(
                        (root / name).read_text(encoding="utf8", errors="replace")[
                            :2400
                        ]
                    )
            raise RuntimeError(
                f"{scenario} failed at {last} with code {proc.returncode}"
            )
        assert proc.returncode == 0
        if scenario == "workflow":
            doc = fitz.open(root / "export.pdf")
            text = "".join(p.get_text() for p in doc).replace(" ", "").replace("\n", "")
            assert "未保存快照" in text, text
            assert (root / "workspace" / "示例 文档.md").read_text(
                encoding="utf8"
            ) == "外部内容"
            assert "A\n未保存快照Z" == next(
                (root / "笔记库").rglob("重命名.md")
            ).read_text(encoding="utf8")
        if scenario == "features":
            doc = fitz.open(root / "snapshot.pdf")
            assert doc[0].rect.width > doc[0].rect.height
            text = "".join(p.get_text() for p in doc).replace(" ", "").replace("\n", "")
            assert (
                "未保存内容" in text
                and "PDFsnapshot" in text
                and "MODIFIED" not in text
                and "LATE" not in text
            ), text
            original = root / "示例工作区" / "新目标.md"
            assert "未保存内容" not in original.read_text(encoding="utf8")
        print(f"{scenario} passed")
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
        ).resolve(),
        *sys.argv[2:],
    )
