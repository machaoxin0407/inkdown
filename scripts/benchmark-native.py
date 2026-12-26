"""Reproduce the native offline UI benchmark using the 0.5.0 baseline fixtures."""

import ctypes
import hashlib
import importlib
import json
import math
from pathlib import Path
import platform
import os
import statistics
import sys
import time
import psutil

ui = importlib.import_module("check-native-ui")


def stats(values):
    values = [round(v, 3) for v in values]
    # Match phase1-baseline.mjs, including the upper middle sample for even counts.
    return dict(
        median=sorted(values)[len(values) // 2],
        p95=sorted(values)[math.ceil(0.95 * len(values)) - 1],
        maximum=max(values),
        values=values,
    )


def inspect_memory(pid):
    parent = psutil.Process(pid)
    processes = [parent, *parent.children(recursive=True)]
    return {
        str(p.pid): dict(name=p.name(), workingSetPrivate=p.memory_full_info().uss)
        for p in processes
        if p.is_running()
    }


def sample(root):
    for mb, f in [(1, "sample.md"), (5, "5.md"), (10, "large.md"), (32, "32.md")]:
        header = b"# Benchmark\n\n"
        unit = ("中文阅读性能测试。" * 40 + "\n\n").encode()
        repeats, pad = divmod(mb * 1024**2 - len(header), len(unit))
        (root / f).write_bytes(header + unit * repeats + b"a" * pad)
    (root / "scroll.md").write_text(
        "# Benchmark\n\n" + "## 段落\n\n阅读与滚动测试。\n\n" * 100,
        encoding="utf8",
        newline="\n",
    )


def run(exe, short, out=Path("artifacts/native/benchmark.json")):
    info = dict(
        exeSha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
        windows=platform.platform(),
        cpu=platform.processor(),
        ram=psutil.virtual_memory().total,
        launch="new profile, OS cache retained",
        idleSeconds=2 if short else 30,
    )
    ms = []
    for _ in range(1 if short else 5):
        before = time.perf_counter()
        proc, root = ui.start(exe, "launch", [])
        try:
            while not (root / "first-frame").exists():
                if proc.poll() is not None or time.perf_counter() - before > 15:
                    raise RuntimeError("first-frame failed")
                time.sleep(0.003)
            ms.append((time.perf_counter() - before) * 1000)
            (root / "done").touch()
            proc.wait(timeout=12)
            assert proc.returncode == 0
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
    info["firstFrameMs"] = stats(ms)
    print("launch", info["firstFrameMs"], flush=True)
    fixture = (
        Path(sys.argv[2])
        if len(sys.argv) > 2 and sys.argv[2] != "--short"
        else Path("artifacts/native/benchmark-notes")
    )
    if not fixture.exists():
        create_fixture(fixture)
    os.environ["INKDOWN_NATIVE_BENCH_NOTES"] = str(fixture.resolve())
    proc, root = ui.start(exe, "benchmark", [])
    try:
        sample(root)
        ui.wait(proc, root, 1)
        hwnd = ui.window_for(proc.pid)
        info["scale"] = ctypes.windll.user32.GetDpiForWindow(hwnd) / 96
        info["bounds"] = ui.win32gui.GetClientRect(hwnd)
        info["sourceHashes"] = {
            f.name: hashlib.sha256(f.read_bytes()).hexdigest()
            for f in root.glob("*.md")
        }
        time.sleep(info["idleSeconds"])
        info["memory"] = inspect_memory(proc.pid)
        info["idleMiB"] = sum(
            m["workingSetPrivate"] for m in info["memory"].values()
        ) / (1024**2)
        print("idle", info["idleMiB"], flush=True)
        (root / "measure").touch()
        last = -1
        while proc.poll() is None:
            try:
                state = json.loads((root / "state.json").read_text(encoding="utf8"))
            except (OSError, ValueError):
                time.sleep(0.04)
                continue
            if last != state["step"]:
                last = state["step"]
                print(
                    last,
                    state["elapsedMs"],
                    state["title"],
                    state["top"],
                    "frames",
                    len(state["frames"]),
                    "inputs",
                    len(state["latencies"]),
                    flush=True,
                )
            time.sleep(0.12)
        if not (root / "passed").exists():
            for name in ("panic.log", "startup-error.txt", "log.txt", "failed.txt"):
                if (root / name).exists():
                    print(
                        (root / name).read_text(encoding="utf8", errors="replace")[
                            :2000
                        ]
                    )
            raise RuntimeError(
                f"Benchmark failure at {last} with code {proc.returncode}"
            )
        state = json.loads((root / "state.json").read_text(encoding="utf8"))
        assert proc.returncode == 0
        assert (
            len(state["opens"]) == 9
            and len(state["latencies"]) == 250
            and len(state["frames"]) == 900
            and len(state["parseMs"]) == 9
            and len(state["searchMs"]) == 10
        )
        info["parse1MiBMs"] = stats(state["parseMs"][:5])
        info["otherParseMs"] = dict(
            zip(("10MiB", "1MiB", "5MiB", "32MiB"), state["parseMs"][5:])
        )
        info["workspaceScanMs"] = state["indexMs"]
        info["workspaceHitMs"] = stats(state["searchMs"][:5])
        info["workspaceMissMs"] = stats(state["searchMs"][5:])
        info["open1MiBMs"] = stats(state["opens"][:5])
        info["otherOpensMs"] = dict(
            zip(("10MiB", "1MiB", "5MiB", "32MiB"), state["opens"][5:])
        )
        for i, mode in enumerate(
            ["manual10", "live10", "live1", "manual5", "manual32"]
        ):
            info[mode + "InputMiBMs"] = stats(state["latencies"][50 * i : 50 * i + 50])
        for i, size in enumerate(["Ordinary", "10MiB", "1MiB", "5MiB", "32MiB"]):
            frames = state["frames"][180 * i : 180 * i + 180]
            info["scroll" + size] = dict(
                **stats(frames),
                fps=1000 / statistics.mean(frames),
                over25Ms=sum(x > 25 for x in frames),
                px=1440,
            )
        info["cancelledParse"] = True
        out.write_text(json.dumps(info, indent=2, ensure_ascii=False), encoding="utf8")
        for k, v in info.items():
            print(
                k,
                {key: val for key, val in v.items() if key != "values"}
                if isinstance(v, dict)
                else v,
            )
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


def create_fixture(folder):
    folder.mkdir(parents=True)
    for n in range(10000):
        (folder / f"{n}.md").write_text(
            f"# Note {n}\n\n" + ("目标词" if n % 500 == 0 else "样例内容"),
            encoding="utf8",
            newline="\n",
        )


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fixtures"]:
        create_fixture(Path(sys.argv[2]))
    else:
        run(
            Path(
                sys.argv[1]
                if len(sys.argv) > 1
                else "artifacts/native-static/x86_64-pc-windows-msvc/release/inkdown-native.exe"
            ).resolve(),
            "--short" in sys.argv,
            Path(sys.argv[sys.argv.index("--output") + 1])
            if "--output" in sys.argv
            else Path("artifacts/native/benchmark.json"),
        )
