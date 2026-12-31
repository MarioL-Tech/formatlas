# Export and conversion

Formatlas should offer **Export As** for an opened file when it can write a
compatible format from the data it loaded. Export creates a separate file;
the original stays read-only where applicable. Show only valid output
formats and explain what will be lost. The prototype exports to new
destinations only; it never replaces the source or an existing file.

| Conversion | Status | What to preserve or report |
| --- | --- | --- |
| 3D Components → CSV | Implemented | Loaded tree for STEP, Inventor IAM, FreeCAD and other models with component rows, except SOLIDWORKS assemblies. Includes hidden rows. |
| SOLIDWORKS assembly → CSV | Implemented | [Saved part reference counts](solidworks.md#saved-assembly-structure), flags and configuration labels for the entire inventory. Not a manufacturing BOM. |
| Inventor assembly (`.iam`) → STEP (`.step`) | Target | Read the assembly and its referenced parts and subassemblies. Preserve geometry, units, and component placement; keep the assembly structure where supported. Report missing references before writing an incomplete model. STEP does not preserve Inventor's feature history or assembly constraints. |
| STEP → STL | Target | Export a triangle mesh for printing or visualization. Warn that STL has no standard unit metadata and does not preserve CAD features or assembly structure. |
| DXF → SVG | Implemented | Export the model-space vector appearance, not editable CAD entities or paper-space layouts. |
| PDF page → PNG | Implemented | Export the current page as an image, up to 1800 pixels per side. The output won't retain searchable text. |

**Components CSV** uses one-based row and parent numbers in tree order.
The root has no parent. Each group reports total and visible leaf counts
and triangle counts. `Display triangles` includes hidden descendants.
The appended `Visible display triangles` column counts only visible
leaves in that branch. A hidden component keeps its full triangle count
and reports zero visible triangles.
For branch totals, sum component rows, not their groups. Visibility means the tab's hide/show
filter when export was requested, not whether a part is in front of the
camera or cut by the section plane. The file lists loaded occurrences,
not linked files, material quantities or measured geometry. Labels omit
directory prefixes and guard spreadsheet formula prefixes.

Columns 9–11 repeat the first row, total count and visible count for
each exact loaded component name across the tree. Columns 12–13 give
the total and visible display triangles for that name. Groups leave
all five fields empty. Keep rows where `Row` equals `First same-name row`
before adding or sorting the name totals.

For example, rows 3 and 6 share a name and have 12 and 30 triangles.
If only row 6 is visible, columns 9–13 on both rows read `3,2,1,42,30`. Keep row 3
even though it is hidden. The totals use each occurrence's own triangle
count. Names are compared before stripping directories; equal CSV labels
need not refer to the same name.

Columns 14–15 describe each occurrence, including hidden ones:
`Styled display triangles` counts triangles with a loaded color.
`Display sRGB` gives that color as `#RRGGBB` or says `Mixed` if several
colors occur. For example, `2,#000000` on a 12-triangle component
means two black triangles and ten unstyled ones. A fully unstyled
component has a zero count and no color. Both fields are blank on
groups and when no color table loaded. These values exclude default
blue, lighting and selection highlights. They do not identify materials.

Inventor-to-STEP depends on
finding a suitable open-source Inventor reader; a thumbnail or tessellated
preview is not enough for full CAD export. Verify an export by reopening it
in a compatible reader and checking the expected geometry, scale, and
structure where applicable.
