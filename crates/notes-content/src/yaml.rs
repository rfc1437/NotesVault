//! The colours of YAML, told line by line: keys, quoted strings, numbers, the words that are
//! values of their own, comments, and what is about the document. YAML is not formatted anew:
//! its lines and blanks are what it means, and its comments would be lost on the way.
use crate::code::{Span, Token};

/// What a plain value is, if it is one of the kinds with a colour.
fn plain(value: &str) -> Option<Token> {
    let v = value.trim();
    if matches!(
        v,
        "true"
            | "false"
            | "null"
            | "~"
            | "True"
            | "False"
            | "Null"
            | "TRUE"
            | "FALSE"
            | "NULL"
            | "yes"
            | "no"
            | "on"
            | "off"
    ) {
        return Some(Token::Keyword);
    }
    let digits = v.strip_prefix(['-', '+']).unwrap_or(v);
    let number = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && digits.chars().any(|c| c.is_ascii_digit())
        && digits
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '.' | '_' | 'x' | 'o' | '+' | '-'));
    (number || matches!(v, ".inf" | "-.inf" | ".nan")).then_some(Token::Number)
}

/// The byte of `s` its comment begins at: a `#` at its start or after a blank, outside quotes.
fn comment_at(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut quote = None;
    for (i, &c) in b.iter().enumerate() {
        match (quote, c) {
            (None, b'#') if i == 0 || b[i - 1].is_ascii_whitespace() => return Some(i),
            // (a quote opens a string only where a value can begin)
            (None, b'"' | b'\'')
                if i == 0
                    || matches!(b[i - 1], b' ' | b'\t' | b'[' | b'{' | b',' | b':' | b'-') =>
            {
                quote = Some(c)
            }
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
    }
    None
}

/// The byte of `s` (a line without its comment, after its `- `) the `:` of its key stands
/// at: the first one outside quotes that a blank or the end follows.
fn key_end(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut quote = None;
    for (i, &c) in b.iter().enumerate() {
        match (quote, c) {
            (None, b':') if b.get(i + 1).is_none_or(|n| n.is_ascii_whitespace()) => return Some(i),
            (None, b'"' | b'\'') if i == 0 => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            // a flow collection is a value, not a key
            (None, b'[' | b'{') if i == 0 => return None,
            _ => {}
        }
    }
    None
}

/// The coloured parts of the value `s`, which begins at byte `at` of the text.
fn value(s: &str, at: usize, out: &mut Vec<Span>) {
    let lead = s.len() - s.trim_start().len();
    let v = s.trim();
    if v.is_empty() {
        return;
    }
    let at = at + lead;
    // `&anchor`, `*alias`, `!tag` before the value itself
    if v.starts_with(['&', '*', '!']) {
        let end = v.find(char::is_whitespace).unwrap_or(v.len());
        out.push((at, at + end, Token::Meta));
        return value(&v[end..], at + end, out);
    }
    if let Some(t) = plain(v) {
        out.push((at, at + v.len(), t));
        return;
    }
    // quoted strings, wherever they stand in it (`[a, "b"]`, `{k: 'v'}`)
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if let q @ (b'"' | b'\'') = b[i]
            && (i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'[' | b'{' | b',' | b':'))
        {
            let mut e = i + 1;
            while e < b.len() {
                if b[e] == q {
                    // (`''` inside single quotes is a quote of the string)
                    if q == b'\'' && b.get(e + 1) == Some(&q) {
                        e += 2;
                        continue;
                    }
                    break;
                }
                e += if q == b'"' && b[e] == b'\\' && e + 1 < b.len() {
                    2
                } else {
                    1
                };
            }
            let e = (e + 1).min(b.len());
            out.push((at + i, at + e, Token::String));
            i = e;
        } else {
            i += 1;
        }
    }
}

/// The coloured parts of the YAML `text`.
pub fn spans(text: &str) -> Vec<Span> {
    let mut out = vec![];
    let mut start = 0;
    // the indent of the line a block scalar (`|`, `>`) began on: deeper lines are its text
    let mut block: Option<usize> = None;
    for raw in text.split('\n') {
        let line_start = start;
        start += raw.len() + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let indent = line.len() - line.trim_start().len();
        if let Some(of) = block {
            if line.trim().is_empty() {
                continue;
            }
            if indent > of {
                out.push((line_start + indent, line_start + line.len(), Token::String));
                continue;
            }
            block = None;
        }
        let body = &line[indent..];
        if body.is_empty() {
            continue;
        }
        if matches!(body.trim_end(), "---" | "...") || body.starts_with('%') {
            out.push((line_start + indent, line_start + line.len(), Token::Meta));
            continue;
        }
        // what is no comment
        let code = match comment_at(body) {
            Some(c) => {
                out.push((
                    line_start + indent + c,
                    line_start + line.len(),
                    Token::Comment,
                ));
                &body[..c]
            }
            None => body,
        };
        // the `- ` of items, one inside the other
        let mut at = line_start + indent;
        let mut rest = code;
        while let Some(r) = rest
            .strip_prefix("- ")
            .or_else(|| (rest.trim_end() == "-").then_some(""))
        {
            let r2 = r.trim_start();
            at += rest.len() - r2.len();
            rest = r2;
            if rest.is_empty() {
                break;
            }
        }
        let val = match key_end(rest) {
            Some(k) => {
                if k > 0 {
                    out.push((at, at + k, Token::Name));
                }
                (&rest[k + 1..], at + k + 1)
            }
            None => (rest, at),
        };
        // a block scalar: the lines under it, deeper than this one, are its text
        let head = val.0.trim();
        if head.starts_with(['|', '>'])
            && head[1..]
                .chars()
                .all(|c| matches!(c, '+' | '-') || c.is_ascii_digit())
        {
            block = Some(indent);
            continue;
        }
        value(val.0, val.1, &mut out);
    }
    // (a comment was told before the line it ends)
    out.sort_by_key(|s| s.0);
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

    /// Keys, quoted strings, numbers, the words, comments, anchors and document marks are
    /// told apart; a plain text value is plain.
    #[test]
    fn the_parts_of_yaml_are_told_apart() {
        use Token::*;
        let text = "---\n# top\nname: Notes Vault  # the app\ncount: 3\nratio: -1.5e3\non: true\nnone: ~\n\"quoted key\": 'it''s'\nlist:\n  - one\n  - \"two\"\n  - k: 7\nflow: [a, \"b # no comment\", 2]\nref: &base x\nuse: *base\nurl: http://example.org/a#b\n";
        assert_eq!(
            told(text),
            [
                ("---", Meta),
                ("# top", Comment),
                ("name", Name),
                ("# the app", Comment),
                ("count", Name),
                ("3", Number),
                ("ratio", Name),
                ("-1.5e3", Number),
                ("on", Name),
                ("true", Keyword),
                ("none", Name),
                ("~", Keyword),
                ("\"quoted key\"", Name),
                ("'it''s'", String),
                ("list", Name),
                ("\"two\"", String),
                ("k", Name),
                ("7", Number),
                ("flow", Name),
                ("\"b # no comment\"", String),
                ("ref", Name),
                ("&base", Meta),
                ("use", Name),
                ("*base", Meta),
                ("url", Name),
            ]
        );
    }

    /// The lines of a block scalar are a string, to the first line that is no deeper than
    /// the one it began on; what follows is read as before.
    #[test]
    fn a_block_scalar_is_a_string() {
        use Token::*;
        let text = "text: |\n  line: one\n\n  # no comment\nnext: 1\nfold: >-\n    a\nend: x";
        assert_eq!(
            told(text),
            [
                ("text", Name),
                ("line: one", String),
                ("# no comment", String),
                ("next", Name),
                ("1", Number),
                ("fold", Name),
                ("a", String),
                ("end", Name)
            ]
        );
    }

    /// Nothing panics on what is no YAML, on other line ends, or on text that is not ASCII.
    #[test]
    fn odd_yaml_is_coloured() {
        use Token::*;
        assert_eq!(
            told("a: 1\r\nb: \"ü\"\r\n"),
            [("a", Name), ("1", Number), ("b", Name), ("\"ü\"", String)]
        );
        assert_eq!(told("- - 1\n-\n- ü: é\n"), [("1", Number), ("ü", Name)]);
        for odd in [
            "",
            ":",
            "- ",
            "-",
            "\"",
            "a: \"open",
            "é",
            "k: !tag",
            "? x",
            "a:b",
            "|",
            "#",
            " #",
            "a: 'x",
            "%YAML 1.2",
            "{a: 1}",
        ] {
            let _ = spans(odd);
        }
        assert_eq!(told("a:b"), []);
        assert_eq!(told("%YAML 1.2"), [("%YAML 1.2", Meta)]);
    }
}
