// Persists lightweight UI session state (last project folder, sidebar layout).

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export interface Session {
  projectRoot: string | null;
  sidebarWidth: number | null;
  sidebarHidden: boolean;
  panelHeight: number | null;
  recentFiles: string[];
}

const KEY = "hyper.session";
export const SIDEBAR_MIN = 140;
export const SIDEBAR_MAX = 500;
export const PANEL_MIN = 100;
export const PANEL_MAX = 600;
const MAX_RECENT = 12;

const DEFAULTS: Session = {
  projectRoot: null,
  sidebarWidth: null,
  sidebarHidden: false,
  panelHeight: null,
  recentFiles: [],
};

function clamp(v: unknown, min: number, max: number): number | null {
  if (typeof v !== "number" || !Number.isFinite(v)) return null;
  return Math.max(min, Math.min(max, Math.round(v)));
}

export function loadSession(storage: StorageLike): Session {
  try {
    const raw = storage.getItem(KEY);
    if (!raw) return { ...DEFAULTS, recentFiles: [] };
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    const recentFiles = Array.isArray(parsed.recentFiles)
      ? parsed.recentFiles
          .filter((x): x is string => typeof x === "string" && x.length > 0)
          .slice(0, MAX_RECENT)
      : [];
    return {
      projectRoot:
        typeof parsed.projectRoot === "string" && parsed.projectRoot
          ? parsed.projectRoot
          : null,
      sidebarWidth: clamp(parsed.sidebarWidth, SIDEBAR_MIN, SIDEBAR_MAX),
      sidebarHidden: parsed.sidebarHidden === true,
      panelHeight: clamp(parsed.panelHeight, PANEL_MIN, PANEL_MAX),
      recentFiles,
    };
  } catch {
    return { ...DEFAULTS, recentFiles: [] };
  }
}

export function recordRecentFile(storage: StorageLike, path: string): void {
  if (!path) return;
  const cur = loadSession(storage).recentFiles;
  const next = [path, ...cur.filter((p) => p !== path)].slice(0, MAX_RECENT);
  saveSession(storage, { recentFiles: next });
}

export function saveSession(
  storage: StorageLike,
  patch: Partial<Session>,
): void {
  const next: Session = {
    ...loadSession(storage),
    ...patch,
  };
  next.sidebarWidth = clamp(next.sidebarWidth, SIDEBAR_MIN, SIDEBAR_MAX);
  next.panelHeight = clamp(next.panelHeight, PANEL_MIN, PANEL_MAX);
  try {
    storage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Storage full or disabled; non-fatal.
  }
}
