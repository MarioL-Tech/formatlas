{
  description = "Formatlas Linux viewer prototype";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs = { self, nixpkgs }:
    let
      eachLinux = f: nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ]
        (system: f nixpkgs.legacyPackages.${system});
      graphics = p: with p; [ libGL libxkbcommon wayland libx11 libxcursor libxi libxrandr ];
      dxf = p:
        let python = p.python3.withPackages (ps: [ ps.ezdxf ps.pillow ]);
        in p.writeShellScriptBin "formatlas-dxf-svg" ''
          export FORMATLAS_DXF_FONTS=${p.dejavu_fonts}/share/fonts
          exec ${python}/bin/python3 ${./tools/formatlas-dxf-svg} "$@"
        '';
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
          # Exercise the external readers as well as dependency-free tests.
          nativeCheckInputs = [ p.poppler-utils (dxf p) ];
          cargoTestFlags = [ "--all-targets" "--" "--include-ignored" ];
          postInstall = ''
            wrapProgram "$out/bin/formatlas" \
              --prefix PATH : ${p.lib.makeBinPath [ (step p) (dxf p) p.poppler-utils ]} \
              --prefix LD_LIBRARY_PATH : ${p.lib.makeLibraryPath (graphics p)}
          '';
          meta.mainProgram = "formatlas";
        };
      });

      devShells = eachLinux (p: {
        default = p.mkShell {
          packages = [ p.cargo p.rustc p.rustfmt p.clippy p.pkg-config p.poppler-utils (step p) (dxf p) ];
          buildInputs = graphics p;
          LD_LIBRARY_PATH = p.lib.makeLibraryPath (graphics p);
        };
      });
    };
}
