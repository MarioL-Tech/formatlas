# Development roadmap

## Work queue

Start with CAD. Take one task at a time and keep each change independently
reviewable. **In review** means tested on a branch, not available on
`main`. Mark a task shipped only after verifying the merge. If a reader
cannot reproduce geometry, record the failing case and move on.

| Order | Task | Acceptance check |
| --- | --- | --- |
| CAD-01 | FreeCAD `.FCStd` saved part preview | Read a visible saved BREP without loading scripts or recomputing the document. Compare against FreeCAD. Reject unsupported placement, visibility or link cases rather than showing the wrong solid. |
| CAD-02 | FreeCAD placement and link coverage | Check translated and rotated parents, repeated instances, hidden objects and missing references against world-space bounds. Never fetch external files automatically. |
| CAD-03 | Inventor `.ipt` reader evaluation | Compare local open-source readers on recent parts with known dimensions, including curved surfaces. Report failures by version. Gate `.iam` separately on component placement and missing references. |
| CAD-04 | SolidCraft `.sc` and `.solidcraft` | Check the versioned format and license. Test saved shapes and unsupported features without executing a project. |
| CAD-05 | Fusion assembly fidelity | Reproduce the six-visible versus eight-exported case and three broken links in [the conversion tests](fusion.md). Keep `.f3z` disabled until visibility and missing references are reliable. |
| CAD-06 | Static GLB, then glTF | Test indexed and non-indexed triangles, nested transforms, units and missing buffers. Label as mesh geometry. No network resources. |
| CAD-07 | Drawing formats | Verify DXF layers and paper space separately, then test DWG and DGN readers against dimensions, arc sweeps and block transforms. |
| CAD-08 | Larger CAD families | Evaluate IFC, JT, SOLIDWORKS, CATIA, Creo, NX and Solid Edge separately. Require real samples and an offline open-source reader for each capability. |
| CAD-09 | Smart measurements | Check parallel hole spacing, local wall thickness, trimmed face area, total area and volume against original CAD geometry. Never infer a solid from open surfaces. |
| CAD-10 | STEP assembly hierarchy | Distinguish repeated components from their definitions. Check world-space placement, missing references and isolated loading before showing a component tree. |
| CAD-11 | Assembly interaction | Highlight, hide and isolate individual occurrences. Keep hidden geometry out of picking and printing. Preserve the original document and each tab's view. |
| CAD-12 | Broader CAD coverage | Revisit blocked readers with reproducible geometry and visibility tests. Keep native dimensions separate from converted previews. |
| CAD-13 | 3D display styles | Switch per tab between shaded surfaces, crease outlines and wireframe without changing picking, dimensions, section cuts or component visibility. Check print snapshots without selection tint. |
| CAD-14 | Exploded assembly views | Spread placed components radially or along a model axis. Keep all bodies of an occurrence together. Pick, hide and print at the displayed positions. Pause measurements and restore the assembled view without reloading. |

For each import, check a successful case and a refusal, source hashes,
size limits and the actual desktop view. Check orientation and scale
against a known reference, not just a successful parser exit. Only original
CAD curves and surfaces may supply native dimensions. Separate mesh
measurements, converted previews and embedded thumbnails in the UI.

**Immediately after CAD is complete, start the general interface redesign.**
Check the CAD acceptance criteria and outstanding blockers first. Reader
evaluations and individual preview or display features do not finish CAD.

After the redesign, work through document layouts and links, searchable
structured text, media tracks and subtitles, and Linux packaging. Verify
each on ordinary Linux as well as NixOS before claiming distribution support.

## CAD acceptance checkpoint — not final

At `5eb7b00` (#188), the package passed 238 Rust and 273 Python
tests. The initial tab-loader tests checked mixed-case IGES and FreeCAD,
the 20 × 14 × 6 mm IGES display bounds, measurement source, component
export eligibility, GLB and 3MF units, a required-extension refusal,
DXF model geometry and unchanged source bytes.

At [#215](https://github.com/MarioL-Tech/formatlas/pull/215), all six
tests in `src/cad_open.rs` passed in the offline package (266 Rust and
289 Python tests). They use the actual tab's background file job. With
the helpers on PATH, run `cargo test --locked cad_open:: -- --include-ignored`.
The newer checks include cancelling an uncached import, measuring the
original 20 × 10 × 6 mm STEP box and 10 × 20 × 30 source-unit BREP box,
and refusing measurements after replacing a loaded temporary file. The
FreeCAD document containing the same BREP remains a saved preview, not a
measurement source. OBJ and STL retain source units; embedded glTF keeps
metres and the expected placed Z-up geometry. A relative glTF buffer is
refused even with the corresponding sidecar present. These cases do not
exercise a window, rendering or printing. The desktop gate is still open.

| Deliverable | Evidence checked | Remaining gate |
| --- | --- | --- |
| Broader SOLIDWORKS and Inventor parts and assemblies | `src/sldasm`, `tools/solidworks_import.py`, `tools/inventor_blends.py`, `tools/inventor_flat.py`: the standalone imported part loaded 1,964 triangles; the toy car loaded 13 rows and 11,860 triangles; the battery lid loaded three leaves and 5,184 triangles; the load-cell contact loaded six leaves and 6,292 triangles. | The BALL-E assembly still loads 52 rows without 3D. Tibia remains refused. More saved-state and geometry coverage needed. |
| Extend CATIA, NX and Creo 3D | `tools/catia_mesh.py` loaded FTC-06, #129 stepped support (348 triangles), #165 direct Solid (778), #168 one-sided Pad (12) and #178 positive-axis sleeve (232); `tools/nx_display.py` loaded CTC-01. `src/creo.rs` loaded three pictures each for plain and numbered examples. | FTC-08, the spur gear and NX CTC-04 refused. CATProduct structure and Creo pictures do not count as new 3D layouts. |
| Component properties, inventories and measurements | `src/model/components/properties.rs`, `src/dimensions.rs`, `src/export/components.rs`, `src/sldasm/inventory.rs`. Checked measurement scope restoration, IGES spacing, wall thickness, trimmed area, volume, loaded and saved trees and grouped CSV. | Check export dialogs, pin editing and dragging on a safely isolated display after recovery. No manufacturing BOM or precision measurements from previews. |
| Faster assembly loading and interaction | `src/step.rs`, `src/model/pick.rs` and `src/cad_renderer/edges.rs`: #126–127, #150, #167, #169, #197 and #201 benchmarks below. Checked clipped and displaced picks, exact stream length and per-occurrence line ranges. | Pick cache results do not cover cold transfer. Check end-to-end responsiveness, including interleaved meshes and exploded wireframes. |
| Final format and issue review | Non-GUI loader matrix below, plus format-specific checks throughout this roadmap. | Still need visual orientation, scale, interaction and print checks on the final build. Review each format's limits and unresolved failures; do not start the redesign yet. |

The separate offline matrix exercised `Formatlas::load_file` in a
test build, not a window or the installed GUI. At #147 one of 102
outcomes changed: the 192-handle CATIA washer opened with 312 triangles.
The stepped support retained 348 triangles. A second
CATIA washer layout returned 372 triangles. The
CATIA box returned 12 triangles without measurement authority;
a different 17-face CATPart was refused. Three public binary STLs and a two-layer
test mesh opened, and a nonfinite last coordinate was refused.
Three colored STEP assemblies had the
expected color counts and identical vertex, index and color arrays
on reopening. The front and rear SOLIDWORKS axles
returned 698 and 4,832 triangles. KUKA returned eight structure rows
without geometry. At #151 the rebuilt test matrix retained all 102
outcomes and added two numbered Creo 9 bars. At #153 only the Inventor
pivot pin changed, from refusal to 500 triangles without measurement
authority. At #154 all 104 outcomes held and the added intake plate
returned 1,945 triangles. At #155 all 105 outcomes held and the added
seal returned 24,576 triangles. At #156 all 106 outcomes held and the
added rear cover returned 17,624 triangles. At #157 all 107 outcomes held
and the connecting rod returned 1,320 triangles with no measurement source.
With the #165 helper the #164 loader changed only the 17-face CATPart
from refusal to 778 triangles. At #168 all 110 previous outcomes held
and the one-sided Pad opened. At #171 all 111 previous outcomes held
and the twin-pin sensor opened. At #172 all 112 previous outcomes held
and the slide boot opened. At #176 the rebuilt loader retained all
113 outcomes and added the imported SOLIDWORKS part. The #177 rebuild
retained all 114 outcomes. At #178 the same test loader with the new
helper retained those outcomes and opened the positive-axis sleeve.
At #179 all 115 results held and the split ring opened with 664 triangles.
The rebuilt #180 loader retained all 116 results.
At #181 all 116 results held. Both builds also opened two 3MF metadata
variants, STEP wedge and hole fixtures, and 3,500- and 4,500-cylinder
STEP assemblies (3,501 component rows and geometry only, respectively).
At #182 only the latter changed: 4,501 rows with the same 1,116,000
triangles and original measurement source.
At #183 all 122 results held and the compression button opened with
2,750 triangles and no measurement source. At #184 all 123 results held.
The first clutch shoe opened with 13,178 triangles and no measurement
source; the second was refused. Of 125 jobs, 64 returned indexed meshes
including the paired-pattern IAM, eleven
returned triangle files, five SOLIDWORKS assemblies had meshes and two
had only structure. Two CATProducts returned structure,
two Creo cases returned galleries, and one DXF returned measurable model
space. All eight supplied controls returned 3D geometry. Only native STEP,
IGES and BREP indexed outputs had a CAD measurement source. Checked
FreeCAD, Fusion, Alibre, SolidCraft, Inventor, SOLIDWORKS, CATIA, NX,
STL, OBJ, 3MF, GLB and embedded glTF alongside those native readers.
Source hashes were unchanged. The 38 refusals comprise 23 invalid-file
controls and 15 unsupported cases: Tibia, clutch shoe 4, FTC-08 CATPart, NX CTC-04,
panel CATProduct, multi-component Fusion, stale SolidCraft, required
3MF extensions, the CATIA spur gear, robot part 3
and NX MTC plate and box, plus the panel CATPart
and both Creo 9 bars. A refusal checks
the boundary, not format support.

At #190 both Creo 9 bars changed from refusal to a single saved
picture each. The other 123 outcomes held, including all eight supplied
3D controls. The 125 jobs now include four galleries and 36 refusals.
The paired NIST check below also held, including all 104 pictures.

**Preview process limits (#217).** A 4,100,000 KiB address-space
ceiling caused 49 extra refusals before the sandbox could start.
The helper now caps inherited soft and hard limits separately instead
of trying to raise either one. With that ceiling, the 47 meshes and
two structure results returned. All 125 background jobs matched the
normal baseline under separate address-space, file-size and CPU
ceilings. An Inventor sensor also produced byte-identical output
with all three reduced together. The maxima remain 4 GiB of address
space, 160 MiB per file and 60 CPU seconds; a large job may still
exceed a tighter budget. Package: 267 Rust and 290 Python tests.

**Inventor clutch bell (#208, non-graphical).** The [three-flat
part](inventor.md#clutch-bell-with-three-flats) now opens separately
from the previously supported assembly. Across 68 public IPTs and
their mixed-case aliases (136 file jobs), only case 37 changed:
28 detailed previews in millimetres, 40 refusals with STEP guidance.
Both names produced the same 2,512 triangles and 2,552 vertex slots.
The 27 earlier previews, all source hashes, the separate eleven NIST
results (six previews) and the broader 125 loader outcomes held.
The package passed 255 Rust and 286 Python tests. No desktop check
during recovery.

The version-24 reader checks the selected body after the chamfer,
six sketch profiles, eight bound edits and seven earlier evaluations.
It matches the three finished cuts rather than replaying the untyped
pattern. An independent section integral gave 1,155.473044548 mm³.
Review exposed two false positives: redirected seed references and
five reversed cone axes with shifted origins. Check the profile and
sketch links and the **signed** cone radii. The final verifier refused
2,056 decoded changes and accepted 24 reordered storage and loop
controls. Six truncated inputs gave no partial preview.

Offline checks matched all 1,265 packed boundary segments to the
54 original trims. The six rational intersections each became one
straight chord. Sampling 2,049 points per curve gave a largest
chord-line gap of 0.000938 mm rounded up. This is not a tolerance.
The mesh had 1,250 single-cycle vertex links, 7,536 uniquely reversed
sides, Euler characteristic −6 matching the source, and no improper
contact among 19,753 candidate triangle pairs. Area and signed volume
were 259 and 672 ppm below the original. No native measurements.

**Inventor engine piston (IPT 53, offline only).** Still refused.
The saved wrapper and kernel link select body 3046 in record 9.
Six edits and five earlier evaluations lead to the current fillet at
ordinal 11, delta 167. The diagnostic join rejected 562 changes.
This checks the saved result, not the unresolved fillet operation.
All 46 face and 98 edge boxes matched after including the two fitted
edge boxes, each expanded by its own recorded fit tolerance, in the
three adjoining cylinder bounds.

Each closed cubic follows one branch of the pin bore through the
outer wall. Rational Bézier bounds on all 32 spans put the curves
within 0.000509 mm of the cylinder intersections, inside their
approximately 0.001437 mm fit tolerances. That does not establish
that the converted mesh follows the **saved curves**. Even with the
solid and individual face checks passing, only 161 of 164 shared
stations met the 0.000001 mm curve check used for the clutch shoe.
At three added STEP seam vertices, subdivision excluded the entire
saved curve: distances were about 0.000001394 mm twice and
0.000003518 mm once before packing. All three still missed after
packing. Seven tighter OCCT read precision settings down to
0.0000001 mm returned identical mesh bytes. No vertex adjustment,
tolerance change or new preview.

**Inventor part checkpoint after #194 (non-graphical).** Loaded
68 distinct public IPTs with original names and mixed-case aliases
(136 file jobs). All input hashes held. Both names reproduced the
27 earlier detailed previews in millimetres, including vertex and
normal bits, indices, colors, scale and bounds. No component tree
or native measurement source. The other 41 gave matching refusals
with STEP guidance. The eleven NIST IPTs are a separate set.

The 284,869 stored triangles use all 163,693 vertex slots. Excluding
the known collapsed intake-plate apex triangle **only for comparison**,
all 854,604 directed sides have a unique reverse at exact packed
positions. Each mesh is connected; each of 142,334 vertex links forms
one cycle. Compared Euler characteristics with fresh cadmpeg 0.7.11
CADIR topology from all 27 sources (553 faces and 1,167 edges).
Checked loop continuity and reciprocal edge uses, counting the cone
point as a vertex rather than a full edge and the loop-free torus
as Euler zero. All 27 matched. This checks topology, not dimensional
accuracy, effective visibility or the absence of self-intersections.

**Inventor preview fidelity after #196 (offline, same 27 parts).**
Checked 2,071,485 candidate triangle pairs at exact packed positions,
again excluding only the collapsed apex triangle. No duplicates,
crossings, coplanar overlaps or contact beyond shared vertices and
edges. A separate arbitrary-precision Python check agreed on all
pair counts for the intake plate and rear cover.

Fresh STEP transfers with an instrumented OCCT helper reproduced
25 packets byte for byte. Checked their face spans against CADIR in
order. For the directly revolved boot and seal, matched strips to
carriers and face bounds instead. Across all 553 faces the largest
vertex distance to a supporting surface was under 0.000027 mm.
That is **not** a triangle error limit. On the rear cover's concave
0.381 mm round, even checking all edge midpoints and centroids missed
the peak: 0.03796 mm sampled versus about 0.038366 mm on closer review.

For all 284,869 triangles, bounded radial interpolation error using
a common projected direction for the lower bound and interpolated
vertex radii for the upper bound. Repeated the norm check in the
torus meridian and subdivided uncertain triangles. The initial
0.038 mm torus check failed. Numerical upper estimates in mm were
below 0.03837 for tori, 0.010 for cylinders, 0.008 for cones and
0.000022 for planes. Three curved controls with on-surface vertices
but excessive chord error failed as intended. These are one-way
checks against **untrimmed** supports, not certified tolerances.
Compared with cadmpeg's original-body results, mesh area differed
by −627 to +21 ppm and signed volume by −1,809 to +213 ppm.
No native dimensions from these previews. No desktop test.

Rejected a global OCCT 7.9.3 meshing change in a disposable build.
Enabling surface-deflection checks on all analytic surfaces changed
nine packets and reduced the largest sampled midpoint gap from
0.03796 to 0.01870 mm. But the rear cover's worst relative face-area
error grew from 0.41% to 0.63%. The intake plate gained a noncollapsed
triangle (zero-based 2,034) opposing all three vertex normals
(cosines −0.43 to −0.47), despite no intersection failures. Retained
the current mesher and the original face and normal checks.

**Separate NIST Inventor 2021 check after #198 (offline).** Replayed
the helper on all eleven IPTs. Six detailed millimetre packets retained
their counts and five refused with STEP guidance. All hashes held.
The six use all 90,134 slots. Of 114,834 triangles, 32 collapse at a
cone tip: two in CTC-01, twenty in CTC-04 and ten in CTC-05. Fresh
instrumented transfers reproduced those three packets byte for byte.
Each collapse uses three different indices but two coincident positions.
Matched each to a separate native point edge, its cone apex and the
exact packed position. The largest displacement from the original point
was under 0.000014 mm. Rejected 192 signed 0.001 mm perturbations.

Excluding those triangles only for comparison, all 344,406 directed
sides paired uniquely. Every mesh was connected, all 57,201 vertex
links formed single cycles and all corner normals agreed positively
with winding. No improper intersections in 1,114,513 candidate pairs.
All six Euler characteristics matched native topology (895 faces,
2,028 edges). Against the original-body measurements, mesh area differed
by −561 to +48 ppm and signed volume by −1,064 to +63 ppm. No geometry
edits, native measurement authority or desktop check.

**SOLIDWORKS part checkpoint after #193 (non-graphical).** Loaded
73 distinct public SLDPRTs with numbered lowercase and mixed-case
aliases (146 file jobs). The set includes the 11 NIST parts below.
All source hashes held. Compared with the earlier imported-part
reader, neither acceptance nor triangle counts changed:

| Result | Files | Triangles | Vertex slots |
| --- | ---: | ---: | ---: |
| Saved mesh, metres | 5 | 11,954 | 16,214 |
| Saved solid preview, millimetres | 15 | 28,114 | 22,778 |
| Refused with STEP guidance | 53 | — | — |

Both names produced identical labels, vertex and normal bits, scale,
detail level, indices and color arrays, or the same refusal. No
component tree or native measurement source on either preview path.
This tests loader consistency, not independent solid accuracy.

**SOLIDWORKS part geometry after #199 (non-graphical).** The legacy
saved-mesh path now checks all three corner normals against the
triangle before and after packing, using the inline assembly checks.
The old reader accepted 58 sampled normal reversals across the five
saved meshes and a synthetic subdivision that collapsed when packed.
The new reader rejected all of them. Replaying all 73 originals
before and after gave identical vertex, normal, index and scale data
for the same 20 previews, with 53 refusals. The broader 125 loader
outcomes also held; 523 offline package tests passed.

All 40,068 packed triangles used their full vertex arrays, had
positive agreement at every corner and balanced reverse sides.
An exact offline check of 382,792 candidate pairs found no overlap
or intersection beyond shared vertices and edges. In 19 parts each
directed side was unique and all 18,948 vertex links were single
cycles. The 1,964-triangle imported part has four repeated directed
sides at coincident positions; position alone cannot distinguish
its contact edges. No welding or new layout admission.

**SOLIDWORKS [four-post servo block](solidworks.md#servo-block-with-four-posts)
(#231, non-graphical).** The standalone version-10000 block now opens
as a checked solid preview without measurements. In paired file jobs
on 73 public SLDPRTs, only the block changed: 23 open, 50 refuse.
The previous 22 mesh dumps were byte-identical. Two additional names
retained all 1,776 triangles and 1,802 slots. Eight truncations failed.
Without companion files the assembly still loaded ten rows and 24,188
triangles under two names. All 125 broader outcomes held. The package
passed 275 Rust and 304 Python tests. Desktop checks remain open.

The nine visual records name three sketches and a cut, not four
sketches. The last sketch was edited after the cut. The header time
is another 644 seconds later and matches the Default content map,
which names the cut and repeats body atom 103. The visual properties
match across four streams. The layout check rejected 4,005 distinct
alterations, including 42 tested through opening. Two later truncations
passed layout selection but failed conversion. The helper rejected
842 face and 487 diagnostic changes. The specific internal edges and
dangling ends do not authorize a changed cut region or sketch replay.

Independent checks matched all seven sketch circles to the cylinder
axes and radii within 0.000000004 mm. The rectangular base, four
posts and three blind holes reproduced all 20 face areas, total
area 1,716.884950 mm² and volume 4,291.651329 mm³. Matched 894
segments on 26 inter-face trims and seven periodic seams. Detected
3,576 segment changes. Exact checks found no improper contact in
29,631 candidate triangle pairs.

**SOLIDWORKS [compound servo gear](solidworks.md#compound-servo-gear)
(#213, non-graphical).** The standalone 40/8-tooth gear changed from
refusal to a checked conversion. In paired runs on 73 public SLDPRTs,
22 now open and 51 refuse. All 21 previous mesh dumps matched exactly.
The gear and two aliases returned 4,700 triangles and 5,278 slots
without a measurement source. Eight truncations failed. In a separate
test with no companion files mounted, both loaders returned ten rows
and 24,188 triangles for the assembly under two names. The broader
125 outcomes held. The package passed 263 Rust and 289 Python tests.
Desktop verification remains open.

The saved body chain follows construction order. The resolved list
uses last-edit order with creation stamps: the second boss comes
after the cut. The state check rejected 1,362 distinct altered files,
including 46 also tested through part opening. Two later truncations
passed that check but failed in the helper. The upper cap spans one
binary64 step. The upper walls end at its lower limit and the bore
at its upper limit. Checking those roles separately caught changes
that rounding all three together missed. The helper checks rejected
4,315 individual report changes and accepted 18 face orderings.

Independent offline checks matched 337 sketch curves and 578 planar
solid edges to the two tooth profiles and through bore. Integration
gave 101.022477 mm³ and 269.842466 mm². Matched all 292 converted
patches and 2,638 boundary segments on 866 inter-face trims, plus
one periodic seam. Detected 10,552 segment changes. No improper
contact in 51,296 candidate triangle pairs. These checks do not
rebuild missing profile loops or authorize measurements.

A similar **32/7-tooth gear remains refused**. Its small wheel has
one shoulder at radius 1.5 mm and six at 1.6 mm. Matching all 274
sketch curves required the stored angles 6.42857° and 12.857°, not
ideal fractions of a turn. Two of 470 planar edges share a corner
0.0000007515 mm from the predicted station at the join. It matches
the circle's zero-parameter point, not the axial line through the
opposite end. Independent integration reproduced the 0.183649 mm⁵
gap between the two nearby principal moments. The decoder leaves
two directions undefined, but these moments are not equal. Moving
the atypical tooth to any of six other stations preserves area and
volume while shifting the centroid by more than 0.0005 mm.

**SOLIDWORKS shaft with an end flat (offline, still refused).**
The two sketches and all five native vertices agree with an 11 mm
shaft of radius 0.65 mm, cut back to X = 0.35 mm over the last 2 mm.
Subtracting a circular segment and independently integrating the two
remaining sections reproduced the volume (14.137110 mm³), centroid
and central second moments. All five analytic face areas matched.
The two lower moments differ by 0.087703 mm⁵, below the decoder's
0.145938 mm⁵ separation threshold including uncertainty. It therefore
withholds two axes, **not** because the moments are equal. The cut also
produces a nonzero XY product (−1.018220 mm⁵). Mirroring the flat,
moving it to the other end or doing both preserves all three principal
moments but changes the centroid by at least 0.03099 mm. Keep the
equal-moment gate; the standalone part does not qualify.

**SOLIDWORKS [three-sketch servo arm](solidworks.md#saved-solids-with-incomplete-sketch-history)
(#212, non-graphical).** One of 73 public SLDPRTs changed from
refusal to a checked conversion: 21 now open, 52 refuse. All 20
previous previews retained identical mesh data. Two additional names
opened with the same 3,068 triangles and 3,230 slots; eight truncation
jobs failed. All 125 broader outcomes held and the package passed
262 Rust and 287 Python tests. No native measurements or assembly
change. Visual checks still await desktop recovery.

An eight-record state from a different part named a cut instead of a
third sketch. A count-only extension accepted the swap and also took
the four-sketch arm's state. Both layouts now require matching IDs,
creation stamps and catalog roles. The active header must repeat
Header2 except for the verified object-handle shift. The resolved
history must include the interleaved extrusions. Across the two arms
the state check refused 1,760 distinct altered files. Four further
truncations beyond the checked records reached the helper and failed
there. Sixty state refusals also went through part opening.

The three-sketch arm's 97 raw face keys and enclosures agree with the
original faces. All 118 face attributes checked against the three
extrusion identities and stamps. The body name matches the first boss,
not the last modifier. The display strips have 22 positions over
0.001 mm from their carriers; they are not the preview. All 97
converted patches matched individually, with maximum slot residual
below 0.00000031 mm. Checked 1,606 segments along 269 inter-face
trims and eight periodic seams. Detected 6,424 diagnostic segment
changes. No improper contact in 32,371 candidate triangle pairs.

The saved loop lists in the normalized sketches are empty. Comparing
their nonconstruction curves separately with the solid's four levels
gave 225 matches, bisecting the inner socket arcs for comparison only.
Of 80 rotations at 4.5° spacing, exactly the 20 equivalent phases
matched the socket floor and rim. Rejected 1,182 coordinate or radius
changes. Independent sections gave 178.956166 mm³ and 407.402612 mm²,
with all 97 analytical areas accounted for. The packed mesh differs
by −777 and −271 ppm respectively. This is not a sketch solver.

**SOLIDWORKS per-face checks after #211 (non-graphical).** Rotating
only the positions and normals by half a turn around each axis of
the part box still passed the previous aggregate checks in all 15
trials across five saved meshes. The new reader rejected all 15.
Each saved enclosure now has to match one distinct original face
within 0.000001 mm and contain its own strips at stored precision.
The helper measures the faces separately from the body. The limit
of 512 faces bounds the comparison in either order.

All 330 matches agreed with an independent join by native face key;
the largest bound difference was below 1.2e−13 mm. Comparing the
16,214 position slots directly with double-precision limits would
exclude 8,651. Rounding the limits to binary32 left 45, all covered
by the existing comparison near coordinate zero. No vertex changed.
Rejected 330 duplicate keys, 330 exchanged box pairs and 330 moved
centers that the previous reader accepted. All 330 altered helper
replies failed; 40 reordered replies preserved the geometry. The
73-file comparison kept the same 20 previews with identical vertex,
normal, index and scale data, and 53 refusals. All 125 background
loader outcomes held and 548 package tests passed. No new layout,
native measurement authority or verification of exact trim coverage.

**Inventor assembly checkpoint after #192 (non-graphical).** Loaded
80 distinct public IAMs twice each, under their original names and a
mixed-case alias. The 20 saved meshes matched the #163 helper output
for vertex and normal bits, indices, scale, labels and component ranges.
The 60 refusals gave matching STEP guidance. Source hashes held. These
160 jobs overlap earlier checks and add no new reader layouts.

Counting each preview once: 170,898 triangles, 160,886 vertex slots,
166 tree rows and 145 selectable leaves. All 19 unindexed slots repeated
drawn positions. The 19 narrow facets disagreeing with a smooth normal
were on four leaves in two files. Each had independent normal support
at every index; the largest combined share on any leaf was 307 ppm
of its mesh area. No winding changes. Verified millimetres, no native
measurement source, export draft eligibility and CSV contents under
three masks per preview and filename. No export dialog or disk write
tested. Agreement with an older helper checks consistency, not native
geometry accuracy or current external part revisions.

On those same packets, searched by row, isolated, highlighted,
restored and hid each of the 145 leaves. Checked CPU draw ranges
and targeted the largest triangle of each isolated leaf normally
and under radial and X/Y/Z explosion at 60%. All 725 picks selected
the expected leaf; clipping the entire model excluded every hit.
This does not test occlusion by other leaves or live GPU rendering.

An offline sweep of all 145 packed leaves found no transverse
intersection of triangle interiors within a leaf. Used exact integer
coordinates from the binary32 words and rational intervals along
the planes' line of intersection. Bounds and shared-edge filtering
left 1,136,239 candidate pairs. At one actual triangle per leaf,
detected 290 deliberately crossing probes and excluded 290 separated
controls. This does not cover coplanar overlap, boundary-only contact
or intersections between occurrences. It is not a runtime test.

**Coplanar check after #236 (offline).** Reopened all 22 supported
IAMs with the packaged helper. All packets matched the post-#222
baseline. Within each of the 151 leaves (191,408 triangles), two
independent exact checks found the same 151 pairs with positive-area
coplanar overlap. One grouped integer planes and tested edge half
spaces. The other swept 1,550,362 bounding-box candidates, then used
projected intervals on the 136,883 coplanar candidates. Detected 453
overlapping controls and excluded 302 touching or separated controls.

- Seven pairs are the carburetor spring's opposite flat-cut triangles.
  The other 144 are nine per spacer on all eight copies in each of
  the mirrored servo and yaw unit. All overlaps face opposite ways.
  This is distinct from transverse crossings or contact between parts.
- Each spacer matches all 1,026 oriented triangles from the separate
  IPT. Its graphics for cone key 5 include three narrow triangles
  lying in the planes at X = ±0.5 mm to display precision. Their seven
  corners repeat planar face positions and lie within 0.000000068 mm
  of the cone. The chords depart from it: the largest edge-midpoint
  deviation is 0.00003368 mm. Exact polygon intersections with the
  triangles on keys 2 and 4 cover those three triangles completely,
  totalling about 0.0000028874 mm² per spacer before packing. This
  overlap is in the saved display. No repair or reader change.

An earlier refusal census, before #220 and #222, found 20 successful previews. The
HaptHexa force sensor assembly at roster case 56 passed the placement
and four-occurrence view checks but lacks the required `CacheGraphics`
streams. A separate compound stream inventory found no saved graphics
paths. It is refused before mesh decoding; an occurrence list alone
cannot supply the geometry. No linked part was opened.

**Shaft refusals before #222.** The public front-drive transfer
shaft assembly (roster case 8) failed
earlier than tessellation output: all five saved draw effects end in
six zero bytes after `01`, not the five expected on this layout. A
separate diagnostic matched the body identifiers, bounds and ten draw
matrices, consuming the complete cache. Two neighboring facets (2515
and 2516 of 3,710, zero-based) oppose all six saved corner normals and
fail both existing surface checks. They cover 4.772 ppm of the saved
face area. Exact comparison of 33,179 overlapping-box pairs found
5,565 shared-edge and 19,504 shared-vertex contacts, with no additional
contact or crossing. Both adverse facets contacted only their expected
edges and vertices. This does not explain the normals or prove trim
accuracy. The 30-byte view settings and the extra trailer byte remain
unverified. Do not admit the mesh by changing padding, flipping facets
or inferring visibility. The source hash held; no preview was emitted.

The separate `Shaft1.iam` (roster case 14) has the same six-zero
trailer on all six draws. Unlike case 8, its 3,910 saved triangles
pass both unchanged surface checks and display packing. Comparing
684 effects across the two refusals and all 20 accepted IAMs, the
367 short face effects repeat their buffer's vertex-slot and index
counts at the same offsets in both lengths (178 and 179 bytes).
No fixed byte discriminates the two lengths. In several controls,
the 178-byte effect matches the longer prefix after excluding the
leading identifiers and counts; those fields are not a verified
width selector. The two shafts have byte-identical 30-byte view
settings with two nonzero lanes, `0x8004` and `0x8003`. Two accepted
controls have 30-byte settings with just `0x8007`, so the size alone
does not identify the view layout. No wider admission or visibility
inference at this stage. See #222 below for case 14.

**Inventor cache revision cross-check (offline only).** The separate
`CacheGraphics` document summary contains a named `SCHEMA_REV`
integer. Of 80 public assemblies, 11 lacked the entire cache
and two had different scene framing. On the 17 readable revision-35
scenes, all 2,809 ordinary effects ended in `01` and five zero bytes.
On 21 revision-36 scenes, all 2,144 ended in `01` and six zero bytes;
127 nested texture passes had a separate ending. Checked draw counts
and consumed the complete vertex and index buffers by descriptor on
these 38 scenes. This is not a full geometry or ownership check.
Eleven of 29 revision-38/39 scenes had short records or other endings
under the same scan. Do not extrapolate the revision rule to them.

Cases 8 and 14 both report revision 36, as does `Bearing1.iam`
(case 4). That bearing first fails the name check: its only fallback
label contains a slash. A diagnostic placeholder reached the same
trailer refusal. All three share the exact view settings of case 1,
which has no graphics cache. Across 35 framed view samples, one array
was empty; in the other 34, clearing the high bit of each nonzero
word and adding the results gave the array length minus one. This
does not identify the owners or visibility of those entries. No
reader change, label substitution or new preview shipped.

**Inventor view settings versus browser entries (offline).** Re-read
the 80 pinned IAMs with cadmpeg 0.7.11. Of 78 compared, 70 had one
nonempty settings array in a single view. The low 15 bits of the
first word equalled the AmBrowser root child count minus three in
66, but the occurrence count plus three in only 50. Case 44 had an
empty array. Cases 13 and 17 had a different segment header and
schema 15; neither was compared.

- In cases 1, 4, 8 and 14 the root has seven browser children.
  Only AmRepresentationFolder has three children, and the sole
  AmPartInstEntry is last. In all six order-preserving choices of
  four rows that keep the part and match the nonzero branch sizes,
  the second row is that folder. Empty assemblies 2 and 16 also
  have this three-child branch. Case 9 instead selects Master and
  fits the seven-child Origin folder in the Default settings.
  The shape comparison rejected 896 individual bit changes across
  these seven arrays. It does not identify the omitted rows or
  prove that Inventor uses this browser projection.
- In seven related nine-view files, 21 pairs of representations had
  identical settings after the record header but different visibility
  lists. For instance, views 4 and 9 had 36 versus zero single-key
  records. Not every key still names a root occurrence. Checked the
  separate membership, path references, values and suffixes; do
  not use the settings array as a visibility mask.
- For case 14, independently read all five face buffers. Exact rational
  segment/triangle checks on the original positions and again after
  binary32 display packing each classified 44,293 overlapping-box
  pairs: 17,294 disjoint, 21,134 shared vertices and 5,865 shared
  edges. No additional contact, overlap or crossing. Cases 8 and 14
  have identical browser payloads but distinct document, database
  and cache identities. The browser label cannot select the mesh.

**CAD-03 — [Single grounded Inventor shaft](inventor.md) (shipped,
[#222](https://github.com/MarioL-Tech/formatlas/pull/222)).**
`Shaft1.iam` (case 14) opens as one selectable occurrence with
3,910 saved triangles. The sole Default view must contain exactly
the camera and checked settings record. The reader matches the
grounding in both directions, the identity placement, original part
reference, seven cache fields, body and six draws. The cache must
declare revision 36 and one document. Single transferred occurrences
now require this layout rather than generic draw framing. No linked
part access, general visibility inference or native measurements.

- Independent decoding matched all 11,730 indices and 4,432 packed
  vertices, with maximum position error below 0.0000007 mm. The
  same-label case 8 has identical Meta and 25 identical browser
  records, but a different graphics attribute and the normal conflicts
  above. It remains refused. Six substitutions from that case failed.
- Refused 1,518 targeted changes to catalog, occurrence, view, grounding,
  placement, cache, draw and mesh data, including recalculated occurrence
  hashes. Shortening all six trailers would pass the generic mesh
  decoder. The new route rejected all 63 nonempty combinations.
- On the same 80 IAMs, 22 now open and 58 are refused. All 21 previous
  packets matched byte for byte. Checked both filename cases, component
  ranges and three inventory snapshots per success. All 125 broader
  loader outcomes held. Offline package: 270 Rust and 297 Python tests
  passed. Desktop acceptance remains pending.

**Inventor bearing case 4 (offline, still refused).** The browser
repeats the slash-bearing component label with an occurrence suffix.
The detailed list also contains a slash, and the reference has no
display name. There is a separate geometry problem:

- The placement maps local XYZ to YZX. Meta, the 24 face draws and
  the edge draw agree. All 7,560 triangles agree with their normals,
  but 66 seam segments each have two uses in each direction without
  an indexed mate. Both existing surface checks refuse this mesh.
- Following only unambiguous edges separates eight connected sets:
  two rings (1,926 and 1,710 triangles) and six sets of 654 each.
  Each set closes with positive signed volume on its own. Across
  them, two independent intersection checks found the same 155
  transverse triangle pairs among 58,202 overlapping-box candidates.
  All crossings were between a ring and a smaller set. The same 155
  pairs crossed after placement and binary32 display packing. Neither
  renaming the part nor testing each set separately fixes this.

**NIST FTC/CTC part checkpoint after #189 (non-graphical).** Separate
from the 125 jobs above, opened all 69 archive parts via the background
file loader under their original names and mixed-case aliases (138 jobs).
These sets overlap; do not add them as unique files. Verified input bytes
against the archive before and after the paired run.

| Reader | 3D previews | Saved galleries | Refusals |
| --- | ---: | ---: | ---: |
| SOLIDWORKS | 2 | 0 | 9 |
| Inventor | 6 | 0 | 5 |
| CATIA | 6 | 0 | 8 |
| NX | 4 | 0 | 7 |
| Creo 4 and 10 | 0 | 22 | 0 |

The 18 previews total 349,118 triangles counting each original once.
Both names gave identical vertex and normal bits, indices, color arrays
and scale. Verified metres for the two SOLIDWORKS displays, millimetres
for the others and no native measurement source. For each numbered
Creo part, a plain `.PrT` alias returned the same ordered picture sizes
and pixels (104 pictures across originals). All 29 refusals retained
the same STEP export guidance. This checks dispatch and consistency,
not independent geometric accuracy, on-screen rendering or interaction.

**NX seam contacts after #197 (offline).** Reopened NIST NX 1980
CTC-01, -02, -03 and -05 with the pinned reader. Compared 37,776
triangles before and after packing. Tested 345,156 and 350,089
bounding-box candidate pairs respectively, excluding ordinary contact
at shared vertices and edges. Found 2,556 and 2,114 additional contacts,
including 473 and 188 transverse crossings. Packing removed 939 contact
pairs and introduced 497 others. No duplicate triangles or contacts
beyond shared geometry within a single display group.

Clipped the intersecting pairs with rational plane and edge tests,
cross-checked against separating axes and 936 synthetic orderings.
Every contact lay within 0.000032 mm of a matched comparison vertex
or one incident seam segment between its two groups. Distance to a
shared vertex alone would misclassify CTC-02 triangles 22,321 and
11,447 (zero-based): the contact extends 0.0000544 mm from the junction
but stays within 0.000010 mm of the seam between groups 414 and 33.
The reader checks edge pairing, not this offline contact bound. No
welding, triangle changes, new admissions or solid accuracy claim.

For exact-size binary STL, #143 reads up to 1,024 triangles at once.
Median reader time including bounds over nine paired warm runs fell
from 18.5 to 9.2 ms for 680,000 triangles and 121 to 77 ms for three
million. This excludes upload and rendering. Five public inputs and
2,724 alterations and truncations matched the prior reader's decisions
and accepted vertex bits. With the front triangle in the final partial
batch, a separate measurement test returned edge 3, distance 5, angle
90° and bounds 6 × 8 × 3 in source units.

A trial skipping identity transforms during picking did not resolve
the interleaved case. On a globally shuffled 2,880,000-triangle grid,
three paired runs gave median scans of 139–140 ms before and 141 ms
after. The ordered grid only improved from 69 to 67 µs. No change shipped.

**CAD-11 — scattered vertex reads (#150):** gather positions in
64-triangle batches within each surviving 256-triangle block. On the
2.88M-triangle grid with oblique rays, median warm CPU scans went
from 155 to 108 ms globally shuffled and 1.39 to 1.28 ms shuffled
within rows. Ordered scans went from 111 to 119 µs. Small meshes
and cold picks showed mixed results. Compared 18,000 rays with the
prior picker across two IAM displays and nested STEP, including
visibility, clipping and displaced instances. Forty bursts of 101
requests each ended on the latest hit or miss. No GUI timing claim.

**CAD-11 — exploded pick bounds (#201).** Retain exact indexed
minima and maxima from the existing explosion scan. Test each placed
leaf before building shared pick blocks. Reconstructing limits from
center and half-size lost a grazing hit. A missed part still checks
for cancellation. Compared exact triangle offsets for 132,000 mixed
and 17,600 targeted requests on 20 IAM and two STEP packets; 642,941
draw ranges and transform bits also matched. Three faulty variants
failed on real packets; the rounded-limit variant needed the grazing
control. On 4,500 alternating cylinders, 610 control hits became
305 visible hits and 305 expected hidden misses. All clipped rays missed.

Across three paired CPU runs under build load on 5,119 cylinders,
mean targeted pick times for radial and X/Y/Z layouts fell from
86–143 to 49–58 µs warm and 8.66–9.62 ms to 74–131 µs with fresh
pick caches. Both start with explosion prepared. Smaller IAM results
varied, including regressions on a 5,184-triangle assembly. Shuffling
triangles across leaves defeated the speedup but preserved the prior
answers on 160 requests. Median four-layout batch times divided by
four for arranging the cylinders rose from 95–96 to 99–100 µs.
Extra storage on x86-64: 24 bytes per leaf plus 32 per placement.
All 526 package tests passed and 125 loader outcomes held.
No file-load, redraw or GUI claim.

**CAD-11 — interleaved picks (#197).** After 64 blocks' worth of
candidate indices, group full blocks by the first vertex's octant.
Bound all three vertices, combine the matching groups' masks, then
test triangles in original order. Partial blocks retain the old scan.
The cache is per mesh, not per clipping plane or placement.

In three paired trials during a package build, median warm CPU time
over 21 oblique rays on the 2.88M-triangle grid fell from 171–174 to
44–46 ms globally shuffled and 1.55–1.58 to 0.98–1.08 ms shuffled
within rows. Ordered scans rose from 164–172 to 175–185 µs. Repeating
a single spanning triangle defeated culling: first scan 92 → 121 ms,
warm median 76 → 77 ms. On x86-64 the extra cache payload is 20 bytes
per block plus 448 per refined block (under 5.5 MB at three million
triangles, excluding allocator overhead).

Matched the prior occurrence on 484,000 requests across 20 IAM and
two STEP packets. Compared exact triangle offsets on 20,000 within-leaf
shuffled IAM requests and 3,600 synthetic requests including cancellation,
clipping and explosion. Four broken variants failed. All 520 package
tests passed and 125 loader outcomes held. No desktop timing or GPU test.

**CAD-13 — small-leaf edge preparation (#214).** Sort 32–8,191
corners using one exact endpoint key per corner and less than 64 KiB
of scratch. The previous sort is retained outside that range or if
the scratch allocation fails; the large bucket path is unchanged.
The focused regression went from 14,808 key reads to 744.

Paired builds produced identical 2,123,159 line segments across
16,432 scopes in 80 models, and retained all 125 loader outcomes.
Compared 2,000 sorts and 2,384 cancellation stops with two compiler
builds. An independent comparison matched 150 models and 60 stops.
All 264 Rust and 289 Python package tests passed. In three quieter
paired runs on 5,119 generated cylinders, headless edge preparation
took 328–335 ms before and 201–208 ms after (median per variant).
No cold import, rendering or interaction timing claim.

## Next and blocked

**Next: CAD-12, major native CAD formats.** Prioritize SOLIDWORKS parts
and assemblies, Inventor and CATIA. CAD-01–08 evaluated readers; that
did not finish CAD support.
Keep measurement pins temporary and tab-local by default.

- **CAD-12 — [Inventor rear coupling](inventor.md#two-state-rounded-couplings)
  (#135):** opens as geometry only. Verified two-state body ownership,
  opposite outer rounds and the exact missing edge-inventory warning.
  The first feature's slot 12 points to a Boolean, not a selected edge.
  Independent axial integration matched all six face areas and volume
  (2,346.311742 mm³). Checked all 6,860 triangles and 3,868 vertex
  slots against six trims. Rejected 192 record changes and 42 altered
  face checks. All six face areas passed at ±8 ppm and failed at
  ±12 ppm with the original 10 ppm limit. Only this part changed
  among 68 public IPTs (17 open); 11 NIST outcomes and the supplied
  part were unchanged. All 359 package tests passed. Non-GUI only.

- **CAD annotations (#118):** In 3D and DXF, open **Pinned** to add
  an editable note of up to 80 characters below a measured value. The
  note shares its pin’s position and visibility, not its measurement
  data. It is not saved or printed. Duplicate readings retain independent
  notes. Checked removal, text styles and 600 in-memory layout cases.
  Popup editing and dragging still need isolated display verification
  after desktop recovery.

- **CAD-12 — SOLIDWORKS assembly solids and nested graphics:** the saved
  mesh below does not reconstruct solids. For the NIST MTC Rev-D assembly,
  cadmpeg 0.7.11 did not transfer assembly geometry. All eight companion
  parts (version 9000) produced STEP files but failed the solid policy.
  One qualifies for a separate saved mesh preview below.
  Two reported unpaired shell edges. The nested sample below has only
  identity placements. Verify nontrivial parent and world placements,
  suppression, flexible and virtual components separately. Never follow
  stored paths automatically.
- **CAD-12 — older SOLIDWORKS assemblies:** 19 previously unreadable
  compound files (4100, 5000 and 6000) now open in Structure. Verified
  266 occurrences and 15 static PNGs against an independent reader.
  The MecanumBot assembly expands to 159 rows including 149 placed
  part references. Repeated subassemblies stay distinct. Version 5000
  can include trailing color properties; those aren't extra components.
  Rejected 475 damaged containers or inventory frames. This does not
  establish 3D placement or effective visibility for the older caches.
- **CAD-12 — compact version-9000 SOLIDWORKS pair:** the
  [robot arm](https://github.com/Jesse-Redford/SolidWorks_Pybullet_Integration/tree/68adebb31dc0695fc324409955812eaae3ca0821)
  opens in 3D. Its root sphere encloses both placed part spheres and
  is not centered on the assembly box. The two prototypes have 10 and
  8 faces. All 18 strip tables match the separate parts byte for byte.
  Independently checked both placements, all 1,800 indices and 800
  vertex slots, with maximum packed position error below 0.000012 mm.
  Rejected 526 altered cases. This is a saved display, not a solid.
- **CAD-12 — version-10000 flat SOLIDWORKS assemblies:** the
  [servo motor](https://github.com/GD55/servo/tree/fec010071e4e1c3964dd2fd0ceb71ed03af5116e)
  opens with ten distinct selectable parts. All 1,570 strip tables,
  including the three faces with additional paired attribute arrays,
  match the standalone displays. Checked 24,188 triangles, 36,278
  vertex slots and all placements independently. The stored sphere
  matches processing the parts in order, expanding only for geometry
  outside the running sphere. Placed face boxes and sampled vertices
  give the same expansion decisions. The final sphere encloses every
  part sphere. Merging all spheres unconditionally gives the wrong center.
  On one gear, four unmatched edges traced to a single native corner
  shared by three faces. Two copies differ by 8.88e-16 m, and the same
  corner lies 6.99e-10 m outside one rounded face box. Both copies pack
  identically. Larger gaps remain unsupported. No linked files at runtime.
- **CAD-12 — version-10000 SOLIDWORKS inventory:** the
  [BALL-E assembly](https://github.com/raphaelchang/ball-e-hardware/tree/cedf47a6719a6922c10beec57a240e8f39b65dcf)
  opens in Structure. Its 52 occurrences reference ten parts. The
  trailing color property targets Cover-1, not a 53rd occurrence.
  Verified all 52 rows and the 35,241-byte PNG independently and
  rejected 116 altered inventories. No appearance or mesh inference.
- **CAD-12 — saved CSV lookup (#177):** Structure → Tree accepts a
  saved occurrence row such as `#12`, and Parts accepts a saved group
  such as `#3`. Numbers refer to the unfiltered saved exports, not
  loaded 3D components. Verified 375 rows under All, Hidden and
  Suppressed plus 122 complete groups against XML and saved tree CSV
  across 24 assemblies. A 4,096-row tree with identical names matched
  another 12,289 lookups, including 2,050 copies in one group. Live
  typing, labels and scrolling still await isolated desktop tests.
- **CAD-12 — Find all copies (#189):** Structure → Parts now links a
  repeated part to its saved group across branches in Tree. The selected
  copy stays selected; the initial search includes hidden and suppressed
  references. Tree also accepts `part#3` directly. Compared 732 direct
  and contextual result lists against independent XML expansion for
  122 groups in 24 assemblies. Two 4,096-row tests covered 2,050
  same-name copies together and split across configurations (1,026
  and 1,024). Saved CSV unchanged. All 125 background loader results
  held. Button layout and live scrolling still await desktop recovery.
- **CAD-12 — BALL-E saved graphics remain blocked.** All 52 binary
  placements agree with the XML within 8e-17. The display has 1,168
  face tables, including all 11 from the separate servo arm in order.
  The base and board have different revisions (512 vs 690 and 171
  vs 215), with 566 vs 583 and 40 vs 44 face tables. Never substitute
  those standalone parts.
  - **Strip edges (offline, after #176):** the fourth array in each
    assembly face table has a leading 1 per strip, then the edge from
    vertex 0 to 1, then two words per new vertex k (to k−2 and k−1).
    Zero pairs uses within a face, nonzero joins two different faces.
    All 260,058 directed triangle segments across the ten prototypes
    have a unique reverse with the same word. Across 1,168 tables,
    19,565 interface segments form 2,680 connected paths when grouped
    by word and face pair. Key by body, not by prototype alone.
  - **Servo contacts resolved for comparison:** the assembly's first
    five arrays and 35 native face keys match the standalone part;
    its sixth array is zero throughout, unlike the part. All 78
    nonzero edge groups match distinct original inter-face trims.
    Words 532 and 529 pair faces 2 and 3 along native edges 72 and
    77. The coincident reverse pairs on faces 4 and 34 each carry
    zero. This pairing gives 407 vertex fans, two doubled stations,
    Euler −2, matching #176 without welding. Ten changed contact
    labels failed. No external geometry is needed to read the words.
  - **Multiple bodies:** the lens has four connected face sets
    (2, 7, 2, 2 faces); the bearing has three (8, 11, 4). All 36
    face tables and native keys match standalone controls, and the
    keyed B-rep body memberships match those seven sets exactly.
    Lens word 44 labels two different closed rings in separate bodies.
    Three lens positions each belong to multiple bodies; none has
    multiple fans within one body. Keep each occurrence selectable as
    a whole. Production assembly state, reuse and placement checks
    are still needed; this is not 3D admission or revision substitution.
  - **Crossings by body (offline, after #192):** counted body spans
    agree with the standalone face-key partitions. An exact sweep
    of the ten source prototypes found 14 transverse triangle pairs
    within individual bodies. All disappear with the existing
    near-zero comparison key (not a geometry edit). Separately,
    checked the copied Rust reader's placed binary32 output without
    that key: 296,938 triangles across 52 occurrences, 2,003,377
    candidate pairs, no transverse crossings within a body. The
    26,039 crossings between bodies of the same occurrence were
    confined to the lens and twelve bearings. This excludes neither
    coplanar overlap nor contact between occurrences.
  - Counting each prototype once before placement, 7,546 of 10,184
    cross-body pairs join faces with identical supporting spheres
    or cylinders in the standalone records. In the other 2,638
    pairs one triangle has a vertex on its own body's boundary
    with a face supported by the other triangle's sphere or cylinder.
    This does not prove exact trimmed contact: saved vertices deviate
    by up to 0.00393 mm on the shared supports, and some lens normals
    point the same way. Do not weld bodies or infer interference,
    visibility or a solid from these crossings.
  - **Reuse references (assembly-only diagnostic):** counting serialized
    objects from the root part class (55), empty part (56) and first
    occurrence (57) gives first prototype 58. Count each occurrence,
    new class, part, body, face, property and inline appearance once;
    a reference does not allocate another object. All 42 repeated
    placements reference the expected earlier prototype by XML model,
    including four servo copies after another model intervenes. The
    ten part footers list the same 15 body keys as their body records,
    scoped to each part, not necessarily in draw order. Seven body
    properties reuse the appearance defined on their first face.
    Expanding the checked references would give 296,938 triangles.
    The offline join rejected 378 other-prototype substitutions, 672
    alias bit flips, 42 other appearance references and 480 body-list
    bit flips. These are field checks, not whole-file loader tests.
  - The servo copies carry identity word 33 where the other 40 rows
    carry 1. The 3,396 bytes after the last occurrence include a named
    scene and a `pwSceneData_c` record. Its first 1,152 payload bytes
    match a configuration-manager copy, but later values differ. Neither
    the shared prefix nor reference agreement establishes active display
    state. No external scene paths were opened.
  - **Contrasting display flags (offline, after #192):** matched the
    identity records to 52 BALL-E and eight KUKA occurrences by name,
    file, configuration, creation and modification stamps and ID. None
    of 120 stamp bit edits or 524 alternative creation stamps matched.
    All twelve BALL-E word-33 copies reference the imported servo.
    However KUKA has word 33 only on ID 33. Its eight standalone peers
    all have LocalBodies, including ID 24 with word 1 and matching
    modification stamp. The other seven revisions differ. Neither
    LocalBodies nor the XML configuration flags reliably predict 33.
    In BALL-E no individual bit of the 140-byte Config-0 reference
    prefix or 96-byte post-box block separates those twelve copies.
  - KUKA's analogous eleven-word CMgr records have second word 2
    only for IDs 24 and 25, both with display identity word 1.
    BALL-E ID 100 instead has 2 and 33 while eleven copies of the
    same model have 1 and 33. The other second-word exception, 443,
    has a different Config-0 reference kind from 100. No paired save
    establishes a fixed, floating or visibility meaning. Keep both
    assemblies Structure-only.
  - **Saved visibility cross-check (offline):** the single XML display
    state has 52 distinct occurrence IDs, all shown. Walking all 10,821
    VisualStates bytes found 52 unique context chains matching the XML
    names, IDs and assembly creation stamp. All reuse the same
    `(1,1,6,0,1)` visual attribute and child display label. Occurrence
    125 has a separate appearance, not a separate visibility attribute;
    its 513-byte appearance payload matches DisplayLists. Four trailing
    feature records (IDs 6 through 3) are not additional occurrences.
  - The 52 CMgr child-state labels independently lead to the same IDs,
    names, opaque ID-adjacent bytes and extension values. Every status
    tuple has zero in slot 5 (zero-based), including the two with second
    word 2 rather than 1 (100 and 443). Occurrence 35 has extension
    type 503 and an empty first configuration string but the second
    names Default. Do not equate these differences with suppression.
    In-memory checks rejected a low-bit change in each of 2,080 status
    bytes, 260 ID/adjacent bytes, 304 attribute-reference bytes and
    20 shared visual-attribute bytes. CMgr here was located by label,
    not parsed end to end. A bounded configuration walk and reconciliation
    of these exceptions with the active configuration are still needed.
  - **Configuration follow-up:** a sequential diagnostic now walks from
    the CMgr count of 53 (head plus 52 occurrences) to the file-roster
    boundary without searching for labels. It joins IDs and names to
    VisualStates, including 36 before 35 rather than XML order. The
    513-byte appearance also matches CMgr. Low-bit changes at 8,424
    positions across the occurrence prefixes, status tuples, labels
    and following fields, and at all 513 appearance bytes, failed.
  - **Eleven file records, ten placed models:** CMgr and Config-0
    contain the same eleven basename, label and creation-time triples.
    A separate walk of all 52 counted Config-0 references verified
    both occurrence names and IDs, root creation stamp, child model
    stamp, configuration, file-object reference and rigid placement
    against XML. Maximum Euclidean difference over the twelve stored
    transform coefficients was below 8e−17. The seventh file object
    (581) is never selected by these records. Redirecting any reference
    to it failed, as did 468 other file substitutions, 1,664 stamp
    bit changes and 156 single-axis translation changes.
    This distinguishes the reference table from the occurrence list;
    it does not prove that the extra file is obsolete or absent from
    other contexts. Both walks start at known section offsets. Manager
    header and view selection, the extra record's role and the differing
    state fields remain open. No production reader change.
  - **Manager and views follow-up:** the offline walk now consumes
    CMgr from its configuration-manager declaration through byte 30,109
    (EOF), including repeated Default properties, 52 occurrences, eleven
    file records, two named 3D views and two scenes. Both view frames
    have right-handed orthonormal axes, unit scale and the same explicit
    Display State-1 label as the sole XML state. Choosing between these
    cameras is unnecessary for that label. This does not establish a
    general active-camera rule or resolve the differing occurrence fields.
  - Both scenes have the **same name**. The final reference pairs
    1→491 and 2→486 resolve to the second and first scene objects,
    respectively. Comparing the second scene's 3,253-byte payload with
    the DisplayLists tail gives exactly one byte difference: the
    `moVisualProperties_c` class token is 0x80e9 in CMgr and 0x8033 in
    DisplayLists. After accounting for the token the first scene still
    differs at 149 bytes. No external paths opened or appearance applied.
    Low-bit edits to all 3,253 second-payload bytes, 124 view label
    and trailer bytes, 26 final reference bytes and 36 header/count
    bytes failed, as did truncation, appended data, substituting the
    first payload and swapping the scene references.
  - Config-0 repeats all 20,401 Header2 bytes after its 22-byte prefix
    except 581 two-slot shifts across six reference values. Reverting
    any one shift failed comparison. ModelStamps, Header2 and CMgr agree
    on root stamp 101; the display update and model modification stamps
    are both 675. These are sample diagnostics, not loader acceptance.
    The DisplayLists tail was addressed by known length, several scene
    fields remain opaque and the extra file's role still needs checking.
  - **Placement and packing follow-up:** all 52 Config-0 transform stamps
    agree with XML, including the two occurrences sharing one stamp.
    All local box centers, limits and half-diagonals agree within
    1.2e−17 m in the ten-value comparison. Rejected 1,664 stamp bit
    changes and 520 one-micrometre changes. The transformed box union
    agrees with XML within 7e−18 m. A Python simulation of the viewer's
    placement and binary32 packing preserved all 148,387 occurrence-local
    position classes across 372,904 vertex slots without splits or
    merges. All 296,938 triangles still face their three stored normals.
    This was not a Rust loader or rendering test.
  - **Enclosure in display order:** the root center, limits and
    radius match byte for byte in Header2, Config-0, LWData and both
    DisplayLists records (400 single-byte changes detected). The
    93.753183 mm sphere contains every placed child sphere to rounding.
    But the existing version-10000 display-driven expansion predicts
    89.320670 mm, and including every child sphere in order misses
    the center by 7.824 mm. The version-14000 farthest-center seed
    does not reproduce it either. Header creation times agree with
    display order; log order matches the already checked manager
    order. Testing placed local or world box corners as expansion
    triggers still misses the center by more than 7 mm. A second
    child-sphere pass after mesh-based expansion misses by 5.66 mm.
    Do not waive the enclosure check.
  - **A geometric enclosure witness (offline):** the saved sphere has
    exactly one tangent child. Remove that child and shrink the radius
    while moving the center equally far directly away from it. Stop at
    first contact with any remaining child sphere. Repeating this gives
    two simultaneous contacts; the enclosing sphere of that pair also
    contains all 44 non-growing children. Replaying from IDs 77 and 78,
    then including 79, 115, 125, 116, 114 and 113 reproduces both saved
    center and radius within 1e−14 m. No permutation search. This
    demonstrates a possible construction, **not** an independently
    stored traversal or a general SOLIDWORKS ordering rule.
  - Closed-form first contact and a separate Rust bisection with
    forward replay using `Sphere::include` agree. The latter preserved
    the witness under 104 cyclic and reversed child orders and rejected
    56 center/radius shifts. Omitting any of the eight contributing
    children broke the closed-form check; omitting any of the remaining
    44 did not. The sphere cannot certify a complete occurrence list.
  - **Rust placement diagnostic:** in a test copy only, exposed the
    version-10000 XML to the flat layout check and supplied independently
    located face offsets. The existing `face` reader consumed all 1,168
    tables exactly. `place` returned a root and 52 distinct leaf ranges
    with 372,904 vertices and 296,938 triangles. All index ranges matched
    the corresponding prototype with its placement offset. Minimum
    packed facet/vertex normal cosine 0.11737; no measurement source.
    This does not validate archive traversal, state precedence or
    rendering. The actual loader still offers Structure only.
  - **Sequential DisplayLists diagnostic:** a second offline Rust test
    no longer needs the face offsets as input. It walks the 45,575-byte
    environment, assembly, 52 placements, repeated model references,
    ten prototypes, 15 bodies and final scene to EOF at byte 4,623,760.
    All 1,168 model/start/end triples match the earlier independent
    table list. Both named camera records (162 bytes each) match CMgr
    exactly, including their transforms. Each precedes an 80×60 raster
    with a 320-byte stride. Neither raster supplies model geometry.
  - All 111,486 prototype vertex slots fit their own binary32 face boxes
    with 1e−12 m allowance. Unions of double-precision face boxes match
    part limits within 7.2e−18 m. The existing face-box reader failed
    exact consumption or rejected 15,184 individual count, descriptor,
    framing and nonfinite enclosure edits. Placement again produced
    296,938 triangles. This test still uses sample-specific fields,
    skips opaque property bytes and separates the appearance token from
    the placement check. Full byte consumption does not settle visibility,
    the extra file, or the independent sphere construction order. No
    production reader change.
  - The 240 Header2 log records contain all 52 occurrence IDs with
    matching names and only a Created entry each. None of the 33 Deleted
    entries identifies the surplus file. Its respective 16-bit object
    tokens 579 and 581 do not occur anywhere in Header2 and Config-0,
    respectively. That excludes a direct token reference in those
    streams, not other forms of ownership or selection.
  - **Independent active configuration map (offline):** walked all
    42,780 bytes of `swdoccontentmgr/swdoccontentmgrinfo`. The one
    Default configuration marked ACTIVE has a counted map of 53 nodes:
    the assembly and 52 `moBCPartNode_c` records. The part order agrees
    with Header2 and CMgr (36 before 35). IDs, names, configurations,
    basenames and all rigid placements agree with the XML by ID, with
    maximum coefficient-vector error below 8e−17. All ten placed models
    occur; the seventh file-roster entry does not. Even 35, 100 and 443
    share the other nodes' three post-ID words and final configuration
    word. These are not established visibility flags. Rejected 2,652 ID
    substitutions, 832 field edits, 606 transform changes, 52 truncations,
    six ACTIVE changes and one appended byte.
  - The map's 132 mate names and IDs match Header2 entries without a
    deletion. Their labels reference all 52 occurrences (261 mentions),
    plus Origin twice and Front Plane once. The counted Config-0 mates
    stream independently has 132 matching name/ID pairs in that order;
    264 individual name or ID changes failed comparison. This second
    check searched framed labels, not a full constraint decode. Two
    additional Concentric log entries (45 and 355) have no deletion yet
    appear in neither mate list. History alone is not the active roster.
    No mates solved, external files opened or display policy changed.
- **CAD-12 — nested SOLIDWORKS saved meshes:** the version-14000
  [toy car](https://github.com/bharadwaj-chukkala/Toy-car-using-ros/tree/89fc13a4961abb47dab1b7f801dd900cd836c1e6)
  has 13 saved occurrence paths, including two copies of the front
  axle assembly. All 13 visual keys match full reference chains by
  ID, occurrence name and owning file creation time. The three
  assembly files each have one all-Yes display state. All eight
  creation/modification pairs and 67 prototype face tables match
  the independently opened samples. The 13 binary transforms match
  composed XML placements within 6e-16. The reader checks the box
  union and the tighter of two enclosures: the box half-diagonal or
  the sphere seeded by the farthest centers and expanded over every
  child. This reproduces the root and both axle layouts without
  searching permutations. It isn't a general SOLIDWORKS sphere rule.
  Verified all 145 adjacent face pairs, 117 shared endpoint witnesses,
  14,390 placed vertices, 11,860 triangles and all 14 component ranges.
  Rejected 2,167 alterations. Repeated groups and their parts can be
  isolated independently. No linked reads or dimensions. Other nested
  display-state combinations still need separate visibility evidence.
- **CAD-12 — standalone SOLIDWORKS axle assemblies:** both version-14000
  axle files from the same toy car open independently. The front has
  two parts (910 vertices, 698 triangles); the rear has three placements
  of two parts (5,730 vertices, 4,832 triangles). All 27 prototype face
  tables match the separate parts and all five local placements agree
  with the parent assembly. The rear header tag is 4, not the occurrence
  count of 3. Check each layout's own header, feature bindings, saved
  state and repeated prototype references. Verified every packed vertex,
  normal, index and component range. Rejected 1,961 altered inputs.
  The two rear wheels can be isolated independently. No parent assembly,
  linked parts or native dimensions are used.
- **CAD-12 — SOLIDWORKS robot assemblies:**
  [ArmRobot3DOF](https://github.com/trandangtrungduc/ArmRobot3DOF/tree/575042404e7b44d76e9f8a0a4c77eb8d68807ac4)
  now opens in 3D from its own saved mesh. It has five distinct
  version-11000 parts and no linked display state.
  All 127 face tables, support records and 284 face adjacencies agree
  with the separate parts. An independent reconstruction retained
  4,526 vertices and 3,400 triangles with positive winding after packing.
  The root sphere contains every placed part sphere and attains the
  two-sphere lower bound (0.727638794 m). The farthest centers alone
  give the wrong pair. Don't change the version-14000 rule.
  Across this robot, the two linked ROS examples and the wood lathe,
  41 occurrence IDs, names, owning stamps and two opaque fields match
  between `CMgr` and `VisualStates`. A separate configuration flag
  distinguishes the six hidden **and** suppressed lathe rows. These
  examples cannot distinguish hiding alone from suppression alone.
  The unlinked reader requires agreement across the complete configuration
  and visual archives, the XML state and all five placement records.
  It checks the nine paired face arrays and preserves the original
  triangles, including a narrow facet with positive winding. No hidden,
  suppressed or mixed-state layouts are admitted on this path.
  The standalone base display misses its measured bounds by 0.216 mm;
  its conversion passes the face checks but reports an unchecked
  extrusion profile and unresolved sketch handles. Keep it refused.
  The version-14000 [KUKA assembly](https://github.com/bharadwaj-chukkala/ROS-Simulation-of-KUKA-LBR-iiwa-manipulator-/tree/62984469290956b7da36a2240e22f8f428c1499f)
  remains Structure-only. All eight placements match, but seven parts
  have unmatched triangle edges. Of 98,477 triangles, 13 oppose all
  three stored normals.
  Do not repair them or omit the affected parts.
- **CAD-12 — version-10000 standalone SOLIDWORKS solids:** initially two
  of the ten referenced servo parts opened independently. The nine-tooth
  gear has 56 faces and 162 edges; the shaft has three faces and three
  edges. Reconstructing the end profiles from the original lines and
  arcs gave volumes of 12.059405 and 11.388273 mm³ respectively. Both
  areas and volumes agreed with the original measurements to within
  1e-9 in mm² and mm³. Checked the two undefined axes against equal
  moments and verified every converted face. Later checks added the
  three-sketch arm (#212), compound gear (#213) and four-post block
  (#231). Assembly graphics do not establish
  standalone eligibility. These previews have no CAD dimensions.
  The repository's separate, unreferenced gear shares a creation time
  with one referenced gear but has 483 rather than 544 faces and a
  different volume. It reports an unread operand despite successful
  conversion. Do not substitute it or waive that diagnostic.
- **CAD-12 — version-10000 virtual parts remain Structure-only:** in
  [CodeStack](https://github.com/xarial/codestack/tree/0cde3849a184cdbbface61238ef431a6ebb9d530)
  the rotated and translated assemblies each embed one visible six-face
  solid (45,012.178 mm³). Both outer displays have six face tables,
  but neither embedded part has its own display list. Their update stamp
  is 102 versus model stamp 110. The rotated part still names the other
  assembly in its embedded configuration and filename. The sketch example
  has neither a measured solid nor any face tables. Do not equate matching
  box dimensions with verified virtual-part identity or cache selection.
- **CAD-12 — nested version-12000 ROS arm remains Structure-only:**
  all 22 occurrence paths have display records. Twenty placements agree
  with composed XML transforms; the other two are suppressed braces with
  placeholder records. All four saved prototypes are closed, but their
  31 face tables differ from the standalone parts in 23 cases. The root
  XML hides all three links in one state and shows them in the other.
  The separate VisualStates records keep the same flag for those links
  while switching flags on their tubes, braces and skins. The precedence
  of these settings isn't verified. Don't infer leaf visibility from the
  parent columns or the presence of a display record.
  The four [exported STLs](https://github.com/ros/solidworks_urdf_exporter/tree/882169e28952f0d17c87d7eab98826454421aabf/examples/ORIGINAL_3_DOF_ARM/ORIGINAL_3_DOF_ARM_description/meshes)
  independently match one base, three tubes and ten braces. All three
  skins extend 10.549 mm beyond the corresponding exports along local Y.
  That verifies the export, not the saved display. The URDF identifies
  a modified build of [2742936](https://github.com/ros/solidworks_urdf_exporter/blob/274293663f4d36697d92c8d1ca7419370c47807d/SW2URDF/URDFExport/ExportHelper.cs#L194-L214);
  that revision hides the assembly and shows selected components per
  link before saving each STL. Do not treat the export as a snapshot
  of either named display state.
- **CAD-12 — [nested SOLIDWORKS Structure](solidworks.md#saved-assembly-structure):**
  individual branches fold independently. Search and saved reference
  filters reveal matching paths without changing the folds or mesh.
  The ROS arm has 22 occurrences, five flagged hidden including the
  two suppressed braces. The lathe below has six of each. The selected
  occurrence distinguishes inherited flags from its own. This is not
  a resolution of display-state precedence or new 3D coverage.
- **CAD-12 — suppression cross-check:** in the version-11000
  [wood lathe](https://github.com/BootSkiing/Wood-Lathe/tree/a067024748715e590817a7c4bda281398c5dff99)
  all 27 display columns say Yes and all 27 visual keys have the same
  state flags. Six references are nevertheless hidden and suppressed.
  Their empty records have identity placement, inverted bounds (+1 to
  −1) and radius −2, exactly like the two suppressed ROS braces. The
  other 21 placements agree with XML. Keep the lathe Structure-only:
  among 242,498 prototype triangles one opposes all three saved normals,
  and four other prototypes fail edge pairing.

- **CAD-12 — Inventor derived parts with Tagging (offline only):**
  two version-22 HaptHexa parts have only analytic faces and curves.
  OCCT solid, count and volume checks produced 5,552 and 1,690
  triangles (62 and 27 faces). Following cadmpeg 0.7.11's Inventor
  notes §13.8, Tagging 30 selects collection 31, whose single member
  is wrapper 7, also the result of derived feature 26. The external
  reference joins kernel link 2, the selected carrier and native body
  key zero. Detected 832 individual bit changes in decoded references,
  keys and states. Both features bind to states 1/3 and 2/4, but
  current states are 3/5 and 2/4 respectively. Neither decode supplies
  design evaluation rows. Raw ASM history walks from the saved heads
  back to the header showed Tagging prepended (24, −1) to 92 and 30
  naming records without changing geometry. The first part's later
  step changed all 62 face attribute links, adding color attributes.
  Both UFRx revisions match all eight registry entries in their own
  document and a single revision-table row; swapped revisions failed.
  This does not establish how a changed external source would resolve.
- **Derived-part geometry cross-check (offline only):** all 89 faces
  passed original area and tight bounds checks against transfer. The
  second graphics parent holds 196 edge boxes, not extra faces. Matched
  all 285 face and edge boxes to better than 1e−12 mm and detected
  1,710 individual 0.001 mm coordinate edits. Two short circular trims
  in the smaller part are not exact plane/cylinder intersections.
  Over each stored interval, 256 subdivisions with a second derivative
  bound on radial and plane distance put the residuals below 0.0000008
  mm; this is not a general tolerance change. The packed previews
  had 89 connected face patches, 21,726 reverse-paired directed sides
  and all 7,114 slots within 0.000001 mm of their carriers. Matched
  each of 3,404 inter-face segments by incident faces, direction and
  native trim interval. All 196 chains spanned the original limits;
  dropping any one segment failed. The saved Master view and absence
  of typed visibility-off rows do not establish effective visibility.
  Both parts remain refused. No external files were followed.
- **Derived parts versus saved assembly views (offline only):**
  three HaptHexa IPTs match both identity fields and five cache stamps
  for version-1 references in the mirrored assembly. The assembly's
  AmRx and scene records agree on body 2 in slots 3–10, 11 and 12.
  Version-2 references retain the same bounds and draw slots but fail
  the identity comparison. The part's Master label names the design
  view root, not one of its four camera/settings records.

  Four source stamps match both the original assembly's direct entries
  and the mirrored assembly's nested ones. The original assembly has
  the right document IDs but different database IDs and versions
  5/6/5 rather than 4/5/4. Across 68 public IPTs and 90 staged files
  (including repeats), no independent UFRx stream matched the exact
  source database IDs. Slot 12's source and mirrored Z limits reflect
  across zero. Rejected 9,321 in-memory changes. Neither the saved
  assembly draws nor the local Tagging links establish standalone
  visibility or current external resolution. No change to admission.
- **Derived yaw parts with fitted edges (offline, IPT 14/15):** each
  has 116 faces and passes OCCT's solid and volume checks. Total area
  differs by only 0.0094 ppm or less, but **12 cylindrical faces per
  part fail** the 10 ppm check at all four integration precisions.
  Reversing cylinder axes in diagnostic CADIR copies exchanges the
  readings on eight faces (1.01452709 versus 1.01464933 mm²) but
  leaves four unchanged to within 3e−15 mm². Those four still differ
  from transfer by 13.22 ppm (3.80308759 versus 3.80303732 mm²).
  Axis stability therefore does not rule out a trim discrepancy.

  On these radius-1 cylinders the signed loop integral of ρ(x−b) dθ
  reproduces both sets of cadmpeg 0.7.11 areas in magnitude within
  4.3e−13 mm². Here ρ is distance to the X-parallel axis and b is the
  first axial vertex limit in the chosen direction. On the four stable
  faces the contributions of (ρ−1) dθ cancel, but those of x(ρ−1) dθ
  do not. Checked 16- and 32-point quadrature per span and 48 signed
  control-point changes. The fitted 3D curves agree with OCCT within
  1.2e−14 mm at 14,364 samples, including split edges. Using radius 1
  throughout instead gives projected areas within 0.082 ppm of OCCT.
  That is a diagnostic comparison, not a replacement measurement.
  Both parts also have an external reference. Neither is admitted.
- **Saved part boundary ownership (offline only):** across ten
  HaptHexa IPTs, the `506a679a` graphics records join 13 body nodes
  to PmDc source indices and list 3,582 face/edge key pairs. For all
  727 faces the multiset of triangle boundary segments equals the
  combined saved edge polylines (14,939 segment uses). Each of the
  842,704 possible single-edge substitutions within its body would
  change that multiset. For the two derived parts above, all 392 pairs
  follow face-key order and reverse the flattened native loop and
  coedge order. That independent check caught 1,547 within-face swaps
  that leave the boundary multiset unchanged.
  Eleven solid wrappers, including the second solid at node 26, have
  two uses per edge. The two surface sets at node 19 have 90 and two
  single-use edges respectively. Both have the same graphics bytes
  19/10 at offsets 23/24 and complete boundaries, even though only
  the latter appears in the nested assembly scene. Neither graphics
  completeness nor those bytes resolve the visibility difference.
  - **Graphics body ownership (offline, after #197):** 64 of 68 public
    IPTs supplied a CADIR within the diagnostic's 64 MiB limit. In
    all 66 graphics body records the word at byte 19 matched the
    wrapper's source index and the word 12 bytes before the end matched
    its linked kernel entity ID and ASM body key. These pairs are local:
    eight parts share (2, 0). Do **not** generalize the tail to body
    sets. On the X430 cover and screw, the pair (19, 18) selects the
    result set and the source/result links' shared `selection_source`
    (cadmpeg Inventor notes §13.9). The actual sheet key is 1, not 18.
    Matched all 727 native face keys to their graphics parents across
    the ten HaptHexa parts, including both sheets. Rejected 1,248
    individual bit changes to the node, parent and tail fields.
  - **Rear exhaust manifold:** compared separately supplied IPTs with
    the saved IAM, checking both database and document IDs without
    following references. The assembly's local triangle multisets
    matched the manifold solid (key 1507, 29 faces, 12,138 triangles)
    and seal (key 32, one face, 2,134 triangles) at exact positions
    with winding preserved. None of the 66 triangles from the three
    sheet faces (key 1506, node 144) appeared. The sheet wrapper lacks
    flag 0x4000 while the two solid wrappers have it. All three report
    face visibility state zero. This corroborates what the assembly
    saved, not the standalone part's effective visibility, latest
    revision or a universal flag rule. No reader change.

- **CAD-11 — Exit isolation (#144):** keep one tab-local return point
  across successive Isolate actions. Restore the earlier visible ranges
  and measurement mask, not necessarily every part. A visibility edit or
  saved display-state choice discards the return point. Checked 20,724
  restores on STEP, FreeCAD, IAM, SOLIDWORKS and a 4,096-row hierarchy,
  including initially empty saved masks. Compared tree paths and sampled
  CSV snapshots. Verified 252 native STEP measurement scopes against box
  extents and single-solid properties, plus four SOLIDWORKS state transitions
  through Structure on a synthetic pair of masks. Button interaction and
  narrow wrapping still need a safely isolated display after recovery.
- **CAD-11 — Isolate visible (#186):** on a partially hidden group
  with visible parts outside it, hide only the surrounding parts.
  Ordinary Isolate still shows every selected child. Both share the
  first isolation snapshot. Compared 1,194,552 action steps on 206
  generated trees with a separate visibility model, including 253,479
  calls to the new action. Checked all 1,782 applicable partial-group
  masks on the SOLIDWORKS toy car against triangle ranges and restored
  visibility. Twelve nested STEP cases checked original area and volume
  before exiting isolation and after restoring, plus component CSV
  restoration. All 125 background loader outcomes unchanged. No live
  button or wrapping checks during desktop recovery.
- **CAD-11 — Isolate matches (#191):** on a normal Components search,
  isolate multiple matching parts across branches, including hidden
  copies. Exclude groups and unrelated siblings. Keep the first restore
  point even across different kinds of isolation. Verified 356 changes
  and 1,684 unavailable actions on 17 loaded trees. The two large
  repeated-cylinder trees exercised no-ops only. Separate synthetic
  checks through 5,119 rows covered 2,032 isolations in 3,570 cases
  and caught three broken variants. On nested STEP, 28 transitions
  gave the two matching blocks' original summed area (184 mm²) and
  volume (96 mm³) and restored the prior CSV exactly on exit. All
  125 file-job outcomes held and 514 package tests passed. Live
  button interaction and wrapping still await desktop recovery.
- **CAD-11 — ordered match isolation (#196):** consume sorted hits
  once, including group hits before skipping groups. Reserve space
  for at most the unmatched rows. On 5,119 leaves, isolating 2,559
  matches took 203–211 µs instead of 314–374 µs across three runs
  (median batches, optimized extracted action, concurrent build
  load). Two matches took 184–200 µs instead of 266–277 µs. Not a
  redraw or whole-click benchmark. Verified 4,170 generated cases
  through depth 32, including three incorrect variants. The 125
  file jobs, 356 changes, 1,684 no-ops and 28 nested STEP sums and
  CSV restorations still passed. A separate generated STEP with
  alternating occurrence names exercised five real changes and 115
  no-ops on 4,500 cylinders (1,116,000 triangles). All 519 package
  tests passed. No GUI checks during recovery.
- **CAD-11 — visibility changes on large trees (#224):** mark hidden
  row IDs once in a temporary byte per row. Skip groups when building
  the measurement mask and keep merging adjacent visible runs across
  group boundaries. In three alternating optimized runs on 5,119
  leaves, the extracted Hide action for one part took 49–52 µs instead
  of 102–105 µs. Isolating 2,559 matches took 138–139 µs instead of
  212–214 µs. These are CPU timings, not rendering or click latency.
  - Compared 96,768 generated action cases through depth 32, including
    32,367 restores. Detected six faulty variants. The instrumented
    application compared old and new paths on 22 IAM packets, nested
    STEP, 4,500 cylinders, FreeCAD and generated trees: 3,947 masks,
    256,193 visible runs and 190 CSV comparisons. Separate STEP checks
    verified 88 same-name sums, 28 open-shell results and 48 delayed
    reply cases. All 125 background loader results held. Package:
    272 Rust and 297 Python tests passed. No live desktop checks.
- **CAD-11 — Same name (#200):** selected component properties show
  visible and total counts for repeated exact labels. Jump to the
  next such leaf across branches, wrapping in tree order. A jump
  can clear a filter but does not show a hidden part or end isolation.
  Labels are not part identities. Checked 7,776 generated selections
  through depth 32 and caught five faulty variants. On 17 loaded
  trees, 24,408 selections yielded 24,054 jumps, including 5,343
  hidden targets and 33 wraps. All preserved visibility and selected
  the expected index range. A separate 4,500-cylinder STEP with
  alternating names gave 13,500 jumps and six wraps across three masks.
  All 125 loader outcomes held and 524 package tests passed. No live
  button or wrapping check during desktop recovery.
- **CAD-11 — Same-name triangles (#221):** selection properties and
  component CSV columns 12–13 sum each matching leaf's actual display
  triangles, total and visible before clipping. Use the first matching
  row once per name, even if hidden. Groups leave the fields blank.
  Compared 2,745 snapshots across 21 IAM previews, STEP (including
  4,500 cylinders), FreeCAD and generated trees. The first 11 columns
  stayed byte-identical across 84,567 rows. Checked 24,843 selections
  and 2,485 isolation restores. On generated trees, multiplying one
  copy's triangle count by the visible count gave the wrong result on
  19,450 rows. All 125 loader outcomes held and 564 package tests
  passed. Live layout remains unchecked during desktop recovery.
- **CAD-11 — Hide matches (#198):** hide two or more directly matching
  visible parts across branches, leaving at least one other part in
  view. Keep unrelated children, previous hides, query and folds.
  A successful hide ends isolation. Checked 4,096 generated states
  through depth 32, five faulty variants and 4,170 isolation cases.
  On 17 loaded trees, verified 277 changes and 1,763 no-ops, including
  visible ranges and component CSV counts. Of 32 nested STEP cases,
  six changed visibility, leaving one or two original solids (92 mm²
  and 48 mm³ each). Restoring the prior mask restored the exact CSV.
  On 4,500 alternating cylinders, hid 2,250 copies. In the assembled
  view and four exploded layouts, 610 targeted CPU picks hit before
  hiding, 305 still hit afterwards and 305 missed. All 610 fully
  clipped picks missed. The 125 loader outcomes held and 521 package
  tests passed. No live button or wrapping checks during recovery.
- **CAD-11 — Show matches (#188):** restore a nonempty proper subset
  of hidden leaves from Hidden only results across the loaded tree.
  Ignore context groups and preserve the query and folds. Compared 306
  restores and 846 no-ops on 16 loaded trees with independent masks.
  Checked 24 nested STEP edits against component CSV and original
  area and volume. An extracted state test covered 2,550 cases up to
  5,119 rows and caught three broken variants. All 125 background
  loader outcomes unchanged. Button layout and interaction still need
  a desktop check after recovery.
- **CAD-11 — Hidden only (#180):** filter loaded Components to hidden
  leaves with their ancestors, combining name or CSV row with visibility.
  Showing a copy updates the matches, not the visibility of its siblings.
  Checked 654 searches and 218 individual restores across 14 loaded
  assemblies with synthetic masks. A 4,096-row repeated-name tree
  matched 49,952 jumps and 32 isolation round trips. Live checkbox
  layout and scrolling still await desktop recovery.
- **CAD-11 — First hidden (#194):** group properties link to the
  first hidden component in tree order, including nested branches.
  Selection does not show the part or reset isolation. Across 17
  loaded trees, 363 jumps preserved visibility and inventory CSV;
  121 retained Hidden only. Checked 2,238 cases without a target.
  On nested STEP, all 28 isolation cases kept the root's 184 mm²
  and 96 mm³ sums on reselection and restored the original CSV on
  exit. Compared 12,495 repeated-label scopes up to depth 32 and
  detected three broken variants. In 8,705 generated jumps, a
  separate Show restored only the selected leaf. All 125 background
  outcomes held and 517 package tests passed. Live interaction and
  button wrapping still await desktop recovery.
- **CAD-11 — Most triangles (#173):** group details link to the visible
  descendant with the most display triangles, first in tree order on
  ties. Search and folds do not narrow the comparison. Clear a filter
  only if it would hide the chosen row. Tested 272,445 scopes in 250
  generated trees against an independent path comparison. Successively
  hiding each winner matched a stable sort of the raw component counts
  for all 3,551 placements in three IAMs and a generated STEP assembly.
  445 package tests passed; all 113 loader outcomes unchanged. No physical-size or frame-time
  implication. Button interaction and wrapping await desktop recovery.
- **CAD-11 — Parent navigation (#141):** jump to the selected
  occurrence's containing group by row number. Preserve search and
  visibility, cancel outstanding picks and count visible triangles
  independently of the full branch total. Checked 272,445 row scopes
  from 250 generated trees. Compared parent links, highlights, masks
  and CSV snapshots across 4,138 rows in STEP, FreeCAD, IAM, SOLIDWORKS
  and a deep synthetic tree. Verify button interaction and wrapping
  after desktop recovery.
- **CAD-11 — saved SOLIDWORKS inventory search (#160):** retain separate
  Structure and Parts results, including the status filter and the
  matching occurrence within each part group. Keep folds independent.
  Compared 6,750 search and reveal cases on 24 saved inventories with
  122 groups and 350 part references, plus 6,000 synthetic transitions.
  Two optimized 4,096-row runs changing the query every eighth call
  reduced median CPU time preparing both lists from 341–379 to 47–49 µs.
  Changing it every call was even to 3% slower. No live UI timing.
- **CAD-11 — reuse 3D component rows (#158):** share the filtered
  list across redraws and retain the unfiltered order until a fold
  changes. Revealing a descendant reopens just its ancestors. Checked
  10,000 simulated transitions and 147,246 search jumps on STEP,
  FreeCAD, IAM, SOLIDWORKS and a synthetic hierarchy. In two optimized
  4,096-row runs the median cost of preparing a partially folded list
  fell from 23–38 µs to under 0.01 µs when unchanged. Changing a fold
  on every call cost 3–5% more. These are CPU timings, not frame rates;
  button interaction and scrolling still need graphical acceptance.
- **CAD-11 — reuse selection properties (#152):** retain one path,
  parent, mask and set of counts per panel. Recompute on a different
  row and invalidate on visibility changes, including when a saved
  state immediately reselects the same row. Compared 27,982 selection
  states across STEP, FreeCAD, IAM, SOLIDWORKS and a deep synthetic
  tree, 574 nonempty masks against original STEP geometry, and 272,445
  generated scopes against independent parent paths and leaf counts.
  At 4,096 rows with a selection change every eighth call, median CPU
  time for selection preparation fell from 78.9 to 8.85 µs per call.
  Results with a new row on every call were mixed. This excludes
  widget layout, rendering and measurement work; not a frame-rate test.
- **CAD-11 — component search navigation (#151):** Prev and Next wrap
  through direct hits only, including hidden parts and matching groups.
  Selection cancels outstanding picks. Verified 147,246 jumps across
  STEP, FreeCAD, IAM, SOLIDWORKS and a 4,096-row synthetic hierarchy
  with checks on folds, visibility, isolation snapshots, paths and CSV
  output. Compared direct hits and ancestor paths for 4,000 generated
  filters against a forward traversal. Live button layout and scrolling
  still need a safely isolated display after recovery.
- **CAD-11 — 3D component search (#137):** find names or one-based
  rows such as `#12`, including hidden occurrences and parent paths.
  Searching does not change the visibility mask or narrow group actions.
  Checked 4,138 paths and 87 name queries across STEP, FreeCAD, IAM,
  SOLIDWORKS and a 4,096-row synthetic hierarchy. Internal loaded-tree
  CSV snapshots stayed identical; SOLIDWORKS still exports saved Parts.
  Checked 4,000 generated filters against a forward parent stack.
  All 362 package tests passed. Verify typing, scrolling and narrow
  panels after desktop recovery.
- **CAD-11 — rapid assembly selection (#119):** keep the latest click
  behind a running component scan. Ignore superseded hits and misses;
  changing visibility cancels both requests. Reproduced the lost click
  on a synthetic 2,880,000-triangle grid and checked 40 bursts of 101
  requests with three final hits and one miss per round. Non-GUI checks
  only. This initially discarded stale answers without stopping work.
- **CAD-11 — interrupted assembly picks (#130):** a newer click,
  explicit cancellation or panel destruction now also signals the
  running pick to stop before the next 256-triangle block. Partial
  hits are discarded. On the same grid, submitting the next click
  after at least 32 block visits gave 11,282 instead of 22,500 block
  visits per burst across 40 instrumented trials. All last clicks
  matched. Another 40 cancellations and panel drops released the mesh
  early. Matched the full scan on 12,000 rays across two IAM displays;
  348 package tests passed. These checks measure work, not GUI latency.
- **CAD-10 — native mesh output (#167):** write vertex and index words
  in 32 KiB blocks. Seven alternating synthetic OCCT writer trials per
  size gave median 425 → 74 ms at 2,999,436 triangles. All bytes matched,
  including eight additional full and partial block cases. A 101-box
  FreeCAD test checked both block boundaries and subsequent component
  metadata. Fourteen whole-helper outputs matched, including IGES,
  BREP, colored STEP and two large repeated-cylinder STEP assemblies.
  Whole-helper timings varied under load, including a slower first set
  for 4,500 cylinders. In six paired runs of the actual asynchronous
  loader with an empty application cache, the 3,500-cylinder case
  (868,000 triangles, 3,501 rows) went from 3.61 to 3.42 s median.
  Both builds could read the other's large and colored STEP caches
  without a helper. No change to OCCT transfer, repair or tessellation.
  All 39 native tests, 415 package tests and 110 loader jobs passed.
  No GPU or GUI timing.
- **CAD-10 — larger STEP trees (#182):** 5,120 rows including the root
  and groups, still within 2 MiB even with maximum label lengths.
  Compared 4,095, 4,096, 4,500, 5,119 and 5,120 cylinder placements.
  All previous geometry bytes held. Checked all 17,810 leaf placements
  in the first four trees. The last still opens without a partial tree.
  At 4,500 and 5,119 leaves, verified old geometry-only cache replacement,
  v8 reuse, ten pick/hide/CSV/restore sequences, ten original analytic
  area and volume sums and eight invalid mask refusals. The cache key
  change requires one reimport. All 39 native tests passed. No live UI
  or rendering performance claim.
- **CAD-10 — reopening cached STEP assemblies (#127):** read vertices
  and indices directly into their final buffers. In an 11-read synthetic
  benchmark with 1,000 leaf rows and three million triangles, peak RSS
  fell from 277 to 140 MiB. With 2.16 million triangles repeated from a
  colored nested STEP fixture, median read and decode fell from 241 to
  95 ms and peak RSS from 307 to 159 MiB. These are warm cache reads,
  not the first Open Cascade transfer or whole application timings.
  Compared four IAM, IPT and CATPart outputs and 2,400 altered or
  truncated inputs: identical decoder decisions and accepted arrays.
- **CAD-10 — streamed STEP colors (#142):** read straight into the
  final color array. On the same colored fixture as #127 (4.32 million
  vertex slots), peak RSS fell from 159 to 142.5 MiB. No clear change
  in warm read time (96–97 ms during a concurrent build). Eight mesh
  inputs and 4,800 changes or truncations matched the previous decoder.
  Another 41,152 checks covered optional section boundaries, bit changes,
  mismatched lengths and short reads. Cache version unchanged.
- **CAD-10 — shared mesh validation (#181):** check all six vertex
  values in overlapping four-lane loads, then check the largest index
  before looking up colors. Malformed arrays can now be scanned to the
  end before refusal. Compared 100,000 vertex cases, 123,840 index
  cases and 5,448 changes or truncations across 12 mesh packets against
  the old decoder, including exact display bound bits. Eight alternating
  warm-cache pairs per fixture (11 reads per variant per pair) gave
  median read/decode times of 74.0 → 69.9 ms for three million plain
  triangles and 99.4 → 90.7 ms for 2.16 million colored triangles.
  Concurrent builds affected timing; an earlier run gave 67.6 → 63.3 ms
  on the colored fixture. No change to STEP transfer or cache format.
- **CAD-10 — blockwise vertex validation (#206):** check each 384 KiB
  vertex block immediately after reading it, keeping file order and
  reporting table errors before vertex errors as before. In three
  alternating trials of 40 warm reads per decoder from tmpfs, median
  decode time on a generated 3,500-cylinder STEP packet fell from
  9.65–10.13 to 8.98–9.50 ms; 5,119 cylinders went from 14.11–14.89
  to 13.24–13.62 ms. Decoding the latter from memory instead of a
  buffered reader had mixed results. Eight paired warm-cache trials
  under concurrent build load gave medians of 101.94 → 95.34 ms
  (three million plain triangles) and 105.58 → 99.22 ms (2.16 million
  colored). No change to cold transfer, cache format or placement.
  A separate transform shortcut missed all 889,000 vertex slots on
  3,500 cylinders because OCCT reported compound transforms. Dropped
  it and the slower grouped output writes.

  Compared the old and new decoder on 20 IAM and six STEP packets,
  14,432 mutations or truncations, 100,000 vertex and 123,840 index
  cases, 2,928 block-boundary checks and 36 signed-zero cases.
  Four broken variants detected. All 125 background loader outcomes
  held; all 532 package tests passed. No desktop or whole-application speed claim.
- **CAD-10 — blockwise STEP color checks (#233):** read and check the
  optional RGBA table in 384 KiB blocks. Only an all-zero unstyled
  marker or opaque RGBA is valid, including on unused vertices. A
  later short read still takes priority over an invalid color. The
  triangle check, cache version and path without colors are unchanged.
  - On the synthetic #127 colored cache (2.16 million triangles,
    4.32 million opaque slots), three alternating trials of 32 pairs
    gave median paired savings of 0.81, 0.41 and 0.73 ms on a warm
    read and decode of about 56 ms. The new reader won 77 of 96 pairs.
    No timing claim for cold transfer, rendering or the application.
  - Compared 98,560 generated color cases, 336 block-boundary cases,
    306 short reads, 22 IAM and eight STEP packets, 640 mutations
    or truncations, and three large mixed or unstyled arrays. Checked
    error precedence at 4.5 million slots. Detected six faulty variants.
    All 125 background loader outcomes held. Package: 279 Rust and
    304 Python tests passed.
- **CAD-10 — cancel running imports (#210):** closing a loading STEP,
  IGES, BREP or FreeCAD tab closes its dedicated pipe. The Linux helper
  watches it during Open Cascade calls and blocked writes. This does
  not stop reading a cache hit or extracting FreeCAD data before import.
  Rebuild the native helper for manual installations.

  On 5,119 generated cylinders, the old helper finished 46,659,811 bytes
  3.71 s after the tab pipe closed at the end of input. Six watched
  imports exited without output in 3.66–6.53 ms. Five instrumented
  transfer checkpoints and three blocked writes also stopped. Removing
  the notification made the blocked-manifest regression time out.
  In four sets of twelve helpers, 32 cancellations left the other 16
  readers able to report their own input error. Dropping eight loading
  tabs during file access left no cache entries; a concurrent tab
  finished. Reopening the last cancelled file read the source once,
  then hit the cache with identical vertex and index arrays.
  Matched 20 packets with and without watching against the old helper,
  rejected all 20 preclosed pipes and matched three measurement sessions.
  Passed 40 native tests, 259 Rust and 286 Python package tests and
  all 125 loader outcomes. No GUI during recovery.

  **Cold loading remains open.** TransferRoots took 3.34 of 3.65 s
  on the 5,119 placements, versus 49 ms writing vertices. Changing
  allocators gave mixed or slower results (jemalloc 3.55 → 4.16 s).
  Even a watcher thread joined before transfer slowed the 3,500-part
  case. Replaced the thread with pipe notifications. Six alternating
  pairs gave median helper CPU times of 1.703 → 1.705 s on 3,500
  placements and 3.555 → 3.586 s on 5,119. Wall times under concurrent
  builds varied widely. The benefit is stopping abandoned work, not
  accelerating successful transfers.
- **CAD-11 — first-pick bounds (#174):** accumulate four lanes from
  each indexed vertex, discarding the normal lane before caching XYZ.
  Matched 16,640 synthetic boxes to the previous implementation.
  On three IAM displays, 18,000 rays matched the earlier picker and
  a scan without bounds. Forty 101-click bursts still selected
  only the last hit or miss. In two paired CPU runs on 2.88 million
  triangles (22 fresh-cache picks per variant, first timed separately),
  ordered medians fell from 15.9 to 4.0 and 15.8 to 6.3 ms. Within-row
  shuffles took 26.3 vs 11.6 and 33.6 vs 22.4 ms; global shuffles
  159 vs 114 and 283 vs 184 ms. Load varied. This measures a cold
  pick cache, not opening a file, warm picks or live interaction.
  All 446 package tests passed and 113 loader outcomes were unchanged.
- **CAD-11 — bounding boxes for component picks (#126):** for at least
  4,096 triangles, bound groups of 256 on demand in the pick worker.
  Compare the current ray with the transformed boxes, then test only
  visible triangles in the surviving ranges, in original order.
  Matched the previous scan on 12,000 rays across two IAM displays,
  including sections, visibility changes and separated placements.
  Mean CPU time changed from 397 to 57 µs on the yaw unit and 99 to
  26 µs on the battery lid. On a spatially ordered 2.88M-triangle grid,
  the first pick took 16 instead of 50 ms; subsequent median 0.07 ms.
  Shuffling triangles across all parts made median scans 13–17% slower.
  These are CPU checks, not frame rate, GUI latency or opening times.
- **CAD-11 — loaded component CSV (#128):** Files → Export snapshots
  the model tree, including hidden rows, one-based parent links and
  current visible leaf counts. Checked nested STEP and FreeCAD fixtures,
  guarded labels, new destinations and duplicate requests. Compared
  133,380 exported rows with a separate traversal of the yaw and battery
  IAMs and a synthetic 4,096-row tree at depth 32. SOLIDWORKS assemblies
  retain their separate saved Parts export. See [export scope](export.md).
- **CAD-11 — visible display triangles (#149):** appended an eighth
  column to the loaded component CSV. Hidden leaves contribute zero
  visible triangles but keep their full counts. Verified 136,880 rows
  independently, including mixed leaf sizes and 4,096 rows at depth 32.
  Compared 20,600 selection scopes against component properties during
  isolation and after restoration with search active, using nested STEP
  and two Inventor trees. Package: 209 Rust and 170 Python tests. No
  export dialog test during desktop recovery.
- **CAD-11 — per-component display colors (#234):** component details
  and columns 14–15 of [Components CSV](export.md) report the number of
  styled display triangles and their sRGB color, or Mixed. Count each
  copy separately, even when hidden. Unstyled triangles do not count.
  Leave both fields blank for groups and absent color tables. No material
  inference or change to the saved SOLIDWORKS inventories.
  - Compared 63,441 rows in 198 snapshots to the old 13 CSV columns
    and an independent tally of all indexed corners. Checked 1,621
    selections and 36 file writes with overwrite refusals. Included
    22 IAM packets, FreeCAD, large STEP trees, 2.16 million colored
    triangles and generated trees through depth 32.
  - A second run included same-name STEP copies in different colors,
    unstyled copies, black or magenta on just two of twelve triangles
    and an unsupported color. Checked 97,655 additional generated
    sequences and detected nine faulty variants. All 125 background
    loader outcomes held. Package: 281 Rust and 304 Python tests.
    No desktop or dialog test during recovery.
- **CAD-11 — same-name inventory counts (#202):** appended columns
  9–11 to [Components CSV](export.md). Use the first exact-name
  component row, even when hidden, to count each name just once.
  Compared all eight previous fields and checked the new fields on
  56,952 rows over 17 loaded trees plus 31,507 on the 4,500-cylinder
  STEP across seven masks. Also checked 147,896 generated rows to
  depth 32, including 1,776 selection property comparisons. All 125
  loader outcomes held. Package: 253 Rust and 274 Python tests.
  No export dialog test during recovery.
- **CAD-11 — [STEP volume center](https://github.com/MarioL-Tech/formatlas/pull/230):**
  Measure selection and Measure same name weight each visible solid's
  placed center by its volume, including coincident copies. Not a union,
  density calculation or box midpoint. Require one valid closed solid per
  component and a finite result inside the selected bounds. Open shells
  still get bounds only. Use the matching STEP helper: the previous one
  rejects the new masked command. No extra import or preview measurements.
  - Checked 523 centers against analytic results, including unequal volumes,
    nested rotations, distant origins, four SI units and 4,500 cylinders.
    Eight mixed solid/shell selections refused totals. Compared 3,717
    earlier command responses unchanged. Direct Open Cascade checks on
    boxes, cylinders, cones and spheres covered 72 masks. Detected missing
    and double placement, equal weighting and incorrect reuse on reversed,
    scaled and reflected copies.
  - Component jobs checked 88 same-name centers, 28 shell results and
    48 late replies. Separate same-label cases checked 11 sums, seven
    shell refusals and eight selections across 4,500 cylinders. All 125
    broader loader outcomes held. Passed 40 native tests and 274 Rust
    and 302 Python package tests. Desktop layout remains unchecked.
- **CAD-11 — [STEP selection coordinates](https://github.com/MarioL-Tech/formatlas/pull/227):**
  Measure selection and Measure same name show the minimum and maximum
  along each assembly axis, not the normalized view coordinates. Use
  the matching STEP helper: the previous one rejects the new command.
  The command requires an explicit component mask. Check the returned
  leaf count, finite ordered corners and finite spans in double precision.
  Corners need not lie on a part. Overall size and pick commands are
  unchanged. No measurements from saved previews.
  - Compared all 15 nonempty masks on 27 translated and rotated nested
    assemblies, plus eight masks on 4,500 cylinders. All 2,478 coordinate
    values matched analytic bounds within 0.00000001 mm. The prior and
    new helpers agreed on 2,478 existing command responses. Checked
    another 60 masks with four SI length units and four individual
    selections translated far from the origin.
  - The same-name tests checked coordinates on 88 sums and 28 shell
    selections without sums. Verified active tool restoration, 48 late
    reply cases and 125 unchanged loader outcomes. Passed 40 native
    tests and 274 Rust and 297 Python package tests. Desktop layout
    remains unchecked during recovery.
- **CAD-11 — [Measure same name](https://github.com/MarioL-Tech/formatlas/pull/209):**
  select a visible STEP component to measure all visible occurrences
  with that exact loaded name, not just the current search results.
  Names need not identify the same part. Build the mask on request:
  constructing it on every selection cost about 5–7 µs extra on a
  generated 5,119-component tree. Visibility edits invalidate even
  an answer for the same row and count. In 48 controlled deliveries,
  dropped 32 stale answers or errors and kept 16 current ones.
  - Five nested STEP variants, 560 row/visibility combinations:
    88 sums over 216 placements and 28 bounds-only shell results.
    Checked individual measurements, active tool scope and unchanged
    CSV. With identical labels on different shapes, got 11 sums and
    seven refusals to sum when a shell was included. Eight queries
    across 4,500 cylinders matched analytical bounds, area and volume
    for 1,500 to 2,250 visible occurrences.
  - Checked 13,594 generated selections, six faulty variants, 24,408
    selections on 17 loaded trees and 13,503 on the alternating
    cylinder assembly. All 125 background loader outcomes held.
    Package: 258 Rust and 286 Python tests. Button layout and live
    interaction still need verification after desktop recovery.
- **CAD-11 — [Isolate same name](https://github.com/MarioL-Tech/formatlas/pull/216):**
  show all leaves with the selected component’s exact name, even
  when hidden or outside the search. Exit isolation restores the
  original visibility, not the last isolated set. Headless checks
  covered 24,022 selections, including nested STEP, 4,500 cylinders,
  generated trees and 20 IAM controls with no eligible sets. All
  6,832 isolations restored the original visibility and CSV; 3,476
  started from a hidden leaf. All 125 loader outcomes held with
  the preview helper’s requested limits. A tighter inherited memory
  limit caused unrelated preview refusals. Package: 267 Rust and
  289 Python tests. No window or button-layout test during recovery.
- **CAD-11 — STEP selection sums (#170):** Measure selection adds
  surface area and volume for visible occurrences when each leaf
  contains one valid closed solid. It counts overlaps and contact
  surfaces per placement, not as a Boolean union. Keep bounds but
  no partial sums on a rejected member. Ordinary Area / volume and
  thickness still require one solid. No measurements from previews.
  - Five synthetic assemblies, 118 mask checks: 80 sums agreed with
    analytic boxes and 38 were refused. Included coincident placements
    and mixed solid/shell selections. Verified switching back to the
    measurement tool's previous mask and rejecting a wrong reply count.
  - Within a request, reuse integrals of the same transferred topology
    for forward rigid copies only. Six direct OCCT controls matched the
    uncached implementation; removing the guard wrongly counted reversed,
    scaled and reflected copies. Two paired 3,500-cylinder sum queries
    took 2.5 ms each vs 8.4–8.6 s without reuse. This excludes transfer,
    bounds and UI time, and does not predict speed on distinct shapes.
  - 39 native tests, 427 package tests and 111 loader outcomes checked.
    No visual verification during desktop recovery.
- **CAD-11 — ordered selection visibility (#204):** use the renderer's
  ordered ranges of complete leaves instead of a hash lookup for
  each leaf. Compared every selection field on 13,594 generated
  cases, 24,408 selections across 17 loaded trees and 13,503 more
  on the 4,500-cylinder STEP. Five faulty variants failed. Checked
  all 112 row/mask combinations on nested STEP: 71 nonempty scopes
  returned the expected original areas and volumes; 41 were empty.
  The 125 loader outcomes held and 530 package tests passed.
  On 5,119 leaves with alternating visibility, three optimized CPU
  trials gave median selection times of 63–93 → 24–42 µs (ten paired
  batches of 160 per trial). All-visible results were mixed. This
  measures rebuilding properties, not a click, redraw or file load.
  No desktop tests during recovery.
- **CAD-11 — component properties (#116):** the 3D tree identifies the
  selected occurrence by row and path, counts visible descendants and
  shows display triangle totals. On STEP, **Measure selection** checks
  assembly-axis bounds for the visible subset without changing the view.
  One visible component with a single verified closed solid also gets
  area and volume. Never use the mesh for those readings. Checked all
  22 nonempty subsets across two assemblies and restored the whole
  model after each. A turned 8 × 3 × 2 mm block reads 3 × 8 × 2 mm
  with the same 92 mm² area and 48 mm³ volume.

An isolated Open Cascade XCAF probe resolved a two-level STEP assembly
with four occurrences of one block. The ordinary mesh reader reproduced
all 32 placed corners (overall 30 × 20 × 16 mm), but a flattened STEP
with the same geometry had no occurrence hierarchy. Corrupting one
occurrence reference still yielded four plausible shapes in XCAF,
despite a global reader failure. Check diagnostics, not just shape counts.
XCAF can open external files. The component tree instead uses the existing
STEP reader and matches local placements against the original transfer.

- **CAD-02 — FreeCAD links:** FreeCAD 1.1.1 produced three visible solids
  for a rotated block, rotated parent with a child, and an internal linked
  copy. Hiding the parent left two. cadmpeg 0.7.11 placed the three solids
  correctly but exported four in both cases, including a hidden 500 mm
  cube. It also wrote STEP despite a missing-link integrity error. The
  preview below uses the archive's saved shapes directly instead. External
  links, link arrays and constraint solving remain out of scope.
- **CAD-05 — Fusion assemblies:** strict loss checks refused three broken
  references but still exported eight solids where Fusion showed six.
  Keep `.f3z` disabled. See [the fixture results](fusion.md).
- **CAD-07 — DWG:** LibreDWG 0.13.4.8200 matched AutoCAD's line length,
  circle radius and arc radius and sweep in 18 simple samples (2000–2018).
  All six larger examples matched the ten model-space insertion transforms
  in the accompanying DXFs, but only 66 of 68 entities were present:
  the arc dimension and table were missing. A successful exit did not
  guarantee a complete drawing. Keep DWG disabled.
- **CAD-07 — DGN:** GDAL 3.12.4 preserved a native V7 drawing's 50 m
  line and level IDs, but not usable unit metadata. It replaced a 110°
  arc of radius 12.5 m with 22 chords (11.9 mm maximum deviation).
  Both ogrinfo and ogr2ogr silently omitted the arc from a truncated
  input and exited successfully. Keep DGN disabled.
- **CAD-08 — IFC:** IfcOpenShell 0.8.0 placed the inch-based column
  correctly in metres. But the buildingSMART IFC4 wall with opening and
  window measured 3,000 × 300 × 2,000 instead of 3 × 0.3 × 2 m. Removing
  project-library records in a test copy restored the intended scale.
  Broken void references and truncated inputs could still yield geometry.
  Require reliable unit detection and completeness checks before enabling.
- **CAD-08 — CATIA, Creo and NX:** strict cadmpeg 0.7.11 conversion
  refused the NIST CATIA FTC-07 (unresolved geometry), Creo CTC-01
  (incomplete BREP) and NX assembly (external components). The NX 1980
  part yielded a solid but had unresolved state selection, different
  bounds and volume from its companion STEP, and no finite bounds in
  Formatlas. The companion files aren't authoritative references.
  Keep all three solid conversions disabled. The CATPart display reader
  below uses a separate saved representation.
- **CAD-12 — CATProduct 3D remains blocked.** The
  [cable](https://github.com/parthkonde1273/Cable-Joint-Design-in-CATIA-V5/tree/22271f7880b6e88fb4d773743e8726168ae32385)
  and [cotter](https://github.com/parthkonde1273/Cotter-Joint-Design-in-CATIA-V5/tree/f3673a14a8e5a6b3ad82886200f1210dc0530a75)
  joint products each list three components. All six position records
  give proper rigid matrices. The cable repeats one of two parts; the
  cotter has three distinct part IDs, but none of the stored basenames
  match the separate filenames. In a third
  [panel](https://github.com/temisAP/PBL_paneles/tree/07ef71bb2f4a2e7874bf0c120b3a9b9f679a66de/48/484)
  four references to two filenames carry four different IDs. All three
  contain 130 × 110 JPEG previews but no nested part display. A list of
  document references is not an occurrence tree. Never open a stored
  path or substitute a similarly named file.
- **CAD-12 — CATProduct placement evidence:** in the first two products
  the root component list joins to three instance rows, each with a
  representation bag and shape. All three rows in each group refer to
  the same external document identity. Keep both Part2 instances; the
  cotter occurrence Part1.1 actually refers to the spigot. The cable
  placements seat the repeated blocks against opposite channel faces
  (1,350 mm² each). On the cotter, taking the first three position
  triples as local axes in assembly coordinates put 21 transverse sample
  points inside the key and outside both other exported meshes.
  Transposing the rotation missed 20 of them and put the key inside
  the socket wall at a control point. These checks support the pose
  convention, not effective visibility or a collision guarantee.
- **CAD-12 — CATProduct reference counts and poses:** the cable,
  cotter and [gear](https://github.com/parthkonde1273/Gear-Assembly-Design-in-CATIA-V5/tree/3de277b348351c15d1275a3fb41a5afb2fdd2600)
  examples have nine occurrences of seven part documents. Counted
  document records distinguish one instance (three graph uses) from
  two instances (six uses). All 768 single-bit identity controls were
  refused, including changes to the octet framing. The gear's two
  named instances have the same internal part label and different
  user-assigned names, neither of which follows the default numbered
  naming rule. Keep names separate from external IDs.
  All 72 bore samples from both placed gears lie on the two 12.5 mm
  radius support shafts within 0.000004 mm, at axial coordinates
  35 and 85 mm on shafts spanning 35–90 mm. Transposing the rotation
  misses the radii by up to 160 mm. The three compact products have
  only an `IsRoot` visual property; the separate camera table has no
  visual overrides. This is not proof of effective visibility.
- **CAD-12 — [Saved CATProduct structure](catia.md#saved-assembly-structure):**
  the cable, cotter and gear products open as searchable inventories with
  optional static JPEGs. All nine occurrences retain their own names and
  translations. The seven part identities match the framed Data and
  storage-property identities of independently inspected companion parts.
  Runtime checks use only the product: all three startup links join to
  ProductModel, and each component, bag and shape joins to the same part
  by identity and counted symbol index. Refused 2,415 altered documents
  and the different panel layout. No companion lookup or visibility claim.
- **CAD-08 — JT:** [jcadlib](https://github.com/liamsi/jcadlib/tree/27a12d1970e7684ef369d0a815aee0b7a194b02b)
  read both [example blocks](https://github.com/bitbybit3d/dxjt_toolkit/tree/ba79776d9fac1fe174b44270455cfb2c336b8307/samples)
  as 12 triangles with bounds 100 × 80 × 60 in source units. All JT 9.5
  triangles faced outward, but six JT 8.1 triangles faced inward, giving
  zero signed volume. The 10.3 block and NIST MTC 10.5 assembly failed
  signature checks. Keep JT disabled pending winding and unit verification.
- **CAD-08 — Solid Edge:** strict cadmpeg conversion of 12
  [paired parts](https://github.com/Himalia13/42006-Technic-Model/tree/47a433c49296d15b5f239619b8812921ce8d8c54/Parts)
  produced ten valid solids with matching face counts and tight bounds.
  Seven volumes agreed at 0.001 mm³ precision in FreeCAD. Three differed
  by 0.006–0.083 mm³; all three reported reduced curve data. Every file
  had unresolved saved-state selection and an unverified kernel schema.
  A separate part without a primary partition was refused. Keep `.par`
  disabled; sheet metal and assemblies need separate tests.
- **CAD-12 — SAT and Parasolid:** cadmpeg 0.7.11 converted both
  [IronCAD SAT exports](https://github.com/cadmpeg/cadmpeg/tree/af505c33ac005bf23bf688d176fad7e46dee2107/corpus/ironcad)
  without errors but lost the 10× body scale. The two-block assembly
  yielded 100 instead of 100,000 mm³; the mixed scene yielded 368.920
  instead of 368,920.178 mm³. The native volume check rejected both
  conversions. The Parasolid 34.0 `.x_t` cylinder produced no surfaces,
  points or faces. Keep these readers disabled.
- **CAD-12 — IronCAD:** seven single-part `.ics` scenes passed geometry
  checks, including the inch block (101.6 × 50.8 × 25.4 mm). All four
  multipart scenes matched their STEP references in FreeCAD, including
  individual solid positions. However, the converter uses heuristic
  placement matching, leaves scene streams undecoded and does not
  establish hidden or suppressed part handling. The current solid-only
  check also refused all four multipart conversions. Keep scenes disabled.

## Merged

- **CAD-12 — [Five-part SOLIDWORKS saved assembly](https://github.com/MarioL-Tech/formatlas/pull/108):**
  verified every packed position, normal, index and component range
  against the five separate parts and original placement matrices.
  Rejected 3,400 altered documents. The packaged viewer selected each
  part, isolated a link, picked an exploded part and restored the
  sectioned view after switching tabs. A conflicting configuration
  retained Structure and its saved image, without 3D.

- **CAD-14 — [Exploded assembly views](https://github.com/MarioL-Tech/formatlas/pull/107):**
  tested nested STEP, FreeCAD, SOLIDWORKS and Inventor. All three FreeCAD
  fixture boxes projected within 1.3 pixels of the reference in assembled,
  radial and Z views. An 8 mm STEP pin disappeared during inspection and
  returned unchanged. Repeated axle groups and servo spacers remained
  independently selectable. The NIST MTC mock print kept the exploded
  positions without selection tint. This is a display layout, not a saved
  disassembly sequence. Radial centers can overlap; at 100% the axis
  layouts separate the component bounds along the chosen model axis.
- **CAD-14 — closing a tab during Explode (#148):** the bounds scan
  checks the request lifetime at each leaf and every 8,192 indices.
  Dropping the request at the third check stopped the background job
  even with the mesh retained. Compared 9,166 leaves in 1,024 generated
  trees: ranges, centers and half sizes were identical. Twelve stops
  on ordered and strided three-million-triangle inputs returned no
  partial results. A complete scan took about 20 or 147 ms respectively;
  this avoids obsolete work, not a speedup for completed layouts.
  Package: 208 Rust and 170 Python tests. No window interaction tested.
- **CAD-14 — faster Explode bounds (#175):** discard the fourth lane
  of packed vertex extrema before computing centers and half sizes.
  Verified 9,166 generated leaves and 42,612 bit-identical placement
  transforms across three IAMs and a 3,500-placement STEP, including
  radial and XYZ layouts at 1%, 60% and 100% and filtered ranges.
  Seven cancellation points through the last block returned no partial
  bounds. In two 11-pair runs on three million synthetic triangles in
  3,000 leaves, median bounds time fell from 24.8 to 18.8 and 27.0 to
  20.5 ms sequentially; 168 to 102 and 199 to 110 ms with strided
  indices. CPU only. All 446 package tests passed and 113 loader
  outcomes were unchanged. GUI verification remains open.
- **CAD-13 — [STEP placement colors](https://github.com/MarioL-Tech/formatlas/pull/114):**
  Support two-sided opaque RGB fills linked to an individual single-solid
  placement. Explicit face colors win over placement colors. Compared
  78 faces across four generated assemblies with Open Cascade's XCAF
  presentation, including a repeated nested link. Two copies kept gold
  caps but had red and violet sides. Changing names or presentation
  order did not change the result. All 34 altered contexts fell back
  to blue without changing geometry. Group overrides, multi-solid
  placement colors and transparency remain unsupported.
- **CAD-13 — [STEP surface colors](https://github.com/MarioL-Tech/formatlas/pull/113):**
  20 SOLIDWORKS STEP exports had matching two-sided RGB fills on both
  the representation and each solid. Verified 2,998 vertex colors and
  identical geometry. A separate assembly repeated a red block with a
  gold face twice beside a teal tower. Verified independent selection and
  hiding, sections and explosion. The selected copy printed in its saved
  colors through a mock portal without the amber tint. Conflicts,
  unsupported placement styles, one-sided fills and complex material stacks
  retain blue. This is not transparency support: the 50.2% transparency
  in the NIST CTC-02 AP242 sample belongs to an item explicitly listed
  in an invisibility record, not evidence for a visible translucent part.
- **CAD-13 — batched assembly outlines (#169):** previously each
  leaf's smooth wire lines separated its creases from the next part.
  Store all creases first and additional wire lines second in one index
  buffer. Keep both in leaf order and stop packing cancelled jobs at
  8,192-index boundaries. An unfiltered 3,500-cylinder STEP mesh now
  needs one shaded-edge line range instead of 3,500; iterating the
  ranges took 25 vs 1,858 ns (median of seven paired CPU trials).
  Three IAM meshes went from 42, 15 and six ranges to one each.
  Full wireframe stays at one range. A partial or exploded wireframe
  run can now need two instead of one. No line indices are duplicated.
  Compared exact directed index pairs with the previous reader over
  374,836 generated intervals and 263,416 scopes including selection,
  hiding and all four explosion layouts. Edge preparation on the
  3,500-cylinder mesh was similar (355 vs 356 ms). All 425 package
  tests and 111 loader jobs passed. No GPU or frame timing claim.
- **CAD-13 — closed tabs (#136):** stop obsolete crease and wireframe
  jobs between phases, leaves and batches, even if another worker holds
  the model. A sort already running must finish. In 18 controlled
  interruptions on 2,996,352 triangles, the active and queued requests
  stopped without returning partial lines and the surviving job finished.
  Six additional checks dropped the actual display and job handles.
  Compared 3,600 independent line sets and five saved meshes. Median
  preparation on those meshes cost an extra 0.01–0.16 ms; shuffled
  triangle soup took 1,562 vs 1,536 ms in a paired stress run.
  All 361 package tests passed. No live tab or frame timing checks.
- **Components name search (offline, not adopted):** reusing one
  lowercasing buffer for ASCII labels matched 1,680 searches including
  Unicode, numbered and Hidden only queries. In three optimized CPU
  runs on 5,119 cylinders, median search across all rows fell from
  122–136 to 111–121 µs, but long ASCII labels took 339–343 instead
  of 323–324 µs, and labels containing № also slowed down. Kept the
  current search. This measured filter updates, not redraws.
- **CAD-13 — indexed saved searches (#193):** exact SOLIDWORKS
  Structure row and part numbers use existing occurrence indices.
  Follow parents only until reaching a path already included by
  an earlier hit. Hidden and Suppressed still filter direct matches,
  not context. Matched both lists in 417 queries on six saved
  assemblies and 137,547 comparisons on 60 generated trees. Four
  broken variants failed. In three paired CPU runs at 4,096 rows,
  finding 64 copies took 0.59–1.29 µs instead of 25.75–48.61 µs;
  finding all 4,096 took 14–27 instead of 58–95 µs. These are
  uncached searches, not frame timings or whole-file loads.
  All 516 package tests passed.
- **CAD-13 — picked component lookup (#192):** binary search the
  ordered index starts after finding the closest visible triangle.
  Parents sharing a start precede the leaf. Checked ownership for all
  2,179,530 triangles in three IAM and two STEP packets and 1,927,383
  triangles in 500 generated trees up to depth 32. Each of three
  paired runs matched the earlier picker on 80,000 targeted hits and
  30,000 mixed rays, including clipping and exploded views. CPU picks
  hitting the isolated first cylinder of 5,119 without explosion took
  4.56–4.73 µs instead of 6.58–6.87 µs. Last-part and mixed results
  varied. All 125 background outcomes unchanged; 515 package tests
  passed. Not an end-to-end click or frame-time measurement.
- **CAD-13 — ordered assembly line draws (#219):** each crease or
  wireframe pass now walks the remaining leaves using the same short
  scan and long skip as exploded placements. Compared 49,088 ranges
  on 80 loaded models with 2,123,159 identical line segments. On 20
  IAM and three STEP packets, matched 871,128 ranges and transform
  bit patterns including hidden parts, selection and all four explosion
  layouts. An independent check covered 745,070 generated runs
  (129,209 without lines) and caught six faulty variants.
  - Three paired optimized runs on 5,119 cylinders: preparing wireframe
    ranges took 57–63 µs instead of 239–247 µs when exploded and
    58–63 instead of 169–172 µs with alternating visibility and no
    explosion. These are elapsed times per pass from batches of CPU
    work without GL calls, not file-opening times or frame rates.
    All 125 background loader outcomes held and 559 package tests passed.
- **CAD-13 — Explode slider (#235):** keep one unscaled offset per
  leaf for the current layout. Changing the slider refits the view and
  produces a fresh placement snapshot without sorting the parts again.
  Changing the axis still recomputes spacing. In three paired optimized
  runs on 5,119 cylinders, X updates took 23–24 µs rather than 191–195,
  Y/Z 23–25 rather than 43–47 and radial 23–25 rather than 30–33.
  Switching axes every update did not consistently improve. These are
  CPU layout times, not frame rates or measured desktop latency.
  - Compared 10,616,000 placements on 22 IAM and three STEP packets
    with the prior code. All transform bits, ranges and limits matched.
    Another 12,876,000 generated placements matched, including ties,
    signed zero and subnormal coordinates. Caught eight faulty variants.
    On 648 retained snapshots, 3,888 paired rays gave the same 2,243
    hits and 1,645 misses. Checked 3,852 cancellations. All 125 loader
    outcomes held and 282 Rust and 304 Python package tests passed.
- **CAD-13 — exploded placement traversal (#187):** consume sorted
  placement ranges once per draw pass or pick. Skip short gaps directly
  and binary-search larger ones. The original linear-only trial made
  single-leaf isolation slower. Compared 10,436,948 range, highlight
  and placement outputs and 30,000 picks across three IAMs and two
  STEP assemblies, including hidden leaves, section planes for picking,
  radial and XYZ layouts. In three paired CPU runs, hiding every third
  exploded cylinder reduced mean pick time from 113–128 to 78–85 µs
  for 3,500 placements and from 171–182 to 111–120 µs for 5,119.
  Other masks and smaller models had mixed results; isolated picks
  could cost tens of nanoseconds more. All 125 background loader
  outcomes unchanged. Not GPU, frame-time or file-opening results.
- **CAD-13 — indexed assembly seams (#185):** try the bounded
  position table on indexed meshes too. Require frequent non-adjacent
  repeats in the first 8,192 slots. Counting adjacent matches alone
  made a sorted grid with paired vertices much slower. With the new
  fallback it took 170 vs 168 ms; a grid of unique vertices took
  163 vs 156 ms. The 3,500-, 4,500- and 5,119-placement cylinder
  assemblies fell from 468 to 341, 646 to 472 and 682 to 526 ms.
  Seven paired CPU edge builds per fixture, medians under load, not
  file-opening or frame times. Display lines can reverse direction or
  use another slot at the same seam. Compared exact undirected XYZ
  endpoint pairs across 263,416 visibility, selection and placement
  scopes and 320 synthetic edge sets. All 125 loader outcomes held.
  No graphical verification during recovery.
- **CAD-13 — repeated display positions (#133):** large expanded
  triangle lists reuse the sort buffer to match exact positions.
  Sparse prefixes and excessive collisions revert to sorting. Verified
  3,760 wire and crease sets, eight coincident copies of each of two
  STLs and per-leaf endpoints on five saved meshes. Median CPU edge
  preparation on NX CTC-02 and CATIA FTC-06 fell from 12.1 to 6.4 ms
  and 17.6 to 8.9 ms. Indexed Inventor controls changed little.
  On 1,216,800 unindexed triangles, ordered and shuffled grids took
  367 vs 721 ms and 1,630 vs 2,259 ms; disconnected triangles took
  674 vs 660 ms. Concurrent builds, not frame or open timings.
  All 354 package tests passed. No GUI checks during recovery.
- **CAD-13 — faster display edges (#120):** group large ranges by
  their smaller endpoint ID before sorting incident corners. Small
  leaves keep the original sort. Across five runs on a synthetic
  2,996,352-triangle grid, median CPU edge preparation fell from
  1,722 to 415 ms. This is not file-open time. Checked 3,600 independent
  edge sets and matched per-leaf wire and crease endpoints on CATIA
  FTC-06, Inventor CTC-05 and the nested yaw assembly. Non-GUI checks
  only. The temporary table uses four bytes per vertex slot.
- **CAD-13 — [3D display styles](https://github.com/MarioL-Tech/formatlas/pull/106):**
  match exact display mesh endpoints per occurrence, including across normal
  seams. Outline borders, non-manifold edges and bends over 30°. CAD
  wireframe also shows shallow bends but skips two-face joins within
  0.01° of flat; triangle files retain their diagonals. These are display
  thresholds only. Verified a 4 mm native STEP hole measurement in wireframe,
  both NIST MTC display states, independent repeated placements and sectioned
  print snapshots through a mock portal. No native curve extraction.
- [#41](https://github.com/MarioL-Tech/formatlas/pull/41) includes
  [#39](https://github.com/MarioL-Tech/formatlas/pull/39) and
  [#40](https://github.com/MarioL-Tech/formatlas/pull/40): pinned
  measurements, mesh and DXF measurements, and target highlighting.
- [#42](https://github.com/MarioL-Tech/formatlas/pull/42): experimental
  Fusion part previews, including multiple solids in one product.
- [#43](https://github.com/MarioL-Tech/formatlas/pull/43): INI editing.
- **CAD-01** [#44](https://github.com/MarioL-Tech/formatlas/pull/44):
  one saved FreeCAD shape. Checked a 10 × 20 × 30 mm reference box,
  the final shape of a pocketed body, and refusal of a linked assembly.

### Integration through [#59](https://github.com/MarioL-Tech/formatlas/pull/59)

PRs #45–59 are merged into `main` at `e1243b8`. The integrated build
passed 103 Rust, 20 Python and 23 native tests.

- **CAD-12 — Inventor and native format checks:** the
  [NIST FTC/CTC archive](https://www.nist.gov/document/nist-ftc-ctc-pmi-cad-models)
  yielded 69 native part tests. Three of 11 Inventor files passed the
  preview checks, including CTC-03 and FTC-09 after separating saved
  sheet-metal geometry from feature history. All 11 older SOLIDWORKS
  parts failed solid conversion checks. Strict conversion refused all 14 CATPart
  and 22 Creo files. All 11 NX parts converted but reported unresolved
  delta selection, so their saved model state is uncertain.
- **CAD-12 — SOLIDWORKS multi-body parts:** two previously refused parts
  passed individual solid, volume and placement checks, bringing the
  public sample result to 21/23. Both include a 3,200 mm³ solid; the
  other body is 640 or 1,408 mm³. Incorrect individual bounds or volume
  are rejected even when the total volume matches. A separate assembly
  probe failed at container decoding, before occurrence resolution.
  Keep assembly solid conversion disabled. A CATPart probe with strict rejection disabled
  for diagnosis yielded 35 of 40 faces and no solid. Never use that
  fallback for previews.
- **CAD-12** — [Alibre saved solids](alibre.md). Of 24 Alibre Design
  28.1.1 parts, 23 passed. All 18 accepted parts with separate STEP
  references matched face counts, tight bounds and volumes. Refused the
  loft with unknown geometry records. The ACIS grammar is unverified;
  do not generalize this result to other versions or assemblies.
- **CAD-02** — FreeCAD saved multipart previews. Compared the rotated
  group and both link placement modes against FreeCAD 1.1.1. The visible
  three solids totalled 2,264 mm³; hiding the parent left two at 2,000 mm³.
  Verified selecting and isolating the copy, restoring the tab and refusing
  the broken link. This is a flat list of occurrences, not a live assembly.

- **CAD-03** [#45](https://github.com/MarioL-Tech/formatlas/pull/45):
  one converted Inventor solid. Checked two parts against the decoded
  bodies, including 139 faces in the NIST CTC-01 sample. The earlier
  InventorLoader 1.5.1 probe could not read two major-version 30 files.
  Do not infer general version coverage or `.iam` support.
- **CAD-03 — [Inventor assembly graphics](inventor.md#saved-assembly-mesh).**
  Two of 17 public assemblies opened as interactive saved meshes.
  The box assembly has three placed components; both handle rotations
  and mounting positions agree with the separate parts and assembly
  records. The rear exhaust manifold and its seal also passed. Empty
  graphics, unresolved occurrence joins and more complex engine layouts
  remain blocked. The display is not a live visibility or suppression
  evaluation. No external reference traversal, assembly solids or export.
- **CAD-03 — Inventor insert assemblies.** The clutch bell now opens,
  bringing the public set to three of 17. Both converter versions omitted
  the neutral occurrence tree. All three original AmDc identities
  match their state records, direct insert paths and separate saved
  placements. Verified all four circular mounting rims, 790 decoded
  part points and both gear tooth counts
  against the saved meshes. The flywheel variants have incomplete
  occurrence records; the carburetor's single constraint cannot establish
  eight component identities. Neither is admitted by this check.
- **CAD-03 — Inventor circular patterns.** Six of 17 public assemblies
  open with the three numbered flywheel members. The original AmDc
  pattern identifies every pin, including the seed missing from the
  converter output. The last UFRx record joins an embedded table, not a
  placed part. Verified all nine pin axes against the saved holes, all
  triangle indices and the positions and normals in the viewer mesh.
- **CAD-03 — Inventor indexed seams.** Seven of 17 public assemblies
  now open. The carburetor body draws one 128-triangle mesh twice for
  a texture. Its spring has seven pairs of opposite triangles on two
  flat end cuts. Preserve both sides: the source indices resolve
  their adjacency, while position-only deduplication breaks closure.
  Verified all eight occurrence identities and transforms and matched
  all 28,390 oriented triangles to separate IPT graphics, including
  the spring's coarser display and 17 small normal disagreements across
  three parts. The spring's spline trims and volume do not support
  accurate solid import.
- **CAD-03 — Inventor flywheel factory.** Eight of 17 public assemblies
  open. The extra UFRx entry without a placement links to the grounded
  wheel in three AmRx bill-of-materials records. A second grouped list
  confirms the variant names and the four pin IDs. All five placements
  are present independently in AmGraphics and the saved display. The
  viewer output matches the four-pin member byte for byte (4,910
  triangles, 5,199 vertex slots). No workbook or linked file is opened.
  Other missing placements, nested assemblies and empty scenes still
  block the preview.
- **CAD-03 — Nested Inventor engines (blocked).** The side-exhaust
  two-shoe scene has 36 top-level placements and 55 rendered leaves.
  Composing the saved parent and child matrices in order reproduces
  all 402 draw transforms at display precision. The active Default view
  owns none of the 163 visibility overrides, but this does not establish
  the effective level of detail or inherited visibility. The embedded
  clutch and carburetor contain two and five more placed children than
  the separate assemblies with matching document IDs. Substituting
  those files would omit parts. Of 55 leaves, 34 match separate part
  graphics triangle for triangle. Independent rim and seat checks
  corroborated the library bearings and fasteners. A local prototype
  retained the original winding of isolated coarse folds and reproduced
  139,252 triangles across four subassemblies, with all 417,756 indices
  checked within their occurrences and position error below 0.000005 mm.
  This resolves the prototype's 21 mesh refusals, **not** visibility.
  Both raw selectors say Default, but that view also owns three flags
  on paths 24, 25 and 75, distinct from the typed visibility records.
  The legacy Internals and Externals lists contain 23 and 12 paths.
  Neither the active list nor the effect of those flags is established.
  Keep the prototype out of the reader until controlled saves with
  known visibility and level-of-detail changes resolve both questions.
- **CAD-03 — Additional Inventor assemblies.** Of 35 further public
  samples, three already opened. Two more now open with compact texture
  overlays: the back and handle covers of a fishing reel. Verified all
  11,970 oriented triangles against separate part graphics, all five
  placements and every packed index. The back cover preserves two narrow
  facets that disagree with the saved assembly's smooth normals.
  Rejected 744 altered cases. The original eight of 17 outputs are
  unchanged. None of these five additional previews is a nested assembly.
- **CAD-03 — Nested [WaterWatcher](https://github.com/nkinar/WaterWatcher/tree/7ffcc9825d358225382f1c14b59b87c47c6caf2a)
  remains blocked.** The side clips have 20 direct leaves and 13 under
  the rudder. All 13 match the separate rudder's face and outline buffers.
  The sensor's 66 unpaired edges trace two circular seams with 24 versus
  nine segments, not missing faces: all 214 triangles match the part
  display and both original 0.25 mm circular edges are present. The
  meshes are still not watertight. A nested Default-view reference
  carries a flag on path 1:3 matching the separate rudder's flag on
  path 3; its visibility meaning remains unverified. Three near-identity
  placements and two nut facets also fail the current display checks.
- **CAD-03 — Nested cache checks.** The fishing reel's two unusual
  material passes use different buffer IDs but repeat the same 23
  triangles at each placement. The nested cover bodies match the
  standalone displays, but each bearing housing has 462 rather than
  1,756 triangles, and the sleeve has 198 rather than 1,100. Do not
  substitute the separate assemblies. In WaterWatcher the nested view
  member owns the path flag through its own counted reference list;
  that establishes ownership, not the flag's meaning.
- **CAD-03 — HaptHexa.** The first two of 28 additional Inventor files:
  the two sensor board saves with a Japanese Default view. Matched
  the board and connector to the separate part displays. For both
  adjuster meshes verified all 76 native vertices, 43 face patches
  and 112 trims, including 28 circular arcs. Rejected 906 alterations.
  The earlier 52 outcomes are unchanged. Four nested assemblies were
  initially refused: all 13 child placements in each match the separate servo
  exactly and parent × child reproduces every nested draw transform,
  but some paths have two render nodes and different draw counts
  between saves. Only the mirrored yaw layout below has since passed.
- **CAD-03 — [Mirrored yaw unit](inventor.md#saved-assembly-mesh)
  (nested saved display, #109).** All 20,982
  oriented triangles from 85 face and outline draws matched eight
  separate part displays after expanding the repeated spacers. The
  nested servo's 479,080 mesh-buffer bytes match its standalone cache.
  Its view lists 13 appearance overrides, one for each child, not 13
  bodies. The first child has two solids: node keys 2 and 26 agree
  with both the part's body wrappers and the standalone servo's AmRx
  records. Omitting the second solid still passes a path-only check.
  The parent AmRx entry lists **zero** child bodies, but the parent's
  AmDc records provide a separate roster. The 16 records of type
  `6d9773e2` join to `553a6b21` occurrences by path and document IDs.
  All 16 path/body pairs match the saved scene, with box coordinates
  within 0.000001 mm. The final 104 bytes of each of the 14 nested
  records match the standalone servo. Withholding, duplicating, rekeying
  or changing a box failed all 120 controls across these two saves.
  The unequal LWUFRx identifiers coexist in the same saves. Compared
  all seven tagged pairs in the parent, standalone servo and eight
  separately obtained parts against the corresponding UFRxDoc tails.
  The direct UFRx occurrences use the second values, while AmDc and
  AmRx part records use the first at 88 and 154. Neither half alone
  selects a revision. The sole active Japanese Default view has 32
  records, including a group owning exactly the 13 styles and path
  identities from the standalone servo. No additional visibility
  records or LOD choices. Verify the whole roster, composed world
  placements and stored draws in the parent; never open stored paths.
  The assembled and exploded views preserve 15 selectable leaves
  across 16 body records. Verified group and child isolation, separate
  spacers and tab restoration in the packaged viewer. 17 of 80 IAMs
  now open; the other 79 outcomes are unchanged.
- **CAD-03 — Alternate mirrored yaw unit (offline, case 44).** Like
  case 43 it displays 16 nodes on 15 leaf paths. Both AmRx group
  records list zero child bodies. Unlike case 43, case 44 has no
  AmDc path or body records of the checked types. The 14 design-view
  paths are not a body list.
  - The two direct parts share 184,928 bytes of mesh data between
    saves, despite differences in six of seven cache identifier pairs
    on each. All 17 differing whole link substitutions into case 43
    failed, as did all seven combinations of switching the scene,
    Meta and LWUFRx streams.
  - Matched all 26 child and source links, 13 local transforms and 14
    meshes to the respective standalone servos (49 and 50). Crossing
    the saves still matched every source link and every body box
    within 1e−14 cm, but only four meshes. Case 44 starts with the
    alternate servo's 399,568 mesh bytes. All 43 draws agree with
    the saved placements. On path 1:13, two exact classifiers found
    the same seven transverse intersections in the 346-triangle
    fastener before and after packing in the full yaw assembly.
    No such crossings in case 43's 1,944-triangle fastener. Keep
    case 44 refused; never substitute the other servo.
- **CAD-03 — HaptHexa battery lid (#125).** The three
  occurrences each have one AmRx and one AmDc body, but the bodies
  contain one, two and four disconnected closed shells respectively.
  Matched all 3,040, 1,248 and 896 oriented triangles to separate
  public IPT saves (125, 46 and 24 keyed faces), including the exact
  packed positions. The viewer opens only the assembly. Checked its
  single design view, ten planes, seven retained projected references,
  first identity draw, unused normal variants and all seven shells.
  Verified all three isolation ranges and 399 picks without a GUI;
  18 of 80 IAMs now open, the other 79 results unchanged.
- **CAD-03 — HaptHexa load-cell contact (#162).** Six independent
  placements, including three copies of one screw. All 6,292 oriented
  triangles matched the packed positions from four separate public
  IPT graphics sets after placement. Cache field 31 differed for the
  standalone sensor: the comparison does not establish revision identity.
  The viewer uses only the saved IAM. Checked the Default view, six
  body boxes, one flush, two coincident axes, four inserts and one
  retained projection. Rejected 3,291 field, box and cache changes,
  140 view edits and 92 scene edits. 19 of 80 IAMs opened; only this
  outcome changed. No live desktop check.
- **CAD-03 — HaptHexa femur (#163).** The 42 placements
  match the variable-length Meta records. Two patterns each hold eight
  pairs 42 mm apart. A single 45° step per pattern mapped each pair
  of frames to the next, including closure, within 2e−14 cm on origin
  and unit probes. Checked the Default view, 42 body and placement
  links, 16 two-member graphics groups, 17 geometric constraints and
  one retained projection. The reader consumed all 310,220 buffer
  bytes including the surfaces after a repeated texture draw. Verified
  all 15,542 packed vertices, 14,744 triangles, 42 isolation/restore
  cycles and 1,137 picks without a GUI. Four public part displays
  matched 5,872 triangles exactly. The three fastener prototypes have
  coarser assembly meshes: all 708 triangles fit the 55 original face
  carriers and keyed boxes, using normals to distinguish end disks
  from cone rims. The viewer does not read the standalone files.
  Rejected all 861 pairwise slot swaps, 8,000 Meta byte changes,
  1,820 pattern-related changes, 108 constraint changes, 728 cache,
  prototype and flag changes, 152 view changes and 359 scene changes.
  All 511 partial final sectors refused after a one-byte truncation
  had returned an identical preview. Only this IAM changed; 20 of
  80 opened.
- **CAD-03 — Inventor winding handle (shipped, [#220](https://github.com/MarioL-Tech/formatlas/pull/220)).**
  The arm, two spindles and two grips open as five selectable parts.
  Checked the Default view, sparse occurrence and reference IDs, three
  prototype identities, saved poses, rotated bounds, four inserts and
  eight circular rims. Four duplicate material draws add no geometry.
  Independent decoding of the saved buffers matched 49,800 indices and
  all 10,292 placed vertices within 0.000002 mm. Each grip retains one
  narrow facet that disagrees with a smooth normal. No transverse
  interior crossing was found within any of the five placed meshes.
  These are display triangles, not a source for dimensions.

  On the same 80 IAMs, 21 now open, the previous 20 packets match
  byte for byte and 59 remain refused. Checked both filename cases,
  component ranges, three inventory snapshots per success, and 150
  isolate/restore cycles across 31 nonempty winding-handle masks.
  Rejected 3,870 changes to saved records, placements, draws and rims,
  plus 1,069 catalog and occurrence changes, including changes with
  recomputed record hashes. Renaming two unshared mesh IDs left the
  packet unchanged. All 125 broader loader results and the offline
  package checks (269 Rust, 294 Python) passed. No desktop test.
- **CAD-03 — HaptHexa three-part save, roster case 37 (blocked).**
  The two point copies without connector mappings (constraints 24
  and 26) land on the corresponding X axes within 0.000000000001 mm.
  None of the 18 reported constraints, including ten projections,
  names occurrence 5 in its side paths. A 25-byte Default-view member
  of type `320598d9` is also unexplained. Neither the point check nor
  the placement symmetry between occurrences 2 and 5 resolves the view.
  - All 15 draws matched their Meta placements. The three individual
    meshes passed the single-shell checks (4,570 triangles). But on
    occurrence 1, **209 distinct surface positions** (331 slots, 453
    of 1,390 triangles) extend beyond the AmDc body's upper Y limit
    by up to 4.638 mm. An independent index-buffer walk confirmed
    those counts. Neither other occurrence had an outlying position.
    The scene boxes agree with AmRx to float precision apart from
    near-zero roundoff. For each of the three occurrences the AmRx
    identifier fields at 30, 46 and 62 match its cache link; none of
    the corresponding three AmDc body identifiers occur in the
    LWUFRx stream. Do not select one roster over the other.
- **CAD-03 — HaptHexa single leg (IAM 52, offline, blocked).**
  The three top-level occurrences are coxa 1, tibia 3 and femur 9.
  Their 36, 34 and 42 local child transforms matched the separate
  assembly saves. For the 125 body nodes with three wrappers, composing
  Meta placements reproduced both binary32 matrix copies on all 350
  draws. Adding the four products left to right matched; Python 3.13
  `sum` differed near zero on all 102 femur draws. This comparison
  excludes a separate two-wrapper node at 3:63.
  - AmDc also lists 32 one-level paths 10–41 absent from Meta and
    the cache links. Their origins match the **local**, not placed,
    femur fasteners 9:11–9:42 in a different order. Maximum separation
    was below 5e−13 mm; all 992 other pairings were over 6.1 mm apart.
    All 32 body tails match, and the same 302-byte cache record occurs
    on another 16 coxa placements. These are not unique identities.
  - Only 24 full transforms agree. Rows 20–27 differ by about 90.93°
    around local Z. The shared 234-triangle fastener is not rotationally
    invariant: at three heights the six socket corners were about
    0.116 mm from the other section outline after that rotation.
    Direct 3D placement confirmed the discrepancy. Do not relabel or
    discard paths by nearest origin, or substitute a standalone assembly.
    The packaged leg, coxa and tibia remained refused; the standalone
    femur preview was byte-identical.
- **CAD-03 — 2021 HaptHexa coxa and tibia (blocked).** In each,
  three render nodes labelled zero contain unindexed 20 mm lines
  through the origin along Z, Y and X. Coxa has 44 matching AmRx
  and render body IDs including nine on occurrence 12. Variable-length
  names follow each body's bounds. Sixteen pattern members lack
  corresponding AmDc path/body records. Tibia has two AmDc paths
  outside the roster and seven missing top-level paths. Both also
  report unresolved parameter graphs. Neither layout was enabled.
  - **Coxa fastener conflict:** all 44 OGS boxes match AmRx rounded
    to binary32. The 16 pattern members also have matching occurrence
    bounds via AmDc record type `3b2b07cb`, but these are not body
    lists. In eight *other* placements (19, 20, 22–25, 28, 29),
    UFRx, LWUFRx and AmRx identify reference 13. The AmDc path and
    body instead carry reference 15's identifiers and the entire
    104-byte body tail matches the shorter pattern fastener. Local
    minimum Z is −6 mm versus −4 mm. The two references share a
    display name and document ID, not a database ID. Do not merge
    them or use an occurrence box to override the conflicting roster.
    The four native parameters absent from the projected list are
    `sa_0` through `sa_3`; their effect remains unverified.
- **CAD-03 — HaptHexa Tibia (nested, blocked).** Both standalone sensor
  boards match all five LWUFRx records and four local placements under
  occurrence 31. Only the 56,840-byte board mesh appears byte-for-byte
  in the parent, not the 75,608-byte variant. All 14 servo link records
  also match at occurrence 16, yet the first body at 16:13 has two
  draws instead of four. Parent × child reproduced every nested draw
  matrix. Both subassemblies list zero child bodies in AmRx; the scene
  has 30 nodes for 28 leaf paths. AmDc has 31 body records, including
  an unmatched entry at 16:2. Records at 16:2 and 16:13 have unequal
  body fields (19 and 18). Even matching every cache link cannot
  justify loading or substituting an external assembly.
- **CAD-03 — repeated unmatched servo body:** compared 31 placements
  across eight HaptHexa saves, including the standalone servo. All
  16 AmDc body tails (104 bytes each) match by relative occurrence
  and ID pair. Every scene has 15 nodes, missing body 19 on child 2
  but including body 19 on child 13. Both AmRx entries in the standalone
  save have the same 19/18 pair as AmDc; the following values differ
  (42 versus 34). The unequal IDs alone therefore cannot decide which
  bodies to display. Nine placements also have expanded node boxes
  with unchanged centers.
- **CAD-03 — Inventor servo box transforms:** applying the absolute
  rotation to local half-extents and its absolute transpose to the
  resulting world half-extents explains all 465 node boxes after
  binary32 rounding (maximum residual below 1e-13 cm). Use parent-first
  Meta placements: both matrix copies in each of 2,507 draw records
  across the eight documents agree with those transforms to within
  1e-10 after binary32 rounding. In one save, 30 of 75 full AmDc
  transforms checked disagree with Meta. Do not select a placement
  just because it reproduces the graphics.
- **CAD-03 — surface bodies, still blocked:** independently checked the
  original X430 cover and M3×6 screw IPTs at HaptHexa revision
  `f3c2eb3ed8b34da0b37aa20f55f0ef3abed68e67`. Both have a
  `Surface Bodies` entry referencing the result set at node 19, named
  `Srf1`. The two sets of secondary graphics bounds match the respective
  AmRx boxes exactly, including the omitted cover surface. The cover
  has 23 and 126 graphics records in those groups, the screw one and
  two. PmDc result-set flags differ by 0x4000, while the assembly
  values 42 and 34 differ by 8. Two correlated examples do not prove
  effective visibility or authorize dropping a body. No runtime IPT
  lookup or change to assembly admission.
- **CAD-03 — Standalone mirrored servo.** A third HaptHexa save
  opens. Matched 14 body IDs and boxes at 13 placements, 77 draws
  and every emitted vertex and index. All 17,454 oriented triangles
  match six separate part displays, including eight spacer instances.
  The first two placements agree in Meta, AmGraphics and AmRx; the
  exact identity in their draws shifts no vertex by more than
  1e-14 mm. All 79 other assembly results are unchanged. Another
  mirrored save uses 300 instead of 1,026 triangles per spacer and
  different placements and styles. Two of its 346 fastener triangles
  disagree with saved normals. Keep it and the nested parents disabled.
  - **Alternate servo (offline, after #192):** the 14 AmDc body boxes
    and IDs match the scene. The first style/path pair is numbered
    34/35 and names grey. The remaining styles are 9–20 and their
    paths 22–33. In a separate diagnostic these records and the
    137/145/153-byte AmGraphics layouts gave all 13 AmRx placement
    joins. Rejected 904 style/path and 716 encoded pose byte edits.
    The first 13 body validations passed, then the fastener failed.
  - Its 1,038 directed sides pair exactly. Facets 223 and 224
    (zero-based) cover 95 ppm of this part's mesh area but oppose all
    three saved normals. At their shared slot 189, the only other
    incident facet has cosine 0.045, far short of the independent
    0.9 support test. A coincident slot has a different normal.
    All 71 slots of the index-connected patch match positions and
    outward normals on a 6.9 mm sphere from a separate screw IPT
    within 0.00000025 mm. All 852 signed component edits failed.
    Two well-supported slots independently reproduce that radius
    within 0.0000002 mm. This explains the smooth normals, not
    the folded triangles or external revision. No reader change.
  - **Confirmed self-intersection:** the alternate fastener has seven
    transversely intersecting triangle pairs. Exact plane intervals
    and independent segment/triangle tests agree on all endpoints.
    Five pairs share no vertex; two share one but cross beyond it.
    Their intersections form one 0.712292 mm chain between the
    positions of slots 187 and 190. Five involve facet 222 and
    facets 292–296, all of which agree with their normals. The issue
    therefore extends beyond the two reversed facets. A diagnostic
    bypassing the fastener refusal reproduced the same seven pairs
    after placement and binary32 packing. The supported servo's
    1,944-triangle fastener had none. Checked 168 translated
    disjoint controls. Do not flip, weld or omit these facets.
- **CAD-04** [#46](https://github.com/MarioL-Tech/formatlas/pull/46):
  a single final SolidCraft body from selected 0.44.1 and 0.61.0 caches.
  Three of 17 cases rendered with expected volumes. Changed documents,
  corrupt payloads and absent caches were refused. Includes #45 and #42.
- **CAD-06** [#47](https://github.com/MarioL-Tech/formatlas/pull/47):
  static GLB and embedded glTF meshes. The 24-triangle scene matched
  Blender's placed bounds (7 × 8 × 9 m in viewer axes). Both Khronos
  box samples measured 1 × 1 × 1 m. External buffers are not opened.
- **CAD-07** [#48](https://github.com/MarioL-Tech/formatlas/pull/48):
  frozen block and hidden face visibility in DXF model space. Compared
  the desktop rendering and SVG export against visible and hidden controls.
- **CAD-07** [#49](https://github.com/MarioL-Tech/formatlas/pull/49):
  read-only DXF paper sheets. A 200 × 100 mm sheet with asymmetric margins
  and a plot offset matched all four rotations using paper limits, not
  fitted ink. Verified viewport-frozen layers, paper-only drawings,
  model pin retention and refusal of unsupported projections.
- **CAD-08** [#50](https://github.com/MarioL-Tech/formatlas/pull/50):
  saved SOLIDWORKS part preview. Of 23 public examples, 19 matched
  original-body volumes and tight bounds. Two multi-body parts and two
  older versions were refused. No assemblies, drawings or measurements.
- [#51](https://github.com/MarioL-Tech/formatlas/pull/51): follow saved
  DOCX REF and PAGEREF links to local bookmarks without evaluating fields.
- **CAD-09** [#52](https://github.com/MarioL-Tech/formatlas/pull/52):
  center distance. The two-hole plate measured 10 mm in STEP and IGES,
  10 source units in BREP. Top and bottom rims and wall sections at
  different depths gave the same spacing.
- **CAD-09** [#53](https://github.com/MarioL-Tech/formatlas/pull/53):
  local thickness along the inward normal. Independent FreeCAD sections
  confirmed 6 mm on an obliquely viewed box, 3 mm to a bore and
  3.464102 mm on a 30° slope. Not a global minimum thickness search.
- **CAD-09** [#54](https://github.com/MarioL-Tech/formatlas/pull/54):
  face area and single-solid area and volume. Analytic checks covered
  a box, sphere, through holes, internal cavity and transformed parts.
  Open surface sets allow face area but not volume or wall thickness.
- **CAD-10/11** — STEP component tree and visibility. Checked every
  placed corner and all four leaf ranges in the nested assembly, including
  from cache. Hiding or isolating occurrences filters rendering, native
  picks, measurements and printing. Two faces on different blocks measured
  √13 mm. A mock print of an isolated block omitted the selection color.
  The broken link, an OCCT multi-file assembly and a saved invisible block
  were refused. File tracing found no access to the linked block.
  Four Alibre exports produced trees. Three IronCAD exports had STEP
  solid-angle unit errors and opened as surfaces without component controls.
- **CAD viewer** — movable X/Y/Z cutaways and direct STEP part selection.
  Checked a drilled block, plane motion, flipping, restoring the midpoint,
  tab switching and a mock print. This is display clipping, not a capped
  solid section. Measurements pause to avoid selecting cut-away faces.
  Picking repeated occurrences in the model revealed the matching tree
  row, expanded its parents and skipped hidden and clipped geometry.
  Measurement clicks continued to use the original CAD helper.

### Saved assembly inspection

- **CAD-12 — [SOLIDWORKS parts list](solidworks.md#saved-assembly-structure)
  (#110).** Structure → Parts counts each saved part model across the
  expanded tree. An independent XML walk and bottom-up count agreed on
  24 assemblies: 375 tree rows, 350 part references in 122 groups and
  seven suppressed copies. Verified the 4,096-row limit, two identical
  pin names under different axles, copy selection in 3D, a hidden NIST
  fastener and a suppressed reference in a Structure-only file. These
  are saved counts, not a resolved BOM or a new 3D format.
- **CAD-12 — saved tree navigation (#164):** Prev and Next cycle through
  direct search and status matches in Structure → Tree, including files
  without 3D. Checked 12,290 jumps in 24 saved inventories, including
  1,800 from context-only parents. Folds and CSV snapshots survived.
  The shared navigation also passed 147,819 jumps in 3D component trees
  and both directions across 8,142,136 generated row visits. These are
  non-graphical checks; live scrolling and narrow layouts remain open.
- **CAD-12 — SOLIDWORKS branch details (#161):** Structure → Tree
  follows the selected occurrence's parent and reports full saved
  part totals for a subassembly, including inherited hidden and
  suppressed counts. Compared all 375 paths and 25 branches against
  depth walks in 24 saved inventories, with 408 parent reveals and
  unchanged CSV bytes. A forward stack independently checked 132,420
  synthetic branches, including identical names and overlapping flags.
  Button interaction and narrow layout still need graphical acceptance.
- **CAD-12 — SOLIDWORKS saved tree CSV (#166):** Files → Export saved
  tree preserves expanded occurrence order and joins each part to its
  group in the same tab's Parts CSV. Compared all 14 columns with an
  independent XML traversal of 24 inventories: 375 rows, 194 parent
  links, 350 part rows and 122 groups. Checked empty search results,
  folded rows, duplicate requests, no replacement and unchanged inputs.
  A 4,096-row repeated-name tree retained 2,050 part links and 1,024
  direct exclusions. These are saved references, not 3D visibility.
  All 414 package tests and 110 loader jobs passed. Dialog interaction
  still needs graphical verification.
- **CAD-12 — SOLIDWORKS saved flag sources (#218):** Structure → Tree
  identifies the exact row that passes down a Hidden or Suppressed
  flag. The saved tree CSV appends both row numbers; a direct flag
  points to the occurrence itself. Checked all 16 columns and detail
  labels against XML. The 24 saved inventories had 375 rows but only
  direct flags. Another 20 generated inventories covered 33,510 rows,
  including 38,368 inherited flags and 18,602 rows with different
  sources for the two flags. The previous 14 columns were byte-identical.
  All 125 background loader results held. Package: 268 Rust and 290
  Python tests. No window or dialog check during desktop recovery.
- **CAD-12 — SOLIDWORKS saved flag overlap (#223):** Structure → Tree
  and Parts show counts for **Both** and **Neither** when a part is
  hidden or suppressed. The Parts CSV appends both counts. Inherited
  flags from different ancestors can apply to the same copy. Neither
  flag being set is not proof of 3D visibility.
  - Compared 25 branches and 122 groups in 24 saved inventories with
    independent XML walks. Of 350 part references, seven had both flags
    and 342 had neither. Another 20 generated inventories covered 15,372
    branches and 18,138 parts, including 14,888 with both flags.
    The first ten Parts columns and the complete saved tree CSV matched
    the previous writer byte for byte.
  - Checked 393,216 branch and group totals across all 65,536 flag
    assignments on two repeated subassemblies with same-label part
    definitions. Detected six faulty variants. All 125 background
    loader results held. Package: 271 Rust and 297 Python tests passed.
    Live layout and export dialogs still await desktop recovery.
- **CAD-12 — SOLIDWORKS display-state menu (#237):** **3D mesh**
  shows how many parts each saved state will display. For the selected
  Structure row it also reports whether the copy will be shown, or
  how many parts in that branch will be visible. NIST Rev-D shows
  36 or 10 parts despite no Hidden flags. Reading its visibility
  columns in row order instead of matching IDs mislabels 20 copies.
  - Compared 115 labels with independently read XML across eight
    states in seven assemblies. Checked applied visibility, selection
    on return to Structure and both saved CSVs. On the nested car,
    checked 13,299 row selections across all 1,023 nonempty synthetic
    masks; its actual saved state shows all ten parts.
  - All 125 background loader outcomes held. Package: 284 Rust and
    306 Python tests. No new layout. Menu rendering and scrolling
    still await desktop recovery.
- **CAD-12 — SOLIDWORKS Parts CSV (#117):** Files → Export writes the
  full saved list, even from a filtered view. Reopened 24 exports in
  the CSV parser and verified byte-identical serialization. Compared
  all 122 groups and 350 occurrences with independent XML traversal.
  Hidden and suppressed counts include inherited flags. Direct exclusions
  do not apply a parent policy. Resolved part numbers, manufacturing
  quantities and current external properties remain unverified.
- **CAD-12 — [SOLIDWORKS assembly structure](solidworks.md#saved-assembly-structure):**
  read the indexed component XML and optional PNG. Independently
  checked 36 occurrences in the NIST MTC assembly and a subassembly
  containing one part in a second file. These are saved references,
  not resolved solids.
- **CAD-12 — [SOLIDWORKS saved graphics](solidworks.md#saved-assembly-mesh):**
  all 1,131 compact face tables in the version-9000 MTC assembly matched
  its eight standalone parts byte for byte. Independently placed those
  meshes using XML and checked all 436,251 triangles and 617,027 vertices.
  The two named states show 36 and 10 occurrences (436,251 and 138,021
  triangles), although no reference is flagged hidden. Use explicit state
  selection, not an inferred default. No measurements on display meshes.
- **CAD-12 — nested SOLIDWORKS saved graphics:** matched all 600 faces
  in a version-17000 display list to the separate tessellation stream.
  Both embedded documents match the outer assembly. Independently checked
  10,106 vertex slots and 6,918 triangles. A 10 nm endpoint comparison
  closed 80 otherwise unmatched edges without moving vertices; 100 nm
  collapsed six triangles. Eleven tiny triangles on one face disagree
  with at least one saved normal. Keep the saved winding: flipping individual
  facets breaks edge pairing. The embedded part's strict solid conversion
  still fails; the display preview neither reconstructs nor measures it.
- **CAD-12 — SOLIDWORKS occurrence selection:** the 3D tree keeps the
  root, subassembly and part separate even when they share one triangle
  range. Structure and 3D selections follow occurrence order, not file
  names, display-state columns or shared mesh ranges. Saved visibility
  applies to leaves only. The nested sample's packed geometry is
  byte-identical; this does not add new placement or file layouts.
- **CAD-12 — SOLIDWORKS 11000 flat assemblies:** the
  [ROS exporter examples](https://github.com/ros/solidworks_urdf_exporter/tree/882169e28952f0d17c87d7eab98826454421aabf/examples)
  include a four-occurrence arm (3,406 triangles) and a five-occurrence
  vehicle (1,620). All 61 saved face tables matched the five standalone
  parts byte for byte. Independently placed every triangle in XML order;
  every index and both scales matched. The vehicle's root radius matches
  the furthest placed part-box corner, not the assembly half-diagonal.
  Both examples have one all-visible state. Refused 711 altered inputs,
  including mismatched stamps, transforms and face keys. Other examples
  use older compound containers or different configuration and nesting
  layouts. No mate solving, reference traversal or solid reconstruction.

### NX saved graphics and Creo

- **CAD-12 — Creo saved pictures (#115):** selected Creo 4 and 10
  parts open with the main 256 × 256 thumbnail and up to 16 saved
  300 × 300 views. Each picture keeps its own pan and zoom. This is
  a static gallery, not 3D geometry, dimensions or readable PMI.
  Follow both UGC directories and validate the sections and checksums.
  In 22 NIST parts, independently matched all 104 image offsets, lengths
  and dimensions. Rejected 312 damaged payloads. Numbered saves work
  without renaming; plain `.prt` still distinguishes NX from Creo.
- **Creo 6 and 9 indexed pictures (#190):** added matching revision and
  banner pairs 1934/6.0 and 2063/9.0. Across 14 public parts, plain
  and numbered background jobs returned the same nonconstant 256 × 256
  pixels for three fan parts and seven bars, and matching refusals for
  four compressed pictures. Independently matched the ten indexed JPEG
  payloads byte for byte; rejected 100 mutations and 60 truncation or
  trailing-data controls. The package passed 240 Rust and 273 Python
  tests. These are static images, not new 3D support or a GUI test.
  - Offline only: gzip and an independent Unix compress decoder agreed
    on all four type-12 main pictures and their declared expanded sizes.
    Checksums cover the stored bytes. The three mode-1 fan JPEGs have
    multiple colors, but the mode-2 bar JPEG decodes to one solid color.
    Successful decompression alone would not ensure a useful preview.
    This says nothing about the separate `DispDataTable` stream.
- **CAD-12 — Creo gallery file jobs (#225, tests only):** mixed-case
  numbered and plain parts must return the main picture first, even
  when stored second. A wrong-size or undecodable saved view with valid
  checksums must fail the whole job. Removing the exact size check in
  a disposable build failed the new test but not the four older ones.
  - Across 36 sources each naming form yielded 32 galleries and four
    compressed-picture refusals. Both paths returned identical pixels
    for 32 main pictures and 82 saved views. Against Pillow the largest
    absolute channel difference was 9/255, with mean below 0.112 per
    image and channel. Reducing the height of each JPEG by one failed
    all 228 jobs with stale checksums and all 228 after recalculating
    both checksums. All 125 broader loader outcomes held. Package:
    273 Rust and 297 Python tests passed. No desktop or 3D test.
- **CAD-12 — Creo 6 compressed main pictures (#232):** the three
  previously refused fan parts now open as 256 × 256 saved pictures.
  The file job returned 35 galleries from 36 sources for both plain
  and numbered names. All 114 previously supported images retained
  identical RGB bytes. The distinct Creo 9 mode-2 bar remains refused.
  This does not decode `DispDataTable` or provide 3D geometry.
  - Only revision 1934, type 12, mode 1 on `THMB_IMG_MAIN` can use
    the non-block Unix compress reader. Check stored checksums, bound
    both lengths at 512 KiB, require zero padding, exact expansion
    and no extra bytes. Independent re-encoding reproduced the three
    original streams. Compared 239 generated streams through dictionary
    saturation and rejected all 24,140 strict prefixes of the four
    compressed sources at their original expanded lengths.
  - Wrong JPEG heights failed 234 file jobs with stale checksums and
    234 after recalculation. Another 332 damaged cases with valid
    checksums failed. All 125 broader loader outcomes held. Package:
    278 Rust and 304 Python tests passed. No desktop test.
- **CAD-12 — solid import still blocked:** cadmpeg 0.7.13 admitted
  417 of 651 candidate faces on Creo 10 CTC-02, up from 382. All 22
  parts still report incomplete geometry. Both gzip and a separate LZW
  reader rejected each `DispDataTable` within the first three codes;
  both expanded all 44 neighboring primitive and persistence sections.
  NX still reports unresolved changes on all 11 parts. No converter
  upgrade: all 11 NX tessellation and DisplayJT comparisons against
  0.7.12 were unchanged.
- **CAD-12 — [NX part display](nx.md):** four of 11 NIST NX 1980 parts
  have a verified single-shape DisplayJT scene. CTC-01 and CTC-03
  match 139 display groups each, all 250 and 270 partition vertices,
  and respectively 2,987 and 3,354 stored triangles. Their Euler
  characteristics (−18 and −32) match before and after packing. The maximum packed
  position error was below 0.000016 mm. The three-node scene is checked
  separately from FastLoad and from cached Parasolid bodies. FTC-11
  declares 7,219 polygons but yields only 6,841 rendered triangles and
  remains unsupported. No NX solid import.
- **CAD-12 — NX CTC-05:** four short intervals (about 0.000047 to
  0.000069 mm) arise only when comparing staggered splits. The shortest
  stored triangle edge is over 0.003 mm. Matched all 7,707 triangles,
  23,121 corners, 156 groups and 249 partition vertices. The packed
  mesh has 4,112 distinct positions after seam comparison and Euler
  characteristic −18, matching the partition. No source facets changed.
  Partition edges 1861 and 1846 each join the torus to a cylinder
  with opposite edge uses. The two solid orientation warnings refer
  to other faces. Some cylinder display samples depart from their
  carrier by 0.159 mm: use the mesh for viewing only.
- **CAD-12 — NX CTC-02:** verified all 23,728 triangles, 487 display
  groups and 728 partition vertices without using the 14 preceding
  cached bodies. Scaling in binary fractions of a metre eliminated
  the 18 unmatched packed segments without widening the seam tolerance.
  Packed Euler −20 matches the partition; maximum position error
  0.000017 mm. All twelve narrow end triangles belong to six inward
  cylinders. Their complete patches match the original radii, radial
  normals and all 24 trim vertices. The wide area sum differs from
  the scene by 15.7 ppm; single-precision accumulation in face order
  agrees within 0.193 ppm, and within 1 ppm on five control shapes.
  This corroborates the saved area, not the exact exporter algorithm.
- **CAD-12 — cadmpeg 0.7.17, offline experiment only:** all 22
  NIST Creo reports still have incomplete topology. Creo 10 CTC-02
  went from 417/651 to 511/656 admitted faces; CTC-03 regressed from
  97/144 to 69/144. No new Creo 3D result. All 11 NX conversions now
  write a STEP solid, but eight include extra geometric sets. The
  normal solid-only helper rejects those eight. Of the three others,
  CTC-01 misses saved volume by 47 ppm, and CTC-05 and FTC-11 lack
  measured volumes. Do not equate conversion with support.
  Checking only the solid in a separate diagnostic passed the
  existing volume, area, surface and bounds checks on all 916 faces
  of CTC-03, CTC-04, FTC-08 and FTC-09. Still need proof that the
  additional carriers can be excluded and that the partition is
  the sole current product. Keep the production pin unchanged.
- **CAD-12 — NX face rosters (offline, not a new reader):**
  compared two separately stored UG_PART lists associated with
  DisplayJT and FastLoad keys. Across ten NIST parts (all except
  FTC-06), each of 11 candidate display lists matched exactly one
  FastLoad face set after excluding value 1. The other sets were
  disjoint. Checked 2,300 distinct entries within their respective
  lists. Switching each of 2,338 decoded slots between a face and
  the placeholder failed the independent count or set comparison.
  - On eight single-document controls, positions containing 1
    exactly matched unused group numbers, including all 20 gaps in
    FTC-08, slots 25 and 126 in FTC-09 and trailing slot 42 in FTC-11.
    FTC-10 has no gaps but still has a triangle count mismatch.
  - On CTC-03 and FTC-08/09/11, matched groups independently by
    native endpoints (and carrier distance for two ambiguous groups).
    All 553 surface kinds agreed with the corresponding object record
    codes 0x16–0x1a (plane, cylinder, cone, sphere, torus). This does
    not resolve off-surface samples or validate the polygon count.
  - CTC-04 has separate 405-face and single-plane sets. The latter
    shares ID 1460911 with the FastLoad list for key 1460913. The
    display lists occur two index slots later than a direct key
    lookup predicts here. The offset convention and effective
    visibility remain unresolved. Do not discard the second display
    or load FastLoad as a substitute.
- **CAD-12 — NX face owner references (offline):** the reference after
  the face kind in the `93 8c` records agrees with a separate reference
  after `c4 01 6a a1` in each of 32 FastLoad lists across the same ten
  parts. With zero-based object-table positions, 2,254 face references
  use a two-byte big-endian value minus 0x8000; 128 use the face
  position plus one byte minus 64. The latter bias also follows
  independently from the absolute FastLoad references in FTC-07
  through FTC-11. All 37,088 single-bit changes to the decoded fields
  failed the join. Scanning for lists by membership rather than
  assuming a slot shift, all 11 display lists end with the same owner
  reference as their respective faces.
  - Compared against the 0.7.17 RMFastLoad physical table in CTC-03/04
    and FTC-08/09/11. For the six matching lists, the owner ID, FastLoad
    key and face IDs each occur once (971 checks); none of the 69
    corresponding IDs from the other twelve lists occur. In particular
    **both** CTC-04 owners (34949 and 1460910) are present, including
    the separate disk's face 1460911 and FastLoad key 1460913.
    Membership cannot justify dropping the disk. This checks stored
    relationships, not scene precedence, polygon counts or area.
- **CAD-12 — NX closed intersection winding (#240):** all eight
  closed CTC-02 guides and their displayed loops turned once in the
  same direction in the guide's largest coordinate-plane projection.
  An independent rational crossing count agreed. Reversing the guide
  alone, reversing it with all four parameter-space records, swapping
  just the two use directions or doubling the turn now fails on each
  guide. Reversing guide, parameter records and uses together preserved
  each preview.
  - Across 1,880 steps in each of the raw and packed graphs, rejected
    1,848 adjacent display swaps and 296 guide swaps per graph. All
    1,864 single interior display omissions per graph still passed the
    isolated order check. Removing a middle pole and corresponding
    knots from all five records still returned the original packet on
    each guide. This checks winding, not completeness or trim distance.
  - 1,512 generated cases passed before and after packing. Four NIST
    previews were byte-identical, seven refusals and 125 broader loader
    outcomes held. Package: 284 Rust and 309 Python tests. No new layout,
    native measurements or desktop test.
- **CAD-12 — NX intersection guides (#239):** cross-check all 50
  degree-one guides against their two owning face supports. The 38
  full guides matched 76 attached parameter-space curves. On the 12
  clipped guides in CTC-02 the corners can be 0.182373 mm off the
  guide chord. Both corners still lie on both perpendicular cylinders.
  Projection by squared distances reproduced all 24 stored limits
  within 5e−14 mm along the chord. Never replace the intersection by
  the chord or require a clipped corner to equal the unused guide end.
  - Independent cylinder coordinates matched 156 guide points. Rejected
    624 angle or height changes, including 432 changing both copies.
    A full-turn phase shift preserved each point. Rejected 24 repeated
    cylinders even when their parameter-space curves were also copied.
    Twelve decoded alterations to support, limits, attached curve or
    cylinder radius that returned the old packet now fail the reader.
  - In both seam graphs checked 702 directed steps along 42 open
    intersections. All 566 adjacent interior swaps per graph failed;
    advancing sideways detours can still pass. The eight closed
    intersections have no chord direction. Their 1,880 directed
    steps per graph had connectivity checks only until #240.
  - Four NIST previews stayed byte-identical and seven refusals held.
    All 24 earlier triangle reassignments failed, 16 storage reorders
    retained the same packets, and 125 broader loader outcomes held.
    Package: 284 Rust and 308 Python tests. No new layout, desktop
    check, exact trim guarantee or measurements.
  - Follow-up on CTC-02: reversing any of the eight closed guides,
    alone or along with all four parameter-space records and knot
    intervals, still returned the same preview. Two offline projections
    gave consistent winding for every original guide and display loop,
    but even removing a station can preserve winding. See #240 above.
- **CAD-12 — NX boundary order (#236):** in both seam graphs,
  require straight and curved paths to advance in the partition's
  direction. A chord cannot corroborate more than half a turn. On
  CTC-05, replacing any one of the six short arcs below with its
  long complement previously returned the same preview. All six
  changes now fail, as do eight reversed full-circle controls.
  - Per graph, checked 32,450 steps on 3,966 analytic uses against
    independent line projections and signed angles between adjacent
    stations. Rejected all 1,030 nonclosed complementary arc controls
    and 26,662 adjacent interior swaps in isolated paths. On 64 uses
    with at most one interior station, progress alone did not catch a
    reversed direction flag. Reversing the paired uses on each of
    those 32 edges failed the partition checks.
  - All 24 earlier triangle reassignments remain refused. Sixteen
    storage reorders retained identical packets. Four packaged NIST
    previews, seven refusals and 125 broader loader outcomes held.
    Package: 282 Rust and 306 Python tests. No new layout, desktop
    check or exact trim guarantee. Inward deviations may still advance.
- **CAD-12 — NX line and arc bounds (#229):** the three detours left
  by #228 now fail. All 24 triangle reassignments in the #207 set are
  refused. Sixteen reordered inputs kept their original packets. The
  four packaged NIST previews stayed byte-identical; seven refusals
  and 125 broader loader outcomes held. Offline package: 274 Rust
  and 302 Python tests. No new layout, measurements or desktop test.
  - In each seam graph an independent check compared 36,416 positions
    (including repeated endpoints) on 2,314 straight, 1,420 circular
    and 232 elliptical directed uses. It used signed distance from the
    endpoint chord rather than the reader's arc midpoint. The largest
    excess was under 0.000041 mm. All 31,272 off-plane, 1,652 radial
    and 4,628 segment-extension controls per graph failed as expected.
    Of 1,030 nonclosed arc uses, taking the complementary arc failed
    on 1,018. The remaining six edges in both directions have just one
    chord each. Endpoints alone cannot distinguish the two sweeps.
  - At #229 the 100 directed uses of degree-one intersection polylines
    got connectivity checks only. On CTC-02 and CTC-05 some displayed
    positions lie outside the box of their control points before and
    after packing. No general trim accuracy or identity guarantee.
- **CAD-12 — NX directed boundaries (#228):** in each of the saved
  and packed seam graphs, matched 4,066 directed partition edge uses
  to 35,032 directed segments. Each path followed one neighboring group
  to the next partition corner. Included 638 rings that return to
  their starting corner in one use. The earlier reader accepted four
  disconnected ring orders, four broken reciprocal links, four repeated
  loop references and four consistently reversed partitions. All 16
  now fail. Reordering records and rotating ring starts preserved 16
  complete packets. All four NIST previews stayed byte-identical,
  seven refusals and all 125 loader outcomes held. Offline package:
  274 Rust and 299 Python tests. No new layout or desktop check.
  - Replayed the 24 connected triangle reassignments from #207.
    Nine of the 12 previously undetected edits now fail: they branch
    at a boundary vertex. The other three add a station without changing
    the path endpoints or neighbor. In a separate offline check, the
    extra station on CTC-01 edge 1221 lies about 34.17 mm beyond the
    circle radius. Those on CTC-02 edges 15067 and 15073 are over
    1.43 mm off their respective planes. Both comparisons hold after
    packing. Ordered incidence alone cannot detect those detours.
- **CAD-12 — NX partition incidence (#207):** for each saved display
  group require the complete vertex set of a unique partition face,
  including vertex-only loops. Compare adjacent face pairs in the
  partition and both seam graphs. The four supported NX parts have
  921 groups, 4,152 face/vertex incidences and 2,015 neighboring pairs.
  At 129 vertices there are multiple saved positions within the
  existing 0.001 mm search. Their differences are below 2e−13 mm;
  require one distinct seam comparison key, not one raw float triple.
  - All 32 record and group renumbering trials passed. Reassigning
    a boundary triangle while keeping groups connected preserved the
    previous output in 24 trials. The 12 that changed the corner sets
    now fail. The other 12 retain both corner sets and neighbors and
    still pass. This does **not** verify the exact trim boundaries.
    The packaged helpers agreed on four byte-identical previews and
    seven refusals. All 125 background loader outcomes held and 536
    offline package tests passed. No new layout or desktop check.
  - **Surface comparison (offline):** the corner matches agree with
    the separate FastLoad join below. In CTC-01/-02/-03/-05 there
    are respectively 123/2,375/0/482 distinct group/position pairs
    more than 0.00005 mm from an identified analytic carrier. Of
    these, 2,936 lie inside 2,888 chords of native neighbors, within
    0.000048 mm. Traced the reverse boundary paths directly and with
    comparison-only seam splits. CTC-02 has 12 paths of three segments
    and 12 of five; the rest have two. Omitting each station broke
    its path. CTC-02 cone group 391 reaches 0.382339 mm. In CTC-05
    the earlier 0.159212 mm is for cylinder 73; cylinder 76 reaches
    0.309204 mm across the circle shared with group 56.
  - The remaining 36 CTC-01 incidences are 18 shared chord midpoints
    on six quarter-ellipse trims. Of seven equal parameter intervals
    per edge, three successive pairs form longer chords and one
    interval stands alone at one end. Analytic endpoints and chord
    midpoints reproduce all 96 two-sided samples within 0.000004 mm.
    The other eight CTC-05 incidences lie within 0.000006 mm of
    their own two-segment chords on edges 1846/1861. Both boundaries
    include all six control points of the respective degree-one
    curve within 0.00001 mm, but intermediate display stations need
    not lie on that polyline. Rejected 624 signed coordinate edits.
    No mesh edits, accuracy guarantee or new admission threshold.
- **CAD-12 — NX FastLoad surface records (offline, after #206):**
  all 41 indexed FastLoad documents in the 11 NIST parts bind
  `JT_LLPROP_LWPA` on their range LOD to a local type-24 segment.
  Decoded two JT integer packets and four arrays of doubles for each.
  The first four face slots are literal, later slots are differences.
  The analytic records give frames in metres and, depending on type,
  radii and cone half angles. Of 2,560 slots, 2,515 analytic types
  agree with independent UG_PART face codes, 41 have codes 0x1b/0x1c
  and no analytic entry, and four in secondary FTC-06 lists lack a
  usable face record. Rejected 738 binding changes and 2,556 wrong
  analytic-type substitutions.
  - Across the 11 primary lists, all 2,402 analytic frames and
    parameters matched the partition faces as multisets within 1e−12
    in metres, direction components and radians. Only 2,285 matches
    were unique by parameters. All 46,944 signed scalar perturbations
    failed against the paired surface. This does not establish trims.
  - Join to DisplayJT by face ID, **not** list order. In ten parts
    with decoded graphics, comparing edge endpoints and pole vertices
    within 0.001 mm and resolving ties by the surface records gave
    2,140 one-to-one group matches. Of 9,658 face/vertex incidences,
    only FTC-10 group 25 exceeded 0.00005 mm (see below). Where the
    primary scene names `FacesWithPolesCSL` and graphics were decoded,
    all 43 listed poles matched a station in the corresponding group
    within 0.000008 mm. The stock converter returned no FTC-07
    polygons; see the separate diagnostic below.
  - **Conflicting records:** FTC-06 keys 53335 and 61791 repeat
    torus face IDs 70099 and 70119 from primary key 2125. Their major
    radii are 12.7 and 8.255 mm instead of 19.05 and 14.605 mm. Both
    versions fit each cylinder-side circle, but only the primary pair
    fits the plane-side circles. Checked 360 stations on each of four
    native circles. The 416 saved group positions fit the primary tori
    within 0.000008 mm; the alternatives miss by up to 3.925 mm.
    CTC-04's extra disk frame matches the separate stream-2 plane;
    group 134 uses a coplanar reversed face with opposite support axis.
    Neither a shared ID nor matching geometry proves effective state.
- **CAD-12 — NX FTC-07 high-degree masks (offline after #208):**
  after 21 compressed topology packets, the display stores a count
  and 32 raw 32-bit mask words, not another compressed packet. The
  first word starts with 0xff where a packet reader expects a codec.
  Decoding the original integer lanes and passing those words to
  the cadmpeg source tree's dual-mesh traversal consumed all lanes.
  On eleven other display documents, the same diagnostic matched
  all 99,746 polygon records, 62,047 coordinates and 87,532 normals.
  - On temporary copies only, encoding the same words as four
    compressed packets of the same combined length made both
    cadmpeg 0.7.11 and 0.7.17 return the diagnostic's polygons,
    indices, coordinates and normals. Neither decoded the original
    polygons. Compared selected arrays only: these diagnostic files
    exceeded the reader's 64 MiB CADIR limit. All eleven original
    NX hashes matched the source archive.
  - Seven degree-98 points and one degree-100 point each use a
    different normal index at every incident triangle. All eight
    match the cone tips listed by FastLoad within 0.000005 mm.
    Of 1,024 single-bit mask changes, 238 failed traversal and
    786 lost full normal coverage. Removing any word failed.
  - The 42,072 drawn triangles use all 28,800 points and 30,889
    normals. Another 324 polygons have group −1 and flag 1. Matched
    303 groups to partition faces, but four of 1,366 face/corner
    incidences differ by 0.000274–0.000404 mm and have two distinct
    nearby stations. There are 15,852 unmatched directed edges
    before seam checks. The scene declares 47,123 polygons.
  - Group-ordered binary32 accumulation matches the declared area
    exactly, while the wide sum is 104.38 ppm higher. Omitting all
    11,483 contributions rounded away at their addition retained
    that exact binary32 total despite losing 53.70 mm² and six whole
    groups. Count, incidence, area and resource checks stay in force.
    The packaged reader still refused without partial output.
  - **Seam follow-up:** matched 19,776 directed group-border segments
    to 679 native edges in 381 rings using the owning faces, loop
    order and per-group endpoints. Of the 15,852 segments without an
    exact reverse, 7,654 face subdivided chords and 6,664 belong to
    two subdivided paths. Ordered reciprocal projections kept these
    paths within 0.00001420 mm in the saved display, 0.00002087 mm
    after diagnostic binary32 packing. The membership check rejected
    1,358 reversed paths and 18,418 single-station omissions.
  - The remaining 1,534 segments are on spans that still fail the
    0.00005 mm comparison, before **and** after packing. On nine
    circles and six ellipses (1,508 segments), different subdivisions
    leave gaps up to 0.01186 mm. Seven lines account for 26 segments.
    At each of four corners, three groups follow the native vertex;
    the other follows both evaluated line endpoints within 0.00000751 mm
    in the saved display. Its two positions are 0.000268–0.000402 mm
    apart. The source records support different answers. No welding,
    trim substitution or closure exception.
- **CAD-12 — NX FTC-06 (offline, still refused):** the three indexed
  DisplayJT entries are not three meshes. The first two 456-byte
  documents each have a partition and childless range LOD, no shape
  segment and zero polygons. Their four-byte list records point to
  owner slots 308 and 317. The corresponding FastLoad lists are **not**
  empty: of twelve non-placeholder entries, eight also occur in the
  third display's list, two are absent from the object ID table and
  two lack the ordinary face-kind marker. Do not copy those meshes.
  - The third entry (91,877 bytes) joins owner 301 and FastLoad key
    2125. Its 144 group IDs match the FastLoad face set, and all 227
    partition vertices match within 0.000009 mm. Candidate assignment
    by endpoints then smallest worst carrier error gives 144 distinct
    groups with matching surface kinds. The scene declares 10,719
    polygons for 9,829 decoded triangles despite area agreement to
    one face-ordered float ULP (12.03 ppm in wide arithmetic).
  - Of 272 group points over 0.00004 mm from their assigned surfaces,
    222 lie along 218 unique opposing chords with reverse chains.
    The other 50 are midpoints of the cylinders' **own** chords within
    0.000009 mm. Both circular interfaces have 25 chords split into
    50 versus 27 on the torus. A cylinder station is 0.11599 mm from
    the nearest point of the opposite polyline on each interface.
    Explaining the midpoints does not close either gap.
  - Comparison controls distinguished 520 single-byte scene changes,
    144 duplicate face substitutions, 222 station omissions and 150
    midpoint shifts. No production admission or geometry change.
- **CAD-12 — NX FTC-10 corner discrepancy (offline):** every original
  partition vertex has a display point within 0.000008 mm somewhere
  in the mesh, but not necessarily on each incident face. Point 226
  matches plane group 213 and cylinder group 199. The remaining plane
  group 25 at X = 141.5 mm has a boundary corner 0.0001143 mm from
  that vertex, with a different Z from both neighbors. The edge with
  recorded tolerance 0.000254 mm (2074) joins 213 to 199, **not** to
  25. Edges 2039 and 2043 on face 828 have no such reported allowance.
  Do not transfer a neighbor's tolerance or weld the display points.
- **CAD-12 — NX extra geometry accounting (0.7.17, offline):**
  all 1,752 STEP geometric-set members match the CADIR carriers unused
  by face and edge topology, in order (272, 2, 412, 1,066 respectively).
  61 required direction normalization. Each ID occurs only at its
  definition and its native Parasolid stream link in CADIR. This is
  **not** evidence that they are hidden: the STEP writer relates each
  extra representation to the solid representation.
  - 1,455 have plain stream bindings. FTC-08 stream 7 and FTC-09
    stream 18 contribute another 102 and 139 without a segment stream
    link or body binding. The remaining 56 come from partition 0 itself,
    not plain streams. Thus a plain-cache-only exclusion rule fails.
  - Of those 56, 46 circles exactly repeat an edge carrier. Eight
    FTC-09 splines have unique current edge endpoint matches and agree
    with four lines and four circular supports (maximum homogeneous
    squared-radius coefficient residual below 2.1e-14 mm²; all 72
    pole-coordinate changes of 0.001 mm failed). Two duplicate circles
    instead continue a bore 0.762 mm past its actual cylinder trim,
    where the cone opening has a 0.762 mm larger radius.
  - In CTC-04 the extra plane and circle agree with the separate JT
    disk below: 19 rim stations and one center within 0.00002 mm.
    Only the extra circle matched among the axial circles; all eight
    center or radius perturbations of ±0.001 mm failed. This suggests
    a connection to saved graphics, not proof of effective visibility.
    No reader or dependency change.
- **CAD-12 — NX FTC-09 cross-check:** all 238 partition vertices
  have unique display matches within 0.00002 mm. Native loop endpoint
  sets select 125 distinct JT groups despite the gap at group 25.
  All 100 off-cylinder samples on four bore groups are midpoints of
  chords on their adjoining cone rims. Comparison-only seam subdivision
  accounts for 282/326 native face adjacencies. The remaining 1,470
  directed segments belong to 44 circular interfaces at two planes.
  Removing 76 collinear intermediate samples for comparison leaves
  28 full circles and 16 arcs on each side with opposite signed sweeps.
  These independent subdivisions explain the adjacency gaps, not the
  declared polygon count. Do not weld the mesh or enable this display.
- **CAD-12 — NX display face groups (#205):** one connected shell
  can still have disconnected pieces sharing a face label. Require
  each group to be connected by its own edges in both seam graphs,
  not just at a vertex. The original and packed graphs for the four
  supported NX 1980 controls passed independent disjoint-set checks
  (921 groups, 37,776 triangles). Of 17 pairs of labels exchanged
  after conversion, 16 still produced byte-identical output with the
  previous reader. The new group check refused all 16. Checked 131,409
  synthetic graph labelings and three 30,000-node cases. The packaged
  helpers agreed on four exact packets and seven refusals. The 125
  background loader outcomes held; 531 package tests passed. No GUI
  during recovery. No native face identity, visibility or new layout inferred.
  - **Area ordering (offline):** across 17 decoded NIST and MTC
    displays, 152,337 triangles in 2,565 groups, reproduced all 17
    declared binary32 areas by changing only the order of addition
    within 21 groups in total. For CTC-04's main shape a cyclic
    shift in group 61 alone erased the eight-step discrepancy.
    For FTC-11 sorting three groups by triangle area sufficed.
    Rechecked by integer round-to-nearest-even after converting each
    area to square metres. These are constructed orders, not recovered
    exporter sequences. In 13 displays, 137 positive contributions
    in total were too small to change their running sums; leaving
    them out still reproduced the declarations. This tests the area
    field alone. In the unchanged reader order, 132 contributions
    likewise rounded away, not necessarily matching the declared sum.
    Keep the original order, count and topology checks.
- **CAD-12 — NX CTC-04 remains blocked:** the DisplayJT index points
  to two separate JT documents. The first has 16,661 triangles and
  405 groups for 405 partition faces. The second is a planar disk
  with 19 triangles, 19 open boundary edges and a 17.5 mm rim radius.
  None of its 20 positions occurs in the first mesh. Exact rational
  clipping of the decoded coordinates nevertheless places every disk
  triangle completely on coplanar group 134 with the same winding.
  The two JT documents have separate partition and shape bindings.
  Coincidence does not establish the disk's role or effective visibility.
  The primary scene also fails its own area test: all 576 partition
  vertices match, but the wide sum differs by 14.93 ppm and the
  face-ordered binary32 sum by eight ULPs (limit two). Neither discard
  the disk nor append it to the solid by default.
  - **CTC-04 face correspondence (offline):** scanning the primary
    object index for complete matching face sets found just two
    candidates without assuming the two-slot shift. The 405 face
    records share suffix 0x84e4; the disk plane has 0x84e6. Each
    agrees with the corresponding list trailer. This corroborates
    the separate rosters, not the meaning of the index shift.
  - Of 405 primary groups, 383 matched uniquely by native endpoints
    within 0.000031 mm. For the other 22, the alternative group's
    worst carrier error exceeded 24 mm. All 405 surface kinds matched.
    All 1,395 points farther than 0.000031 mm from their cylinders
    lie inside unique display chords of native neighbors: 1,248 on
    cone boundaries, 122 on torus boundaries and 25 on sphere
    boundaries. Maximum point-to-chord distance was 0.000034 mm.
    Each chord has a reverse two-segment path; one endpoint differs
    only in Z by less than 1e-15 mm. Removing each intermediate point
    broke the corresponding path. No display vertices were changed.
  - Summing in FastLoad face order instead missed by 194 ULPs on
    CTC-04 and 29 on the supported CTC-03 control. Retain the current
    area check. The neighboring-chord comparison explains 89 of 95
    outliers on FTC-08.
  - Keeping display order within each face but computing cross products
    and lengths in binary32 metres from each of the three triangle
    corners still missed by 8–9 ULPs on CTC-04, 10 on FTC-09 and
    10–11 on FTC-11. CTC-03 stayed within one. Arithmetic precision
    alone did not explain these discrepancies.
  - **FTC-08, remaining six:** cylinders 188 and 200 divide a 45°
    boundary into three chords each. Tori 217 and 222 use four in
    reverse order. Projecting each interior torus station orthogonally
    onto the corresponding **cylinder's own chord** matches the extra
    cylinder point within 0.000012 mm. Each match is unique among
    those stations; 18 coordinate perturbations of 0.001 mm failed.
    The two polylines still differ. No welding or count exception.
  - **FTC-11:** all 110 shared off-carrier points involve plane 5
    and ten procedural edges with native tolerance 0.0105 mm. All
    20 triple-owner points match native endpoints within 0.000002 mm.
    Of the others, 60 at Z 0.425 fit the cylinder but miss the plane
    by 0.005 mm; 30 at Z 0.430 fit the plane but miss the cylinder.
    Four pairs of endpoints that differ in just one coordinate
    (both values within 2e-13 mm of zero) explain the eight apparent
    breaks in the 316 reverse paths. All 325 intermediate station
    omissions failed the path check.
  - **FTC-11 topology versus display:** after those path comparisons,
    all 312 remaining unmatched segments trace native circles 53 and
    1288 between plane 5 and tori 6 and 7. The opposing full turns have
    80 vs 92 and 65 vs 75 stations. Removing or reversing each segment
    failed all 624 controls. Comparing by angle on the original circles
    and treating near-zero coordinates alike (14 pairs overall) gives
    one connected surface with 3,730 vertex links, each a single cycle,
    21,142 reverse-paired directed segments and 6,841 polygons. Euler
    characteristic zero agrees with the native 72 vertices, 104 edges,
    42 faces and 52 loops. This is **not** geometric closure: a saved
    station lies 0.022101 mm from the opposite polyline. The declared
    7,219 polygons and area still disagree. No welding or reader changes;
    FTC-08 and FTC-11 remain unsupported.
- **CAD-12 — NX MTC plate and box:** all 30 triangles in the plate's
  second JT document exactly repeat three complete primary groups
  (161, 165, 166) with matching winding. Three corner normals differ
  by about 2.8e-8. The box instead has eight additional displays with
  no shared primary positions, all extending to Z 75 mm beyond the
  primary maximum of 70 mm. Neither case establishes visibility or
  ownership. Both also have stream ordinal gaps and primary count
  discrepancies (plate 6,053 declared vs 5,849 triangles; box
  11,063 vs 9,444). Keep both refused.
- **CAD-12 — older NX MTC displays remain blocked:** the cover and
  polycarbonate window contain JT 9.4 DM 9.8 scenes with stored temporary
  filenames. No paths were resolved. Both cadmpeg versions returned
  identical graphics. The cover has 278 face groups and Euler −48,
  the window 35 and −18. Edge pairing and vertex fans pass before and
  after packing, and both areas agree within 5 ppm. But the scenes
  declare 8,041 and 3,132 polygons while only 6,451 and 2,460 triangles
  are accounted for. A closed mesh alone does not explain the gaps.
- **CAD-12 — NX strip accounting:** tested whether simply restarting
  ordinary triangle strips could explain the counts. With exact positions,
  normals and face groups, FTC-08 through FTC-11 need at least 828, 843,
  1,695 and 357 nondegenerate runs; the MTC cover and window need at
  least 1,007 and 424. Selected triangles that cannot share a run, then
  independently walked all three starting rotations and both parities
  from each, checking the last two vertices at every step. For the
  window, even ignoring normals but retaining groups, 2,460 triangles
  in at least 424 ordinary strips require at least 3,308 vertex entries,
  more than the declared 3,240. Allowing group changes but retaining
  normals gives the same bound. These are conditional bounds on the
  decoded geometry, not evidence for a specific exporter algorithm.
  - **Repeated-vertex turns (offline, after #193):** inserting A
    after A,B consumes one zero-area triangle and reverses the order
    of the last two vertices for the next strip triangle. Built
    candidate paths within each group using exact coordinate and
    normal indices. Combined path choices to fit the two declared
    counts, then independently decoded alternating winding. Every
    rendered triangle appeared once, up to cyclic rotation and
    reordering. These are constructed strips, **not** recovered NX
    sequences. FTC-06 refers only to the third document.

    | Display | Rendered triangles | Strips | Vertex entries | Polygon slots | Repeated turns |
    | --- | ---: | ---: | ---: | ---: | ---: |
    | FTC-06 | 9,829 | 411 | 11,541 | 10,719 | 890 |
    | FTC-08 | 7,052 | 426 | 8,934 | 8,082 | 1,030 |
    | FTC-09 | 6,197 | 249 | 8,304 | 7,806 | 1,609 |
    | FTC-10 | 13,970 | 889 | 17,636 | 15,858 | 1,888 |
    | FTC-11 | 6,841 | 185 | 7,589 | 7,219 | 378 |
    | MTC cover | 6,451 | 398 | 8,837 | 8,041 | 1,590 |
    | MTC window | 2,460 | 54 | 3,240 | 3,132 | 672 |

    Removing each repeated entry separately broke its strip replay
    in all 8,057 tests. But five distinct window constructions fit
    both counts, and changing both counts together by +1 or −1
    still allowed all 52,800 triangles across the seven displays.
    Holding vertex entries fixed, changing polygon slots by −2
    also worked in all seven cases; +2 worked in six. No +2
    construction found for the window, not a proof of impossibility.
  - **Missing-triangle controls:** with one additional turn and one
    fewer real triangle, 167 distinct cover omissions and 48 window
    omissions still fit both original counts and used every original
    position/normal index pair and group. Of these, 55 and 19
    respectively still matched the saved area within 10 ppm. The
    existing source edge and topology check rejected all 215, while
    both complete meshes passed that check. These were constructed
    alternatives, not damaged input files or a loader test. Do not
    infer the original strip sequence from totals, or relax polygon,
    area, seam, visibility or framing checks. No reader change.
- **CAD-12 — NX MTC fasteners remain blocked:** the 91274A118 screw
  has 14,036 triangles and all 39 partition vertices match within
  0.000001 mm. But its 32 display groups run from 0 to 32 without
  group 20. Even independently of that gap and a narrow triangle
  with normal alignment 0.882, 405 directed segments lack a reverse
  after seam comparison. The other three fasteners have only a plain
  cached body, not the corroborating partition. Two contain actual
  edges shorter than 0.00005 mm, not virtual comparison intervals.
- **CAD-12 — Creo single-extrusion candidates (research only):** strict
  cadmpeg 0.7.17 refused eight numbered parts from mesh-iit/creo2urdf
  (`a6092162`, examples/2bars) and the six smallest from
  schu-lab/Creo-FanAssembly (`9fe588c2`). Eight nevertheless emitted
  all six candidate faces in diagnostic mode. With the pinned 0.7.11,
  five bars have one current protrusion owning all six visible surface
  rows and a separate datum owning the nonvisible plane. The face and
  edge IDs match one component; 24 coedges pair with opposite senses.
  Sketch width 10 and centre spacing 45 or 30 mm, plus the 7 mm end
  plane, predict all eight vertices and the reported area and volume
  within 1e-12 relative error. A sixth six-face bar has three current
  protrusions and its first sketch does not describe the final shape.
  For the three shorter bars the converter omits the lower outline
  plane record, but the original named plane and local frame are
  present. All five have the same lower frame and a compact upper
  frame at 7 mm. Checked line endpoints, semicircle sweeps, loop
  continuity, native face and next-edge references and sampled support
  incidence. Each VisibGeom body array declares one entry starting
  at face 82, with parent and user 79, and no hybrid head. The mmKs
  unit ID matches the mass record. Reading the positive mass-property
  fields as big-endian doubles with the 2d prefix replaced by 40
  reproduces analytic volume within 0.007 ppm and area within
  0.000015 ppm. This is a field-specific observation, not a general
  scalar rule. Isolated checks caught 240 changed native joins, 50
  body/unit/property edits and 180 decoded range or sense changes.
  These are diagnostic checks, not loader tests.
- **CAD-12 — Creo 9 bar prototype, not enabled:** decoded the original
  four-column curve samples rather than using the converter's partial
  coordinate list. Across the five bars, lifting both face charts at
  all 432 pairs agrees within 1e-10 mm. All 120 oriented endpoints
  match the vertex records. Changing any one of the 1,728 decoded
  coordinates by 0.0001 breaks agreement. All six face owner tails
  match the body. The separate post-rollback and post-regeneration
  records repeat its ID, type and exact outline, whereas the earlier
  outline belongs to the other bar length. The diagnostic rejected
  441 single-byte changes across the paired records.
  An offline 96-segments-per-semicircle prototype fed the Rust
  `step::decode` reader five 776-triangle meshes. Each had 2,328
  reverse-paired directed edges, outward normals and the expected
  polygonal area and volume, with no measurement source. This does
  not exercise the tab loader. Feature 79 has zero current and backup
  layer IDs. DispDataTable remains unreadable. Do not infer visibility
  from the active body or from agreement with the saved properties.
- **CAD-12 — Creo 9 feature history versus surface order (offline):**
  replayed the body list in AllFeatur against VisibGeom surface IDs
  and next pointers at converter-reported offsets. In bars 1–5,
  feature 79 inserts 82, 87, 92, 94, 96 and 98 in that order. Bar 6
  initially has the same list, but a later change removes 96 and
  appends 124 (feature 116). Surface 96 occurs in NovisGeom; 124
  comes first in storage but last in the linked list. The count alone
  would miss this replacement. Detected 1,350 targeted substitutions.
  This checks a specific body history, not layer visibility, a
  general history decoder or a new 3D preview.
- **CAD-12 — Creo 9 edited bar 6 (offline only):** the 45 mm
  parameter and feature 79's post-regeneration box describe the old
  rounded end. The current body starts at surface 82, lists users
  79 and 116 and spans Y = −60 to +5 mm. Surface 124 is a flat end
  at −60, not a second semicircle. Its box matches the later compact
  FeatDefs entry; the preceding entry spans −60 to −30, reaching
  nonvisible plane 119. Four other nonvisible planes end at −45.
  Detected 148 byte edits in those boxes and the compact pair. Do not
  use a feature box as the body box.
  - Checked all six loops, 24 directed uses, 12 edges and eight
    corners against the converter's geometry. Lifting the 54 original
    paired samples on both incident faces agreed with the line ends
    and semicircle stations within 3e−15 mm. Detected 432 signed
    coordinate changes and 268 face or next-edge redirects with
    converter offsets and references held fixed. The compact scalar
    2e13ff is interpreted here as the double immediately below 5,
    consistent with the converted corners, not a general decoding rule.
  - A diagnostic 96-segment semicircle and three straight sides
    produced 396 triangles through the current Rust mesh decoder,
    with 1,188 uniquely reverse-paired directed sides, outward normals
    and polygonal area and volume within 0.001 mm² and mm³ respectively.
    No measurement source. This does not exercise the Creo tab loader.
  - Across bars 1–6, compared saved volume, area, mass, centroid and
    nine matrix entries with rectangle and half-disc integrals. The
    observed matrix fits raw mass second moments about the model
    origin, not a conventional inertia tensor. Scalar prefixes were
    fitted to these examples. An initial absolute comparison failed:
    volume residuals reach 0.000026 mm³ and the nominally zero XY
    entry reaches 0.00000225 kg·mm². Scaling by the respective scalar,
    65 mm for centroid and mass × (65 mm)² for moments gives a maximum
    residual below 0.000000052. All 43 alternative shapes, including
    0.01 mm changes and the earlier rounded bar, exceeded 0.00015.
    These are diagnostic comparisons, not accuracy guarantees.
    Effective visibility and the saved display table remain unresolved.
- **CAD-12 — Creo 9 thumbnail versus saved views (offline):** for the
  five single-protrusion bars, decoded nine scaled orthogonal view
  bases each. View 0 repeats its basis in the local, world and
  model-to-world arrays. Projected the analytic rounded bar using
  those axes, fitting only a uniform pixel scale to 180 silhouette
  widths. For bars 1, 3, 4 and 5, view 0 gave 0.186–0.358 pixel RMS
  error; swapping the 30 and 45 mm center spacings gave at least
  5.98 pixels. With centers from the image bounds, the largest
  outline discrepancy at 3,600 directions was below 0.66 pixel.

  Bar 2 is a counterexample. Its view 0 gave 42.26 pixels RMS
  error, and none of its nine views gave less than 15.43. Yet its
  7,951 foreground pixels exactly match bar 1 at green thresholds
  58 through 61, despite 163 differing RGB pixels. The two view 0
  bases differ; the other eight world matrices match. This does
  not identify which representation is current. Do not use the
  gallery as a visibility witness or a replacement for the saved
  display table. No Creo 3D admission.
- **CAD-12 — Creo 9 default body cross-check:** in the five candidates,
  the VisibGeom body ID matches both user and current defaults in
  Geomlists, the NeuPrtSld type-98 entry, the MdlStatus sorted body
  and four ID positions in feature 79's MdlRefInfo body reference.
  Used the local ref_info_arr selector, not a fixed schema number.
  The diagnostic caught 135 single-byte changes across these nine
  ID fields. The three-protrusion control shares all those joins but
  also has a body reference under feature 116. The default body and
  feature 79 reference alone establish neither the final shape nor
  effective visibility. No new Creo 3D admission.
- **CAD-12 — Creo 9 layer rules:** in each bar's 14-layer array the
  three feature-type selectors for COPY_GEOMETRY, CURVE and SURFACE
  contain 1084, 949 and 942. PTC's
  [feature type definitions](https://support.ptc.com/help/creo_toolkit/protoolkit_plus/usascii/creo_toolkit/api/dita/profeattype_h.html)
  identify those as geometry copy, curve and datum surface, distinct
  from the solid protrusion (917). A diagnostic rejected 45 selector
  substitutions. The explicit layer lists instead name curves and
  coordinate-system or plane features (8, 11, 13, 15), not feature 79.
  This distinguishes a datum-surface rule from a reference to every
  face of the solid. Toolkit constants alone do not verify rule
  execution, saved layer isolation or effective body visibility. No
  production admission.
- **CAD-12 — converter recheck:** strict cadmpeg 0.7.12 still refused
  all 22 NIST Creo parts. CTC-02 (Creo 10) improved from 378 to 382
  admitted faces out of 651 candidates, not a complete model. All 22
  DispDataTable sections pass their two stored checksums, but none
  expand to the declared length with standard Unix compress decoding.
  All 11 NX parts still report unresolved delta selection. Keep the
  existing converter pin and require separate evidence for any solids.
- **CAD-12 — Creo visibility cross-check:** among 22 NIST and 14
  additional parts only Creo 4 FTC-11 has a `sel_arr` under
  `FullMData.sel_vis_info`. Its ID 301 also names the section leader,
  section list entry and hatch in `Xsections`. Creo 10 FTC-11 retains
  section leader 301 without that selection array. All 36 store
  `active_opt` zero. Neither that value nor an absent selection array
  establishes that the solid is visible. No new preview admission.
  All 36 also have identical immediate topHiddenItems and topShownItems
  tokens. The first named saved_operation is 3 for .BLACK_HOLE (23)
  or 7 for .SHOWN_ANNOTATIONS (13). Across the eight Creo 9 bars the
  remaining 13 layer rows consistently carry 1 before the final
  default-type and attribute fields. A layout probe detected 336
  substitutions. This does not map those codes to Toolkit display
  states or show whether isolation overrides the body.
- **CAD-12 — Creo layer snapshots (offline):** the eight Creo 9 bars
  refer to their sole default layer state. No explicit solid inclusion
  mask was identified. All 36 parts share a zero neutral combined-state
  ID and an unset simplified-representation ID. Yet NIST CTC-05 opens
  its saved presentation records on MBD_B in Creo 4 and MBD_A in
  Creo 10. The two layer snapshots exchange status values 2 and 3
  for those layers. Matched the presentation and layer references,
  preserved 36 source hashes and rejected 662 diagnostic changes.
  These selectors alone do not rule out an active override, and the
  layer codes are not calibrated for hiding a solid. Keep the bars
  gallery-only.
- **CAD-12 — Creo primitive records:** unlike `DispDataTable`, all 22
  `SolidPrimdata` and `SolidPersistTable` sections passed their stored
  checksums and expanded to the declared lengths. Five parts had no
  explicitly named triangle-strip set. Nine declared a single three-point
  strip and eight declared ten three-point strips in their one named
  set. The corresponding XYZ arrays declare nine or 90 scalars. This
  does not account for a complete part or establish the display owners
  of any positional records. Do not use these fragments as previews.

- **CAD-12 — Creo 9 saved face segments (offline only):** on bars 1–6
  the two body-tagged GPU references in `SolidPersistTable` lead to
  separate records with six segments and one segment. The six slots
  match the last six references in `SolidPrimdata`. Following them,
  rather than reading the segment array in storage order, reproduces
  all 36 face IDs in the order obtained from feature edits and native
  next pointers. Bar 6 ends in 98, 124, not 96, 98. The separate
  `segment_id` values run from 6 to 11 (20 to 25 on bar 3); these
  are not the face IDs.
  - The six face boxes combine to the six-segment record's box. All
    42 corresponding radii match half the box diagonal rounded to
    binary32 using the stored endpoints. On bars 3–5 the Y limits
    are about −34.978672 and +4.978671 mm, whereas the separate
    single segment spans the analytic −35 to +5 mm. Of 2–512 uniform
    subdivisions per semicircle only 17 reproduce those face boxes.
    All 256 even counts fit bars 1, 2 and 6. Matching bounds does
    not recover the triangles or prove a subdivision rule.
  - Two decoders agreed on the 12 expanded sections. The diagnostic
    detected 6,840 single-bit changes in face IDs, boxes and radii,
    plus 270 slot exchanges including paired edits. All 30 ordered
    cross-file substitutions of the primitive section alone failed,
    but exchanging both sections preserved the checks in eight cases
    with matching shapes. This is not a file identity or visibility
    check. No decoding of `DispDataTable` or change to gallery-only
    handling.
- **CAD-12 — Creo graphics order across versions (offline):** compared
  36 parts, including 22 NIST saves. Two decoders agreed on all 72
  primitive and persistence sections. The GPU lists account for all
  6,327 segment slots once each. In each part the longest list matches
  a contiguous run in the primitive table, with consecutive segment
  numbers. It need not be the last run: Creo 4 CTC-04, CTC-05, FTC-08
  and FTC-10 have one, one, one and two more slots respectively. Nor
  are segment numbers globally unique: one fan part uses 5 for slots
  with IDs 1 and 4399.
  - The longest list contained more entries than the active VisibGeom
    surface array in 14 parts and fewer in eight. In the 14 equal-count
    cases, all 1,088 IDs matched the surface headers. Following the
    native next pointers reproduced the graphics order in ten, including
    both FTC-11 versions and two fan parts. In **both** Creo 4 and 10
    saves of FTC-07 and FTC-09, one plane appears 32 places later in
    the graphics list, at the end: respectively IDs 4779 and 2482.
    Matching sets are not enough to assign faces by position.
  - On each FTC-11, the graphics list and native chain agreed on 14
    entries. The diagnostic cadmpeg 0.7.11 surface list contained ten.
    The other four compact headers (276–279) point to 279, 281, 282
    and 280 respectively. This compares headers, not recovered surfaces.
    Detected 1,088 redirected links and 5,898 adjacent exchanges each
    in the primitive list, GPU list and both together, holding segment
    numbers fixed. Neither complete geometry nor visibility is proved.
    No change to gallery-only support.
  - A separate check linked all 6,327 segment numbers back to the
    segment's own application data. Among the decoded dword entries,
    the sole value matched on 227 slots and the second on the other
    6,100. Always taking the first failed 6,086 times; taking the last
    failed 217 times. Both slots sharing number 5 also repeated it
    locally, so this is not a unique identifier.
    All 5,898 adjacent exchanges above pass the sequence check if
    the two segment numbers also move. The local comparison caught
    every such exchange. Of 82,416 single-bit edits to those local
    values, 68,785 broke agreement and 13,631 broke the diagnostic
    encoding or field count. Edits to 6,579 other dwords preserved
    the comparison. This does not verify the entire record.
- **CAD-12 — Creo surface chains across sections (offline):** the
  22 unequal counts above are not evidence of missing graphics by
  themselves. Two header scans agreed on 5,966 VisibGeom and 717
  ActDatums surface records in the 36 parts. Following the links
  between records with boundary byte zero, in both sections, gave
  a unique longest chain per file. Its **ID set** matched the longest
  GPU list in all 36 files (5,934 entries). Only 15 matched in order;
  3,270 individual positions differed.
  - The chains include 121 type-36 cylinder headers in ActDatums,
    across all 14 parts with longer GPU lists and four with shorter
    lists. Of these, 104 follow a VisibGeom surface and 17 follow
    another ActDatums surface. Conversely, 122 VisibGeom records had
    other boundary bytes and 31 more belonged to 15 shorter chains
    in six files. This is not a rule for discarding those records.
  - On bar 0 the chain runs 121 → 124 → **127** → 129. Face 127 is
    in ActDatums; its four curve links in VisibGeom close in order
    122 → 128 → 125 → 130 → 122. On that bar and four fan parts,
    checked 96 paired curves, 48 loops and 42 owners, 19 in ActDatums.
    In three fan parts, link checks left two possible readings for
    each of six curve suffixes. The feature's separate geometric
    object lists distinguished them. Rejected 2,448 changed owners
    and 6,576 changed successors in the decoded curve tables.
  - All 1,928 single-bit changes to the 121 encoded next pointers
    broke framing or the chain comparison, as did changing each
    boundary byte to one. All 121 orientation flips and 121 coordinated
    chain reorders **preserved** membership. These are isolated section
    and record checks, not whole-file admission tests. No proof of
    effective visibility, trim geometry or tessellation. Still gallery
    only.
- **CAD-12 — Creo cross-section geometry (offline):** for bar 0 and
  the four fan parts above, decoding the four-coordinate station
  arrays from the start located the owner fields without using the
  object lists. This agreed with the earlier join on all 96 curves,
  including the 18 ambiguous suffixes. The 42 surface charts (16
  planes and 26 cylinders) include all 19 ActDatums cylinders. Both
  sides of 918 stations agreed within 3e−15 in stored coordinates.
  Matching directed parameter endpoints recovered 192 links, 48
  loops and 64 three-way corners. Three outline scalars on the
  20-face part remain uninterpreted.
  - Checked cap areas from chords and signed circular segments
    against two contour integrals using only the side faces for the
    profile. Bar 0 is a radius-5, length-50 cylinder. Its calculated
    volume and area agree with the saved report within 1e−14 relative
    error. Its principal system names millimetres. All four fan parts
    instead name **Inch lbm Second**. Diagnostic cadmpeg 0.7.11
    output labels all five documents in millimetres. Do not assign
    scale to native coordinates from that label alone.
  - Three annular parts have no saved mass report and zero calculated
    volume and area fields. On the 20-face part, the reconstructed
    volume is 0.003012548700 and area 0.308933413 in source units
    cubed and squared. The report fields repeat in BasicText and
    LargeText and exceed these by about 332 and 248 ppm respectively.
    Holding the profile fixed, they imply different thicknesses
    (0.0250083 and 0.0250282 versus 0.025). The discrepancy remains
    unresolved. These checks do not establish which result is current.
  - Detected 7,344 signed parameter edits, 674 adjacent sample swaps,
    504 frame changes and 26 radius changes. Position alone missed
    64 owner substitutions. Uniform angular spacing on the 52 sampled
    arcs caught all 726 single interior omissions, but 94 evenly
    thinned sequences still passed and retained the analytic totals.
    No production reader, tolerance or measurement change.
- **CAD-12 — Creo FTC-11 native contours (offline):** read the
  VisibGeom surface and curve records independently of graphics order.
  Creo 4 and 10 give the same 14 surface frames and 32 paired curve
  paths. The four surfaces absent from the diagnostic cadmpeg list
  are two radius-31.5 cylinders (276/277), a plane at Z = 0.425 (278)
  and a torus with radii 30 and 1.5 (279), in mm. Five curves are
  missing from its topology rows: 242, 246, 248, 256 and 259. All 27
  reported owner, direction and successor pairs agreed in each save.
  - Matching directed endpoints in each surface's own parameters
    recovered all 64 next links. Following the stored contour starts
    consumed every side once: 16 loops, including two on each plane.
    The 20 corner classes have 16 three-way and four four-way joins.
    Of 424 paired stations, 258 agree in space within 3e−14 mm. At
    all **166 interior stations on the eight plane boundaries**, the
    planar side lies radially inward by 0.000000346–0.000014698 mm.
    The largest difference is on curve 248. Matching endpoints do
    not imply coincident trims.
  - Per save, the diagnostic detected 1,984 next-link changes, 768
    owner changes, 32 direction swaps and 3,392 parameter edits.
    Checking positions alone missed 96 owner changes. Monotone
    progression on the nonplanar sides caught 332 adjacent interior
    swaps but not 360 individual interior omissions. No substitute
    curves, new tolerance, display decoding or visibility inference.
    Creo remains gallery-only.
  - A separate half-turn check on both FTC-11 saves paired the 32
    curves using only rotated endpoints and surface types. Matching
    traversal signs exchanges the two sides on six of the 16 pairs.
    The face pairing preserves all 64 successors and fixes planes
    275 and 278. All 848 lifted positions per save match their rotated
    counterparts within 1.4e−12 mm, including the inward deviations.
    The check catches all 360 individual omissions and 360 adjacent
    duplications per save, but **all 180 corresponding paired
    omissions pass**. The eight planar boundaries have nonuniform
    angular steps; the preceding five-part spacing check does not
    apply. Symmetry is not proof of complete or coincident trims.
- **CAD-12 — Creo 9 display and selection boxes (offline):** the two
  BasicData outlines match each other on bars 1–6, but they are not
  the preceding segment boxes. Expanding each end of the VisibGeom
  body box by its diagonal divided by 200 reproduces 35 of their
  36 decoded limits exactly in binary64. Bar 6's lower X is eight
  representable steps farther out. This is not an exact general rule.
  - On bars 3–5 the saved body spans Y ≈ −35.006222 to +5.006222 mm.
    Starting instead with the analytic box or the six-segment box
    reproduces none of the six padded limits on each bar. Containment
    alone still passed all 72 single-step limit edits and 19 of 30
    ordered cross-file graphics-box comparisons, including 11 with
    different shapes. Do not select or measure a solid by these boxes.

### CATIA saved graphics

- **CAD-12 — PBL planar Pad (#145):** at
  `temisAP/PBL_paneles` revision `07ef71bb2f4a2e7874bf0c120b3a9b9f679a66de`,
  the complete reader opens the saved display in
  `40_M/40_M_01.CATPart`. Independently checked eight corners, six faces,
  12 outward triangles, 36 paired directed segments, area 1,120,000 mm²
  and volume 80,000,000 mm³. The part names Pad 44 as current feature;
  tool 4 points through its result to Solid 45. The additional empty
  display group 3 belongs to a GSMTool with sketch 16, not an empty
  feature list. Verified the hidden sketch, visible tool, Pad profile,
  both body references (528 and 655) to solid 542, the shell's six
  planes and loops, 24 curve owners and edge incidence. Rejected 812
  targeted alterations and eight truncations. Changes to secondary
  list tokens are not covered by the owner check. Rechecked 14 NIST,
  both supplied and 23 other public outcomes. No general Pad support.
- **CAD-12 — PBL thin Pad (#168):** at the same revision,
  `47/473/473_02.CATPart` has 49 named records and two anonymous
  ranges (636 and 294 bytes), both starting at logical zero. Walking
  the duplicated descriptors and child tables accounts for the complete
  physical partition. All 40 single-byte extent changes failed.
  - Tool 4 lists Pad 44 and material String 60. The current Pad owns
    Solid 45; profile 52 names sketch 16 under group 3. The tool has a
    mesh appearance without a global override. A follow-up diagnostic
    binds secondary references to nine child definitions, including
    three compact keys, and checks storage selectors independently of
    ownership. All 202 sampled graph changes now fail. Of 320 visual
    edits, 292 fail; the 28 accepted changes are confined to four
    numeric offsets on two hidden sketch constraints.
  - The visible scene runs 2 → 4 → 44 → 840. Group 3 has a disabled
    frame and no children. All 2,424 bit flips outside the empty
    group's sphere and the tool's 15 appearance floats failed. Three
    additional displays corroborate the repeated slot layout: the
    first list follows representation order, the fourth starts with
    the surface slot then lists non-base construction slots, and the
    fifth repeats just the surface slot. All 1,696 single-bit roster
    edits failed. A contrasting file lists 15147 instead of displayed
    12259 in the fourth list and has no fifth-list entry; do not
    generalize the rule to that layout or infer visibility from it.
    The combined offline scene, graph and geometry check returned
    a 1,061-byte mesh unchanged by six anonymous-range edits.
  - CGM bodies 718 and 840 reference solid 732. The bottom face
    reuses plane 166 and four sketch curves; their parameter payloads
    match the upper four on plane 775. Checked six loops against the
    displayed edge incidence and all 24 curve owners. Eight corners,
    12 outward triangles and 36 paired segments agree with a
    20 × 15 × 0.1 mm box (607 mm², 30 mm³ before display rounding).
    The diagnostic rejected 892 individual CGM changes. One side
    origin differs by five binary64 steps; do not widen the centered
    Pad limits.
  - All 12 edges join two linear parameter curves. Checked four
    identity maps and eight affine maps against both parameter ranges
    and lifted endpoint pairs (largest discrepancy 4.45e-15 mm,
    rounded up). The eight native vertices each join three endpoint
    records. The diagnostic rejected 234 scalar changes of 0.001 and
    124 changes to edge and corner records.
  - The packaged reader matches the prototype byte for byte. Verified
    the packed normals and directed segments, area 606.999977 mm² and
    volume 29.9999993 mm³. These are test comparisons, not measurements
    offered by the viewer. Rejected 840 scalar edits, 109 surface-table
    swaps and all 28 paired vertex-label and coordinate swaps.
    A separate one-bit-per-byte sweep of the part metadata, CGM and
    display payloads gave 9,403 refusals and 12,105 identical outputs.
    Checked 14 NIST and both supplied CATParts, 182 damaged originals,
    six truncations and cancellation. All 422 package tests passed.
    No graphical verification during recovery.
- **CAD-12 — PBL sleeve, initial blocker (resolved in #159):** in `42/424/424_07.CATPart`
  the Shaft output feeds two successive Thread features. Allocation
  37640 selects six native faces. All 184 triangles pair, but radial
  normal error exceeds 0.0001 on 12 of 52 outer and 24 of 40 inner
  handles (maximum 0.0002472). Do not reconstruct threads or loosen
  the normal check.
- **CAD-12 — PBL root appearance (#146):** `43/43_02.1.CATPart` has
  the appearance block and material string on the part instead of the
  tool. Of 236 handles, eight repeat a position and normal across the
  matching halves of the bore, chamfer and outside wall (2/4/2).
  Verified all 372 triangles byte-for-byte against the earlier separate
  228-handle example. Rejected 1,409 targeted changes and eight
  truncations. No welding or material interpretation.
- **CAD-12 — alternate small washer (#147):** in
  `43/431/431_06.CATPart`, eight diagonal bore samples exceed the normal
  tolerance. The existing three-pass signed-word encoder reproduced all
  204 curved face samples, including the eight outliers. Only ID 127
  follows the two String/Material selectors; the later EA occurs inside
  the reference repeated on the root. No global ID bound. Only the base
  rim has a shifted curve and matching marker pair. Checked 156 stations,
  312 triangles, 936 directed segments and polygonal volume to within
  0.000001 mm³. Rejected 1,300 alterations, 352 low-bit word changes
  and eight truncations.
- **CAD-12 — sleeve normal encoding, diagnostic only:** six passes
  using division matched 88/92 handles. Multiplying the integer by the
  binary32 reciprocal of 32767 before rounding to binary32 instead
  reproduces all 415 bytes, including the four near ±90°. Of one through
  ten passes, only six matched every handle. Derived station angles from the
  two original cylinder intervals, matched 92 positions and detected
  184 low-bit word changes. The same reciprocal rule with three passes
  retained all 204 small-washer samples. Matched six face tags, eight
  loops, 12 displayed edges, eight vertices and 24 endpoint parameter
  uses. Four vertices share a parameter across arc halves.
- **CAD-12 — sleeve scene and history, diagnostic only:** the three
  six-face shells retain the same carriers and loops. First the two
  outside face IDs change, then the two bore IDs. The displayed shell
  is the last one. Checked the root, empty sibling, tool, Shaft profile,
  both Thread inputs and outputs, final Solid and properties against
  the 120-row feature graph. The visible tool has a mesh style; the
  sketch has its own hidden flag. The last Thread also names a design
  table, which is not evaluated. Initial checks missed 66 graph edits.
  Fifteen secondary list references match the corresponding child
  definitions, including the repeated sketch reference; six storage
  selectors are fixed. With these checks, rejected 471 scene and 528
  graph/visual byte changes.
- **CAD-12 — saved sleeve (#159):** verified the three shell rosters,
  active scene and feature links, trimmed supports, endpoint parameters,
  packed normals and directed boundaries. All 552 directed segments
  pair across 92 positions. Packed area and volume agree with the
  26/20-sided polygon formulas within 0.000003 mm² and 0.000001 mm³.
  Of 4,177 mutation trials, 3,750 were refused and 427 produced identical
  mesh bytes. All 286 further history, parameter and secondary-key trials
  were refused. Six truncations and closed cancellation pipe returned no
  mesh. No inferred thread teeth, native dimensions or new GUI checks.
- **CAD-12 — positive-axis sleeve (#178):** PBL `43/43_01.CATPart`
  opened with 232 saved triangles. The 96-row graph links Shaft 101
  through Threads 114 and 170. Verified 32 outer and 26 inner stations
  per end, two-pass packed normals, opposite face and shell senses,
  696 paired directed segments and polygonal area and volume against
  independent ring formulas. Two altered support-list fields initially
  passed. The reader now checks both intermediate limit and support
  groups on both sleeve layouts. It rejected 1,296 individual list bit
  flips and 791 targeted changes. Across 28 public CATParts only the
  new sleeve changed; 15 earlier meshes stayed byte-identical. Six
  truncations and closed cancellation pipe returned no geometry.
- **CAD-12 — second direct Solid (#179):** PBL
  `43/432/432_03.CATPart` has 26 face locators in reverse shell order.
  The diagnostic caught 8,528 locator bit flips. Native cylinder trim
  limits reproduced all 326 curved handles across 362 face uses, with
  projected XY discrepancies below 6e−13 mm. Comparing dominant axes
  after binary32 rounding resolves the two equal-magnitude ties.
  All 584 minor words match two passes; 910 word/tag edits failed.
  Rational Bernstein checks on decoded plane coordinates put 61
  quintic spans on 20 trims within their individual radial tolerances
  and confirmed clockwise traversal. The reader checks the active
  Solid and material links, 30 loops, 72 joints and 144 endpoint
  records. Twelve seams have three charts. The packed preview had
  330 single-cycle vertex fans, 1,992 paired directed segments and
  two holes per cap. Neither cap had crossing edges in 108,216
  nonincident pair checks. Of 1,880 altered native records or fields,
  1,875 failed and five tiny changes produced identical packets.
  All 643 tested 0.001 mm coordinate shifts failed. Of 28 public
  CATParts, 16 earlier packets were identical, 11 refusals held and
  only this part changed. Saved geometry only, not dimensions.
- **CAD-12 — mixed 17-face PBL part (#165):** 778 triangles
  with 2,334 paired directed segments. Four binary32 encoding passes
  match all but four curved samples using rounded positions. On the
  sphere, latitude ±9π/26 and longitude ±π/7 reproduce the four
  positions and both minor words exactly.
  - Both type-42 carriers give the center, basis, radius and angular
    intervals. Each has 15 points on the cylinder join (14 intervals)
    and 12 interior latitudes at each of seven further longitudes
    (13 intervals between poles). Together these account for all
    198 face uses of 184 distinct spherical handles, including the
    shared seam. The predicted positions agree within 1e-12 mm after
    binary32 rounding. All normal tags and minor words match. Flipping
    each sign and minor word separately changed or invalidated the
    decoded normal in 544 trials. All 338 spherical triangles face out.
  - Rebuilding paths from opposing triangle segments gives 37 edges
    and 24 corners. Face incidence alone permits **four** assignments.
    Evaluating both native parameter lines on each of six cylinder
    seams leaves one. All 37 stored polylines and 24 labeled positions
    independently match it, including the split joins to the sphere.
    No single reversed seam anchor or substitution of another endpoint
    survived (12 and 1,702 trials respectively).
  - Still refused. Edge 357 on the radius-2 shoulder pairs a cylinder
    line with type-32 plane curve 361. Its eight stations have point,
    tangent and apparent second derivative arrays. Quintic Hermite
    interpolation sampled at 1,001 places per span misses the circle
    by up to 0.000001524 mm. Using half the third parameter as the
    angular span after the quadrant matches all 18 display positions
    after rounding; using the second parameter directly misses one.
    Numerical agreement does not establish that parameter rule or the
    trim semantics.
  - A second check avoids guessing the spacing. For all eight type-32
    plane trims, type-37 joints repeat both parameter ranges, and the
    16 endpoint records match the line limits and first/last local
    knot coordinates. Under the quintic Hermite interpretation, exact
    rational Bernstein coefficients bound the radial error over all
    48 spans below 0.000003791 mm in the projected plane coordinates.
    Each bound is smaller than its joint's repeated scalar, whose
    meaning is not independently established. The angular derivative
    has one sign throughout. All 135 display point uses follow the
    expected half-circle in order and their binary32 rounding intervals
    intersect the analytic radius. The offline checks rejected 336
    individual point/derivative perturbations, 111 neighbor swaps and
    1,376 endpoint/joint byte changes. This tests correspondence, not
    the original sampling algorithm or a general curve decoder.
  - All 37 selected edges join to distinct type-37 records via both
    endpoint parameters. All 74 parameters match their curve limits
    and the exact lists at 24 corners. Six cylindrical seams have a
    third parameter curve; the other 31 joints have two. Affine maps
    include reversed sphere joins and a factor of 50 between the
    cone and cylinder charts. Lifting the 72 line/arc charts at 65
    stations per chart gave at most 1.008 × 10⁻⁹ mm disagreement
    within a joint. This comparison excludes the eight type-32
    charts checked separately above. Projecting 297 display path
    points onto the incident line/arc charts gave 471 ordered matches
    within 0.000000437 mm. The largest residual was on sphere seam
    571, also checked independently against the rounded grid. Rejected
    177 coordinate/direction changes and 3,307 single-bit changes in
    parameter and corner records. The offline probe uses specific
    plane frames; it does not validate arbitrary carrier orientations.
  - The active feature and main tool both name MechanicalTool 9. Its
    sole result is Solid 28. Each of 17 FeatureRSUR rows links through
    a BrpRsur to a ShortBrpLocation referencing that solid, with labels
    `2(E,*1)` through `2(E,*11)` in hexadecimal order. The selected
    191→192→193→194 shell roster equals the ordered display face IDs.
    Rejected 614 graph and locator payload changes.
  - The selector difference tracks encoding: the existing feature
    selector rule (compact byte minus 0x34, extended 0x32 word minus
    one) matches 47 compact visual keys here, 39 on the centered Pad
    and 54 extended keys on the sleeve. The 17 face rows each pair
    FeatureForColor with VPMesh. The existing NoShow test marks planes
    3/5/7 and axis 27, not tool 9 or solid 28. A strict offline packet
    check rejected all 2,536 single-bit changes in the 317-byte visual
    stream.
  - **Scene and face ownership:** the separate CATMFBRP table binds
    owner 40 to Solid 28 and body 191. Its 17 children (42–58) list
    locator numbers 17 down to 1, each paired with the corresponding
    native face ID. The numbering, not table order, agrees with the
    hexadecimal labels and the shell and display rosters. The other
    four owners link planes 3/5/7 and axis 27 to bodies 3/41/79/121.
    The single visible slot, four scene frames (2 → 9 → 28 → 191)
    and bounding sphere agree. Rejected 136 face swaps, 136 paired
    locator/face swaps, 766 table edits, 191 scene edits and four
    datum substitutions in the offline check.
  - The existing shell reader accepted 19 loops. Across all 74 edge
    uses, three bits agree with displayed boundary direction, increasing
    curve parameter along the native edge, and increasing parameter
    along the loop after applying face sense. All loops close and all
    222 bit flips failed. The display has 20 circle, 16 line and one
    empty edge support (357, checked separately above).
  - Before integration a copied Rust mesh decoder accepted the
    packed 778 triangles (391 distinct positions, 2,334 paired directed
    segments, minimum normal cosine 0.98646), without measurement
    authority. The #165 packaged reader produced the identical packet
    and the asynchronous loader now opens it. The bounded reader checks
    compressed plane and cylinder bases, cone and sphere frames,
    joint and endpoint records, all locator bindings and loop senses.
    Of 4,650 integrated changes, 4,262 failed, 383 retained identical
    bytes and five changed signs at zero or near zero (maximum absolute
    output scalar change below 4e-16). Separately, all 222 loop-bit
    changes failed. Metadata tests refused 16,576 CATMFBRP bit flips,
    2,536 visual bit flips and 272 locator or face swaps. All 14 NIST
    outcomes and both supplied CATPart packets held, 182 damaged
    originals and six truncations failed, and cancellation produced
    no mesh. Package: 216 Rust and 197 Python tests passed. No GUI
    verification during recovery; no native measurement authority.
- **CAD-12 — larger CATIA displays, still blocked:** read all face
  packets through the first boundary table in five more NIST scenes.
  CTC-02/04/05 and FTC-07/08 have respectively 112,898, 44,500, 30,214,
  17,974 and 12,408 triangles. Every directed edge has exactly one
  reverse by saved position. That does not verify surface ownership:
  CTC-05 has opposing normals under the mechanical-tool interpretation,
  FTC-07 and FTC-08 have unresolved shading and scene records.
  CTC-04 has 16 unresolved scene entries. CTC-02 exceeds the current
  triangle limit. Do not treat a wider count field as sufficient.
- **CATIA edge cross-check:** in those five scenes each face index
  on an edge is independently encoded: a byte below 255 or a 255
  marker followed by a little-endian 32-bit index. Verified 3,485 wide
  indices, both directed trim uses on all 4,491 edges and all 2,814
  endpoint records through the ends of both streams. This resolves
  index framing only, not the surface or visibility checks above.
- **CATIA FTC-07/08 placement and rounding checks:** the two other
  visible allocations in each file match complete 376-byte coordinate
  triads, not more solids. FTC-07 has two one-child groups. FTC-08
  has a separate empty frame after a one-byte marker, then one group
  with both triads. The marker and effective visibility still need
  verification. All 823 and 1,458 sampled sphere distances respectively
  are consistent with independently rounded binary32 centers, points
  and radii. Interval checks on the aligned axes also account for the
  16 cone and 11 torus outliers in the FTC-07 prefix and the 106 torus
  and 30 cylinder outliers in FTC-08. This does not explain the normals:
  23 handles already disagree in that prefix, and all 14 discrepant
  FTC-08 handles have a coincident handle on a second curved face.
  Neither analytic normal matches the discrepant stored direction
  within 0.0001. On the two seams with face 192, spherical faces
  163 and 177 repeat exactly the same decoded normals at nine
  stations (9° through 81°). Both disagree at the same seven stations;
  averaging the two analytic directions at each point does not explain
  them. FTC-07 also has 20 faces covering 2,560 triangles without
  analytic payloads in the display roster. Do not weld those seams
  or widen the normal test.
- **CATIA FTC-08 seam ownership (offline):** the selected CGM shell and
  CATMFBRP records account for all 270 display face IDs. The loops on
  both sides of edges 696932 and 696605 reference quarter turns. The
  two sphere sides repeat the same normal codes at all 11 stations.
  Truncating the ideal 9° grid reproduces 18 of 18 interior cylinder
  word pairs but only two on the spheres. All 14 discrepancies are
  sphere-side. The binary64 carriers change expected directions by
  at most 0.00000181 and leave all 14 failures. A common divisor cannot
  fit the words at 63° (at least 32782.22) and 9° (at most 32750.37).
  Neither an affine angle adjustment nor the tested triangle-normal
  averages account for the differences. Exchanging the coincident
  normals just moves the failures to the cylinder. FTC-06 CT5290 still
  passes and FTC-08 remains refused.
- **CATIA FTC-08 sphere normals explained (offline).** The two sides
  use different parameters. For edges 696605 and 696932, start with
  the type-24 cylinder curve on the 9° grid. Its positions round to
  all 22 saved points. Interpolate the 23 parameter pairs in each
  type-37 joint (696591 and 696918), then evaluate the type-29 curve
  in the sphere frame for the normal. One binary32 conversion and
  truncation after scaling by 32767 reproduce all 44 tags and word
  pairs across the two sides, including the 14 prior discrepancies.
  Maximum decoded normal error was below 0.000055. The station words
  alone missed 110 of 184 changes of ±0.0001 to map values. Checking
  the full knot pairs caught all 184; all 88 single-word low-bit
  changes also failed.
  - At all 46 knot pairs the lifted points agree within 8e−14 mm.
    Between knots, the separation at corresponding parameters reaches
    0.0013035 mm at the 63° station. In the ideal quarter-circle frame,
    longitude offset `b` from the top maps to central angle
    `atan2(√2 sin b, cos b)`. Its derivative is `√2 / (1 + sin² b)`.
    Solving for equal angular rates on each linear span and separately
    sampling 2,001 points per span gave a peak near 0.001731 mm.
    Nine of 22 spans per joint exceed the repeated 0.001 field.
    This is not a gap between the underlying circles or proof of
    what that field bounds. Do not move positions to fit the normals.
  - Matched all 705 native edges to the two displayed faces and
    the loop curves to their joint references. The 442 corners link
    all 1,410 endpoint records. Twenty additional type-4 references
    match one sphere support each. On the observed plane layouts,
    their parameter pairs reproduce those corner positions after
    binary32 rounding. This does not verify every trim or loop sense.
  - The unchanged reader still rejects the three-slot scene before
    shading checks. The extra marker, effective visibility and wider
    scene layout remain unverified. No new preview or measurement
    source.
- **CATIA FTC-08 feature path (offline).** Part 2 selects MainTool 3.
  Its output refers to Pocket 14920, not the last listed sketch
  14719. The Pocket consumes EdgeFillet 11092's output and names
  Solid 14921. CATMFBRP entry 47983 binds that solid to allocation
  702735 and all 270 display faces. CurrentFeature is instead GSMTool
  19000, which lists a plane. Group 6215 owns AxisSystems 6243 and
  6268; both saved triads pass the placed-axis check.
  - The existing tool style reader stops at FeatureRSUR 20277.
    Recognizing one additional key, `FeatureForColor` with tag
    `0x81`, let the diagnostic consume all 3,558 visual records.
    Checked 15 selected global-style values or absences, including
    1 for the main tool, 0 for the Pocket, 9 for CurrentFeature and
    1 for the axis group. Detected 22 flag changes and 32 scene ID
    changes. These are stored codes, not a proof of effective visibility.
  - The empty frame after the solid has ID zero, which does not
    identify any of the 3,558 entities. Its preceding byte is
    `01`. The table's high value (22,404) is 11 above the maximum
    entity ID, outside the existing tool layout's range. Keep this
    scene refused rather than ignoring the frame or inferring the
    active solid from CurrentFeature.
- **CATIA FTC-08 axis ownership (offline).** The extra frame is
  `01 00` followed by the same 46-byte empty record checked in
  `tools/catia_mesh.py` by `ring_scene`. Among 41 distinct CATParts,
  12 had this payload, 24 times in total. Each run starts with
  index 0 or 1 and advances by one. In FTC-08 the frame occupies
  the second of three root child positions, between the tool and
  group 6215. The diagnostic consumed the entire scene framing and
  rejected all 384 single-bit changes in this record. This establishes
  its length and position, not the meaning of the index.
  - The part CGM header lists one solid and ten axis allocations.
    Joined all ten through CATMFBRP to their AxisSystem and containing
    group. Each has three native plane faces. Their loop edges lead
    through type-36 joints to three type-14 lines. The origins and
    directions derived from the lines round to the two displayed
    triads for allocations 703500 and 703582 in group 6215.
  - Four other allocations in groups 6217, 6219 and 6221 give the
    same rounded triads. Substituting each other allocation for each
    displayed one, including changing the display roster and auxiliary
    IDs, passed four of 18 times without the owner check and zero
    times with it. Identical placements are not interchangeable.
    Effective visibility, the entity high value and full trim checks
    remain open. No new preview.
- **CATIA FTC-08 loop order and bounds (offline).** Matched the 270
  shell orientation bits in native roster order to the labelled
  display faces. All 325 native loops close using the stored vertex
  IDs. Their 1,410 edge uses cover the 9,786 directed display boundary
  segments exactly once. Starting from the displayed side in native
  endpoint order, reverse for a negative shell sense and reverse again
  for loop control `c1`. Omitting the latter breaks 12 loops. Closure
  alone cannot choose the direction of the 40 two-edge loops.
  - Reproduced all 4,230 packed occurrence bits. The low bit compares
    the displayed side with the shell and local face senses. The next
    bit agrees with relative chart direction. The last compares loop
    traversal with the edge direction adjusted for that chart. Checked
    the same rule on FTC-06 (187 faces, 226 loops, 952 uses). Its two
    negative affine slopes on second charts distinguish the direction
    check from simply assuming increasing maps. Flipping each bit
    separately broke the comparison in both files.
  - For all 118 longer FTC-08 loop trailers, evaluated extrema over
    the stored parameter rectangle on 86 cylinders, 20 spheres and
    12 tori. Expanding each Cartesian interval by 0.1 mm before
    binary32 rounding reproduced all 708 bound words exactly. The
    same check matched 32 FTC-06 trailers. Moving any one FTC-08
    limit inward by 0.01 changed the box, but 470 of 7,770 ordered
    substitutions of different rectangles on the same carrier type
    preserved it. Bounds do not establish trim identity. Full curve
    checks, visibility and the scene and entity gates remain open.
    No reader change.
- **CATIA FTC-08 saved edge positions (offline).** Starting from the
  previously joined topology, supplied the display station counts but
  no display coordinates to the curve evaluation. Sampled each joint's
  first curve in native endpoint order. At a corner, used the first
  stored connection: 437 endpoint records and five sphere anchors.
  All 442 corners and 5,598 positions on the 705 edges matched the
  packed binary32 coordinates. Each edge matched in exactly one order;
  353 display sequences ran backwards. The comparison detected 16,794
  single-coordinate changes and reversing the interior samples on
  all 326 edges with more than one interior point.
  - This does not make the adjacent trims interchangeable. Across
    the 1,410 face uses, all 8,376 interior samples matched, including
    the two great circles evaluated geometrically rather than by
    interpolating shading parameters. Of 2,820 endpoint evaluations,
    40 differed near zero by at most 1.8e−15 mm and 12 differed at
    four corners on edges 684530 and 684544. At both ends of each
    edge the two lifted positions differ by about 0.0000300421 mm.
    The distance equals two repeated values on that joint. This
    does not establish a general tolerance. Choosing the lowest
    connection ID instead of the first missed nine corners; choosing
    the last missed eleven. The first-connection rule also matched
    eight corners on six FTC-06 control edges, not a full second part.
  - Of the 470 rectangle substitutions above, 446 changed the limits
    by at most 4.27e−13. The other 24 shifted a torus by one full
    turn. Their unwrapped U intervals are disjoint from the recovered
    edge ranges even though the 3D boxes agree. Trim endpoints give
    the saved limits within 3.17e−13 on 116 of 118 rectangles. On
    spheres 696996 and 697164 the saved lower V extends about 0.0284003
    below the curve minimum. That extension remains unexplained.
    This verifies sampled positions, not continuous agreement between
    trims or effective visibility. FTC-08 remains refused.
- **CATIA FTC-08 between display stations (offline).** Starting at
  solid allocation 702735, followed 325 loops directly in the native
  CGM stream without reading display coordinates or station counts.
  The 705 edges reduce to 379 lines and 326 circular arcs. On 22
  edges both uses reference the same curve rather than independent
  definitions.
  - Compared linear endpoint differences or the centre, initial
    radial and tangent vectors, and sweep of each arc. Bounded the
    contribution of sweep differences by the angle difference times
    the sum of the vector lengths. Included residual chart drift.
    For the two great circles used the nonlinear angular relation
    above, not the piecewise-linear map used for shading.
  - For 703 edges the resulting full-span separation estimate was
    below 7.73e−13 mm. On 684530 and 684544 the two lines stay about
    0.0000300421 mm apart over their entire 3.429 mm length, in
    opposite Y directions relative to plane 683831. This is not a
    corner-selection error. Do not weld those seams or treat either
    repeated joint field as a general tolerance.
  - Repeated with 35- and 60-digit interval arithmetic after binary64
    parameter decoding. Direct carrier evaluation at 46,530 positions
    agreed with the reduced forms within 5.73e−14 mm. All 652 trials
    taking the complementary arc or adding a revolution retained both
    endpoints but failed the span check. Shifting only the starting
    phase by one turn preserved all 326 traces. Geometry alone still
    cannot verify the unwrapped chart, the two lower V extensions,
    effective visibility or the intended joint tolerances. No reader
    or measurement change.
- **CATIA sphere bounds across three parts (offline).** All 14
  type-29 curves in the primary CGM streams of CTC-04 (ten), CTC-05
  (two) and FTC-08 (two) have the same distinction. The curved trim
  and both straight chart boundaries give a minimum V within 2.41e−14
  of zero. The saved rectangle extends 0.0284003 to 0.0730012 below
  it. Using the stored rectangle reproduced all 84 binary32 box
  limits; using the curve minimum instead changed 24, at least one
  on every face. The margin affects the box, not the curve.
  - Twelve curves meet cylinders; the two in CTC-05 meet constant-U
    sections of tori. All 278 parameter pairs agree in 3D within
    6.4e−14 mm. Using the nonlinear angular relation with each curve's
    own gain matched 3,598 positions within 7.8e−14 mm. Linear
    interpolation between pairs instead exceeded the repeated 0.001
    field on 148 of 264 intervals, peaking at 0.008716 mm or less.
    All 1,112 single-parameter edits of ±0.0001 failed the comparison.
  - In CTC-04, four 5 mm spheres with the same gain have matching
    lower margins within 1e−14, but their peak interpolation errors
    differ by up to 0.000295 mm. Swapping lower limits between the
    five radius/gain groups changed the box in all 152 trials. All
    30 within-group swaps and 28 single-step changes preserved it.
    Neither the boxes nor interpolation errors establish how to
    derive the margin. No new layout, tolerance or visibility rule.
- **CATIA FTC-08 independent result roster (offline).** The declared
  `CATBRepModeContainer` names 19000 in the current-feature position.
  Its eight root entries include all six construction groups, including
  the three with non-displayed axes. Only MechanicalTool 3 has a
  nonblank result, Solid 14921. This agrees with the Pocket and
  CATMFBRP joins above. It is not a list of visible objects.
  - Matched all 182 node positions to the ordered groups, reference
    planes and 40 tool members, including 31 solid results. The 13
    sketches name 164 elements. Two are owned through projected set
    11898 under sketch 6343 rather than directly. Matched 278 nonblank
    entity/key pairs to the feature definitions. All 18 paired axis
    ID/key exchanges preserved individual keys but broke the ordered
    join. The initial check detected a one-bit change in 986 of
    1,150 positions, leaving the sketch values below unexplained.
  - The counted arrays consumed all 41 distinct samples. The same key
    interpretation matched all nonblank pairs in 20, was incomplete
    in 11 and had no feature-table comparison in ten. Among 31 parsed
    tables, 18 high values equalled the largest entity ID; the other
    gaps ranged from 1 to 420. Changing FTC-08's high value to 22,393,
    22,403, 22,405 or 23,000 preserved the entire entity/key join.
    The result roster cannot validate that field. No gate changed.
- **CATIA FTC-08 sketch report numbers (offline).** All 164 remaining
  words match the named `ReportName` fields of the corresponding
  sketch elements in CATPrtCont. They are not positions or unique IDs:
  the two children of projected set 11898 both report 3. The feature
  lists reproduce element order. Eight more points with report numbers
  belong to eight Hole-owned sketches outside this roster.
  - The combined check detected a low-bit change at every one of the
    1,150 word positions. It also caught all 5,248 individual report
    bit changes in the roster and 1,424 in the encoded feature values.
    Swapping two complete element/key/report triples within a sketch
    preserved all individual matches but broke list order in all 3,793
    cases. Changing both copies of element 6668's number from 2 to 1
    still passed. Agreement does not establish historical correctness.
  - Across 41 distinct files, nine had no entries. All 1,811 values in
    the other 32 matched, including 33 with an extra field-type byte.
    Four tables had one ambiguous unrelated row each. Compared only
    rows where the least and greatest ordered ID assignments agreed
    on both ID and offset, without assuming the table high. This checks
    report numbers, not every key, effective visibility or continuous
    trims. FTC-08 remains refused.
- **CATIA construction groups and displayed axes (offline).** Compared
  65 AxisSystems directly under 28 GSMTool groups in CTC-02, both
  FTC-06 files, FTC-07/08/09 and both FTC-10 files. Matched membership,
  part-side CATMFBRP allocations, CATSeeBodyCont slots and placed
  scene frames. Axis codes 196 and 197 occur with and without saved frames.
  All 20 under groups with VPGlobal 1 had frames, none of 43 under
  groups with 9 did. The two FTC-10 instances under group 1435 also
  had frames **without a group VPGlobal**. Requiring 1 everywhere
  would miss them. Both fail the plane check: four absolute dot
  products per triad are about 2.57e−12 instead of zero.
  - Changing the group classification broke all 28 comparisons, as
    did all 1,408 single-bit edits to frame axis and slot IDs. Of
    269 pairwise allocation exchanges, 144 broke the display join.
    All 125 exchanges between two absent axes went undetected by
    that check alone.
  - The diagnostic handles additional style records and FTC-09's
    drawing declaration number 12 instead of 11. This is a comparison
    of saved group membership with saved frames, not a general rule
    for inherited visibility, other parent types or the active solid.
    No reader or tolerance changed.
- **CATIA coordinate planes (#226):** require the ordered diagonals of
  each construction plane to recover the two positive labelled axes.
  Swapping them used to pass all 60 plane checks in the 20 coordinate
  systems of the six supported NIST parts. All now fail. One packaged
  swap per triad failed; on one per file the prior package returned the
  unchanged mesh. Offline, all 120 recovered directions agreed with the
  native lines shared by adjacent plane loops within 1e−7.
  - Adding a subnormal coordinate to 1 in floating point lost a real
    change on a tilted axis. Use exact integer multiples of 2⁻¹⁴⁹.
    Of 11,520 single-bit plane edits, 1,348 passed before and only 118
    zero-sign changes pass now. All 420 nonidentity signed permutations
    failed. Separate edits of axis lengths still pass in 196 cases
    without changing direction. The existing length limits remain.
  - Both FTC-10 revisions: allocation 31907 leads to three line joints.
    The Y and Z direction dot product is already about −3.628e−12 in
    the native binary64 lines. Their directions and the six diagonal
    vectors calculated from the three lines reproduce the binary32
    display. The nonzero dot product is not just display rounding.
    No tolerance change or new layout. Six NIST and 16 local packets
    were byte-identical; eight NIST and 193 local refusals held.
    All 125 background loader outcomes held, 273 Rust and 297 Python
    package tests passed. No live desktop checks.
- **CAD-12 — V5R21 rounded Pad:** the cotter key opens independently.
  Its current Pad owns one Solid and consumes one hidden sketch. Verified
  the final CGM allocation, four planes, two half-cylinders, 12 edges
  and eight native vertices. All 108 saved oriented triangles match the
  separate STL. Refined the four circular trims together with the caps;
  the packed display remains closed with all 56 original positions.
- **CAD-12 — V5R21 stepped support (#129):** the public gear support
  opens in 3D without the assembly or its linked parts. The separate
  STL matched all 348 oriented triangles and 176 distinct positions
  within 0.000007 mm after packing. Verified both shaft levels against
  the original carriers, including 18- and 24-station normal encodings.
  The isolated loader returned no measurement source. Only this part
  changed in the 31-case CATPart comparison. Rejected 1,060 support
  alterations, 2,491 socket alterations and 182 earlier damaged inputs.
  All 346 package tests passed. GUI verification remains pending.
  The CATProduct remains a structure inventory, not a 3D assembly.
- **CAD-12 — CATPart display bounds (#203):** require the 63-byte
  graphics header and compare all six limits with the unscaled saved
  coordinates. On both NIST FTC-06 files only Y max differed:
  97.790008545 versus 97.790000916 mm, one binary32 step outwards.
  An inward step always fails. Check before refinement: 66 new
  positions on the cotter key and 1,166 on FTC-11 CT5315 extend
  beyond the sampled box by up to 0.182282 and 0.020857 mm respectively.
  The box is not a clipping plane or a native measurement.

  Preserved 16 local, six NIST and two supplied packets byte for byte
  and 193 local plus eight NIST refusals. Each previously accepted
  packet still passed the old reader with one altered limit; all 24
  damaged copies now fail. Checked 288 separate limit edits, all 186
  two-extent splits of three synthetic headers and 102 malformed
  variants. First integration sweep exposed a missing argument for
  compact rings; fixed and reran. Packaged helper: three synthetic
  opens, six clean refusals and all 125 loader outcomes unchanged.

  Package: 253 Rust and 276 Python tests. No GUI during recovery.
  No new layout. On 17 V5R21 archives the four bytes after the geometry trailer's
  upper address matched the graphics time field in 14. The other
  three differed by 502, 740 and 220,673 seconds; the latter two
  yielded supported previews. Unsupported 484_01 matched both time
  and box (442 handles). Do not require time equality or infer
  currency, effective visibility or complete trailer semantics.
  Other archives have variable-length fields before the six doubles;
  the same four-byte offset does not generalize.
- **CAD-12 — CATIA V5R21 allocation counts (#195):** for the existing
  71-byte headers, require the allocation count and byte run to end
  together before returning the last record. Pad stops there without
  asking for another record. Checked sparse addresses and 93 synthetic
  count boundaries. Across 209 distinct local CATParts, 16 preview
  packets were byte-identical (14 took this path) and 193 refusals
  held. All 294 altered counts failed, including 186 previously
  accepted, as did 336 marker edits. All 518 package tests passed;
  125 background loader outcomes were unchanged. No new layout.

  Separately checked those 16 packed meshes (6,430 triangles) as
  exact binary32 coordinates scaled to integers. All were connected
  with positive signed volume, opposite directed edge pairs and one
  cycle around each vertex. Of 59,213 triangle pairs with overlapping
  boxes, none met beyond the shared vertex or edge. Used separating
  axes including in-plane axes, opposite-side tests at a common
  vertex and a coplanar side check at a shared edge. Checked 936
  synthetic orderings. The unsupported 484_01 mesh passed the same
  intersection checks on 6,043 pairs both before and after diagnostic
  packing. These checks cover saved or packed triangles, not the
  analytic solid or all CATParts.

  Extended the packed intersection check to the six supported NIST
  parts (186,686 triangles, 4,374,079 candidate pairs) and both
  supplied parts (27,588 triangles, 286,234 pairs). No intersections
  beyond shared vertices or edges. The first Python sweep reached its
  CPU limit after one NIST mesh. A fixed-width integer implementation
  scaled normalized binary32 coordinates by 2^149, with 1,024 bits
  for products of up to four coordinates and their sums. Compared
  with Python on that first mesh, both supplied parts, the 16 earlier
  packets, 936 synthetic orderings and 2,981 generated pairs.

  On each of those 24 previews the packed triangle normals had
  positive dot products with all three stored output normals. The
  saved and packed surfaces each had one connected shell, paired
  directed edges, cyclic vertex links and positive signed volume.
  Euler characteristic was unchanged per file and every original
  position survived normalization and binary32 packing. The six
  NIST previews went from 44,872 to 93,257 distinct positions summed
  per file. This does not verify onscreen shading or native dimensions.
- **CAD-12 — V5R21 PBL 484_01 (offline only):** the larger companion
  of the chamfered washer uses a three-byte selected allocation,
  a record start at 72 and a B5 address step. With that diagnostic
  framing, walked 1,373 allocations. Slot 1477922 leads to a roster
  of 31 faces. The 34 native loops identify 72 two-sided edges and
  46 corners. All 800 display triangles (442 handles, 402 positions)
  have reverse partners for each directed side. Both edge tables
  consume every inter-face segment, with the original edge ID, both
  face owners and both ordered endpoint IDs agreeing with the native
  topology. Rejected 72 endpoint reversals and 5,112 redirects to
  other ordered endpoint pairs. All 46 native corner parameter sets
  agree with incident edges, covering 141 distinct parameter records.
  Three pairs of edge ends therefore share parameters; do not assume
  a unique parameter per end. No reader change.

  The root selects tool 9, whose result is Thread 810 → Solid 811.
  BRP owner 46524 binds 811 to the sole listed allocation with 31
  matching face locators (29 inherited). The visible scene branch
  164 → 356 contains no mesh. In the feature graph both tools belong
  to the root: Intersect 404 takes 356's result in 164, then Remove
  407 takes 164's result in 9. The offline probe rejected 26 changes
  to selection, visibility, operands, scene or allocation links.

  All 31 surface packets passed face checks. The native shell senses
  agree with display signs. On eight plane/cone joints, 36 station
  uses (34 handles) round exactly from the plane quintic at knots or
  span midpoints. The paired cone chart, not the rounded XYZ angle,
  supplies their normals. The maximum separation sampled at tenths
  reproduces each recorded deviation within 1e-14 mm; two midpoints
  exceed it. Combining those chart normals with carrier normals and
  axial/radial torus limits reproduced all 442 tags and 736 signed
  words with three encoding passes. All 1,178 individual tag/word
  edits failed comparison.

  For those eight joints only, bounded the chart separation across
  20 full quintic spans. Used Bézier first/second differences for
  each chart, including the cone's changing radius and angular rate,
  to bound deviation from the chord of the separation vector. With
  a 1e-11 mm numerical margin, 20,590 subintervals stayed below
  0.000008 mm; 60 translated-span controls failed. This diagnostic
  ceiling is not a new reader tolerance or a claim that the recorded
  sampled deviation bounds the curves. Remaining trims, nested joints,
  procedural supports and complete graph/archive validation are open.

  Further loop checks resolve the apparent nested joints: 16
  parameter records repeat their own joint ID and value rather than
  naming a second joint. Both ends of every edge name the same joint;
  the 64 distinct joints reference the same 119 trim curves as the
  loop uses. Reconstructed all 144 three-bit loop entries using the
  displayed direction, shell and local face senses, sign of the
  joint-to-chart map and parameter order. Six uses reverse chart
  direction. All 34 chains close; all 432 individual bit edits failed.

  Three endpoints lie outside recorded joint intervals. On edge
  1476431 the knot-relative start equals half the full ten-station
  spline domain, 0.0000138391 parameter units before the stored trim
  limit. Subdivision from that start reproduces all 16 interior
  binary32 positions and the final corner; using the trim limit
  misses the first two interior points. Neither predicts the initial
  corner: the half-domain point misses it by about 0.00001056 mm.
  Bernstein checks on all nine quintic spans give clockwise travel
  and radial error below 0.00000015 mm about the 1.6 mm circle;
  108 control-coordinate perturbations failed. Radial agreement does
  not establish endpoint correspondence. No clamping or admission.

  Independent endpoint check: the four torus seams each have two
  meridian charts. At 65 stations per seam their lifted traces agree
  within 4e-15 mm. Across eight corners the 16 endpoint comparisons
  pass within 1e-7 mm; 48 single-coordinate changes fail. For both
  ends of 1476431 and the adjoining arc 1476465, both meridian
  charts and the torus parallel limits agree within 1e-14 mm.
  Their Y/Z values round exactly to the saved corner coordinates;
  X is zero on the incident plane. This corroborates the displayed
  corners, not the out-of-range parameter values on the other chart.

  On eleven circular edges, including the other two out-of-range
  cases (1476465 and 1476545), evaluating between edge parameters
  reproduced all 158 interior binary32 points. Using joint limits
  instead missed 24 points on four edges. Expressing both charts as
  a center, two radial vectors and a signed sweep gave a numerical
  separation bound below 8e-12 mm after aligning direction. Rejected
  1,520 chart and display perturbations. This compares the two arcs
  over equal fractions of travel, not the stored parameter map.

  Lifted all 141 distinct endpoint records through their first
  chart. For 121 the rounded coordinates matched exactly; 19 more
  differed only in components below 1e-12 mm in magnitude. Those
  140 rejected 6,300 wrong corners and 840 coordinate perturbations.
  The first record listed at each of the 46 corners passed, but
  that does not prove a general precedence rule.

  The exception is 1476427 at corner 1476462 on edge 1476431.
  Exact rational evaluation of the stored quintic rules out fixing
  it by changing the start within that span while retaining the
  observed subdivision into thirds. The Z controls increase strictly.
  At start 6.89050, Z is below the corner's rounding interval, but
  both interior Z values already exceed their rounding intervals.
  Earlier starts therefore miss the corner and later starts miss
  the interior. Keep the saved corner separate from the sampling
  origin in further tests. No geometry edits or new reader support.

  A reconstruction using that distinction matched all 402 distinct
  display positions: 46 first-listed corner evaluations, 292 interior
  points on the 72 ordered edges and 64 points on the middle parallels
  of four torus patches. All 64 round exactly at equal angular steps
  between their seam limits. In total 395 positions round exactly;
  the other seven differ only in components below 1e-12 mm in
  magnitude. All 161,202 substitutions of a different position and
  2,412 single-coordinate changes of ±0.000001 mm failed comparison.
  This uses saved sample counts and observed spline subdivisions,
  not an independent tessellator. It neither alters the seven points
  nor proves that the parameter exception is safe on another part.
  Carrier and trim agreement between samples and complete archive
  validation remain separate gates.

  Further checks account for the 63 non-spline edges. Four seams use
  the same curve and carrier on both faces. On 24 straight and 35
  circular edges, compared the two charts over the full edge interval
  using line endpoints or center, radial vectors and angular sweep.
  Used the stored affine map where present, identity on direct pairs
  and linear interpolation of paired limits on two 100-byte joints.
  The largest numerical separation bound was 0.000000141 mm before
  a 1e-11 mm margin. All 354 signed translations by 0.000001 mm failed.
  On spline edge 1476431 the same linear interpretation over the
  recorded limits, extrapolation to the edge start and equal fractions
  from the edge start each gave a bound below 0.00005 mm using
  second differences and a torus arc acceleration bound. All 18
  translations by 0.0001 mm failed. The three 100-byte joints do
  not supply independent second-chart endpoint values: the tests
  bound candidate correspondences, not the exporter's map.

  For the four roundovers and two chamfers, traced each procedural
  surface to its analytic base, cylinder, plane and both neighboring
  trims. Checked the seams, axes, 0.1 mm fillet radius or 0.5 mm
  45° chamfer against those supports. All 695 same-kind redirects
  within the selected graph and 76 scalar edits failed. The torus
  carrier can extend past its trimmed half-turn.

  Re-encoded the frame headers, address steps and 3,442 references
  across the 45,641-byte allocation run, retaining the other payload
  bytes. All 1,373 frames matched. Walking 41 body roots reached
  1,372 records; curve 1473912 is a separate root in this decoding.
  Only 585 records are reachable from the selected body. Body 1476516
  also reaches 585 and shares 579, including all the loops. Its face
  records 1476609 and 1476613 have identical decoded links and tails
  to 1477926 and 1477927. Only 1477922 matches all 31 display face
  IDs. The roster check rejected the other 40 roots and 2,294 single
  face substitutions, including both aliases. This does not resolve
  the separate curve, validate the 92-byte trailer or establish
  visibility from geometry alone. No reader change.
- **CAD-12 — V5R21 spur gear remains blocked:** the second apparent
  face marker is inside a packet. Starting after the packed normal
  table gives 334 faces. Both edge tables (844 and 152 entries),
  326 wide face indices and 664 endpoints reconcile through the end
  of both streams. All 2,112 oriented triangles match the separate STL
  at 1,056 distinct positions. That verifies the saved tessellation,
  not its agreement with the native surfaces.
  Sixteen cone normals differ by more than 0.0001. The 60 tooth flanks
  have degree-four profiles with 21 control points at each axial end.
  Projecting onto the monotone chord and checking the local derivative
  bounds rules out binary32 coordinate rounding alone for 120 of 600
  flank handles (cross-checked with de Boor and independent basis
  evaluation). At the projected parameters 160 flank normals differ
  by more than 0.0001 even allowing either sign. Do not silently use
  the STL, fit replacement teeth or weaken the shared normal check.
  - **Two different parameter charts (offline).** For all 480 flank
    handles on the two caps, evaluating the plane's type-32 quintic
    trim gave positions that round to the saved binary32 coordinates.
    Interpolate the type-37 joint's parameter pairs, then apply the
    type-24 line on the other side to obtain the degree-four profile
    parameter for the normal. Its clockwise perpendicular matches all
    480 within 0.000077. All 840 in-domain shifts of ±0.05 in that
    parameter failed the 0.0001 check. The remaining 120 positions
    match the rounded profile endpoints and their normals agree within
    0.000075. Two encoding passes reproduce the dominant tags and
    both minor words on all 600 flank and 240 cone handles, including
    the 16 previously discrepant cone normals. This is a station check,
    not a bound on the separation between curves over a whole joint.
    At 240 of the 480 cap samples, using that same interpolated
    parameter for position misses the plane trim by more than the
    joint's recorded value (up to 0.007873 mm separation). Even a
    local orthogonal projection from the trim onto the flank at
    radius ≈71.357 mm gave 60 residuals of 1.1070–1.1073 times that
    field. This is not a certified global minimum or proof that
    the field encodes a maximum. Do not waive the discrepancy.
  - **Knot-driven gear stations and separation (offline).** The
    120 plane/flank joints have 60 four-pair and 60 five-pair maps.
    All 540 stored pairs meet the repeated fit value. Invert the
    type-24 line and piecewise linear map at distinct profile knots
    4 and 9 or 7 and 13 respectively (zero-based). This predicts
    all 240 interior cap positions to their stored binary32 values,
    without projecting display points back onto either surface.
    The knot tangent also predicts the minor normal word. Checking
    the stations alone missed 240 of 1,080 individual map edits;
    requiring the paired sites too caught all 1,080.
  - **The geometric gap is real.** Evaluate those quintic trim
    stations in rational arithmetic on the stored binary64 inputs.
    At knot 13 on all 60 five-pair joints, the plane point is
    farther than the reported value **plus 0.0000018 mm** from
    the entire quartic flank profile, not just its local projection.
    Split by knot insertion, then recursively exclude the point's
    disk from the control boxes of all 17 Bézier spans per profile
    (1,020 exclusions). All 2,040 span midpoints across both layouts
    matched separate de Boor evaluations within 0.0000000001 mm.
    The joint field is therefore not a sufficient whole-curve bound.
    In particular, do not transfer the split ring's affine
    tenths rule to these sampled maps.
    Still need complete trim, shell, scene and active-state checks
    before accepting this layout. No production CATIA change.
- **CAD-12 — V5R21 socket:** the current Pocket closes a chain of
  three Pads and two Pockets. Its visible allocation leads to 22 faces,
  24 loops, 66 two-sided edges and 44 vertices. All 640 oriented
  triangles matched the separate STL. Retain the original mesh:
  subdivision reduced the worst facet-to-surface normal cosine from
  0.944 to 0.781 near the transverse cut. Repeated binary32 rounding
  and signed truncation reproduce the diagonal words 23169 → 23168 →
  23167 and every other normal word on the checked cylinders. Require
  the full ring and the exact encoding, not a larger angular tolerance.
  See [CATIA verification](catia.md).
- **CAD-12 — cotter spigot remains blocked:** all 400 oriented STL
  triangles agree, but native edge 5620 joins vertices 5683 and 5687
  and occurs in four loops (5804, 5806, 5840, 5842). The display edge
  table names only faces 9 and 8, not 14 and 15. This is not a pair
  of separate manifold edges. Do not weld, split or omit the end cut.

- **CAD-12 — V5R21 planar parts:** both cable joint CATParts open
  independently. The current feature is an empty construction set;
  the main body owns a single Solid. Verified 14 and six planes, 36 and
  12 edges and 24 and eight vertices. The saved meshes match all 56
  oriented triangles in the two standalone STL exports. Each packed
  mesh has Euler characteristic two and retains the original winding.
  No assembly import, linked-file access or native dimensions.

- **CAD-12 — CATIA ring and coordinate system:** NIST FTC-11 CT5290
  has two visible allocations but only one part mesh. Verified the
  separate axis system, MainTool and Solid membership, and all 229
  visualization rows, including five numerical line styles outside
  the displayed path. The ten faces matched 3,923 position handles,
  7,580 triangles, 1,436 directed boundary segments, 24 edges and 16
  vertices. The saved mesh encloses 5,122.176 mm³ versus 5,129.386 mm³
  from this revision's analytic profile. Keep the saved triangles;
  no measurements.

- **CAD-12 — CATIA mixed normals:** in all eight NIST files with
  readable short face tables, the second count is the number of
  position handles used by curved faces, not a second vertex count.
  FTC-11 CT5315 uses 502 such handles and 24 planar-only ones.
  Independently matched 940 triangles, 48 faces, 752 directed
  boundary segments, 128 edges and 84 vertices. All 470 distinct
  positions have a single connected fan. Check the current fillet
  separately from the earlier solid and pocket.

- **CAD-12 — CATIA placed coordinate systems:** NIST CTC-03 CT5290
  has 19 linked material results. The last fillet owns the saved solid;
  the current feature is instead the last of four construction points.
  Verified all 1,647 visualization groups, three separate datum systems
  and their origins. Checked all 5,932 saved triangles and independently
  matched 120 faces, 6,104 directed trim segments, 354 edges and 236
  vertices. The largest position discrepancy after packing was under
  0.000012 mm. No general history replay or solid measurements.

- **CAD-12 — CATIA drilled parts:** NIST CTC-01 CT5290 had four
  apparently tilted cylinders. Reconstructing the stored axis with
  the documented binary32 rule resolved the 0.0118 mm discrepancy.
  Four singular tip handles repeat the last rim normal of their own
  half-cone fan. Checked both halves of each original bore before
  subdivision. Reconciled the part's two visible CGM allocations,
  12 linked solid results and 1,265 visualization groups. Independently
  verified 6,932 triangles, 117 faces and all 7,120 directed trim uses.
  Four of 14 public parts now open; both supplied displays are unchanged.
  Six other files have extended face counts (264–635): their triangle
  packets can be walked, but carrier and normal checks still fail.
  Keep those layouts disabled.

- **CAD-12 — CATIA bore roundness:** simply bisecting every circular
  span would invert flat triangles at two spans on CTC-01 CT5290 and
  ten on CTC-03 CT5290. Use a local convex diagonal swap where safe,
  otherwise keep the shared chord. Independent checks of the packed
  displays (31,332 and 39,858 triangles) traced all 206 circular edges,
  14,576 added rim points and every noncircular trim. Both shells
  retained their original positions and face membership with no planar
  trim crossings. Maximum rim chord sag fell from about 0.010 mm to
  under 0.0025 mm on each. Coverage stays at four of fourteen public
  parts; both supplied displays are byte-identical.

- **CAD-12 — [CATIA mechanical tool displays](catia.md):** FTC-06
  CT5290 and CT5315 now open. Both have a visible mechanical tool and
  a hidden in-work construction set, but the sets differ. Checked
  5,677 and 5,688 visualization groups, respectively. All eight scene
  allocations independently matched the part's CGM run in both files:
  one material result and seven triads. Followed 24 ordinary material
  operations and four user-defined results. Verified the same 34,266
  triangles and 11,756 directed trim uses in each. Six circular trims
  failed the older center-based check. Accounting for the independent
  rounding of each coordinate, center and radius verified every
  sample without changing any position. Six of 14 public parts open;
  the two supplied displays remain byte-identical.

- **CAD-12 — V5R21 chamfered ring (#139).** The
  [PBL 484 second part](https://github.com/temisAP/PBL_paneles/tree/07ef71bb2f4a2e7874bf0c120b3a9b9f679a66de/48/484)
  has one visible allocation, 14210. In an isolated diagnostic read,
  the part's current tool (9) selects Chamfer 84 → Solid 85, with
  Pad 58 → Solid 59 as input. All eight CGM face IDs, ten loops,
  16 native edge pairs and ten endpoint IDs matched the display.
  The two chamfer records reference the same plane and cylinder and
  specify 0.1875 mm and 37.5°. The resulting five 30/42-station rings
  matched all 186 distinct positions within 0.00000013 mm. All 372
  triangles paired; the signed volume agreed with the independent
  polygonal profile within 0.0000001 mm³. All 684 curved triangle
  corners agreed with outward profile normals within 0.000078.
  Both native cone frames are left-handed with negative shell sense.
  Verified each half-turn interval and outward normal, not a fallback
  on failed alignment. The 422-byte range belongs to unnamed record
  one, separate from the 55 named entries. Checked both directory
  copies, all parent tables, the extra one-byte metadata companion,
  active scene and visual packets. Packed triangle order and winding
  matched. Refused 2,055 targeted changes. Both supplied CATParts
  remained byte-identical. No graphical tests during recovery.
- **CAD-12 — Compact V5R21 washers (#140).** PBL 423_08 and 424_08
  have identical saved displays but different native base circle starts.
  The half-period shift coincides with marker changes on all six outer
  arcs, not on the bore or straight edges. Check the two complete
  patterns, the current Chamfer, 88 graph objects and separate style
  packets. Compare the stored apex to the binary32 projection of the
  native cone, not a wider tolerance. Both 312-triangle outputs matched
  all 156 positions and 936 directed edges per part. Maximum packed
  position error was below 0.0000001 mm. Refused 2,284 targeted changes
  and ten truncations. Both supplied CATPart outputs remained unchanged.

- **CAD-12 — CATIA FTC-09 remains blocked:** only two of the eight
  visible allocation ends match the saved scene. Walking both declared
  CGM runs (10,737 part records and 264 drawing records) confirms those
  two part allocations but finds neither a part nor a drawing target
  for the other six. Do not silently drop them or assume they are stale,
  even though the 7,528 saved triangles have paired edges.

- **CAD-12 — CATIA ring roundness:** on FTC-11 CT5315, splitting one
  edge at a time left coarse chords on narrow blends. Simultaneous
  subdivision produced 39,384 triangles. Verified both uses of all
  220 subdivided circular segments and 156 unchanged trim segments.
  All 470 original positions remain. The 176 engraving triangles have
  byte-identical packed positions and normals. Verified a closed mesh
  after packing and kept the finer CT5290 revision unchanged.

- **CAD-12 — compact Split display:** one case with fragmented streams
  and one-byte handles now shows the selected saved representation.
  Verified all 328 triangles across 21 faces, 53 edges and 34 native
  vertices. Another body in the part graph has no saved representation.
  No invented geometry or general multi-body support. Seventeen faces
  have bounds but no inline analytic surface; keep their original mesh.

- **CAD-12 — round surfaces:** the saved shaft display had only 12
  segments around some full circles. Subdivide shared circular rims and
  interiors using the saved cylinder and cone parameters. The 546 input
  triangles became 27,260 display triangles with no open, repeated or
  degenerate edges after GPU packing. Keep unsupported spline trims as
  saved; don't infer dimensions from this refinement.

- **CAD-12 — [CATPart 3D display](catia.md):** recovered all 40 faces
  and 546 saved triangles from the example where STEP conversion dropped
  five faces. Checked the visible scene path against the part graph,
  allocation roster and appearance overrides. Independent validation
  matched all 89 edges and 59 native vertices and all 40 analytic face
  bounds in the stored frame. No conversion or measurements. Other
  container layouts, multiple bodies and general freeform surfaces
  remain unverified.

### Older SOLIDWORKS parts

- **ArmRobot3DOF loader checkpoint:** alongside the five-part, 3,400-
  triangle assembly, four of its five standalone files return 3D.
  Three use conversions (5,304, 1,020 and 264 triangles); the fourth
  uses a 564-triangle saved display, not a converted solid. The
  remaining 42-face part has six untransferred carriers and four
  unpaired shell edges despite measured area and volume. Keep it
  refused. Checked through the isolated Rust loader, not the GUI.

- **CAD-12 — [BALL-E standalone imported part](solidworks.md#imported-version-10000-part-with-tangent-contacts)
  (#176):** version 10000,
  one Default configuration, one unsuppressed Imported feature and
  one named LocalBodies stream. Pinned cadmpeg only merges this site
  into an empty partition model. The product body, all 35 faces and
  all 35 display records join to it. FACE_ID_2001 names producer 26
  with one timestamp and distinct local IDs 0–34. Eight ordered lists
  of face references occur in both VisualStates and ResolvedFeatures,
  in different list order. All 45 entries per copy match; the eight
  first IDs correspond to the eight internal name attributes. Changing
  each byte of the 90 producer/timestamp/local triples broke the match
  (1,080 checks). This does not yet verify the full visual state.
  - The isolated conversion passed original volume, bounds and 35
    face checks (25 planes, ten cylinders); 245 area or bounds changes
    failed. All 1,084 saved strip samples fit their carriers within
    0.000001 mm. Both the 818 saved triangles and the 1,964 converted
    triangles nevertheless have **two lines with four incident facets**.
    Each pairs distinct native edges where 0.3 mm cylinders touch:
    center spacing 0.6 mm within 2e-15 mm. The outer cylinders each
    use their own seam twice; the central cylinder joins two patches.
    Do not weld those contacts or infer a manifold mesh from the solid
    checks.
  - **Contact topology:** assigned all 35 indexed conversion patches
    uniquely using native surfaces, oriented normals, bounds and
    one-to-one elimination. Pairing opposite directed uses by matching
    normal at each tangent line gives the native face pairs (2,3) on
    the central cylinder and (4,4) or (34,34) on the outer seams.
    In both meshes all 75 distinct adjacent face pairs agree. Traced
    431 saved and 1,007 converted segments along 80 connected native
    edge paths with matching endpoints, excluding four generated
    periodic seams. Maximum station-to-carrier error below 0.000001 mm.
    No mesh edits; near-zero coordinates below 1e-12 mm were compared
    as zero.
  - **Why Euler alone fails:** each of the four possible contact
    pairings gives one connected surface with Euler characteristic −2
    (407 saved or 980 converted vertex fans). Only the pairing above
    reproduces all 53 native vertex multiplicities. At each contact
    the free end needs two separate fans and the other end one.
    Switching either or both pairings reverses those counts and
    introduces incorrect face pairs.
  - **Face state references:** the eight framed identifiers after
    ResolvedFeatures face lists match the corresponding native face
    attributes and VisualStates table. Reconstructed the table's
    object numbers in visual list order, not resolved list order.
    Rejected 624 single-byte changes to the visual table and 608 to
    the resolved identifiers.
  - **Default display state (offline):** walked all 4,038 VisualStates
    bytes: one holder, origin and three reference planes (5–2), then
    eight face components, not eight more features. Matched their
    leading face keys to the corresponding DisplayLists records and
    the persistent face paths to ResolvedFeatures. All 35 strip tables
    reproduce the decoded positions and normals in local ID order,
    and the body property name matches the imported feature. The
    2,212-byte document header reappears after the configuration's
    part prefix with 54 object tokens shifted by two.
  - In single-byte trials the probe rejected 3,443 visual changes;
    595 inside appearance payloads and stored path text still passed.
    No stored paths were followed. All 2,409 changes across the
    resolved face block and 4,424 across the paired headers failed.
    All 28 swaps among visual keys and 244 display-key swaps involving
    a referenced face failed. The remaining 351 swaps among 27
    unreferenced keys passed: these keys alone do not authenticate
    the other face assignments.
  - **Two different identifiers:** the above visual references use
    the word at offset 206 after the six display descriptors and
    their arrays. The actual face key is at offset 100. All 35 of
    those words match distinct native `SWEntUnchanged.field0` values
    in `FACE_ID_2001` local order. In disposable repacked inputs,
    cycling through 35 adjacent swaps (including last to first)
    at offset 100 exchanged exactly the corresponding two cadmpeg
    owners each time. At 206 none of the 35 swaps changed ownership.
    Neither series changed decoded B-rep geometry.
  - A complete converter owner list is **not** a substitute for the
    raw join. With duplicate keys in adjacent records 26 of 35
    conversions still assigned every face correctly. Zeroing all
    keys, repeating the first, or using unrelated values each left
    30 correct assignments and five unresolved. Pinned 0.7.11 tries
    persistent references and surface matching after face keys.
    The combined offline state and raw-key check rejected all 595
    pair swaps, 595 duplicate substitutions and 1,120 single-bit
    key changes.
  - **Shipped conversion:** `--imported-part=10000` checks the native
    last body modifier against the stored feature, timeline end, active
    configuration and current scope. It requires the complete raw-key
    join and both contact proofs before returning 1,964 triangles
    without measurement authority. No change to assembly revision
    checks. Of 73 public parts only this one changed, from refusal to
    3D. The rebuilt loader rejected 36 modified state files and opened
    the unchanged repack. The packaged helper refused 78 display-key
    changes, six truncations and a closed cancellation pipe. The mesh
    verifier rejected 105 coordinate, normal and winding changes,
    three per converted patch. No graphical tests during recovery.

- **CAD-12 — [saved chamfer history](solidworks.md#saved-solids-with-incomplete-sketch-history)
  (#123).** The standalone version-11000 ArmRobot3DOF link opens as
  a checked conversion. The 5,304 converted triangles and the separate
  1,068-triangle assembly display match the same 16 analytic trims.
  Independent volume and area: 2,038,650.264916 mm³ and 164,460.104448
  mm². Rejected 1,552 altered state/container cases on this route and
  114 altered face checks. One new result among 73 public parts; both
  supplied parts unchanged. Non-GUI checks only. No native dimensions.

- **CAD-12 — [saved solids with incomplete sketch history](solidworks.md#saved-solids-with-incomplete-sketch-history)
  (#111).** The BALL-E servo arm and ArmRobot3DOF base open as checked
  conversions. All 1,926 triangles and 1,988 vertex slots matched the
  36 original planar and cylindrical faces, including eight independently
  checked rims. Verified orbit, section and restoration. Rejected 2,479
  altered inputs for the new route. Across 73 public parts, two new
  conversions and 71 unchanged results. No measurement authority.

- **CAD-12 — [symmetric version-11000 solids](solidworks.md#symmetric-version-10000-and-version-11000-parts):**
  the ROS arm base, end effector and wheel have two equal principal
  moments. Checked all 38 original planar and cylindrical faces against
  the conversion. Independent analytic volumes agree at 51,050.881,
  29,059.732 and 84,626.652 mm³. All twelve blind holes in the end
  effector have distinct rims and bottoms, despite sharing a bottom
  plane. The chassis still uses its saved mesh. The arm segment has
  approximate boundary curves and remains refused as a standalone part.
  No change to display-mesh tolerances or NIST solid admission.

- **CAD-12 — FTC-11 remains blocked:** the converted ring matched
  all six original faces by type, area and tight bounds, and the solid
  volume agreed at 5,129.386 mm³. All six saved face keys point to
  that body. But the current Default configuration has two named
  display states, A and B. The initial check could not distinguish
  them. The 3,550 saved triangles also miss
  the display checks by 0.0276 mm in bounds and 0.327% in volume.

- **CAD-12 — SOLIDWORKS saved view and state:** on 11 NIST parts,
  the 140-byte camera at Definition offset 39 matched DisplayLists
  offset 144, a named Default view and a unique CMgr copy. The state
  name and ID 206 bytes after that CMgr camera starts matched the
  VisualStates roster, its key at offset 47 and the DisplayLists key
  32 bytes before EOF. This identifies FTC-11's saved view as MBD_A,
  state A (1). Another part selected MBD_B (2); one MBD_A selected
  key 5. Don't infer keys from letters. All 264 single-copy camera
  edits and 25 simultaneous changes of both keys to another listed
  state failed the comparison. The offset is not general: FTC-11's
  other view has 531 extra bytes including a plane reference.

  On FTC-11, all ten feature entries resolve against XML and saved
  identifiers. Only sketches 102 and 106 change state references.
  Revolve 71 uses the same reference in both states. All six face
  records name body 101, carry both keys with null property references
  and point to feature 71. Both body property entries match the unit
  appearance. Rejected 108 body-row edits across the 11 parts and
  192 face-field, 80 feature-identity and two revolve-reference edits
  on the ring. This establishes saved-state agreement, not the native
  body show/hide rule. The ring lacks an explicit solid-body entry in
  VisualStates. Keep refusing it; no reader or desktop change.

- **CAD-12 — SOLIDWORKS body references (offline):** across the
  11 NIST parts, all 2,330 display rows joined to faces of the sole
  shell by `SWEntUnchanged.field0`. Checked the raw partition attribute
  lists, display body atoms and state counts. Detected 6,990 single
  field changes. The 2,356 `FACE_ID_2001.field2` attributes do not
  form a one-to-one index. Of 30 explicit body references in CTC-04,
  FTC-07 and FTC-10, 28 matched one attribute each; the other two
  matched two and twenty respectively. The VisualStates and CMgr
  face sequences agree. On CTC-04 the body list starts at 119, not
  current atom 121. ResolvedFeatures repeats all 17 references with
  the same list except for a first entry of 120. Rejected 380 edits
  to the compared records. No general visibility rule follows.

  In this overlapping set 2,173 enclosures uniquely matched the
  independently measured tight face bounds. Another 72 tight bounds
  disagreed, 79 were conservative and six unavailable. A CTC-02
  enclosure extends over 10 mm beyond its measured face, though the
  stored vertices fit the saved enclosure. All six FTC-11 enclosures
  match; that does not resolve its whole-mesh or visibility failures.

- **CAD-12 — FTC-11 section versus body visibility:** the extra 531
  bytes in MBD_B are four class references and a 523-byte section
  payload. Two named section views repeat it except for four bytes.
  All three identify Top Plane (feature 3 and creation stamp); its
  transform agrees with the resolved plane and its axes with the
  lightweight plane. All 336 single-byte identity and transform edits
  failed. MBD_A has zero sections.

  Projected the 3,550 saved triangles using each named camera, fitting
  uniform scale and translation to the corresponding embedded image's
  yellow-brown pixel bounds. The projected masks cover all 18,781 such
  pixels in A and 8,143 in B. Swapping cameras and refitting missed
  17,398 and 4,738 respectively. At A's fitted scale and position,
  keeping either half at Top Plane misses over 9,000 pixels. In B
  either half, the full mesh and just the outer two faces give the
  same 8,873-pixel mask. The silhouette alone cannot distinguish them.

  B's predicted cut has 105 segments. After excluding a two-pixel
  border, 2,096 of 2,124 pixels match RGB (163,163,83) within one
  level per channel. Horizontal and vertical scans agreed at all
  eleven tested offsets. Moving the plane ±5 mm raised mismatches
  from 28 to 156, but ±1 mm still gave 28. This corroborates the
  saved pictures, not precise section placement, the native show/hide
  rule or the currency of a cached image. No production admission.

- **CAD-12 — converter comparison:** sandboxed cadmpeg 0.7.11 and
  0.7.12 measurements on all 19 NIST parts below agreed on body and
  face counts, available area and volume to seven decimal places,
  configuration-map reconciliation counts and diagnostic codes.
  Updating the decoder alone does not clear these blockers.

- **CAD-12 — version-9000 standalone display:** the NIST MTC window
  matched all 1,596 stored vertex slots, normals and 1,164 triangles.
  Checked all 16 face bounds and ten 4.5 mm bores against the original
  body. The 81 × 68.2 × 3.175 mm plate less those holes has volume
  17,034.373 mm³, matching the native measurement. Reconcile XML, model
  and display stamps before reading either legacy layout. Seven other
  parts remain refused. In particular, a valid diagnostic STEP solid
  for one screw had volume 254.981 mm³ versus 254.422 mm³ from the
  native reader, which also reported approximated geometry.

- **CAD-12 — [saved part meshes](solidworks.md#older-part-meshes):**
  NIST version-11000 CTC-03 and FTC-09 matched the separately measured
  saved bodies. Compared the displayed positions, normals and indices
  with an independent reader. Area and volume differed by less than
  0.07% for both. Nine other examples remain unsupported. CTC-01 showed
  approximate boundary curves. All 250 CTC-01 original vertices have
  display witnesses within 0.000014 mm, but some saved samples depart
  from their cylinders by 0.395 mm. The four intersection edges each
  have 17 shared display positions; those do not establish exact trims.
  CTC-04 had 26 unmatched triangle
  edges even after accounting for roundoff near zero. Do not treat
  these meshes as solids or use them for CAD measurements.

### Inventor face verification

- **CAD-12 — retained sketch history:** reproduced the reported IPT
  refusal. The saved solid converted successfully, but the history and
  appearance warnings blocked display. For the verified planar/cylindrical
  subset, check all faces against the original without rebuilding the
  sketch. FreeCAD independently confirmed one valid solid, matching volume
  and all seven face types, areas and tight bounds. The two tested
  converter versions yielded identical display geometry.

- **CAD-12 — [Inventor sketch symmetry](inventor.md#saved-sketch-symmetry)
  (#121).** The standalone HaptHexa TOCOS G43A opens from its own saved
  solid. Verified three retained symmetric relations and matched the
  converted 1,328 triangles to all 43 original faces and 112 boundary
  edges, including 28 arcs. Independently checked the two board saves
  at 744 and 336 triangles. Rejected 1,004 changes to geometry, metadata,
  constraint and trim checks. Only this part changed across 68 public
  IPTs; the eleven NIST outcomes and supplied control were unchanged.
  Rejected all 511 incomplete final-sector lengths on the adjuster;
  the converter alone accepted missing zero padding. Non-GUI checks
  only. The separate tee handle remains blocked: source
  volume 74,544.589 mm³ versus 74,545.337 mm³ in the transfer exceeds
  the 0.001% limit. No tolerance change or native dimensions.
  An independent ideal intersection of the two perpendicular cylinders
  with the original quarter-round ends gives 74,545.068 mm³. Stem
  cross-section and polar integrations agreed within 0.000001 mm³;
  the two cylinder areas differ from the source by 7.05 and 8.70 ppm.
  This comparison explains neither trim exactly and cannot substitute
  for agreement between the actual stored and transferred solids.
  - **Tee handle trim discrepancy (offline, after #201):** fresh
    cadmpeg 0.7.11 CADIR and STEP agree on all 50 control points and
    54 expanded knots of the cached cubic intersection. Evaluating it
    at 32,769 parameters agreed with the OCCT 7.9.3 space curve within
    3e−14 mm. That curve does not lie on both supporting cylinders.
    For the decoded binary64 values, bounded squared radial distance
    on all 24 spans using exact rational degree-six Bernstein
    coefficients and subdivision. Maximum radial errors are between
    0.002677 and 0.002678 mm on the stem and between 0.002368 and
    0.002372 mm on the crossbar. Both exceed the transferred edge's
    0.002280 mm rounded-up tolerance, though each is below the
    procedural curve cache's 0.0040933 mm fit tolerance.
  - Independently integrated the two OCCT surface trims. Their net
    Y flux mismatch has magnitude 0.0338041 mm². Changing only the
    divergence reference from Y = 0 to 50.8 mm changes volume from
    74,544.808164 to 74,545.380580 mm³. The boundary calculation
    reproduced OCCT face sums at four reference points within
    0.000001 mm³. The ideal cylinder intersection was invariant;
    the 25 supported STEP-based public IPT controls varied by at most
    0.109 ppm on the same Y sweep versus 7.679 ppm for the tee.
    These fixed offsets are a diagnostic, not a general threshold.
    Production misses the source volume limit by 0.003092 mm³;
    tightening quadrature did not resolve it. A different reference
    could pass despite the same inconsistent trims. Keep the refusal.
    This does not reconstruct the source volume algorithm.
- **CAD-12 — [Twin-pin Inventor sensor](inventor.md#twin-pin-sensor)
  (#171):** the one
  formula mismatch is d6, parameter 103. Its model and nominal values
  are 0.4 cm; literal 191 stores 0.16000000000000003, numerically the
  square of the model value. Constraint 104 links points 93 and 86,
  the centers of circles 94 and 88. The sketch and the two small
  cylinder axes independently give 4 mm spacing. All seven other
  literals match directly. Detected 24 changes to parameter values
  and formula references. This is not a general squared-value rule:
  six comparison literals with the same type 65535 store the value
  directly. The parameter's driving or reference role remains unverified.
  Constraint 99 independently locates one pin 2 mm from construction
  line 73. Symmetry constraints 96 and 97 locate the other, establishing
  the 4 mm pitch without using d6. The reader checks d6 against that
  result and requires its only design use to be constraint 104.
  - **Extrusion targets:** cadmpeg 0.7.11's Inventor format notes
    (section 13) distinguish unread neutral picks for a single body
    from the native slot-26 result collection. Both sensor extrusions
    (new body and join) select wrapper 6 through collections 47 and
    120. The kernel link and both bound results identify body key 13.
    The final feature binds state 6/13, not the current 9/18. The
    current timeline position, selected carrier, prior evaluation and
    all seven keyed graphics boxes agree. Detected 28 altered joins.
  - The seven face areas and volume match a 3 mm radius, 30 mm long
    cylinder with two 0.25 mm radius, 5 mm extensions (637.743309 mm²,
    850.193512 mm³). An isolated transfer passed the per-face checks
    and produced 752 triangles. Separating caps from walls by stored
    normals (rim positions fit both) verified all seven patches, six
    paired 63-edge boundary cycles and 2,256 reverse-paired directed
    segments. The worst corner residual was below 0.00000017 mm and
    the mesh volume matched the polygonal reference within 0.000004
    mm³. The packaged helper matched this mesh byte for byte, and the
    actual tab loader returned 752 triangles without measurements.
  - Rejected 57 pitch changes and 465 other field edits; 21 changes to
    area method or uncertainty metadata did not change admission.
    All 28 transfer area-limit checks, six truncations, cancellation,
    429 package tests and 112 file jobs passed. Only the sensor changed
    among 68 public IPTs (24 now open); six of 11 NIST parts and the
    supplied part still open. No GUI testing during recovery.
- **CAD-12 — Inventor clutch shoes 3 and 4 (initial findings):** join
  the seven states by ordinal, not array position. Text IDs sort
  1, 11, 13, 3, 5, 7, 9. Both saves bind their seven feature records
  to increasing states 154 through 168, ending at the active delta.
  The wrapper links to carrier 10 and the current body key. All 54
  and 50 current face keys respectively match one graphics parent.
  But in each save exactly six graphics boxes disagree with the tight
  bounds beyond 0.000001 mm. These are precisely the faces adjoining
  four fitted curves, two with unknown definitions. The first transfer
  passes the OCCT solid and face checks (maximum area error 3.74 ppm),
  but that does not verify the trims. On the second, total volume and
  area agree yet two individual areas miss by 144.04 and 25.81 ppm
  against a 10 ppm limit. Do not select by total volume, substitute the
  other shoe or widen the shared checks.
- **CAD-12 — [Inventor pivot pins](inventor.md#pivot-pins-with-two-chamfered-ends)
  (#153).** The second naming-bound feature ends at ordinal 3, delta
  36. The current timeline names ordinal 4, identifier zero. The pinned
  decoder checks the feature result against current topology before
  retaining it at this position. Require both links and the selected
  kernel body independently. The 12.7 mm pin's analytic profile gave
  43.697587 mm³ and 89.482799 mm² and reproduced all five face areas.
  Verified outward normals and 1,500 reverse-paired directed segments
  at six decimal places in mm. Rejected 284 altered decoded fields
  and 37 changed OCCT arguments. Only the pin changed across 68 public
  IPTs (19 open); 11 NIST results and the supplied part were unchanged.
  No GUI checks during recovery.
- **CAD-12 — [Intake plate](inventor.md#intake-plate-with-an-inclined-bore)
  (#154).** Five features bind
  ordinals 1, 3, 4, 6 and 7; four earlier evaluations lead to the
  current position at ordinal 8. The 22 face checks passed in isolation
  (1,945 triangles; 155 altered arguments refused). All 103 edge uses
  form continuous loops. The lone point edge matches the cone apex.
  The rational quadratic trim lies on the bottom plane and the cone:
  all five homogeneous residual coefficients are below 6e-13 mm².
  STEP retained the poles, weights, knots and apex. Rejected 1,103
  altered decoded fields; all 22 face areas passed at ±8 ppm and
  failed at ±12 ppm. The loader retained one collapsed apex triangle.
  The other 1,944 had consistent normals and 5,832 directed segments
  paired at six decimals in mm. Each triangle's corners fit a common
  source surface and face bounds within 0.0000005 mm. Only the plate
  changed across 68 public IPTs (20 open); 11 NIST results and the
  supplied IPT were unchanged. No GUI checks during recovery.
- **CAD-12 — [Untrimmed Inventor seal](inventor.md#untrimmed-circular-seals)
  (#155).** The stored torus, sketch,
  keyed graphics bounds and analytic mass agree. Its loop-free face
  has no measured loop sense; the conversion introduces two seams.
  The unmodified diagnostic mesh fits within 0.00000026 mm. Changing
  only the two STEP seam circle radii in separate tests still passed
  OCCT solid, volume, face area and bounds checks but produced errors
  of 0.4 and 0.1 mm on displayed vertices. Instead the new preview
  samples the complete original surface, sharing both periodic joins.
  The same two changes and a reversed STEP face at a simulated
  converter boundary left the new mesh byte-identical. All 12,288
  vertices fit within 0.00000025 mm, normals faced outward and 73,728
  directed segments paired. Rejected 99 changed decoded fields and
  39 mass, topology and seam-count changes. Only the seal changed in
  68 public IPTs (21 open); 11 NIST results and the supplied part
  were unchanged. No native measurements or GUI verification.
- **CAD-12 — [Inventor rear cover](inventor.md#rear-cover-with-a-concave-round)
  (#156).** The fifth feature names the active delta at ordinal 9.
  Verified 192 paired edge uses and a unique assignment of 44 mesh
  islands to 44 surfaces and face bounds within 0.00000074 mm.
  The signed minor radius is already reflected in the decoded
  face sense. The concave quarter round area matches 32.908630 mm²;
  1,776 interior samples have inward tube normals. Rejected 3,087
  changed decoded fields and 68 further sign, history and count edits.
  Only the cover changed among 68 public IPTs (22 open); 11 NIST
  outcomes and the supplied part were unchanged. The first file-job
  run caught a lost cone axis reference in the intake plate. Fixed it,
  added a point-edge regression, and rechecked 1,103 intake mutations.
  No GUI verification during recovery.
- **CAD-12 — [Inventor connecting rod](inventor.md#connecting-rod-with-a-trailing-work-plane)
  (#157).** The connecting rod has 120
  closed edge uses and 28 distinct display islands. The four cone
  sector areas each match 0.628996 mm². The final history position
  follows a hidden work plane, not the last body-changing feature.
  The circle and arc in a retained native relation reference two
  distinct point records with equal coordinates matching two current
  cylinder axes. The helper now checks these joins, both supports of
  every trim and the evaluation chain. Rejected 1,864 field changes
  and 22 further datum and relation controls; 112 OCCT area-limit checks
  passed. Only the rod changed among 68 public IPTs (23 open). All 11
  NIST outcomes and the supplied part were unchanged. No GUI run.
- **[Inventor compression button](inventor.md#compression-button-with-four-holes)
  (#183).** Checked eight bound features and the current state after
  the circular pattern (ordinal 14, delta 198). The seed, axis and
  pattern count agree with all four cuts. The analytic area checks
  include the partial walls where the holes cross the underside step.
  Matched 19 face and 38 edge boxes. The second graphics parent holds
  curves, not a second solid. The 2,750 triangles have 8,250 paired
  directed edges and all 19 faces are represented; worst packed
  corner residual below 0.00000071 mm. Rejected 1,006 targeted decoded
  changes; 19 origin shifts along unchanged supports still passed.
  Checked 76 transfer area cases, six truncations and cancellation.
  Now 26 of 68 public IPTs open; the separate eleven NIST outcomes
  and supplied IPT held. No thread reconstruction or feature replay.
- **Converted solid limits (#238, non-graphical).** The native fixture
  now checks both signs at 9 and 11 ppm around the 10 ppm limit for
  total volume, individual body volume and face area. Equal and opposite
  face errors leave total area unchanged. A mismatch in just the last
  record must still give the expected error and no mesh bytes.
  - All 41 native, 284 Rust and 306 Python tests passed. The new check
    caught ten faulty builds, including one that wrote a byte on refusal.
    Before/after comparisons matched on 120 box, sphere and two-cylinder
    cases, including ±9.99 and ±10.01 ppm. All 28 supported public IPT
    packets, the cover refusal and 125 broader loader outcomes held.
    Installed STEP and 3MF binaries were byte-identical. No GUI test.
- **Inventor high-speed carburetor needle (IPT 29, offline).**
  Remains refused. Fresh strict conversion reproduced the prior STEP,
  report and measurements. In isolation, one solid, 22 faces, volume
  and body bounds passed. The transfer lost 7.19 ppm of volume and
  1.49 ppm of total area, but six spline faces each lost 11.38 ppm.
  At four integration settings none matched any original face area
  within 10 ppm. Neither reordering nor tighter integration fixed it.
  - Matched all six bicubic control nets and followed 36 parameter
    curves through the STEP face and edge references. On each face
    two curved sides had 16 control points apiece in the STEP file
    versus 25 after OCCT 7.9.3 transfer. Integrating across the two
    traces at common surface V gave a net loss of about 0.00006204 mm²
    per side. Either contribution alone is below the face threshold;
    together they exceed it. Across all 12 sides, these integrals and
    the separate boundary calculation agreed within 5e−14 mm².
  - Face 329 also has two circular edges straddling a full turn.
    Evaluating the written parameter curves over those edge ranges
    missed four vertex positions by about 1.64 mm. After transfer all
    72 endpoint checks across the six faces agreed within 0.000003 mm.
    Those two curves have constant V: the boundary calculation above
    cannot detect their ordering or prove that the input loop closes.
  - Packaged original and mixed-case jobs refused with no mesh bytes;
    the clutch bell control returned identical previews. No transfer
    repair, tolerance change or new part support.
- **Inventor fishing-reel cover (case 3, offline).** Not just a
  conservative box. A fresh strict conversion reproduced the saved
  report, STEP and measurements. The ordinary OCCT 7.9.3 validity
  check with one solid and 48 faces passed in isolation. Supplying
  the original 8,084.188652 mm³ volume stopped the helper with no
  output: 8,084.010692 mm³ at the production integration setting,
  about 22 ppm low. The packaged preview refused the IPT.
  - At four integration settings, nine transferred face areas (seven
    splines and two tori) matched **none** of the original 48 within
    10 ppm. Reordering cannot resolve this. Faces 484 and 486 alone
    lost about 1.50744 mm² at the production setting. Keep refused.
- **Inventor transferred edges (offline, no reader change).** Reopened
  all 28 supported public IPTs and separately compared their fresh
  STEP conversions, including conversions not used for display.
  OCCT's default sampled validity check passed all 28. Its exact-method
  option flagged the intake plate, clutch shoe and connecting rod.
  Reversing the check order gave the same results. This option is not a
  proof: direct comparison at 513 parameters per nondegenerate edge
  use found 13 edge/face pairs above the transferred edge tolerance,
  including all seven reported by that option. The refused cover
  separately had 51 sampled pairs versus 24 reported.
  - Reproduced every packed vertex position in the three preview
    packets. On the plate and rod, the 3D ellipses differed from
    the face curves at equal parameters. Bounding the trigonometric
    coefficients of squared radial error put all 12 elliptical uses
    within 9e−15 mm of their cylinders over the full spans. All 149
    mesh stations before packing matched the space curves within
    1.4e−14 mm. The largest equal-parameter discrepancy there was
    0.00000366 mm on the plate and under 0.000000030 mm on the rod.
  - The shoe's four fitted edges shared 48 interior mesh stations.
    Five station/face comparisons exceeded the transferred
    equal-parameter tolerance. The separate original fitted-curve
    and surface checks passed. Moving both copies of each interior
    station by ±0.0001 mm in Z failed all 96 controls. Neither check
    replaces the other. No geometry edits, tolerance changes or new
    measurement source.
- **Inventor clutch shoe 2 (case 41, offline).** The converted volume
  and summed area agree within 0.017 ppm, but one of 37 faces fails
  the 10 ppm area check. On torus face 156 the original measurement
  is 0.223414142987 mm² and OCCT gives 0.223424280988 mm², a 45.38 ppm
  difference. All four integration precision settings retain it.
  - At one end of edge 192 the fitted cubic and adjoining circle
    are 0.000011036 mm apart. Their face curves end 0.000010814 mm
    apart on the torus. This fits the transferred vertex tolerance
    of 0.000012409 mm but matters for a face this small. The other
    seven joins across this face and its counterpart on face 4 are
    within 0.000000054 mm.
  - The two original cubics matched the transferred space curves
    at 8,193 parameters each within 3.3e−15 mm. Integrating the
    transferred torus boundary independently reproduced the larger
    area. The fitted edge starts about 0.00006428 radians beyond the
    circular boundary. In a diagnostic integral, connecting the ends
    to the native corners accounts for the area difference within
    0.011 ppm of the face area. This is not a repair or a reason to
    widen the check. The packaged helper refused both filename cases
    without partial output; case 42 retained its previous mesh.
- **Inventor clutch shoe bounds (research only).** On cases 42 and
  43 the second graphics parent also includes four fitted edge boxes
  each. Endpoints plus fit tolerance alone miss three upper Z values.
  Splitting the trimmed cubic spans, using native vertices for the two
  terminal controls and expanding the control hull by the recorded fit
  tolerance reproduces all eight boxes within 0.000000000001 mm.
  Independent knot insertion agreed; detected 96 box edits. Unioning
  each measured face box with its incident fitted edge boxes reproduces
  all 104 face graphics boxes, including the twelve previous mismatches.
  This explains the saved bounds, not the underlying intersection
  geometry. Two curves per part still have unknown definitions and
  case 43 still fails two transferred face areas.
  - **Clutch shoe intersections (offline).** The four construction
    supports omitted from the case 42 transfer duplicate their incident
    face carriers exactly. Rejected 198 distinct support substitutions.
    All four fitted edges there, and both unknown curves in case 43,
    join a vertical cylinder and a parallel-axis torus with
    offset centers. The native endpoints select a quarter turn on one
    branch of the intersection. Comparing points at equal torus angles
    exceeded the saved fit tolerance on several edges near tangency.
    Instead use the sine of half the angle from tangency, matching each
    cubic to successive intervals on the analytic branch. Bound each
    interval by its larger endpoint discrepancy plus the two chord
    errors (second derivative bound times interval length squared / 8).
    In this parameter the square root at tangency factors into the
    parameter times a smooth positive factor. The diagnostic covered
    1,538 intervals across six curves below 97% of the respective
    recorded tolerances, both with the stored fits and separately with
    their terminal controls replaced by native vertices. All 207
    single-coordinate 0.001 mm interior control changes failed.
  - The isolated case 42 transfer produced 13,178 triangles, 54
    connected index patches and 39,534 reverse-paired directed edges.
    All 33 patch vertices more than 0.000001 mm from their surfaces
    belonged to four shared chains of 17, 14, 13 and 12 stations.
    Comparison to the actual fitted curves in the interior and native
    vertices at the ends gave errors below 0.00000024 mm. Two fitted
    endpoints themselves miss the native vertices by more than
    0.000001 mm. These checks do not authorize a blanket tolerance
    change.
- **[Inventor clutch shoe](inventor.md#clutch-shoe-with-fitted-fillet-edges)
  (#184).** Case 42 now opens. Check all seven named states through
  the trailing hidden axis, the four fit certificates, 180 keyed
  graphics records and the original face and solid properties. Verify
  the packed patches and shared seams before releasing the unchanged
  mesh. Rejected 134 source and diagnostic changes, 1,980 graphics
  edits and 107 packed position or winding changes. Checked 216 area
  limits against independently integrated transfer areas, six
  truncations and cancellation. The package passed 232 Rust and 273
  Python tests. Only case 42 changed among 68 public IPTs (27 open).
  Six of eleven NIST parts and the supplied part still open. Case 43
  also has two different cylinder intersections and remains refused.
  No graphical verification during recovery.
  - **Case 43 area discrepancy (offline):** the two failures are
    0.127 mm radius cylindrical faces 304 and 4, bounded by fitted
    curves 278 and 96. At 4,097 parameters per edge, the CADIR
    cubics match each other after reflection and reversal within
    6e−15 mm and the OCCT space curves within 5e−15 mm. Both OCCT
    face areas are 0.009770499121 mm². Independently integrating
    the radially projected cubic gives 0.009770499330 mm² for each;
    intersecting the ideal cylinders gives 0.009770923156 mm².
    These are different boundaries.
  - cadmpeg 0.7.11 reports 0.009769091983 and 0.009770751300 mm².
    Reversing just the cylinder axes in diagnostic CADIR copies
    swaps the readings without changing the physical surfaces.
    With axial position x measured from the circular end, the model
    ∫ρ(x−b) dθ + r b π/2 reproduces both readings within 1e−15 mm²:
    ρ is the cubic's distance to the axis, r the cylinder radius,
    and b the minimum axial station in the chosen direction expressed
    in the original coordinates (0 or 0.05788234244 mm). Using r
    throughout instead removes that dependence. Checked 16- and
    32-point Gauss integration on each of four spans and 12 further
    signed control edits. This models observed results, not a source
    code attribution. Across 176 cylindrical faces in the 27 supported
    IPT controls, the largest axis-reversal change was 1.69 ppm
    (case 42), versus about 170 ppm here. Neither a different axis
    nor an ideal trim is a substitute for the required per-face
    agreement. No tolerance or reader change.
- **[Inventor slide boot](inventor.md#slide-boot-with-circular-folds)
  (#172).** In cadmpeg 0.7.11,
  `region/periodic.rs` tests apex membership using the face allowance
  divided by axial scale; `extent.rs` includes that apex. The 0.01 mm
  coincidence allowance predicts exactly the six of 22 cones whose
  reported tight bounds extend beyond their circular trims. All 22
  boundary boxes agree with the circles and keyed graphics. Integrating
  the closed 36-segment meridian independently gives 874.138525 mm³ and
  1,727.633075 mm². Using circular limits in an isolated OCCT comparison
  gives 58,662 triangles with paired edges and positive normal agreement,
  but four torus patches have vertex residuals above 0.000001 mm (worst
  0.00000801 mm). The final through-cut's neutral picks are unread,
  but native slot 26 selects collection 265, wrapper 8 and body key
  1607, matching the bound cut result and active delta 53. Detected
  19 target, state and ownership changes. This resolves the target
  question, not the torus discrepancy in the converted mesh.
  - An offline alternative samples the original closed meridian directly.
    The circle axes and coedge directions agree on all 72 uses. For
    450 meridian segments, all 100,575 nonadjacent pairs separate by
    over 0.011 mm on at least one tested axis after allowing for arc
    sag. Adjacent spans project monotonically along their bisector.
    Crossing, touching and backtracking controls failed as intended.
    At 192 angular stations the diagnostic mesh has 172,800 triangles,
    paired edges, minimum normal cosine 0.99932 or better, and worst
    packed corner error below 0.00000045 mm.
  - The shipped preview checks both historical bindings and evaluation
    bases, the terminal timeline, active wrapper and cut against the
    stored sketch. All 36 analytic patch areas, total volume and keyed
    graphics bounds must agree. Check the original reported apex
    extensions separately. No converted seam geometry supplies display
    positions. No measurements or feature replay.
  - Rejected 2,973 decoded field edits, 3,816 pairwise substitutions
    and 13 coordinated torus inversions. The final package returned
    88,320 vertex slots and 518,400 paired directed edges. Worst station
    error was below 0.00000047 mm. All 444 package tests and 113 loader
    jobs passed. Only the boot changed among 68 public IPTs (25 open);
    NIST and supplied outcomes were unchanged. GUI verification pending.
- **CAD-12 — [Inventor rounded washers](inventor.md#two-state-rounded-washers)
  (#131).** The flywheel washer opens as a geometry-only conversion.
  Both history records agree with their feature bindings; the second
  matches the active kernel state. The independent section profile
  gives 102.177378 mm³ and 267.041698 mm². Verified 9,402 triangles,
  5,222 vertex slots and six trims, with maximum surface residual
  below 0.00000032 mm. Rejected 177 altered records and 42 changed
  face checks. Only the washer changed in the 68-part IPT sample
  (15 now open); 11 NIST outcomes and the supplied part were unchanged.
  All 350 package tests passed. No new GUI checks.
  The rear coupling has a similar history but not the same rim profile.
- **CAD-12 — [Inventor side coupling](inventor.md#four-state-side-couplings)
  (#138):** the 45° bend has a
  20.32 mm centerline radius and straight lengths of 15.24 and 5.08 mm.
  Independent integration matched all ten areas, 2,994.970889 mm²
  total, and 2,987.221671 mm³. Verified the version-23 body link,
  four interleaved feature bindings, two Boolean references, ten
  keyed graphics boxes and both endpoints of all ten circular joins.
  Using the OCCT display frame rather than the tight solid box,
  all 5,229 vertex slots on 9,050 triangles matched the ten trims
  within 0.0000007 mm. Refused 426 altered records and 70 altered
  face checks. Only the side coupling changed in 68 public IPTs
  (18 open). The 11 NIST outcomes and supplied control were unchanged.
  Geometry only; no GUI checks during recovery.
- **CAD-12 — [Inventor split taper collars](inventor.md#three-state-split-taper-collars)
  (#132).** Verified the three feature bindings, active body, six face
  loops and 24 paired edge uses. Both exact rational quadratic slot
  curves retained their poles, weights and knots in the conversion.
  Independent integration matched 167.992976 mm³, 358.072992 mm² and
  all six face areas. All 1,272 triangles matched the trims and none
  bridged the slot. Rejected 234 altered source checks, 43 altered
  Open Cascade inputs and six truncations. The collar was the only
  change among 68 public IPTs (16 now open); the 11 NIST outcomes and
  supplied control were unchanged. All 352 package tests passed.
  Geometry-only preview; no native dimensions or new GUI verification.
- **CAD-12 — [Inventor single-state links](inventor.md#single-state-body-references)
  (#124).** The wrist pin and exhaust manifold gasket open from their
  own linked solids, without inferring which feature made them. The
  kernel record, body key, bound history state and saved graphics agree.
  Independent profiles matched volume and area; all 1,296 triangles
  matched 19 trims. Rejected 403 altered ownership and geometry records
  and 133 altered face checks. Now 14 of 68 public IPTs open; 11 NIST
  outcomes and the supplied part unchanged. Non-GUI checks only.
- **CAD-12 — [Inventor thread annotation](inventor.md#thread-annotations)
  (#122).** The standalone version-23 fishing reel bearing housing now
  shows its smooth saved solid. Independent revolution profile checks
  agree at 487.473078 mm³ and 843.888975 mm². The M14×0.75 annotation
  has an unread face pick; no helix or face color is inferred. Verified
  all 17 faces in both the 3,000-triangle conversion and the original
  1,756-triangle display. Rejected 400 altered checks. Twelve of 68
  public IPTs now open. The 11 NIST outcomes and supplied control were
  unchanged. Non-GUI verification only.
- **CAD-12 — [Inventor parameter display units](inventor.md#parameter-display-units)
  (#112).** Six shelving parts now open. Verified all 104 original
  face boxes against independent centimetre graphics, the analytic
  volumes, and both rims of 46 holes. Two opposite walls can have two
  distinct trimmed faces on the same cylindrical surface. Out of 68
  distinct public IPT companions, ten now open instead of four; the
  eleven NIST outcomes did not change. The companion shelving IAM
  contains a 119-byte world with zero render nodes and no mesh buffer.
  No transferred placements or external references identified. Do not
  assemble the six files by name.

- **CAD-12 — [saved Inventor blends](inventor.md#saved-blends):**
  CTC-05 now opens with 21,822 triangles. Verified one selected solid,
  158 trimmed face areas and bounds and 355 original edges. Each of four
  bicubic blends has coordinate extrema on its boundary. Checked the
  lifted trim curves and the entire saved spline control net. The base
  reaches Y = 0 mm, not the control hull's −10.842 mm. Two circular
  edges reach Z = ±279.4 mm between their endpoints. Six of 11 public
  parts now pass. This checks the saved approximation, not a rebuild.
  Do not substitute PmGraphics: two mesh families cover the same 158
  faces but their active selection and view visibility remain unclear.

- **CAD-12 — procedural Inventor blockers:** CTC-02 and FTC-08
  have unresolved result-body selection; 15 and
  12 face areas respectively differed by more than 0.001% in a FreeCAD
  comparison. Keep these cases out of the verified analytic path.

- **CAD-12 — larger analytic parts:** CTC-04 now opens with 49,464
  triangles. All 368 measured face types, areas and tight bounds matched
  an independent FreeCAD import. Verify sphere radii and cone half-angles
  as well as ring geometry. The two skipped dimension annotations are
  identified by their source records, not assumed harmless by severity.
  Five of 11 NIST Inventor 2021 parts now pass. A separate local example
  still opens.
  The published cadmpeg 0.7.12 Linux binary produced unchanged body
  properties and STEP entity counts for all ten convertible cases and
  still refused FTC-07. Keep the 0.7.11 pin for now.

- **CAD-12 — [Inventor parts](inventor.md):** the FTC-11 converter
  warning covers both signed radii and self-intersection. Checked four
  regular ring tori and every trimmed face against the original part,
  including surface type, area and bounds. FTC-11 now passes (20,624
  triangles), bringing the NIST set to four of 11. The other ten results
  are unchanged. Reordered, missing and altered face records were refused.

## Linux prototype

The first slice uses Rust with `egui` for the desktop shell, Poppler for PDF
pages, and an Open Cascade helper for STEP geometry. Reuse open-source
backends rather than requiring every reader to be Rust. Local audio/video
playback uses GStreamer and pauses when the user leaves its tab. Subtitle
and track selection are separate capabilities.

Validate PDF page navigation, model orbit and the orientation cube, keyboard
navigation, and tab switching with real files. Keep expensive decoding off
the UI thread and render pages as needed. Qt remains a fallback if Rust and
`egui` make CAD integration or basic desktop interactions unnecessarily
difficult.

The prototype includes DXF model-space pan and zoom. Treat paper-space
layouts, layers, and linked drawing assets as separate capabilities. Support
NixOS and ordinary Linux. Windows is a later target.

## Format targets

| Family | Early targets | Additional targets |
| --- | --- | --- |
| Documents | PDF, plain text (`.txt`), Markdown (`.md`, `.markdown`) | EPUB, Office and OpenDocument files |
| Images | PNG, JPEG, WebP, SVG, TIFF, GIF | HEIF/HEIC, AVIF, camera RAW |
| Audio and video | MP3, WAV, FLAC, MP4, MKV, WebM | More containers and codecs |
| Exchange CAD and meshes | STEP, IGES, BREP, STL, OBJ | glTF, 3MF, JT, PLY, IFC |
| Native 3D CAD | SolidCraft (`.sc`, legacy `.solidcraft`) | Inventor (`.ipt`, `.iam`), SOLIDWORKS (`.sldprt`, `.sldasm`), CATIA, Creo, NX, Solid Edge, Fusion 360, FreeCAD, Alibre, IronCAD |
| 2D CAD | DXF | DWG, DGN, native drawings such as SOLIDWORKS `.slddrw` and Inventor `.idw` |
| Other data | CSV, JSON, XML | Archive browsing and other data viewers |

The [README](../README.md#file-specific-tools) lists implemented support;
the table above includes future targets. Support for a CAD application's
parts does not imply support for its assemblies or drawings. See the
[format catalog](formats.md) for additional candidates and the
[folder browser design](file-browser.md) for the browsing workflow.

## Implementation and verification

- Keep format backends separate from the UI and reuse open-source libraries
  for decoding and rendering. Choose a compatible open-source license for
  Formatlas and document dependency licenses before release.
- Investigate native SolidCraft early. Its
  [upstream source](https://github.com/tangency-labs/solidcraft/tree/v0.61.0)
  documents both extensions and provides versioned file-reading code.
- [Fusion import tests](fusion.md) found that a valid STEP conversion can
  still include hidden components or omit linked parts. Keep the experimental
  preview limited to parts without assembly occurrences until both cases are resolved.
- If an appropriate open-source reader isn't available, defer native
  support and suggest an exchange format such as STEP for models or DXF/PDF
  for drawings. Proprietary integrations are outside the first release.
- Record coverage by extension, tested version, and capability. Distinguish
  an embedded preview from rendered geometry or a readable drawing. Test
  assembly references and drawing layouts, dimensions, and layers separately.
  Report missing references and unsupported features.
