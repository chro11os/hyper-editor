pub mod buffer;
pub mod editor;
pub mod file;
pub mod settings;
pub mod syntax;
pub mod tree;

use buffer::LineEnding;
use editor::Motion;
use file::{Document, FileError};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use syntax::{Lang, Span, Syntax};
use tauri::{AppHandle, Manager, State};

/// One open file: its document plus its parse tree (when the language is known).
struct Tab {
    /// Unique for the app's lifetime. The frontend keys its line cache on it.
    id: u64,
    doc: Document,
    syntax: Option<Syntax>,
}

impl Tab {
    fn new(id: u64, doc: Document) -> Self {
        let mut tab = Self {
            id,
            doc,
            syntax: None,
        };
        tab.detect_language();
        tab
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
    case_sensitive: bool,
}

/// Everything the window works on. Commands lock it, call one method, and
/// return the new `ViewState`.
pub struct App {
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    /// Set while the find bar is open.
    find: Option<FindQuery>,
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
    Backspace,
    DeleteForward,
    Move {
        motion: Motion,
        extend: bool,
    },
    SelectAll,
    Undo,
    Redo,
    /// Mouse click or drag. `col` is in chars and gets clamped to the line.
    Click {
        line: usize,
        col: usize,
        extend: bool,
    },
    /// Find bar input changed: remember the query, select the first match at or after the cursor.
    SetFind {
        query: String,
        case_sensitive: bool,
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
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub spans: Vec<Span>,
}

fn file_name(path: Option<&Path>) -> String {
    path.and_then(|p| p.file_name())
        .map_or("untitled".into(), |n| n.to_string_lossy().into_owned())
}

impl App {
    pub fn new() -> Self {
        Self {
            tabs: vec![Tab::new(1, Document::new())],
            active: 0,
            next_id: 2,
            find: None,
        }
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
            Action::Backspace => ed.backspace(),
            Action::DeleteForward => ed.delete_forward(),
            Action::Move { motion, extend } => ed.move_cursor(motion, extend),
            Action::SelectAll => ed.select_all(),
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
            Action::SetFind {
                query,
                case_sensitive,
            } => {
                ed.set_cursor(ed.selection().range().start);
                ed.find_next(&query, case_sensitive, false);
                *find = Some(FindQuery {
                    query,
                    case_sensitive,
                });
            }
            Action::FindNext { backwards } => {
                if let Some(f) = find {
                    ed.find_next(&f.query, f.case_sensitive, backwards);
                }
            }
            Action::Replace { replacement } => {
                if let Some(f) = find {
                    ed.replace_next(&f.query, &replacement, f.case_sensitive);
                }
            }
            Action::ReplaceAll { replacement } => {
                if let Some(f) = find {
                    ed.replace_all(&f.query, &replacement, f.case_sensitive);
                }
            }
            Action::CloseFind => *find = None,
        }
        tab.sync();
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
        // ponytail: counts matches over the whole file on every action while the find
        // bar is open. Cache per (version, query) if large files make typing slow.
        let find = self.find.as_ref().map(|f| {
            let matches = buf.find(&f.query, f.case_sensitive);
            FindStatus {
                count: matches.len(),
                current: matches.iter().position(|m| *m == sel.range()),
            }
        });
        ViewState {
            generation: tab.id,
            version: buf.version(),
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
        }
    }

    /// Lines `start..end` without line breaks, with highlight spans. `end` is clamped.
    pub fn lines(&self, start: usize, end: usize) -> Vec<Line> {
        let tab = self.tab();
        let buf = tab.doc.editor.buffer();
        let end = end.min(buf.line_count());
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
            })
            .collect()
    }

    pub fn new_tab(&mut self) {
        let id = self.new_id();
        self.tabs.push(Tab::new(id, Document::new()));
        self.active = self.tabs.len() - 1;
    }

    /// Opens `path` in a tab. Switches to it if it's already open, and reuses the
    /// active tab if that's an empty untitled one.
    // ponytail: "already open" compares paths as given, not canonicalized.
    pub fn open(&mut self, path: PathBuf) -> Result<(), FileError> {
        if let Some(i) = self.tabs.iter().position(|t| t.doc.path() == Some(&path)) {
            self.active = i;
            return Ok(());
        }
        let doc = Document::open(path)?;
        let tab = Tab::new(self.new_id(), doc);
        if self.tab().pristine() {
            self.tabs[self.active] = tab;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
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
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

// --- Tauri commands: lock, delegate, return state. No logic here. ---

type AppState<'a> = State<'a, Mutex<App>>;

fn lock<'a>(app: &'a AppState) -> std::sync::MutexGuard<'a, App> {
    // A panic in one command must not brick the window; the data is still usable.
    app.lock().unwrap_or_else(|e| e.into_inner())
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
fn lines(app: AppState, start: usize, end: usize) -> Vec<Line> {
    lock(&app).lines(start, end)
}

#[tauri::command]
fn edit(app: AppState, action: Action) -> ViewState {
    with_view(app, |a| a.apply(action))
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
fn open(app: AppState, path: PathBuf) -> Result<ViewState, String> {
    try_view(app, |a| a.open(path))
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
fn list_dir(path: PathBuf) -> Result<Vec<tree::Entry>, String> {
    tree::list_dir(&path).map_err(|e| e.to_string())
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(App::new()))
        .invoke_handler(tauri::generate_handler![
            state,
            lines,
            edit,
            new_tab,
            close_tab,
            switch_tab,
            open,
            save,
            save_as,
            list_dir,
            settings,
            open_settings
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
        });
        assert_eq!(
            app.view().find,
            Some(FindStatus {
                count: 2,
                current: Some(0)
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
            });
            assert_eq!(app.view().anchor, Pos { line: 0, col: 3 }, "query {q}");
        }
    }
}
