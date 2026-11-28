//! Markdown parsing, highlighting (source editor) and rendering (preview / reading view).
use eframe::egui::{self, Align, Color32, FontId, RichText, Sense, Stroke, TextFormat, Vec2, text::LayoutJob};
use std::path::{Path, PathBuf};

pub struct Pal {
    pub bg: Color32,
    pub side: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub code_bg: Color32,
}

/// Built-in color themes (index stored in the settings).
pub const THEMES: [&str; 5] = ["Default", "Nord", "Solarized", "Sepia", "High contrast"];

thread_local! {
    static THEME: std::cell::Cell<(usize, Option<Color32>)> = const { std::cell::Cell::new((0, None)) };
}

/// Pick a theme and an optional accent color for every palette from now on.
pub fn set_theme(theme: usize, accent: Option<Color32>) {
    THEME.with(|t| t.set((theme, accent)));
}

pub fn pal(dark: bool) -> Pal {
    let (theme, accent) = THEME.with(|t| t.get());
    let c = |h: u32| Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
    // bg, side, border, hover, text, muted, faint, accent, code_bg
    let v: [u32; 9] = match (theme, dark) {
        (1, true) => [0x2e3440, 0x3b4252, 0x434c5e, 0x434c5e, 0xeceff4, 0xd8dee9, 0x7b88a1, 0x88c0d0, 0x3b4252],
        (1, false) => [0xeceff4, 0xe5e9f0, 0xd8dee9, 0xd8dee9, 0x2e3440, 0x4c566a, 0x9aa5b8, 0x5e81ac, 0xe5e9f0],
        (2, true) => [0x002b36, 0x073642, 0x0f4a57, 0x0f4a57, 0xeee8d5, 0x93a1a1, 0x586e75, 0x268bd2, 0x073642],
        (2, false) => [0xfdf6e3, 0xeee8d5, 0xddd6c1, 0xe4ddc8, 0x073642, 0x586e75, 0x93a1a1, 0x268bd2, 0xeee8d5],
        (3, true) => [0x2b2520, 0x332c26, 0x453c33, 0x453c33, 0xe8dccb, 0xb8a893, 0x7a6c5c, 0xd08c4a, 0x3a322b],
        (3, false) => [0xf8f1e3, 0xefe6d4, 0xded2bb, 0xe6dcc6, 0x3b3024, 0x6b5c49, 0xa8987f, 0xb0662a, 0xefe6d4],
        (4, true) => [0x000000, 0x111111, 0x5a5a5a, 0x2a2a2a, 0xffffff, 0xdddddd, 0xaaaaaa, 0xb9a6ff, 0x1a1a1a],
        (4, false) => [0xffffff, 0xf2f2f2, 0x8a8a8a, 0xdedede, 0x000000, 0x222222, 0x555555, 0x4b2fc2, 0xeeeeee],
        (_, true) => [0x1e1e1e, 0x262626, 0x363636, 0x363636, 0xdadada, 0xa3a3a3, 0x666666, 0x9b87f5, 0x2a2a2a],
        (_, false) => [0xffffff, 0xf6f6f6, 0xe0e0e0, 0xe9e9e9, 0x222222, 0x5c5c5c, 0xababab, 0x705dcf, 0xf3f3f3],
    };
    Pal { bg: c(v[0]), side: c(v[1]), border: c(v[2]), hover: c(v[3]), text: c(v[4]), muted: c(v[5]), faint: c(v[6]), accent: accent.unwrap_or(c(v[7])), code_bg: c(v[8]) }
}

pub fn bold(r: RichText) -> RichText {
    r.variation("wght", 700.0)
}

// ---------- parsing ----------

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

pub fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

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

// ---------- source editor highlighting ----------

pub fn highlight(text: &str, size: f32, p: &Pal) -> LayoutJob {
    let mut job = LayoutJob::default();
    let base = |color: Color32, s: f32, mono: bool| TextFormat {
        font_id: if mono { FontId::monospace(s * 0.88) } else { FontId::proportional(s) },
        color,
        line_height: Some(s * 1.5),
        ..Default::default()
    };
    let mut fence = false;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("```") {
            fence = !fence;
            job.append(line, 0.0, base(p.muted, size, true));
            continue;
        }
        if fence {
            let mut f = base(p.text, size, true);
            f.background = p.code_bg;
            job.append(line, 0.0, f);
            continue;
        }
        if let Some((lvl, _)) = heading(line) {
            let s = size * HSCALE[lvl];
            job.append(&line[..lvl + 1], 0.0, base(p.faint, s, false));
            let mut f = base(p.text, s, false);
            f.coords.push("wght", 700.0);
            job.append(&line[lvl + 1..], 0.0, f);
            continue;
        }
        let b = line.as_bytes();
        let (mut i, mut start) = (0, 0);
        let plain = |job: &mut LayoutJob, a: usize, z: usize| {
            if z > a {
                job.append(&line[a..z], 0.0, base(p.text, size, false));
            }
        };
        while i < b.len() {
            let r = &line[i..];
            let mut hit: Option<(usize, TextFormat)> = None;
            if r.starts_with("[[") || r.starts_with("![[") {
                if let Some(e) = r.find("]]") {
                    hit = Some((e + 2, base(p.accent, size, false)));
                }
            } else if r.starts_with("**") {
                if let Some(e) = r[2..].find("**") {
                    let mut f = base(p.text, size, false);
                    f.coords.push("wght", 700.0);
                    hit = Some((e + 4, f));
                }
            } else if b[i] == b'`' {
                if let Some(e) = r[1..].find('`') {
                    let mut f = base(p.text, size, true);
                    f.background = p.code_bg;
                    hit = Some((e + 2, f));
                }
            } else if b[i] == b'#' && (i == 0 || b[i - 1].is_ascii_whitespace()) {
                let len: usize = r[1..].chars().take_while(|c| is_tag_char(*c)).map(char::len_utf8).sum();
                if len > 0 {
                    hit = Some((len + 1, base(p.accent, size, false)));
                }
            } else if i == 0 && (t.starts_with("- ") || t.starts_with("* ") || t.starts_with("> ")) {
                let n = line.len() - t.len() + 2;
                hit = Some((n, base(p.faint, size, false)));
            }
            if let Some((n, f)) = hit {
                plain(&mut job, start, i);
                job.append(&line[i..i + n], 0.0, f);
                i += n;
                start = i;
            } else {
                i += r.chars().next().map_or(1, char::len_utf8);
            }
        }
        plain(&mut job, start, b.len());
    }
    mark_find(&mut job);
    job
}

pub const HSCALE: [f32; 7] = [1.0, 1.62, 1.42, 1.25, 1.12, 1.05, 1.0];

// ---------- rendering ----------

pub enum Click {
    Link(String),
    /// this very file of the vault (a row of an embedded base): no link text to resolve
    Open(PathBuf),
    Tag(String),
    Task(usize),
    /// fold or unfold the heading / list item / callout on this line
    Fold(usize),
    /// a web link, when web links open inside the app
    Url(String),
    /// the rows of an embedded base as CSV, to be saved where the user says
    ExportCsv(String),
}

/// What the renderer needs to know about the vault.
#[derive(Clone, Copy)]
pub struct Rx<'a> {
    pub p: &'a Pal,
    pub size: f32,
    pub vault: &'a Path,
    /// link target -> vault-relative path of a note or attachment
    pub resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub depth: u8,
    /// draws a base (YAML text, view name) inside a note
    pub base: Option<&'a dyn Fn(&mut egui::Ui, &str, Option<&str>, &mut Vec<Click>)>,
    /// every line of the note (footnotes, folding); empty outside notes
    pub lines: &'a [&'a str],
    /// folded heading / list lines
    pub folded: &'a [usize],
    /// scroll this line into view
    pub scroll_line: Option<usize>,
}

impl<'a> Rx<'a> {
    pub fn new(p: &'a Pal, size: f32, vault: &'a Path, resolve: &'a dyn Fn(&str) -> Option<PathBuf>) -> Self {
        Rx { p, size, vault, resolve, depth: 0, base: None, lines: &[], folded: &[], scroll_line: None }
    }
}

thread_local! {
    static WEB_LINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FIND: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Open http(s) links in the app's web viewer instead of the browser.
pub fn set_web_links(on: bool) {
    WEB_LINKS.with(|w| w.set(on));
}

/// The text of the find bar; matches are highlighted everywhere notes are drawn.
pub fn set_find(q: &str) {
    FIND.with(|f| {
        if *f.borrow() != q {
            *f.borrow_mut() = q.to_string();
        }
    });
}

fn find_q() -> String {
    FIND.with(|f| f.borrow().to_lowercase())
}

const FIND_BG: Color32 = Color32::from_rgba_premultiplied(120, 100, 0, 120);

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

/// Give find matches a background in a laid-out text.
fn mark_find(job: &mut LayoutJob) {
    let ranges = find_ranges(&job.text, &find_q());
    if ranges.is_empty() {
        return;
    }
    let mut out = vec![];
    for s in job.sections.drain(..) {
        let (s0, s1) = (s.byte_range.start.0, s.byte_range.end.0);
        let mut cuts = vec![s0, s1];
        for &(a, b) in &ranges {
            cuts.extend([a, b].into_iter().filter(|c| *c > s0 && *c < s1));
        }
        cuts.sort_unstable();
        cuts.dedup();
        for w in cuts.windows(2) {
            let mut f = s.format.clone();
            if ranges.iter().any(|&(a, b)| w[0] >= a && w[1] <= b) {
                f.background = FIND_BG;
            }
            let leading_space = if w[0] == s0 { s.leading_space } else { 0.0 };
            out.push(egui::text::LayoutSection { leading_space, byte_range: egui::text::ByteIndex(w[0])..egui::text::ByteIndex(w[1]), format: f });
        }
    }
    job.sections = out;
}

pub fn is_media(name: &str) -> bool {
    name.to_lowercase().ends_with(".pdf") || crate::media::is_audio(std::path::Path::new(name))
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
fn footnote_num(lines: &[&str], id: &str) -> usize {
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

fn footnote_def<'a>(lines: &[&'a str], id: &str) -> Option<&'a str> {
    let pre = format!("[^{id}]:");
    lines.iter().find_map(|l| l.trim_start().strip_prefix(pre.as_str()).map(str::trim))
}

/// Position of the inline footnote `^[txt]` among all inline footnotes (1-based).
fn inline_note_index(lines: &[&str], txt: &str) -> usize {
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

enum Span<'a> {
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

fn spans<'a>(s: &'a str) -> Vec<Span<'a>> {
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
                let (t, l) = match inner.split_once('|') {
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
                };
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

/// A note (or one of its sections) shown in a hover popup.
fn preview(ui: &mut egui::Ui, target: &str, rx: &Rx) {
    let (file, frag) = target.split_once('#').unwrap_or((target, ""));
    let Some(rel) = (rx.resolve)(file) else {
        ui.label(RichText::new(crate::i18n::tr("Not created yet")).color(rx.p.muted));
        return;
    };
    if is_image(&rel.to_string_lossy()) {
        ui.add(egui::Image::new(format!("file://{}", rx.vault.join(&rel).display())).max_width(380.0));
        return;
    }
    let text = std::fs::read_to_string(rx.vault.join(&rel)).unwrap_or_default();
    let ls: Vec<&str> = text.split('\n').collect();
    let body = crate::props::parse(&text).map_or(0, |(_, s)| s).min(ls.len());
    let (s, e) = if frag.is_empty() { None } else { section(&ls, frag) }.unwrap_or((body, ls.len()));
    ui.set_max_width(420.0);
    ui.label(bold(RichText::new(rel.file_stem().unwrap_or_default().to_string_lossy()).size(15.0)));
    let sub = Rx { depth: 2, size: 13.5, lines: &ls, folded: &[], scroll_line: None, ..*rx };
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        render(ui, &ls[s..e.min(s + 40)], s, &sub, &mut vec![]);
    });
}

pub fn inline(ui: &mut egui::Ui, s: &str, size: f32, strong: bool, rx: &Rx, out: &mut Vec<Click>) {
    inline_styled(ui, s, size, strong, false, rx, out);
}

/// Inline Markdown that wraps at the available width; `done` draws it struck through and
/// muted (checked tasks).
pub fn inline_styled(ui: &mut egui::Ui, s: &str, size: f32, strong: bool, done: bool, rx: &Rx, out: &mut Vec<Click>) {
    let p = rx.p;
    let s = strip_block_id(s);
    let q = find_q();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.spacing_mut().interact_size.y = size * 1.5;
        for sp in spans(s) {
            let rt = |t: &str| {
                let r = RichText::new(t).size(size).line_height(Some(size * 1.5));
                let r = if done { r.strikethrough().color(p.muted) } else { r };
                if strong { bold(r) } else { r }
            };
            match sp {
                Span::Text(t) => {
                    let mut at = 0;
                    for (a, b) in find_ranges(t, &q) {
                        ui.label(rt(&t[at..a]));
                        ui.label(rt(&t[a..b]).background_color(FIND_BG));
                        at = b;
                    }
                    ui.label(rt(&t[at..]));
                }
                Span::Bold(t) => {
                    ui.label(bold(rt(t)));
                }
                Span::Italic(t) => {
                    ui.label(rt(t).italics());
                }
                Span::Strike(t) => {
                    ui.label(rt(t).strikethrough().color(p.muted));
                }
                Span::Mark(t) => {
                    ui.label(rt(t).background_color(Color32::from_rgba_unmultiplied(255, 208, 0, 70)));
                }
                Span::Code(t) => {
                    ui.label(RichText::new(t).monospace().size(size * 0.88).background_color(p.code_bg));
                }
                Span::Math(t) => {
                    ui.label(rt(&crate::mathtext::to_text(t)).italics());
                }
                Span::Foot(id) => {
                    let (n, body) = match id.strip_prefix('\u{1}') {
                        Some(txt) => (footnote_num(rx.lines, &format!("^{}", inline_note_index(rx.lines, txt))), Some(txt.to_string())),
                        None => (footnote_num(rx.lines, &id), footnote_def(rx.lines, &id).map(String::from)),
                    };
                    let label = if n > 0 { n.to_string() } else { id.trim_start_matches('\u{1}').chars().take(3).collect() };
                    let r = ui.add(egui::Label::new(RichText::new(format!("[{label}]")).size(size * 0.7).raised().color(p.accent)).sense(Sense::hover()));
                    if let Some(b) = body {
                        r.on_hover_ui(|ui| {
                            ui.set_max_width(360.0);
                            inline(ui, &b, 14.0, false, rx, &mut vec![]);
                        });
                    }
                }
                Span::Wiki(t, l) => {
                    let file = t.split('#').next().unwrap_or("");
                    let exists = file.is_empty() || (rx.resolve)(file).is_some();
                    let color = if exists { p.accent } else { p.accent.gamma_multiply(0.55) };
                    let r = ui.add(egui::Label::new(rt(&l).color(color)).sense(Sense::click()));
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() {
                        ui.painter().hline(r.rect.x_range(), r.rect.bottom() - 2.0, Stroke::new(1.0, color));
                    }
                    if r.clicked() {
                        out.push(Click::Link(t.clone()));
                    }
                    // page preview on hover
                    if rx.depth < 2 && !file.is_empty() {
                        r.on_hover_ui(|ui| preview(ui, &t, rx));
                    }
                }
                Span::Url(l, u) if WEB_LINKS.with(|w| w.get()) && u.starts_with("http") => {
                    let r = ui.add(egui::Label::new(rt(l).color(p.accent).underline()).sense(Sense::click())).on_hover_text(u);
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        out.push(Click::Url(u.to_string()));
                    }
                }
                Span::Url(l, u) => {
                    ui.hyperlink_to(rt(l).color(p.accent), u);
                }
                Span::Tag(t) => {
                    let r = ui.add(egui::Label::new(rt(t).color(p.accent).background_color(p.accent.gamma_multiply(0.15))).sense(Sense::click()));
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        out.push(Click::Tag(t.to_string()));
                    }
                }
            }
        }
    });
}

/// `![[target|300]]` or `![alt](path)` on a line of its own.
fn embed(t: &str) -> Option<(String, Option<f32>)> {
    let t = t.trim();
    if let Some(inner) = t.strip_prefix("![[").and_then(|r| r.strip_suffix("]]")) {
        let (target, w) = inner.split_once('|').unwrap_or((inner, ""));
        return Some((target.to_string(), w.trim().parse().ok()));
    }
    let inner = t.strip_prefix("![")?.strip_suffix(')')?;
    let (_, path) = inner.split_once("](")?;
    Some((path.replace("%20", " "), None))
}

/// Fold arrow left of a heading or list item; shown on hover or while folded.
fn fold_arrow(ui: &mut egui::Ui, row: egui::Rect, line: usize, folded: bool, rx: &Rx, out: &mut Vec<Click>) {
    let first_line_h = if heading(rx.lines.get(line).unwrap_or(&"")).is_some() { row.height().min(rx.size * 2.6) } else { rx.size * 1.5 };
    let r = egui::Rect::from_center_size(egui::pos2(row.left() - 14.0, row.top() + first_line_h / 2.0), Vec2::splat(16.0));
    let resp = ui.interact(r, ui.id().with(("fold", line, rx.depth)), Sense::click());
    let zone = egui::Rect::from_min_max(egui::pos2(row.left() - 26.0, row.top()), row.max);
    if folded || resp.hovered() || ui.rect_contains_pointer(zone) {
        crate::icons::draw(ui.painter(), r, if folded { "chev-right" } else { "chev-down" }, if resp.hovered() { rx.p.text } else { rx.p.faint });
    }
    if resp.clicked() {
        out.push(Click::Fold(line));
    }
}

/// Width of one list nesting level.
const LIST_STEP: f32 = 26.0;

/// Nesting level of a line: a tab or four spaces per level (two spaces count as one, too).
pub fn list_level(line: &str) -> usize {
    let cols: usize = line.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum();
    cols.div_ceil(4).max(if cols > 0 { 1 } else { 0 }).min(cols.div_ceil(2))
}

/// Thin vertical lines below the bullets of the parent levels, so nested items show
/// where they belong. Drawn per row; consecutive rows join into one line.
fn indent_guides(ui: &egui::Ui, row: egui::Rect, level: usize, p: &Pal) {
    let gap = ui.spacing().item_spacing.y;
    for k in 0..level {
        let x = (row.left() + k as f32 * LIST_STEP + 11.0).round() + 0.5;
        ui.painter().vline(x, (row.top() - gap)..=row.bottom(), Stroke::new(1.0, p.border));
    }
}

/// Render `lines`; the first one has index `first` in the note.
pub fn render(ui: &mut egui::Ui, lines: &[&str], first: usize, rx: &Rx, out: &mut Vec<Click>) {
    let (p, size) = (rx.p, rx.size);
    let mut i = 0;
    if lines.first() == Some(&"---") && first == 0 {
        if let Some(e) = lines[1..].iter().position(|l| *l == "---") {
            // front matter shown as properties
            egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(crate::i18n::tr("Properties")).size(size * 0.8).color(p.muted));
                for l in &lines[1..e + 1] {
                    // the key as YAML reads it: `"order:status": next` is named order:status
                    let (k, v) = crate::props::key_of(l).map_or((l.to_string(), ""), |(k, at)| (k, &l[at + 1..]));
                    ui.horizontal(|ui| {
                        ui.add_sized([140.0, 20.0], egui::Label::new(RichText::new(k.trim()).size(size * 0.85).color(p.muted)));
                        ui.add(egui::Label::new(RichText::new(v.trim()).size(size * 0.85)).wrap());
                    });
                }
            });
            ui.add_space(8.0);
            i = e + 2;
        }
    }
    // scroll to rx.scroll_line once the element holding it is drawn
    let mut prev: Option<(usize, f32)> = None;
    let scroll = |ui: &mut egui::Ui, prev: Option<(usize, f32)>, end: usize| {
        if let (Some((s, top)), Some(t)) = (prev, rx.scroll_line) {
            if (s..end.max(s + 1)).contains(&t) {
                let r = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top().max(top + 1.0));
                ui.scroll_to_rect(r, Some(Align::TOP));
            }
        }
    };
    while i < lines.len() {
        scroll(ui, prev, first + i);
        prev = Some((first + i, ui.cursor().top()));
        let line = lines[i];
        let t = line.trim_start();
        let level = list_level(line);
        let indent = level as f32 * LIST_STEP;
        let li = first + i;
        // folded: skip what the fold hides (needs the whole note)
        let folded = rx.folded.contains(&li);
        let skip_to = if folded && !rx.lines.is_empty() { Some(fold_end(rx.lines, li).saturating_sub(first).max(i + 1)) } else { None };
        let foldable = rx.depth == 0 && !rx.lines.is_empty() && fold_end(rx.lines, li) > li + 1;
        if t.starts_with("```") {
            let lang = t.trim_start_matches('`').trim().to_string();
            let mut code = vec![];
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            if lang == "base" {
                if let Some(b) = rx.base {
                    egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        b(ui, &code.join("\n"), None, out);
                    });
                    ui.add_space(4.0);
                    i += 1;
                    continue;
                }
            }
            if lang == "mermaid" {
                let src = code.join("\n");
                let ok = egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| crate::mermaid::draw(ui, &src, p)).inner;
                if ok {
                    ui.add_space(4.0);
                    i += 1;
                    continue;
                }
            }
            if lang == "math" {
                ui.vertical_centered(|ui| ui.label(RichText::new(crate::mathtext::to_text(&code.join(" "))).size(size * 1.15).italics()));
                i += 1;
                continue;
            }
            egui::Frame::new().fill(p.code_bg).corner_radius(4.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !lang.is_empty() {
                    ui.label(RichText::new(lang).size(size * 0.7).color(p.faint));
                }
                ui.label(RichText::new(code.join("\n")).monospace().size(size * 0.88));
            });
            ui.add_space(4.0);
        } else if let Some(m) = t.strip_prefix("$$") {
            // display math: $$ ... $$ on one or more lines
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
            ui.add_space(4.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(crate::mathtext::to_text(&src.join(" "))).size(size * 1.15).italics()));
            ui.add_space(4.0);
        } else if let Some((lvl, h)) = heading(line) {
            ui.add_space(size * 0.5);
            let r = ui.scope(|ui| inline(ui, h, size * HSCALE[lvl], true, rx, out)).response;
            if foldable {
                fold_arrow(ui, r.rect, li, folded, rx, out);
            }
            if let Some(k) = skip_to {
                i = k;
                continue;
            }
        } else if t == "---" || t == "***" || t == "___" {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
        } else if let Some(def) = t.strip_prefix("[^").and_then(|x| x.split_once("]:")) {
            // footnote definition
            let n = footnote_num(rx.lines, def.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}.", if n > 0 { n.to_string() } else { def.0.to_string() })).size(size * 0.85).color(p.muted));
                inline(ui, def.1.trim(), size * 0.85, false, rx, out);
            });
        } else if let Some((target, w)) = embed(t) {
            // ![[File.base]] or ![[File.base#View]], ![[Note#Heading]], ![[Note#^block]]
            let (file_part, frag) = target.split_once('#').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((target.clone(), None));
            if file_part.to_lowercase().ends_with(".base") {
                match ((rx.resolve)(&file_part), rx.base) {
                    (Some(rel), Some(b)) => {
                        let text = std::fs::read_to_string(rx.vault.join(&rel)).unwrap_or_default();
                        egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            b(ui, &text, frag.as_deref(), out);
                        });
                    }
                    _ => {
                        ui.label(RichText::new(format!("“{file_part}” could not be found.")).size(size * 0.9).color(p.muted).italics());
                    }
                }
                i += 1;
                continue;
            }
            match (rx.resolve)(&file_part) {
                Some(rel) if is_image(&rel.to_string_lossy()) => {
                    let w = w.unwrap_or(f32::INFINITY).min(ui.available_width());
                    let uri = format!("file://{}", rx.vault.join(&rel).display());
                    ui.add(egui::Image::new(uri).max_width(w).corner_radius(4.0));
                }
                Some(rel) if is_media(&rel.to_string_lossy()) => {
                    crate::media::embed(ui, &rx.vault.join(&rel), p);
                }
                Some(rel) if rel.extension().is_some_and(|e| e == "md") && rx.depth < 1 => {
                    let text = std::fs::read_to_string(rx.vault.join(&rel)).unwrap_or_default();
                    let r = egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 0, top: 4, bottom: 4 }).show(ui, |ui| {
                        let name = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                        let title = match &frag {
                            Some(f) => format!("{name} > {}", f.trim_start_matches('^')),
                            None => name,
                        };
                        if ui.add(egui::Label::new(bold(RichText::new(title).size(size * 1.1).color(p.accent))).sense(Sense::click())).clicked() {
                            out.push(Click::Link(target.clone()));
                        }
                        let ls: Vec<&str> = text.split('\n').collect();
                        // a heading or block embeds just that part
                        let body = crate::props::parse(&text).map_or(0, |(_, s)| s).min(ls.len());
                        let (s, e) = frag.as_deref().and_then(|f| section(&ls, f)).unwrap_or((body, ls.len()));
                        let sub = Rx { depth: rx.depth + 1, lines: &ls, folded: &[], scroll_line: None, ..*rx };
                        render(ui, &ls[s..e], s, &sub, &mut vec![]);
                    });
                    let r = r.response.rect;
                    ui.painter().vline(r.left() + 2.0, r.y_range(), Stroke::new(2.0, p.accent));
                }
                _ => {
                    ui.label(RichText::new(format!("“{target}” could not be found.")).size(size * 0.9).color(p.muted).italics());
                }
            }
        } else if t.starts_with('|') {
            let mut rows: Vec<Vec<String>> = vec![];
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                let cells: Vec<String> = lines[i].trim().trim_matches('|').split('|').map(|c| c.trim().to_string()).collect();
                if !cells.iter().all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':'))) {
                    rows.push(cells);
                }
                i += 1;
            }
            i -= 1;
            egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
                let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1) as f32;
                let colw = ((ui.available_width() - 18.0 * cols) / cols).clamp(60.0, 240.0);
                egui::Grid::new(("table", first + i)).spacing([18.0, 8.0]).min_col_width(colw).show(ui, |ui| {
                    for (r, row) in rows.iter().enumerate() {
                        for c in row {
                            ui.scope(|ui| inline(ui, c, size * 0.95, r == 0, rx, out));
                        }
                        ui.end_row();
                    }
                });
            });
            ui.add_space(4.0);
        } else if let Some(q) = t.strip_prefix('>').map(|q| q.strip_prefix(' ').unwrap_or(q)).filter(|q| q.starts_with("[!")) {
            // callout: > [!note] Title; "[!note]-" starts it folded, "+" open
            let (kind, title) = q[2..].split_once(']').unwrap_or((&q[2..], ""));
            let (title, start_folded) = match title.strip_prefix('-') {
                Some(t) => (t, true),
                None => (title.strip_prefix('+').unwrap_or(title), false),
            };
            let title = if title.trim().is_empty() { kind.to_string() } else { title.trim().to_string() };
            let mut body = vec![];
            while i + 1 < lines.len() && lines[i + 1].trim_start().starts_with('>') {
                i += 1;
                body.push(lines[i].trim_start()[1..].trim_start());
            }
            let closed = start_folded != folded;
            egui::Frame::new().fill(p.accent.gamma_multiply(0.12)).corner_radius(4.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let r = ui.label(bold(RichText::new(title).size(size).color(p.accent)));
                if !body.is_empty() && rx.depth == 0 {
                    let ar = egui::Rect::from_min_size(egui::pos2(r.rect.right() + 6.0, r.rect.center().y - 8.0), Vec2::splat(16.0));
                    let resp = ui.interact(ar, ui.id().with(("callout", li)), Sense::click());
                    crate::icons::draw(ui.painter(), ar, if closed { "chev-right" } else { "chev-down" }, p.accent);
                    if resp.clicked() {
                        out.push(Click::Fold(li));
                    }
                }
                if !closed {
                    for b in body {
                        inline(ui, b, size, false, rx, out);
                    }
                }
            });
            ui.add_space(4.0);
        } else if let Some(q) = t.strip_prefix('>') {
            let q = q.strip_prefix(' ').unwrap_or(q);
            let r = egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 4, top: 2, bottom: 2 }).show(ui, |ui| {
                inline(ui, q, size, false, rx, out);
            });
            let r = r.response.rect;
            ui.painter().vline(r.left() + 2.0, r.y_range(), Stroke::new(2.0, p.accent));
        } else if let Some(Task { done, body, .. }) = task(t) {
            let body = body.trim_start();
            let r = ui.horizontal(|ui| {
                ui.add_space(indent);
                let mut c = done;
                if ui.checkbox(&mut c, "").changed() {
                    out.push(Click::Task(li));
                }
                if done {
                    inline_styled(ui, body, size, false, true, rx, out);
                } else {
                    inline(ui, body, size, false, rx, out);
                }
            });
            indent_guides(ui, r.response.rect, level, p);
            if foldable {
                fold_arrow(ui, r.response.rect.with_min_x(r.response.rect.left() + indent), li, folded, rx, out);
            }
            if let Some(k) = skip_to {
                i = k;
                continue;
            }
        } else if let Some(body) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
            let r = ui.horizontal(|ui| {
                ui.add_space(indent + 8.0);
                let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, size * 1.5), Sense::hover());
                ui.painter().circle_filled(r.left_center() + Vec2::new(3.0, 0.0), 2.5, if folded { p.accent } else { p.faint });
                inline(ui, body, size, false, rx, out);
            });
            indent_guides(ui, r.response.rect, level, p);
            if foldable {
                fold_arrow(ui, r.response.rect.with_min_x(r.response.rect.left() + indent + 8.0), li, folded, rx, out);
            }
            if let Some(k) = skip_to {
                i = k;
                continue;
            }
        } else if let Some(dot) = t.find(". ").filter(|d| *d > 0 && *d < 4 && t[..*d].bytes().all(|b| b.is_ascii_digit())) {
            let r = ui.horizontal(|ui| {
                ui.add_space(indent + 4.0);
                ui.add_sized([20.0, size * 1.5], egui::Label::new(RichText::new(&t[..dot + 1]).size(size).color(p.muted)));
                inline(ui, &t[dot + 2..], size, false, rx, out);
            });
            indent_guides(ui, r.response.rect, level, p);
            if foldable {
                fold_arrow(ui, r.response.rect.with_min_x(r.response.rect.left() + indent + 4.0), li, folded, rx, out);
            }
            if let Some(k) = skip_to {
                i = k;
                continue;
            }
        } else if t.is_empty() {
            ui.add_space(size * 0.6);
        } else if t.starts_with('^') && t.len() > 1 && t[1..].chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            // a lone block id belongs to the block above; nothing to show
        } else {
            inline(ui, line, size, false, rx, out);
        }
        i += 1;
    }
    scroll(ui, prev, first + lines.len());
}

#[cfg(test)]
mod tests {
    use super::*;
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
    /// Nothing may be wider than the column: every element wraps long text.
    #[test]
    fn long_lines_wrap() {
        let long = "word ".repeat(80);
        let samples = [
            format!("{long}"),
            format!("- [x] {long}"),
            format!("- [ ] {long}"),
            format!("- {long}"),
            format!("\t\t- {long}"),
            format!("12. {long}"),
            format!("> {long}"),
            format!("> [!note] {long}\n> {long}"),
            format!("# {long}"),
            format!("[^1]: {long}"),
            format!("text[^1] **{long}** ==mark== `code` [[A link|{long}]]"),
            format!("```\n{long}\n```"),
            format!("$$\n{long}\n$$"),
            format!("---\ntitle: {long}\n---\nbody"),
        ];
        let p = pal(true);
        let vault = std::path::PathBuf::new();
        let resolve = |_: &str| None;
        for sample in samples {
            let ctx = egui::Context::default();
            let lines: Vec<&str> = sample.split('\n').collect();
            let mut width = 0.0;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.allocate_ui(Vec2::new(300.0, 10_000.0), |ui| {
                    ui.set_width(300.0);
                    let rx = Rx { lines: &lines, ..Rx::new(&p, 16.0, &vault, &resolve) };
                    let start = ui.min_rect().left();
                    render(ui, &lines, 0, &rx, &mut vec![]);
                    width = ui.min_rect().right() - start;
                });
            });
            out.textures_delta.clear();
            assert!(width <= 301.0, "{width} wide: {}", &sample[..30.min(sample.len())]);
        }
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
}
