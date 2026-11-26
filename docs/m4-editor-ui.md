# M4 spec: editor UI shell

The first real UI for hyper: a minimal, dense, keyboard-first code editor window. Tauri 2 frontend, vanilla TS, no UI framework, no CSS framework. The Rust side (buffer.rs, editor.rs, file.rs) is the source of truth for text, cursor, selection, and dirty state. The frontend only renders that state and forwards input. Never keep a second copy of the document in JS.

## Design direction

Minimal like Zed or Sublime, not VS Code's crowded layout. Code gets as much of the window as possible. Separate areas with 1px hairline borders and flat color steps, never with gaps, shadows, cards, or rounded panels. If removing an element loses nothing, remove it.

## Layout (top to bottom)

1. **Tab bar**, 32px tall. Flat tabs, a 1px divider between them, no rounded corners. The active tab matches the editor background and has a 1px accent line on top. Inactive tabs use the muted background and dimmed text. A dirty file shows a ● where the × would be; on hover the × comes back.
2. **Editor area** fills the rest of the window:
   - **Gutter**: right-aligned line numbers in muted color. Width is reserved for at least 4 digits so it never jumps while typing. 12px padding on the right, then the text. No border between gutter and text, only a color difference.
   - **Text**: left padding 8px. Scrolling past the last line is allowed (about one screen) so the last line can sit mid-screen.
   - **Current line**: a very faint full-width highlight. The current line number is brighter, nothing more.
   - **Cursor**: 2px bar in the accent color. Blinks, and stays solid while typing.
   - **Selection**: accent color at about 25% alpha.
   - **Scrollbar**: 8px overlay, hidden until hover or scroll, no track.
3. **Status bar**, 22px tall, 1px top border, 12px text, muted color. Left side: file name, plus "modified" when dirty. Right side: `Ln 12, Col 4`, line-ending mode (`LF` or `CRLF`, from file.rs), encoding (`UTF-8`). Plain text only, no icons.

No sidebar, minimap, activity bar, breadcrumbs, or title-bar menus in this milestone.

## Design tokens (CSS custom properties, the only place values live)

- Spacing: 4px base, using 4 / 8 / 12 / 16 only
- Borders: `1px solid var(--border)`, no other border widths
- Radius: 0 everywhere (popups later get 4px)
- UI font: system stack (`-apple-system, "Segoe UI", system-ui, sans-serif`) at 12px
- Code font: `"JetBrains Mono", "SF Mono", Menlo, Consolas, monospace` at 13px, line-height 1.5, ligatures off by default
- Dark theme first; build it so a light theme is a swap of variables only:
  - `--bg` #0f0f10, `--bg-muted` #161618, `--bg-line` rgba(255,255,255,0.03)
  - `--border` #232326
  - `--fg` #d4d4d4, `--fg-muted` #6b6b70, `--fg-dim` #45454a
  - `--accent` one color only (e.g. #7aa2f7), used for cursor, selection, active tab line, focus rings
- Syntax colors (when they come later): 4–5 hues at most, all desaturated. Comments are muted, not italic neon. Keywords and strings are the only things that really stand out.

## Rendering and input

- Virtualize: render only the visible lines plus about 20 lines above and below, each as a fixed-height row. Fetch visible lines from Rust by range. A 100k-line file must scroll smoothly.
- Fixed row height comes from the line-height token. Compute column positions from monospace char width, measured once at startup and again when the font changes.
- Capture input with one hidden, focused `<textarea>` that follows the cursor so IME and composition work (Japanese and Chinese input, dead keys). Send every edit and movement to Rust; re-render from what Rust returns.
- Selection, cursor, and current-line layers are absolutely positioned divs under the text layer, not text styling.
- No layout shift on any keystroke. The gutter width only changes when the line count gains a digit past the reserved 4.

## Keybindings (use the existing editor.rs commands)

Arrow keys, Alt/Ctrl+Arrow for words, Home/End, Ctrl+Home/End, Shift+any of these to extend the selection, Ctrl+A, Ctrl+Z / Ctrl+Shift+Z, Ctrl+S, Ctrl+Shift+S, Ctrl+O. Use Cmd instead of Ctrl on macOS.

## Window behavior

- Closing the window or the app with unsaved changes shows a native dialog: Save / Don't Save / Cancel. (This is the close warning that moved from M3.)
- The window title is `filename — hyper`, with a leading ● when dirty.

## Out of scope (don't build yet)

Syntax highlighting, file tree, split panes, minimap, search, command palette, LSP, settings UI, themes beyond the token setup.

## Done means (per CLAUDE.md, tests pass)

- Unit tests for the TS viewport math: visible range from scrollTop, pixel position ↔ (line, col), gutter width from line count
- A test that a 100k-line buffer only creates about (viewport + overscan) row elements
- A test that the dirty ● shows in the tab and title after an edit, and goes away after save and after undoing back to the saved state
- Biome, tsc, clippy, and rustfmt are clean; CI is green
- Update PROGRESS.md and UPDATES.md
