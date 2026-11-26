// File tree for an opened folder. Lists directories lazily through Rust.

import type { Entry } from "./protocol";

export interface TreeOptions {
  listDir: (path: string) => Promise<Entry[]>;
  onOpen: (path: string) => void;
  onOpenFolder: () => void;
}

/** Pixels per nesting level (spacing token 12) plus the base 8px padding. */
const INDENT = 12;
const PAD = 8;

const baseName = (path: string) =>
  path.split(/[\\/]/).filter(Boolean).pop() ?? path;

export class FileTree {
  root: string | null = null;
  private expanded = new Set<string>();
  private children = new Map<string, Entry[]>();
  private active: string | null = null;

  constructor(
    private parent: HTMLElement,
    private opts: TreeOptions,
  ) {
    this.render();
  }

  async setRoot(path: string): Promise<void> {
    this.root = path;
    this.expanded.clear();
    this.children.clear();
    await this.load(path);
    this.render();
  }

  /** Expands or collapses a folder. */
  async toggle(path: string): Promise<void> {
    if (this.expanded.has(path)) {
      this.expanded.delete(path);
    } else {
      await this.load(path);
      this.expanded.add(path);
    }
    this.render();
  }

  /** Highlights the file shown in the editor. */
  setActive(path: string | null): void {
    this.active = path;
    for (const row of this.parent.querySelectorAll<HTMLElement>(".tree-row")) {
      row.classList.toggle("active", row.dataset.path === path);
    }
  }

  private async load(path: string): Promise<void> {
    if (this.children.has(path)) return;
    try {
      this.children.set(path, await this.opts.listDir(path));
    } catch {
      // Unreadable folder (permissions, deleted): show it as empty.
      this.children.set(path, []);
    }
  }

  private render(): void {
    if (!this.root) {
      const open = document.createElement("button");
      open.type = "button";
      open.className = "tree-open";
      open.textContent = "Open folder";
      open.addEventListener("click", () => this.opts.onOpenFolder());
      this.parent.replaceChildren(open);
      return;
    }
    const head = document.createElement("div");
    head.className = "tree-head";
    head.textContent = baseName(this.root);
    head.title = this.root;
    const rows: HTMLElement[] = [head];
    this.addRows(this.root, 0, rows);
    this.parent.replaceChildren(...rows);
  }

  private addRows(dir: string, depth: number, out: HTMLElement[]): void {
    for (const entry of this.children.get(dir) ?? []) {
      const row = document.createElement("button");
      row.type = "button";
      row.className =
        entry.path === this.active ? "tree-row active" : "tree-row";
      row.dataset.path = entry.path;
      row.title = entry.path;
      row.style.paddingLeft = `${PAD + depth * INDENT}px`;
      const open = this.expanded.has(entry.path);
      const chev = document.createElement("span");
      chev.className = "chev";
      chev.textContent = entry.isDir ? (open ? "▾" : "▸") : "";
      const name = document.createElement("span");
      name.className = "tree-name";
      name.textContent = entry.name;
      row.append(chev, name);
      if (entry.isDir) {
        row.setAttribute("aria-expanded", String(open));
        row.addEventListener("click", () => void this.toggle(entry.path));
      } else {
        row.addEventListener("click", () => this.opts.onOpen(entry.path));
      }
      out.push(row);
      if (entry.isDir && open) this.addRows(entry.path, depth + 1, out);
    }
  }
}
