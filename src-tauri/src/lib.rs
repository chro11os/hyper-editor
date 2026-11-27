pub mod buffer;
pub mod editor;
pub mod file;
pub mod git;
pub mod lsp;
pub mod search;
pub mod settings;
pub mod syntax;
pub mod terminal;
pub mod tree;

use buffer::{FindOptions, IndentStyle, LineEnding};
use editor::Motion;
use file::{DiskSync, Document, FileError};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use syntax::{Lang, Span, Syntax};
use tauri::{AppHandle, Emitter, Manager, State};
use terminal::{TermKind, TerminalManager};

/// One open file: its document plus its parse tree (when the language is known).
struct Tab {
    /// Unique for the app's lifetime. The frontend keys its line cache on it.
    id: u64,
    doc: Document,
    syntax: Option<Syntax>,
    /// Incremented whenever the document is reloaded from disk so the frontend
    /// invalidates its cached lines even though the fresh buffer starts at version 0.
    reload_rev: u64,
}

impl Tab {
    fn new(id: u64, doc: Document) -> Self {
        let mut tab = Self {
            id,
            doc,
            syntax: None,
            reload_rev: 0,
        };
        tab.detect_language();
        tab
    }

    fn reparse(&mut self) {
        self.reload_rev += 1;
        let lang = self.doc.path().and_then(Lang::from_path);
        self.syntax = lang.map(|l| Syntax::new(l, self.doc.editor.buffer().rope()));
    }

    fn effective_version(&self) -> u64 {
        self.doc.editor.buffer().version() ^ (self.reload_rev << 40)
    }

    fn detect_language(&mut self) {
        let lang = self.doc.path().and_then(Lang::from_path);
        if lang != self.syntax.as_ref().map(Syntax::lang) {
            self.syntax = lang.map(|l| Syntax::new(l, self.doc.editor.buffer().rope()));
        }
    }

    /// Feed buffer changes to the parser. Called after every action so changes
    /// never pile up.
    fn sync(&mut self) {
        let changes = self.doc.editor.take_changes();
        if let Some(syn) = &mut self.syntax {
            syn.update(&changes, self.doc.editor.buffer().rope());
        }
    }

    fn pristine(&self) -> bool {
        self.doc.path().is_none()
            && !self.doc.is_dirty()
            && self.doc.editor.buffer().len_chars() == 0
    }
}

struct FindQuery {
    query: String,
    opts: FindOptions,
    rev: u64,
}

struct FindCache {
    tab_id: u64,
    version: u64,
    query: String,
    opts: FindOptions,
    matches: Vec<Range<usize>>,
}

/// Everything the window works on. Commands lock it, call one method, and
/// return the new `ViewState`.
pub struct App {
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    /// Set while the find bar is open.
    find: Option<FindQuery>,
    find_rev: u64,
    /// Cached matches for `(tab_id, version, query, case_sensitive)` so cursor moves
    /// and line fetches don't rescan the whole buffer.
    find_cache: RefCell<Option<FindCache>>,
    /// Folder passed via CLI launch arguments, if any.
    startup_folder: Option<String>,
}

/// One user action from the frontend. JSON: `{"type": "move", "motion": "wordLeft", "extend": true}`.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Insert {
        text: String,
    },
    TypeChar {
        ch: char,
    },
    Newline,
    Indent {
        width: usize,
    },
    Outdent {
        width: usize,
    },
    ToggleComment,
    MoveLinesUp,
    MoveLinesDown,
    DuplicateLines,
    DeleteLines,
    Backspace,
    DeleteForward,
    DeleteWordLeft,
    DeleteWordRight,
    Move {
        motion: Motion,
        extend: bool,
    },
    Page {
        lines: isize,
        extend: bool,
    },
    SelectAll,
    Collapse,
    SelectNextOccurrence,
    Undo,
    Redo,
    /// Mouse click or drag. `col` is in chars and gets clamped to the line.
    Click {
        line: usize,
        col: usize,
        extend: bool,
    },
    /// Alt+Click: adds (or toggles off) a secondary cursor at `(line, col)`.
    AddCursor {
        line: usize,
        col: usize,
    },
    /// Double-click: selects the word (or run) at `(line, col)`.
    SelectWord {
        line: usize,
        col: usize,
    },
    /// Triple-click: selects the entire `line`.
    SelectLine {
        line: usize,
    },
    /// Find bar input changed: remember the query, select the first match at or after the cursor.
    SetFind {
        query: String,
        case_sensitive: bool,
        #[serde(default)]
        whole_word: bool,
        #[serde(default)]
        regex: bool,
    },
    FindNext {
        backwards: bool,
    },
    Replace {
        replacement: String,
    },
    ReplaceAll {
        replacement: String,
    },
    CloseFind,
    ToggleLineEnding,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    pub id: u64,
    pub file_name: String,
    pub path: Option<String>,
    pub dirty: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct FindStatus {
    pub count: usize,
    /// 0-based index of the match that is currently selected, if any.
    pub current: Option<usize>,
    /// Incremented whenever the find query or case-sensitivity changes.
    pub rev: u64,
}

/// What the frontend needs to draw everything except the line text itself,
/// which it fetches by range with `lines`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewState {
    /// The active tab's id. Changes whenever a different document is shown.
    pub generation: u64,
    pub version: u64,
    pub line_count: usize,
    pub anchor: Pos,
    pub head: Pos,
    pub dirty: bool,
    pub path: Option<String>,
    pub file_name: String,
    pub line_ending: &'static str,
    pub language: Option<&'static str>,
    pub tabs: Vec<TabInfo>,
    pub find: Option<FindStatus>,
    pub brackets: Option<[Pos; 2]>,
    pub selected_chars: usize,
    pub external_change: bool,
    pub word_under_cursor: Option<String>,
    pub indent: Option<String>,
    pub extra_selections: Vec<[Pos; 2]>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub text: String,
    pub spans: Vec<Span>,
    /// Char column ranges `from..to` of active find matches on this line.
    pub matches: Vec<(usize, usize)>,
    /// Char column ranges `from..to` of identifier occurrences matching the word under cursor.
    pub word_highlights: Vec<(usize, usize)>,
}

#[derive(Debug, Serialize)]
pub struct CutResult {
    pub text: String,
    pub state: ViewState,
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(ca), Ok(cb)) if ca == cb
        )
}

fn file_name(path: Option<&Path>) -> String {
    path.and_then(|p| p.file_name())
        .map_or_else(|| "untitled".into(), |n| n.to_string_lossy().into_owned())
}

fn whole_word_ranges(line: &str, word: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let word_chars = word.chars().count();
    let mut byte_idx = 0;
    while let Some(rel) = line[byte_idx..].find(word) {
        let start_b = byte_idx + rel;
        let end_b = start_b + word.len();
        let before_ok = line[..start_b]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word(c));
        let after_ok = line[end_b..].chars().next().is_none_or(|c| !is_word(c));
        if before_ok && after_ok {
            let from = line[..start_b].chars().count();
            out.push((from, from + word_chars));
        }
        byte_idx = end_b;
    }
    out
}

impl App {
    pub fn new() -> Self {
        Self {
            tabs: vec![Tab::new(1, Document::new())],
            active: 0,
            next_id: 2,
            find: None,
            find_rev: 0,
            find_cache: RefCell::new(None),
            startup_folder: None,
        }
    }

    /// Opens files passed on the command line and remembers the last directory
    /// argument as the initial project folder. Flags (`-...`) and missing paths are ignored.
    pub fn open_startup_args(
        &mut self,
        args: impl IntoIterator<Item = PathBuf>,
    ) -> Option<PathBuf> {
        let mut folder: Option<PathBuf> = None;
        for path in args {
            if path.to_string_lossy().starts_with('-') {
                continue;
            }
            if path.is_dir() {
                let resolved = std::fs::canonicalize(&path).unwrap_or(path);
                folder = Some(resolved);
            } else if path.is_file() {
                let _ = self.open(path);
            }
        }
        self.startup_folder = folder.as_ref().map(|p| p.to_string_lossy().into_owned());
        folder
    }

    pub fn startup_folder(&self) -> Option<&str> {
        self.startup_folder.as_deref()
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn apply(&mut self, action: Action) {
        let find = &mut self.find;
        let tab = &mut self.tabs[self.active];
        let ed = &mut tab.doc.editor;
        match action {
            Action::Insert { text } => ed.insert(&text),
            Action::TypeChar { ch } => ed.type_char(ch),
            Action::Newline => ed.newline(),
            Action::Indent { width } => ed.indent(width),
            Action::Outdent { width } => ed.outdent(width),
            Action::ToggleComment => {
                if let Some(prefix) = tab.syntax.as_ref().and_then(|s| s.lang().line_comment()) {
                    ed.toggle_comment(prefix);
                }
            }
            Action::MoveLinesUp => ed.move_selected_lines(true),
            Action::MoveLinesDown => ed.move_selected_lines(false),
            Action::DuplicateLines => ed.duplicate_lines(),
            Action::DeleteLines => ed.delete_lines(),
            Action::Backspace => ed.backspace(),
            Action::DeleteForward => ed.delete_forward(),
            Action::DeleteWordLeft => ed.delete_word_left(),
            Action::DeleteWordRight => ed.delete_word_right(),
            Action::Move { motion, extend } => ed.move_cursor(motion, extend),
            Action::Page { lines, extend } => ed.move_lines(lines, extend),
            Action::SelectAll => ed.select_all(),
            Action::Collapse => ed.collapse(),
            Action::SelectNextOccurrence => ed.select_next_occurrence(),
            Action::Undo => {
                ed.undo();
            }
            Action::Redo => {
                ed.redo();
            }
            Action::Click { line, col, extend } => {
                let offset = ed.offset_at(line, col);
                if extend {
                    ed.extend_to(offset);
                } else {
                    ed.set_cursor(offset);
                }
            }
            Action::AddCursor { line, col } => {
                let offset = ed.offset_at(line, col);
                ed.add_cursor_at(offset);
            }
            Action::SelectWord { line, col } => {
                let offset = ed.offset_at(line, col);
                ed.select_word_at(offset);
            }
            Action::SelectLine { line } => ed.select_line_at(line),
            Action::SetFind {
                query,
                case_sensitive,
                whole_word,
                regex,
            } => {
                let opts = FindOptions {
                    case_sensitive,
                    whole_word,
                    regex,
                };
                ed.set_cursor(ed.selection().range().start);
                ed.find_next_with(&query, opts, false);
                self.find_rev += 1;
                *find = Some(FindQuery {
                    query,
                    opts,
                    rev: self.find_rev,
                });
            }
            Action::FindNext { backwards } => {
                if let Some(f) = find {
                    ed.find_next_with(&f.query, f.opts, backwards);
                }
            }
            Action::Replace { replacement } => {
                if let Some(f) = find {
                    ed.replace_next_with(&f.query, &replacement, f.opts);
                }
            }
            Action::ReplaceAll { replacement } => {
                if let Some(f) = find {
                    ed.replace_all_with(&f.query, &replacement, f.opts);
                }
            }
            Action::CloseFind => {
                *find = None;
                *self.find_cache.borrow_mut() = None;
            }
            Action::ToggleLineEnding => ed.toggle_line_ending(),
        }
        tab.sync();
    }

    /// Borrows the cached find matches for the active tab, recomputing only when
    /// the tab, buffer version, query, or case-sensitivity changed.
    fn with_find_matches<R>(&self, f: impl FnOnce(&[Range<usize>], u64) -> R) -> Option<R> {
        let fq = self.find.as_ref()?;
        let tab = self.tab();
        let buf = tab.doc.editor.buffer();
        let version = tab.effective_version();
        let mut cache = self.find_cache.borrow_mut();
        let valid = cache.as_ref().is_some_and(|c| {
            c.tab_id == tab.id && c.version == version && c.opts == fq.opts && c.query == fq.query
        });
        if !valid {
            *cache = Some(FindCache {
                tab_id: tab.id,
                version,
                query: fq.query.clone(),
                opts: fq.opts,
                matches: buf.find_with(&fq.query, fq.opts),
            });
        }
        cache.as_ref().map(|c| f(&c.matches, fq.rev))
    }

    pub fn view(&self) -> ViewState {
        let tab = self.tab();
        let ed = &tab.doc.editor;
        let buf = ed.buffer();
        let sel = ed.selection();
        let pos = |offset| {
            let (line, col) = ed.line_col(offset);
            Pos { line, col }
        };
        let path = tab.doc.path();
        let find = self.with_find_matches(|matches, rev| {
            let target = sel.range();
            let current = matches
                .binary_search_by_key(&target.start, |m| m.start)
                .ok()
                .filter(|&i| matches[i] == target);
            FindStatus {
                count: matches.len(),
                current,
                rev,
            }
        });
        ViewState {
            generation: tab.id,
            version: tab.effective_version(),
            line_count: buf.line_count(),
            anchor: pos(sel.anchor),
            head: pos(sel.head),
            dirty: tab.doc.is_dirty(),
            path: path.map(|p| p.to_string_lossy().into_owned()),
            file_name: file_name(path),
            line_ending: match buf.line_ending() {
                LineEnding::Lf => "LF",
                LineEnding::Crlf => "CRLF",
            },
            language: tab.syntax.as_ref().map(|s| s.lang().name()),
            tabs: self
                .tabs
                .iter()
                .map(|t| TabInfo {
                    id: t.id,
                    file_name: file_name(t.doc.path()),
                    path: t.doc.path().map(|p| p.to_string_lossy().into_owned()),
                    dirty: t.doc.is_dirty(),
                })
                .collect(),
            find,
            brackets: ed.matching_brackets().map(|(a, b)| [pos(a), pos(b)]),
            selected_chars: sel.range().len(),
            external_change: tab.doc.has_external_change(),
            word_under_cursor: if self.find.is_none() {
                ed.word_under_cursor()
            } else {
                None
            },
            indent: buf.indent_style().map(|s| match s {
                IndentStyle::Tabs => "Tabs".to_string(),
                IndentStyle::Spaces(w) => format!("Spaces: {w}"),
            }),
            extra_selections: ed
                .extra_selections()
                .iter()
                .map(|s| [pos(s.anchor), pos(s.head)])
                .collect(),
        }
    }

    /// Lines `start..end` without line breaks, with highlight spans and find matches.
    /// `end` is clamped.
    pub fn lines(&self, start: usize, end: usize) -> Vec<Line> {
        let tab = self.tab();
        let buf = tab.doc.editor.buffer();
        let end = end.min(buf.line_count());
        if start >= end {
            return Vec::new();
        }
        let mut spans = tab
            .syntax
            .as_ref()
            .map(|s| s.highlight(buf.rope(), start, end))
            .unwrap_or_default()
            .into_iter();
        let mut per_line_matches: Vec<Vec<(usize, usize)>> = vec![Vec::new(); end - start];
        let range_start = buf.line_to_char(start).unwrap_or(0);
        let range_end = buf.line_to_char(end).unwrap_or_else(|| buf.len_chars());
        self.with_find_matches(|matches, _| {
            let first = matches.partition_point(|m| m.end <= range_start);
            for m in &matches[first..] {
                if m.start >= range_end {
                    break;
                }
                let s = m.start.max(range_start);
                let e = m.end.min(range_end);
                if s >= e {
                    continue;
                }
                let first_line = buf.char_to_line(s).unwrap_or(start);
                let last_line = buf.char_to_line(e - 1).unwrap_or(first_line);
                for line in first_line.max(start)..=last_line.min(end - 1) {
                    let ls = buf.line_to_char(line).unwrap_or(0);
                    let ll = buf.line_len(line).unwrap_or(0);
                    let from = s.saturating_sub(ls).min(ll);
                    let to = (e - ls).min(ll);
                    if to > from {
                        per_line_matches[line - start].push((from, to));
                    }
                }
            }
        });
        let active_word = if self.find.is_none() {
            tab.doc.editor.word_under_cursor()
        } else {
            None
        };
        let mut matches_iter = per_line_matches.into_iter();
        (start..end)
            .filter_map(|i| buf.line(i))
            .map(|text| {
                let word_highlights = active_word
                    .as_deref()
                    .map(|w| whole_word_ranges(&text, w))
                    .unwrap_or_default();
                Line {
                    text,
                    spans: spans.next().unwrap_or_default(),
                    matches: matches_iter.next().unwrap_or_default(),
                    word_highlights,
                }
            })
            .collect()
    }

    pub fn new_tab(&mut self) {
        let id = self.new_id();
        self.tabs.push(Tab::new(id, Document::new()));
        self.active = self.tabs.len() - 1;
    }

    /// Checks if `path` is already open and switches to it, returning `true`.
    fn switch_to_open_path(&mut self, path: &Path) -> bool {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.doc.path().is_some_and(|p| same_path(p, path)))
        {
            self.active = i;
            true
        } else {
            false
        }
    }

    /// Inserts a pre-loaded `(Document, Option<Syntax>)` tab into `App`.
    fn insert_loaded_tab(&mut self, doc: Document, syntax: Option<Syntax>) {
        let tab = Tab {
            id: self.new_id(),
            doc,
            syntax,
            reload_rev: 0,
        };
        if self.tab().pristine() {
            self.tabs[self.active] = tab;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
    }

    /// Opens `path` in a tab. Switches to it if it's already open, and reuses the
    /// active tab if that's an empty untitled one.
    pub fn open(&mut self, path: PathBuf) -> Result<(), FileError> {
        if self.switch_to_open_path(&path) {
            return Ok(());
        }
        let doc = Document::open(path)?;
        let syntax = doc
            .path()
            .and_then(Lang::from_path)
            .map(|lang| Syntax::new(lang, doc.editor.buffer().rope()));
        self.insert_loaded_tab(doc, syntax);
        Ok(())
    }

    /// Closes a tab without asking; the frontend prompts about unsaved changes first.
    /// Closing the last tab leaves an empty untitled one.
    pub fn close_tab(&mut self, id: u64) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            let id = self.new_id();
            self.tabs.push(Tab::new(id, Document::new()));
        }
        if i < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
    }

    pub fn switch_tab(&mut self, id: u64) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            self.active = i;
        }
    }

    pub fn save(&mut self) -> Result<(), FileError> {
        self.tab_mut().doc.save()
    }

    pub fn save_as(&mut self, path: PathBuf) -> Result<(), FileError> {
        let tab = self.tab_mut();
        tab.doc.save_as(path)?;
        tab.detect_language();
        Ok(())
    }

    pub fn selected_text(&self) -> String {
        self.tab().doc.editor.selected_text()
    }

    pub fn cut(&mut self) -> String {
        let tab = self.tab_mut();
        let text = tab.doc.editor.cut();
        tab.sync();
        text
    }

    /// Checks every open tab against disk. Clean changed files reload automatically;
    /// dirty changed files flag `external_change`. Returns true if anything changed.
    pub fn sync_disk(&mut self) -> bool {
        let mut changed = false;
        for tab in &mut self.tabs {
            let was_conflict = tab.doc.has_external_change();
            match tab.doc.sync_from_disk() {
                Ok(DiskSync::Reloaded) => {
                    tab.reparse();
                    changed = true;
                }
                Ok(DiskSync::Conflict) if !was_conflict => {
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }

    /// Force-reloads the active tab from disk and rebuilds its syntax tree.
    pub fn reload_active(&mut self) -> Result<(), FileError> {
        let tab = self.tab_mut();
        tab.doc.reload()?;
        tab.reparse();
        Ok(())
    }

    pub fn symbols(&self) -> Vec<syntax::Symbol> {
        let tab = self.tab();
        tab.syntax
            .as_ref()
            .map(|s| s.symbols(tab.doc.editor.buffer().rope()))
            .unwrap_or_default()
    }

    pub fn scopes(&self, line: usize) -> Vec<syntax::ScopeHeader> {
        let tab = self.tab();
        tab.syntax
            .as_ref()
            .map(|s| s.enclosing_scopes(tab.doc.editor.buffer().rope(), line))
            .unwrap_or_default()
    }

    /// Highlighted lines `start..end` for any open tab by `id` (used by split pane).
    pub fn lines_for_tab(&self, id: u64, start: usize, end: usize) -> Vec<Line> {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return Vec::new();
        };
        let buf = tab.doc.editor.buffer();
        let end = end.min(buf.line_count());
        if start >= end {
            return Vec::new();
        }
        let mut spans = tab
            .syntax
            .as_ref()
            .map(|s| s.highlight(buf.rope(), start, end))
            .unwrap_or_default()
            .into_iter();
        (start..end)
            .filter_map(|i| buf.line(i))
            .map(|text| Line {
                text,
                spans: spans.next().unwrap_or_default(),
                matches: Vec::new(),
                word_highlights: Vec::new(),
            })
            .collect()
    }

    /// Opens a new untitled tab pre-populated with `text` (e.g. git diff review).
    pub fn new_scratch(&mut self, text: &str) {
        let id = self.new_id();
        let mut doc = Document::new();
        doc.editor.insert(text);
        doc.editor.set_cursor(0);
        self.tabs.push(Tab::new(id, doc));
        self.active = self.tabs.len() - 1;
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

// --- Tauri commands: lock, delegate, return state. No logic here. ---

type AppState<'a> = State<'a, Mutex<App>>;
type TermState<'a> = State<'a, Mutex<TerminalManager>>;
type LspState<'a> = State<'a, Arc<Mutex<lsp::LspManager>>>;

fn lock<'a, T>(state: &'a State<'a, Mutex<T>>) -> std::sync::MutexGuard<'a, T> {
    // A panic in one command must not brick the window; the data is still usable.
    state.lock().unwrap_or_else(|e| e.into_inner())
}

fn with_view(app: AppState, f: impl FnOnce(&mut App)) -> ViewState {
    let mut app = lock(&app);
    f(&mut app);
    app.view()
}

fn try_view(
    app: AppState,
    f: impl FnOnce(&mut App) -> Result<(), FileError>,
) -> Result<ViewState, String> {
    let mut app = lock(&app);
    f(&mut app).map_err(|e| e.to_string())?;
    Ok(app.view())
}

#[tauri::command]
fn state(app: AppState) -> ViewState {
    lock(&app).view()
}

#[tauri::command]
fn startup_folder(app: AppState) -> Option<String> {
    lock(&app).startup_folder().map(str::to_owned)
}

#[tauri::command]
fn lines(app: AppState, start: usize, end: usize) -> Vec<Line> {
    lock(&app).lines(start, end)
}

#[tauri::command]
fn tab_lines(app: AppState, id: u64, start: usize, end: usize) -> Vec<Line> {
    lock(&app).lines_for_tab(id, start, end)
}

#[tauri::command]
fn edit(app: AppState, action: Action) -> ViewState {
    with_view(app, |a| a.apply(action))
}

#[tauri::command]
fn copy(app: AppState) -> String {
    lock(&app).selected_text()
}

#[tauri::command]
fn cut(app: AppState) -> CutResult {
    let mut app = lock(&app);
    let text = app.cut();
    CutResult {
        text,
        state: app.view(),
    }
}

#[tauri::command]
fn new_tab(app: AppState) -> ViewState {
    with_view(app, App::new_tab)
}

#[tauri::command]
fn close_tab(app: AppState, id: u64) -> ViewState {
    with_view(app, |a| a.close_tab(id))
}

#[tauri::command]
fn switch_tab(app: AppState, id: u64) -> ViewState {
    with_view(app, |a| a.switch_tab(id))
}

#[tauri::command]
async fn open(app: AppState<'_>, path: PathBuf) -> Result<ViewState, String> {
    {
        let mut guard = lock(&app);
        if guard.switch_to_open_path(&path) {
            return Ok(guard.view());
        }
    }
    // Read file and run initial tree-sitter parse off the UI thread.
    let (doc, syntax) = tauri::async_runtime::spawn_blocking(move || {
        let doc = Document::open(path)?;
        let syntax = doc
            .path()
            .and_then(Lang::from_path)
            .map(|lang| Syntax::new(lang, doc.editor.buffer().rope()));
        Ok::<_, FileError>((doc, syntax))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    let mut guard = lock(&app);
    guard.insert_loaded_tab(doc, syntax);
    Ok(guard.view())
}

#[tauri::command]
fn save(app: AppState) -> Result<ViewState, String> {
    try_view(app, App::save)
}

#[tauri::command]
fn save_as(app: AppState, path: PathBuf) -> Result<ViewState, String> {
    try_view(app, |a| a.save_as(path))
}

#[tauri::command]
async fn list_dir(path: PathBuf) -> Result<Vec<tree::Entry>, String> {
    tauri::async_runtime::spawn_blocking(move || tree::list_dir(&path).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn create_file(path: PathBuf) -> Result<(), String> {
    tree::create_file(&path).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_dir(path: PathBuf) -> Result<(), String> {
    tree::create_dir(&path).map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_path(from: PathBuf, to: PathBuf) -> Result<(), String> {
    tree::rename_path(&from, &to).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_path(path: PathBuf) -> Result<(), String> {
    tree::delete_path(&path).map_err(|e| e.to_string())
}

/// Async so the file walk runs off the main thread and the window stays responsive.
#[tauri::command]
async fn search(root: PathBuf, query: String) -> Vec<search::Hit> {
    tauri::async_runtime::spawn_blocking(move || search::search(&root, &query, 200))
        .await
        .unwrap_or_default()
}

fn settings_path(handle: &AppHandle) -> Result<PathBuf, String> {
    let dir = handle.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

#[tauri::command]
fn settings(handle: AppHandle) -> Result<settings::Settings, String> {
    settings::load(&settings_path(&handle)?)
}

/// Opens settings.json in a tab, writing the defaults first if it doesn't exist.
#[tauri::command]
fn open_settings(handle: AppHandle, app: AppState) -> Result<ViewState, String> {
    let path = settings_path(&handle)?;
    settings::ensure(&path).map_err(|e| e.to_string())?;
    try_view(app, |a| a.open(path))
}

#[tauri::command]
fn term_spawn(
    handle: AppHandle,
    terms: TermState,
    kind: TermKind,
    cwd: Option<PathBuf>,
    cols: u16,
    rows: u16,
) -> Result<u64, String> {
    let agent_cmd = if kind == TermKind::Claude {
        settings_path(&handle)
            .ok()
            .and_then(|p| settings::load(&p).ok())
            .map(|s| s.agent_command)
    } else {
        None
    };
    lock(&terms).spawn_with_agent(
        kind,
        cwd.as_deref(),
        cols,
        rows,
        agent_cmd.as_deref(),
        move |ev| {
            let _ = handle.emit("term-event", ev);
        },
    )
}

#[tauri::command]
fn term_write(terms: TermState, id: u64, data: String) -> Result<(), String> {
    lock(&terms).write(id, &data)
}

#[tauri::command]
fn term_resize(terms: TermState, id: u64, cols: u16, rows: u16) -> Result<(), String> {
    lock(&terms).resize(id, cols, rows)
}

#[tauri::command]
fn term_close(terms: TermState, id: u64) {
    lock(&terms).close(id);
}

#[tauri::command]
fn claude_available() -> bool {
    terminal::find_claude().is_some()
}

#[tauri::command]
fn sync_disk(app: AppState) -> Option<ViewState> {
    let mut app = lock(&app);
    app.sync_disk().then(|| app.view())
}

#[tauri::command]
fn reload_active(app: AppState) -> Result<ViewState, String> {
    try_view(app, App::reload_active)
}

#[tauri::command]
fn symbols(app: AppState) -> Vec<syntax::Symbol> {
    lock(&app).symbols()
}

#[tauri::command]
fn scopes(app: AppState, line: usize) -> Vec<syntax::ScopeHeader> {
    lock(&app).scopes(line)
}

#[tauri::command]
fn new_scratch(app: AppState, text: String) -> ViewState {
    with_view(app, |a| a.new_scratch(&text))
}

#[tauri::command]
async fn git_status(root: PathBuf) -> git::RepoStatus {
    tauri::async_runtime::spawn_blocking(move || git::repo_status(&root))
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn git_diff(path: PathBuf) -> Vec<git::LineDiff> {
    tauri::async_runtime::spawn_blocking(move || git::file_diff(&path))
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn git_diff_text(path: PathBuf) -> String {
    tauri::async_runtime::spawn_blocking(move || git::diff_text(&path))
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn git_revert_file(path: PathBuf) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || git::revert_file(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn lsp_sync(
    app: AppState<'_>,
    lsp: LspState<'_>,
    handle: AppHandle,
    root: Option<PathBuf>,
) -> Result<(), String> {
    let info = {
        let app = lock(&app);
        let tab = app.tab();
        let lang = tab.syntax.as_ref().map(|s| s.lang());
        let path = tab.doc.path().map(Path::to_path_buf);
        let text = tab.doc.editor.buffer().text();
        let version = tab.effective_version() as i64;
        lang.zip(path).map(|(l, p)| (l, p, text, version))
    };
    let Some((lang, path, text, version)) = info else {
        return Ok(());
    };
    let lsp = Arc::clone(&lsp);
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let on_diag = Arc::new(move |ev: lsp::DiagnosticsEvent| {
            let _ = handle.emit("lsp-diagnostics", ev);
        });
        lsp.lock().unwrap_or_else(|e| e.into_inner()).sync_document(
            lang,
            root.as_deref(),
            &path,
            &text,
            version,
            on_diag,
        );
    })
    .await;
    Ok(())
}

#[tauri::command]
async fn lsp_definition(
    app: AppState<'_>,
    lsp: LspState<'_>,
) -> Result<Option<lsp::Location>, String> {
    let info = {
        let app = lock(&app);
        let tab = app.tab();
        let lang = tab.syntax.as_ref().map(|s| s.lang());
        let path = tab.doc.path().map(Path::to_path_buf);
        let (line, col) = tab.doc.editor.cursor();
        lang.zip(path).map(|(l, p)| (l, p, line, col))
    };
    let Some((lang, path, line, col)) = info else {
        return Ok(None);
    };
    let lsp = Arc::clone(&lsp);
    Ok(tauri::async_runtime::spawn_blocking(move || {
        lsp.lock()
            .unwrap_or_else(|e| e.into_inner())
            .definition(lang, &path, line, col)
    })
    .await
    .ok()
    .flatten())
}

#[tauri::command]
async fn lsp_hover(app: AppState<'_>, lsp: LspState<'_>) -> Result<Option<String>, String> {
    let info = {
        let app = lock(&app);
        let tab = app.tab();
        let lang = tab.syntax.as_ref().map(|s| s.lang());
        let path = tab.doc.path().map(Path::to_path_buf);
        let (line, col) = tab.doc.editor.cursor();
        lang.zip(path).map(|(l, p)| (l, p, line, col))
    };
    let Some((lang, path, line, col)) = info else {
        return Ok(None);
    };
    let lsp = Arc::clone(&lsp);
    Ok(tauri::async_runtime::spawn_blocking(move || {
        lsp.lock()
            .unwrap_or_else(|e| e.into_inner())
            .hover(lang, &path, line, col)
    })
    .await
    .ok()
    .flatten())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut app = App::new();
    app.open_startup_args(std::env::args_os().skip(1).map(PathBuf::from));
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(app))
        .manage(Mutex::new(TerminalManager::new()))
        .manage(Arc::new(Mutex::new(lsp::LspManager::new())))
        .invoke_handler(tauri::generate_handler![
            state,
            startup_folder,
            lines,
            tab_lines,
            edit,
            copy,
            cut,
            new_tab,
            close_tab,
            switch_tab,
            open,
            save,
            save_as,
            list_dir,
            settings,
            open_settings,
            create_file,
            create_dir,
            rename_path,
            delete_path,
            search,
            term_spawn,
            term_write,
            term_resize,
            term_close,
            claude_available,
            sync_disk,
            reload_active,
            symbols,
            scopes,
            new_scratch,
            git_status,
            git_diff,
            git_diff_text,
            git_revert_file,
            lsp_sync,
            lsp_definition,
            lsp_hover
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn action(json: &str) -> Action {
        serde_json::from_str(json).unwrap()
    }

    fn tmp_file(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hyper-lib-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        fs::write(&p, text).unwrap();
        p
    }

    fn texts(app: &App, start: usize, end: usize) -> Vec<String> {
        app.lines(start, end).into_iter().map(|l| l.text).collect()
    }

    fn tab_names(app: &App) -> Vec<String> {
        app.view().tabs.into_iter().map(|t| t.file_name).collect()
    }

    #[test]
    fn new_app_is_one_empty_untitled_tab() {
        let v = App::new().view();
        assert_eq!(v.line_count, 1);
        assert_eq!(v.file_name, "untitled");
        assert_eq!(v.path, None);
        assert!(!v.dirty);
        assert_eq!(v.line_ending, "LF");
        assert_eq!(v.head, Pos { line: 0, col: 0 });
        assert_eq!(v.tabs.len(), 1);
        assert_eq!(v.language, None);
        assert_eq!(v.find, None);
    }

    #[test]
    fn actions_deserialize_from_frontend_json() {
        let mut app = App::new();
        app.apply(action(r#"{"type":"insert","text":"ab\ncd"}"#));
        app.apply(action(
            r#"{"type":"move","motion":"lineStart","extend":true}"#,
        ));
        let v = app.view();
        assert_eq!(v.anchor, Pos { line: 1, col: 2 });
        assert_eq!(v.head, Pos { line: 1, col: 0 });
        assert!(v.dirty);
        app.apply(action(r#"{"type":"undo"}"#));
        assert!(!app.view().dirty);
        app.apply(action(
            r#"{"type":"setFind","query":"x","caseSensitive":true}"#,
        ));
        app.apply(action(r#"{"type":"replaceAll","replacement":"y"}"#));
        app.apply(action(r#"{"type":"findNext","backwards":true}"#));
        app.apply(action(r#"{"type":"closeFind"}"#));
    }

    #[test]
    fn click_clamps_and_extends() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "abc\nde".into(),
        });
        app.apply(Action::Click {
            line: 0,
            col: 99,
            extend: false,
        });
        assert_eq!(app.view().head, Pos { line: 0, col: 3 });
        app.apply(Action::Click {
            line: 9,
            col: 1,
            extend: true,
        });
        let v = app.view();
        assert_eq!(v.anchor, Pos { line: 0, col: 3 });
        assert_eq!(v.head, Pos { line: 1, col: 1 });
    }

    #[test]
    fn lines_by_range_clamps_end() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "a\nb\nc".into(),
        });
        assert_eq!(texts(&app, 1, 3), ["b", "c"]);
        assert_eq!(texts(&app, 2, 99), ["c"]);
        assert!(app.lines(5, 9).is_empty());
        assert!(
            app.lines(0, 3).iter().all(|l| l.spans.is_empty()),
            "plain text"
        );
    }

    #[test]
    fn python_file_gets_highlighted_lines() {
        let p = tmp_file("hello.py", "def f():\n    return 1\n");
        let mut app = App::new();
        app.open(p).unwrap();
        assert_eq!(app.view().language, Some("Python"));
        let lines = app.lines(0, 2);
        assert_eq!(lines[0].spans[0], (0, 3, "keyword"));
        // Edits keep highlighting in sync.
        app.apply(Action::Insert { text: "# ".into() });
        assert_eq!(app.lines(0, 1)[0].spans[0], (0, 10, "comment"));
    }

    #[test]
    fn save_as_with_an_extension_turns_on_highlighting() {
        let p = tmp_file("out.rs", "");
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "fn x() {}".into(),
        });
        app.save_as(p.clone()).unwrap();
        let v = app.view();
        assert!(!v.dirty);
        assert_eq!(v.file_name, "out.rs");
        assert_eq!(v.language, Some("Rust"));
        assert_eq!(app.lines(0, 1)[0].spans[0].2, "keyword");
        assert_eq!(fs::read_to_string(p).unwrap(), "fn x() {}");
    }

    // --- tabs ---

    #[test]
    fn open_reuses_an_empty_untitled_tab() {
        let p = tmp_file("win.txt", "x\r\ny\r\n");
        let mut app = App::new();
        let g0 = app.view().generation;
        app.open(p.clone()).unwrap();
        let v = app.view();
        assert_eq!(v.tabs.len(), 1);
        assert_ne!(v.generation, g0, "new document, new id");
        assert_eq!(v.file_name, "win.txt");
        assert_eq!(v.path.as_deref(), p.to_str());
        assert_eq!(v.line_ending, "CRLF");
        assert_eq!(v.line_count, 3);
    }

    #[test]
    fn open_adds_a_tab_and_switches_to_an_already_open_file() {
        let a = tmp_file("a.txt", "A");
        let b = tmp_file("b.txt", "B");
        let mut app = App::new();
        app.open(a.clone()).unwrap();
        app.open(b).unwrap();
        assert_eq!(tab_names(&app), ["a.txt", "b.txt"]);
        assert_eq!(app.view().file_name, "b.txt");
        app.open(a).unwrap();
        assert_eq!(tab_names(&app), ["a.txt", "b.txt"], "no duplicate tab");
        assert_eq!(app.view().file_name, "a.txt");
    }

    #[test]
    fn open_deduplicates_equivalent_non_canonical_paths() {
        let a = tmp_file("canon.txt", "hi");
        let dir = a.parent().unwrap();
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let dotdot = sub.join("..").join("canon.txt");
        let mut app = App::new();
        app.open(a).unwrap();
        app.open(dotdot).unwrap();
        assert_eq!(app.view().tabs.len(), 1);
    }

    #[test]
    fn edits_stay_with_their_tab() {
        let mut app = App::new();
        app.apply(Action::Insert { text: "one".into() });
        app.new_tab();
        app.apply(Action::Insert { text: "two".into() });
        let ids: Vec<u64> = app.view().tabs.iter().map(|t| t.id).collect();
        app.switch_tab(ids[0]);
        assert_eq!(texts(&app, 0, 1), ["one"]);
        app.switch_tab(ids[1]);
        assert_eq!(texts(&app, 0, 1), ["two"]);
        assert!(app.view().tabs.iter().all(|t| t.dirty));
    }

    #[test]
    fn close_tab_picks_a_neighbor_and_never_leaves_zero_tabs() {
        let mut app = App::new();
        app.new_tab();
        app.new_tab();
        let ids: Vec<u64> = app.view().tabs.iter().map(|t| t.id).collect();
        app.switch_tab(ids[1]);
        app.close_tab(ids[1]);
        assert_eq!(app.view().generation, ids[2], "next tab slides into place");
        app.close_tab(ids[0]);
        assert_eq!(
            app.view().generation,
            ids[2],
            "closing an earlier tab keeps the active one"
        );
        app.close_tab(ids[2]);
        let v = app.view();
        assert_eq!(v.tabs.len(), 1);
        assert_eq!(v.file_name, "untitled");
        assert!(!ids.contains(&v.generation));
        app.close_tab(999); // unknown id is ignored
    }

    #[test]
    fn failed_open_keeps_current_document() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "keep".into(),
        });
        let g = app.view().generation;
        assert!(app.open(PathBuf::from("/definitely/not/here.txt")).is_err());
        assert_eq!(texts(&app, 0, 1), ["keep"]);
        assert_eq!(app.view().generation, g);
        assert_eq!(app.view().tabs.len(), 1);
    }

    // --- find ---

    #[test]
    fn find_status_counts_and_tracks_current_match() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "foo bar foo".into(),
        });
        app.apply(Action::Move {
            motion: Motion::DocStart,
            extend: false,
        });
        app.apply(Action::SetFind {
            query: "foo".into(),
            case_sensitive: true,
            whole_word: false,
            regex: false,
        });
        assert_eq!(
            app.view().find,
            Some(FindStatus {
                count: 2,
                current: Some(0),
                rev: 1,
            })
        );
        app.apply(Action::FindNext { backwards: false });
        assert_eq!(app.view().find.unwrap().current, Some(1));
        app.apply(Action::ReplaceAll {
            replacement: "baz".into(),
        });
        assert_eq!(texts(&app, 0, 1), ["baz bar baz"]);
        assert_eq!(app.view().find.unwrap().count, 0);
        app.apply(Action::CloseFind);
        assert_eq!(app.view().find, None);
    }

    #[test]
    fn typing_more_of_the_query_keeps_the_current_match() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "xx abc ab".into(),
        });
        app.apply(Action::Move {
            motion: Motion::DocStart,
            extend: false,
        });
        for q in ["a", "ab", "abc"] {
            app.apply(Action::SetFind {
                query: q.into(),
                case_sensitive: true,
                whole_word: false,
                regex: false,
            });
            assert_eq!(app.view().anchor, Pos { line: 0, col: 3 }, "query {q}");
        }
    }

    #[test]
    fn copy_and_cut_return_selected_text_and_sync_syntax() {
        let p = tmp_file("cut.py", "# def f():\n    pass\n");
        let mut app = App::new();
        app.open(p).unwrap();
        app.apply(Action::Move {
            motion: Motion::Right,
            extend: true,
        });
        app.apply(Action::Move {
            motion: Motion::Right,
            extend: true,
        });
        assert_eq!(app.selected_text(), "# ");
        assert_eq!(app.cut(), "# ");
        assert_eq!(texts(&app, 0, 1), ["def f():"]);
        assert_eq!(app.lines(0, 1)[0].spans[0], (0, 3, "keyword"));
    }

    #[test]
    fn select_word_and_select_line_actions() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "hello world\nsecond".into(),
        });
        app.apply(action(r#"{"type":"selectWord","line":0,"col":7}"#));
        assert_eq!(app.selected_text(), "world");
        app.apply(action(r#"{"type":"selectLine","line":0}"#));
        assert_eq!(app.selected_text(), "hello world\n");
    }

    #[test]
    fn delete_word_and_page_actions_deserialize() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "one two\nthree\nfour".into(),
        });
        app.apply(action(r#"{"type":"page","lines":-2,"extend":false}"#));
        assert_eq!(app.view().head, Pos { line: 0, col: 4 });
        app.apply(action(r#"{"type":"deleteWordRight"}"#));
        app.apply(action(
            r#"{"type":"move","motion":"lineEnd","extend":false}"#,
        ));
        app.apply(action(r#"{"type":"deleteWordLeft"}"#));
        assert_eq!(texts(&app, 0, 1), [""]);
    }

    #[test]
    fn lines_include_find_matches_for_visible_range_and_clear_on_close() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "foo bar foo\nno match\nFOO".into(),
        });
        app.apply(Action::Move {
            motion: Motion::DocStart,
            extend: false,
        });
        app.apply(Action::SetFind {
            query: "foo".into(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
        });
        let lines = app.lines(0, 3);
        assert_eq!(lines[0].matches, [(0, 3), (8, 11)]);
        assert!(lines[1].matches.is_empty());
        assert_eq!(lines[2].matches, [(0, 3)]);
        assert_eq!(app.lines(2, 3)[0].matches, [(0, 3)]);

        app.apply(Action::CloseFind);
        assert!(app.lines(0, 3).iter().all(|l| l.matches.is_empty()));
    }

    #[test]
    fn newline_indent_and_outdent_actions() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "  hello".into(),
        });
        app.apply(action(r#"{"type":"newline"}"#));
        assert_eq!(texts(&app, 0, 2), ["  hello", "  "]);
        app.apply(action(r#"{"type":"outdent","width":2}"#));
        assert_eq!(texts(&app, 0, 2), ["  hello", ""]);
        app.apply(action(r#"{"type":"indent","width":4}"#));
        assert_eq!(texts(&app, 0, 2), ["  hello", "    "]);
    }

    #[test]
    fn toggle_comment_uses_the_file_language() {
        let p = tmp_file("comment.py", "x = 1\n");
        let mut app = App::new();
        app.open(p).unwrap();
        app.apply(action(r#"{"type":"toggleComment"}"#));
        assert_eq!(texts(&app, 0, 1), ["# x = 1"]);
        assert_eq!(app.lines(0, 1)[0].spans[0].2, "comment");
        app.apply(action(r#"{"type":"toggleComment"}"#));
        assert_eq!(texts(&app, 0, 1), ["x = 1"]);
    }

    #[test]
    fn line_manipulation_actions_deserialize() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "a\nb".into(),
        });
        app.apply(action(r#"{"type":"moveLinesUp"}"#));
        assert_eq!(texts(&app, 0, 2), ["b", "a"]);
        app.apply(action(r#"{"type":"duplicateLines"}"#));
        assert_eq!(texts(&app, 0, 3), ["b", "b", "a"]);
        app.apply(action(r#"{"type":"moveLinesDown"}"#));
        assert_eq!(texts(&app, 0, 3), ["b", "a", "b"]);
        app.apply(action(r#"{"type":"deleteLines"}"#));
        assert_eq!(texts(&app, 0, 2), ["b", "a"]);
    }

    #[test]
    fn view_state_reports_matching_brackets() {
        let mut app = App::new();
        app.apply(Action::Insert { text: "{a}".into() });
        assert_eq!(
            app.view().brackets,
            Some([Pos { line: 0, col: 0 }, Pos { line: 0, col: 2 }])
        );
    }

    #[test]
    fn collapse_and_select_next_occurrence_actions() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "foo bar foo".into(),
        });
        app.apply(Action::Click {
            line: 0,
            col: 1,
            extend: false,
        });
        app.apply(action(r#"{"type":"selectNextOccurrence"}"#));
        assert_eq!(app.selected_text(), "foo");
        app.apply(action(r#"{"type":"selectNextOccurrence"}"#));
        assert_eq!(
            app.view().extra_selections,
            vec![[Pos { line: 0, col: 8 }, Pos { line: 0, col: 11 }]]
        );
        app.apply(action(r#"{"type":"collapse"}"#));
        assert!(app.view().extra_selections.is_empty());
        assert_eq!(app.selected_text(), "");
    }

    #[test]
    fn set_find_supports_whole_word_and_regex() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "cat scatter cat12".into(),
        });
        app.apply(Action::Move {
            motion: Motion::DocStart,
            extend: false,
        });
        app.apply(action(
            r#"{"type":"setFind","query":"cat","caseSensitive":false,"wholeWord":true}"#,
        ));
        assert_eq!(app.view().find.unwrap().count, 1);
        app.apply(action(
            r#"{"type":"setFind","query":"cat\\d+","caseSensitive":false,"regex":true}"#,
        ));
        assert_eq!(app.view().find.unwrap().count, 1);
        assert_eq!(app.selected_text(), "cat12");
    }

    #[test]
    fn view_state_reports_selected_chars_and_toggles_line_ending() {
        let mut app = App::new();
        app.apply(Action::Insert {
            text: "hello".into(),
        });
        assert_eq!(app.view().selected_chars, 0);
        app.apply(Action::SelectAll);
        assert_eq!(app.view().selected_chars, 5);
        assert_eq!(app.view().line_ending, "LF");
        app.apply(action(r#"{"type":"toggleLineEnding"}"#));
        assert_eq!(app.view().line_ending, "CRLF");
    }

    #[test]
    fn open_startup_args_opens_files_and_captures_folder() {
        let f = tmp_file("cli.rs", "fn main() {}");
        let dir = f.parent().unwrap().to_path_buf();
        let mut app = App::new();
        let folder = app.open_startup_args([
            PathBuf::from("--some-flag"),
            dir.clone(),
            f.clone(),
            dir.join("missing.txt"),
        ]);
        assert_eq!(tab_names(&app), ["cli.rs"]);
        assert!(folder.is_some());
        assert!(same_path(&folder.unwrap(), &dir));
    }

    #[test]
    fn sync_disk_reloads_clean_tab_and_rehighlights() {
        let p = tmp_file("agent.py", "x = 1\n");
        let mut app = App::new();
        app.open(p.clone()).unwrap();
        assert!(!app.sync_disk());
        std::thread::sleep(std::time::Duration::from_millis(25));
        fs::write(&p, "# agent edit\ndef hi(): pass\n").unwrap();
        assert!(app.sync_disk());
        assert_eq!(texts(&app, 0, 2), ["# agent edit", "def hi(): pass"]);
        assert_eq!(app.lines(0, 1)[0].spans[0].2, "comment");
    }
}
