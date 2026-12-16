//! Markdown parsing: headings, wiki links, tags, tasks, and what the views and the editor
//! read from the lines of a note (blocks, sections, folds, footnotes, inline spans).

pub mod doc;
pub mod live;

use std::borrow::Cow;

/// How the lines of a file end: `\n` or `\r\n`. A note is held with `\n` alone (see
/// `crate::note::Note`) and written with the style its file was read with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Eol {
    #[default]
    Lf,
    Crlf,
}

/// The line-ending style of `text`: the one most of its line breaks have; on a tie the one of
/// its first. `None` where it has no line break. A break with one or more `\r` before its
/// `\n` is a `\r\n` (a file converted twice has `\r\r\n`); a `\r` that ends no line (an old
/// Mac line end) is no line break and is left as it is everywhere.
pub fn line_ending(text: &str) -> Option<Eol> {
    let (mut crlf, mut lf, mut first) = (0usize, 0usize, None);
    for (i, _) in text.match_indices('\n') {
        let eol = if text[..i].ends_with('\r') {
            Eol::Crlf
        } else {
            Eol::Lf
        };
        *if eol == Eol::Crlf { &mut crlf } else { &mut lf } += 1;
        first.get_or_insert(eol);
    }
    first.map(|first| {
        if crlf == lf {
            first
        } else if crlf > lf {
            Eol::Crlf
        } else {
            Eol::Lf
        }
    })
}

/// `text` with every line break in the style `eol` (each `\r` right before a `\n` goes with
/// it); the same text, not copied, where it has that style throughout.
pub fn unify(text: &str, eol: Eol) -> Cow<'_, str> {
    if eol == Eol::Lf && !text.contains("\r\n") {
        return Cow::Borrowed(text);
    }
    let nl = if eol == Eol::Lf { "\n" } else { "\r\n" };
    let (mut out, mut rest, mut same) = (
        String::with_capacity(text.len() + text.len() / 32),
        text,
        true,
    );
    while let Some(i) = rest.find('\n') {
        let line = rest[..i].trim_end_matches('\r');
        same &= rest[line.len()..=i] == *nl;
        out.push_str(line);
        out.push_str(nl);
        rest = &rest[i + 1..];
    }
    if same {
        return Cow::Borrowed(text);
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The words and the characters of a note's text, as the status bar counts them.
pub fn counts(text: &str) -> (usize, usize) {
    (text.split_whitespace().count(), text.chars().count())
}

/// `# Title` -> (1, "Title"): the level and the text of a heading line.
pub fn heading(line: &str) -> Option<(usize, &str)> {
    let lvl = line.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&lvl) && line[lvl..].starts_with(' ') {
        Some((lvl, line[lvl..].trim()))
    } else {
        None
    }
}

/// Where the fenced code of a text is, asked line by line from its first line on. The one
/// place that says what a fence is, for the index, the views, the editor and the links
/// alike: a line that begins with three or more backticks or tildes opens one (what follows
/// backticks, the language, has no backtick), and only a line of at least as many of the
/// same sign, alone on the line, closes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fence(Option<(u8, usize)>);

impl Fence {
    /// Take the next line: whether it is of a fenced block, its two edges included.
    pub fn take(&mut self, line: &str) -> bool {
        let t = line.trim();
        let run = t
            .bytes()
            .take_while(|c| Some(c) == t.as_bytes().first())
            .count();
        match self.0 {
            Some((c, n)) => {
                if run >= n && run == t.len() && t.as_bytes()[0] == c {
                    self.0 = None;
                }
                true
            }
            None => {
                let opens = run >= 3
                    && (t.starts_with('~') || t.starts_with('`') && !t[run..].contains('`'));
                if opens {
                    self.0 = Some((t.as_bytes()[0], run));
                }
                opens
            }
        }
    }
    /// Whether the lines taken so far end inside a block that is not closed.
    pub fn open(&self) -> bool {
        self.0.is_some()
    }
    /// Whether `line` opens a fenced block where none is open.
    pub fn opens(line: &str) -> bool {
        Fence::default().take(line)
    }
    /// The language of the line that opens a block: what stands behind its signs.
    pub fn lang(line: &str) -> &str {
        line.trim().trim_start_matches(['`', '~']).trim()
    }
    /// Whether the lines `before` end inside a fenced block.
    pub fn open_after<'a>(before: impl Iterator<Item = &'a str>) -> bool {
        let mut f = Fence::default();
        before.for_each(|l| {
            f.take(l);
        });
        f.open()
    }
    /// The line after the fenced block that `lines[i]` opens (the end of the lines for one
    /// that is not closed); `None` where that line opens none.
    pub fn end(lines: &[&str], i: usize) -> Option<usize> {
        let mut f = Fence::default();
        if !f.take(lines.get(i)?) {
            return None;
        }
        Some(
            lines[i + 1..]
                .iter()
                .position(|l| {
                    f.take(l);
                    !f.open()
                })
                .map_or(lines.len(), |n| i + n + 2),
        )
    }
}

/// A `[[..]]` link of a text, or the place a Markdown link `[label](place)` names, as
/// `links` finds it.
struct Link<'a> {
    /// where what stands between its brackets begins, in bytes of the text
    at: usize,
    /// what stands between its brackets, as it is read: in a cell of a table a `\|` is a `|`
    /// here, as it is in what the reading views make of the cell
    inner: Cow<'a, str>,
    /// whether a `!` stands before it that no backslash takes away: an embed
    embed: bool,
    /// whether it is the place of a Markdown link: `inner` is what stands between its
    /// parentheses up to the first blank (a title may follow), without `<` and `>`
    url: bool,
}

/// The `[[..]]` links of `text`. The one place that says what a link is, for counting and for
/// rewriting alike. What Markdown reads as code is kept as it is written, and is no link: a
/// fenced block (backticks or tildes, closed only by a line of at least as many of the same)
/// and an inline code span (closed by as many backticks as opened it, also on a later line
/// of the paragraph). A row of a table (a line that begins with `|`, outside a fence) is read
/// cell by cell, the cells being the ones the reading views show (`row_cells`): a link and a
/// code span each stand in one cell, and the paragraph after the table begins anew.
// ponytail: more is taken for code here than the views draw as code (a code span over a
// line break): a literal that is rewritten is lost, a link in an odd place only stays
// behind. Indented code blocks are not looked for.
fn links(text: &str) -> Vec<Link<'_>> {
    let mut out = vec![];
    let mut fence = Fence::default();
    let mut lines = text.lines();
    let mut front = lines.next() == Some("---") && lines.any(|line| line == "---");
    let mut math = false;
    let mut para: Option<std::ops::Range<usize>> = None; // lines a code span may run across
    fn paragraph<'a>(text: &'a str, p: std::ops::Range<usize>, out: &mut Vec<Link<'a>>) {
        let s = &text[p.clone()];
        out.extend(inline_links(s).into_iter().map(|(r, url)| Link {
            at: p.start + r.start,
            embed: !url && is_embed(s, r.start),
            inner: Cow::Borrowed(&s[r]),
            url,
        }));
    }
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        let start = end;
        end += line.len();
        let t = line.trim();
        let in_front = front;
        if start != 0 && line.trim_end_matches(['\r', '\n']) == "---" {
            front = false;
        }
        let inside = fence.open();
        let opens = fence.take(line);
        if inside {
            continue;
        }
        let row = t.starts_with('|');
        // A pipe in a YAML block scalar or a display-math block is ordinary source text.
        // Keep its existing link and rewrite behavior instead of interpreting it as a cell.
        let table = row && !in_front && !math;
        if !in_front && !opens {
            if math {
                math = !t.ends_with("$$");
            } else if let Some(rest) = t.strip_prefix("$$") {
                math = !rest.ends_with("$$");
            }
        }
        // a paragraph ends at an empty line, and where a heading, a list item or a table row begins
        let item = t.strip_prefix(['-', '*', '+']).or_else(|| {
            t.trim_start_matches(|c: char| c.is_ascii_digit())
                .strip_prefix(['.', ')'])
                .filter(|_| t.starts_with(|c: char| c.is_ascii_digit()))
        });
        if (opens
            || row
            || t.is_empty()
            || t.starts_with('#')
            || item.is_some_and(|r| r.is_empty() || r.starts_with(' ')))
            && let Some(p) = para.take()
        {
            paragraph(text, p, &mut out);
        }
        if opens {
            continue;
        }
        if table {
            // each cell is read by itself, as it is shown; no paragraph goes on from a row
            for cell in row_cells(line) {
                // (a place with a `\|` in it is not written as it is read: it stays as it is)
                let links = inline_links(&cell.text).into_iter().filter(|(r, url)| {
                    !url || cell.written(r.end) - cell.written(r.start) == r.len()
                });
                out.extend(links.map(|(r, url)| Link {
                    at: start + cell.written(r.start),
                    embed: !url && is_embed(&cell.text, r.start),
                    inner: Cow::Owned(cell.text[r].to_string()),
                    url,
                }));
            }
        } else if !t.is_empty() {
            para = Some(para.map_or(start, |p| p.start)..end);
        }
    }
    if let Some(p) = para {
        paragraph(text, p, &mut out);
    }
    out
}

/// Whether the link whose inside begins at byte `at` of `s` is an embed: a `!` before its
/// brackets that no backslash takes away.
fn is_embed(s: &str, at: usize) -> bool {
    s[..at - 2]
        .strip_suffix('!')
        .is_some_and(|before| before.bytes().rev().take_while(|c| *c == b'\\').count() % 2 == 0)
}

/// The links of `s` (one paragraph, or one cell of a table), for `links`: the bytes between
/// the brackets of each wiki link, and (marked `true`) the place each Markdown link
/// `[label](place "title")` names; none in its code spans.
fn inline_links(s: &str) -> Vec<(std::ops::Range<usize>, bool)> {
    let mut out = vec![];
    let b = s.as_bytes();
    let mut i = 0;
    while let Some(d) = s[i..].find(['`', '[', ']']) {
        i += d;
        if b[i] == b']' {
            // `](`: the place of a Markdown link, where a `[` opened its label on this line
            let line = s[..i].rfind('\n').map_or(0, |n| n + 1);
            if b.get(i + 1) == Some(&b'(')
                && s[line..i].contains('[')
                && let Some(r) = url_place(s, i + 2)
            {
                i = r.end;
                out.push((r, true));
                continue;
            }
            i += 1;
            continue;
        }
        if b[i] == b'`' {
            let run = |at: usize| b[at..].iter().take_while(|c| **c == b'`').count();
            if b[..i].iter().rev().take_while(|c| **c == b'\\').count() % 2 == 1 {
                i += 1; // an escaped backtick opens nothing
                continue;
            }
            // a code span ends at the next run of as many backticks; without one these are text
            let n = run(i);
            let mut j = i + n;
            let close = loop {
                let Some(d) = s[j..].find('`') else {
                    break None;
                };
                j += d;
                let m = run(j);
                if m == n {
                    break Some(j + m);
                }
                j += m;
            };
            i = close.unwrap_or(i + n);
        } else if let Some(after) = s[i..].strip_prefix("[[") {
            // a link stands on one line
            match after[..after.find('\n').unwrap_or(after.len())].find("]]") {
                Some(e) if !after[..e].contains("[[") => {
                    out.push((i + 2..i + 2 + e, false));
                    i += e + 4;
                }
                _ => i += 2, // not a link: look again behind these brackets
            }
        } else {
            i += 1;
        }
    }
    out
}

/// The place a Markdown link names, of what stands behind its `(` at byte `from` of `s`:
/// what is written up to the first blank or the `)` that closes the link (parentheses in it
/// come in pairs), or between `<` and `>`. `None` where the link is not closed on its line.
fn url_place(s: &str, from: usize) -> Option<std::ops::Range<usize>> {
    let rest = &s[from..];
    let rest = &rest[..rest.find('\n').unwrap_or(rest.len())];
    if let Some(angled) = rest.strip_prefix('<') {
        let e = angled.find('>')?;
        return angled[e..].contains(')').then_some(from + 1..from + 1 + e);
    }
    let (mut depth, mut end) = (0usize, None);
    for (i, c) in rest.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(from..from + end.unwrap_or(i)),
            ')' => depth -= 1,
            c if c.is_whitespace() && end.is_none() => end = Some(i),
            _ => {}
        }
    }
    None
}

/// What stands between the brackets of a link, split at the `|` before its label: the target
/// (with its `#section`) and the label, if one is written. In a table that `|` is written
/// `\|`, and the backslash is no part of the target, wherever the link stands: of an odd
/// number of backslashes before the `|` the last one escapes it, of an even number every one
/// is of the target (as `table_cells` counts them: a table ends the cell at that `|`).
/// The index (`link_target`) and the reading views (`wiki_parts`, `embed`) read a link with
/// this, so what a link opens is what is counted and renamed; a rename writes the new target
/// in front of the backslash, which stays.
fn link_split(inner: &str) -> (&str, Option<&str>) {
    let Some(bar) = inner.find('|') else {
        return (inner, None);
    };
    let before = &inner[..bar];
    let escapes = before.bytes().rev().take_while(|c| *c == b'\\').count();
    (&before[..bar - escapes % 2], Some(&inner[bar + 1..]))
}

/// The target of a link, of what stands between its brackets: without `#section` and `|label`.
fn link_target(inner: &str) -> &str {
    let t = link_split(inner).0;
    &t[..t.find('#').unwrap_or(t.len())]
}

/// One cell of a row of a table: what is shown of it, and where that is written.
struct Cell {
    /// what the reading views show: without the blanks around it, each `\|` a `|`
    text: String,
    /// where `text` begins, in bytes of the row
    at: usize,
    /// where in `text` each `|` stands that is written `\|`
    escaped: Vec<usize>,
}

impl Cell {
    /// Where byte `i` of the text is written, in bytes of the row: at a `|` that is written
    /// `\|`, where its backslash stands.
    fn written(&self, i: usize) -> usize {
        self.at + i + self.escaped.partition_point(|e| *e < i)
    }

    /// The cell that `text` is, as it was gathered from byte `from` of the row on.
    fn new(text: &str, from: usize, escaped: Vec<usize>) -> Cell {
        // (the blanks before it are written as they are read: no `\|` stands among them)
        let blank = text.len() - text.trim_start().len();
        Cell {
            text: text.trim().to_string(),
            at: from + blank,
            escaped: escaped.into_iter().map(|e| e - blank).collect(),
        }
    }
}

/// The cells of one row of a table (`line`: one that begins with `|`), each with the place it
/// is written at. The one place that says where a cell ends: the reading views show these
/// cells (`table_cells`), and the links of a row are looked for in each of them (`links`).
/// A `|` ends a cell; `\|` is a `|` of the cell, with the backslash taken away (also in code
/// and in a link: `[[Note\|label]]` is the link `[[Note|label]]`). Backslashes are read in
/// pairs from the left, so `\\|` is two backslashes at the end of a cell and `\\\|` two and
/// a `|` in it; every other backslash stays as written, as in a paragraph. The `|` at the
/// end of the row is optional, and an empty cell counts where it is written, at the edges
/// too (`|| a |` has two cells, `| a ||` as well).
fn row_cells(line: &str) -> Vec<Cell> {
    let t = line.trim();
    let mut from = line.len() - line.trim_start().len();
    let t = t.strip_prefix('|').inspect(|_| from += 1).unwrap_or(t);
    let (lead, mut cells, mut cell, mut escaped) = (from, vec![], String::new(), vec![]);
    // whether a `|` that ends a cell came last: the one at the end of the row opens no cell
    let mut closed = false;
    let mut chars = t.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        closed = false;
        match c {
            '\\' => match chars.next_if(|(_, n)| matches!(n, '|' | '\\')) {
                Some((_, '|')) => {
                    escaped.push(cell.len());
                    cell.push('|');
                }
                Some(_) => cell.push_str("\\\\"),
                None => cell.push('\\'),
            },
            '|' => {
                cells.push(Cell::new(&cell, from, std::mem::take(&mut escaped)));
                cell.clear();
                from = lead + i + 1;
                closed = true;
            }
            c => cell.push(c),
        }
    }
    if !closed {
        cells.push(Cell::new(&cell, from, escaped));
    }
    cells
}

/// The cells of one row of a table (`line`: one that begins with `|`), as the reading views
/// show them (see `row_cells`).
pub fn table_cells(line: &str) -> Vec<String> {
    row_cells(line).into_iter().map(|c| c.text).collect()
}

/// Display math (`$$ ... $$`, on one or more lines) that starts on line `i`: its source
/// joined by spaces and the last line it takes (the closing one; past the end if not closed).
pub fn display_math(lines: &[&str], mut i: usize) -> Option<(String, usize)> {
    let m = lines.get(i)?.trim_start().strip_prefix("$$")?;
    let mut src = vec![];
    if let Some(one) = m.trim_end().strip_suffix("$$") {
        src.push(one);
    } else {
        src.push(m);
        i += 1;
        while i < lines.len() && !lines[i].trim_end().ends_with("$$") {
            src.push(lines[i]);
            i += 1;
        }
        if let Some(l) = lines.get(i) {
            src.push(l.trim_end().trim_end_matches("$$"));
        }
    }
    Some((src.join(" "), i))
}

/// The table that begins `lines` (every line on that begins with `|`): its rows of cells
/// (`table_cells`), the header first, and how many lines it takes. A row of dashes and
/// colons (`| --- | :-: |`, the rule below the header) is no row of it.
pub fn table_rows(lines: &[&str]) -> (Vec<Vec<String>>, usize) {
    let n = lines
        .iter()
        .take_while(|l| l.trim_start().starts_with('|'))
        .count();
    let rule = |cells: &[String]| {
        cells
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':')))
    };
    (
        lines[..n]
            .iter()
            .map(|l| table_cells(l))
            .filter(|cells| !rule(cells))
            .collect(),
        n,
    )
}

/// `[[Target|Label]]` -> (target without #section, label). Embeds `![[..]]` count too.
pub fn wikilinks(text: &str) -> Vec<(String, String)> {
    let found = links(text).into_iter().filter(|l| !l.url).filter_map(|l| {
        let t = link_target(&l.inner).trim();
        (!t.is_empty()).then(|| {
            (
                t.to_string(),
                link_split(&l.inner).1.unwrap_or(&l.inner).to_string(),
            )
        })
    });
    found.collect()
}

/// The targets of the embeds `![[Target]]` of `text`: the links (`links`: none in code)
/// with a `!` before them that no backslash takes away.
pub fn embeds(text: &str) -> Vec<String> {
    links(text)
        .iter()
        .filter(|l| l.embed && !l.url)
        .map(|l| link_target(&l.inner).trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// The lines of `text` with a link that `hit` takes: the target of a wiki link, or (marked
/// `true`) the path a Markdown link names in the vault (`url_paths`).
pub fn link_lines<'a>(text: &'a str, hit: &dyn Fn(&str, bool) -> bool) -> Vec<&'a str> {
    let mut out: Vec<&str> = vec![];
    for l in links(text) {
        let found = if l.url {
            url_path(&l.inner).is_some_and(|p| hit(&p, true))
        } else {
            hit(link_target(&l.inner).trim(), false)
        };
        if found {
            let from = text[..l.at].rfind('\n').map_or(0, |i| i + 1);
            let line = &text[from..l.at + text[l.at..].find('\n').unwrap_or(text.len() - l.at)];
            if out.last().is_none_or(|l| l.as_ptr() != line.as_ptr()) {
                out.push(line);
            }
        }
    }
    out
}

/// Rewrite the targets of the `[[target#heading|label]]` links in `text`: `f` gives the new
/// target, or `None` to keep one. `None` when nothing changed. Every other byte stays as it
/// is written: the target of a link is written as it is read, in a table too (it ends before
/// the `|` of its label, so no `\|` is in it), and the new one takes its place.
pub fn retarget(text: &str, f: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let (mut out, mut done) = (String::new(), 0);
    for l in links(text).into_iter().filter(|l| !l.url) {
        let t = link_target(&l.inner);
        if let Some(new) = f(t) {
            out.push_str(&text[done..l.at]);
            out.push_str(&new);
            done = l.at + t.len();
        }
    }
    out.push_str(&text[done..]);
    (done > 0).then_some(out)
}

/// The path a Markdown link names in the vault, of the place it is written with (`place`:
/// see `Link::url`): without its `#section`, each `%XX` the byte it stands for. `None` for
/// what names no file of the vault: a web address or another scheme (`https:`, `mailto:`),
/// `//host`, a section of the note itself.
pub fn url_path(place: &str) -> Option<String> {
    let path = &place[..place.find('#').unwrap_or(place.len())];
    let scheme = path.find(':').is_some_and(|c| {
        c > 1
            && path[..c]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
    });
    (!path.is_empty() && !scheme && !path.starts_with("//"))
        .then(|| crate::paths::pct_decode_path(path))
}

/// The paths the Markdown links `[label](path#section)` and `![alt](path)` of `text` name
/// in the vault, as they are read (`url_path`); none in code.
pub fn url_paths(text: &str) -> Vec<String> {
    links(text)
        .iter()
        .filter(|l| l.url)
        .filter_map(|l| url_path(&l.inner))
        .collect()
}

/// Rewrite the paths of the Markdown links of `text` (`url_paths`): `f` gives the new path,
/// or `None` to keep one. `None` when nothing changed. Every other byte stays as it is
/// written: the label, the `#section`, a title, the `<>` around a path; a web address and
/// what stands in code are never touched. The new path is written as a link reads it back:
/// `%20` for a blank (and `%XX` for the other signs that would end it) outside `<>`.
pub fn retarget_urls(text: &str, f: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let (mut out, mut done) = (String::new(), 0);
    for l in links(text).into_iter().filter(|l| l.url) {
        let Some(new) = url_path(&l.inner).and_then(|p| f(&p)) else {
            continue;
        };
        let angled = text[..l.at].ends_with('<');
        // (`<>` hold a path as it is, but for the signs that would end them)
        if angled && new.contains(['<', '>', '\n']) {
            continue;
        }
        out.push_str(&text[done..l.at]);
        if angled {
            out.push_str(&new);
        } else {
            for c in new.chars() {
                if c.is_whitespace()
                    || c.is_control()
                    || matches!(c, '%' | '(' | ')' | '<' | '>' | '#')
                {
                    c.encode_utf8(&mut [0; 4])
                        .bytes()
                        .for_each(|b| out.push_str(&format!("%{b:02X}")));
                } else {
                    out.push(c);
                }
            }
        }
        done = l.at + l.inner.find('#').unwrap_or(l.inner.len());
    }
    out.push_str(&text[done..]);
    (done > 0).then_some(out)
}

/// Whether `c` can stand in a tag (`#a/b-c_d`).
pub fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

/// The `#tags` of a line of text, as "#tag": each after a blank, and not all digits.
pub fn tags_in(line: &str) -> Vec<String> {
    let mut out = vec![];
    let chars: Vec<char> = line.chars().collect();
    let mut prev = ' ';
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' && prev.is_whitespace() {
            let tag: String = chars[i + 1..]
                .iter()
                .take_while(|c| is_tag_char(**c))
                .collect();
            if tag.chars().any(|c| !c.is_numeric()) {
                i += tag.chars().count();
                out.push(format!("#{tag}"));
            }
        }
        prev = chars[i];
        i += 1;
    }
    out
}

/// Subsequence fuzzy match; lower score is better.
pub fn fuzzy(query: &str, cand: &str) -> Option<usize> {
    let q = query.to_lowercase();
    let c = cand.to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    if let Some(p) = c.find(&q) {
        return Some(p);
    }
    let mut it = c.chars();
    let mut gaps = 100;
    for qc in q.chars() {
        loop {
            match it.next() {
                Some(cc) if cc == qc => break,
                Some(_) => gaps += 1,
                None => return None,
            }
        }
    }
    Some(gaps)
}

/// A task line, as everything that shows, ticks, continues or prints one reads it.
pub struct Task<'a> {
    /// where the character in the box stands, in bytes of the line
    pub at: usize,
    pub done: bool,
    /// the text behind the box, without the one blank that parts them
    pub body: &'a str,
}

/// The task `line` is: a list item (`-`, `*` or `+`) that begins with a box of one character,
/// `[ ]` open and any other ASCII character done (`[x]`, `[X]`, `[-]`), and a blank or the end of the line
/// behind it. So `- [a](url)` is a link in a list and `- [[Note]]` a wiki link, not tasks.
/// ponytail: numbered items (`1. [ ]`) are no tasks here; add the marker when they should be
pub fn task(line: &str) -> Option<Task<'_>> {
    let t = line.trim_start();
    let rest = ["- [", "* [", "+ ["]
        .iter()
        .find_map(|m| t.strip_prefix(m))?;
    let mark = rest.chars().next().filter(char::is_ascii)?;
    let after = rest[mark.len_utf8()..].strip_prefix(']')?;
    let body = if after.is_empty() {
        after
    } else {
        after.strip_prefix([' ', '\t'])?
    };
    Some(Task {
        at: line.len() - rest.len(),
        done: mark != ' ',
        body,
    })
}

/// What stands between the brackets of a link -> (target, the label it is shown with).
pub(crate) fn wiki_parts(inner: &str) -> (String, String) {
    match link_split(inner) {
        (t, Some(l)) => (t.to_string(), l.to_string()),
        (_, None) => {
            // [[Note#Heading]] reads "Note > Heading", [[#Heading]] just "Heading"
            let label = match inner.split_once('#') {
                Some(("", h)) => h.trim_start_matches('^').to_string(),
                Some((n, h)) => format!("{n} > {}", h.trim_start_matches('^')),
                None => inner.to_string(),
            };
            (inner.to_string(), label)
        }
    }
}

// ---------- blocks, sections, folds, inline spans ----------

/// Whether `name` is an image the views show.
pub fn is_image(name: &str) -> bool {
    notes_content::kind(name) == notes_content::Kind::Image
}

/// Split lines into blocks (start, end-exclusive): fenced code and front matter stay whole,
/// every other non-empty line is its own block (line-by-line live preview).
pub fn blocks(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    if lines.first() == Some(&"---")
        && let Some(e) = lines[1..].iter().position(|l| *l == "---")
    {
        out.push((0, e + 2));
        i = e + 2;
    }
    while i < lines.len() {
        let t = lines[i].trim_start();
        if t.is_empty() {
            i += 1;
            continue;
        }
        let s = i;
        if let Some(end) = Fence::end(lines, i) {
            i = end;
        } else if t.starts_with("$$") && !(t.len() > 4 && t.trim_end().ends_with("$$")) {
            // a display-math block stays together
            i += 1;
            while i < lines.len() && !lines[i].trim_end().ends_with("$$") {
                i += 1;
            }
            i = (i + 1).min(lines.len());
        } else if t.starts_with("> [!") {
            // a callout stays together
            i += 1;
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                i += 1;
            }
        } else if t.starts_with('|') {
            // a table stays together
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                i += 1;
            }
        } else {
            // every other line is its own block, so a click edits just that line
            i += 1;
        }
        out.push((s, i));
    }
    out
}

/// Byte ranges of `q` (lower case) in `t`, case-insensitive.
pub fn find_ranges(t: &str, q: &str) -> Vec<(usize, usize)> {
    if q.is_empty() {
        return vec![];
    }
    // Lower case can be longer or shorter than the text ("İ" becomes "i̇"), so each byte of
    // the folded text remembers the character of `t` it came from.
    let fold = |c: char| c.to_lowercase().map(|l| if l == 'ς' { 'σ' } else { l });
    let q: String = q.chars().flat_map(fold).collect();
    let mut lt = String::with_capacity(t.len());
    let mut from: Vec<(usize, usize)> = Vec::with_capacity(t.len());
    for (i, c) in t.char_indices() {
        lt.extend(fold(c));
        from.resize(lt.len(), (i, i + c.len_utf8()));
    }
    lt.match_indices(&q)
        .map(|(i, m)| (from[i].0, from[i + m.len() - 1].1))
        .collect()
}

/// The match the find is at after a step from match `cur` of `n` (`n` > 0): forwards or
/// back, around the ends; a step of 0 stays, at the last match where there are fewer now.
pub fn find_step(cur: usize, n: usize, step: isize) -> usize {
    (cur.min(n - 1) as isize + step).rem_euclid(n as isize) as usize
}

/// `text` with `repl` in place of each of `ranges` (bytes, in order, as `find_ranges` gives).
pub fn find_replace(text: &str, ranges: &[(usize, usize)], repl: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (a, b) in ranges {
        out.push_str(&text[at..*a]);
        out.push_str(repl);
        at = *b;
    }
    out.push_str(&text[at..]);
    out
}

/// Whether `name` is a PDF or a sound file, shown in a media view.
pub fn is_media(name: &str) -> bool {
    matches!(
        notes_content::kind(name),
        notes_content::Kind::Pdf | notes_content::Kind::Audio
    )
}

/// Whether `p` is a sound file the media view plays.
pub fn is_audio(p: &std::path::Path) -> bool {
    notes_content::kind(&p.to_string_lossy()) == notes_content::Kind::Audio
}

/// `text ^block-id` -> `text`
pub fn strip_block_id(s: &str) -> &str {
    let t = s.trim_end();
    if let Some(i) = t.rfind(" ^") {
        let id = &t[i + 2..];
        if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return &t[..i];
        }
    }
    s
}

/// `line` with its task box ticked or cleared: the box that makes the line a task (as
/// `render` reads it), never a "[ ]" or "[x]" in its text. `None` for a line that is no task.
pub fn toggle_task(line: &str) -> Option<String> {
    let t = task(line)?;
    let len = line[t.at..].chars().next()?.len_utf8();
    Some(format!(
        "{}{}{}",
        &line[..t.at],
        if t.done { " " } else { "x" },
        &line[t.at + len..]
    ))
}

fn indent_of(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

/// End (exclusive) of what folding line `i` hides: a heading folds down to the next heading of
/// the same or a higher level, a list item folds its more deeply indented lines.
pub fn fold_end(lines: &[&str], i: usize) -> usize {
    let Some(l) = lines.get(i) else { return i + 1 };
    if let Some((lvl, _)) = heading(l) {
        let mut fence = Fence::default();
        for (j, x) in lines.iter().enumerate().skip(i + 1) {
            if !fence.take(x) && heading(x).is_some_and(|(n, _)| n <= lvl) {
                return j;
            }
        }
        return lines.len();
    }
    let t = l.trim_start();
    let list = t.starts_with("- ")
        || t.starts_with("* ")
        || t.starts_with("+ ")
        || t.find(". ")
            .is_some_and(|d| d > 0 && d < 4 && t[..d].bytes().all(|b| b.is_ascii_digit()));
    if !list {
        return i + 1;
    }
    let ind = indent_of(l);
    let mut j = i + 1;
    while j < lines.len() && !lines[j].trim().is_empty() && indent_of(lines[j]) > ind {
        j += 1;
    }
    j
}

/// The lines of a note that fold something (`fold_end`): its headings and the list items
/// with more deeply indented lines under them, as "fold all" folds them.
pub fn foldable(lines: &[&str]) -> Vec<usize> {
    let code = fenced(lines);
    (0..lines.len())
        .filter(|&i| !code[i] && fold_end(lines, i) > i + 1)
        .collect()
}

/// Which of `lines` are of a fenced code block (`Fence`): nothing in them is a heading, a
/// tag or a list.
pub fn fenced(lines: &[&str]) -> Vec<bool> {
    let mut fence = Fence::default();
    lines.iter().map(|l| fence.take(l)).collect()
}

/// The folds `folds` of a note one step further (`more`): the deepest level that is still
/// open folded (headings are levels 1 to 6, list items 7 and more by their indent), or the
/// highest level folded opened.
pub fn fold_step(lines: &[&str], folds: &mut Vec<usize>, more: bool) {
    let level = |i: usize| {
        heading(lines[i]).map_or(7 + lines[i].len() - lines[i].trim_start().len(), |(l, _)| l)
    };
    if more {
        let can = foldable(lines);
        if let Some(lv) = can
            .iter()
            .filter(|i| !folds.contains(i))
            .map(|&i| level(i))
            .max()
        {
            let add: Vec<usize> = can
                .into_iter()
                .filter(|i| level(*i) == lv && !folds.contains(i))
                .collect();
            folds.extend(add);
        }
    } else if let Some(lv) = folds
        .iter()
        .filter(|&&i| i < lines.len())
        .map(|&i| level(i))
        .min()
    {
        folds.retain(|&i| i >= lines.len() || level(i) != lv);
    }
}

/// The folds that hide line `line` opened (a link led there).
pub fn unfold_over(lines: &[&str], folds: &mut Vec<usize>, line: usize) {
    folds.retain(|l| !(*l < line && line < fold_end(lines, *l)));
}

/// Lines (start, end) of `#Heading` or `#^block-id` inside a note.
pub fn section(lines: &[&str], frag: &str) -> Option<(usize, usize)> {
    if let Some(id) = frag.strip_prefix('^') {
        let lone = format!("^{id}");
        let i = lines
            .iter()
            .position(|l| l.trim_end().ends_with(&format!(" ^{id}")) || l.trim() == lone)?;
        // a lone ^id line refers to the block above it
        if lines[i].trim() == lone && i > 0 {
            let mut s = i - 1;
            while s > 0 && !lines[s - 1].trim().is_empty() {
                s -= 1;
            }
            return Some((s, i));
        }
        return Some((i, i + 1));
    }
    let want = frag.trim().to_lowercase();
    let code = fenced(lines);
    let i = lines
        .iter()
        .enumerate()
        .position(|(i, l)| !code[i] && heading(l).is_some_and(|(_, h)| h.to_lowercase() == want))?;
    Some((i, fold_end(lines, i)))
}

/// Footnote number by order of first reference; inline `^[..]` notes count as "^1", "^2", ...
pub fn footnote_num(lines: &[&str], id: &str) -> usize {
    let mut seen: Vec<String> = vec![];
    let mut inline_n = 0;
    for l in lines {
        if l.trim_start().starts_with("[^") && l.contains("]:") {
            continue;
        }
        let mut rest = *l;
        while let Some(i) = rest.find(['[', '^']) {
            let r = &rest[i..];
            if let Some(x) = r.strip_prefix("[^") {
                if let Some(e) = x.find(']') {
                    let k = x[..e].to_string();
                    if !seen.contains(&k) {
                        seen.push(k);
                    }
                    rest = &x[e..];
                    continue;
                }
            } else if let Some(x) = r.strip_prefix("^[")
                && let Some(e) = x.find(']')
            {
                inline_n += 1;
                seen.push(format!("^{inline_n}"));
                rest = &x[e..];
                continue;
            }
            rest = &r[1..];
        }
    }
    seen.iter().position(|s| s == id).map_or(0, |p| p + 1)
}

/// The text of the footnote `[^id]: text`, if `lines` define it.
pub fn footnote_def<'a>(lines: &[&'a str], id: &str) -> Option<&'a str> {
    let pre = format!("[^{id}]:");
    lines
        .iter()
        .find_map(|l| l.trim_start().strip_prefix(pre.as_str()).map(str::trim))
}

/// Position of the inline footnote `^[txt]` among all inline footnotes (1-based).
pub fn inline_note_index(lines: &[&str], txt: &str) -> usize {
    let mut k = 0;
    for l in lines {
        let mut rest = *l;
        while let Some(i) = rest.find("^[") {
            let x = &rest[i + 2..];
            let Some(e) = x.find(']') else { break };
            k += 1;
            if &x[..e] == txt {
                return k;
            }
            rest = &x[e..];
        }
    }
    0
}

/// A piece of one line of inline Markdown, as the views draw it.
pub enum Span<'a> {
    Text(&'a str),
    Bold(&'a str),
    Italic(&'a str),
    Code(&'a str),
    Strike(&'a str),
    Mark(&'a str),
    Wiki(String, String),
    Url(&'a str, &'a str),
    Tag(&'a str),
    Math(&'a str),
    /// `[^id]` (id) or `^[text]` (text, marked with a leading '\u{1}')
    Foot(String),
}

/// The inline pieces of `s`: emphasis, code, links, tags, math, footnotes and plain text.
pub fn spans<'a>(s: &'a str) -> Vec<Span<'a>> {
    let mut out = vec![];
    let (mut start, mut i) = (0, 0);
    let push_text = |out: &mut Vec<Span<'a>>, a: usize, z: usize| {
        if z > a {
            out.push(Span::Text(&s[a..z]));
        }
    };
    while i < s.len() {
        let r = &s[i..];
        let mut took: Option<(Span, usize)> = None;
        let wr = r.strip_prefix('!').unwrap_or(r);
        let bang = r.len() - wr.len();
        if wr.starts_with("[[") {
            if let Some(e) = wr.find("]]") {
                let inner = &wr[2..e];
                let (t, l) = wiki_parts(inner);
                took = Some((Span::Wiki(t, l), e + 2 + bang));
            }
        } else if let Some(x) = r.strip_prefix("%%") {
            // %%comment%% is only visible while editing
            if let Some(e) = x.find("%%") {
                took = Some((Span::Text(""), e + 4));
            }
        } else if let Some(x) = r.strip_prefix("[^") {
            if let Some(e) = x.find(']').filter(|e| *e > 0 && !x[..*e].contains(' ')) {
                took = Some((Span::Foot(x[..e].to_string()), e + 3));
            }
        } else if let Some(x) = r.strip_prefix("^[") {
            if let Some(e) = x.find(']') {
                took = Some((Span::Foot(format!("\u{1}{}", &x[..e])), e + 3));
            }
        } else if r.starts_with('$') && !r.starts_with("$$") {
            if let Some(e) = r[1..].find('$') {
                let inner = &r[1..1 + e];
                if !inner.is_empty() && !inner.starts_with(' ') && !inner.ends_with(' ') {
                    took = Some((Span::Math(inner), e + 2));
                }
            }
        } else if r.starts_with("**") || r.starts_with("__") {
            if let Some(e) = r[2..].find(&r[..2]) {
                took = Some((Span::Bold(&r[2..2 + e]), e + 4));
            }
        } else if r.starts_with("~~") || r.starts_with("==") {
            if let Some(e) = r[2..].find(&r[..2]) {
                let inner = &r[2..2 + e];
                took = Some((
                    if r.starts_with('~') {
                        Span::Strike(inner)
                    } else {
                        Span::Mark(inner)
                    },
                    e + 4,
                ));
            }
        } else if r.starts_with('*')
            || (r.starts_with('_') && (i == 0 || s.as_bytes()[i - 1] == b' '))
        {
            if let Some(e) = r[1..].find(&r[..1])
                && e > 0
            {
                took = Some((Span::Italic(&r[1..1 + e]), e + 2));
            }
        } else if r.starts_with('`') {
            // as `inline_links` reads it: code ends at the next run of as many backticks
            let run = |t: &str| t.bytes().take_while(|c| *c == b'`').count();
            let n = run(r);
            let mut j = n;
            while let Some(d) = r[j..].find('`') {
                j += d;
                let m = run(&r[j..]);
                if m == n {
                    // (one blank at each end sets a backtick apart from the fence)
                    let code = &r[n..j];
                    let inner = code
                        .strip_prefix(' ')
                        .and_then(|c| c.strip_suffix(' '))
                        .filter(|c| !c.trim().is_empty())
                        .unwrap_or(code);
                    took = Some((Span::Code(inner), j + m));
                    break;
                }
                j += m;
            }
        } else if wr.starts_with('[') {
            if let Some(m) = wr.find("](")
                && let Some(e) = wr[m..].find(')')
            {
                took = Some((Span::Url(&wr[1..m], &wr[m + 2..m + e]), m + e + 1 + bang));
            }
        } else if r.starts_with('#') && (i == 0 || s.as_bytes()[i - 1].is_ascii_whitespace()) {
            let len: usize = r[1..]
                .chars()
                .take_while(|c| is_tag_char(*c))
                .map(char::len_utf8)
                .sum();
            if len > 0 {
                took = Some((Span::Tag(&r[..1 + len]), 1 + len));
            }
        }
        if let Some((sp, n)) = took {
            push_text(&mut out, start, i);
            out.push(sp);
            i += n;
            start = i;
        } else {
            i += r.chars().next().map_or(1, char::len_utf8);
        }
    }
    push_text(&mut out, start, s.len());
    out
}

/// `![[target|300]]` or `![alt](path)` on a line of its own: the target and the width.
pub fn embed(t: &str) -> Option<(String, Option<f32>)> {
    let t = t.trim();
    if let Some(inner) = t.strip_prefix("![[").and_then(|r| r.strip_suffix("]]")) {
        let (target, w) = link_split(inner);
        return Some((target.to_string(), w.and_then(|w| w.trim().parse().ok())));
    }
    let inner = t.strip_prefix("![")?.strip_suffix(')')?;
    let (_, path) = inner.split_once("](")?;
    Some((crate::paths::pct_decode_path(path), None))
}

/// Nesting level of a line: a tab or four spaces per level (two spaces count as one, too).
pub fn list_level(line: &str) -> usize {
    let cols: usize = line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum();
    cols.div_ceil(4)
        .max(if cols > 0 { 1 } else { 0 })
        .min(cols.div_ceil(2))
}

/// Slides of a note: the body split at `---` lines (outside code blocks).
pub fn slides_of(text: &str) -> Vec<String> {
    let body = crate::props::parse(text).map_or(0, |(_, s)| s);
    let mut out = vec![String::new()];
    let mut fence = Fence::default();
    for l in text.split('\n').skip(body) {
        if !fence.take(l) && l.trim() == "---" {
            out.push(String::new());
        } else {
            let s = out.last_mut().unwrap();
            s.push_str(l);
            s.push('\n');
        }
    }
    out.retain(|s| !s.trim().is_empty());
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// What an editor of the source shows marked (`source_marks`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// a heading of this level (the whole line)
    Heading(usize),
    /// a wiki link or an embed, brackets and all
    Link,
    /// inline code, a code block, the front matter
    Code,
    Tag,
}

/// The marks of the lines `rows` of `text` for an editor of the source: (line, first char,
/// char after the last, mark). Code blocks and the front matter are marked whole and nothing
/// inside them; the lines above `rows` are only looked at for where these begin and end.
pub fn source_marks(text: &str, rows: std::ops::Range<usize>) -> Vec<(usize, usize, usize, Mark)> {
    let mut out = vec![];
    let (mut fence, mut front) = (Fence::default(), text.starts_with("---\n") || text == "---");
    for (i, line) in text.split('\n').enumerate().take(rows.end) {
        let n = line.chars().count();
        let code = front || fence.take(line);
        if i > 0 && front && line.trim_end() == "---" {
            front = false;
        }
        if i < rows.start || n == 0 {
            continue;
        }
        if code {
            out.push((i, 0, n, Mark::Code));
        } else if let Some((lvl, _)) = heading(line) {
            out.push((i, 0, n, Mark::Heading(lvl)));
        } else {
            out.extend(inline_marks(line).into_iter().map(|(a, b, m)| (i, a, b, m)));
        }
    }
    out
}

/// The links, code and tags of one line, as `spans` finds them, in chars.
fn inline_marks(s: &str) -> Vec<(usize, usize, Mark)> {
    let mut out = vec![];
    let (mut i, mut ci) = (0, 0);
    let chars = |a: usize, b: usize| s[a..b].chars().count();
    while i < s.len() {
        let r = &s[i..];
        let wr = r.strip_prefix('!').unwrap_or(r);
        let took = if wr.starts_with("[[") {
            wr.find("]]")
                .map(|e| (e + 2 + r.len() - wr.len(), Mark::Link))
        } else if let Some(x) = r.strip_prefix('`') {
            x.find('`').map(|e| (e + 2, Mark::Code))
        } else if r.starts_with('#') && (i == 0 || s.as_bytes()[i - 1].is_ascii_whitespace()) {
            let len: usize = r[1..]
                .chars()
                .take_while(|c| is_tag_char(*c))
                .map(char::len_utf8)
                .sum();
            (len > 0).then_some((1 + len, Mark::Tag))
        } else {
            None
        };
        match took {
            Some((n, m)) => {
                let w = chars(i, i + n);
                out.push((ci, ci + w, m));
                (i, ci) = (i + n, ci + w);
            }
            None => {
                i += r.chars().next().map_or(1, char::len_utf8);
                ci += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Eol, line_ending, unify};
    use std::borrow::Cow;

    /// The style is the one of most line breaks, of the first on a tie, none without a
    /// break; `\r` before a `\n` (also several) makes a `\r\n`, a `\r` elsewhere is no break.
    #[test]
    fn the_line_ending_style_is_the_majority() {
        let cases: [(&str, Option<Eol>); 10] = [
            ("", None),
            ("one line", None),
            ("old\rmac\r", None),
            ("a\nb\n", Some(Eol::Lf)),
            ("a\r\nb\r\n", Some(Eol::Crlf)),
            ("a\r\nb\r\nc\nd", Some(Eol::Crlf)),
            ("a\nb\nc\r\nd", Some(Eol::Lf)),
            ("a\r\nb\nc", Some(Eol::Crlf)),
            ("a\nb\r\nc", Some(Eol::Lf)),
            ("a\r\r\nb\r\r\n", Some(Eol::Crlf)),
        ];
        for (t, eol) in cases {
            assert_eq!(line_ending(t), eol, "{t:?}");
        }
    }

    /// Every break in the one style, each `\r` right before a `\n` with it; a lone `\r`
    /// stays; a text already in that style is not copied.
    #[test]
    fn unify_puts_every_break_in_one_style() {
        assert_eq!(unify("a\r\nb\nc\r\r\nd\re", Eol::Lf), "a\nb\nc\nd\re");
        assert_eq!(
            unify("a\r\nb\nc\r\r\nd\re\n", Eol::Crlf),
            "a\r\nb\r\nc\r\nd\re\r\n"
        );
        for (t, eol) in [
            ("a\nb\n", Eol::Lf),
            ("a\r\nb", Eol::Crlf),
            ("x\ry", Eol::Lf),
            ("x\ry", Eol::Crlf),
            ("", Eol::Crlf),
        ] {
            assert!(matches!(unify(t, eol), Cow::Borrowed(b) if b == t), "{t:?}");
        }
        // back and forth: a text in one style comes back byte for byte
        for t in ["a\r\nb\r\n", "\r\n\r\n", "ä\r\n😀"] {
            assert_eq!(unify(&unify(t, Eol::Lf), Eol::Crlf), t);
        }
    }

    /// What folds, a fold one step further and back, and a link opening the folds over it.
    #[test]
    fn folds_step_and_open() {
        let lines: Vec<&str> = "# A\n\n- one\n  - deep\n## B\ntext\n# C\nc"
            .split('\n')
            .collect();
        assert_eq!(foldable(&lines), [0, 2, 4, 6]);
        let mut f = vec![];
        fold_step(&lines, &mut f, true);
        assert_eq!(f, [2], "the deepest level first: the list item");
        fold_step(&lines, &mut f, true);
        assert_eq!(f, [2, 4]);
        fold_step(&lines, &mut f, false);
        assert_eq!(f, [2], "the highest level folded opens");
        let mut f = vec![0, 4, 6];
        unfold_over(&lines, &mut f, 5);
        assert_eq!(f, [6], "the heading and the subheading over line 5 open");
    }

    use super::*;

    /// Headings whole, links, code and tags where they are; nothing inside code blocks and
    /// the front matter, also where only the end of one is shown.
    #[test]
    fn source_marks_for_the_editor() {
        let text = "---\ntags: [a]\n---\n# Title\nsee [[Ä]] and `x` #tag\n```\n# not\n```\nend";
        let all = source_marks(text, 0..100);
        assert_eq!(
            &all[..4],
            [
                (0, 0, 3, Mark::Code),
                (1, 0, 9, Mark::Code),
                (2, 0, 3, Mark::Code),
                (3, 0, 7, Mark::Heading(1))
            ]
        );
        assert_eq!(
            &all[4..7],
            [
                (4, 4, 9, Mark::Link),
                (4, 14, 17, Mark::Code),
                (4, 18, 22, Mark::Tag)
            ]
        );
        assert_eq!(
            &all[7..],
            [
                (5, 0, 3, Mark::Code),
                (6, 0, 5, Mark::Code),
                (7, 0, 3, Mark::Code)
            ]
        );
        assert_eq!(
            source_marks(text, 6..7),
            [(6, 0, 5, Mark::Code)],
            "inside a code block that began above"
        );
        assert_eq!(
            source_marks("a ![[pic.png]]", 0..1),
            [(0, 2, 14, Mark::Link)]
        );
    }
    /// FIXES 13: matches are found in the text as it is written, whatever lower case does to it.
    #[test]
    fn find_in_text_that_changes_length_in_lower_case() {
        let t = "İstanbul Budget, ΟΔΟΣ";
        let r = find_ranges(t, "budget");
        assert_eq!(r.len(), 1);
        assert_eq!(&t[r[0].0..r[0].1], "Budget");
        let r = find_ranges(t, "i");
        assert_eq!(&t[r[0].0..r[0].1], "İ");
        assert_eq!(find_ranges(t, "οδος").len(), 1);
        assert_eq!(
            retarget("a [[x [[Old#h|l]] [[Old\\|l]] [[Other]] [[", &|t| (t
                == "Old")
                .then(|| "New/Name".into()))
            .unwrap(),
            "a [[x [[New/Name#h|l]] [[New/Name\\|l]] [[Other]] [["
        );
    }
    fn cells(line: &str) -> Vec<String> {
        table_cells(line)
    }

    #[test]
    fn a_pipe_in_yaml_or_display_math_does_not_start_a_table() {
        let text = "---\ncaption: |\n  | [[Book|caption]]\n---\n$$\n| [[Book|formula]]\n$$\n| [[Book|split cells]] |";
        assert_eq!(
            wikilinks(text),
            [
                ("Book".into(), "caption".into()),
                ("Book".into(), "formula".into())
            ]
        );
        assert_eq!(
            retarget(text, &|t| (t == "Book").then(|| "Novel".into())),
            Some(text.replacen("Book", "Novel", 2))
        );
    }

    /// A row of a table is split where a `|` stands that no backslash escapes; the backslash
    /// of an escaped one is taken away and every other one stays.
    #[test]
    fn the_cells_of_a_table_row() {
        // as before: blanks around a cell are none of it, the `|` at the end is optional
        assert_eq!(cells("| A | B |"), ["A", "B"]);
        assert_eq!(cells("  |A|B  "), ["A", "B"]);
        assert_eq!(cells("| A | B"), ["A", "B"]);
        assert_eq!(
            cells("| a | `x` **b** | [t](u) |"),
            ["a", "`x` **b**", "[t](u)"]
        );
        assert_eq!(cells("| é | 日本 | ü\\|ö |"), ["é", "日本", "ü|ö"]);
        // empty cells count where they are written, at the edges too
        assert_eq!(cells("| a |  | c |"), ["a", "", "c"]);
        assert_eq!(cells("|  | b |"), ["", "b"]);
        assert_eq!(cells("| a | |"), ["a", ""]);
        assert_eq!(cells("|| b |"), ["", "b"]);
        assert_eq!(cells("| a ||"), ["a", ""]);
        assert_eq!(cells("| a || c"), ["a", "", "c"]);
        assert_eq!(
            (cells("|"), cells("||"), cells("|||"), cells("| ")),
            (
                vec![String::new()],
                vec![String::new()],
                vec![String::new(); 2],
                vec![String::new()]
            )
        );
        // an escaped pipe is a pipe of the cell: in text, in code, in a link, at the edges
        assert_eq!(cells("| a \\| b | c |"), ["a | b", "c"]);
        assert_eq!(cells("| `a\\|b` | c |"), ["`a|b`", "c"]);
        assert_eq!(
            cells("| one | [[Book\\|Read this]] |"),
            ["one", "[[Book|Read this]]"]
        );
        assert_eq!(cells("| ![[Pic.png\\|100]] |"), ["![[Pic.png|100]]"]);
        assert_eq!(cells("|\\| a | b \\|"), ["| a", "b |"]);
        assert_eq!(cells("| a | b \\| |"), ["a", "b |"]);
        assert_eq!(cells("\\|"), ["|"]);
        // backslashes in pairs: an even number before a pipe escapes nothing, an odd number does
        assert_eq!(cells("| C:\\\\| x |"), ["C:\\\\", "x"]);
        assert_eq!(cells("| C:\\\\ | x |"), ["C:\\\\", "x"]);
        assert_eq!(cells("| a\\\\\\| b | c |"), ["a\\\\| b", "c"]);
        assert_eq!(cells("| a\\\\\\\\| b |"), ["a\\\\\\\\", "b"]);
        assert_eq!(cells("| a | b\\\\|"), ["a", "b\\\\"]);
        assert_eq!(cells("| a | b\\\\\\|"), ["a", "b\\\\|"]);
        // a backslash before anything else is one, as in a paragraph: also the last of the row
        assert_eq!(
            cells("| C:\\dir | \\*x\\* | \\ | end\\"),
            ["C:\\dir", "\\*x\\*", "\\", "end\\"]
        );
        assert_eq!(cells("| C:\\ | x |"), ["C:\\", "x"]);
        // an unescaped pipe splits wherever it stands, as it did: in code and in a link
        assert_eq!(
            cells("| `a|b` | [[Book|Read]] |"),
            ["`a", "b`", "[[Book", "Read]]"]
        );
    }

    /// The rows of a table: the lines on that begin with `|`, without the rule of dashes.
    #[test]
    fn the_rows_of_a_table() {
        let lines = [
            "| A | B |",
            "|---|:-:|",
            "  | 1 | 2\\|3 |",
            "| - | x |",
            "| --- | --- |",
            "end | no row",
        ];
        let (rows, n) = table_rows(&lines);
        assert_eq!(n, 5);
        assert_eq!(rows, [vec!["A", "B"], vec!["1", "2|3"], vec!["-", "x"]]);
        // a rule needs every cell of it to be one: an empty cell or an escaped pipe is none
        assert_eq!(
            table_rows(&["| --- |  |", "| -\\|- |", "| : | - |"]).0,
            [vec!["---", ""], vec!["-|-"]]
        );
        assert_eq!(table_rows(&["text", "| a |"]), (vec![], 0));
    }

    /// Code between more backticks than one holds single ones, and no link: for the reading
    /// views (`spans`) as for the index (`links`). A picture embedded with a Markdown link is
    /// named as a link names it, every `%XX` the byte it stands for.
    #[test]
    fn code_spans_and_embeds_read_as_links_do() {
        let text = "a `` `[[x]]` `` b [[y]]";
        assert!(
            matches!(
                spans(text).as_slice(),
                [
                    Span::Text("a "),
                    Span::Code("`[[x]]`"),
                    Span::Text(" b "),
                    Span::Wiki(..)
                ]
            ),
            "{:?}",
            wiki(text)
        );
        assert_eq!(wiki(text), [("y".to_string(), "y".to_string())]);
        assert_eq!(
            links(text)
                .iter()
                .map(|l| l.inner.to_string())
                .collect::<Vec<_>>(),
            ["y"]
        );
        // (backticks no run of as many closes are text)
        assert_eq!(wiki("`` open [[z]]"), [("z".to_string(), "z".to_string())]);
        assert_eq!(
            embed("![a](B%C3%A4r%20x.png)"),
            Some(("Bär x.png".to_string(), None))
        );
    }

    /// The links the reading views make of `text` (`spans`): target and label of each.
    fn wiki(text: &str) -> Vec<(String, String)> {
        let links = spans(text).into_iter().filter_map(|s| match s {
            Span::Wiki(t, l) => Some((t, l)),
            _ => None,
        });
        links.collect()
    }

    /// The target of each link the reading views make of a table row (the links of each
    /// cell of `table_cells`), the `#section` cut off as the index cuts it.
    fn shown(row: &str) -> Vec<String> {
        table_cells(row)
            .iter()
            .flat_map(|c| wiki(c))
            .map(|(t, _)| t.split('#').next().unwrap().trim().to_string())
            .collect()
    }

    /// A link with a label in a table (`[[Book\|Read this]]`) is one cell and one link, to
    /// the target the index counts and a rename rewrites; the escaped spelling stays.
    #[test]
    fn a_link_with_a_label_in_a_table_is_one_link_to_the_target_indexed() {
        let row = "| one | [[Book\\|Read this]] |";
        assert_eq!(table_cells(row), ["one", "[[Book|Read this]]"]);
        assert_eq!(
            wiki(&table_cells(row)[1]),
            [("Book".to_string(), "Read this".to_string())]
        );
        assert_eq!(
            wikilinks(row),
            [("Book".to_string(), "Read this".to_string())]
        );
        assert_eq!(
            retarget(row, &|t| (t == "Book").then(|| "Shelf/Novel".into())).unwrap(),
            "| one | [[Shelf/Novel\\|Read this]] |"
        );
        // shown and indexed alike, whatever stands around the escaped pipe
        for (row, target) in [
            ("| [[Book\\|Read this]] |", "Book"),
            ("| [[Book#Intro\\|Read]] | [[Other\\|x]] |", "Book"),
            ("| ![[Pic.png\\|100]] |", "Pic.png"),
            ("| [[Dir/Old\\|a \\| b]] |", "Dir/Old"),
            ("| [[Book]] |", "Book"),
            ("| [[Book#h]] |", "Book"),
            // a name that ends in backslashes: each pair is of the name, the odd one escapes
            ("| [[Odd\\\\\\|x]] |", "Odd\\\\"),
        ] {
            let indexed: Vec<String> = wikilinks(row).into_iter().map(|(t, _)| t).collect();
            assert_eq!(shown(row), indexed, "{row}");
            assert_eq!(indexed[0], target, "{row}");
            // a rename writes the new name where the old one stood, and nothing else
            let renamed = retarget(row, &|t| (t == target).then(|| "New".into())).unwrap();
            assert_eq!(renamed, row.replacen(target, "New", 1), "{row}");
            assert_eq!(shown(&renamed)[0], "New", "{row}");
        }
        // the labels, as shown
        assert_eq!(
            wiki(&table_cells("| [[Dir/Old\\|a \\| b]] |")[0]),
            [("Dir/Old".to_string(), "a | b".to_string())]
        );
        assert_eq!(
            wiki(&table_cells("| [[Book#Intro\\|Read]] |")[0]),
            [("Book#Intro".to_string(), "Read".to_string())]
        );
    }

    fn link(target: &str, label: &str) -> (String, String) {
        (target.to_string(), label.to_string())
    }

    fn to_new(target: &str) -> Option<String> {
        (target == "Book").then(|| "New".into())
    }

    /// The links the reading views make of `text`, a row of a table cell by cell
    /// (`table_cells`) and any other line as it is written: target (the `#section` cut off
    /// as the index cuts it) and label of each.
    fn drawn(text: &str) -> Vec<(String, String)> {
        let cells = text.lines().flat_map(|l| {
            if l.trim_start().starts_with('|') {
                table_cells(l)
            } else {
                vec![l.to_string()]
            }
        });
        cells
            .flat_map(|c| wiki(&c))
            .map(|(t, l)| (t.split('#').next().unwrap().trim().to_string(), l))
            .collect()
    }

    /// The links of a table row are the ones of its cells, as they are shown: what stands
    /// in another cell is no code around a link, and what a `|` cuts in two is no link.
    #[test]
    fn a_link_of_a_table_is_read_in_the_cell_it_is_shown_in() {
        // a backtick in the cell before and one in the cell after: text there, a link here
        let row = r"| a ` | [[Book\|Read this]] | ` z |";
        assert_eq!(table_cells(row), ["a `", "[[Book|Read this]]", "` z"]);
        assert_eq!(
            (drawn(row), wikilinks(row)),
            (
                vec![link("Book", "Read this")],
                vec![link("Book", "Read this")]
            )
        );
        assert_eq!(
            retarget(row, &to_new).as_deref(),
            Some(r"| a ` | [[New\|Read this]] | ` z |")
        );
        assert_eq!(
            link_lines(&format!("p\n{row}\nq"), &|t, _| t == "Book"),
            [row]
        );
        // a link written across the `|` between two cells: text in both, renamed in none
        let row = "| one | [[Book|Read this]] |";
        assert_eq!(table_cells(row), ["one", "[[Book", "Read this]]"]);
        assert!(
            drawn(row).is_empty()
                && wikilinks(row).is_empty()
                && embeds(row).is_empty()
                && link_lines(row, &|_, _| true).is_empty()
        );
        assert_eq!(retarget(row, &to_new), None);

        // (the row, its links as shown and counted, the row after `Book` is renamed)
        type Row<'a> = (&'a str, &'a [(&'a str, &'a str)], Option<&'a str>);
        let rows: &[Row] = &[
            // an even number of backslashes escapes nothing: the cell ends there, no link is left
            (r"| [[Book\\|x]] |", &[], None),
            (r"| [[Book\\\\|x]] | y |", &[], None),
            // an odd number: the last escapes the pipe, the pairs before it are of the name
            (
                r"| [[Book\|x]] |",
                &[("Book", "x")],
                Some(r"| [[New\|x]] |"),
            ),
            (
                r"| [[Odd\\\|x]] | [[Book\|y]] |",
                &[(r"Odd\\", "x"), ("Book", "y")],
                Some(r"| [[Odd\\\|x]] | [[New\|y]] |"),
            ),
            // labels with pipes of their own; more than one link in a row, and in a cell
            (
                r"| [[Book\|a \| b \| c]] | [[Other\|x \| y]] [[Book#h\|\|]] |",
                &[("Book", "a | b | c"), ("Other", "x | y"), ("Book", "|")],
                Some(r"| [[New\|a \| b \| c]] | [[Other\|x \| y]] [[New#h\|\|]] |"),
            ),
            // escaped pipes before a link move where it is written, and nothing of what is
            (
                r"  | é \| ü \| 日本 | \|[[Book]]\| | ![[Book\|100]] |",
                &[("Book", "Book"), ("Book", "100")],
                Some(r"  | é \| ü \| 日本 | \|[[New]]\| | ![[New\|100]] |"),
            ),
            (
                r"| C:\\| \\\| [[Book\|\\]] | [[Book]]",
                &[("Book", r"\\"), ("Book", "Book")],
                Some(r"| C:\\| \\\| [[New\|\\]] | [[New]]"),
            ),
            // code is code in its cell only
            (
                r"| `[[Book]]` | [[Book]] |",
                &[("Book", "Book")],
                Some(r"| `[[Book]]` | [[New]] |"),
            ),
            (
                r"| `a | [[Book]] | b` |",
                &[("Book", "Book")],
                Some(r"| `a | [[New]] | b` |"),
            ),
            (
                r"| `` | [[Book]] | `` |",
                &[("Book", "Book")],
                Some(r"| `` | [[New]] | `` |"),
            ),
            (
                r"| `a\|b` [[Book]] `c \| [[Book]]` |",
                &[("Book", "Book")],
                Some(r"| `a\|b` [[New]] `c \| [[Book]]` |"),
            ),
            (r"| `[[Book\|x]]` | `[[Book` | `]]` |", &[], None),
        ];
        for (row, links, renamed) in rows {
            let links: Vec<(String, String)> = links.iter().map(|(t, l)| link(t, l)).collect();
            assert_eq!(drawn(row), links, "shown: {row}");
            assert_eq!(wikilinks(row), links, "counted: {row}");
            assert_eq!(
                retarget(row, &to_new).as_deref(),
                *renamed,
                "renamed: {row}"
            );
            // in a note, among other lines: the same links, the same bytes around them
            let note = format!("# Head\n{row}\n\ntext\n");
            assert_eq!(wikilinks(&note), links, "{row}");
            assert_eq!(
                retarget(&note, &to_new),
                renamed.map(|r| format!("# Head\n{r}\n\ntext\n")),
                "{row}"
            );
            // and what a rename wrote is shown as the link to the new name
            if let Some(renamed) = renamed {
                assert_eq!(drawn(renamed), wikilinks(renamed), "{row}");
                assert_eq!(
                    drawn(renamed).iter().filter(|(t, _)| t == "New").count(),
                    links.iter().filter(|(t, _)| t == "Book").count(),
                    "{row}"
                );
            }
        }
        assert_eq!(
            embeds(r"| ` | ![[Book\|100]] | ` | \![[Other]] | `![[Book]]` |"),
            ["Book"]
        );
    }

    /// A row of a table is no line of the paragraphs around it: code left open in one is
    /// closed by nothing of the other. Outside a table code goes on over the lines of its
    /// paragraph as it did, and a row in a fenced block is code.
    #[test]
    fn a_table_row_is_no_part_of_the_paragraphs_around_it() {
        // the line below a row begins a paragraph of its own
        let text = "| x ` | y |\nsee [[Book|after]] ` tick";
        assert_eq!(
            (drawn(text), wikilinks(text)),
            (vec![link("Book", "after")], vec![link("Book", "after")])
        );
        assert_eq!(
            retarget(text, &to_new).as_deref(),
            Some("| x ` | y |\nsee [[New|after]] ` tick")
        );
        // and the paragraph above one ends where the row begins
        let text = "open ` tick\n| [[Book]] ` |\n| ` | [[Book\\|next row]] |";
        assert_eq!(
            (drawn(text), wikilinks(text)),
            (
                vec![link("Book", "Book"), link("Book", "next row")],
                vec![link("Book", "Book"), link("Book", "next row")]
            )
        );
        assert_eq!(
            retarget(text, &to_new).as_deref(),
            Some("open ` tick\n| [[New]] ` |\n| ` | [[New\\|next row]] |")
        );
        // outside a table: code over the lines of a paragraph, one or more backticks
        let text = "a `code\n[[Book]] still` b [[Other]]\n\n``\n[[Book]] `\n`` [[Book|real]]\n";
        assert_eq!(
            wikilinks(text),
            [link("Other", "Other"), link("Book", "real")]
        );
        assert_eq!(
            retarget(text, &to_new).as_deref(),
            Some("a `code\n[[Book]] still` b [[Other]]\n\n``\n[[Book]] `\n`` [[New|real]]\n")
        );
        // rows in a fenced block are code, whatever they hold; the rows after it are a table
        let text = "```\n| [[Book\\|x]] |\n| ` | [[Book]] |\n```\n| [[Book\\|y]] | ` |\n~~~~\n| [[Book]] |\n~~~\n| [[Book]] |\n~~~~\n| [[Other\\|z]] |\n```md\n| [[Book]] |";
        assert_eq!(wikilinks(text), [link("Book", "y"), link("Other", "z")]);
        assert_eq!(
            retarget(text, &to_new),
            Some(text.replace("[[Book\\|y]]", "[[New\\|y]]"))
        );
        assert_eq!(
            link_lines(text, &|t, _| t == "Book"),
            ["| [[Book\\|y]] | ` |"]
        );
    }

    /// Outside a table a link is read as it was, and the spelling of a table (`\|`) means
    /// the same there: what a link opens is what the index counts.
    #[test]
    fn a_link_reads_alike_where_it_is_shown_and_where_it_is_counted() {
        let target = |text: &str| -> (String, String) { wiki(text).remove(0) };
        assert_eq!(
            target("[[Book|Read this]]"),
            ("Book".into(), "Read this".into())
        );
        assert_eq!(target("[[Book]]"), ("Book".into(), "Book".into()));
        assert_eq!(
            target("[[Book#Intro]]"),
            ("Book#Intro".into(), "Book > Intro".into())
        );
        assert_eq!(
            target("[[Book#Intro|Read]]"),
            ("Book#Intro".into(), "Read".into())
        );
        assert_eq!(target("[[Book|a|b]]"), ("Book".into(), "a|b".into()));
        assert_eq!(target("![[Pic.png|200]]"), ("Pic.png".into(), "200".into()));
        assert_eq!(
            target("[[Book\\|Read this]]"),
            ("Book".into(), "Read this".into())
        );
        assert_eq!(
            target("[[Book#Intro\\|Read]]"),
            ("Book#Intro".into(), "Read".into())
        );
        // two backslashes are two of the name: no pipe is escaped
        assert_eq!(target("[[Odd\\\\|x]]"), ("Odd\\\\".into(), "x".into()));
        for text in [
            "[[Book|Read this]]",
            "[[Book\\|Read this]]",
            "[[Book#Intro\\|Read]]",
            "[[Odd\\\\|x]]",
            "[[Odd\\\\\\|x]]",
            "[[C:\\dir|x]]",
            "[[a\\b]]",
        ] {
            assert_eq!(
                target(text).0.split('#').next().unwrap(),
                wikilinks(text)[0].0,
                "{text}"
            );
        }
        // an embed on a line of its own, its width behind either spelling
        assert_eq!(
            embed("![[Pic.png|200]]"),
            Some(("Pic.png".into(), Some(200.0)))
        );
        assert_eq!(
            embed("![[Pic.png\\|200]]"),
            Some(("Pic.png".into(), Some(200.0)))
        );
        assert_eq!(embed("![[Note#Part]]"), Some(("Note#Part".into(), None)));
        assert_eq!(
            embeds("![[Pic.png\\|200]]\n| ![[Cell.png\\|100]] |"),
            ["Pic.png", "Cell.png"]
        );
    }

    #[test]
    fn parsing() {
        assert_eq!(
            wikilinks("see [[A|x]] and ![[B#h]]"),
            vec![("A".into(), "x".into()), ("B".into(), "B#h".into())]
        );
        // what is shown as code is no link: fences, code spans of any length; a lone or escaped backtick opens none
        let code = "`[[A]]` ``[[B|` x]]`` [[C\\|l]] ` [[D#h]]\n```\n[[E]]\n```\n\\`[[F]]\\` ![[G]]";
        assert_eq!(
            wikilinks(code)
                .into_iter()
                .map(|(t, _)| t)
                .collect::<Vec<_>>(),
            ["C", "D", "F", "G"]
        );
        assert_eq!(
            retarget(code, &|t| Some(t.to_lowercase())).unwrap(),
            "`[[A]]` ``[[B|` x]]`` [[c\\|l]] ` [[d#h]]\n```\n[[E]]\n```\n\\`[[f]]\\` ![[g]]"
        );
        // fences close only with their own sign, at least as long, alone on the line; a span runs over a line break
        let nested = "````md\n```\n[[A]]\n```\n[[B]]\n````\n[[C]]\n~~~\n[[D]]\n```\n~~\n~~~ x\n~~~~\n[[E]] `one\n[[F]]` [[G]]\n\n` lone\n- [[H]] `\n```rust `x` [[I]]\n";
        assert_eq!(
            wikilinks(nested)
                .into_iter()
                .map(|(t, _)| t)
                .collect::<Vec<_>>(),
            ["C", "E", "G", "H", "I"]
        );
        assert_eq!(
            link_lines(
                "[[A]] [[A]]\n`[[A]]`\n```\n[[A]]\n```\nlast [[A|x]]",
                &|t, _| t == "A"
            ),
            ["[[A]] [[A]]", "last [[A|x]]"]
        );
        assert_eq!(tags_in("#one two #t-2 #123 a#b"), vec!["#one", "#t-2"]);
        assert_eq!(heading("## Hi"), Some((2, "Hi")));
        assert_eq!(heading("#tag"), None);
        assert!(fuzzy("wlc", "Welcome").is_some() && fuzzy("zz", "Welcome").is_none());
        let l = ["# H", "a", "b", "", "```", "x", "", "```", "c"];
        assert_eq!(blocks(&l), vec![(0, 1), (1, 2), (2, 3), (4, 8), (8, 9)]);
        assert_eq!(
            embed("![[pic.png|200]]"),
            Some(("pic.png".into(), Some(200.0)))
        );
    }
    #[test]
    fn sections_and_folds() {
        let l = [
            "# A",
            "x",
            "## B",
            "- item",
            "  - child",
            "- next ^blk",
            "# C",
            "$$",
            "x^2",
            "$$",
        ];
        assert_eq!(fold_end(&l, 0), 6);
        assert_eq!(fold_end(&l, 2), 6);
        assert_eq!(fold_end(&l, 3), 5);
        assert_eq!(fold_end(&l, 1), 2);
        assert_eq!(section(&l, "b"), Some((2, 6)));
        assert_eq!(section(&l, "^blk"), Some((5, 6)));
        assert_eq!(strip_block_id("- next ^blk"), "- next");
        assert_eq!(blocks(&l[7..]), vec![(0, 3)]);
        let f = ["a[^x] b^[inline] c[^y]", "[^x]: first", "[^y]: second"];
        assert_eq!(footnote_num(&f, "y"), 3);
        assert_eq!(footnote_def(&f, "x"), Some("first"));
        assert_eq!(find_ranges("Hello hello", "hello"), vec![(0, 5), (6, 11)]);
        // stepping goes around the ends; a match that is no more is the last one
        assert_eq!(
            [
                find_step(0, 3, 1),
                find_step(2, 3, 1),
                find_step(0, 3, -1),
                find_step(7, 3, 0),
                find_step(7, 3, 1)
            ],
            [1, 0, 2, 2, 0]
        );
        let t = "Über über ÜBER";
        let r = find_ranges(t, "über");
        assert_eq!(find_replace(t, &r, "on"), "on on on");
        assert_eq!(find_replace(t, &r[1..2], "étage"), "Über étage ÜBER");
        assert_eq!(find_replace(t, &[], "x"), t);
        assert_eq!(
            [
                list_level("- a"),
                list_level("\t- a"),
                list_level("  - a"),
                list_level("    - a"),
                list_level("\t\t- a"),
                list_level("        - a")
            ],
            [0, 1, 1, 1, 2, 2]
        );
    }

    #[test]
    fn word_and_character_counts() {
        assert_eq!(counts("# Über  uns\n\n- [ ] a\tb"), (8, 22));
        assert_eq!(counts(""), (0, 0));
    }

    #[test]
    fn kinds() {
        use std::path::Path;
        assert!(is_audio(Path::new("rec.m4a")) && !is_audio(Path::new("x.md")));
        // FIXES 14: every audio format is shown here, as a tab and as an embed
        assert!(is_media("a.AAC") && is_media("a.pdf") && !is_media("a.png"));
    }
}
