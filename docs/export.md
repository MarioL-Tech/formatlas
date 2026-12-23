# Export and conversion

Formatlas should offer **Export As** for an opened file when it can write a
compatible format from the data it loaded. Export creates a separate file;
the original stays read-only where applicable. Show only valid output
formats and explain what will be lost. The prototype exports to new
destinations only; it never replaces the source or an existing file.

| Conversion | Status | What to preserve or report |
| --- | --- | --- |
| SOLIDWORKS assembly → CSV | Implemented | [Saved part reference counts](solidworks.md#saved-assembly-structure), flags and configuration labels for the entire inventory. Not a manufacturing BOM. |
| Inventor assembly (`.iam`) → STEP (`.step`) | Target | Read the assembly and its referenced parts and subassemblies. Preserve geometry, units, and component placement; keep the assembly structure where supported. Report missing references before writing an incomplete model. STEP does not preserve Inventor's feature history or assembly constraints. |
| STEP → STL | Target | Export a triangle mesh for printing or visualization. Warn that STL has no standard unit metadata and does not preserve CAD features or assembly structure. |
| DXF → SVG | Implemented | Export the model-space vector appearance, not editable CAD entities or paper-space layouts. |
| PDF page → PNG | Implemented | Export the current page as an image, up to 1800 pixels per side. The output won't retain searchable text. |

Inventor-to-STEP depends on
finding a suitable open-source Inventor reader; a thumbnail or tessellated
preview is not enough for full CAD export. Verify an export by reopening it
in a compatible reader and checking the expected geometry, scale, and
structure where applicable.
