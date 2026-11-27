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
  pageLines = 20,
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
      if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey)
        return { type: "moveLinesUp" };
      return move(mac && e.metaKey ? "docStart" : "up");
    case "ArrowDown":
      if (e.altKey && !e.ctrlKey && !e.metaKey)
        return { type: e.shiftKey ? "duplicateLines" : "moveLinesDown" };
      return move(mac && e.metaKey ? "docEnd" : "down");
    case "Home":
      return move(primary ? "docStart" : "lineStart");
    case "End":
      return move(primary ? "docEnd" : "lineEnd");
    case "PageUp":
      return { type: "page", lines: -pageLines, extend: e.shiftKey };
    case "PageDown":
      return { type: "page", lines: pageLines, extend: e.shiftKey };
    case "Backspace":
      return { type: word ? "deleteWordLeft" : "backspace" };
    case "Delete":
      return { type: word ? "deleteWordRight" : "deleteForward" };
    case "Enter":
      return { type: "newline" };
    case "Tab":
      return e.shiftKey
        ? { type: "outdent", width: tabWidth }
        : { type: "indent", width: tabWidth };
    case "Escape":
      return { type: "collapse" };
    case "F3":
      return { type: "findNext", backwards: e.shiftKey };
    case "F12":
      return { type: "goToDefinition" };
  }

  if (!primary) return null;
  const letter = e.code?.startsWith("Key")
    ? e.code.slice(3).toLowerCase()
    : e.key.toLowerCase();
  switch (letter) {
    case "a":
      return { type: "selectAll" };
    case "c":
      return { type: "copy" };
    case "d":
      return { type: "selectNextOccurrence" };
    case "x":
      return { type: "cut" };
    case "z":
      return { type: e.shiftKey ? "redo" : "undo" };
    case "y":
      return mac ? null : { type: "redo" };
    case "s":
      return { type: e.shiftKey ? "saveAs" : "save" };
    case "o":
      return { type: e.shiftKey ? "openFolder" : "open" };
    case "p":
      return { type: e.shiftKey ? "commandPalette" : "globalSearch" };
    case "r":
      return { type: "goToSymbol" };
    case "l":
      return e.shiftKey ? { type: "toggleClaude" } : null;
    case "e":
      return e.shiftKey ? { type: "sendToClaude" } : null;
    case "n":
      return { type: "newTab" };
    case "w":
      return { type: "closeTab" };
    case "b":
      return { type: "toggleSidebar" };
    case "f":
      if (e.shiftKey) return { type: "globalSearch" };
      // Replace is Cmd+Alt+F on macOS, where Cmd+H hides the app.
      return { type: "findBar", replace: mac && e.altKey };
    case "h":
      return mac ? null : { type: "findBar", replace: true };
    case "g":
      return { type: "findNext", backwards: e.shiftKey };
    case "k":
      return { type: e.shiftKey ? "deleteLines" : "agentBar" };
    case ",":
      return { type: "openSettings" };
    case "/":
      return { type: "toggleComment" };
    case "=":
    case "+":
      return { type: "zoom", delta: 1 };
    case "-":
      return { type: "zoom", delta: -1 };
    case "0":
      return { type: "zoom", delta: 0 };
    case "`":
      return { type: "toggleTerminal" };
    case "\\":
      return { type: "toggleSplit" };
  }
  if (e.code === "Slash") return { type: "toggleComment" };
  if (e.code === "Backquote") return { type: "toggleTerminal" };
  if (e.code === "Backslash") return { type: "toggleSplit" };
  if (e.code === "Equal") return { type: "zoom", delta: 1 };
  if (e.code === "Minus") return { type: "zoom", delta: -1 };
  if (e.code === "Digit0") return { type: "zoom", delta: 0 };
  return null;
}

export interface TapEvent {
  type: string;
  key: string;
  repeat?: boolean;
  timeStamp: number;
}

/** Returns a function fed every keydown/keyup; it returns true on a CapsLock double tap. */
export function capsTapDetector(
  mac: boolean,
  windowMs = 400,
): (e: TapEvent) => boolean {
  // macOS WebKit reports Caps Lock as keydown when it turns on and keyup when it
  // turns off, so there both count as a tap. Elsewhere each press is a keydown.
  let last = Number.NEGATIVE_INFINITY;
  return (e) => {
    const tap =
      e.key === "CapsLock" &&
      !e.repeat &&
      (e.type === "keydown" || (mac && e.type === "keyup"));
    if (!tap) {
      if (e.type === "keydown") last = Number.NEGATIVE_INFINITY;
      return false;
    }
    if (e.timeStamp - last <= windowMs) {
      last = Number.NEGATIVE_INFINITY;
      return true;
    }
    last = e.timeStamp;
    return false;
  };
}
