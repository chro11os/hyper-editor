import { beforeEach, expect, test } from "bun:test";
import { SearchPalette } from "./palette";
import type { Hit } from "./protocol";

const hits: Hit[] = [
  {
    path: "/p/src/parser.rs",
    rel: "src/parser.rs",
    line: null,
    col: 0,
    text: "",
  },
  {
    path: "/p/README.md",
    rel: "README.md",
    line: 4,
    col: 2,
    text: "# Parser notes",
  },
];

let root: HTMLElement;
let queries: string[];
let picked: Hit[];
let closed: number;
let results: Hit[] | null;

const tick = () => new Promise((r) => setTimeout(r, 5));

function make(search?: (q: string) => Promise<Hit[] | null>) {
  return new SearchPalette(root, {
    search:
      search ??
      (async (q) => {
        queries.push(q);
        return results;
      }),
    onPick: (h) => picked.push(h),
    onClose: () => closed++,
    debounceMs: 0,
  });
}

beforeEach(() => {
  document.body.innerHTML = "";
  root = document.createElement("div");
  document.body.append(root);
  queries = [];
  picked = [];
  closed = 0;
  results = hits;
});

const input = () => root.querySelector(".palette-input") as HTMLInputElement;
const items = () => [...root.querySelectorAll(".palette-item")];
const type = async (text: string) => {
  input().value = text;
  input().dispatchEvent(new Event("input"));
  await tick();
};
const key = (k: string) =>
  input().dispatchEvent(new KeyboardEvent("keydown", { key: k }));

test("hidden until shown; show focuses the input", () => {
  const p = make();
  expect(p.isOpen).toBe(false);
  expect(root.querySelector(".palette-input-wrap svg")).not.toBeNull();
  p.show();
  expect(p.isOpen).toBe(true);
  expect(document.activeElement).toBe(input());
});

test("typing searches and lists file and line hits", async () => {
  make().show();
  await type("parse");
  expect(queries).toEqual(["parse"]);
  expect(items().map((i) => i.textContent)).toEqual([
    "src/parser.rs",
    "README.md:5# Parser notes", // 1-based line number;
  ]);
  expect(items()[0].classList.contains("selected")).toBe(true);
});

test("arrows move the selection, Enter picks and closes", async () => {
  const p = make();
  p.show();
  await type("parse");
  key("ArrowDown");
  expect(items()[1].classList.contains("selected")).toBe(true);
  key("ArrowDown"); // stays on the last;
  key("Enter");
  expect(picked).toEqual([hits[1]]);
  expect(p.isOpen).toBe(false);
  expect(closed).toBe(1);
});

test("clicking a result picks it", async () => {
  make().show();
  await type("parse");
  (items()[0] as HTMLElement).click();
  expect(picked).toEqual([hits[0]]);
});

test("Escape closes without picking", async () => {
  const p = make();
  p.show();
  key("Escape");
  expect(p.isOpen).toBe(false);
  expect(picked).toEqual([]);
});

test("empty results and no project show a message", async () => {
  make().show();
  results = [];
  await type("zzz");
  expect(root.querySelector(".palette-empty")?.textContent).toBe("No matches");
  results = null;
  await type("x");
  expect(root.querySelector(".palette-empty")?.textContent).toBe(
    "Open a project to search it",
  );
});

test("a slow older response can't replace a newer one", async () => {
  let release: (h: Hit[]) => void = () => {};
  const p = make((q) =>
    q === "slow"
      ? new Promise((r) => {
          release = r;
        })
      : Promise.resolve([hits[1]]),
  );
  p.show();
  await type("slow");
  await type("fast");
  release([hits[0]]);
  await tick();
  expect(items().map((i) => i.textContent)).toEqual([
    "README.md:5# Parser notes",
  ]);
});

test("typing :line or :line:col jumps via onGoToLine without project search", async () => {
  const jumps: [number, number][] = [];
  const p = new SearchPalette(root, {
    search: async (q) => {
      queries.push(q);
      return null;
    },
    onPick: (h) => picked.push(h),
    onGoToLine: (line, col) => jumps.push([line, col]),
    onClose: () => closed++,
    debounceMs: 0,
  });
  p.show(":");
  expect(input().value).toBe(":");
  await type(":42:7");
  expect(queries).toEqual([]);
  expect(items().length).toBe(1);
  key("Enter");
  expect(jumps).toEqual([[41, 6]]);
  expect(p.isOpen).toBe(false);
});

test("typing > filters and runs palette commands", async () => {
  const ran: string[] = [];
  const p = new SearchPalette(root, {
    search: async () => [],
    onPick: () => {},
    onClose: () => closed++,
    commands: [
      {
        id: "term",
        label: "Toggle Terminal",
        shortcut: "Ctrl+`",
        run: () => ran.push("term"),
      },
      {
        id: "claude",
        label: "Open Claude",
        shortcut: "Ctrl+Shift+L",
        run: () => ran.push("claude"),
      },
    ],
    debounceMs: 0,
  });
  p.show(">");
  expect(items().length).toBe(2);
  await type(">claude");
  expect(items().length).toBe(1);
  key("Enter");
  expect(ran).toEqual(["claude"]);
  expect(p.isOpen).toBe(false);
});

test("empty query shows recent files when provided", () => {
  const p = new SearchPalette(root, {
    search: async () => [],
    onPick: (h) => picked.push(h),
    onClose: () => closed++,
    getRecent: () => [hits[0]],
    debounceMs: 0,
  });
  p.show();
  expect(items().map((i) => i.textContent)).toEqual(["src/parser.rs"]);
  key("Enter");
  expect(picked).toEqual([hits[0]]);
});

test("typing @ lists and filters code symbols and jumps on Enter", async () => {
  const jumps: [number, number][] = [];
  const p = new SearchPalette(root, {
    search: async () => [],
    onPick: () => {},
    onGoToLine: (l, c) => jumps.push([l, c]),
    onClose: () => closed++,
    getSymbols: async () => [
      { name: "main", kind: "fn", line: 0, col: 3 },
      { name: "parse", kind: "fn", line: 12, col: 3 },
    ],
    debounceMs: 0,
  });
  p.show("@");
  await tick();
  expect(items().length).toBe(2);
  await type("@par");
  expect(items().length).toBe(1);
  key("Enter");
  expect(jumps).toEqual([[12, 3]]);
});
