# Dotfiles

My Linux and macOS dotfiles for a keyboard-driven desktop, with Nushell, Yazi,
OpenCode, and shared themes across Ghostty, Kitty, and Alacritty.

- **Linux:** Niri, Amane, Rofi, Hypridle, and Hyprlock
- **macOS:** AeroSpace

<img width="2560" height="1600" alt="scarlet" src="https://github.com/user-attachments/assets/596a3662-165e-4da2-b39e-99d1e42586b9" />

<details>
<summary>More screenshots</summary>

<img width="2560" height="1600" alt="Desktop screenshot" src="https://github.com/user-attachments/assets/25f5b4ad-aa8c-4a95-9b67-d965fc502849" />
<img width="2560" height="1600" alt="Desktop screenshot" src="https://github.com/user-attachments/assets/bb92d0dd-922b-48fa-8cc1-88ff1ad8f3a6" />

</details>

## Install

From the repository root, with [chezmoi](https://www.chezmoi.io/) installed:

```bash
chezmoi --source "$PWD" diff
chezmoi --source "$PWD" apply
```

Or use `just diff`, `just apply`, and `just status`. To switch themes, change
`theme` in [`.chezmoidata.toml`](.chezmoidata.toml) and apply again.

Related: [Nix setup and dependencies](https://github.com/and-rs/nixed) ·
[Neovim config](https://github.com/and-rs/nvim)
