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
let tree: FileTree;

beforeEach(() => {
  document.body.innerHTML = "";
  parent = document.createElement("div");
  document.body.append(parent);
  listed = [];
  opened = [];
  folderPrompts = 0;
  tree = new FileTree(parent, {
    listDir: async (p) => {
      listed.push(p);
      return fs[p] ?? [];
    },
    onOpen: (p) => opened.push(p),
    onOpenFolder: () => folderPrompts++,
  });
});

const rows = () =>
  [...parent.querySelectorAll(".tree-row")].map(
    (r) => (r as HTMLElement).dataset.path,
  );
const row = (path: string) =>
  parent.querySelector(`[data-path="${path}"]`) as HTMLElement;

test("without a folder it offers to open one", () => {
  const button = parent.querySelector(".tree-open") as HTMLButtonElement;
  expect(button.textContent).toBe("Open folder");
  button.click();
  expect(folderPrompts).toBe(1);
});

test("setRoot lists the top level only", async () => {
  await tree.setRoot("/proj");
  expect(listed).toEqual(["/proj"]);
  expect(rows()).toEqual(["/proj/src", "/proj/README.md"]);
  expect(parent.querySelector(".tree-head")?.textContent).toBe("proj");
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
  });
  await t.setRoot("C:\\p");
  expect(parent.querySelector(".tree-head")?.textContent).toContain("p");
});
