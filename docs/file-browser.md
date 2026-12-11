# Folder browser plan

The browser is part of Formatlas, not a separate app or a replacement for the
desktop file manager. Its job is to make it easy to inspect several different
files in the same project folder.

## Current workflow

- Navigate with the location field or the Home and Up buttons.
- The Explorer uses format badges, a filename filter, and a highlight for
  the file open in the active tab.
- Double-click a file, or focus it and press Enter, to open it.
- Give each open file its own tab. Reopening an already open file focuses
  its tab. Switching files preserves each tab's view state (such as the PDF
  page, CAD orientation, or playback position) and updates the available
  tools. Show unsaved edits on the tab and warn before closing it.

## Planned workflow

- Add bookmarks for frequently used folders.
- Select a file to show a read-only preview without opening a tab. Open it
  for the full viewer and for editing tools where its format supports them.
- Keep unsupported files visible. Explain when only a thumbnail or metadata
  is available, and offer to open the file in another app.
- Support opening an individual file from the desktop file manager through
  **Open With**, without requiring Formatlas to be the default handler.

## Document toolbar

Use a compact strip above the active document, with its filename on the
left and commonly used tools grouped near the center. For PDFs, show the
page number and count, zoom controls, and a fit button. For text and
Markdown, keep the same layout but use the relevant editing, search, or
preview controls. Don't add disabled placeholders for unrelated actions.

The top **Files** menu is the shared place to open files, save, save a copy,
export, close the active tab, or toggle the sidebar. Save, Save As, and
Export live in this menu; the document toolbars are reserved for viewing and
editing tools. File actions are unavailable for tabs that don't support them.
**Files → Settings → Appearance** contains the theme switch.

## Scope

- Keep creating folders, copying, renaming, moving, deleting, and managing
  network shares in the existing file manager. The folder browser does not
  modify the filesystem; saving edits from a supported editor is a separate
  action.
- Keep folder navigation and the format-specific viewers separate in the code.
  Opening a file directly should use the same viewer as opening it from the
  browser.
- No separate explorer app is planned. Revisit that only if there is a need
  for a general-purpose file manager that is useful without the previews.
