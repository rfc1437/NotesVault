//! Documents of a word processor (`docx`, `docm`): read as Markdown, with the pictures they
//! hold. What a document says is kept (headings, paragraphs, bold and italic, links, lists,
//! tables, where its pictures stand); how it looks is not (fonts, colours, columns, page
//! breaks, headers and footers).
//!
//! The Markdown is what the frontends show and what the agent and the scripts read.
use crate::pack::Pack;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::collections::HashMap;

/// How many bytes the text of a document may unpack to.
const MAX_XML: usize = 64 << 20;
/// How many bytes a picture may have, how many all of them, and how many pictures are taken.
const MAX_PICTURE: usize = 16 << 20;
const MAX_PICTURES: usize = 64 << 20;
const MAX_COUNT: usize = 200;

/// A picture a document holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// its file name in the document (`image1.png`), as the Markdown refers to it
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A document as Markdown. A picture stands in it as `![what it shows](image1.png)`, on a
/// line of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Converted {
    pub markdown: String,
    /// the pictures the Markdown refers to that a view can show (`crate::IMAGES`)
    pub pictures: Vec<Picture>,
}

impl Converted {
    /// The Markdown for a view that shows no pictures: each named where it stands.
    pub fn without_pictures(&self) -> String {
        let mut out = String::with_capacity(self.markdown.len());
        for line in self.markdown.split_inclusive('\n') {
            let picture = line
                .trim_end()
                .strip_prefix("![")
                .and_then(|l| l.strip_suffix(')'))
                .and_then(|l| l.split_once("]("));
            match picture {
                Some((alt, name)) => out.push_str(&format!(
                    "*(picture: {})*\n",
                    if alt.trim().is_empty() {
                        name
                    } else {
                        alt.trim()
                    }
                )),
                None => out.push_str(line),
            }
        }
        out
    }
}

/// The document whose file holds `bytes`. None: no document that can be read (damaged,
/// protected by a password, something else).
pub fn open(bytes: Vec<u8>) -> Option<Converted> {
    let mut pack = Pack::open(bytes)?;
    let body = pack.text("word/document.xml", MAX_XML)?;
    let styles = pack
        .text("word/styles.xml", MAX_XML)
        .map(|x| styles(&x))
        .unwrap_or_default();
    let lists = pack
        .text("word/numbering.xml", MAX_XML)
        .map(|x| numbering(&x))
        .unwrap_or_default();
    let rels = pack
        .text("word/_rels/document.xml.rels", MAX_XML)
        .map(|x| rels(&x))
        .unwrap_or_default();
    let mut walk = Walk {
        styles,
        lists,
        rels,
        ..Walk::default()
    };
    walk.run(&body)?;
    let mut pictures = vec![];
    let mut left = MAX_PICTURES;
    for (name, target) in walk.pictures.iter().take(MAX_COUNT) {
        // (a target is relative to the folder of the text: `media/image1.png`)
        let at = match target.strip_prefix('/') {
            Some(abs) => abs.to_string(),
            None => format!("word/{target}"),
        };
        if let Some(bytes) = pack.bytes(&at, MAX_PICTURE.min(left)) {
            left -= bytes.len();
            pictures.push(Picture {
                name: name.clone(),
                bytes,
            });
        }
    }
    Some(Converted {
        markdown: walk.markdown(),
        pictures,
    })
}

/// The value of the attribute `key` of `e`.
pub(crate) fn attr(e: &BytesStart, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == key)
        .and_then(|a| {
            a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
                .map(|v| v.into_owned())
        })
}

/// Whether a property that is on or off (`<w:b/>`, `<w:b w:val="0"/>`) is on.
fn on(e: &BytesStart) -> bool {
    !matches!(attr(e, "w:val").as_deref(), Some("0" | "false" | "none"))
}

/// What a style of paragraphs makes of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Heading(u8),
    Quote,
}

/// The styles of `xml` (`word/styles.xml`) that are headings or quotes, by their id. A
/// style is known by its name, which is the same in every language of the program.
fn styles(xml: &str) -> HashMap<String, Style> {
    let mut found = HashMap::new();
    let mut id: Option<String> = None;
    let mut r = Reader::from_str(xml);
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => match e.name().as_ref() {
                "w:style" => id = attr(&e, "w:styleId"),
                "w:name" => {
                    let name = attr(&e, "w:val").unwrap_or_default().to_lowercase();
                    let style = match name.as_str() {
                        "title" => Some(Style::Heading(1)),
                        "subtitle" => Some(Style::Heading(2)),
                        "quote" | "intense quote" => Some(Style::Quote),
                        n => n
                            .strip_prefix("heading ")
                            .and_then(|n| n.trim().parse::<u8>().ok())
                            .filter(|n| (1..=9).contains(n))
                            .map(|n| Style::Heading(n.min(6))),
                    };
                    if let (Some(id), Some(style)) = (&id, style) {
                        found.insert(id.clone(), style);
                    }
                }
                // (a style of the user's own that is a level of the outline)
                "w:outlineLvl" => {
                    if let (Some(id), Some(n)) =
                        (&id, attr(&e, "w:val").and_then(|v| v.parse::<u8>().ok()))
                        && n < 9
                    {
                        found
                            .entry(id.clone())
                            .or_insert(Style::Heading((n + 1).min(6)));
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) if e.name().as_ref() == "w:style" => id = None,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    found
}

/// The lists of `xml` (`word/numbering.xml`): for a list and a level in it, whether its
/// items are counted (not marked with a bullet).
fn numbering(xml: &str) -> HashMap<(String, u8), bool> {
    // (the levels are those of an abstract list, which a list refers to)
    let mut levels: HashMap<(String, u8), bool> = HashMap::new();
    let mut of: Vec<(String, String)> = vec![];
    let (mut abs, mut lvl, mut num): (Option<String>, Option<u8>, Option<String>) =
        (None, None, None);
    let mut r = Reader::from_str(xml);
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => match e.name().as_ref() {
                "w:abstractNum" => abs = attr(&e, "w:abstractNumId"),
                "w:lvl" => lvl = attr(&e, "w:ilvl").and_then(|v| v.parse().ok()),
                "w:numFmt" => {
                    if let (Some(a), Some(l)) = (&abs, lvl) {
                        levels.insert(
                            (a.clone(), l),
                            attr(&e, "w:val").as_deref() != Some("bullet"),
                        );
                    }
                }
                "w:num" => num = attr(&e, "w:numId"),
                "w:abstractNumId" => {
                    if let (Some(n), Some(a)) = (&num, attr(&e, "w:val")) {
                        of.push((n.clone(), a));
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) => match e.name().as_ref() {
                "w:abstractNum" => abs = None,
                "w:lvl" => lvl = None,
                "w:num" => num = None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let mut lists = HashMap::new();
    for (num, abs) in of {
        for ((a, l), counted) in &levels {
            if *a == abs {
                lists.insert((num.clone(), *l), *counted);
            }
        }
    }
    lists
}

/// What a part of a package refers to (a `Relationship` of its `…/_rels/….rels`): by which
/// id, as what (the address that names the type), where, and whether that is outside the
/// package.
pub(crate) struct Rel {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) target: String,
    pub(crate) external: bool,
}

/// All that `xml` (`…/_rels/….rels`) says a part refers to, in the order written.
pub(crate) fn relationships(xml: &str) -> Vec<Rel> {
    let mut found = vec![];
    let mut r = Reader::from_str(xml);
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == "Relationship" => {
                if let (Some(id), Some(target)) = (attr(&e, "Id"), attr(&e, "Target")) {
                    found.push(Rel {
                        id,
                        kind: attr(&e, "Type").unwrap_or_default(),
                        target,
                        external: attr(&e, "TargetMode").as_deref() == Some("External"),
                    });
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    found
}

/// What the text of a document refers to by an id (`…/_rels/….rels`): the address of a
/// link, the file of a picture.
pub(crate) fn rels(xml: &str) -> HashMap<String, String> {
    relationships(xml)
        .into_iter()
        .map(|r| (r.id, r.target))
        .collect()
}

/// How a piece of a paragraph is written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fmt {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) strike: bool,
    /// the address it links to
    pub(crate) link: Option<String>,
}

/// A paragraph that is being read.
#[derive(Default)]
struct Para {
    style: Option<String>,
    /// the list it is an item of, and its level there
    item: Option<(String, u8)>,
    pieces: Vec<(String, Fmt)>,
    /// the pictures in it, as lines of Markdown
    pictures: Vec<String>,
}

/// A table that is being read.
#[derive(Default)]
struct Grid {
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    /// what the cell being read holds so far, a paragraph each
    cell: Vec<String>,
}

/// A block of the Markdown: its text, and whether it is an item of a list (no empty line
/// between two of those).
pub(crate) type Block = (String, bool);

/// The text of a document, read from its XML.
#[derive(Default)]
struct Walk {
    styles: HashMap<String, Style>,
    lists: HashMap<(String, u8), bool>,
    rels: HashMap<String, String>,
    out: Vec<Block>,
    paras: Vec<Para>,
    grids: Vec<Grid>,
    fmt: Fmt,
    /// inside the properties of a paragraph, of a run, the text of a run
    in_ppr: bool,
    in_rpr: bool,
    in_text: bool,
    /// how deep inside something that is left out
    skip: usize,
    /// what the picture being read shows, as its document says
    alt: String,
    /// the pictures referred to: name in the Markdown, file in the document
    pictures: Vec<(String, String)>,
}

impl Walk {
    /// Read `xml` (`word/document.xml`). None: no XML.
    fn run(&mut self, xml: &str) -> Option<()> {
        let mut r = Reader::from_str(xml);
        loop {
            match r.read_event().ok()? {
                Event::Eof => break,
                // (what a newer program wrote twice, the second time for older ones; and
                // what a paragraph or a run was before a change that is tracked)
                Event::Start(e)
                    if self.skip > 0
                        || matches!(
                            e.name().as_ref(),
                            "mc:Fallback" | "w:pPrChange" | "w:rPrChange"
                        ) =>
                {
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
        if let Some(p) = self.paras.last_mut() {
            match p.pieces.last_mut() {
                Some((text, fmt)) if *fmt == self.fmt => text.push_str(t),
                _ => p.pieces.push((t.to_string(), self.fmt.clone())),
            }
        }
    }

    fn start(&mut self, e: &BytesStart, empty: bool) {
        let val = || attr(e, "w:val");
        match e.name().as_ref() {
            "w:p" if !empty => self.paras.push(Para::default()),
            "w:pPr" if !empty => self.in_ppr = true,
            "w:pStyle" if self.in_ppr => {
                if let Some(p) = self.paras.last_mut() {
                    p.style = val();
                }
            }
            "w:numId" if self.in_ppr => {
                // (list 0: taken out of the list its style would put it in)
                if let (Some(p), Some(id)) = (self.paras.last_mut(), val().filter(|v| v != "0")) {
                    p.item = Some((id, p.item.as_ref().map_or(0, |i| i.1)));
                }
            }
            "w:ilvl" if self.in_ppr => {
                if let (Some(p), Some(l)) = (
                    self.paras.last_mut(),
                    val().and_then(|v| v.parse::<u8>().ok()),
                ) {
                    p.item = Some((p.item.take().map(|i| i.0).unwrap_or_default(), l));
                }
            }
            "w:r" if !empty => {
                self.fmt = Fmt {
                    link: self.fmt.link.clone(),
                    ..Fmt::default()
                }
            }
            "w:rPr" if !empty && !self.in_ppr => self.in_rpr = true,
            "w:b" if self.in_rpr => self.fmt.bold = on(e),
            "w:i" if self.in_rpr => self.fmt.italic = on(e),
            "w:strike" if self.in_rpr => self.fmt.strike = on(e),
            "w:t" if !empty => self.in_text = true,
            "w:tab" if !self.in_ppr => self.text(" "),
            "w:br" if attr(e, "w:type").is_none() => self.text("\n"),
            "w:cr" => self.text("\n"),
            "w:noBreakHyphen" => self.text("-"),
            "w:hyperlink" if !empty => {
                // (an address of the web or of mail; a place in the document itself is no link here)
                self.fmt.link = attr(e, "r:id")
                    .and_then(|id| self.rels.get(&id).cloned())
                    .filter(|u| !u.is_empty());
            }
            "wp:docPr" => self.alt = attr(e, "descr").unwrap_or_default(),
            "a:blip" => self.picture(attr(e, "r:embed")),
            "v:imagedata" => self.picture(attr(e, "r:id")),
            "w:tbl" if !empty => self.grids.push(Grid::default()),
            _ => {}
        }
    }

    /// The picture the document refers to by `id` stands here.
    fn picture(&mut self, id: Option<String>) {
        let Some(target) = id.and_then(|id| self.rels.get(&id).cloned()) else {
            return;
        };
        let name = target.rsplit('/').next().unwrap_or(&target).to_string();
        let alt = std::mem::take(&mut self.alt).replace(['\n', '\r', '[', ']'], " ");
        let line = if crate::kind(&name) == crate::Kind::Image {
            if !self.pictures.iter().any(|(n, _)| *n == name) {
                self.pictures.push((name.clone(), target));
            }
            format!("![{}]({name})", alt.trim())
        } else {
            // (a drawing in a format no view shows: named, so that it is not lost without a word)
            format!(
                "*(picture: {})*",
                if alt.trim().is_empty() {
                    name.as_str()
                } else {
                    alt.trim()
                }
            )
        };
        if let Some(p) = self.paras.last_mut() {
            p.pictures.push(line);
        }
    }

    fn end(&mut self, name: &str) {
        match name {
            "w:pPr" => self.in_ppr = false,
            "w:rPr" => self.in_rpr = false,
            "w:t" => self.in_text = false,
            "w:hyperlink" => self.fmt.link = None,
            "w:drawing" | "w:pict" => self.alt.clear(),
            "w:p" => {
                if let Some(p) = self.paras.pop() {
                    self.paragraph(p);
                }
            }
            "w:tc" => {
                if let Some(g) = self.grids.last_mut() {
                    let cell = std::mem::take(&mut g.cell).join("<br>");
                    g.row.push(cell);
                }
            }
            "w:tr" => {
                if let Some(g) = self.grids.last_mut() {
                    let row = std::mem::take(&mut g.row);
                    g.rows.push(row);
                }
            }
            "w:tbl" => {
                let Some(g) = self.grids.pop() else { return };
                match self.grids.last_mut() {
                    // (a table in a cell of a table: its text, row by row)
                    Some(outer) => outer.cell.extend(
                        g.rows
                            .iter()
                            .map(|r| r.join(" · "))
                            .filter(|r| !r.trim().is_empty()),
                    ),
                    None => {
                        if let Some(t) = table(&g.rows) {
                            self.out.push((t, false));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// A paragraph is read: it becomes a block, or a part of the cell it stands in.
    fn paragraph(&mut self, p: Para) {
        let style = p.style.as_ref().and_then(|s| self.styles.get(s)).copied();
        let heading = matches!(style, Some(Style::Heading(_)));
        let text = inline(&p.pieces, heading);
        if let Some(g) = self.grids.last_mut() {
            // (in a cell: one line, a bar would end the cell)
            let line = text.replace('\n', "<br>").replace('|', "\\|");
            g.cell.extend(
                [line]
                    .into_iter()
                    .chain(p.pictures)
                    .filter(|l| !l.trim().is_empty()),
            );
            return;
        }
        let item = p.item.filter(|(id, _)| !id.is_empty());
        let block = match (style, &item) {
            _ if text.trim().is_empty() => None,
            (Some(Style::Heading(n)), _) => Some((
                format!("{} {}", "#".repeat(n as usize), text.replace('\n', " ")),
                false,
            )),
            (_, Some((id, level))) => {
                let counted = self
                    .lists
                    .get(&(id.clone(), *level))
                    .copied()
                    .unwrap_or(false);
                let indent = "  ".repeat(*level as usize);
                let marker = if counted { "1." } else { "-" };
                Some((
                    format!(
                        "{indent}{marker} {}",
                        text.replace('\n', &format!("\n{indent}  "))
                    ),
                    true,
                ))
            }
            (Some(Style::Quote), _) => Some((format!("> {}", text.replace('\n', "\n> ")), false)),
            _ => Some((text, false)),
        };
        self.out.extend(block);
        self.out.extend(p.pictures.into_iter().map(|l| (l, false)));
    }

    /// All that was read, as Markdown.
    fn markdown(&self) -> String {
        join(&self.out)
    }
}

/// `blocks` as Markdown: an empty line between two, none between the items of a list.
pub(crate) fn join(blocks: &[Block]) -> String {
    let mut text = String::new();
    let mut was_item = false;
    for (block, item) in blocks {
        if !text.is_empty() {
            text.push_str(if *item && was_item { "\n" } else { "\n\n" });
        }
        text.push_str(block);
        was_item = *item;
    }
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// The pieces of a paragraph as a line of Markdown. `plain`: without bold (a heading).
pub(crate) fn inline(pieces: &[(String, Fmt)], plain: bool) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < pieces.len() {
        // the pieces that go to one address are one link
        let link = &pieces[i].1.link;
        let mut j = i;
        let mut part = String::new();
        while j < pieces.len() && pieces[j].1.link == *link {
            let (text, f) = &pieces[j];
            let mark = format!(
                "{}{}{}",
                if f.strike { "~~" } else { "" },
                if f.bold && !plain { "**" } else { "" },
                if f.italic { "*" } else { "" }
            );
            // (the marks close in the order opposite to the one they open in)
            let (open, close) = (mark.clone(), mark.chars().rev().collect::<String>());
            let inner = text.trim();
            if inner.is_empty() || mark.is_empty() {
                part.push_str(text);
            } else {
                // (what stands around a text is written right at it: `**bold** `, never
                // `**bold **`; and line by line: a mark does not reach over a line break)
                let (lead, trail) = (
                    &text[..text.len() - text.trim_start().len()],
                    &text[text.trim_end().len()..],
                );
                let marked: Vec<String> = inner
                    .split('\n')
                    .map(|l| {
                        if l.trim().is_empty() {
                            l.to_string()
                        } else {
                            format!("{open}{}{close}", l.trim())
                        }
                    })
                    .collect();
                part.push_str(&format!("{lead}{}{trail}", marked.join("\n")));
            }
            j += 1;
        }
        match link {
            Some(url) if !part.trim().is_empty() => {
                let shown = part.trim().replace('\n', " ");
                let (lead, trail) = (
                    &part[..part.len() - part.trim_start().len()],
                    &part[part.trim_end().len()..],
                );
                // (an address as its own text needs no brackets)
                if shown == *url {
                    out.push_str(&format!("{lead}<{url}>{trail}"))
                } else {
                    out.push_str(&format!(
                        "{lead}[{shown}]({}){trail}",
                        url.replace(' ', "%20").replace(')', "%29")
                    ))
                }
            }
            _ => out.push_str(&part),
        }
        i = j;
    }
    out.trim().to_string()
}

/// `rows` as a table of Markdown, its first row the head. None: nothing in it.
pub(crate) fn table(rows: &[Vec<String>]) -> Option<String> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 || rows.iter().all(|r| r.iter().all(|c| c.trim().is_empty())) {
        return None;
    }
    let line = |row: &[String]| {
        format!(
            "| {} |",
            (0..cols)
                .map(|i| row.get(i).map(String::as_str).unwrap_or_default())
                .collect::<Vec<_>>()
                .join(" | ")
        )
    };
    let mut out = vec![line(&rows[0]), format!("|{}", " --- |".repeat(cols))];
    out.extend(rows[1..].iter().map(|r| line(r)));
    Some(out.join("\n"))
}

/// Documents for tests, made here without a word processor.
#[cfg(any(test, feature = "test-hooks"))]
pub mod fixture {
    use crate::sheets::fixture::zip;

    /// A picture of one pixel, as a PNG file.
    pub fn png() -> Vec<u8> {
        include_bytes!("pixel.png").to_vec()
    }

    /// A `docx` document whose body is `body` (the XML inside `<w:body>`), with the styles
    /// "Heading1", "Heading2", "Title" and "Quote", the lists 1 (bullets) and 2 (counted),
    /// the link `rId1` (`https://example.org/a b`) and the pictures `rId2` (`image1.png`)
    /// and `rId3` (`chart.emf`).
    pub fn docx(body: &str) -> Vec<u8> {
        const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
        const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
        let head = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";
        let ns = format!(
            "xmlns:w=\"{W}\" xmlns:r=\"{R}\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\""
        );
        let document = format!("{head}<w:document {ns}><w:body>{body}</w:body></w:document>");
        let style = |id: &str, name: &str| {
            format!(
                "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/></w:style>"
            )
        };
        let styles = format!(
            "{head}<w:styles xmlns:w=\"{W}\">{}{}{}{}</w:styles>",
            style("Heading1", "heading 1"),
            style("Heading2", "heading 2"),
            style("Title", "Title"),
            style("Quote", "Quote")
        );
        let numbering = format!(
            "{head}<w:numbering xmlns:w=\"{W}\"><w:abstractNum w:abstractNumId=\"0\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"bullet\"/></w:lvl><w:lvl w:ilvl=\"1\"><w:numFmt w:val=\"bullet\"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId=\"1\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"decimal\"/></w:lvl></w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"1\"/></w:num></w:numbering>"
        );
        let rels = format!(
            "{head}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{R}/hyperlink\" Target=\"https://example.org/a b\" TargetMode=\"External\"/><Relationship Id=\"rId2\" Type=\"{R}/image\" Target=\"media/image1.png\"/><Relationship Id=\"rId3\" Type=\"{R}/image\" Target=\"media/chart.emf\"/></Relationships>"
        );
        let root = format!(
            "{head}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{R}/officeDocument\" Target=\"word/document.xml\"/></Relationships>"
        );
        let types = format!(
            "{head}<Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>"
        );
        zip(&[
            ("[Content_Types].xml", types.as_bytes()),
            ("_rels/.rels", root.as_bytes()),
            ("word/document.xml", document.as_bytes()),
            ("word/styles.xml", styles.as_bytes()),
            ("word/numbering.xml", numbering.as_bytes()),
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/media/image1.png", &png()),
            ("word/media/chart.emf", b"emf"),
        ])
    }

    /// A paragraph of `text` in the style `style` (empty: none).
    pub fn para(style: &str, text: &str) -> String {
        let pr = if style.is_empty() {
            String::new()
        } else {
            format!("<w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>")
        };
        format!("<w:p>{pr}<w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>")
    }

    /// A short document with a heading, a paragraph, a list, a table and a picture.
    pub fn sample() -> Vec<u8> {
        let item = |text: &str| {
            format!(
                "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"
            )
        };
        let cell = |text: &str| format!("<w:tc>{}</w:tc>", para("", text));
        let body = [
            para("Heading1", "Report"),
            "<w:p><w:r><w:t xml:space=\"preserve\">Fruit is </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>good</w:t></w:r><w:r><w:t>.</w:t></w:r></w:p>".to_string(),
            item("Apple"),
            item("Pear"),
            format!("<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>", cell("Fruit"), cell("Count"), cell("Apple"), cell("3")),
            "<w:p><w:r><w:drawing><wp:inline><wp:docPr id=\"1\" name=\"P\" descr=\"A red dot\"/><a:graphic><a:graphicData><a:blip r:embed=\"rId2\"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>".to_string(),
        ];
        docx(&body.concat())
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{docx, para, png, sample};
    use super::*;

    /// A document is its headings, paragraphs, lists, tables and pictures, as Markdown.
    #[test]
    fn a_document_is_read_as_markdown() {
        let doc = open(sample()).unwrap();
        assert_eq!(
            doc.markdown,
            "# Report\n\nFruit is **good**.\n\n- Apple\n- Pear\n\n| Fruit | Count |\n| --- | --- |\n| Apple | 3 |\n\n![A red dot](image1.png)\n"
        );
        assert_eq!(
            doc.pictures,
            [Picture {
                name: "image1.png".into(),
                bytes: png()
            }]
        );
        assert!(
            doc.without_pictures()
                .ends_with("| Apple | 3 |\n\n*(picture: A red dot)*\n")
        );
        // what is no document is none, and no panic
        for not in [
            &b""[..],
            b"plain",
            &crate::sheets::fixture::zip(&[("a.txt", b"x")]),
            &crate::sheets::fixture::zip(&[("word/document.xml", b"<w:p><w:r></w:p>")]),
        ] {
            assert_eq!(open(not.to_vec()), None);
        }
        assert_eq!(open(docx("")).unwrap(), Converted::default());
    }

    /// What a paragraph is and how its text is written comes over; what a document only
    /// remembers (deleted text, an older form of itself) does not.
    #[test]
    fn styles_marks_links_and_lists_come_over() {
        let run = |pr: &str, text: &str| {
            format!("<w:r><w:rPr>{pr}</w:rPr><w:t xml:space=\"preserve\">{text}</w:t></w:r>")
        };
        let item = |list: u8, level: u8, text: &str| {
            format!(
                "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{list}\"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"
            )
        };
        let body = [
            para("Title", "Plan &amp; more"),
            para("Heading2", "Part &#228;"),
            format!("<w:p>{}{}{}{}{}</w:p>", run("<w:b/><w:i/>", "both "), run("<w:b/>", "bold "), run("<w:b/>", "still"), run("<w:b w:val=\"0\"/><w:strike/>", " gone"), run("<w:i/>", " ")),
            format!("<w:p><w:r><w:t xml:space=\"preserve\">See </w:t></w:r><w:hyperlink r:id=\"rId1\">{}{}</w:hyperlink><w:r><w:t>.</w:t></w:r></w:p>", run("", "the "), run("<w:b/>", "page")),
            "<w:p><w:r><w:t>one</w:t><w:br/><w:t>two</w:t><w:tab/><w:t>three</w:t><w:br w:type=\"page\"/></w:r></w:p>".to_string(),
            item(2, 0, "first"),
            item(2, 0, "second"),
            item(1, 1, "deep"),
            para("Quote", "Said."),
            "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/><w:pPrChange><w:pPr><w:pStyle w:val=\"Quote\"/></w:pPr></w:pPrChange><w:rPr><w:b/></w:rPr></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>Kept</w:t></w:r><w:del><w:r><w:delText>deleted</w:delText></w:r></w:del></w:p>".to_string(),
            "<w:p><w:r><mc:AlternateContent><mc:Choice><w:t>new</w:t></mc:Choice><mc:Fallback><w:t>old</w:t></mc:Fallback></mc:AlternateContent></w:r></w:p>".to_string(),
            "<w:p></w:p><w:p><w:r><w:t>   </w:t></w:r></w:p>".to_string(),
            "<w:p><w:r><w:t>Chart:</w:t><w:pict><v:imagedata r:id=\"rId3\"/></w:pict></w:r></w:p>".to_string(),
            format!("<w:tbl><w:tr><w:tc>{}{}</w:tc><w:tc>{}</w:tc></w:tr><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>", para("", "a|b"), para("", "c"), "<w:tbl><w:tr><w:tc><w:p><w:r><w:t>in</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>ner</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>", para("", "last")),
        ];
        let md = open(docx(&body.concat())).unwrap().markdown;
        let want = "# Plan & more\n\n## Part ä\n\n***both*** **bold still** ~~gone~~\n\n\
See [the **page**](https://example.org/a%20b).\n\none\ntwo three\n\n1. first\n1. second\n  - deep\n\n> Said.\n\n# Kept\n\nnew\n\nChart:\n\n*(picture: chart.emf)*\n\n\
| a\\|b<br>c | in · ner |\n| --- | --- |\n| last |  |\n";
        assert_eq!(md, want);
    }
}
