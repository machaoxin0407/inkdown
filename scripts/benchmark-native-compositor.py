"""Reference for Windows GPUI 0.3's DwmFlush wait, with no application window.

This measures only the timing of a blocking call. It does not measure physical
presentation, and the reference process does not paint a frame.
"""

import ctypes
import json
from pathlib import Path
import statistics
import sys
import time


def sample(flush):
    for _ in range(5):
        if flush():
            raise RuntimeError("DwmFlush failed during warmup")
    timings = []
    previous = time.perf_counter_ns()
    for _ in range(180):
        if flush():
            raise RuntimeError("DwmFlush failed during measurement")
        now = time.perf_counter_ns()
        timings.append((now - previous) / 1e6)
        previous = now
    return {
        "intervalsPerSecond": 1000 / statistics.mean(timings),
        "medianMs": statistics.median(timings),
        "maxMs": max(timings),
        "under1Ms": sum(t < 1 for t in timings),
        "over25Ms": sum(t > 25 for t in timings),
        "valuesMs": timings,
    }


def main():
    if sys.platform != "win32":
        raise SystemExit("This test needs Windows DWM.")
    flush = ctypes.WinDLL("dwmapi").DwmFlush
    flush.argtypes = []
    flush.restype = ctypes.c_long
    winmm = ctypes.WinDLL("winmm")
    precise = winmm.timeBeginPeriod(1) == 0
    try:
        runs = [sample(flush) for _ in range(3)]
    finally:
        if precise:
            winmm.timeEndPeriod(1)
    result = {
        "method": "DwmFlush without application rendering",
        "timerPeriodRequested": precise,
        "runs": runs,
    }
    out = Path("artifacts/native")
    out.mkdir(exist_ok=True, parents=True)
    (out / "compositor.json").write_text(
        json.dumps(result, indent=2) + "\n", encoding="utf8"
    )
    for run in runs:
        print({k: v for k, v in run.items() if k != "valuesMs"})


if __name__ == "__main__":
    main()
