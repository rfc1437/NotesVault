//! XML as it is shown: indented anew (`format`) and coloured (`spans`), from where its tags,
//! comments and texts begin and end. No document is built and nothing is checked: a file that
//! is not well-formed is shown as far as it can be told apart.
use crate::code::{Span, Token};

/// A part of an XML text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    /// `<a …>`
    Open,
    /// `</a>`
    Close,
    /// `<a …/>`
    Empty,
    Text,
    /// `<![CDATA[ … ]]>`
    Cdata,
    Comment,
    /// `<?…?>`, `<!DOCTYPE …>`
    Meta,
}

/// The first byte after the tag that begins at `from` (a `<`): after its `>`, which a quoted
/// value may hold without ending it. A tag that is not closed goes to the end.
fn tag_end(b: &[u8], from: usize) -> usize {
    let mut i = from + 1;
    let mut quote = None;
    while i < b.len() {
        match (quote, b[i]) {
            (None, b'>') => return i + 1,
            (None, q @ (b'"' | b'\'')) => quote = Some(q),
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// The parts of `text` in its order: (first byte, byte after the last, what it is). They
/// follow each other without a gap.
fn nodes(text: &str) -> Vec<(usize, usize, Node)> {
    let b = text.as_bytes();
    let after = |from: usize, end: &str| {
        text[from..]
            .find(end)
            .map_or(b.len(), |e| from + e + end.len())
    };
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let rest = &text[i..];
        let (end, node) = if rest.starts_with("<!--") {
            (after(i + 4, "-->"), Node::Comment)
        } else if rest.starts_with("<![CDATA[") {
            (after(i + 9, "]]>"), Node::Cdata)
        } else if rest.starts_with("<?") {
            (after(i + 2, "?>"), Node::Meta)
        } else if rest.starts_with("<!") {
            // (a document type may hold declarations in `[ … ]`, each with its own `>`)
            let (mut k, mut deep) = (i + 2, 0usize);
            while k < b.len() && !(b[k] == b'>' && deep == 0) {
                match b[k] {
                    b'[' => deep += 1,
                    b']' => deep = deep.saturating_sub(1),
                    _ => {}
                }
                k += 1;
            }
            ((k + 1).min(b.len()), Node::Meta)
        } else if rest.starts_with("</") {
            (tag_end(b, i), Node::Close)
        } else if b[i] == b'<'
            && b.get(i + 1).is_some_and(|c| {
                c.is_ascii_alphabetic() || matches!(c, b'_' | b':') || !c.is_ascii()
            })
        {
            let end = tag_end(b, i);
            (
                end,
                if end >= 2 && b[end - 1] == b'>' && b[end - 2] == b'/' {
                    Node::Empty
                } else {
                    Node::Open
                },
            )
        } else {
            // text, to the next `<` (one that begins nothing is text itself)
            let first = rest.chars().next().map_or(1, char::len_utf8);
            (
                rest[first..].find('<').map_or(b.len(), |e| i + first + e),
                Node::Text,
            )
        };
        // (a `<` that is text and the text after it are one part)
        match out.last_mut() {
            Some((_, e, Node::Text)) if node == Node::Text => *e = end,
            _ => out.push((i, end, node)),
        }
        i = end;
    }
    out
}

/// The coloured parts of the XML `text`: the names of elements, the names and values of
/// attributes, comments, what is about the document, and `&…;` in its text.
pub fn spans(text: &str) -> Vec<Span> {
    let b = text.as_bytes();
    let mut out = vec![];
    for (a, e, node) in nodes(text) {
        match node {
            Node::Comment => out.push((a, e, Token::Comment)),
            Node::Meta => out.push((a, e, Token::Meta)),
            Node::Cdata => out.push((a, e, Token::String)),
            Node::Text => {
                let mut i = a;
                while let Some(at) = text[i..e].find('&').map(|k| i + k) {
                    // (a name and its `;`, not any `&` in a sentence)
                    let end = text[at..e].find(';').map(|k| at + k + 1).filter(|end| {
                        end - at <= 12 && !text[at..*end].contains(char::is_whitespace)
                    });
                    if let Some(end) = end {
                        out.push((at, end, Token::Number));
                    }
                    i = end.unwrap_or(at + 1);
                }
            }
            Node::Open | Node::Close | Node::Empty => {
                let stop = |c: u8| c.is_ascii_whitespace() || matches!(c, b'>' | b'/' | b'=');
                let mut i = a + if node == Node::Close { 2 } else { 1 };
                let name = i;
                while i < e && !stop(b[i]) {
                    i += 1;
                }
                if i > name {
                    out.push((name, i, Token::Keyword));
                }
                while i < e {
                    if b[i].is_ascii_whitespace() || matches!(b[i], b'>' | b'/' | b'=') {
                        i += 1;
                        continue;
                    }
                    if let q @ (b'"' | b'\'') = b[i] {
                        // (a value, also one that stands without a name)
                        let end = b[i + 1..e]
                            .iter()
                            .position(|c| *c == q)
                            .map_or(e, |k| i + 1 + k + 1);
                        out.push((i, end, Token::String));
                        i = end;
                        continue;
                    }
                    let from = i;
                    while i < e && !stop(b[i]) && !matches!(b[i], b'"' | b'\'') {
                        i += 1;
                    }
                    // a word after `=` is a value written without quotes
                    let value =
                        b[..from].iter().rev().find(|c| !c.is_ascii_whitespace()) == Some(&b'=');
                    if i > from {
                        out.push((from, i, if value { Token::String } else { Token::Name }));
                    } else {
                        i += 1;
                    }
                }
            }
        }
    }
    out
}

/// `text` indented anew, two blanks a level: each element on a line of its own, one that
/// holds text alone on one line with it. Tags, comments and texts are written as they stand
/// in the file; the blanks around them are the ones that change, which a view may do (the
/// file is never written).
pub fn format(text: &str) -> String {
    // (blanks between two tags are no text)
    let nodes: Vec<(usize, usize, Node)> = nodes(text)
        .into_iter()
        .filter(|(a, e, n)| *n != Node::Text || !text[*a..*e].trim().is_empty())
        .collect();
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut depth = 0usize;
    let line = |out: &mut String, depth: usize, s: &str| {
        (0..depth).for_each(|_| out.push_str("  "));
        out.push_str(s);
        out.push('\n');
    };
    let mut k = 0;
    while k < nodes.len() {
        let (a, e, node) = nodes[k];
        let raw = &text[a..e];
        match node {
            Node::Open => {
                let next = nodes.get(k + 1).copied();
                let closes = |at: usize| nodes.get(at).is_some_and(|n| n.2 == Node::Close);
                match next {
                    // `<a></a>`
                    Some((ca, ce, Node::Close)) => {
                        line(&mut out, depth, &format!("{raw}{}", &text[ca..ce]));
                        k += 2;
                        continue;
                    }
                    // `<a>text</a>`, where the text is one line
                    Some((ta, te, Node::Text | Node::Cdata))
                        if closes(k + 2) && !text[ta..te].trim().contains('\n') =>
                    {
                        let (ca, ce, _) = nodes[k + 2];
                        line(
                            &mut out,
                            depth,
                            &format!("{raw}{}{}", text[ta..te].trim(), &text[ca..ce]),
                        );
                        k += 3;
                        continue;
                    }
                    _ => {
                        line(&mut out, depth, raw);
                        depth += 1;
                    }
                }
            }
            Node::Close => {
                depth = depth.saturating_sub(1);
                line(&mut out, depth, raw);
            }
            Node::Text => raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .for_each(|l| line(&mut out, depth, l)),
            Node::Empty | Node::Cdata | Node::Comment | Node::Meta => line(&mut out, depth, raw),
        }
        k += 1;
    }
    if out.is_empty() {
        out.push('\n');
    }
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

    /// Element names, attribute names and values, comments, declarations and entities are
    /// told apart; the signs and the text are plain.
    #[test]
    fn the_parts_of_xml_are_told_apart() {
        use Token::*;
        let text = "<?xml version=\"1.0\"?>\n<!-- c > d -->\n<a:b x=\"1 > 0\" y='z' on>Tom &amp; Jerry & co</a:b><br/><![CDATA[<raw>]]>";
        assert_eq!(
            told(text),
            [
                ("<?xml version=\"1.0\"?>", Meta),
                ("<!-- c > d -->", Comment),
                ("a:b", Keyword),
                ("x", Name),
                ("\"1 > 0\"", String),
                ("y", Name),
                ("'z'", String),
                ("on", Name),
                ("&amp;", Number),
                ("a:b", Keyword),
                ("br", Keyword),
                ("<![CDATA[<raw>]]>", String),
            ]
        );
        assert_eq!(
            told("<!DOCTYPE a [ <!ENTITY e \"v\"> ]><a k=v>1 < 2</a>"),
            [
                ("<!DOCTYPE a [ <!ENTITY e \"v\"> ]>", Meta),
                ("a", Keyword),
                ("k", Name),
                ("v", String),
                ("a", Keyword)
            ]
        );
        assert_eq!(told(""), []);
    }

    /// Each element gets its line and its depth; text alone in an element stays on its line;
    /// every tag is written as it was.
    #[test]
    fn xml_is_indented() {
        let text = "<?xml version=\"1.0\"?><root a=\"1\"><item>one</item><item>\n  two  \n</item><empty></empty><e/><!-- c --><deep><x><![CDATA[<y>]]></x></deep></root>";
        assert_eq!(
            format(text),
            "<?xml version=\"1.0\"?>\n<root a=\"1\">\n  <item>one</item>\n  <item>two</item>\n  <empty></empty>\n  <e/>\n  <!-- c -->\n  <deep>\n    <x><![CDATA[<y>]]></x>\n  </deep>\n</root>\n"
        );
        let done = format(text);
        assert_eq!(format(&done), done);
        // text between elements stands on lines of its own, at their depth
        assert_eq!(
            format("<p>Hello <b>you</b>\n and\n you</p>"),
            "<p>\n  Hello\n  <b>you</b>\n  and\n  you\n</p>\n"
        );
    }

    /// What is not well-formed is written out as far as it goes, and nothing panics.
    #[test]
    fn broken_xml_is_shown() {
        assert_eq!(format("</a><b"), "</a>\n<b\n");
        assert_eq!(format("<a x=\"1"), "<a x=\"1\n");
        assert_eq!(format("   "), "\n");
        for broken in [
            "<",
            "<!",
            "<!--",
            "<![CDATA[",
            "<?",
            "<a b='",
            "&",
            "<é>ü</é>",
            "a < b",
            "<a/",
            "</",
        ] {
            let _ = (format(broken), spans(broken));
        }
        assert_eq!(
            told("a < b &x y; <c d=>"),
            [("c", Token::Keyword), ("d", Token::Name)]
        );
    }
}
