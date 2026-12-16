//! File ▸ Export To PDF: the note's text as a simple A4 PDF (headings, paragraphs, lists,
//! quotes, code), written directly with the PDF base fonts.
// ponytail: text only with the 14 standard fonts (Latin-1 characters); pictures, tables as
// text and non-Latin scripts would need an embedded font and a layout engine.

const W: f32 = 595.0;
const H: f32 = 842.0;
const MARGIN: f32 = 56.0;

/// A character in the fonts' WinAnsi encoding (`?` if it has none).
fn win_ansi(c: char) -> u8 {
    match c {
        ' '..='~' => c as u8,
        '\t' => b' ', // outside code a tab is a gap between words
        '\u{a0}'..='\u{ff}' => c as u32 as u8,
        '€' => 0x80,
        '…' => 0x85,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '™' => 0x99,
        _ => b'?',
    }
}

fn pdf_string(s: &str) -> String {
    let mut out = String::from("(");
    for c in s.chars() {
        match win_ansi(c) {
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b'\\' => out.push_str("\\\\"),
            b if b < 128 => out.push(b as char),
            b => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out.push(')');
    out
}

/// How many times `c` is repeated at the start of `r`.
fn run(r: &str, c: char) -> usize {
    r.len() - r.trim_start_matches(c).len()
}

/// A code span at the start of `r` (which starts with backticks): where its contents are and
/// where it ends. It ends with as many backticks as it began with.
fn code(r: &str) -> Option<(std::ops::Range<usize>, usize)> {
    let n = run(r, '`');
    closes(&r[n..], n).map(|a| (n..n + a, n + a + n))
}

/// Where in `t` a code span opened by `n` backticks is closed: at a run of just as many.
fn closes(t: &str, n: usize) -> Option<usize> {
    let mut i = 0;
    while let Some(a) = t[i..].find('`').map(|a| a + i) {
        let m = run(&t[a..], '`');
        if m == n {
            return Some(a);
        }
        i = a + m;
    }
    None
}

/// A line that goes on with the paragraph before it: text that begins nothing of its own.
fn goes_on(t: &str) -> bool {
    !(t.is_empty()
        || t.starts_with(['|', '>'])
        || crate::md::Fence::opens(t)
        || t == "---"
        || t == "***")
        && !t.split_once(['.', ')']).is_some_and(|(n, rest)| {
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && rest.starts_with(' ')
        })
        && crate::md::heading(t).is_none()
        && crate::md::task(t).is_none()
        && !["- ", "* ", "+ "].iter().any(|m| t.starts_with(m))
}

/// Where in `t` (the text after an opening `d` times `c`) the emphasis is closed: by as many,
/// right after something that is no space, with `ok` what follows them. Escaped characters and
/// code are passed over; of a longer run the last `d` close (`***both***`).
fn closer(t: &str, c: char, d: usize, ok: impl Fn(Option<char>) -> bool) -> Option<usize> {
    let mut i = 0;
    while let Some(ch) = t[i..].chars().next() {
        let r = &t[i..];
        if ch == '\\' {
            i += 1 + r[1..].chars().next().map_or(0, char::len_utf8);
        } else if ch == '`' {
            i += code(r).map_or(run(r, '`'), |(_, end)| end);
        } else if ch == c {
            let n = run(r, c);
            // a pair inside single marks is a bold of its own
            if n >= d
                && (d == 2 || n % 2 == 1)
                && i > 0
                && !t[..i].ends_with(char::is_whitespace)
                && ok(t[i + n..].chars().next())
            {
                return Some(i + n - d);
            }
            i += n;
        } else {
            i += ch.len_utf8();
        }
    }
    None
}

/// Inline Markdown reduced to plain text. Only what is markup is taken away: the marks around
/// emphasis that opens before and closes after something that is no space, the backticks
/// around code (what is in it stays as written), the backslash of an escape, and of a link
/// all but its label. Everything else is the text: `2 * 3 * 4`, `2*3*4`, `snake_case_name`,
/// `*args, **kwargs`, `a == b`.
///
/// Code may go on over the lines of a paragraph, as the links are read (`md::links`):
/// `after` are the lines the paragraph still has, and `open` the backticks of code begun on a
/// line before and not yet closed (none: 0). Code is only begun where one of these lines closes
/// it; backticks that nothing closes are text, and what comes after the paragraph is not theirs.
// ponytail: the rules of the note view, not all of CommonMark; `__init__` is bold there and
// here, and `f(a)==g(b)==h` a highlight. Code that has to stay code goes in backticks.
fn plain(s: &str, after: &[&str], open: &mut usize) -> String {
    let mut out = String::new();
    let mut i = 0;
    if *open > 0 {
        // in code from a line before: as written, up to where it is closed
        let Some(a) = closes(s, *open) else {
            return s.to_string();
        };
        out.push_str(&s[..a]);
        i = a + *open;
        *open = 0;
    }
    while let Some(c) = s[i..].chars().next() {
        let r = &s[i..];
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        if c == '\\' {
            if let Some(n) = r[1..].chars().next().filter(char::is_ascii_punctuation) {
                out.push(n);
                i += 2;
                continue;
            }
        } else if c == '`' {
            let Some((at, end)) = code(r) else {
                let n = run(r, '`');
                // ponytail: looks through the rest of the paragraph for each run that its line
                // does not close; a paragraph is short
                if after.iter().any(|l| closes(l, n).is_some()) {
                    out.push_str(&r[n..]);
                    *open = n;
                    return out;
                }
                out.push_str(&r[..n]);
                i += n;
                continue;
            };
            // one space of padding is not part of the code: `` ` ``
            let t = &r[at];
            out.push_str(
                t.strip_prefix(' ')
                    .and_then(|x| x.strip_suffix(' '))
                    .filter(|x| !x.trim().is_empty())
                    .unwrap_or(t),
            );
            i += end;
            continue;
        } else if r.starts_with("[[") {
            // as the note shows it: [[target|label]] -> the label as written, [[Note#Part]] ->
            // "Note > Part", [[#Part]] -> "Part", [[target]] -> target
            if let Some(e) = r.find("]]") {
                let inner = &r[2..e];
                out.push_str(&crate::md::wiki_parts(inner).1);
                i += e + 2;
                continue;
            }
        } else if c == '[' {
            // [text](url) -> text
            if let Some(m) = r.find("](").filter(|m| !r[1..*m].contains('['))
                && let Some(e) = r[m..].find(')')
            {
                out.push_str(&plain(&r[1..m], &[], &mut 0));
                i += m + e + 1;
                continue;
            }
        } else if matches!(c, '*' | '_' | '~' | '=') {
            let n = run(r, c);
            let d = if n >= 2 { 2 } else { 1 };
            let before = word(s[..i].chars().next_back());
            // an underscore inside a word is a letter of it; the others are no marks when they
            // stand between two words or numbers on both ends (`2*3*4`, `a==b && c==d`)
            let ok = |after: Option<char>| {
                if c == '_' {
                    !before && !word(after)
                } else {
                    !(before && word(after))
                }
            };
            if (d == 2 || matches!(c, '*' | '_'))
                && r[d..].starts_with(|c: char| !c.is_whitespace())
                && let Some(e) = closer(&r[d..], c, d, ok)
            {
                out.push_str(&plain(&r[d..d + e], &[], &mut 0));
                i += d + e + d;
                continue;
            }
            // no marks: the whole run is text
            out.push_str(&r[..n]);
            i += n;
            continue;
        }
        out.push(c);
        i += c.len_utf8();
    }
    out
}

#[derive(Clone, Copy)]
enum Font {
    Regular,
    Bold,
    Mono,
}

/// Lines of the PDF: (font, size, indent, text, space before)
fn layout(title: &str, md: &str) -> Vec<(Font, f32, f32, String, f32)> {
    let mut out = vec![(Font::Bold, 22.0, 0.0, title.to_string(), 0.0)];
    let body = crate::props::parse(md).map_or(0, |(_, s)| s);
    let mut code = crate::md::Fence::default();
    let lines: Vec<&str> = md
        .split('\n')
        .skip(body)
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut open = 0; // backticks of inline code that goes on in the next line
    let mut end = 0; // where the paragraph of the line at hand ends
    for (i, line) in lines.iter().copied().enumerate() {
        let t = line.trim_start();
        if !goes_on(t) {
            open = 0;
        }
        // the lines the paragraph of this line still has (looked for once a paragraph)
        if end <= i {
            end = lines[i + 1..]
                .iter()
                .position(|l| !goes_on(l.trim_start()))
                .map_or(lines.len(), |n| i + 1 + n);
        }
        let after = &lines[i + 1..end];
        let mut plain = |s: &str| plain(s, after, &mut open);
        let indent = (line.len() - t.len()) as f32 * 4.0;
        let inside = code.open();
        if code.take(line) {
            // (the lines that open and close a block are not printed)
            if inside && code.open() {
                out.push((Font::Mono, 9.5, 12.0, untab(line), 0.0));
            }
            continue;
        }
        if let Some((lvl, h)) = crate::md::heading(t) {
            out.push((
                Font::Bold,
                [0.0, 18.0, 15.5, 13.5, 12.0, 11.0, 11.0][lvl],
                0.0,
                self::plain(h, &[], &mut 0),
                10.0,
            ));
        } else if let Some(k) = crate::md::task(t) {
            out.push((
                Font::Regular,
                11.0,
                indent + 8.0,
                format!(
                    "{} {}",
                    if k.done { "[x]" } else { "[  ]" },
                    plain(k.body.trim_start())
                ),
                2.0,
            ));
        } else if let Some(r) = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| t.strip_prefix("+ "))
        {
            out.push((
                Font::Regular,
                11.0,
                indent + 8.0,
                format!("•  {}", plain(r)),
                2.0,
            ));
        } else if let Some(r) = t.strip_prefix('>') {
            out.push((
                Font::Regular,
                11.0,
                16.0,
                plain(r.trim_start().strip_prefix("[!").unwrap_or(r.trim_start())),
                2.0,
            ));
        } else if t == "---" || t == "***" {
            out.push((Font::Regular, 11.0, 0.0, "—".repeat(20), 6.0));
        } else if t.is_empty() {
            out.push((Font::Regular, 6.0, 0.0, String::new(), 0.0));
        } else {
            out.push((Font::Regular, 11.0, indent, plain(t), 2.0));
        }
    }
    out
}

/// Tabs as spaces up to the next multiple of four columns (the base fonts have no tab).
fn untab(s: &str) -> String {
    let mut out = String::new();
    let mut col = 0;
    for c in s.chars() {
        let n = if c == '\t' { 4 - col % 4 } else { 1 };
        out.extend(std::iter::repeat_n(if c == '\t' { ' ' } else { c }, n));
        col += n;
    }
    out
}

#[cfg(test)]
thread_local!(static WRAP_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// Counts the characters `wrap` looks at or moves (tests hold it to a multiple of the text).
fn work(_n: usize) {
    #[cfg(test)]
    WRAP_WORK.with(|w| w.set(w.get() + _n));
}

/// Word-wrap by an average glyph width (Helvetica ≈ 0.52 em, Courier 0.6 em).
/// Code (`mono`) keeps every column and is cut at the edge like a terminal does.
/// Every character is counted once and written once, however long a word without a space is.
fn wrap(text: &str, size: f32, width: f32, mono: bool) -> Vec<String> {
    let per = size * if mono { 0.6 } else { 0.52 };
    let max = ((width / per) as usize).max(10);
    if mono {
        let cs: Vec<char> = text.chars().collect();
        return if cs.is_empty() {
            vec![String::new()]
        } else {
            cs.chunks(max).map(|c| c.iter().collect()).collect()
        };
    }
    let mut lines = vec![];
    let mut cur = String::new();
    let mut n = 0; // characters in `cur`
    for word in text.split(' ') {
        let len = word.chars().count();
        work(len);
        if n > 0 && n + 1 + len > max {
            lines.push(std::mem::take(&mut cur));
            n = 0;
        }
        if n > 0 {
            cur.push(' ');
            n += 1;
        }
        if n + len <= max {
            cur.push_str(word);
            n += len;
            work(len);
            continue;
        }
        // a word longer than a line (it starts one) is cut at the edge
        for c in word.chars() {
            if n == max {
                lines.push(std::mem::take(&mut cur));
                n = 0;
            }
            cur.push(c);
            n += 1;
            work(1);
        }
    }
    lines.push(cur);
    lines
}

/// The PDF file for a note.
pub fn pdf(title: &str, md: &str) -> Vec<u8> {
    pdf_of(&[(title, md)])
}

/// One PDF file for several notes (title, text), each beginning on a page of its own.
pub fn pdf_of(notes: &[(&str, &str)]) -> Vec<u8> {
    // page contents
    let mut pages: Vec<String> = vec![String::new()];
    let mut y = H - MARGIN;
    let lines = notes.iter().enumerate().flat_map(|(i, (title, md))| {
        layout(title, md)
            .into_iter()
            .enumerate()
            .map(move |(l, line)| (i > 0 && l == 0, line))
    });
    for (new_page, (font, size, indent, text, before)) in lines {
        if new_page {
            pages.push(String::new());
            y = H - MARGIN;
        }
        let mono = matches!(font, Font::Mono);
        y -= before;
        for l in wrap(&text, size, W - 2.0 * MARGIN - indent, mono) {
            let lh = size * 1.4;
            if y - lh < MARGIN {
                pages.push(String::new());
                y = H - MARGIN;
            }
            y -= lh;
            let f = match font {
                Font::Regular => "F1",
                Font::Bold => "F2",
                Font::Mono => "F3",
            };
            pages.last_mut().unwrap().push_str(&format!(
                "BT /{f} {size} Tf {:.1} {:.1} Td {} Tj ET\n",
                MARGIN + indent,
                y,
                pdf_string(&l)
            ));
        }
    }
    // objects: 1 catalog, 2 pages, 3-5 fonts, then (content, page) per page
    let n = pages.len();
    let mut objs: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {n} >>",
            (0..n)
                .map(|i| format!("{} 0 R", 7 + 2 * i))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".into(),
    ];
    for (i, content) in pages.iter().enumerate() {
        objs.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {} 0 R >>", 6 + 2 * i));
    }
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn readable_pdf() {
        let md = "---\na: 1\n---\n# Plan\n\nSome **bold** text with [[Other|a link]] and (parens).\n\n- one\n- [x] done\n\n```\ncode\n```\n".to_string() + &"Long line of words. ".repeat(400);
        let bytes = super::pdf("Plan", &md);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        let pdf = hayro::hayro_syntax::Pdf::new(bytes).expect("parses");
        assert!(pdf.pages().len() >= 2);
        assert_eq!(super::plain("**b** [[X|y]] [t](u)", &[], &mut 0), "b y t");
    }

    /// The text of each line the PDF shows, with whether it is set in the code font.
    fn shown(bytes: &[u8]) -> Vec<(bool, String)> {
        let text = String::from_utf8_lossy(bytes);
        let mut out = vec![];
        for l in text.lines().filter(|l| l.starts_with("BT /")) {
            let (a, e) = (
                l.find(" Td (").expect("text") + 5,
                l.rfind(") Tj ET").expect("text"),
            );
            out.push((
                l.starts_with("BT /F3 "),
                l[a..e]
                    .replace("\\(", "(")
                    .replace("\\)", ")")
                    .replace("\\\\", "\\"),
            ));
        }
        out
    }

    #[test]
    fn code_keeps_its_whitespace_and_prose_still_wraps() {
        let wide = format!(
            "    let table = [{}];  // end",
            (0..40).map(|i| format!("{i:>4},  ")).collect::<String>()
        );
        let prose = "Plain words wrap as before. ".repeat(12);
        let md = format!(
            "Two  spaces   stay\tapart.\n\n```rust\nfn main() {{\n    if a  ==  b {{\n\tx\t= (1);\n\t\tdeep();  \n  \n\n{wide}\n    }}\r\n}}\n```\n\n{}\n",
            prose.trim_end()
        );
        let bytes = super::pdf("Code", &md);
        hayro::hayro_syntax::Pdf::new(bytes.clone()).expect("parses");
        let lines = shown(&bytes);
        let code: Vec<&str> = lines.iter().filter(|l| l.0).map(|l| l.1.as_str()).collect();
        // indentation, repeated spaces, tabs to the next stop, trailing and blank-only lines
        assert_eq!(
            code[..6],
            [
                "fn main() {",
                "    if a  ==  b {",
                "    x   = (1);",
                "        deep();  ",
                "  ",
                ""
            ]
        );
        assert_eq!(
            code[code.len() - 2..],
            ["    }", "}"],
            "a line ending of the file is not text"
        );
        // a line too long for the page is cut, with nothing dropped or added at the cuts
        let cut = &code[6..code.len() - 2];
        assert!(
            cut.len() > 1 && cut.iter().all(|l| l.chars().count() <= 82),
            "{cut:?}"
        );
        assert_eq!(cut.concat(), wide);

        let text: Vec<&str> = lines
            .iter()
            .filter(|l| !l.0)
            .map(|l| l.1.as_str())
            .collect();
        assert_eq!(text[1], "Two  spaces   stay apart.");
        let wrapped: Vec<&str> = text
            .iter()
            .copied()
            .filter(|l| l.starts_with("Plain") || l.ends_with("before.") || l.contains(" wrap "))
            .collect();
        assert!(
            wrapped.len() > 1
                && wrapped
                    .iter()
                    .all(|l| l.chars().count() <= 84 && *l == l.trim()),
            "{wrapped:?}"
        );
        assert_eq!(wrapped.join(" "), prose.trim_end());
    }

    /// Audit 6. Every `*`, `_`, `=`, `~` and backtick was taken out of the text, and a backslash
    /// left in: a product lost its sign, a name its underscores, code its operators.
    #[test]
    fn only_markup_is_taken_out_of_the_text() {
        let same = [
            "2 * 3 * 4 = 24",
            "2*3*4 and 2**3**2",
            "snake_case_name, _private_var and my__dunder__name",
            "def f(*args, **kwargs)",
            "int *p, *q; char * a",
            "if a == b && c==d || e != f",
            "a ~~ b ~~ c, ~x~ and x == y == z",
            "A * alone, ** alone, _ alone, a lone ` and an open *star",
            "C:\\dir\\file and [not a link] (here)",
        ];
        let pairs = [
            // what was right stays as it was
            (
                "Some **bold**, __bold__, *it*, _it_, ==mark== and ~~gone~~.",
                "Some bold, bold, it, it, mark and gone.",
            ),
            (
                "***both*** and **a *b* c** and *a **b** c*",
                "both and a b c and a b c",
            ),
            (
                "[[Other|a link]], [[Note#Part]], [[Plain]] and [text](http://x.y/a_b*c)",
                "a link, Note > Part, Plain and text",
            ),
            (
                "[**bold** label](u) and [a] then [b](u)",
                "bold label and [a] then b",
            ),
            // code is text as written, whatever is in it
            (
                "`a * b * c`, `__init__`, `[[x]]` and `**p`",
                "a * b * c, __init__, [[x]] and **p",
            ),
            ("``a ` b`` and `` ` `` and `x\\*y`", "a ` b and ` and x\\*y"),
            ("*see `a*b` here*", "see a*b here"),
            // an escape is the character it escapes
            (
                "\\*not it\\*, 2 \\* 3, \\_x\\_, \\`tick\\`, \\[\\[no\\]\\] and \\\\",
                "*not it*, 2 * 3, _x_, `tick`, [[no]] and \\",
            ),
            ("*a \\* b* and \\[t](u)", "a * b and [t](u)"),
            // markup beside what is none
            (
                "**Area** = 2 * r * h_max, *about* 3*4",
                "Area = 2 * r * h_max, about 3*4",
            ),
        ];
        let md: String = same
            .iter()
            .copied()
            .chain(pairs.iter().map(|p| p.0))
            .map(|l| format!("{l}\n\n"))
            .collect();
        let bytes = super::pdf("T", &md);
        hayro::hayro_syntax::Pdf::new(bytes.clone()).expect("parses");
        let lines: Vec<String> = shown(&bytes)
            .into_iter()
            .skip(1)
            .map(|l| l.1)
            .filter(|l| !l.is_empty())
            .collect();
        let want: Vec<&str> = same
            .iter()
            .copied()
            .chain(pairs.iter().map(|p| p.1))
            .collect();
        assert_eq!(lines, want);
        // in a heading, a list item, a task and a quote too
        let bytes = super::pdf(
            "T",
            "# 2 * 3 * `x_y`\n- a_b * c_d *it*\n- [ ] f(*args) \\*\n> x * y * z",
        );
        let lines: Vec<String> = shown(&bytes).into_iter().skip(1).map(|l| l.1).collect();
        assert_eq!(
            lines,
            [
                "2 * 3 * x_y",
                "\\225  a_b * c_d it",
                "[  ] f(*args) *",
                "x * y * z"
            ]
        );
    }

    /// Review of audit 6. A label with `#` in it was read as a place in a note, and code that
    /// goes on in the next line of its paragraph kept its backticks and lost what was in it.
    #[test]
    fn labels_are_as_written_and_code_goes_on_over_a_line_break() {
        let text = |md: &str| -> Vec<String> {
            let bytes = super::pdf("T", md);
            hayro::hayro_syntax::Pdf::new(bytes.clone()).expect("parses");
            shown(&bytes)
                .into_iter()
                .skip(1)
                .map(|l| format!("{}{}", if l.0 { "code: " } else { "" }, l.1))
                .collect()
        };
        // a label is what was written; only a link without one says where it goes
        assert_eq!(
            text(
                "[[Guide|C# reference]], [[Guide#Part|F# *and* a_b]], [[Guide#Part]], [[#Part]], [[Guide#^block]], [[#^block]] and [[Guide]]"
            ),
            ["C# reference, F# *and* a_b, Guide > Part, Part, Guide > block, block and Guide"]
        );

        // code over a line break: each line as written, on its own line as before
        assert_eq!(
            text("See `call on line one\n__init__ * x` and *it*.\nThen **bold**."),
            ["See call on line one", "__init__ * x and it.", "Then bold."]
        );
        // over several lines, with more backticks, from a list item, a task and a quote
        assert_eq!(
            text(
                "a ``one ` *x*\n  two_b_c **y**\nthree`` *z* `q`\n\n- item `a_b\n  c * d * e` *f*\n- [ ] task `g\n==h==` ==i==\n> quote `j\n~~k~~` ~~l~~"
            ),
            [
                "a one ` *x*",
                "two_b_c **y**",
                "three z q",
                "",
                "\\225  item a_b",
                "c * d * e f",
                "[  ] task g",
                "==h== i",
                "quote j",
                "~~k~~ l"
            ]
        );
        assert_eq!(text("# Head `\nbody __bold__`"), ["Head `", "body bold`"]);
        assert_eq!(
            text("open `\n1. item __bold__`"),
            ["open `", "1. item bold`"]
        );
        assert_eq!(text("> [[Guide|C#]] and [label](url)"), ["C# and label"]);
        // one line closes and opens again
        assert_eq!(text("`a\nb` *c* `d_\n_e` f"), ["a", "b c d_", "_e f"]);

        // nothing closes it in its paragraph: the backtick is text, and so it is in the next
        // paragraph, whose markup is read as ever
        assert_eq!(
            text("an open ` and *it*\nmore __here__\n\nnext *one* `x` and ` too\n\nlast *p*`"),
            [
                "an open ` and it",
                "more here",
                "",
                "next one x and ` too",
                "",
                "last p`"
            ]
        );
        // a paragraph ends where something else begins, and code with it
        for (stop, shows) in [
            ("# Head *h*`", "Head h`"),
            ("- item *h*`", "\\225  item h`"),
            ("- [x] done *h*`", "[x] done h`"),
            ("> quote *h*`", "quote h`"),
            ("| cell *h*` |", "| cell h` |"),
            ("---\n*h*`", &format!("{}\nh`", "\\227".repeat(20))),
        ] {
            let mut want = vec!["open ` *it*".replace("*it*", "it")];
            want.extend(shows.split('\n').map(String::from));
            assert_eq!(text(&format!("open ` *it*\n{stop}")), want, "{stop:?}");
        }
        // a code block is not inline code, and is not looked into for an end
        assert_eq!(
            text("open ` *it*\n```\na ` b\n```\n*after*`"),
            ["open ` it", "code: a ` b", "after`"]
        );
        assert_eq!(
            text("`` open *it*\nwith ` one\n\n`` and `x` *y*"),
            ["`` open it", "with ` one", "", "`` and x y"]
        );

        // a long paragraph is done in a moment: each line closes the code of the one before,
        // and the three at its end nothing closes
        let long: String = (0..20_000)
            .map(|i| {
                format!(
                    "line {i} *it* `x{}\n",
                    if i == 19_999 { " *y* ```" } else { "" }
                )
            })
            .collect();
        let lines = text(long.trim_end());
        assert_eq!(lines.len(), 20_000);
        assert_eq!(lines[..2], ["line 0 it x", "line 1 *it* x"]);
        assert_eq!(lines[19_999], "line 19999 *it* x y ```");
    }

    /// `wrap` as it was before it counted: the lines it made are the lines to make.
    fn wrap_before(text: &str, max: usize) -> Vec<String> {
        let mut lines = vec![];
        let mut cur = String::new();
        for word in text.split(' ') {
            if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > max {
                lines.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
            while cur.chars().count() > max {
                let rest: String = cur.chars().skip(max).collect();
                lines.push(cur.chars().take(max).collect());
                cur = rest;
            }
        }
        lines.push(cur);
        lines
    }

    #[test]
    fn wrapping_is_linear_and_wraps_as_before() {
        // 11 pt on the full width: 84 characters a line
        let max = 84;
        let long = "é".repeat(max * 3) + "x";
        let texts = [
            String::new(),
            " ".into(),
            "a  b   c ".into(),
            "  lead and trail  ".into(),
            "Plain words wrap as before. ".repeat(40),
            "x".repeat(max),
            "x".repeat(max + 1),
            "x".repeat(max * 2),
            format!("short {long} tail {long}"),
            format!("{} {}", "y".repeat(max - 1), "z".repeat(max * 2 + 5)),
            format!("{}  {}", "y".repeat(max), "z".repeat(3)),
            (0..300).map(|i| "w".repeat(i % 97) + " ").collect(),
        ];
        for t in &texts {
            assert_eq!(
                super::wrap(t, 11.0, super::W - 2.0 * super::MARGIN, false),
                wrap_before(t, max),
                "{t:?}"
            );
        }

        // one unbroken run of prose, through the export itself: the work grows with the text
        let run = |n: usize| {
            let prose = "ab€".repeat(n / 3);
            super::WRAP_WORK.set(0);
            let bytes = super::pdf("T", &prose);
            let work = super::WRAP_WORK.get();
            let lines = shown(&bytes);
            assert_eq!(lines.len(), 1 + (n / 3 * 3).div_ceil(max));
            assert_eq!(
                lines[1..]
                    .iter()
                    .map(|l| l.1.replace("\\200", "€"))
                    .collect::<String>(),
                prose
            );
            work
        };
        let (small, large) = (run(3_000), run(600_000));
        assert!(
            large <= 2 * 600_000 + 100,
            "{large} steps for 600000 characters"
        );
        assert!(
            large <= small * 210,
            "200 times the text took {} times the work",
            large / small
        );
        hayro::hayro_syntax::Pdf::new(super::pdf("T", &"z".repeat(50_000))).expect("parses");
    }
}
