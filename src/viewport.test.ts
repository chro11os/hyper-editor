import { describe, expect, test } from "bun:test";
import {
  colFromVisual,
  contentHeight,
  fromPixel,
  gutterDigits,
  gutterWidth,
  selectionSpans,
  TEXT_PAD,
  toPixel,
  visibleRange,
  visualCol,
} from "./viewport";

const m = { rowHeight: 20, charWidth: 10 };

describe("visibleRange", () => {
  test("top of the file", () => {
    expect(visibleRange(0, 200, 20, 1000, 20)).toEqual({ start: 0, end: 30 });
  });

  test("middle of the file adds overscan both ways", () => {
    expect(visibleRange(2000, 200, 20, 1000, 20)).toEqual({
      start: 80,
      end: 130,
    });
  });

  test("partially visible rows count", () => {
    expect(visibleRange(10, 200, 20, 1000, 0)).toEqual({ start: 0, end: 11 });
  });

  test("clamped to the line count", () => {
    expect(visibleRange(19990, 200, 20, 1000, 20)).toEqual({
      start: 979,
      end: 1000,
    });
    expect(visibleRange(0, 200, 20, 5, 20)).toEqual({ start: 0, end: 5 });
  });
});

describe("gutter", () => {
  test("reserves 4 digits, grows past that", () => {
    expect(gutterDigits(1)).toBe(4);
    expect(gutterDigits(9999)).toBe(4);
    expect(gutterDigits(10000)).toBe(5);
    expect(gutterDigits(123456)).toBe(6);
  });

  test("width is padding + digits", () => {
    expect(gutterWidth(1, 10)).toBe(8 + 40 + 12);
    expect(gutterWidth(9999, 10)).toBe(gutterWidth(1, 10));
    expect(gutterWidth(10000, 10)).toBe(8 + 50 + 12);
  });
});

test("contentHeight allows one screen of scrolling past the end", () => {
  expect(contentHeight(100, 20, 200)).toBe(2000 + 180);
  expect(contentHeight(100, 20, 0)).toBe(2000);
});

describe("pixel <-> (line, col)", () => {
  test("toPixel", () => {
    expect(toPixel(3, 5, m)).toEqual({ x: TEXT_PAD + 50, y: 60 });
  });

  test("fromPixel rounds to the nearest column", () => {
    expect(fromPixel(TEXT_PAD + 54, 65, m, 100)).toEqual({ line: 3, vcol: 5 });
    expect(fromPixel(TEXT_PAD + 56, 65, m, 100)).toEqual({ line: 3, vcol: 6 });
  });

  test("fromPixel clamps outside the document", () => {
    expect(fromPixel(-30, -5, m, 100)).toEqual({ line: 0, vcol: 0 });
    expect(fromPixel(TEXT_PAD, 99999, m, 100)).toEqual({ line: 99, vcol: 0 });
  });

  test("round trip", () => {
    for (const [line, vcol] of [
      [0, 0],
      [7, 3],
      [42, 120],
    ]) {
      const { x, y } = toPixel(line, vcol, m);
      expect(fromPixel(x, y, m, 100)).toEqual({ line, vcol });
    }
  });
});

describe("tabs and visual columns", () => {
  test("visualCol expands tabs to the next stop", () => {
    expect(visualCol("\tab", 1)).toBe(4);
    expect(visualCol("a\tb", 2)).toBe(4);
    expect(visualCol("ab", 2)).toBe(2);
  });

  test("visualCol counts code points, not UTF-16 units", () => {
    expect(visualCol("😀a", 1)).toBe(1);
    expect(visualCol("😀a", 2)).toBe(2);
  });

  test("colFromVisual snaps to the nearest char boundary", () => {
    expect(colFromVisual("\tab", 4)).toBe(1);
    expect(colFromVisual("\tab", 1)).toBe(0);
    expect(colFromVisual("\tab", 2)).toBe(1);
    expect(colFromVisual("ab", 99)).toBe(2);
    expect(colFromVisual("😀a", 1)).toBe(1);
  });
});

describe("selectionSpans", () => {
  const lines = ["abcd", "abcd", "abcd", "abcd"];

  test("empty selection has no spans", () => {
    const p = { line: 1, col: 1 };
    expect(selectionSpans(p, p, 0, lines)).toEqual([]);
  });

  test("single line", () => {
    expect(
      selectionSpans({ line: 0, col: 1 }, { line: 0, col: 3 }, 0, lines),
    ).toEqual([{ line: 0, from: 1, to: 3 }]);
  });

  test("multi line includes the line break, same either direction", () => {
    const want = [
      { line: 1, from: 2, to: 5 },
      { line: 2, from: 0, to: 5 },
      { line: 3, from: 0, to: 1 },
    ];
    const a = { line: 1, col: 2 };
    const b = { line: 3, col: 1 };
    expect(selectionSpans(a, b, 0, lines)).toEqual(want);
    expect(selectionSpans(b, a, 0, lines)).toEqual(want);
  });

  test("only lines in the rendered range", () => {
    const spans = selectionSpans(
      { line: 0, col: 0 },
      { line: 100, col: 0 },
      50,
      lines,
    );
    expect(spans.map((s) => s.line)).toEqual([50, 51, 52, 53]);
  });

  test("tabs widen spans", () => {
    expect(
      selectionSpans({ line: 0, col: 0 }, { line: 0, col: 1 }, 0, ["\tx"]),
    ).toEqual([{ line: 0, from: 0, to: 4 }]);
  });
});
