# Formatlas

Formatlas is a local desktop app for opening many kinds of files in
one place. Browse a project folder, inspect a CAD model, read its drawings,
and edit the accompanying notes or data without switching apps.

Formatlas is designed to work offline on Linux, including NixOS and
distributions that don't use Nix. Windows is also a target. The first
release is intended to be fully open-source, without paid readers,
proprietary SDKs, or cloud conversion.

## File-specific tools

The prototype changes tools with the active file:

| Supported formats | What you can do | Access |
| --- | --- | --- |
| Fusion (`.f3d`, experimental) | [Preview single- or multi-body parts](docs/fusion.md) converted locally. Hidden bodies may appear. No measurements, assemblies, history or `.f3z`. Export STEP from Fusion if a file is refused. | Read-only |
| Inventor parts (`.ipt`, experimental) | [View a single saved solid](docs/inventor.md), including selected formed sheet-metal parts. No drawings, flat pattern generation, model-state switching, annotations, history or measurements. | Read-only |
| Inventor assemblies (`.iam`, experimental) | [View a saved assembly mesh](docs/inventor.md#saved-assembly-mesh) in selected flat assemblies and one nested layout. Select, hide or isolate placed parts and groups. No linked file access, solid reconstruction or measurements. | Read-only |
| Alibre (`.AD_PRT`, experimental) | [Preview one saved solid](docs/alibre.md) from selected Alibre Design parts. No assemblies, sheet metal, history or measurements. | Read-only |
| SOLIDWORKS parts (`.sldprt`, experimental) | [Preview saved solids](docs/solidworks.md#saved-part-solids) and isolate individual bodies. Selected older parts show a [checked saved mesh](docs/solidworks.md#older-part-meshes) instead. No drawings, history, PMI or measurements. | Read-only |
| SOLIDWORKS assemblies (`.sldasm`, experimental) | [Inspect saved 3D meshes](docs/solidworks.md#saved-assembly-mesh) in selected flat and nested assemblies. Search the tree, locate copies and [export the saved tree or grouped part counts](docs/solidworks.md#saved-assembly-structure) as CSV, not a manufacturing BOM. No linked file access or measurements. | Read-only + CSV export |
| CATIA V5 parts (`.CATPart`, experimental) | [View one saved 3D mesh](docs/catia.md) in selected files. Other bodies may have no saved graphics. No solid reconstruction or measurements. | Read-only |
| CATIA V5 assemblies (`.CATProduct`, experimental) | [Search the saved structure](docs/catia.md#saved-assembly-structure) in selected flat V5R21 files. Inspect each occurrence and zoom the saved image. No linked file access, 3D or measurements. | Read-only |
| Siemens NX parts (`.prt`, experimental) | [View a saved display mesh](docs/nx.md) in selected NX parts. No assemblies, solid reconstruction or measurements. | Read-only |
| Creo parts (`.prt`, `.prt.1`, etc., experimental) | Browse indexed JPEG pictures in selected Creo 4, 6, 9 and 10 parts, including compressed main pictures in some Creo 6 files. These are small saved images, not interactive 3D or measurable geometry. | Read-only |
| SolidCraft (`.sc`, `.solidcraft`, experimental) | [Preview one cached solid](docs/solidcraft.md) from selected 0.44.1 or 0.61.0 design containers. No recompute, drawings, assemblies, history or measurements. | Read-only |
| STEP (`.step`, `.stp`), STL, OBJ | Orbit, pan, fit, zoom, and click the orientation cube for an animated turn to a standard view. Browse and isolate parts in supported STEP assemblies. OBJ shows geometry without materials. | Read-only |
| DXF | Switch between model space and supported paper sheets. Pan and zoom either view. Measure supported lines, circles and arcs or export SVG in model space only. | Read-only |
| PDF | Scroll continuously, jump by page number or an internal link, and open web links by clicking. Use **Ctrl+wheel** to zoom, or export the page at the center of the view as PNG. | Read-only |
| DOCX | Read body and table text, follow bookmarks and saved cross-references, or click HTTP(S) links. No page layout or embedded content. | Read-only |
| Local audio and video, including WAV, MP3, FLAC, MP4, WebM, and MKV | Use the centered play/pause and 10-second skip controls, seek on the timeline, or adjust volume on the right. Switching tabs pauses playback. Codec support depends on the GStreamer plugins installed. | Read-only |
| GIF | Pan, zoom, fit, and play or pause animated GIFs within the preview limits. Draw and export on the first frame. Larger GIFs fall back to a still preview. | Read-only |
| PNG, JPEG, WebP, BMP, TIFF, ICO, SVG | Pan, zoom, and fit a still preview. Animation and multi-image navigation aren't supported. | Read-only |
| Plain text (`.txt`) | Edit UTF-8 text with undo/redo and optional word wrap. | Read-write |
| Markdown (`.md`, `.markdown`) | Edit UTF-8 source with green comments and highlighted headings, links and code, or switch to a rendered preview with headings, tables, and code blocks. Markdown previews don't fetch images. | Read-write |
| Python (`.py`), C (`.c`, `.h`), C++ (`.cpp`, `.hpp`, `.cc`, `.hh`, `.cxx`, `.hxx`, `.c++`, `.h++`), Rust (`.rs`) | Edit UTF-8 source with highlighted comments, strings, and keywords. Formatlas doesn't run code or follow references in source files. | Read-write |
| Nix (`.nix`) | Edit UTF-8 Nix with highlighted comments, strings and keywords. Formatlas does not evaluate files. | Read-write |
| INI (`.ini`) | Create and edit UTF-8 configuration files. Highlight sections, keys, values and full-line `;` or `#` comments without parsing or applying settings. | Read-write |
| CSV and TSV | Edit cells and add or remove rows. CSV uses commas; TSV uses tabs. | Read-write |
| JSON | Edit highlighted UTF-8 source, inspect its tree, and validate JSON before saving. | Read-write |
| IGES (`.igs`, `.iges`), Open Cascade text BREP (`.brep`) | View and navigate tessellated surfaces like STEP. Wire-only files are not displayed. | Read-only |
| FreeCAD (`.FCStd`, experimental) | Inspect saved Part shapes, Part Design bodies, rigid part groups and simple internal links. Select and isolate visible parts. No recompute, materials or measurements. | Read-only |
| 3MF (`.3mf`) | Preview triangle build items and placed components. No materials, textures, slicing, or non-mesh geometry. | Read-only |
| glTF 2.0 (`.glb`, `.gltf`) | View the default scene's static triangle meshes with node placements. Requires a single embedded binary or base64 buffer. No external resources, materials, textures, animation, skinning, morphs, sparse geometry or required extensions. | Read-only |

Use **Files → Settings → CAD controls** to choose a preset or set your
orbit and pan buttons and wheel direction. The default **Fusion 360** preset uses middle
drag to pan, **Shift+middle drag** to orbit, and the wheel to zoom.
On the ViewCube, click a face for a straight-on view, an edge for an
angled view between two faces, or a corner for an isometric view. You can
always left-drag the cube to orbit, regardless of the preset. The **View**
menu above the cube also offers named views.

Open **Shaded** in the 3D toolbar to change the display for this tab:

- **Shaded** shows the surfaces without outlines.
- **Shaded with edges** outlines open borders and sharp bends in the display mesh.
- **Wireframe** shows front and back edges. It skips flat diagonals in CAD
  previews but shows every distinct triangle edge in mesh files.

The lines are visual guides, not original CAD curves. Clicks still target
the nearest visible surface, even in wireframe. Changing the style keeps
your camera position and measurement tools. Print snapshots use the chosen
style. Large models may take a moment to prepare lines the first time.

Shaded STEP views use saved opaque RGB fills on supported solids and
faces. Copies of a single-solid part can have different colors when the
file links each fill to a specific placement. Explicit face colors take
priority. A color assigned inside a subassembly repeats with that
subassembly. Choose **Uniform blue** in the display menu to hide the
colors for this tab, including in printed views. Unstyled faces use blue.
If styles conflict or require unsupported materials or transparency,
Formatlas uses blue for the model instead.

Use **Section** to look inside a 3D model. Choose X, Y or Z and drag the
slider along that axis. **Flip** keeps the opposite side and **Center**
returns to 50%. The cut stays fixed to the model as you orbit and is
included in print snapshots. It clips the displayed surfaces, with no
filled caps or new CAD faces. The percentage is a display position, not
a dimension. Turn off **Section** to restore measurements and pins.

For supported STEP and Inventor assemblies, multi-part FreeCAD previews, multi-body
SOLIDWORKS parts and [saved assembly meshes](docs/solidworks.md#saved-assembly-mesh),
click a visible part in the model to reveal it in
**Components**, or select a part or group in the tree.
In **Components**, type part of a name or a row number such as `#12`.
Search includes hidden parts and shows the parents of matches.
**Prev** and **Next** cycle through matching rows in tree order, skipping
parents shown only for context. Selecting a hidden result does not show
its geometry. The counter shows your position among direct matches.
When a search matches several but not all parts, **Isolate matches**
shows just those parts across branches, including hidden copies.
A matching group name does not include unrelated children. The button
is absent if those parts are already isolated or **Hidden only** is on.
To remove repeated parts from view instead, use **Hide matches**.
Its count includes only visible parts that match directly. It appears
when at least two can be hidden and another part will remain visible.
This keeps the search and any previously hidden parts, and ends isolation.
When parts are hidden, **Hidden only** limits matches to those parts.
Combine it with a name or row number, then select **Show** to restore
one copy. When only some hidden parts match, **Show matches** restores
all matching parts across the tree, not the other children of their
parents. This ends isolation and keeps the filters, so the restored
parts drop out of the results. Showing the last hidden part turns off **Hidden only** but
keeps your text search. **×** clears both filters and restores the
folded tree. Picking a part outside the results clears
the search. Row numbers match the loaded component CSV, not SOLIDWORKS
Parts groups. Search does not hide geometry or restrict group actions,
measurements, printing or exports.

Click empty space to clear the highlight. While measuring, clicks go
to the measurement tool. **Hide**, **Show** and **Isolate** affect that
occurrence, not other copies of the part. **Isolate** shows the entire
selected group, including hidden parts. If the group is partly hidden
and other parts are visible outside it, **Isolate visible** hides those
other parts without revealing hidden children.
**Exit isolation** restores the view from before the first isolation, even if you isolated
several parts in succession. **Show all** instead reveals the whole model.
Changing visibility with **Hide** or **Show**, using **Show all** or choosing
a saved display state ends isolation. Closing the panel keeps the filter.
Measurements and printed views
use only visible parts; the amber selection is not printed. Changing the
filter ends the current measurement. Pins reappear when you restore the
same set of visible parts. All these changes stay in the tab.

Use **Files → Export** to save the loaded **Components** tree as CSV,
including hidden rows. Row and parent numbers distinguish repeated
copies. The CSV shows both total and visible counts for components and
display triangles. Group totals include their descendants; sum only component rows
to avoid double-counting. Visibility reflects this tab when you request
the export.

Columns 9–13 identify the first component row with the same
exact loaded name and give the total and visible counts of components
and display triangles for that name. They are blank on groups.
Counts repeat on each matching row, so keep
only rows where **Row** equals **First same-name row** for one entry
per name. Sort those rows by **Visible same-name display triangles**
to find which names contribute the most detail in this view.
Compare row numbers rather than exported labels: removing
directories can make different names look alike. A name is not a part ID.
The [last two columns](docs/export.md) report the loaded display colors
of each component, not a total for its name.
SOLIDWORKS assemblies instead export their saved Parts list.
Neither inventory is a manufacturing BOM.

Select a row to see its tree path, component count and display triangle
count. When a selection includes hidden parts, both counts show
visible and total numbers. Use **Parent** (for example, **Parent #4**)
to select the containing group without changing the search or visibility.
Use it again to move up another level. In a group, **First hidden**
selects the first hidden component in tree order, including nested
parts. It clears the search if needed but leaves visibility and isolation
unchanged. Choose **Show** separately to include that component and
end isolation.

For repeated component names, **Same name** shows how many are visible
across the whole tree, including the selected row. **Same-name triangles**
adds up their individual display triangle counts, which can differ even
when names match. Both counts show visible and total numbers. **Next #** cycles
through those components in tree order, including hidden ones. It clears
the search if needed without changing visibility or isolation. Names
must match exactly, including case. A shared name does not prove that
two components are the same part.

Choose **Isolate same name** to show just those components, including
hidden copies and ones outside the search. Unlike **Isolate matches**,
this uses the selected component’s exact name, not the search text.
Matching group names do not bring in their children. **Exit isolation**
restores the view from before the first isolation. If every component
has that name, use **Show all** instead.

**Most triangles** selects the visible component with the most display
triangles, taking the first in tree order on ties. It includes folded and filtered-out
descendants and clears the search if needed to reveal the component.
This measures display detail, not physical size.

When a STEP assembly loads with colors, select a component to see its
saved sRGB color and how many display triangles use a saved color.
**Mixed** means more than one color on that copy. Unstyled triangles
don't count, even though they appear blue. Hiding a part or switching
to **Uniform blue** doesn't change these details. They describe the
loaded preview, not a material or paint specification.

On STEP assemblies, **Measure selection** checks the original CAD geometry
of the selected component or group. If two or more visible components
share an exact name, select one and choose **Measure same name** to
include them all, even outside the search. Neither action isolates parts
or changes your current measurement.

Both actions report the size and **Min** and **Max** coordinates along
the STEP assembly axes for visible members only. These are opposite
corners of the bounding box, not necessarily points on a part. They use
the assembly origin, not the center of the view.

If each visible component contains one valid closed solid, you also get
area, volume and **Volume center** in assembly coordinates. For multiple
components, area and volume are **sums, not a union**: each placement
counts, including overlaps and contact surfaces. The center weights
each solid by its volume, not by material density. It can lie in empty
space and need not be halfway between Min and Max. If any member fails
validation, no partial sum or center is shown. Measurements pause
during sectioning and explosion. Saved mesh previews show the tree
details only.

Use **Explode** next to **Components** to spread parts apart. **Radial**
moves them outward. If parts overlap or share a center, choose **X**, **Y**
or **Z** and drag the slider to 100% to separate them along that axis.
You can still orbit, select, hide, isolate and print the displaced parts.
Turn **Explode** off to restore their positions and use sections and
measurements again. This is a temporary illustration, not a disassembly
sequence or a change to the original file. It requires a 3D component
tree with at least two leaf occurrences.

The STEP tree requires one root and an unambiguous mapping from STEP occurrences
to placed shapes (up to 5,120 rows including groups and the root, and
32 levels below the root). Flattened
models and ambiguous hierarchies can still open without a tree. Assemblies
with detected missing references, external documents or saved invisibility
are refused rather than silently showing a different assembly.

Use **Measure** in STEP, IGES or BREP, then click the model.
Near an edge it shows length; a cylindrical wall, sphere, or circular
rim shows diameter and radius. A face starts a minimum-distance
measurement; select a second face, rotating the model if needed.
Use the menu next to **Measure** to choose a mode manually or see
**Overall size** along the model's X, Y and Z axes.
Choose **Center distance** and click two circular rims or cylindrical
walls to measure the perpendicular spacing between their parallel axes.
Clicking at different depths does not change the result. If the second
pick misses or selects the same axis, the first stays selected.
Choose **Wall thickness** and click inside a face of a single closed solid.
The line runs perpendicular to that face into the material and stops at
the first exit, including a cavity. This is a local reading, not a search
for the thinnest wall. Avoid edges, seams and grazing intersections.
Choose **Face area** and click a face to measure its trimmed surface,
excluding openings. **Area / volume** reports total surface area (including
cavity walls) and enclosed material volume for one valid closed solid.
These calculations use CAD surfaces, not display triangles.
Choose **Angle** and select two flat faces, two straight edges, or one
of each. For two edges that share a corner, the arc marks the angle
inside that corner. Otherwise it shows the smaller angle between the
selected directions, even if the features don't intersect. The toolbar
also shows the supplementary angle when it differs.
The viewport marks the measured edge, the radius and its rim or
cross-section, the distance between faces, or the overall bounds.
The measurements use the original CAD surfaces and curves, not the
display mesh. Open Cascade calculates within model tolerances.
STEP and IGES results are in millimeters; BREP results are in source units.

Use **Measure mesh** in STL, OBJ, 3MF or glTF. Click just inside the model near
two vertices for their distance, or choose **Edge length**, **Angle**
(two triangle edges) or **Overall size**. Picks snap to the frontmost
triangle under the pointer. These are measurements of the loaded mesh,
not the original CAD features. Triangulation can introduce diagonal edges.
STL and OBJ show source units, not assumed millimeters. 3MF uses the model
unit and includes build-item and component transforms. glTF uses meters
after node transforms. Its Y-up axes are rotated to Z-up in the viewer:
X, Y and Z in **Overall size** correspond to glTF's X, Z and Y spans.

In DXF model space, **Measure** highlights supported strokes on hover.
Click a line for its length, a circle for its diameter and radius, or an
arc for its radius and sweep. Values come from the DXF entity in drawing
units, not from preview pixels. Only simple, solid, top-level LINE, CIRCLE
and ARC entities in the XY plane are eligible. The preview remains available
without measurement data, including drawings over the 2,048-entity
measurement limit. SVG export never includes measurement overlays.

The DXF layout picker lists nonempty sheets (up to 128). Sheets load on
selection; returning to **Model space** restores its zoom, position and
measurement pins. Paper previews support millimeter sheets with 1:1 paper
limits and rectangular, untwisted top-view viewports. Unsupported projections
show an error rather than a partial sheet. These previews use the built-in
palette, not linked plot styles or images. They are not scale prints.

With a 3D measurement tool active, pause the pointer over the model to
preview a target in cyan. A face is outlined by its boundary curves;
complex faces may omit the preview. Click to measure in gold. Hovering
doesn't start a two-click measurement or replace an existing reading.

**Pin** keeps a completed measurement visible while you take another.
Drag a pinned label to move it. In 3D and DXF, open **Pinned** to add
a short note below a measurement. Your note appears in white; the measured
value stays gold. Delete the text to clear just the note, or remove the
pin to clear both. Pins and notes belong to the tab, disappear when you
close it and are not written to the file or included in prints.

If a STEP, IGES, or BREP mesh exceeds the display budget (3 million triangles
or 4.5 million vertices), Formatlas tries a coarser mesh and labels it
**Coarse preview**. It doesn't drop components or modify the source file.
Models still over budget at preview detail cannot be displayed.

FreeCAD previews use saved text BREPs in schema 4 documents. The component
list shows visible objects with their group paths. Rigid `App::Part`
placements and simple unscaled `App::Link` copies of standalone
`Part::Feature` shapes are supported, not link arrays, external documents
or assembly solvers. Saved shapes may be out of date. Formatlas does not
launch FreeCAD, evaluate expressions or run document code. Limits: 128
visible parts, 32 parent levels, 128 MiB each for the archive and total
expanded shapes, 4,096 entries and 4 MiB per XML descriptor.
Export STEP from FreeCAD if a preview is refused.

STL and OBJ can also display up to 3 million triangles, with input size
limits of 192 MiB for STL and 64 MiB for OBJ. glTF counts placed triangles
against the same limit. GLB files are limited to 128 MiB and their JSON
to 16 MiB. The 16 MiB JSON limit includes embedded data in `.gltf` files.
DXF uses a separate 2D renderer.

The first opening of a complex STEP file can take time while Open Cascade
translates and repairs its geometry. Closing a loading STEP, IGES, BREP
or FreeCAD tab stops its running Open Cascade import. This does not cancel
reading an existing cache or unpacking FreeCAD data before import.

Formatlas caches up to 16 recent STEP
meshes or 512 MiB, whichever limit is reached first. Unchanged files reopen
from the cache, even after opening another model or restarting Formatlas.
The least recently used meshes are removed first. Formatlas caches the mesh,
surface colors and component names, not a copy of the STEP source.
To clear it, close Formatlas and delete the
`step-v*.cache` files in `$XDG_CACHE_HOME/formatlas` (default:
`~/.cache/formatlas`).

Viewing and exporting never modify the source. Editable files get **Save**
and **Save As**, and Formatlas warns before discarding unsaved changes.
Exports create new files rather than overwriting existing ones.

On Linux, use **Files → Print** (**Ctrl+P**) for PDFs, images and CAD
models. The desktop print portal asks for confirmation before submitting
anything. PDFs and images print without temporary drawings. CAD prints
the current model view as a picture, without the toolbar, sidebar or
view cube; it is not a scale drawing. A print-capable desktop portal is
required.

DOCX previews link saved `REF` and `PAGEREF` results with the `\h` switch
to bookmarks in the document. Formatlas never recalculates fields, so
page numbers may be out of date. Nested and multi-paragraph fields
aren't supported.

Toggle **Draw** in a PDF or image toolbar to add freehand marks. They stay
on their page or image as you scroll and zoom. **Files → Export** writes a
separate PNG with the marks on the current PDF page or image preview.
It does not edit the PDF or image file. Drawings in the tab are temporary,
and Formatlas asks before closing a tab with drawings. Turn Draw off to
follow PDF links.

See the [format catalog](docs/formats.md) for additional candidates.
Formats listed as targets are not necessarily available yet.

## Folder browser

Use **Files → New File** (**Ctrl+N**) to create an editable file in the
Explorer's current folder. Pick a format or type a filename with its
extension. Creating a file never overwrites an existing one.

Use **Files → Open** (**Ctrl+O**) to choose files, or browse the Explorer on
the left. Use its location bar, filter the current folder by filename, and
double-click a matching file to open it. Each open file has
its own tab. The **Files** menu also offers **Save**, **Save As**, **Export**,
and **Close Tab** based on the active tab. You can show or hide the folder
sidebar from there. The sidebar doesn't yet show single-click previews.

Go to **Files → Settings → Appearance** to change the theme. The
**Dark / Light** button shows the current theme and switches it when clicked.

Formatlas complements your existing file manager rather than replacing it.
Use **Open With** to launch Formatlas directly from your file manager. File
operations such as bulk renaming, moving files, and sending them to the trash
stay in the file manager.

## Setup

Clone the repository:

```sh
git clone https://github.com/MarioL-Tech/formatlas.git
cd formatlas
```

### NixOS or Linux with Nix

With flakes enabled, run the prototype:

```sh
nix run . -- tests/fixtures tests/fixtures/two-pages.pdf tests/fixtures/playback.mp4 tests/fixtures/box.step
```

For development:

```sh
nix develop
cargo test -- --include-ignored
cargo run -- tests/fixtures/two-pages.pdf
```

### Linux without Nix

Install a current Rust toolchain, a C++17 compiler, CMake, Open Cascade
development libraries (7.9), Poppler utilities (`pdfinfo` and `pdftoppm`),
Python 3 with venv support, GStreamer development libraries (core and
plugins-base), GStreamer Good and Libav runtime plugins, and the OpenGL and
Wayland or X11 libraries for your desktop. Rebuild `formatlas-step-mesh`
with this version of Formatlas: tab imports use its `--watch` option.

For 3MF viewing, also install pkg-config and the Lib3MF (2.4 or later,
including the C++ bindings) and libzip development packages. Put
`formatlas-3mf-mesh` on the same PATH as the Open Cascade helper. Then run:

```sh
cmake -S native -B build/native -DCMAKE_BUILD_TYPE=Release
cmake --build build/native
python3 -m venv build/dxf-venv
build/dxf-venv/bin/python -m pip install 'ezdxf==1.4.3' Pillow
PATH="$PWD/build/native:$PWD/tools:$PWD/build/dxf-venv/bin:$PATH" \
  cargo run -- tests/fixtures/two-pages.pdf tests/fixtures/drawing.dxf
```

CATPart mesh and CATProduct structure previews need Python 3 and Bubblewrap. Keep all
`catia_*.py` modules next to `tools/formatlas-cad-preview`.
Optional Fusion, Inventor, Alibre, SOLIDWORKS part and SolidCraft previews need [cadmpeg 0.7.11](https://github.com/cadmpeg/cadmpeg/releases/tag/v0.7.11),
Bubblewrap (`bwrap`), Python 3 and the rebuilt `formatlas-step-mesh` on
PATH along with `tools/`. The Nix package includes these on x86-64 Linux;
on ARM Linux supply cadmpeg separately. The preview requires permission
to create unprivileged user namespaces and never falls back to running
the converter outside the sandbox.

NX previews need the same cadmpeg, Python 3 and Bubblewrap, plus
`tools/nx_display.py` next to the preview helper. No STEP helper is used.
Update `tools/formatlas-cad-preview` together with Formatlas: older
SOLIDWORKS mesh previews require the helper's per-face bounds.
For older imported SOLIDWORKS parts, keep `tools/solidworks_import.py`,
`tools/solidworks_visual.py` and `tools/solidworks_contacts.py` beside
the helper. These verify the saved body and its display, not a feature rebuild.
For Inventor `.ipt` parts, install the `tools/inventor_*.py` modules
beside the preview helper. It needs the complete set even when only
one part layout is in use.
For `.iam`, also install Python `olefile` (tested with 0.47) for the
helper's interpreter and keep `tools/inventor_assembly.py`,
`tools/inventor_flat.py`, `tools/inventor_nested.py` and
`tools/inventor_patterns.py` next to
`tools/formatlas-cad-preview`.
The Nix package includes them.

On Linux, **Files → Open** uses your desktop's XDG file chooser portal.
Without a portal, you can still open files from the sidebar or pass paths
at launch. You can also drag local files into the window on X11. The
current Wayland windowing backend does not deliver file drops; on a
Wayland desktop with XWayland, launch with
`env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET nix run .` to use X11 instead.
Use **Ctrl+Page Up / Page Down** to switch tabs.

Right-click a tab to create a named group, add the tab to an existing group,
or remove it from its group. **New tab group…** can also create an empty
group without moving the active tab. Empty groups stay available, and
right-clicking a group name lets you remove it without closing its tabs.
Groups are kept for the current session.

### SpaceMouse on Linux

A SpaceMouse connected through the optional `spacenavd` service can pan,
zoom and rotate the active 3D tab while Formatlas has focus. No daemon is
needed for mouse and keyboard use. Formatlas uses `/var/run/spnav.sock`
by default; set `SPNAV_SOCKET` for another socket. SpaceMouse buttons are
not mapped.

The optional `formatlas-pdf-links` helper enables clickable PDF links.
CMake builds it when pkg-config and the Poppler GLib development libraries
are available. Keep it on the same PATH as the Open Cascade helper.

## Project documentation

- [Development roadmap](docs/roadmap.md)
- [Format catalog](docs/formats.md)
- [Folder browser design](docs/file-browser.md)
- [Export and conversion](docs/export.md)
