set shell := ["nu", "-c"]

amane := "dot_config/amane"
rofi_native := "dot_config/rofi/native"

zellij_wasm := "wasm32-wasip1"
zellij_native := "dot_config/zellij/native"
zellij_plugins := "dot_config/zellij/plugins/bin"

default:
  just --list

cppfmt:
  clang-format -i ...(fd | rg -e '\.cpp' -e '\.h$' -e '\.hpp' | lines)

rofi_build:
  cmake -S {{rofi_native}} -B {{rofi_native}}/build -DCMAKE_BUILD_TYPE=Release
  cmake --build {{rofi_native}}/build --parallel

rofi_bench runs="7":
  python3 {{rofi_native}}/benchmark.py {{runs}}

rofi_check: rofi_build
  python3 {{rofi_native}}/test_menu.py
  python3 {{rofi_native}}/test_capture.py

# Install editor tools for stable and Amane, plus Zellij's WebAssembly target.
rust_setup:
  let rustup_home = ($env.RUSTUP_HOME? | default ($env.HOME | path join ".rustup")); \
  let toolchains = ($rustup_home | path join "toolchains"); \
  if ($toolchains | path exists) { \
    let marker = ("/nix/store/" | into binary); \
    let amane_channel = (open {{amane}}/rust-toolchain.toml | get toolchain.channel); \
    for channel in ["stable" $amane_channel] { \
      let stale = (glob $"($toolchains)/($channel)-*/lib/rustlib/*/bin/gcc-ld/ld.lld" | any {|p| ((open --raw $p | into binary | bytes index-of $marker) >= 0) }); \
      if $stale { rustup toolchain uninstall $channel } \
    } \
  }
  rustup toolchain install stable --no-update --no-self-update --profile minimal
  rustup component add --toolchain stable rust-analyzer rust-src rustfmt clippy
  rustup target add --toolchain stable {{zellij_wasm}}
  cd {{amane}}; rustup toolchain install --no-update --no-self-update

zellij_build:
  let cargo_home = ($env.CARGO_HOME? | default ($env.HOME | path join ".cargo")); \
  let sysroot = (rustc --print sysroot | str trim); \
  let repo = (pwd | path expand); \
  let flags = $"--remap-path-prefix=($cargo_home)=/cargo --remap-path-prefix=($sysroot)=/rustc --remap-path-prefix=($repo)=."; \
  with-env {RUSTFLAGS: $flags} { \
    cargo build --manifest-path {{zellij_native}}/Cargo.toml --locked --release --target {{zellij_wasm}} --target-dir {{zellij_native}}/target \
  }
  mkdir {{zellij_plugins}}
  cp {{zellij_native}}/target/{{zellij_wasm}}/release/pane_keys.wasm {{zellij_native}}/target/{{zellij_wasm}}/release/flash.wasm {{zellij_plugins}}

zellij_check: zellij_build
  cargo fmt --manifest-path {{zellij_native}}/Cargo.toml --check
  cargo clippy --manifest-path {{zellij_native}}/Cargo.toml --locked --target {{zellij_wasm}} --target-dir {{zellij_native}}/target -- -D warnings
  let has_libs = ((which pkg-config | is-not-empty) and ((pkg-config --exists openssl libcurl | complete).exit_code == 0)); \
  if $has_libs { \
    cargo test --manifest-path {{zellij_native}}/Cargo.toml --locked --target-dir {{zellij_native}}/target \
  } else if (which nix-shell | is-not-empty) { \
    nix-shell -p pkg-config openssl curl --run "cargo test --manifest-path {{zellij_native}}/Cargo.toml --locked --target-dir {{zellij_native}}/target" \
  } else { \
    error make {msg: "Install pkg-config, openssl, and curl (or nix-shell) to run Zellij Rust unit tests"} \
  }
  for wasm in ["{{zellij_plugins}}/pane_keys.wasm" "{{zellij_plugins}}/flash.wasm"] { \
    let leaks = (strings $wasm | rg "/Users/|/home/|/nix/store" | complete); \
    if $leaks.exit_code != 1 { error make {msg: $"Embedded host path check failed for ($wasm):\n($leaks.stdout)($leaks.stderr)"} } \
  }
  for os in [darwin linux] { \
    let data = {chezmoi: {os: $os}} | to json --raw; \
    open --raw dot_config/zellij/config.kdl.tmpl \
      | chezmoi --source "{{ justfile_directory() }}" execute-template --override-data $data \
      | ignore \
  }

unmanaged:
  chezmoi --source (pwd) unmanaged -p absolute

apply:
  chezmoi --source "{{ justfile_directory() }}" apply -v --no-pager

diff:
  chezmoi --source "{{ justfile_directory() }}" diff

status:
  chezmoi --source "{{ justfile_directory() }}" status

opencode-check:
  for os in [darwin linux] { \
    let data = {chezmoi: {os: $os}} | to json --raw; \
    open --raw dot_config/opencode/private_cli.json.tmpl \
      | chezmoi --source "{{ justfile_directory() }}" execute-template --override-data $data \
      | from json | ignore \
  }
  bun run --cwd dot_config/opencode check

opencode-setup: apply
  bun install --cwd dot_config/opencode --frozen-lockfile
  bun install --cwd $"($env.HOME)/.config/opencode" --frozen-lockfile
