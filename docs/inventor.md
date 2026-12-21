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
Open Cascade checks validity, face count, volume (within 0.001%) and
tight bounds (within 0.001 mm) against the decoded body. The body must
be visible, consistently oriented and have one closed outer shell.
Selected sheet-metal parts show the saved form only. The reader does
not reconstruct bends, calculate allowances or generate a flat pattern.

Some parts store sketch members that the converter cannot reconstruct.
For these parts, Formatlas can show a saved solid with up to 512 planar
or cylindrical faces. It checks every face's type, trimmed area and
tight bounds against the original before display. Missing sketch records,
uncertain body selection and unsupported operations still block opening.
Face colors may be absent. The preview never reruns a sketch or feature.

For a STEP warning about normalized analytic surfaces, Formatlas makes
an additional check. The warning can refer to a sign convention or to
a self-intersecting surface. Only parts with up to 512 faces, all planes,
cylinders, cones, spheres or ordinary ring tori, qualify. The saved and converted tori
must have a major radius larger than their positive tube radius. Open
Cascade checks every face in order against the original surface type,
trimmed area (within 0.001%) and tight bounds (within 0.001 mm). It also
compares cone half-angles and sphere radii within 0.001%. Missing or
ambiguous measurements block the preview. These checks are internal,
not dimensions available in the viewer.

## Verification

The public [NIST CTC-01 Inventor 2021 sample](https://www.nist.gov/document/nist-ftc-ctc-pmi-cad-models)
produced one valid solid with 139 faces, including cylindrical and conical
surfaces. The decoded part and converted STEP both span 800 × 450 × 150 mm.
Their volumes agreed within the decoder's reported uncertainty.
The [separately published STEP design](https://github.com/cadmpeg/cadmpeg/blob/af505c33ac005bf23bf688d176fad7e46dee2107/corpus/nist-pmi/README.md#solid-geometry-twins)
has a different origin, face partition and volume. It is not an exact
reference for this part. A second local part also produced one valid
solid.

Of the 11 Inventor 2021 parts in the NIST FTC/CTC collection, five
passed: CTC-01, CTC-03, CTC-04, FTC-09 and FTC-11. CTC-03 and FTC-09 contain sheet-metal
history or annotations that do not need to be rebuilt to show the solid.
FreeCAD read the converted solids with 131 and 91 faces respectively,
matching the decoded tight bounds and volumes within 0.001 mm and
0.001 mm³. For CTC-05 the decoder reported only conservative bounds,
not tight ones. A difference of over 10 mm from the converted solid's
tight bounds therefore cannot establish a geometry error or verify the
placement on its own. A separate check of the decoded trim curves and surface
control points corroborated the overall STEP bounds, but not the tight
bounds of four individual blend faces. Formatlas refuses this part.

CTC-04 has 368 faces, including 66 cones, 22 spheres and 27 ring tori.
FreeCAD independently read the converted STEP. All face types, trimmed
areas and tight bounds matched the saved measurements within the limits
above. Two unreadable dimension annotations were not used for geometry.
On this face-checked path, a generic undecoded record warning is accepted
only when it explicitly identifies a single dropped PMI dimension and
its stream and offset match the diagnostic metadata. An unidentified
record or unreadable geometry still blocks the preview.

FTC-11 contains four ring torus faces, two cylinders and two planes.
FreeCAD read the converted solid as 63 × 63 × 3.02 mm with a volume of
5,138.522 mm³. Its eight face areas and bounds matched the saved
measurements, including the two 0.1 mm fillets. The spatial sketch is
not reconstructed.
