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
  rev?: number;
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
  brackets?: [Pos, Pos] | null;
  selectedChars?: number;
  externalChange?: boolean;
  wordUnderCursor?: string | null;
  indent?: string | null;
  extraSelections?: [Pos, Pos][];
}

/** Char columns `from..to` and a highlight class (`keyword`, `string`, ...). */
export type Span = [number, number, string];

export interface Line {
  text: string;
  spans: Span[];
  matches?: [number, number][];
  wordHighlights?: [number, number][];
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
  | { type: "typeChar"; ch: string }
  | { type: "newline" }
  | { type: "indent"; width: number }
  | { type: "outdent"; width: number }
  | { type: "toggleComment" }
  | { type: "moveLinesUp" }
  | { type: "moveLinesDown" }
  | { type: "duplicateLines" }
  | { type: "deleteLines" }
  | { type: "backspace" }
  | { type: "deleteForward" }
  | { type: "deleteWordLeft" }
  | { type: "deleteWordRight" }
  | { type: "move"; motion: Motion; extend: boolean }
  | { type: "page"; lines: number; extend: boolean }
  | { type: "selectAll" }
  | { type: "collapse" }
  | { type: "selectNextOccurrence" }
  | { type: "undo" }
  | { type: "redo" }
  | { type: "click"; line: number; col: number; extend: boolean }
  | { type: "addCursor"; line: number; col: number }
  | { type: "selectWord"; line: number; col: number }
  | { type: "selectLine"; line: number }
  | {
      type: "setFind";
      query: string;
      caseSensitive: boolean;
      wholeWord?: boolean;
      regex?: boolean;
    }
  | { type: "findNext"; backwards: boolean }
  | { type: "replace"; replacement: string }
  | { type: "replaceAll"; replacement: string }
  | { type: "closeFind" }
  | { type: "toggleLineEnding" };

/** Things the window does that aren't buffer edits. Handled in main.ts. */
/** A project search result. `line: null` means the file name matched. */
export interface Hit {
  path: string;
  rel: string;
  line: number | null;
  col: number;
  text: string;
}

export type Command =
  | { type: "copy" }
  | { type: "cut" }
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
  | { type: "toggleSplit" }
  | { type: "findBar"; replace: boolean }
  | { type: "openSettings" }
  | { type: "globalSearch" }
  | { type: "commandPalette" }
  | { type: "goToSymbol" }
  | { type: "goToDefinition" }
  | { type: "toggleTerminal" }
  | { type: "toggleClaude" }
  | { type: "sendToClaude" }
  | { type: "agentBar" }
  | { type: "reloadFile" }
  | { type: "zoom"; delta: number };

export interface CutResult {
  text: string;
  state: ViewState;
}

export type DiffKind = "added" | "modified" | "deleted";

export interface LineDiff {
  line: number;
  kind: DiffKind;
}

export interface RepoStatus {
  branch: string | null;
  files: Record<string, string>;
}

export interface CodeSymbol {
  name: string;
  kind: string;
  line: number;
  col: number;
}

export interface ScopeHeader {
  line: number;
  text: string;
}

export interface Diagnostic {
  line: number;
  startCol: number;
  endCol: number;
  severity: number;
  message: string;
}

export interface DiagnosticsEvent {
  path: string;
  items: Diagnostic[];
}

export interface LspLocation {
  path: string;
  line: number;
  col: number;
}

/** The Rust side, as seen by the view. Tests swap in a fake. */
export interface Backend {
  state(): Promise<ViewState>;
  lines(start: number, end: number): Promise<Line[]>;
  edit(action: Action): Promise<ViewState>;
  scopes?(line: number): Promise<ScopeHeader[]>;
}
