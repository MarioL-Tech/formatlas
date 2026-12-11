# Formatlas

Formatlas is a local desktop app concept for opening many kinds of files in
one place. Browse a project folder, inspect a CAD model, read its drawings,
and edit the accompanying notes or data without switching apps.

**Status:** Formatlas is in planning. There is no working app and no file
format support yet. The features below describe what Formatlas is intended
to do.

Formatlas is designed to work offline on Linux, including NixOS and
distributions that don't use Nix. Windows is also a target. The first
release is intended to be fully open-source, without paid readers,
proprietary SDKs, or cloud conversion.

## File-specific tools

The tools change with the active file and what Formatlas actually reads from
it. For example, a 3D model gets an orientation cube, a PDF gets page
controls, and a thumbnail alone does not get model navigation or measurement.

| File type | What you can do | Access |
| --- | --- | --- |
| 3D CAD and meshes, such as STEP, STL, or SolidCraft | Click the orientation cube for standard views; orbit, pan, zoom, and fit the model. Measure, show section cuts, or isolate assembly parts where the file data allows it. | Read-only |
| 2D CAD, such as DXF and DWG | Pan and zoom, toggle layers, switch layouts, and measure distances where available. | Read-only |
| PDF | Browse page thumbnails, jump to a page, zoom, and search selectable text. | Read-only |
| Office documents, including word processing files, spreadsheets, and presentations | Browse pages, sheets, or slides without an office editor. | Read-only |
| Images, such as PNG, JPEG, and SVG | Zoom, fit to window, view at 100%, and rotate the view without changing the image. | Read-only |
| Audio and video, such as FLAC, WAV, MP4, and MKV | Play, scrub, change speed or volume, view an audio waveform, and select tracks or subtitles when available. | Read-only |
| Plain text (`.txt`) | Edit with undo/redo, search, word wrap, and optional line numbers. | Read-write |
| Markdown (`.md`, `.markdown`) | Edit the source and switch to a rendered preview with headings, tables, and code blocks. | Read-write |
| CSV and similar list formats | Search, sort, filter, edit cells, and add or remove rows. Sorting and filtering the view don't rewrite the file. | Read-write |
| JSON | Browse an expandable tree, edit the source, and check its syntax before saving. | Read-write |

Viewing a file doesn't change it. Editable files get **Save** and **Save As**,
with a warning before closing unsaved changes. Previews don't run scripts or
macros; Markdown previews don't automatically load remote images.

## Folder browser

Use the location bar or bookmarks to browse to a folder. Select a file for a
quick preview, or open it in a tab for the full set of tools. Each open file
has its own tab. Switch tabs to move between files without losing your place;
the toolbar follows the active file. Unsupported files stay visible and can
be opened in an external app.

Formatlas complements your existing file manager rather than replacing it.
Use **Open With** to launch Formatlas directly from your file manager. File
operations such as bulk renaming, moving files, and sending them to the trash
stay in the file manager.

## Setup

The repository currently contains documentation only. There is no app to
build, install, or run yet. To get a local copy:

```sh
git clone https://github.com/MarioL-Tech/formatlas.git
cd formatlas
```

Linux and NixOS build instructions will be added once there is a working
prototype.

## Project documentation

- [Development roadmap](docs/roadmap.md)
- [Format catalog](docs/formats.md)
- [Folder browser design](docs/file-browser.md)
