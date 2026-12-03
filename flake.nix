{
  description = "Mochy Desktop - native GPU-drawn music player";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;

      mkMochy =
        pkgs:
        let
          inherit (pkgs) lib stdenv;
          cargoToml = lib.importTOML ./native/Cargo.toml;

          # lindera-ipadic's build.rs downloads mecab-ipadic at compile time unless
          # pre-seeded in LINDERA_BUILD_DICTIONARY_CACHE_DIR with FROM_SOURCE=1.
          ipadicArchive = pkgs.fetchurl {
            url = "https://lindera.dev/mecab-ipadic-2.7.0-20250920.tar.gz";
            hash = "sha256-p7qfZF/+cJTlauHEqB0QDfj7seKLvheSYi6XKOFi2z0=";
          };

          linuxRuntimeLibs = with pkgs; [
            alsa-lib
            vulkan-loader
            wayland
            libxkbcommon
            libx11
            libxcb
            libxcursor
            libxrandr
            libxi
          ];

          desktopItem = pkgs.makeDesktopItem {
            name = "mochy";
            exec = "mochy";
            icon = "mochy";
            desktopName = "Mochy";
            comment = "Native desktop music player";
            terminal = false;
            categories = [
              "AudioVideo"
              "Audio"
              "Music"
              "Player"
            ];
            startupWMClass = "mochy-native";
          };
        in
        pkgs.rustPlatform.buildRustPackage {
          pname = "mochy";
          version = cargoToml.package.version;

          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./core
              ./native
              ./LICENSE
            ];
          };

          cargoRoot = "native";
          buildAndTestSubdir = "native";
          cargoLock.lockFile = ./native/Cargo.lock;

          nativeBuildInputs = [
            pkgs.makeBinaryWrapper
            pkgs.pkg-config
          ]
          ++ lib.optionals stdenv.hostPlatform.isLinux [
            pkgs.copyDesktopItems
          ];

          buildInputs = [
            pkgs.sqlite
          ]
          ++ lib.optionals stdenv.hostPlatform.isLinux [
            pkgs.alsa-lib
          ];

          desktopItems = lib.optionals stdenv.hostPlatform.isLinux [
            desktopItem
          ];

          preConfigure = ''
            export LINDERA_BUILD_DICTIONARY_FROM_SOURCE=1
            export LINDERA_BUILD_DICTIONARY_CACHE_DIR="$TMPDIR/lindera-cache"
            mkdir -p "$LINDERA_BUILD_DICTIONARY_CACHE_DIR/7.2.0-fmt3"
            cp "${ipadicArchive}" \
              "$LINDERA_BUILD_DICTIONARY_CACHE_DIR/7.2.0-fmt3/mecab-ipadic-2.7.0-20250920.tar.gz"
          '';

          postInstall = ''
            mv "$out/bin/mochy-native" "$out/bin/mochy"
          ''
          + lib.optionalString stdenv.hostPlatform.isLinux ''
            install -Dm644 native/assets/app-icons/32x32.png \
              "$out/share/icons/hicolor/32x32/apps/mochy.png"
            install -Dm644 native/assets/app-icons/128x128.png \
              "$out/share/icons/hicolor/128x128/apps/mochy.png"
            install -Dm644 native/assets/app-icons/128x128@2x.png \
              "$out/share/icons/hicolor/256x256/apps/mochy.png"
            install -Dm644 native/assets/app-icons/icon.png \
              "$out/share/pixmaps/mochy.png"
            install -Dm644 LICENSE \
              "$out/share/licenses/mochy/LICENSE"
          '';

          postFixup =
            lib.optionalString stdenv.hostPlatform.isLinux ''
              patchelf --add-rpath "${lib.makeLibraryPath linuxRuntimeLibs}" "$out/bin/mochy"
            ''
            + ''
              wrapProgram "$out/bin/mochy" \
                --suffix PATH : "${
                  lib.makeBinPath ([ pkgs.ffmpeg ] ++ lib.optionals stdenv.hostPlatform.isLinux [ pkgs.xdg-utils ])
                }"
            '';

          meta = {
            description = "Mochy Music for your computer, drawn natively on the GPU";
            homepage = "https://github.com/ryukeicii/Mochy-Desktop";
            license = lib.licenses.gpl3Only;
            mainProgram = "mochy";
            platforms = systems;
          };
        };
    in
    {
      packages = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          mochy = mkMochy pkgs;
        in
        {
          default = mochy;
          inherit mochy;
        }
      );

      apps = forAllSystems (system: {
        default = {
          type = "app";
          program = nixpkgs.lib.getExe self.packages.${system}.default;
          meta = self.packages.${system}.default.meta;
        };
        mochy = self.apps.${system}.default;
      });

      overlays.default = final: _prev: {
        mochy = mkMochy final;
      };

      devShells = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          inherit (pkgs) lib stdenv;
          linuxLibs = with pkgs; [
            alsa-lib
            vulkan-loader
            wayland
            libxkbcommon
            libx11
            libxcb
            libxcursor
            libxrandr
            libxi
          ];
        in
        {
          default = pkgs.mkShell {
            packages =
              with pkgs;
              [
                cargo
                rustc
                rustfmt
                clippy
                ffmpeg
                pkg-config
              ];

            buildInputs = [
              pkgs.sqlite
            ]
            ++ lib.optionals stdenv.hostPlatform.isLinux linuxLibs;

            env = lib.optionalAttrs stdenv.hostPlatform.isLinux {
              LD_LIBRARY_PATH = lib.makeLibraryPath linuxLibs;
            };
          };
        }
      );
    };
}
