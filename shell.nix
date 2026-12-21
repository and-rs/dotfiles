let
  nixpkgs = builtins.fetchTarball {
    url = "https://codeload.github.com/NixOS/nixpkgs/tar.gz/a349d4b3ce421fa2a68b233bf13609665ebf0884";
    sha256 = "sha256-CiN1yJeCXmymj87irCF6TEvUCqZU7dRwN0C91bQ5t/Y=";
  };
  rustOverlay = builtins.fetchTarball {
    url = "https://codeload.github.com/oxalica/rust-overlay/tar.gz/5c68049ceaec8a437a9b51c325e2f6fd40dedd94";
    sha256 = "sha256-aJDw22pKz/G37ccUC6a38gSKImWBa9qIQmrRWjXcmmI=";
  };
  pkgs = import nixpkgs { overlays = [ (import rustOverlay) ]; };
  rust = pkgs.rust-bin.stable."1.100.1".minimal.override {
    extensions = [
      "rust-analyzer"
      "rust-src"
      "rustfmt"
      "clippy"
    ];
    targets = [ "wasm32-wasip1" ];
  };
  linux = pkgs.stdenv.hostPlatform.isLinux;
  cargoTarget = pkgs.lib.toUpper (
    builtins.replaceStrings [ "-" ] [ "_" ] pkgs.stdenv.hostPlatform.rust.rustcTarget
  );
in
pkgs.mkShell {
  nativeBuildInputs = [
    rust
    pkgs.cargo-nextest
    pkgs.pkg-config
  ]
  ++ pkgs.lib.optionals linux [
    pkgs.mold
    pkgs.util-linux
    pkgs.watchexec
  ];

  buildInputs =
    with pkgs;
    [
      openssl
      curl
    ]
    ++ lib.optionals linux [
      expat
      fontconfig
      freetype
      libpulseaudio
      libxkbcommon
      linux-pam
      wayland
    ];

  AMANE_MESA_ICDS = pkgs.lib.optionalString linux "${pkgs.mesa}/share/vulkan/icd.d";
  AMANE_RUNTIME_LIBS =
    with pkgs;
    lib.optionalString linux (
      lib.makeLibraryPath [
        wayland
        vulkan-loader
      ]
    );

  # Keep Cargo's native artifacts separate from ones linked with the system compiler.
  "CARGO_TARGET_${cargoTarget}_LINKER" = "${pkgs.stdenv.cc}/bin/cc";
  DOTFILES_RUST_SHELL = "1";
}
