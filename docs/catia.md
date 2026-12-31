# Experimental CATIA V5 display

Open a supported `.CATPart` to orbit, section or print **one saved 3D mesh**.
Other bodies in the model history may have no saved graphics. Formatlas
doesn't display those bodies or claim to show the entire model.
On the cylinder and cone layout, Formatlas adds display points along
the stored surfaces and circular rims and uses smooth surface normals.
It preserves sharp joins and doesn't round unknown trims. Some sections
can still look faceted, and saved graphics may be out of date. This isn't a reconstructed
solid. Formatlas doesn't run CATIA, follow links, rebuild features,
interpret PMI or offer measurements on these triangles. For other parts
or for original-geometry measurements, export a self-contained STEP file.

The graphics header must bound the saved vertices, before normalization
or adding display points. Each limit must match the corresponding
coordinate extremum exactly, except that the tool layout can round
outwards by one binary32 step. This checks the saved display, not the
extents of the native solid or whether the display is current.

## Direct Solids with face labels

Two V5R21 layouts store a Solid directly under the active tool. Formatlas
checks the visible scene against that tool and joins all face labels to
the native shell through CATMFBRP locator numbers, not row order. The three
reference planes and coordinate system are hidden construction geometry.

For the 17-face layout the reader checks the plane, cylinder, cone and sphere frames, 19 oriented
loops, 37 edge paths and 24 corners. Eight plane trims are checked as
piecewise quintic curves against the adjoining circular boundaries. The
two spherical patches use the native angular grid to verify the packed
normals. The preview keeps the 778 saved triangles, including the faceted
shoulder; it doesn't reconstruct an editable solid or apply face colors.

The second layout is a 26-face split ring with two holes. Formatlas checks
the material link, 30 loops, 72 native edges and 48 corners. The cylinder
trims define the angular stations on the two ends. Where a seam has three
parameter curves, all three must map to the same edge. Twenty curved
trims in the cap planes are checked against the adjoining cylinders over
their full length. The preview keeps all 664 saved triangles. It doesn't
apply the material or enable measurements.

## Threaded sleeve display

For two V5R21 Shaft layouts, the two Thread features replace the outer
and inner face references in turn. Their carriers and trims stay the
same. Formatlas verifies the final scene, both annotation inputs, the
six faces, eight loops and twelve edges. It shows the saved smooth
walls, not modeled thread teeth. It neither evaluates the design table
nor opens referenced files.

The negative-axis layout has 26 outside and 20 inside stations per
end. Its normal words must match six encoding passes using a binary32
reciprocal. The positive-axis layout has 32 outside and 26 inside
stations, two encoding passes and a different feature tree. Its local
face senses are opposite to the shell senses. The reader checks the
layout before decoding normals; it doesn't try both windings or pick
an encoding per point.

## Saved assembly structure

Selected flat V5R21 `.CATProduct` files open in **Saved structure**.
Filter by instance name, internal product label or saved reference filename.
Select an occurrence to see all three names and its saved translation in
millimetres. Two placements of the same part remain separate rows.
The optional 130 × 110 JPEG is a static thumbnail: zooming it doesn't
load parts, and selecting a row doesn't change the image. A missing or
unreadable thumbnail doesn't prevent browsing the structure.

The reader accepts one compact layout with three direct occurrences of
two or three distinct parts, up to 1 MiB. It checks the indexed product
container, startup references, component list, representation links and
rigid placements. Each occurrence, representation bag and shape must
agree on the same document ID and symbol index. Their totals must agree
with the saved reference counts. Only the filename leaves the isolated
reader, never the stored directory or document ID.

This list doesn't establish which components are visible or suppressed.
It isn't a bill of materials. No linked files are opened, and there is
no assembly geometry or measurement mode. For interactive 3D, export
a self-contained STEP file from the original application.

## What qualifies for a part preview

- A nested V5_CFV2 part with one visible 3D representation and three
  auxiliary references, a compact Split, planar or rounded Pad scene, or a ring-shaped part
  with a separate coordinate system. A second four-allocation layout
  contains a solid followed by three placed coordinate systems. Selected
  drilled parts have a chamfer result and a single translated triad.
  A mechanical tool layout has seven triads in two construction sets.
  The reader checks the scene hierarchy, visible allocation list, ancestor identities, visibility
  overrides and main body selection. No CATDrawing support.
- Compressed display positions, one short face count, one- or two-byte handles
  and a complete set of triangles, strips or fans. The separate surface
  stream must agree with the display positions, face boxes and any stored
  plane, cylinder, cone, sphere or ring torus. Both sides of every boundary must match the
  native edge table and the edge endpoints must match the vertex table.
  The display must be connected, consistently wound and have positive
  signed volume. Spline boundary segments are checked against the saved
  polylines, not reconstructed as curves.
- For compact Split graphics, check the selected main body, current
  feature, memberships and empty sibling. Preserve the saved triangles.
  Where no analytic parameters are stored, only the bounds and topology
  can be checked. Smooth shading uses shared handles within each face,
  not fitted curves.
- For V5R21 CGM runs starting at byte 71, check the header marker
  and require the declared record count and byte length to end at
  the same record. Allocation addresses can skip numbers, so the
  last address is not a record count.
- For selected V5R21 planar parts, verify a single Solid under the
  main body and an empty construction set selected as current. Require
  all four scene bounds to agree with the points, a short coordinate
  count, no curved normals, one straight-edge table and one native
  vertex per position. Check winding and closed edges after packing.
- A centered rectangular V5R21 Pad can have its hidden profile in a
  separate sketch group before the visible body. Follow the tool's
  output to the Pad and its Solid, and the profile back to that sketch.
  Match both CGM bodies to the same shell, its six planes, four edges
  per face and eight corner records. Keep the 12 saved triangles.
  This does not resolve other sketch groups or reconstruct a solid.
- A one-sided rectangular V5R21 Pad can reuse the sketch plane and
  four sketch curves for its lower face. Check both parameter curves
  on each of the 12 edges and their endpoint references. The only
  surface allocation must also appear in both trailing body lists.
  The tool owns a material entry alongside the Pad, not a second part.
  The two unnamed directory ranges never supply geometry. Display
  the saved triangles without inferring color or measurement rights.
- A separate V5R21 layout has one current Pad with two rounded ends.
  Verify the Pad's Solid output, profile and hidden sketch, and match the
  visible allocation to the final CGM body. All six face IDs, 12 edge
  IDs and eight vertex IDs must match their respective record types
  in that body, not the earlier sketch. The analytic ends, not the
  polygon extrema, must explain the CGM box and all four scene bounds.
  Check both half-cylinders, four planes, packed normals, circular and
  straight trims before refining the display. This is not a sketch solver.
- The V5R21 socket layout has three Pads followed by two Pockets.
  Follow each result link and check the five hidden profiles. Follow
  the visible allocation to its CGM shell, not the end of the journal.
  Match face orientations, analytic surfaces, loops, edge incidence
  and vertex references. Keep the original triangles, including those
  around the transverse opening. Neither the assembly nor a separate
  mesh is needed.
- A V5R21 support with two stepped shafts uses a direct Solid and an
  empty construction set. Its one-byte handles refer to long coordinate
  and normal tables. Follow the selected CGM shell and check all 18
  faces, 22 loops, 36 edges and 24 vertices. Match the shaft stations
  on both ends of each half-cylinder and check the stored normal words.
  Keep the original display triangles. The support opens on its own;
  this does not add assembly geometry to CATProduct.
- The V5R21 chamfered washer uses a separate directory layout.
  Account for the unnamed range without reading it as a stream.
  Check both copies of each named entry and match child identities
  and names against the parent tables. Follow the active tool's
  Chamfer back to its Pad and check the selected eight-face shell.
  The two native cone frames are left-handed. Check their orientation,
  trim intervals and positions against the saved normals and all five
  circular stations. Keep all 372 original triangles. A second layout
  stores appearance on the part instead of the tool. Its eight extra
  display handles must repeat the same positions and normals on the
  matching halves of the bore, chamfer and outside wall. A smaller
  312-triangle variant has no unnamed range or tool appearance block.
  Its current feature is the Chamfer itself. Check the shorter coordinate
  table, full normal table and outer edge markers against the saved
  base circle's start parameter. A 192-handle variant with appearance
  on the part shifts only the base rim. Require distinct position/normal
  pairs and reproduce all three signed-word encoding passes on every
  curved patch. Locate the final material identity after its two class
  selectors, not inside a later reference. These layouts do not enable arbitrary
  chamfers, materials or native dimensions.
- For the saved coordinate systems, check the ordered plane diagonals
  against the labelled axes. On the XY plane their sum must point along
  positive X and their difference along positive Y. Check YZ and ZX
  in the same order. Perpendicularity alone would allow a rotated or
  reversed pair. These construction planes do not place the solid.
- For the ring layouts, verify the main body's single Solid or its
  current fillet after a pocket, plus a separate coordinate system
  with origin, labelled axes and three planes. Only the part is drawn.
  Decode the packed normals and match them against the curved faces.
  Handles beyond the normal table must occur only on flat faces.
  Use analytic shading normals. For coarse, mixed-normal rings, refine
  coaxial cylinders and tori together. Bisect both torus angles and
  split a shared circular trim only at a point that agrees with both
  faces. Keep the saved mesh if the three subdivision passes could
  exceed 100,000 triangles, change winding or collapse display vertices.
- For the three-coordinate-system layout, follow each material feature's
  input back to the previous solid result. The saved fillet is followed
  by four construction points, not another solid. The final three points
  supply the axis origins. Verify each triad separately; never apply its
  placement to the part.
  Allow an extended first edge count (255–1,024) and up to
  one binary32 spacing of the center coordinate, capped at 0.000031 mm,
  when checking rounded face bounds, planes, cylinders and circular edges.
- For the drilled layout, verify the part's own CGM allocation sequence,
  visible solid and triad intervals, twelve-coordinate axis definition,
  final chamfer and in-work point. Do not select the drawing's separate
  geometry. Apply the same bounded rounding allowance to circular edges
  only. For the standard axis encoding, restore an in-plane direction
  when the squared residual is at most four binary32 epsilons.
  A bore tip has no unique normal: check both half-cone
  fans against their shared apex, circular rim and cylindrical wall, then
  use the triangle normal at the tip and surface normals elsewhere.
- On the last two layouts, check the original mesh before refining it.
  For up to 16,384 input triangles, subdivide cylindrical walls and
  verified circular rims shared with planes or drill tips. Keep every
  saved point. If a narrow flat triangle would flip, try swapping one
  diagonal inside a convex region of the same flat face. Otherwise leave
  that span alone on both sides. If the triangle budget, final winding
  or packed topology checks fail, use the complete original mesh.
- For the mechanical tool layout, follow the tool's output through four
  user-defined features. Check each component against its output, storage
  identity, owner and solid. Never run the features. The current feature
  is a hidden construction set, not the displayed result. Require two
  groups of five and two axes separated by an empty group, and verify
  the wide style keys against their packet types and visibility flags.
  Check spherical faces, both drill tips and truncated cones separately.
  This layout extends both the first edge count and the vertex count
  (255–1,024). For each circular trim sample, require overlapping
  binary32 rounding intervals for the distance and radius, with an
  absolute discrepancy below 0.000031 mm. Keep the saved triangles.
- Limits: 16 MiB file, 512 KiB per directory, 1,024 stream descriptors
  with up to eight extents each,
  2 MiB main display stream, 16,384 part entities, 254 faces, 65,535
  position entries and 100,000 triangles. Python reads the file inside
  the existing offline Bubblewrap sandbox. There is no converter fallback.

## Verification

A real part had 314 position entries and 546 triangles across 40 faces.
An independent reader checked all 59 native vertices and the two uses of
all 89 edges. For all 40 faces the display vertices and box extrema
matched the analytic surfaces and bounds to within one millionth of
the corresponding face-box diagonal. This checks the vertices, **not**
the curved surface between them. With display refinement, every checked
circular segment on this example spans less than 2° instead of up to
45°.

A second, compact example had 238 handles, 21 faces and 328 triangles.
An independent reader matched both uses of all 53 edges and all 34
native vertices. Three planes and a cylinder had analytic parameters;
the remaining 17 faces did not.

The two standalone parts from the
[cable joint](https://github.com/parthkonde1273/Cable-Joint-Design-in-CATIA-V5/tree/22271f7880b6e88fb4d773743e8726168ae32385)
matched all 44 and 12 oriented triangles of their separate STL exports.
The exported files were only used for verification. Neither the other
part nor the product file is required to open a part.

The [cotter joint](https://github.com/parthkonde1273/Cotter-Joint-Design-in-CATIA-V5/tree/f3673a14a8e5a6b3ad82886200f1210dc0530a75)
key matched all 108 oriented STL triangles. Its four half-circle rims
went from 13 to 104 segments each. The largest measured chord sag on
these rims fell from about 0.1823 to 0.0029 mm. All 56 original points
remain in the 1,824-triangle display. These numbers describe this
preview, not a dimensioning tolerance or a complete assembly.

The socket's 640 oriented triangles matched its STL export. All 318
distinct positions survived packing, with a maximum difference from
the export below 0.000007 mm. The reader reproduces all 424 normal
tags and 756 signed words from the checked cylinders. Each encoding
rounds the component to binary32, multiplies by 32767, truncates toward
zero and divides by 32767. Three passes match the regular 24-station
outer ring; two match the other cylinders. These are fixed checks for
this layout, not a general CATIA encoding rule or evidence of how many
times a file was saved. The spigot remains unsupported: four faces use
one native edge, but the display table lists only two.

Six of 14 NIST FTC/CTC CATParts passed. For FTC-11 CT5290 the independent
reader matched all 7,580 triangles, 24 edges and 16 vertices. Four
half-torus faces, four cylindrical faces and two planes form a single
closed surface. Its display volume is about 0.14% below the analytic
profile.

FTC-11 CT5315 has 526 position handles but only 502 curved-face
normals. The other 24 handles belong exclusively to flat faces.
All 940 saved triangles, 128 native edges and 84 native vertices
matched independently. The outer and inner rims went from 28 and 20
segments to 224 and 160. Across the coaxial curved faces, the largest
deviation sampled at triangle edge midpoints and centroids fell from
0.333 mm to under 0.0057 mm. This is a display check on one part,
not a tolerance guarantee or a precision model.

For CTC-03 CT5290, an independent reader matched 5,932 triangles,
2,934 positions, 354 two-sided edges and 236 tagged vertices. The
62 planar faces and 58 cylindrical faces form one closed shell.
All 1,647 visualization groups were checked, including the saved solid
output and the three separate datum groups. This checks the saved
display, not which annotation capture CATIA would activate.

For CTC-01 CT5290, all 117 face bounds and sampled vertex positions
agree with the original planes, cylinders and cones within one millionth
of each face-box diagonal. Checked all 6,932 saved triangles,
including the two drill tips. Independently checked 318 physical edges,
206 tagged vertices and one connected shell. The verification concerns
the saved display only, not current solid geometry.

An independent reader traced all 90 circular edges on CTC-01 and
116 on CTC-03 through the refined displays. It checked the original
points, both incident faces, unchanged noncircular edges and closed
shells after packing. The largest chord sag on these rims fell from
about 0.010 mm to 0.0025 mm or less on each part. This describes the
display of those two examples, not an engineering accuracy guarantee.

FTC-06 CT5290 and CT5315 have different histories but the same saved
geometry. An independent reader checked 187 faces, 17,411 position
handles, 476 edges, 310 native vertices and 34,266 triangles per file.
Both displays form one closed shell. The packed positions differ from
the saved samples by less than 0.000008 mm. This comparison checks the
display encoding, not the accuracy of the samples against a solid.

Format reference: the cadmpeg project's
[CATIA specification](https://github.com/cadmpeg/cadmpeg/blob/af505c33ac005bf23bf688d176fad7e46dee2107/docs/formats/catia.md),
§§3, 5–7 ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).
Formatlas implements a restricted display reader rather than converting
the part to STEP.
