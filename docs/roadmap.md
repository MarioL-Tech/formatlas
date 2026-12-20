# Development roadmap

## Work queue

Start with CAD. Take one task at a time and keep each change independently
reviewable. **In review** means tested on a branch, not available on
`main`. Mark a task shipped only after verifying the merge. If a reader
cannot reproduce geometry, record the failing case and move on.

| Order | Task | Acceptance check |
| --- | --- | --- |
| CAD-01 | FreeCAD `.FCStd` saved part preview | Read a visible saved BREP without loading scripts or recomputing the document. Compare against FreeCAD. Reject unsupported placement, visibility or link cases rather than showing the wrong solid. |
| CAD-02 | FreeCAD placement and link coverage | Check translated and rotated parents, repeated instances, hidden objects and missing references against world-space bounds. Never fetch external files automatically. |
| CAD-03 | Inventor `.ipt` reader evaluation | Compare local open-source readers on recent parts with known dimensions, including curved surfaces. Report failures by version. Gate `.iam` separately on component placement and missing references. |
| CAD-04 | SolidCraft `.sc` and `.solidcraft` | Check the versioned format and license. Test saved shapes and unsupported features without executing a project. |
| CAD-05 | Fusion assembly fidelity | Reproduce the six-visible versus eight-exported case and three broken links in [the conversion tests](fusion.md). Keep `.f3z` disabled until visibility and missing references are reliable. |
| CAD-06 | Static GLB, then glTF | Test indexed and non-indexed triangles, nested transforms, units and missing buffers. Label as mesh geometry. No network resources. |
| CAD-07 | Drawing formats | Verify DXF layers and paper space separately, then test DWG and DGN readers against dimensions, arc sweeps and block transforms. |
| CAD-08 | Larger CAD families | Evaluate IFC, JT, SOLIDWORKS, CATIA, Creo, NX and Solid Edge separately. Require real samples and an offline open-source reader for each capability. |

For each import, check a successful case and a refusal, source hashes,
size limits and the actual desktop view. Check orientation and scale
against a known reference, not just a successful parser exit. Only original
CAD curves and surfaces may supply native dimensions. Separate mesh
measurements, converted previews and embedded thumbnails in the UI.

After CAD, work through document layouts and links, searchable structured
text, media tracks and subtitles, and Linux packaging. Verify each on
ordinary Linux as well as NixOS before claiming distribution support.

## Next and blocked

**Next: CAD-07**, check paper-space layouts and native DGN samples before
moving to CAD-08. In an isolated ezdxf 1.4.3 test, fitting to the drawing
shifted a sheet border and viewport. Using the actual paper limits without
fitting reproduced four reference lines on a 200 × 100 mm test sheet.
Check other margins, rotations and viewport visibility before adding a UI.

- **CAD-02 — FreeCAD links:** FreeCAD 1.1.1 produced three visible solids
  for a rotated block, rotated parent with a child, and an internal linked
  copy. Hiding the parent left two. cadmpeg 0.7.11 placed the three solids
  correctly but exported four in both cases, including a hidden 500 mm
  cube. It also wrote STEP despite a missing-link integrity error. Keep
  grouped and linked documents disabled pending a visibility-aware reader.
- **CAD-05 — Fusion assemblies:** strict loss checks refused three broken
  references but still exported eight solids where Fusion showed six.
  Keep `.f3z` disabled. See [the fixture results](fusion.md).
- **CAD-07 — DWG:** LibreDWG 0.13.4.8200 matched AutoCAD's line length,
  circle radius and arc radius and sweep in 18 simple samples (2000–2018).
  All six larger examples matched the ten model-space insertion transforms
  in the accompanying DXFs, but only 66 of 68 entities were present:
  the arc dimension and table were missing. A successful exit did not
  guarantee a complete drawing. Keep DWG disabled.
- **CAD-07 — DGN:** a GDAL 3.12.4 DXF → DGN → GeoJSON trial preserved a
  50-unit line but flattened the arc into 11 points, lost layer distinctions
  and included hidden geometry. This round trip does not isolate reader
  fidelity. Test a native DGN with known arc parameters and levels.

## In review

- [#41](https://github.com/MarioL-Tech/formatlas/pull/41) includes
  [#39](https://github.com/MarioL-Tech/formatlas/pull/39) and
  [#40](https://github.com/MarioL-Tech/formatlas/pull/40): pinned
  measurements, mesh and DXF measurements, and target highlighting.
- [#42](https://github.com/MarioL-Tech/formatlas/pull/42): experimental
  Fusion part previews, including multiple solids in one product.
- [#43](https://github.com/MarioL-Tech/formatlas/pull/43): INI editing.
- **CAD-01** [#44](https://github.com/MarioL-Tech/formatlas/pull/44):
  one saved FreeCAD shape. Checked a 10 × 20 × 30 mm reference box,
  the final shape of a pocketed body, and refusal of a linked assembly.
- **CAD-03** [#45](https://github.com/MarioL-Tech/formatlas/pull/45):
  one converted Inventor solid. Checked two parts against the decoded
  bodies, including 139 faces in the NIST CTC-01 sample. The earlier
  InventorLoader 1.5.1 probe could not read two major-version 30 files.
  Do not infer general version coverage or `.iam` support.
- **CAD-04** [#46](https://github.com/MarioL-Tech/formatlas/pull/46):
  a single final SolidCraft body from selected 0.44.1 and 0.61.0 caches.
  Three of 17 cases rendered with expected volumes. Changed documents,
  corrupt payloads and absent caches were refused. Includes #45 and #42.
- **CAD-06** [#47](https://github.com/MarioL-Tech/formatlas/pull/47):
  static GLB and embedded glTF meshes. The 24-triangle scene matched
  Blender's placed bounds (7 × 8 × 9 m in viewer axes). Both Khronos
  box samples measured 1 × 1 × 1 m. External buffers are not opened.
- **CAD-07** [#48](https://github.com/MarioL-Tech/formatlas/pull/48):
  frozen block and hidden face visibility in DXF model space. Compared
  the desktop rendering and SVG export against visible and hidden controls.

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
