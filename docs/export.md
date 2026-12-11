# Export and conversion

Formatlas should offer **Export As** for an opened file when it can write a
compatible format from the data it loaded. Export creates a separate file;
the original stays read-only where applicable. Show only valid output
formats, explain what will be lost, and ask before replacing an existing
destination. Never overwrite the source during export.

| Candidate conversion | What to preserve or report |
| --- | --- |
| Inventor assembly (`.iam`) → STEP (`.step`) | Read the assembly and its referenced parts and subassemblies. Preserve geometry, units, and component placement; keep the assembly structure where supported. Report missing references before writing an incomplete model. STEP does not preserve Inventor's feature history or assembly constraints. |
| STEP → STL | Export a triangle mesh for printing or visualization. Warn that STL has no standard unit metadata and does not preserve CAD features or assembly structure. |
| DXF → SVG | Export the drawing's visible vector appearance, not its editable CAD entities or dimensions. |
| PDF page → PNG | Export a rendered page as an image. The output won't retain searchable text. |

These are targets, not implemented conversions. Inventor-to-STEP depends on
finding a suitable open-source Inventor reader; a thumbnail or tessellated
preview is not enough for full CAD export. Verify an export by reopening it
in a compatible reader and checking the expected geometry, scale, and
structure where applicable.
