set shell := ["nu", "-c"]

rofi_native := "dot_config/rofi/native"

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

# Run a command in the Rust development environment from the current directory.
[no-cd]
[positional-arguments]
[script("bash")]
nix +args:
  if [[ ${DOTFILES_RUST_SHELL:-} == 1 ]]; then
    exec "$@"
  fi
  printf -v command ' %q' "$@"
  NIX_PATH= NIX_BUILD_SHELL=bash exec nix-shell {{quote(justfile_directory() / "shell.nix")}} --run "exec$command"
