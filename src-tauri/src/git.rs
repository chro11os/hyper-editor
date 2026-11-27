//! Lightweight git status & line-diff engine. Shells out to `git` without
//! flashing a console window on Windows, and gracefully returns empty results
//! outside a git repo. No Tauri dependency.

use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LineDiff {
    /// 0-based line index in the current file.
    pub line: usize,
    pub kind: DiffKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RepoStatus {
    pub branch: Option<String>,
    /// Relative paths (with `/` separators) mapped to a 1-letter badge (`M`, `A`, `D`, `R`, `?`).
    pub files: HashMap<String, String>,
}

fn git_cmd() -> Command {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW prevents a brief console flash in release GUI builds.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Returns the current branch and changed files under `root`, or defaults if not a git repo.
pub fn repo_status(root: &Path) -> RepoStatus {
    let Ok(out) = git_cmd()
        .arg("-C")
        .arg(root)
        .args(["status", "--porcelain=v1", "-b", "--untracked-files=normal"])
        .output()
    else {
        return RepoStatus::default();
    };
    if !out.status.success() {
        return RepoStatus::default();
    }
    parse_porcelain_v1(&String::from_utf8_lossy(&out.stdout))
}

/// Returns per-line diff markers for `path` against `HEAD` (working tree vs index/HEAD).
pub fn file_diff(path: &Path) -> Vec<LineDiff> {
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let Some(name) = path.file_name() else {
        return Vec::new();
    };
    let Ok(out) = git_cmd()
        .arg("-C")
        .arg(dir)
        .args(["diff", "HEAD", "--unified=0", "--no-color", "--"])
        .arg(name)
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_unified_diff(&String::from_utf8_lossy(&out.stdout))
}

/// Returns the unified diff of `path` against `HEAD`, or an empty string if clean/untracked.
pub fn diff_text(path: &Path) -> String {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return String::new();
    };
    let Ok(out) = git_cmd()
        .arg("-C")
        .arg(dir)
        .args(["diff", "HEAD", "--no-color", "--"])
        .arg(name)
        .output()
    else {
        return String::new();
    };
    if !out.status.success() {
        return String::new();
    }
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Reverts `path` in the working tree back to `HEAD`.
pub fn revert_file(path: &Path) -> Result<(), String> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err("invalid file path".into());
    };
    let out = git_cmd()
        .arg("-C")
        .arg(dir)
        .args(["checkout", "HEAD", "--"])
        .arg(name)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Parses `git status --porcelain=v1 -b` output.
pub fn parse_porcelain_v1(out: &str) -> RepoStatus {
    let mut status = RepoStatus::default();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            let head = rest.strip_prefix("No commits yet on ").unwrap_or(rest);
            let branch = head.split("...").next().unwrap_or(head).trim();
            if !branch.is_empty() && !branch.starts_with("HEAD") {
                status.branch = Some(branch.to_string());
            }
            continue;
        }
        if line.len() < 4 {
            continue;
        }
        let code = &line[..2];
        let raw_path = line[3..].trim();
        let path = raw_path
            .rsplit_once(" -> ")
            .map_or(raw_path, |(_, new)| new)
            .trim_matches('"')
            .replace('\\', "/");
        let badge = if code == "??" {
            "?"
        } else if code.contains('A') {
            "A"
        } else if code.contains('D') {
            "D"
        } else if code.contains('R') {
            "R"
        } else {
            "M"
        };
        status.files.insert(path, badge.to_string());
    }
    status
}

/// Parses `@@ -old_start[,old_count] +new_start[,new_count] @@` hunk headers into 0-based line diffs.
pub fn parse_unified_diff(out: &str) -> Vec<LineDiff> {
    let mut diffs = Vec::new();
    for line in out.lines() {
        let Some(rest) = line.strip_prefix("@@ -") else {
            continue;
        };
        let Some((header, _)) = rest.split_once(" @@") else {
            continue;
        };
        let Some((old_part, new_part)) = header.split_once(" +") else {
            continue;
        };
        let (_, old_count) = parse_range(old_part);
        let (new_start, new_count) = parse_range(new_part);
        if old_count == 0 && new_count > 0 {
            let start = new_start.saturating_sub(1);
            for l in start..start + new_count {
                diffs.push(LineDiff {
                    line: l,
                    kind: DiffKind::Added,
                });
            }
        } else if new_count == 0 && old_count > 0 {
            diffs.push(LineDiff {
                line: new_start.saturating_sub(1),
                kind: DiffKind::Deleted,
            });
        } else if new_count > 0 {
            let start = new_start.saturating_sub(1);
            for l in start..start + new_count {
                diffs.push(LineDiff {
                    line: l,
                    kind: DiffKind::Modified,
                });
            }
        }
    }
    diffs
}

fn parse_range(s: &str) -> (usize, usize) {
    match s.split_once(',') {
        Some((start, count)) => (start.parse().unwrap_or(0), count.parse().unwrap_or(0)),
        None => (s.parse().unwrap_or(0), 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_porcelain_extracts_branch_and_file_badges() {
        let out = "## main...origin/main [ahead 1]\n M src/main.ts\nA  src/new.rs\n?? notes.md\nR  old.ts -> src/renamed.ts\n";
        let s = parse_porcelain_v1(out);
        assert_eq!(s.branch.as_deref(), Some("main"));
        assert_eq!(s.files.get("src/main.ts").map(String::as_str), Some("M"));
        assert_eq!(s.files.get("src/new.rs").map(String::as_str), Some("A"));
        assert_eq!(s.files.get("notes.md").map(String::as_str), Some("?"));
        assert_eq!(s.files.get("src/renamed.ts").map(String::as_str), Some("R"));
    }

    #[test]
    fn parse_unified_diff_classifies_added_modified_and_deleted_hunks() {
        let diff = "\
@@ -2,0 +3,2 @@
+added1
+added2
@@ -10 +12,2 @@
-old
+mod1
+mod2
@@ -20,3 +22,0 @@
-gone1
-gone2
-gone3
";
        let got = parse_unified_diff(diff);
        assert_eq!(
            got,
            [
                LineDiff {
                    line: 2,
                    kind: DiffKind::Added
                },
                LineDiff {
                    line: 3,
                    kind: DiffKind::Added
                },
                LineDiff {
                    line: 11,
                    kind: DiffKind::Modified
                },
                LineDiff {
                    line: 12,
                    kind: DiffKind::Modified
                },
                LineDiff {
                    line: 21,
                    kind: DiffKind::Deleted
                },
            ]
        );
    }
}
