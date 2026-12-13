{
  description = "Diver Down — Roteamento WireGuard isolado apenas para o Discord";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachSystem [ "x86_64-linux" "aarch64-linux" ] (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};

        runtimeLibs = with pkgs; [
          wayland
          libxkbcommon
          libGL
          vulkan-loader
          xorg.libX11
          xorg.libXcursor
          xorg.libXi
          xorg.libXrandr
          gtk3
          glib
          gdk-pixbuf
          pango
          cairo
          atk
          libayatana-appindicator
          libdbusmenu-gtk3
          xdotool
          openssl
        ];
      in
      {
        packages = rec {
          diver-down = pkgs.rustPlatform.buildRustPackage {
            pname = "diver-down";
            version = "0.1.21";

            src = self;

            cargoLock = {
              lockFile = ./Cargo.lock;
            };

            nativeBuildInputs = with pkgs; [
              pkg-config
              makeWrapper
            ];

            buildInputs = runtimeLibs;

            # Os testes de rede/sistema já são validados no CI; evita falhas no sandbox puro do Nix.
            doCheck = false;

            postInstall = ''
              install -Dm644 packaging/linux/diver-down.desktop \
                $out/share/applications/diver-down.desktop
              install -Dm644 packaging/linux/diver-down.png \
                $out/share/icons/hicolor/256x256/apps/diver-down.png

              wrapProgram $out/bin/diver-down \
                --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath runtimeLibs}" \
                --prefix PATH : "/run/wrappers/bin:${pkgs.lib.makeBinPath [ pkgs.polkit pkgs.iproute2 pkgs.procps pkgs.curl ]}"
            '';

            meta = with pkgs.lib; {
              description = "Roteia apenas o tráfego do Discord através de uma VPN WireGuard";
              homepage = "https://github.com/SoulBreathe/Diver-Down";
              license = licenses.mit;
              platforms = [ "x86_64-linux" "aarch64-linux" ];
              mainProgram = "diver-down";
            };
          };

          default = diver-down;
        };

        devShells.default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            cargo
            rustc
            rust-analyzer
            clippy
            rustfmt
            pkg-config
          ];
          buildInputs = runtimeLibs;
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;
        };
      }
    );
}
