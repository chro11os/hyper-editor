# Updates

Newest first.

## 2026-11-27 (18)

- Phases A, B, and C from the VS Code OSS → hyper roadmap:
  - **Phase A (Instant Polish & Agent Flow)**:
    - Clickable `file:line:col` links in Terminal & Claude (`src/terminal.ts` `findFileLinks` + xterm `registerLinkProvider`, wired to `openHit` in `src/main.ts`).
    - Recent files in `Ctrl/Cmd+P` (`src/session.ts` `recentFiles` + `recordRecentFile`, shown on empty palette query in `src/palette.ts`).
    - Tree-sitter Go to Symbol (`Syntax::symbols` in `src-tauri/src/syntax.rs`, `symbols` command in `lib.rs`, `@` palette mode and `Ctrl/Cmd+R` shortcut).
    - Sidebar **Changed files only** filter toggle + file/folder rename (`F2`) and delete (`Delete`) (`tree::rename_path`, `tree::delete_path`, `src/sidebar.ts`, `src/main.ts`).
  - **Phase B (Daily-Driver Editing & Git)**:
    - Auto-closing pairs, surround-selection, skip-over, and pair-backspace (`Editor::type_char`, `Action::TypeChar`) + visible word-occurrence highlighting (`Editor::word_under_cursor`, `Line::word_highlights`, `.word-hl` layer).
    - `.gitignore`-aware file tree and project search via the `ignore` crate (`src-tauri/src/search.rs`, `src-tauri/src/tree.rs`), removing both `ponytail:` skip-list limits.
    - Per-file indentation auto-detection (`Buffer::detect_indent`, `IndentStyle`, status bar `Tabs` / `Spaces: N`, tab-aware `Editor::indent`).
    - Git diff review & revert (`git::diff_text`, `git::revert_file`, `new_scratch`, `>Review Git Diff`, `>Revert File to HEAD`) + Tree-sitter sticky scroll (`Syntax::enclosing_scopes`, `scopes`, `.sticky-scroll` header).
  - **Phase C (Power Features)**:
    - True multi-cursor editing (`Editor::extra: Vec<Selection>`, `Ctrl/Cmd+D` adds next occurrence, `Alt+Click` via `Action::AddCursor`, single-undo-group multi-cursor insert/delete/motion, `Escape` collapses, `.extra-cursors` rendering and cursor count in status bar).
    - Lightweight Rust LSP client (`src-tauri/src/lsp.rs` — zero Tauri dep, JSON-RPC 2.0 stdio framing, auto-discovers `rust-analyzer` / `typescript-language-server` / `pyright-langserver`, emits `"lsp-diagnostics"`, supports `F12` Go to Definition, hover, red/amber diagnostic underlines, `>Next Diagnostic`, and `>Send Diagnostics to Claude`).
    - Side-by-side split editor pane (`src/split.ts`, `Ctrl/Cmd+\`, `tab_lines` Tauri command, syntax-highlighted second open tab with selector dropdown).
- Tests: Rust 173 (13 new across `syntax`, `tree`, `search`, `buffer`, `editor`, `lsp`), TS 114 (10 new across `terminal`, `session`, `palette`, `sidebar`, `view`, `split`).
- Verified: `bun run fix`, `bun run lint` (Biome 0 warnings, `tsc --noEmit`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`), `cargo clippy --all-targets --all-features --locked -- -D warnings -W clippy::perf`, `bun run test`, and `bun run build` all clean.

## 2026-11-27 (17)

- Minimal agentic coding editor features.
  - Live disk sync (`file.rs`, `lib.rs`): `Document` tracks `disk_mtime` and `external_change`. `sync_from_disk` automatically reloads clean open buffers when an external agent modifies them on disk (preserving cursor position and rebuilding syntax highlighting), while dirty buffers flag `external_change` with a clickable `"changed on disk — reload"` indicator in the status bar (`sync_disk`, `reload_active`). Polls on window focus and every 1.5s while the terminal/agent panel is open.
  - Git diff & repo status (`src-tauri/src/git.rs`): parses `git status --porcelain=v1 -b` and `git diff HEAD --unified=0` off the main thread (with `CREATE_NO_WINDOW` on Windows). Renders subtle 2px added/modified/deleted gutter bars in `src/view.ts`, `M`/`A`/`?` badges on changed files and folders in `src/sidebar.ts`, and the active branch in the status bar, plus `>Next Git Change` / `>Previous Git Change` commands.
  - Inline agent prompt bar (`src/agentbar.ts`): `Ctrl/Cmd+K` opens a 1-line inline bar showing the active file and line range (`src/main.ts:12-28`) and submits `@rel/path:lines <prompt>` directly into the agent PTY session.
  - Configurable agent CLI (`settings.rs`, `terminal.rs`): added optional `agentCommand` in `settings.json` (defaults to `"claude"`), allowing custom flags or alternative agent CLIs.
- Tests: Rust 160 (4 new: `file::tests::sync_from_disk_reloads_clean_file_and_flags_dirty_conflict`, `tests::sync_disk_reloads_clean_tab_and_rehighlights`, `git::tests::parse_porcelain_extracts_branch_and_file_badges`, `git::tests::parse_unified_diff_classifies_added_modified_and_deleted_hunks`, plus `agentCommand` in `settings::tests`). TS 104 (4 new: `agentbar.test.ts` 2, `view.test.ts` git diff gutter & branch, `sidebar.test.ts` git badges, plus `Ctrl/Cmd+K` in `keys.test.ts`). TDD: new tests failed first, then passed.
- Verified: `bun run fix`, `bun run lint`, `cargo clippy --all-targets --all-features --locked -- -D warnings -W clippy::perf`, `bun run test`, and `bun run build` all clean.

## 2026-11-27 (16)

- UI streamlining, integrated terminal support, and Claude support.
  - Integrated PTY terminal (`src-tauri/src/terminal.rs`): cross-platform `portable-pty` session manager (PowerShell/pwsh/cmd on Windows, `$SHELL` on Unix) with UTF-8 boundary-safe streaming, resize, and clean child teardown on drop. Tauri commands `term_spawn`, `term_write`, `term_resize`, `term_close`, `claude_available`, emitting `"term-event"`.
  - Claude Code CLI support: dedicated **Claude** tabs (`Ctrl/Cmd+Shift+L` or status bar / panel button) launching `claude` in the current project root, with a helpful install hint if `claude` is not found on `PATH`. **Send Selection or File to Claude** (`Ctrl/Cmd+Shift+E` or panel send button) opens/focuses Claude and injects `@relative/path:start-end ` (or selected text for untitled buffers).
  - Bottom dock UI (`src/terminal.ts`): `@xterm/xterm` + `@xterm/addon-fit` synced with CSS theme/font/zoom tokens, multi-tab Shell & Claude sessions, hairline top drag handle to resize (100–600px, persisted in `session.ts`), and terminal-safe shortcut filtering so shell Ctrl keys (`Ctrl+C`, `Ctrl+D`, `Ctrl+Z`, etc.) pass through cleanly.
  - UI streamlining: added `>` Command Palette mode (`Ctrl/Cmd+Shift+P`) with keyboard shortcuts for all workspace/panel/theme/zoom actions; decluttered the sidebar header to 4 workspace-local icons (`New file`, `New folder`, `Refresh`, `Collapse all`); added plain-text `Terminal` and `Claude` triggers in the status bar.
- Tests: Rust 156 (4 new in `terminal::tests`, including live PTY shell spawn/resize/echo round-trip). TS 100 (7 new: `terminal.test.ts` 5, command palette `>` mode 1, terminal/Claude/commandPalette shortcuts 1, plus `panelHeight` persistence in `session.test.ts`). TDD: all new tests failed first, then passed.
- Verified: `bun run fix`, `bun run test`, `bun run lint`, `cargo clippy --all-targets --all-features --locked -- -D warnings -W clippy::perf`, and `bun run build` all clean.

## 2026-11-27 (15)

- Quality of life pass.
  - Default code font changed to **Iosevka** (with JetBrains Mono / SF Mono / Menlo / Consolas fallbacks) in `settings.rs` and `styles.css`.
  - UI icons: added `src/icons.ts` (minimal 16×16 monochrome SVG line icons) wired into sidebar empty-state buttons, folder chevrons & file-type icons, tab close & new-tab (`+`) button, find bar Prev/Next/Close buttons, and search palette input/result rows.
  - Smart Home (`Motion::LineStart` toggles between first non-whitespace char and col 0), `Escape` collapses selection (`Action::Collapse`), and `Ctrl/Cmd+D` selects the word under cursor or advances to the next occurrence (`Action::SelectNextOccurrence`).
  - Whole-word (`ab`) and regex (`.*`) search & replace: `FindOptions` in `buffer.rs` + `Buffer::find_with`, `Editor::find_next_with`/`replace_next_with`/`replace_all_with`, and toggle buttons in `src/findbar.ts`.
  - Status bar QoL: shows `(N selected)` next to cursor position when text is selected (`ViewState.selected_chars`), and clicking `LF`/`CRLF` toggles the document's line ending (`Action::ToggleLineEnding`), tracked in `Document::is_dirty`.
  - Zoom shortcuts: `Ctrl/Cmd+=`, `Ctrl/Cmd+-`, and `Ctrl/Cmd+0` adjust `--code-size` (6–72px) and remeasure char metrics live.
  - Sidebar & session QoL: added **Refresh** and **Collapse all** header buttons, `src/session.ts` persists last project folder + sidebar width/visibility, and `App::open_startup_args` / `startup_folder` opens files and folders passed as CLI arguments.
- Tests: Rust 152 (8 new: Iosevka default, smart home, select_next_occurrence, collapse/selectNextOccurrence actions, whole-word & regex find 2, line-ending dirty tracking & toggle 2, CLI startup args 1). TS 93 (7 new: icons 2, Escape/Ctrl+D keys, zoom keys, whole-word/regex findbar, status bar selection count & EOL click, session persistence 2, plus sidebar refresh/collapse-all assertions). TDD: all new tests failed first, then passed.
- Verified: `bun run fix`, `bun run test`, `bun run lint`, `cargo clippy --all-targets --all-features --locked -- -D warnings -W clippy::perf`, and `bun run build` all clean.

## 2026-11-27 (14)

- Daily-driver editing, navigation, and workspace polish.
  - Auto-indent & smart indentation: `Editor::newline` copies leading whitespace up to the cursor; `Editor::indent` inserts `tabWidth` spaces on single-line cursors or indents all touched lines of a multi-line selection in one undo step; `Editor::outdent` (`Shift+Tab`) removes up to `tabWidth` leading spaces or one tab from touched lines.
  - Line comment toggling (`Ctrl/Cmd+/`): `Lang::line_comment` in `syntax.rs` (`//` for Rust/TS/TSX/JS, `#` for Python) + `Editor::toggle_comment` comments at the common minimum indent or uncomments when all non-empty touched lines are commented.
  - Line manipulation: `Editor::move_selected_lines` (`Alt+Up`/`Alt+Down`), `Editor::duplicate_lines` (`Alt+Shift+Down`), and `Editor::delete_lines` (`Ctrl/Cmd+Shift+K`), all single-undo-step and selection-preserving.
  - Matching bracket highlighting: `Editor::matching_brackets` scans `()` / `[]` / `{}` (capped at 50,000 chars) and exposes `ViewState.brackets`, rendered in a `.brackets` layer in `src/view.ts`.
  - Go to Line & quick open: `Ctrl/Cmd+P` opens the palette; typing `:line` or `:line:col` jumps directly without requiring an open project; clicking `Ln X, Col Y` in the status bar opens the palette prefilled with `:`; `SearchPalette.hide` now clears pending debounce timers and invalidates in-flight responses.
  - Workspace polish: canonicalized path comparison in `App::open` (removes the path-dedupe `ponytail:` limit), double-clicking empty space in the tab bar opens a new tab, `EditorView.scrolls` prunes closed tabs, and a drag handle resizes the sidebar (140–500px).
- Tests: Rust 144 (11 new: newline/indent/outdent 3, toggle_comment 2, move/duplicate/delete lines 3, matching brackets 2, canonical path dedupe 1). TS 86 (6 new: comment/line-manipulation/Ctrl+P keys, Go to Line palette, bracket layer, tabbar double-click). TDD: all new tests failed first, then passed.
- Verified: `bun run fix`, `bun run test`, `bun run lint`, `cargo clippy --all-targets --all-features --locked -- -D warnings -W clippy::perf`, and `bun run build` all clean.

## 2026-11-27 (13)

- Bug fix + editing essentials + Rust best-practices polish.
  - Fixed: `Ctrl/Cmd+Shift+F` (`globalSearch`) was missing from `COMMANDS` in `src/view.ts`, causing it to dispatch to Rust's `edit` instead of opening the project search palette. Replaced the `Set` with an exhaustively typed `Record<Command["type"], true>` (`COMMAND_TYPES`) so new commands cannot be missed at compile time.
  - Copy & cut: `Editor::cut`, `App::selected_text`/`App::cut`, Tauri commands `copy` and `cut`, `Ctrl/Cmd+C` and `Ctrl/Cmd+X` in `keys.ts` and `main.ts` (preserving native copy/cut inside find bar and search palette inputs).
  - Mouse selection: double-click selects the word/run without crossing newlines (`Editor::select_word_at`), triple-click selects the full line (`Editor::select_line_at`), wired via `Action::SelectWord` and `Action::SelectLine` in `src/view.ts`.
  - Keyboard navigation & editing: `Ctrl/Alt+Backspace` (`deleteWordLeft`), `Ctrl/Alt+Delete` (`deleteWordRight`), and `PageUp`/`PageDown` (`Action::Page` using viewport row count, preserving `goal_col`).
  - Find improvements: cached find matches in `App` keyed by `(tab_id, version, query, case_sensitive)` (removes the full-file rescan `ponytail:` limit and uses binary search for `current`), projected visible matches onto `Line.matches` and rendered them in a `.matches` layer under `.selection`, and prefilled the find bar from a single-line selection.
  - Rust best practices: zero-copy `Cow<'_, str>` in `buffer::normalize`, `map_or_else` in `lib::file_name` to avoid eager `"untitled"` allocations, borrowing `self.path` in `Document::save`, and `#[expect]` over `#[allow]` for test clippy overrides.
- Tests: Rust 133 (10 new: cut 2, copy/cut app sync 1, select_word/select_line 3, delete_word/page 3, visible find matches 1). TS 80 (7 new: `globalSearch` routing, copy/cut keys, word-delete & page keys, double/triple click, findbar prefill, visible match layer). TDD: new tests failed first, then passed.
- Verified: `bun run test`, `bun run lint` (Biome, tsc, rustfmt, clippy `-D warnings`), and `cargo clippy --all-targets --all-features --locked -- -D warnings -W clippy::perf` all clean.

## 2026-11-27 (12)

- Quality of life features.
  - Sidebar is visible on launch. With no project open it shows "Open project" and "New project". With one open, the header has icon buttons: New file, New folder, Open project, New project. New project and New folder use the native save dialog to pick a name and location, then create the folder; New file creates an empty file (never overwrites) and opens it. `FileTree.refresh()` re-lists open folders afterwards.
  - Project search palette: CapsLock twice within 400ms (Caps Lock ends where it started), or Ctrl/Cmd+Shift+F. Searches file names first, then file contents, case-insensitive, max 200 results. Arrows + Enter or click opens the file and puts the cursor on the match. Typing is debounced 120ms and stale responses are dropped.
  - Rust: `search.rs` walks the project (skips `.git`, `node_modules`, `target`, `dist`; skips binary files and files over 1 MB; doesn't follow symlinked folders). New commands `search` (async, off the main thread), `create_file`, `create_dir`.
  - Ctrl/Cmd+Shift+F now opens project search instead of the find bar (Ctrl/Cmd+F still opens the find bar).
  - Fixed: the 1100×720 default window size from entry 11 never applied (the config edit missed); it does now.
- Known limits (`ponytail:`): search uses a fixed skip list, not .gitignore.
- Tests: Rust 123 (8 new: 6 search, 2 create). TS 73 (13 new: CapsLock double tap 3 + shortcut, palette 7, sidebar buttons/refresh 2; one sidebar test reworded). TDD: new tests failed against stubs first.
- Verified by eye: the empty-state sidebar and the new window size in `bun run tauri dev`. Not verified: the palette and CapsLock in the running app (synthetic key presses didn't reach the window).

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
