import base64
import json
import os
from pathlib import Path
import shlex
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
import unittest


LAUNCHER = Path(__file__).resolve().parents[1] / "executable_rofi_menu"
PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAACklEQVR4nGMAAQAABQABDQottAAAAABJRU5ErkJggg==")
PPM = b"P6\n1 1\n255\n\xff\x00\x00"
TOOLS = ("niri", "slurp", "grim", "satty", "notify-send", "gpu-screen-recorder", "gsr-cli")


def event(*data):
    line = json.dumps(data) + "\n"
    with open(Path(os.environ["FIXTURE"]) / "events", "a") as log:
        log.write(line)


def eventually(predicate, timeout=4):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if result := predicate():
            return result
        time.sleep(0.01)
    raise AssertionError("Expected capture event did not occur")


def fixture(tool, args):
    mode = os.environ.get("FIXTURE_MODE", "")
    root = Path(os.environ["FIXTURE"])
    if tool == "png_writer":
        with Path(args[0]).open("wb") as image:
            image.write(PNG[:10])
            image.flush()
            time.sleep(0.07)
            if mode != "bad_png":
                image.write(PNG[10:])
        return 0
    if tool == "niri":
        event(tool, args)
        subprocess.Popen([sys.executable, __file__, "--fixture", "png_writer", args[-1]],
                         stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return 0
    if tool == "slurp":
        if mode == "cancel_region":
            return 1
        print("2,3 0x7" if mode == "invalid_region" else "-2,3 4x7")
        return 0
    if tool == "grim":
        event(tool, args)
        if mode == "grim_failure":
            return 1
        sys.stdout.buffer.write(PPM)
        return 0
    if tool == "satty":
        image = sys.stdin.buffer.read() if args[-1] == "-" else Path(args[-1]).read_bytes()
        event(tool, args, image.hex())
        return int(mode == "satty_failure")
    if tool == "notify-send":
        event("notify", *args[args.index("--") + 1:], "critical" if "critical" in args else "normal")
        return 0
    if tool == "gsr-cli":
        if args == ["--help"]:
            return 0
        event(tool, args)
        with socket.socket(socket.AF_UNIX) as client:
            client.connect(args[1])
            client.sendall(b'{"id":1,"name":"stop"}\n')
            with client.makefile("rb") as stream:
                reply = json.loads(stream.readline())
                print(reply["data"])
        return 0
    event(tool, args)
    if mode == "unsupported_monitor":
        print(f'display "{args[args.index("-w") + 1]}" not found, expected one of:', file=sys.stderr)
        print("DP-2", file=sys.stderr)
        return 1
    if mode == "kms_failure":
        print("gsr-kms-server is missing sys_admin cap", file=sys.stderr)
        return 1
    if mode == "cancel_portal":
        print("desktop portal capture was canceled by the user", file=sys.stderr)
        return 1
    output = Path(args[args.index("-o") + 1])
    address = Path(args[args.index("-ipc") + 1])
    with socket.socket(socket.AF_UNIX) as server:
        server.bind(str(address))
        server.listen(8)
        server.settimeout(4)
        event("recorder_listening", str(address))
        if mode == "gated":
            eventually(lambda: (root / "allow_frame").exists())
        if mode != "setup_cancel":
            Path(str(output) + ".ts").write_text("monotonic_microsec\trealtime_microsec\n1\t2\n")
        if mode == "early_exit":
            eventually(lambda: (root / "allow_exit").exists())
            return 1
        while True:
            client, _ = server.accept()
            with client, client.makefile("rb") as stream:
                if not stream.readline():
                    continue  # Status probes connect without sending a command.
                event("backend_stop", str(output))
                if mode == "setup_cancel":
                    client.sendall(b'{"data":""}\n')
                    return 0
                if mode == "gated":
                    eventually(lambda: (root / "allow_save").exists())
                if mode != "missing_output":
                    output.write_bytes(b"mock finalized MP4" if mode != "empty_output" else b"")
                returned = str(output) if mode != "wrong_output" else str(root / "wrong.mp4")
                client.sendall((json.dumps({"data": returned}) + "\n").encode())
                return 0


class NiriFixture(socketserver.StreamRequestHandler):
    def handle(self):
        for line in self.rfile:
            name = json.loads(line)
            values = {
                "Layers": self.server.layers,
                "FocusedOutput": {"name": "DP-1"},
                "Workspaces": [],
                "Windows": [],
                "Outputs": {},
            }
            self.wfile.write((json.dumps({"Ok": {name: values[name]}}) + "\n").encode())


class CaptureTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="rofi_cap_")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.tools = self.root / "bin"
        self.tools.mkdir()
        self.screenshots = self.root / "Screenshot folder"
        self.videos = self.root / "Video folder"
        script = shlex.quote(str(Path(__file__).resolve()))
        python = shlex.quote(sys.executable)
        for tool in TOOLS:
            path = self.tools / tool
            path.write_text(f'#!/bin/sh\nexec {python} {script} --fixture "${{0##*/}}" "$@"\n')
            path.chmod(0o700)
        server = socketserver.ThreadingUnixStreamServer(str(self.root / "niri"), NiriFixture)
        server.layers = []
        thread = threading.Thread(target=server.serve_forever, kwargs={"poll_interval": 0.02}, daemon=True)
        thread.start()
        self.server = server
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.env = dict(os.environ, PATH=str(self.tools), FIXTURE=str(self.root), FIXTURE_MODE="",
                        XDG_RUNTIME_DIR=str(self.root), ROFI_CAPTURE_RUNTIME_DIR=str(self.root),
                        ROFI_SCREENSHOT_DIR=str(self.screenshots), XDG_VIDEOS_DIR=str(self.videos),
                        NIRI_SOCKET=server.server_address, ROFI_RETV="0", ROFI_INFO="")

    def events(self, name):
        log = self.root / "events"
        if not log.exists():
            return []
        return [row[1:] for line in log.read_text().splitlines() if (row := json.loads(line))[0] == name]

    def wait_event(self, name, first=None):
        return eventually(lambda: [entry for entry in self.events(name) if first is None or entry[0] == first])

    def run_menu(self, *args, select=None, mode="", timeout=4):
        env = dict(self.env, FIXTURE_MODE=mode)
        if select:
            env.update(ROFI_RETV="1", ROFI_INFO=select)
        return subprocess.run([LAUNCHER, *args], env=env, capture_output=True, timeout=timeout)

    def worker(self, *args, mode=""):
        process = subprocess.Popen([LAUNCHER, *args], env=dict(self.env, FIXTURE_MODE=mode),
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        def finish():
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=2)

        self.addCleanup(finish)
        return process

    def test_screenshot_routes_write_and_open_the_new_image(self):
        self.server.layers = [{"namespace": "rofi"}]
        old = self.screenshots / "existing.png"
        old.parent.mkdir()
        old.write_bytes(b"previous screenshot")
        self.assertEqual(self.run_menu("desktop", select="screenshot|window").stdout, b"")
        self.assertFalse(self.events("niri"))
        self.server.layers = []
        satty = self.wait_event("satty")[0]
        saved = Path(satty[0][-1])
        self.assertEqual(saved.parent, self.screenshots)
        self.assertEqual(saved.read_bytes(), PNG)
        self.assertEqual(satty[1], PNG.hex())
        self.assertEqual(old.read_bytes(), b"previous screenshot")
        self.assertEqual(self.events("niri")[0][0][:4], ["msg", "action", "screenshot-window", "--path"])
        result = self.run_menu("screenshot", "screen", mode="satty_failure")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.events("niri")[-1][0][2], "screenshot-screen")
        saved = Path(self.events("satty")[-1][0][-1])
        self.assertIn(str(saved), self.events("notify")[-1][1])
        self.assertEqual(saved.read_bytes(), PNG)
        self.assertFalse(list(self.screenshots.glob(".rofi_capture_*")))

    def test_region_cancel_bad_geometry_and_failed_capture(self):
        result = self.run_menu("screenshot", "selection", mode="cancel_region")
        self.assertEqual(result.returncode, 0)
        self.assertFalse(self.events("notify"))
        self.assertNotEqual(self.run_menu("screenshot", "selection", mode="invalid_region").returncode, 0)
        self.assertFalse(self.events("grim"))
        self.assertNotEqual(self.run_menu("screenshot", "selection", mode="grim_failure").returncode, 0)
        self.assertFalse(self.events("satty"))
        self.assertEqual(self.run_menu("screenshot", "selection").returncode, 0)
        self.assertEqual(self.events("grim")[-1][0], ["-g", "-2,3 4x7", "-t", "ppm", "-"])
        self.assertEqual(self.events("satty")[-1], [["--filename", "-"], PPM.hex()])

    def test_bad_png_and_missing_notification_service(self):
        self.assertNotEqual(self.run_menu("screenshot", "window", mode="bad_png").returncode, 0)
        self.assertFalse(self.events("satty"))
        self.assertFalse(list(self.screenshots.iterdir()))
        (self.tools / "notify-send").unlink()
        (self.tools / "slurp").unlink()
        result = self.run_menu("screenshot", "selection")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b"Screenshot failed: slurp", result.stderr)

    def test_recording_menu_reports_start_and_save_only_when_ready(self):
        # Rofi launches a detached worker and must receive EOF before a selector or portal starts.
        self.assertEqual(self.run_menu("desktop", select="start|window|both", mode="gated").stdout, b"")
        self.wait_event("recorder_listening")
        self.assertIn(b"is starting", self.run_menu("desktop").stdout)
        self.assertFalse([note for note in self.events("notify") if note[0] == "Screen recording started"])
        self.assertNotEqual(self.run_menu("record", "start", "screen", "none").returncode, 0)
        (self.root / "allow_frame").touch()
        started = self.wait_event("notify", "Screen recording started")[0]
        self.assertIn(b"\x1fstop-recording", self.run_menu("desktop").stdout)
        self.assertEqual(self.run_menu("desktop", select="stop-recording").stdout, b"")
        self.wait_event("backend_stop")
        self.assertIn(b"is saving", self.run_menu("desktop").stdout)
        self.assertEqual(self.run_menu("record", "stop").returncode, 0)
        self.assertFalse([note for note in self.events("notify") if note[0] == "Screen recording saved"])
        (self.root / "allow_save").touch()
        saved = self.wait_event("notify", "Screen recording saved")[0]
        self.assertEqual(saved[1], started[1])
        self.assertEqual(Path(saved[1]).read_bytes(), b"mock finalized MP4")
        self.assertEqual(len(self.events("gsr-cli")), 1)
        args = self.events("gpu-screen-recorder")[0][0]
        self.assertEqual(args[:2], ["-w", "portal"])
        self.assertEqual(args[-4:], ["-a", "default_output|default_input", "-ac", "aac"])
        eventually(lambda: b"\x1frecordings" in self.run_menu("desktop").stdout)
        self.assertFalse(list(self.videos.glob("*.ts")))

    def test_recording_targets_audio_and_stale_state(self):
        cases = (("selection", "none", ["-w", "region", "-region", "4x7+-2+3"], None),
                 ("screen", "desktop", ["-w", "DP-1"], "default_output"),
                 ("window", "mic", ["-w", "portal"], "default_input"))
        for number, (target, audio, expected, source) in enumerate(cases, 1):
            with self.subTest(target=target):
                worker = self.worker("record", "start", target, audio)
                eventually(lambda: len([item for item in self.events("notify") if item[0] == "Screen recording started"]) == number)
                result = self.run_menu("record", "stop")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(worker.wait(timeout=3), 0)
                args = self.events("gpu-screen-recorder")[-1][0]
                self.assertEqual(args[:len(expected)], expected)
                self.assertIn(["-f", "60", "-k", "h264"], [args[i:i+4] for i in range(len(args))])
                if source:
                    self.assertEqual(args[-4:], ["-a", source, "-ac", "aac"])
                else:
                    self.assertNotIn("-a", args)
        self.assertEqual(len(list(self.videos.glob("*.mp4"))), 3)
        self.assertEqual(len(list((self.root / "rofi_capture").glob("session_*"))), 1)

    def test_recording_errors_and_portal_cancel(self):
        self.assertEqual(self.run_menu("record", "start", "window", "none", mode="cancel_portal").returncode, 0)
        self.assertEqual([note[0] for note in self.events("notify")], ["Choose a window to record"])
        self.assertNotEqual(self.run_menu("record", "start", "screen", "none", mode="kms_failure").returncode, 0)
        self.assertIn("KMS permission", self.events("notify")[-1][1])
        self.assertEqual(self.events("notify")[-1][-1], "critical")
        self.assertNotEqual(self.run_menu("record", "start", "screen", "none", mode="unsupported_monitor").returncode, 0)
        self.assertIn('display "DP-1" not found', self.events("notify")[-1][1])
        self.assertNotEqual(self.run_menu("record", "stop").returncode, 0)
        self.assertFalse(self.events("gsr-cli"))

    def test_recording_setup_can_be_canceled_without_claiming_a_save(self):
        worker = self.worker("record", "start", "screen", "none", mode="setup_cancel")
        self.wait_event("recorder_listening")
        self.assertIn(b"Cancel recording setup", self.run_menu("desktop").stdout)
        self.assertEqual(self.run_menu("record", "stop").returncode, 0)
        self.assertEqual(worker.wait(timeout=3), 0)
        self.assertEqual([note[0] for note in self.events("notify")], ["Recording setup canceled"])
        self.assertFalse(list(self.videos.glob("*.mp4")))

    def test_unconfirmed_recordings_never_report_success(self):
        for number, mode in enumerate(("wrong_output", "missing_output", "empty_output"), 1):
            with self.subTest(mode=mode):
                worker = self.worker("record", "start", "screen", "none", mode=mode)
                eventually(lambda: len([item for item in self.events("notify") if item[0] == "Screen recording started"]) == number)
                self.assertNotEqual(self.run_menu("record", "stop").returncode, 0)
                self.assertEqual(worker.wait(timeout=3), 0)
                self.assertIn("did not confirm the expected nonempty MP4", self.events("notify")[-1][1])
                self.assertFalse([note for note in self.events("notify") if note[0] == "Screen recording saved"])

    def test_unexpected_recorder_exit_and_unrelated_process(self):
        unrelated = subprocess.Popen([sys.executable, "-c", "import ctypes,time; "
                                      "ctypes.CDLL(None).prctl(15,b'gpu-screen-reco',0,0,0); time.sleep(20)"])
        try:
            worker = self.worker("record", "start", "screen", "none", mode="early_exit")
            self.wait_event("notify", "Screen recording started")
            (self.root / "allow_exit").touch()
            self.assertNotEqual(worker.wait(timeout=3), 0)
            self.assertIn("exited without confirming a save", self.events("notify")[-1][1])
            self.assertNotEqual(self.run_menu("record", "stop").returncode, 0)
            self.assertIsNone(unrelated.poll())
            self.assertFalse(self.events("gsr-cli"))
        finally:
            unrelated.terminate()
            unrelated.wait(timeout=2)


def live_test(audio):
    if not os.environ.get("WAYLAND_DISPLAY") or not os.environ.get("NIRI_SOCKET"):
        sys.exit("Run the live capture check inside Niri.")
    if audio not in ("none", "desktop", "mic", "both"):
        sys.exit("Expected audio mode none, desktop, mic, or both.")
    root = Path(tempfile.mkdtemp(prefix="rofi_live_"))
    images, videos = root / "images", root / "videos"
    env = dict(os.environ, ROFI_CAPTURE_RUNTIME_DIR=str(root), ROFI_SCREENSHOT_DIR=str(images),
               XDG_VIDEOS_DIR=str(videos))

    def streams(path):
        result = subprocess.run(["ffprobe", "-v", "error", "-show_streams", "-of", "json", "-i", path],
                                check=True, capture_output=True, timeout=5)
        return json.loads(result.stdout)["streams"]

    print(f"Live outputs and logs will be kept in {root}", flush=True)
    input("Press Enter to capture this terminal window, then close Satty to continue. ")
    subprocess.run([LAUNCHER, "screenshot", "window"], env=env, check=True)
    image, = images.glob("*.png")
    assert streams(image)[0]["codec_name"] == "png"

    input(f"Press Enter to start a portal recording (audio: {audio}), then select a test window. ")
    recorder = subprocess.Popen([LAUNCHER, "record", "start", "window", audio], env=env)
    attempted_stop = False
    try:
        def first_frame():
            if recorder.poll() is not None:
                raise RuntimeError("Recorder exited before capturing a frame; check the recording log.")
            return list(videos.glob("*.mp4.ts"))

        eventually(first_frame, timeout=90)
        input("Press Enter to stop and verify the MP4. ")
        attempted_stop = True
        subprocess.run([LAUNCHER, "record", "stop"], env=env, check=True, timeout=25)
        assert recorder.wait(timeout=5) == 0
        video, = videos.glob("*.mp4")
        info = streams(video)
        assert [stream["codec_name"] for stream in info if stream["codec_type"] == "video"] == ["h264"]
        assert [stream["codec_name"] for stream in info if stream["codec_type"] == "audio"] == ([] if audio == "none" else ["aac"])
        print(f"Verified real PNG and finalized MP4: {image}, {video}")
    finally:
        if recorder.poll() is None and not attempted_stop:
            subprocess.run([LAUNCHER, "record", "stop"], env=env, timeout=25)
        if recorder.poll() is None:
            print(f"If the portal is still open, cancel it. Check {root} for the current capture state.", file=sys.stderr)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fixture"]:
        sys.exit(fixture(sys.argv[2], sys.argv[3:]))
    if sys.argv[1:2] == ["--live"]:
        sys.exit(live_test(sys.argv[2]))
    unittest.main()
