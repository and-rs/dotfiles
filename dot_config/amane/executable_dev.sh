#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "$(realpath -- "${BASH_SOURCE[0]}")")"

if ! command -v rustup >/dev/null; then
    echo 'Install rustup to build Amane.' >&2
    exit 1
fi
cargo=$(rustup which cargo)

if ! watchexec=$(PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" command -v watchexec); then
    echo 'Install watchexec with: cargo install --locked watchexec-cli' >&2
    exit 1
fi

if [[ -e /etc/NIXOS ]]; then
    if ! command -v amane_dev_exec >/dev/null; then
        echo 'Apply the NixOS configuration to install amane_dev_exec.' >&2
        exit 1
    fi
    run=(amane_dev_exec "PATH=${cargo%/*}:$PATH")
else
    # A Niri session started through nixGL passes its Nix drivers to child processes.
    run=(env -u LD_LIBRARY_PATH -u LIBGL_DRIVERS_PATH -u GBM_BACKENDS_PATH
        -u __EGL_VENDOR_LIBRARY_FILENAMES "PATH=${cargo%/*}:/usr/bin:$PATH")
fi

if ! "${run[@]}" bash -c 'command -v ld.mold >/dev/null'; then
    echo 'Install mold to build Amane (on Ubuntu: sudo apt install mold).' >&2
    exit 1
fi

registration="${XDG_RUNTIME_DIR:?XDG_RUNTIME_DIR must be set}/amane_dev"
exec 9>"$registration.lock"
if ! flock --nonblock 9; then
    echo "Amane development watcher is already running." >&2
    exit 1
fi
ln -sfn -- "$PWD/target/release/amane_shell" "$registration"
trap 'rm -f -- "$registration"' EXIT
trap 'kill "$watcher" 2>/dev/null || true; wait "$watcher" || true; exit 130' INT
trap 'kill "$watcher" 2>/dev/null || true; wait "$watcher" || true; exit 143' TERM

# Use optimized rendering in the watcher so UI testing reflects normal frame times.
"${run[@]}" "$watchexec" --restart --watch src --watch Cargo.toml --watch Cargo.lock \
    --shell=none -- bash -c '
        cargo rustc --release --locked --target-dir target -- -C link-arg=-fuse-ld=mold &&
            exec target/release/amane_shell
    ' &
watcher=$!
wait "$watcher"
