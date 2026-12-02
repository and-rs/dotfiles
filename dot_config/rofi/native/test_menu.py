import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile


LAUNCHER = Path(__file__).resolve().parents[1] / "executable_rofi_menu"
WORKSPACES = [{"idx": 1, "name": "<one>", "output": "DP-1",
               "is_focused": True, "active_window_id": 9}]
OUTPUTS = {"DP-2": {"name": "DP-2", "make": "Vendor", "model": "Monitor", "logical": {}}}


def reply(name, value):
    return json.dumps({"Ok": {name: value}}).encode() + b"\n"


def desktop_test(responses, selection=None):
    with tempfile.TemporaryDirectory(prefix="rofi_test_") as root, socket.socket(socket.AF_UNIX) as server:
        path = str(Path(root) / "niri.sock")
        server.bind(path)
        server.listen(1)
        server.settimeout(1)
        env = dict(os.environ, NIRI_SOCKET=path, ROFI_RETV="0")
        requests = ["Workspaces", "Outputs", "Windows"]
        if selection:
            env.update(ROFI_RETV="1", ROFI_INFO=selection)
            requests.pop()
        with subprocess.Popen([LAUNCHER, "desktop"], env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE) as process:
            connection, _ = server.accept()
            with connection:
                connection.settimeout(1)
                with connection.makefile("rb") as stream:
                    assert [json.loads(stream.readline()) for _ in requests] == requests
                    for part in responses:
                        connection.sendall(part)
                    # Keep the socket open so an incomplete response tests the deadline, not EOF.
                    stdout, stderr = process.communicate(timeout=1)
                    assert process.returncode == 0, stderr.decode()
                    return stdout


def power_test(selection, *extra):
    return subprocess.run([LAUNCHER, "power", "--dry-run", *extra],
                          env=dict(os.environ, ROFI_RETV="1", ROFI_INFO=selection),
                          capture_output=True, timeout=1)


def main():
    workspaces = reply("Workspaces", WORKSPACES)
    outputs = reply("Outputs", OUTPUTS)
    windows = reply("Windows", [{"id": 9, "is_floating": False}])
    valid = desktop_test([workspaces[:13], workspaces[13:] + outputs + windows])
    assert b"&lt;one&gt;" in valid and b"\x1ffloat|9" in valid and b"\x1fscreenshots" in valid

    stale = desktop_test([workspaces + b"bad JSON\n" + reply("Windows", [{"id": 10, "is_floating": False}])])
    assert b"No window to float or tile" in stale and b"Monitor information is unavailable" in stale
    partial = desktop_test([workspaces + outputs[:-1]])
    assert b"&lt;one&gt;" in partial and b"\x1fscreenshots" in partial
    missing = desktop_test([])
    assert b"Niri desktop context is unavailable" in missing and b"\x1fscreenshots" in missing
    disconnected = desktop_test([workspaces + outputs], "monitor|DP-3")
    assert b"That monitor disconnected" in disconnected and b"\x1fmonitor|DP-2" in disconnected

    assert b"\x1fconfirm:shutdown" in power_test("power:shutdown").stdout
    assert b"Selected: shutdown" in power_test("confirm:shutdown").stderr
    assert not power_test("confirm:cancel").stderr
    assert power_test("confirm:suspend").returncode != 0
    assert power_test("power:shutdown", "--confirm=").returncode != 0
    assert power_test("power:suspend", "--unknown-option").returncode != 0
    print("Rofi menu checks passed.")


if __name__ == "__main__":
    main()
