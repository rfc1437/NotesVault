//! The reference vault and the reference complex note of PERFPLAN.md (step 0), made by code
//! (nothing of it is checked in): the same files on every run, from a fixed seed.
//!
//! - `notes` notes in folders of 100, each with properties, tags, a few paragraphs with links
//!   and a list; every fourth links to "Hub" (the much-linked note a rename rewrites), every
//!   thirteenth names "Reference" without linking it;
//! - pictures (PNG, 1200 × 800) and SVG drawings, a `.base` file over one tag;
//! - "Reference.md", long and complex: sections with headings, paragraphs full of inline
//!   formatting, lists, tables, callouts, code, SVG drawings, Mermaid charts, pictures,
//!   embedded notes and an embedded base;
//! - "Plain.md", the same paragraphs, lists and headings without any of the rest: what the
//!   text alone costs; "With tables.md", "With pictures.md", "With drawings.md" (SVG) and
//!   "With charts.md" (Mermaid): the text with one kind of the extras, as the complex note
//!   has them.
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

/// What was made: how many notes, the size of the complex note, and the line of the
/// heading the jump goes to (of the section at seven eighths of it).
pub(crate) struct Made {
    pub(crate) notes: usize,
    pub(crate) lines: usize,
    pub(crate) bytes: usize,
    pub(crate) far_heading: usize,
}

/// A small generator of the same numbers on every run.
struct Seq(u64);

impl Seq {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const WORDS: &[&str] = &[
    "vault", "note", "garden", "river", "stone", "window", "paper", "signal", "harbour", "lantern",
    "meadow", "copper", "orbit", "cedar", "thread", "compass", "ember", "glacier", "harvest",
    "island", "journey", "kettle", "ladder", "marble", "needle", "orchard", "pepper", "quartz",
    "ribbon", "saddle", "timber", "umbrella", "velvet", "willow", "yarrow", "zephyr", "the", "and",
    "of", "a", "with", "for", "under", "over", "between", "about",
];

/// A paragraph of `words` words with inline formatting and links to notes below `notes`.
fn paragraph(s: &mut Seq, words: usize, notes: usize) -> String {
    let mut p = String::new();
    for w in 0..words {
        if w > 0 {
            p.push(' ');
        }
        let word = WORDS[s.below(WORDS.len())];
        match s.below(24) {
            0 => write!(p, "**{word}**").unwrap(),
            1 => write!(p, "*{word}*").unwrap(),
            2 => write!(p, "`{word}`").unwrap(),
            3 => write!(p, "[[Note {}]]", s.below(notes)).unwrap(),
            4 => write!(p, "#{word}").unwrap(),
            5 => write!(p, "==[{word}](https://example.org/{word})==").unwrap(),
            _ => p.push_str(word),
        }
    }
    p.push('.');
    p
}

/// A PNG of 1200 × 800 with a gradient (decoded as a photo of that size would be).
fn png(k: usize) -> Vec<u8> {
    let img = image::RgbImage::from_fn(1200, 800, |x, y| {
        image::Rgb([
            (x / 5) as u8,
            (y / 4) as u8,
            ((x + y + k as u32 * 40) / 8) as u8,
        ])
    });
    let mut bytes = std::io::Cursor::new(vec![]);
    img.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// An SVG drawing of 800 × 400 with a few hundred shapes and some text.
fn svg(k: usize) -> String {
    let mut s = Seq(k as u64 + 7);
    let mut out = String::from(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"800\" height=\"400\" viewBox=\"0 0 800 400\">\n",
    );
    for _ in 0..300 {
        writeln!(
            out,
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"#{:06x}\" opacity=\"0.6\"/>",
            s.below(800),
            s.below(400),
            3 + s.below(30),
            s.next() & 0xff_ffff
        )
        .unwrap();
    }
    for i in 0..12 {
        writeln!(
            out,
            "<text x=\"{}\" y=\"{}\" font-size=\"18\">Label {i}</text>",
            20 + 60 * i,
            30 + 25 * i
        )
        .unwrap();
    }
    out.push_str("</svg>\n");
    out
}

/// A Mermaid flowchart of a dozen nodes.
fn mermaid(k: usize) -> String {
    let mut m = String::from("```mermaid\nflowchart TD\n");
    for i in 0..12 {
        writeln!(
            m,
            "  N{k}_{i}[Step {i} of chart {k}] --> N{k}_{}",
            (i + 1) % 12
        )
        .unwrap();
        if i % 3 == 0 {
            writeln!(m, "  N{k}_{i} --> D{k}_{i}{{Choice {i}}}").unwrap();
        }
    }
    m.push_str("```\n");
    m
}

/// A table of 6 columns and 12 rows, with inline formatting in its cells.
fn table(s: &mut Seq, notes: usize) -> String {
    let mut t = String::from(
        "| Name | Status | Link | Count | Notes | Code |\n|---|---|---|---:|---|---|\n",
    );
    for r in 0..12 {
        writeln!(
            t,
            "| Row {r} | **{}** | [[Note {}]] | {} | {} | `x{r}` |",
            ["open", "done", "waiting"][r % 3],
            s.below(notes),
            s.below(1000),
            paragraph(s, 6, notes).trim_end_matches('.'),
        )
        .unwrap();
    }
    t
}

/// The reference vault in `dir` with `notes` notes, its complex note of `sections` sections.
pub(crate) fn make(dir: &Path, notes: usize, sections: usize) -> Made {
    let mut s = Seq(42);
    fs::create_dir_all(dir.join("Pictures")).unwrap();
    for k in 0..6 {
        fs::write(dir.join(format!("Pictures/pic{k}.png")), png(k)).unwrap();
        fs::write(dir.join(format!("Pictures/drawing{k}.svg")), svg(k)).unwrap();
    }
    for i in 0..notes {
        let folder = dir.join(format!("Area {}", i / 100));
        if i % 100 == 0 {
            fs::create_dir_all(&folder).unwrap();
        }
        let mut t = format!(
            "---\ntags: [topic{}, kind{}]\nstatus: {}\nrank: {}\n---\n# Note {i}\n\n",
            i % 20,
            i % 5,
            ["open", "done", "waiting"][i % 3],
            i % 97
        );
        if i % 4 == 0 {
            t.push_str("Part of [[Hub]], see there.\n\n");
        }
        if i % 13 == 0 {
            t.push_str("This one is about the Reference too, without a link.\n\n");
        }
        for _ in 0..2 + s.below(3) {
            let words = 40 + s.below(60);
            t.push_str(&paragraph(&mut s, words, notes));
            t.push_str("\n\n");
        }
        for _ in 0..3 {
            writeln!(t, "- {}", paragraph(&mut s, 8, notes)).unwrap();
        }
        fs::write(folder.join(format!("Note {i}.md")), t).unwrap();
    }
    fs::write(
        dir.join("Hub.md"),
        "# Hub\n\nThe note many others link to.\n",
    )
    .unwrap();
    fs::write(
        dir.join("Books.base"),
        "filters:\n  and:\n    - file.hasTag(\"topic3\")\nformulas:\n  double: rank * 2\nviews:\n  - type: table\n    name: Topic 3\n    order:\n      - file.name\n      - status\n      - rank\n      - formula.double\n    sort:\n      - property: rank\n        direction: DESC\n",
    )
    .unwrap();

    // the complex note; the same text without its extras ("Plain"), and with one kind of
    // them each ("With tables", "With pictures", "With drawings", "With charts")
    let mut full = String::from("# Reference\n\n");
    let mut plain = String::from("# Plain\n\n");
    let mut with: Vec<(&str, String)> = ["tables", "pictures", "drawings", "charts"]
        .into_iter()
        .map(|kind| (kind, format!("# With {kind}\n\n")))
        .collect();
    let mut far_heading = 0;
    for sec in 0..sections {
        if sec == sections * 7 / 8 {
            far_heading = full.split('\n').count() - 1;
        }
        let mut common = format!("## Section {sec}\n\n");
        for _ in 0..3 {
            let words = 60 + s.below(60);
            common.push_str(&paragraph(&mut s, words, notes));
            common.push_str("\n\n");
        }
        for _ in 0..5 {
            writeln!(common, "- {}", paragraph(&mut s, 10, notes)).unwrap();
        }
        common.push('\n');
        full.push_str(&common);
        plain.push_str(&common);
        let extras = [
            (sec % 3 == 0).then(|| format!("{}\n", table(&mut s, notes))),
            (sec % 4 == 1).then(|| format!("![[pic{}.png]]\n\n", sec % 6)),
            (sec % 5 == 2).then(|| format!("![[drawing{}.svg]]\n\n", sec % 6)),
            (sec % 7 == 3).then(|| format!("{}\n", mermaid(sec))),
        ];
        for ((_, text), extra) in with.iter_mut().zip(&extras) {
            text.push_str(&common);
            if let Some(extra) = extra {
                full.push_str(extra);
                text.push_str(extra);
            }
        }
        if sec % 9 == 4 {
            writeln!(full, "![[Note {}]]\n", s.below(notes)).unwrap();
        }
        if sec % 6 == 5 {
            writeln!(
                full,
                "> [!note] A callout\n> {}\n",
                paragraph(&mut s, 30, notes)
            )
            .unwrap();
        }
        if sec % 8 == 6 {
            full.push_str("```rust\n");
            for (l, word) in WORDS.iter().enumerate().take(10) {
                writeln!(full, "let value_{l} = compute({l}, \"{word}\");").unwrap();
            }
            full.push_str("```\n\n");
        }
        if sec == 10 {
            full.push_str("![[Books.base]]\n\n");
        }
    }
    for (kind, text) in with {
        fs::write(dir.join(format!("With {kind}.md")), text).unwrap();
    }
    fs::write(dir.join("Reference.md"), &full).unwrap();
    fs::write(dir.join("Plain.md"), plain).unwrap();
    at_rest(dir);
    Made {
        notes,
        lines: full.split('\n').count(),
        bytes: full.len(),
        far_heading,
    }
}

/// Every file below `dir` last changed an hour ago, as in a vault at rest: a note changed
/// less than two seconds before a scan is read again by every scan.
fn at_rest(dir: &Path) {
    let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            at_rest(&p);
        } else {
            let f = fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(hour_ago).unwrap();
        }
    }
}
