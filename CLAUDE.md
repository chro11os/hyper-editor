# hyper

Custom text editor. Rust + Tauri 2 backend (`src-tauri/`), vanilla TypeScript + Vite frontend (`src/`).

## Setup (macOS, Linux, Windows)

Versions are pinned so every machine builds the same thing:

- Rust: `rust-toolchain.toml` (rustup installs it, plus rustfmt, clippy, rust-analyzer)
- bun: `packageManager` in `package.json`; JS deps locked in `bun.lock`, Rust deps in `src-tauri/Cargo.lock`
- Line endings: LF everywhere (`.gitattributes`, `.editorconfig`)

Per-OS prerequisites (from Tauri's docs):

- macOS: `xcode-select --install`
- Linux (Debian/Ubuntu): `sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`
- Windows: MSVC Build Tools ("Desktop development with C++") and WebView2 (preinstalled on Windows 11)

Then: `bun install --frozen-lockfile`.

CI (`.github/workflows/ci.yml`) runs lint and tests on all three OSes on every push.

## Releasing

1. Bump `version` in `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`.
2. Commit, then `git tag v<version> && git push origin v<version>`.
3. `.github/workflows/release.yml` builds .deb, .dmg (universal) and .msi and attaches them to a draft release on GitHub. Check it, then publish.

Local build for your own OS: `bun tauri build`.

## Commands

- Run app: `bun run tauri dev`
- All tests: `bun run test` (runs `bun test` + `cargo test`)
- Lint: `bun run lint` (Biome, `tsc --noEmit`, `cargo fmt --check`, `cargo clippy -D warnings`)
- Auto-fix formatting: `bun run fix`
- Always bun/bunx, never npm/npx/yarn/pnpm.
- Run `bun run lint` and `bun run test` before calling a change done.

## Language servers

- Rust: rust-analyzer (installed by the pinned toolchain; use `rustup run 1.98.1 rust-analyzer` if your editor needs a path)
- TS/JS/CSS lint + format: Biome LSP (`bunx biome lsp-proxy`), config in `biome.json`
- TypeScript types: your editor's built-in tsserver, using `tsconfig.json`
- VS Code: recommended extensions are listed in `.vscode/extensions.json`

## Test-driven development

Every change follows red → green → refactor:

1. **Red:** write a failing test for the behavior first. Run it and confirm it fails for the right reason.
2. **Green:** write the minimum code to make it pass.
3. **Refactor:** clean up with tests green. Run the full suite before calling it done.

Rules:

- No production code without a failing test that demands it.
- Bug fix = first a test that reproduces the bug, then the fix.
- Editor logic (buffer, cursor, selection, undo, file I/O) lives in Rust and gets unit-tested there. Keep Tauri commands as thin wrappers over tested functions.
- Rust unit tests go inline in a `#[cfg(test)] mod tests` block in the same file. Integration tests go in `src-tauri/tests/`.
- Frontend tests use `bun test` (built in, no extra deps), named `*.test.ts` next to the file they test.
- Don't commit with failing tests.

## ARCHITECTURE.md

Read it before changing a module. It lists each module's job and the invariants the tests protect. Update it when a module's responsibility or an invariant changes.

## PROGRESS.md and UPDATES.md

- `PROGRESS.md`: milestones and checklist, looking forward. Work on the first unchecked item. Tick an item only when its tests pass.
- `UPDATES.md`: log of what's finished, looking back. After each completed change, add an entry at the top: the date, what changed, and which tests cover it.
