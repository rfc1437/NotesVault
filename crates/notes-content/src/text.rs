//! A text file as a frontend shows it: its bytes read as text whatever they are encoded in,
//! and what its language adds to that (its text formatted, its table).
use crate::Lang;
use crate::csv::Table;

/// How the bytes of a text file were read as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
    /// no UTF-8: each byte one character, as Windows writes Western European text
    Windows1252,
}

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf16 => "UTF-16",
            Encoding::Windows1252 => "Windows-1252",
        }
    }
}

/// The characters Windows-1252 has at 0x80 to 0x9F, where Latin-1 has control codes.
const HIGH: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

fn utf16(bytes: &[u8], big: bool) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|&p| {
        if big {
            u16::from_be_bytes(p)
        } else {
            u16::from_le_bytes(p)
        }
    });
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// `bytes` as text, and how they were read: by their byte order mark, else as UTF-8 where
/// they are that, as UTF-16 where every other byte is zero, else byte by byte. None where
/// they are no text (zero bytes that no encoding explains). The line ends come out as `\n`,
/// and a mark at the start is left out. `cut`: the bytes are the start of a longer file, so
/// a character they end in the middle of is no error.
pub fn decode(bytes: &[u8], cut: bool) -> Option<(String, Encoding)> {
    let (text, encoding) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (utf16(rest, false), Encoding::Utf16)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (utf16(rest, true), Encoding::Utf16)
    } else if bytes.contains(&0) {
        // UTF-16 without a mark: text of mostly Latin letters has a zero in every pair
        let head = &bytes[..bytes.len().min(2000) & !1];
        let zeros = |odd: usize| {
            head.as_chunks::<2>()
                .0
                .iter()
                .filter(|p| p[odd] == 0 && p[1 - odd] != 0)
                .count()
        };
        let pairs = head.len() / 2;
        if pairs > 0 && zeros(1) * 10 >= pairs * 7 {
            (utf16(bytes, false), Encoding::Utf16)
        } else if pairs > 0 && zeros(0) * 10 >= pairs * 7 {
            (utf16(bytes, true), Encoding::Utf16)
        } else {
            return None;
        }
    } else {
        match std::str::from_utf8(bytes) {
            Ok(s) => (s.to_string(), Encoding::Utf8),
            // (the file was cut inside a character: all before it is UTF-8)
            Err(e) if cut && e.error_len().is_none() => (
                String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
                Encoding::Utf8,
            ),
            Err(_) => (
                bytes
                    .iter()
                    .map(|&b| {
                        if (0x80..0xA0).contains(&b) {
                            HIGH[usize::from(b - 0x80)]
                        } else {
                            char::from(b)
                        }
                    })
                    .collect(),
                Encoding::Windows1252,
            ),
        }
    };
    let text = if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    };
    Some((text, encoding))
}

/// A text file, ready to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub lang: Lang,
    /// its text as the file has it (line ends as `\n`)
    pub raw: String,
    /// its text formatted, where its language has a formatter and that changes anything
    pub pretty: Option<String>,
    /// its rows, where it is a table
    pub table: Option<Table>,
    pub encoding: Encoding,
    /// the file is longer than what was read of it
    pub truncated: bool,
}

impl Doc {
    /// The file whose first bytes are `bytes` (all of them unless `truncated`), written in
    /// `lang`. None where they are no text.
    pub fn open(lang: Lang, bytes: &[u8], truncated: bool) -> Option<Doc> {
        let (raw, encoding) = decode(bytes, truncated)?;
        let pretty = match lang {
            Lang::Json => Some(crate::json::format(&raw)),
            Lang::Xml => Some(crate::xml::format(&raw)),
            _ => None,
        }
        .filter(|p| p.trim_end() != raw.trim_end());
        let table = match lang {
            Lang::Csv => Some(crate::csv::parse(&raw, None)),
            Lang::Tsv => Some(crate::csv::parse(&raw, Some('\t'))),
            _ => None,
        };
        Some(Doc {
            lang,
            raw,
            pretty,
            table,
            encoding,
            truncated,
        })
    }

    /// Whether it has two views to choose from: formatted or as a table, and as in the file.
    pub fn has_views(&self) -> bool {
        self.pretty.is_some() || self.table.is_some()
    }

    /// Its text: formatted where that is asked for and there, else as the file has it.
    pub fn text(&self, formatted: bool) -> &str {
        match &self.pretty {
            Some(p) if formatted => p,
            _ => &self.raw,
        }
    }
}

/// The lines of `text` as a view lists them: the line break at its end makes no empty line.
pub fn lines(text: &str) -> Vec<&str> {
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UTF-8 with and without its mark, UTF-16 in both byte orders with and without, and
    /// bytes that are no UTF-8 are all read as the text they are; line ends become `\n`.
    #[test]
    fn text_is_read_in_its_encoding() {
        let said = |b: &[u8]| decode(b, false).map(|(t, e)| (t, e.name()));
        assert_eq!(
            said("grüß\r\ndich\r".as_bytes()),
            Some(("grüß\ndich\n".into(), "UTF-8"))
        );
        assert_eq!(said(b"\xEF\xBB\xBFa"), Some(("a".into(), "UTF-8")));
        let le: Vec<u8> = "hé\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let be: Vec<u8> = "hé\n".encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(
            said(&[&[0xFF, 0xFE][..], &le].concat()),
            Some(("hé\n".into(), "UTF-16"))
        );
        assert_eq!(
            said(&[&[0xFE, 0xFF][..], &be].concat()),
            Some(("hé\n".into(), "UTF-16"))
        );
        assert_eq!(said(&le), Some(("hé\n".into(), "UTF-16")));
        assert_eq!(said(&be), Some(("hé\n".into(), "UTF-16")));
        assert_eq!(
            said(b"caf\xE9 \x80 \x93x\x94"),
            Some(("café € “x”".into(), "Windows-1252"))
        );
        assert_eq!(said(b""), Some((String::new(), "UTF-8")));
    }

    /// Bytes with zeros that no encoding explains are no text; a file cut inside a
    /// character is text up to it.
    #[test]
    fn what_is_no_text_is_told() {
        assert_eq!(decode(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", false), None);
        assert_eq!(decode(&[0, 0, 0, 0], false), None);
        let cut = &"aé".as_bytes()[..2];
        assert_eq!(decode(cut, true), Some(("a".into(), Encoding::Utf8)));
        assert_eq!(decode(cut, false).map(|d| d.1), Some(Encoding::Windows1252));
    }

    /// JSON and XML come with their text formatted, where that differs; CSV with its table;
    /// plain text and YAML as they are.
    #[test]
    fn a_document_has_what_its_language_adds() {
        let json = Doc::open(Lang::Json, b"{\"a\":1}", false).unwrap();
        assert_eq!(
            (json.text(true), json.text(false), json.has_views()),
            ("{\n  \"a\": 1\n}\n", "{\"a\":1}", true)
        );
        let done = Doc::open(Lang::Json, b"{\n  \"a\": 1\n}", false).unwrap();
        assert_eq!(
            (done.pretty.as_ref(), done.has_views(), done.text(true)),
            (None, false, "{\n  \"a\": 1\n}")
        );
        assert_eq!(
            Doc::open(Lang::Xml, b"<a><b/></a>", false)
                .unwrap()
                .text(true),
            "<a>\n  <b/>\n</a>\n"
        );
        let csv = Doc::open(Lang::Csv, b"a;b\n1;2\n", false).unwrap();
        assert_eq!(
            (
                csv.table
                    .as_ref()
                    .map(|t| (t.rows.len(), t.cols, t.delimiter)),
                csv.has_views()
            ),
            (Some((2, 2, ';')), true)
        );
        assert_eq!(
            Doc::open(Lang::Tsv, b"a,b\tc\n", false)
                .unwrap()
                .table
                .unwrap()
                .rows,
            [vec!["a,b", "c"]]
        );
        let plain = Doc::open(Lang::Plain, b"x: 1\n", true).unwrap();
        assert_eq!(
            (plain.has_views(), plain.truncated, plain.text(true)),
            (false, true, "x: 1\n")
        );
        assert!(!Doc::open(Lang::Yaml, b"x: 1\n", false).unwrap().has_views());
        assert_eq!(Doc::open(Lang::Plain, b"\0\x01\x02\0\0", false), None);
        assert_eq!(
            (lines("a\nb\n"), lines(""), lines("\n")),
            (vec!["a", "b"], vec![""], vec![""])
        );
    }
}
