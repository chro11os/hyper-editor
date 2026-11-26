// Mirrors the types in src-tauri/src/lib.rs and tree.rs. Keep the two in sync.

export interface Pos {
  line: number;
  col: number;
}

export interface TabInfo {
  id: number;
  fileName: string;
  path: string | null;
  dirty: boolean;
}

export interface FindStatus {
  count: number;
  /** 0-based index of the selected match, or null if the selection isn't a match. */
  current: number | null;
}

export interface ViewState {
  /** The active tab's id. */
  generation: number;
  version: number;
  lineCount: number;
  anchor: Pos;
  head: Pos;
  dirty: boolean;
  path: string | null;
  fileName: string;
  lineEnding: "LF" | "CRLF";
  language: string | null;
  tabs: TabInfo[];
  find: FindStatus | null;
}

/** Char columns `from..to` and a highlight class (`keyword`, `string`, ...). */
export type Span = [number, number, string];

export interface Line {
  text: string;
  spans: Span[];
}

export interface Entry {
  name: string;
  path: string;
  isDir: boolean;
}

export type Motion =
  | "left"
  | "right"
  | "up"
  | "down"
  | "wordLeft"
  | "wordRight"
  | "lineStart"
  | "lineEnd"
  | "docStart"
  | "docEnd";

export type Action =
  | { type: "insert"; text: string }
  | { type: "backspace" }
  | { type: "deleteForward" }
  | { type: "move"; motion: Motion; extend: boolean }
  | { type: "selectAll" }
  | { type: "undo" }
  | { type: "redo" }
  | { type: "click"; line: number; col: number; extend: boolean }
  | { type: "setFind"; query: string; caseSensitive: boolean }
  | { type: "findNext"; backwards: boolean }
  | { type: "replace"; replacement: string }
  | { type: "replaceAll"; replacement: string }
  | { type: "closeFind" };

/** Things the window does that aren't buffer edits. Handled in main.ts. */
export type Command =
  | { type: "save" }
  | { type: "saveAs" }
  | { type: "open" }
  | { type: "openFolder" }
  | { type: "newTab" }
  | { type: "closeTab"; id?: number }
  | { type: "switchTab"; id: number }
  | { type: "nextTab" }
  | { type: "prevTab" }
  | { type: "toggleSidebar" }
  | { type: "findBar"; replace: boolean }
  | { type: "openSettings" };

/** The Rust side, as seen by the view. Tests swap in a fake. */
export interface Backend {
  state(): Promise<ViewState>;
  lines(start: number, end: number): Promise<Line[]>;
  edit(action: Action): Promise<ViewState>;
}
