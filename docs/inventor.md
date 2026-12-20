# Experimental Inventor part preview

Open an `.ipt` file to inspect a converted solid. This is not a native
Inventor editor. It does not show design history, PMI, external components
or drawings. Measurements are disabled. Use STEP exported by the author
if a file is refused or dimensions matter.

The [offline converter](../README.md#linux-without-nix) has the same 64 MiB
input limit and isolation as the [Fusion preview](fusion.md). It accepts
only the tested Inventor CFB3 / RSe 31 / metadata 8 dialect. It requires
one active kernel carrier and one solid, no assembly placements or external
references, and at most one model state. Unsupported diagnostics and
topology mismatches block display. An Inventor cone tip may be encoded
in STEP as a vertex loop rather than a loop with one degenerate edge.
Open Cascade checks the imported shape and the expected face count.

## Verification

The public [NIST CTC-01 Inventor 2021 sample](https://www.nist.gov/document/nist-ftc-ctc-pmi-cad-models)
produced one valid solid with 139 faces, including cylindrical and conical
surfaces. The decoded part and converted STEP both span 800 × 450 × 150 mm.
Their volumes agreed within the decoder's reported uncertainty.
The [separately published STEP design](https://github.com/cadmpeg/cadmpeg/blob/af505c33ac005bf23bf688d176fad7e46dee2107/corpus/nist-pmi/README.md#solid-geometry-twins)
has a different origin, face partition and volume. It is not an exact
reference for this part. A second local part also produced one valid
solid. These checks do not establish fidelity for other versions or files.
