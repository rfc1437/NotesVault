//! Where a place in a text is, in the count of each side: the core counts chars (`edit`),
//! bytes (ranges of a note) and lines; UIKit counts UTF-16 units. Every cursor, selection
//! and range that crosses to or from Swift is converted here, and nowhere else: Swift
//! never sees a char or byte offset, the core never a UTF-16 one.
//!
//! A unit offset that is no place between two chars (the second half of a character
//! outside the BMP) is the start of that character; one past the end is the end. A combining
//! mark is a char of its own on both sides, and so is each of `\r` and `\n`: nothing here
//! knows of grapheme clusters, as the core does not.

/// The char the UTF-16 offset `unit` of `text` is at.
pub fn char_of(text: &str, unit: u32) -> usize {
    let unit = unit as usize;
    let mut units = 0;
    for (ci, c) in text.chars().enumerate() {
        let next = units + c.len_utf16();
        if unit < next {
            return ci;
        }
        units = next;
    }
    text.chars().count()
}

/// The UTF-16 offset of the char `ci` of `text` (the end where it has fewer).
pub fn unit_of(text: &str, ci: usize) -> u32 {
    text.chars().take(ci).map(char::len_utf16).sum::<usize>() as u32
}

/// The byte the UTF-16 offset `unit` of `text` is at.
pub fn byte_of(text: &str, unit: u32) -> usize {
    let unit = unit as usize;
    let mut units = 0;
    for (bi, c) in text.char_indices() {
        let next = units + c.len_utf16();
        if unit < next {
            return bi;
        }
        units = next;
    }
    text.len()
}

/// The UTF-16 offsets of the bytes `bytes` of `text`, which come in rising order (ranges of
/// a note, one after the other): one pass over the text for all of them. A byte past the
/// end is the end.
pub fn units_at(text: &str, bytes: impl IntoIterator<Item = usize>) -> Vec<u32> {
    let mut chars = text.char_indices().peekable();
    let mut units = 0;
    bytes
        .into_iter()
        .map(|byte| {
            while let Some((_, c)) = chars.next_if(|(bi, _)| *bi < byte) {
                units += c.len_utf16() as u32;
            }
            units
        })
        .collect()
}

/// The UTF-16 offset each line of `text` starts at, as the core counts lines (parted by
/// `\n`; a `\r` before it is the last char of its line).
pub fn line_starts(text: &str) -> Vec<u32> {
    let mut at = 0;
    text.split('\n')
        .map(|line| {
            let start = at;
            at += line.encode_utf16().count() as u32 + 1;
            start
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each place between two chars, in all three counts.
    fn places(text: &str) -> Vec<(usize, usize, u32)> {
        let mut units = 0;
        let mut out: Vec<(usize, usize, u32)> = text
            .char_indices()
            .enumerate()
            .map(|(ci, (bi, c))| {
                let at = (ci, bi, units);
                units += c.len_utf16() as u32;
                at
            })
            .collect();
        out.push((text.chars().count(), text.len(), units));
        out
    }

    /// Every place of a text is the same place in each count, there and back.
    #[test]
    fn every_place_converts_there_and_back() {
        for text in [
            "",
            "plain",
            "Grüße, 世界",
            "a😀b🧑‍🚀c",
            "e\u{301}galite\u{301}",
            "one\r\ntwo\r\n",
            "\u{1F1E9}\u{1F1EA}",
        ] {
            for (ci, bi, unit) in places(text) {
                assert_eq!(char_of(text, unit), ci, "{text:?} unit {unit}");
                assert_eq!(unit_of(text, ci), unit, "{text:?} char {ci}");
                assert_eq!(byte_of(text, unit), bi, "{text:?} unit {unit}");
                assert_eq!(
                    text[..bi].encode_utf16().count() as u32,
                    unit,
                    "{text:?} byte {bi}"
                );
            }
            let all = places(text);
            assert_eq!(
                units_at(text, all.iter().map(|p| p.1)),
                all.iter().map(|p| p.2).collect::<Vec<_>>(),
                "{text:?}"
            );
        }
    }

    /// A character outside the BMP is one char, two units and four bytes; an offset between
    /// its two units is its start.
    #[test]
    fn an_astral_character_is_two_units() {
        let text = "a😀b";
        assert_eq!(
            (unit_of(text, 1), unit_of(text, 2), unit_of(text, 3)),
            (1, 3, 4)
        );
        assert_eq!(
            (char_of(text, 1), char_of(text, 2), char_of(text, 3)),
            (1, 1, 2)
        );
        assert_eq!(
            (byte_of(text, 1), byte_of(text, 2), byte_of(text, 3)),
            (1, 1, 5)
        );
    }

    /// A combining mark is a char and a unit of its own: a cursor can stand before it.
    #[test]
    fn a_combining_mark_counts_for_itself() {
        let text = "e\u{301}x";
        assert_eq!((char_of(text, 1), char_of(text, 2)), (1, 2));
        assert_eq!((byte_of(text, 1), byte_of(text, 2)), (1, 3));
    }

    /// What is past the end is the end, in each count.
    #[test]
    fn past_the_end_is_the_end() {
        let text = "ä😀";
        assert_eq!(
            (char_of(text, 99), byte_of(text, 99), unit_of(text, 99)),
            (2, 6, 3)
        );
    }

    /// Lines start after each `\n`; the `\r` of a CRLF is of the line it ends.
    #[test]
    fn lines_start_after_each_line_feed() {
        assert_eq!(line_starts(""), [0]);
        assert_eq!(line_starts("a\n😀b\n"), [0, 2, 6]);
        assert_eq!(line_starts("one\r\ntwo"), [0, 5]);
        let text = "one\r\ntwo";
        assert_eq!(
            (char_of(text, 3), char_of(text, 4), char_of(text, 5)),
            (3, 4, 5)
        );
    }
}
