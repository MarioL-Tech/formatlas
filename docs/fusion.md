# Fusion preview feasibility

Formatlas does **not** open Fusion archives yet. Export STEP from Fusion
for now. A local converter can recover useful geometry, but even a valid
solid model can show the wrong set of components.

## What was verified

The Linux test used [cadmpeg v0.7.11](https://github.com/cadmpeg/cadmpeg/releases/tag/v0.7.11)
offline with read-only inputs and separate scratch directories. It covered
20 F3D files and five F3Z assemblies from the [fixture corpus](https://github.com/cadmpeg/cadmpeg/tree/af505c33ac005bf23bf688d176fad7e46dee2107/corpus/f3d),
the public `tiny_thinkpad.f3d` sample, and three deliberately incomplete F3Z
copies. All 29 source checksums stayed unchanged. Formatlas's Open Cascade
helper tessellated all 26 intact conversions. FreeCAD 1.1.1 checked the
resulting STEP solids, volumes and bounding boxes against available
[Fusion reference values](https://github.com/cadmpeg/cadmpeg/blob/v0.7.11/corpus/f3d/README.md).

| Test | Result |
| --- | --- |
| Profile regions, cuts, mirror/remove, patterns and combined bodies | 14 volume checks agreed within 0.01 mm³. For `region_D.f3d`, the file produced two 40 mm³ solids. The reference says 40 mm³ without specifying whether that is per solid; total volume remains unconfirmed. |
| Five `occurrence_*.f3d` cases | Captured and uncaptured moves, a second instance, initial placements and a renamed component matched the expected positions. |
| `F30a.f3z` and `F30b.f3z` | Both 5,000 mm³ solids moved by (+20, +30, +50) mm as expected. |
| `hidden_part_in_linked_design.f3z` | **Failed visibility:** eight solids exported, six visible in Fusion. The converter returned success even with the strict flags below. |
| Missing links | Removing the linked part from F30a or either linked document from the hidden-part assembly produced three broken archives. Without the loss check, all three returned success and two still rendered as partial assemblies. With the loss check, all three were refused. |

## Checks for any future importer

Use an isolated temporary directory for each conversion. The tested
command was:

```sh
cadmpeg convert input.f3z --no-salvage --reject-empty --reject-errors \
  --reject-lossy --reject-lossy-floor error --report report.json -o result.step
```

Check the exit status, report status, geometry transfer and the STEP
result. Also inspect the namespaced codes in `decode_report.losses`:

- `f3d/xref.member-missing` indicated missing parts. Do not silently show
  the remaining parts as a complete assembly.
- `f3d/assembly.occurrence-visibility-native` and
  `f3d/geometry.brep-blob-undecoded` flagged the hidden-part failure as
  warnings, not errors. Do not present such output as the saved visible model.
- `f3d/scene.visibility-native` appeared on 25 of the 26 intact conversions,
  including the correctly placed F30 cases. It is not a reliable way to
  distinguish the known failure.

These are observations from one converter version, not a proof of
fidelity for other files. Any preview would be converted geometry, not
Fusion history or native parametric editing.
