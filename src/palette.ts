// Project-wide search palette (CapsLock twice, or Ctrl/Cmd+Shift+F).
// Searches file names and contents through Rust; Enter opens the result.

import { fileIconName, icon } from "./icons";
import type { CodeSymbol, Hit } from "./protocol";

export interface PaletteCommand {
  id: string;
  label: string;
  shortcut?: string;
  run: () => void;
}

export interface PaletteOptions {
  /** `null` means no project is open. */
  search: (query: string) => Promise<Hit[] | null>;
  onPick: (hit: Hit) => void;
  onGoToLine?: (line: number, col: number) => void;
  onClose: () => void;
  commands?: PaletteCommand[];
  getRecent?: () => Hit[];
  getSymbols?: () => Promise<CodeSymbol[]>;
  debounceMs?: number;
}

const el = <K extends keyof HTMLElementTagNameMap>(
  tag: K,
  cls: string,
  parent?: HTMLElement,
  text?: string,
) => {
  const e = document.createElement(tag);
  e.className = cls;
  if (text !== undefined) e.textContent = text;
  parent?.append(e);
  return e;
};

export class SearchPalette {
  isOpen = false;
  private box: HTMLElement;
  private input: HTMLInputElement;
  private list: HTMLElement;
  private hits: Hit[] = [];
  private matchedCommands: PaletteCommand[] = [];
  private matchedSymbols: CodeSymbol[] = [];
  private goTo: { line: number; col: number } | null = null;
  private selected = 0;
  private seq = 0;
  private timer = 0;

  constructor(
    parent: HTMLElement,
    private opts: PaletteOptions,
  ) {
    this.box = el("div", "palette", parent);
    this.box.hidden = true;
    const inputWrap = el("div", "palette-input-wrap", this.box);
    inputWrap.append(icon("search", 14));
    this.input = el("input", "palette-input", inputWrap);
    this.input.type = "text";
    this.input.placeholder = "Search files, text, :line, @symbol, or >command";
    this.input.setAttribute("aria-label", "Search project");
    this.list = el("div", "palette-list", this.box);
    this.list.setAttribute("role", "listbox");

    this.input.addEventListener("input", () => {
      window.clearTimeout(this.timer);
      this.timer = window.setTimeout(
        () => void this.run(),
        opts.debounceMs ?? 120,
      );
    });
    this.input.addEventListener("keydown", (e) => {
      if (e.key === "Escape") this.hide();
      else if (e.key === "ArrowDown") this.select(this.selected + 1);
      else if (e.key === "ArrowUp") this.select(this.selected - 1);
      else if (e.key === "Enter") {
        if (this.goTo) this.jump(this.goTo);
        else if (this.matchedCommands.length)
          this.exec(this.matchedCommands[this.selected]);
        else if (this.matchedSymbols.length) {
          const sym = this.matchedSymbols[this.selected];
          if (sym) this.jump({ line: sym.line, col: sym.col });
        } else this.pick(this.hits[this.selected]);
      } else return;
      e.preventDefault();
    });
    // Clicking outside the box closes it.
    this.input.addEventListener("blur", (e) => {
      if (!this.box.contains(e.relatedTarget as Node | null)) this.hide();
    });
  }

  show(initial?: string): void {
    this.box.hidden = false;
    this.isOpen = true;
    this.input.focus();
    if (initial !== undefined) {
      this.input.value = initial;
      this.input.setSelectionRange(initial.length, initial.length);
      void this.run();
    } else {
      this.input.select();
      if (!this.input.value.trim()) this.showRecent();
    }
  }

  hide(): void {
    if (!this.isOpen) return;
    window.clearTimeout(this.timer);
    this.seq++;
    this.box.hidden = true;
    this.isOpen = false;
    this.opts.onClose();
  }

  private async run(): Promise<void> {
    const mine = ++this.seq;
    const query = this.input.value;
    const trimmed = query.trim();
    if (trimmed.startsWith(">")) {
      this.hits = [];
      this.matchedSymbols = [];
      this.goTo = null;
      const needle = trimmed.slice(1).trim().toLowerCase();
      this.matchedCommands = (this.opts.commands ?? []).filter((c) =>
        c.label.toLowerCase().includes(needle),
      );
      this.selected = 0;
      this.renderCommands();
      return;
    }
    this.matchedCommands = [];
    if (trimmed.startsWith("@")) {
      this.hits = [];
      this.goTo = null;
      const needle = trimmed.slice(1).trim().toLowerCase();
      const all = (await this.opts.getSymbols?.()) ?? [];
      if (mine !== this.seq) return;
      this.matchedSymbols = all.filter((s) =>
        s.name.toLowerCase().includes(needle),
      );
      this.selected = 0;
      this.renderSymbols();
      return;
    }
    this.matchedSymbols = [];
    if (trimmed.startsWith(":")) {
      this.hits = [];
      this.selected = 0;
      const m = /^:(\d+)(?::(\d+))?$/.exec(trimmed);
      if (m) {
        const line = Math.max(0, Number(m[1]) - 1);
        const col = m[2] ? Math.max(0, Number(m[2]) - 1) : 0;
        this.goTo = { line, col };
        const label = m[2]
          ? `Go to line ${line + 1}, col ${col + 1}`
          : `Go to line ${line + 1}`;
        const item = el("button", "palette-item selected");
        item.type = "button";
        item.tabIndex = -1;
        item.setAttribute("role", "option");
        item.append(icon("arrowRight", 13));
        el("span", "palette-path", item, label);
        item.addEventListener("mousedown", (e) => e.preventDefault());
        item.addEventListener("click", () => this.jump({ line, col }));
        this.list.replaceChildren(item);
      } else {
        this.goTo = null;
        this.list.replaceChildren(
          el(
            "div",
            "palette-empty",
            undefined,
            "Type a line number (e.g. :42 or :42:10)",
          ),
        );
      }
      return;
    }
    this.goTo = null;
    if (!trimmed) {
      this.showRecent();
      return;
    }
    const hits = await this.opts.search(query);
    if (mine !== this.seq) return; // a newer query was typed meanwhile
    this.hits = hits ?? [];
    this.selected = 0;
    this.render(hits === null ? "Open a project to search it" : "No matches");
  }

  private showRecent(): void {
    this.matchedCommands = [];
    this.goTo = null;
    this.hits = this.opts.getRecent?.() ?? [];
    this.selected = 0;
    this.render("");
  }

  private render(emptyText: string): void {
    if (!this.hits.length) {
      const empty = this.input.value.trim()
        ? [el("div", "palette-empty", undefined, emptyText)]
        : [];
      this.list.replaceChildren(...empty);
      return;
    }
    this.list.replaceChildren(
      ...this.hits.map((hit, i) => {
        const item = el("button", "palette-item");
        item.type = "button";
        item.tabIndex = -1;
        item.setAttribute("role", "option");
        item.classList.toggle("selected", i === this.selected);
        const where =
          hit.line === null ? hit.rel : `${hit.rel}:${hit.line + 1}`;
        const fileName = hit.rel.split("/").pop() ?? hit.rel;
        item.append(
          icon(hit.line === null ? fileIconName(fileName) : "search", 13),
        );
        el("span", "palette-path", item, where);
        if (hit.text) el("span", "palette-text", item, hit.text);
        item.addEventListener("mousedown", (e) => e.preventDefault());
        item.addEventListener("click", () => this.pick(hit));
        return item;
      }),
    );
  }

  private renderCommands(): void {
    if (!this.matchedCommands.length) {
      this.list.replaceChildren(
        el("div", "palette-empty", undefined, "No matching commands"),
      );
      return;
    }
    this.list.replaceChildren(
      ...this.matchedCommands.map((cmd, i) => {
        const item = el("button", "palette-item");
        item.type = "button";
        item.tabIndex = -1;
        item.setAttribute("role", "option");
        item.classList.toggle("selected", i === this.selected);
        item.append(icon("arrowRight", 13));
        el("span", "palette-path", item, cmd.label);
        if (cmd.shortcut) el("span", "palette-shortcut", item, cmd.shortcut);
        item.addEventListener("mousedown", (e) => e.preventDefault());
        item.addEventListener("click", () => this.exec(cmd));
        return item;
      }),
    );
  }

  private renderSymbols(): void {
    if (!this.matchedSymbols.length) {
      this.list.replaceChildren(
        el("div", "palette-empty", undefined, "No symbols"),
      );
      return;
    }
    this.list.replaceChildren(
      ...this.matchedSymbols.map((sym, i) => {
        const item = el("button", "palette-item");
        item.type = "button";
        item.tabIndex = -1;
        item.setAttribute("role", "option");
        item.classList.toggle("selected", i === this.selected);
        item.append(icon("fileCode", 13));
        el("span", "palette-path", item, sym.name);
        el("span", "palette-shortcut", item, `${sym.kind} :${sym.line + 1}`);
        item.addEventListener("mousedown", (e) => e.preventDefault());
        item.addEventListener("click", () =>
          this.jump({ line: sym.line, col: sym.col }),
        );
        return item;
      }),
    );
  }

  private select(i: number): void {
    const len =
      this.matchedCommands.length ||
      this.matchedSymbols.length ||
      this.hits.length;
    if (!len) return;
    this.selected = Math.max(0, Math.min(i, len - 1));
    const items = this.list.children;
    for (let j = 0; j < items.length; j++)
      items[j].classList.toggle("selected", j === this.selected);
    items[this.selected]?.scrollIntoView?.({ block: "nearest" });
  }

  private exec(cmd: PaletteCommand | undefined): void {
    if (!cmd) return;
    this.hide();
    cmd.run();
  }

  private pick(hit: Hit | undefined): void {
    if (!hit) return;
    this.hide();
    this.opts.onPick(hit);
  }

  private jump(target: { line: number; col: number }): void {
    this.hide();
    this.opts.onGoToLine?.(target.line, target.col);
  }
}
