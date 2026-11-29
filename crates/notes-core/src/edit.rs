//! Text editing of a note's source, without any user interface: what Enter, Tab and typing
//! do to lists, quotes and quotation marks, and the Format and Insert commands.
use crate::md;

/// After a character was typed at char index `ci` (cursor after it): curly quotes, em dashes
/// and replacements like (c) → ©. Returns the new cursor when the text changed.
/// Code (inside backticks or a code block) and the front matter are left alone.
pub fn smart_fix(text: &mut String, ci: usize, (quotes, dashes, replace): (bool, bool, bool)) -> Option<usize> {
    let bi = text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b);
    let before_owned = text[..bi].to_string();
    let before = before_owned.as_str();
    let typed = before.chars().last()?;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let line = &before[line_start..];
    let fences = before.lines().filter(|l| l.trim_start().starts_with("```")).count();
    let in_front = text.starts_with("---\n") && !before[4.min(before.len())..].contains("\n---");
    if fences % 2 == 1 || line.matches('`').count() % 2 == 1 || in_front {
        return None;
    }
    let prev = line[..line.len() - typed.len_utf8()].chars().last();
    let swap = |text: &mut String, from_chars: usize, to: &str| -> Option<usize> {
        let start = text[..bi].char_indices().rev().nth(from_chars - 1).map(|(b, _)| b)?;
        text.replace_range(start..bi, to);
        Some(ci - from_chars + to.chars().count())
    };
    if quotes && (typed == '"' || typed == '\'') {
        let open = prev.is_none_or(|c| c.is_whitespace() || "([{“‘".contains(c));
        let q = match (typed, open) {
            ('"', true) => "“",
            ('"', false) => "”",
            (_, true) => "‘",
            _ => "’",
        };
        return swap(text, 1, q);
    }
    // "--" becomes an em dash, but not at the start of a line (lists, rules, front matter)
    if dashes && typed == '-' && prev == Some('-') && line.trim_start().len() > 2 {
        return swap(text, 2, "—");
    }
    if replace {
        for (from, to) in [("(c)", "©"), ("(r)", "®"), ("(tm)", "™"), ("->", "→"), ("<-", "←"), ("...", "…")] {
            if line.ends_with(from) && !(from == "->" && line.trim_start() == "->") {
                return swap(text, from.chars().count(), to);
            }
        }
    }
    None
}

/// The parts of a line that continue on the next one: (quote prefix like "> ", indent,
/// list marker like "- " / "3. " / "- [ ] ", length of all that in bytes).
fn line_parts(line: &str) -> (String, String, String, usize) {
    let mut i = 0;
    let b = line.as_bytes();
    // quotes ("> ", "> > ")
    let mut quote = String::new();
    loop {
        let ws = line[i..].len() - line[i..].trim_start_matches([' ', '\t']).len();
        if b.get(i + ws) == Some(&b'>') {
            i += ws + 1;
            if b.get(i) == Some(&b' ') {
                i += 1;
            }
            quote = line[..i].to_string();
        } else {
            break;
        }
    }
    let rest = &line[i..];
    let indent: String = rest.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let t = &rest[indent.len()..];
    let marker = if let Some(k) = md::task(t) {
        t[..t.len() - k.body.len()].to_string()
    } else if let Some(m) = ["- ", "* ", "+ "].iter().find(|m| t.starts_with(**m)) {
        m.to_string()
    } else if let Some(d) = t.find(['.', ')']).filter(|d| *d > 0 && *d < 10 && t[..*d].bytes().all(|c| c.is_ascii_digit()) && t[*d + 1..].starts_with(' ')) {
        t[..d + 2].to_string()
    } else {
        String::new()
    };
    let n = i + indent.len() + marker.len();
    (quote, indent, marker, n)
}

/// The marker for the next item: numbers count up, checked tasks start unchecked.
fn next_marker(m: &str) -> String {
    if m.contains('[') {
        return format!("{}[ ] ", &m[..2]);
    }
    if let Some(d) = m.find(['.', ')']) {
        if let Ok(n) = m[..d].parse::<u64>() {
            return format!("{}{}", n + 1, &m[d..]);
        }
    }
    m.to_string()
}

fn line_bounds(text: &str, bi: usize) -> (usize, usize) {
    let s = text[..bi].rfind('\n').map_or(0, |i| i + 1);
    let e = text[bi..].find('\n').map_or(text.len(), |i| bi + i);
    (s, e)
}

fn char_at(text: &str, ci: usize) -> usize {
    text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b)
}

/// Is the cursor's line (at char `ci`) a list item?
pub fn list_line(text: &str, ci: usize) -> bool {
    let (s, e) = line_bounds(text, char_at(text, ci));
    !line_parts(&text[s..e]).2.is_empty()
}

/// Enter at char `ci`: a new line that keeps the quote, indent and list marker. On an empty
/// item it ends the structure instead (an indented item moves out one level). Returns the
/// new cursor.
pub fn on_enter(text: &mut String, ci: usize) -> usize {
    let bi = char_at(text, ci);
    let (s, e) = line_bounds(text, bi);
    let line = text[s..e].to_string();
    let (quote, indent, marker, n) = line_parts(&line);
    let content_empty = line[n.min(line.len())..].trim().is_empty();
    let at = bi - s;
    let is_callout = line[quote.len()..].trim_start().starts_with("[!");
    if (quote.is_empty() && marker.is_empty()) || at < n {
        // nothing to continue (or the cursor sits inside the marker): a plain line break
        text.insert(bi, '\n');
        return ci + 1;
    }
    if content_empty && !is_callout {
        let new_line = if !marker.is_empty() && !indent.is_empty() {
            // move out one level
            let less = if indent.ends_with('\t') { &indent[..indent.len() - 1] } else { &indent[..indent.len().saturating_sub(4.min(indent.len()))] };
            format!("{quote}{less}{marker}")
        } else if !marker.is_empty() {
            quote.clone()
        } else {
            // empty quote line: leave the quote
            String::new()
        };
        text.replace_range(s..e, &new_line);
        return text[..s].chars().count() + new_line.chars().count();
    }
    let next = format!("\n{quote}{indent}{}", next_marker(&marker));
    text.insert_str(bi, &next);
    ci + next.chars().count()
}

/// Tab / Shift+Tab on a list item: indent or outdent the whole line by one tab (or up to
/// four spaces). Returns the new cursor.
pub fn indent_line(text: &mut String, ci: usize, more: bool) -> usize {
    let bi = char_at(text, ci);
    let (s, e) = line_bounds(text, bi);
    let line = text[s..e].to_string();
    let (quote, indent, _, _) = line_parts(&line);
    let at = s + quote.len();
    if more {
        text.insert(at, '\t');
        return ci + 1;
    }
    let cut = if indent.starts_with('\t') { 1 } else { indent.chars().take(4).take_while(|c| *c == ' ').count() };
    text.replace_range(at..at + cut, "");
    ci.saturating_sub(cut).max(text[..s].chars().count())
}

/// Bytes of the whole lines the char range a..b touches (without the last line break).
pub fn line_span(text: &str, a: usize, b: usize) -> (usize, usize) {
    let (ba, bb) = (byte(text, a), byte(text, b));
    (text[..ba].rfind('\n').map_or(0, |i| i + 1), text[bb..].find('\n').map_or(text.len(), |i| bb + i))
}

/// Remove the lines ls..le with their line break; returns the cursor (chars): the start of the
/// line that moved up, or of the last line when the end was removed.
pub fn remove_lines(text: &mut String, ls: usize, le: usize) -> usize {
    if le < text.len() {
        text.replace_range(ls..le + 1, "");
        text[..ls].chars().count()
    } else {
        text.truncate(ls.saturating_sub(1));
        text[..text.rfind('\n').map_or(0, |i| i + 1)].chars().count()
    }
}

/// Commands offered after typing "/" in the editor.
pub fn slash_commands() -> Vec<(&'static str, EditOp)> {
    let now = crate::clock::now();
    vec![
        ("Heading 1", EditOp::Line(LineOp::Heading(1))),
        ("Heading 2", EditOp::Line(LineOp::Heading(2))),
        ("Heading 3", EditOp::Line(LineOp::Heading(3))),
        ("Bullet list", EditOp::Line(LineOp::Bullet)),
        ("Numbered list", EditOp::Line(LineOp::Number)),
        ("Task", EditOp::Line(LineOp::Task)),
        ("Quote", EditOp::Line(LineOp::Quote)),
        ("Callout", EditOp::Insert("> [!note] \u{0}\n> ".into())),
        ("Code block", EditOp::Insert("```\n\u{0}\n```".into())),
        ("Table", EditOp::Insert("| Column 1 | Column 2 |\n| --- | --- |\n| \u{0} |  |".into())),
        ("Divider", EditOp::Insert("---\n\u{0}".into())),
        ("Math block", EditOp::Insert("$$\n\u{0}\n$$".into())),
        ("Mermaid diagram", EditOp::Insert("```mermaid\ngraph TD\n  A[Start\u{0}] --> B[End]\n```".into())),
        ("Footnote", EditOp::Insert("[^1]\u{0}".into())),
        ("Internal link", EditOp::Insert("[[\u{0}]]".into())),
        ("Embed file", EditOp::Insert("![[\u{0}]]".into())),
        ("Bold", EditOp::Wrap("**", "**")),
        ("Italic", EditOp::Wrap("*", "*")),
        ("Highlight", EditOp::Wrap("==", "==")),
        ("Base", EditOp::Insert(format!("```base\n{}```\n\u{0}", crate::bases::NEW_BASE))),
        ("Today's date", EditOp::Insert(now.strftime("%Y-%m-%d").to_string())),
        ("Current time", EditOp::Insert(now.strftime("%H:%M").to_string())),
    ]
}

/// What an editor offers at its cursor (`offer`): the names a link typed after "[[" can
/// complete to, or the slash commands for what was typed after a "/".
#[derive(Clone, Debug)]
pub struct Offer {
    /// the char where what was typed starts (after the "[[" or the "/")
    pub start: usize,
    /// what was typed: the editor that closed the offer for it (Escape) offers nothing more
    /// until it changes
    pub query: String,
    /// the names shown, each with its slash command (none: a link name, `Note` or `Note#Heading`)
    pub items: Vec<(String, Option<EditOp>)>,
}

/// What can be completed at char `ci` of `text`: a link after "[[" from the vault's link
/// names (`names`: notes, aliases, `Note#Heading`, files), or a slash command after a "/" at
/// the start of the line or after a space. None where nothing is typed there or nothing fits.
pub fn offer(text: &str, ci: usize, names: &[String]) -> Option<Offer> {
    let bi = char_at(text, ci);
    let line_start = text[..bi].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..bi];
    let (q_start, q, slash) = match before.rfind("[[") {
        Some(open) => (line_start + open + 2, &before[open + 2..], false),
        None => {
            let sl = before.rfind('/').filter(|i| (*i == 0 || before[..*i].ends_with(' ')) && !before[i + 1..].contains(' ') && before[i + 1..].len() < 24)?;
            (line_start + sl + 1, &before[sl + 1..], true)
        }
    };
    if !slash && (q.contains("]]") || q.contains('|')) {
        return None;
    }
    let items: Vec<(String, Option<EditOp>)> = if slash {
        let mut v: Vec<(usize, (String, EditOp))> = slash_commands().into_iter().filter_map(|(n, o)| md::fuzzy(q, n).map(|s| (s, (n.to_string(), o)))).collect();
        v.sort_by_key(|(s, _)| *s);
        v.into_iter().take(10).map(|(_, (n, o))| (n, Some(o))).collect()
    } else {
        // "Note#Hea" completes headings of that note, plain text completes note names
        let (note_q, head_q) = match q.split_once('#') {
            Some((n, h)) => (n.to_lowercase(), Some(h)),
            None => (q.to_lowercase(), None),
        };
        let mut v: Vec<(usize, &String)> = names
            .iter()
            .filter_map(|n| match (head_q, n.split_once('#')) {
                (None, None) => md::fuzzy(q, n).map(|s| (s, n)),
                (Some(h), Some((nn, nh))) if nn.to_lowercase() == note_q => md::fuzzy(h, nh).map(|s| (s, n)),
                _ => None,
            })
            .collect();
        v.sort_by_key(|(s, n)| (*s, n.len()));
        v.into_iter().take(8).map(|(_, n)| (n.clone(), None)).collect()
    };
    if items.is_empty() {
        return None;
    }
    Some(Offer { start: text[..q_start].chars().count(), query: q.to_string(), items })
}

/// Take entry `i` of `offer`, made at char `ci` of `text`: a link name completes the link
/// (closed where it is not closed yet, the cursor after it), a slash command takes the place
/// of the "/" and what was typed after it. Returns the new selection (chars).
pub fn take(text: &mut String, ci: usize, offer: &Offer, i: usize) -> (usize, usize) {
    let Some((name, op)) = offer.items.get(i) else { return (ci, ci) };
    let (bi, q_start) = (char_at(text, ci), char_at(text, offer.start));
    match op {
        Some(op) => {
            let at = offer.start - 1;
            text.replace_range(char_at(text, at)..bi, "");
            apply(text, at, at, op)
        }
        None => {
            let close = if text[bi..].starts_with("]]") { "" } else { "]]" };
            text.replace_range(q_start..bi, &format!("{name}{close}"));
            let at = offer.start + name.chars().count() + 2;
            (at, at)
        }
    }
}

/// A Format or Insert menu action.
#[derive(Clone, Debug)]
pub enum EditOp {
    /// wrap the selection: prefix, suffix
    Wrap(&'static str, &'static str),
    /// line formatting for every selected line
    Line(LineOp),
    /// replace the selection; `\u{0}` marks where the cursor goes
    Insert(String),
    /// strip inline markers from the selection
    Clear,
}

/// The line formatting of `EditOp::Line`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineOp {
    Heading(usize),
    Bullet,
    Number,
    Task,
    Quote,
}

fn byte(text: &str, ci: usize) -> usize {
    text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b)
}

/// Strip a heading/list/task/quote marker; returns (indent, marker, rest).
fn split_marker(line: &str) -> (&str, &str, &str) {
    let t = line.trim_start();
    let indent = &line[..line.len() - t.len()];
    let n = if let Some((lvl, _)) = md::heading(t) {
        lvl + 1
    } else if let Some(k) = md::task(t) {
        t.len() - k.body.len()
    } else if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") || t.starts_with("> ") {
        2
    } else if let Some(d) = t.find(". ").filter(|d| *d > 0 && *d < 4 && t[..*d].bytes().all(|b| b.is_ascii_digit())) {
        d + 2
    } else {
        0
    };
    (indent, &t[..n], &t[n..])
}

/// Lines a selection over several lines leaves alone: blank lines, table rows, rules.
fn keep_line(t: &str) -> bool {
    t.is_empty() || t.starts_with('|') || (t.len() >= 3 && ["-", "*", "_"].iter().any(|c| t.replace(' ', "").trim_matches(c.chars().next().unwrap()).is_empty()))
}

fn is_fence(t: &str) -> bool {
    t.starts_with("```") || t.starts_with("~~~")
}

/// Rewrite the selected text (bytes ba..bb) line by line, so the structure survives:
/// heading/list/quote markers stay in front, and a selection over several lines
/// skips blank lines, table rows, rules and code blocks. Returns the new selection (chars).
fn map_lines(text: &mut String, ba: usize, bb: usize, f: impl Fn(&str) -> String) -> (usize, usize) {
    let multi = text[ba..bb].contains('\n');
    let mut out = String::with_capacity(text.len() + 16);
    let (mut fence, mut pos) = (false, 0);
    let (mut first, mut last) = (None, 0);
    for line in text.split('\n') {
        let (ls, le) = (pos, pos + line.len());
        pos = le + 1;
        if ls > 0 {
            out.push('\n');
        }
        let t = line.trim_start();
        let skip = multi && (fence || is_fence(t) || keep_line(t));
        fence ^= is_fence(t);
        let (indent, marker, _) = split_marker(line);
        let (s, e) = (ba.max(ls + indent.len() + marker.len()), bb.min(le));
        let core = if skip || s >= e { "" } else { text[s..e].trim() };
        if core.is_empty() {
            out.push_str(line);
            continue;
        }
        let cs = s + text[s..e].len() - text[s..e].trim_start().len();
        out.push_str(&text[ls..cs]);
        first.get_or_insert(out.len());
        out.push_str(&f(core));
        last = out.len();
        out.push_str(&text[cs + core.len()..le]);
    }
    let Some(first) = first else { return (text[..ba].chars().count(), text[..bb].chars().count()) };
    let sel = (out[..first].chars().count(), out[..last].chars().count());
    *text = out;
    sel
}

/// Apply `op` to the char range a..b of `text`; returns the new selection (chars).
pub fn apply(text: &mut String, a: usize, b: usize, op: &EditOp) -> (usize, usize) {
    let (ba, bb) = (byte(text, a), byte(text, b));
    match op {
        // nothing selected: an empty pair with the cursor inside
        EditOp::Wrap(pre, post) if ba == bb => {
            text.insert_str(ba, &format!("{pre}{post}"));
            let s = a + pre.chars().count();
            (s, s)
        }
        EditOp::Wrap(pre, post) => {
            let (s, e) = map_lines(text, ba, bb, |t| format!("{pre}{t}{post}"));
            // one line: select the text inside the markers
            if text.chars().skip(s).take(e - s).any(|c| c == '\n') { (s, e) } else { (s + pre.chars().count(), e - post.chars().count()) }
        }
        EditOp::Insert(ins) => {
            let (before, after) = ins.split_once('\u{0}').unwrap_or((ins.as_str(), ""));
            text.replace_range(ba..bb, &format!("{before}{after}"));
            let c = a + before.chars().count();
            (c, c)
        }
        EditOp::Clear => map_lines(text, ba, bb, |t| ["**", "__", "~~", "==", "*", "_", "`"].iter().fold(t.to_string(), |t, m| t.replace(m, ""))),
        EditOp::Line(l) => {
            let ls = text[..ba].rfind('\n').map_or(0, |i| i + 1);
            let le = text[bb..].find('\n').map_or(text.len(), |i| bb + i);
            let block = text[ls..le].to_string();
            let mut lines: Vec<String> = Vec::new();
            // several lines: blank lines, tables, rules and code blocks keep out of it
            let multi = block.contains('\n');
            let mut fence = text[..ls].split('\n').filter(|l| is_fence(l.trim_start())).count() % 2 == 1;
            let mut k = 0;
            for line in block.split('\n') {
                let t = line.trim_start();
                let skip = multi && (fence || is_fence(t) || keep_line(t));
                fence ^= is_fence(t);
                if skip {
                    lines.push(line.to_string());
                    continue;
                }
                k += 1;
                let (indent, marker, rest) = split_marker(line);
                let want = match l {
                    LineOp::Heading(0) => String::new(),
                    LineOp::Heading(n) => format!("{} ", "#".repeat(*n)),
                    LineOp::Bullet => "- ".into(),
                    LineOp::Number => format!("{k}. "),
                    LineOp::Task => "- [ ] ".into(),
                    LineOp::Quote => "> ".into(),
                };
                // same marker again toggles it off
                let same = marker == want || (*l == LineOp::Number && !marker.is_empty() && marker.ends_with(". ")) || (*l == LineOp::Task && md::task(marker).is_some());
                lines.push(format!("{indent}{}{rest}", if same { "" } else { want.as_str() }));
            }
            let new = lines.join("\n");
            let start = text[..ls].chars().count();
            let n = new.chars().count();
            text.replace_range(ls..le, &new);
            (start + n, start + n)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_ops() {
        let mut t = String::from("hello world");
        assert_eq!(apply(&mut t, 6, 11, &EditOp::Wrap("**", "**")), (8, 13));
        assert_eq!(t, "hello **world**");
        let mut t = String::from("## Title\nnext");
        apply(&mut t, 3, 3, &EditOp::Line(LineOp::Heading(1)));
        assert_eq!(t, "# Title\nnext");
        apply(&mut t, 2, 2, &EditOp::Line(LineOp::Heading(1)));
        assert_eq!(t, "Title\nnext");
        let mut t = String::from("a\nb");
        apply(&mut t, 0, 3, &EditOp::Line(LineOp::Task));
        assert_eq!(t, "- [ ] a\n- [ ] b");
        // over several lines the structure stays: markers, blank lines, code
        let src = "# Title\n\n- one\n- two\n\n```\ncode\n```\nend";
        let mut t = String::from(src);
        let n = t.chars().count();
        apply(&mut t, 0, n, &EditOp::Wrap("**", "**"));
        assert_eq!(t, "# **Title**\n\n- **one**\n- **two**\n\n```\ncode\n```\n**end**");
        let n = t.chars().count();
        apply(&mut t, 0, n, &EditOp::Clear);
        assert_eq!(t, src);
        // from the middle of one line to the middle of another
        let mut t = String::from("- alpha beta\n- gamma delta");
        apply(&mut t, 8, 20, &EditOp::Wrap("*", "*"));
        assert_eq!(t, "- alpha *beta*\n- *gamma* delta");
        let mut t = String::from("a\n\nb");
        apply(&mut t, 0, 4, &EditOp::Line(LineOp::Number));
        assert_eq!(t, "1. a\n\n2. b");
        let mut t = String::from("x");
        assert_eq!(apply(&mut t, 1, 1, &EditOp::Insert("[[\u{0}]]".into())), (3, 3));
        assert_eq!(t, "x[[]]");
    }
    #[test]
    fn enter_keeps_structure() {
        let go = |t: &str| {
            let mut s = t.to_string();
            let c = on_enter(&mut s, t.chars().count());
            (s, c)
        };
        assert_eq!(go("- one").0, "- one\n- ");
        assert_eq!(go("\t- one").0, "\t- one\n\t- ");
        assert_eq!(go("    * deep").0, "    * deep\n    * ");
        assert_eq!(go("3. three").0, "3. three\n4. ");
        assert_eq!(go("- [x] done").0, "- [x] done\n- [ ] ");
        assert_eq!(go("> quoted").0, "> quoted\n> ");
        assert_eq!(go("> - in quote").0, "> - in quote\n> - ");
        assert_eq!(go("> [!note] Title").0, "> [!note] Title\n> ");
        assert_eq!(go("plain").0, "plain\n");
        // empty items end the structure, indented ones move out a level
        assert_eq!(go("- one\n- ").0, "- one\n");
        assert_eq!(go("- one\n\t- ").0, "- one\n- ");
        assert_eq!(go("> a\n> ").0, "> a\n");
        // splitting in the middle carries the rest onto the new item
        let mut s = String::from("- abcd");
        assert_eq!(on_enter(&mut s, 4), 7);
        assert_eq!(s, "- ab\n- cd");
        // tab / shift+tab
        let mut s = String::from("- a");
        assert_eq!(indent_line(&mut s, 3, true), 4);
        assert_eq!(s, "\t- a");
        indent_line(&mut s, 4, false);
        assert_eq!(s, "- a");
    }
    /// "[[" offers the link names (headings after a "#"), "/" the slash commands; taking one
    /// completes the link or runs the command in place of what was typed.
    #[test]
    fn completion_offers_and_takes() {
        let names: Vec<String> = ["Wochenplanung", "Plan", "Plan#Budget", "Plan#Steps", "Other"].iter().map(|s| s.to_string()).collect();
        let at_end = |t: &str| t.chars().count();
        let t = "siehe [[Wo";
        let o = offer(t, at_end(t), &names).unwrap();
        assert_eq!((o.start, o.query.as_str(), o.items[0].0.as_str()), (8, "Wo", "Wochenplanung"));
        let mut s = t.to_string();
        assert_eq!(take(&mut s, at_end(t), &o, 0), (23, 23));
        assert_eq!(s, "siehe [[Wochenplanung]]");
        // in a link already closed, the closing brackets are not doubled
        let mut s = String::from("a [[Pl]] b");
        let o = offer(&s, 6, &names).unwrap();
        assert_eq!(o.items[0].0, "Plan", "the best match first");
        take(&mut s, 6, &o, 0);
        assert_eq!(s, "a [[Plan]] b");
        let t = "see [[Plan#bud";
        let o = offer(t, at_end(t), &names).unwrap();
        assert_eq!(o.items.iter().map(|i| i.0.as_str()).collect::<Vec<_>>(), ["Plan#Budget"]);
        // nothing typed, a closed link, an alias part, a word with a slash in it: nothing
        assert!(offer("plain", 5, &names).is_none() && offer("[[Plan]] x", 10, &names).is_none() && offer("[[Plan|x", 8, &names).is_none() && offer("and/or", 6, &names).is_none());
        assert!(offer("[[zzz", 5, &names).is_none(), "nothing fits");
        // a slash command takes the place of "/query"
        let t = "x /head";
        let o = offer(t, at_end(t), &names).unwrap();
        assert_eq!(o.items[0].0, "Heading 1");
        let mut s = t.to_string();
        take(&mut s, at_end(t), &o, 0);
        assert_eq!(s, "# x ");
        let t = "/link";
        let o = offer(t, 5, &names).unwrap();
        let i = o.items.iter().position(|i| i.0 == "Internal link").unwrap();
        let mut s = t.to_string();
        assert_eq!(take(&mut s, 5, &o, i), (2, 2));
        assert_eq!(s, "[[]]");
    }
    #[test]
    fn substitutions() {
        let all = (true, true, true);
        let mut t = String::from("say \"");
        assert_eq!(smart_fix(&mut t, 5, all), Some(5));
        assert_eq!(t, "say “");
        let mut t = String::from("“hi\"");
        smart_fix(&mut t, 4, all);
        assert_eq!(t, "“hi”");
        let mut t = String::from("it'");
        smart_fix(&mut t, 3, all);
        assert_eq!(t, "it’");
        let mut t = String::from("a --");
        smart_fix(&mut t, 4, all);
        assert_eq!(t, "a —");
        let mut t = String::from("--");
        assert_eq!(smart_fix(&mut t, 2, all), None);
        let mut t = String::from("x (c)");
        smart_fix(&mut t, 5, all);
        assert_eq!(t, "x ©");
        let mut t = String::from("`a \"");
        assert_eq!(smart_fix(&mut t, 4, all), None);
        let mut t = String::from("---\ntitle: \"");
        assert_eq!(smart_fix(&mut t, 12, all), None);
    }
}
