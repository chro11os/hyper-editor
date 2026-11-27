import { describe, expect, test } from "bun:test";
import { capsTapDetector, type KeyLike, keyToAction } from "./keys";
import type { Action, Motion } from "./protocol";

function key(k: string, mods: Partial<KeyLike> = {}): KeyLike {
  return {
    key: k,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...mods,
  };
}

const win = (k: string, mods?: Partial<KeyLike>) =>
  keyToAction(key(k, mods), false);
const mac = (k: string, mods?: Partial<KeyLike>) =>
  keyToAction(key(k, mods), true);
const move = (motion: Motion, extend = false): Action => ({
  type: "move",
  motion,
  extend,
});

describe("motions", () => {
  test("arrows, shift extends", () => {
    expect(win("ArrowLeft")).toEqual(move("left"));
    expect(win("ArrowDown", { shiftKey: true })).toEqual(move("down", true));
  });

  test("word jumps: Ctrl on Windows/Linux, Alt on macOS", () => {
    expect(win("ArrowLeft", { ctrlKey: true })).toEqual(move("wordLeft"));
    expect(mac("ArrowRight", { altKey: true, shiftKey: true })).toEqual(
      move("wordRight", true),
    );
  });

  test("line and doc jumps", () => {
    expect(win("Home")).toEqual(move("lineStart"));
    expect(win("End", { ctrlKey: true })).toEqual(move("docEnd"));
    expect(mac("ArrowLeft", { metaKey: true })).toEqual(move("lineStart"));
    expect(mac("ArrowDown", { metaKey: true })).toEqual(move("docEnd"));
    expect(mac("Home", { metaKey: true })).toEqual(move("docStart"));
  });
});

describe("shortcuts use Cmd on macOS, Ctrl elsewhere", () => {
  test("undo / redo", () => {
    expect(win("z", { ctrlKey: true })).toEqual({ type: "undo" });
    expect(win("Z", { ctrlKey: true, shiftKey: true })).toEqual({
      type: "redo",
    });
    expect(mac("z", { metaKey: true })).toEqual({ type: "undo" });
    expect(mac("z", { ctrlKey: true })).toBeNull();
  });

  test("select all, save, save as, open", () => {
    expect(win("a", { ctrlKey: true })).toEqual({ type: "selectAll" });
    expect(win("s", { ctrlKey: true })).toEqual({ type: "save" });
    expect(win("S", { ctrlKey: true, shiftKey: true })).toEqual({
      type: "saveAs",
    });
    expect(mac("o", { metaKey: true })).toEqual({ type: "open" });
  });

  test("copy and cut", () => {
    expect(win("c", { ctrlKey: true })).toEqual({ type: "copy" });
    expect(win("x", { ctrlKey: true })).toEqual({ type: "cut" });
    expect(mac("c", { metaKey: true })).toEqual({ type: "copy" });
    expect(mac("x", { metaKey: true })).toEqual({ type: "cut" });
  });

  test("toggle comment", () => {
    expect(win("/", { ctrlKey: true, code: "Slash" })).toEqual({
      type: "toggleComment",
    });
    expect(mac("/", { metaKey: true, code: "Slash" })).toEqual({
      type: "toggleComment",
    });
  });

  test("Escape collapses selection and Ctrl/Cmd+D selects next occurrence", () => {
    expect(win("Escape")).toEqual({ type: "collapse" });
    expect(win("d", { ctrlKey: true, code: "KeyD" })).toEqual({
      type: "selectNextOccurrence",
    });
    expect(mac("d", { metaKey: true, code: "KeyD" })).toEqual({
      type: "selectNextOccurrence",
    });
  });
});

describe("editing keys", () => {
  test("backspace, delete, enter, tab, shift+tab", () => {
    expect(win("Backspace")).toEqual({ type: "backspace" });
    expect(win("Delete")).toEqual({ type: "deleteForward" });
    expect(win("Enter")).toEqual({ type: "newline" });
    expect(win("Tab")).toEqual({ type: "indent", width: 4 });
    expect(win("Tab", { shiftKey: true })).toEqual({
      type: "outdent",
      width: 4,
    });
  });

  test("word delete: Ctrl on Windows/Linux, Alt on macOS", () => {
    expect(win("Backspace", { ctrlKey: true })).toEqual({
      type: "deleteWordLeft",
    });
    expect(win("Delete", { ctrlKey: true })).toEqual({
      type: "deleteWordRight",
    });
    expect(mac("Backspace", { altKey: true })).toEqual({
      type: "deleteWordLeft",
    });
    expect(mac("Delete", { altKey: true })).toEqual({
      type: "deleteWordRight",
    });
  });

  test("PageUp and PageDown", () => {
    expect(keyToAction(key("PageDown"), false, 4, 30)).toEqual({
      type: "page",
      lines: 30,
      extend: false,
    });
    expect(
      keyToAction(key("PageUp", { shiftKey: true }), false, 4, 30),
    ).toEqual({
      type: "page",
      lines: -30,
      extend: true,
    });
  });

  test("move, duplicate, and delete lines", () => {
    expect(win("ArrowUp", { altKey: true })).toEqual({ type: "moveLinesUp" });
    expect(win("ArrowDown", { altKey: true })).toEqual({
      type: "moveLinesDown",
    });
    expect(win("ArrowDown", { altKey: true, shiftKey: true })).toEqual({
      type: "duplicateLines",
    });
    expect(win("K", { ctrlKey: true, shiftKey: true, code: "KeyK" })).toEqual({
      type: "deleteLines",
    });
    expect(mac("K", { metaKey: true, shiftKey: true, code: "KeyK" })).toEqual({
      type: "deleteLines",
    });
  });
});

describe("tabs, sidebar, find (M5)", () => {
  test("new, close, cycle tabs", () => {
    expect(win("n", { ctrlKey: true })).toEqual({ type: "newTab" });
    expect(mac("w", { metaKey: true })).toEqual({ type: "closeTab" });
    expect(win("Tab", { ctrlKey: true })).toEqual({ type: "nextTab" });
    expect(win("Tab", { ctrlKey: true, shiftKey: true })).toEqual({
      type: "prevTab",
    });
    expect(mac("Tab", { ctrlKey: true })).toEqual({ type: "nextTab" }); // Ctrl+Tab on macOS too;
  });

  test("sidebar and open folder", () => {
    expect(win("b", { ctrlKey: true })).toEqual({ type: "toggleSidebar" });
    expect(win("O", { ctrlKey: true, shiftKey: true })).toEqual({
      type: "openFolder",
    });
  });

  test("find and replace bars", () => {
    expect(win("f", { ctrlKey: true })).toEqual({
      type: "findBar",
      replace: false,
    });
    expect(win("h", { ctrlKey: true })).toEqual({
      type: "findBar",
      replace: true,
    });
    // Cmd+H hides the app on macOS, so replace is Cmd+Alt+F. Alt changes e.key there.
    expect(mac("ƒ", { metaKey: true, altKey: true, code: "KeyF" })).toEqual({
      type: "findBar",
      replace: true,
    });
    expect(mac("h", { metaKey: true })).toBeNull();
  });

  test("find next / previous", () => {
    expect(win("g", { ctrlKey: true })).toEqual({
      type: "findNext",
      backwards: false,
    });
    expect(win("G", { ctrlKey: true, shiftKey: true })).toEqual({
      type: "findNext",
      backwards: true,
    });
    expect(win("F3")).toEqual({ type: "findNext", backwards: false });
    expect(win("F3", { shiftKey: true })).toEqual({
      type: "findNext",
      backwards: true,
    });
  });

  test("shortcuts follow the physical key on non-Latin layouts", () => {
    expect(win("ы", { ctrlKey: true, code: "KeyS" })).toEqual({ type: "save" });
  });
});

describe("left to the textarea", () => {
  test("plain typing", () => {
    expect(win("a")).toBeNull();
    expect(win("A", { shiftKey: true })).toBeNull();
  });

  test("AltGr on Windows (Ctrl+Alt) still types", () => {
    expect(win("q", { ctrlKey: true, altKey: true })).toBeNull();
  });

  test("paste goes through the textarea's input event", () => {
    expect(win("v", { ctrlKey: true })).toBeNull();
  });
});

describe("settings", () => {
  test("Tab uses tab-width from settings", () => {
    expect(keyToAction(key("Tab"), false, 2)).toEqual({
      type: "indent",
      width: 2,
    });
    expect(keyToAction(key("Tab", { shiftKey: true }), false, 2)).toEqual({
      type: "outdent",
      width: 2,
    });
  });

  test("Ctrl/Cmd+, opens settings", () => {
    expect(win(",", { ctrlKey: true, code: "Comma" })).toEqual({
      type: "openSettings",
    });
    expect(mac(",", { metaKey: true, code: "Comma" })).toEqual({
      type: "openSettings",
    });
  });

  test("Ctrl/Cmd+=, -, 0 zoom in, out, and reset", () => {
    expect(win("=", { ctrlKey: true, code: "Equal" })).toEqual({
      type: "zoom",
      delta: 1,
    });
    expect(win("-", { ctrlKey: true, code: "Minus" })).toEqual({
      type: "zoom",
      delta: -1,
    });
    expect(mac("0", { metaKey: true, code: "Digit0" })).toEqual({
      type: "zoom",
      delta: 0,
    });
  });
});

describe("global search", () => {
  test("Ctrl/Cmd+Shift+F and Ctrl/Cmd+P open it", () => {
    expect(win("F", { ctrlKey: true, shiftKey: true, code: "KeyF" })).toEqual({
      type: "globalSearch",
    });
    expect(mac("f", { metaKey: true, shiftKey: true, code: "KeyF" })).toEqual({
      type: "globalSearch",
    });
    expect(win("p", { ctrlKey: true, code: "KeyP" })).toEqual({
      type: "globalSearch",
    });
    expect(mac("p", { metaKey: true, code: "KeyP" })).toEqual({
      type: "globalSearch",
    });
    expect(win("P", { ctrlKey: true, shiftKey: true, code: "KeyP" })).toEqual({
      type: "commandPalette",
    });
  });

  test("terminal and Claude shortcuts", () => {
    expect(win("`", { ctrlKey: true, code: "Backquote" })).toEqual({
      type: "toggleTerminal",
    });
    expect(mac("`", { metaKey: true, code: "Backquote" })).toEqual({
      type: "toggleTerminal",
    });
    expect(win("L", { ctrlKey: true, shiftKey: true, code: "KeyL" })).toEqual({
      type: "toggleClaude",
    });
    expect(win("E", { ctrlKey: true, shiftKey: true, code: "KeyE" })).toEqual({
      type: "sendToClaude",
    });
    expect(win("k", { ctrlKey: true, code: "KeyK" })).toEqual({
      type: "agentBar",
    });
    expect(mac("k", { metaKey: true, code: "KeyK" })).toEqual({
      type: "agentBar",
    });
  });

  const ev = (
    type: string,
    key: string,
    timeStamp: number,
    repeat = false,
  ) => ({
    type,
    key,
    timeStamp,
    repeat,
  });

  test("CapsLock twice within 400ms fires once", () => {
    const tap = capsTapDetector(false);
    expect(tap(ev("keydown", "CapsLock", 0))).toBe(false);
    expect(tap(ev("keyup", "CapsLock", 50))).toBe(false); // keyup isn't a tap off macOS;
    expect(tap(ev("keydown", "CapsLock", 300))).toBe(true);
    // a third quick tap starts over instead of firing again
    expect(tap(ev("keydown", "CapsLock", 400))).toBe(false);
  });

  test("slow taps, held keys and keys in between don't fire", () => {
    const tap = capsTapDetector(false);
    tap(ev("keydown", "CapsLock", 0));
    expect(tap(ev("keydown", "CapsLock", 600))).toBe(false);
    expect(tap(ev("keydown", "CapsLock", 700, true))).toBe(false);
    // Caps, a letter, Caps: typing one capital, not a double tap
    const t2 = capsTapDetector(false);
    t2(ev("keydown", "CapsLock", 0));
    t2(ev("keydown", "A", 100));
    expect(t2(ev("keydown", "CapsLock", 200))).toBe(false);
  });

  test("macOS: lock fires keydown, unlock fires keyup; both are taps", () => {
    const tap = capsTapDetector(true);
    expect(tap(ev("keydown", "CapsLock", 0))).toBe(false);
    expect(tap(ev("keyup", "CapsLock", 250))).toBe(true);
  });
});
