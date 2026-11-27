//! Syntax highlighting with tree-sitter. Keeps one parse tree per document,
//! updates it incrementally from `Buffer::take_changes`, and highlights only the
//! lines asked for (the ones on screen). No Tauri dependency.

use crate::buffer::Change;
use ropey::Rope;
use serde::Serialize;
use std::path::Path;
use std::sync::OnceLock;
use tree_sitter::{
    InputEdit, Language, Node, Parser, Point, Query, QueryCursor, StreamingIterator, Tree,
};

/// Class names the frontend styles. Index 0 means "no class".
const CLASSES: [&str; 7] = [
    "", "keyword", "string", "comment", "function", "type", "constant",
];

/// Maps a tree-sitter capture name (`keyword.control`, `string.escape`, ...) to a
/// class index. Anything not listed stays uncolored, on purpose: few hues.
fn class_of(capture: &str) -> u8 {
    let first = capture.split('.').next().unwrap_or("");
    match (first, capture) {
        (_, "punctuation.special" | "text.title") => 1,
        ("keyword" | "tag", _) => 1,
        ("string" | "escape", _) | (_, "text.literal") => 2,
        ("comment", _) => 3,
        ("function", _) | (_, "text.uri") => 4,
        ("type" | "constructor", _) | (_, "text.reference") => 5,
        ("constant" | "number" | "boolean", _) => 6,
        _ => 0,
    }
}

struct Grammar {
    language: Language,
    query: Query,
    /// Class index per capture index of `query`.
    classes: Vec<u8>,
}

fn grammar(lang: Lang) -> &'static Grammar {
    static GRAMMARS: [OnceLock<Grammar>; 6] = [const { OnceLock::new() }; 6];
    GRAMMARS[lang as usize].get_or_init(|| {
        use tree_sitter_javascript as js;
        use tree_sitter_typescript as ts;
        let (language, source): (Language, String) = match lang {
            Lang::Rust => (
                tree_sitter_rust::LANGUAGE.into(),
                tree_sitter_rust::HIGHLIGHTS_QUERY.into(),
            ),
            Lang::Python => (
                tree_sitter_python::LANGUAGE.into(),
                tree_sitter_python::HIGHLIGHTS_QUERY.into(),
            ),
            // The TypeScript queries only add to the JavaScript ones; TS patterns go first so they win.
            Lang::TypeScript => (
                ts::LANGUAGE_TYPESCRIPT.into(),
                format!("{}\n{}", ts::HIGHLIGHTS_QUERY, js::HIGHLIGHT_QUERY),
            ),
            Lang::Tsx => (
                ts::LANGUAGE_TSX.into(),
                format!(
                    "{}\n{}\n{}",
                    ts::HIGHLIGHTS_QUERY,
                    js::HIGHLIGHT_QUERY,
                    js::JSX_HIGHLIGHT_QUERY
                ),
            ),
            Lang::JavaScript => (
                js::LANGUAGE.into(),
                format!("{}\n{}", js::HIGHLIGHT_QUERY, js::JSX_HIGHLIGHT_QUERY),
            ),
            // ponytail: block grammar only, so headings, lists, quotes and code blocks are
            // colored but inline `code`, *emphasis* and links inside paragraphs aren't.
            // Add tree_sitter_md::INLINE_LANGUAGE as an injection to cover those.
            Lang::Markdown => (
                tree_sitter_md::LANGUAGE.into(),
                tree_sitter_md::HIGHLIGHT_QUERY_BLOCK.into(),
            ),
        };
        let query = Query::new(&language, &source).expect("bundled highlight query compiles");
        let classes = query.capture_names().iter().map(|n| class_of(n)).collect();
        Grammar {
            language,
            query,
            classes,
        }
    })
}

/// Feeds the rope to tree-sitter chunk by chunk, without copying the text.
fn parse(parser: &mut Parser, rope: &Rope, old: Option<&Tree>) -> Option<Tree> {
    parser.parse_with_options(
        &mut |byte: usize, _: Point| -> &[u8] {
            if byte >= rope.len_bytes() {
                return &[];
            }
            let (chunk, chunk_start, _, _) = rope.chunk_at_byte(byte);
            &chunk.as_bytes()[byte - chunk_start..]
        },
        old,
        None,
    )
}

fn line_byte_len(rope: &Rope, line: usize) -> usize {
    let l = rope.line(line);
    let len = l.len_bytes();
    if len > 0 && l.byte(len - 1) == b'\n' {
        len - 1
    } else {
        len
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    Rust,
    Python,
    TypeScript,
    Tsx,
    JavaScript,
    Markdown,
}

impl Lang {
    pub fn from_path(path: &Path) -> Option<Lang> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "rs" => Lang::Rust,
            "py" | "pyi" | "pyw" => Lang::Python,
            "ts" | "mts" | "cts" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            "js" | "mjs" | "cjs" | "jsx" => Lang::JavaScript,
            "md" | "markdown" => Lang::Markdown,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::Rust => "Rust",
            Lang::Python => "Python",
            Lang::TypeScript => "TypeScript",
            Lang::Tsx => "TSX",
            Lang::JavaScript => "JavaScript",
            Lang::Markdown => "Markdown",
        }
    }

    pub fn line_comment(self) -> Option<&'static str> {
        match self {
            Lang::Rust | Lang::TypeScript | Lang::Tsx | Lang::JavaScript => Some("//"),
            Lang::Python => Some("#"),
            Lang::Markdown => None,
        }
    }
}

/// A highlighted run within one line: char columns `from..to` and a class name
/// the frontend maps to a color (`keyword`, `string`, `comment`, `function`, `type`, `constant`).
pub type Span = (usize, usize, &'static str);

/// A named code symbol (function, struct, class, heading) extracted from the parse tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Symbol {
    pub name: String,
    pub kind: &'static str,
    pub line: usize,
    pub col: usize,
}

/// An enclosing scope header line (function/class/impl) for sticky scroll.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScopeHeader {
    pub line: usize,
    pub text: String,
}

pub struct Syntax {
    lang: Lang,
    parser: Parser,
    tree: Option<Tree>,
}

impl Syntax {
    /// Parses the whole text once.
    pub fn new(lang: Lang, rope: &Rope) -> Self {
        let mut parser = Parser::new();
        parser
            .set_language(&grammar(lang).language)
            .expect("bundled grammar matches the tree-sitter version");
        let tree = parse(&mut parser, rope, None);
        Self { lang, parser, tree }
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// Applies buffer changes to the tree and reparses incrementally: tree-sitter
    /// reuses every subtree the edits didn't touch.
    pub fn update(&mut self, changes: &[Change], rope: &Rope) {
        if changes.is_empty() {
            return;
        }
        if let Some(tree) = &mut self.tree {
            let point = |(row, column): (usize, usize)| Point { row, column };
            for c in changes {
                tree.edit(&InputEdit {
                    start_byte: c.start_byte,
                    old_end_byte: c.old_end_byte,
                    new_end_byte: c.new_end_byte,
                    start_position: point(c.start),
                    old_end_position: point(c.old_end),
                    new_end_position: point(c.new_end),
                });
            }
        }
        self.tree = parse(&mut self.parser, rope, self.tree.as_ref());
    }

    /// Spans for lines `start..end` (clamped), one Vec per line. Only nodes that
    /// intersect those lines are queried, so cost follows what's on screen.
    pub fn highlight(&self, rope: &Rope, start: usize, end: usize) -> Vec<Vec<Span>> {
        let end = end.min(rope.len_lines());
        if start >= end {
            return Vec::new();
        }
        let Some(tree) = &self.tree else {
            return vec![Vec::new(); end - start];
        };
        let g = grammar(self.lang);
        let range_start = rope.line_to_byte(start);
        let range_end = if end == rope.len_lines() {
            rope.len_bytes()
        } else {
            rope.line_to_byte(end)
        };

        // Collect (byte range, class) for every colored capture in range.
        let mut found: Vec<(usize, usize, u8)> = Vec::new();
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(range_start..range_end);
        let text = |node: Node| {
            rope.byte_slice(node.byte_range())
                .chunks()
                .map(str::as_bytes)
        };
        let mut captures = cursor.captures(&g.query, tree.root_node(), text);
        while let Some((m, i)) = captures.next() {
            let cap = m.captures()[*i];
            let class = g.classes[cap.index as usize];
            if class != 0 {
                let r = cap.node.byte_range();
                found.push((r.start, r.end, class));
            }
        }
        // Outer nodes first so inner ones paint over them. For the same node, the
        // first matching pattern wins (stable sort + dedup keeps the first).
        found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        found.dedup_by(|cur, prev| cur.0 == prev.0 && cur.1 == prev.1);

        // Paint classes per byte, line by line.
        let mut painted: Vec<Vec<u8>> = (start..end)
            .map(|l| vec![0; line_byte_len(rope, l)])
            .collect();
        for (s, e, class) in found {
            let (s, e) = (s.max(range_start), e.min(range_end));
            if s >= e {
                continue;
            }
            for line in rope.byte_to_line(s)..=rope.byte_to_line(e - 1) {
                if !(start..end).contains(&line) {
                    continue;
                }
                let row = &mut painted[line - start];
                let ls = rope.line_to_byte(line);
                let a = s.saturating_sub(ls).min(row.len());
                let b = (e - ls).min(row.len());
                row[a..b].fill(class);
            }
        }

        // Turn byte classes into char-column runs.
        painted
            .iter()
            .enumerate()
            .map(|(i, classes)| {
                let mut spans = Vec::new();
                let (mut byte, mut col) = (0, 0);
                let mut run: Option<(usize, u8)> = None;
                for ch in rope.line(start + i).chars().take_while(|&c| c != '\n') {
                    let class = classes[byte];
                    match run {
                        Some((_, k)) if k == class => {}
                        _ => {
                            if let Some((from, k)) = run
                                && k != 0
                            {
                                spans.push((from, col, CLASSES[k as usize]));
                            }
                            run = Some((col, class));
                        }
                    }
                    byte += ch.len_utf8();
                    col += 1;
                }
                if let Some((from, k)) = run
                    && k != 0
                {
                    spans.push((from, col, CLASSES[k as usize]));
                }
                spans
            })
            .collect()
    }

    /// Extracts top-level and nested symbols (functions, structs, classes, headings)
    /// directly from the existing tree-sitter AST.
    pub fn symbols(&self, rope: &Rope) -> Vec<Symbol> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let mut out = Vec::new();
        collect_symbols(tree.root_node(), self.lang, rope, &mut out);
        out
    }

    /// Returns up to 3 enclosing scope headers (functions, impls, classes, structs)
    /// strictly above `line`, outermost first, for sticky scroll.
    pub fn enclosing_scopes(&self, rope: &Rope, line: usize) -> Vec<ScopeHeader> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut node = tree.root_node();
        loop {
            let mut next_child = None;
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                let start_row = child.start_position().row;
                let end_row = child.end_position().row;
                if start_row <= line && end_row >= line {
                    if start_row < line && is_scope_node(self.lang, child.kind()) {
                        let text = rope
                            .get_line(start_row)
                            .map(|l| l.to_string().trim().to_string())
                            .unwrap_or_default();
                        if !text.is_empty()
                            && out.last().is_none_or(|h: &ScopeHeader| h.line != start_row)
                        {
                            out.push(ScopeHeader {
                                line: start_row,
                                text,
                            });
                        }
                    }
                    next_child = Some(child);
                    break;
                }
            }
            match next_child {
                Some(c) if out.len() < 3 => node = c,
                _ => break,
            }
        }
        out
    }
}

fn is_scope_node(lang: Lang, kind: &str) -> bool {
    match lang {
        Lang::Rust => matches!(
            kind,
            "function_item" | "impl_item" | "struct_item" | "enum_item" | "trait_item" | "mod_item"
        ),
        Lang::Python => matches!(kind, "function_definition" | "class_definition"),
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => matches!(
            kind,
            "function_declaration"
                | "method_definition"
                | "class_declaration"
                | "interface_declaration"
        ),
        Lang::Markdown => false,
    }
}

fn collect_symbols(node: Node, lang: Lang, rope: &Rope, out: &mut Vec<Symbol>) {
    let kind_label = match (lang, node.kind()) {
        (Lang::Rust, "function_item") => Some(("fn", "name")),
        (Lang::Rust, "struct_item") => Some(("struct", "name")),
        (Lang::Rust, "enum_item") => Some(("enum", "name")),
        (Lang::Rust, "trait_item") => Some(("trait", "name")),
        (Lang::Rust, "impl_item") => Some(("impl", "type")),
        (Lang::Python, "function_definition") => Some(("def", "name")),
        (Lang::Python, "class_definition") => Some(("class", "name")),
        (Lang::TypeScript | Lang::Tsx | Lang::JavaScript, "function_declaration") => {
            Some(("fn", "name"))
        }
        (Lang::TypeScript | Lang::Tsx | Lang::JavaScript, "method_definition") => {
            Some(("method", "name"))
        }
        (Lang::TypeScript | Lang::Tsx | Lang::JavaScript, "class_declaration") => {
            Some(("class", "name"))
        }
        (Lang::TypeScript | Lang::Tsx, "interface_declaration") => Some(("interface", "name")),
        (Lang::TypeScript | Lang::Tsx, "type_alias_declaration") => Some(("type", "name")),
        (Lang::TypeScript | Lang::Tsx, "enum_declaration") => Some(("enum", "name")),
        (Lang::Markdown, "atx_heading") => Some(("heading", "")),
        _ => None,
    };

    if let Some((kind, field)) = kind_label {
        let target = if field.is_empty() {
            Some(node)
        } else {
            node.child_by_field_name(field)
        };
        if let Some(t) = target {
            let text = rope.byte_slice(t.byte_range()).to_string();
            let name = text.trim().trim_start_matches('#').trim().to_string();
            if !name.is_empty() {
                let start_byte = t.start_byte();
                let line = rope.byte_to_line(start_byte);
                let col = rope.byte_to_char(start_byte) - rope.line_to_char(line);
                out.push(Symbol {
                    name,
                    kind,
                    line,
                    col,
                });
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_symbols(child, lang, rope, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    fn spans(lang: Lang, text: &str) -> Vec<Vec<Span>> {
        let rope = Rope::from_str(text);
        Syntax::new(lang, &rope).highlight(&rope, 0, usize::MAX)
    }

    /// The class covering char column `col` on `line`, if any.
    fn class_at(spans: &[Vec<Span>], line: usize, col: usize) -> Option<&'static str> {
        spans[line]
            .iter()
            .find(|(from, to, _)| (*from..*to).contains(&col))
            .map(|s| s.2)
    }

    #[test]
    fn detects_language_from_extension() {
        let lang = |p: &str| Lang::from_path(Path::new(p));
        assert_eq!(lang("main.rs"), Some(Lang::Rust));
        assert_eq!(lang("a/b/script.py"), Some(Lang::Python));
        assert_eq!(lang("stub.pyi"), Some(Lang::Python));
        assert_eq!(lang("app.ts"), Some(Lang::TypeScript));
        assert_eq!(lang("App.tsx"), Some(Lang::Tsx));
        assert_eq!(lang("x.mjs"), Some(Lang::JavaScript));
        assert_eq!(lang("README.md"), Some(Lang::Markdown));
        assert_eq!(lang("notes.txt"), None);
        assert_eq!(lang("Makefile"), None);
    }

    #[test]
    fn rust() {
        let s = spans(Lang::Rust, "fn main() {\n    let s = \"hi\"; // note\n}");
        assert_eq!(class_at(&s, 0, 0), Some("keyword"));
        assert_eq!(class_at(&s, 0, 3), Some("function"));
        assert_eq!(class_at(&s, 1, 4), Some("keyword"));
        assert_eq!(class_at(&s, 1, 13), Some("string"));
        assert_eq!(class_at(&s, 1, 20), Some("comment"));
    }

    #[test]
    fn python() {
        let s = spans(
            Lang::Python,
            "def greet(name):\n    # say hi\n    return f\"hi {name}\" if True else None\n",
        );
        assert_eq!(class_at(&s, 0, 0), Some("keyword"));
        assert_eq!(class_at(&s, 0, 4), Some("function"));
        assert_eq!(class_at(&s, 1, 4), Some("comment"));
        assert_eq!(class_at(&s, 2, 4), Some("keyword"));
        assert_eq!(class_at(&s, 2, 12), Some("string"));
        assert_eq!(class_at(&s, 2, 28), Some("constant"), "True");
    }

    #[test]
    fn python_multiline_string_covers_every_line() {
        let s = spans(Lang::Python, "x = \"\"\"\nmiddle\n\"\"\"\n");
        assert_eq!(class_at(&s, 0, 4), Some("string"));
        assert_eq!(class_at(&s, 1, 0), Some("string"));
        assert_eq!(class_at(&s, 2, 0), Some("string"));
    }

    #[test]
    fn typescript_and_tsx() {
        let s = spans(Lang::TypeScript, "const n: number = 1; // c");
        assert_eq!(class_at(&s, 0, 0), Some("keyword"));
        assert_eq!(class_at(&s, 0, 9), Some("type"));
        assert_eq!(class_at(&s, 0, 18), Some("constant"));
        assert_eq!(class_at(&s, 0, 21), Some("comment"));
        let s = spans(Lang::Tsx, "const el = <div>{'x'}</div>;");
        assert_eq!(class_at(&s, 0, 0), Some("keyword"));
    }

    #[test]
    fn javascript() {
        let s = spans(Lang::JavaScript, "function f() { return 'x' }");
        assert_eq!(class_at(&s, 0, 0), Some("keyword"));
        assert_eq!(class_at(&s, 0, 22), Some("string"));
    }

    #[test]
    fn markdown_headings_and_code() {
        let s = spans(Lang::Markdown, "# Title\n\n```\ncode\n```\n");
        assert_eq!(class_at(&s, 0, 0), Some("keyword"));
        assert_eq!(class_at(&s, 3, 0), Some("string"));
    }

    #[test]
    fn columns_are_chars_not_bytes() {
        let s = spans(Lang::Python, "s = 'é'; n = 1");
        assert_eq!(class_at(&s, 0, 4), Some("string"));
        assert_eq!(class_at(&s, 0, 6), Some("string"));
        assert_eq!(class_at(&s, 0, 7), None);
        assert_eq!(class_at(&s, 0, 13), Some("constant"));
    }

    #[test]
    fn spans_within_a_line_do_not_overlap() {
        let s = spans(Lang::Rust, "let x = \"a\\nb\"; fn f() {}");
        let mut last = 0;
        for &(from, to, _) in &s[0] {
            assert!(from >= last && to > from);
            last = to;
        }
    }

    #[test]
    fn highlight_range_is_clamped_and_offset() {
        let rope = Rope::from_str("a = 1\n# c\nb = 2");
        let syn = Syntax::new(Lang::Python, &rope);
        let s = syn.highlight(&rope, 1, 99);
        assert_eq!(s.len(), 2);
        assert_eq!(class_at(&s, 0, 0), Some("comment"));
    }

    #[test]
    fn incremental_update_matches_a_fresh_parse() {
        let mut b = Buffer::from_text("x = 1\ny = 2\n");
        let mut syn = Syntax::new(Lang::Python, b.rope());
        b.insert(6, "# ").unwrap(); // comment out line 2
        b.insert(0, "def f():\n    ").unwrap();
        syn.update(&b.take_changes(), b.rope());
        let fresh = Syntax::new(Lang::Python, b.rope());
        assert_eq!(
            syn.highlight(b.rope(), 0, usize::MAX),
            fresh.highlight(b.rope(), 0, usize::MAX)
        );
        assert_eq!(
            class_at(&syn.highlight(b.rope(), 0, 9), 2, 0),
            Some("comment")
        );
    }

    #[test]
    fn update_survives_undo() {
        let mut b = Buffer::from_text("a = 1\n");
        let mut syn = Syntax::new(Lang::Python, b.rope());
        b.insert(0, "'").unwrap();
        syn.update(&b.take_changes(), b.rope());
        b.undo();
        syn.update(&b.take_changes(), b.rope());
        let fresh = Syntax::new(Lang::Python, b.rope());
        assert_eq!(
            syn.highlight(b.rope(), 0, 9),
            fresh.highlight(b.rope(), 0, 9)
        );
    }

    #[test]
    fn symbols_extracts_functions_structs_and_headings() {
        let rust_rope = Rope::from_str("struct App {}\nimpl App {\n    fn run(&self) {}\n}\n");
        let syms = Syntax::new(Lang::Rust, &rust_rope).symbols(&rust_rope);
        let pairs: Vec<_> = syms
            .iter()
            .map(|s| (s.kind, s.name.as_str(), s.line))
            .collect();
        assert_eq!(
            pairs,
            [("struct", "App", 0), ("impl", "App", 1), ("fn", "run", 2)]
        );

        let md_rope = Rope::from_str("# Intro\n\ntext\n## Details\n");
        let md_syms = Syntax::new(Lang::Markdown, &md_rope).symbols(&md_rope);
        assert_eq!(md_syms.len(), 2);
        assert_eq!(md_syms[0].name, "Intro");
        assert_eq!(md_syms[1].name, "Details");
    }

    #[test]
    fn enclosing_scopes_returns_nested_headers() {
        let src =
            "impl App {\n    fn run(&self) {\n        let x = 1;\n        let y = 2;\n    }\n}\n";
        let rope = Rope::from_str(src);
        let syn = Syntax::new(Lang::Rust, &rope);
        assert!(syn.enclosing_scopes(&rope, 0).is_empty());
        let scopes = syn.enclosing_scopes(&rope, 3);
        assert_eq!(
            scopes,
            [
                ScopeHeader {
                    line: 0,
                    text: "impl App {".into()
                },
                ScopeHeader {
                    line: 1,
                    text: "fn run(&self) {".into()
                },
            ]
        );
    }
}
