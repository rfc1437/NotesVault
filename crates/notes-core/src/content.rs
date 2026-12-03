//! The files of the vault that are no notes, canvases, bases or scripts: what kind each is
//! and what is shown of it (`notes_content`, which reads no file), read from the vault here.
pub use notes_content::*;
use std::path::Path;

/// The text file at `path`, written in `lang`, ready to be shown: its first bytes
/// (`text::MAX_BYTES`) as text, formatted and as a table where its language has that. An
/// error says, in the language of the app, why there is nothing to show.
pub fn read_text(path: &Path, lang: Lang) -> Result<text::Doc, String> {
    let tr = crate::i18n::tr;
    let (bytes, more) = crate::fs::read_start(path, text::MAX_BYTES).map_err(|_| tr("The file could not be read.").to_string())?;
    text::Doc::open(lang, &bytes, more).ok_or_else(|| tr("This file is no text: it is not shown.").to_string())
}

/// The workbook at `path`, ready to be shown: its sheets as tables. An error says, in the
/// language of the app, why there is nothing to show.
pub fn read_book(path: &Path) -> Result<sheets::Book, String> {
    let tr = crate::i18n::tr;
    let (bytes, more) = crate::fs::read_start(path, sheets::MAX_BYTES).map_err(|_| tr("The file could not be read.").to_string())?;
    if more {
        return Err(tr("This file is too large to be shown here ({} MB at most).").replace("{}", &(sheets::MAX_BYTES >> 20).to_string()));
    }
    sheets::open(bytes).ok_or_else(|| tr("This workbook could not be read.").to_string())
}

/// The document of a word processor or the presentation at `path`, ready to be shown: as
/// Markdown, with its pictures. An error says, in the language of the app, why there is nothing to show.
pub fn read_document(path: &Path) -> Result<docx::Converted, String> {
    let tr = crate::i18n::tr;
    let (bytes, more) = crate::fs::read_start(path, sheets::MAX_BYTES).map_err(|_| tr("The file could not be read.").to_string())?;
    if more {
        return Err(tr("This file is too large to be shown here ({} MB at most).").replace("{}", &(sheets::MAX_BYTES >> 20).to_string()));
    }
    document(&path.to_string_lossy(), bytes).ok_or_else(|| tr("This document could not be read.").to_string())
}

/// The kind of the file `rel`.
pub fn kind_of(rel: &Path) -> Kind {
    kind(&rel.to_string_lossy())
}

/// Whether the file `rel` is shown as the Markdown made from it: a document, a presentation.
pub fn is_document(rel: &Path) -> bool {
    matches!(kind_of(rel), Kind::Document | Kind::Slides)
}

/// Whether the file `rel` is read as Markdown made from it (`converted`): a workbook, a
/// document, a presentation. Such
/// a file is no text file: nothing writes text to it.
pub fn is_converted(rel: &Path) -> bool {
    converted(kind(&rel.to_string_lossy()))
}

/// The file at `path` as Markdown, for who reads text (the agent, a script), where it
/// `is_converted`. None: it is not, or it could not be read.
pub fn read_markdown(path: &Path) -> Option<String> {
    if !is_converted(path) {
        return None;
    }
    // (the largest any converted kind is read at)
    let (bytes, more) = crate::fs::read_start(path, sheets::MAX_BYTES).ok()?;
    if more {
        return None;
    }
    markdown(&path.to_string_lossy(), bytes)
}

/// The language of the file `rel`, where it is a text file the app shows (`Kind::Text`).
pub fn text_lang(rel: &Path) -> Option<Lang> {
    match kind(&rel.to_string_lossy()) {
        Kind::Text(lang) => Some(lang),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text file is read up to the limit and said to be longer; what is no text, or no
    /// file, is an error and never a panic.
    #[test]
    fn a_text_file_is_read_for_its_view() {
        let dir = std::env::temp_dir().join(format!("nv-core-content-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.json"), "{\"a\":1}").unwrap();
        std::fs::write(dir.join("bin.txt"), [0u8, 1, 2, 0, 0, 0]).unwrap();
        std::fs::write(dir.join("long.txt"), vec![b'x'; text::MAX_BYTES + 10]).unwrap();
        let doc = read_text(&dir.join("a.json"), Lang::Json).unwrap();
        assert_eq!((doc.text(true), doc.truncated), ("{\n  \"a\": 1\n}\n", false));
        let long = read_text(&dir.join("long.txt"), Lang::Plain).unwrap();
        assert_eq!((long.raw.len(), long.truncated), (text::MAX_BYTES, true));
        assert!(read_text(&dir.join("bin.txt"), Lang::Plain).is_err());
        assert!(read_text(&dir.join("none.txt"), Lang::Plain).is_err());
        assert!(read_text(&dir, Lang::Plain).is_err(), "a folder is no file");
        std::fs::write(dir.join("b.xlsx"), sheets::fixture::xlsx(&[("One", &[&["a", "b"], &["1", "2"]])])).unwrap();
        std::fs::write(dir.join("bad.xlsx"), "no workbook").unwrap();
        assert_eq!(read_book(&dir.join("b.xlsx")).unwrap().sheets[0].table.rows, [["a", "b"], ["1", "2"]]);
        assert!(read_book(&dir.join("bad.xlsx")).is_err() && read_book(&dir.join("none.xlsx")).is_err());
        assert_eq!(read_markdown(&dir.join("b.xlsx")).as_deref(), Some("## One\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n"));
        assert_eq!((read_markdown(&dir.join("bad.xlsx")), read_markdown(&dir.join("a.json"))), (None, None));
        assert!(is_converted(Path::new("x/B.XLS")) && !is_converted(Path::new("t.csv")));
        std::fs::write(dir.join("d.docx"), docx::fixture::sample()).unwrap();
        std::fs::write(dir.join("bad.docx"), "no document").unwrap();
        let doc = read_document(&dir.join("d.docx")).unwrap();
        assert!(doc.markdown.starts_with("# Report\n") && doc.pictures.len() == 1);
        assert_eq!(read_markdown(&dir.join("d.docx")), Some(doc.markdown));
        assert!(read_document(&dir.join("bad.docx")).is_err() && read_markdown(&dir.join("bad.docx")).is_none());
        assert_eq!((kind_of(Path::new("a/D.DOCX")), is_converted(Path::new("d.docm"))), (Kind::Document, true));
        std::fs::write(dir.join("t.pptx"), pptx::fixture::sample()).unwrap();
        let deck = read_document(&dir.join("t.pptx")).unwrap();
        assert!(deck.markdown.starts_with("## 1. Fruit report\n") && deck.pictures.len() == 1);
        assert_eq!(read_markdown(&dir.join("t.pptx")), Some(deck.markdown));
        assert!(is_document(Path::new("T.PPTX")) && is_document(Path::new("d.docx")) && !is_document(Path::new("b.xlsx")) && is_converted(Path::new("t.pptx")));
        assert_eq!((text_lang(Path::new("a/b.YML")), text_lang(Path::new("a.png")), text_lang(Path::new("a.md"))), (Some(Lang::Yaml), None, None));
        let _ = std::fs::remove_dir_all(dir);
    }
}
