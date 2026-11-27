//! Cross-platform PTY terminal & Claude CLI session manager.
//! No Tauri dependency; emits events through a callback so it's unit-tested directly.

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TermKind {
    Shell,
    Claude,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TermEvent {
    Output { id: u64, data: String },
    Exit { id: u64 },
}

struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

pub struct TerminalManager {
    sessions: HashMap<u64, Session>,
    next_id: u64,
}

impl TerminalManager {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            next_id: 1,
        }
    }

    /// Spawns a new interactive PTY session (default shell or agent CLI) and streams
    /// output/exit events to `on_event` from a background reader thread.
    pub fn spawn(
        &mut self,
        kind: TermKind,
        cwd: Option<&Path>,
        cols: u16,
        rows: u16,
        on_event: impl Fn(TermEvent) + Send + 'static,
    ) -> Result<u64, String> {
        self.spawn_with_agent(kind, cwd, cols, rows, None, on_event)
    }

    pub fn spawn_with_agent(
        &mut self,
        kind: TermKind,
        cwd: Option<&Path>,
        cols: u16,
        rows: u16,
        agent_cmd: Option<&str>,
        on_event: impl Fn(TermEvent) + Send + 'static,
    ) -> Result<u64, String> {
        let mut cmd = build_command(kind, agent_cmd)?;
        if let Some(dir) = cwd.filter(|d| d.is_dir()) {
            cmd.cwd(dir);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.max(1),
                cols: cols.max(1),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("couldn't open pty: {e}"))?;

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("couldn't spawn terminal: {e}"))?;
        // Drop the slave handle in the parent so EOF fires when the child exits.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("couldn't open pty reader: {e}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("couldn't open pty writer: {e}"))?;

        let id = self.next_id;
        self.next_id += 1;
        self.sessions.insert(
            id,
            Session {
                master: pair.master,
                writer,
                child,
            },
        );

        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut pending: Vec<u8> = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pending.extend_from_slice(&buf[..n]);
                        let data = drain_utf8(&mut pending);
                        if !data.is_empty() {
                            on_event(TermEvent::Output { id, data });
                        }
                    }
                }
            }
            if !pending.is_empty() {
                let data = String::from_utf8_lossy(&pending).into_owned();
                on_event(TermEvent::Output { id, data });
            }
            on_event(TermEvent::Exit { id });
        });

        Ok(id)
    }

    pub fn write(&mut self, id: u64, data: &str) -> Result<(), String> {
        let session = self
            .sessions
            .get_mut(&id)
            .ok_or_else(|| format!("terminal {id} not found"))?;
        session
            .writer
            .write_all(data.as_bytes())
            .and_then(|()| session.writer.flush())
            .map_err(|e| format!("couldn't write to terminal: {e}"))
    }

    pub fn resize(&mut self, id: u64, cols: u16, rows: u16) -> Result<(), String> {
        let session = self
            .sessions
            .get_mut(&id)
            .ok_or_else(|| format!("terminal {id} not found"))?;
        session
            .master
            .resize(PtySize {
                rows: rows.max(1),
                cols: cols.max(1),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("couldn't resize terminal: {e}"))
    }

    pub fn close(&mut self, id: u64) {
        self.sessions.remove(&id);
    }
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Drains valid UTF-8 from `pending`, leaving any trailing incomplete multi-byte
/// sequence in `pending` for the next read.
fn drain_utf8(pending: &mut Vec<u8>) -> String {
    let mut out = String::new();
    let mut consumed = 0;
    while consumed < pending.len() {
        match std::str::from_utf8(&pending[consumed..]) {
            Ok(valid) => {
                out.push_str(valid);
                consumed = pending.len();
                break;
            }
            Err(e) => {
                let valid_len = e.valid_up_to();
                if valid_len > 0 {
                    // SAFETY: `from_utf8` verified that this prefix is valid UTF-8.
                    if let Ok(valid) = std::str::from_utf8(&pending[consumed..consumed + valid_len])
                    {
                        out.push_str(valid);
                    }
                    consumed += valid_len;
                }
                if let Some(err_len) = e.error_len() {
                    out.push('\u{FFFD}');
                    consumed += err_len;
                } else {
                    // Incomplete multi-byte sequence at the end; wait for more bytes.
                    break;
                }
            }
        }
    }
    pending.drain(..consumed);
    out
}

fn build_command(kind: TermKind, agent_cmd: Option<&str>) -> Result<CommandBuilder, String> {
    match kind {
        TermKind::Shell => {
            let (program, args) = default_shell();
            let mut cmd = CommandBuilder::new(program);
            for arg in args {
                cmd.arg(arg);
            }
            Ok(cmd)
        }
        TermKind::Claude => {
            let raw = agent_cmd
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("claude");
            let mut parts = raw.split_whitespace();
            let prog = parts.next().unwrap_or("claude");
            let args: Vec<&str> = parts.collect();
            let resolved = if prog == "claude" {
                find_claude().ok_or_else(|| {
                    "Claude CLI not found on PATH. Install Claude Code, or set agentCommand in settings.json.".to_string()
                })?
            } else {
                find_executable(prog).ok_or_else(|| {
                    format!(
                        "Agent CLI `{prog}` not found on PATH. Check agentCommand in settings.json."
                    )
                })?
            };
            let mut cmd = if cfg!(windows)
                && resolved
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
            {
                let mut c = CommandBuilder::new("cmd.exe");
                c.arg("/C");
                c.arg(resolved);
                c
            } else {
                CommandBuilder::new(resolved)
            };
            for arg in args {
                cmd.arg(arg);
            }
            Ok(cmd)
        }
    }
}

/// Returns the user's preferred interactive shell program and args.
pub fn default_shell() -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        if let Some(pwsh) = find_executable("pwsh") {
            return (pwsh.to_string_lossy().into_owned(), vec!["-NoLogo".into()]);
        }
        if let Some(ps) = find_executable("powershell") {
            return (ps.to_string_lossy().into_owned(), vec!["-NoLogo".into()]);
        }
        let comspec = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
        (comspec, Vec::new())
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        (shell, Vec::new())
    }
}

/// Looks for `claude` on PATH or common user install locations.
pub fn find_claude() -> Option<PathBuf> {
    if let Some(p) = find_executable("claude") {
        return Some(p);
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let home = PathBuf::from(home);
    let candidates: &[&str] = if cfg!(windows) {
        &[".local/bin/claude.exe", ".claude/local/claude.exe"]
    } else {
        &[".local/bin/claude", ".claude/local/claude"]
    };
    candidates
        .iter()
        .map(|rel| home.join(rel))
        .find(|p| p.is_file())
}

/// Searches `PATH` for `name` (respecting `PATHEXT` on Windows).
pub fn find_executable(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path_var) {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        if cfg!(windows) {
            for ext in &exts {
                let candidate = dir.join(format!("{name}{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    fn default_shell_returns_non_empty_program() {
        let (prog, _) = default_shell();
        assert!(!prog.is_empty());
    }

    #[test]
    fn find_executable_handles_missing_binary() {
        assert!(find_executable("definitely_not_a_real_hyper_binary_12345").is_none());
    }

    #[test]
    fn drain_utf8_preserves_split_multibyte_sequences() {
        // '日' is [0xE6, 0x97, 0xA5].
        let mut pending = vec![b'a', 0xE6, 0x97];
        assert_eq!(drain_utf8(&mut pending), "a");
        assert_eq!(pending, [0xE6, 0x97]);
        pending.push(0xA5);
        assert_eq!(drain_utf8(&mut pending), "日");
        assert!(pending.is_empty());
    }

    #[test]
    fn spawn_write_resize_and_close_shell_session() {
        let mut mgr = TerminalManager::new();
        let (tx, rx) = mpsc::channel();
        let id = mgr
            .spawn(TermKind::Shell, None, 80, 24, move |ev| {
                let _ = tx.send(ev);
            })
            .expect("shell spawns");
        mgr.resize(id, 100, 30).expect("resize succeeds");
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut seen = String::new();
        let mut wrote_cmd = false;
        while Instant::now() < deadline {
            if let Ok(TermEvent::Output { data, .. }) = rx.recv_timeout(Duration::from_millis(200))
            {
                if data.contains("\x1b[6n") {
                    // Windows ConPTY / PSReadLine queries cursor position before prompting.
                    let _ = mgr.write(id, "\x1b[1;1R");
                }
                seen.push_str(&data);
                if !wrote_cmd {
                    wrote_cmd = true;
                    let _ = mgr.write(id, "echo HYPER_PTY_OK\r\n");
                }
                if seen.contains("HYPER_PTY_OK") {
                    break;
                }
            } else if !wrote_cmd {
                wrote_cmd = true;
                let _ = mgr.write(id, "echo HYPER_PTY_OK\r\n");
            }
        }
        mgr.close(id);
        assert!(
            seen.contains("HYPER_PTY_OK"),
            "expected echo output, got: {seen:?}"
        );
    }
}
