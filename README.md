# Formatlas

Formatlas is a planned local viewer for many file formats, with editing for
selected formats and a built-in folder browser. Linux (including NixOS) comes
first; Windows is planned later. The Linux app should also run on standard
distributions without requiring Nix.

## Open-source first release

The first release will be open-source and use only open-source libraries and
local tools. It will not require a proprietary SDK, paid reader, or cloud
conversion service. Before releasing, choose an open-source license compatible
with the libraries we distribute and document their licenses.

## Coverage roadmap

| Family | First targets | Additional targets |
| --- | --- | --- |
| Documents | PDF, plain text (`.txt`), Markdown (`.md`, `.markdown`) | EPUB, Office and OpenDocument files |
| Images | PNG, JPEG, WebP, SVG, TIFF, GIF | HEIF/HEIC, AVIF, camera RAW |
| Audio and video | MP3, WAV, FLAC, MP4, MKV, WebM | More containers and codecs |
| Exchange CAD and meshes | STEP, STL, OBJ | IGES, glTF, 3MF, JT, PLY, IFC |
| Native 3D CAD | SolidCraft (`.sc`, legacy `.solidcraft`) | Inventor (`.ipt`, `.iam`), SOLIDWORKS (`.sldprt`, `.sldasm`), CATIA, Creo, NX, Solid Edge, Fusion 360, FreeCAD |
| 2D CAD | DXF | DWG, DGN, native drawings such as SOLIDWORKS `.slddrw` and Inventor `.idw` |
| Other data | CSV, JSON, XML | Archive browsing and other data viewers |

These are targets, not implemented support. Support for a CAD application's
parts does not imply support for its assemblies or drawings.

See [format ideas](docs/formats.md) for a broader catalog of candidates and
the tools each family could offer.

## File-specific tools

Opening a file automatically shows the tools that fit the active view and
the data the reader actually loaded. Switching files switches the tools, too.
A thumbnail-only preview does not offer model navigation or measurement.

Viewing and editing are separate capabilities. Opening or previewing a file
never changes it. For editable files, offer explicit Save and Save As actions
and warn before closing with unsaved changes.

- **Read-write:** plain text (`.txt`), Markdown (`.md`, `.markdown`),
  list and tabular data such as CSV, and JSON. Office spreadsheets are
  not part of this editable group.
- **Read-only:** office documents, PDFs, images, audio, video, and all CAD
  files (including native parts, assemblies, drawings, and CAD exchange
  formats). Browsing sheets, measuring geometry, and toggling layers do not
  change the source file.
- Editing for other formats has not been decided.

| View | Tools |
| --- | --- |
| 3D CAD and meshes | Clickable orientation cube for face, edge, and corner views; orbit, pan, zoom, fit to model. Later: section planes, measurements, and an assembly tree with hide/isolate when available. |
| 2D CAD | Pan, zoom, fit to drawing; layer visibility, layout switching, and measurement where supported. |
| PDF | Page navigation, thumbnails, zoom, and text search when the document contains searchable text. |
| Plain text | Edit text, undo/redo, search, word wrap, and optional line numbers. |
| Markdown | Edit the Markdown source and switch to a rendered preview with headings, tables, and code blocks. No scripts or automatic remote image loading. |
| Images | Zoom, fit to window, 1:1 view, and rotate the view without changing the file. |
| Audio and video | Playback, timeline scrubbing, volume and speed; waveform for audio and track/subtitle selection when available. |
| CSV and editable tabular data | Table view with sorting, filtering, and search; edit cells and add or remove rows. Sorting and filtering the view do not rewrite the file. |
| JSON | Expandable tree and editable source with syntax validation before saving. |

## Folder browser

Browse a project folder and preview its files without switching apps. Select a
file for a quick preview, or open it for the full set of format-specific tools.
Formatlas complements your existing file manager rather than replacing it:
file operations such as bulk renaming, moving files, and trash stay there.
See the [folder browser plan](docs/file-browser.md) for scope and desktop
integration.

## Implementation direction

- Start with a Linux Qt prototype that can open a PDF, a STEP model, and a DXF
  drawing. Include page navigation, a 3D orientation cube, and drawing
  navigation in the first prototype. Package the same app for NixOS and
  ordinary Linux.
- Keep each format backend separate from the UI so new readers can be added
  without replacing the app. Use existing libraries rather than writing
  decoders from scratch.
- Investigate native SolidCraft early. The
  [upstream source](https://github.com/tangency-labs/solidcraft/tree/v0.61.0)
  documents both extensions and provides versioned file-reading code.
- Evaluate open-source readers for closed formats. Defer native support where
  no suitable open-source reader is available; suggest an exchange format
  such as STEP for models or DXF/PDF for drawings. Any proprietary integration
  is outside the first release and would require a separate decision.
- Record coverage by extension, tested version and capability. Distinguish an
  embedded preview from rendered geometry or a readable drawing. Test assembly
  references and drawing layouts, dimensions, and layers separately. Report
  missing references and unsupported features rather than hiding them.
