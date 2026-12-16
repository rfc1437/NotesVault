//! Live Preview without its drawing: a note is shown block by block (`super::blocks`), and
//! one run of its lines is open as Markdown in an editor. Here is which lines that is, how
//! it follows what is typed and what a reload brought, how it moves to and grows over the
//! blocks beside it, and where in the Markdown a place in the drawn text is. A frontend
//! draws the blocks, holds the editor and tells what was pressed where.

/// The lines of a note that are open in the editor: `count` lines from line `start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub count: usize,
}

/// Where the edited lines are after the note was read again (`Edit::follow`).
#[derive(Debug, PartialEq, Eq)]
pub enum Follow {
    /// The text of the editor stands at these lines now.
    Moved(Edit),
    /// It stands nowhere any more: the editor shows this, what the note has in its place.
    Shows(String),
    /// The note ends before the lines: nothing is edited.
    Gone,
}

/// A note after its editor changed (`Edit::typed`).
#[derive(Debug, PartialEq, Eq)]
pub struct Typed {
    /// The whole text of the note.
    pub text: String,
    /// The lines the editor holds now.
    pub edit: Edit,
    /// The editor's lines were taken out of the note: this line opens in its place.
    pub next: Option<Edit>,
}

/// An editor grown over more lines (`Edit::grown`).
#[derive(Debug, PartialEq, Eq)]
pub struct Grown {
    pub edit: Edit,
    /// What the editor holds now.
    pub text: String,
    /// The characters that were put before what it held: cursor and selection move by them.
    pub shift: usize,
}

/// Where the cursor leaves the editor to (`Edit::step`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// The first line of the note that is shown.
    First,
    /// The last one.
    Last,
    /// The line above the editor.
    Above,
    /// The line below it.
    Below,
}

/// Where the cursor is in the text of the editor (`edge`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    /// In its first line.
    pub top: bool,
    /// In its last line.
    pub bottom: bool,
    /// Before its first character.
    pub start: bool,
    /// After its last one.
    pub end: bool,
}

/// Where the cursor, `cursor` characters into `buf`, is in it.
pub fn edge(buf: &str, cursor: usize) -> Edge {
    Edge {
        top: !buf.chars().take(cursor).any(|c| c == '\n'),
        bottom: !buf.chars().skip(cursor).any(|c| c == '\n'),
        start: cursor == 0,
        end: cursor == buf.chars().count(),
    }
}

/// The block (start, end-exclusive) of `blocks` that `line` belongs to. A blank line
/// between blocks is a line of its own.
pub fn block_of(blocks: &[(usize, usize)], line: usize) -> (usize, usize) {
    blocks
        .iter()
        .copied()
        .find(|(s, e)| line >= *s && line < *e)
        .unwrap_or((line, line + 1))
}

/// The byte each of `lines` begins at in the text they were split from, and after the last
/// one where a further line would begin.
pub fn line_starts(lines: &[&str]) -> Vec<usize> {
    let mut at = 0;
    let mut out = Vec::with_capacity(lines.len() + 1);
    out.push(0);
    out.extend(lines.iter().map(|l| {
        at += l.len() + 1;
        at
    }));
    out
}

/// The bytes of the text that the block `s..e` of its lines is (`starts`: `line_starts`),
/// without the line break after it.
pub fn span(starts: &[usize], (s, e): (usize, usize)) -> std::ops::Range<usize> {
    starts[s]..starts[e] - 1
}

/// The byte of `s` its character number `chars` begins at; the end of `s` past its last.
pub fn byte_at(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map_or(s.len(), |(b, _)| b)
}

impl Edit {
    pub const fn new(start: usize, count: usize) -> Self {
        Edit { start, count }
    }

    /// The line after the last one.
    pub const fn end(self) -> usize {
        self.start + self.count
    }

    /// Whether the block `s..e` is (in part) in the editor, so not drawn.
    pub const fn covers(self, (s, e): (usize, usize)) -> bool {
        s < self.end() && e > self.start
    }

    /// The Markdown of these lines: what the editor holds when it opens.
    pub fn text(self, lines: &[&str]) -> String {
        lines[self.start.min(lines.len())..self.end().min(lines.len())].join("\n")
    }

    /// The bytes of `text`, the note, that the characters `a..b` of the editor are, which
    /// holds `buf`.
    pub fn bytes(self, text: &str, buf: &str, a: usize, b: usize) -> (usize, usize) {
        let off: usize = text.split('\n').take(self.start).map(|l| l.len() + 1).sum();
        (off + byte_at(buf, a), off + byte_at(buf, b))
    }

    /// The note was read again and is `text` now, the editor holds `buf`: the lines follow
    /// their text to where it moved, else the editor shows what stands in their place.
    pub fn follow(self, buf: &str, text: &str) -> Follow {
        let Edit { start: s, count: c } = self;
        let new: Vec<&str> = text.split('\n').collect();
        let block: Vec<&str> = buf.split('\n').collect();
        let is = |i: usize| new.get(i..i + c) == Some(&block[..]);
        match if is(s) {
            Some(s)
        } else {
            (0..new.len()).find(|&i| is(i))
        } {
            Some(i) => Follow::Moved(Edit::new(i, c)),
            None if s < new.len() => Follow::Shows(new[s..(s + c).min(new.len())].join("\n")),
            None => Follow::Gone,
        }
    }

    /// The note was `old` and is `text` now, changed above these lines alone (a property
    /// was set): they are as far from its end as they were. None where they or what is
    /// below them changed too (`follow` looks for their text then).
    pub fn shifted(self, old: &str, text: &str) -> Option<Edit> {
        let (was, now): (Vec<&str>, Vec<&str>) =
            (old.split('\n').collect(), text.split('\n').collect());
        let tail = was
            .len()
            .checked_sub(self.start)
            .filter(|t| *t <= now.len())?;
        (was[self.start..] == now[now.len() - tail..])
            .then(|| Edit::new(now.len() - tail, self.count))
    }

    /// The editor holds `buf` now: the note of `lines` with it in place of these lines.
    /// `gone`: its lines were deleted or cut as a whole, so they leave the note (unless
    /// they are all it has) and the line that follows opens.
    pub fn typed(self, lines: &[&str], buf: &str, gone: bool) -> Typed {
        let mut all = lines.to_vec();
        let gone = gone && all.len() > self.count;
        let new: Vec<&str> = if gone {
            vec![]
        } else {
            buf.split('\n').collect()
        };
        let count = new.len();
        all.splice(self.start.min(all.len())..self.end().min(all.len()), new);
        let next = gone.then(|| Edit::new(self.start.min(all.len() - 1), 1));
        Typed {
            text: all.join("\n"),
            edit: Edit::new(self.start, count),
            next,
        }
    }

    /// The lines the cursor opens when it leaves the editor: `to` where, in a note of
    /// `lines` lines in `blocks` whose text begins at line `body`; `hidden` tells the lines
    /// a fold hides. None where there is no such line.
    pub fn step(
        self,
        to: To,
        blocks: &[(usize, usize)],
        lines: usize,
        body: usize,
        hidden: impl Fn(usize) -> bool,
    ) -> Option<Edit> {
        let visible = |l: &usize| !hidden(*l);
        let line = match to {
            To::First => (body..lines).find(visible),
            To::Last => (body..lines).rev().find(visible),
            To::Above => (body..self.start.min(lines)).rev().find(visible),
            To::Below => (self.end()..lines).find(visible),
        }?;
        let (s, e) = block_of(blocks, line);
        (line < self.start || line >= self.end()).then_some(Edit::new(s, e - s))
    }

    /// The lines (start, end-exclusive) the editor reaches over when it grows over the
    /// block above it (`up`) and the one below (`down`), of the blocks that are `shown`.
    pub fn reach(self, shown: &[(usize, usize)], up: bool, down: bool) -> (usize, usize) {
        let above = shown
            .iter()
            .rev()
            .find(|b| b.1 <= self.start)
            .filter(|_| up)
            .map_or(self.start, |b| b.0.min(self.start));
        let below = shown
            .iter()
            .find(|b| b.0 >= self.end())
            .filter(|_| down)
            .map_or(self.end(), |b| b.1.max(self.end()));
        (above, below)
    }

    /// The editor grown to the lines `to` (start, end-exclusive) of `lines`, whatever was
    /// typed in it written to the note already. None where that is no more than it has.
    pub fn grown(self, lines: &[&str], to: (usize, usize)) -> Option<Grown> {
        let (es, ne) = (self.start.min(lines.len()), to.1.min(lines.len()));
        let ns = to.0.min(es);
        (ns < es || ne > es + self.count).then(|| Grown {
            edit: Edit::new(ns, ne - ns),
            text: lines[ns..ne].join("\n"),
            shift: lines[ns..es].iter().map(|l| l.chars().count() + 1).sum(),
        })
    }

    /// A click below the text of a note of `lines`: its last line opens where that is
    /// blank. None: a line is to be added first.
    pub fn below(lines: &[&str]) -> Option<Edit> {
        lines
            .last()
            .is_some_and(|l| l.trim().is_empty())
            .then(|| Edit::new(lines.len() - 1, 1))
    }

    /// A click below the text of the note `text` whose last line is not blank (`below`
    /// has none): the note with an empty line after it, and that line, which opens.
    pub fn append(text: &str) -> Typed {
        let mut text = text.to_string();
        if !text.is_empty() {
            text.push('\n');
        }
        let last = text.split('\n').count() - 1;
        Typed {
            text,
            edit: Edit::new(last, 1),
            next: None,
        }
    }
}

/// A piece of Markdown that is drawn as it is written: `len` bytes that begin at the
/// address `src`, inside the text of a note. (An address, as what draws is handed pieces
/// of the text and not where they are in it; `offset` makes it a place in a text.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub src: usize,
    pub len: usize,
}

impl Piece {
    pub fn of(s: &str) -> Self {
        Piece {
            src: s.as_ptr() as usize,
            len: s.len(),
        }
    }

    /// The piece was drawn from `copy`, a copy of the Markdown `src`: it shows that
    /// Markdown. A piece of another text stays as it is.
    pub fn rebase(&mut self, copy: &str, src: &str) {
        let a = copy.as_ptr() as usize;
        if (a..=a + copy.len()).contains(&self.src) {
            self.src = src.as_ptr() as usize + (self.src - a);
        }
    }

    /// The byte of `block` the piece begins at; none for a piece of another text.
    pub fn offset(&self, block: &str) -> Option<usize> {
        let base = block.as_ptr() as usize;
        (base..=base + block.len())
            .contains(&self.src)
            .then(|| self.src - base)
    }

    /// The character of `block` that is `chars` characters into the piece.
    pub fn cursor(&self, block: &str, chars: usize) -> Option<usize> {
        cursor_at(block, self.offset(block)?, self.len, chars)
    }
}

/// The character of `block` that is `chars` characters into the `len` bytes of it from
/// byte `off`; past them, the one after their last. None where they are not in `block`.
pub fn cursor_at(block: &str, off: usize, len: usize, chars: usize) -> Option<usize> {
    let shown = block.get(off..off + len)?;
    Some(block[..off + byte_at(shown, chars)].chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::md::blocks;

    fn lines(text: &str) -> Vec<&str> {
        text.split('\n').collect()
    }

    #[test]
    fn a_line_is_of_its_block_and_a_blank_one_its_own() {
        let text = "---\ntitle: x\n---\nfirst\n\n```\ncode\n\nmore\n```\nlast";
        let ls = lines(text);
        let bl = blocks(&ls);
        assert_eq!(bl, [(0, 3), (3, 4), (5, 10), (10, 11)]);
        assert_eq!(block_of(&bl, 0), (0, 3));
        assert_eq!(block_of(&bl, 3), (3, 4));
        assert_eq!(block_of(&bl, 4), (4, 5), "the blank line between");
        assert_eq!(
            block_of(&bl, 7),
            (5, 10),
            "a blank line in a fence is the fence's"
        );
        assert_eq!(block_of(&bl, 10), (10, 11));
        // the bytes of each block are its lines, multi-byte text before them or not
        let text = "zäh\n\n| ü | b |\n| - | - |\n末";
        let ls = lines(text);
        let starts = line_starts(&ls);
        let shown: Vec<&str> = blocks(&ls)
            .into_iter()
            .map(|b| &text[span(&starts, b)])
            .collect();
        assert_eq!(shown, ["zäh", "| ü | b |\n| - | - |", "末"]);
    }

    #[test]
    fn the_editor_holds_its_lines_and_writes_them_back() {
        let ls = lines("one\ntwo\nthree");
        let e = Edit::new(1, 1);
        assert_eq!(e.text(&ls), "two");
        assert_eq!(
            Edit::new(2, 5).text(&ls),
            "three",
            "no further than the note"
        );
        assert_eq!(Edit::new(7, 1).text(&ls), "");
        // typing: more lines, fewer, at the start and the end of the note
        assert_eq!(
            e.typed(&ls, "zwei\n2", false),
            Typed {
                text: "one\nzwei\n2\nthree".into(),
                edit: Edit::new(1, 2),
                next: None
            }
        );
        assert_eq!(
            Edit::new(0, 2).typed(&ls, "1+2", false),
            Typed {
                text: "1+2\nthree".into(),
                edit: Edit::new(0, 1),
                next: None
            }
        );
        assert_eq!(
            Edit::new(2, 1).typed(&ls, "", false),
            Typed {
                text: "one\ntwo\n".into(),
                edit: Edit::new(2, 1),
                next: None
            }
        );
        // the line was cut: it leaves the note, the next one opens (the last, at the end)
        assert_eq!(
            e.typed(&ls, "", true),
            Typed {
                text: "one\nthree".into(),
                edit: Edit::new(1, 0),
                next: Some(Edit::new(1, 1))
            }
        );
        assert_eq!(
            Edit::new(2, 1).typed(&ls, "", true),
            Typed {
                text: "one\ntwo".into(),
                edit: Edit::new(2, 0),
                next: Some(Edit::new(1, 1))
            }
        );
        // (all the note has stays one empty line)
        assert_eq!(
            Edit::new(0, 3).typed(&ls, "", true),
            Typed {
                text: String::new(),
                edit: Edit::new(0, 1),
                next: None
            }
        );
    }

    #[test]
    fn a_selection_in_the_editor_is_bytes_of_the_note() {
        let text = "größe\nzwölf Bäume\nende";
        let e = Edit::new(1, 1);
        let (a, b) = e.bytes(text, "zwölf Bäume", 2, 8);
        assert_eq!(&text[a..b], "ölf Bä");
        let (a, b) = e.bytes(text, "zwölf Bäume", 11, 40);
        assert_eq!(
            (&text[..a], b),
            ("größe\nzwölf Bäume", a),
            "past the end is the end"
        );
        assert_eq!(byte_at("aä末b", 3), 6);
    }

    #[test]
    fn the_edited_lines_follow_a_reload() {
        let e = Edit::new(1, 1);
        // untouched, moved down, moved up
        assert_eq!(e.follow("two", "one\ntwo\nthree"), Follow::Moved(e));
        assert_eq!(
            e.follow("two", "zero\none\ntwo\nthree"),
            Follow::Moved(Edit::new(2, 1))
        );
        assert_eq!(
            e.follow("two", "two\nthree"),
            Follow::Moved(Edit::new(0, 1))
        );
        // where the text stands twice, the lines it was at are kept
        assert_eq!(e.follow("same", "same\nsame"), Follow::Moved(e));
        // gone from the note: the editor shows what is in its place
        assert_eq!(
            e.follow("two", "one\nzwei\nthree"),
            Follow::Shows("zwei".into())
        );
        // the range shrinks with the note: two lines edited, one left of them
        assert_eq!(
            Edit::new(1, 2).follow("two\nthree", "one\nzwölf"),
            Follow::Shows("zwölf".into())
        );
        assert_eq!(
            Edit::new(1, 2).follow("two\nthree", "über\ntwo\nthree\n"),
            Follow::Moved(Edit::new(1, 2))
        );
        // the note ends before them
        assert_eq!(Edit::new(2, 1).follow("three", "one\nzwei"), Follow::Gone);
        // lines put above one of two lines that are alike: it is the one it was
        let (old, new) = (
            "# A\n- [ ] TODO\n# B\n- [ ] TODO\n",
            "---\ndue:\n---\n# A\n- [ ] TODO\n# B\n- [ ] TODO\n",
        );
        assert_eq!(Edit::new(3, 1).shifted(old, new), Some(Edit::new(6, 1)));
        assert_eq!(Edit::new(3, 1).shifted(new, old), Some(Edit::new(0, 1)));
        assert_eq!(Edit::new(6, 1).shifted(new, old), Some(Edit::new(3, 1)));
        assert_eq!(
            Edit::new(3, 1).shifted(old, "# A\n- [ ] TODO\n# B\n- [x] TODO\n"),
            None
        );
        assert_eq!(Edit::new(9, 1).shifted(old, new), None);
    }

    #[test]
    fn the_cursor_steps_into_the_block_beside() {
        let text = "---\nt: 1\n---\nfirst\n\n| a |\n| - |\nlast";
        let ls = lines(text);
        let bl = blocks(&ls);
        let step = |e: Edit, to| e.step(to, &bl, ls.len(), 3, |_| false);
        let table = Edit::new(5, 2);
        assert_eq!(
            step(table, To::Above),
            Some(Edit::new(4, 1)),
            "the blank line"
        );
        assert_eq!(step(table, To::Below), Some(Edit::new(7, 1)));
        assert_eq!(
            step(Edit::new(4, 1), To::Below),
            Some(table),
            "a table opens whole"
        );
        assert_eq!(
            step(Edit::new(7, 1), To::Above),
            Some(table),
            "from below too"
        );
        // the edges of the note: nothing above the first line of the text (the properties
        // are not its), nothing below the last
        assert_eq!(step(Edit::new(3, 1), To::Above), None);
        assert_eq!(step(Edit::new(7, 1), To::Below), None);
        assert_eq!(step(table, To::First), Some(Edit::new(3, 1)));
        assert_eq!(step(table, To::Last), Some(Edit::new(7, 1)));
        assert_eq!(step(Edit::new(7, 1), To::Last), None, "it is open already");
        // lines a fold hides are stepped over
        let folded = |e: Edit, to| e.step(to, &bl, ls.len(), 3, |l| (4..7).contains(&l));
        assert_eq!(folded(Edit::new(3, 1), To::Below), Some(Edit::new(7, 1)));
        assert_eq!(folded(Edit::new(7, 1), To::Above), Some(Edit::new(3, 1)));
        // a note of one line
        assert_eq!(
            Edit::new(0, 1).step(To::Below, &[(0, 1)], 1, 0, |_| false),
            None
        );
        assert_eq!(
            Edit::new(0, 1).step(To::Above, &[(0, 1)], 1, 0, |_| false),
            None
        );
    }

    #[test]
    fn the_editor_grows_over_the_blocks_beside() {
        let text = "äöü\n\n| a |\n| - |\nmid\n\n末尾";
        let ls = lines(text);
        let shown = blocks(&ls);
        let e = Edit::new(4, 1);
        assert_eq!(e.reach(&shown, false, false), (4, 5));
        assert_eq!(
            e.reach(&shown, true, false),
            (2, 5),
            "the table above, whole"
        );
        assert_eq!(
            e.reach(&shown, false, true),
            (4, 7),
            "over the blank line to the next block"
        );
        assert_eq!(
            Edit::new(0, 1).reach(&shown, true, true),
            (0, 4),
            "nothing above the first"
        );
        assert_eq!(
            Edit::new(6, 1).reach(&shown, true, true),
            (4, 7),
            "nothing below the last"
        );
        // the cursor keeps its place in what the editor held: it moves by what came before
        assert_eq!(e.grown(&ls, (4, 5)), None);
        assert_eq!(
            e.grown(&ls, (2, 5)),
            Some(Grown {
                edit: Edit::new(2, 3),
                text: "| a |\n| - |\nmid".into(),
                shift: 12
            })
        );
        assert_eq!(
            e.grown(&ls, (4, 7)),
            Some(Grown {
                edit: Edit::new(4, 3),
                text: "mid\n\n末尾".into(),
                shift: 0
            })
        );
        // characters, not bytes; and no further than the note
        assert_eq!(
            Edit::new(2, 2).grown(&ls, (0, 99)),
            Some(Grown {
                edit: Edit::new(0, 7),
                text: text.into(),
                shift: 5
            })
        );
    }

    #[test]
    fn a_click_below_the_text_opens_a_blank_last_line() {
        assert_eq!(Edit::below(&lines("one\n")), Some(Edit::new(1, 1)));
        assert_eq!(Edit::below(&lines("one\n  ")), Some(Edit::new(1, 1)));
        assert_eq!(Edit::below(&lines("one")), None);
        assert_eq!(Edit::below(&lines("")), Some(Edit::new(0, 1)));
        // no blank line there: one is added, and opens
        assert_eq!(
            Edit::append("one"),
            Typed {
                text: "one\n".into(),
                edit: Edit::new(1, 1),
                next: None
            }
        );
        assert_eq!(
            Edit::append("one\ntwo"),
            Typed {
                text: "one\ntwo\n".into(),
                edit: Edit::new(2, 1),
                next: None
            }
        );
        assert_eq!(
            Edit::append(""),
            Typed {
                text: String::new(),
                edit: Edit::new(0, 1),
                next: None
            }
        );
    }

    #[test]
    fn the_cursor_is_at_an_edge_of_the_editor() {
        let buf = "äb\ncd";
        assert_eq!(
            edge(buf, 0),
            Edge {
                top: true,
                bottom: false,
                start: true,
                end: false
            }
        );
        assert_eq!(
            edge(buf, 2),
            Edge {
                top: true,
                bottom: false,
                start: false,
                end: false
            }
        );
        assert_eq!(
            edge(buf, 3),
            Edge {
                top: false,
                bottom: true,
                start: false,
                end: false
            }
        );
        assert_eq!(
            edge(buf, 5),
            Edge {
                top: false,
                bottom: true,
                start: false,
                end: true
            }
        );
        assert_eq!(
            edge("", 0),
            Edge {
                top: true,
                bottom: true,
                start: true,
                end: true
            }
        );
    }

    #[test]
    fn a_place_in_drawn_text_is_a_character_of_the_markdown() {
        let block = "## Ä **fett** [[Note|Zür]]\nnext";
        // `fett` is drawn without its stars: two characters into it
        let fett = Piece::of(&block[8..12]);
        assert_eq!(fett.offset(block), Some(8));
        let at = fett.cursor(block, 2).unwrap();
        assert_eq!(
            block.chars().skip(at).collect::<String>(),
            "tt** [[Note|Zür]]\nnext"
        );
        // past what is drawn: after its last character
        assert_eq!(fett.cursor(block, 9), Some(block[..12].chars().count()));
        // multi-byte text in the piece and before it
        let alias = Piece::of(&block[block.find("Zür").unwrap()..][..4]);
        let at = alias.cursor(block, 2).unwrap();
        assert_eq!(block.chars().skip(at).collect::<String>(), "r]]\nnext");
        // the end of the block is a place in it
        assert_eq!(
            Piece::of(&block[block.len()..]).cursor(block, 0),
            Some(block.chars().count())
        );
        // a piece of another text (an embed, a copy) is none of this block
        let other = String::from(block);
        assert_eq!(Piece::of(&other[8..12]).offset(block), None);
        assert_eq!(Piece::of(&other[8..12]).cursor(block, 0), None);
        // drawn from a copy of a part (a table's cell): it shows the Markdown it copies
        let copy = String::from("fett");
        let mut p = Piece::of(&copy[1..3]);
        p.rebase(&copy, &block[8..12]);
        assert_eq!((p.offset(block), p.len), (Some(9), 2));
        let mut kept = fett;
        kept.rebase(&copy, &block[8..12]);
        assert_eq!(kept, fett, "a piece that is not of the copy");
        // by offsets alone
        assert_eq!(cursor_at("aä末b", 1, 5, 1), Some(2));
        assert_eq!(cursor_at("aä末b", 1, 9, 0), None);
    }
}
