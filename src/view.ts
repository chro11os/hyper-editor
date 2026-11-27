// The editor window's DOM. Renders ViewState from Rust and forwards input.
// Holds no document text except the rows currently on screen.

import { icon } from "./icons";
import { keyToAction } from "./keys";
import type {
  Action,
  Backend,
  Command,
  Diagnostic,
  DiffKind,
  Line,
  LineDiff,
  Pos,
  ViewState,
} from "./protocol";
import {
  colFromVisual,
  contentHeight,
  fromPixel,
  gutterWidth,
  type Metrics,
  selectionSpans,
  TAB_SIZE,
  TEXT_PAD,
  toPixel,
  visibleRange,
  visualCol,
} from "./viewport";

export interface ViewOptions {
  /** Measured from the code font when omitted. Tests pass fixed values. */
  metrics?: Metrics;
  mac?: boolean;
  onTitle?: (title: string) => void;
  onCommand?: (cmd: Command) => void;
  /** Called after every draw, e.g. so the find bar can show its count. */
  onState?: (state: ViewState) => void;
  /** Where the status bar goes. Defaults to `root`. */
  statusRoot?: HTMLElement;
}

export function windowTitle(fileName: string, dirty: boolean): string {
  return `${dirty ? "● " : ""}${fileName} — hyper`;
}

const COMMAND_TYPES: Record<Command["type"], true> = {
  copy: true,
  cut: true,
  save: true,
  saveAs: true,
  open: true,
  openFolder: true,
  newTab: true,
  closeTab: true,
  switchTab: true,
  nextTab: true,
  prevTab: true,
  toggleSidebar: true,
  toggleSplit: true,
  findBar: true,
  openSettings: true,
  globalSearch: true,
  commandPalette: true,
  goToSymbol: true,
  goToDefinition: true,
  toggleTerminal: true,
  toggleClaude: true,
  sendToClaude: true,
  agentBar: true,
  reloadFile: true,
  zoom: true,
};
const COMMANDS = new Set<string>(Object.keys(COMMAND_TYPES));
export const isCommand = (a: Action | Command): a is Command =>
  COMMANDS.has(a.type);

/** Fills a row with plain text and `<span class="tok-…">` runs. Spans are in char columns. */
function fillRow(row: HTMLElement, line: Line): void {
  if (line.spans.length === 0) {
    row.textContent = line.text;
    return;
  }
  const chars = Array.from(line.text);
  let pos = 0;
  for (const [from, to, cls] of line.spans) {
    if (from > pos) row.append(chars.slice(pos, from).join(""));
    row.append(
      el("span", `tok-${cls}`, undefined, chars.slice(from, to).join("")),
    );
    pos = to;
  }
  if (pos < chars.length) row.append(chars.slice(pos).join(""));
}

const WORD_CHAR = /[A-Za-z0-9_]/;

function findWordRanges(line: string, word: string): [number, number][] {
  if (!word || line.length < word.length) return [];
  const out: [number, number][] = [];
  let idx = 0;
  while (true) {
    const at = line.indexOf(word, idx);
    if (at === -1) break;
    const end = at + word.length;
    const beforeOk = at === 0 || !WORD_CHAR.test(line[at - 1]);
    const afterOk = end === line.length || !WORD_CHAR.test(line[end]);
    if (beforeOk && afterOk) out.push([at, end]);
    idx = end;
  }
  return out;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  parent?: HTMLElement,
  text?: string,
): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  e.className = className;
  if (text !== undefined) e.textContent = text;
  parent?.append(e);
  return e;
}

export class EditorView {
  state: ViewState | null = null;

  private m: Metrics;
  private tabWidth = TAB_SIZE;
  private width = 0;
  private height = 0;
  private scrollTop = 0;
  private scrollLeft = 0;
  /** Only the lines on screen (plus overscan), keyed by document generation + version. */
  private cache = { key: "", start: 0, lines: [] as Line[] };
  /** Scroll position per tab id, restored when switching back. */
  private scrolls = new Map<number, { top: number; left: number }>();
  /** Widest line seen in this document, so horizontal scroll width doesn't shrink while scrolling. */
  private maxCols = 0;
  private generation = -1;
  private queue: Promise<void> = Promise.resolve();
  private title = "";
  private gutterPx = 0;
  private composing = false;
  private dragging = false;
  private pendingDrag: MouseEvent | null = null;
  private scrollFrame = 0;
  private typingTimer = 0;
  private scrollingTimer = 0;

  /** Empty container the find bar mounts into, between the tabs and the text. */
  readonly findSlot: HTMLElement;
  /** Flex row holding the main editor and an optional side-by-side split pane. */
  readonly editorSplit: HTMLElement;
  private tabbar: HTMLElement;
  private gutter: HTMLElement;
  private gutterRows: HTMLElement;
  private sticky: HTMLElement;
  private stickyKey = "";
  private scroller: HTMLElement;
  private content: HTMLElement;
  private currentLine: HTMLElement;
  private brackets: HTMLElement;
  private wordHls: HTMLElement;
  private matches: HTMLElement;
  private diagsEl: HTMLElement;
  private selection: HTMLElement;
  private cursor: HTMLElement;
  private extraCursors: HTMLElement;
  private rows: HTMLElement;
  private input: HTMLTextAreaElement;
  private stFile: HTMLElement;
  private stModified: HTMLElement;
  private stReload: HTMLElement;
  private stBranch: HTMLElement;
  private stDiag: HTMLElement;
  private stPos: HTMLElement;
  private diffs = new Map<number, DiffKind>();
  private diffsRev = 0;
  private diagnostics: Diagnostic[] = [];
  private paintedRowsKey = "";
  private paintedGutterKey = "";
  private paintedTabsKey = "";
  private currentLnEl: HTMLElement | null = null;
  private stIndent: HTMLElement;
  private stEol: HTMLElement;
  private stLang: HTMLElement;

  constructor(
    root: HTMLElement,
    private backend: Backend,
    private opts: ViewOptions,
  ) {
    this.tabbar = el("div", "tabbar", root);
    this.tabbar.setAttribute("role", "tablist");
    this.tabbar.addEventListener("dblclick", (e) => {
      if (e.target === this.tabbar) this.opts.onCommand?.({ type: "newTab" });
    });
    this.findSlot = el("div", "find-slot", root);
    this.editorSplit = el("div", "editor-split", root);

    const editor = el("div", "editor", this.editorSplit);
    this.gutter = el("div", "gutter", editor);
    this.gutterRows = el("div", "gutter-rows", this.gutter);
    this.sticky = el("div", "sticky-scroll", editor);
    this.sticky.hidden = true;
    this.scroller = el("div", "scroller", editor);
    this.content = el("div", "content", this.scroller);
    // Layers under the text, in paint order.
    this.currentLine = el("div", "current-line", this.content);
    this.brackets = el("div", "brackets", this.content);
    this.wordHls = el("div", "word-hls", this.content);
    this.matches = el("div", "matches", this.content);
    this.diagsEl = el("div", "diagnostics", this.content);
    this.selection = el("div", "selection", this.content);
    this.cursor = el("div", "cursor", this.content);
    this.extraCursors = el("div", "extra-cursors", this.content);
    this.rows = el("div", "rows", this.content);
    this.input = el("textarea", "input", this.content);
    this.input.setAttribute("aria-label", "Editor");
    this.input.autocomplete = "off";
    this.input.spellcheck = false;
    this.input.setAttribute("autocorrect", "off");
    this.input.setAttribute("autocapitalize", "off");

    const status = el("div", "statusbar", opts.statusRoot ?? root);
    this.stFile = el("span", "st-file", status);
    this.stModified = el("span", "st-modified", status);
    this.stReload = el("span", "st-action st-reload", status);
    this.stReload.title = "File changed on disk — click to reload";
    this.stReload.addEventListener("click", () =>
      this.opts.onCommand?.({ type: "reloadFile" }),
    );
    this.stBranch = el("span", "st-branch", status);
    this.stDiag = el("span", "st-diag", status);
    const stTerm = el("span", "st-action st-term", status, "Terminal");
    stTerm.title = "Toggle terminal";
    stTerm.addEventListener("click", () =>
      this.opts.onCommand?.({ type: "toggleTerminal" }),
    );
    const stClaude = el("span", "st-action st-claude", status, "Claude");
    stClaude.title = "Open Claude";
    stClaude.addEventListener("click", () =>
      this.opts.onCommand?.({ type: "toggleClaude" }),
    );
    el("span", "st-spacer", status);
    this.stPos = el("span", "st-pos", status);
    this.stLang = el("span", "st-lang", status);
    this.stIndent = el("span", "st-indent", status);
    this.stEol = el("span", "st-eol", status);
    this.stEol.title = "Switch line ending (LF / CRLF)";
    this.stEol.addEventListener("click", () => {
      void this.dispatch({ type: "toggleLineEnding" });
    });
    el("span", "st-enc", status, "UTF-8");

    this.m = opts.metrics ?? this.measure();
    this.listen();
  }

  /** Fetch state from Rust and draw. */
  refresh(): Promise<void> {
    return this.apply(() => this.backend.state());
  }

  /** Send one action to Rust, then draw the result. Actions run in order. */
  dispatch(action: Action): Promise<void> {
    this.cursor.classList.add("typing");
    window.clearTimeout(this.typingTimer);
    this.typingTimer = window.setTimeout(
      () => this.cursor.classList.remove("typing"),
      500,
    );
    return this.apply(() => this.backend.edit(action));
  }

  /** Run a backend call (open, save, ...) in the action queue and draw its result. */
  apply(call: () => Promise<ViewState>): Promise<void> {
    return this.enqueue(async () => {
      this.state = await call();
      await this.draw(true);
    });
  }

  setViewportSize(width: number, height: number): Promise<void> {
    return this.enqueue(() => {
      this.width = width;
      this.height = height;
      return this.draw(false);
    });
  }

  setMetrics(metrics: Metrics): Promise<void> {
    return this.enqueue(() => {
      this.m = metrics;
      this.gutterPx = 0;
      return this.draw(false);
    });
  }

  /** Tab width from settings: what Tab inserts and how wide a tab char draws. */
  setTabWidth(width: number): Promise<void> {
    return this.enqueue(() => {
      this.tabWidth = width;
      return this.draw(false);
    });
  }

  /** Measure the code font again, e.g. after web fonts finish loading. */
  remeasure(): Promise<void> {
    return this.setMetrics(this.measure());
  }

  scrollTo(top: number): Promise<void> {
    return this.enqueue(() => {
      this.setScroll(top, this.scrollLeft);
      return this.draw(false);
    });
  }

  focus(): void {
    this.input.focus({ preventScroll: true });
  }

  /** Updates the git branch shown in the status bar. */
  setBranch(branch: string | null): void {
    this.stBranch.textContent = branch ?? "";
  }

  /** Updates per-line git diff markers rendered on the gutter. */
  setDiffs(diffs: LineDiff[]): void {
    this.diffs.clear();
    for (const d of diffs) this.diffs.set(d.line, d.kind);
    this.diffsRev++;
    if (this.state) this.paintGutter(this.state);
  }

  /** Updates LSP diagnostics rendered as underlines and counted in the status bar. */
  setDiagnostics(items: Diagnostic[]): void {
    this.diagnostics = items;
    const errors = items.filter((d) => d.severity === 1).length;
    const warns = items.filter((d) => d.severity === 2).length;
    const parts: string[] = [];
    if (errors) parts.push(`${errors}E`);
    if (warns) parts.push(`${warns}W`);
    this.stDiag.textContent = parts.join(" ");
    this.stDiag.classList.toggle("has-errors", errors > 0);
    if (this.state) this.paintDiagnostics();
  }

  getDiagnostics(): Diagnostic[] {
    return this.diagnostics;
  }

  nextDiagnostic(): Diagnostic | null {
    if (this.diagnostics.length === 0 || !this.state) return null;
    const sorted = [...this.diagnostics].sort(
      (a, b) => a.line - b.line || a.startCol - b.startCol,
    );
    const cur = this.state.head;
    return (
      sorted.find(
        (d) =>
          d.line > cur.line || (d.line === cur.line && d.startCol > cur.col),
      ) ?? sorted[0]
    );
  }

  /** Returns the next (or previous) changed line number relative to the cursor, wrapping around. */
  nextDiffLine(backwards: boolean): number | null {
    if (this.diffs.size === 0 || !this.state) return null;
    const lines = [...this.diffs.keys()].sort((a, b) => a - b);
    const cur = this.state.head.line;
    if (backwards) {
      for (let i = lines.length - 1; i >= 0; i--) {
        if (lines[i] < cur) return lines[i];
      }
      return lines[lines.length - 1];
    }
    for (const l of lines) {
      if (l > cur) return l;
    }
    return lines[0];
  }

  // --- internals ---

  private enqueue(fn: () => Promise<void>): Promise<void> {
    this.queue = this.queue
      .then(fn)
      .catch((err) => console.error("hyper:", err));
    return this.queue;
  }

  private measure(): Metrics {
    const probe = el("div", "row measure", this.content, "M".repeat(100));
    const r = probe.getBoundingClientRect();
    probe.remove();
    // Fallbacks only matter without layout (tests): 13px mono at line-height 1.5.
    return { charWidth: r.width / 100 || 7.8, rowHeight: r.height || 19.5 };
  }

  private listen(): void {
    const mac = this.opts.mac ?? false;

    this.scroller.addEventListener("scroll", () => {
      this.scrollTop = this.scroller.scrollTop;
      this.scrollLeft = this.scroller.scrollLeft;
      this.gutterRows.style.transform = `translateY(${-this.scrollTop}px)`;
      this.scroller.classList.add("scrolling");
      window.clearTimeout(this.scrollingTimer);
      this.scrollingTimer = window.setTimeout(
        () => this.scroller.classList.remove("scrolling"),
        800,
      );
      if (!this.scrollFrame) {
        this.scrollFrame = requestAnimationFrame(() => {
          this.scrollFrame = 0;
          this.enqueue(() => this.draw(false));
        });
      }
    });

    this.input.addEventListener("keydown", (e) => {
      if (e.isComposing || this.composing) return;
      const pageLines =
        this.height > 0
          ? Math.max(1, Math.floor(this.height / this.m.rowHeight))
          : 20;
      const action = keyToAction(e, mac, this.tabWidth, pageLines);
      if (!action) return;
      e.preventDefault();
      if (isCommand(action)) this.opts.onCommand?.(action);
      else this.dispatch(action);
    });

    // Typing and paste land in the textarea; forward and clear it.
    this.input.addEventListener("input", (e) => {
      if (this.composing || (e as InputEvent).isComposing) return;
      this.flushInput();
    });
    this.input.addEventListener("compositionstart", () => {
      this.composing = true;
      this.input.classList.add("composing");
    });
    this.input.addEventListener("compositionupdate", (e) => {
      // Wide enough for CJK while composing; the textarea shows the pending text.
      this.input.style.width = `${([...e.data].length * 2 + 1) * this.m.charWidth}px`;
    });
    this.input.addEventListener("compositionend", () => {
      this.composing = false;
      this.input.classList.remove("composing");
      this.input.style.width = "";
      this.flushInput();
    });

    this.content.addEventListener("mousedown", (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      this.focus();
      if (e.altKey) {
        const pos = this.posFromMouse(e);
        if (pos) void this.dispatch({ type: "addCursor", ...pos });
      } else if (e.detail === 2) {
        const pos = this.posFromMouse(e);
        if (pos) void this.dispatch({ type: "selectWord", ...pos });
      } else if (e.detail >= 3) {
        const pos = this.posFromMouse(e);
        if (pos) void this.dispatch({ type: "selectLine", line: pos.line });
      } else {
        this.dragging = true;
        this.clickAt(e, e.shiftKey);
      }
    });
    window.addEventListener("mousemove", (e) => {
      if (!this.dragging) return;
      if (!this.pendingDrag) {
        requestAnimationFrame(() => {
          if (this.pendingDrag) this.clickAt(this.pendingDrag, true);
          this.pendingDrag = null;
        });
      }
      this.pendingDrag = e;
    });
    window.addEventListener("mouseup", () => {
      this.dragging = false;
    });
  }

  private flushInput(): void {
    const text = this.input.value;
    this.input.value = "";
    if (!text) return;
    if (
      text.length === 1 &&
      (text === "(" ||
        text === ")" ||
        text === "[" ||
        text === "]" ||
        text === "{" ||
        text === "}" ||
        text === '"' ||
        text === "'" ||
        text === "`")
    ) {
      this.dispatch({ type: "typeChar", ch: text });
    } else {
      this.dispatch({ type: "insert", text });
    }
  }

  private posFromMouse(e: MouseEvent): { line: number; col: number } | null {
    if (!this.state) return null;
    const r = this.content.getBoundingClientRect();
    const { line, vcol } = fromPixel(
      e.clientX - r.left,
      e.clientY - r.top,
      this.m,
      this.state.lineCount,
    );
    const col = colFromVisual(this.lineText(line) ?? "", vcol, this.tabWidth);
    return { line, col };
  }

  private clickAt(e: MouseEvent, extend: boolean): void {
    const pos = this.posFromMouse(e);
    if (pos) void this.dispatch({ type: "click", ...pos, extend });
  }

  private lineText(line: number): string | undefined {
    const i = line - this.cache.start;
    return i >= 0 && i < this.cache.lines.length
      ? this.cache.lines[i].text
      : undefined;
  }

  private headVcol(s: ViewState): number {
    const text = this.lineText(s.head.line);
    return text === undefined
      ? s.head.col
      : visualCol(text, s.head.col, this.tabWidth);
  }

  private setScroll(top: number, left: number): void {
    this.scrollTop = top;
    this.scrollLeft = left;
    this.scroller.scrollTop = top;
    this.scroller.scrollLeft = left;
    this.gutterRows.style.transform = `translateY(${-top}px)`;
  }

  private sizeContent(s: ViewState): void {
    const { rowHeight: rh, charWidth: cw } = this.m;
    this.content.style.height = `${contentHeight(s.lineCount, rh, this.height)}px`;
    this.content.style.width = `${TEXT_PAD * 2 + (this.maxCols + 1) * cw}px`;
  }

  /** Scroll just enough to show the cursor. */
  private reveal(s: ViewState): void {
    if (this.height <= 0 || this.width <= 0) return;
    const { rowHeight: rh, charWidth: cw } = this.m;
    this.sizeContent(s);
    const y = s.head.line * rh;
    let top = this.scrollTop;
    if (y < top) top = y;
    else if (y + rh > top + this.height) top = y + rh - this.height;

    const x = toPixel(0, this.headVcol(s), this.m).x;
    const textWidth = this.width - this.gutterPx;
    let left = this.scrollLeft;
    if (x - TEXT_PAD < left) left = Math.max(0, x - TEXT_PAD);
    else if (x + cw > left + textWidth) left = x + cw - textWidth;

    if (top !== this.scrollTop || left !== this.scrollLeft)
      this.setScroll(top, left);
  }

  private async draw(reveal: boolean): Promise<void> {
    const s = this.state;
    if (!s) return;
    if (s.generation !== this.generation) {
      // Another tab: park this one's scroll position and restore the other's.
      // No reveal here, so a tab comes back exactly where it was left.
      if (this.generation >= 0)
        this.scrolls.set(this.generation, {
          top: this.scrollTop,
          left: this.scrollLeft,
        });
      const saved = this.scrolls.get(s.generation) ?? { top: 0, left: 0 };
      this.generation = s.generation;
      this.maxCols = 0;
      this.sizeContent(s);
      this.setScroll(saved.top, saved.left);
    } else if (reveal) {
      this.reveal(s);
    }

    const range = visibleRange(
      this.scrollTop,
      this.height,
      this.m.rowHeight,
      s.lineCount,
    );
    const findKey = s.find ? (s.find.rev ?? s.find.count) : 0;
    const key = `${s.generation}:${s.version}:${findKey}`;
    const c = this.cache;
    if (
      c.key !== key ||
      range.start < c.start ||
      range.end > c.start + c.lines.length
    ) {
      const lines = await this.backend.lines(range.start, range.end);
      this.cache = { key, start: range.start, lines };
    }
    this.paint(s);
    this.opts.onState?.(s);
    void this.updateSticky(s);
  }

  private async updateSticky(s: ViewState): Promise<void> {
    if (!this.backend.scopes || !s.language || this.scrollTop <= 0) {
      if (!this.sticky.hidden) {
        this.sticky.hidden = true;
        this.sticky.replaceChildren();
        this.stickyKey = "";
      }
      return;
    }
    const topLine = Math.max(0, Math.floor(this.scrollTop / this.m.rowHeight));
    const key = `${s.generation}:${s.version}:${topLine}`;
    if (key === this.stickyKey) return;
    this.stickyKey = key;
    const headers = await this.backend.scopes(topLine);
    if (this.stickyKey !== key) return;
    if (headers.length === 0) {
      this.sticky.hidden = true;
      this.sticky.replaceChildren();
      return;
    }
    this.sticky.style.left = `${this.gutterPx}px`;
    this.sticky.hidden = false;
    this.sticky.replaceChildren(
      ...headers.map((h) => {
        const row = el("button", "sticky-row", undefined, h.text);
        row.type = "button";
        row.title = `Line ${h.line + 1}`;
        row.addEventListener("click", () => {
          void this.dispatch({
            type: "click",
            line: h.line,
            col: 0,
            extend: false,
          });
          this.focus();
        });
        return row;
      }),
    );
  }

  private paintGutter(s: ViewState): void {
    const { rowHeight: rh, charWidth: cw } = this.m;
    const { start, lines } = this.cache;
    const gutterKey = `${this.cache.key}:${start}:${lines.length}:${this.diffsRev}:${rh}`;
    if (gutterKey !== this.paintedGutterKey) {
      this.paintedGutterKey = gutterKey;
      const numEls: HTMLElement[] = [];
      this.currentLnEl = null;
      for (let i = 0; i < lines.length; i++) {
        const line = start + i;
        const diff = this.diffs.get(line);
        const isCur = line === s.head.line;
        const lnCls =
          (isCur ? "ln current" : "ln") + (diff ? ` diff-${diff}` : "");
        const ln = el("div", lnCls, undefined, String(line + 1));
        ln.style.top = `${line * rh}px`;
        if (isCur) this.currentLnEl = ln;
        numEls.push(ln);
      }
      this.gutterRows.replaceChildren(...numEls);
    } else {
      const idx = s.head.line - start;
      const nextCur =
        idx >= 0 && idx < this.gutterRows.children.length
          ? (this.gutterRows.children[idx] as HTMLElement)
          : null;
      if (nextCur !== this.currentLnEl) {
        this.currentLnEl?.classList.remove("current");
        nextCur?.classList.add("current");
        this.currentLnEl = nextCur;
      }
    }

    // Width only changes when the line count gains a digit past 4.
    const gw = gutterWidth(s.lineCount, cw);
    if (gw !== this.gutterPx) {
      this.gutterPx = gw;
      this.gutter.style.width = `${gw}px`;
    }
  }

  private paintDiagnostics(): void {
    const { rowHeight: rh, charWidth: cw } = this.m;
    const { start, lines } = this.cache;
    const diagEls: HTMLElement[] = [];
    for (const diag of this.diagnostics) {
      if (diag.line < start || diag.line >= start + lines.length) continue;
      const lineText = lines[diag.line - start].text;
      const vFrom = visualCol(lineText, diag.startCol, this.tabWidth);
      const vTo = Math.max(
        vFrom + 1,
        visualCol(lineText, diag.endCol, this.tabWidth),
      );
      const cls = diag.severity === 1 ? "diag diag-error" : "diag diag-warn";
      const d = el("div", cls);
      d.style.top = `${diag.line * rh}px`;
      d.style.left = `${toPixel(0, vFrom, this.m).x}px`;
      d.style.width = `${(vTo - vFrom) * cw}px`;
      d.title = diag.message;
      diagEls.push(d);
    }
    this.diagsEl.replaceChildren(...diagEls);
  }

  private paint(s: ViewState): void {
    const { rowHeight: rh, charWidth: cw } = this.m;
    const { start, lines } = this.cache;
    const texts = lines.map((l) => l.text);

    const rowsKey = `${this.cache.key}:${start}:${lines.length}:${rh}:${cw}:${this.tabWidth}`;
    if (rowsKey !== this.paintedRowsKey) {
      this.paintedRowsKey = rowsKey;
      const rowEls: HTMLElement[] = [];
      const matchEls: HTMLElement[] = [];
      lines.forEach((l, i) => {
        const line = start + i;
        const top = `${line * rh}px`;
        const row = el("div", "row");
        fillRow(row, l);
        row.style.top = top;
        rowEls.push(row);
        this.maxCols = Math.max(
          this.maxCols,
          visualCol(l.text, Number.POSITIVE_INFINITY, this.tabWidth),
        );
        for (const [from, to] of l.matches ?? []) {
          const vFrom = visualCol(l.text, from, this.tabWidth);
          const vTo = visualCol(l.text, to, this.tabWidth);
          if (vTo <= vFrom) continue;
          const d = el("div", "match");
          d.style.top = top;
          d.style.left = `${toPixel(0, vFrom, this.m).x}px`;
          d.style.width = `${(vTo - vFrom) * cw}px`;
          matchEls.push(d);
        }
      });
      this.rows.replaceChildren(...rowEls);
      this.matches.replaceChildren(...matchEls);
      this.sizeContent(s);
    }

    this.paintGutter(s);
    this.currentLine.style.top = `${s.head.line * rh}px`;

    const bracketEls: HTMLElement[] = [];
    for (const pos of s.brackets ?? []) {
      const text = this.lineText(pos.line);
      if (text === undefined) continue;
      const vcol = visualCol(text, pos.col, this.tabWidth);
      const d = el("div", "bracket");
      d.style.top = `${pos.line * rh}px`;
      d.style.left = `${toPixel(0, vcol, this.m).x}px`;
      d.style.width = `${cw}px`;
      bracketEls.push(d);
    }
    this.brackets.replaceChildren(...bracketEls);

    const wordEls: HTMLElement[] = [];
    const activeWord = !s.find ? s.wordUnderCursor : null;
    lines.forEach((l, i) => {
      const line = start + i;
      const ranges =
        l.wordHighlights && l.wordHighlights.length > 0
          ? l.wordHighlights
          : activeWord
            ? findWordRanges(l.text, activeWord)
            : [];
      for (const [from, to] of ranges) {
        const vFrom = visualCol(l.text, from, this.tabWidth);
        const vTo = visualCol(l.text, to, this.tabWidth);
        if (vTo <= vFrom) continue;
        const d = el("div", "word-hl");
        d.style.top = `${line * rh}px`;
        d.style.left = `${toPixel(0, vFrom, this.m).x}px`;
        d.style.width = `${(vTo - vFrom) * cw}px`;
        wordEls.push(d);
      }
    });
    this.wordHls.replaceChildren(...wordEls);

    this.paintDiagnostics();

    const allSelections: [Pos, Pos][] = [
      [s.anchor, s.head],
      ...(s.extraSelections ?? []),
    ];
    this.selection.replaceChildren(
      ...allSelections.flatMap(([anchor, head]) =>
        selectionSpans(anchor, head, start, texts, this.tabWidth).map(
          (span) => {
            const d = el("div", "sel");
            d.style.top = `${span.line * rh}px`;
            d.style.left = `${toPixel(0, span.from, this.m).x}px`;
            d.style.width = `${(span.to - span.from) * cw}px`;
            return d;
          },
        ),
      ),
    );

    const { x, y } = toPixel(s.head.line, this.headVcol(s), this.m);
    this.cursor.style.transform = `translate(${x}px, ${y}px)`;
    this.input.style.transform = `translate(${x}px, ${y}px)`;

    const extraCursorEls: HTMLElement[] = [];
    for (const [, head] of s.extraSelections ?? []) {
      const text = this.lineText(head.line);
      if (text === undefined) continue;
      const vcol = visualCol(text, head.col, this.tabWidth);
      const pos = toPixel(head.line, vcol, this.m);
      const c = el("div", "cursor extra");
      c.style.transform = `translate(${pos.x}px, ${pos.y}px)`;
      extraCursorEls.push(c);
    }
    this.extraCursors.replaceChildren(...extraCursorEls);

    const tabsKey = `${s.generation}|${s.tabs.map((t) => `${t.id}:${t.fileName}:${t.dirty ? 1 : 0}`).join("|")}`;
    if (tabsKey !== this.paintedTabsKey) {
      this.paintedTabsKey = tabsKey;
      this.paintTabs(s);
    }

    this.stFile.textContent = s.fileName;
    this.stModified.textContent = s.dirty ? "modified" : "";
    this.stReload.textContent = s.externalChange
      ? "changed on disk — reload"
      : "";
    const extraCount = s.extraSelections?.length ?? 0;
    const selInfo = extraCount
      ? ` (${extraCount + 1} cursors)`
      : s.selectedChars
        ? ` (${s.selectedChars} selected)`
        : "";
    this.stPos.textContent = `Ln ${s.head.line + 1}, Col ${s.head.col + 1}${selInfo}`;
    this.stLang.textContent = s.language ?? "";
    this.stIndent.textContent = s.indent ?? "";
    this.stEol.textContent = s.lineEnding;

    const title = windowTitle(s.fileName, s.dirty);
    if (title !== this.title) {
      this.title = title;
      this.opts.onTitle?.(title);
    }
  }

  private paintTabs(s: ViewState): void {
    const liveIds = new Set(s.tabs.map((t) => t.id));
    for (const id of this.scrolls.keys()) {
      if (!liveIds.has(id)) this.scrolls.delete(id);
    }
    const cmd = (c: Command) => this.opts.onCommand?.(c);
    this.tabbar.replaceChildren(
      ...s.tabs.map((t) => {
        const active = t.id === s.generation;
        const tab = el(
          "div",
          `tab${active ? " active" : ""}${t.dirty ? " dirty" : ""}`,
        );
        tab.setAttribute("role", "tab");
        tab.setAttribute("aria-selected", String(active));
        tab.title = t.path ?? t.fileName;
        el("span", "tab-name", tab, t.fileName);
        const close = el("button", "tab-close", tab);
        close.type = "button";
        close.tabIndex = -1;
        close.setAttribute("aria-label", `Close ${t.fileName}`);
        if (t.dirty) el("span", "dot", close, "●");
        const x = el("span", "x", close);
        x.append(icon("close", 12));
        tab.addEventListener("mousedown", (e) => {
          // Middle click closes, like browsers.
          if (e.button === 1) {
            e.preventDefault();
            cmd({ type: "closeTab", id: t.id });
          }
        });
        tab.addEventListener("click", () =>
          cmd({ type: "switchTab", id: t.id }),
        );
        close.addEventListener("click", (e) => {
          e.stopPropagation();
          cmd({ type: "closeTab", id: t.id });
        });
        if (active)
          requestAnimationFrame(() =>
            tab.scrollIntoView?.({ block: "nearest", inline: "nearest" }),
          );
        return tab;
      }),
      (() => {
        const add = el("button", "tab-new");
        add.type = "button";
        add.title = "New tab";
        add.setAttribute("aria-label", "New tab");
        add.append(icon("plus", 14));
        add.addEventListener("click", () => cmd({ type: "newTab" }));
        return add;
      })(),
    );
  }
}
