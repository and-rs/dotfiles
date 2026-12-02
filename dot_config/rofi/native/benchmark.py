import argparse
import os
from pathlib import Path
import re
import selectors
import signal
import statistics
import subprocess
import sys
import tempfile
import time


LAUNCHER = Path(__file__).resolve().parents[1] / "executable_rofi_menu"
TABS = ("drun", "desktop", "calc", "power")


def measure(launcher, tab, cache, pidfile):
    start = time.monotonic()
    with subprocess.Popen(
        [launcher, "launch", tab, "-pid", pidfile, "-cache-dir", cache],
        env=dict(os.environ, WAYLAND_DEBUG="client", ROFI_LAST_MODE_FILE=str(Path(cache) / "last-mode")),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        start_new_session=True,
    ) as process, selectors.DefaultSelector() as selector:
        selector.register(process.stderr, selectors.EVENT_READ)
        pending = b""
        surface = None
        attached = False
        first_frame = None
        keyboard_focus = None
        deadline = start + 3
        recent = []
        try:
            while selector.select(max(0, deadline - time.monotonic())):
                chunk = os.read(process.stderr.fileno(), 65536)
                if not chunk:
                    break
                *lines, pending = (pending + chunk).split(b"\n")
                for line in lines:
                    recent = (recent + [line])[-5:]
                    match = re.search(rb"get_layer_surface\([^,]+, (wl_surface#\d+), [^,]+, \d+, \"rofi\"", line)
                    if match:
                        surface = match[1]
                    if surface and surface + b".attach(wl_buffer#" in line:
                        attached = True
                    now = time.monotonic()
                    if first_frame is None and attached and surface + b".commit()" in line:
                        first_frame = 1000 * (now - start)
                        deadline = min(deadline, now + 0.3)
                    if (keyboard_focus is None and surface and b"wl_keyboard#" in line
                            and b".enter(" in line and surface + b"," in line):
                        keyboard_focus = 1000 * (now - start)
                    if first_frame is not None and keyboard_focus is not None:
                        return first_frame, keyboard_focus
                if time.monotonic() >= deadline:
                    break
            if first_frame is not None:
                return first_frame, keyboard_focus
            details = b"\n".join(recent).decode(errors="replace")
            raise RuntimeError(f"{tab} did not render within 3 seconds:\n{details}")
        finally:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass


def main():
    parser = argparse.ArgumentParser(description="Measure Rofi first paint under Wayland.")
    parser.add_argument("runs", nargs="?", type=int, default=7)
    parser.add_argument("--launcher", type=Path, default=LAUNCHER)
    args = parser.parse_args()
    if not os.environ.get("WAYLAND_DISPLAY"):
        sys.exit("Run the Rofi benchmark from your Wayland session.")
    launcher = args.launcher.resolve()
    if not launcher.is_file():
        sys.exit("Build the launcher first with just rofi_build.")
    if args.runs < 1:
        sys.exit("The sample count must be positive.")
    samples = {tab: [] for tab in TABS}
    with tempfile.TemporaryDirectory(prefix="rofi_benchmark_") as temporary:
        pidfile = Path(temporary) / "rofi.pid"
        for sample in range(args.runs):
            offset = sample % len(TABS)
            for tab in TABS[offset:] + TABS[:offset]:
                samples[tab].append(measure(launcher, tab, temporary, pidfile))
    for tab, timings in samples.items():
        paint = [frame for frame, _ in timings]
        focus = [focus for _, focus in timings if focus is not None]
        focus_summary = "focus not observed"
        if focus:
            focus_summary = f"{statistics.median(focus):.0f} ms median to focus (n={len(focus)})"
        print(f"{tab:8s} {statistics.median(paint):.0f} ms median to paint "
              f"({min(paint):.0f}–{max(paint):.0f} ms, n={len(paint)}); {focus_summary}")


if __name__ == "__main__":
    main()
