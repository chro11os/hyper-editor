# Updates

Newest first.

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
