//! Workbooks, as spreadsheet programs save them (`xlsx`, `xlsm`, `xlsb`, `xls`, `ods`): read
//! into tables, one per sheet, each the same table a CSV file is (`csv::Table`). A cell is
//! the value it held when the file was saved: a formula is its result, a date is written out.
//!
//! `markdown` gives a workbook as text, for the agent and the scripts, which read no tables.
use crate::csv::Table;
use calamine::{Data, Reader};

/// How many columns of a sheet are kept. (How many rows, and how large a file is read at
/// all, is said by who reads it: the settings of the app.)
pub const MAX_COLS: usize = 500;

/// A sheet of a workbook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub name: String,
    /// its cells from the first that holds something to the last; the first row is shown as
    /// the head
    pub table: Table,
    /// how many rows and columns it has beyond those kept
    pub more_rows: usize,
    pub more_cols: usize,
}

/// A workbook: its sheets in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    pub sheets: Vec<Sheet>,
}

/// The workbook whose file holds `bytes`, with `max_rows` rows of each sheet at most (0:
/// all of them). Which kind it is, the bytes say. None: no workbook that can be read
/// (damaged, protected by a password, something else).
pub fn open(bytes: Vec<u8>, max_rows: usize) -> Option<Book> {
    let max_rows = if max_rows == 0 { usize::MAX } else { max_rows };
    let mut book = calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes)).ok()?;
    let mut sheets = vec![];
    for name in book.sheet_names() {
        // (a sheet that cannot be read is left out; a chart sheet has no cells)
        let Ok(range) = book.worksheet_range(&name) else {
            continue;
        };
        let (height, width) = range.get_size();
        let rows: Vec<Vec<String>> = range
            .rows()
            .take(max_rows)
            .map(|row| {
                let mut cells: Vec<String> = row.iter().take(MAX_COLS).map(cell).collect();
                // (what trails empty is not there)
                cells.truncate(
                    cells
                        .iter()
                        .rposition(|c| !c.is_empty())
                        .map_or(0, |i| i + 1),
                );
                cells
            })
            .collect();
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        sheets.push(Sheet {
            name,
            table: Table {
                rows,
                cols,
                delimiter: ',',
            },
            more_rows: height.saturating_sub(max_rows),
            more_cols: width.saturating_sub(MAX_COLS),
        });
    }
    Some(Book { sheets })
}

/// What a cell shows.
fn cell(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => number(*f),
        Data::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        Data::Error(e) => e.to_string(),
        Data::DateTime(t) if t.is_duration() => {
            let secs = (t.as_f64() * 86_400.0).round() as i64;
            format!(
                "{}{}:{:02}:{:02}",
                if secs < 0 { "-" } else { "" },
                secs.abs() / 3600,
                secs.abs() / 60 % 60,
                secs.abs() % 60
            )
        }
        Data::DateTime(t) => {
            let (y, mo, d, h, mi, s, _) = t.to_ymd_hms_milli();
            let (date, time) = (
                format!("{y:04}-{mo:02}-{d:02}"),
                format!("{h:02}:{mi:02}:{s:02}"),
            );
            match (t.as_f64() < 1.0, (h, mi, s) == (0, 0, 0)) {
                // (a time of day alone)
                (true, _) => time,
                (false, true) => date,
                (false, false) => format!("{date} {time}"),
            }
        }
    }
}

/// A number as a spreadsheet shows it: the 15 digits it keeps, no noise after them
/// (`0.1 + 0.2` is `0.3`).
fn number(f: f64) -> String {
    if !f.is_finite() {
        return f.to_string();
    }
    format!("{f:.14e}").parse::<f64>().unwrap_or(f).to_string()
}

impl Book {
    /// The workbook as Markdown: each sheet under a heading with its name, as a table whose
    /// head is the first row. A long sheet is cut, and says so.
    pub fn markdown(&self, max_rows: usize) -> String {
        // (the head is a row more)
        let most = if max_rows == 0 {
            usize::MAX
        } else {
            max_rows.saturating_add(1)
        };
        let mut out = String::new();
        for s in &self.sheets {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&format!("## {}\n\n", s.name));
            let t = &s.table;
            if t.cols == 0 {
                out.push_str("(empty)\n");
                continue;
            }
            // (one line per row: a bar or a line break in a value would end its cell)
            let value = |v: &str| {
                v.replace('\\', "\\\\")
                    .replace('|', "\\|")
                    .replace("\r\n", " ")
                    .replace(['\n', '\r'], " ")
            };
            let line = |row: &[String]| {
                let cells: Vec<String> = (0..t.cols)
                    .map(|i| row.get(i).map(|v| value(v)).unwrap_or_default())
                    .collect();
                format!("| {} |\n", cells.join(" | "))
            };
            for (i, row) in t.rows.iter().take(most).enumerate() {
                out.push_str(&line(row));
                if i == 0 {
                    out.push_str(&format!("|{}\n", " --- |".repeat(t.cols)));
                }
            }
            let more = t.rows.len().saturating_sub(most) + s.more_rows;
            if more > 0 {
                out.push_str(&format!("\n[{more} more rows are not given.]\n"));
            }
            if s.more_cols > 0 {
                out.push_str(&format!(
                    "\n[{} more columns are not given.]\n",
                    s.more_cols
                ));
            }
        }
        out
    }
}

/// Files for tests, made here without a spreadsheet program.
#[cfg(any(test, feature = "test-hooks"))]
pub mod fixture {
    /// A zip archive of `files` (name, content), stored as they are.
    pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, data) in files {
            out.start_file(*name, stored)
                .expect("a fixture entry starts");
            out.write_all(data).expect("a fixture entry is written");
        }
        out.finish().expect("a fixture archive ends").into_inner()
    }

    /// An `xlsx` workbook of `sheets` (name, rows of cells). A cell that reads as a number
    /// is one; `=…` is a formula whose result is not saved; anything else is a text.
    pub fn xlsx(sheets: &[(&str, &[&[&str]])]) -> Vec<u8> {
        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        };
        const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
        let mut types = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>"
        );
        let mut book = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><workbook xmlns=\"{NS}\" xmlns:r=\"{REL}\"><sheets>"
        );
        let mut rels = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"{PKG}/relationships\">"
        );
        let mut files: Vec<(String, String)> = vec![];
        for (i, (name, rows)) in sheets.iter().enumerate() {
            let n = i + 1;
            types.push_str(&format!("<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"));
            book.push_str(&format!(
                "<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>",
                esc(name)
            ));
            rels.push_str(&format!("<Relationship Id=\"rId{n}\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"));
            let mut xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><worksheet xmlns=\"{NS}\"><sheetData>"
            );
            for (r, row) in rows.iter().enumerate() {
                xml.push_str(&format!("<row r=\"{}\">", r + 1));
                for (c, v) in row.iter().enumerate() {
                    // (26 columns will do here)
                    let at = format!("{}{}", (b'A' + c as u8) as char, r + 1);
                    if v.is_empty() {
                    } else if let Some(f) = v.strip_prefix('=') {
                        xml.push_str(&format!("<c r=\"{at}\"><f>{}</f></c>", esc(f)));
                    } else if v.parse::<f64>().is_ok() {
                        xml.push_str(&format!("<c r=\"{at}\"><v>{v}</v></c>"));
                    } else {
                        xml.push_str(&format!("<c r=\"{at}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", esc(v)));
                    }
                }
                xml.push_str("</row>");
            }
            xml.push_str("</sheetData></worksheet>");
            files.push((format!("xl/worksheets/sheet{n}.xml"), xml));
        }
        types.push_str("</Types>");
        book.push_str("</sheets></workbook>");
        rels.push_str("</Relationships>");
        let root = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
        );
        files.extend([
            ("[Content_Types].xml".to_string(), types),
            ("_rels/.rels".to_string(), root),
            ("xl/workbook.xml".to_string(), book),
            ("xl/_rels/workbook.xml.rels".to_string(), rels),
        ]);
        zip(&files
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_bytes()))
            .collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A workbook is its sheets as tables, and as Markdown for who reads text.
    #[test]
    fn a_workbook_is_read_into_tables() {
        let bytes = fixture::xlsx(&[
            (
                "Stock",
                &[
                    &["Fruit", "Count", "Note"],
                    &["Apple", "3", "red | green"],
                    &["Pear", "0.5", ""],
                    &["", "", ""],
                    &["Sum", "=SUM(B2:B3)", "two\nlines"],
                ],
            ),
            ("Empty", &[]),
            ("A & B", &[&["only"]]),
        ]);
        let book = open(bytes.clone(), 0).unwrap();
        assert_eq!(
            book.sheets
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["Stock", "Empty", "A & B"]
        );
        let stock = &book.sheets[0].table;
        assert_eq!((stock.cols, stock.rows.len()), (3, 5));
        assert_eq!(stock.rows[1], ["Apple", "3", "red | green"]);
        assert_eq!(stock.rows[2], ["Pear", "0.5"]);
        assert!(stock.rows[3].is_empty());
        assert_eq!(
            (
                book.sheets[1].table.cols,
                book.sheets[0].more_rows,
                book.sheets[0].more_cols
            ),
            (0, 0, 0)
        );
        let md = book.markdown(0);
        assert!(md.starts_with("## Stock\n\n| Fruit | Count | Note |\n| --- | --- | --- |\n| Apple | 3 | red \\| green |\n| Pear | 0.5 |  |\n|  |  |  |\n| Sum |"), "{md}");
        assert!(
            md.contains("| two lines |\n\n## Empty\n\n(empty)\n\n## A & B\n\n| only |\n| --- |\n"),
            "{md}"
        );
        // what is no workbook is none, and no panic
        for not in [
            &b""[..],
            b"a,b\n1,2\n",
            b"PK\x03\x04 broken",
            &fixture::zip(&[("a.txt", b"x")]),
        ] {
            assert_eq!(open(not.to_vec(), 0), None);
        }
        // no more rows than asked for are kept, and how many more there are is said
        let cut = open(bytes, 2).unwrap();
        assert_eq!(
            (cut.sheets[0].table.rows.len(), cut.sheets[0].more_rows),
            (2, 3)
        );
        assert!(cut.markdown(0).contains("[3 more rows are not given.]"));
        assert!(
            book.markdown(1)
                .contains("| Apple | 3 | red \\| green |\n\n[3 more rows are not given.]"),
            "{}",
            book.markdown(1)
        );
    }

    /// Numbers and dates are written as a spreadsheet shows them.
    #[test]
    fn cells_are_written_out() {
        use calamine::{ExcelDateTime, ExcelDateTimeType};
        assert_eq!(
            (
                number(3.0),
                number(0.1 + 0.2),
                number(-2.5),
                number(1e21),
                number(1234567.891)
            ),
            (
                "3".into(),
                "0.3".into(),
                "-2.5".into(),
                "1000000000000000000000".into(),
                "1234567.891".into()
            )
        );
        let at = |v: f64, kind| cell(&Data::DateTime(ExcelDateTime::new(v, kind, false)));
        assert_eq!(at(45000.0, ExcelDateTimeType::DateTime), "2023-03-15");
        assert_eq!(
            at(45000.5, ExcelDateTimeType::DateTime),
            "2023-03-15 12:00:00"
        );
        assert_eq!(at(0.25, ExcelDateTimeType::DateTime), "06:00:00");
        assert_eq!(at(1.5, ExcelDateTimeType::TimeDelta), "36:00:00");
        assert_eq!(
            (
                cell(&Data::Bool(true)),
                cell(&Data::Empty),
                cell(&Data::Int(-4))
            ),
            ("TRUE".to_string(), String::new(), "-4".to_string())
        );
    }
}
