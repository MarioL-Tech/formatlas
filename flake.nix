{
  description = "Formatlas Linux viewer prototype";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs = { self, nixpkgs }:
    let
      eachLinux = f: nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ]
        (system: f nixpkgs.legacyPackages.${system});
      graphics = p: with p; [ libGL libxkbcommon wayland libx11 libxcursor libxi libxrandr ];
      step = p: p.stdenv.mkDerivation {
        pname = "formatlas-step-mesh";
        version = "0.1.0";
        src = ./native;
        nativeBuildInputs = [ p.cmake ];
        buildInputs = [ p.opencascade-occt ];
        doCheck = true;
      };
    in {
      packages = eachLinux (p: {
        step-mesh = step p;
        default = p.rustPlatform.buildRustPackage {
          pname = "formatlas";
          version = "0.1.0";
          src = p.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ p.pkg-config p.makeWrapper ];
          buildInputs = graphics p;
          # Run the real Poppler smoke test as well as the dependency-free tests.
          nativeCheckInputs = [ p.poppler-utils ];
          cargoTestFlags = [ "--all-targets" "--" "--include-ignored" ];
          postInstall = ''
            wrapProgram "$out/bin/formatlas" \
              --prefix PATH : ${p.lib.makeBinPath [ (step p) p.poppler-utils ]} \
              --prefix LD_LIBRARY_PATH : ${p.lib.makeLibraryPath (graphics p)}
          '';
          meta.mainProgram = "formatlas";
        };
      });

      devShells = eachLinux (p: {
        default = p.mkShell {
          packages = [ p.cargo p.rustc p.rustfmt p.clippy p.pkg-config p.poppler-utils (step p) ];
          buildInputs = graphics p;
          LD_LIBRARY_PATH = p.lib.makeLibraryPath (graphics p);
        };
      });
    };
}
