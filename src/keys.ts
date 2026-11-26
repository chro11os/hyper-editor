// Maps a keydown to an editor action or a window command. Pure, unit-tested.

import type { Action, Command, Motion } from "./protocol";

export interface KeyLike {
  key: string;
  /** Physical key (`KeyS`). Used for letter shortcuts so they work on any layout. */
  code?: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

// ponytail: Tab always inserts spaces (tabWidth from settings). Detect the file's
// indentation when tab-indented files need real tabs.

/** `null` means "not ours": let the textarea handle it (typing, paste, IME). */
export function keyToAction(
  e: KeyLike,
  mac: boolean,
  tabWidth = 4,
): Action | Command | null {
  const primary = mac ? e.metaKey : e.ctrlKey;
  const word = mac ? e.altKey : e.ctrlKey;
  // Windows reports AltGr as Ctrl+Alt; those keystrokes are characters.
  if (!mac && e.ctrlKey && e.altKey) return null;

  const move = (motion: Motion): Action => ({
    type: "move",
    motion,
    extend: e.shiftKey,
  });

  // Ctrl+Tab cycles tabs on every platform, including macOS.
  if (e.key === "Tab" && e.ctrlKey)
    return { type: e.shiftKey ? "prevTab" : "nextTab" };

  switch (e.key) {
    case "ArrowLeft":
      return move(mac && e.metaKey ? "lineStart" : word ? "wordLeft" : "left");
    case "ArrowRight":
      return move(mac && e.metaKey ? "lineEnd" : word ? "wordRight" : "right");
    case "ArrowUp":
      return move(mac && e.metaKey ? "docStart" : "up");
    case "ArrowDown":
      return move(mac && e.metaKey ? "docEnd" : "down");
    case "Home":
      return move(primary ? "docStart" : "lineStart");
    case "End":
      return move(primary ? "docEnd" : "lineEnd");
    case "Backspace":
      return { type: "backspace" };
    case "Delete":
      return { type: "deleteForward" };
    case "Enter":
      return { type: "insert", text: "\n" };
    case "Tab":
      return { type: "insert", text: " ".repeat(tabWidth) };
    case "F3":
      return { type: "findNext", backwards: e.shiftKey };
  }

  if (!primary) return null;
  const letter = e.code?.startsWith("Key")
    ? e.code.slice(3).toLowerCase()
    : e.key.toLowerCase();
  switch (letter) {
    case "a":
      return { type: "selectAll" };
    case "z":
      return { type: e.shiftKey ? "redo" : "undo" };
    case "y":
      return mac ? null : { type: "redo" };
    case "s":
      return { type: e.shiftKey ? "saveAs" : "save" };
    case "o":
      return { type: e.shiftKey ? "openFolder" : "open" };
    case "n":
      return { type: "newTab" };
    case "w":
      return { type: "closeTab" };
    case "b":
      return { type: "toggleSidebar" };
    case "f":
      // Replace is Cmd+Alt+F on macOS, where Cmd+H hides the app.
      return { type: "findBar", replace: mac && e.altKey };
    case "h":
      return mac ? null : { type: "findBar", replace: true };
    case "g":
      return { type: "findNext", backwards: e.shiftKey };
    case ",":
      return { type: "openSettings" };
  }
  return null;
}
