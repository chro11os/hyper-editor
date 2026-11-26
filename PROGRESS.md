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

## M4: Editor UI shell

Full spec, including layout sizes, design tokens and keybindings: [docs/m4-editor-ui.md](docs/m4-editor-ui.md). Rust is the only source of truth for text, cursor, selection and dirty state; JS only renders and forwards input.

Backend
- [ ] Tauri commands as thin wrappers over M1–M3 (fetch lines by range, edits, motions, open/save, state)
- [ ] Move the cursor to the changed spot after undo/redo (see the `ponytail:` comment in `editor.rs`)

Look
- [ ] Replace the template page; design tokens as CSS custom properties only (dark theme, light theme = variable swap)
- [ ] Tab bar (32px): flat tabs, accent line on the active tab, ● for dirty that turns into × on hover
- [ ] Gutter: 4-digit reserved width, brighter current line number
- [ ] Text area with scroll past the end, faint current-line highlight
- [ ] Cursor (2px accent, blinks, solid while typing), selection (accent at 25%)
- [ ] Overlay scrollbar (8px, hidden until hover/scroll)
- [ ] Status bar (22px): file name + "modified", `Ln, Col`, LF/CRLF, UTF-8

Rendering and input
- [ ] Virtualized rows: visible lines + 20 overscan, fixed row height, char width measured from the font
- [ ] Cursor/selection/current-line as positioned layers under the text
- [ ] Hidden `<textarea>` that follows the cursor for input, IME and dead keys
- [ ] No layout shift on keystrokes
- [ ] Keybindings from the spec, Cmd on macOS / Ctrl elsewhere

Window
- [ ] Close with unsaved changes shows a native Save / Don't Save / Cancel dialog
- [ ] Window title `filename — hyper`, leading ● when dirty

Tests
- [ ] Viewport math: visible range from scrollTop, pixel ↔ (line, col), gutter width from line count
- [ ] 100k-line buffer creates only about viewport + overscan row elements
- [ ] Dirty ● in tab and title: shows after an edit, clears after save and after undoing back to the save
- [ ] Biome, tsc, clippy, rustfmt clean; CI green on all three OSes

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
