//! Presentations (`pptx`, `pptm`, `ppsx`): read as Markdown, an outline of what the slides
//! say. Each slide is a heading with its number and title, then its text as a list with
//! its levels, its tables and pictures, and its speaker notes as a quote; a line `---`
//! stands between two slides. Where things stand on a slide, and how it looks, is not kept.
use crate::docx::{Block, Converted, Fmt, Picture, attr, inline, join, relationships, rels, table};
use crate::pack::Pack;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::collections::HashMap;

/// How many bytes the text of a slide may unpack to, and how many slides are read.
const MAX_XML: usize = 16 << 20;
const MAX_SLIDES: usize = 2000;
/// How many bytes a picture may have, how many all of them, and how many pictures are taken.
const MAX_PICTURE: usize = 16 << 20;
const MAX_PICTURES: usize = 64 << 20;
const MAX_COUNT: usize = 400;
/// What a slide refers to its notes as: the type of that relationship, as it is written
/// by default and in a strict file.
const NOTES: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide",
    "http://purl.oclc.org/ooxml/officeDocument/relationships/notesSlide",
];

/// The presentation whose file holds `bytes`. None: no presentation that can be read
/// (damaged, protected by a password, something else).
pub fn open(bytes: Vec<u8>) -> Option<Converted> {
    let mut pack = Pack::open(bytes)?;
    let deck = pack.text("ppt/presentation.xml", MAX_XML)?;
    let deck_rels = pack
        .text("ppt/_rels/presentation.xml.rels", MAX_XML)
        .map(|x| rels(&x))
        .unwrap_or_default();
    // the slides in the order they are shown in, which is not that of their files
    let mut order = vec![];
    let mut r = Reader::from_str(&deck);
    loop {
        match r.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) if e.name().as_ref() == "p:sldId" => {
                order.extend(attr(&e, "r:id").and_then(|id| deck_rels.get(&id).cloned()))
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let mut out = String::new();
    let mut wanted: Vec<(String, String)> = vec![];
    for (i, target) in order.iter().take(MAX_SLIDES).enumerate() {
        let at = part("ppt", target);
        let Some(xml) = pack.text(&at, MAX_XML) else {
            continue;
        };
        let (dir, file) = at.rsplit_once('/').unwrap_or(("", &at));
        let slide_rels = pack
            .text(&format!("{dir}/_rels/{file}.rels"), MAX_XML)
            .map(|x| relationships(&x))
            .unwrap_or_default();
        // (its notes are a slide of their own, which it refers to as such, whatever their file is called)
        let notes_at = slide_rels
            .iter()
            .find(|r| !r.external && NOTES.contains(&r.kind.as_str()))
            .map(|r| part(dir, &r.target));
        let mut walk = Walk {
            rels: slide_rels.into_iter().map(|r| (r.id, r.target)).collect(),
            ..Walk::default()
        };
        walk.run(&xml)?;
        let notes = notes_at
            .and_then(|at| pack.text(&at, MAX_XML))
            .and_then(|xml| {
                let mut w = Walk {
                    notes: true,
                    ..Walk::default()
                };
                w.run(&xml)?;
                Some(
                    w.out
                        .iter()
                        .map(|b| b.0.trim_start_matches(['-', ' ']).to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
                .filter(|t: &String| !t.trim().is_empty())
            });
        if !out.is_empty() {
            out.push_str("\n---\n\n");
        }
        let title = walk.title.trim().replace('\n', " ");
        out.push_str(&format!(
            "## {}.{}{}\n",
            i + 1,
            if title.is_empty() { "" } else { " " },
            title
        ));
        let mut blocks = std::mem::take(&mut walk.out);
        if let Some(notes) = notes {
            blocks.push((format!("> {}", notes.replace('\n', "\n> ")), false));
        }
        if !blocks.is_empty() {
            out.push('\n');
            out.push_str(&join(&blocks));
        }
        for (name, target) in walk.pictures {
            if !wanted.iter().any(|(n, _)| *n == name) {
                wanted.push((name, part(dir, &target)));
            }
        }
    }
    let mut pictures = vec![];
    let mut left = MAX_PICTURES;
    for (name, at) in wanted.into_iter().take(MAX_COUNT) {
        if let Some(bytes) = pack.bytes(&at, MAX_PICTURE.min(left)) {
            left -= bytes.len();
            pictures.push(Picture { name, bytes });
        }
    }
    Some(Converted {
        markdown: out,
        pictures,
    })
}

/// The part of the package that `target` names, as a part in the folder `dir` refers to
/// it: `../media/image1.png` from `ppt/slides` is `ppt/media/image1.png`.
fn part(dir: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_string();
    }
    let mut at: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in target.split('/') {
        match p {
            ".." => {
                at.pop();
            }
            "." | "" => {}
            p => at.push(p),
        }
    }
    at.join("/")
}

/// A shape that is being read: what its slide holds it for (title, body, slide number;
/// none: a text box), and its paragraphs with their levels.
#[derive(Default)]
struct Shape {
    holds: Option<String>,
    paras: Vec<(u8, String)>,
}

/// A table that is being read.
#[derive(Default)]
struct Grid {
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    cell: Vec<String>,
}

/// The text of a slide, read from its XML.
#[derive(Default)]
struct Walk {
    rels: HashMap<String, String>,
    /// the notes of a slide are read: only what is written in their body
    notes: bool,
    title: String,
    out: Vec<Block>,
    shape: Option<Shape>,
    grid: Option<Grid>,
    /// the paragraph being read: its level, its pieces
    para: Option<(u8, Vec<(String, Fmt)>)>,
    fmt: Fmt,
    in_text: bool,
    in_pic: bool,
    skip: usize,
    alt: String,
    /// the pictures referred to: name in the Markdown, target in the package
    pictures: Vec<(String, String)>,
}

impl Walk {
    fn run(&mut self, xml: &str) -> Option<()> {
        let mut r = Reader::from_str(xml);
        loop {
            match r.read_event().ok()? {
                Event::Eof => break,
                // (what a newer program wrote twice, the second time for older ones)
                Event::Start(e) if self.skip > 0 || e.name().as_ref() == "mc:Fallback" => {
                    self.skip += 1
                }
                Event::End(_) if self.skip > 0 => self.skip -= 1,
                _ if self.skip > 0 => {}
                Event::Start(e) => self.start(&e, false),
                Event::Empty(e) => self.start(&e, true),
                Event::End(e) => self.end(e.name().as_ref()),
                Event::Text(t) if self.in_text => self.text(&t),
                Event::GeneralRef(g) if self.in_text => {
                    let c = match &*g {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ => g.resolve_char_ref().ok().flatten(),
                    };
                    if let Some(c) = c {
                        self.text(c.encode_utf8(&mut [0; 4]));
                    }
                }
                _ => {}
            }
        }
        Some(())
    }

    fn text(&mut self, t: &str) {
        if let Some((_, pieces)) = &mut self.para {
            match pieces.last_mut() {
                Some((text, fmt)) if *fmt == self.fmt => text.push_str(t),
                _ => pieces.push((t.to_string(), self.fmt.clone())),
            }
        }
    }

    fn start(&mut self, e: &BytesStart, empty: bool) {
        match e.name().as_ref() {
            "p:sp" if !empty => self.shape = Some(Shape::default()),
            "p:ph" => {
                if let Some(s) = &mut self.shape {
                    // (a place with no kind named is one for the body)
                    s.holds = Some(attr(e, "type").unwrap_or_else(|| "body".to_string()));
                }
            }
            "a:p" if !empty => self.para = Some((0, vec![])),
            "a:pPr" => {
                if let (Some(p), Some(l)) = (
                    &mut self.para,
                    attr(e, "lvl").and_then(|v| v.parse::<u8>().ok()),
                ) {
                    p.0 = l.min(8);
                }
            }
            "a:r" | "a:fld" if !empty => self.fmt = Fmt::default(),
            "a:rPr" => {
                let is = |key: &str| matches!(attr(e, key).as_deref(), Some("1" | "true"));
                self.fmt = Fmt {
                    bold: is("b"),
                    italic: is("i"),
                    strike: attr(e, "strike").is_some_and(|s| s != "noStrike"),
                    link: None,
                };
            }
            "a:hlinkClick" => {
                self.fmt.link = attr(e, "r:id")
                    .and_then(|id| self.rels.get(&id).cloned())
                    .filter(|u| u.contains("://") || u.starts_with("mailto:"))
            }
            "a:t" if !empty => self.in_text = true,
            "a:br" => self.text("\n"),
            "a:tbl" if !empty => self.grid = Some(Grid::default()),
            "p:pic" if !empty => self.in_pic = true,
            "p:cNvPr" if self.in_pic => self.alt = attr(e, "descr").unwrap_or_default(),
            "a:blip" if self.in_pic && !self.notes => self.picture(attr(e, "r:embed")),
            _ => {}
        }
    }

    /// The picture the slide refers to by `id` stands here.
    fn picture(&mut self, id: Option<String>) {
        let Some(target) = id.and_then(|id| self.rels.get(&id).cloned()) else {
            return;
        };
        let name = target.rsplit('/').next().unwrap_or(&target).to_string();
        let alt = std::mem::take(&mut self.alt).replace(['\n', '\r', '[', ']'], " ");
        if crate::kind(&name) == crate::Kind::Image {
            if !self.pictures.iter().any(|(n, _)| *n == name) {
                self.pictures.push((name.clone(), target));
            }
            self.out.push((format!("![{}]({name})", alt.trim()), false));
        } else {
            self.out.push((
                format!(
                    "*(picture: {})*",
                    if alt.trim().is_empty() {
                        name.as_str()
                    } else {
                        alt.trim()
                    }
                ),
                false,
            ));
        }
    }

    fn end(&mut self, name: &str) {
        match name {
            "a:t" => self.in_text = false,
            "p:pic" => {
                self.in_pic = false;
                self.alt.clear();
            }
            "a:p" => {
                let Some((level, pieces)) = self.para.take() else {
                    return;
                };
                let text = inline(&pieces, false);
                if text.trim().is_empty() {
                    return;
                }
                if let Some(g) = &mut self.grid {
                    g.cell.push(text.replace('\n', "<br>").replace('|', "\\|"));
                } else if let Some(s) = &mut self.shape {
                    s.paras.push((level, text));
                }
            }
            "a:tc" => {
                if let Some(g) = &mut self.grid {
                    let cell = std::mem::take(&mut g.cell).join("<br>");
                    g.row.push(cell);
                }
            }
            "a:tr" => {
                if let Some(g) = &mut self.grid {
                    let row = std::mem::take(&mut g.row);
                    g.rows.push(row);
                }
            }
            "a:tbl" => {
                if let Some(t) = self
                    .grid
                    .take()
                    .and_then(|g| table(&g.rows))
                    .filter(|_| !self.notes)
                {
                    self.out.push((t, false));
                }
            }
            "p:sp" => {
                let Some(s) = self.shape.take() else { return };
                let holds = s.holds.as_deref();
                let plain = || {
                    s.paras
                        .iter()
                        .map(|(_, t)| t.as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                match holds {
                    // (the number of the slide, its date, its footer: said on every slide)
                    Some("sldNum" | "dt" | "ftr" | "hdr" | "sldImg") => {}
                    _ if self.notes && holds != Some("body") => {}
                    Some("title" | "ctrTitle") if self.title.is_empty() => {
                        self.title = plain().replace("**", "")
                    }
                    Some("subTitle") => self
                        .out
                        .extend(s.paras.into_iter().map(|(_, t)| (t, false))),
                    // (a body is a list by default, and a text box reads as one)
                    _ => self.out.extend(s.paras.into_iter().map(|(level, t)| {
                        let indent = "  ".repeat(level as usize);
                        (
                            format!("{indent}- {}", t.replace('\n', &format!("\n{indent}  "))),
                            true,
                        )
                    })),
                }
            }
            _ => {}
        }
    }
}

/// Presentations for tests, made here without a presentation program.
#[cfg(any(test, feature = "test-hooks"))]
pub mod fixture {
    use crate::sheets::fixture::zip;

    const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
    const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

    /// A shape that holds `paras` (the XML of its paragraphs) as `holds` (empty: a text box).
    pub fn shape(holds: &str, paras: &str) -> String {
        let ph = if holds.is_empty() {
            String::new()
        } else {
            format!("<p:ph type=\"{holds}\"/>")
        };
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"1\" name=\"S\" descr=\"not a picture\"/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:txBody>{paras}</p:txBody></p:sp>"
        )
    }

    /// A paragraph of `text` at the level `level`.
    pub fn para(level: u8, text: &str) -> String {
        format!(
            "<a:p><a:pPr lvl=\"{level}\"/><a:r><a:rPr lang=\"en\"/><a:t>{text}</a:t></a:r></a:p>"
        )
    }

    /// A `pptx` presentation of `slides`: for each, the XML of its shapes and the text of
    /// its notes (empty: none). Shown in the order given, whatever their files are called.
    /// On every slide `rId2` is the picture `image1.png`, `rId3` the link
    /// `https://example.org`. The notes are in a file whose name does not say so; a file
    /// called `notesSlide…` is on every slide too, referred to as something else and as
    /// notes outside the package, and says "Not the notes".
    pub fn pptx(slides: &[(&str, &str)]) -> Vec<u8> {
        let ns = format!(
            "xmlns:p=\"{P}\" xmlns:a=\"{A}\" xmlns:r=\"{R}\" xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\""
        );
        let n = slides.len();
        let mut files: Vec<(String, Vec<u8>)> = vec![];
        let (mut ids, mut deck_rels) = (String::new(), String::new());
        for (i, (shapes, notes)) in slides.iter().enumerate() {
            // (the files are numbered the other way round than the slides are shown)
            let file = n - i;
            ids.push_str(&format!(
                "<p:sldId id=\"{}\" r:id=\"rId{}\"/>",
                256 + i,
                i + 1
            ));
            deck_rels.push_str(&format!(
                "<Relationship Id=\"rId{}\" Type=\"{R}/slide\" Target=\"slides/slide{file}.xml\"/>",
                i + 1
            ));
            files.push((
                format!("ppt/slides/slide{file}.xml"),
                format!("{HEAD}<p:sld {ns}><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld></p:sld>")
                    .into_bytes(),
            ));
            let mut rels = format!(
                "<Relationship Id=\"rId2\" Type=\"{R}/image\" Target=\"../media/image1.png\"/><Relationship Id=\"rId3\" Type=\"{R}/hyperlink\" Target=\"https://example.org\" TargetMode=\"External\"/>"
            );
            let noted = |text: &str| {
                format!(
                    "{HEAD}<p:notes {ns}><p:cSld><p:spTree>{}{}{}</p:spTree></p:cSld></p:notes>",
                    shape("sldImg", ""),
                    shape("body", &para(0, text)),
                    shape("sldNum", &para(0, "7"))
                )
                .into_bytes()
            };
            rels.push_str(&format!("<Relationship Id=\"rId7\" Type=\"{R}/notesSlide\" Target=\"../notesSlides/notesSlide{file}.xml\" TargetMode=\"External\"/><Relationship Id=\"rId8\" Type=\"{R}/comments\" Target=\"../notesSlides/notesSlide{file}.xml\"/>"));
            files.push((
                format!("ppt/notesSlides/notesSlide{file}.xml"),
                noted("Not the notes"),
            ));
            if !notes.is_empty() {
                rels.push_str(&format!("<Relationship Id=\"rId9\" Type=\"{R}/notesSlide\" Target=\"../speaker/said{file}.xml\"/>"));
                files.push((format!("ppt/speaker/said{file}.xml"), noted(notes)));
            }
            files.push((
                format!("ppt/slides/_rels/slide{file}.xml.rels"),
                format!(
                    "{HEAD}<Relationships xmlns=\"{PKG}/relationships\">{rels}</Relationships>"
                )
                .into_bytes(),
            ));
        }
        files.push((
            "ppt/presentation.xml".into(),
            format!("{HEAD}<p:presentation {ns}><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>")
                .into_bytes(),
        ));
        files.push((
            "ppt/_rels/presentation.xml.rels".into(),
            format!(
                "{HEAD}<Relationships xmlns=\"{PKG}/relationships\">{deck_rels}</Relationships>"
            )
            .into_bytes(),
        ));
        files.push(("_rels/.rels".into(), format!("{HEAD}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{R}/officeDocument\" Target=\"ppt/presentation.xml\"/></Relationships>").into_bytes()));
        files.push(("[Content_Types].xml".into(), format!("{HEAD}<Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/></Types>").into_bytes()));
        files.push(("ppt/media/image1.png".into(), crate::docx::fixture::png()));
        zip(&files
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_slice()))
            .collect::<Vec<_>>())
    }

    /// A short presentation: a title slide, and a slide with a list, a picture and notes.
    pub fn sample() -> Vec<u8> {
        let first = format!(
            "{}{}",
            shape("ctrTitle", &para(0, "Fruit report")),
            shape("subTitle", &para(0, "Autumn"))
        );
        let pic = "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"P\" descr=\"A red dot\"/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill></p:pic>";
        let second = format!(
            "{}{}{pic}",
            shape("title", &para(0, "Stock")),
            shape(
                "body",
                &format!("{}{}", para(0, "Apples"), para(1, "three left"))
            )
        );
        pptx(&[(&first, ""), (&second, "Mention the pears.")])
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{para, pptx, sample, shape};
    use super::*;

    /// A presentation is its slides in their order: title, text, pictures, notes.
    #[test]
    fn a_presentation_is_read_as_an_outline() {
        let deck = open(sample()).unwrap();
        assert_eq!(
            deck.markdown,
            "## 1. Fruit report\n\nAutumn\n\n---\n\n## 2. Stock\n\n- Apples\n  - three left\n\n![A red dot](image1.png)\n\n> Mention the pears.\n"
        );
        assert_eq!(
            deck.pictures,
            [Picture {
                name: "image1.png".into(),
                bytes: crate::docx::fixture::png()
            }]
        );
        for not in [
            &b""[..],
            b"plain",
            &crate::sheets::fixture::zip(&[("a.txt", b"x")]),
            &crate::docx::fixture::sample(),
        ] {
            assert_eq!(open(not.to_vec()), None);
        }
        assert_eq!(open(pptx(&[])).unwrap(), Converted::default());
        assert_eq!(
            (
                part("ppt/slides", "../media/a.png"),
                part("ppt", "slides/slide1.xml"),
                part("ppt/slides", "/ppt/x.xml")
            ),
            (
                "ppt/media/a.png".to_string(),
                "ppt/slides/slide1.xml".to_string(),
                "ppt/x.xml".to_string()
            )
        );
    }

    /// The notes of a slide are what it refers to as its notes, not what is called so:
    /// they are read from a file of another name, once and on their slide, and a file
    /// of that name that is referred to as something else is not.
    #[test]
    fn notes_are_found_by_what_they_are_referred_to_as() {
        let md = open(pptx(&[
            (&shape("title", &para(0, "One")), ""),
            (&shape("title", &para(0, "Two")), "Said aloud."),
            (&shape("title", &para(0, "Three")), ""),
        ]))
        .unwrap()
        .markdown;
        assert_eq!(
            md,
            "## 1. One\n\n---\n\n## 2. Two\n\n> Said aloud.\n\n---\n\n## 3. Three\n"
        );
        assert_eq!(
            (
                md.matches("Said aloud.").count(),
                md.contains("Not the notes")
            ),
            (1, false)
        );
    }

    /// Text boxes, marks, links and tables come over; what every slide repeats does not.
    #[test]
    fn what_a_slide_says_comes_over() {
        let marked = "<a:p><a:r><a:rPr b=\"1\"/><a:t>Bold</a:t></a:r><a:r><a:rPr i=\"1\" strike=\"noStrike\"/><a:t> and italic</a:t></a:r><a:br/><a:r><a:rPr><a:hlinkClick r:id=\"rId3\"/></a:rPr><a:t>a link</a:t></a:r><a:r><a:t> &amp; more</a:t></a:r></a:p>";
        let cell = |t: &str| format!("<a:tc><a:txBody>{}</a:txBody></a:tc>", para(0, t));
        let table = format!(
            "<p:graphicFrame><a:graphic><a:graphicData><a:tbl><a:tr>{}{}</a:tr><a:tr>{}{}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>",
            cell("Fruit"),
            cell("Count"),
            cell("Pear|s"),
            cell("2")
        );
        let twice = format!(
            "<mc:AlternateContent><mc:Choice>{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
            shape("", &para(0, "new")),
            shape("", &para(0, "old"))
        );
        let slide = [
            shape("", marked),
            table,
            twice,
            shape("sldNum", &para(0, "3")),
            shape("ftr", &para(0, "Confidential")),
            shape("body", "<a:p></a:p>"),
            shape("", &para(0, "A title in the text")),
        ]
        .concat();
        let md = open(pptx(&[(&slide, "")])).unwrap().markdown;
        assert_eq!(
            md,
            "## 1.\n\n- **Bold** *and italic*\n  [a link](https://example.org) & more\n\n| Fruit | Count |\n| --- | --- |\n| Pear\\|s | 2 |\n\n- new\n- A title in the text\n"
        );
    }
}
