# Experimental SOLIDWORKS part preview

Formatlas opens selected `.sldprt` files read-only. It shows the last
saved solid, not a reconstruction of sketches, feature suppression or
rollback state. It does not open assemblies or drawings, switch
configurations, run macros or offer CAD measurements on the conversion.
If a file is refused, export STEP from the original application.

The [offline helper](../README.md#linux-without-nix) uses cadmpeg 0.7.11.
The tested storage versions are 14000, 17000 and 19000, with one
configuration and Parasolid format 13006. A supported version alone is
not enough:

- The saved body must be visible and have one closed outer shell with
  consistent orientation. Its face count must match the converted model.
- Display-list triangles may be omitted from STEP only when the report
  identifies the redundant per-face display records. They are not used
  to reconstruct the solid.
- Open Cascade checks validity and topology. Its volume must match the
  original body's computed volume within 0.001%. This is an import check,
  not a guarantee of surface accuracy.

## Verification

Of 23 public parts in the [cadmpeg corpus](https://github.com/cadmpeg/cadmpeg/tree/af505c33ac005bf23bf688d176fad7e46dee2107/corpus),
19 passed, including extrusions, cuts, revolutions and curved profiles.
The P01a box measured 20 × 30 × 10 mm (6,000 mm³). Two multi-body examples
and two older NIST parts were refused. Separately exported STEP files can
split periodic surfaces differently; compare the source solid rather
than assuming identical face partitioning in another export.
