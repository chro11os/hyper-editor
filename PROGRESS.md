# Progress

Milestones for hyper. Each item is done only once its tests pass (see CLAUDE.md). The first unchecked item is what we're working on now. The log of finished work is in UPDATES.md.

## M0: Project setup (done)

- [x] Tauri 2 + Rust + vanilla TS scaffold
- [x] Pinned toolchains, LF line endings
- [x] Lint (Biome, tsc, rustfmt, clippy) and language servers
- [x] CI matrix on macOS / Linux / Windows
- [ ] Push to a remote and get CI green on all three OSes

## M1: Text buffer (Rust) (done)

The core. Pure Rust with no Tauri dependency, so it can be unit-tested on its own. Code: `src-tauri/src/buffer.rs`.

- [x] Buffer type backed by a rope (`ropey`)
- [x] Insert / delete at a char offset
- [x] Line count, line ↔ char offset conversion
- [x] Handles UTF-8 multibyte chars and CRLF/LF input correctly
- [x] Undo / redo (grouped edits)

## M2: Cursor and selection (Rust) (done)

Code: `src-tauri/src/editor.rs`.

- [x] Cursor position (line, column) that stays valid after edits
- [x] Movement: left/right/up/down, word, line start/end, document start/end
- [x] Selection: extend, collapse, select all
- [x] Delete/replace the selection

## M3: File I/O (done)

Code: `src-tauri/src/file.rs`.

- [x] Open a file into a buffer (detects line endings, preserves them when saving)
- [x] Save and save-as, with an atomic write (temp file + rename) so a crash can't corrupt the file
- [x] Dirty flag (moves back to clean when you undo to the saved state). The close warning moved to M4, since it needs a window.
- [x] Error paths tested: missing file, no permission, non-UTF-8 content

## M4: Editor UI

- [ ] Replace the template page with the editor view
- [ ] Tauri commands as thin wrappers over M1–M3
- [ ] Warn before closing the window with unsaved changes (`Document::is_dirty`)
- [ ] Move the cursor to the changed spot after undo/redo (see the `ponytail:` comment in `editor.rs`)
- [ ] Render buffer lines, cursor, selection
- [ ] Keyboard input and shortcuts, with the right modifier per platform (Cmd on macOS, Ctrl elsewhere)
- [ ] Only render the lines on screen, so large files stay fast

## M5: Workspace

- [ ] Multiple open buffers (tabs)
- [ ] Open folder + file tree
- [ ] Find / replace in buffer

## M6: Syntax highlighting

- [ ] Highlight via tree-sitter, starting with Rust, TS, Markdown
- [ ] Re-highlight only the changed range on each edit

## M7: Release

- [ ] App icon and name in place of the Tauri defaults
- [ ] Release builds for macOS (.dmg), Linux (.AppImage/.deb), Windows (.msi) from CI
- [ ] Settings file (font, tab width, theme)

## Later (not planned yet)

LSP client, split panes, plugins. Pick these up once M7 ships.
