# Format ideas

These are candidates, not a list of supported formats. Keep the first
prototype small; expand by adding open-source backends that cover whole
families. The tools shown for each file depend on what was actually decoded.

The [folder browser](file-browser.md) uses read-only previews. Opening a file
in its full view can enable editing for the formats listed in the
[README](../README.md#file-specific-tools).

See [export and conversion](export.md) for planned ways to save a separate file
in a different format.

| Family | Candidate formats | Useful tools |
| --- | --- | --- |
| Photography and graphics | AVIF, HEIC, JPEG XL, DNG, CR3, NEF, ARW, PSD, OpenEXR, HDR, animated GIF/WebP | Compare images, inspect EXIF and color profiles, view channels, adjust HDR exposure in the viewer |
| Audio, video, and subtitles | MOV, AVI, MPEG-TS, WebM, Ogg, Opus, AAC, ALAC, AIFF, SRT, WebVTT, ASS | Select tracks and subtitles, step frames, inspect streams, view waveforms |
| Office, books, and email | DOCX, ODT, XLSX, ODS, PPTX, ODP, EPUB, CBZ, DjVu, EML | Page or slide thumbnails, sheet tabs, reading view, attachment previews |
| Plain text and structured data | Markdown, source code, logs, JSON, YAML, TOML, XML, Jupyter notebooks | Search, syntax highlighting, collapsible tree, render saved notebook output without running cells |
| Tables and databases | CSV, TSV, Parquet, Arrow IPC, SQLite | Filter and sort, inspect schema, plot numeric columns |
| Archive and disk-image browsing | ZIP, TAR, 7z, RAR, ISO 9660, DEB | Browse and preview entries without installing, mounting, or extracting the entire file |
| Engineering geometry and BIM | STEP, IGES, BREP, FreeCAD FCStd, IFC, DXF, DWG, DGN | Orientation cube, measurements, part tree, drawing layers, BIM properties and storeys |
| 3D assets, scans, and point clouds | glTF/GLB, OBJ, FBX, PLY, USD/USDZ, E57, LAS/LAZ, PCD | Inspect materials, animation, mesh statistics, point-cloud coloring and clipping |
| 3D printing and machining | STL, 3MF, AMF, G-code | Preview build plate, scrub layers, distinguish travel and extrusion when decoded; never send commands to a machine |
| Electronics and PCB manufacturing | Gerber, Excellon drill files, KiCad board and schematic files, IPC-2581 | Toggle copper, mask, silkscreen and drill layers; inspect pads or nets when the file contains them |
| Lab measurements and signal traces | TDMS, VCD, FST, ASAM MDF/MF4 | Plot channels against time, zoom into transitions, place measurement cursors |
| CAN bus recordings | BLF, ASC, candump logs, DBC signal definitions | Filter frames, decode signals with a matching DBC, plot values over time |
| Robot models and recordings | URDF, SDF, ROS 2 MCAP bags | Inspect joints and links, scrub recordings, show poses where the message data is supported |
| Mechanical simulation results | CalculiX FRD, Nastran OP2 | View deformation and stress contours for supported result types |
| Maps and terrain | GeoJSON, GPX, KML, GeoPackage, Shapefile, GeoTIFF | Toggle layers, inspect coordinates and feature attributes, view route profiles |
| Scientific datasets and simulations | HDF5, NetCDF, FITS, VTK/VTU, OpenFOAM cases | Browse datasets, choose variables and timesteps, render slices and color maps |
| Medical and volumetric imaging | DICOM series, NIfTI, NRRD | Scroll through slices, adjust window/level, show axial/coronal/sagittal views; not for diagnosis |
| Diagrams and outlines | draw.io, Mermaid, Graphviz DOT, OPML | Pan and zoom rendered diagrams; browse outline trees; edit Mermaid, DOT, and OPML source |
| Calendars and contacts | iCalendar (`.ics`), vCard (`.vcf`) | Read events and contact cards without adding them to external apps |
| Software and firmware inspection | Unified diff/patch, ELF, Intel HEX, Motorola S-record | Compare changes side by side, inspect sections or address ranges without executing, applying, or flashing files |
| Fonts and binary inspection | TTF, OTF, WOFF2, unknown binaries | Font specimen and glyph grid; file identification, metadata, and hex view for unrecognized files |

## Editing policy for these additions

- **Read-write:** Mermaid, Graphviz DOT, and OPML. Edit the source with a
  diagram or outline preview. Save the edited source directly instead of
  trying to reconstruct it from the preview; a graphical editor is out of
  scope.
- **Read-only:** draw.io, lab measurements and signal traces, CAN recordings
  and DBC definitions, robot models and recordings, simulation results,
  calendar and contact files, patches, and firmware images. Tools such as
  filtering, plotting, and scrubbing change the view, not the source file.
- A recognized read-only format remains read-only in a plain-text fallback.
  Being text-based is not enough to enable editing.

## Backends worth investigating first

- **FFmpeg** for broad audio and video coverage. Test container and codec
  combinations on the build we actually ship.
- **OpenImageIO** for photos and specialized graphics. Optional plugins and
  decoder versions affect the actual coverage, especially for RAW.
- **libarchive** for browsing many archives and disk-image containers.
- **GDAL** for vector maps and geospatial rasters.
- **OCCT** for engineering geometry; keep mesh, CAD, and point-cloud readers
  separate so sharing a viewport does not imply they have the same capabilities.

Treat sidecar files and directories as first-class input where appropriate:
Shapefiles, PCB fabrication exports, DICOM series, and CAD assemblies may need
multiple files. Prefer file signatures over extensions where signatures are
available. Use a labeled fallback for metadata, an embedded thumbnail, or a hex
view, rather than calling that full support. Keep viewers local, enable editing
only where implemented, and never write changes just by opening a file. Do not
execute scripts, macros, or embedded code from a file.
