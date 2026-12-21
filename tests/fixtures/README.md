# STEP assembly

`nested.step` is an original Open Cascade 7.9 assembly. The Frame contains
two occurrences of Pair. Each Pair contains two occurrences of the same
8 × 3 × 2 mm Block, the second rotated 90° about Z and translated by
(14, 0, 4) mm. The right pair is rotated 180° and placed at (30, 20, 10)
mm. Overall dimensions: 30 × 20 × 16 mm.

# FreeCAD fixtures

`placements.FCStd` is an original FreeCAD 1.1.1 document with a rotated
20 × 10 × 5 mm block, a 6 × 4 × 11 mm child inside a rotated App::Part,
an internal link to the block and a hidden 500 mm cube. The document UUID
was replaced with a fixed test ID. FreeCAD reports three visible solids
of total volume 2,264 mm³, or 2,000 mm³ with the parent hidden.

`box.FCStd` is the unmodified
[uniform appearance fixture](https://github.com/cadmpeg/cadmpeg/blob/af505c33ac005bf23bf688d176fad7e46dee2107/corpus/freecad_fcstd/fixtures/uniform_appearance.FCStd)
by the cadmpeg project contributors, dedicated to CC0-1.0.
The [authoring script](https://github.com/cadmpeg/cadmpeg/blob/af505c33ac005bf23bf688d176fad7e46dee2107/corpus/freecad_fcstd/author_uniform_fixture.py)
creates a 10 × 20 × 30 mm box in FreeCAD 1.0.0, revision 39109.
The preview test checks the geometry, not the appearance.

# Hole spacing

`hole-spacing.iges` is an original 20 × 14 × 6 mm plate exported by
FreeCAD 1.1.1. Two through holes along Z have centers at (6, 4) and
(14, 10) mm and radii 2 and 1.5 mm. Their axes are 10 mm apart.
The walls are IGES type 120 surfaces of revolution.
