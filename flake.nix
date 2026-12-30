{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
  inputs.crane.url = "github:ipetkov/crane";

  outputs =
    {
      self,
      nixpkgs,
      crane,
      ...
    }:
    let
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      inherit (pkgs) lib;
      craneLib = crane.mkLib pkgs;
      cargoVersion = (lib.importTOML ./Cargo.toml).workspace.package.version;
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
      guiNativeInputs = with pkgs; [
        pkg-config
        blueprint-compiler
        glib
      ];
      guiInputs = with pkgs; [
        gtk4
        libadwaita
        libsoup_3
      ];
      source =
        paths:
        lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.unions paths;
        };
      rustSources = [
        ./Cargo.toml
        ./Cargo.lock
        ./crates
        ./schema
      ];
      rustArgs = {
        pname = "applemusicd-rust";
        version = cargoVersion;
        src = source rustSources;
        strictDeps = true;
        nativeBuildInputs = guiNativeInputs;
        buildInputs = guiInputs;
      };
      guiArgs = rustArgs // {
        cargoExtraArgs = "--locked -p applemusic-gtk -p amctl";
        doCheck = false;
        nativeBuildInputs = guiNativeInputs ++ [ pkgs.wrapGAppsHook4 ];
      };
      guiDeps = craneLib.buildDepsOnly guiArgs;
      testArgs = rustArgs // {
        cargoExtraArgs = "--locked --workspace";
      };
      testDeps = craneLib.buildDepsOnly testArgs;
      daemonSources = [
        ./daemon/package.json
        ./daemon/src
        ./schema
      ];
      lock = builtins.fromJSON (builtins.readFile ./daemon/package-lock.json);
      nodeModules =
        let
          runtime = lib.filterAttrs (n: v: n != "" && !(v.dev or false)) lock.packages;
          unpack = name: v: ''
            mkdir -p $out/${name}
            tar -xzf ${
              pkgs.fetchurl {
                url = v.resolved;
                hash = v.integrity;
              }
            } --strip-components=1 -C $out/${name}
          '';
        in
        pkgs.runCommand "applemusicd-node-modules" { } (
          lib.concatStrings (lib.mapAttrsToList unpack runtime)
        );
    in
    {
      homeModules.default = import ./nix/home-manager.nix self;

      devShells.x86_64-linux.default = pkgs.mkShell {
        packages =
          with pkgs;
          [
            nodejs_22
            git
            cargo
            rustc
            clippy
            rustfmt
            rust-analyzer
          ]
          ++ guiNativeInputs;
        buildInputs = guiInputs;
        RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        NIX_LD_LIBRARY_PATH = lib.makeLibraryPath electronLibs;
      };

      packages.x86_64-linux = {
        default = self.packages.x86_64-linux.applemusic-gtk;

        electron-castlabs = pkgs.stdenv.mkDerivation rec {
          pname = "electron-castlabs";
          version = "44.5.1+wvcus";
          src = pkgs.fetchurl {
            url = "https://github.com/castlabs/electron-releases/releases/download/v${version}/electron-v${version}-linux-x64.zip";
            hash = "sha256-r6fU6kmr8ekcW+D4jP4avbl3/zRU1XZY6QsASqy96cw=";
          };
          nativeBuildInputs = with pkgs; [
            unzip
            autoPatchelfHook
          ];
          buildInputs = electronLibs;
          sourceRoot = ".";
          unpackPhase = "unzip -q $src -d electron";
          installPhase = ''
            mkdir -p $out/lib
            mv electron $out/lib/electron
          '';
          autoPatchelfIgnoreMissingDeps = [ "libQt*" ];
        };

        applemusicd = pkgs.stdenv.mkDerivation {
          pname = "applemusicd";
          version = lock.version;
          src = source daemonSources;
          nativeBuildInputs = [ pkgs.makeWrapper ];
          installPhase = ''
              app=$out/lib/applemusicd
              mkdir -p $app $out/bin $out/share/systemd/user
              cp -r daemon schema $app/
              ln -s ${nodeModules}/node_modules $app/daemon/node_modules
              makeWrapper ${self.packages.x86_64-linux.electron-castlabs}/lib/electron/electron $out/bin/applemusicd \
                --add-flags $app/daemon \
                --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath electronLibs} \
                --run 'export APPLEMUSICD_STATE_DIR="''${APPLEMUSICD_STATE_DIR:-''${XDG_DATA_HOME:-$HOME/.local/share}/applemusicd}"'
              cat > $out/share/systemd/user/applemusicd.service <<EOF
            [Unit]
            Description=Apple Music player daemon
            PartOf=graphical-session.target
            After=graphical-session.target

            [Service]
            ExecStart=$out/bin/applemusicd
            Restart=on-failure
            RestartSec=5

            [Install]
            WantedBy=graphical-session.target
            EOF
          '';
          meta = {
            description = "Apple Music player daemon";
            license = lib.licenses.gpl3Only;
            mainProgram = "applemusicd";
          };
        };

        applemusic-gtk = craneLib.buildPackage (
          guiArgs
          // {
            pname = "applemusic-gtk";
            cargoArtifacts = guiDeps;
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
              license = lib.licenses.gpl3Only;
              mainProgram = "applemusic-gtk";
            };
          }
        );
      };

      checks.x86_64-linux = {
        inherit (self.packages.x86_64-linux) applemusicd applemusic-gtk;

        rust-tests = craneLib.cargoTest (
          testArgs
          // {
            pname = "applemusicd-rust-tests";
            cargoArtifacts = testDeps;
            src = source (rustSources ++ daemonSources);
            nativeBuildInputs = guiNativeInputs ++ [ pkgs.nodejs_22 ];
            preCheck = "ln -s ${nodeModules}/node_modules daemon/node_modules";
          }
        );

        daemon-tests =
          pkgs.runCommand "applemusicd-daemon-tests"
            {
              nativeBuildInputs = [ pkgs.nodejs_22 ];
              src = source (daemonSources ++ [ ./daemon/test ]);
            }
            ''
              cp -r $src work
              chmod -R u+w work
              ln -s ${nodeModules}/node_modules work/daemon/node_modules
              cd work/daemon
              node --test "test/**/*.test.js"
              touch $out
            '';

        rustfmt =
          pkgs.runCommand "applemusicd-rustfmt"
            {
              nativeBuildInputs = [
                pkgs.cargo
                pkgs.rustfmt
              ];
              src = source rustSources;
            }
            ''
              cd $src
              cargo fmt --all --check
              touch $out
            '';
      };
    };
}
