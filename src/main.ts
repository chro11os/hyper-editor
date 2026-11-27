// Wires the view to Tauri: commands, tabs, file tree, find bar, dialogs,
// window title, close prompt.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { message, open, save } from "@tauri-apps/plugin-dialog";
import { AgentBar } from "./agentbar";
import { FindBar } from "./findbar";
import { capsTapDetector, keyToAction } from "./keys";
import { type PaletteCommand, SearchPalette } from "./palette";
import type {
  Backend,
  CodeSymbol,
  Command,
  CutResult,
  Diagnostic,
  DiagnosticsEvent,
  Entry,
  Hit,
  Line,
  LineDiff,
  LspLocation,
  RepoStatus,
  ViewState,
} from "./protocol";
import {
  loadSession,
  PANEL_MAX,
  PANEL_MIN,
  recordRecentFile,
  SIDEBAR_MAX,
  SIDEBAR_MIN,
  saveSession,
} from "./session";
import { applySettings, type Settings } from "./settings";
import { FileTree } from "./sidebar";
import { SplitPane } from "./split";
import { type TermBackend, type TermEvent, TerminalPanel } from "./terminal";
import { EditorView, isCommand } from "./view";

const backend: Backend = {
  state: () => invoke<ViewState>("state"),
  lines: (start, end) => invoke<Line[]>("lines", { start, end }),
  edit: (action) => invoke<ViewState>("edit", { action }),
  scopes: (line) => invoke("scopes", { line }),
};

const mac = navigator.userAgent.includes("Mac");
const win = getCurrentWindow();
const app = document.getElementById("app") as HTMLElement;
const pane = app.querySelector(".pane") as HTMLElement;
const sidebar = app.querySelector(".sidebar") as HTMLElement;
let baseFontSize = 13;
let fontSize = 13;

const view = new EditorView(pane, backend, {
  mac,
  statusRoot: app,
  onTitle: (title) => void win.setTitle(title),
  onCommand: (cmd) => void run(cmd),
  onState: (s) => {
    findBar.update(s);
    tree.setActive(s.path);
    split.sync(s.tabs, s.generation);
    syncLspState(s);
  },
});
const split = new SplitPane(view.editorSplit, {
  loadLines: (id, start, end) =>
    invoke<Line[]>("tab_lines", { id, start, end }),
  onSwitchMain: (id) => void switchTab(id),
  onClose: () => view.focus(),
});
const findBar = new FindBar(view.findSlot, view);
const agentBar = new AgentBar(view.findSlot, {
  onSubmit: (prompt) => void askAgentInline(prompt),
  onClose: () => view.focus(),
});
const tree = new FileTree(sidebar, {
  listDir: (path) => invoke<Entry[]>("list_dir", { path }),
  onOpen: (path) => void openPath(path),
  onOpenFolder: () => void openFolder(),
  onNewProject: () => void newProject(),
  onNewFile: (dir) => void newFile(dir),
  onNewFolder: (dir) => void newFolder(dir),
  onRename: (path) => void renameEntry(path),
  onDelete: (path, isDir) => void deleteEntry(path, isDir),
});
const mod = mac ? "Cmd" : "Ctrl";
const paletteCommands: PaletteCommand[] = [
  {
    id: "askAgent",
    label: "Ask Agent (Inline)",
    shortcut: `${mod}+K`,
    run: () => void run({ type: "agentBar" }),
  },
  {
    id: "term",
    label: "Toggle Terminal",
    shortcut: `${mod}+\``,
    run: () => void run({ type: "toggleTerminal" }),
  },
  {
    id: "claude",
    label: "Open Claude",
    shortcut: `${mod}+Shift+L`,
    run: () => void run({ type: "toggleClaude" }),
  },
  {
    id: "sendClaude",
    label: "Send Selection or File to Claude",
    shortcut: `${mod}+Shift+E`,
    run: () => void run({ type: "sendToClaude" }),
  },
  {
    id: "nextChange",
    label: "Next Git Change",
    run: () => jumpToDiff(false),
  },
  {
    id: "prevChange",
    label: "Previous Git Change",
    run: () => jumpToDiff(true),
  },
  {
    id: "reviewDiff",
    label: "Review Git Diff",
    run: () => void reviewGitDiff(),
  },
  {
    id: "revertFile",
    label: "Revert File to HEAD",
    run: () => void revertActiveFile(),
  },
  {
    id: "goToDef",
    label: "Go to Definition",
    shortcut: "F12",
    run: () => void run({ type: "goToDefinition" }),
  },
  {
    id: "nextDiag",
    label: "Next Diagnostic",
    run: () => {
      const d = view.nextDiagnostic();
      if (d) {
        void view.dispatch({
          type: "click",
          line: d.line,
          col: d.startCol,
          extend: false,
        });
      }
      view.focus();
    },
  },
  {
    id: "sendDiagClaude",
    label: "Send Diagnostics to Claude",
    run: () => void sendDiagnosticsToClaude(),
  },
  {
    id: "reloadFile",
    label: "Reload File from Disk",
    run: () => void run({ type: "reloadFile" }),
  },
  {
    id: "openFolder",
    label: "Open Project…",
    shortcut: `${mod}+Shift+O`,
    run: () => void openFolder(),
  },
  {
    id: "newProject",
    label: "New Project…",
    run: () => void newProject(),
  },
  {
    id: "toggleSidebar",
    label: "Toggle Sidebar",
    shortcut: `${mod}+B`,
    run: () => void run({ type: "toggleSidebar" }),
  },
  {
    id: "toggleSplit",
    label: "Toggle Split Editor",
    shortcut: `${mod}+\\`,
    run: () => void run({ type: "toggleSplit" }),
  },
  {
    id: "settings",
    label: "Open Settings (settings.json)",
    shortcut: `${mod}+,`,
    run: () => void run({ type: "openSettings" }),
  },
  {
    id: "eol",
    label: "Toggle Line Ending (LF / CRLF)",
    run: () => void view.dispatch({ type: "toggleLineEnding" }),
  },
  {
    id: "zoomIn",
    label: "Zoom In",
    shortcut: `${mod}+=`,
    run: () => void run({ type: "zoom", delta: 1 }),
  },
  {
    id: "zoomOut",
    label: "Zoom Out",
    shortcut: `${mod}+-`,
    run: () => void run({ type: "zoom", delta: -1 }),
  },
  {
    id: "zoomReset",
    label: "Reset Zoom",
    shortcut: `${mod}+0`,
    run: () => void run({ type: "zoom", delta: 0 }),
  },
];

const palette = new SearchPalette(app, {
  search: (query) =>
    tree.root
      ? invoke<Hit[]>("search", { root: tree.root, query })
      : Promise.resolve(null),
  onPick: (hit) => void openHit(hit),
  onGoToLine: (line, col) =>
    void view.dispatch({ type: "click", line, col, extend: false }),
  onClose: () => view.focus(),
  commands: paletteCommands,
  getSymbols: () => invoke<CodeSymbol[]>("symbols"),
  getRecent: () =>
    loadSession(localStorage).recentFiles.map((path) => {
      const root = tree.root?.replace(/\\/g, "/").replace(/\/+$/, "");
      const norm = path.replace(/\\/g, "/");
      const rel =
        root && norm.startsWith(`${root}/`)
          ? norm.slice(root.length + 1)
          : norm;
      return { path, rel, line: null, col: 0, text: "" };
    }),
});

const panelResize = document.createElement("div");
panelResize.className = "panel-resize";
panelResize.setAttribute("aria-hidden", "true");
const panelEl = document.createElement("section");
panelEl.className = "panel";
panelEl.setAttribute("aria-label", "Terminal and Claude");
pane.append(panelResize, panelEl);

const termBackend: TermBackend = {
  spawn: (kind, cwd, cols, rows) =>
    invoke<number>("term_spawn", { kind, cwd, cols, rows }),
  write: (id, data) => invoke<void>("term_write", { id, data }),
  resize: (id, cols, rows) => invoke<void>("term_resize", { id, cols, rows }),
  close: (id) => invoke<void>("term_close", { id }),
};
const panel = new TerminalPanel(panelEl, termBackend, {
  getCwd: () => tree.root,
  onHide: () => view.focus(),
  onSendToClaude: () => void sendSelectionToClaude(),
  onOpenLink: (rawPath, line, col) => {
    const isAbs = /^[A-Za-z]:[\\/]|^\//.test(rawPath);
    const full =
      isAbs || !tree.root
        ? rawPath
        : `${tree.root.replace(/[\\/]+$/, "")}/${rawPath.replace(/^\.[\\/]/, "")}`;
    void openHit({ path: full, rel: rawPath, line, col, text: "" });
  },
});
void listen<TermEvent>("term-event", (e) => panel.handleEvent(e.payload));

const normPath = (p: string) => p.replace(/\\/g, "/").toLowerCase();
const diagCache = new Map<string, Diagnostic[]>();
let lspTimer = 0;
let lastLspKey = "";

void listen<DiagnosticsEvent>("lsp-diagnostics", (e) => {
  const key = normPath(e.payload.path);
  diagCache.set(key, e.payload.items);
  if (view.state?.path && normPath(view.state.path) === key) {
    view.setDiagnostics(e.payload.items);
  }
});

function syncLspState(s: ViewState): void {
  const cached = s.path ? (diagCache.get(normPath(s.path)) ?? []) : [];
  view.setDiagnostics(cached);
  const key = `${s.generation}:${s.version}`;
  if (!s.path || !s.language || key === lastLspKey) return;
  lastLspKey = key;
  window.clearTimeout(lspTimer);
  lspTimer = window.setTimeout(() => {
    void invoke("lsp_sync", { root: tree.root }).catch(() => {});
  }, 300);
}

async function goToDefinition(): Promise<void> {
  const loc = await invoke<LspLocation | null>("lsp_definition").catch(
    () => null,
  );
  if (!loc) return;
  await openHit({
    path: loc.path,
    rel: loc.path,
    line: loc.line,
    col: loc.col,
    text: "",
  });
}

async function sendDiagnosticsToClaude(): Promise<void> {
  const items = view.getDiagnostics();
  const rel = relativeActivePath() ?? view.state?.fileName ?? "file";
  if (items.length === 0) {
    await message("No diagnostics reported for this file.", {
      title: "Diagnostics",
      kind: "info",
    });
    return;
  }
  const lines = items.map((d) => {
    const sev = d.severity === 1 ? "error" : "warn";
    return `${rel}:${d.line + 1}:${d.startCol + 1} [${sev}] ${d.message}`;
  });
  await panel.sendToClaude(`Fix these diagnostics:\n${lines.join("\n")}\r`);
}

app.querySelector(".st-pos")?.addEventListener("click", () => {
  palette.show(":");
});

async function run(cmd: Command): Promise<void> {
  switch (cmd.type) {
    case "copy": {
      const text = await invoke<string>("copy");
      if (text) await navigator.clipboard.writeText(text);
      break;
    }
    case "cut": {
      await view.apply(async () => {
        const res = await invoke<CutResult>("cut");
        if (res.text) void navigator.clipboard.writeText(res.text);
        return res.state;
      });
      break;
    }
    case "save":
      await saveFile(false);
      break;
    case "saveAs":
      await saveFile(true);
      break;
    case "open": {
      const path = await open({ multiple: false, directory: false });
      if (path) await openPath(path);
      break;
    }
    case "openFolder":
      await openFolder();
      return; // keep focus in the tree
    case "newTab":
      await view.apply(() => invoke("new_tab"));
      break;
    case "closeTab":
      await closeTab(cmd.id ?? view.state?.generation);
      break;
    case "switchTab":
      await switchTab(cmd.id);
      break;
    case "nextTab":
    case "prevTab": {
      const s = view.state;
      if (!s) break;
      const i = s.tabs.findIndex((t) => t.id === s.generation);
      const step = cmd.type === "nextTab" ? 1 : -1;
      const next = s.tabs[(i + step + s.tabs.length) % s.tabs.length];
      await switchTab(next.id);
      break;
    }
    case "toggleSidebar":
      sidebar.hidden = !sidebar.hidden;
      saveSession(localStorage, { sidebarHidden: sidebar.hidden });
      break;
    case "toggleSplit":
      if (view.state) split.toggle(view.state.tabs, view.state.generation);
      break;
    case "findBar": {
      const sel = await invoke<string>("copy");
      findBar.show(cmd.replace, sel);
      return; // focus stays in the find bar
    }
    case "openSettings":
      await openSettings();
      break;
    case "globalSearch":
      palette.show();
      return; // focus stays in the palette
    case "commandPalette":
      palette.show(">");
      return; // focus stays in the palette
    case "goToSymbol":
      palette.show("@");
      return; // focus stays in the palette
    case "goToDefinition":
      await goToDefinition();
      break;
    case "toggleTerminal":
      await panel.toggle("shell");
      return;
    case "toggleClaude":
      await panel.toggle("claude");
      return;
    case "sendToClaude":
      await sendSelectionToClaude();
      return;
    case "agentBar":
      findBar.hide();
      agentBar.show(formatContextLabel());
      return;
    case "reloadFile":
      await reloadActiveFile();
      break;
    case "zoom":
      fontSize =
        cmd.delta === 0
          ? baseFontSize
          : Math.max(6, Math.min(72, fontSize + cmd.delta));
      document.documentElement.style.setProperty(
        "--code-size",
        `${fontSize}px`,
      );
      await view.remeasure();
      panel.updateTheme();
      break;
  }
  view.focus();
}

async function showError(title: string, err: unknown): Promise<void> {
  await message(String(err), { title, kind: "error" });
}

async function switchTab(id: number): Promise<void> {
  await view.apply(() => invoke("switch_tab", { id }));
  void refreshFileDiff();
}

/** Saves the active tab. Returns false if the user cancelled or the save failed. */
async function saveFile(saveAs: boolean): Promise<boolean> {
  const s = view.state;
  if (!s) return false;
  let path: string | null = null;
  if (saveAs || !s.path) {
    path = await save({ defaultPath: s.path ?? s.fileName });
    if (!path) return false;
  }
  let ok = true;
  await view.apply(async () => {
    try {
      return path
        ? await invoke<ViewState>("save_as", { path })
        : await invoke<ViewState>("save");
    } catch (err) {
      ok = false;
      await showError("Couldn't save", err);
      return s;
    }
  });
  // Cheap, and covers saving settings.json from its tab.
  if (ok) {
    await loadSettings();
    void refreshGit();
  }
  return ok;
}

async function openPath(path: string): Promise<void> {
  await view.apply(async () => {
    try {
      const next = await invoke<ViewState>("open", { path });
      recordRecentFile(localStorage, path);
      return next;
    } catch (err) {
      await showError("Couldn't open", err);
      return backend.state();
    }
  });
  void refreshFileDiff();
  view.focus();
}

async function reloadActiveFile(): Promise<void> {
  await view.apply(async () => {
    try {
      return await invoke<ViewState>("reload_active");
    } catch (err) {
      await showError("Couldn't reload", err);
      return backend.state();
    }
  });
  void refreshGit();
}

async function reviewGitDiff(): Promise<void> {
  const path = view.state?.path;
  if (!path) return;
  const diff = await invoke<string>("git_diff_text", { path });
  if (!diff.trim()) {
    await message("No uncommitted changes in this file.", {
      title: "Git Diff",
      kind: "info",
    });
    return;
  }
  await view.apply(() => invoke<ViewState>("new_scratch", { text: diff }));
}

async function revertActiveFile(): Promise<void> {
  const s = view.state;
  if (!s?.path) return;
  const answer = await message(
    `Revert ${s.fileName} to HEAD? Uncommitted changes will be lost.`,
    {
      title: "Revert File",
      kind: "warning",
      buttons: { ok: "Revert", cancel: "Cancel" },
    },
  );
  if (answer !== "Revert" && answer !== "Ok") return;
  try {
    await invoke("git_revert_file", { path: s.path });
    await reloadActiveFile();
  } catch (err) {
    await showError(`Couldn't revert ${s.fileName}`, err);
  }
}

function jumpToDiff(backwards: boolean): void {
  const line = view.nextDiffLine(backwards);
  if (line !== null) {
    void view.dispatch({ type: "click", line, col: 0, extend: false });
  }
  view.focus();
}

async function refreshFileDiff(): Promise<void> {
  const path = view.state?.path;
  if (!path) {
    view.setDiffs([]);
    return;
  }
  try {
    const diffs = await invoke<LineDiff[]>("git_diff", { path });
    if (view.state?.path === path) view.setDiffs(diffs);
  } catch {
    view.setDiffs([]);
  }
}

async function refreshGit(): Promise<void> {
  void refreshFileDiff();
  const root = tree.root;
  if (!root) {
    view.setBranch(null);
    return;
  }
  try {
    const status = await invoke<RepoStatus>("git_status", { root });
    if (tree.root === root) {
      view.setBranch(status.branch);
      tree.setGitStatus(status.files);
    }
  } catch {
    view.setBranch(null);
  }
}

async function syncDisk(): Promise<void> {
  try {
    const updated = await invoke<ViewState | null>("sync_disk");
    if (updated) {
      await view.apply(() => Promise.resolve(updated));
      void tree.refresh();
    }
    void refreshGit();
  } catch {
    // Ignore transient disk check errors.
  }
}

async function loadSettings(): Promise<void> {
  try {
    const s = await invoke<Settings>("settings");
    baseFontSize = s.fontSize;
    fontSize = s.fontSize;
    applySettings(document.documentElement, s);
    await view.setTabWidth(s.tabWidth);
    await view.remeasure();
    panel.updateTheme();
  } catch (err) {
    await showError("Couldn't read settings.json", err);
  }
}

function relativeActivePath(): string | null {
  const s = view.state;
  if (!s?.path) return null;
  const root = tree.root;
  let rel = s.path;
  if (root && s.path.startsWith(root)) {
    rel = s.path.slice(root.length).replace(/^[\\/]+/, "");
  }
  return rel.replace(/\\/g, "/");
}

function formatContextLabel(): string {
  const s = view.state;
  if (!s) return "untitled";
  const name = relativeActivePath() ?? s.fileName;
  const a = Math.min(s.anchor.line, s.head.line) + 1;
  const b = Math.max(s.anchor.line, s.head.line) + 1;
  return a === b ? `${name}:${a}` : `${name}:${a}-${b}`;
}

async function askAgentInline(prompt: string): Promise<void> {
  const s = view.state;
  const rel = relativeActivePath();
  let prefix = "";
  if (rel && s) {
    const a = Math.min(s.anchor.line, s.head.line) + 1;
    const b = Math.max(s.anchor.line, s.head.line) + 1;
    prefix = a === b ? `@${rel}:${a} ` : `@${rel}:${a}-${b} `;
  }
  await panel.sendToClaude(`${prefix}${prompt}\r`);
}

async function sendSelectionToClaude(): Promise<void> {
  const s = view.state;
  const sel = await invoke<string>("copy");
  const rel = relativeActivePath();
  let ref = "";
  if (rel && s) {
    if (sel) {
      const a = Math.min(s.anchor.line, s.head.line) + 1;
      const b = Math.max(s.anchor.line, s.head.line) + 1;
      ref = a === b ? `@${rel}:${a} ` : `@${rel}:${a}-${b} `;
    } else {
      ref = `@${rel} `;
    }
  } else if (sel) {
    ref = sel;
  }
  await panel.sendToClaude(ref);
}

async function openSettings(): Promise<void> {
  await view.apply(async () => {
    try {
      return await invoke<ViewState>("open_settings");
    } catch (err) {
      await showError("Couldn't open settings", err);
      return backend.state();
    }
  });
}

async function openHit(hit: Hit): Promise<void> {
  await openPath(hit.path);
  if (hit.line !== null)
    await view.dispatch({
      type: "click",
      line: hit.line,
      col: hit.col,
      extend: false,
    });
}

/** Runs `create` on the path picked in a save dialog. Returns the path, or null if cancelled or failed. */
async function createAt(
  title: string,
  defaultPath: string | undefined,
  command: "create_file" | "create_dir",
): Promise<string | null> {
  const path = await save({ title, defaultPath });
  if (!path) return null;
  try {
    await invoke(command, { path });
    return path;
  } catch (err) {
    await showError(`Couldn't create ${path}`, err);
    return null;
  }
}

async function newProject(): Promise<void> {
  const path = await createAt("New project folder", undefined, "create_dir");
  if (!path) return;
  await tree.setRoot(path);
  sidebar.hidden = false;
  saveSession(localStorage, { projectRoot: path, sidebarHidden: false });
}

async function newFile(dir: string): Promise<void> {
  const path = await createAt("New file", dir, "create_file");
  if (!path) return;
  await tree.refresh();
  await openPath(path);
}

async function newFolder(dir: string): Promise<void> {
  if (await createAt("New folder", dir, "create_dir")) await tree.refresh();
}

async function renameEntry(from: string): Promise<void> {
  const to = await save({ title: "Rename", defaultPath: from });
  if (!to || to === from) return;
  try {
    await invoke("rename_path", { from, to });
    await tree.refresh();
    void refreshGit();
  } catch (err) {
    await showError(`Couldn't rename ${from}`, err);
  }
}

async function deleteEntry(path: string, isDir: boolean): Promise<void> {
  const kind = isDir ? "folder" : "file";
  const answer = await message(`Delete ${kind} ${path}?`, {
    title: "Delete",
    kind: "warning",
    buttons: { ok: "Delete", cancel: "Cancel" },
  });
  if (answer !== "Delete" && answer !== "Ok") return;
  try {
    await invoke("delete_path", { path });
    await tree.refresh();
    void refreshGit();
  } catch (err) {
    await showError(`Couldn't delete ${path}`, err);
  }
}

async function openFolder(): Promise<void> {
  const path = await open({ multiple: false, directory: true });
  if (!path) return;
  await tree.setRoot(path);
  sidebar.hidden = false;
  saveSession(localStorage, { projectRoot: path, sidebarHidden: false });
  void refreshGit();
}

/** Asks Save / Don't Save / Cancel for the active tab if it has unsaved changes. True means go ahead. */
async function confirmDiscard(): Promise<boolean> {
  const s = view.state;
  if (!s?.dirty) return true;
  const answer = await message(`Save changes to ${s.fileName}?`, {
    title: "Unsaved changes",
    kind: "warning",
    buttons: { yes: "Save", no: "Don't Save", cancel: "Cancel" },
  });
  // Custom labels come back as the label; some platforms report Yes/No instead.
  if (answer === "Save" || answer === "Yes") return saveFile(false);
  return answer === "Don't Save" || answer === "No";
}

async function closeTab(id: number | undefined): Promise<void> {
  const tab = view.state?.tabs.find((t) => t.id === id);
  if (!tab) return;
  if (tab.dirty) {
    // Show the tab being asked about, so Save writes the right file.
    if (tab.id !== view.state?.generation) await switchTab(tab.id);
    if (!(await confirmDiscard())) return;
  }
  await view.apply(() => invoke("close_tab", { id: tab.id }));
}

// ponytail: only the window close is guarded. Cmd+Q on macOS quits without asking;
// handle RunEvent::ExitRequested in lib.rs if that needs the same prompt.
void win.onCloseRequested(async (event) => {
  for (const tab of view.state?.tabs.filter((t) => t.dirty) ?? []) {
    await switchTab(tab.id);
    if (!(await confirmDiscard())) {
      event.preventDefault();
      return;
    }
  }
});

// Shortcuts that aren't edits (save, tabs, find, ...) also work while the
// file tree, find bar, or terminal has focus. Inside the terminal, only
// window-level toggle/palette shortcuts are intercepted so shell Ctrl keys work.
const PANEL_COMMANDS = new Set<Command["type"]>([
  "toggleTerminal",
  "toggleClaude",
  "commandPalette",
  "globalSearch",
  "toggleSidebar",
]);
window.addEventListener("keydown", (e) => {
  const target = e.target as HTMLElement;
  if (target.classList?.contains("input")) return;
  const action = keyToAction(e, mac);
  if (target.closest?.(".panel")) {
    if (action && isCommand(action) && PANEL_COMMANDS.has(action.type)) {
      e.preventDefault();
      void run(action);
    }
    return;
  }
  if (action && isCommand(action)) {
    if (action.type === "copy" || action.type === "cut") return;
    e.preventDefault();
    void run(action);
  } else if (action?.type === "findNext" && findBar.isOpen) {
    e.preventDefault();
    void view.dispatch(action);
  }
});

// CapsLock twice opens project search (twice more closes it). Two taps leave
// Caps Lock where it was.
const capsTap = capsTapDetector(mac);
for (const type of ["keydown", "keyup"] as const) {
  window.addEventListener(
    type,
    (e) => {
      if (!capsTap(e)) return;
      if (palette.isOpen) palette.hide();
      else palette.show();
    },
    true,
  );
}

const scroller = pane.querySelector(".scroller") as HTMLElement;
new ResizeObserver(() => {
  void view.setViewportSize(scroller.clientWidth, scroller.clientHeight);
}).observe(scroller);

// Drag the hairline on the right edge of the sidebar to resize it.
const sidebarResize = app.querySelector(
  ".sidebar-resize",
) as HTMLElement | null;
if (sidebarResize) {
  let resizing = false;
  let lastWidth: number | null = null;
  sidebarResize.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    resizing = true;
    sidebarResize.classList.add("resizing");
  });
  window.addEventListener("mousemove", (e) => {
    if (!resizing) return;
    lastWidth = Math.max(
      SIDEBAR_MIN,
      Math.min(SIDEBAR_MAX, Math.round(e.clientX)),
    );
    document.documentElement.style.setProperty("--sidebar-w", `${lastWidth}px`);
  });
  window.addEventListener("mouseup", () => {
    if (!resizing) return;
    resizing = false;
    sidebarResize.classList.remove("resizing");
    if (lastWidth !== null)
      saveSession(localStorage, { sidebarWidth: lastWidth });
  });
}

void document.fonts.ready.then(() => view.remeasure());
document.fonts.addEventListener("loadingdone", () => void view.remeasure());

new ResizeObserver(() => {
  panel.fit();
}).observe(panelEl);

// Drag the hairline on top of the bottom panel to resize it.
{
  let resizing = false;
  let lastHeight: number | null = null;
  panelResize.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    resizing = true;
    panelResize.classList.add("resizing");
  });
  window.addEventListener("mousemove", (e) => {
    if (!resizing) return;
    const rect = pane.getBoundingClientRect();
    lastHeight = Math.max(
      PANEL_MIN,
      Math.min(PANEL_MAX, Math.round(rect.bottom - e.clientY)),
    );
    document.documentElement.style.setProperty("--panel-h", `${lastHeight}px`);
    panel.fit();
  });
  window.addEventListener("mouseup", () => {
    if (!resizing) return;
    resizing = false;
    panelResize.classList.remove("resizing");
    if (lastHeight !== null)
      saveSession(localStorage, { panelHeight: lastHeight });
  });
}

const savedSession = loadSession(localStorage);
if (savedSession.sidebarWidth !== null) {
  document.documentElement.style.setProperty(
    "--sidebar-w",
    `${savedSession.sidebarWidth}px`,
  );
}
if (savedSession.panelHeight !== null) {
  document.documentElement.style.setProperty(
    "--panel-h",
    `${savedSession.panelHeight}px`,
  );
}
sidebar.hidden = savedSession.sidebarHidden;

window.addEventListener("focus", () => void syncDisk());
window.setInterval(() => {
  if (panel.isOpen) void syncDisk();
}, 1500);

void loadSettings();
void view.refresh().then(() => refreshFileDiff());
void invoke<string | null>("startup_folder")
  .then(async (cliFolder) => {
    const folder = cliFolder ?? savedSession.projectRoot;
    if (!folder) return;
    try {
      await invoke<Entry[]>("list_dir", { path: folder });
      await tree.setRoot(folder);
      if (cliFolder) {
        sidebar.hidden = false;
        saveSession(localStorage, {
          projectRoot: cliFolder,
          sidebarHidden: false,
        });
      }
      void refreshGit();
    } catch {
      // Previously opened folder no longer exists; leave empty state.
    }
  })
  .catch(() => {});
view.focus();
