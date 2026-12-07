# Developing Amane

Install [rustup](https://rustup.rs/) and run `cargo install --locked watchexec-cli`
from `~/.config/amane`. Rustup selects the version in `rust-toolchain.toml`.

On Ubuntu, install the native libraries once:

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libfreetype-dev \
  libexpat1-dev libwayland-dev libxkbcommon-dev libpulse-dev libpam0g-dev libvulkan1
```

Amane uses the graphics driver already installed for your desktop session. On
NixOS, rebuild with the `nixed` configuration to install the native-library
wrapper; the graphics drivers come from `hardware.graphics`.

Stop the running release instance, then run `~/.config/amane/dev.sh` from your
Wayland session. It rebuilds and restarts Amane when `src/`, `Cargo.toml`, or
`Cargo.lock` changes. Edit the installed copies or apply your dotfiles to update
them. Amane reloads `theme.json` on its own.
