//! Lightweight JSON-RPC 2.0 LSP client over stdio. No Tauri dependency.
//! Auto-detects `rust-analyzer`, `typescript-language-server`, and `pyright-langserver`
//! on `PATH` and degrades silently when a server is not installed.

use crate::syntax::Lang;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub line: usize,
    pub start_col: usize,
    pub end_col: usize,
    /// 1 = Error, 2 = Warning, 3 = Information, 4 = Hint.
    pub severity: u8,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsEvent {
    pub path: String,
    pub items: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub path: String,
    pub line: usize,
    pub col: usize,
}

/// Encodes a JSON-RPC 2.0 message with `Content-Length` framing.
pub fn encode_message(val: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(val).unwrap_or_default();
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut out = Vec::with_capacity(header.len() + body.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&body);
    out
}

/// Reads one `Content-Length`-framed JSON-RPC 2.0 message. Returns `Ok(None)` on clean EOF.
pub fn read_message<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut content_len: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.eq_ignore_ascii_case("Content-Length")
        {
            content_len = v.trim().parse().ok();
        }
    }
    let Some(len) = content_len else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let val =
        serde_json::from_slice(&buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(val))
}

/// Converts a filesystem path into a `file://` URI.
pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let encoded = s.replace(' ', "%20");
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

/// Converts a `file://` URI back into a local filesystem path.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let decoded = rest
        .replace("%20", " ")
        .replace("%3A", ":")
        .replace("%3a", ":");
    // Windows URIs look like `file:///C:/foo/bar` -> strip leading `/` before drive letter.
    let normalized = if decoded.len() >= 3
        && decoded.starts_with('/')
        && decoded.as_bytes()[1].is_ascii_alphabetic()
        && decoded.as_bytes()[2] == b':'
    {
        &decoded[1..]
    } else {
        decoded.as_str()
    };
    Some(PathBuf::from(normalized))
}

fn lang_id(lang: Lang) -> &'static str {
    match lang {
        Lang::Rust => "rust",
        Lang::Python => "python",
        Lang::TypeScript => "typescript",
        Lang::Tsx => "typescriptreact",
        Lang::JavaScript => "javascript",
        Lang::Markdown => "markdown",
    }
}

fn server_spec(lang: Lang) -> Option<(&'static str, &'static [&'static str])> {
    match lang {
        Lang::Rust => Some(("rust-analyzer", &[])),
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => {
            Some(("typescript-language-server", &["--stdio"]))
        }
        Lang::Python => Some(("pyright-langserver", &["--stdio"])),
        Lang::Markdown => None,
    }
}

fn find_on_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    for dir in std::env::split_paths(&path_var) {
        for ext in exts {
            let candidate = dir.join(format!("{bin}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn parse_diagnostics(params: &Value) -> Option<DiagnosticsEvent> {
    let uri = params.get("uri")?.as_str()?;
    let path = uri_to_path(uri)?.to_string_lossy().into_owned();
    let arr = params.get("diagnostics")?.as_array()?;
    let mut items = Vec::with_capacity(arr.len());
    for d in arr {
        let range = d.get("range")?;
        let start = range.get("start")?;
        let end = range.get("end")?;
        let line = start.get("line")?.as_u64()? as usize;
        let start_col = start.get("character")?.as_u64()? as usize;
        let end_line = end.get("line")?.as_u64().unwrap_or(line as u64) as usize;
        let end_col = if end_line == line {
            end.get("character")?
                .as_u64()
                .unwrap_or(start_col as u64 + 1) as usize
        } else {
            start_col + 1
        };
        let severity = d.get("severity").and_then(Value::as_u64).unwrap_or(1) as u8;
        let message = d
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        items.push(Diagnostic {
            line,
            start_col,
            end_col: end_col.max(start_col + 1),
            severity,
            message,
        });
    }
    Some(DiagnosticsEvent { path, items })
}

pub fn parse_definition(result: &Value) -> Option<Location> {
    let loc = if let Some(arr) = result.as_array() {
        arr.first()?
    } else if result.is_object() {
        result
    } else {
        return None;
    };
    let uri = loc
        .get("uri")
        .or_else(|| loc.get("targetUri"))
        .and_then(Value::as_str)?;
    let start = loc
        .get("range")
        .or_else(|| loc.get("targetSelectionRange"))
        .or_else(|| loc.get("targetRange"))?
        .get("start")?;
    let line = start.get("line")?.as_u64()? as usize;
    let col = start.get("character")?.as_u64()? as usize;
    let path = uri_to_path(uri)?.to_string_lossy().into_owned();
    Some(Location { path, line, col })
}

pub fn parse_hover(result: &Value) -> Option<String> {
    let contents = result.get("contents")?;
    if let Some(s) = contents.as_str() {
        return Some(s.trim().to_string()).filter(|t| !t.is_empty());
    }
    if let Some(v) = contents.get("value").and_then(Value::as_str) {
        return Some(v.trim().to_string()).filter(|t| !t.is_empty());
    }
    if let Some(arr) = contents.as_array() {
        let joined = arr
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .or_else(|| item.get("value").and_then(Value::as_str))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let trimmed = joined.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    None
}

struct LspClient {
    _child: Child,
    stdin: Mutex<ChildStdin>,
    next_id: AtomicU64,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>>,
    opened: HashMap<String, i64>,
}

impl LspClient {
    fn spawn(
        bin: &Path,
        args: &[&str],
        root: Option<&Path>,
        on_diag: Arc<dyn Fn(DiagnosticsEvent) + Send + Sync>,
    ) -> io::Result<Self> {
        let mut cmd = Command::new(bin);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(r) = root {
            cmd.current_dir(r);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("missing lsp stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing lsp stdout"))?;

        let pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let pending_reader = Arc::clone(&pending);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(msg)) = read_message(&mut reader) {
                if let Some(id) = msg.get("id").and_then(Value::as_u64) {
                    if let Some(tx) = pending_reader
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&id)
                    {
                        let _ = tx.send(msg);
                    }
                } else if msg.get("method").and_then(Value::as_str)
                    == Some("textDocument/publishDiagnostics")
                    && let Some(params) = msg.get("params")
                    && let Some(ev) = parse_diagnostics(params)
                {
                    on_diag(ev);
                }
            }
        });

        let client = Self {
            _child: child,
            stdin: Mutex::new(stdin),
            next_id: AtomicU64::new(1),
            pending,
            opened: HashMap::new(),
        };

        let root_uri = root.map(path_to_uri);
        let _ = client.request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": root_uri,
                "capabilities": {
                    "textDocument": {
                        "publishDiagnostics": {},
                        "hover": { "contentFormat": ["plaintext", "markdown"] },
                        "definition": {}
                    }
                }
            }),
            Duration::from_secs(3),
        );
        let _ = client.notify("initialized", json!({}));
        Ok(client)
    }

    fn send(&self, msg: &Value) -> io::Result<()> {
        let bytes = encode_message(msg);
        let mut stdin = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
        stdin.write_all(&bytes)?;
        stdin.flush()
    }

    fn notify(&self, method: &str, params: Value) -> io::Result<()> {
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
    }

    fn request(&self, method: &str, params: Value, timeout: Duration) -> Option<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        if self
            .send(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params,
            }))
            .is_err()
        {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return None;
        }
        match rx.recv_timeout(timeout) {
            Ok(resp) => resp.get("result").cloned(),
            Err(_) => {
                self.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                None
            }
        }
    }
}

/// Manages lazily-started LSP servers keyed by language.
#[derive(Default)]
pub struct LspManager {
    clients: HashMap<Lang, LspClient>,
    unavailable: HashMap<Lang, bool>,
}

impl LspManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ensures the server for `lang` is running (if installed) and syncs `path`/`text`.
    pub fn sync_document(
        &mut self,
        lang: Lang,
        root: Option<&Path>,
        path: &Path,
        text: &str,
        version: i64,
        on_diag: Arc<dyn Fn(DiagnosticsEvent) + Send + Sync>,
    ) {
        if self.unavailable.get(&lang).copied().unwrap_or(false) {
            return;
        }
        if !self.clients.contains_key(&lang) {
            let Some((bin_name, args)) = server_spec(lang) else {
                self.unavailable.insert(lang, true);
                return;
            };
            let Some(bin) = find_on_path(bin_name) else {
                self.unavailable.insert(lang, true);
                return;
            };
            match LspClient::spawn(&bin, args, root, on_diag) {
                Ok(client) => {
                    self.clients.insert(lang, client);
                }
                Err(_) => {
                    self.unavailable.insert(lang, true);
                    return;
                }
            }
        }
        let Some(client) = self.clients.get_mut(&lang) else {
            return;
        };
        let uri = path_to_uri(path);
        if let Some(prev) = client.opened.get_mut(&uri) {
            let next_ver = (*prev + 1).max(version);
            *prev = next_ver;
            let _ = client.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": { "uri": uri, "version": next_ver },
                    "contentChanges": [{ "text": text }]
                }),
            );
        } else {
            client.opened.insert(uri.clone(), version);
            let _ = client.notify(
                "textDocument/didOpen",
                json!({
                    "textDocument": {
                        "uri": uri,
                        "languageId": lang_id(lang),
                        "version": version,
                        "text": text
                    }
                }),
            );
        }
    }

    pub fn definition(&self, lang: Lang, path: &Path, line: usize, col: usize) -> Option<Location> {
        let client = self.clients.get(&lang)?;
        let result = client.request(
            "textDocument/definition",
            json!({
                "textDocument": { "uri": path_to_uri(path) },
                "position": { "line": line, "character": col }
            }),
            Duration::from_secs(2),
        )?;
        parse_definition(&result)
    }

    pub fn hover(&self, lang: Lang, path: &Path, line: usize, col: usize) -> Option<String> {
        let client = self.clients.get(&lang)?;
        let result = client.request(
            "textDocument/hover",
            json!({
                "textDocument": { "uri": path_to_uri(path) },
                "position": { "line": line, "character": col }
            }),
            Duration::from_secs(2),
        )?;
        parse_hover(&result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn framing_round_trip_and_eof() {
        let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"});
        let encoded = encode_message(&msg);
        let mut cursor = Cursor::new(encoded);
        let decoded = read_message(&mut cursor).unwrap().unwrap();
        assert_eq!(decoded, msg);
        assert_eq!(read_message(&mut cursor).unwrap(), None);
    }

    #[test]
    fn uri_path_round_trip() {
        let unix = Path::new("/home/user/my project/main.rs");
        let uri = path_to_uri(unix);
        assert_eq!(uri, "file:///home/user/my%20project/main.rs");
        assert_eq!(uri_to_path(&uri).unwrap(), unix);

        let win = uri_to_path("file:///C:/Users/dev/app.ts").unwrap();
        assert_eq!(win, PathBuf::from("C:/Users/dev/app.ts"));
    }

    #[test]
    fn parse_diagnostics_definition_and_hover_payloads() {
        let diag_params = json!({
            "uri": "file:///C:/proj/src/lib.rs",
            "diagnostics": [{
                "range": {
                    "start": { "line": 4, "character": 8 },
                    "end": { "line": 4, "character": 15 }
                },
                "severity": 1,
                "message": "cannot find value `foo`"
            }]
        });
        let ev = parse_diagnostics(&diag_params).unwrap();
        assert_eq!(ev.path, "C:/proj/src/lib.rs");
        assert_eq!(ev.items.len(), 1);
        assert_eq!(ev.items[0].line, 4);
        assert_eq!(ev.items[0].start_col, 8);
        assert_eq!(ev.items[0].end_col, 15);
        assert_eq!(ev.items[0].severity, 1);

        let def = parse_definition(&json!([{
            "uri": "file:///C:/proj/src/lib.rs",
            "range": { "start": { "line": 12, "character": 4 }, "end": { "line": 12, "character": 10 } }
        }]))
        .unwrap();
        assert_eq!(
            def,
            Location {
                path: "C:/proj/src/lib.rs".into(),
                line: 12,
                col: 4,
            }
        );

        let hov = parse_hover(&json!({ "contents": { "kind": "markdown", "value": "fn main()" } }));
        assert_eq!(hov.as_deref(), Some("fn main()"));
    }
}
