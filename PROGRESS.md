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

Status: everything is built. Ticked items have passing tests. Items marked "manual check" are built but can only be checked by eye in the running app (`bun run tauri dev`), and that hasn't been done yet.

Backend

- [x] Tauri commands as thin wrappers over M1–M3 (fetch lines by range, edits, motions, open/save, state)
- [x] Move the cursor to the changed spot after undo/redo

Look (manual check)

- [ ] Replace the template page; design tokens as CSS custom properties only (dark theme, light theme = variable swap)
- [ ] Tab bar (32px): flat tabs, accent line on the active tab, ● for dirty that turns into × on hover
- [x] Gutter: 4-digit reserved width (tested), brighter current line number
- [ ] Text area with scroll past the end, faint current-line highlight
- [ ] Cursor (2px accent, blinks, solid while typing), selection (accent at 25%)
- [ ] Overlay scrollbar (8px, hidden until hover/scroll)
- [x] Status bar (22px): file name + "modified", `Ln, Col`, LF/CRLF, UTF-8 (content tested)

Rendering and input

- [x] Virtualized rows: visible lines + 20 overscan, fixed row height, char width measured from the font
- [x] Cursor/selection/current-line as positioned layers under the text
- [ ] Hidden `<textarea>` that follows the cursor for input, IME and dead keys (manual check: try a Japanese/Chinese IME and a dead key)
- [ ] No layout shift on keystrokes (manual check)
- [x] Keybindings from the spec, Cmd on macOS / Ctrl elsewhere

Window

- [ ] Close with unsaved changes shows a native Save / Don't Save / Cancel dialog (manual check)
- [x] Window title `filename — hyper`, leading ● when dirty

Tests

- [x] Viewport math: visible range from scrollTop, pixel ↔ (line, col), gutter width from line count
- [x] 100k-line buffer creates only about viewport + overscan row elements
- [x] Dirty ● in tab and title: shows after an edit, clears after save and after undoing back to the save
- [ ] Biome, tsc, clippy, rustfmt clean (done locally); CI green on all three OSes (not pushed yet)

## M5: Workspace (done, needs a manual look)

- [x] Multiple open buffers (tabs): `App` in `lib.rs`; Ctrl/Cmd+N, Ctrl/Cmd+W, Ctrl+Tab / Ctrl+Shift+Tab, middle-click closes; each tab keeps its scroll position
- [x] Open folder + file tree: `tree.rs` + `src/sidebar.ts`; Ctrl/Cmd+Shift+O opens a folder, Ctrl/Cmd+B toggles the sidebar; folders load when expanded
- [x] Find / replace in buffer: `Buffer::find` + `Editor::find_next/replace_next/replace_all` + `src/findbar.ts`; Ctrl/Cmd+F, Ctrl+H (Cmd+Alt+F on macOS), Enter/Shift+Enter, F3, Ctrl/Cmd+G, "n of m" count, case toggle, replace all as one undo step

## M6: Syntax highlighting (done, needs a manual look)

- [x] Highlight via tree-sitter: Rust, Python, TypeScript, TSX, JavaScript, Markdown (`syntax.rs`)
- [x] Re-highlight only what's needed: edits update the tree incrementally (`Buffer::take_changes` → `Tree::edit` → reparse with the old tree), and only the lines on screen are queried and sent

## M7: Release (done, first CI release pending)

- [x] App icon and name in place of the Tauri defaults (`src-tauri/icons/icon.svg` → `bun tauri icon`; identifier `dev.hyper.editor`)
- [x] Release builds for macOS (.dmg, universal), Linux (.deb), Windows (.msi) from CI: `.github/workflows/release.yml` on a `v*` tag, uploads to a draft release. MSI verified locally; .deb and .dmg only build in CI. AppImage dropped (not asked for). Unsigned.
- [x] Settings file (font, tab width, theme): `settings.json` in the app config dir, opened with Ctrl/Cmd+, and re-applied on save (`settings.rs`, `src/settings.ts`)

## Later (not planned yet)

LSP client, split panes, plugins. Pick these up once M7 ships.
