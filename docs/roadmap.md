# Development roadmap

## Linux prototype

The first slice uses Rust with `egui` for the desktop shell, Poppler for PDF
pages, and an Open Cascade helper for STEP geometry. Reuse open-source
backends rather than requiring every reader to be Rust. Local audio/video
playback uses GStreamer and pauses when the user leaves its tab. Subtitle
and track selection are separate capabilities.

Validate PDF page navigation, model orbit and the orientation cube, keyboard
navigation, and tab switching with real files. Keep expensive decoding off
the UI thread and render pages as needed. Qt remains a fallback if Rust and
`egui` make CAD integration or basic desktop interactions unnecessarily
difficult.

The prototype includes DXF model-space pan and zoom. Treat paper-space
layouts, layers, and linked drawing assets as separate capabilities. Support
NixOS and ordinary Linux. Windows is a later target.

## Format targets

| Family | Early targets | Additional targets |
| --- | --- | --- |
| Documents | PDF, plain text (`.txt`), Markdown (`.md`, `.markdown`) | EPUB, Office and OpenDocument files |
| Images | PNG, JPEG, WebP, SVG, TIFF, GIF | HEIF/HEIC, AVIF, camera RAW |
| Audio and video | MP3, WAV, FLAC, MP4, MKV, WebM | More containers and codecs |
| Exchange CAD and meshes | STEP, IGES, BREP, STL, OBJ | glTF, 3MF, JT, PLY, IFC |
| Native 3D CAD | SolidCraft (`.sc`, legacy `.solidcraft`) | Inventor (`.ipt`, `.iam`), SOLIDWORKS (`.sldprt`, `.sldasm`), CATIA, Creo, NX, Solid Edge, Fusion 360, FreeCAD |
| 2D CAD | DXF | DWG, DGN, native drawings such as SOLIDWORKS `.slddrw` and Inventor `.idw` |
| Other data | CSV, JSON, XML | Archive browsing and other data viewers |

The [README](../README.md#file-specific-tools) lists implemented support;
the table above includes future targets. Support for a CAD application's
parts does not imply support for its assemblies or drawings. See the
[format catalog](formats.md) for additional candidates and the
[folder browser design](file-browser.md) for the browsing workflow.

## Implementation and verification

- Keep format backends separate from the UI and reuse open-source libraries
  for decoding and rendering. Choose a compatible open-source license for
  Formatlas and document dependency licenses before release.
- Investigate native SolidCraft early. Its
  [upstream source](https://github.com/tangency-labs/solidcraft/tree/v0.61.0)
  documents both extensions and provides versioned file-reading code.
- [Fusion import tests](fusion.md) found that a valid STEP conversion can
  still include hidden components or omit linked parts. Keep the experimental
  preview limited to parts without assembly occurrences until both cases are resolved.
- If an appropriate open-source reader isn't available, defer native
  support and suggest an exchange format such as STEP for models or DXF/PDF
  for drawings. Proprietary integrations are outside the first release.
- Record coverage by extension, tested version, and capability. Distinguish
  an embedded preview from rendered geometry or a readable drawing. Test
  assembly references and drawing layouts, dimensions, and layers separately.
  Report missing references and unsupported features.
