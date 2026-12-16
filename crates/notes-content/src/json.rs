//! JSON as it is shown: indented anew (`format`) and coloured (`spans`), both from its tokens
//! alone. Nothing is parsed into values, so no key changes its place, no number its digits,
//! and a file that is no valid JSON is shown as far as its tokens go.
use crate::code::{Span, Token};

/// A token of a JSON text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    /// `{` or `[`
    Open,
    /// `}` or `]`
    Close,
    Comma,
    Colon,
    Str,
    Num,
    /// `true`, `false`, `null`
    Word,
    /// `// …` or `/* … */`, which some files have although JSON has none
    Comment,
    /// anything else, up to the next blank or sign
    Junk,
}

/// The tokens of `text` in its order: (first byte, byte after the last, what it is). The
/// blanks between them are left out.
fn lex(text: &str) -> Vec<(usize, usize, Tok)> {
    let b = text.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let tok = match b[i] {
            c if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'{' | b'[' => {
                i += 1;
                Tok::Open
            }
            b'}' | b']' => {
                i += 1;
                Tok::Close
            }
            b',' => {
                i += 1;
                Tok::Comma
            }
            b':' => {
                i += 1;
                Tok::Colon
            }
            b'"' => {
                i += 1;
                // (to its closing quote; one that is not closed ends with its line)
                while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                    i += if b[i] == b'\\' && i + 1 < b.len() && b[i + 1] != b'\n' {
                        2
                    } else {
                        1
                    };
                }
                if i < b.len() && b[i] == b'"' {
                    i += 1;
                }
                Tok::Str
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                Tok::Comment
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = text[i + 2..].find("*/").map_or(b.len(), |e| i + 2 + e + 2);
                Tok::Comment
            }
            _ => {
                while i < b.len() && !b[i].is_ascii_whitespace() && !b"{}[],:\"".contains(&b[i]) {
                    i += 1;
                }
                // (never an empty token: the loop above stops at once on none of these)
                let word = &text[start..i];
                if matches!(word, "true" | "false" | "null") {
                    Tok::Word
                } else if word.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
                    Tok::Num
                } else {
                    Tok::Junk
                }
            }
        };
        out.push((start, i, tok));
    }
    out
}

/// The coloured parts of the JSON `text`: a string before a `:` is a key (`Token::Name`).
pub fn spans(text: &str) -> Vec<Span> {
    let toks = lex(text);
    toks.iter()
        .enumerate()
        .filter_map(|(k, &(a, b, tok))| {
            let what = match tok {
                Tok::Str if toks.get(k + 1).is_some_and(|n| n.2 == Tok::Colon) => Token::Name,
                Tok::Str => Token::String,
                Tok::Num => Token::Number,
                Tok::Word => Token::Keyword,
                Tok::Comment => Token::Comment,
                _ => return None,
            };
            Some((a, b, what))
        })
        .collect()
}

/// `text` indented anew, two blanks a level: each member and item on a line of its own, an
/// empty object or array on one. Every token is written as it stands in the file. Several
/// values one after the other (JSON Lines) are each formatted, one under the other.
pub fn format(text: &str) -> String {
    let toks = lex(text);
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut depth = 0usize;
    let line = |out: &mut String, depth: usize| {
        // (no empty line before what a broken file starts with)
        if !out.is_empty() {
            out.push('\n');
        }
        (0..depth).for_each(|_| out.push_str("  "));
    };
    for (k, &(a, b, tok)) in toks.iter().enumerate() {
        let before = k.checked_sub(1).map(|p| toks[p].2);
        // a value that begins after one that ended, at the top: the next document
        let value = !matches!(tok, Tok::Close | Tok::Comma | Tok::Colon);
        if value
            && depth == 0
            && matches!(
                before,
                Some(Tok::Close | Tok::Str | Tok::Num | Tok::Word | Tok::Junk)
            )
        {
            out.push('\n');
        }
        match tok {
            Tok::Open => {
                out.push_str(&text[a..b]);
                depth += 1;
                if toks.get(k + 1).is_some_and(|n| n.2 != Tok::Close) {
                    line(&mut out, depth);
                }
            }
            Tok::Close => {
                depth = depth.saturating_sub(1);
                if before != Some(Tok::Open) {
                    line(&mut out, depth);
                }
                out.push_str(&text[a..b]);
            }
            Tok::Comma => {
                out.push(',');
                if toks.get(k + 1).is_some_and(|n| n.2 != Tok::Close) {
                    line(&mut out, depth);
                }
            }
            Tok::Colon => out.push_str(": "),
            Tok::Comment => {
                out.push_str(&text[a..b]);
                // (what follows a comment stands under it; a closing sign makes its own line)
                if toks.get(k + 1).is_some_and(|n| n.2 != Tok::Close) {
                    line(&mut out, depth);
                }
            }
            Tok::Str | Tok::Num | Tok::Word | Tok::Junk => out.push_str(&text[a..b]),
        }
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(text: &str) -> Vec<(&str, Token)> {
        spans(text)
            .into_iter()
            .map(|(a, b, k)| (&text[a..b], k))
            .collect()
    }

    /// Keys, strings, numbers and the three words are told apart; signs are plain.
    #[test]
    fn the_parts_of_json_are_told_apart() {
        use Token::*;
        assert_eq!(
            told("{\"a\": [1, -2.5e3, \"x\\\"y\", true, null], \"b\" : {}}"),
            [
                ("\"a\"", Name),
                ("1", Number),
                ("-2.5e3", Number),
                ("\"x\\\"y\"", String),
                ("true", Keyword),
                ("null", Keyword),
                ("\"b\"", Name)
            ]
        );
        // broken: a string that is not closed ends with its line, what is no JSON is plain
        assert_eq!(
            told("{\"a\": \"open\n\"b\": nope, // why\n}"),
            [
                ("\"a\"", Name),
                ("\"open", String),
                ("\"b\"", Name),
                ("// why", Comment)
            ]
        );
        assert_eq!(told(""), []);
    }

    /// Formatting changes the blanks alone: keys keep their order, numbers and strings their
    /// spelling, an empty object stays on its line.
    #[test]
    fn json_is_indented_and_nothing_else_changes() {
        let text = "{\"b\":1.50,\"a\":[1,2,{\"x\":\"é \\u00e9\"}],\"e\":{},\"l\":[ ]}";
        assert_eq!(
            format(text),
            "{\n  \"b\": 1.50,\n  \"a\": [\n    1,\n    2,\n    {\n      \"x\": \"é \\u00e9\"\n    }\n  ],\n  \"e\": {},\n  \"l\": []\n}\n"
        );
        // what is formatted already stays as it is
        let done = format(text);
        assert_eq!(format(&done), done);
        // the tokens are the same ones, in the same order
        let bare = |t: &str| {
            lex(t)
                .into_iter()
                .map(|(a, b, _)| t[a..b].to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(bare(&done), bare(text));
    }

    /// One value a line (JSON Lines) is formatted value by value; what is broken is written
    /// out as far as it goes and never panics.
    #[test]
    fn several_values_and_broken_json_are_formatted() {
        assert_eq!(
            format("{\"a\":1}\n{\"a\":2}\n"),
            "{\n  \"a\": 1\n}\n{\n  \"a\": 2\n}\n"
        );
        assert_eq!(format("1 2"), "1\n2\n");
        assert_eq!(format("]}{\"a\":"), "]\n}\n{\n  \"a\": \n");
        assert_eq!(format("[1, // one\n2]"), "[\n  1,\n  // one\n  2\n]\n");
        assert_eq!(format(""), "\n");
        let _ = format("\"\\");
        let _ = format("/* open");
    }
}
