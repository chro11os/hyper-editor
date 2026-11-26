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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    // ponytail: after undo/redo the cursor is just clamped into the text, not moved
    // to the edit. Have Buffer::undo return the edit position when that matters (M4).
    pub fn undo(&mut self) -> bool {
        let done = self.buffer.undo();
        self.set_cursor(self.sel.head);
        done
    }

    pub fn redo(&mut self) -> bool {
        let done = self.buffer.redo();
        self.set_cursor(self.sel.head);
        done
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

    fn line_col(&self, offset: usize) -> (usize, usize) {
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
}
