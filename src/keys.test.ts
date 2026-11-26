import { describe, expect, test } from "bun:test";
import { type KeyLike, keyToAction } from "./keys";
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
});

describe("editing keys", () => {
  test("backspace, delete, enter, tab", () => {
    expect(win("Backspace")).toEqual({ type: "backspace" });
    expect(win("Delete")).toEqual({ type: "deleteForward" });
    expect(win("Enter")).toEqual({ type: "insert", text: "\n" });
    expect(win("Tab")).toEqual({ type: "insert", text: "    " });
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
  test("Tab inserts tab-width spaces", () => {
    expect(keyToAction(key("Tab"), false, 2)).toEqual({
      type: "insert",
      text: "  ",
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
});
