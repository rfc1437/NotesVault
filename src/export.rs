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

/// Inline Markdown reduced to plain text.
fn plain(s: &str) -> String {
    let mut t = s.to_string();
    // [[target|label]] -> label, [[target]] -> target, [text](url) -> text
    while let Some(a) = t.find("[[") {
        let Some(e) = t[a..].find("]]") else { break };
        let inner = t[a + 2..a + e].to_string();
        let label = inner.rsplit('|').next().unwrap_or(&inner).replace('#', " > ");
        t.replace_range(a..a + e + 2, &label);
    }
    while let Some(a) = t.find("](") {
        let Some(open) = t[..a].rfind('[') else { break };
        let Some(close) = t[a..].find(')') else { break };
        let text = t[open + 1..a].to_string();
        t.replace_range(open..a + close + 1, &text);
    }
    for m in ["**", "__", "==", "~~", "`"] {
        t = t.replace(m, "");
    }
    t.replace('*', "")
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
    let mut code = false;
    for line in md.split('\n').skip(body) {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let t = line.trim_start();
        let indent = (line.len() - t.len()) as f32 * 4.0;
        if t.starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            out.push((Font::Mono, 9.5, 12.0, untab(line), 0.0));
        } else if let Some((lvl, h)) = crate::md::heading(t) {
            out.push((Font::Bold, [0.0, 18.0, 15.5, 13.5, 12.0, 11.0, 11.0][lvl], 0.0, plain(h), 10.0));
        } else if let Some(k) = crate::md::task(t) {
            out.push((Font::Regular, 11.0, indent + 8.0, format!("{} {}", if k.done { "[x]" } else { "[  ]" }, plain(k.body.trim_start())), 2.0));
        } else if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
            out.push((Font::Regular, 11.0, indent + 8.0, format!("•  {}", plain(r)), 2.0));
        } else if let Some(r) = t.strip_prefix('>') {
            out.push((Font::Regular, 11.0, 16.0, plain(r.trim_start().trim_start_matches(|c| c == '[' || c == '!').trim_start()), 2.0));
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
        return if cs.is_empty() { vec![String::new()] } else { cs.chunks(max).map(|c| c.iter().collect()).collect() };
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
    // page contents
    let mut pages: Vec<String> = vec![String::new()];
    let mut y = H - MARGIN;
    for (font, size, indent, text, before) in layout(title, md) {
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
            pages.last_mut().unwrap().push_str(&format!("BT /{f} {size} Tf {:.1} {:.1} Td {} Tj ET\n", MARGIN + indent, y, pdf_string(&l)));
        }
    }
    // objects: 1 catalog, 2 pages, 3-5 fonts, then (content, page) per page
    let n = pages.len();
    let mut objs: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", (0..n).map(|i| format!("{} 0 R", 7 + 2 * i)).collect::<Vec<_>>().join(" ")),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".into(),
    ];
    for (i, content) in pages.iter().enumerate() {
        objs.push(format!("<< /Length {} >>\nstream\n{content}endstream", content.len()));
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
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).bytes());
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
        assert_eq!(super::plain("**b** [[X|y]] [t](u)"), "b y t");
    }

    /// The text of each line the PDF shows, with whether it is set in the code font.
    fn shown(bytes: &[u8]) -> Vec<(bool, String)> {
        let text = String::from_utf8_lossy(bytes);
        let mut out = vec![];
        for l in text.lines().filter(|l| l.starts_with("BT /")) {
            let (a, e) = (l.find(" Td (").expect("text") + 5, l.rfind(") Tj ET").expect("text"));
            out.push((l.starts_with("BT /F3 "), l[a..e].replace("\\(", "(").replace("\\)", ")").replace("\\\\", "\\")));
        }
        out
    }

    #[test]
    fn code_keeps_its_whitespace_and_prose_still_wraps() {
        let wide = format!("    let table = [{}];  // end", (0..40).map(|i| format!("{i:>4},  ")).collect::<String>());
        let prose = "Plain words wrap as before. ".repeat(12);
        let md = format!("Two  spaces   stay\tapart.\n\n```rust\nfn main() {{\n    if a  ==  b {{\n\tx\t= (1);\n\t\tdeep();  \n  \n\n{wide}\n    }}\r\n}}\n```\n\n{}\n", prose.trim_end());
        let bytes = super::pdf("Code", &md);
        hayro::hayro_syntax::Pdf::new(bytes.clone()).expect("parses");
        let lines = shown(&bytes);
        let code: Vec<&str> = lines.iter().filter(|l| l.0).map(|l| l.1.as_str()).collect();
        // indentation, repeated spaces, tabs to the next stop, trailing and blank-only lines
        assert_eq!(code[..6], ["fn main() {", "    if a  ==  b {", "    x   = (1);", "        deep();  ", "  ", ""]);
        assert_eq!(code[code.len() - 2..], ["    }", "}"], "a line ending of the file is not text");
        // a line too long for the page is cut, with nothing dropped or added at the cuts
        let cut = &code[6..code.len() - 2];
        assert!(cut.len() > 1 && cut.iter().all(|l| l.chars().count() <= 82), "{cut:?}");
        assert_eq!(cut.concat(), wide);

        let text: Vec<&str> = lines.iter().filter(|l| !l.0).map(|l| l.1.as_str()).collect();
        assert_eq!(text[1], "Two  spaces   stay apart.");
        let wrapped: Vec<&str> = text.iter().copied().filter(|l| l.starts_with("Plain") || l.ends_with("before.") || l.contains(" wrap ")).collect();
        assert!(wrapped.len() > 1 && wrapped.iter().all(|l| l.chars().count() <= 84 && *l == l.trim()), "{wrapped:?}");
        assert_eq!(wrapped.join(" "), prose.trim_end());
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
            assert_eq!(super::wrap(t, 11.0, super::W - 2.0 * super::MARGIN, false), wrap_before(t, max), "{t:?}");
        }

        // one unbroken run of prose, through the export itself: the work grows with the text
        let run = |n: usize| {
            let prose = "ab€".repeat(n / 3);
            super::WRAP_WORK.set(0);
            let bytes = super::pdf("T", &prose);
            let work = super::WRAP_WORK.get();
            let lines = shown(&bytes);
            assert_eq!(lines.len(), 1 + (n / 3 * 3).div_ceil(max));
            assert_eq!(lines[1..].iter().map(|l| l.1.replace("\\200", "€")).collect::<String>(), prose);
            work
        };
        let (small, large) = (run(3_000), run(600_000));
        assert!(large <= 2 * 600_000 + 100, "{large} steps for 600000 characters");
        assert!(large <= small * 210, "200 times the text took {} times the work", large / small);
        hayro::hayro_syntax::Pdf::new(super::pdf("T", &"z".repeat(50_000))).expect("parses");
    }
}
