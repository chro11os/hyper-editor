import { beforeEach, describe, expect, test } from "bun:test";
import {
  findFileLinks,
  type TermBackend,
  TerminalPanel,
  type TermKind,
  type TermSurface,
} from "./terminal";

class FakeSurface implements TermSurface {
  written: string[] = [];
  focused = 0;
  disposed = false;
  private onDataCb: ((d: string) => void) | null = null;

  mount(el: HTMLElement): void {
    el.dataset.mounted = "true";
  }
  write(data: string): void {
    this.written.push(data);
  }
  fit() {
    return { cols: 80, rows: 24 };
  }
  focus(): void {
    this.focused++;
  }
  applyTheme(): void {}
  onData(cb: (data: string) => void): void {
    this.onDataCb = cb;
  }
  emitInput(data: string): void {
    this.onDataCb?.(data);
  }
  dispose(): void {
    this.disposed = true;
  }
}

class FakeTermBackend implements TermBackend {
  nextId = 1;
  spawned: { kind: TermKind; cwd: string | null }[] = [];
  writes: { id: number; data: string }[] = [];
  resizes: { id: number; cols: number; rows: number }[] = [];
  closed: number[] = [];
  failClaude = false;

  async spawn(kind: TermKind, cwd: string | null) {
    this.spawned.push({ kind, cwd });
    if (kind === "claude" && this.failClaude) {
      throw new Error("Claude CLI not found on PATH.");
    }
    return this.nextId++;
  }
  async write(id: number, data: string) {
    this.writes.push({ id, data });
  }
  async resize(id: number, cols: number, rows: number) {
    this.resizes.push({ id, cols, rows });
  }
  async close(id: number) {
    this.closed.push(id);
  }
}

let root: HTMLElement;
let backend: FakeTermBackend;
let surfaces: FakeSurface[];
let hiddenCount: number;
let sentToClaude: number;

function makePanel(cwd: string | null = "/proj") {
  return new TerminalPanel(root, backend, {
    getCwd: () => cwd,
    onHide: () => hiddenCount++,
    onSendToClaude: () => sentToClaude++,
    createSurface: () => {
      const s = new FakeSurface();
      surfaces.push(s);
      return s;
    },
  });
}

beforeEach(() => {
  document.body.innerHTML = "";
  root = document.createElement("div");
  document.body.append(root);
  backend = new FakeTermBackend();
  surfaces = [];
  hiddenCount = 0;
  sentToClaude = 0;
});

describe("TerminalPanel", () => {
  test("toggle opens panel and spawns a shell in project cwd, then hides without killing", async () => {
    const panel = makePanel("/work/hyper");
    expect(panel.isOpen).toBe(false);
    await panel.toggle("shell");
    expect(panel.isOpen).toBe(true);
    expect(backend.spawned).toEqual([{ kind: "shell", cwd: "/work/hyper" }]);
    expect(root.querySelectorAll(".panel-tab").length).toBe(1);

    await panel.toggle("shell");
    expect(panel.isOpen).toBe(false);
    expect(backend.closed).toEqual([]);
    expect(hiddenCount).toBe(1);
  });

  test("routes output events and user input between xterm surface and backend", async () => {
    const panel = makePanel();
    await panel.toggle("shell");
    panel.handleEvent({ type: "output", id: 1, data: "hello\r\n" });
    expect(surfaces[0].written).toEqual(["hello\r\n"]);
    surfaces[0].emitInput("ls\r");
    expect(backend.writes).toEqual([{ id: 1, data: "ls\r" }]);
  });

  test("sendToClaude opens a Claude tab and writes context to it", async () => {
    const panel = makePanel("/proj");
    await panel.sendToClaude("@src/main.ts:1-10 ");
    expect(panel.isOpen).toBe(true);
    expect(backend.spawned).toEqual([{ kind: "claude", cwd: "/proj" }]);
    expect(backend.writes).toEqual([{ id: 1, data: "@src/main.ts:1-10 " }]);
    // Second send reuses the existing Claude tab instead of spawning another.
    await panel.sendToClaude("explain this");
    expect(backend.spawned.length).toBe(1);
    expect(backend.writes.length).toBe(2);
  });

  test("missing Claude CLI shows a helpful message instead of crashing", async () => {
    backend.failClaude = true;
    const panel = makePanel();
    await panel.openKind("claude");
    expect(panel.isOpen).toBe(true);
    expect(surfaces[0].written.join("")).toContain("Claude CLI not found");
  });

  test("closing the last tab closes the backend session and hides the panel", async () => {
    const panel = makePanel();
    await panel.toggle("shell");
    (root.querySelector(".panel-tab-close") as HTMLButtonElement).click();
    await Promise.resolve();
    expect(backend.closed).toEqual([1]);
    expect(surfaces[0].disposed).toBe(true);
    expect(panel.isOpen).toBe(false);
  });

  test("buffers early term-events emitted before spawn resolves and replies via onData", async () => {
    let resolveSpawn!: (id: number) => void;
    backend.spawn = () =>
      new Promise<number>((res) => {
        resolveSpawn = res;
      });
    const panel = makePanel();
    const spawnPromise = panel.toggle("shell");
    // Simulate ConPTY emitting DSR cursor query before spawn IPC returns.
    panel.handleEvent({ type: "output", id: 7, data: "\x1b[6nPS> " });
    resolveSpawn(7);
    await spawnPromise;
    expect(surfaces[0].written.join("")).toContain("\x1b[6nPS> ");
    surfaces[0].emitInput("\x1b[1;1R");
    expect(backend.writes).toContainEqual({ id: 7, data: "\x1b[1;1R" });
  });

  test("findFileLinks parses relative and Windows file:line:col paths and ignores URLs", () => {
    const links = findFileLinks(
      "error at src/main.ts:42:5 and src-tauri/src/lib.rs:10 (see https://example.com:8080/a)",
    );
    expect(links).toEqual([
      { start: 9, end: 25, path: "src/main.ts", line: 41, col: 4 },
      { start: 30, end: 53, path: "src-tauri/src/lib.rs", line: 9, col: 0 },
    ]);
  });
});
