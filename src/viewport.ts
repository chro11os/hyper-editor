// Pure layout math for the editor view. No DOM access, so it's unit-tested.

import type { Pos } from "./protocol";

export interface Metrics {
  rowHeight: number;
  charWidth: number;
}

/** Rows rendered above and below the visible ones. */
export const OVERSCAN = 20;
/** Left padding of the text, in px (spacing token 8). */
export const TEXT_PAD = 8;
export const TAB_SIZE = 4;
const GUTTER_PAD_LEFT = 8;
const GUTTER_PAD_RIGHT = 12;

/** Lines to render, `start` inclusive, `end` exclusive. */
export function visibleRange(
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  lineCount: number,
  overscan = OVERSCAN,
): { start: number; end: number } {
  const first = Math.floor(scrollTop / rowHeight);
  const last = Math.ceil((scrollTop + viewportHeight) / rowHeight);
  const end = Math.min(lineCount, last + overscan);
  return { start: Math.min(Math.max(0, first - overscan), end), end };
}

/** Digits the gutter reserves: at least 4, so it doesn't jump while typing. */
export function gutterDigits(lineCount: number): number {
  return Math.max(4, String(lineCount).length);
}

/** Gutter width in px: 8px left, the digits, 12px right. */
export function gutterWidth(lineCount: number, charWidth: number): number {
  return (
    GUTTER_PAD_LEFT + gutterDigits(lineCount) * charWidth + GUTTER_PAD_RIGHT
  );
}

/** Total scroll height: all lines plus one screen minus a row, for scrolling past the end. */
export function contentHeight(
  lineCount: number,
  rowHeight: number,
  viewportHeight: number,
): number {
  return lineCount * rowHeight + Math.max(0, viewportHeight - rowHeight);
}

/** Top-left pixel of (line, visual column) inside the content layer. */
export function toPixel(
  line: number,
  vcol: number,
  m: Metrics,
): { x: number; y: number } {
  return { x: TEXT_PAD + vcol * m.charWidth, y: line * m.rowHeight };
}

/** (line, visual column) under a pixel in the content layer, clamped to the document. */
export function fromPixel(
  x: number,
  y: number,
  m: Metrics,
  lineCount: number,
): { line: number; vcol: number } {
  const line = Math.min(
    lineCount - 1,
    Math.max(0, Math.floor(y / m.rowHeight)),
  );
  const vcol = Math.max(0, Math.round((x - TEXT_PAD) / m.charWidth));
  return { line, vcol };
}

// ponytail: every char is one column wide. CJK and emoji are two wide in most
// monospace fonts, so the cursor drifts on those lines. Measure with a DOM Range
// or use a wcwidth table if that matters.
function charWidth(c: string, vcol: number, tabSize: number): number {
  return c === "\t" ? tabSize - (vcol % tabSize) : 1;
}

/** Visual column of char column `col`, with tabs expanded to the next tab stop. */
export function visualCol(
  text: string,
  col: number,
  tabSize = TAB_SIZE,
): number {
  let v = 0;
  let i = 0;
  for (const c of text) {
    if (i++ >= col) break;
    v += charWidth(c, v, tabSize);
  }
  return v;
}

/** Char column nearest to visual column `vcol` (the inverse of `visualCol`). */
export function colFromVisual(
  text: string,
  vcol: number,
  tabSize = TAB_SIZE,
): number {
  let v = 0;
  let col = 0;
  for (const c of text) {
    const w = charWidth(c, v, tabSize);
    if (vcol < v + w / 2) return col;
    v += w;
    col++;
  }
  return col;
}

/**
 * Highlight spans (in visual columns) for the selection on lines
 * `start..start + lines.length`. A selected line break shows as one extra column.
 */
export function selectionSpans(
  anchor: Pos,
  head: Pos,
  start: number,
  lines: string[],
  tabSize = TAB_SIZE,
): { line: number; from: number; to: number }[] {
  const before =
    anchor.line < head.line ||
    (anchor.line === head.line && anchor.col <= head.col);
  const [a, b] = before ? [anchor, head] : [head, anchor];
  const spans = [];
  const first = Math.max(a.line, start);
  const last = Math.min(b.line, start + lines.length - 1);
  for (let line = first; line <= last; line++) {
    const text = lines[line - start];
    const from = line === a.line ? visualCol(text, a.col, tabSize) : 0;
    const to =
      line === b.line
        ? visualCol(text, b.col, tabSize)
        : visualCol(text, Infinity, tabSize) + 1;
    if (to > from) spans.push({ line, from, to });
  }
  return spans;
}
