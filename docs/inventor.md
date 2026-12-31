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
For STEP-based previews, Open Cascade checks validity, face count, volume (within 0.001%) and
tight bounds (within 0.001 mm) against the decoded body. The body must
be visible, consistently oriented and have one closed outer shell.
Selected sheet-metal parts show the saved form only. The reader does
not reconstruct bends, calculate allowances or generate a flat pattern.

The default validity check samples points. In a separate, more thorough
Open Cascade check, the intake plate, connecting rod and clutch shoe
had edges where the 3D curve and the curve drawn on a face reached
different positions at the same parameter. That can happen even when
the 3D edge lies on the surface. Treat these as visual previews, not
validated solid transfers.

Some parts store sketch members that the converter cannot reconstruct.
For these parts, Formatlas can show a saved solid with up to 512 planar
or cylindrical faces. It checks every face's type, trimmed area and
tight bounds against the original before display. Missing sketch records,
uncertain body selection and unsupported operations still block opening.
Face colors may be absent. The preview never reruns a sketch or feature.

For STEP-based previews with a warning about normalized analytic surfaces, Formatlas makes
an additional check. The warning can refer to a sign convention or to
a self-intersecting surface. The analytic path accepts up to 512 faces:
planes, cylinders, cones, spheres and ordinary ring tori. The saved and converted tori
must have a major radius larger than their positive tube radius. Open
Cascade checks every face in order against the original surface type,
trimmed area (within 0.001%) and tight bounds (within 0.001 mm). It also
compares cone half-angles and sphere radii within 0.001%. Missing or
ambiguous measurements block the preview. These checks are internal,
not dimensions available in the viewer.

### Clutch shoe with fitted fillet edges

For one version-24 layout, Formatlas checks the current solid through
the final hidden work axis. The saved edge fits include two whose
construction recipes are unavailable. Each of the four fitted curves
must agree over its full trimmed length with the intersection of its
two original surfaces. The reader checks both the saved spline and
the endpoint adjustment used for the graphics bounds.

The preview also checks the converted triangles against all 54 faces.
Only interior points along those four shared edges can use the local
fit tolerance, and they must still lie within 0.000001 mm of the
original fitted curve. Native endpoints are checked separately. No
vertices are moved. This does not enable general spline reconstruction,
feature replay or measurements.

### Clutch bell with three flats

One version-24 layout shows the saved cup, three flats, bevels and
stepped bore. Formatlas checks the pattern axis, count and seed chord
against the finished part. It does not interpret the pattern control
byte or treat the pattern as a separate saved body. The eight bound
edits end with a chamfer, and the current position follows that edit.

The six curves where the flats cross the bevel must follow both the
planes and the cone over their entire lengths. The reader checks all
26 face areas and 54 edge bounds, including the narrower flat widths
along the bevel. It displays the checked STEP transfer, not geometry
generated from the sketch. This does not enable measurements or
general pattern support.

### Compression button with four holes

One version-24 layout can show the saved flange, stepped bore and four
holes. Formatlas checks the current body after the circular pattern,
including the chain of earlier evaluations. The seed sketch, axis and
hole size must agree with the four cuts in the solid. Each cut crosses
the underside recess, so the checks include the shorter wall inside the
recess as well as the longer wall outside it. All 19 face areas, the
volume and the saved face and edge bounds must agree.

The preview does not replay the unresolved chamfer selection or pattern
mode. It shows the original smooth bore surfaces, not inferred thread
teeth or specifications. The unverified face color is not applied.

### Slide boot with circular folds

For one version-24 layout, Formatlas samples the saved surfaces directly
instead of displaying a STEP conversion. The converter can include an
off-trim cone tip in a reported bounding box, and some converted rounds
did not match the saved surfaces closely enough.

The reader checks the active body, the final through-cut and its two
sketch circles. It follows the oriented circular boundaries of one
cylinder, 22 cones and 13 torus patches around a single closed profile.
The areas, volume, graphics bounds and any reported off-trim tips must
all agree with independent calculations. It checks clearance between
nonadjacent spans, samples the profile at 192 angular positions and
checks the packed triangles before display. The first two operations
are not reconstructed. As with other Inventor previews, measurements
remain disabled.

### Single-state body references

Some version-23 and version-24 parts identify the current solid even
when the converter cannot establish which feature made it. Formatlas
does not use the inferred feature output. It follows the model's own
body reference into the selected BRep segment and checks the original
ASM body key, the single bound history state and the active kernel state.
The saved graphics bounds must agree with every planar and cylindrical
face. Open Cascade independently checks the transferred solid and trims.

Verified on a wrist pin and an exhaust manifold gasket. Missing body
links, ambiguous states and warnings about absent result keys do not
qualify. This does not resolve references in the engine assembly.

### Two-state rounded washers

The version-24 flywheel washer uses a different kernel record. The
body link must select that record and the matching ASM key. Both native
features must have distinct, ordered history bindings, and the second
must match the active state. Neither inferred feature result is used
to choose the solid.

This layout has two planes, two cylinders and two ring tori. Check
their common axis, equal rounds, face bounds and the area and volume
of the rounded annulus. Open Cascade also checks all six transferred
faces. This is a geometry-only preview, not general multi-state part
support or a source of native measurements.

### Pivot pins with two chamfered ends

The version-24 pin has two naming-bound features, but its final kernel
record is **not** the second feature's state. The saved timeline ends
after that feature, with one current body at ordinal 4 (identifier 0).
The prior evaluation points back to this same position. Require the
second feature's ordinal 3 identifier to match the selected carrier
delta, and the independent wrapper and kernel key to select that body.
Zero is not a wildcard for any other history. No feature is replayed.

Check the two end planes, equal 45° chamfers, shaft, four full circles,
paired trims and seam vertices against the analytic profile. Compare
area and volume and check all five faces against the graphics bounds
and transferred solid. This is a read-only preview without dimensions.

### Untrimmed circular seals

The version-24 seal has one complete torus face and no source edges.
The STEP writer adds two seams. Altering those circles can distort
display vertices even when the transferred body's volume, area and
bounds pass. Formatlas checks the conversion report but builds this
display directly from the original analytic surface, sharing vertices
around both closed directions. It does not import the STEP seams.

Require the current body key, forward face on the closed outer shell,
matching graphics bounds, area and volume, and the same two radii
from the saved circular section and full revolution. Two native
Boolean references explain the edge-inventory and unresolved-control
diagnostics; the unknown control is not interpreted or replayed.
Trimmed tori and other orientations do not use this route.

### Connecting rod with a trailing work plane

One version-24 layout has five solid operations followed by a hidden
work plane. The current position must follow that datum, while the
last named delta still selects the solid. A retained circle/arc
relation has two distinct center records. Their coordinates, reciprocal
links and radii must agree with the sketch and the two current cylinders.
Formatlas does not solve the sketch or replay the operations.

The saved solid has 28 faces. All 60 analytic trims must meet both
supports, including eight elliptical cuts. Each of four 45° cone
sectors also has to match its measured area. The checked conversion
provides a read-only 3D preview, not a source for dimensions.

### Rear cover with a concave round

The version-24 cover ends on the fifth named feature at ordinal 9,
not on the separate terminal record used by the intake plate. Check
the four earlier evaluations and the active body independently.

Exactly one of 18 torus supports has a negative minor radius. The
decoded face sense already accounts for the native sign. Require a
reversed face there, two full circular boundaries and the area of
the outer quarter round. The other 17 rounds have positive radii and
forward faces. Check all 96 edges, 44 graphics boxes and 44 transferred
faces before showing the read-only mesh.

### Intake plate with an inclined bore

The version-24 plate has five naming-bound features at ordinals
1, 3, 4, 6 and 7. Four earlier evaluations lead to the current
position after the last feature. Require the separate terminal
record at ordinal 8, the last named delta and the active body key.

The 22 faces use 21 surfaces: two trims share a plane. Check the
closed loops, paired edge uses, line and arc endpoints and the
single point edge at the cone apex. The bottom intersection is an
exact rational quadratic. Check its homogeneous cone equation over
the whole span, not just at the vertices. All faces still require
matching graphics bounds and individual Open Cascade checks.
Only the saved geometry is shown; no native measurements or replay.

### Two-state rounded couplings

The version-24 rear coupling has a straight bore and equal outside
rounds at opposite ends. It uses the two-state body checks above, but
not the washer profile. The converter reports a missing historical
edge inventory. Only accept that warning when the triggering reference
resolves to the verified Boolean property on the first feature, not
an edge selection. Do not replay either feature. Check the original
coaxial surfaces, round locations and integrated area and volume, then
verify all six transferred faces. This preview is geometry only.

### Four-state side couplings

The version-23 side coupling has a 45° bend between two straight legs.
Check the four native features separately from interleaved sketch and
datum records. Both nonzero inventory references must resolve to distinct
local Boolean properties. Match the current body, all ten keyed face
boxes and the circular joins between adjacent trims. Check tangency and
integrate the annular section along the straight and curved centerline,
including the rounded ends. The preview shows the verified saved solid,
not replayed features or native dimensions.

### Three-state split taper collars

The version-24 flywheel taper collar has three bound features and a
different active kernel record from the washer. The verified conversion
requires four planes, a bore and a cone. Each side of the slot meets
the cone along an exact rational quadratic. Formatlas checks the two
curves over their full spans, their original endpoints and the adjoining
face loops. It does not reconstruct the slot from a sketch or use the
inferred feature results. Only the saved solid is previewed, without
native dimensions or assembly placement.

### Twin-pin sensor

One version-24 layout has a cylindrical body with two small cylindrical
pins. A saved formula for the distance between the pins disagrees with
its model value. Formatlas does not evaluate that formula, interpret it
as a squared length, or decide which dimensions drive a rebuilt sketch.
Instead, an independent offset and two symmetry constraints establish
the spacing. The recorded centers, diameters, nominal and model values,
and current solid must agree. Other formula discrepancies remain blocked.

The two extrusion result lists must identify the same body through its
wrapper and selected kernel record. The reader checks the saved planes,
three cylinders, six full circular boundaries, seven face areas, volume
and keyed graphics bounds before using the converted solid. This is a
read-only preview, not a reconstruction or a source of dimensions.

### Parameter display units

Some Inventor parts lack a known unit for displaying parameter text.
Formatlas can still preview selected planar and cylindrical solids if
the saved geometry has an independently verifiable scale. It does not
interpret the parameter values, evaluate formulas or guess units from
the filename.

The reader checks the selected ASM solid and links each original face
to exactly one saved graphics record by its native key. All six face
bounds in the graphics (centimetres) must match the measured face
(millimetres) within 0.000001 mm. The rendered solid comes from the
conversion, not those graphics. Two holes on opposite walls can share
a cylindrical surface; Open Cascade still checks both trimmed faces
separately. Ambiguous graphics, conflicting units, assumed expression
literals or a missing face block this path.

This was verified on six [shelving parts](https://github.com/autodesk-platform-services/aps-inventor-configurator/tree/732cf787d220f22b3758f578a05a5d67d7f56ef8/UpdateIPTParam/Shelving)
with 104 faces and 46 holes. It does not enable the shelving assembly.

### Saved sketch symmetry

Selected version-22 parts can open even when the converter cannot
replay symmetric sketch constraints. Formatlas matches each warning to
the saved relation, its two operands and its axis in the same sketch.
It checks the selected solid against the saved graphics bounds as above,
then verifies each trimmed plane and cylinder against the conversion.
Two distinct faces may share a plane. This previews the saved solid,
not a rebuilt sketch, and does not enable native measurements.

### Thread annotations

Some version-23 parts store a thread as an annotation on a smooth
revolved solid. Formatlas shows **only the saved solid**. It does not
draw a helix, infer a bore diameter or identify the threaded face.
The annotation and its face collection must belong to the same feature.
The reader checks the solid independently, including the cone angle,
every trimmed face and the saved graphics bounds. An unresolved face
color is not applied. Do not use this preview to determine thread fit.

### Saved blends

Selected Inventor 2021 parts also have up to four internal circular
blends stored as solved bicubic spline surfaces. Formatlas checks the
saved surfaces, not a reconstruction of the fillet operation. Their
control points can extend well outside the part. For each blend:

- Require one loop of six trimmed edges. Check that the surface is
  strictly monotone in one parameter for each of X, Y and Z over the
  trimmed region. This puts all coordinate extrema on the boundary.
- Compare the tight 3D edge bounds with the trim curves evaluated on
  the surface. Bound the intervals between samples using the spline
  derivatives and subdivide as needed. Reserve 0.00049 mm for this
  comparison and 0.0005 mm for the imported face. All overall extrema
  must be attained on the other, analytic faces.
- Compare the knot sequences, multiplicities and every control point
  with the imported surface. Require the usual volume, area, topology
  and placement checks. The extra decode is limited to 32 MiB of
  geometry data, 1,024 edges and 8,192 trim intervals per blend.

These are checks on the transfer of the saved approximation. The
original spline fit tolerance can be as large as 0.01 mm. The checks
do not establish engineering accuracy or the result of regenerating
the feature in Inventor.

## Saved assembly mesh

Open an `.iam` to view its **saved display**, not today's linked parts.
Use **Components** to select, hide or isolate individual occurrences.
No companion files are opened. The cache can be stale and coarser than
the original surfaces. It is not a bill of materials, a check of the
current suppression state, or a source for dimensions.

This preview requires a populated OGS DefaultScene and matching
schema-12 UFRx records in the tested CFB3 dialect. It reconciles the
part references, occurrence IDs and graphics placements with the cache
metadata and each render transform. Only a single Default design view
without decoded visibility overrides is supported. A material may refer
to a texture path; the reader skips material data and never opens it.
It checks mesh buffer ranges, local bounds, triangle orientation and
connected closure per shell. Geometry stays in the saved triangle
order. Limits: 64 MiB input, 24 MiB expanded scene, 256 occurrences,
300,000 placed vertices and 300,000 triangles. Other layouts,
incomplete caches and uncertain placements are refused.

The reader uses cadmpeg 0.7.11 only for assembly metadata. Its CADIR
design checks report unresolved work planes and feature properties,
and a constraint arena or design-scope mismatch on the examples below.
Formatlas does not rebuild the design or rely on derived solids.
The mesh comes from the embedded display streams, not a STEP conversion.

The single-part shaft layout requires one grounded occurrence at the
identity transform, one external part reference and one body. The
Default view must contain exactly a camera and the checked settings
record. Formatlas does not interpret the settings as a visibility
mask. It checks the occurrence and grounding links in both directions,
the original part and cache identifiers, the body bounds and all five
face draws plus the edge draw. The named cache properties must specify
revision 36 and one document. Equal browser names do not identify
parts; another shaft with the same label remains unsupported.

Some assemblies have no transferred occurrence tree even though all
graphics placements are present. One supported layout requires a
connected chain of 2–64 distinct part references with one grounded part
and a direct insert constraint between each adjacent pair. It matches
each original AmDc `DCx` occurrence to its state record in both directions,
rejects suppression flags, and verifies the stored placements
against opposed, equal-radius, zero-offset circular rims. Both meshes
must contain the full rim. No mate is solved and no transform is
inferred. Partial transfers do not qualify for this check.

Another layout has a single direction constraint and an embedded
texture. Formatlas checks every part's original identity, name, state
and placement, not just the two constrained parts. It confirms the
texture pass draws the same mesh at the same transform and shows that
geometry once, without the texture. Indexed edges take precedence
over coincident positions at flat end cuts. Only unmatched seams are
joined by position. Up to 32 isolated narrow triangles per part may
disagree with their smooth normals if every index has independent
normal support and together they account for less than 0.05% of the
part's mesh area. Their original winding and normals are preserved.

A compact texture layout is supported for two or three distinct parts
with complete occurrence records. Its Default view must contain only
a camera and empty settings, with no other view or level of detail.
Formatlas matches the embedded cache paths and prototype IDs to the
assembly records. It checks that the saved placements align the insert
centres and oppose their axes, without deriving placements from mates.
The same checks on duplicate texture draws and indexed seams apply.

The five-part winding handle has a fixed arm, two spindles and two
grips. Each copy can be selected independently. Formatlas checks the
four insert centres and all eight circular rims against the saved
placements and triangles. The spindle axes align with the arm's insert
axes; the grip axes oppose their spindle axes. The two grips use body
15, not the arm's body number. The reader checks the local body boxes
and their expansion under rotation. Four extra material passes draw
the same meshes again. Formatlas shows each surface once, without
textures, and never opens a linked file.

One untextured layout uses the Japanese Default view (`既定`) with a
camera and empty settings. It has four placed parts, including two
instances of the same prototype. Each of the three moving parts must
match a planar mate and a perpendicular flush against the fixed part,
including the signed offset. These checks corroborate the recorded
transforms, not a unique solution to the constraints.

The HaptHexa battery lid uses a different three-part layout. The lid,
base and hooks have one, two and four separate closed shells respectively.
Select the hooks to hide or isolate all four together. Each shell must
have positive volume and a box separate from the other shells of its
part. The reader matches the saved body boxes and identifiers across
the assembly records, checks ten planar constraints against the stored
placements and accounts for seven projected references without solving
them. The single black appearance override is not a visibility flag.
The first placement rounds to identity in the saved draws. Unused
normal variants there must repeat a drawn point with almost the same
normal. Neither a common document ID nor a filename merges occurrences.

A six-part HaptHexa layout uses the English `Default` view. Three
placements share a prototype but remain independently selectable. The
reader checks the complete view settings, six placement and body records,
and the cache links to four saved part references. The draw order differs
from the placement table: each draw must still match its own occurrence,
transform and body bounds. One flush, two coincident axes and four inserts
corroborate the saved poses. A separate projected reference is retained
in the native file, not solved or used to position a part. This preview
does not open linked files or establish their current revisions.

The HaptHexa femur layout has 42 separate placements. Two circular
patterns each repeat a pair of screws at eight stations. Formatlas
checks the recorded frames against the 45° step in the grounded part's
coordinates. It never generates a missing screw. The saved design view,
pattern elements, body boxes, cache links, placement and draw records
must agree. Two pairs of part references share document IDs, so these
IDs alone cannot identify the prototypes. Seven separate cache identities
and database IDs distinguish them. The viewer keeps the assembly's own
fastener detail, not the finer meshes from standalone part files. It
ignores a repeated texture draw but reads the surfaces following it.

One flat mirrored layout also uses `既定`, with 13 occurrence-level
appearance entries. Here the number of placements is **not** the number
of bodies. Formatlas reads the body IDs and bounds for each occurrence
from AmRx, then requires a matching render node for every body. Both
bodies of one part are selected, hidden or isolated together. Separate
placements of the same part remain independently selectable. Source
references of derived parts are not additional placements. The reader
checks the attachment reference and OLE storage class without opening
the packaged document.

The reader also recognizes one family-member layout: a grounded part
and a circular pattern of two to four copies of another part. The
converter omits the seed and stops at a final table reference. Formatlas
reads that record, checks the embedded table identifier separately from
the placed parts, and follows the original pattern elements back to their
state records and named instances. It does not open the workbook or
select a member by filename. All frames must be present in the file
and agree with both the pattern and the saved display. A legacy Master
marker is accepted here alongside a single Default view with no decoded
visibility overrides.

The corresponding four-pin factory has one extra reference with no
placement. It shares a key with a pin, but has a different occurrence
ID. Formatlas checks its link to the grounded part, the part number
and identifier in all three bill-of-materials variants, and a second
grouped list of the same variants and pins. The five displayed parts
must still have complete state, placement and graphics records. This
does not identify arbitrary missing parts as hidden or suppressed.

The [box assembly](https://github.com/Developer-Autodesk/design.automation.inventor-csharp-basics/tree/627367284246842012d366b5528ec8dbe737e5ad/Solution/clientApp/inputFiles)
has three placements and 904 triangles. The repeated handle has 438
triangles per copy. The mesh encloses about 4.5% less volume than the
part's measured solid. The [engine example](https://github.com/autodesk-platform-services/aps-model-simplification/tree/f860ad5ca34a0dc03b73738c043a6a582376aab0/forgesample/wwwroot/files)
contains a separate rear exhaust manifold assembly with two placements
and 14,272 triangles. Its clutch bell assembly displays three parts
(6,026 triangles). The two gear files share a document ID but have
distinct database and reference IDs. One file name says 25 teeth; the
saved instance title and both the original and display geometry show
24. The two-, three- and four-pin flywheel members display 4,334,
4,622 and 4,910 triangles. The companion files span different saved
versions; they are not substituted for the embedded geometry. The
unnumbered factory produces the same mesh and component list as the
four-pin member. The full engine does not open.

The carburetor has eight placed parts and 28,390 triangles. All
oriented triangles matched saved graphics in the corresponding part
files, including all 2,094 spring triangles. This checks the display,
not solid accuracy: the spring mesh encloses about 7.2% less volume
than the part's cached volume property. Its precise boundary could
not be verified independently.

Two [fishing reel cover assemblies](https://github.com/TWiesendanger/ExtrabbitCode.Inventor.MetaReader/tree/1c63ff6115f4ed692634feafefcb041efdb09188)
show 4,656 and 7,314 triangles. Each has a second material pass on the
same 114 bearing-housing triangles. All five placed meshes matched the
oriented triangles from four separate part files. This does not enable
the nested reel assembly.

The same repository's `Winding-Handle.iam` opens with 16,600 triangles:
364 on the arm, 310 per spindle and 7,808 per grip. One narrow triangle
per grip disagrees with a saved smooth normal. Both copies retain the
original triangle and normals. This is the assembly's own saved display,
not a reconstruction or a source for dimensions.

Two [HaptHexa sensor board saves](https://github.com/tmcit-caolab/hapthexa_hardware/tree/f3c2eb3ed8b34da0b37aa20f55f0ef3abed68e67/2019_R1/Inventor/Tibia)
share a document ID and placements, but display 2,024 and 1,208
triangles. Each copy of the adjuster has 744 triangles in one save and
336 in the other. Both meshes account for all 43 faces and 112 boundary
edges of the separate part. The viewer keeps each file's own mesh.

The standalone [HaptHexa mirrored servo](https://github.com/tmcit-caolab/hapthexa_hardware/blob/f3c2eb3ed8b34da0b37aa20f55f0ef3abed68e67/2019_R1/Inventor/X430/XL-430_mir.iam)
has 13 placements of six parts, including eight spacers. All 17,454
triangles in its 14 body meshes matched the separate part displays.

The [mirrored yaw unit](https://github.com/tmcit-caolab/hapthexa_hardware/blob/f3c2eb3ed8b34da0b37aa20f55f0ef3abed68e67/2019_R1/Inventor/Thorax/yaw_unit/yaw_unit_mir.iam)
is the first supported **nested** layout. Open the group in Components
to select the servo's 13 children, or isolate the whole group. Children
use saved occurrence paths such as `Part · 1:3`, not guessed filenames.
Two other parts sit beside the group. The first child owns two bodies,
so 15 selectable parts account for 16 meshes and 20,982 triangles.

The spacer displays in both assemblies have small overlaps. Three
triangles on a curved face lie flat against the end faces, just as
in the separate part's saved display. Formatlas keeps both sides.
The similarly named `yaw_unit_mir1.iam` is not supported. It lacks
the independent nested body list and its fastener mesh crosses itself.

The parent's AmRx entry contains no child body list. Instead Formatlas
checks the independent AmDc path, body ID, placement and box records
against the parent's own display. Each child placement is the parent
transform multiplied by its local transform. All 13 appearance records
belong to the selected Default view's group. They aren't a body count or
visibility switches. Other nested assemblies, additional view overrides
and alternate levels of detail are not supported.

## Part verification

The public [NIST CTC-01 Inventor 2021 sample](https://www.nist.gov/document/nist-ftc-ctc-pmi-cad-models)
produced one valid solid with 139 faces, including cylindrical and conical
surfaces. The decoded part and converted STEP both span 800 × 450 × 150 mm.
Their volumes agreed within the decoder's reported uncertainty.
The [separately published STEP design](https://github.com/cadmpeg/cadmpeg/blob/af505c33ac005bf23bf688d176fad7e46dee2107/corpus/nist-pmi/README.md#solid-geometry-twins)
has a different origin, face partition and volume. It is not an exact
reference for this part. A second local part also produced one valid
solid.

Of the 11 Inventor 2021 parts in the NIST FTC/CTC collection, six
passed: CTC-01, CTC-03, CTC-04, CTC-05, FTC-09 and FTC-11.
CTC-03 and FTC-09 contain sheet-metal
history or annotations that do not need to be rebuilt to show the solid.
FreeCAD read the converted solids with 131 and 91 faces respectively,
matching the decoded tight bounds and volumes within 0.001 mm and
0.001 mm³.

For CTC-05 the conservative control hull extends to Y = −10.842 mm,
but the actual part starts at Y = 0. The four saved blends matched all
1,504 control points and 252 knot entries, counting multiplicities.
The largest difference between a blend's 3D edge bounds and the
imported face bounds was 0.000464 mm. All 158 face checks passed.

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
