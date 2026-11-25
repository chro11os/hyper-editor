# Progress

Milestones for hyper. Each item is done only once its tests pass (see CLAUDE.md). The first unchecked item is what we're working on now. The log of finished work is in UPDATES.md.

## M0: Project setup (done)

- [x] Tauri 2 + Rust + vanilla TS scaffold
- [x] Pinned toolchains, LF line endings
- [x] Lint (Biome, tsc, rustfmt, clippy) and language servers
- [x] CI matrix on macOS / Linux / Windows
- [ ] Push to a remote and get CI green on all three OSes

## M1: Text buffer (Rust)

The core. Pure Rust with no Tauri dependency, so it can be unit-tested on its own.

- [ ] Buffer type backed by a rope (`ropey`)
- [ ] Insert / delete at a char offset
- [ ] Line count, line ↔ char offset conversion
- [ ] Handles UTF-8 multibyte chars and CRLF/LF input correctly
- [ ] Undo / redo (grouped edits)

## M2: Cursor and selection (Rust)

- [ ] Cursor position (line, column) that stays valid after edits
- [ ] Movement: left/right/up/down, word, line start/end, document start/end
- [ ] Selection: extend, collapse, select all
- [ ] Delete/replace the selection

## M3: File I/O

- [ ] Open a file into a buffer (detects line endings, preserves them when saving)
- [ ] Save and save-as, with an atomic write (temp file + rename) so a crash can't corrupt the file
- [ ] Dirty flag, plus a warning on close when there are unsaved changes
- [ ] Error paths tested: missing file, no permission, non-UTF-8 content

## M4: Editor UI

- [ ] Replace the template page with the editor view
- [ ] Tauri commands as thin wrappers over M1–M3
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
