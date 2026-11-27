//! A buffer plus one cursor/selection. All edits go through here so the
//! cursor always points somewhere valid. No Tauri dependency.

use crate::buffer::{Buffer, FindOptions, IndentStyle, LineEnding};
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

#[derive(Clone, Copy, PartialEq, Eq)]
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

fn closing_pair(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        _ => None,
    }
}

fn is_closing_char(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}' | '"' | '\'' | '`')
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
    /// Secondary cursors/selections (Ctrl/Cmd+D, Alt+Click). Always non-overlapping
    /// with `sel` and with each other.
    extra: Vec<Selection>,
    /// Column that up/down tries to return to, so a short line in between
    /// doesn't lose it. Cleared by any other motion or edit.
    goal_col: Option<usize>,
}

impl Editor {
    pub fn new(buffer: Buffer) -> Self {
        Self {
            buffer,
            sel: Selection::default(),
            extra: Vec::new(),
            goal_col: None,
        }
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn selection(&self) -> Selection {
        self.sel
    }

    pub fn extra_selections(&self) -> &[Selection] {
        &self.extra
    }

    /// (line, column) of the cursor, both 0-based, column in chars.
    pub fn cursor(&self) -> (usize, usize) {
        self.line_col(self.sel.head)
    }

    /// Puts the cursor at `offset` (clamped to the text) and clears the selection
    /// and any extra cursors.
    pub fn set_cursor(&mut self, offset: usize) {
        self.goal_col = None;
        self.extra.clear();
        self.move_to(offset.min(self.buffer.len_chars()), false);
    }

    /// Adds (or toggles off if already present) a secondary cursor at `offset` (Alt+Click).
    pub fn add_cursor_at(&mut self, offset: usize) {
        self.goal_col = None;
        let offset = offset.min(self.buffer.len_chars());
        if let Some(i) = self
            .extra
            .iter()
            .position(|s| s.is_empty() && s.head == offset)
        {
            self.extra.remove(i);
            return;
        }
        if self.sel.is_empty() && self.sel.head == offset {
            return;
        }
        self.extra.push(Selection {
            anchor: offset,
            head: offset,
        });
        self.normalize_cursors();
    }

    /// Sorts and merges overlapping or duplicate selections across `sel` and `extra`.
    fn normalize_cursors(&mut self) {
        if self.extra.is_empty() {
            return;
        }
        let mut all: Vec<(bool, Selection)> = Vec::with_capacity(self.extra.len() + 1);
        all.push((true, self.sel));
        all.extend(self.extra.drain(..).map(|s| (false, s)));
        all.sort_by_key(|(_, s)| (s.range().start, s.range().end));

        let mut merged: Vec<(bool, Selection)> = Vec::with_capacity(all.len());
        for (is_primary, s) in all {
            if let Some((prev_primary, prev)) = merged.last_mut() {
                let pr = prev.range();
                let sr = s.range();
                let overlaps = if pr.is_empty() && sr.is_empty() {
                    pr.start == sr.start
                } else {
                    sr.start < pr.end || (sr.is_empty() && sr.start == pr.end)
                };
                if overlaps {
                    let start = pr.start.min(sr.start);
                    let end = pr.end.max(sr.end);
                    let forward = prev.head >= prev.anchor;
                    *prev = if forward {
                        Selection {
                            anchor: start,
                            head: end,
                        }
                    } else {
                        Selection {
                            anchor: end,
                            head: start,
                        }
                    };
                    *prev_primary |= is_primary;
                    continue;
                }
            }
            merged.push((is_primary, s));
        }

        let primary_idx = merged.iter().position(|(p, _)| *p).unwrap_or(0);
        self.sel = merged[primary_idx].1;
        self.extra = merged
            .into_iter()
            .enumerate()
            .filter_map(|(i, (_, s))| (i != primary_idx).then_some(s))
            .collect();
    }

    pub fn selected_text(&self) -> String {
        let mut sels: Vec<Selection> = std::iter::once(self.sel)
            .chain(self.extra.iter().copied())
            .collect();
        sels.sort_by_key(|s| s.range().start);
        let text = if sels.len() == 1 {
            sels[0]
                .range()
                .filter_map(|i| self.buffer.char_at(i))
                .collect::<String>()
        } else {
            sels.iter()
                .map(|s| {
                    s.range()
                        .filter_map(|i| self.buffer.char_at(i))
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        match self.buffer.line_ending() {
            LineEnding::Lf => text,
            LineEnding::Crlf => text.replace('\n', "\r\n"),
        }
    }

    /// Returns the selected text and deletes it as one undo step.
    /// Does nothing and returns an empty string when all selections are empty.
    pub fn cut(&mut self) -> String {
        if self.sel.is_empty() && self.extra.iter().all(Selection::is_empty) {
            return String::new();
        }
        let text = self.selected_text();
        if self.extra.is_empty() {
            self.delete_selection();
        } else {
            self.insert("");
        }
        text
    }

    fn motion_target(&self, sel: Selection, motion: Motion, extend: bool) -> usize {
        let head = sel.head;
        let len = self.buffer.len_chars();
        match motion {
            Motion::Left if !extend && !sel.is_empty() => sel.range().start,
            Motion::Right if !extend && !sel.is_empty() => sel.range().end,
            Motion::Left => head.saturating_sub(1),
            Motion::Right => (head + 1).min(len),
            Motion::Up => {
                let (line, col) = self.line_col(head);
                if line == 0 {
                    0
                } else {
                    let t = line - 1;
                    self.line_start(t) + col.min(self.line_len(t))
                }
            }
            Motion::Down => {
                let (line, col) = self.line_col(head);
                if line + 1 >= self.buffer.line_count() {
                    len
                } else {
                    let t = line + 1;
                    self.line_start(t) + col.min(self.line_len(t))
                }
            }
            Motion::WordLeft => self.word_left(head),
            Motion::WordRight => self.word_right(head),
            Motion::LineStart => {
                let (line, col) = self.line_col(head);
                let ls = head - col;
                let line_len = self.line_len(line);
                let first_non_ws = (0..line_len)
                    .find(|&i| !matches!(self.buffer.char_at(ls + i), Some(' ' | '\t')))
                    .unwrap_or(0);
                if col == first_non_ws {
                    ls
                } else {
                    ls + first_non_ws
                }
            }
            Motion::LineEnd => {
                let (line, col) = self.line_col(head);
                head - col + self.line_len(line)
            }
            Motion::DocStart => 0,
            Motion::DocEnd => len,
        }
    }

    /// `extend: true` is shift+motion: moves the head and keeps the anchor.
    pub fn move_cursor(&mut self, motion: Motion, extend: bool) {
        if !self.extra.is_empty() {
            self.goal_col = None;
            let update = |s: Selection, target: usize| {
                if extend {
                    Selection {
                        anchor: s.anchor,
                        head: target,
                    }
                } else {
                    Selection {
                        anchor: target,
                        head: target,
                    }
                }
            };
            let t = self.motion_target(self.sel, motion, extend);
            self.sel = update(self.sel, t);
            let extras: Vec<Selection> = self
                .extra
                .iter()
                .map(|&s| update(s, self.motion_target(s, motion, extend)))
                .collect();
            self.extra = extras;
            self.normalize_cursors();
            return;
        }
        if !matches!(motion, Motion::Up | Motion::Down) {
            self.goal_col = None;
        }
        let target = match motion {
            Motion::Up | Motion::Down => self.vertical(motion == Motion::Up),
            _ => self.motion_target(self.sel, motion, extend),
        };
        self.move_to(target, extend);
    }

    pub fn select_all(&mut self) {
        self.goal_col = None;
        self.extra.clear();
        self.sel = Selection {
            anchor: 0,
            head: self.buffer.len_chars(),
        };
    }

    /// Drops extra cursors and collapses the primary selection to its head (Escape).
    pub fn collapse(&mut self) {
        self.extra.clear();
        self.sel.anchor = self.sel.head;
    }

    /// Selects the word under the cursor when the selection is empty, or adds
    /// the next occurrence of the selected text as an additional cursor (Ctrl/Cmd+D).
    pub fn select_next_occurrence(&mut self) {
        if self.sel.is_empty() && self.extra.is_empty() {
            self.select_word_at(self.sel.head);
            return;
        }
        let query: String = self
            .sel
            .range()
            .filter_map(|i| self.buffer.char_at(i))
            .collect();
        if query.is_empty() {
            return;
        }
        let matches = self.buffer.find(&query, true);
        if matches.is_empty() {
            return;
        }
        let existing: Vec<Range<usize>> = std::iter::once(self.sel)
            .chain(self.extra.iter().copied())
            .map(|s| s.range())
            .collect();
        let last_end = existing.iter().map(|r| r.end).max().unwrap_or(0);
        let found = matches
            .iter()
            .find(|m| m.start >= last_end && !existing.contains(*m))
            .or_else(|| matches.iter().find(|m| !existing.contains(*m)));
        if let Some(m) = found {
            self.extra.push(Selection {
                anchor: m.start,
                head: m.end,
            });
            self.normalize_cursors();
        }
    }

    /// Inserts a newline and copies the current line's leading whitespace (up to the cursor)
    /// onto the new line as one undo step.
    pub fn newline(&mut self) {
        let start = self.sel.range().start;
        let (line, col) = self.line_col(start);
        let ls = self.line_start(line);
        let mut indent = String::from("\n");
        for i in 0..col {
            match self.buffer.char_at(ls + i) {
                Some(c @ (' ' | '\t')) => indent.push(c),
                _ => break,
            }
        }
        self.insert(&indent);
    }

    /// Inserts one indent unit (respecting per-file detected tabs/spaces, or `width` spaces)
    /// on a single-line cursor/selection, or indents every touched line of a multi-line selection.
    pub fn indent(&mut self, width: usize) {
        let unit: String = match self.buffer.indent_style() {
            Some(IndentStyle::Tabs) => "\t".to_string(),
            Some(IndentStyle::Spaces(w)) => " ".repeat(w),
            None => {
                if width == 0 {
                    return;
                }
                " ".repeat(width)
            }
        };
        let unit_chars = unit.chars().count();
        let (first, last) = self.selected_lines();
        if self.sel.is_empty() || first == last {
            self.insert(&unit);
            return;
        }
        self.buffer.begin_group();
        for line in (first..=last).rev() {
            let ls = self.line_start(line);
            self.buffer
                .insert(ls, &unit)
                .expect("line start is always in bounds");
            if self.sel.anchor >= ls {
                self.sel.anchor += unit_chars;
            }
            if self.sel.head >= ls {
                self.sel.head += unit_chars;
            }
        }
        self.buffer.end_group();
        self.goal_col = None;
    }

    /// Removes up to `width` leading spaces (or one leading tab) from every line
    /// touched by the cursor or selection as one undo step.
    pub fn outdent(&mut self, width: usize) {
        if width == 0 {
            return;
        }
        let (first, last) = self.selected_lines();
        self.buffer.begin_group();
        for line in (first..=last).rev() {
            let ls = self.line_start(line);
            let remove = if self.buffer.char_at(ls) == Some('\t') {
                1
            } else {
                (0..width)
                    .take_while(|&i| self.buffer.char_at(ls + i) == Some(' '))
                    .count()
            };
            if remove == 0 {
                continue;
            }
            self.buffer
                .delete(ls..ls + remove)
                .expect("leading indent is always in bounds");
            for pos in [&mut self.sel.anchor, &mut self.sel.head] {
                if *pos >= ls + remove {
                    *pos -= remove;
                } else if *pos > ls {
                    *pos = ls;
                }
            }
        }
        self.buffer.end_group();
        self.goal_col = None;
    }

    /// Comments or uncomments every line touched by the cursor/selection as one undo step.
    /// If every non-empty touched line already starts with `prefix` (after indentation),
    /// removes `prefix` and an optional following space; otherwise inserts `"{prefix} "`
    /// at the minimum indentation of the non-empty touched lines.
    pub fn toggle_comment(&mut self, prefix: &str) {
        if prefix.is_empty() {
            return;
        }
        let (first, last) = self.selected_lines();
        let lines: Vec<String> = (first..=last).filter_map(|l| self.buffer.line(l)).collect();
        let non_empty: Vec<&str> = lines
            .iter()
            .map(String::as_str)
            .filter(|l| !l.trim().is_empty())
            .collect();
        let uncomment =
            !non_empty.is_empty() && non_empty.iter().all(|l| l.trim_start().starts_with(prefix));

        self.buffer.begin_group();
        if uncomment {
            let prefix_chars = prefix.chars().count();
            for (idx, text) in lines.iter().enumerate().rev() {
                let trimmed = text.trim_start();
                if !trimmed.starts_with(prefix) {
                    continue;
                }
                let ws_chars = text.chars().count() - trimmed.chars().count();
                let extra_space = usize::from(trimmed[prefix.len()..].starts_with(' '));
                let remove = prefix_chars + extra_space;
                let at = self.line_start(first + idx) + ws_chars;
                self.buffer
                    .delete(at..at + remove)
                    .expect("comment prefix is always in bounds");
                for pos in [&mut self.sel.anchor, &mut self.sel.head] {
                    if *pos >= at + remove {
                        *pos -= remove;
                    } else if *pos > at {
                        *pos = at;
                    }
                }
            }
        } else {
            let min_indent = non_empty
                .iter()
                .map(|l| l.chars().count() - l.trim_start().chars().count())
                .min()
                .unwrap_or(0);
            let insert_text = format!("{prefix} ");
            let insert_len = insert_text.chars().count();
            for (idx, text) in lines.iter().enumerate().rev() {
                if first != last && text.trim().is_empty() {
                    continue;
                }
                let ls = self.line_start(first + idx);
                let col = min_indent.min(text.chars().count());
                let at = ls + col;
                self.buffer
                    .insert(at, &insert_text)
                    .expect("comment column is always in bounds");
                for pos in [&mut self.sel.anchor, &mut self.sel.head] {
                    if *pos >= at {
                        *pos += insert_len;
                    }
                }
            }
        }
        self.buffer.end_group();
        self.goal_col = None;
    }

    /// Moves the line(s) touched by the cursor/selection one line up or down,
    /// preserving the selection, as one undo step.
    pub fn move_selected_lines(&mut self, up: bool) {
        let (first, last) = self.selected_lines();
        if (up && first == 0) || (!up && last + 1 >= self.buffer.line_count()) {
            return;
        }
        self.buffer.begin_group();
        if up {
            let prev = first - 1;
            let prev_start = self.line_start(prev);
            let block_start = self.line_start(first);
            let block_end = self.line_start(last) + self.line_len(last);
            let prev_text = self.buffer.line(prev).unwrap_or_default();
            let block_text: String = (block_start..block_end)
                .filter_map(|i| self.buffer.char_at(i))
                .collect();
            let shift = block_start - prev_start;
            let replacement = format!("{block_text}\n{prev_text}");
            self.buffer
                .delete(prev_start..block_end)
                .expect("line block is in bounds");
            self.buffer
                .insert(prev_start, &replacement)
                .expect("line start is in bounds");
            self.sel.anchor -= shift;
            self.sel.head -= shift;
        } else {
            let next = last + 1;
            let block_start = self.line_start(first);
            let next_start = self.line_start(next);
            let next_end = next_start + self.line_len(next);
            let block_text: String = (block_start..next_start - 1)
                .filter_map(|i| self.buffer.char_at(i))
                .collect();
            let next_text = self.buffer.line(next).unwrap_or_default();
            let shift = next_text.chars().count() + 1;
            let replacement = format!("{next_text}\n{block_text}");
            self.buffer
                .delete(block_start..next_end)
                .expect("line block is in bounds");
            self.buffer
                .insert(block_start, &replacement)
                .expect("line start is in bounds");
            self.sel.anchor += shift;
            self.sel.head += shift;
        }
        self.buffer.end_group();
        self.goal_col = None;
    }

    /// Duplicates the line(s) touched by the cursor/selection below them as one undo step.
    pub fn duplicate_lines(&mut self) {
        let (first, last) = self.selected_lines();
        let block_start = self.line_start(first);
        let block_end = self.line_start(last) + self.line_len(last);
        let block_text: String = (block_start..block_end)
            .filter_map(|i| self.buffer.char_at(i))
            .collect();
        let inserted = format!("\n{block_text}");
        let shift = inserted.chars().count();
        self.buffer
            .insert(block_end, &inserted)
            .expect("line end is in bounds");
        self.sel.anchor += shift;
        self.sel.head += shift;
        self.goal_col = None;
    }

    /// Deletes all line(s) touched by the cursor/selection as one undo step.
    pub fn delete_lines(&mut self) {
        let (first, last) = self.selected_lines();
        let start = self.line_start(first);
        let (delete_range, cursor) = match self.buffer.line_to_char(last + 1) {
            Some(next_start) => (start..next_start, start),
            None if first > 0 => (
                start - 1..self.buffer.len_chars(),
                self.line_start(first - 1),
            ),
            None => (0..self.buffer.len_chars(), 0),
        };
        self.buffer
            .delete(delete_range)
            .expect("line range is in bounds");
        self.set_cursor(cursor);
    }

    /// Inclusive `(first_line, last_line)` touched by the cursor or selection.
    /// A non-empty selection ending at column 0 of a later line does not include that line.
    fn selected_lines(&self) -> (usize, usize) {
        let range = self.sel.range();
        let (first, _) = self.line_col(range.start);
        let (mut last, last_col) = self.line_col(range.end);
        if !range.is_empty() && last > first && last_col == 0 {
            last -= 1;
        }
        (first, last)
    }

    /// Typing/paste: replaces every selection with `text`. One undo step.
    pub fn insert(&mut self, text: &str) {
        if self.extra.is_empty() {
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
            return;
        }

        let mut all: Vec<(bool, Selection)> = Vec::with_capacity(self.extra.len() + 1);
        all.push((true, self.sel));
        all.extend(self.extra.drain(..).map(|s| (false, s)));
        all.sort_by_key(|(_, s)| s.range().start);

        let mut shift: isize = 0;
        self.buffer.begin_group();
        for (_, s) in &mut all {
            let r = s.range();
            let start = (r.start as isize + shift) as usize;
            let old_len = r.len();
            if old_len > 0 {
                self.buffer
                    .delete(start..start + old_len)
                    .expect("selection is always in bounds");
            }
            let before = self.buffer.len_chars();
            if !text.is_empty() {
                self.buffer
                    .insert(start, text)
                    .expect("selection is always in bounds");
            }
            let inserted = self.buffer.len_chars() - before;
            let pos = start + inserted;
            *s = Selection {
                anchor: pos,
                head: pos,
            };
            shift += inserted as isize - old_len as isize;
        }
        self.buffer.end_group();

        let primary_idx = all.iter().position(|(p, _)| *p).unwrap_or(0);
        self.sel = all[primary_idx].1;
        self.extra = all
            .into_iter()
            .enumerate()
            .filter_map(|(i, (_, s))| (i != primary_idx).then_some(s))
            .collect();
        self.goal_col = None;
    }

    /// Interactive single-character typing with auto-closing pairs, surround-selection,
    /// and skip-over when typing a closing delimiter already ahead of the cursor.
    pub fn type_char(&mut self, ch: char) {
        if !self.extra.is_empty() {
            let mut s = [0u8; 4];
            self.insert(ch.encode_utf8(&mut s));
            return;
        }
        if !self.sel.is_empty() {
            if let Some(close) = closing_pair(ch) {
                let range = self.sel.range();
                let forward = self.sel.head >= self.sel.anchor;
                let mut open_s = [0u8; 4];
                let mut close_s = [0u8; 4];
                self.buffer.begin_group();
                self.buffer
                    .insert(range.end, close.encode_utf8(&mut close_s))
                    .expect("selection end is in bounds");
                self.buffer
                    .insert(range.start, ch.encode_utf8(&mut open_s))
                    .expect("selection start is in bounds");
                self.buffer.end_group();
                self.sel = if forward {
                    Selection {
                        anchor: range.start + 1,
                        head: range.end + 1,
                    }
                } else {
                    Selection {
                        anchor: range.end + 1,
                        head: range.start + 1,
                    }
                };
                self.goal_col = None;
                return;
            }
            let mut s = [0u8; 4];
            self.insert(ch.encode_utf8(&mut s));
            return;
        }

        let pos = self.sel.head;
        let next = self.buffer.char_at(pos);
        if is_closing_char(ch) && next == Some(ch) {
            self.set_cursor(pos + 1);
            return;
        }
        if let Some(close) = closing_pair(ch) {
            let next_is_word = next.is_some_and(|c| class(c) == CharClass::Word);
            let prev_is_word = pos
                .checked_sub(1)
                .and_then(|i| self.buffer.char_at(i))
                .is_some_and(|c| class(c) == CharClass::Word);
            let skip_quote = ch == '\'' && prev_is_word;
            if !next_is_word && !skip_quote {
                let mut pair = String::with_capacity(2);
                pair.push(ch);
                pair.push(close);
                self.buffer
                    .insert(pos, &pair)
                    .expect("cursor is always in bounds");
                self.set_cursor(pos + 1);
                return;
            }
        }
        let mut s = [0u8; 4];
        self.insert(ch.encode_utf8(&mut s));
    }

    /// Returns the identifier word (`[A-Za-z0-9_]+`, len >= 2) under the cursor
    /// or matching the current selection, for subtle word-occurrence highlighting.
    pub fn word_under_cursor(&self) -> Option<String> {
        if !self.sel.is_empty() {
            let range = self.sel.range();
            if range.len() < 2 || range.len() > 128 {
                return None;
            }
            let mut out = String::with_capacity(range.len());
            for i in range {
                let c = self.buffer.char_at(i)?;
                if class(c) != CharClass::Word {
                    return None;
                }
                out.push(c);
            }
            return Some(out);
        }
        let pos = self.sel.head;
        let pivot = if self
            .buffer
            .char_at(pos)
            .is_some_and(|c| class(c) == CharClass::Word)
        {
            pos
        } else {
            let prev = pos.checked_sub(1)?;
            if !self
                .buffer
                .char_at(prev)
                .is_some_and(|c| class(c) == CharClass::Word)
            {
                return None;
            }
            prev
        };
        let mut start = pivot;
        while let Some(prev) = start.checked_sub(1) {
            if self
                .buffer
                .char_at(prev)
                .is_some_and(|c| class(c) == CharClass::Word)
            {
                start = prev;
            } else {
                break;
            }
        }
        let mut end = pivot + 1;
        while self
            .buffer
            .char_at(end)
            .is_some_and(|c| class(c) == CharClass::Word)
        {
            end += 1;
        }
        if end - start < 2 || end - start > 128 {
            return None;
        }
        let mut out = String::with_capacity(end - start);
        for i in start..end {
            out.push(self.buffer.char_at(i)?);
        }
        Some(out)
    }

    pub fn backspace(&mut self) {
        if !self.extra.is_empty() {
            self.delete_multi(Motion::Left);
            return;
        }
        if self.sel.is_empty() {
            let pos = self.sel.head;
            if let (Some(prev), Some(next)) = (
                pos.checked_sub(1).and_then(|i| self.buffer.char_at(i)),
                self.buffer.char_at(pos),
            ) && closing_pair(prev) == Some(next)
            {
                self.buffer
                    .delete(pos - 1..pos + 1)
                    .expect("pair is always in bounds");
                self.set_cursor(pos - 1);
                return;
            }
            self.move_cursor(Motion::Left, true);
        }
        self.delete_selection();
    }

    pub fn delete_forward(&mut self) {
        if !self.extra.is_empty() {
            self.delete_multi(Motion::Right);
            return;
        }
        if self.sel.is_empty() {
            self.move_cursor(Motion::Right, true);
        }
        self.delete_selection();
    }

    pub fn delete_word_left(&mut self) {
        if !self.extra.is_empty() {
            self.delete_multi(Motion::WordLeft);
            return;
        }
        if self.sel.is_empty() {
            self.move_cursor(Motion::WordLeft, true);
        }
        self.delete_selection();
    }

    pub fn delete_word_right(&mut self) {
        if !self.extra.is_empty() {
            self.delete_multi(Motion::WordRight);
            return;
        }
        if self.sel.is_empty() {
            self.move_cursor(Motion::WordRight, true);
        }
        self.delete_selection();
    }

    fn delete_multi(&mut self, motion: Motion) {
        if self.sel.is_empty() {
            self.sel.head = self.motion_target(self.sel, motion, true);
        }
        let extras: Vec<Selection> = self
            .extra
            .iter()
            .map(|&s| {
                if s.is_empty() {
                    Selection {
                        anchor: s.anchor,
                        head: self.motion_target(s, motion, true),
                    }
                } else {
                    s
                }
            })
            .collect();
        self.extra = extras;
        self.normalize_cursors();
        self.insert("");
    }

    /// Moves the cursor vertically by `delta` lines (negative = up, positive = down),
    /// preserving the goal column and clamping to the start/end of the document.
    pub fn move_lines(&mut self, delta: isize, extend: bool) {
        let target = self.vertical_by(delta);
        self.move_to(target, extend);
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

    /// Selects the contiguous run of word, punctuation, or horizontal whitespace
    /// around `offset` without crossing line breaks (double-click).
    pub fn select_word_at(&mut self, offset: usize) {
        self.goal_col = None;
        let offset = offset.min(self.buffer.len_chars());
        let non_nl = |i: usize| self.buffer.char_at(i).filter(|&c| c != '\n');
        let Some((pivot, ch)) = non_nl(offset).map(|c| (offset, c)).or_else(|| {
            offset
                .checked_sub(1)
                .and_then(|i| non_nl(i).map(|c| (i, c)))
        }) else {
            self.move_to(offset, false);
            return;
        };
        let target = class(ch);
        let mut start = pivot;
        while let Some(prev) = start.checked_sub(1) {
            if non_nl(prev).map(class) == Some(target) {
                start = prev;
            } else {
                break;
            }
        }
        let mut end = pivot + 1;
        while non_nl(end).map(class) == Some(target) {
            end += 1;
        }
        self.sel = Selection {
            anchor: start,
            head: end,
        };
    }

    /// Selects all of `line`, including its trailing line break if any (triple-click).
    pub fn select_line_at(&mut self, line: usize) {
        self.goal_col = None;
        let line = line.min(self.buffer.line_count() - 1);
        let anchor = self.line_start(line);
        let head = self
            .buffer
            .line_to_char(line + 1)
            .unwrap_or_else(|| self.buffer.len_chars());
        self.sel = Selection { anchor, head };
    }

    /// Selects the next match after the selection (or the previous one before it),
    /// wrapping around the document. False when there are no matches.
    pub fn find_next(&mut self, query: &str, case_sensitive: bool, backwards: bool) -> bool {
        self.find_next_with(
            query,
            FindOptions {
                case_sensitive,
                ..Default::default()
            },
            backwards,
        )
    }

    pub fn find_next_with(&mut self, query: &str, opts: FindOptions, backwards: bool) -> bool {
        let matches = self.buffer.find_with(query, opts);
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
        self.replace_next_with(
            query,
            replacement,
            FindOptions {
                case_sensitive,
                ..Default::default()
            },
        )
    }

    pub fn replace_next_with(&mut self, query: &str, replacement: &str, opts: FindOptions) -> bool {
        let selected = self.sel.range();
        let is_match =
            !self.sel.is_empty() && self.buffer.find_with(query, opts).contains(&selected);
        if is_match {
            self.insert(replacement);
        }
        self.find_next_with(query, opts, false);
        is_match
    }

    /// Replaces every match as one undo step. Returns how many were replaced.
    pub fn replace_all(&mut self, query: &str, replacement: &str, case_sensitive: bool) -> usize {
        self.replace_all_with(
            query,
            replacement,
            FindOptions {
                case_sensitive,
                ..Default::default()
            },
        )
    }

    pub fn replace_all_with(&mut self, query: &str, replacement: &str, opts: FindOptions) -> usize {
        let matches = self.buffer.find_with(query, opts);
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

    /// Returns `(open, close)` char offsets for the bracket pair adjacent to the
    /// cursor (when there is no selection), scanning at most 50,000 chars.
    pub fn matching_brackets(&self) -> Option<(usize, usize)> {
        if !self.sel.is_empty() {
            return None;
        }
        const MAX_SCAN: usize = 50_000;
        let pair = |c: char| match c {
            '(' => Some((')', true)),
            '[' => Some((']', true)),
            '{' => Some(('}', true)),
            ')' => Some(('(', false)),
            ']' => Some(('[', false)),
            '}' => Some(('{', false)),
            _ => None,
        };
        let head = self.sel.head;
        let (pos, ch, (mate, forward)) = self
            .buffer
            .char_at(head)
            .and_then(|c| pair(c).map(|p| (head, c, p)))
            .or_else(|| {
                head.checked_sub(1).and_then(|i| {
                    self.buffer
                        .char_at(i)
                        .and_then(|c| pair(c).map(|p| (i, c, p)))
                })
            })?;

        let mut depth: usize = 1;
        if forward {
            let limit = (pos + 1 + MAX_SCAN).min(self.buffer.len_chars());
            for i in (pos + 1)..limit {
                match self.buffer.char_at(i) {
                    Some(c) if c == ch => depth += 1,
                    Some(c) if c == mate => {
                        depth -= 1;
                        if depth == 0 {
                            return Some((pos, i));
                        }
                    }
                    _ => {}
                }
            }
        } else {
            let start = pos.saturating_sub(MAX_SCAN);
            for i in (start..pos).rev() {
                match self.buffer.char_at(i) {
                    Some(c) if c == ch => depth += 1,
                    Some(c) if c == mate => {
                        depth -= 1;
                        if depth == 0 {
                            return Some((i, pos));
                        }
                    }
                    _ => {}
                }
            }
        }
        None
    }

    pub fn take_changes(&mut self) -> Vec<crate::buffer::Change> {
        self.buffer.take_changes()
    }

    /// Switches between LF and CRLF line endings for saving.
    pub fn toggle_line_ending(&mut self) {
        let next = match self.buffer.line_ending() {
            LineEnding::Lf => LineEnding::Crlf,
            LineEnding::Crlf => LineEnding::Lf,
        };
        self.buffer.set_line_ending(next);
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
        self.vertical_by(if up { -1 } else { 1 })
    }

    fn vertical_by(&mut self, delta: isize) -> usize {
        let (line, col) = self.cursor();
        let goal = *self.goal_col.get_or_insert(col);
        let last = self.buffer.line_count() - 1;
        if delta < 0 {
            let step = delta.unsigned_abs();
            if line < step {
                return 0;
            }
            let target = line - step;
            self.line_start(target) + goal.min(self.line_len(target))
        } else {
            let target = line.saturating_add(delta as usize);
            if target > last {
                return self.buffer.len_chars();
            }
            self.line_start(target) + goal.min(self.line_len(target))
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
    fn smart_home_toggles_between_first_non_whitespace_and_column_zero() {
        let mut e = at("    let x = 1;", 10);
        e.move_cursor(LineStart, false);
        assert_eq!(e.cursor(), (0, 4), "first press lands on first non-ws");
        e.move_cursor(LineStart, false);
        assert_eq!(e.cursor(), (0, 0), "second press goes to column 0");
        e.move_cursor(LineStart, false);
        assert_eq!(e.cursor(), (0, 4), "toggles back to first non-ws");

        // All-whitespace line goes straight to column 0.
        let mut ws = at("    ", 3);
        ws.move_cursor(LineStart, false);
        assert_eq!(ws.cursor(), (0, 0));
    }

    #[test]
    fn select_next_occurrence_selects_word_then_adds_next_cursor() {
        let mut e = at("foo bar foo baz", 1); // inside first "foo"
        e.select_next_occurrence();
        assert_eq!(e.selected_text(), "foo");
        assert_eq!(e.selection().range(), 0..3);
        assert!(e.extra_selections().is_empty());
        e.select_next_occurrence();
        assert_eq!(e.selection().range(), 0..3);
        assert_eq!(e.extra_selections().len(), 1);
        assert_eq!(e.extra_selections()[0].range(), 8..11);
        e.select_next_occurrence();
        assert_eq!(e.extra_selections().len(), 1, "does not duplicate existing");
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

    #[test]
    fn cut_returns_selected_text_and_deletes_it() {
        let mut e = at("hello\r\nworld", 0);
        e.move_cursor(DocEnd, true);
        assert_eq!(e.cut(), "hello\r\nworld");
        assert_eq!(e.buffer().text(), "");
        assert!(e.undo());
        assert_eq!(e.buffer().text(), "hello\r\nworld");
    }

    #[test]
    fn cut_with_empty_selection_is_a_noop() {
        let mut e = at("abc", 1);
        assert_eq!(e.cut(), "");
        assert_eq!(e.buffer().text(), "abc");
        assert!(!e.undo());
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
    fn delete_word_left_and_right() {
        let mut e = at("foo bar baz", 7);
        e.delete_word_left();
        assert_eq!(e.buffer().text(), "foo  baz");
        e.delete_word_right();
        assert_eq!(e.buffer().text(), "foo ");
        assert!(e.undo());
        assert_eq!(e.buffer().text(), "foo  baz");
    }

    #[test]
    fn move_lines_pages_and_keeps_goal_column() {
        let mut e = at("abcdef\n1\n2\n3\n4\nabcdef", 5);
        e.move_lines(3, false);
        assert_eq!(e.cursor(), (3, 1));
        e.move_lines(2, false);
        assert_eq!(e.cursor(), (5, 5));
        e.move_lines(-10, true);
        assert_eq!(e.cursor(), (0, 0));
        assert_eq!(e.selection().anchor, e.offset_at(5, 5));
    }

    #[test]
    fn newline_auto_indents_to_current_line_leading_whitespace() {
        let mut e = at("    let x = 1;", 14);
        e.newline();
        assert_eq!(e.buffer().text(), "    let x = 1;\n    ");
        assert_eq!(e.cursor(), (1, 4));
        assert!(e.undo());
        assert_eq!(e.buffer().text(), "    let x = 1;");

        // Cursor inside leading whitespace only copies whitespace before cursor.
        let mut e2 = at("    foo", 2);
        e2.newline();
        assert_eq!(e2.buffer().text(), "  \n    foo");
        assert_eq!(e2.cursor(), (1, 2));
    }

    #[test]
    fn indent_and_outdent_handle_single_and_multiline_selections() {
        let mut e = at("a", 0);
        e.indent(2);
        assert_eq!(e.buffer().text(), "  a");

        // Multiline indent indents every touched line in one undo step.
        let mut m = at("one\ntwo\nthree", 1);
        m.extend_to(6); // spans line 0 and line 1
        m.indent(2);
        assert_eq!(m.buffer().text(), "  one\n  two\nthree");
        assert_eq!(m.selected_text(), "ne\n  tw");
        assert!(m.undo());
        assert_eq!(m.buffer().text(), "one\ntwo\nthree");

        // Outdent removes up to width spaces (or 1 tab) on current or selected lines.
        let mut o = at("    one\n\ttwo\n three", 0);
        o.select_all();
        o.outdent(2);
        assert_eq!(o.buffer().text(), "  one\ntwo\nthree");
        assert!(o.undo());
        assert_eq!(o.buffer().text(), "    one\n\ttwo\n three");
    }

    #[test]
    fn toggle_comment_comments_and_uncomments_at_common_indent() {
        let mut e = at("    let a = 1;\n        let b = 2;", 4);
        e.select_all();
        e.toggle_comment("//");
        assert_eq!(
            e.buffer().text(),
            "    // let a = 1;\n    //     let b = 2;"
        );
        e.toggle_comment("//");
        assert_eq!(e.buffer().text(), "    let a = 1;\n        let b = 2;");
        assert!(e.undo());
        assert_eq!(
            e.buffer().text(),
            "    // let a = 1;\n    //     let b = 2;"
        );
    }

    #[test]
    fn move_selected_lines_up_and_down_preserves_selection() {
        let mut e = at("one\ntwo\nthree", 5); // on "two"
        e.move_selected_lines(true);
        assert_eq!(e.buffer().text(), "two\none\nthree");
        assert_eq!(e.cursor(), (0, 1));
        e.move_selected_lines(true); // already at top: no-op
        assert_eq!(e.buffer().text(), "two\none\nthree");
        e.move_selected_lines(false);
        e.move_selected_lines(false);
        assert_eq!(e.buffer().text(), "one\nthree\ntwo");
        assert_eq!(e.cursor(), (2, 1));
    }

    #[test]
    fn duplicate_and_delete_lines() {
        let mut e = at("a\nb\nc", 2); // on "b"
        e.duplicate_lines();
        assert_eq!(e.buffer().text(), "a\nb\nb\nc");
        assert_eq!(e.cursor(), (2, 0));
        e.delete_lines();
        assert_eq!(e.buffer().text(), "a\nb\nc");
        // Deleting the last line removes the preceding newline.
        e.set_cursor(4); // on "c"
        e.delete_lines();
        assert_eq!(e.buffer().text(), "a\nb");
        assert!(e.undo());
        assert_eq!(e.buffer().text(), "a\nb\nc");
    }

    #[test]
    fn matching_brackets_finds_nested_pairs_at_or_before_cursor() {
        //            01234567890
        let mut e = at("fn(a[0], b)", 2); // on '('
        assert_eq!(e.matching_brackets(), Some((2, 10)));
        e.set_cursor(11); // right after ')'
        assert_eq!(e.matching_brackets(), Some((2, 10)));
        e.set_cursor(4); // on '['
        assert_eq!(e.matching_brackets(), Some((4, 6)));
        e.set_cursor(0); // on 'f'
        assert_eq!(e.matching_brackets(), None);

        // Unmatched bracket returns None.
        let unmatched = at("(abc", 0);
        assert_eq!(unmatched.matching_brackets(), None);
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

    #[test]
    fn select_word_at_selects_contiguous_class_without_crossing_newline() {
        let mut e = ed("foo_1  bar\nbaz");
        e.select_word_at(2);
        assert_eq!(e.selected_text(), "foo_1");
        e.select_word_at(5);
        assert_eq!(e.selected_text(), "  ");
        // Clicking at line end (on '\n') selects the last word on that line.
        e.select_word_at(10);
        assert_eq!(e.selected_text(), "bar");
        // Empty line leaves an empty selection.
        let mut empty = ed("\n");
        empty.select_word_at(0);
        assert!(empty.selection().is_empty());
    }

    #[test]
    fn select_line_at_selects_full_line_including_newline() {
        let mut e = ed("first\nsecond\nlast");
        e.select_line_at(0);
        assert_eq!(e.selected_text(), "first\n");
        e.select_line_at(2);
        assert_eq!(e.selected_text(), "last");
        e.select_line_at(99);
        assert_eq!(e.selected_text(), "last");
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

    #[test]
    fn type_char_auto_closes_skips_over_surrounds_and_backspace_deletes_pair() {
        let mut e = ed("");
        e.type_char('(');
        assert_eq!(e.buffer().text(), "()");
        assert_eq!(e.cursor(), (0, 1));
        e.type_char(')');
        assert_eq!(e.buffer().text(), "()");
        assert_eq!(e.cursor(), (0, 2));

        // Backspace inside empty pair deletes both delimiters.
        e.set_cursor(1);
        e.backspace();
        assert_eq!(e.buffer().text(), "");
        assert_eq!(e.cursor(), (0, 0));

        // Surround selection wraps and preserves selection inside delimiters.
        e.insert("hello");
        e.select_all();
        e.type_char('"');
        assert_eq!(e.buffer().text(), "\"hello\"");
        assert_eq!(e.selected_text(), "hello");
        assert!(e.undo());
        assert_eq!(e.buffer().text(), "hello");

        // Apostrophe after a word does not auto-close (e.g. don't, 'a).
        e.set_cursor(e.buffer().len_chars());
        e.type_char('\'');
        assert_eq!(e.buffer().text(), "hello'");
    }

    #[test]
    fn word_under_cursor_finds_identifier_only() {
        let mut e = ed("foo_bar + foo_bar(x)");
        e.set_cursor(2);
        assert_eq!(e.word_under_cursor().as_deref(), Some("foo_bar"));
        e.set_cursor(8); // on '+'
        assert_eq!(e.word_under_cursor(), None);
        e.set_cursor(18); // on single-char 'x'
        assert_eq!(e.word_under_cursor(), None);
    }

    #[test]
    fn multi_cursor_ctrl_d_and_alt_click_edit_all_cursors_as_one_undo_step() {
        let mut e = ed("foo = 1\nfoo = 2\nfoo = 3");
        e.set_cursor(1);
        e.select_next_occurrence(); // selects first "foo"
        assert_eq!(e.selected_text(), "foo");
        assert!(e.extra_selections().is_empty());

        e.select_next_occurrence(); // adds second "foo"
        e.select_next_occurrence(); // adds third "foo"
        assert_eq!(e.extra_selections().len(), 2);

        e.insert("bar");
        assert_eq!(e.buffer().text(), "bar = 1\nbar = 2\nbar = 3");
        assert_eq!(e.extra_selections().len(), 2);

        e.backspace();
        assert_eq!(e.buffer().text(), "ba = 1\nba = 2\nba = 3");

        e.collapse();
        assert!(e.extra_selections().is_empty());

        // Alt+Click adds a second cursor and typing edits both.
        e.set_cursor(0);
        e.add_cursor_at(7);
        assert_eq!(e.extra_selections().len(), 1);
        e.insert("// ");
        assert_eq!(e.buffer().text(), "// ba = 1\n// ba = 2\nba = 3");
        assert!(e.undo());
        assert_eq!(e.buffer().text(), "ba = 1\nba = 2\nba = 3");
    }

    impl Editor {
        fn head_in_bounds(&self) -> bool {
            self.sel.head <= self.buffer.len_chars() && self.sel.anchor <= self.buffer.len_chars()
        }
    }
}
