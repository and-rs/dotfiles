# Rofi launcher

Build with a system C++20 compiler and the installed Rofi's headers, GLib and
Cairo development files, and nlohmann-json. Set `PKG_CONFIG_PATH` or
`CMAKE_PREFIX_PATH` when needed.
On a mixed Nix/system setup, put the system toolchain first on `PATH` when
building the deployed artifacts so the Nix linker does not inject store paths.

```sh
just rofi_build
just rofi_check
just rofi_bench
```

The build writes `executable_rofi_menu` and `plugins/libtabmemory.so` into
`dot_config/rofi/` for deployment. Niri runs `rofi_menu launch`. Apps and Calc
are upstream modes; Desktop and Power use the executable as a script-mode
command. Capture actions run as separate invocations of the same executable.

The benchmark runs under Wayland and reports time to first paint for each tab,
with keyboard focus as a secondary metric. It uses isolated launcher state and
briefly opens Rofi during each sample. To compare against the installed launcher,
run `python3 dot_config/rofi/native/benchmark.py --launcher ~/.config/rofi/rofi_menu`.

The tab memory plugin captures the mode names on startup and saves the last name
on normal exit. It uses exported Rofi internals; rebuild and verify after Rofi
upgrades. Commit rebuilt artifacts with their source changes.

## Capture

- `rofi_menu screenshot selection|window|screen` opens Satty. Region capture
  uses `slurp` and `grim`; window and screen captures use Niri's `--path`, save
  under `~/Pictures/Screenshots`, and still go to the clipboard.
- `rofi_menu record start TARGET AUDIO` supervises a recording until it ends;
  use `rofi_menu record stop` from another terminal or from Rofi. Targets are
  `selection`, `window`, and `screen`; audio is `none`, `desktop`, `mic`, or
  `both`. Recording needs a GPU Screen Recorder version with `-ipc` and
  `-write-first-frame-ts`, and the matching `gsr-cli`. MP4s are saved to
  `$XDG_VIDEOS_DIR` or `~/Videos`. Only recordings started by this launcher can
  be stopped from its menu. Finish a recording started by the old scripts
  before replacing the launcher.
- Detached action errors and the latest recorder log are under
  `$XDG_RUNTIME_DIR/rofi_capture/`.

`just rofi_check` builds the launcher and plugin, then exercises menu dispatch
and capture through isolated fixtures. For an interactive Wayland check, run:

```sh
python3 dot_config/rofi/native/test_capture.py --live none
```

It opens a screenshot in Satty, records a test window you select, and verifies
the PNG and MP4 with `ffprobe`. Pass `desktop`, `mic`, or `both` instead of `none`
to test AAC. The command prints and preserves its isolated output directory.
