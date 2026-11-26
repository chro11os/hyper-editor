import { beforeEach, describe, expect, test } from "bun:test";
import type {
  Action,
  Backend,
  Command,
  Line,
  Span,
  TabInfo,
  ViewState,
} from "./protocol";
import { EditorView, windowTitle } from "./view";
import { gutterWidth } from "./viewport";

/**
 * Stands in for the Rust side. Dirty tracking works like buffer.rs: each edit
 * gets a new version, undo returns to the previous one, dirty = version != saved.
 */
class FakeBackend implements Backend {
  version = 0;
  saved = 0;
  next = 1;
  history: number[] = [];
  requested: [number, number][] = [];
  head = { line: 0, col: 0 };
  lineEnding: "LF" | "CRLF" = "LF";
  language: string | null = null;
  generation = 1;
  extraTabs: TabInfo[] = [];
  spans: Span[] = [];
  actions: Action[] = [];

  constructor(public lineCount: number) {}

  view(): ViewState {
    const dirty = this.version !== this.saved;
    return {
      generation: this.generation,
      version: this.version,
      lineCount: this.lineCount,
      anchor: this.head,
      head: this.head,
      dirty,
      path: null,
      fileName: "untitled",
      lineEnding: this.lineEnding,
      language: this.language,
      tabs: [
        { id: 1, fileName: "untitled", path: null, dirty },
        ...this.extraTabs,
      ],
      find: null,
    };
  }

  async state() {
    return this.view();
  }

  async lines(start: number, end: number) {
    this.requested.push([start, end]);
    const out: Line[] = [];
    for (let i = start; i < Math.min(end, this.lineCount); i++)
      out.push({ text: `line ${i}`, spans: this.spans });
    return out;
  }

  async edit(action: Action) {
    this.actions.push(action);
    if (action.type === "insert") {
      this.history.push(this.version);
      this.version = this.next++;
    } else if (action.type === "undo") {
      this.version = this.history.pop() ?? this.version;
    }
    return this.view();
  }

  async save() {
    this.saved = this.version;
    return this.view();
  }
}

const metrics = { rowHeight: 20, charWidth: 8 };
let root: HTMLElement;

beforeEach(() => {
  document.body.innerHTML = "";
  root = document.createElement("div");
  document.body.append(root);
});

const q = (sel: string) => root.querySelector(sel);
const count = (sel: string) => root.querySelectorAll(sel).length;

describe("virtualized rendering", () => {
  test("a 100k-line buffer only creates viewport + overscan rows", async () => {
    const fake = new FakeBackend(100_000);
    const view = new EditorView(root, fake, { metrics });
    await view.setViewportSize(800, 600);
    await view.refresh();
    // 600 / 20 = 30 visible rows, +20 overscan below (none above line 0).
    expect(count(".rows .row")).toBe(50);

    await view.scrollTo(50_000 * 20);
    // 30 visible + 20 above + 20 below.
    expect(count(".rows .row")).toBe(70);
    expect(count(".gutter .ln")).toBe(70);
    for (const [start, end] of fake.requested)
      expect(end - start).toBeLessThanOrEqual(70);
  });

  test("rows sit at their line's offset", async () => {
    const view = new EditorView(root, new FakeBackend(100_000), { metrics });
    await view.setViewportSize(800, 600);
    await view.refresh();
    await view.scrollTo(1000 * 20);
    const first = q(".rows .row") as HTMLElement;
    expect(first.textContent).toBe("line 980");
    expect(first.style.top).toBe(`${980 * 20}px`);
  });

  test("gutter keeps 4 digits of width until line 10000", async () => {
    const fake = new FakeBackend(9999);
    const view = new EditorView(root, fake, { metrics });
    await view.setViewportSize(800, 600);
    await view.refresh();
    const gutter = q(".gutter") as HTMLElement;
    expect(gutter.style.width).toBe(`${gutterWidth(1, 8)}px`);
    fake.lineCount = 10000;
    await view.dispatch({ type: "insert", text: "\n" });
    expect(gutter.style.width).toBe(`${gutterWidth(10000, 8)}px`);
  });
});

describe("dirty marker", () => {
  test("shows in tab and title after an edit, clears after save and after undo to the save", async () => {
    const titles: string[] = [];
    const fake = new FakeBackend(1);
    const view = new EditorView(root, fake, {
      metrics,
      onTitle: (t) => titles.push(t),
    });
    await view.setViewportSize(800, 600);
    await view.refresh();

    const dirty = () => ({
      dot: q(".tab .dot") !== null,
      title: titles[titles.length - 1].startsWith("●"),
      status: q(".statusbar")?.textContent?.includes("modified") ?? false,
    });
    const clean = { dot: false, title: false, status: false };
    const marked = { dot: true, title: true, status: true };

    expect(dirty()).toEqual(clean);

    await view.dispatch({ type: "insert", text: "x" });
    expect(dirty()).toEqual(marked);

    await view.apply(() => fake.save());
    expect(dirty()).toEqual(clean);

    await view.dispatch({ type: "insert", text: "y" });
    expect(dirty()).toEqual(marked);
    await view.dispatch({ type: "undo" });
    expect(dirty()).toEqual(clean);
  });

  test("windowTitle", () => {
    expect(windowTitle("main.rs", false)).toBe("main.rs — hyper");
    expect(windowTitle("main.rs", true)).toBe("● main.rs — hyper");
  });
});

test("status bar shows 1-based position, line ending and language", async () => {
  const fake = new FakeBackend(10);
  fake.head = { line: 2, col: 3 };
  fake.lineEnding = "CRLF";
  fake.language = "Python";
  const view = new EditorView(root, fake, { metrics });
  await view.setViewportSize(800, 600);
  await view.refresh();
  const text = q(".statusbar")?.textContent ?? "";
  expect(text).toContain("Ln 3, Col 4");
  expect(text).toContain("CRLF");
  expect(text).toContain("UTF-8");
  expect(text).toContain("Python");
});

describe("tabs (M5)", () => {
  test("one tab per open file; active and dirty marked per tab", async () => {
    const fake = new FakeBackend(1);
    fake.extraTabs = [
      { id: 7, fileName: "app.py", path: "/p/app.py", dirty: true },
    ];
    const view = new EditorView(root, fake, { metrics });
    await view.refresh();
    const tabs = [...root.querySelectorAll(".tab")] as HTMLElement[];
    expect(tabs.map((t) => t.querySelector(".tab-name")?.textContent)).toEqual([
      "untitled",
      "app.py",
    ]);
    expect(tabs[0].classList.contains("active")).toBe(true);
    expect(tabs[1].classList.contains("active")).toBe(false);
    expect(tabs[1].querySelector(".dot")).not.toBeNull();
    expect(tabs[1].title).toBe("/p/app.py");
  });

  test("clicking a tab switches, its × closes it", async () => {
    const commands: Command[] = [];
    const fake = new FakeBackend(1);
    fake.extraTabs = [{ id: 7, fileName: "b.rs", path: null, dirty: false }];
    const view = new EditorView(root, fake, {
      metrics,
      onCommand: (c) => commands.push(c),
    });
    await view.refresh();
    const second = root.querySelectorAll(".tab")[1] as HTMLElement;
    second.click();
    (second.querySelector(".tab-close") as HTMLElement).click();
    expect(commands).toEqual([
      { type: "switchTab", id: 7 },
      { type: "closeTab", id: 7 },
    ]);
  });

  test("switching tabs remembers each tab's scroll position", async () => {
    const fake = new FakeBackend(100_000);
    const view = new EditorView(root, fake, { metrics });
    await view.setViewportSize(800, 600);
    await view.refresh();
    await view.scrollTo(5000 * 20);
    fake.generation = 2;
    await view.refresh();
    expect((q(".rows .row") as HTMLElement).textContent).toBe("line 0");
    fake.generation = 1;
    await view.refresh();
    expect((q(".rows .row") as HTMLElement).textContent).toBe("line 4980");
  });
});

describe("syntax highlighting (M6)", () => {
  test("spans become classed elements, plain text stays text", async () => {
    const fake = new FakeBackend(1);
    // "line 0": color "line" as keyword, "0" as constant.
    fake.spans = [
      [0, 4, "keyword"],
      [5, 6, "constant"],
    ];
    const view = new EditorView(root, fake, { metrics });
    await view.refresh();
    const row = q(".rows .row") as HTMLElement;
    expect(row.textContent).toBe("line 0");
    expect(row.querySelector(".tok-keyword")?.textContent).toBe("line");
    expect(row.querySelector(".tok-constant")?.textContent).toBe("0");
    expect(row.childNodes.length).toBe(3);
  });

  test("spans use char columns, so astral chars don't shift them", async () => {
    const fake = new FakeBackend(1);
    fake.lines = async () => [{ text: "😀 ab", spans: [[2, 4, "string"]] }];
    const view = new EditorView(root, fake, { metrics });
    await view.refresh();
    expect(q(".tok-string")?.textContent).toBe("ab");
  });
});

test("tab width setting changes what Tab inserts", async () => {
  const fake = new FakeBackend(1);
  const view = new EditorView(root, fake, { metrics });
  await view.refresh();
  await view.setTabWidth(2);
  const input = q("textarea") as HTMLTextAreaElement;
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab" }));
  await view.refresh();
  expect(fake.actions).toContainEqual({ type: "insert", text: "  " });
});
