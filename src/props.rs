//! Note properties (YAML front matter): parsing, writing back, and the typed property editor.
use super::*;
use yaml_rust2::parser::{Event, EventReceiver, Parser};
use yaml_rust2::scanner::TScalarStyle;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    /// scalar value; the bool says it was quoted in the file
    Text(String, bool),
    /// the items, each with its own "was quoted": `"true"` and `""` stay the strings they are
    List(Vec<(String, bool)>),
    /// anything we don't understand (nested maps, block scalars) is kept verbatim
    Raw(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub key: String,
    pub val: Val,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Text,
    List,
    Tags,
    Number,
    Bool,
    Date,
    DateTime,
    Raw,
}

/// Characters YAML does not allow as they are (control characters, line and paragraph
/// separators, the byte order mark): in double quotes they are written as escapes.
fn unprintable(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}')
}

/// True when `s` written plain would not be read back as the string it is.
fn needs_quote(s: &str) -> bool {
    s.is_empty()
        || s != s.trim()
        || s.contains(": ")
        || s.contains(" #")
        || s.ends_with(':')
        || s.starts_with(['?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`'])
        || s.starts_with('-') && s.parse::<f64>().is_err() // "- item", "---"; a negative number stays one
        || s.chars().any(unprintable)
}

/// A value as YAML: plain where that reads back as the same text, else in double quotes
/// with everything escaped that YAML wants escaped there.
fn scalar(s: &str, quoted: bool) -> String {
    if !quoted && !needs_quote(s) {
        return s.to_string();
    }
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\0' => out.push_str("\\0"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if unprintable(c) && (c as u32) < 0x100 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c if unprintable(c) => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// An item of a list written on one line, `a, "b, c"`: as `scalar`, and quoted as well where
/// a comma or bracket would end it. `quoted` for a string that would read as another type.
pub fn flow_item(s: &str, quoted: bool) -> String {
    scalar(s, quoted || s.contains([',', '[', ']', '{', '}']))
}

/// The items of a list written on one line, as YAML reads them. `None` where it reads no
/// list of plain values there.
pub fn flow_items(s: &str) -> Option<Vec<(String, bool)>> {
    match yaml_value(&format!("k: [{s}]"), "k", false) {
        Some(Val::List(items)) => Some(items),
        _ => None,
    }
}

/// How many keys YAML reads in the front matter of `text` and whether `key` is one of them
/// (none without front matter). `None` where the block is no mapping, or not YAML at all.
pub fn mapping(text: &str, key: &str) -> Option<(usize, bool)> {
    // the block alone: what its entries are is not asked here
    let mut lines = text.split('\n');
    if lines.next().map(|l| l.trim_end()) != Some("---") {
        return Some((0, false));
    }
    let mut block = String::new();
    let mut closed = false;
    for l in lines {
        if l.trim_end() == "---" {
            closed = true;
            break;
        }
        block.push_str(l);
        block.push('\n');
    }
    if !closed {
        return Some((0, false));
    }
    match yaml_rust2::YamlLoader::load_from_str(&block).as_deref() {
        Ok([]) | Ok([yaml_rust2::Yaml::Null]) => Some((0, false)),
        Ok([yaml_rust2::Yaml::Hash(h)]) => Some((h.len(), h.contains_key(&yaml_rust2::Yaml::String(key.into())))),
        _ => None,
    }
}

/// A key as it is written: as it is where YAML reads that as this very key, else quoted.
fn key_out(k: &str) -> String {
    if needs_quote(k) || k.contains(':') { scalar(k, true) } else { k.to_string() }
}

struct Events(Vec<Event>);

impl EventReceiver for Events {
    fn on_event(&mut self, ev: Event) {
        self.0.push(ev);
    }
}

/// The value of one front matter entry (`key: value` with the lines that belong to it), as
/// the YAML parser reads it: quotes, escapes and commas inside items are YAML's business.
/// Scalars keep their spelling (`007`, `yes`). `None` for what the editor has no form for
/// (maps, nested lists, block scalars, anchors, tags), for what is not YAML, and for an entry
/// whose key YAML reads differently from `key` (see `key_of`): that stays verbatim.
fn yaml_value(entry: &str, key: &str, one_line: bool) -> Option<Val> {
    use Event::*;
    let mut evs = Events(vec![]);
    Parser::new_from_str(entry).load(&mut evs, false).ok()?;
    let text = |e: &Event| match e {
        Scalar(v, style, 0, None) if !matches!(style, TScalarStyle::Literal | TScalarStyle::Folded) && !v.contains('\n') => Some((v.clone(), *style != TScalarStyle::Plain)),
        _ => None,
    };
    let [StreamStart, DocumentStart, MappingStart(0, None), Scalar(k, TScalarStyle::Plain | TScalarStyle::SingleQuoted | TScalarStyle::DoubleQuoted, 0, None), value @ .., MappingEnd, DocumentEnd] = evs.0.as_slice() else { return None };
    if k != key {
        return None;
    }
    match value {
        [v] if one_line => text(v).map(|(v, q)| Val::Text(v, q)),
        [SequenceStart(0, None), items @ .., SequenceEnd] => {
            // an item without a value ("- ") is no item; a quoted empty one is
            let items: Option<Vec<(String, bool)>> = items.iter().map(text).collect();
            Some(Val::List(items?.into_iter().filter(|(s, q)| *q || !s.is_empty()).collect()))
        }
        _ => None,
    }
}

/// The length of the quoted text `s` begins with, quotes included (`"a\"b"`, `'it''s'`).
fn quoted_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    match b.first()? {
        b'"' => {
            let mut esc = false;
            Some(1 + s[1..].char_indices().find(|(_, c)| {
                let end = *c == '"' && !esc;
                esc = *c == '\\' && !esc;
                end
            })?.0 + 1)
        }
        b'\'' => {
            let mut i = 1;
            loop {
                match (b.get(i)?, b.get(i + 1)) {
                    (b'\'', Some(b'\'')) => i += 2,
                    (b'\'', _) => break Some(i + 1),
                    _ => i += 1,
                }
            }
        }
        _ => None,
    }
}

/// The key a line of the front matter begins an entry with, as YAML reads it, and where its
/// colon stands. A key in quotes is the text between them (`"order:status"`, `'it''s'`); a
/// plain one ends at the first colon that a blank or the end of the line follows, so it may
/// hold colons too (`a:b: c`). `None` for a line that begins no entry.
pub(crate) fn key_of(line: &str) -> Option<(String, usize)> {
    if line.starts_with([' ', '\t', '-']) {
        return None;
    }
    let Some(close) = quoted_len(line) else {
        if line.starts_with(['"', '\'']) {
            return None;
        }
        let at = line.char_indices().find(|(i, c)| *c == ':' && line[i + 1..].chars().next().is_none_or(char::is_whitespace))?.0;
        return Some((line[..at].trim().to_string(), at));
    };
    let rest = line[close..].trim_start();
    if !rest.starts_with(':') {
        return None;
    }
    let key = match yaml_rust2::YamlLoader::load_from_str(&line[..close]).ok()?.as_slice() {
        // (an empty key is no name to show: the entry stays verbatim under its spelling)
        [yaml_rust2::Yaml::String(k)] if !k.is_empty() => k.clone(),
        _ => line[..close].to_string(),
    };
    Some((key, line.len() - rest.len()))
}

/// Split a note into its properties and the line index where the body starts.
pub fn parse(text: &str) -> Option<(Vec<Prop>, usize)> {
    #[cfg(test)]
    crate::extras::review_tests::YAML_PARSES.with(|n| n.set(n.get() + 1));
    let lines: Vec<&str> = text.split('\n').collect();
    let (entries, body) = entries(&lines)?;
    Some((entries.into_iter().map(|(p, _)| p).collect(), body))
}

/// The entries of the front matter, each with the lines it was read from, and the line index
/// where the body starts. The lines between the entries are comments and blank lines.
fn entries(lines: &[&str]) -> Option<(Vec<(Prop, std::ops::Range<usize>)>, usize)> {
    if lines.first().map(|l| l.trim_end()) != Some("---") {
        return None;
    }
    let end = lines[1..].iter().position(|l| l.trim_end() == "---")? + 1;
    let mut props: Vec<(Prop, std::ops::Range<usize>)> = vec![];
    let mut i = 1;
    while i < end {
        let line = lines[i];
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            i += 1;
            continue;
        }
        // a line that doesn't start a key belongs to the raw entry right above it
        let Some((key, _)) = key_of(line) else {
            match props.last_mut() {
                Some((Prop { val: Val::Raw(r), .. }, span)) if span.end == i => {
                    r.push(line.to_string());
                    span.end = i + 1;
                }
                _ => props.push((Prop { key: String::new(), val: Val::Raw(vec![line.to_string()]) }, i..i + 1)),
            }
            i += 1;
            continue;
        };
        // following indented lines (list items or nested content)
        let mut j = i + 1;
        loop {
            // a comment or blank line between the lines of an entry belongs to it
            let k = j + lines[j..end].iter().take_while(|l| l.starts_with('#') || l.trim().is_empty()).count();
            if k < end && (lines[k].starts_with([' ', '\t']) || lines[k].starts_with("- ") || lines[k].trim() == "-") {
                j = k + 1;
            } else {
                break;
            }
        }
        let follow = &lines[i + 1..j];
        // YAML reads every entry, also one without a value ("key:", "key: # comment"): what it
        // does not read as this key with a scalar or a list of scalars stays verbatim
        let val = yaml_value(&lines[i..j].join("\n"), &key, follow.is_empty()).unwrap_or_else(|| Val::Raw(lines[i..j].iter().map(|s| s.to_string()).collect()));
        props.push((Prop { key, val }, i..j));
        i = j;
    }
    // The lines were split into entries by hand, so that each keeps its spelling when another
    // one is edited. YAML has the last word on the block as a whole: where it is not YAML, or
    // YAML reads it as something else than these entries, it stays as it is, all of it.
    let keyed = props.iter().filter(|(p, _)| !p.key.is_empty()).count();
    let agrees = match yaml_rust2::YamlLoader::load_from_str(&lines[1..end].join("\n")).as_deref() {
        Ok([]) | Ok([yaml_rust2::Yaml::Null]) => keyed == 0,
        Ok([doc]) => doc.as_hash().is_some_and(|h| h.len() == keyed),
        _ => false,
    };
    if !agrees && end > 1 {
        props = vec![(Prop { key: String::new(), val: Val::Raw(lines[1..end].iter().map(|s| s.to_string()).collect()) }, 1..end)];
    }
    Some((props, end + 1))
}

/// The lines of one entry as they are written anew, under `key`, the key as it is spelled.
/// `comment` goes behind a one-line value.
fn entry_lines(key: &str, p: &Prop, comment: &str) -> Vec<String> {
    match &p.val {
        Val::Text(s, false) if s.is_empty() && comment.is_empty() => vec![format!("{key}:")],
        // an empty value in front of a comment is written out, so that it reads as the text it is
        Val::Text(s, q) => vec![format!("{key}: {}{comment}", scalar(s, *q || s.is_empty()))],
        Val::List(items) if items.is_empty() => vec![format!("{key}: []")],
        Val::List(items) => std::iter::once(format!("{key}:")).chain(items.iter().map(|(it, q)| format!("  - {}", scalar(it, *q)))).collect(),
        Val::Raw(r) => r.clone(),
    }
}

/// The comment behind the value of a `key: value # comment` line, with the blanks before it.
/// `None` when there is none, or when the line does not read as `was` without it.
fn trailing_comment<'a>(line: &'a str, key: &str, was: &Val) -> Option<&'a str> {
    let rest = &line[key_of(line)?.1 + 1..];
    let value = rest.trim_start();
    let skipped = rest.len() - value.len();
    // where the value ends: at its closing quote, or before the first " #"
    let len = match value.chars().next()? {
        // no value, only the comment: it is kept with the blanks in front of it
        '#' => {
            let (head, comment) = line.split_at(line.len() - rest.len());
            return (yaml_value(head, key, true).as_ref() == Some(was)).then_some(comment);
        }
        '"' | '\'' => quoted_len(value)?,
        _ => value.find(" #").or_else(|| value.find("\t#"))?,
    };
    let (head, comment) = line.split_at(line.len() - rest.len() + skipped + len);
    (comment.trim_start().starts_with('#') && yaml_value(head, key, true).as_ref() == Some(was)).then_some(comment)
}

/// A list item as the key it is looked up by. The tests count every comparison of two items,
/// also those a lookup makes, and can put all items into one bucket.
struct Item<'a>(&'a (String, bool));

impl PartialEq for Item<'_> {
    fn eq(&self, other: &Self) -> bool {
        #[cfg(test)]
        comment_regressions::ITEM_VISITS.with(|visits| visits.set(visits.get() + 1));
        self.0 == other.0
    }
}

impl Eq for Item<'_> {}

impl std::hash::Hash for Item<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        #[cfg(test)]
        comment_regressions::ListKey(self.0).hash(state);
        #[cfg(not(test))]
        self.0.hash(state);
    }
}

/// A block list (`entry`: its lines, read as `was`) with the items of `now`: an item that
/// stays keeps its line as it is, with the comment behind it. `None` where the lines are
/// not one item each, or no list is left: the entry is written anew then.
fn list_lines(entry: &[&str], was: &Val, now: &Val, cr: &str) -> Option<Vec<String>> {
    let (Val::List(was), Val::List(now)) = (was, now) else { return None };
    let at: Vec<usize> = (1..entry.len()).filter(|i| entry[*i].trim_start().starts_with('-')).collect();
    // each line holds the item YAML read from it
    let reads = |i: usize, item: &(String, bool)| yaml_value(&format!("k:\n{}", entry[i]), "k", false) == Some(Val::List(vec![item.clone()]));
    // (a list without item lines, `[]`, has none to keep: it is written anew)
    if now.is_empty() || at.is_empty() || at.len() != was.len() || !at.iter().zip(was).all(|(i, item)| reads(*i, item)) {
        return None;
    }
    let indent = &entry[at[0]][..entry[at[0]].len() - entry[at[0]].trim_start().len()];
    // where each item stands, looked up once; equal items are taken in the order they stand in
    let mut lines_of: HashMap<Item, std::collections::VecDeque<usize>> = HashMap::new();
    for (j, item) in was.iter().enumerate() {
        lines_of.entry(Item(item)).or_default().push_back(at[j]);
    }
    let mut out = vec![entry[0].to_string()];
    for item in now {
        match lines_of.get_mut(&Item(item)).and_then(|l| l.pop_front()) {
            Some(i) => out.push(entry[i].to_string()),
            None => out.push(format!("{indent}- {}{cr}", scalar(&item.0, item.1))),
        }
    }
    Some(out)
}

/// Front matter block for `props` (empty string when there are none).
pub fn write(props: &[Prop]) -> String {
    if props.is_empty() {
        return String::new();
    }
    let mut out = vec!["---".to_string()];
    out.extend(props.iter().flat_map(|p| entry_lines(&key_out(&p.key), p, "")));
    out.push("---".into());
    out.join("\n")
}

/// `text` with one property changed. `change` is given what the property is now and says what
/// it is to be: `Some(None)` removes it, `None` leaves the note alone. `None` also where the
/// edit cannot be made as asked, by the rules of the property editor: front matter that is
/// no mapping stays as it is, so does a value the editor has no form for, and a key that
/// YAML reads under another spelling is not written a second time. The front matter is read
/// once here, and what comes out of it once more by YAML, which has the last word.
pub fn edit(text: &str, key: &str, change: impl FnOnce(Option<&Val>) -> Option<Option<Val>>) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let read = entries(&lines);
    let old: &[(Prop, std::ops::Range<usize>)] = read.as_ref().map_or(&[], |(old, _)| old);
    if old.iter().any(|(p, _)| p.key.is_empty()) {
        return None; // lines that are no entries: no mapping, or none the editor reads
    }
    let pos = old.iter().position(|(p, _)| p.key == key);
    if pos.is_some_and(|i| matches!(old[i].0.val, Val::Raw(_))) {
        return None;
    }
    let new = change(pos.map(|i| &old[i].0.val))?;
    if matches!(new, Some(Val::Raw(_))) {
        return None;
    }
    let (given, keys) = (new.is_some(), old.len() + (new.is_some() && pos.is_none()) as usize - (new.is_none() && pos.is_some()) as usize);
    let mut props: Vec<Prop> = old.iter().map(|(p, _)| p.clone()).collect();
    match (new, pos) {
        (None, Some(i)) => drop(props.remove(i)),
        (None, None) => return None,
        (Some(val), Some(i)) => props[i].val = val,
        (Some(val), None) => props.push(Prop { key: key.to_string(), val }),
    }
    let out = match &read {
        Some((old, body)) => replace_in(&lines, old, *body, &props),
        None => prepend(text, &props),
    };
    (out != text && mapping(&out, key) == Some((keys, given))).then_some(out)
}

/// `text`, which has no front matter, with `props` in front of it.
fn prepend(text: &str, props: &[Prop]) -> String {
    let fm = write(props);
    if fm.is_empty() {
        text.trim_start_matches('\n').to_string()
    } else if text.is_empty() {
        format!("{fm}\n")
    } else {
        format!("{fm}\n{text}")
    }
}

/// Replace the front matter of `text` with `props`. Only what changed is written anew: an
/// entry whose value is the one read from `text` keeps its lines exactly as they are
/// (spelling, quotes, escapes, comments), and so do the comments and blank lines between the
/// entries. A changed one-line value keeps the comment behind it.
pub fn replace(text: &str, props: &[Prop]) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    match entries(&lines) {
        Some((old, body)) => replace_in(&lines, &old, body, props),
        None => prepend(text, props),
    }
}

/// `replace` for a note whose front matter is read already: `old`, its entries, and `body`,
/// the line its body starts at.
fn replace_in(lines: &[&str], old: &[(Prop, std::ops::Range<usize>)], body: usize, props: &[Prop]) -> String {
    use std::collections::VecDeque;
    let end = body - 1; // the closing "---"
    let cr = if lines[0].ends_with('\r') { "\r" } else { "" };
    // which lines belong to an entry, marked once: the others are comments and blank lines
    let mut in_entry = vec![false; end];
    for (_, span) in old {
        in_entry[span.clone()].fill(true);
    }
    let between = |i: usize| !in_entry[i];
    // a block without entries goes away, unless comments still stand in it
    if props.is_empty() && !(1..end).any(|i| between(i) && lines[i].trim_start().starts_with('#')) {
        return lines[body..].join("\n"); // the body as it is: its blank lines and line ends are the note's
    }
    // The entry each property was read from, looked up: by its key, and stray lines without
    // a key by their text. Equal ones are taken in the order they stand in.
    let mut keyed: HashMap<&str, VecDeque<usize>> = HashMap::new();
    let mut stray: HashMap<&[String], VecDeque<usize>> = HashMap::new();
    for (j, (p, _)) in old.iter().enumerate() {
        match &p.val {
            Val::Raw(r) if p.key.is_empty() => stray.entry(r).or_default().push_back(j),
            _ => keyed.entry(&p.key).or_default().push_back(j),
        }
    }
    let mut out: Vec<String> = vec![lines[0].to_string()];
    let mut copied = 1; // the comments and blank lines above this line are written
    for p in props {
        let from = match &p.val {
            Val::Raw(r) if p.key.is_empty() => stray.get_mut(&r[..]),
            _ => keyed.get_mut(p.key.as_str()),
        };
        let Some(j) = from.and_then(|q| q.pop_front()) else {
            out.extend(entry_lines(&key_out(&p.key), p, "").into_iter().map(|l| l + cr));
            continue;
        };
        let (was, span) = (&old[j].0.val, old[j].1.clone());
        // what stands above the entry stays above it
        out.extend((copied..span.start.max(copied)).filter(|i| between(*i)).map(|i| lines[i].to_string()));
        copied = copied.max(span.start);
        if *was == p.val {
            out.extend(lines[span].iter().map(|l| l.to_string()));
        } else {
            let line = lines[span.start].trim_end_matches('\r');
            let comment = if span.len() == 1 && matches!((was, &p.val), (Val::Text(..), Val::Text(..))) { trailing_comment(line, &p.key, was) } else { None };
            match list_lines(&lines[span.clone()], was, &p.val, cr) {
                Some(kept) => out.extend(kept),
                // under its key as the note spells it (`'in quotes'`, `"a: b"`)
                None => out.extend(entry_lines(key_of(line).map_or(key_out(&p.key), |(_, at)| line[..at].trim_end().to_string()).as_str(), p, comment.unwrap_or("")).into_iter().map(|l| l + cr)),
            }
            // the comment lines between the items of a list that is written anew stay, below it
            if matches!(was, Val::List(_)) {
                out.extend(lines[span].iter().filter(|l| l.trim_start().starts_with('#')).map(|l| l.to_string()));
            }
        }
    }
    out.extend((copied..end).filter(|i| between(*i)).map(|i| lines[i].to_string()));
    out.extend(lines[end..].iter().map(|l| l.to_string()));
    out.join("\n")
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    s.len() == 10 && b[4] == b'-' && b[7] == b'-' && s.bytes().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

pub fn kind(p: &Prop) -> Kind {
    let k = p.key.to_lowercase();
    match &p.val {
        Val::Raw(_) => Kind::Raw,
        _ if k == "tags" || k == "tag" => Kind::Tags,
        Val::List(_) => Kind::List,
        Val::Text(s, quoted) => {
            if k == "aliases" || k == "cssclasses" {
                Kind::List
            } else if *quoted {
                Kind::Text
            } else {
                plain_kind(s)
            }
        }
    }
}

/// The type an unquoted scalar reads as.
fn plain_kind(s: &str) -> Kind {
    if is_date(s) {
        Kind::Date
    } else if s.len() >= 16 && s.get(..10).is_some_and(is_date) && s.as_bytes()[10] == b'T' {
        Kind::DateTime
    } else if s == "true" || s == "false" {
        Kind::Bool
    } else if s.parse::<f64>().is_ok() {
        Kind::Number
    } else {
        Kind::Text
    }
}

/// Items of a list-like value, as YAML reads it: a scalar is one item.
pub fn items(v: &Val) -> Vec<String> {
    match v {
        Val::List(l) => l.iter().map(|(s, _)| s.clone()).collect(),
        Val::Text(s, _) if !s.is_empty() => vec![s.clone()],
        _ => vec![],
    }
}

/// The tags of a `tags` value. YAML reads "tags: a, b" as the one string it is; that it means
/// two tags is Obsidian's older spelling of the property, and holds for tags only (a tag has
/// no blank and no comma in it).
pub fn tag_items(v: &Val) -> Vec<String> {
    items(v).iter().flat_map(|s| s.split([',', ' '])).map(|t| t.trim_start_matches('#').to_string()).filter(|t| !t.is_empty()).collect()
}

/// The items as the list row edits them: those of a list keep their quotes.
fn listed(v: &Val, tags: bool) -> Vec<(String, bool)> {
    match v {
        Val::List(l) if !tags => l.clone(),
        Val::Text(s, q) if !tags && !s.is_empty() => vec![(s.clone(), *q)],
        _ if tags => tag_items(v).into_iter().map(|s| (s, false)).collect(),
        _ => vec![],
    }
}

/// Tags declared in the properties, as "#tag".
#[cfg(test)]
pub fn tags(text: &str) -> Vec<String> {
    parse(text).map(|(props, _)| tags_of(&props)).unwrap_or_default()
}

/// The tags of properties that are read already, as "#tag".
pub fn tags_of(props: &[Prop]) -> Vec<String> {
    props.iter().filter(|p| kind(p) == Kind::Tags).flat_map(|p| tag_items(&p.val)).map(|t| format!("#{t}")).collect()
}

const KINDS: [(Kind, &str, &str); 7] = [
    (Kind::Text, "Text", "outline"),
    (Kind::List, "List", "list"),
    (Kind::Tags, "Tags", "tag"),
    (Kind::Number, "Number", "number"),
    (Kind::Bool, "Checkbox", "checkbox"),
    (Kind::Date, "Date", "calendar"),
    (Kind::DateTime, "Date & time", "clock"),
];

fn icon_of(k: Kind) -> &'static str {
    KINDS.iter().find(|(kk, _, _)| *kk == k).map_or("outline", |(_, _, i)| i)
}

/// Convert a value when the user picks another type.
fn convert(v: &Val, to: Kind) -> Val {
    let text = match v {
        Val::Text(s, _) => s.clone(),
        Val::List(_) => items(v).join(", "),
        Val::Raw(r) => r.join(" "),
    };
    let (date, time) = date_time();
    match to {
        // quoted where it would read as another type: "5" and "true" stay the text they are
        Kind::Text => Val::Text(text.clone(), plain_kind(&text) != Kind::Text),
        Kind::List | Kind::Tags => Val::List(listed(v, to == Kind::Tags)),
        Kind::Bool => Val::Text(if text == "true" { "true".into() } else { "false".into() }, false),
        Kind::Date if !is_date(&text) => Val::Text(date, false),
        Kind::DateTime if plain_kind(&text) != Kind::DateTime => Val::Text(format!("{date}T{time}"), false),
        Kind::Number if text.parse::<f64>().is_err() => Val::Text("0".into(), false),
        _ => Val::Text(text, false),
    }
}

/// The properties of `text` after picking `to[i]` in the type menu of the i-th one.
#[cfg(test)]
pub(crate) fn retyped(text: &str, to: &[Kind]) -> Vec<Prop> {
    let (mut props, _) = parse(text).unwrap();
    for (p, k) in props.iter_mut().zip(to) {
        p.val = convert(&p.val, *k);
    }
    props
}

fn ymd(s: &str) -> Option<jiff::civil::Date> {
    jiff::civil::Date::new(s.get(0..4)?.parse().ok()?, s.get(5..7)?.parse().ok()?, s.get(8..10)?.parse().ok()?).ok()
}

/// UI state of the property editor (kept between frames).
#[derive(Default)]
pub struct PropUi {
    /// text typed into an "add tag/item" field: each field (of one property, of one note, in
    /// one pane) has its own, as the titles do
    pub adding: HashMap<Field, String>,
    /// name of a property being added, and where
    pub new_key: Option<NewKey>,
}

/// One text field on the screen: its window and its id, which has the pane, the note and the
/// property in it.
type Field = (egui::ViewportId, egui::Id);

/// The "property name" field: one at a time, in one pane, for one note.
pub struct NewKey {
    pub rel: PathBuf,
    /// `None` until the pane that has the keyboard draws the note (asked for by a command)
    pub field: Option<Field>,
    pub name: String,
    /// the field takes the focus once, when it appears
    pub focus: bool,
}

impl NewKey {
    pub fn new(rel: PathBuf, field: Option<Field>) -> Self {
        Self { rel, field, name: String::new(), focus: true }
    }
}

impl App {
    /// Draw the properties of `rel`; returns true if the note text was changed.
    pub(crate) fn properties_ui(&mut self, ui: &mut egui::Ui, rel: &Path, editable: bool, p: &Pal, acts: &mut Vec<Act>) {
        let text = self.note(rel).map(|n| n.text.clone()).unwrap_or_default();
        let mut props = parse(&text).map(|(pr, _)| pr).unwrap_or_default();
        let field = |ui: &egui::Ui, what: &str| (ui.ctx().viewport_id(), ui.make_persistent_id(("prop", rel, what)));
        let new_field = field(ui, "\u{1}new"); // no key reads as this
        // a command names the note only: the pane with the keyboard takes it
        if let Some(nk) = self.props.new_key.as_mut().filter(|nk| nk.field.is_none() && nk.rel == rel && self.keys_here) {
            nk.field = Some(new_field);
        }
        let adding_new = editable && self.props.new_key.as_ref().is_some_and(|nk| nk.field == Some(new_field));
        if props.is_empty() && !adding_new {
            return;
        }
        // not YAML, or not a plain list of properties (see `entries`): the text is left to the editor
        if !props.is_empty() && props.iter().all(|p| p.key.is_empty()) {
            ui.label(RichText::new(crate::i18n::tr("The properties of this note are not valid YAML. They are kept as they are.")).color(p.muted));
            ui.add_space(14.0);
            return;
        }
        let mut changed = false;
        let mut remove: Option<usize> = None;
        let key_w = 160.0;
        ui.label(bold(RichText::new(crate::i18n::tr("Properties")).size(15.0)));
        ui.add_space(6.0);
        for (i, prop) in props.iter_mut().enumerate() {
            if prop.key.is_empty() {
                continue; // stray raw lines stay in the file, nothing to show
            }
            let k = kind(prop);
            let row = ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                // type icon; click to change the type or remove the property
                let (ir, iresp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                icons::draw(ui.painter(), ir, if k == Kind::Raw { "outline" } else { icon_of(k) }, if iresp.hovered() { p.text } else { p.muted });
                if editable {
                    egui::Popup::menu(&iresp).show(|ui| {
                        ui.label(RichText::new(crate::i18n::tr("Property type")).size(12.0).color(p.faint));
                        for (kk, label, _) in KINDS {
                            if ui.radio(k == kk, label).clicked() && k != kk {
                                prop.val = convert(&prop.val, kk);
                                changed = true;
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button(crate::i18n::tr("Remove property")).clicked() {
                            remove = Some(i);
                            ui.close();
                        }
                    });
                }
                ui.add_space(6.0);
                let mut kjob = LayoutJob::simple_singleline(prop.key.clone(), FontId::proportional(15.0), p.muted);
                kjob.wrap = egui::text::TextWrapping::truncate_at_width(key_w - 10.0);
                let kg = ui.painter().layout_job(kjob);
                let (kr, _) = ui.allocate_exact_size(Vec2::new(key_w, 24.0), Sense::hover());
                ui.painter().galley(Pos2::new(kr.left(), kr.center().y - kg.size().y / 2.0), kg, p.muted);
                ui.add_enabled_ui(editable, |ui| match (k, &mut prop.val) {
                    (Kind::Tags | Kind::List, val) => {
                        let tag = k == Kind::Tags;
                        let mut list = listed(val, tag);
                        let mut del = None;
                        let mut added = false;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            for (j, (it, _)) in list.iter().enumerate() {
                                let (fill, col) = if tag { (p.accent.gamma_multiply(0.18), p.accent) } else { (p.hover, p.text) };
                                egui::Frame::new().fill(fill).corner_radius(12.0).inner_margin(egui::Margin { left: 10, right: 6, top: 3, bottom: 3 }).show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let r = ui.add(egui::Label::new(RichText::new(it).size(14.5).color(col)).sense(Sense::click()));
                                    if tag && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                        acts.push(Act::Search(format!("#{it}")));
                                    }
                                    if editable {
                                        let (xr, xresp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                        icons::draw(ui.painter(), xr.shrink(2.0), "close", if xresp.hovered() { p.text } else { col.gamma_multiply(0.8) });
                                        if xresp.on_hover_text(crate::i18n::tr("Remove")).clicked() {
                                            del = Some(j);
                                        }
                                    }
                                });
                            }
                            if editable {
                                // its own id too: the focus does not pass to the field of another note
                                let fid = field(ui, &prop.key);
                                let mut buf = self.props.adding.remove(&fid).unwrap_or_default();
                                let r = ui.add(egui::TextEdit::singleline(&mut buf).id(fid.1).hint_text(if tag { "Add tag" } else { "Add item" }).frame(egui::Frame::NONE).desired_width(130.0));
                                if r.lost_focus() && !buf.trim().is_empty() {
                                    list.push((buf.trim().trim_start_matches('#').to_string(), false));
                                    added = true;
                                } else if !buf.is_empty() {
                                    self.props.adding.insert(fid, buf);
                                }
                            }
                        });
                        if let Some(j) = del {
                            list.remove(j);
                        }
                        // only an edit of this very row rewrites it: one elsewhere leaves a scalar as it is
                        if added || del.is_some() {
                            *val = Val::List(list);
                            changed = true;
                        }
                    }
                    (Kind::Bool, Val::Text(s, _)) => {
                        let mut b = s == "true";
                        if ui.checkbox(&mut b, "").changed() {
                            *s = b.to_string();
                            changed = true;
                        }
                    }
                    (Kind::Date, Val::Text(s, _)) => {
                        if let Some(mut d) = ymd(s) {
                            let before = d;
                            let (cr, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                            icons::draw(ui.painter(), cr.shrink(1.0), "calendar", p.muted);
                            ui.add(egui_extras::DatePickerButton::new(&mut d).id_salt(&format!("date-{}", prop.key)).format("%b %-d, %Y").calendar_week(true).show_icon(false));
                            if d != before {
                                *s = d.to_string();
                                changed = true;
                            }
                            let (lr, lresp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                            icons::draw(ui.painter(), lr.shrink(2.0), "backlinks", if lresp.hovered() { p.text } else { p.faint });
                            if lresp.on_hover_text(crate::i18n::tr("Open the daily note for this date")).clicked() {
                                acts.push(Act::OpenLink(s.clone()));
                            }
                        }
                    }
                    (Kind::Raw, Val::Raw(r)) => {
                        ui.label(RichText::new(r.iter().skip(1).map(|l| l.trim()).collect::<Vec<_>>().join("  ")).monospace().size(13.0).color(p.muted));
                    }
                    (_, Val::Text(s, _)) => {
                        // text, number and date-time edit as plain text; quotes stay, so text stays text
                        let r = ui.add(egui::TextEdit::singleline(s).hint_text(crate::i18n::tr("Empty")).frame(egui::Frame::NONE).desired_width(f32::INFINITY).font(FontId::proportional(15.0)));
                        if r.changed() {
                            changed = true;
                        }
                    }
                    _ => {}
                });
            });
            let rr = row.response.rect.expand2(Vec2::new(6.0, 2.0));
            if ui.rect_contains_pointer(rr) {
                ui.painter().rect_stroke(rr, 6.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            }
        }
        if let Some(i) = remove {
            props.remove(i);
            changed = true;
        }
        if editable {
            if let Some(nk) = self.props.new_key.as_mut().filter(|_| adding_new) {
                let mut done = None;
                ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    let r = ui.add(egui::TextEdit::singleline(&mut nk.name).id(new_field.1).hint_text(crate::i18n::tr("Property name")).desired_width(key_w));
                    if std::mem::take(&mut nk.focus) {
                        r.request_focus();
                    }
                    // left without the field losing the focus on screen (its tab was switched
                    // away): a name typed so far waits, an empty field goes
                    if r.lost_focus() || (!r.has_focus() && nk.name.trim().is_empty()) {
                        done = Some(nk.name.trim().to_string());
                    }
                });
                if let Some(k) = done {
                    self.props.new_key = None;
                    if !k.is_empty() && !props.iter().any(|p| p.key == k) {
                        let val = if k == "tags" || k == "aliases" { Val::List(vec![]) } else { Val::Text(String::new(), false) };
                        props.push(Prop { key: k, val });
                        changed = true;
                    }
                }
            } else {
                let r = ui.add(egui::Label::new(RichText::new(crate::i18n::tr("+  Add property")).size(14.5).color(p.muted)).sense(Sense::click()));
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.props.new_key = Some(NewKey::new(rel.to_path_buf(), Some(new_field)));
                }
            }
        }
        ui.add_space(14.0);
        if changed {
            let new = replace(&text, &props);
            self.set_text(rel, new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SRC: &str = "---\ntitle: Wohnmobilurlaub Frankreich – September 2026\nreisebeginn: 2026-09-16\ntags:\n  - reisen\n  - wohnmobil\nstatus: geplant\nflag: true\nn: 3\nalias: [a, \"b c\"]\nnested:\n  x: 1\n---\n# Body\ntext";

    /// FIXES 10: editing one property leaves the items of a quoted flow list whole.
    #[test]
    fn flow_list_keeps_quoted_commas() {
        let cities = vec!["Berlin, Germany", "Paris"];
        for list in ["cities: [\"Berlin, Germany\", 'Paris']", "cities:\n  - \"Berlin, Germany\"\n  - Paris"] {
            let src = format!("---\n{list}\nstatus: open\n---\nbody, with a comma");
            let (mut ps, _) = parse(&src).unwrap();
            assert_eq!(items(&ps[0].val), cities);
            ps[1].val = Val::Text("done".into(), false);
            let out = replace(&src, &ps);
            assert!(out.ends_with("---\nbody, with a comma"));
            // what a YAML parser reads from the saved note
            let fm = out.strip_prefix("---\n").unwrap().split("\n---\n").next().unwrap();
            let doc = &yaml_rust2::YamlLoader::load_from_str(fm).unwrap()[0];
            let read: Vec<&str> = doc["cities"].as_vec().unwrap().iter().filter_map(|y| y.as_str()).collect();
            assert_eq!(read, cities);
            assert_eq!(doc["status"].as_str(), Some("done"));
        }
        // spelling is kept; what the editor has no form for stays verbatim
        let odd = "---\nm: [[1, 2], [3]]\nq: ['it''s, here', 007, \"a\\tb\"]\nt: \"x: y\" # note\n---\n";
        let (ps, _) = parse(odd).unwrap();
        assert_eq!(ps[0].val, Val::Raw(vec!["m: [[1, 2], [3]]".into()]));
        assert_eq!(ps[1].val, Val::List(vec![("it's, here".into(), true), ("007".into(), false), ("a\tb".into(), true)]));
        assert_eq!(ps[2].val, Val::Text("x: y".into(), true));
        assert_eq!(replace(odd, &ps), odd);
    }

    /// What a YAML parser reads from the front matter of `note`.
    fn yaml(note: &str) -> yaml_rust2::Yaml {
        let fm = note.strip_prefix("---").unwrap().split("\n---").next().unwrap();
        yaml_rust2::YamlLoader::load_from_str(fm).unwrap().remove(0)
    }

    #[test]
    fn comment_between_list_items_survives_property_edit() {
        let src = "---\ncities:\n- Berlin\n# destinations\n- Paris\nstatus: open\n---\nbody";
        let (mut props, _) = parse(src).unwrap();
        let mut expected = yaml(src);
        if let Some(Prop { val: Val::List(items), .. }) = props.iter_mut().find(|p| p.key == "cities") {
            assert_eq!(items.remove(0).0, "Berlin");
            expected["cities"].as_mut_vec().unwrap().remove(0);
        }
        if let Some(status) = props.iter_mut().find(|p| p.key == "status") {
            status.val = Val::Text("done".into(), false);
            expected["status"] = yaml_rust2::Yaml::String("done".into());
        }
        let out = replace(src, &props);
        assert_eq!(yaml(&out), expected, "{out}");
        assert!(out.lines().any(|line| line == "# destinations"));
        assert!(out.ends_with("---\nbody"));
    }

    /// Editing one property leaves every other line of the front matter exactly as it is:
    /// escapes, quotes, comments behind values, comment lines, blank lines, odd spacing.
    #[test]
    fn untouched_entries_stay_verbatim() {
        let src = "---\n# kept on top\nlabel: \"a\\0b\" # keep this\nbell:   'it''s'   # and this\n\nstatus: open # state\nn: -3\ntags: [a, \"b, c\"] # flow\nwhen: 2026-01-02\n# kept at the end\n---\nbody # not a comment\n";
        let (mut ps, _) = parse(src).unwrap();
        assert_eq!(replace(src, &ps), src);
        assert_eq!(ps[0].val, Val::Text("a\0b".into(), true));
        let i = ps.iter().position(|p| p.key == "status").unwrap();
        ps[i].val = Val::Text("done".into(), false);
        let out = replace(src, &ps);
        assert_eq!(out, src.replace("status: open # state", "status: done # state"));
        let doc = yaml(&out);
        assert_eq!(doc["label"].as_str(), Some("a\0b"));
        assert_eq!(doc["status"].as_str(), Some("done"));
        assert_eq!(doc["n"].as_i64(), Some(-3));

        // removing and adding entries moves nothing else
        ps.retain(|p| p.key != "n");
        ps.push(Prop { key: "new".into(), val: Val::List(vec![("x".into(), false)]) });
        let out2 = replace(&out, &ps);
        assert_eq!(out2, out.replace("n: -3\n", "").replace("# kept at the end\n", "new:\n  - x\n# kept at the end\n"));

        // Windows line ends stay on the lines that are kept, and the new ones get them
        let crlf = src.replace('\n', "\r\n");
        let (mut ps, _) = parse(&crlf).unwrap();
        assert_eq!(replace(&crlf, &ps), crlf);
        ps[i].val = Val::Text("done".into(), false);
        assert_eq!(replace(&crlf, &ps), crlf.replace("status: open # state", "status: done # state"));
    }

    /// An edited value is written so that YAML reads back exactly that text, whatever is in it.
    #[test]
    fn edited_values_are_valid_yaml() {
        let src = "---\na: x # note\nb: y\n---\n";
        for v in ["a\0b", "tab\there", "bell\u{7}", "nel\u{85}x", "ls\u{2028}x", "say \"hi\" \\ there", "x: y", "a #b", "- item", "---", "#tag", " padded ", "", "it's", "[a]", "ünï – ©", "\u{feff}bom", "line\nbreak", "?", "@me", "100%", "%x"] {
            let (mut ps, _) = parse(src).unwrap();
            ps[0].val = Val::Text(v.into(), false);
            ps[1].val = Val::List(vec![(v.into(), false), ("plain".into(), false)]);
            let out = replace(src, &ps);
            assert!(!out.chars().any(|c| c != '\n' && unprintable(c)), "written as it is: {out:?}");
            let doc = yaml(&out);
            assert_eq!(doc["a"].as_str(), Some(v), "{out:?}");
            assert_eq!(doc["b"][0].as_str(), Some(v), "{out:?}");
            assert_eq!(doc["b"][1].as_str(), Some("plain"), "{out:?}");
            assert!(out.contains(" # note\n"), "the comment behind the value is gone: {out:?}");
            // and the editor reads it the same way (a value with a line break it shows as it is, read-only)
            if v.contains('\n') {
                continue;
            }
            let (back, _) = parse(&out).unwrap();
            assert_eq!(items(&back[1].val), [v, "plain"], "{out:?}");
            match &back[0].val {
                Val::Text(s, _) => assert_eq!(s, v, "{out:?}"),
                other => panic!("{other:?} from {out:?}"),
            }
        }
        // numbers stay numbers, also negative ones; booleans stay booleans
        let (mut ps, _) = parse(src).unwrap();
        ps[0].val = Val::Text("-4.5".into(), false);
        ps[1].val = Val::Text("true".into(), false);
        let doc = yaml(&replace(src, &ps));
        assert_eq!((doc["a"].as_f64(), doc["b"].as_bool()), (Some(-4.5), Some(true)));
    }

    /// A key in quotes is the key YAML reads there, colons and all: its value is edited like
    /// any other, and the key keeps its spelling. So does a plain key with a colon in it. A
    /// new key that would not be one as typed is quoted, and is read again as it was typed.
    #[test]
    fn quoted_keys_are_edited_under_their_name_and_keep_their_spelling() {
        let src = "---\n\"a: b\": 1\n'it''s': 2 # two\nplain key: 3\na:b: 4\n\"order:status\":\n  - x\n---\n";
        let (mut ps, _) = parse(src).unwrap();
        assert_eq!(ps.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["a: b", "it's", "plain key", "a:b", "order:status"]);
        assert!(ps.iter().all(|p| !matches!(p.val, Val::Raw(_))), "{ps:?}");
        assert_eq!(replace(src, &ps), src);
        for i in 0..4 {
            ps[i].val = Val::Text(format!("{}", i + 5), false);
        }
        ps[4].val = Val::List(vec![("x".into(), false), ("y".into(), false)]);
        ps.push(Prop { key: "new: key".into(), val: Val::Text("v".into(), false) });
        ps.push(Prop { key: "order:next".into(), val: Val::Text(String::new(), false) });
        let out = replace(src, &ps);
        assert_eq!(out, "---\n\"a: b\": 5\n'it''s': 6 # two\nplain key: 7\na:b: 8\n\"order:status\":\n  - x\n  - y\n\"new: key\": v\n\"order:next\":\n---\n");
        // read again, they are the properties that were written
        assert_eq!(parse(&out).unwrap().0, ps);
        let doc = yaml(&out);
        assert_eq!((doc["a: b"].as_i64(), doc["it's"].as_i64(), doc["a:b"].as_i64(), doc["new: key"].as_str()), (Some(5), Some(6), Some(8), Some("v")));
        // one property edited or removed by its name, as a base cell does
        let set = edit(&out, "order:next", |_| Some(Some(Val::Text("soon".into(), false)))).unwrap();
        assert!(set.contains("\n\"order:next\": soon\n"), "{set}");
        let gone = edit(&set, "it's", |_| Some(None)).unwrap();
        assert!(!gone.contains("it''s") && gone.contains("\n\"order:next\": soon\n"), "{gone}");
        // what is no key with a value the editor has a form for stays verbatim
        for src in ["---\n\"\": 1\n---\n", "---\n\"open: 1\n---\n", "---\n\"a\" b: 1\n---\n", "---\n'k':\n  x: 1\n---\n"] {
            let (ps, _) = parse(src).unwrap();
            assert!(ps.iter().all(|p| matches!(p.val, Val::Raw(_))), "{ps:?}");
            assert_eq!(replace(src, &ps), src);
        }
    }

    /// YAML decides what the front matter says: a scalar is one item, a comment is no value,
    /// and where the block reads as something else than the entries found, nothing is editable.
    #[test]
    fn yaml_has_the_last_word() {
        let src = "---\naliases: \"New York\"\ntags: a, b\nold: #x, #y\nnote: # why\n---\n";
        let (mut ps, _) = parse(src).unwrap();
        assert_eq!(items(&ps[0].val), ["New York"]);
        assert_eq!(listed(&ps[0].val, false), [("New York".to_string(), true)]);
        assert_eq!(tags(src), ["#a", "#b"]); // Obsidian's one-line spelling, for tags only
        assert_eq!((&ps[2].val, &ps[3].val), (&Val::Text(String::new(), false), &Val::Text(String::new(), false)));
        ps[3].val = Val::Text("because".into(), false);
        assert!(replace(src, &ps).contains("\nnote: because # why\n"));

        // not YAML (a quote left open, a text running into the next line), or not these entries
        for src in ["---\nok: 1\nbad: [a, \"b\n---\n", "---\na: \"x\nb: y\"\n---\n", "---\n- a\n- b\n---\n", "---\na: 1\na: 2\n---\n"] {
            let (ps, _) = parse(src).unwrap();
            assert!(ps.iter().all(|p| matches!(p.val, Val::Raw(_))), "{ps:?}");
            assert_eq!(replace(src, &ps), src);
        }
    }

    #[test]
    fn parse_and_kinds() {
        let (props, body) = parse(SRC).unwrap();
        assert_eq!(body, 13);
        let k: Vec<Kind> = props.iter().map(kind).collect();
        assert!(k == vec![Kind::Text, Kind::Date, Kind::Tags, Kind::Text, Kind::Bool, Kind::Number, Kind::List, Kind::Raw]);
        assert_eq!(items(&props[2].val), vec!["reisen", "wohnmobil"]);
        assert_eq!(items(&props[6].val), vec!["a", "b c"]);
        assert_eq!(tags(SRC), vec!["#reisen", "#wohnmobil"]);
    }

    /// "Add file property" on a note without front matter creates the YAML block.
    #[test]
    fn first_property_creates_front_matter() {
        let t = replace("# Plan\ntext", &[Prop { key: "status".into(), val: Val::Text(String::new(), false) }]);
        assert!(t.starts_with("---\nstatus:"), "{t}");
        assert!(t.ends_with("---\n# Plan\ntext"), "{t}");
        let (ps, body) = parse(&t).unwrap();
        assert_eq!(ps[0].key, "status");
        assert_eq!(t.split('\n').nth(body), Some("# Plan"));
    }

    /// Editing one property leaves the strings of a list strings: the empty one, and those
    /// that would read as a boolean, a null or a number without their quotes.
    #[test]
    fn list_items_keep_their_quotes() {
        for list in ["values: [\"\", \"true\", 'null', \"12\", plain, 7]", "values:\n  - \"\"\n  - \"true\"\n  - 'null'\n  - \"12\"\n  - plain\n  - 7"] {
            let src = format!("---\n{list}\nstatus: open\nempty: \"\"\n---\nbody");
            let (mut ps, _) = parse(&src).unwrap();
            ps[1].val = Val::Text("done".into(), false);
            let out = replace(&src, &ps);
            let fm = out.strip_prefix("---\n").unwrap().split("\n---\n").next().unwrap();
            let doc = &yaml_rust2::YamlLoader::load_from_str(fm).unwrap()[0];
            let read = doc["values"].as_vec().unwrap();
            assert_eq!(read.len(), 6, "{out}");
            assert_eq!(read[..5].iter().map(|y| y.as_str()).collect::<Vec<_>>(), [Some(""), Some("true"), Some("null"), Some("12"), Some("plain")], "{out}");
            assert_eq!(read[5].as_i64(), Some(7), "{out}");
            assert_eq!(doc["empty"].as_str(), Some(""), "{out}");
            assert_eq!(doc["status"].as_str(), Some("done"));
        }
    }

    #[test]
    fn write_round_trip() {
        let (mut props, _) = parse(SRC).unwrap();
        // unchanged properties survive a rewrite, unknown parts are kept verbatim
        let again = replace(SRC, &props);
        assert_eq!(parse(&again).unwrap().0, props);
        assert!(again.contains("nested:\n  x: 1") && again.ends_with("# Body\ntext"));
        props[3].val = Val::Text("a: b".into(), false);
        let t = replace(SRC, &props);
        assert!(t.contains("status: \"a: b\""));
        assert_eq!(replace(SRC, &[]), "# Body\ntext");
    }
}

#[cfg(test)]
mod comment_regressions {
    thread_local! { pub(super) static ITEM_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
    use super::*;

    // Force unequal keys into one bucket only for the counter calibration below.
    thread_local! { static COLLIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

    #[derive(PartialEq, Eq)]
    pub(super) struct ListKey<'a>(pub(super) &'a (String, bool));

    impl std::hash::Hash for ListKey<'_> {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            if COLLIDE.get() {
                state.write_u8(0);
            } else {
                self.0.hash(state);
            }
        }
    }

    #[test]
    fn block_list_counter_observes_candidates_inside_a_lookup() {
        let measure = |n: usize| {
            let mut source = String::from("---\nitems:\n");
            let mut expected = source.clone();
            for i in 0..n {
                source.push_str(&format!("  - old-{i} # removed\n"));
                expected.push_str(&format!("  - new-{i}\n"));
            }
            source.push_str("---\nbody");
            expected.push_str("---\nbody");
            let (mut props, _) = parse(&source).unwrap();
            props[0].val = Val::List((0..n).map(|i| (format!("new-{i}"), false)).collect());
            ITEM_VISITS.set(0);
            COLLIDE.set(true);
            let saved = replace(&source, &props);
            COLLIDE.set(false);
            assert_eq!(saved, expected);
            // Each of the n misses must inspect all n unequal keys with the same hash.
            (ITEM_VISITS.get(), n * n)
        };
        let counts = [measure(8), measure(32)];
        assert!(counts.iter().all(|(actual, minimum)| actual >= minimum), "(reported visits, known minimum): {counts:?}");
    }

    #[test]
    fn block_list_matching_scales_with_original_and_edited_lengths() {
        let measure = |n: usize, reorder: bool| {
            // Each value occurs twice, with distinct comments on the two occurrences.
            let mut src = String::from("---\nitems:\n");
            for i in 0..n {
                src.push_str(&format!("  - value-{} # occurrence {i}\n", i / 2));
            }
            src.push_str("---\nbody");
            let (mut props, _) = parse(&src).unwrap();
            let Val::List(items) = &mut props[0].val else { panic!("expected a block list") };
            if reorder { items.reverse(); }
            items.push(("added".into(), false));
            let bound = 4 * (n + items.len());
            ITEM_VISITS.set(0);
            let actual = replace(&src, &props);
            let visits = ITEM_VISITS.get();
            let mut expected = String::from("---\nitems:\n");
            for i in 0..n / 2 {
                let pair = if reorder { n / 2 - 1 - i } else { i };
                for occurrence in [2 * pair, 2 * pair + 1] {
                    expected.push_str(&format!("  - value-{pair} # occurrence {occurrence}\n"));
                }
            }
            expected.push_str("  - added\n---\nbody");
            assert_eq!(actual, expected);
            (visits, bound)
        };
        let results = [measure(32, false), measure(128, false), measure(32, true), measure(128, true)];
        assert!(results.iter().all(|(actual, bound)| actual <= bound), "(candidate visits, budget): {results:?}");
    }

    #[test]
    fn changing_list_members_preserves_comments_on_surviving_items() {
        let source = "---\ncities:\n  - Berlin # outbound\n  - Paris # return\nstatus: open\n---\nbody";
        let (mut properties, _) = parse(source).unwrap();
        let Val::List(items) = &mut properties[0].val else { panic!("expected a list") };
        items.remove(0);
        items.push(("Rome".into(), false));
        let saved = replace(source, &properties);
        assert!(saved.contains("# return"), "{saved}");
        let (again, _) = parse(&saved).unwrap();
        assert_eq!(again, properties);
        assert!(saved.ends_with("status: open\n---\nbody"));
    }

    #[test]
    fn removing_the_last_key_preserves_independent_comments_and_body() {
        let source = "---\n# units are seconds\ntimeout: 30\n# for the next editor\n---\n\nbody\n";
        let saved = replace(source, &[]);
        assert_eq!(saved, "---\n# units are seconds\n# for the next editor\n---\n\nbody\n");
        assert!(parse(&saved).unwrap().0.is_empty());
    }
}
