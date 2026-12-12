{
  description = "Formatlas Linux viewer prototype";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs = { self, nixpkgs }:
    let
      eachLinux = f: nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ]
        (system: f nixpkgs.legacyPackages.${system});
      graphics = p: with p; [ libGL libxkbcommon wayland libx11 libxcursor libxi libxrandr ];
      mediaDev = p: with p.gst_all_1; [ gstreamer gst-plugins-base ];
      mediaPath = p: with p.gst_all_1; p.lib.makeSearchPath "lib/gstreamer-1.0"
        [ gstreamer.out gst-plugins-base gst-plugins-good gst-libav ];
      dxf = p:
        let python = p.python3.withPackages (ps: [ ps.ezdxf ps.pillow ]);
        in p.writeShellScriptBin "formatlas-dxf-svg" ''
          export FORMATLAS_DXF_FONTS=${p.dejavu_fonts}/share/fonts
          exec ${python}/bin/python3 ${./tools/formatlas-dxf-svg} "$@"
        '';
      pdfLinks = p: p.stdenv.mkDerivation {
        name = "formatlas-pdf-links";
        src = ./native/pdf_links.c;
        dontUnpack = true;
        nativeBuildInputs = [ p.pkg-config ];
        buildInputs = [ p.poppler_gi p.glib ];
        buildPhase = ''
          $CC -std=c11 -O2 "$src" $(pkg-config --cflags --libs poppler-glib) -o formatlas-pdf-links
        '';
        installPhase = ''
          install -Dm755 formatlas-pdf-links "$out/bin/formatlas-pdf-links"
        '';
      };
      step = p: p.stdenv.mkDerivation {
        pname = "formatlas-step-mesh";
        version = "0.1.0";
        src = ./native;
        nativeBuildInputs = [ p.cmake p.pkg-config ];
        buildInputs = [ p.opencascade-occt p.lib3mf p.libzip ];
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
          buildInputs = graphics p ++ mediaDev p;
          env.GST_PLUGIN_SYSTEM_PATH_1_0 = mediaPath p;
          # Exercise the external readers as well as dependency-free tests.
          nativeCheckInputs = [ p.poppler-utils (dxf p) (step p) (pdfLinks p) ];
          cargoTestFlags = [ "--all-targets" "--" "--include-ignored" ];
          postInstall = ''
            wrapProgram "$out/bin/formatlas" \
              --prefix PATH : ${p.lib.makeBinPath [ (step p) (dxf p) (pdfLinks p) p.poppler-utils ]} \
              --prefix GST_PLUGIN_SYSTEM_PATH_1_0 : ${mediaPath p} \
              --prefix LD_LIBRARY_PATH : ${p.lib.makeLibraryPath (graphics p)}
          '';
          meta.mainProgram = "formatlas";
        };
      });

      devShells = eachLinux (p: {
        default = p.mkShell {
          packages = [ p.cargo p.rustc p.rustfmt p.clippy p.pkg-config p.poppler-utils (step p) (dxf p) (pdfLinks p) p.gst_all_1.gstreamer ];
          buildInputs = graphics p ++ mediaDev p;
          GST_PLUGIN_SYSTEM_PATH_1_0 = mediaPath p;
          LD_LIBRARY_PATH = p.lib.makeLibraryPath (graphics p);
        };
      });
    };
}
