import { describe, expect, test } from "bun:test";
import {
  loadSession,
  recordRecentFile,
  type StorageLike,
  saveSession,
} from "./session";

function memStorage(): StorageLike {
  const map = new Map<string, string>();
  return {
    getItem: (k) => map.get(k) ?? null,
    setItem: (k, v) => {
      map.set(k, v);
    },
  };
}

describe("session persistence", () => {
  test("empty or corrupt storage returns defaults", () => {
    const s = memStorage();
    expect(loadSession(s)).toEqual({
      projectRoot: null,
      sidebarWidth: null,
      sidebarHidden: false,
      panelHeight: null,
      recentFiles: [],
    });
    s.setItem("hyper.session", "{bad json");
    expect(loadSession(s)).toEqual({
      projectRoot: null,
      sidebarWidth: null,
      sidebarHidden: false,
      panelHeight: null,
      recentFiles: [],
    });
  });

  test("saveSession merges patches and clamps sidebarWidth and panelHeight", () => {
    const s = memStorage();
    saveSession(s, {
      projectRoot: "/work/hyper",
      sidebarWidth: 300,
      panelHeight: 260,
    });
    saveSession(s, { sidebarHidden: true });
    expect(loadSession(s)).toEqual({
      projectRoot: "/work/hyper",
      sidebarWidth: 300,
      sidebarHidden: true,
      panelHeight: 260,
      recentFiles: [],
    });
    saveSession(s, { sidebarWidth: 9999, panelHeight: 9999 });
    expect(loadSession(s).sidebarWidth).toBe(500);
    expect(loadSession(s).panelHeight).toBe(600);
    saveSession(s, { sidebarWidth: 10, panelHeight: 10 });
    expect(loadSession(s).sidebarWidth).toBe(140);
    expect(loadSession(s).panelHeight).toBe(100);
  });

  test("recordRecentFile deduplicates and keeps newest first", () => {
    const s = memStorage();
    recordRecentFile(s, "/p/a.rs");
    recordRecentFile(s, "/p/b.rs");
    recordRecentFile(s, "/p/a.rs");
    expect(loadSession(s).recentFiles).toEqual(["/p/a.rs", "/p/b.rs"]);
  });
});
