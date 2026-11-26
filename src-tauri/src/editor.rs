//! A buffer plus one cursor/selection. All edits go through here so the
//! cursor always points somewhere valid. No Tauri dependency.

use crate::buffer::{Buffer, LineEnding};
use std::ops::Range;

/// `anchor` is where the selection started, `head` is where the cursor is.
/// Both are char offsets. Empty when they're equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

#[derive(PartialEq)]
enum CharClass {
    Space,
    Word,
    Punct,
}

fn class(c: char) -> CharClass {
    if c.is_whitespace() {
        CharClass::Space
    } else if c.is_alphanumeric() || c == '_' {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
}

// ponytail: cursor steps by char, not grapheme cluster, so emoji with modifiers
// or combining accents take several presses. Switch to unicode-segmentation if it bites.
pub struct Editor {
    buffer: Buffer,
    sel: Selection,
    /// Column that up/down tries to return to, so a short line in between
    /// doesn't lose it. Cleared by any other motion or edit.
    goal_col: Option<usize>,
}

impl Editor {
    pub fn new(buffer: Buffer) -> Self {
        Self {
            buffer,
            sel: Selection::default(),
            goal_col: None,
        }
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn selection(&self) -> Selection {
        self.sel
    }

    /// (line, column) of the cursor, both 0-based, column in chars.
    pub fn cursor(&self) -> (usize, usize) {
        self.line_col(self.sel.head)
    }

    /// Puts the cursor at `offset` (clamped to the text) and clears the selection.
    pub fn set_cursor(&mut self, offset: usize) {
        self.goal_col = None;
        self.move_to(offset.min(self.buffer.len_chars()), false);
    }

    pub fn selected_text(&self) -> String {
        let text: String = self
            .sel
            .range()
            .filter_map(|i| self.buffer.char_at(i))
            .collect();
        match self.buffer.line_ending() {
            LineEnding::Lf => text,
            LineEnding::Crlf => text.replace('\n', "\r\n"),
        }
    }

    /// `extend: true` is shift+motion: moves the head and keeps the anchor.
    pub fn move_cursor(&mut self, motion: Motion, extend: bool) {
        let head = self.sel.head;
        let len = self.buffer.len_chars();
        if !matches!(motion, Motion::Up | Motion::Down) {
            self.goal_col = None;
        }
        let target = match motion {
            // With a selection, plain left/right jumps to its edge instead of moving.
            Motion::Left if !extend && !self.sel.is_empty() => self.sel.range().start,
            Motion::Right if !extend && !self.sel.is_empty() => self.sel.range().end,
            Motion::Left => head.saturating_sub(1),
            Motion::Right => (head + 1).min(len),
            Motion::Up | Motion::Down => self.vertical(motion == Motion::Up),
            Motion::WordLeft => self.word_left(head),
            Motion::WordRight => self.word_right(head),
            Motion::LineStart => head - self.cursor().1,
            Motion::LineEnd => {
                let (line, col) = self.cursor();
                head - col + self.line_len(line)
            }
            Motion::DocStart => 0,
            Motion::DocEnd => len,
        };
        self.move_to(target, extend);
    }

    pub fn select_all(&mut self) {
        self.goal_col = None;
        self.sel = Selection {
            anchor: 0,
            head: self.buffer.len_chars(),
        };
    }

    /// Drops the selection, keeping the cursor where the head is.
    pub fn collapse(&mut self) {
        self.sel.anchor = self.sel.head;
    }

    /// Typing/paste: replaces the selection with `text`. One undo step.
    pub fn insert(&mut self, text: &str) {
        let start = self.sel.range().start;
        self.buffer.begin_group();
        self.delete_selection();
        let before = self.buffer.len_chars();
        self.buffer
            .insert(start, text)
            .expect("selection is always in bounds");
        // Count after insert: the buffer turns "\r\n" into one char.
        let inserted = self.buffer.len_chars() - before;
        self.buffer.end_group();
        self.set_cursor(start + inserted);
    }

    pub fn backspace(&mut self) {
        if self.sel.is_empty() {
            self.move_cursor(Motion::Left, true);
        }
        self.delete_selection();
    }

    pub fn delete_forward(&mut self) {
        if self.sel.is_empty() {
            self.move_cursor(Motion::Right, true);
        }
        self.delete_selection();
    }

    /// Undo one step and put the cursor at the change.
    pub fn undo(&mut self) -> bool {
        let pos = self.buffer.undo();
        pos.inspect(|&p| self.set_cursor(p)).is_some()
    }

    pub fn redo(&mut self) -> bool {
        let pos = self.buffer.redo();
        pos.inspect(|&p| self.set_cursor(p)).is_some()
    }

    /// Char offset for (line, col), clamped into the text: a line past the end
    /// means the last line, a column past the line's end means its end.
    pub fn offset_at(&self, line: usize, col: usize) -> usize {
        let line = line.min(self.buffer.line_count() - 1);
        self.line_start(line) + col.min(self.line_len(line))
    }

    /// Moves the head to `offset` (clamped) and keeps the anchor: shift+click, drag.
    pub fn extend_to(&mut self, offset: usize) {
        self.goal_col = None;
        self.move_to(offset.min(self.buffer.len_chars()), true);
    }

    /// Selects the next match after the selection (or the previous one before it),
    /// wrapping around the document. False when there are no matches.
    pub fn find_next(&mut self, query: &str, case_sensitive: bool, backwards: bool) -> bool {
        let matches = self.buffer.find(query, case_sensitive);
        let here = self.sel.range();
        let found = if backwards {
            matches
                .iter()
                .rev()
                .find(|m| m.end <= here.start)
                .or(matches.last())
        } else {
            matches
                .iter()
                .find(|m| m.start >= here.end)
                .or(matches.first())
        };
        let Some(m) = found.cloned() else {
            return false;
        };
        self.goal_col = None;
        self.sel = Selection {
            anchor: m.start,
            head: m.end,
        };
        true
    }

    /// If the selection is a match, replaces it (one undo step). Then selects the next match.
    /// Returns whether something was replaced.
    pub fn replace_next(&mut self, query: &str, replacement: &str, case_sensitive: bool) -> bool {
        let selected = self.sel.range();
        let is_match =
            !self.sel.is_empty() && self.buffer.find(query, case_sensitive).contains(&selected);
        if is_match {
            self.insert(replacement);
        }
        self.find_next(query, case_sensitive, false);
        is_match
    }

    /// Replaces every match as one undo step. Returns how many were replaced.
    pub fn replace_all(&mut self, query: &str, replacement: &str, case_sensitive: bool) -> usize {
        let matches = self.buffer.find(query, case_sensitive);
        self.buffer.begin_group();
        // Back to front, so earlier offsets stay valid.
        for m in matches.iter().rev() {
            self.buffer
                .delete(m.clone())
                .expect("matches are in bounds");
            self.buffer
                .insert(m.start, replacement)
                .expect("matches are in bounds");
        }
        self.buffer.end_group();
        self.set_cursor(self.sel.head);
        matches.len()
    }

    pub fn take_changes(&mut self) -> Vec<crate::buffer::Change> {
        self.buffer.take_changes()
    }

    fn move_to(&mut self, head: usize, extend: bool) {
        self.sel.head = head;
        if !extend {
            self.sel.anchor = head;
        }
    }

    fn delete_selection(&mut self) {
        let range = self.sel.range();
        self.buffer
            .delete(range.clone())
            .expect("selection is always in bounds");
        self.set_cursor(range.start);
    }

    /// (line, column) for a char offset.
    pub fn line_col(&self, offset: usize) -> (usize, usize) {
        let line = self.buffer.char_to_line(offset).unwrap_or(0);
        (line, offset - self.line_start(line))
    }

    fn line_start(&self, line: usize) -> usize {
        self.buffer.line_to_char(line).unwrap_or(0)
    }

    fn line_len(&self, line: usize) -> usize {
        self.buffer.line_len(line).unwrap_or(0)
    }

    fn vertical(&mut self, up: bool) -> usize {
        let (line, col) = self.cursor();
        let goal = *self.goal_col.get_or_insert(col);
        let last = self.buffer.line_count() - 1;
        match (up, line) {
            (true, 0) => 0,
            (false, l) if l == last => self.buffer.len_chars(),
            _ => {
                let target = if up { line - 1 } else { line + 1 };
                self.line_start(target) + goal.min(self.line_len(target))
            }
        }
    }

    /// Skip whitespace, then a run of one class (word chars or punctuation).
    fn word_right(&self, mut i: usize) -> usize {
        let at = |i| self.buffer.char_at(i).map(class);
        while at(i) == Some(CharClass::Space) {
            i += 1;
        }
        if let Some(run) = at(i) {
            while at(i).as_ref() == Some(&run) {
                i += 1;
            }
        }
        i
    }

    fn word_left(&self, mut i: usize) -> usize {
        let before = |i: usize| {
            i.checked_sub(1)
                .and_then(|j| self.buffer.char_at(j))
                .map(class)
        };
        while before(i) == Some(CharClass::Space) {
            i -= 1;
        }
        if let Some(run) = before(i) {
            while before(i).as_ref() == Some(&run) {
                i -= 1;
            }
        }
        i
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Motion::*;

    fn ed(text: &str) -> Editor {
        Editor::new(Buffer::from_text(text))
    }

    fn at(text: &str, offset: usize) -> Editor {
        let mut e = ed(text);
        e.set_cursor(offset);
        e
    }

    fn head(e: &Editor) -> usize {
        e.selection().head
    }

    // --- cursor position ---

    #[test]
    fn starts_at_zero() {
        let e = ed("abc");
        assert_eq!(e.cursor(), (0, 0));
        assert!(e.selection().is_empty());
    }

    #[test]
    fn cursor_reports_line_and_column() {
        let e = at("ab\ncde", 5);
        assert_eq!(e.cursor(), (1, 2));
    }

    #[test]
    fn set_cursor_clamps_past_the_end() {
        let e = at("abc", 99);
        assert_eq!(head(&e), 3);
    }

    // --- left / right ---

    #[test]
    fn left_right_stop_at_bounds() {
        let mut e = at("ab", 0);
        e.move_cursor(Left, false);
        assert_eq!(head(&e), 0);
        e.move_cursor(Right, false);
        e.move_cursor(Right, false);
        e.move_cursor(Right, false);
        assert_eq!(head(&e), 2);
    }

    #[test]
    fn right_crosses_line_break() {
        let mut e = at("a\nb", 1);
        e.move_cursor(Right, false);
        assert_eq!(e.cursor(), (1, 0));
    }

    #[test]
    fn right_moves_one_char_over_multibyte() {
        let mut e = at("日本", 0);
        e.move_cursor(Right, false);
        assert_eq!(head(&e), 1);
    }

    #[test]
    fn left_right_collapse_selection_to_its_edge() {
        let mut e = at("abcdef", 2);
        e.move_cursor(Right, true);
        e.move_cursor(Right, true); // selects 2..4
        e.move_cursor(Left, false);
        assert_eq!(e.selection(), Selection { anchor: 2, head: 2 });

        let mut e = at("abcdef", 4);
        e.move_cursor(Left, true);
        e.move_cursor(Left, true); // selects 2..4, head at 2
        e.move_cursor(Right, false);
        assert_eq!(e.selection(), Selection { anchor: 4, head: 4 });
    }

    // --- up / down ---

    #[test]
    fn up_down_keep_goal_column_across_short_line() {
        let mut e = at("abcdef\nab\nabcdef", 5);
        e.move_cursor(Down, false);
        assert_eq!(e.cursor(), (1, 2)); // clamped to short line
        e.move_cursor(Down, false);
        assert_eq!(e.cursor(), (2, 5)); // goal column restored
        e.move_cursor(Up, false);
        e.move_cursor(Up, false);
        assert_eq!(e.cursor(), (0, 5));
    }

    #[test]
    fn horizontal_move_resets_goal_column() {
        let mut e = at("abcdef\nab\nabcdef", 5);
        e.move_cursor(Down, false); // (1,2)
        e.move_cursor(Left, false); // (1,1)
        e.move_cursor(Down, false);
        assert_eq!(e.cursor(), (2, 1));
    }

    #[test]
    fn up_on_first_line_goes_to_start_down_on_last_goes_to_end() {
        let mut e = at("abc\ndef", 2);
        e.move_cursor(Up, false);
        assert_eq!(head(&e), 0);
        e.set_cursor(5);
        e.move_cursor(Down, false);
        assert_eq!(head(&e), 7);
    }

    // --- line / doc ---

    #[test]
    fn line_start_and_end() {
        let mut e = at("ab\ncdef\ng", 5);
        e.move_cursor(LineStart, false);
        assert_eq!(e.cursor(), (1, 0));
        e.move_cursor(LineEnd, false);
        assert_eq!(e.cursor(), (1, 4));
    }

    #[test]
    fn doc_start_and_end() {
        let mut e = at("ab\ncd", 3);
        e.move_cursor(DocEnd, false);
        assert_eq!(head(&e), 5);
        e.move_cursor(DocStart, false);
        assert_eq!(head(&e), 0);
    }

    // --- words ---

    #[test]
    fn word_right_stops_at_word_and_punctuation_runs() {
        //            0123456789012345
        let mut e = at("foo bar.baz  qux", 0);
        let mut stops = vec![];
        for _ in 0..6 {
            e.move_cursor(WordRight, false);
            stops.push(head(&e));
        }
        assert_eq!(stops, [3, 7, 8, 11, 16, 16]);
    }

    #[test]
    fn word_left_mirrors_word_right() {
        let mut e = at("foo bar.baz  qux", 16);
        let mut stops = vec![];
        for _ in 0..6 {
            e.move_cursor(WordLeft, false);
            stops.push(head(&e));
        }
        assert_eq!(stops, [13, 8, 7, 4, 0, 0]);
    }

    #[test]
    fn word_motion_crosses_lines() {
        let mut e = at("foo\n  bar", 3);
        e.move_cursor(WordRight, false);
        assert_eq!(head(&e), 9);
        e.move_cursor(WordLeft, false);
        e.move_cursor(WordLeft, false);
        assert_eq!(head(&e), 0);
    }

    #[test]
    fn underscore_and_digits_are_word_chars() {
        let mut e = at("snake_case_2 x", 0);
        e.move_cursor(WordRight, false);
        assert_eq!(head(&e), 12);
    }

    // --- selection ---

    #[test]
    fn extend_selects_and_reports_text() {
        let mut e = at("hello world", 6);
        e.move_cursor(WordRight, true);
        assert_eq!(
            e.selection(),
            Selection {
                anchor: 6,
                head: 11
            }
        );
        assert_eq!(e.selected_text(), "world");
    }

    #[test]
    fn backwards_selection_range_is_ordered() {
        let s = Selection { anchor: 5, head: 2 };
        assert_eq!(s.range(), 2..5);
    }

    #[test]
    fn select_all_and_collapse() {
        let mut e = at("ab\ncd", 1);
        e.select_all();
        assert_eq!(e.selection(), Selection { anchor: 0, head: 5 });
        e.collapse();
        assert_eq!(e.selection(), Selection { anchor: 5, head: 5 });
    }

    #[test]
    fn selected_text_keeps_file_line_endings() {
        let mut e = ed("a\r\nb");
        e.select_all();
        assert_eq!(e.selected_text(), "a\r\nb");
    }

    // --- editing ---

    #[test]
    fn insert_types_at_cursor_and_moves_it() {
        let mut e = at("ac", 1);
        e.insert("b");
        assert_eq!(e.buffer().text(), "abc");
        assert_eq!(head(&e), 2);
    }

    #[test]
    fn insert_replaces_selection_in_one_undo_step() {
        let mut e = at("hello world", 6);
        e.move_cursor(LineEnd, true);
        e.insert("there");
        assert_eq!(e.buffer().text(), "hello there");
        assert_eq!(head(&e), 11);
        assert!(e.undo());
        assert_eq!(e.buffer().text(), "hello world");
    }

    #[test]
    fn inserting_crlf_moves_cursor_one_char() {
        let mut e = ed("");
        e.insert("a\r\nb");
        assert_eq!(head(&e), 3);
        assert_eq!(e.cursor(), (1, 1));
    }

    #[test]
    fn backspace() {
        let mut e = at("abc", 2);
        e.backspace();
        assert_eq!(e.buffer().text(), "ac");
        assert_eq!(head(&e), 1);
        e.set_cursor(0);
        e.backspace();
        assert_eq!(e.buffer().text(), "ac");
    }

    #[test]
    fn delete_forward() {
        let mut e = at("abc", 1);
        e.delete_forward();
        assert_eq!(e.buffer().text(), "ac");
        assert_eq!(head(&e), 1);
        e.set_cursor(2);
        e.delete_forward();
        assert_eq!(e.buffer().text(), "ac");
    }

    #[test]
    fn backspace_and_delete_remove_selection() {
        let mut e = at("abcdef", 1);
        e.move_cursor(Right, true);
        e.move_cursor(Right, true);
        e.backspace();
        assert_eq!(e.buffer().text(), "adef");
        assert_eq!(e.selection(), Selection { anchor: 1, head: 1 });

        e.move_cursor(Right, true);
        e.delete_forward();
        assert_eq!(e.buffer().text(), "aef");
    }

    #[test]
    fn cursor_stays_valid_after_undo_and_redo() {
        let mut e = ed("");
        e.insert("hello");
        assert!(e.undo());
        assert_eq!(head(&e), 0);
        assert!(e.redo());
        assert!(head(&e) <= e.buffer().len_chars());
    }

    #[test]
    fn undo_moves_cursor_to_the_change() {
        let mut e = at("one two three", 4);
        e.insert("big ");
        e.move_cursor(DocEnd, false);
        assert!(e.undo());
        assert_eq!(head(&e), 4);
        e.move_cursor(DocStart, false);
        assert!(e.redo());
        assert_eq!(head(&e), 8);
    }

    #[test]
    fn offset_at_clamps_line_and_column() {
        let e = ed("ab\ncdef\ng");
        assert_eq!(e.offset_at(1, 2), 5);
        assert_eq!(e.offset_at(0, 99), 2, "past line end clamps to line end");
        assert_eq!(e.offset_at(99, 0), 8, "past last line clamps to last line");
        assert_eq!(e.offset_at(99, 99), 9);
    }

    #[test]
    fn extend_to_keeps_anchor() {
        let mut e = at("hello world", 2);
        e.extend_to(7);
        assert_eq!(e.selection(), Selection { anchor: 2, head: 7 });
        e.extend_to(0);
        assert_eq!(e.selection(), Selection { anchor: 2, head: 0 });
        e.extend_to(99);
        assert_eq!(e.selection().head, 11);
    }

    // --- find / replace ---

    fn sel(e: &Editor) -> Range<usize> {
        e.selection().range()
    }

    #[test]
    fn find_next_selects_matches_and_wraps() {
        //            0123456789012
        let mut e = at("ab ab ab", 1);
        assert!(e.find_next("ab", true, false));
        assert_eq!(sel(&e), 3..5);
        assert!(e.find_next("ab", true, false));
        assert_eq!(sel(&e), 6..8);
        assert!(e.find_next("ab", true, false));
        assert_eq!(sel(&e), 0..2, "wraps to the start");
    }

    #[test]
    fn find_next_from_an_empty_cursor_includes_a_match_at_the_cursor() {
        let mut e = at("xab", 1);
        assert!(e.find_next("ab", true, false));
        assert_eq!(sel(&e), 1..3);
    }

    #[test]
    fn find_backwards_and_wrap() {
        let mut e = at("ab ab ab", 4);
        assert!(e.find_next("ab", true, true));
        assert_eq!(sel(&e), 0..2);
        assert!(e.find_next("ab", true, true));
        assert_eq!(sel(&e), 6..8, "wraps to the end");
    }

    #[test]
    fn find_without_matches_keeps_selection() {
        let mut e = at("abc", 1);
        assert!(!e.find_next("zz", true, false));
        assert_eq!(sel(&e), 1..1);
    }

    #[test]
    fn find_case_insensitive() {
        let mut e = ed("Foo foo");
        assert!(e.find_next("FOO", false, false));
        assert_eq!(sel(&e), 0..3);
        assert!(e.find_next("FOO", false, false));
        assert_eq!(sel(&e), 4..7);
    }

    #[test]
    fn replace_next_replaces_only_a_selected_match() {
        let mut e = ed("a-a-a");
        assert!(!e.replace_next("a", "bb", true), "first press only finds");
        assert_eq!(sel(&e), 0..1);
        assert!(e.replace_next("a", "bb", true));
        assert_eq!(e.buffer().text(), "bb-a-a");
        assert_eq!(sel(&e), 3..4, "moves on to the next match");
        assert!(e.undo());
        assert_eq!(e.buffer().text(), "a-a-a");
    }

    #[test]
    fn replace_all_is_one_undo_step() {
        let mut e = ed("cat, Cat, cat");
        assert_eq!(e.replace_all("cat", "dog", false), 3);
        assert_eq!(e.buffer().text(), "dog, dog, dog");
        assert!(e.head_in_bounds());
        assert!(e.undo());
        assert_eq!(e.buffer().text(), "cat, Cat, cat");
        assert_eq!(e.replace_all("zzz", "y", true), 0);
    }

    #[test]
    fn replace_all_with_text_containing_the_query() {
        let mut e = ed("a a");
        assert_eq!(e.replace_all("a", "aa", true), 2);
        assert_eq!(e.buffer().text(), "aa aa");
    }

    impl Editor {
        fn head_in_bounds(&self) -> bool {
            self.sel.head <= self.buffer.len_chars() && self.sel.anchor <= self.buffer.len_chars()
        }
    }
}
