{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs =
    { nixpkgs, ... }:
    let
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      electronLibs = with pkgs; [
        alsa-lib
        at-spi2-atk
        at-spi2-core
        cairo
        cups
        dbus
        expat
        gdk-pixbuf
        glib
        gtk3
        libdrm
        libgbm
        libGL
        libnotify
        libpulseaudio
        libsecret
        libuuid
        libxkbcommon
        mesa
        nspr
        nss
        pango
        pipewire
        systemd
        wayland
        libX11
        libXcomposite
        libXcursor
        libXdamage
        libXext
        libXfixes
        libXi
        libXrandr
        libXrender
        libXtst
        libxcb
        libxshmfence
        stdenv.cc.cc.lib
      ];
    in
    {
      devShells.x86_64-linux.default = pkgs.mkShell {
        packages = with pkgs; [
          nodejs_22
          git
          cargo
          rustc
          clippy
          rustfmt
          rust-analyzer
          pkg-config
          blueprint-compiler
          glib
        ];
        buildInputs = with pkgs; [
          gtk4
          libadwaita
          libsoup_3
        ];
        RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        NIX_LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath electronLibs;
      };
    };
}
