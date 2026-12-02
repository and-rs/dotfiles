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


def check_power():
    with tempfile.TemporaryDirectory(prefix="rofi_power_") as root:
        for name in ("systemctl", "loginctl"):
            stub = Path(root) / name
            stub.write_text(f'#!/bin/sh\nprintf "{name} %s\\n" "$*" >&2\n')
            stub.chmod(0o700)

        def select(info, state="1"):
            return subprocess.run([LAUNCHER, "power"], capture_output=True, timeout=1,
                                  env=dict(os.environ, PATH=root, XDG_SESSION_ID="test-session",
                                           ROFI_RETV=state, ROFI_INFO=info))

        rows = select("", "0").stdout
        assert [line.split(b"\x1f")[-1] for line in rows.splitlines() if b"\0info\x1f" in line] == [
            b"power:shutdown", b"power:reboot", b"power:suspend", b"power:hibernate", b"power:logout"
        ]
        for action, command in (("shutdown", b"systemctl poweroff"), ("reboot", b"systemctl reboot"),
                                ("logout", b"loginctl terminate-session test-session")):
            pending = select(f"power:{action}")
            assert pending.returncode == 0 and not pending.stderr
            assert b"\x1fconfirm:" + action.encode() in pending.stdout
            confirmed = select(f"confirm:{action}")
            assert confirmed.returncode == 0 and confirmed.stderr == command + b"\n"
        canceled = select("confirm:cancel")
        assert canceled.returncode == 0 and not canceled.stderr
        suspended = select("power:suspend")
        assert suspended.returncode == 0 and suspended.stderr == b"systemctl suspend\n"
        for invalid in ("confirm:suspend", "power:lockscreen", "power:unknown"):
            result = select(invalid)
            assert result.returncode != 0 and b"Invalid power selection" in result.stderr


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

    check_power()
    print("Rofi menu checks passed.")


if __name__ == "__main__":
    main()
