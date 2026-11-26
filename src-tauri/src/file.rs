//! A document: an editor tied to a file on disk. No Tauri dependency.

use crate::buffer::Buffer;
use crate::editor::Editor;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

#[derive(Debug)]
pub enum FileError {
    NotFound,
    PermissionDenied,
    NotUtf8,
    /// `save` on a document that has never had a path. Use `save_as`.
    NoPath,
    Io(io::Error),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "file not found"),
            Self::PermissionDenied => write!(f, "permission denied"),
            Self::NotUtf8 => write!(f, "file is not valid UTF-8"),
            Self::NoPath => write!(f, "document has no file path yet"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FileError {}

impl From<io::Error> for FileError {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound => Self::NotFound,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            io::ErrorKind::InvalidData => Self::NotUtf8,
            _ => Self::Io(e),
        }
    }
}

pub struct Document {
    pub editor: Editor,
    path: Option<PathBuf>,
    saved_version: u64,
}

impl Document {
    /// Untitled, empty, clean.
    pub fn new() -> Self {
        Self::with_text("", None)
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self, FileError> {
        let path = path.as_ref();
        let text = String::from_utf8(fs::read(path)?).map_err(|_| FileError::NotUtf8)?;
        Ok(Self::with_text(&text, Some(path.to_path_buf())))
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// True when the text differs from what was last opened or saved.
    pub fn is_dirty(&self) -> bool {
        self.editor.buffer().version() != self.saved_version
    }

    pub fn save(&mut self) -> Result<(), FileError> {
        let path = self.path.clone().ok_or(FileError::NoPath)?;
        self.save_as(path)
    }

    /// Saves to `path` and makes it the document's path from now on.
    pub fn save_as(&mut self, path: impl AsRef<Path>) -> Result<(), FileError> {
        let path = path.as_ref();
        write_atomic(path, self.editor.buffer().text().as_bytes())?;
        self.path = Some(path.to_path_buf());
        self.saved_version = self.editor.buffer().version();
        Ok(())
    }

    fn with_text(text: &str, path: Option<PathBuf>) -> Self {
        let buffer = Buffer::from_text(text);
        Self {
            saved_version: buffer.version(),
            editor: Editor::new(buffer),
            path,
        }
    }
}

/// Writes a temp file next to `path`, flushes it to disk, then renames it over
/// `path`. A crash at any point leaves either the old file or the new one, never half.
// ponytail: saving through a symlink replaces the link with a regular file.
// Resolve with fs::canonicalize first if that matters.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let mut tmp_name = OsString::from(".");
    tmp_name.push(name);
    tmp_name.push(format!(".hyper-{}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);

    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        // Keep the original's permissions (e.g. an executable script).
        if let Ok(meta) = fs::metadata(path) {
            fs::set_permissions(&tmp, meta.permissions())?;
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Fresh empty directory per test, so tests can run in parallel.
    fn tmp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hyper-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    // --- open ---

    #[test]
    fn new_document_is_untitled_and_clean() {
        let d = Document::new();
        assert!(d.path().is_none());
        assert!(!d.is_dirty());
        assert_eq!(d.editor.buffer().text(), "");
    }

    #[test]
    fn open_reads_text_and_is_clean() {
        let dir = tmp_dir("open");
        let p = dir.join("a.txt");
        fs::write(&p, "héllo\nworld").unwrap();
        let d = Document::open(&p).unwrap();
        assert_eq!(d.editor.buffer().text(), "héllo\nworld");
        assert_eq!(d.path(), Some(p.as_path()));
        assert!(!d.is_dirty());
    }

    #[test]
    fn open_missing_file() {
        let dir = tmp_dir("missing");
        assert!(matches!(
            Document::open(dir.join("nope.txt")),
            Err(FileError::NotFound)
        ));
    }

    #[test]
    fn open_non_utf8_file() {
        let dir = tmp_dir("binary");
        let p = dir.join("bin.dat");
        fs::write(&p, [0x66, 0x6f, 0xff, 0xfe]).unwrap();
        assert!(matches!(Document::open(&p), Err(FileError::NotUtf8)));
    }

    // --- save ---

    #[test]
    fn crlf_file_saves_with_crlf() {
        let dir = tmp_dir("crlf");
        let p = dir.join("win.txt");
        fs::write(&p, "a\r\nb\r\n").unwrap();
        let mut d = Document::open(&p).unwrap();
        d.editor.move_cursor(crate::editor::Motion::DocEnd, false);
        d.editor.insert("c\n");
        d.save().unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "a\r\nb\r\nc\r\n");
    }

    #[test]
    fn save_overwrites_and_leaves_no_temp_file() {
        let dir = tmp_dir("save");
        let p = dir.join("a.txt");
        fs::write(&p, "old").unwrap();
        let mut d = Document::open(&p).unwrap();
        d.editor.select_all();
        d.editor.insert("new");
        d.save().unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "new");
        assert_eq!(files_in(&dir), ["a.txt"]);
    }

    #[test]
    fn save_untitled_needs_a_path() {
        let mut d = Document::new();
        assert!(matches!(d.save(), Err(FileError::NoPath)));
    }

    #[test]
    fn save_as_sets_path_for_later_saves() {
        let dir = tmp_dir("save-as");
        let p = dir.join("new.txt");
        let mut d = Document::new();
        d.editor.insert("one");
        d.save_as(&p).unwrap();
        assert_eq!(d.path(), Some(p.as_path()));
        d.editor.insert(" two");
        d.save().unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "one two");
    }

    #[test]
    fn save_as_into_missing_directory_fails() {
        let dir = tmp_dir("no-dir");
        let mut d = Document::new();
        let err = d.save_as(dir.join("nope").join("a.txt")).unwrap_err();
        assert!(matches!(err, FileError::NotFound));
        assert!(
            d.path().is_none(),
            "failed save-as must not change the path"
        );
    }

    #[test]
    fn failed_save_keeps_original_file_and_cleans_up() {
        let dir = tmp_dir("readonly");
        let p = dir.join("locked.txt");
        fs::write(&p, "original").unwrap();
        let mut d = Document::open(&p).unwrap();
        d.editor.insert("changed ");

        // Windows: a read-only file can't be replaced. Unix: a read-only dir
        // can't get new entries, so the temp file can't be created.
        #[cfg(windows)]
        let lock = &p;
        #[cfg(unix)]
        let lock = &dir;
        let mut perms = fs::metadata(lock).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(lock, perms.clone()).unwrap();

        let result = d.save();

        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(lock, perms).unwrap();

        assert!(matches!(result, Err(FileError::PermissionDenied)));
        assert_eq!(fs::read_to_string(&p).unwrap(), "original");
        assert_eq!(files_in(&dir), ["locked.txt"]);
        assert!(d.is_dirty());
    }

    #[cfg(unix)]
    #[test]
    fn save_keeps_unix_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp_dir("perms");
        let p = dir.join("run.sh");
        fs::write(&p, "echo hi").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        let mut d = Document::open(&p).unwrap();
        d.editor.insert("#!/bin/sh\n");
        d.save().unwrap();
        let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    // --- dirty flag ---

    #[test]
    fn dirty_follows_edits_saves_and_undo() {
        let dir = tmp_dir("dirty");
        let p = dir.join("a.txt");
        fs::write(&p, "x").unwrap();
        let mut d = Document::open(&p).unwrap();

        d.editor.insert("a");
        assert!(d.is_dirty());
        d.editor.undo();
        assert!(!d.is_dirty(), "undo back to the opened text is clean");

        d.editor.insert("b");
        d.save().unwrap();
        assert!(!d.is_dirty());
        d.editor.undo();
        assert!(d.is_dirty(), "undo past the save point is dirty");
        d.editor.redo();
        assert!(!d.is_dirty());
    }
}
