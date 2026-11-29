//! Markdown parsing: headings, wiki links, tags, tasks, and what the views and the editor
//! read from the lines of a note (blocks, sections, folds, footnotes, inline spans).

pub mod doc;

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
        let eol = if text[..i].ends_with('\r') { Eol::Crlf } else { Eol::Lf };
        *if eol == Eol::Crlf { &mut crlf } else { &mut lf } += 1;
        first.get_or_insert(eol);
    }
    first.map(|first| if crlf == lf { first } else if crlf > lf { Eol::Crlf } else { Eol::Lf })
}

/// `text` with every line break in the style `eol` (each `\r` right before a `\n` goes with
/// it); the same text, not copied, where it has that style throughout.
pub fn unify(text: &str, eol: Eol) -> Cow<'_, str> {
    if eol == Eol::Lf && !text.contains("\r\n") {
        return Cow::Borrowed(text);
    }
    let nl = if eol == Eol::Lf { "\n" } else { "\r\n" };
    let (mut out, mut rest, mut same) = (String::with_capacity(text.len() + text.len() / 32), text, true);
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
    if (1..=6).contains(&lvl) && line[lvl..].starts_with(' ') { Some((lvl, line[lvl..].trim())) } else { None }
}

/// Where the `[[..]]` links of `text` are: the bytes between the brackets of each one. The
/// one place that says what a link is, for counting and for rewriting alike. What Markdown
/// reads as code is kept as it is written, and is no link: a fenced block (backticks or
/// tildes, closed only by a line of at least as many of the same) and an inline code span
/// (closed by as many backticks as opened it, also on a later line of the paragraph).
// ponytail: more is taken for code here than the views draw as code (they know ``` only): a
// literal that is rewritten is lost, a link in an odd place only stays behind. Indented
// code blocks are not looked for.
fn link_spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let mut fence: Option<(u8, usize)> = None;
    let mut para: Option<std::ops::Range<usize>> = None; // lines a code span may run across
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        let start = end;
        end += line.len();
        let t = line.trim();
        let run = t.bytes().take_while(|c| Some(c) == t.as_bytes().first()).count();
        if let Some((c, n)) = fence {
            if run >= n && run == t.len() && t.as_bytes()[0] == c {
                fence = None;
            }
            continue;
        }
        // a fence opens with three or more; what follows backticks (the language) has none
        let opens = run >= 3 && (t.starts_with('~') || t.starts_with('`') && !t[run..].contains('`'));
        // a paragraph ends at an empty line, and where a heading, a list item or a table row begins
        let item = t.strip_prefix(['-', '*', '+']).or_else(|| t.trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix(['.', ')']).filter(|_| t.starts_with(|c: char| c.is_ascii_digit())));
        if opens || t.is_empty() || t.starts_with(['#', '|']) || item.is_some_and(|r| r.is_empty() || r.starts_with(' ')) {
            if let Some(p) = para.take() {
                inline_links(text, p, &mut out);
            }
        }
        if opens {
            fence = Some((t.as_bytes()[0], run));
        } else if !t.is_empty() {
            para = Some(para.map_or(start, |p| p.start)..end);
        }
    }
    if let Some(p) = para {
        inline_links(text, p, &mut out);
    }
    out
}

/// The links of one paragraph (`at`, in `text`), for `link_spans`: none in its code spans.
fn inline_links(text: &str, at: std::ops::Range<usize>, out: &mut Vec<std::ops::Range<usize>>) {
    let (start, s) = (at.start, &text[at]);
    let b = s.as_bytes();
    let mut i = 0;
    while let Some(d) = s[i..].find(['`', '[']) {
        i += d;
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
                let Some(d) = s[j..].find('`') else { break None };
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
                    out.push(start + i + 2..start + i + 2 + e);
                    i += e + 4;
                }
                _ => i += 2, // not a link: look again behind these brackets
            }
        } else {
            i += 1;
        }
    }
}

/// The target of a link, of what stands between its brackets: without `#section` and `|label`.
fn link_target(inner: &str) -> &str {
    let t = &inner[..inner.find(['|', '#']).unwrap_or(inner.len())];
    t.strip_suffix('\\').unwrap_or(t) // "\|" inside a table
}

/// `[[Target|Label]]` -> (target without #section, label). Embeds `![[..]]` count too.
pub fn wikilinks(text: &str) -> Vec<(String, String)> {
    let links = link_spans(text).into_iter().filter_map(|r| {
        let inner = &text[r];
        let t = link_target(inner).trim();
        (!t.is_empty()).then(|| (t.to_string(), inner.split_once('|').map_or(inner, |(_, label)| label).to_string()))
    });
    links.collect()
}

/// The targets of the embeds `![[Target]]` of `text`: the links (`link_spans`: none in code)
/// with a `!` before them that no backslash takes away.
pub fn embeds(text: &str) -> Vec<String> {
    let embed = |r: &std::ops::Range<usize>| {
        let before = text[..r.start - 2].strip_suffix('!')?;
        (before.bytes().rev().take_while(|c| *c == b'\\').count() % 2 == 0).then(|| link_target(&text[r.clone()]).trim().to_string()).filter(|t| !t.is_empty())
    };
    link_spans(text).iter().filter_map(embed).collect()
}

/// The lines of `text` with a link whose target `hit` takes.
pub fn link_lines<'a>(text: &'a str, hit: &dyn Fn(&str) -> bool) -> Vec<&'a str> {
    let mut out: Vec<&str> = vec![];
    for r in link_spans(text) {
        if hit(link_target(&text[r.clone()]).trim()) {
            let from = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
            let line = &text[from..r.end + text[r.end..].find('\n').unwrap_or(text.len() - r.end)];
            if out.last().is_none_or(|l| l.as_ptr() != line.as_ptr()) {
                out.push(line);
            }
        }
    }
    out
}

/// Rewrite the targets of the `[[target#heading|label]]` links in `text`: `f` gives the new
/// target, or `None` to keep one. `None` when nothing changed.
pub fn retarget(text: &str, f: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let (mut out, mut done) = (String::new(), 0);
    for r in link_spans(text) {
        let t = link_target(&text[r.clone()]);
        if let Some(new) = f(t) {
            out.push_str(&text[done..r.start]);
            out.push_str(&new);
            done = r.start + t.len();
        }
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
            let tag: String = chars[i + 1..].iter().take_while(|c| is_tag_char(**c)).collect();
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
    let rest = ["- [", "* [", "+ ["].iter().find_map(|m| t.strip_prefix(m))?;
    let mark = rest.chars().next().filter(char::is_ascii)?;
    let after = rest[mark.len_utf8()..].strip_prefix(']')?;
    let body = if after.is_empty() { after } else { after.strip_prefix([' ', '\t'])? };
    Some(Task { at: line.len() - rest.len(), done: mark != ' ', body })
}

/// What stands between the brackets of a link -> (target, the label it is shown with).
pub(crate) fn wiki_parts(inner: &str) -> (String, String) {
    match inner.split_once('|') {
        Some((t, l)) => (t.to_string(), l.to_string()),
        None => {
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
    let l = name.to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"].iter().any(|e| l.ends_with(e))
}

/// Split lines into blocks (start, end-exclusive): fenced code and front matter stay whole,
/// every other non-empty line is its own block (line-by-line live preview).
pub fn blocks(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    if lines.first() == Some(&"---") {
        if let Some(e) = lines[1..].iter().position(|l| *l == "---") {
            out.push((0, e + 2));
            i = e + 2;
        }
    }
    while i < lines.len() {
        let t = lines[i].trim_start();
        if t.is_empty() {
            i += 1;
            continue;
        }
        let s = i;
        if t.starts_with("```") {
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                i += 1;
            }
            i = (i + 1).min(lines.len());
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
    lt.match_indices(&q).map(|(i, m)| (from[i].0, from[i + m.len() - 1].1)).collect()
}

/// Whether `name` is a PDF or a sound file, shown in a media view.
pub fn is_media(name: &str) -> bool {
    name.to_lowercase().ends_with(".pdf") || is_audio(std::path::Path::new(name))
}

/// Whether `p` is a sound file the media view plays.
pub fn is_audio(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| ["mp3", "wav", "m4a", "ogg", "flac", "webm", "3gp", "aac"].iter().any(|x| e.eq_ignore_ascii_case(x)))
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
    Some(format!("{}{}{}", &line[..t.at], if t.done { " " } else { "x" }, &line[t.at + len..]))
}

fn indent_of(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

/// End (exclusive) of what folding line `i` hides: a heading folds down to the next heading of
/// the same or a higher level, a list item folds its more deeply indented lines.
pub fn fold_end(lines: &[&str], i: usize) -> usize {
    let Some(l) = lines.get(i) else { return i + 1 };
    if let Some((lvl, _)) = heading(l) {
        let mut fence = false;
        for (j, x) in lines.iter().enumerate().skip(i + 1) {
            if x.trim_start().starts_with("```") {
                fence = !fence;
            }
            if !fence && heading(x).is_some_and(|(n, _)| n <= lvl) {
                return j;
            }
        }
        return lines.len();
    }
    let t = l.trim_start();
    let list = t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") || t.find(". ").is_some_and(|d| d > 0 && d < 4 && t[..d].bytes().all(|b| b.is_ascii_digit()));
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
    (0..lines.len()).filter(|&i| fold_end(lines, i) > i + 1).collect()
}

/// The folds `folds` of a note one step further (`more`): the deepest level that is still
/// open folded (headings are levels 1 to 6, list items 7 and more by their indent), or the
/// highest level folded opened.
pub fn fold_step(lines: &[&str], folds: &mut Vec<usize>, more: bool) {
    let level = |i: usize| heading(lines[i]).map_or(7 + lines[i].len() - lines[i].trim_start().len(), |(l, _)| l);
    if more {
        let can = foldable(lines);
        if let Some(lv) = can.iter().filter(|i| !folds.contains(i)).map(|&i| level(i)).max() {
            let add: Vec<usize> = can.into_iter().filter(|i| level(*i) == lv && !folds.contains(i)).collect();
            folds.extend(add);
        }
    } else if let Some(lv) = folds.iter().filter(|&&i| i < lines.len()).map(|&i| level(i)).min() {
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
        let i = lines.iter().position(|l| l.trim_end().ends_with(&format!(" ^{id}")) || l.trim() == lone)?;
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
    let i = lines.iter().position(|l| heading(l).is_some_and(|(_, h)| h.to_lowercase() == want))?;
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
            } else if let Some(x) = r.strip_prefix("^[") {
                if let Some(e) = x.find(']') {
                    inline_n += 1;
                    seen.push(format!("^{inline_n}"));
                    rest = &x[e..];
                    continue;
                }
            }
            rest = &r[1..];
        }
    }
    seen.iter().position(|s| s == id).map_or(0, |p| p + 1)
}

/// The text of the footnote `[^id]: text`, if `lines` define it.
pub fn footnote_def<'a>(lines: &[&'a str], id: &str) -> Option<&'a str> {
    let pre = format!("[^{id}]:");
    lines.iter().find_map(|l| l.trim_start().strip_prefix(pre.as_str()).map(str::trim))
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
                took = Some((if r.starts_with('~') { Span::Strike(inner) } else { Span::Mark(inner) }, e + 4));
            }
        } else if r.starts_with('*') || (r.starts_with('_') && (i == 0 || s.as_bytes()[i - 1] == b' ')) {
            if let Some(e) = r[1..].find(&r[..1]) {
                if e > 0 {
                    took = Some((Span::Italic(&r[1..1 + e]), e + 2));
                }
            }
        } else if r.starts_with('`') {
            if let Some(e) = r[1..].find('`') {
                took = Some((Span::Code(&r[1..1 + e]), e + 2));
            }
        } else if wr.starts_with('[') {
            if let Some(m) = wr.find("](") {
                if let Some(e) = wr[m..].find(')') {
                    took = Some((Span::Url(&wr[1..m], &wr[m + 2..m + e]), m + e + 1 + bang));
                }
            }
        } else if r.starts_with('#') && (i == 0 || s.as_bytes()[i - 1].is_ascii_whitespace()) {
            let len: usize = r[1..].chars().take_while(|c| is_tag_char(*c)).map(char::len_utf8).sum();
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
        let (target, w) = inner.split_once('|').unwrap_or((inner, ""));
        return Some((target.to_string(), w.trim().parse().ok()));
    }
    let inner = t.strip_prefix("![")?.strip_suffix(')')?;
    let (_, path) = inner.split_once("](")?;
    Some((path.replace("%20", " "), None))
}

/// Nesting level of a line: a tab or four spaces per level (two spaces count as one, too).
pub fn list_level(line: &str) -> usize {
    let cols: usize = line.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum();
    cols.div_ceil(4).max(if cols > 0 { 1 } else { 0 }).min(cols.div_ceil(2))
}

/// Slides of a note: the body split at `---` lines (outside code blocks).
pub fn slides_of(text: &str) -> Vec<String> {
    let body = crate::props::parse(text).map_or(0, |(_, s)| s);
    let mut out = vec![String::new()];
    let mut fence = false;
    for l in text.split('\n').skip(body) {
        if l.trim_start().starts_with("```") {
            fence = !fence;
        }
        if !fence && l.trim() == "---" {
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
    let (mut fence, mut front) = (false, text.starts_with("---\n") || text == "---");
    for (i, line) in text.split('\n').enumerate().take(rows.end) {
        let t = line.trim_start();
        let n = line.chars().count();
        let edge = t.starts_with("```") || t.starts_with("~~~");
        let code = fence || edge || front;
        if i > 0 && front && line.trim_end() == "---" {
            front = false;
        }
        fence ^= edge && !front;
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
            wr.find("]]").map(|e| (e + 2 + r.len() - wr.len(), Mark::Link))
        } else if let Some(x) = r.strip_prefix('`') {
            x.find('`').map(|e| (e + 2, Mark::Code))
        } else if r.starts_with('#') && (i == 0 || s.as_bytes()[i - 1].is_ascii_whitespace()) {
            let len: usize = r[1..].chars().take_while(|c| is_tag_char(*c)).map(char::len_utf8).sum();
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
        assert_eq!(unify("a\r\nb\nc\r\r\nd\re\n", Eol::Crlf), "a\r\nb\r\nc\r\nd\re\r\n");
        for (t, eol) in [("a\nb\n", Eol::Lf), ("a\r\nb", Eol::Crlf), ("x\ry", Eol::Lf), ("x\ry", Eol::Crlf), ("", Eol::Crlf)] {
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
        let lines: Vec<&str> = "# A\n\n- one\n  - deep\n## B\ntext\n# C\nc".split('\n').collect();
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
        assert_eq!(&all[..4], [(0, 0, 3, Mark::Code), (1, 0, 9, Mark::Code), (2, 0, 3, Mark::Code), (3, 0, 7, Mark::Heading(1))]);
        assert_eq!(&all[4..7], [(4, 4, 9, Mark::Link), (4, 14, 17, Mark::Code), (4, 18, 22, Mark::Tag)]);
        assert_eq!(&all[7..], [(5, 0, 3, Mark::Code), (6, 0, 5, Mark::Code), (7, 0, 3, Mark::Code)]);
        assert_eq!(source_marks(text, 6..7), [(6, 0, 5, Mark::Code)], "inside a code block that began above");
        assert_eq!(source_marks("a ![[pic.png]]", 0..1), [(0, 2, 14, Mark::Link)]);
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
        assert_eq!(retarget("a [[x [[Old#h|l]] [[Old\\|l]] [[Other]] [[", &|t| (t == "Old").then(|| "New/Name".into())).unwrap(), "a [[x [[New/Name#h|l]] [[New/Name\\|l]] [[Other]] [[");
    }
    #[test]
    fn parsing() {
        assert_eq!(wikilinks("see [[A|x]] and ![[B#h]]"), vec![("A".into(), "x".into()), ("B".into(), "B#h".into())]);
        // what is shown as code is no link: fences, code spans of any length; a lone or escaped backtick opens none
        let code = "`[[A]]` ``[[B|` x]]`` [[C\\|l]] ` [[D#h]]\n```\n[[E]]\n```\n\\`[[F]]\\` ![[G]]";
        assert_eq!(wikilinks(code).into_iter().map(|(t, _)| t).collect::<Vec<_>>(), ["C", "D", "F", "G"]);
        assert_eq!(retarget(code, &|t| Some(t.to_lowercase())).unwrap(), "`[[A]]` ``[[B|` x]]`` [[c\\|l]] ` [[d#h]]\n```\n[[E]]\n```\n\\`[[f]]\\` ![[g]]");
        // fences close only with their own sign, at least as long, alone on the line; a span runs over a line break
        let nested = "````md\n```\n[[A]]\n```\n[[B]]\n````\n[[C]]\n~~~\n[[D]]\n```\n~~\n~~~ x\n~~~~\n[[E]] `one\n[[F]]` [[G]]\n\n` lone\n- [[H]] `\n```rust `x` [[I]]\n";
        assert_eq!(wikilinks(nested).into_iter().map(|(t, _)| t).collect::<Vec<_>>(), ["C", "E", "G", "H", "I"]);
        assert_eq!(link_lines("[[A]] [[A]]\n`[[A]]`\n```\n[[A]]\n```\nlast [[A|x]]", &|t| t == "A"), ["[[A]] [[A]]", "last [[A|x]]"]);
        assert_eq!(tags_in("#one two #t-2 #123 a#b"), vec!["#one", "#t-2"]);
        assert_eq!(heading("## Hi"), Some((2, "Hi")));
        assert_eq!(heading("#tag"), None);
        assert!(fuzzy("wlc", "Welcome").is_some() && fuzzy("zz", "Welcome").is_none());
        let l = ["# H", "a", "b", "", "```", "x", "", "```", "c"];
        assert_eq!(blocks(&l), vec![(0, 1), (1, 2), (2, 3), (4, 8), (8, 9)]);
        assert_eq!(embed("![[pic.png|200]]"), Some(("pic.png".into(), Some(200.0))));
    }
    #[test]
    fn sections_and_folds() {
        let l = ["# A", "x", "## B", "- item", "  - child", "- next ^blk", "# C", "$$", "x^2", "$$"];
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
        assert_eq!([list_level("- a"), list_level("\t- a"), list_level("  - a"), list_level("    - a"), list_level("\t\t- a"), list_level("        - a")], [0, 1, 1, 1, 2, 2]);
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
