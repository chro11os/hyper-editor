// File tree for an opened folder. Lists directories lazily through Rust.

import { fileIconName, type IconName, icon } from "./icons";
import type { Entry } from "./protocol";

export interface TreeOptions {
  listDir: (path: string) => Promise<Entry[]>;
  onOpen: (path: string) => void;
  onOpenFolder: () => void;
  onNewProject: () => void;
  /** `dir` is the folder to create in (the project root). */
  onNewFile: (dir: string) => void;
  onNewFolder: (dir: string) => void;
  onRename?: (path: string, isDir: boolean) => void;
  onDelete?: (path: string, isDir: boolean) => void;
}

/** Pixels per nesting level (spacing token 12) plus the base 8px padding. */
const INDENT = 12;
const PAD = 8;

function iconButton(
  label: string,
  name: IconName,
  onClick: () => void,
): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "tree-action";
  b.title = label;
  b.setAttribute("aria-label", label);
  b.append(icon(name, 15));
  b.addEventListener("click", onClick);
  return b;
}

function textButton(
  label: string,
  name: IconName,
  onClick: () => void,
): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "tree-open";
  b.append(icon(name, 14), label);
  b.addEventListener("click", onClick);
  return b;
}

const baseName = (path: string) =>
  path.split(/[\\/]/).filter(Boolean).pop() ?? path;

export class FileTree {
  root: string | null = null;
  private expanded = new Set<string>();
  private children = new Map<string, Entry[]>();
  private gitFiles = new Map<string, string>();
  private active: string | null = null;
  private changesOnly = false;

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

  /** Lists the root and every open folder again, e.g. after creating a file. */
  async refresh(): Promise<void> {
    if (!this.root) return;
    this.children.clear();
    // A folder deleted meanwhile lists as empty and no longer shows.
    await Promise.all([this.root, ...this.expanded].map((p) => this.load(p)));
    this.render();
  }

  /** Collapses every expanded folder. */
  collapseAll(): void {
    if (this.expanded.size === 0) return;
    this.expanded.clear();
    this.render();
  }

  /** Toggles showing only git-modified files and their enclosing folders. */
  toggleChangesOnly(): void {
    this.changesOnly = !this.changesOnly;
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

  /** Updates git status badges (`M`, `A`, `?`, ...) keyed by paths relative to `root`. */
  setGitStatus(files: Record<string, string>): void {
    this.gitFiles.clear();
    for (const [rel, badge] of Object.entries(files)) {
      this.gitFiles.set(rel.replace(/\\/g, "/"), badge);
    }
    if (this.root) this.render();
  }

  private relPath(fullPath: string): string {
    if (!this.root) return fullPath;
    const normRoot = this.root.replace(/\\/g, "/").replace(/\/+$/, "");
    const norm = fullPath.replace(/\\/g, "/");
    return norm.startsWith(`${normRoot}/`)
      ? norm.slice(normRoot.length + 1)
      : norm;
  }

  private folderHasChanges(relDir: string): boolean {
    const prefix = `${relDir}/`;
    for (const key of this.gitFiles.keys()) {
      if (key.startsWith(prefix)) return true;
    }
    return false;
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
    const o = this.opts;
    if (!this.root) {
      this.parent.replaceChildren(
        textButton("Open project", "openFolder", () => o.onOpenFolder()),
        textButton("New project", "newProject", () => o.onNewProject()),
      );
      return;
    }
    const root = this.root;
    const head = document.createElement("div");
    head.className = "tree-head";
    const name = document.createElement("span");
    name.className = "tree-title";
    name.textContent = baseName(root);
    name.title = root;
    const filterBtn = iconButton("Changed files only", "filter", () =>
      this.toggleChangesOnly(),
    );
    filterBtn.setAttribute("aria-pressed", String(this.changesOnly));
    head.append(
      name,
      filterBtn,
      iconButton("New file", "newFile", () => o.onNewFile(root)),
      iconButton("New folder", "newFolder", () => o.onNewFolder(root)),
      iconButton("Refresh", "refresh", () => void this.refresh()),
      iconButton("Collapse all", "collapseAll", () => this.collapseAll()),
    );
    const rows: HTMLElement[] = [head];
    this.addRows(this.root, 0, rows);
    if (this.changesOnly && rows.length === 1) {
      const empty = document.createElement("div");
      empty.className = "tree-empty";
      empty.textContent = "No changed files";
      rows.push(empty);
    }
    this.parent.replaceChildren(...rows);
  }

  private addRows(dir: string, depth: number, out: HTMLElement[]): void {
    for (const entry of this.children.get(dir) ?? []) {
      const rel = this.relPath(entry.path);
      const hasChanges = entry.isDir
        ? this.folderHasChanges(rel)
        : this.gitFiles.has(rel);
      if (this.changesOnly && !hasChanges) continue;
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
      if (entry.isDir) {
        chev.append(icon(open ? "chevronDown" : "chevronRight", 12));
      }
      const kind = document.createElement("span");
      kind.className = "tree-icon";
      kind.append(
        icon(
          entry.isDir
            ? open
              ? "openFolder"
              : "folder"
            : fileIconName(entry.name),
          14,
        ),
      );
      const name = document.createElement("span");
      name.className = "tree-name";
      name.textContent = entry.name;
      row.append(chev, kind, name);
      if (entry.isDir) {
        if (hasChanges) row.classList.add("has-changes");
        row.setAttribute("aria-expanded", String(open));
        row.addEventListener("click", () => void this.toggle(entry.path));
      } else {
        const badge = this.gitFiles.get(rel);
        if (badge) {
          row.classList.add("has-changes");
          const b = document.createElement("span");
          b.className = "tree-badge";
          b.textContent = badge;
          row.append(b);
        }
        row.addEventListener("click", () => this.opts.onOpen(entry.path));
      }
      row.addEventListener("keydown", (e) => {
        if (e.key === "F2") {
          e.preventDefault();
          this.opts.onRename?.(entry.path, entry.isDir);
        } else if (e.key === "Delete") {
          e.preventDefault();
          this.opts.onDelete?.(entry.path, entry.isDir);
        }
      });
      out.push(row);
      if (entry.isDir && open) this.addRows(entry.path, depth + 1, out);
    }
  }
}
