//! Text buffer: a rope plus undo/redo. No Tauri dependency.

use ropey::Rope;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

#[derive(Debug, PartialEq, Eq)]
pub struct OutOfBounds;

/// One recorded change. Text is stored LF-normalized, like the rope.
struct Edit {
    at: usize,
    removed: String,
    inserted: String,
}

/// One undo step. `id` is unique per group and is what `version()` reports.
struct Group {
    id: u64,
    edits: Vec<Edit>,
}

/// Text is kept LF-only inside the rope so a line break is always one char.
/// The file's line ending is put back in `text()`.
pub struct Buffer {
    rope: Rope,
    line_ending: LineEnding,
    undo: Vec<Group>,
    redo: Vec<Group>,
    open_group: Option<Group>,
    next_id: u64,
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
}

impl Buffer {
    pub fn new() -> Self {
        Self::from_text("")
    }

    // ponytail: mixed-ending files get the first ending found everywhere on save;
    // track per-line endings if that ever matters.
    pub fn from_text(text: &str) -> Self {
        let line_ending = match text.find('\n') {
            Some(i) if text[..i].ends_with('\r') => LineEnding::Crlf,
            _ => LineEnding::Lf,
        };
        Self {
            rope: Rope::from_str(&normalize(text)),
            line_ending,
            undo: Vec::new(),
            redo: Vec::new(),
            open_group: None,
            next_id: 1,
        }
    }

    pub fn text(&self) -> String {
        let text = self.rope.to_string();
        match self.line_ending {
            LineEnding::Lf => text,
            LineEnding::Crlf => text.replace('\n', "\r\n"),
        }
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn insert(&mut self, at: usize, text: &str) -> Result<(), OutOfBounds> {
        if at > self.len_chars() {
            return Err(OutOfBounds);
        }
        let inserted = normalize(text);
        if !inserted.is_empty() {
            self.splice(at, 0, &inserted);
            self.record(Edit {
                at,
                removed: String::new(),
                inserted,
            });
        }
        Ok(())
    }

    pub fn delete(&mut self, range: Range<usize>) -> Result<(), OutOfBounds> {
        if range.start > range.end || range.end > self.len_chars() {
            return Err(OutOfBounds);
        }
        if !range.is_empty() {
            let removed = self.rope.slice(range.clone()).to_string();
            self.splice(range.start, range.len(), "");
            self.record(Edit {
                at: range.start,
                removed,
                inserted: String::new(),
            });
        }
        Ok(())
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    /// Line content without its line break.
    pub fn line(&self, idx: usize) -> Option<String> {
        let line = self.rope.get_line(idx)?.to_string();
        Some(line.strip_suffix('\n').unwrap_or(&line).to_string())
    }

    /// `char_idx == len_chars()` is valid: it's the cursor spot at the end of the text.
    pub fn char_to_line(&self, char_idx: usize) -> Option<usize> {
        self.rope.try_char_to_line(char_idx).ok()
    }

    pub fn line_to_char(&self, line_idx: usize) -> Option<usize> {
        if line_idx >= self.line_count() {
            return None;
        }
        Some(self.rope.line_to_char(line_idx))
    }

    pub fn char_at(&self, idx: usize) -> Option<char> {
        self.rope.get_char(idx)
    }

    /// Length of a line in chars, not counting its line break.
    pub fn line_len(&self, line_idx: usize) -> Option<usize> {
        let line = self.rope.get_line(line_idx)?;
        let len = line.len_chars();
        Some(if len > 0 && line.char(len - 1) == '\n' {
            len - 1
        } else {
            len
        })
    }

    /// Edits until `end_group` undo as one step. Nesting is not supported:
    /// a second `begin_group` while one is open does nothing.
    pub fn begin_group(&mut self) {
        if self.open_group.is_none() {
            self.open_group = Some(self.new_group());
        }
    }

    pub fn end_group(&mut self) {
        if let Some(group) = self.open_group.take()
            && !group.edits.is_empty()
        {
            self.undo.push(group);
        }
    }

    pub fn undo(&mut self) -> bool {
        self.end_group();
        let Some(group) = self.undo.pop() else {
            return false;
        };
        for e in group.edits.iter().rev() {
            self.splice(e.at, e.inserted.chars().count(), &e.removed);
        }
        self.redo.push(group);
        true
    }

    pub fn redo(&mut self) -> bool {
        self.end_group();
        let Some(group) = self.redo.pop() else {
            return false;
        };
        for e in &group.edits {
            self.splice(e.at, e.removed.chars().count(), &e.inserted);
        }
        self.undo.push(group);
        true
    }

    /// Identifies the current text state. Equal versions mean equal text,
    /// including after undoing back to an earlier state. 0 is the initial text.
    pub fn version(&self) -> u64 {
        match &self.open_group {
            Some(g) if !g.edits.is_empty() => g.id,
            _ => self.undo.last().map_or(0, |g| g.id),
        }
    }

    fn new_group(&mut self) -> Group {
        self.next_id += 1;
        Group {
            id: self.next_id - 1,
            edits: Vec::new(),
        }
    }

    fn splice(&mut self, at: usize, remove: usize, insert: &str) {
        self.rope.remove(at..at + remove);
        self.rope.insert(at, insert);
    }

    fn record(&mut self, edit: Edit) {
        self.redo.clear();
        match &mut self.open_group {
            Some(group) => group.edits.push(edit),
            None => {
                let mut group = self.new_group();
                group.edits.push(edit);
                self.undo.push(group);
            }
        }
    }
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- insert / delete ---

    #[test]
    fn empty_buffer() {
        let b = Buffer::new();
        assert_eq!(b.text(), "");
        assert_eq!(b.len_chars(), 0);
        assert_eq!(b.line_count(), 1);
    }

    #[test]
    fn insert_at_start_middle_end() {
        let mut b = Buffer::from_text("ace");
        b.insert(1, "b").unwrap();
        b.insert(3, "d").unwrap();
        b.insert(0, ">").unwrap();
        b.insert(6, "<").unwrap();
        assert_eq!(b.text(), ">abcde<");
    }

    #[test]
    fn insert_out_of_bounds_errors_and_leaves_text_alone() {
        let mut b = Buffer::from_text("abc");
        assert_eq!(b.insert(4, "x"), Err(OutOfBounds));
        assert_eq!(b.text(), "abc");
    }

    #[test]
    fn delete_range() {
        let mut b = Buffer::from_text("hello world");
        b.delete(5..11).unwrap();
        assert_eq!(b.text(), "hello");
    }

    #[test]
    fn delete_bad_ranges_error() {
        let mut b = Buffer::from_text("abc");
        assert_eq!(b.delete(2..4), Err(OutOfBounds));
        #[allow(clippy::reversed_empty_ranges)]
        let backwards = 2..1;
        assert_eq!(b.delete(backwards), Err(OutOfBounds));
        assert_eq!(b.text(), "abc");
    }

    // --- lines ---

    #[test]
    fn line_count_and_content() {
        let b = Buffer::from_text("one\ntwo\nthree");
        assert_eq!(b.line_count(), 3);
        assert_eq!(b.line(0).as_deref(), Some("one"));
        assert_eq!(b.line(2).as_deref(), Some("three"));
        assert_eq!(b.line(3), None);
    }

    #[test]
    fn trailing_newline_makes_an_empty_last_line() {
        let b = Buffer::from_text("a\n");
        assert_eq!(b.line_count(), 2);
        assert_eq!(b.line(1).as_deref(), Some(""));
    }

    #[test]
    fn line_char_conversion() {
        let b = Buffer::from_text("ab\ncd\n");
        assert_eq!(b.line_to_char(0), Some(0));
        assert_eq!(b.line_to_char(1), Some(3));
        assert_eq!(b.line_to_char(2), Some(6));
        assert_eq!(b.line_to_char(3), None);
        assert_eq!(b.char_to_line(0), Some(0));
        assert_eq!(b.char_to_line(2), Some(0)); // the '\n' belongs to line 0
        assert_eq!(b.char_to_line(3), Some(1));
        assert_eq!(b.char_to_line(6), Some(2)); // end of text is a valid cursor spot
        assert_eq!(b.char_to_line(7), None);
    }

    // --- unicode ---

    #[test]
    fn offsets_are_chars_not_bytes() {
        let mut b = Buffer::from_text("héllo 日本");
        assert_eq!(b.len_chars(), 8);
        b.insert(7, "x").unwrap();
        assert_eq!(b.text(), "héllo 日x本");
        b.delete(1..2).unwrap();
        assert_eq!(b.text(), "hllo 日x本");
    }

    #[test]
    fn only_lf_and_crlf_break_lines() {
        // U+2028 and lone CR are not line breaks in this editor.
        let b = Buffer::from_text("a\u{2028}b\rc\nd");
        assert_eq!(b.line_count(), 2);
    }

    // --- line endings ---

    #[test]
    fn crlf_file_is_detected_and_round_trips() {
        let b = Buffer::from_text("one\r\ntwo\r\n");
        assert_eq!(b.line_ending(), LineEnding::Crlf);
        assert_eq!(b.text(), "one\r\ntwo\r\n");
    }

    #[test]
    fn crlf_counts_as_one_char_for_offsets() {
        let mut b = Buffer::from_text("ab\r\ncd");
        assert_eq!(b.len_chars(), 5);
        assert_eq!(b.line(1).as_deref(), Some("cd"));
        b.insert(3, "X").unwrap();
        assert_eq!(b.text(), "ab\r\nXcd");
    }

    #[test]
    fn inserted_newlines_follow_the_file_line_ending() {
        let mut b = Buffer::from_text("a\r\nb");
        b.insert(1, "\nz").unwrap();
        b.insert(0, "y\r\n").unwrap();
        assert_eq!(b.text(), "y\r\na\r\nz\r\nb");
    }

    #[test]
    fn lf_is_default() {
        assert_eq!(Buffer::new().line_ending(), LineEnding::Lf);
        assert_eq!(
            Buffer::from_text("no newline").line_ending(),
            LineEnding::Lf
        );
        assert_eq!(Buffer::from_text("a\nb").line_ending(), LineEnding::Lf);
    }

    // --- undo / redo ---

    #[test]
    fn undo_redo_single_edits() {
        let mut b = Buffer::from_text("abc");
        b.insert(3, "d").unwrap();
        b.delete(0..1).unwrap();
        assert_eq!(b.text(), "bcd");
        assert!(b.undo());
        assert_eq!(b.text(), "abcd");
        assert!(b.undo());
        assert_eq!(b.text(), "abc");
        assert!(!b.undo());
        assert!(b.redo());
        assert!(b.redo());
        assert_eq!(b.text(), "bcd");
        assert!(!b.redo());
    }

    #[test]
    fn grouped_edits_undo_together() {
        let mut b = Buffer::from_text("");
        b.begin_group();
        b.insert(0, "h").unwrap();
        b.insert(1, "i").unwrap();
        b.delete(0..1).unwrap();
        b.end_group();
        assert_eq!(b.text(), "i");
        assert!(b.undo());
        assert_eq!(b.text(), "");
        assert!(b.redo());
        assert_eq!(b.text(), "i");
    }

    #[test]
    fn empty_group_adds_no_undo_step() {
        let mut b = Buffer::from_text("x");
        b.begin_group();
        b.end_group();
        assert!(!b.undo());
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut b = Buffer::from_text("a");
        b.insert(1, "b").unwrap();
        b.undo();
        b.insert(1, "c").unwrap();
        assert!(!b.redo());
        assert_eq!(b.text(), "ac");
    }

    #[test]
    fn failed_edit_is_not_recorded() {
        let mut b = Buffer::from_text("a");
        let _ = b.insert(9, "x");
        assert!(!b.undo());
    }

    #[test]
    fn undo_restores_exact_text_with_unicode_and_crlf() {
        let original = "日本\r\nhé\r\n";
        let mut b = Buffer::from_text(original);
        b.delete(1..5).unwrap();
        b.insert(1, "\n✓").unwrap();
        b.undo();
        b.undo();
        assert_eq!(b.text(), original);
    }

    #[test]
    fn undo_closes_an_open_group() {
        let mut b = Buffer::from_text("");
        b.begin_group();
        b.insert(0, "a").unwrap();
        assert!(b.undo());
        assert_eq!(b.text(), "");
    }

    #[test]
    fn char_at() {
        let b = Buffer::from_text("a日\r\nb");
        assert_eq!(b.char_at(1), Some('日'));
        assert_eq!(b.char_at(2), Some('\n'));
        assert_eq!(b.char_at(4), None);
    }

    #[test]
    fn version_tracks_edits_and_undo() {
        let mut b = Buffer::from_text("a");
        let v0 = b.version();
        b.insert(1, "b").unwrap();
        let v1 = b.version();
        assert_ne!(v0, v1);
        b.undo();
        assert_eq!(b.version(), v0);
        b.redo();
        assert_eq!(b.version(), v1);
    }

    #[test]
    fn version_differs_for_a_new_edit_after_undo() {
        let mut b = Buffer::from_text("a");
        b.insert(1, "b").unwrap();
        let v1 = b.version();
        b.undo();
        b.insert(1, "c").unwrap();
        assert_ne!(b.version(), v1);
    }

    #[test]
    fn version_changes_inside_an_open_group() {
        let mut b = Buffer::from_text("a");
        let v0 = b.version();
        b.begin_group();
        b.insert(1, "b").unwrap();
        assert_ne!(b.version(), v0);
        b.end_group();
        b.undo();
        assert_eq!(b.version(), v0);
    }

    #[test]
    fn line_len_excludes_line_break() {
        let b = Buffer::from_text("héllo\r\n\nx");
        assert_eq!(b.line_len(0), Some(5));
        assert_eq!(b.line_len(1), Some(0));
        assert_eq!(b.line_len(2), Some(1));
        assert_eq!(b.line_len(3), None);
    }
}
