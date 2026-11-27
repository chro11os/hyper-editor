//! Directory listing for the file tree. Read-only, no Tauri dependency.

use ignore::WalkBuilder;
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
/// case-insensitively. `.git` and `.gitignore`-matched entries are omitted.
pub fn list_dir(dir: &Path) -> io::Result<Vec<Entry>> {
    // Validate directory readability so missing/unreadable paths return io::Error.
    let _ = std::fs::read_dir(dir)?;
    let mut entries = Vec::new();
    let walker = WalkBuilder::new(dir)
        .max_depth(Some(1))
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .follow_links(true)
        .build();
    for entry in walker.flatten() {
        if entry.depth() == 0 {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        let path = entry.path();
        entries.push(Entry {
            path: path.to_string_lossy().into_owned(),
            // metadata() follows symlinks, so a linked folder is listed as a folder.
            is_dir: std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false),
            name,
        });
    }
    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase()));
    Ok(entries)
}

/// Creates an empty file. Fails if something already exists at `path`.
pub fn create_file(path: &Path) -> io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(|_| ())
}

/// Creates a folder and any missing parents. An existing folder is fine.
pub fn create_dir(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Renames a file or folder. Fails if `to` already exists to avoid silent overwrites.
pub fn rename_path(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "destination already exists",
        ));
    }
    std::fs::rename(from, to)
}

/// Deletes a file or folder (recursively for directories).
pub fn delete_path(path: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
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

    #[test]
    fn create_file_makes_an_empty_file_and_never_overwrites() {
        let dir = tmp_dir("create-file");
        let path = dir.join("new.rs");
        create_file(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        fs::write(&path, "keep").unwrap();
        assert!(create_file(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "keep");
    }

    #[test]
    fn create_dir_makes_parents_and_accepts_existing() {
        let dir = tmp_dir("create-dir");
        let path = dir.join("a").join("b");
        create_dir(&path).unwrap();
        assert!(path.is_dir());
        create_dir(&path).unwrap();
    }

    #[test]
    fn rename_moves_file_and_refuses_overwrite() {
        let dir = tmp_dir("rename");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        let c = dir.join("c.txt");
        fs::write(&a, "alpha").unwrap();
        fs::write(&c, "gamma").unwrap();

        assert!(rename_path(&a, &c).is_err());
        assert_eq!(fs::read_to_string(&c).unwrap(), "gamma");

        rename_path(&a, &b).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&b).unwrap(), "alpha");
    }

    #[test]
    fn delete_removes_files_and_directories() {
        let dir = tmp_dir("delete");
        let file = dir.join("one.txt");
        let sub = dir.join("sub");
        fs::write(&file, "x").unwrap();
        fs::create_dir_all(sub.join("nested")).unwrap();
        fs::write(sub.join("nested").join("f.txt"), "y").unwrap();

        delete_path(&file).unwrap();
        assert!(!file.exists());

        delete_path(&sub).unwrap();
        assert!(!sub.exists());
    }

    #[test]
    fn list_dir_respects_gitignore() {
        let dir = tmp_dir("gitignore");
        fs::write(dir.join(".gitignore"), "ignored_out/\n*.tmp\n").unwrap();
        fs::create_dir(dir.join("ignored_out")).unwrap();
        fs::write(dir.join("skip.tmp"), "").unwrap();
        fs::write(dir.join("keep.rs"), "").unwrap();

        let names: Vec<_> = list_dir(&dir)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert!(names.contains(&"keep.rs".to_string()));
        assert!(!names.contains(&"ignored_out".to_string()));
        assert!(!names.contains(&"skip.tmp".to_string()));
    }
}
