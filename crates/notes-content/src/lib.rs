//! The files of a vault that are no notes: what kind each is (`Kind`), and its content in the
//! form whoever asks can take. A frontend shows it (`text::Doc`: the text of a file as it is
//! and formatted, its colours, its table), the agent and the scripts read it.
//!
//! Nothing here touches a file or a screen: a name and bytes go in, plain data comes out. The
//! core reads the files (`notes_core::fs`), the frontends draw.
pub mod code;
pub mod csv;
pub mod docx;
pub mod json;
mod pack;
#[cfg(feature = "render")]
pub mod pdf;
pub mod pptx;
pub mod sheets;
pub mod text;
pub mod xml;
pub mod yaml;

/// What a file that is no note, canvas, base or script is, by the extension of its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// a picture, an SVG among them
    Image,
    Pdf,
    /// a sound file
    Audio,
    /// text, read and shown as what it is written in
    Text(Lang),
    /// a workbook of a spreadsheet program: its sheets as tables (`sheets`)
    Sheets,
    /// a document of a word processor: read as Markdown, with its pictures (`docx`)
    Document,
    /// a presentation: read as Markdown, an outline of its slides with their pictures (`pptx`)
    Slides,
    /// nothing the app shows itself: the system's program for it does
    Other,
}

/// What a text file is written in: how it is formatted and coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    /// `txt`, `log`: shown as it is
    Plain,
    Json,
    Xml,
    Yaml,
    /// a web page (`html`, `htm`): its source here; a frontend with a web view shows the page
    Html,
    /// values in rows, between commas (or semicolons, tabs: `csv::delimiter`)
    Csv,
    /// values in rows, between tabs
    Tsv,
}

impl Lang {
    /// Its name, as a frame around its text is headed.
    pub fn name(self) -> &'static str {
        match self {
            Lang::Plain => "text",
            Lang::Json => "json",
            Lang::Xml => "xml",
            Lang::Yaml => "yaml",
            Lang::Html => "html",
            Lang::Csv => "csv",
            Lang::Tsv => "tsv",
        }
    }
}

/// The extensions of the pictures the views show (lower case).
pub const IMAGES: [&str; 15] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "tif", "tiff", "ico", "qoi", "pnm", "pbm",
    "pgm", "ppm",
];
/// The extensions of the sound files the player plays (lower case).
pub const AUDIO: [&str; 8] = ["mp3", "wav", "m4a", "ogg", "flac", "webm", "3gp", "aac"];

/// The extensions of the workbooks read (lower case).
pub const SHEETS: [&str; 5] = ["xlsx", "xlsm", "xlsb", "xls", "ods"];

/// The extension of the file name `name` (a path will do), in lower case; empty: none.
pub fn extension(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match file.rsplit_once('.') {
        // (`.gitignore` has a name and no extension)
        Some((stem, ext)) if !stem.is_empty() => ext.to_lowercase(),
        _ => String::new(),
    }
}

/// The kind of the file named `name` (a path will do; upper and lower case are the same).
pub fn kind(name: &str) -> Kind {
    let ext = extension(name);
    let ext = ext.as_str();
    if IMAGES.contains(&ext) {
        Kind::Image
    } else if ext == "pdf" {
        Kind::Pdf
    } else if AUDIO.contains(&ext) {
        Kind::Audio
    } else if SHEETS.contains(&ext) {
        Kind::Sheets
    } else if ext == "docx" || ext == "docm" {
        Kind::Document
    } else if matches!(ext, "pptx" | "pptm" | "ppsx") {
        Kind::Slides
    } else {
        match ext {
            "txt" | "log" => Kind::Text(Lang::Plain),
            "json" => Kind::Text(Lang::Json),
            "xml" => Kind::Text(Lang::Xml),
            "yaml" | "yml" => Kind::Text(Lang::Yaml),
            "html" | "htm" => Kind::Text(Lang::Html),
            "csv" => Kind::Text(Lang::Csv),
            "tsv" => Kind::Text(Lang::Tsv),
            _ => Kind::Other,
        }
    }
}

/// Whether a file of this kind is read as something else than it holds: its bytes are no
/// text, and what the agent and the scripts get of it is Markdown made from them. Such a file
/// is read and never written as text.
pub fn converted(kind: Kind) -> bool {
    matches!(kind, Kind::Sheets | Kind::Document | Kind::Slides)
}

/// The file named `name`, which holds `bytes`, as Markdown, where its kind is one that is
/// `converted`. None: another kind, or nothing that can be read.
pub fn markdown(name: &str, bytes: Vec<u8>, max_rows: usize) -> Option<String> {
    match kind(name) {
        Kind::Sheets => sheets::open(bytes, max_rows).map(|b| b.markdown(max_rows)),
        Kind::Document => docx::open(bytes).map(|d| d.markdown),
        Kind::Slides => pptx::open(bytes).map(|d| d.markdown),
        _ => None,
    }
}

/// The file named `name`, which holds `bytes`, as Markdown with its pictures, where it is a
/// document or a presentation. None: another kind, or nothing that can be read.
pub fn document(name: &str, bytes: Vec<u8>) -> Option<docx::Converted> {
    match kind(name) {
        Kind::Document => docx::open(bytes),
        Kind::Slides => pptx::open(bytes),
        _ => None,
    }
}

/// The media type of the file named `name`, as a web page that refers to it is told: of the
/// files a saved page comes with (pictures, style sheets, fonts). Unknown: plain bytes.
pub fn mime(name: &str) -> &'static str {
    match extension(name).as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "txt" | "log" | "csv" | "tsv" | "yaml" | "yml" | "md" => "text/plain",
        "json" => "application/json",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "tif" | "tiff" => "image/tiff",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "pdf" => "application/pdf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "m4a" | "aac" => "audio/aac",
        "flac" => "audio/flac",
        _ => "application/octet-stream",
    }
}

/// Whether `name` is an SVG picture: drawn from its shapes at the size it is shown in.
pub fn is_svg(name: &str) -> bool {
    extension(name) == "svg"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file is known by its extension alone, in either case, with or without folders.
    #[test]
    fn a_file_is_known_by_its_extension() {
        assert_eq!(kind("a/Pic.PNG"), Kind::Image);
        assert_eq!(kind("draw.svg"), Kind::Image);
        assert_eq!(kind("scan.TIFF"), Kind::Image);
        assert_eq!(kind("R.pdf"), Kind::Pdf);
        assert_eq!(kind("a.AAC"), Kind::Audio);
        assert_eq!(kind("notes.txt"), Kind::Text(Lang::Plain));
        assert_eq!(kind("run.LOG"), Kind::Text(Lang::Plain));
        assert_eq!(kind("a\\b.json"), Kind::Text(Lang::Json));
        assert_eq!(kind("c.yml"), Kind::Text(Lang::Yaml));
        assert_eq!(kind("c.yaml"), Kind::Text(Lang::Yaml));
        assert_eq!(kind("feed.xml"), Kind::Text(Lang::Xml));
        assert_eq!(kind("t.csv"), Kind::Text(Lang::Csv));
        assert_eq!(kind("t.tsv"), Kind::Text(Lang::Tsv));
        assert_eq!(
            (
                kind("B.XLSX"),
                kind("old.xls"),
                kind("o.ods"),
                converted(Kind::Sheets),
                converted(Kind::Text(Lang::Csv))
            ),
            (Kind::Sheets, Kind::Sheets, Kind::Sheets, true, false)
        );
        assert_eq!(
            markdown("a.xlsx", sheets::fixture::xlsx(&[("S", &[&["a"]])]), 0).as_deref(),
            Some(
                "## S

| a |
| --- |
"
            )
        );
        assert_eq!(
            (
                kind("Letter.DOCX"),
                kind("m.docm"),
                kind("old.doc"),
                converted(Kind::Document)
            ),
            (Kind::Document, Kind::Document, Kind::Other, true)
        );
        assert!(
            markdown("a.docx", docx::fixture::sample(), 0)
                .unwrap()
                .starts_with("# Report\n\nFruit is **good**.")
        );
        assert_eq!(
            (
                kind("Talk.PPTX"),
                kind("show.ppsx"),
                kind("old.ppt"),
                converted(Kind::Slides)
            ),
            (Kind::Slides, Kind::Slides, Kind::Other, true)
        );
        assert!(
            markdown("a.pptx", pptx::fixture::sample(), 0)
                .unwrap()
                .starts_with("## 1. Fruit report\n")
        );
        assert_eq!(
            (
                document("a.pptx", pptx::fixture::sample()).map(|d| d.pictures.len()),
                document("a.docx", pptx::fixture::sample()),
                document("a.txt", vec![])
            ),
            (Some(1), None, None)
        );
        assert_eq!(
            (
                markdown("a.xlsx", b"no".to_vec(), 0),
                markdown("a.csv", b"a".to_vec(), 0)
            ),
            (None, None)
        );
        assert_eq!(
            (kind("page.html"), kind("OLD.HTM")),
            (Kind::Text(Lang::Html), Kind::Text(Lang::Html))
        );
        assert_eq!(
            (
                mime("a/Page.HTML"),
                mime("s.css"),
                mime("p.jpeg"),
                mime("x.bin"),
                mime("noext")
            ),
            (
                "text/html",
                "text/css",
                "image/jpeg",
                "application/octet-stream",
                "application/octet-stream"
            )
        );
        for other in [
            "x.zip", "x.md", "x.canvas", "x.py", "x.xhtml", "noext", ".json", "a.b/c", "x.tga",
        ] {
            assert_eq!(kind(other), Kind::Other, "{other}");
        }
        assert!(is_svg("A.SVG") && !is_svg("a.png"));
        assert_eq!(
            (
                extension("a.tar.GZ"),
                extension("dir.x/file"),
                extension(".hidden")
            ),
            ("gz".to_string(), String::new(), String::new())
        );
    }
}
