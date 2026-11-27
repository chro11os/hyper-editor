//! Text buffer: a rope plus undo/redo. No Tauri dependency.

use ropey::Rope;
use std::borrow::Cow;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndentStyle {
    Spaces(usize),
    Tabs,
}

/// Guesses a file's indentation style (tabs vs 2/4/8 spaces) from up to the first
/// 1,000 lines, inspired by VS Code's `indentationGuesser`.
pub fn detect_indent(text: &str) -> Option<IndentStyle> {
    let mut tab_lines = 0usize;
    let mut space_lines = 0usize;
    let mut diff_counts = [0usize; 9]; // index = space delta (2, 3, 4, 6, 8)
    let mut prev_spaces: Option<usize> = None;

    for line in text.lines().take(1000) {
        if line.trim().is_empty() {
            continue;
        }
        let bytes = line.as_bytes();
        if bytes.first() == Some(&b'\t') {
            tab_lines += 1;
            prev_spaces = None;
            continue;
        }
        let spaces = bytes.iter().take_while(|&&b| b == b' ').count();
        if spaces > 0 {
            space_lines += 1;
            if let Some(prev) = prev_spaces {
                let delta = spaces.abs_diff(prev);
                if matches!(delta, 2 | 3 | 4 | 6 | 8) {
                    diff_counts[delta] += 1;
                }
            } else if matches!(spaces, 2 | 4 | 8) {
                diff_counts[spaces] += 1;
            }
        }
        prev_spaces = Some(spaces);
    }

    if tab_lines == 0 && space_lines == 0 {
        return None;
    }
    if tab_lines > space_lines {
        return Some(IndentStyle::Tabs);
    }
    let best = [2usize, 4, 8, 3, 6]
        .into_iter()
        .max_by_key(|&w| (diff_counts[w], usize::from(w == 2 || w == 4)))
        .filter(|&w| diff_counts[w] > 0)
        .unwrap_or(4);
    Some(IndentStyle::Spaces(best))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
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

/// A text change in bytes and (row, byte column) points, the shape tree-sitter's
/// `InputEdit` wants. Positions are in the LF-only text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub start_byte: usize,
    pub old_end_byte: usize,
    pub new_end_byte: usize,
    pub start: (usize, usize),
    pub old_end: (usize, usize),
    pub new_end: (usize, usize),
}

/// Text is kept LF-only inside the rope so a line break is always one char.
/// The file's line ending is put back in `text()`.
pub struct Buffer {
    rope: Rope,
    line_ending: LineEnding,
    indent_style: Option<IndentStyle>,
    undo: Vec<Group>,
    redo: Vec<Group>,
    open_group: Option<Group>,
    next_id: u64,
    /// Every mutation since the last `take_changes`, for incremental reparsing.
    changes: Vec<Change>,
}

fn normalize(text: &str) -> Cow<'_, str> {
    if text.contains("\r\n") {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    }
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
        let normalized = normalize(text);
        let indent_style = detect_indent(&normalized);
        Self {
            rope: Rope::from_str(&normalized),
            line_ending,
            indent_style,
            undo: Vec::new(),
            redo: Vec::new(),
            open_group: None,
            next_id: 1,
            changes: Vec::new(),
        }
    }

    pub fn indent_style(&self) -> Option<IndentStyle> {
        self.indent_style
    }

    /// Read-only access to the LF-only text, for the syntax highlighter.
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    /// Changes since the last call, oldest first. Includes undo/redo.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    /// Non-overlapping matches of `query` as char ranges, in order.
    /// Plain text, not a regex. An empty query matches nothing.
    pub fn find(&self, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
        self.find_with(
            query,
            FindOptions {
                case_sensitive,
                ..Default::default()
            },
        )
    }

    /// Non-overlapping matches of `query` with configurable case sensitivity,
    /// whole-word boundaries, and regex mode. Invalid regexes return no matches.
    pub fn find_with(&self, query: &str, opts: FindOptions) -> Vec<Range<usize>> {
        let query = normalize(query);
        if query.is_empty() {
            return Vec::new();
        }
        let core = if opts.regex {
            query
        } else {
            Cow::Owned(regex::escape(&query))
        };
        let pattern = if opts.whole_word {
            Cow::Owned(format!(r"\b(?:{core})\b"))
        } else {
            core
        };
        let Ok(re) = regex::RegexBuilder::new(&pattern)
            .case_insensitive(!opts.case_sensitive)
            .build()
        else {
            return Vec::new();
        };
        let text = self.rope.to_string();
        re.find_iter(&text)
            .filter(|m| m.start() < m.end())
            .map(|m| self.rope.byte_to_char(m.start())..self.rope.byte_to_char(m.end()))
            .collect()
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

    pub fn set_line_ending(&mut self, ending: LineEnding) {
        self.line_ending = ending;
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
                inserted: inserted.into_owned(),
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

    /// Reverts one undo step. Returns where the cursor belongs afterwards,
    /// or `None` when there's nothing to undo.
    pub fn undo(&mut self) -> Option<usize> {
        self.end_group();
        let group = self.undo.pop()?;
        for e in group.edits.iter().rev() {
            self.splice(e.at, e.inserted.chars().count(), &e.removed);
        }
        // Edits were reverted last-to-first, so the first edit is where we end up.
        let first = &group.edits[0];
        let pos = first.at + first.removed.chars().count();
        self.redo.push(group);
        Some(pos)
    }

    /// Re-applies one undone step. Returns where the cursor belongs afterwards.
    pub fn redo(&mut self) -> Option<usize> {
        self.end_group();
        let group = self.redo.pop()?;
        for e in &group.edits {
            self.splice(e.at, e.removed.chars().count(), &e.inserted);
        }
        let last = group.edits.last().expect("groups are never empty");
        let pos = last.at + last.inserted.chars().count();
        self.undo.push(group);
        Some(pos)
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

    /// The only place the rope changes, so every change gets recorded here.
    fn splice(&mut self, at: usize, remove: usize, insert: &str) {
        let start_byte = self.rope.char_to_byte(at);
        let start = self.point(at);
        let old_end_byte = self.rope.char_to_byte(at + remove);
        let old_end = self.point(at + remove);
        self.rope.remove(at..at + remove);
        self.rope.insert(at, insert);
        let new_end_char = at + insert.chars().count();
        self.changes.push(Change {
            start_byte,
            old_end_byte,
            new_end_byte: self.rope.char_to_byte(new_end_char),
            start,
            old_end,
            new_end: self.point(new_end_char),
        });
    }

    /// (row, byte column) of a char offset.
    fn point(&self, char_idx: usize) -> (usize, usize) {
        let line = self.rope.char_to_line(char_idx);
        (
            line,
            self.rope.char_to_byte(char_idx) - self.rope.line_to_byte(line),
        )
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
        // Intentionally testing that reversed ranges are rejected as OutOfBounds.
        #[expect(clippy::reversed_empty_ranges)]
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
        assert!(b.undo().is_some());
        assert_eq!(b.text(), "abcd");
        assert!(b.undo().is_some());
        assert_eq!(b.text(), "abc");
        assert!(b.undo().is_none());
        assert!(b.redo().is_some());
        assert!(b.redo().is_some());
        assert_eq!(b.text(), "bcd");
        assert!(b.redo().is_none());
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
        assert!(b.undo().is_some());
        assert_eq!(b.text(), "");
        assert!(b.redo().is_some());
        assert_eq!(b.text(), "i");
    }

    #[test]
    fn empty_group_adds_no_undo_step() {
        let mut b = Buffer::from_text("x");
        b.begin_group();
        b.end_group();
        assert!(b.undo().is_none());
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut b = Buffer::from_text("a");
        b.insert(1, "b").unwrap();
        b.undo();
        b.insert(1, "c").unwrap();
        assert!(b.redo().is_none());
        assert_eq!(b.text(), "ac");
    }

    #[test]
    fn failed_edit_is_not_recorded() {
        let mut b = Buffer::from_text("a");
        let _ = b.insert(9, "x");
        assert!(b.undo().is_none());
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
        assert!(b.undo().is_some());
        assert_eq!(b.text(), "");
    }

    #[test]
    fn undo_redo_report_cursor_position() {
        let mut b = Buffer::from_text("0123456789");
        b.insert(5, "abc").unwrap(); // typed at 5
        assert_eq!(
            b.undo(),
            Some(5),
            "undo typing: cursor where typing started"
        );
        assert_eq!(
            b.redo(),
            Some(8),
            "redo typing: cursor after the typed text"
        );

        b.delete(2..4).unwrap(); // deleted "23"
        assert_eq!(b.undo(), Some(4), "undo delete: cursor after restored text");
        assert_eq!(b.redo(), Some(2));
    }

    #[test]
    fn undo_position_for_a_replace_group() {
        let mut b = Buffer::from_text("hello world");
        b.begin_group();
        b.delete(6..11).unwrap();
        b.insert(6, "there").unwrap();
        b.end_group();
        assert_eq!(b.undo(), Some(11)); // after the restored "world"
        assert_eq!(b.redo(), Some(11)); // after "there"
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
    fn find_plain_text_in_char_offsets() {
        let b = Buffer::from_text("héllo hello HELLO");
        assert_eq!(b.find("llo", true), [2..5, 8..11]);
        assert_eq!(b.find("hello", false), [6..11, 12..17], "é is not e");
        assert_eq!(
            b.find("h.llo", false),
            Vec::<Range<usize>>::new(),
            "not a regex"
        );
        assert!(b.find("", true).is_empty());
    }

    #[test]
    fn find_works_across_crlf_line_breaks() {
        let b = Buffer::from_text("a\r\nb a\r\nb");
        assert_eq!(b.find("a\r\nb", true), [0..3, 4..7]);
        assert_eq!(b.find("a\nb", true), [0..3, 4..7]);
    }

    #[test]
    fn find_with_whole_word_and_regex() {
        let b = Buffer::from_text("cat scatter cat_1 cat");
        assert_eq!(
            b.find_with(
                "cat",
                FindOptions {
                    whole_word: true,
                    ..Default::default()
                }
            ),
            [0..3, 18..21]
        );
        let b2 = Buffer::from_text("foo12 bar34 baz");
        assert_eq!(
            b2.find_with(
                r"[a-z]+\d+",
                FindOptions {
                    regex: true,
                    ..Default::default()
                }
            ),
            [0..5, 6..11]
        );
        // Invalid regex returns no matches instead of panicking.
        assert!(
            b2.find_with(
                "[unclosed",
                FindOptions {
                    regex: true,
                    ..Default::default()
                }
            )
            .is_empty()
        );
    }

    #[test]
    fn changes_are_recorded_in_bytes_and_points() {
        let mut b = Buffer::from_text("x\ny");
        b.insert(0, "é").unwrap(); // 2 bytes
        assert_eq!(
            b.take_changes(),
            [Change {
                start_byte: 0,
                old_end_byte: 0,
                new_end_byte: 2,
                start: (0, 0),
                old_end: (0, 0),
                new_end: (0, 2),
            }]
        );
        assert!(b.take_changes().is_empty(), "taking drains them");

        b.delete(1..4).unwrap(); // text is "éx\ny"; removes "x\ny" (bytes 2..5)
        let c = b.take_changes();
        assert_eq!(c.len(), 1);
        assert_eq!(
            (c[0].start_byte, c[0].old_end_byte, c[0].new_end_byte),
            (2, 5, 2)
        );
        assert_eq!(
            (c[0].start, c[0].old_end, c[0].new_end),
            ((0, 2), (1, 1), (0, 2))
        );
    }

    #[test]
    fn undo_and_redo_are_recorded_as_changes() {
        let mut b = Buffer::from_text("ab");
        b.insert(1, "X").unwrap();
        b.take_changes();
        b.undo();
        let c = b.take_changes();
        assert_eq!(c.len(), 1);
        assert_eq!(
            (c[0].start_byte, c[0].old_end_byte, c[0].new_end_byte),
            (1, 2, 1)
        );
    }

    #[test]
    fn line_len_excludes_line_break() {
        let b = Buffer::from_text("héllo\r\n\nx");
        assert_eq!(b.line_len(0), Some(5));
        assert_eq!(b.line_len(1), Some(0));
        assert_eq!(b.line_len(2), Some(1));
        assert_eq!(b.line_len(3), None);
    }

    #[test]
    fn detect_indent_distinguishes_tabs_two_spaces_and_four_spaces() {
        assert_eq!(detect_indent("plain\nno indent\n"), None);
        assert_eq!(
            detect_indent("fn main() {\n\tlet x = 1;\n\t\tprintln!(\"{x}\");\n}\n"),
            Some(IndentStyle::Tabs)
        );
        assert_eq!(
            detect_indent("function f() {\n  const a = 1;\n  if (a) {\n    return a;\n  }\n}\n"),
            Some(IndentStyle::Spaces(2))
        );
        assert_eq!(
            detect_indent(
                "fn main() {\n    let a = 1;\n    if a > 0 {\n        return;\n    }\n}\n"
            ),
            Some(IndentStyle::Spaces(4))
        );
    }
}
