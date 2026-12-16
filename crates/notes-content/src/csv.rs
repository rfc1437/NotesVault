//! Values in rows, as a spreadsheet writes them to a text file: read into a table. A value in
//! double quotes may hold the separator, line breaks, and `""` for a quote.

/// The rows of a CSV file. The first is shown as the head of the table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub rows: Vec<Vec<String>>,
    /// how many values the longest row has
    pub cols: usize,
    /// what stands between two values
    pub delimiter: char,
}

/// What stands between the values of `text`: of comma, semicolon, tab and bar, the one that
/// its first lines have most of outside quotes, and each of them alike where one does (a
/// spreadsheet in a language that writes numbers with a comma separates with semicolons).
/// A comma where none tells.
pub fn delimiter(text: &str) -> char {
    const TRIED: [char; 4] = [',', ';', '\t', '|'];
    // per line, how often each stands outside quotes
    let mut counts: Vec<[usize; 4]> = vec![];
    let mut quoted = false;
    let mut row = [0; 4];
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '\n' if !quoted => {
                if row.iter().any(|n| *n > 0) {
                    counts.push(row);
                }
                row = [0; 4];
                if counts.len() == 10 {
                    break;
                }
            }
            c if !quoted => {
                if let Some(i) = TRIED.iter().position(|t| *t == c) {
                    row[i] += 1;
                }
            }
            _ => {}
        }
    }
    if row.iter().any(|n| *n > 0) && counts.len() < 10 {
        counts.push(row);
    }
    // the one every line has, most often; else the one there is most of
    let score = |i: usize| {
        (
            counts.iter().map(|r| r[i]).min().unwrap_or(0),
            counts.iter().map(|r| r[i]).sum::<usize>(),
        )
    };
    let best = (0..4).max_by_key(|i| (score(*i), 4 - i)).unwrap_or(0);
    if score(best) == (0, 0) {
        ','
    } else {
        TRIED[best]
    }
}

/// The table of `text`, its values between `delimiter` (none: `delimiter(text)`). Every
/// text is a table: what is no CSV is one of a single column.
pub fn parse(text: &str, delimiter: Option<char>) -> Table {
    let d = delimiter.unwrap_or_else(|| self::delimiter(text));
    let mut rows: Vec<Vec<String>> = vec![];
    let (mut row, mut cell) = (vec![], String::new());
    // inside quotes; the value began with a quote (what follows its closing one is kept)
    let (mut quoted, mut was_quoted) = (false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                c => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() && !was_quoted => (quoted, was_quoted) = (true, true),
            c if c == d => {
                row.push(std::mem::take(&mut cell));
                was_quoted = false;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut cell));
                was_quoted = false;
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    // (the line break at the end of the file makes no empty row)
    if !cell.is_empty() || was_quoted || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    // an empty line is a row of one empty value: no row of a table
    rows.retain(|r| !(r.len() == 1 && r[0].is_empty()));
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    Table {
        rows,
        cols,
        delimiter: d,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<Vec<String>> {
        parse(text, None).rows
    }

    /// Values, quoted ones with separators, quotes and line breaks in them, either line end,
    /// and no row for the last line break or an empty line.
    #[test]
    fn csv_is_read_into_rows() {
        assert_eq!(
            rows("a,b,c\r\n1,\"x, y\",\"say \"\"hi\"\"\"\n\n\"two\nlines\",,\n"),
            [
                vec!["a", "b", "c"],
                vec!["1", "x, y", "say \"hi\""],
                vec!["two\nlines", "", ""]
            ]
        );
        assert_eq!(parse("a,b\n1\n", None).cols, 2);
        assert_eq!(rows(""), Vec::<Vec<String>>::new());
        assert!(rows("\"\"\n").is_empty() && rows("\n\n").is_empty());
        assert_eq!(rows("one"), [vec!["one"]]);
        // a quote in the middle of a value is a character of it
        assert_eq!(rows("5\" disk,x"), [vec!["5\" disk", "x"]]);
        assert_eq!(rows("a\rb"), [vec!["a"], vec!["b"]]);
    }

    /// The separator is found from the first lines, and given where the file's name tells it.
    #[test]
    fn the_separator_is_found() {
        assert_eq!(delimiter("a;b;c\n1,5;2,5;3\n"), ';');
        assert_eq!(delimiter("a\tb\n1\t2\n"), '\t');
        assert_eq!(delimiter("a|b\n1|2\n"), '|');
        assert_eq!(delimiter("name,note\n\"x; y; z\",1\n"), ',');
        assert_eq!(delimiter("no separator at all"), ',');
        assert_eq!(delimiter(""), ',');
        assert_eq!(rows("a;b\n1,5;2\n"), [vec!["a", "b"], vec!["1,5", "2"]]);
        assert_eq!(parse("a,b\tc\n", Some('\t')).rows, [vec!["a,b", "c"]]);
    }
}
