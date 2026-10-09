{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs =
    { self, nixpkgs, ... }:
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

      packages.x86_64-linux = {
        default = self.packages.x86_64-linux.applemusic-gtk;
        applemusic-gtk = pkgs.rustPlatform.buildRustPackage {
          pname = "applemusic-gtk";
          version = "0.0.1";
          src = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./crates
              ./schema
            ];
          };
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [
            "-p"
            "applemusic-gtk"
            "-p"
            "amctl"
          ];
          doCheck = false;
          nativeBuildInputs = with pkgs; [
            pkg-config
            blueprint-compiler
            glib
            wrapGAppsHook4
          ];
          buildInputs = with pkgs; [
            gtk4
            libadwaita
            libsoup_3
          ];
          postInstall = ''
            data=crates/gtk/data
            install -Dm644 $data/dev.applemusicd.Player.desktop -t $out/share/applications
            install -Dm644 $data/icons/dev.applemusicd.Player.svg -t $out/share/icons/hicolor/scalable/apps
            schemas=$out/share/gsettings-schemas/$name/glib-2.0/schemas
            install -Dm644 $data/dev.applemusicd.Player.gschema.xml -t $schemas
            glib-compile-schemas $schemas
          '';
          meta = {
            description = "GTK4/libadwaita front end for applemusicd";
            license = pkgs.lib.licenses.gpl3Plus;
            mainProgram = "applemusic-gtk";
          };
        };
      };
    };
}
