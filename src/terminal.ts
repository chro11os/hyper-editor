// Bottom panel hosting interactive PTY terminals and Claude Code CLI tabs.

import { FitAddon } from "@xterm/addon-fit";
import { type ITheme, Terminal } from "@xterm/xterm";
import { icon } from "./icons";

export type TermKind = "shell" | "claude";

export type TermEvent =
  | { type: "output"; id: number; data: string }
  | { type: "exit"; id: number };

export interface TermBackend {
  spawn(
    kind: TermKind,
    cwd: string | null,
    cols: number,
    rows: number,
  ): Promise<number>;
  write(id: number, data: string): Promise<void>;
  resize(id: number, cols: number, rows: number): Promise<void>;
  close(id: number): Promise<void>;
}

export interface TermTheme {
  background: string;
  foreground: string;
  cursor: string;
  selectionBackground: string;
  fontFamily: string;
  fontSize: number;
}

export interface TermSurface {
  mount(el: HTMLElement): void;
  write(data: string): void;
  fit(): { cols: number; rows: number };
  focus(): void;
  applyTheme(theme: TermTheme): void;
  onData(cb: (data: string) => void): void;
  dispose(): void;
}

export interface FileLinkMatch {
  start: number;
  end: number;
  path: string;
  line: number;
  col: number;
}

const FILE_LINK_RE =
  /(?:[A-Za-z]:[\\/]|[./\\])?[A-Za-z0-9_.\-/\\]+\.[A-Za-z0-9]+:(\d+)(?::(\d+))?/g;

/** Finds `path:line[:col]` references in a terminal line, ignoring URLs. */
export function findFileLinks(line: string): FileLinkMatch[] {
  const out: FileLinkMatch[] = [];
  for (const m of line.matchAll(FILE_LINK_RE)) {
    const start = m.index ?? 0;
    const full = m[0];
    if (full.includes("://")) continue;
    const before = line.slice(Math.max(0, start - 8), start);
    if (before.includes("://")) continue;
    const lineNum = Math.max(0, Number(m[1]) - 1);
    const colNum = m[2] ? Math.max(0, Number(m[2]) - 1) : 0;
    const colon = full.indexOf(":");
    // Handle Windows drive letter like C:\foo.rs:10
    const pathEnd =
      colon === 1 && full.length > 2 && /[\\/]/.test(full[2])
        ? full.indexOf(":", 2)
        : colon;
    if (pathEnd <= 0) continue;
    out.push({
      start,
      end: start + full.length,
      path: full.slice(0, pathEnd),
      line: lineNum,
      col: colNum,
    });
  }
  return out;
}

export interface PanelOptions {
  getCwd: () => string | null;
  onHide: () => void;
  onSendToClaude: () => void;
  onOpenLink?: (path: string, line: number, col: number) => void;
  createSurface?: (theme: TermTheme) => TermSurface;
}

function readTheme(): TermTheme {
  const s = getComputedStyle(document.documentElement);
  const v = (name: string, fallback: string) =>
    s.getPropertyValue(name).trim() || fallback;
  const size = Number.parseFloat(v("--code-size", "13")) || 13;
  return {
    background: v("--bg", "#111113"),
    foreground: v("--fg", "#f8f8f2"),
    cursor: v("--accent", "#66d9ef"),
    selectionBackground: "rgba(102, 217, 239, 0.22)",
    fontFamily: v("--code-font", "Iosevka, monospace"),
    fontSize: size,
  };
}

function createXtermSurface(
  theme: TermTheme,
  onOpenLink?: (path: string, line: number, col: number) => void,
): TermSurface {
  const term = new Terminal({
    cursorBlink: true,
    cursorStyle: "bar",
    cursorWidth: 2,
    fontFamily: theme.fontFamily,
    fontSize: theme.fontSize,
    lineHeight: 1.4,
    scrollback: 5000,
    theme: toXtermTheme(theme),
  });
  const fitAddon = new FitAddon();
  term.loadAddon(fitAddon);
  if (onOpenLink) {
    term.registerLinkProvider({
      provideLinks(bufferLineNumber, callback) {
        const bufLine = term.buffer.active.getLine(bufferLineNumber - 1);
        if (!bufLine) return callback(undefined);
        const text = bufLine.translateToString(true);
        const matches = findFileLinks(text);
        if (matches.length === 0) return callback(undefined);
        callback(
          matches.map((m) => ({
            range: {
              start: { x: m.start + 1, y: bufferLineNumber },
              end: { x: m.end, y: bufferLineNumber },
            },
            text: text.slice(m.start, m.end),
            activate: () => onOpenLink(m.path, m.line, m.col),
          })),
        );
      },
    });
  }

  return {
    mount(el) {
      term.open(el);
      try {
        fitAddon.fit();
      } catch {
        // Element may not have layout yet.
      }
    },
    write(data) {
      term.write(data);
    },
    fit() {
      try {
        fitAddon.fit();
      } catch {
        // Ignore fit before layout.
      }
      return { cols: term.cols || 80, rows: term.rows || 24 };
    },
    focus() {
      term.focus();
    },
    applyTheme(t) {
      term.options.fontFamily = t.fontFamily;
      term.options.fontSize = t.fontSize;
      term.options.theme = toXtermTheme(t);
    },
    onData(cb) {
      term.onData(cb);
    },
    dispose() {
      term.dispose();
    },
  };
}

function toXtermTheme(t: TermTheme): ITheme {
  return {
    background: t.background,
    foreground: t.foreground,
    cursor: t.cursor,
    selectionBackground: t.selectionBackground,
  };
}

interface TabSession {
  localId: number;
  backendId: number | null;
  kind: TermKind;
  title: string;
  slot: HTMLElement;
  surface: TermSurface;
}

export class TerminalPanel {
  isOpen = false;
  private sessions: TabSession[] = [];
  private pendingEvents = new Map<number, TermEvent[]>();
  private activeLocalId: number | null = null;
  private nextLocalId = 1;
  private shellCount = 0;
  private claudeCount = 0;

  private tabsEl: HTMLElement;
  private bodyEl: HTMLElement;

  constructor(
    private root: HTMLElement,
    private backend: TermBackend,
    private opts: PanelOptions,
  ) {
    this.root.hidden = true;
    const head = document.createElement("div");
    head.className = "panel-head";

    this.tabsEl = document.createElement("div");
    this.tabsEl.className = "panel-tabs";
    this.tabsEl.setAttribute("role", "tablist");

    const actions = document.createElement("div");
    actions.className = "panel-actions";
    actions.append(
      this.actionBtn("New terminal", "plus", () => void this.spawn("shell")),
      this.actionBtn(
        "Open Claude",
        "sparkle",
        () => void this.openKind("claude"),
      ),
      this.actionBtn("Send selection or file to Claude", "send", () =>
        this.opts.onSendToClaude(),
      ),
      this.actionBtn("Hide panel", "close", () => this.hide()),
    );

    head.append(this.tabsEl, actions);
    this.bodyEl = document.createElement("div");
    this.bodyEl.className = "panel-body";
    this.root.replaceChildren(head, this.bodyEl);
  }

  /** Toggles the bottom panel for `kind` ("shell" or "claude"). */
  async toggle(kind: TermKind = "shell"): Promise<void> {
    if (!this.isOpen) {
      await this.openKind(kind);
      return;
    }
    const active = this.activeSession();
    if (kind === "claude" && active?.kind !== "claude") {
      await this.openKind("claude");
      return;
    }
    this.hide();
  }

  /** Shows the panel and focuses an existing session of `kind` (or spawns one). */
  async openKind(kind: TermKind): Promise<number | null> {
    this.show();
    const existing =
      kind === "claude"
        ? this.sessions.find((s) => s.kind === "claude" && s.backendId !== null)
        : this.sessions.find((s) => s.kind === "shell");
    if (existing) {
      this.activate(existing.localId);
      return existing.backendId;
    }
    return this.spawn(kind);
  }

  /** Spawns a new session tab of `kind` in the current project folder. */
  async spawn(kind: TermKind): Promise<number | null> {
    this.show();
    const theme = readTheme();
    const surface = this.opts.createSurface
      ? this.opts.createSurface(theme)
      : createXtermSurface(theme, this.opts.onOpenLink);
    const slot = document.createElement("div");
    slot.className = "term-slot";
    this.bodyEl.append(slot);
    surface.mount(slot);
    const { cols, rows } = surface.fit();
    const spawnCols = Math.max(20, cols);
    const spawnRows = Math.max(5, rows);

    const localId = this.nextLocalId++;
    const title =
      kind === "claude"
        ? ++this.claudeCount === 1
          ? "Claude"
          : `Claude ${this.claudeCount}`
        : ++this.shellCount === 1
          ? "Terminal"
          : `Terminal ${this.shellCount}`;

    const session: TabSession = {
      localId,
      backendId: null,
      kind,
      title,
      slot,
      surface,
    };
    this.sessions.push(session);
    this.activate(localId);

    try {
      const id = await this.backend.spawn(
        kind,
        this.opts.getCwd(),
        spawnCols,
        spawnRows,
      );
      session.backendId = id;
      surface.onData((data) => {
        if (session.backendId !== null) {
          void this.backend.write(session.backendId, data);
        }
      });
      const buffered = this.pendingEvents.get(id);
      if (buffered) {
        this.pendingEvents.delete(id);
        for (const ev of buffered) this.handleEvent(ev);
      }
      this.fit();
      requestAnimationFrame(() => this.fit());
      return id;
    } catch (err) {
      surface.write(`\x1b[31m${String(err)}\x1b[0m\r\n`);
      return null;
    }
  }

  /** Opens/focuses Claude and writes context (e.g. file path or selection) into its PTY. */
  async sendToClaude(text: string): Promise<void> {
    const id = await this.openKind("claude");
    if (id !== null && text) {
      await this.backend.write(id, text);
    }
  }

  /** Routes a Rust `term-event` to the right session surface, buffering early events before spawn resolves. */
  handleEvent(ev: TermEvent): void {
    const session = this.sessions.find((s) => s.backendId === ev.id);
    if (!session) {
      const list = this.pendingEvents.get(ev.id) ?? [];
      list.push(ev);
      this.pendingEvents.set(ev.id, list);
      return;
    }
    if (ev.type === "output") {
      session.surface.write(ev.data);
    } else {
      session.backendId = null;
      session.surface.write("\r\n\x1b[90m[process exited]\x1b[0m\r\n");
    }
  }

  /** Fits the active terminal surface to its container and notifies Rust PTY. */
  fit(): void {
    if (!this.isOpen) return;
    const active = this.activeSession();
    if (!active) return;
    const { cols, rows } = active.surface.fit();
    if (active.backendId !== null) {
      void this.backend.resize(active.backendId, cols, rows);
    }
  }

  /** Re-applies CSS theme & font tokens to every open terminal surface. */
  updateTheme(): void {
    const theme = readTheme();
    for (const s of this.sessions) s.surface.applyTheme(theme);
    this.fit();
  }

  hide(): void {
    if (!this.isOpen) return;
    this.isOpen = false;
    this.root.hidden = true;
    this.opts.onHide();
  }

  private show(): void {
    if (this.isOpen) return;
    this.isOpen = true;
    this.root.hidden = false;
  }

  private activeSession(): TabSession | undefined {
    return this.sessions.find((s) => s.localId === this.activeLocalId);
  }

  private activate(localId: number): void {
    this.activeLocalId = localId;
    for (const s of this.sessions) {
      s.slot.hidden = s.localId !== localId;
    }
    this.renderTabs();
    const active = this.activeSession();
    if (active) {
      this.fit();
      active.surface.focus();
    }
  }

  private async closeTab(localId: number): Promise<void> {
    const idx = this.sessions.findIndex((s) => s.localId === localId);
    if (idx === -1) return;
    const [removed] = this.sessions.splice(idx, 1);
    if (removed.backendId !== null) {
      this.pendingEvents.delete(removed.backendId);
      await this.backend.close(removed.backendId);
    }
    removed.surface.dispose();
    removed.slot.remove();

    if (this.sessions.length === 0) {
      this.activeLocalId = null;
      this.renderTabs();
      this.hide();
      return;
    }
    if (this.activeLocalId === localId) {
      const next = this.sessions[Math.min(idx, this.sessions.length - 1)];
      this.activate(next.localId);
    } else {
      this.renderTabs();
    }
  }

  private renderTabs(): void {
    this.tabsEl.replaceChildren(
      ...this.sessions.map((s) => {
        const active = s.localId === this.activeLocalId;
        const tab = document.createElement("div");
        tab.className = active ? "panel-tab active" : "panel-tab";
        tab.setAttribute("role", "tab");
        tab.setAttribute("aria-selected", String(active));

        tab.append(icon(s.kind === "claude" ? "sparkle" : "terminal", 13));
        const label = document.createElement("span");
        label.textContent = s.title;
        tab.append(label);

        const close = document.createElement("button");
        close.type = "button";
        close.className = "panel-tab-close";
        close.tabIndex = -1;
        close.setAttribute("aria-label", `Close ${s.title}`);
        close.append(icon("close", 11));
        close.addEventListener("click", (e) => {
          e.stopPropagation();
          void this.closeTab(s.localId);
        });
        tab.append(close);

        tab.addEventListener("click", () => this.activate(s.localId));
        return tab;
      }),
    );
  }

  private actionBtn(
    label: string,
    name: "plus" | "sparkle" | "send" | "close",
    onClick: () => void,
  ): HTMLButtonElement {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "panel-action";
    b.title = label;
    b.setAttribute("aria-label", label);
    b.append(icon(name, 14));
    b.addEventListener("click", onClick);
    return b;
  }
}
