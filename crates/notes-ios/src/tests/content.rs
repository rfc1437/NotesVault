//! The files of a vault that are no notes, on the host: the kind of each, where a file is
//! for the views of the system (and that nothing outside the vault is), a text and a data
//! file as the core formats them, and pictures as pixels. The pictures are made here, byte
//! for byte: no file is kept for them.
use super::*;
use crate::content::MOST_PX;

/// An app on a vault of these text files and these other files, written before it opens.
fn vault(name: &str, texts: &[(&str, &str)], files: &[(&str, Vec<u8>)]) -> Run {
    let root = Run::folders(name, texts);
    for (file, bytes) in files {
        fs::write(root.join("Documents/Vault").join(file), bytes).unwrap();
    }
    let run = Run::on(root);
    run.app.run(Command::SwitchVault {
        dir: "Vault".into(),
    });
    run
}

/// The UTF-16 units `start` to before `end` of `text`.
fn slice(text: &str, start: u32, end: u32) -> String {
    let all: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16(&all[start as usize..end as usize]).unwrap()
}

/// A `qoi` picture of these pixels (red, green, blue, alpha), `w` in a row.
fn qoi(w: u32, pixels: &[[u8; 4]]) -> Vec<u8> {
    let h = pixels.len() as u32 / w;
    let mut out = [
        b"qoif".as_slice(),
        &w.to_be_bytes(),
        &h.to_be_bytes(),
        &[4, 0],
    ]
    .concat();
    for p in pixels {
        out.push(0xFF);
        out.extend(p);
    }
    out.extend([0, 0, 0, 0, 0, 0, 0, 1]);
    out
}

/// `bytes` as a gzip file: stored as they are, with the frame and the checksum of one.
fn gzip(bytes: &[u8]) -> Vec<u8> {
    let crc = !bytes.iter().fold(!0u32, |crc, b| {
        (0..8).fold(crc ^ u32::from(*b), |c, _| {
            if c & 1 == 1 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            }
        })
    });
    let len = bytes.len() as u16;
    [
        &[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 1][..],
        &len.to_le_bytes(),
        &(!len).to_le_bytes(),
        bytes,
        &crc.to_le_bytes(),
        &(bytes.len() as u32).to_le_bytes(),
    ]
    .concat()
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let n = three
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= three.len() {
                char::from(ABC[(n >> (18 - 6 * i)) as usize & 63])
            } else {
                '='
            });
        }
    }
    out
}

/// A `ppm` picture (binary) of these pixels (red, green, blue), `w` in a row.
fn ppm(w: u32, pixels: &[[u8; 3]]) -> Vec<u8> {
    let mut out = format!("P6\n{w} {}\n255\n", pixels.len() as u32 / w).into_bytes();
    out.extend(pixels.iter().flatten());
    out
}

/// The pixels of a picture that was read: its size, the size it has by itself, and a way
/// to ask for one of them.
struct Read {
    size: (u32, u32),
    natural: (u32, u32),
    rgba: Vec<u8>,
}

impl Read {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.size.0 + x) * 4) as usize;
        self.rgba[i..i + 4].try_into().unwrap()
    }
}

fn pixels(run: &Run, rel: &str, max_px: u32) -> Read {
    match run.app.picture(rel.into(), max_px) {
        Some(Picture::Pixels {
            width,
            height,
            natural_width,
            natural_height,
            rgba,
        }) => {
            assert_eq!(
                rgba.len() as u32,
                width * height * 4,
                "{rel}: four bytes for each pixel"
            );
            Read {
                size: (width, height),
                natural: (natural_width, natural_height),
                rgba,
            }
        }
        other => panic!("{rel} is no picture: {other:?}"),
    }
}

fn why_not(run: &Run, rel: &str) -> String {
    match run.app.picture(rel.into(), 64) {
        Some(Picture::Unreadable { why }) => why,
        other => panic!("{rel} was read: {:?}", other.map(|_| "a picture")),
    }
}

fn doc(run: &Run, rel: &str, formatted: bool, whole: bool) -> TextDoc {
    match run.app.text_file(rel.into(), formatted, whole) {
        Some(TextFile::Text { doc }) => doc,
        other => panic!("{rel} is not shown as text: {other:?}"),
    }
}

const RED: [u8; 4] = [255, 0, 0, 255];
const NONE: [u8; 4] = [0, 0, 0, 0];

/// Each sort of file has its kind, by its name in either case, as the core chooses its tab
/// and reads what it holds; every picture format of the core is either the system's, an
/// SVG, or decoded here.
#[test]
fn a_file_is_known_by_its_kind() {
    let kinds = [
        ("Plan.md", FileKind::Note),
        ("a/Board.CANVAS", FileKind::Canvas),
        ("Books.base", FileKind::Base),
        ("pic.PNG", FileKind::Picture),
        ("photo.jpeg", FileKind::Picture),
        ("anim.gif", FileKind::Picture),
        ("scan.tiff", FileKind::Picture),
        ("tiny.qoi", FileKind::Pixels),
        ("a/b/Grey.PGM", FileKind::Pixels),
        ("draw.SVG", FileKind::Svg),
        ("paper.pdf", FileKind::Pdf),
        ("song.mp3", FileKind::Audio),
        ("voice.M4A", FileKind::Audio),
        ("notes.txt", FileKind::Text),
        ("data.json", FileKind::Text),
        ("feed.xml", FileKind::Text),
        ("conf.yml", FileKind::Text),
        ("page.html", FileKind::Text),
        ("table.csv", FileKind::Text),
        ("table.tsv", FileKind::Text),
        ("run.py", FileKind::Text),
        ("Book.xlsx", FileKind::Office),
        ("Letter.docx", FileKind::Office),
        ("Talk.pptx", FileKind::Office),
        ("pack.zip", FileKind::Other),
        ("old.doc", FileKind::Other),
        ("noext", FileKind::Other),
        (".gitignore", FileKind::Other),
    ];
    for (name, kind) in kinds {
        assert_eq!(file_kind(name.into()), kind, "{name}");
    }
    // what ImageIO is left with is what it reads: a format the core takes up later is
    // looked at here before it is anyone's
    let system: Vec<&str> = notes_core::content::IMAGES
        .into_iter()
        .filter(|ext| file_kind(format!("x.{ext}")) == FileKind::Picture)
        .collect();
    assert_eq!(
        system,
        [
            "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico"
        ]
    );
    let decoded: Vec<&str> = notes_core::content::IMAGES
        .into_iter()
        .filter(|ext| file_kind(format!("x.{ext}")) == FileKind::Pixels)
        .collect();
    assert_eq!(decoded, ["qoi", "pnm", "pbm", "pgm", "ppm"]);
}

/// A file of the open vault has a path for the views of the system; what is no file of it
/// has none: a name that leads out of the vault, a link in the vault that does, a folder,
/// nothing at all.
#[test]
fn only_a_file_inside_the_vault_has_a_path() {
    let run = vault(
        "content-paths",
        &[("Note.md", "n\n"), ("sub/doc.pdf", "%PDF-1.4\n")],
        &[],
    );
    fs::write(run.root.join("secret.txt"), "outside").unwrap();
    let at = run
        .app
        .file_path("sub/doc.pdf".into())
        .expect("a file of the vault");
    assert_eq!(fs::read_to_string(&at).unwrap(), "%PDF-1.4\n");
    assert!(std::path::Path::new(&at).is_absolute() && at.ends_with("Vault/sub/doc.pdf"));
    assert!(run.app.file_path("Note.md".into()).is_some());
    let outside = run.root.join("secret.txt").to_string_lossy().into_owned();
    for rel in [
        "../../secret.txt",
        "sub/../../../secret.txt",
        outside.as_str(),
        "/etc/hosts",
        "",
        ".",
        "sub",
        "none.pdf",
        "sub/none/x.pdf",
        "../Vault/Note.md",
    ] {
        assert_eq!(run.app.file_path(rel.into()), None, "{rel:?}");
        assert_eq!(run.app.picture(rel.into(), 64), None, "{rel:?}");
        assert_eq!(run.app.text_file(rel.into(), true, false), None, "{rel:?}");
    }
    #[cfg(unix)]
    {
        // a link that a cloned vault brought along: to a file outside, to a folder outside,
        // and to a file of the vault itself
        let folder = run.root.join("Documents/Vault");
        std::os::unix::fs::symlink(run.root.join("secret.txt"), folder.join("leak.txt")).unwrap();
        std::os::unix::fs::symlink(&run.root, folder.join("up")).unwrap();
        std::os::unix::fs::symlink(folder.join("sub/doc.pdf"), folder.join("same.pdf")).unwrap();
        assert_eq!(run.app.file_path("leak.txt".into()), None);
        assert_eq!(run.app.text_file("leak.txt".into(), true, false), None);
        assert_eq!(run.app.file_path("up/secret.txt".into()), None);
        // (the path is that of the file the link leads to: the one that was looked at)
        assert!(
            run.app
                .file_path("same.pdf".into())
                .is_some_and(|at| at.ends_with("Vault/sub/doc.pdf"))
        );
        // what a file is its name in the vault says, what it holds the file the name leads to
        fs::write(folder.join("sub/shape.txt"), r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="#ff0000"/></svg>"##).unwrap();
        std::os::unix::fs::symlink(folder.join("sub/shape.txt"), folder.join("shot.svg")).unwrap();
        assert_eq!(pixels(&run, "shot.svg", 4).at(1, 1), RED);
        assert_eq!(run.app.picture("sub/shape.txt".into(), 4), None);
    }
    run.end();

    // no vault is open: nothing has a path
    let run = Run::on(Run::folders("content-no-vault", &[("Note.md", "n\n")]));
    assert_eq!(
        (
            run.app.file_path("Note.md".into()),
            run.app.picture("a.svg".into(), 64),
            run.app.text_file("a.txt".into(), true, false)
        ),
        (None, None, None)
    );
    run.end();
}

/// A data file comes formatted as the core formats it, with its colours where UIKit counts
/// them, and as it is in the file; a table comes as its rows; a script is text.
#[test]
fn text_and_data_files_come_as_the_core_formats_them() {
    let run = vault(
        "content-text",
        &[
            ("data.json", "{\"grüße\":\"😀 hallo\",\"n\":[1,true]}"),
            ("done.json", "{\n  \"a\": 1\n}\n"),
            ("feed.xml", "<a><b x=\"ä\"/></a>"),
            ("plain.txt", "Zeile ö\r\n😀 zwei\r\n"),
            ("table.csv", "Name;Größe\n\"Äpfel\nrot\";3\nnur eins\n"),
            ("conf.yaml", "name: Jörg # wer\n"),
            ("run.py", "print('hi')\n"),
            ("Note.md", "n\n"),
        ],
        &[
            ("bin.txt", vec![0, 1, 2, 0, 0, 0]),
            ("latin.txt", b"caf\xE9".to_vec()),
        ],
    );

    // JSON, formatted: the text of the core's formatter, each part where it is drawn
    let json = doc(&run, "data.json", true, false);
    assert_eq!(
        json.text,
        "{\n  \"grüße\": \"😀 hallo\",\n  \"n\": [\n    1,\n    true\n  ]\n}"
    );
    assert_eq!(
        (
            json.summary.as_str(),
            json.views,
            json.lines,
            json.table.is_none(),
            json.more
        ),
        (
            "JSON · 7 lines · UTF-8",
            TextViews::Formatted,
            7,
            true,
            false
        )
    );
    let parts: Vec<(String, TextToken)> = json
        .marks
        .iter()
        .map(|m| (slice(&json.text, m.start, m.end), m.token))
        .collect();
    assert_eq!(
        parts,
        [
            ("\"grüße\"".to_string(), TextToken::Name),
            ("\"😀 hallo\"".to_string(), TextToken::String),
            ("\"n\"".to_string(), TextToken::Name),
            ("1".to_string(), TextToken::Number),
            ("true".to_string(), TextToken::Keyword)
        ]
    );
    assert!(json.notices.is_empty());
    // as in the file
    let raw = doc(&run, "data.json", false, false);
    assert_eq!(
        (raw.text.as_str(), raw.views, raw.lines),
        (
            "{\"grüße\":\"😀 hallo\",\"n\":[1,true]}",
            TextViews::Formatted,
            1
        )
    );
    assert_eq!(
        slice(&raw.text, raw.marks[1].start, raw.marks[1].end),
        "\"😀 hallo\""
    );
    // one that is written as the formatter writes has one view
    assert_eq!(doc(&run, "done.json", true, false).views, TextViews::One);

    let xml = doc(&run, "feed.xml", true, false);
    assert_eq!(
        (xml.text.as_str(), xml.views),
        ("<a>\n  <b x=\"ä\"/>\n</a>", TextViews::Formatted)
    );
    assert!(
        xml.marks
            .iter()
            .any(|m| slice(&xml.text, m.start, m.end) == "\"ä\"" && m.token == TextToken::String)
    );

    // plain text: line ends as `\n`, none at the end, no colours
    let plain = doc(&run, "plain.txt", true, false);
    assert_eq!(
        (
            plain.text.as_str(),
            plain.summary.as_str(),
            plain.views,
            plain.lines,
            plain.marks.len()
        ),
        (
            "Zeile ö\n😀 zwei",
            "TEXT · 2 lines · UTF-8",
            TextViews::One,
            2,
            0
        )
    );
    assert_eq!(
        doc(&run, "latin.txt", true, false).summary,
        "TEXT · 1 lines · Windows-1252"
    );
    let yaml = doc(&run, "conf.yaml", true, false);
    assert_eq!(
        yaml.marks
            .iter()
            .map(|m| (slice(&yaml.text, m.start, m.end), m.token))
            .collect::<Vec<_>>(),
        [
            ("name".to_string(), TextToken::Name),
            ("# wer".to_string(), TextToken::Comment)
        ]
    );

    // a table: the head, and every row as wide as it; a value of several lines by its first
    let table = doc(&run, "table.csv", true, false);
    assert_eq!(
        (
            table.summary.as_str(),
            table.views,
            table.text.as_str(),
            table.lines
        ),
        ("CSV · 2 rows · UTF-8", TextViews::Table, "", 0)
    );
    assert_eq!(
        table.table,
        Some(TextTable {
            cols: 2,
            head: vec!["Name".into(), "Größe".into()],
            rows: vec![vec!["Äpfel …".into(), "3".into()], vec!["nur eins".into()]]
        }),
        "a row has the cells the file gives it"
    );
    let raw = doc(&run, "table.csv", false, false);
    assert_eq!(
        (raw.text.as_str(), raw.table, raw.views, raw.lines),
        (
            "Name;Größe\n\"Äpfel\nrot\";3\nnur eins",
            None,
            TextViews::Table,
            4
        )
    );

    // a script is shown as text; nothing runs it
    let script = doc(&run, "run.py", true, false);
    assert_eq!(
        (script.text.as_str(), script.summary.as_str()),
        ("print('hi')", "PYTHON · 1 lines · UTF-8")
    );

    // what is no text says so; a note is no text file
    assert_eq!(
        run.app.text_file("bin.txt".into(), true, false),
        Some(TextFile::Unreadable {
            why: "This file is no text: it is not shown.".into()
        })
    );
    assert_eq!(run.app.text_file("Note.md".into(), true, false), None);
    run.end();
}

/// A long file is read as far as the preference says, also where that ends inside a
/// character, and further where all of it is asked for; a long line is cut.
#[test]
fn a_long_text_file_is_cut_at_the_limit() {
    // (two megabytes and a bit, in lines of two-byte characters: the megabyte ends inside one)
    let long = format!("x{}", format!("{}\n", "ä".repeat(31)).repeat(40_000));
    let wide = format!("[{}]", "9".repeat(5000));
    // (a head of three, and more rows of one value than cells are handed over)
    let rows = format!("a,b,c\n{}", "1\n".repeat(crate::content::MOST_TABLE_CELLS));
    let run = vault(
        "content-limit",
        &[
            ("long.txt", long.as_str()),
            ("wide.json", wide.as_str()),
            ("rows.csv", rows.as_str()),
        ],
        &[],
    );
    assert_eq!(run.app.prefs().view_text_mb, 4);
    let all = doc(&run, "long.txt", true, false);
    assert_eq!(
        (all.text.as_str(), all.notices.len(), all.more, all.lines),
        (long.trim_end(), 0, false, 40_000)
    );

    run.app.run(Command::SetPref {
        pref: Pref::ViewTextMb { megabytes: 1 },
    });
    assert_eq!(run.app.prefs().view_text_mb, 1);
    let cut = doc(&run, "long.txt", true, false);
    assert_eq!(
        cut.text,
        long[..(1 << 20) - 1],
        "the megabyte, less the half of a character it ends in"
    );
    assert_eq!(
        (cut.notices, cut.more, cut.lines),
        (
            vec!["Only the first 1 MB of this file are shown.".to_string()],
            true,
            cut.text.split('\n').count() as u32
        )
    );
    let whole = doc(&run, "long.txt", true, true);
    assert_eq!(
        (whole.text.len(), whole.notices.len(), whole.more),
        (long.len() - 1, 0, false)
    );
    // no limit in the preferences is the most that is read at all
    run.app.run(Command::SetPref {
        pref: Pref::ViewTextMb { megabytes: 0 },
    });
    assert_eq!(
        (
            run.app.prefs().view_text_mb,
            doc(&run, "long.txt", true, false).text.len()
        ),
        (0, long.len() - 1)
    );

    // a long table is handed over as far as its cells are counted, no row filled up, and
    // says what it leaves out
    let table = doc(&run, "rows.csv", true, false);
    let most = crate::content::MOST_TABLE_CELLS;
    let held = table.table.unwrap();
    assert_eq!(
        (
            table.summary.as_str(),
            held.cols,
            held.head.len(),
            held.rows.len(),
            held.rows.iter().all(|row| row == &["1"])
        ),
        (
            format!("CSV · {most} rows · UTF-8").as_str(),
            3,
            3,
            most - 3,
            true
        )
    );
    assert_eq!(
        (table.notices, table.more),
        (
            vec![format!("Only the first {} rows are shown.", most - 3)],
            false
        )
    );

    // a line of more than 4000 characters is shown as far, and its colour with it
    let wide = doc(&run, "wide.json", false, false);
    assert_eq!(
        (wide.text.len(), wide.lines, wide.text.ends_with("9 …")),
        (4000 + " …".len(), 1, true)
    );
    assert_eq!(
        wide.marks,
        [TextMark {
            start: 1,
            end: 4000,
            token: TextToken::Number
        }]
    );
    run.end();
}

/// A `qoi` picture and the pictures of the `pnm` family come as pixels: as they are where
/// they fit, made smaller where they do not, never larger; the colours premultiplied.
#[test]
fn pictures_the_system_does_not_read_come_as_pixels() {
    let (red, blue) = ([255, 0, 0], [0, 0, 255]);
    // 8 × 4: its left half red, its right half blue
    let halves: Vec<[u8; 3]> = (0..32)
        .map(|i| if i % 8 < 4 { red } else { blue })
        .collect();
    let run = vault(
        "content-pixels",
        &[
            ("grey.pgm", "P2\n2 1\n255\n0 255\n"),
            ("bits.pbm", "P1\n2 2\n1 0\n0 1\n"),
        ],
        &[
            (
                "tiny.qoi",
                qoi(
                    2,
                    &[
                        [255, 0, 0, 255],
                        [200, 100, 50, 128],
                        [0, 0, 0, 0],
                        [0, 0, 255, 255],
                    ],
                ),
            ),
            ("edge.qoi", qoi(2, &[[255, 0, 0, 255], [0, 255, 0, 0]])),
            ("halves.ppm", ppm(8, &halves)),
            ("Tall.PNM", ppm(1, &[red, red, blue, blue])),
        ],
    );
    let tiny = pixels(&run, "tiny.qoi", 64);
    assert_eq!(
        (tiny.size, tiny.natural),
        ((2, 2), (2, 2)),
        "a small picture is not made larger"
    );
    assert_eq!(
        [tiny.at(0, 0), tiny.at(1, 0), tiny.at(0, 1), tiny.at(1, 1)],
        [RED, [100, 50, 25, 128], NONE, [0, 0, 255, 255]]
    );

    let whole = pixels(&run, "halves.ppm", 8);
    assert_eq!(
        (whole.size, whole.natural, whole.at(3, 3), whole.at(4, 0)),
        ((8, 4), (8, 4), RED, [0, 0, 255, 255])
    );
    let small = pixels(&run, "halves.ppm", 4);
    assert_eq!((small.size, small.natural), ((4, 2), (8, 4)));
    assert_eq!(
        [
            small.at(0, 0),
            small.at(1, 1),
            small.at(2, 0),
            small.at(3, 1)
        ],
        [RED, RED, [0, 0, 255, 255], [0, 0, 255, 255]]
    );
    // the longer side is the one that counts, whichever it is; no side is asked away
    let tall = pixels(&run, "Tall.PNM", 2);
    assert_eq!(
        (tall.size, tall.natural, tall.at(0, 0), tall.at(0, 1)),
        ((1, 2), (1, 4), RED, [0, 0, 255, 255])
    );
    assert_eq!(pixels(&run, "Tall.PNM", 0).size, (1, 1));
    // made smaller, a pixel that is not seen gives none of its colour to the one beside it
    let edge = pixels(&run, "edge.qoi", 1);
    let near = |got: u8, wanted: u8| got.abs_diff(wanted) <= 1;
    assert!(
        edge.size == (1, 1)
            && near(edge.at(0, 0)[0], 128)
            && edge.at(0, 0)[1] == 0
            && edge.at(0, 0)[2] == 0
            && near(edge.at(0, 0)[3], 128),
        "{:?}",
        edge.at(0, 0)
    );

    let grey = pixels(&run, "grey.pgm", u32::MAX);
    assert_eq!(
        (grey.size, grey.at(0, 0), grey.at(1, 0)),
        ((2, 1), [0, 0, 0, 255], [255, 255, 255, 255])
    );
    let bits = pixels(&run, "bits.pbm", 64);
    assert_eq!(
        (bits.size, bits.at(0, 0), bits.at(1, 0)),
        ((2, 2), [0, 0, 0, 255], [255, 255, 255, 255])
    );
    run.end();
}

/// An SVG is drawn at the size asked for, larger or smaller than it gives itself, and no
/// larger than the bound.
#[test]
fn an_svg_is_drawn_at_the_size_asked_for() {
    let run = vault(
        "content-svg",
        &[
            (
                "draw.svg",
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="10" height="10" fill="#ff0000"/></svg>"##,
            ),
            (
                "half.svg",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 4"><rect width="2" height="2" fill="#0000ff" fill-opacity="0.5"/></svg>"##,
            ),
            (
                "text.svg",
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><text x="4" y="32" font-size="32" font-family="sans-serif">Hi</text></svg>"##,
            ),
            (
                "huge.svg",
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="2e9"><rect width="1e9" height="1e9" fill="#ff0000"/></svg>"##,
            ),
        ],
        &[],
    );
    let small = pixels(&run, "draw.svg", 20);
    assert_eq!(
        (small.size, small.natural, small.at(2, 5), small.at(15, 5)),
        ((20, 10), (20, 10), RED, NONE)
    );
    let large = pixels(&run, "draw.svg", 200);
    assert_eq!(
        (
            large.size,
            large.natural,
            large.at(20, 50),
            large.at(98, 98),
            large.at(150, 50)
        ),
        ((200, 100), (20, 10), RED, RED, NONE)
    );
    let thumb = pixels(&run, "draw.svg", 4);
    assert_eq!(
        (thumb.size, thumb.at(0, 0), thumb.at(3, 1)),
        ((4, 2), RED, NONE)
    );
    // what is asked for beyond the bound, or not at all, is the bound, or one pixel
    assert_eq!(
        (
            pixels(&run, "draw.svg", u32::MAX).size,
            pixels(&run, "draw.svg", 0).size
        ),
        ((MOST_PX, MOST_PX / 2), (1, 1))
    );
    // half transparent: the colour premultiplied
    let half = pixels(&run, "half.svg", 8);
    assert_eq!(
        (half.size, half.natural, half.at(1, 1), half.at(1, 6)),
        ((4, 8), (2, 4), [0, 0, 128, 128], NONE)
    );
    // an SVG that gives itself a size no picture has is drawn at the size asked for
    let huge = pixels(&run, "huge.svg", 64);
    assert_eq!(
        (huge.size, huge.at(16, 16), huge.at(16, 48)),
        ((32, 64), RED, NONE)
    );
    // text is drawn with the fonts of the system (where the tests run on one that has some
    // `fontdb` finds: this is about the fonts being asked for at all)
    let text = pixels(&run, "text.svg", 80);
    assert_eq!(text.size, (80, 40));
    #[cfg(target_os = "macos")]
    assert!(
        text.rgba.chunks(4).any(|px| px[3] > 0),
        "the text left no ink: no font was found"
    );
    run.end();
}

/// Nothing in an SVG is run, and nothing it names outside itself is read: no script, no
/// animation, no picture by a path or an address.
#[test]
fn an_svg_runs_nothing_and_fetches_nothing() {
    let green = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#00ff00"/></svg>"##;
    let root = Run::folders("content-svg-safe", &[("green.svg", green)]);
    let inner = root
        .join("Documents/Vault/green.svg")
        .to_string_lossy()
        .into_owned();
    // (pictures an SVG holds in itself: an SVG, and one that is compressed)
    let (packed, plain) = (base64(&gzip(green.as_bytes())), base64(green.as_bytes()));
    let outer = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="60" height="10">
<script>document.documentElement.setAttribute("width", "400")</script>
<script xlink:href="http://127.0.0.1:9/x.js"/>
<rect width="10" height="10" fill="#ff0000" onload="alert(1)"><animate attributeName="fill" to="#0000ff" dur="1s" fill="freeze"/></rect>
<image x="10" width="10" height="10" xlink:href="green.svg"/>
<image x="20" width="10" height="10" href="{inner}"/>
<image x="20" width="10" height="10" href="file://{inner}"/>
<image x="30" width="10" height="10" href="http://127.0.0.1:9/green.svg"/>
<use xlink:href="green.svg#x"/>
<image x="40" width="10" height="10" href="data:image/svg+xml;base64,{packed}"/>
<image x="50" width="10" height="10" href="data:image/svg+xml;base64,{plain}"/>
</svg>"##
    );
    fs::write(root.join("Documents/Vault/outer.svg"), outer).unwrap();
    let run = Run::on(root);
    run.app.run(Command::SwitchVault {
        dir: "Vault".into(),
    });
    let drawn = pixels(&run, "outer.svg", 60);
    assert_eq!(
        (drawn.size, drawn.natural),
        ((60, 10), (60, 10)),
        "the script changed nothing"
    );
    assert_eq!(drawn.at(5, 5), RED, "the animation was not played");
    assert_eq!(
        [drawn.at(15, 5), drawn.at(25, 5), drawn.at(35, 5)],
        [NONE; 3],
        "no picture was read from a path or an address"
    );
    assert_eq!(
        [drawn.at(45, 5), drawn.at(55, 5)],
        [NONE; 2],
        "no picture the SVG holds in itself was unpacked"
    );
    run.end();
}

/// A file that holds no picture, or one too large, is said to: no panic, and no memory
/// taken for what its first bytes claim.
#[test]
fn a_broken_or_oversized_picture_is_said_to_be() {
    const NO: &str = "This picture could not be read.";
    const LARGE: &str = "This picture is too large to be shown here.";
    let mut cut = ppm(8, &[[1, 2, 3]; 32]);
    cut.truncate(40);
    let mut claims = [
        b"qoif".as_slice(),
        &10_000u32.to_be_bytes(),
        &10_000u32.to_be_bytes(),
        &[4, 0],
    ]
    .concat();
    claims.extend([0xFF; 64]);
    let run = vault(
        "content-broken",
        &[
            ("words.qoi", "these are no pixels"),
            ("empty.ppm", ""),
            ("claims.ppm", "P6\n100000 100000\n255\nxx"),
            ("wide.pgm", "P5\n4294967295 1\n255\n"),
            ("nothing.ppm", "P6\n0 0\n255\n"),
            ("words.svg", "no picture at all"),
            (
                "open.svg",
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><rect",
            ),
            ("empty.svg", ""),
            (
                "nosize.svg",
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"0\" height=\"0\"/>",
            ),
        ],
        &[
            ("cut.ppm", cut),
            ("claims.qoi", claims),
            ("packed.svg", vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0]),
            ("pic.png", vec![0x89, b'P', b'N', b'G']),
        ],
    );
    for rel in [
        "words.qoi",
        "empty.ppm",
        "nothing.ppm",
        "cut.ppm",
        "words.svg",
        "open.svg",
        "empty.svg",
        "nosize.svg",
        "packed.svg",
    ] {
        assert_eq!(why_not(&run, rel), NO, "{rel}");
    }
    for rel in ["claims.ppm", "claims.qoi", "wide.pgm"] {
        assert_eq!(why_not(&run, rel), LARGE, "{rel}");
    }
    // a picture the system reads is not read here; the app says so in its language
    assert_eq!(run.app.picture("pic.png".into(), 64), None);
    run.app.run(Command::SetPref {
        pref: Pref::Language { index: 1 },
    });
    assert_eq!(
        run.app.picture("words.qoi".into(), 64),
        Some(Picture::Unreadable {
            why: "Dieses Bild konnte nicht gelesen werden.".into()
        })
    );
    run.end();
}

/// An embed in a note tells which file it means, what kind that is (which view shows it)
/// and the width asked for.
#[test]
fn an_embed_tells_the_kind_of_its_file() {
    let run = vault(
        "content-embeds",
        &[
            (
                "Note.md",
                "![[draw.svg|120]]\n![[tiny.qoi]]\n![[photo.jpg|64]]\n![[paper.pdf]]\n![[song.mp3]]\n![[data.json]]\n![[Book.xlsx]]\n![[Other]]\n![[gone.svg]]\n",
            ),
            ("Other.md", "o\n"),
            ("draw.svg", "<svg/>"),
            ("data.json", "{}"),
        ],
        &[
            ("tiny.qoi", vec![]),
            ("photo.jpg", vec![]),
            ("paper.pdf", vec![]),
            ("song.mp3", vec![]),
            ("Book.xlsx", vec![]),
        ],
    );
    let embeds: Vec<_> = run
        .app
        .note("Note.md".into())
        .unwrap()
        .blocks
        .into_iter()
        .filter_map(|b| match b.kind {
            BlockKind::Embed {
                shows,
                rel,
                kind,
                width,
                ..
            } => Some((shows, rel, kind, width)),
            _ => None,
        })
        .collect();
    let file = |shows, rel: &str, kind, width| (shows, Some(rel.to_string()), Some(kind), width);
    assert_eq!(
        embeds,
        [
            file(Embedded::Image, "draw.svg", FileKind::Svg, Some(120.0)),
            file(Embedded::Image, "tiny.qoi", FileKind::Pixels, None),
            file(Embedded::Image, "photo.jpg", FileKind::Picture, Some(64.0)),
            file(Embedded::Pdf, "paper.pdf", FileKind::Pdf, None),
            file(Embedded::Audio, "song.mp3", FileKind::Audio, None),
            file(Embedded::Text, "data.json", FileKind::Text, None),
            file(Embedded::Sheets, "Book.xlsx", FileKind::Office, None),
            file(Embedded::Note, "Other.md", FileKind::Note, None),
            (Embedded::Missing, None, None, None),
        ]
    );
    run.end();
}

/// A file from outside becomes an attachment as in the window: copied into the folder the
/// vault names for them, under a name that is free there, and the embed for the note names
/// it as briefly as it may. A pasted picture gets the name of one. What cannot be added
/// is told, and nothing is made. A text file has its whole loaded from the palette.
#[test]
fn a_file_is_attached_by_the_rules_of_the_vault() {
    let run = vault(
        "attach",
        &[
            ("Note.md", "n\n"),
            ("assets/photo.png", "old"),
            ("data.csv", "a,b\n"),
        ],
        &[],
    );
    let outside = run.root.join("picked");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("photo.png"), "new").unwrap();
    let picked = outside.join("photo.png").to_string_lossy().into_owned();
    // (nothing is set: the top folder of the vault)
    assert_eq!(
        run.app.attach(picked.clone(), false).as_deref(),
        Some("![[/photo.png]]")
    );
    run.app.run(Command::SetPref {
        pref: Pref::AttachmentFolder {
            folder: "assets".into(),
        },
    });
    assert_eq!(
        run.app.attach(picked.clone(), false).as_deref(),
        Some("![[photo 1.png]]")
    );
    assert_eq!(
        (
            run.file("assets/photo.png"),
            run.file("assets/photo 1.png"),
            run.file("photo.png")
        ),
        ("old".into(), "new".into(), "new".into())
    );
    assert!(
        run.app
            .tree()
            .iter()
            .any(|row| row.rel == "assets/photo 1.png")
    );
    // the source stays where it was
    assert!(outside.join("photo.png").exists());
    let pasted = run.app.attach(picked.clone(), true).unwrap();
    assert!(
        pasted.starts_with("![[Pasted image ") && pasted.ends_with(".png]]"),
        "{pasted}"
    );
    assert_eq!(
        run.file(&format!("assets/{}", &pasted[3..pasted.len() - 2])),
        "new"
    );
    assert!(
        run.app
            .file_path(format!("assets/{}", &pasted[3..pasted.len() - 2]))
            .is_some()
    );
    // a file that is not there, and a folder for attachments outside the vault
    let _ = run.heard();
    assert_eq!(
        run.app.attach(
            outside.join("gone.png").to_string_lossy().into_owned(),
            false
        ),
        None
    );
    assert!(matches!(run.heard().as_slice(), [Effect::Error { .. }]));
    run.app.run(Command::SetPref {
        pref: Pref::AttachmentFolder {
            folder: "../elsewhere".into(),
        },
    });
    let _ = run.heard();
    assert_eq!(
        (
            run.app.attach(picked.clone(), false),
            run.app.attach(picked, true)
        ),
        (None, None)
    );
    assert_eq!(
        run.heard()
            .iter()
            .filter(|e| matches!(e, Effect::Error { .. }))
            .count(),
        2
    );
    assert!(!run.root.join("Documents/elsewhere").exists());
    // the palette: all of a text file while one is shown
    let whole = |run: &Run| {
        run.app
            .palette("Load the whole file".into())
            .into_iter()
            .any(|row| {
                row.act
                    == PaletteAct::Ask {
                        ask: Ask::LoadWhole,
                    }
            })
    };
    run.open("Note.md");
    assert!(!whole(&run));
    run.open("data.csv");
    assert!(whole(&run));
    run.end();
}
