import { beforeEach, expect, test } from "bun:test";
import { FindBar } from "./findbar";
import type { Action, ViewState } from "./protocol";

let actions: Action[];
let focused: number;
let bar: FindBar;
let parent: HTMLElement;

beforeEach(() => {
  document.body.innerHTML = "";
  parent = document.createElement("div");
  document.body.append(parent);
  actions = [];
  focused = 0;
  bar = new FindBar(parent, {
    dispatch: async (a) => {
      actions.push(a);
    },
    focus: () => {
      focused++;
    },
  });
});

const findInput = () => parent.querySelector(".fb-find") as HTMLInputElement;
const replaceInput = () =>
  parent.querySelector(".fb-replace") as HTMLInputElement;

function type(input: HTMLInputElement, text: string) {
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

function key(input: HTMLElement, k: string, mods: KeyboardEventInit = {}) {
  input.dispatchEvent(
    new KeyboardEvent("keydown", { key: k, bubbles: true, ...mods }),
  );
}

function state(find: ViewState["find"]): ViewState {
  return {
    generation: 1,
    version: 0,
    lineCount: 1,
    anchor: { line: 0, col: 0 },
    head: { line: 0, col: 0 },
    dirty: false,
    path: null,
    fileName: "untitled",
    lineEnding: "LF",
    language: null,
    tabs: [],
    find,
  };
}

test("hidden until shown; replace row only for replace", () => {
  expect(bar.el.hidden).toBe(true);
  bar.show(false);
  expect(bar.el.hidden).toBe(false);
  expect((parent.querySelector(".fb-replace-row") as HTMLElement).hidden).toBe(
    true,
  );
  bar.show(true);
  expect((parent.querySelector(".fb-replace-row") as HTMLElement).hidden).toBe(
    false,
  );
});

test("typing sends the query, Enter and Shift+Enter step through matches", () => {
  bar.show(false);
  type(findInput(), "foo");
  key(findInput(), "Enter");
  key(findInput(), "Enter", { shiftKey: true });
  expect(actions).toEqual([
    { type: "setFind", query: "foo", caseSensitive: false },
    { type: "findNext", backwards: false },
    { type: "findNext", backwards: true },
  ]);
});

test("case toggle resends the query", () => {
  bar.show(false);
  type(findInput(), "Foo");
  (parent.querySelector(".fb-case") as HTMLButtonElement).click();
  expect(actions[actions.length - 1]).toEqual({
    type: "setFind",
    query: "Foo",
    caseSensitive: true,
  });
  expect(parent.querySelector(".fb-case")?.getAttribute("aria-pressed")).toBe(
    "true",
  );
});

test("replace and replace all", () => {
  bar.show(true);
  type(findInput(), "a");
  type(replaceInput(), "b");
  key(replaceInput(), "Enter");
  (parent.querySelector(".fb-all") as HTMLButtonElement).click();
  expect(actions.slice(1)).toEqual([
    { type: "replace", replacement: "b" },
    { type: "replaceAll", replacement: "b" },
  ]);
});

test("Escape closes, tells Rust, and returns focus to the editor", () => {
  bar.show(false);
  key(findInput(), "Escape");
  expect(bar.el.hidden).toBe(true);
  expect(actions[actions.length - 1]).toEqual({ type: "closeFind" });
  expect(focused).toBe(1);
});

test("match count", () => {
  bar.show(false);
  const count = () => parent.querySelector(".fb-count")?.textContent;
  bar.update(state({ count: 5, current: 1 }));
  expect(count()).toBe("2 of 5");
  bar.update(state({ count: 5, current: null }));
  expect(count()).toBe("5 matches");
  bar.update(state({ count: 0, current: null }));
  expect(count()).toBe("No results");
  bar.update(state(null));
  expect(count()).toBe("");
});

test("reopening with an existing query re-runs it", () => {
  bar.show(false);
  type(findInput(), "x");
  bar.hide();
  actions = [];
  bar.show(false);
  expect(actions).toEqual([
    { type: "setFind", query: "x", caseSensitive: false },
  ]);
});

test("show prefills the query from a single-line selection", () => {
  bar.show(false, "needle");
  expect(findInput().value).toBe("needle");
  expect(actions).toEqual([
    { type: "setFind", query: "needle", caseSensitive: false },
  ]);
  actions = [];
  bar.show(false, "multi\nline");
  expect(findInput().value).toBe("needle");
});

test("whole-word and regex toggles resend the query with flags", () => {
  bar.show(false);
  type(findInput(), "cat");
  (parent.querySelector(".fb-word") as HTMLButtonElement).click();
  expect(actions[actions.length - 1]).toEqual({
    type: "setFind",
    query: "cat",
    caseSensitive: false,
    wholeWord: true,
  });
  (parent.querySelector(".fb-regex") as HTMLButtonElement).click();
  expect(actions[actions.length - 1]).toEqual({
    type: "setFind",
    query: "cat",
    caseSensitive: false,
    wholeWord: true,
    regex: true,
  });
});
