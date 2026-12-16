//! The colours of a text file: what each part of its text is, as its language reads it. The
//! readers go on after what they cannot read, so a file that is broken is coloured all the same.
use crate::Lang;

/// What a part of a text is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    /// `true`, `false`, `null`; the name of an XML element
    Keyword,
    /// a string value, with its quotes
    String,
    Number,
    Comment,
    /// the key of a value; the name of an attribute
    Name,
    /// what is about the document, not in it: `<?xml …?>`, `<!DOCTYPE …>`, `---`, `&anchor`
    Meta,
}

/// A part of a text that has a colour: its first byte, the byte after its last, what it is.
pub type Span = (usize, usize, Token);

/// The parts of `text` that have a colour, in the order of the text; what lies between them
/// is plain.
pub fn spans(lang: Lang, text: &str) -> Vec<Span> {
    match lang {
        Lang::Json => crate::json::spans(text),
        // (a page's tags, attributes and comments are written as XML's are)
        Lang::Xml | Lang::Html => crate::xml::spans(text),
        Lang::Yaml => crate::yaml::spans(text),
        Lang::Plain | Lang::Csv | Lang::Tsv => vec![],
    }
}

/// `spans` for a view that works by lines: for each line of `text` (split at `\n`), its
/// coloured parts with their bytes counted from the start of the line. A part over several
/// lines is one on each of them.
pub fn by_line(text: &str, spans: &[Span]) -> Vec<Vec<Span>> {
    let mut out = vec![];
    let (mut start, mut next) = (0, 0);
    for line in text.split('\n') {
        let end = start + line.len();
        let mut mine = vec![];
        // (the spans are in order and do not overlap: those that end before this line are done)
        while next < spans.len() && spans[next].1 <= start {
            next += 1;
        }
        let mut k = next;
        while k < spans.len() && spans[k].0 < end {
            let (a, b, t) = spans[k];
            let (a, b) = (a.max(start) - start, b.min(end) - start);
            if b > a {
                mine.push((a, b, t));
            }
            k += 1;
        }
        out.push(mine);
        start = end + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By line, with the bytes of the line; a part over two lines is one on each.
    #[test]
    fn spans_are_told_by_line() {
        let text = "ab\ncd\n\nef";
        let spans = [
            (0, 1, Token::Name),
            (1, 4, Token::String),
            (7, 9, Token::Number),
        ];
        assert_eq!(
            by_line(text, &spans),
            [
                vec![(0, 1, Token::Name), (1, 2, Token::String)],
                vec![(0, 1, Token::String)],
                vec![],
                vec![(0, 2, Token::Number)]
            ]
        );
        assert_eq!(by_line("", &[]), [vec![]]);
        assert!(spans_of_plain_are_none());
    }

    fn spans_of_plain_are_none() -> bool {
        spans(Lang::Plain, "{\"a\": 1}").is_empty() && spans(Lang::Csv, "a,b").is_empty()
    }
}
