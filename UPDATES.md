# Updates

Newest first.

## 2026-11-26 (11)

- M7 done: release setup.
  - Icon: `src-tauri/icons/icon.svg` (lowercase h + the accent cursor, in the app's own colors), all sizes generated with `bun tauri icon`. Mobile icon folders removed. Identifier `dev.hyper.app` → `dev.hyper.editor` (Tauri warns about `.app` on macOS). Default window 1100×720, min 480×320.
  - `.github/workflows/release.yml`: on a `v*` tag, `tauri-action` builds .deb (ubuntu-22.04), universal .dmg (macOS), .msi (Windows) and attaches them to a draft GitHub release. Bundle targets in `tauri.conf.json` are `deb`, `dmg`, `msi`.
  - Settings: `settings.rs` reads `settings.json` from the app config dir (`fontFamily`, `fontSize`, `tabWidth`, `theme`). Every key is optional, numbers are clamped, unknown keys are ignored, a bad file shows an error and keeps the defaults. Ctrl/Cmd+, opens it in a tab (writing defaults first); saving any file re-applies settings. New commands `settings`, `open_settings`.
  - Frontend: `src/settings.ts` sets `--code-font`, `--code-size`, `--tab-size`, `data-theme`. Light theme is a color-block swap in `styles.css`. Tab inserts `tabWidth` spaces and tab chars draw at that width.
- Known limits (`ponytail:`): installers are unsigned, so Gatekeeper and SmartScreen warn on first launch. Tab still inserts spaces, never a tab char.
- Tests: Rust 115 (6 new in `settings::tests`). TS 60 (4 new: Tab width and Ctrl+, in keys, `applySettings`, view Tab with width 2). TDD: new tests failed against stubs first.
- Verified: `bun tauri build` produces `hyper_0.1.0_x64_en-US.msi` (3.1 MiB) on Windows and the release exe launches. .deb and .dmg not built locally (CI only).
- CI: `ci` green on all three OSes for `main` and `v0.1.0`; `release` built .deb, .dmg and .msi for `v0.1.0` into a draft release.

## 2026-11-26 (10)

- M5 done: tabs, file tree, find/replace.
  - `App` holds `Vec<Tab>`. Opening a file that's already open switches to its tab, and opening into an empty untitled tab reuses it. Closing the last tab leaves an untitled one. The `generation` field is now the active tab's id.
  - New commands: `new_tab`, `close_tab`, `switch_tab`, `list_dir`. New actions: `setFind`, `findNext`, `replace`, `replaceAll`, `closeFind`. `ViewState` gained `tabs`, `find` (count + current) and `language`.
  - `Buffer::find` searches plain text using an escaped `regex` for Unicode case folding, and handles CRLF in the query.
  - `tree.rs`: `list_dir` puts folders first, sorts case-insensitively, skips `.git`.
  - Frontend: `findbar.ts`, `sidebar.ts`, a tab list in `view.ts`, layout `.workspace > .sidebar + .pane`. Letter shortcuts use `e.code`, so they work on non-Latin layouts. Window-level shortcuts still work while the tree or find bar has focus.
  - Closing a dirty tab, or the window with dirty tabs, switches to each dirty tab and asks Save / Don't Save / Cancel.
- M6 done: tree-sitter highlighting for Rust, Python, TypeScript, TSX, JavaScript, Markdown.
  - `Buffer` records every rope change as a byte/point `Change`. `Tab::sync` feeds them to `Tree::edit` after each action and reparses incrementally.
  - `Syntax::highlight` queries only the requested lines (`QueryCursor::set_byte_range`). Capture names map to six classes: keyword, string, comment, function, type, constant. `lines` now returns `{ text, spans }`.
  - Colors: five desaturated hues plus muted comments (`--syn-*` tokens).
- Known limits (`ponytail:`): no .gitignore in the tree; open-file dedupe compares paths as given; the find count rescans the file on each action while the bar is open; Markdown uses the block grammar only (no inline code or emphasis).
- Not built: highlighting every match on screen (only the current one is selected); prefilling find with the selection; resizable sidebar.
- Tests: Rust 109 (32 new: find, changes, find/replace, list_dir, 13 syntax incl. incremental == fresh parse and undo, tabs/find in `App`). TS 56 (22 new: keys, findbar 7, sidebar 5, view tabs/scroll/spans). TDD: new tests failed against stubs first.
- Not verified by eye yet: the new UI in the running app.

## 2026-11-26 (9)

- M4 built: the editor UI shell from `docs/m4-editor-ui.md`.
- Rust: `App` + `Action` + `ViewState` in `lib.rs`. Commands `state`, `lines`, `edit`, `new_document`, `open`, `save`, `save_as`. `Buffer::undo`/`redo` now return the cursor position, and `Editor::undo` moves the cursor there. New: `Editor::offset_at`, `extend_to`, public `line_col`. `Motion` derives `Deserialize`.
- Frontend: `protocol.ts`, `viewport.ts`, `keys.ts`, `view.ts`, `main.ts`, `styles.css` (design tokens). Template page, assets, `greet` and the opener plugin removed. The dialog plugin was added for open/save pickers and the Save / Don't Save / Cancel prompt.
- Capabilities: `core:window:allow-set-title`, `core:window:allow-destroy`, `dialog:allow-open/save/message`.
- Tooling: `bunfig.toml` preloads happy-dom for DOM tests. `tsconfig.json` sets `"types": ["bun"]` (TS 6 no longer loads `@types` automatically).
- Known limits (`ponytail:`): CJK/emoji counted as one column, Tab inserts 4 spaces, Cmd+Q on macOS skips the unsaved prompt. Copy/cut aren't built yet.
- Tests: Rust 77 (13 new: undo positions, offset_at, extend_to, App actions/JSON/open/save/generation). TS 34 (viewport math 18, keys 11, view 5, including 100k lines → 70 rows and the dirty ● in tab/title/status). TDD: all new tests failed against stubs first. One view test was wrong (it scrolled before loading state) and was fixed.
- Not verified: how it looks and feels in the running app. `bun run tauri dev` compiles and launches with no errors, but nobody has looked at the window yet. CI not run (not pushed).

## 2026-11-26 (8)

- Added ARCHITECTURE.md: layers, per-module responsibilities, the planned M4 frontend, an invariants table, known limits, cross-platform notes. CLAUDE.md now points to it.
- Tests: none (docs only).

## 2026-11-26 (7)

- Rewrote the M4 milestone as the editor UI shell. The full spec is in `docs/m4-editor-ui.md` (layout, design tokens, virtualized rendering, IME input, keybindings, close dialog, tests). PROGRESS.md has the checklist.
- Tests: none (docs only).

## 2026-11-26 (6)

- M3 done: `Document` in `src-tauri/src/file.rs` holds an `Editor`, an optional path, and the saved version.
- `open` reads the file. A missing file gives `NotFound`, no permission gives `PermissionDenied`, and invalid UTF-8 gives `NotUtf8`. Line endings are kept through the buffer.
- `save` / `save_as` write atomically: temp file `.<name>.hyper-<pid>.tmp` in the same directory, `sync_all`, then rename over the target. The original file's permissions are copied. On failure the temp file is removed and the original is left alone. A failed `save_as` doesn't change the path.
- Dirty flag: `Buffer::version()` gives each undo group a unique id, so undoing back to the saved state counts as clean again, and a different edit after undo counts as dirty.
- Close warning moved to M4 (needs a window). The undo cursor fix was also added to M4.
- Known limit (`ponytail:`): saving through a symlink replaces the link with a regular file.
- Tests: 11 in `file::tests` (plus 1 more that runs only on Unix, checking file permissions) and 3 new in `buffer::tests`, 64 total on Windows. The read-only test locks the file on Windows and the directory on Unix. TDD: the 14 new tests failed against stubs first, then passed.

## 2026-11-26 (5)

- M2 done: `Editor` in `src-tauri/src/editor.rs` wraps a `Buffer` with a single cursor/selection (anchor + head, as char offsets). All edits go through it, so the cursor can't point past the text.
- Motions: left/right (with a selection, these jump to its edge), up/down (remember the goal column across short lines), word left/right (classes: whitespace, word chars `[alnum_]`, punctuation), line start/end, doc start/end. `extend: true` gives shift-selection.
- Editing: `insert` replaces the selection as one undo step, `backspace`, `delete_forward`, `select_all`, `collapse`, `selected_text` (returns the file's line endings).
- Buffer gained `char_at` and `line_len`.
- Known limits (`ponytail:` comments): the cursor steps by char, not grapheme cluster; after undo/redo the cursor is clamped into the text rather than moved to the edit.
- Tests: 27 in `editor::tests` + 2 new in `buffer::tests`, 50 total. TDD: the 29 new tests failed against stubs first, then passed.

## 2026-11-26 (4)

- M1 done: `Buffer` in `src-tauri/src/buffer.rs`, built on ropey 1.6 (default features off, so only LF and CRLF count as line breaks).
- Offsets count chars, not bytes. Out-of-range edits return `Err(OutOfBounds)` instead of panicking, and aren't recorded for undo.
- Line endings: the first ending in the file is detected, text is stored LF-only internally, and the original ending is restored in `text()`. A CRLF counts as one char.
- Undo/redo with `begin_group`/`end_group`. A new edit clears the redo stack, and `undo` closes any open group.
- Known limit: in a file with mixed endings, every line is saved with the first ending found (`ponytail:` comment in `from_text`).
- Tests: 21 unit tests in `buffer::tests`, covering insert/delete, bounds, lines, unicode, CRLF round-trip, undo/redo/groups. TDD: all 21 failed against the stubbed API first, then passed.

## 2026-11-26 (3)

- Added PROGRESS.md with milestones M0–M7 (setup, buffer, cursor, file I/O, UI, workspace, syntax highlighting, release).
- Tests: none (docs only).

## 2026-11-26 (2)

- Cross-platform reproducibility: pinned Rust 1.98.1 (`rust-toolchain.toml`), pinned bun 1.4.2 (`packageManager`), LF line endings (`.gitattributes`, `.editorconfig`).
- Linting: Biome 2.6.9 for TS/CSS/JSON, `tsc --noEmit`, rustfmt, clippy with `-D warnings`. Scripts: `lint`, `fix`, `test`.
- Language servers: rust-analyzer via the toolchain, Biome LSP, VS Code extension recommendations.
- CI matrix on ubuntu, macos, windows: lint + tests.
- Added `<title>` to the template SVGs to pass the a11y lint.
- Tests: none yet. `bun run lint` passes locally on Windows. CI hasn't run because there's no remote yet.

## 2026-11-26

- Created the Tauri 2 project (Rust + vanilla TS + Vite) with bun as the package manager.
- Added CLAUDE.md with the test-driven development workflow.
- Tests: none yet. The scaffold only passed `cargo check`.
