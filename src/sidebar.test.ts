import { beforeEach, expect, test } from "bun:test";
import type { Entry } from "./protocol";
import { FileTree } from "./sidebar";

const fs: Record<string, Entry[]> = {
  "/proj": [
    { name: "src", path: "/proj/src", isDir: true },
    { name: "README.md", path: "/proj/README.md", isDir: false },
  ],
  "/proj/src": [{ name: "main.py", path: "/proj/src/main.py", isDir: false }],
};

let parent: HTMLElement;
let listed: string[];
let opened: string[];
let folderPrompts: number;
let calls: string[];
let tree: FileTree;

beforeEach(() => {
  document.body.innerHTML = "";
  parent = document.createElement("div");
  document.body.append(parent);
  listed = [];
  opened = [];
  folderPrompts = 0;
  calls = [];
  tree = new FileTree(parent, {
    listDir: async (p) => {
      listed.push(p);
      return fs[p] ?? [];
    },
    onOpen: (p) => opened.push(p),
    onOpenFolder: () => folderPrompts++,
    onNewProject: () => calls.push("newProject"),
    onNewFile: (dir) => calls.push(`newFile ${dir}`),
    onNewFolder: (dir) => calls.push(`newFolder ${dir}`),
  });
});

const rows = () =>
  [...parent.querySelectorAll(".tree-row")].map(
    (r) => (r as HTMLElement).dataset.path,
  );
const row = (path: string) =>
  parent.querySelector(`[data-path="${path}"]`) as HTMLElement;

test("without a project it offers to open or create one", () => {
  const buttons = [...parent.querySelectorAll<HTMLButtonElement>(".tree-open")];
  expect(buttons.map((b) => b.textContent)).toEqual([
    "Open project",
    "New project",
  ]);
  buttons[0].click();
  buttons[1].click();
  expect(folderPrompts).toBe(1);
  expect(calls).toEqual(["newProject"]);
  expect(buttons[0].querySelector("svg")).not.toBeNull();
  expect(buttons[1].querySelector("svg")).not.toBeNull();
});

test("header buttons: new file and folder go in the project root", async () => {
  await tree.setRoot("/proj");
  const button = (label: string) =>
    parent.querySelector(`[aria-label="${label}"]`) as HTMLButtonElement;
  button("New file").click();
  button("New folder").click();
  expect(calls).toEqual(["newFile /proj", "newFolder /proj"]);
});

test("refresh lists the root and open folders again, keeping them open", async () => {
  await tree.setRoot("/proj");
  await tree.toggle("/proj/src");
  fs["/proj/src"].push({
    name: "new.py",
    path: "/proj/src/new.py",
    isDir: false,
  });
  listed = [];
  await tree.refresh();
  expect(listed.sort()).toEqual(["/proj", "/proj/src"]);
  expect(rows()).toContain("/proj/src/new.py");
  fs["/proj/src"].pop();

  // Header refresh and collapse-all buttons work.
  listed = [];
  (parent.querySelector('[aria-label="Refresh"]') as HTMLButtonElement).click();
  await Promise.resolve();
  expect(listed).toContain("/proj");
  (
    parent.querySelector('[aria-label="Collapse all"]') as HTMLButtonElement
  ).click();
  expect(rows()).toEqual(["/proj/src", "/proj/README.md"]);
});

test("setRoot lists the top level only", async () => {
  await tree.setRoot("/proj");
  expect(listed).toEqual(["/proj"]);
  expect(rows()).toEqual(["/proj/src", "/proj/README.md"]);
  expect(parent.querySelector(".tree-head")?.textContent).toBe("proj");
  expect(row("/proj/src").querySelectorAll("svg").length).toBe(2); // chevron + folder
  expect(row("/proj/README.md").querySelectorAll("svg").length).toBe(1); // file icon
});

test("clicking a folder expands it lazily and indents children; again collapses", async () => {
  await tree.setRoot("/proj");
  await tree.toggle("/proj/src");
  expect(listed).toEqual(["/proj", "/proj/src"]);
  expect(rows()).toEqual(["/proj/src", "/proj/src/main.py", "/proj/README.md"]);
  const indent = (p: string) => Number.parseInt(row(p).style.paddingLeft, 10);
  expect(indent("/proj/src/main.py")).toBeGreaterThan(indent("/proj/src"));
  expect(row("/proj/src").getAttribute("aria-expanded")).toBe("true");

  await tree.toggle("/proj/src");
  expect(rows()).toEqual(["/proj/src", "/proj/README.md"]);
  await tree.toggle("/proj/src");
  expect(listed).toEqual(["/proj", "/proj/src"]); // cached after the first listing;
});

test("clicking a file opens it; the active file is marked", async () => {
  await tree.setRoot("/proj");
  row("/proj/README.md").click();
  expect(opened).toEqual(["/proj/README.md"]);
  tree.setActive("/proj/README.md");
  expect(row("/proj/README.md").classList.contains("active")).toBe(true);
  tree.setActive(null);
  expect(parent.querySelector(".tree-row.active")).toBeNull();
});

test("Windows paths work too", async () => {
  const t = new FileTree(parent, {
    listDir: async () => [{ name: "a.rs", path: "C:\\p\\a.rs", isDir: false }],
    onOpen: () => {},
    onOpenFolder: () => {},
    onNewProject: () => {},
    onNewFile: () => {},
    onNewFolder: () => {},
  });
  await t.setRoot("C:\\p");
  expect(parent.querySelector(".tree-head")?.textContent).toContain("p");
});

test("git status marks modified files with a subtle badge", async () => {
  await tree.setRoot("/proj");
  tree.setGitStatus({ "README.md": "M", "src/main.py": "?" });
  expect(row("/proj/README.md").querySelector(".tree-badge")?.textContent).toBe(
    "M",
  );
  expect(row("/proj/src").classList.contains("has-changes")).toBe(true);
});

test("changed files filter hides unmodified entries and keyboard triggers rename/delete", async () => {
  const events: string[] = [];
  const t = new FileTree(parent, {
    listDir: async (p) => fs[p] ?? [],
    onOpen: () => {},
    onOpenFolder: () => {},
    onNewProject: () => {},
    onNewFile: () => {},
    onNewFolder: () => {},
    onRename: (p, d) => events.push(`rename:${p}:${d}`),
    onDelete: (p, d) => events.push(`delete:${p}:${d}`),
  });
  await t.setRoot("/proj");
  t.setGitStatus({ "README.md": "M" });
  (
    parent.querySelector(
      '[aria-label="Changed files only"]',
    ) as HTMLButtonElement
  ).click();
  expect(rows()).toEqual(["/proj/README.md"]);
  expect(
    parent
      .querySelector('[aria-label="Changed files only"]')
      ?.getAttribute("aria-pressed"),
  ).toBe("true");

  row("/proj/README.md").dispatchEvent(
    new KeyboardEvent("keydown", { key: "F2", bubbles: true }),
  );
  row("/proj/README.md").dispatchEvent(
    new KeyboardEvent("keydown", { key: "Delete", bubbles: true }),
  );
  expect(events).toEqual([
    "rename:/proj/README.md:false",
    "delete:/proj/README.md:false",
  ]);
});
