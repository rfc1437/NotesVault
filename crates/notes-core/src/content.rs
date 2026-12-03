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
        assert_eq!((text_lang(Path::new("a/b.YML")), text_lang(Path::new("a.png")), text_lang(Path::new("a.md"))), (Some(Lang::Yaml), None, None));
        let _ = std::fs::remove_dir_all(dir);
    }
}
