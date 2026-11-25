# Updates

Newest first.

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
