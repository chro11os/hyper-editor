//! Project-wide search: file names and file contents under a folder.
//! No Tauri dependency.

use ignore::WalkBuilder;
use regex::RegexBuilder;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const SKIP_DIRS: [&str; 4] = [".git", "node_modules", "target", "dist"];
/// Bigger files are matched by name only.
const MAX_FILE: u64 = 1 << 20;
const MAX_TEXT: usize = 200;

/// One result. `line: None` means the file name matched; otherwise a line in
/// the file did, at char column `col`.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub path: String,
    /// Path relative to the search root, with `/` separators, for display.
    pub rel: String,
    pub line: Option<usize>,
    pub col: usize,
    /// The matching line, trimmed and capped, or empty for a file-name hit.
    pub text: String,
}

/// Case-insensitive search for `query` under `root`. File-name hits come first
/// (shortest path first), then content hits in walk order. At most `limit` hits.
pub fn search(root: &Path, query: &str, limit: usize) -> Vec<Hit> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let re = RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()
        .expect("an escaped query is a valid regex");
    let mut files = Vec::new();
    walk(root, &mut files);
    let rel = |p: &Path| {
        let r = p.strip_prefix(root).unwrap_or(p).to_string_lossy();
        r.replace('\\', "/")
    };
    let hit = |p: &Path, line, col, text| Hit {
        path: p.to_string_lossy().into_owned(),
        rel: rel(p),
        line,
        col,
        text,
    };

    let mut names: Vec<&PathBuf> = files
        .iter()
        .filter(|p| re.is_match(&p.file_name().unwrap_or_default().to_string_lossy()))
        .collect();
    names.sort_by_key(|p| p.as_os_str().len());
    let mut hits: Vec<Hit> = names
        .into_iter()
        .take(limit)
        .map(|p| hit(p, None, 0, String::new()))
        .collect();

    for path in &files {
        if hits.len() >= limit {
            break;
        }
        let Some(text) = read_text(path) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if let Some(m) = re.find(line) {
                let col = line[..m.start()].chars().count();
                let shown = line.trim().chars().take(MAX_TEXT).collect();
                hits.push(hit(path, Some(i), col, shown));
                if hits.len() >= limit {
                    break;
                }
            }
        }
    }
    hits
}

/// Every non-ignored file under `dir`, sorted, respecting `.gitignore` and skipping
/// common noise folders. Symlinked folders aren't followed, so a link loop can't hang.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let walker = WalkBuilder::new(dir)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .follow_links(false)
        .sort_by_file_name(std::cmp::Ord::cmp)
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_some_and(|ft| ft.is_dir()) {
                return !SKIP_DIRS.iter().any(|s| e.file_name() == *s);
            }
            true
        })
        .build();
    for entry in walker.flatten() {
        if entry.file_type().is_some_and(|ft| ft.is_file()) {
            out.push(entry.into_path());
        }
    }
}

/// The file as UTF-8 text, or `None` if it's too big, binary, or unreadable.
fn read_text(path: &Path) -> Option<String> {
    if fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn project(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hyper-search-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/deep")).unwrap();
        fs::write(dir.join("README.md"), "# Parser notes\nnothing here\n").unwrap();
        fs::write(
            dir.join("src/parser.rs"),
            "fn main() {}\n    let parse = 1;\n",
        )
        .unwrap();
        fs::write(dir.join("src/deep/lexer.rs"), "// feeds the PARSER\n").unwrap();
        dir
    }

    #[test]
    fn empty_query_finds_nothing() {
        let dir = project("empty");
        assert!(search(&dir, "", 100).is_empty());
        assert!(search(&dir, "   ", 100).is_empty());
    }

    #[test]
    fn file_names_first_then_lines_case_insensitive() {
        let dir = project("order");
        let hits = search(&dir, "parse", 100);
        // file-name hit first
        assert_eq!(hits[0].rel, "src/parser.rs");
        assert_eq!(hits[0].line, None);
        let lines: Vec<_> = hits[1..]
            .iter()
            .map(|h| (h.rel.as_str(), h.line.unwrap(), h.col, h.text.as_str()))
            .collect();
        assert!(lines.contains(&("README.md", 0, 2, "# Parser notes")));
        // text is trimmed, but col counts from the real line start
        assert!(lines.contains(&("src/parser.rs", 1, 8, "let parse = 1;")));
        assert!(lines.contains(&("src/deep/lexer.rs", 0, 13, "// feeds the PARSER")));
        assert_eq!(hits.len(), 4);
        assert_eq!(
            hits[0].path,
            dir.join("src").join("parser.rs").to_string_lossy()
        );
    }

    #[test]
    fn regex_chars_are_literal() {
        let dir = project("literal");
        assert_eq!(search(&dir, "main()", 100).len(), 1);
        assert!(search(&dir, ".*", 100).is_empty());
    }

    #[test]
    fn skips_noise_dirs_binary_and_big_files() {
        let dir = project("skip");
        for d in [".git", "node_modules", "target"] {
            fs::create_dir_all(dir.join(d)).unwrap();
            fs::write(dir.join(d).join("parse.txt"), "parse").unwrap();
        }
        fs::write(dir.join("blob.bin"), b"parse\0\x01").unwrap();
        fs::write(dir.join("big.txt"), "parse\n".repeat(400_000)).unwrap();
        let rels: Vec<_> = search(&dir, "parse", 1000)
            .into_iter()
            .map(|h| h.rel)
            .collect();
        assert!(
            rels.iter().all(|r| !r.starts_with(".git")
                && !r.starts_with("node_modules")
                && !r.starts_with("target")),
            "{rels:?}"
        );
        assert!(!rels.contains(&"blob.bin".to_string()));
        // over the size cap, so its content isn't searched
        assert!(!rels.contains(&"big.txt".to_string()));
    }

    #[test]
    fn stops_at_the_limit() {
        let dir = project("limit");
        fs::write(dir.join("many.txt"), "x\n".repeat(500)).unwrap();
        assert_eq!(search(&dir, "x", 50).len(), 50);
    }

    #[test]
    fn long_lines_are_capped() {
        let dir = project("long");
        fs::write(dir.join("long.txt"), format!("needle{}", "a".repeat(1000))).unwrap();
        let hit = &search(&dir, "needle", 10)[0];
        assert!(hit.text.chars().count() <= 200);
    }

    #[test]
    fn respects_gitignore_rules() {
        let dir = project("gitignore");
        fs::write(dir.join(".gitignore"), "ignored_dir/\n*.secret\n").unwrap();
        fs::create_dir_all(dir.join("ignored_dir")).unwrap();
        fs::write(dir.join("ignored_dir/a.rs"), "needle_xyz\n").unwrap();
        fs::write(dir.join("hidden.secret"), "needle_xyz\n").unwrap();
        fs::write(dir.join("visible.rs"), "needle_xyz\n").unwrap();

        let rels: Vec<_> = search(&dir, "needle_xyz", 50)
            .into_iter()
            .map(|h| h.rel)
            .collect();
        assert_eq!(rels, ["visible.rs"]);
    }
}
