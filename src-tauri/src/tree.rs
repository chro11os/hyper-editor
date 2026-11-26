//! Directory listing for the file tree. Read-only, no Tauri dependency.

use serde::Serialize;
use std::io;
use std::path::Path;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

/// Entries of one directory: folders first, then files, each sorted
/// case-insensitively. `.git` is left out.
// ponytail: no .gitignore support, so target/ and node_modules/ show up.
// Add the `ignore` crate if the tree gets noisy.
pub fn list_dir(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        entries.push(Entry {
            path: e.path().to_string_lossy().into_owned(),
            // file_type() doesn't follow symlinks; metadata() does, so a linked folder is a folder.
            is_dir: e.metadata().map(|m| m.is_dir()).unwrap_or(false),
            name,
        });
    }
    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase()));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn tmp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hyper-tree-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn folders_first_then_files_case_insensitive() {
        let dir = tmp_dir("sort");
        for f in ["b.txt", "A.txt", "c.rs"] {
            fs::write(dir.join(f), "").unwrap();
        }
        for d in ["src", "Docs", ".git"] {
            fs::create_dir(dir.join(d)).unwrap();
        }
        let names: Vec<_> = list_dir(&dir)
            .unwrap()
            .into_iter()
            .map(|e| (e.name, e.is_dir))
            .collect();
        assert_eq!(
            names,
            [
                ("Docs".into(), true),
                ("src".into(), true),
                ("A.txt".into(), false),
                ("b.txt".into(), false),
                ("c.rs".into(), false),
            ]
        );
    }

    #[test]
    fn paths_are_full_paths() {
        let dir = tmp_dir("paths");
        fs::write(dir.join("x.py"), "").unwrap();
        let entries = list_dir(&dir).unwrap();
        assert_eq!(entries[0].path, dir.join("x.py").to_string_lossy());
    }

    #[test]
    fn missing_dir_is_an_error() {
        assert!(list_dir(Path::new("/definitely/not/a/dir")).is_err());
    }
}
