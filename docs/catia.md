# Experimental CATIA V5 display

Open a supported `.CATPart` to orbit, section or print its saved 3D mesh.
On verified cylinders and cones, Formatlas adds display points along
the stored surfaces and circular rims and uses smooth surface normals.
It preserves sharp joins and doesn't round unknown trims. Some sections
can still look faceted, and saved graphics may be out of date. This isn't a reconstructed
solid. Formatlas doesn't run CATIA, follow links, rebuild features,
interpret PMI or offer measurements on these triangles. For other parts
or for original-geometry measurements, export a self-contained STEP file.

## What qualifies

- A nested V5_CFV2 part with single-extent streams, three auxiliary
  references and one visible 3D representation. The reader checks the
  scene hierarchy, visible allocation list, ancestor identities, visibility
  overrides and main body selection. No CATProduct or CATDrawing support.
- Compressed display positions, one short face count, two-byte handles
  and a complete set of triangles, strips or fans. The separate surface
  stream must agree with the display positions, face boxes and plane,
  cylinder or cone geometry. Both sides of every boundary must match the
  native edge table and the edge endpoints must match the vertex table.
  The display must be connected, consistently wound and have positive
  signed volume. Spline boundary segments are checked against the saved
  polylines, not reconstructed as curves.
- Limits: 16 MiB file, 512 KiB per directory, 1,024 stream descriptors,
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
45°. The 14 NIST FTC/CTC CATParts tested
were refused. This isn't general CATIA support.

Format reference: the cadmpeg project's
[CATIA specification](https://github.com/cadmpeg/cadmpeg/blob/af505c33ac005bf23bf688d176fad7e46dee2107/docs/formats/catia.md),
§§3, 5 and 7 ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).
Formatlas implements a restricted display reader rather than converting
the part to STEP.
