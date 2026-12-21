# Experimental SOLIDWORKS previews

## Saved assembly structure

Open a supported `.sldasm` to browse the last saved configuration.
**Components** lists occurrences, including repeated parts and subassemblies.
Filter by instance name or filename. Matching children keep their parent
rows. Select a row to see the referenced filename, configuration and saved
flags. Hidden rows are dimmed and suppressed rows struck through, including
children of hidden or suppressed parents. These flags describe the saved
references, not display-state overrides or a bill of materials.

The image, if present, is a **static PNG saved by SOLIDWORKS**. Pan and
zoom it like a picture. It may be out of date or show a different display
state. Selecting a row cannot highlight anything in it. Formatlas never
opens referenced files, resolves mates or loads 3D assembly geometry from
`.sldasm`. Export a self-contained STEP assembly for interactive 3D.

This reader supports selected version-4 block containers, not older
compound files. It checks the directory against local member headers
and verifies the sizes and CRCs of the members it reads. The file limit
is 128 MiB, with up to 4,096 directory entries, 4 MiB of component XML
(4,096 nodes, no DTD) and 8 MiB of PNG data (up to 2,048 × 2,048).
The tree requires one active configuration, unambiguous IDs, consistent
configuration references, explicit flags and no cycles. Expansion stops at 4,096
occurrences and depth 32, counting top-level components at depth zero.

Format reference: the cadmpeg project's
[SOLIDWORKS specification](https://github.com/cadmpeg/cadmpeg/blob/af505c33ac005bf23bf688d176fad7e46dee2107/docs/formats/sldprt.md),
§§1 and 11.1 ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).

## Saved part solids

Formatlas opens selected `.sldprt` files read-only. It shows the last
saved solid bodies, not a reconstruction of sketches, feature suppression or
rollback state. It does not reconstruct assemblies or drawings, switch
configurations, run macros or offer CAD measurements on the conversion.
If a file is refused, export STEP from the original application.

For multi-body parts, click a body in the model or use **Components** to
select, hide or isolate it. Body numbers follow the saved geometry order,
not the feature tree. A multi-body part is not an assembly: Formatlas
doesn't open referenced documents or solve mates.

The [offline helper](../README.md#linux-without-nix) uses cadmpeg 0.7.11.
The tested storage versions are 14000, 17000 and 19000, with one
configuration and Parasolid format 13006. A supported version alone is
not enough:

- The part must contain 1–64 visible solids. Each must have one closed
  outer shell with consistent orientation. If any body is hidden,
  incomplete or unmeasurable, the whole part is refused.
- Display-list triangles may be omitted from STEP only when the report
  identifies the redundant per-face display records. They are not used
  to reconstruct the solid.
- Open Cascade checks validity, topology and total volume. For multiple
  bodies it also checks each solid in order against the original face
  count, volume (within 0.001%) and tight bounds (within 0.001 mm).
  These are import checks, not a guarantee of surface accuracy.

## Verification

The NIST MTC Rev-D assembly contains 36 occurrences of eight parts
(1, 1, 1, 1, 4, 4, 10 and 14 copies), two display states and a 640 × 480
image. A separate nested sample has one subassembly containing one part.
Neither test establishes 3D placement or geometry completeness.

Of 23 public parts in the [cadmpeg corpus](https://github.com/cadmpeg/cadmpeg/tree/af505c33ac005bf23bf688d176fad7e46dee2107/corpus),
21 passed, including extrusions, cuts, revolutions and curved profiles.
The P01a box measured 20 × 30 × 10 mm (6,000 mm³). In two multi-body
examples a 3,200 mm³ stepped body was accompanied by an 8 × 8 mm boss
ending at 10 or 22 mm. Both matched the original geometry and separate
STEP exports. Two older NIST parts were refused. Separately exported STEP files can
split periodic surfaces differently; compare the source solid rather
than assuming identical face partitioning in another export.

The broader NIST FTC/CTC collection has 11 parts at storage version
11000 (including the two above). All reported an unread rollback state,
ten reported unread configuration suppression and six reported unpaired
shell edges. Formatlas does not enable this older dialect.
