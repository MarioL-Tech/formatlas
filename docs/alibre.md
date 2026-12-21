# Experimental Alibre part preview

Formatlas opens selected Alibre Design `.AD_PRT` files read-only. This is
a preview of the saved solid, not a feature rebuild. There is no assembly
or sheet-metal support, configuration switching, annotation display or
measurement tool. If the preview is refused, export STEP from Alibre.

The [offline helper](../README.md#linux-without-nix) uses cadmpeg 0.7.11.
Its ACIS reader uses an **unverified fallback grammar** for save format
33.0. Formatlas limits this to the tested binary declaration with four-byte
references and the known list of undecoded streams. It rejects unknown
geometry records, reported geometry loss and mismatched topology.

The decoded body must be visible, with one closed outer shell and consistent
orientation. Open Cascade must find a valid solid matching the face count
and the decoded volume within 0.001%. This guards against conversion
errors, but both paths use the same ACIS decoder. It does not prove that
every surface was decoded correctly.

## Verification

Tested 24 Alibre Design Expert 28.1.1 parts from the
[cadmpeg corpus](https://github.com/cadmpeg/cadmpeg/tree/af505c33ac005bf23bf688d176fad7e46dee2107/corpus/alibre).
23 passed. For the 18 accepted parts with matching Alibre-exported STEP
files, FreeCAD reported the same face counts, tight bounds and volumes
at 0.001 mm and 0.001 mm³ precision. The box was 20 × 30 × 10 mm; the
drilled box retained 5,717.257 mm³ of material.

The loft also matched its reference at that precision, but the decoder
reported four unknown records and a reduced procedural surface. Formatlas
refuses it rather than treating a matching volume as sufficient. Renamed
assembly, sheet-metal and STEP files, a truncated part and parts missing
the expected SAB or STEP stream were also refused.
