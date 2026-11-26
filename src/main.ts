// Wires the view to Tauri: commands, tabs, file tree, find bar, dialogs,
// window title, close prompt.

import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { message, open, save } from "@tauri-apps/plugin-dialog";
import { FindBar } from "./findbar";
import { keyToAction } from "./keys";
import type { Backend, Command, Entry, Line, ViewState } from "./protocol";
import { applySettings, type Settings } from "./settings";
import { FileTree } from "./sidebar";
import { EditorView, isCommand } from "./view";

const backend: Backend = {
  state: () => invoke<ViewState>("state"),
  lines: (start, end) => invoke<Line[]>("lines", { start, end }),
  edit: (action) => invoke<ViewState>("edit", { action }),
};

const mac = navigator.userAgent.includes("Mac");
const win = getCurrentWindow();
const app = document.getElementById("app") as HTMLElement;
const pane = app.querySelector(".pane") as HTMLElement;
const sidebar = app.querySelector(".sidebar") as HTMLElement;

const view = new EditorView(pane, backend, {
  mac,
  statusRoot: app,
  onTitle: (title) => void win.setTitle(title),
  onCommand: (cmd) => void run(cmd),
  onState: (s) => {
    findBar.update(s);
    tree.setActive(s.path);
  },
});
const findBar = new FindBar(view.findSlot, view);
const tree = new FileTree(sidebar, {
  listDir: (path) => invoke<Entry[]>("list_dir", { path }),
  onOpen: (path) => void openPath(path),
  onOpenFolder: () => void openFolder(),
});

async function run(cmd: Command): Promise<void> {
  switch (cmd.type) {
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
      break;
    case "findBar":
      findBar.show(cmd.replace);
      return; // focus stays in the find bar
    case "openSettings":
      await openSettings();
      break;
  }
  view.focus();
}

async function showError(title: string, err: unknown): Promise<void> {
  await message(String(err), { title, kind: "error" });
}

function switchTab(id: number): Promise<void> {
  return view.apply(() => invoke("switch_tab", { id }));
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
  if (ok) await loadSettings();
  return ok;
}

async function openPath(path: string): Promise<void> {
  await view.apply(async () => {
    try {
      return await invoke<ViewState>("open", { path });
    } catch (err) {
      await showError("Couldn't open", err);
      return backend.state();
    }
  });
  view.focus();
}

async function loadSettings(): Promise<void> {
  try {
    const s = await invoke<Settings>("settings");
    applySettings(document.documentElement, s);
    await view.setTabWidth(s.tabWidth);
    await view.remeasure();
  } catch (err) {
    await showError("Couldn't read settings.json", err);
  }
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

async function openFolder(): Promise<void> {
  const path = await open({ multiple: false, directory: true });
  if (!path) return;
  await tree.setRoot(path);
  sidebar.hidden = false;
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
// file tree or the find bar has focus. The editor's own textarea handles its keys.
window.addEventListener("keydown", (e) => {
  if ((e.target as HTMLElement).classList?.contains("input")) return;
  const action = keyToAction(e, mac);
  if (action && isCommand(action)) {
    e.preventDefault();
    void run(action);
  } else if (action?.type === "findNext" && findBar.isOpen) {
    e.preventDefault();
    void view.dispatch(action);
  }
});

const scroller = pane.querySelector(".scroller") as HTMLElement;
new ResizeObserver(() => {
  void view.setViewportSize(scroller.clientWidth, scroller.clientHeight);
}).observe(scroller);

void document.fonts.ready.then(() => view.remeasure());
document.fonts.addEventListener("loadingdone", () => void view.remeasure());

void loadSettings();
void view.refresh();
view.focus();
