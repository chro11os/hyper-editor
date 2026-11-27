import { beforeEach, expect, test } from "bun:test";
import type { Line, TabInfo } from "./protocol";
import { SplitPane } from "./split";

let parent: HTMLElement;

beforeEach(() => {
  document.body.innerHTML = "";
  parent = document.createElement("div");
  document.body.append(parent);
});

test("SplitPane opens with another tab, renders highlighted lines, and closes", async () => {
  const tabs: TabInfo[] = [
    { id: 1, fileName: "main.rs", path: "/p/main.rs", dirty: false },
    { id: 2, fileName: "lib.rs", path: "/p/lib.rs", dirty: true },
  ];
  const byTab: Record<number, Line[]> = {
    1: [{ text: "fn main() {}", spans: [[0, 2, "keyword"]] }],
    2: [{ text: "pub fn run() {}", spans: [[0, 3, "keyword"]] }],
  };
  let closed = 0;
  const switched: number[] = [];
  const split = new SplitPane(parent, {
    loadLines: async (id) => byTab[id] ?? [],
    onSwitchMain: (id) => {
      switched.push(id);
    },
    onClose: () => {
      closed++;
    },
  });

  expect(split.open).toBe(false);
  split.toggle(tabs, 1);
  await Promise.resolve();
  expect(split.open).toBe(true);
  const select = parent.querySelector(".split-select") as HTMLSelectElement;
  expect(select.value).toBe("2");
  expect(parent.querySelector(".split-text")?.textContent).toBe(
    "pub fn run() {}",
  );
  expect(parent.querySelector(".tok-keyword")?.textContent).toBe("pub");

  // Double-clicking a row switches the main editor to that tab.
  parent
    .querySelector(".split-row")
    ?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  expect(switched).toEqual([2]);

  // Closing hides the pane and calls onClose.
  (parent.querySelector(".split-close") as HTMLButtonElement).click();
  expect(split.open).toBe(false);
  expect(closed).toBe(1);
});
