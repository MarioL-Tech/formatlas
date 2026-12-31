# Siemens NX saved part displays

Formatlas can orbit, section and print a picture of **one saved display
mesh** in selected NX `.prt` files. It does not reconstruct the solid,
measure features, evaluate history or load references. Creo shares the
`.prt` extension but uses a separate reader for static saved pictures only.
The mesh can be coarse or stale. It cannot establish the latest feature
suppression, layer visibility or which Parasolid changes NX would apply
on reopening. Export STEP from the original application for solid viewing
and measurements.

## What qualifies

- A version 6 SPLMSSTR part, not just a matching extension. Select one
  indexed `/Root/UG_PART/DisplayJT` document, not the separate FastLoad
  graphics. Reject ambiguous directories and saved toggle streams.
- Check the JT 9.4 table, segment coverage and compressed data against
  the original bytes. Require the complete scene to contain one partition,
  one level-of-detail node and one triangle shape. Validate the local
  shape binding, flags and empty attribute lists. Never open `Proxy.jt`.
- Use cadmpeg 0.7.11 in the offline preview sandbox to decode the shape.
  Match each polygon corner to its original position in metres and its
  separately indexed normal. Check bounds, counts, area, orientation,
  connected edge pairing and positive signed volume. Require a single fan
  around each vertex and the same Euler characteristic as the partition,
  both before and after packing. Each face group must also be connected
  through its own triangle edges. Sharing only a vertex or connecting
  through a different group does not suffice. Adjacent faces may subdivide
  a common edge differently: compare the segments within 0.00005 mm of the
  line, without moving vertices, filling holes or altering the displayed
  triangles.
- Two long edges can overlap briefly when the two sides place their split
  points close together. For a comparison interval of 0.0001 mm or less,
  require reciprocal splits on nearly opposite edges, each over 500 times
  longer than its projected interval. The interval must exceed 0.00004 mm,
  with transverse error at most 0.00001 mm. The same two face groups and
  four triangles must agree before and after packing. Actual saved and
  packed triangle edges must still exceed 0.0001 mm.
- Require a corroborating partition with one shell. Match each partition
  vertex to one distinct display position within 0.001 mm, comparing
  roundoff-level duplicates as for seams. Match each group to one face
  by its complete set of partition vertices, including isolated loop
  vertices at poles. The sets must be nonempty and unique. Each
  boundary loop must close in order, and the two uses of each edge
  must point to one another in opposite directions. Follow each use
  from its start corner to its end corner in both display seam graphs,
  before and after packing. The neighboring group must stay the same
  along the path. Account for every segment between groups exactly
  once in each direction. This checks connectivity, not the exact
  trim curves, persistent face IDs or which Parasolid deltas apply.
  Unselected plain body images are not substitutes for the display
  or the partition.
- Check the partition's straight, circular and elliptical edges against
  their endpoints. In both seam graphs, straight paths must stay on the
  finite segment. For arcs, allow straight chords between curve points:
  require the path to stay in the arc plane, inside the disk and on the
  arc side of the endpoint chord. For ellipses, first stretch the minor
  axis to form a circle. Each distance check uses 0.00005 mm in the
  checked coordinates.
- Require the projected positions to advance in the partition's
  direction on both uses of each line or arc. On an arc, no step may
  span more than half a turn. In particular, a single chord cannot
  confirm the long way around a circle. A semicircle's diameter chord
  may have a split at its center, counted once at the middle angle.
  These checks do not prove exact trim accuracy: a path can still bow
  inward while advancing.
- For degree-one intersection guides, match the two surfaces to the
  adjacent faces. A full guide must reach both partition corners and
  agree with the attached parameter-space curve on each side. On a
  cylinder, the stored angles and heights must reproduce the 3D guide
  points. For a clipped two-point guide between perpendicular cylinders,
  require one anchored end and check both corners against both cylinders.
  Project the corners onto the guide to check the stored limits. A
  corner need not lie on the straight guide itself.
- On open intersections, require both the guide and the display path
  to advance along the chord between the partition corners. This does
  not bound sideways deviations.
- On closed intersections, use the coordinate plane where the guide
  encloses the largest absolute signed area. Around the mean of its
  projected control points (counting the closing point once), the
  guide and the displayed loop must each turn once in the same
  direction without doubling back. This checks order, not whether
  every intermediate point was saved or the two curves coincide.

## Parts with cached bodies before the partition

The additional layout has plain images (roles 14 then 16), a partition
(role 19) and deltas. Require an explicit report that all plain images
were withheld, and match the topology and face supports to the partition
stream. Normalize the centred display in powers of two relative to the
stored metre unit to reduce rounding at seams. Both topology checks still
apply. The mesh area must agree with the scene within 20 ppm in double
precision **and** within two binary32 steps when accumulating square
metres in face-group order. Partition-first files keep the 10 ppm check.

On this layout a narrow triangle at a cylindrical trim can have a facet
normal that differs substantially from the radial corner normals. Allow
only two disjoint tips on a patch, each including an original trim vertex.
Match the entire patch to one inward Z-axis cylinder, including all four
trim vertices, positions within 0.00005 mm of the cylinder and radial
normals within 0.000002 in vector length. At most 16 such triangles may
account for less than 10 ppm of the mesh area. Preserve their original
winding and normals.

## Limits

Seam matching checks connectivity within a tolerance. It does **not**
make the triangles watertight. In four supported NIST parts, adjacent
face groups had small contacts and crossings near matched seams.
Packing the positions for display removed some contacts and introduced
others. The offline [comparison](roadmap.md#cad-acceptance-checkpoint--not-final)
does not establish a general error limit for NX parts.

Limits include 16 MiB input, 2 MiB display stream, 64 MiB decoded document,
512 corroborating faces, 8,192 open edges before seam matching, 30,000
triangles and a 45-second decoder timeout. The reader does not use a
STEP fallback. Vertex and seam searches each have a four-million-candidate
budget per pass. Unsupported parts, assemblies and ambiguous scenes fail
rather than showing a partial model.

Format reference: the cadmpeg project's
[Siemens NX specification](https://github.com/cadmpeg/cadmpeg/blob/af505c33ac005bf23bf688d176fad7e46dee2107/docs/formats/siemens_nx.md),
§2 ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).
The checks above describe Formatlas's narrower display policy.
