//! The colours of a script in its editor: what each part of its text is, as Python reads it.
//! The text is read by the parser the interpreter of the scripts is built on (Ruff's), which
//! goes on after what it cannot read: a script that is being typed is coloured all the same.
use ruff_python_ast::token::TokenKind;
use ruff_python_parser::{Mode, ParseOptions, parse_unchecked};

/// What a part of a script is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `def`, `if`, `import`, `True`, `None`…
    Keyword,
    /// a string, with its quotes and its prefix; of an f-string what is no `{…}`
    String,
    Number,
    Comment,
    /// the name a `def` or `class` gives
    Def,
    /// `@name` above a function or class
    Decorator,
}

/// The parts of the script `text` that have a colour: (first byte, byte after the last,
/// what it is), in the order of the text; what lies between them is plain.
pub fn spans(text: &str) -> Vec<(usize, usize, Kind)> {
    let parsed = parse_unchecked(text, ParseOptions::from(Mode::Module));
    let mut out = vec![];
    // the token before this one that is no comment; whether a decorator is being read
    let (mut last, mut decorator) = (None, false);
    for token in parsed.tokens().iter() {
        let (kind, range) = token.as_tuple();
        let (a, b) = (usize::from(range.start()), usize::from(range.end()));
        let line_start = matches!(
            last,
            None | Some(
                TokenKind::Newline
                    | TokenKind::NonLogicalNewline
                    | TokenKind::Indent
                    | TokenKind::Dedent
            )
        );
        decorator = match kind {
            TokenKind::At => line_start,
            TokenKind::Identifier | TokenKind::Dot => decorator,
            _ => false,
        };
        let what = match kind {
            _ if decorator => Some(Kind::Decorator),
            TokenKind::Comment => Some(Kind::Comment),
            TokenKind::String
            | TokenKind::FStringStart
            | TokenKind::FStringMiddle
            | TokenKind::FStringEnd
            | TokenKind::TStringStart
            | TokenKind::TStringMiddle
            | TokenKind::TStringEnd => Some(Kind::String),
            TokenKind::Int | TokenKind::Float | TokenKind::Complex => Some(Kind::Number),
            TokenKind::Identifier if matches!(last, Some(TokenKind::Def | TokenKind::Class)) => {
                Some(Kind::Def)
            }
            // a string that is not closed yet: all that follows its quote
            TokenKind::Unknown
                if text[a..b]
                    .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                    .starts_with(['"', '\'']) =>
            {
                Some(Kind::String)
            }
            k if k.is_keyword() => Some(Kind::Keyword),
            _ => None,
        };
        if let Some(what) = what.filter(|_| b > a) {
            out.push((a, b, what));
        }
        if kind != TokenKind::Comment {
            last = Some(kind);
        }
    }
    out
}

/// `spans` for an editor that works by lines: (line, first char, char after the last, what
/// it is) for the lines `rows` of `text`. A part over several lines (a string in three
/// quotes) is one on each of them.
pub fn marks(text: &str, rows: std::ops::Range<usize>) -> Vec<(usize, usize, usize, Kind)> {
    // (line, first byte, byte after its last without the line break) of the lines asked for
    let mut at = 0;
    let lines: Vec<(usize, usize, usize)> = text
        .split('\n')
        .enumerate()
        .map(|(i, l)| {
            let line = (i, at, at + l.len());
            at += l.len() + 1;
            line
        })
        .skip(rows.start)
        .take(rows.len())
        .collect();
    let mut out = vec![];
    for (a, b, kind) in spans(text) {
        for &(i, from, to) in lines.iter().filter(|(_, from, to)| a < *to && b > *from) {
            let chars = |byte: usize| text[from..byte.clamp(from, to)].chars().count();
            out.push((i, chars(a), chars(b), kind));
        }
    }
    out.sort_by_key(|m| (m.0, m.1));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(text: &str) -> Vec<(&str, Kind)> {
        spans(text)
            .into_iter()
            .map(|(a, b, k)| (&text[a..b], k))
            .collect()
    }

    /// Keywords, strings, numbers, comments, the names of definitions and decorators are
    /// told apart; names, operators and a soft keyword used as a name are plain.
    #[test]
    fn the_parts_of_a_script_are_told_apart() {
        use Kind::*;
        let text = "import vault  # the notes\n@functools.cache\ndef count(n=3):\n    match = f\"n: {n + 1.5}\"\n    return None\nclass Tidy: pass\n";
        assert_eq!(
            told(text),
            [
                ("import", Keyword),
                ("# the notes", Comment),
                ("@", Decorator),
                ("functools", Decorator),
                (".", Decorator),
                ("cache", Decorator),
                ("def", Keyword),
                ("count", Def),
                ("3", Number),
                ("f\"", String),
                ("n: ", String),
                ("1.5", Number),
                ("\"", String),
                ("return", Keyword),
                ("None", Keyword),
                ("class", Keyword),
                ("Tidy", Def),
                ("pass", Keyword),
            ]
        );
        // `@` between two values is an operator
        assert_eq!(told("a = b @ c\n"), []);
    }

    /// What cannot be read yet is no reason for no colours: the lines before and after it
    /// keep theirs, and a string that is not closed is one to its end.
    #[test]
    fn a_script_that_is_being_typed_is_coloured() {
        use Kind::*;
        assert_eq!(
            told("def f(:\n    return 1\n"),
            [
                ("def", Keyword),
                ("f", Def),
                ("return", Keyword),
                ("1", Number)
            ]
        );
        let open = told("x = 1\ns = 'abc\ny = 2\n");
        assert!(
            open.contains(&("1", Number))
                && open.contains(&("2", Number))
                && open
                    .iter()
                    .any(|(t, k)| *k == String && t.starts_with("'abc")),
            "{open:?}"
        );
        assert!(
            told("s = \"\"\"doc\nmore")
                .iter()
                .any(|(t, k)| *k == String && t.starts_with("\"\"\"doc")),
            "{:?}",
            told("s = \"\"\"doc\nmore")
        );
        assert_eq!(told(""), []);
    }

    /// For an editor: by line and character, a string over several lines on each of them,
    /// and only the lines asked for.
    #[test]
    fn marks_are_by_line_and_character() {
        use Kind::*;
        let text = "ü = \"\"\"a\nb\"\"\"\nif ü: pass\n";
        assert_eq!(
            marks(text, 0..3),
            [
                (0, 4, 8, String),
                (1, 0, 4, String),
                (2, 0, 2, Keyword),
                (2, 6, 10, Keyword)
            ]
        );
        assert_eq!(marks(text, 1..2), [(1, 0, 4, String)]);
        assert_eq!(marks(text, 5..9), []);
    }
}
