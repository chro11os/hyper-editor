// Lightweight side-by-side split pane for viewing a second open tab (or a second
// scroll position in the same tab) next to the active editor.

import { icon } from "./icons";
import type { Line, TabInfo } from "./protocol";

export interface SplitOptions {
  loadLines: (tabId: number, start: number, end: number) => Promise<Line[]>;
  onSwitchMain: (tabId: number) => void;
  onClose: () => void;
}

const MAX_LINES = 2000;

function renderLine(line: Line): HTMLElement {
  const code = document.createElement("span");
  code.className = "split-text";
  if (line.spans.length === 0) {
    code.textContent = line.text || " ";
    return code;
  }
  const chars = [...line.text];
  let at = 0;
  for (const [from, to, cls] of line.spans) {
    if (from > at) code.append(chars.slice(at, from).join(""));
    const span = document.createElement("span");
    span.className = `tok-${cls}`;
    span.textContent = chars.slice(from, to).join("");
    code.append(span);
    at = to;
  }
  if (at < chars.length) code.append(chars.slice(at).join(""));
  return code;
}

export class SplitPane {
  private el: HTMLElement;
  private select: HTMLSelectElement;
  private body: HTMLElement;
  private tabId: number | null = null;
  private tabs: TabInfo[] = [];

  constructor(
    parent: HTMLElement,
    private opts: SplitOptions,
  ) {
    this.el = document.createElement("section");
    this.el.className = "split-pane";
    this.el.setAttribute("aria-label", "Split editor");
    this.el.hidden = true;

    const head = document.createElement("div");
    head.className = "split-head";

    this.select = document.createElement("select");
    this.select.className = "split-select";
    this.select.setAttribute("aria-label", "Split pane file");
    this.select.addEventListener("change", () => {
      const id = Number(this.select.value);
      if (!Number.isNaN(id)) {
        this.tabId = id;
        void this.refresh();
      }
    });

    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "split-close";
    closeBtn.title = "Close split";
    closeBtn.setAttribute("aria-label", "Close split");
    closeBtn.append(icon("close", 12));
    closeBtn.addEventListener("click", () => this.hide());

    head.append(this.select, closeBtn);

    this.body = document.createElement("div");
    this.body.className = "split-body";

    this.el.append(head, this.body);
    parent.append(this.el);
  }

  get open(): boolean {
    return !this.el.hidden;
  }

  toggle(tabs: TabInfo[], activeId: number): void {
    if (this.open) {
      this.hide();
      return;
    }
    this.tabs = tabs;
    const other = tabs.find((t) => t.id !== activeId);
    this.tabId = other?.id ?? activeId;
    this.el.hidden = false;
    this.renderSelect();
    void this.refresh();
  }

  hide(): void {
    if (!this.open) return;
    this.el.hidden = true;
    this.tabId = null;
    this.opts.onClose();
  }

  sync(tabs: TabInfo[], activeId: number): void {
    this.tabs = tabs;
    if (!this.open) return;
    if (this.tabId === null || !tabs.some((t) => t.id === this.tabId)) {
      const other = tabs.find((t) => t.id !== activeId);
      this.tabId = other?.id ?? activeId;
    }
    this.renderSelect();
    void this.refresh();
  }

  private renderSelect(): void {
    this.select.replaceChildren(
      ...this.tabs.map((t) => {
        const opt = document.createElement("option");
        opt.value = String(t.id);
        opt.textContent = t.dirty ? `● ${t.fileName}` : t.fileName;
        opt.selected = t.id === this.tabId;
        return opt;
      }),
    );
  }

  async refresh(): Promise<void> {
    if (!this.open || this.tabId === null) return;
    const id = this.tabId;
    const lines = await this.opts.loadLines(id, 0, MAX_LINES);
    if (!this.open || this.tabId !== id) return;
    const rows = lines.map((line, i) => {
      const row = document.createElement("div");
      row.className = "split-row";
      const ln = document.createElement("span");
      ln.className = "split-ln";
      ln.textContent = String(i + 1);
      row.append(ln, renderLine(line));
      row.addEventListener("dblclick", () => this.opts.onSwitchMain(id));
      return row;
    });
    this.body.replaceChildren(...rows);
  }
}
