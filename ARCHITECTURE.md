# Architecture

How hyper is put together, and the rules each layer relies on. Update this when a module's job or an invariant changes, not for every feature.

## Layers

```
┌──────────────────────────────────────────────┐
│ Frontend: src/ (vanilla TS + Vite)          │  renders state, forwards input
│   no copy of the document lives here         │
└───────────────┬──────────────────────────────┘
                │ Tauri commands (invoke)
┌───────────────▼──────────────────────────────┐
│ src-tauri/src/lib.rs                         │  App = tabs + find state; thin commands
├──────────────────────────────────────────────┤
│ syntax.rs  Syntax    = tree-sitter tree      │  highlighting, fed by Buffer changes
│ tree.rs    list_dir                          │  file tree listing
│ file.rs    Document  = Editor + path + saved │  disk I/O, dirty flag
│ editor.rs  Editor    = Buffer + selection    │  cursor, motions, edits, find/replace
│ buffer.rs  Buffer    = rope + undo history   │  text storage, search, change log
└──────────────────────────────────────────────┘
```

Each layer only calls the one below it. None of the core modules depend on Tauri, so everything there is tested with plain `cargo test`.

## Modules

### `buffer.rs`: text storage

- `Buffer` wraps a `ropey::Rope`. Edits are O(log n), which keeps large files fast.
- Offsets are **char indices** (Unicode scalar values), never byte offsets.
- Text inside the rope is **LF-only**. `from_text` detects the file's line ending (the first one found) and normalizes it, and `text()` puts it back. So a line break is always exactly one char.
- ropey is built without default features, so only `\n` (and `\r\n` before normalizing) breaks a line. Lone `\r` and U+2028 don't.
- Undo history is a stack of **groups**. Each group is one undo step and gets a unique `id`. `version()` returns the id of the current state, which is what `Document` compares to tell whether the text has changed since the last save.
- Out-of-range edits return `Err(OutOfBounds)` and change nothing.
- Every rope mutation goes through `splice`, which records a `Change` (bytes + row/byte-column points, i.e. tree-sitter's `InputEdit`). `take_changes` drains them. Undo and redo are recorded too.
- `find` is plain-text search (an escaped regex, for Unicode case folding) returning char ranges.

### `syntax.rs`: highlighting

- `Lang::from_path` picks a grammar by extension: Rust, Python, TypeScript, TSX, JavaScript, Markdown (block grammar).
- `Syntax` keeps one parser and tree per tab. `update(changes)` applies `Tree::edit` for each change and reparses with the old tree, so only edited regions are re-parsed. The parser reads the rope chunk by chunk without copying it.
- `highlight(start, end)` runs the grammar's highlights query only over those lines. Capture names map to six classes (keyword, string, comment, function, type, constant). Outer nodes paint first and inner nodes over them, and for the same node the first pattern wins. The output is char-column spans per line.
- Grammars and compiled queries are built once per language (`OnceLock`).

### `search.rs`: project search

- `search(root, query, limit)` walks the project using the `ignore` crate (respecting `.gitignore`, `.git/info/exclude`, and global gitignore, plus skipping `.git`/`node_modules`/`target`/`dist`) and returns file-name hits (shortest path first), then line hits in walk order. Case-insensitive plain text (escaped regex), char columns. Skips binary files and files over 1 MB, and doesn't follow symlinked folders. The Tauri command runs it on a blocking thread.

### `settings.rs`: user settings

- `settings.json` in the app config dir. `parse` fills missing keys with defaults, clamps `tabWidth` (1–16) and `fontSize` (6–72), and ignores unknown keys. A missing file means defaults; `ensure` writes them so the file can be opened. The frontend applies the result as CSS custom properties (`src/settings.ts`).

### `tree.rs`: file tree

- `list_dir` returns one directory level using the `ignore` crate (respecting `.gitignore`, without `.git`): folders first, then case-insensitive names. The frontend loads a folder's children only when it's expanded. `create_file` never overwrites; `create_dir` creates parents; `rename_path` refuses to overwrite an existing destination; `delete_path` removes files or directories.

### `terminal.rs`: integrated terminal & Claude CLI

- `TerminalManager` manages interactive PTY sessions (`portable-pty`) with zero Tauri dependency. Supports default interactive shells (`pwsh`/`powershell`/`cmd` on Windows, `$SHELL` on Unix) and configurable agent CLIs (`agentCommand` in `settings.json`, defaulting to `claude` via `find_claude`).
- Each session streams UTF-8-safe output chunks and exit notices via a callback (`TermEvent`), wired to Tauri's `"term-event"` event in `lib.rs`. Dropping a session kills its child process so no orphans remain.

### `git.rs`: git status & diff engine

- Shells out to `git` (with `CREATE_NO_WINDOW` on Windows) off the main thread, gracefully returning empty results outside git repos.
- `repo_status` parses `git status --porcelain=v1 -b` for the current branch and modified/untracked file badges; `file_diff` parses `git diff HEAD --unified=0` hunk headers into 0-based `Added` / `Modified` / `Deleted` gutter markers; `diff_text` returns the full unified diff for review; `revert_file` runs `git checkout HEAD -- <file>`.

### `lsp.rs`: lightweight LSP client

- Pure Rust JSON-RPC 2.0 client over stdio (`Content-Length` framing) with zero Tauri dependency. Lazily discovers and starts `rust-analyzer` (Rust), `typescript-language-server --stdio` (TS/TSX/JS), or `pyright-langserver --stdio` (Python) if installed on `PATH`, degrading silently when absent.
- Syncs open/edited documents (`didOpen`/`didChange`), emits `"lsp-diagnostics"` events from `publishDiagnostics`, and serves `textDocument/definition` (`F12`) and `textDocument/hover`.

### `editor.rs`: cursor and editing

- `Editor` owns a `Buffer`, a primary `Selection { anchor, head }`, and `extra: Vec<Selection>` for multi-cursor editing (char offsets, always sorted and non-overlapping). The cursor is `head`. When `anchor == head` there's no selection.
- All edits go through `Editor`, so every selection stays inside the text. Multi-cursor inserts/deletes apply in one undo group. `type_char` handles auto-closing pairs, surround-selection, and skip-over while keeping `insert` literal for paste/IME. The buffer is exposed read-only (`buffer()`).
- Each user action is one undo group. For example, typing over a selection is a delete plus an insert, undone together.
- `goal_col` remembers the column for up/down. Any other motion or edit clears it.
- Word motion: skip whitespace, then one run of word chars (`alnum` + `_`) or punctuation.

### `file.rs`: documents on disk

- `Document` = `Editor` + optional path + `saved_version`. Dirty means `buffer.version() != saved_version`.
- `open` reads the whole file as UTF-8. Errors come back as typed `FileError`s (`NotFound`, `PermissionDenied`, `NotUtf8`, `NoPath`, `Io`).
- Saving is **atomic**: write `.<name>.hyper-<pid>.tmp` in the same directory, `sync_all`, copy the original's permissions, then `rename` over the target. On failure the temp file is removed and the original is untouched.

### `lib.rs`: Tauri glue

`App` holds the open tabs (each a `Document` + optional `Syntax`, with an id that's unique for the app's lifetime), the active index, and the find query while the find bar is open. `ViewState.generation` is the active tab's id, so the frontend's line cache can't mix up two documents. `Action` is the JSON-tagged enum of user actions (`{"type": "move", "motion": "wordLeft", "extend": true}`), and `ViewState` is everything the frontend draws except the line text: cursor, tabs, find count, language.

After every action, `Tab::sync` drains buffer changes into the syntax tree, so changes never pile up. `lines(start, end)` returns `{ text, spans, matches }` for just those lines, projecting cached find matches onto the visible range.

Commands (`state`, `startup_folder`, `lines`, `edit`, `copy`, `cut`, `new_tab`, `close_tab`, `switch_tab`, `open`, `save`, `save_as`, `sync_disk`, `reload_active`, `list_dir`, `settings`, `open_settings`, `search`, `create_file`, `create_dir`, `term_spawn`, `term_write`, `term_resize`, `term_close`, `claude_available`, `git_status`, `git_diff`) lock the `Mutex<App>` or `Mutex<TerminalManager>`, call one method, and return the result. File errors come back as strings. `App` and `TerminalManager` have no Tauri types and are unit-tested.

## Frontend (`src/`)

Spec: [docs/m4-editor-ui.md](docs/m4-editor-ui.md).

| File          | Job                                                                                                         | Tests                                     |
| ------------- | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `protocol.ts` | TS mirror of `Action`, `ViewState`, plus `Command` (save/open/...) and the `Backend` interface              | types only                                |
| `viewport.ts` | pure layout math: visible range, gutter width, pixel ↔ (line, col), tabs → visual columns, selection spans  | `viewport.test.ts`                        |
| `keys.ts`     | keydown → `Action` or `Command`, Cmd on macOS / Ctrl elsewhere                                              | `keys.test.ts`                            |
| `view.ts`     | `EditorView`: builds the DOM, renders `ViewState` (tabs, rows with token spans), forwards input             | `view.test.ts` (happy-dom + fake backend) |
| `findbar.ts`  | find / replace bar; sends `setFind`/`findNext`/`replace…` actions, shows the count                          | `findbar.test.ts`                         |
| `sidebar.ts`  | `FileTree`: lazy folder tree, opens files                                                                   | `sidebar.test.ts`                         |
| `palette.ts`  | project search palette, recent files, `:line[:col]` Go to Line, `@` Go to Symbol, and `>` command palette   | `palette.test.ts`                         |
| `agentbar.ts` | `Ctrl/Cmd+K` 1-line inline agent prompt bar submitting `@file:lines` context to Claude                      | `agentbar.test.ts`                        |
| `split.ts`    | `Ctrl/Cmd+\` side-by-side split pane displaying a second open tab with syntax highlighting                  | `split.test.ts`                           |
| `terminal.ts` | bottom dock hosting interactive xterm.js terminal and Claude Code CLI tabs with clickable `file:line` links | `terminal.test.ts`                        |
| `icons.ts`    | minimal 16×16 monochrome SVG line icons and file-type icon resolver                                         | `icons.test.ts`                           |
| `session.ts`  | persists last project folder, sidebar width/visibility, and bottom panel height                             | `session.test.ts`                         |
| `settings.ts` | applies settings as CSS custom properties and `data-theme`                                                  | `settings.test.ts`                        |
| `main.ts`     | Tauri wiring: real backend, file dialogs, window title, close prompt, resize/font observers                 | manual                                    |
| `styles.css`  | design tokens (the only place values live) and layout                                                       | manual                                    |

- **Rust is the source of truth.** JS holds only view state: scroll position, metrics, and the rows currently on screen (cached by `generation:version`).
- **One queue:** every backend call goes through `EditorView.apply`, so actions reach Rust in order even though `invoke` is async.
- **Input:** one hidden `<textarea>` follows the cursor. Keys mapped by `keys.ts` become actions. Everything else (typing, paste, IME composition) lands in the textarea, and its contents are sent as an `insert` and cleared.
- **Rendering:** visible rows + 20 overscan, absolutely positioned at `line * rowHeight`. The current line, selection and cursor are layers under the text. The gutter is a separate column moved with `translateY(-scrollTop)`.

## Invariants

These are the rules that would break things if violated. Each is covered by tests.

| Rule                                      | Where                         | Why                                                        |
| ----------------------------------------- | ----------------------------- | ---------------------------------------------------------- |
| Offsets are chars, not bytes              | everywhere                    | multibyte text can't split a char                          |
| Rope is LF-only                           | `buffer.rs`                   | a line break is always 1 char, so cursor math stays simple |
| The file's line ending comes back on save | `buffer.rs`, `file.rs`        | opening and saving a CRLF file doesn't rewrite every line  |
| Selection always lies inside the text     | `editor.rs`                   | edits never go out of range                                |
| Equal `version()` means equal text        | `buffer.rs`                   | the dirty flag is correct across undo/redo                 |
| A save never leaves a half-written file   | `file.rs`                     | a crash or a full disk can't destroy your data             |
| Core modules don't import Tauri           | `buffer`, `editor`, `file`    | testable without a window                                  |
| JS never holds the whole document         | `src/view.ts`                 | one source of truth; a 100k-line file stays cheap          |
| Backend calls run in order                | `EditorView.apply`            | fast typing can't reorder edits                            |
| Every buffer change reaches the parser    | `Buffer::splice`, `Tab::sync` | highlighting never drifts from the text                    |

## Known limits

Each one is marked in the code with a `ponytail:` comment, so `grep -rn "ponytail:" src src-tauri/src` lists them:

- Mixed-ending files are saved with the first ending found.
- The cursor steps by char, not grapheme cluster.
- Saving through a symlink replaces the link with a regular file.
- Every char counts as one column, so the cursor drifts on lines with CJK or emoji (`viewport.ts`).
- Tab always inserts spaces (`tabWidth` from settings), never a tab char (`keys.ts`).
- Release installers are unsigned (`release.yml`).
- Only closing the window prompts about unsaved changes; Cmd+Q on macOS doesn't (`main.ts`).
- The file tree doesn't read .gitignore (`tree.rs`). Neither does project search, which skips a fixed list of folders (`search.rs`).
- Markdown highlighting uses the block grammar only (`syntax.rs`).

## Cross-platform

The same code runs on macOS, Linux and Windows. Versions are pinned (`rust-toolchain.toml`, `packageManager`, lockfiles), line endings in the repo are LF (`.gitattributes`), and CI runs lint and tests on all three OSes. Tagging `v*` runs `release.yml`, which builds the .deb, .dmg and .msi on their native runners. Platform-specific code so far is limited to two tests, which exist because read-only files and permissions behave differently on Windows and Unix.
