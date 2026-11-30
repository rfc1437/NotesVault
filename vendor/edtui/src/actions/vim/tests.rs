//! Tests of vim's grammar (NotesVault), through the key handler as typed.
use crate::events::KeyInput;
use crate::{EditorEventHandler, EditorMode, EditorState, EditorView, Index2, Lines};
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::Widget};

/// Type `keys`: a char a key (a capital with Shift), `<Esc>`, `<CR>`, `<BS>`, `<Del>`,
/// `<Up>`… named keys, `<C-x>` with Ctrl.
fn typ(h: &mut EditorEventHandler, st: &mut EditorState, keys: &str) {
    let mut rest = keys;
    while let Some(c) = rest.chars().next() {
        let key = if c == '<' && rest.len() > 1 && rest[1..].contains('>') {
            let end = rest.find('>').unwrap();
            let name = &rest[1..end];
            rest = &rest[end + 1..];
            use crossterm::event::KeyCode as K;
            match name {
                "Esc" => KeyInput::new(K::Esc),
                "CR" => KeyInput::new(K::Enter),
                "BS" => KeyInput::new(K::Backspace),
                "Del" => KeyInput::new(K::Delete),
                "Up" => KeyInput::new(K::Up),
                "Down" => KeyInput::new(K::Down),
                "Left" => KeyInput::new(K::Left),
                "Right" => KeyInput::new(K::Right),
                "PgDn" => KeyInput::new(K::PageDown),
                "PgUp" => KeyInput::new(K::PageUp),
                "lt" => KeyInput::new('<'),
                n if n.starts_with("C-") => KeyInput::ctrl(n.chars().nth(2).unwrap()),
                n => panic!("no key {n}"),
            }
        } else {
            rest = &rest[c.len_utf8()..];
            if c.is_uppercase() {
                KeyInput::shift(c)
            } else {
                KeyInput::new(c)
            }
        };
        h.on_key_event(key, st);
    }
}

/// A state of `text` with the cursor at (`row`, `col`), and vim's keys.
fn ed(text: &str, row: usize, col: usize) -> (EditorEventHandler, EditorState) {
    let mut st = EditorState::new(Lines::from(text));
    st.set_clipboard(crate::clipboard::InternalClipboard::default());
    st.cursor = Index2::new(row, col);
    (EditorEventHandler::vim_mode(), st)
}

fn text(st: &EditorState) -> String {
    st.lines.to_string()
}

fn clip(st: &mut EditorState) -> String {
    use crate::clipboard::ClipboardTrait;
    st.clip.get_text()
}

/// Draw the editor `w`×`h` (lines wrapping at words): the rows as text.
fn draw(st: &mut EditorState, w: u16, h: u16) -> Vec<String> {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    let theme = crate::EditorTheme::default().hide_status_line();
    EditorView::new(st).theme(theme).wrap(true).tab_width(4).render(area, &mut buf);
    // (the cell after a wide char is part of it)
    let row = |y| {
        let mut out = String::new();
        let mut x = 0;
        while x < w {
            let s = buf[(x, y)].symbol();
            out.push_str(s);
            x += unicode_width::UnicodeWidthStr::width(s).max(1) as u16;
        }
        out.trim_end().to_string()
    };
    (0..h).map(row).collect()
}

const PROSE: &str = "The quick brown fox jumps over the lazy dog and keeps on running far away";

#[test]
fn counts_on_motions_and_operators() {
    let (mut h, mut st) = ed("l0\nl1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\nl11", 0, 0);
    typ(&mut h, &mut st, "5j");
    assert_eq!(st.cursor, Index2::new(5, 0));
    typ(&mut h, &mut st, "10G");
    assert_eq!(st.cursor.row, 9);
    typ(&mut h, &mut st, "3gg");
    assert_eq!(st.cursor.row, 2);
    typ(&mut h, &mut st, "G");
    assert_eq!(st.cursor.row, 11, "G without a count: the last line");
    typ(&mut h, &mut st, "gg2dd");
    assert!(text(&st).starts_with("l2\nl3"));
    assert_eq!(clip(&mut st), "\nl0\nl1", "both lines in the register");
    typ(&mut h, &mut st, "u");
    assert!(text(&st).starts_with("l0\nl1\nl2"));
    typ(&mut h, &mut st, "2yyG3p");
    assert!(text(&st).ends_with("l11\nl0\nl1\nl0\nl1\nl0\nl1"), "{}", text(&st));

    let (mut h, mut st) = ed("one two three four five six seven", 0, 0);
    typ(&mut h, &mut st, "3w");
    assert_eq!(st.cursor.col, 14);
    typ(&mut h, &mut st, "0d3w");
    assert_eq!(text(&st), "four five six seven");
    assert_eq!(clip(&mut st), "one two three ");
    typ(&mut h, &mut st, "u03dw");
    assert_eq!(text(&st), "four five six seven");
    typ(&mut h, &mut st, "u02d2w");
    assert_eq!(text(&st), "five six seven", "the counts multiply");
    typ(&mut h, &mut st, "3x");
    assert_eq!(text(&st), "e six seven");
    typ(&mut h, &mut st, "$5x");
    assert_eq!(text(&st), "e six seve", "x stops at the line's end");
    // `d0`: the 0 is a motion after an operator, `d10w` a count
    let (mut h, mut st) = ed("a b c d e f g h i j k l m", 0, 6);
    typ(&mut h, &mut st, "d0");
    assert_eq!(text(&st), "d e f g h i j k l m");
    typ(&mut h, &mut st, "d9w");
    assert_eq!(text(&st), "m");
    typ(&mut h, &mut st, "u0d10w");
    assert_eq!(text(&st), "", "the last word: up to the line's end");
}

#[test]
fn replace_toggle_case_and_join() {
    let (mut h, mut st) = ed("hello world", 0, 0);
    typ(&mut h, &mut st, "rJ");
    assert_eq!((text(&st).as_str(), st.cursor.col), ("Jello world", 0));
    typ(&mut h, &mut st, "w3rx");
    assert_eq!((text(&st).as_str(), st.cursor.col), ("Jello xxxld", 8));
    typ(&mut h, &mut st, "9ry");
    assert_eq!(text(&st), "Jello xxxld", "not enough chars: nothing");
    typ(&mut h, &mut st, "0l.");
    assert_eq!(text(&st), "Jxxxo xxxld", "`.` repeats with the count");
    typ(&mut h, &mut st, "0~");
    assert_eq!((text(&st).as_str(), st.cursor.col), ("jxxxo xxxld", 1));
    typ(&mut h, &mut st, "4~");
    assert_eq!((text(&st).as_str(), st.cursor.col), ("jXXXO xxxld", 5));
    typ(&mut h, &mut st, "wgUiw0guw");
    assert_eq!(text(&st), "jxxxo XXXLD");
    typ(&mut h, &mut st, "g~~");
    assert_eq!(text(&st), "JXXXO xxxld");

    // J: leading blanks of the next line go, one space between (none after a blank, before
    // a `)` or for an empty line); the cursor at the join
    let (mut h, mut st) = ed("- one\n    two\nthree \nfour\n\nfive(\n)", 0, 0);
    typ(&mut h, &mut st, "J");
    assert_eq!(text(&st), "- one two\nthree \nfour\n\nfive(\n)");
    assert_eq!(st.cursor.col, 5);
    typ(&mut h, &mut st, "j3J");
    assert_eq!(text(&st), "- one two\nthree four\nfive(\n)");
    typ(&mut h, &mut st, "jJ");
    assert_eq!(text(&st), "- one two\nthree four\nfive()");
    typ(&mut h, &mut st, "u");
    assert_eq!(text(&st), "- one two\nthree four\nfive(\n)", "one undo step");
    let (mut h, mut st) = ed("a\n  b", 0, 0);
    typ(&mut h, &mut st, "gJ");
    assert_eq!(text(&st), "a  b");
}

#[test]
fn shift_lines_by_the_host_shift_or_a_tab() {
    let (mut h, mut st) = ed("one\n\ntwo\nthree", 0, 0);
    typ(&mut h, &mut st, ">>");
    assert_eq!(text(&st), "\tone\n\ntwo\nthree");
    typ(&mut h, &mut st, "3>>");
    assert_eq!(text(&st), "\t\tone\n\n\ttwo\nthree", "an empty line is not shifted");
    typ(&mut h, &mut st, "<j");
    assert_eq!(text(&st), "\tone\n\n\ttwo\nthree");
    typ(&mut h, &mut st, "Vjj<lt>");
    assert_eq!(text(&st), "one\n\ntwo\nthree");
    assert_eq!(st.mode, EditorMode::Normal);
    // the host's shift (a Markdown list item: after the quote marker)
    st.set_line_shift(|l, more| match (l.strip_prefix("> "), more) {
        (Some(rest), true) => format!(">   {rest}"),
        (Some(rest), false) => format!("> {}", rest.strip_prefix("  ").unwrap_or(rest)),
        (None, true) => format!("  {l}"),
        (None, false) => l.strip_prefix("  ").unwrap_or(l).to_string(),
    });
    st.lines = Lines::from("> - a\n- b");
    st.cursor = Index2::new(0, 0);
    typ(&mut h, &mut st, "2>>");
    assert_eq!(text(&st), ">   - a\n  - b");
    assert_eq!(st.cursor, Index2::new(0, 0));
    typ(&mut h, &mut st, "j.");
    assert_eq!(text(&st), ">   - a\n    - b", "`.` shifts again (one line: the count was two, one is left)");
}

#[test]
fn text_objects_and_their_operators() {
    let (mut h, mut st) = ed("say \"hello there\" (to [the] world) now", 0, 7);
    typ(&mut h, &mut st, "yiw");
    assert_eq!((clip(&mut st).as_str(), st.cursor.col), ("hello", 5));
    typ(&mut h, &mut st, "yaw");
    assert_eq!(clip(&mut st), "hello ");
    typ(&mut h, &mut st, "ci\"hi<Esc>");
    assert_eq!(text(&st), "say \"hi\" (to [the] world) now");
    typ(&mut h, &mut st, "fwdi(");
    assert_eq!(text(&st), "say \"hi\" () now");
    typ(&mut h, &mut st, "u");
    typ(&mut h, &mut st, "Fhda[");
    assert_eq!(text(&st), "say \"hi\" (to  world) now");
    typ(&mut h, &mut st, "0da\"");
    assert_eq!(text(&st), "say (to  world) now");
    typ(&mut h, &mut st, "$daw");
    assert_eq!(text(&st), "say (to  world)", "no blanks after: those before");
    typ(&mut h, &mut st, "0wwdiw");
    assert_eq!(text(&st), "say (  world)");
    typ(&mut h, &mut st, "0caWx<Esc>");
    assert_eq!(text(&st), "x(  world)");
    // over lines: `ci{` on a block takes its lines whole
    let (mut h, mut st) = ed("fn x() {\n    let a = 1;\n    let b = 2;\n}", 1, 5);
    typ(&mut h, &mut st, "ci{done<Esc>");
    assert_eq!(text(&st), "fn x() {\n    done\n}");
    typ(&mut h, &mut st, "ya{");
    assert_eq!(clip(&mut st), "{\n    done\n}");
    // paragraphs
    let (mut h, mut st) = ed("a\nb\n\nc\nd\n\ne", 3, 0);
    typ(&mut h, &mut st, "yip");
    assert_eq!(clip(&mut st), "\nc\nd");
    typ(&mut h, &mut st, "dap");
    assert_eq!(text(&st), "a\nb\n\ne");
    // a WORD
    let (mut h, mut st) = ed("x foo.bar-baz y", 0, 5);
    typ(&mut h, &mut st, "diW");
    assert_eq!(text(&st), "x  y");
}

#[test]
fn the_short_forms() {
    let (mut h, mut st) = ed("alpha beta\ngamma", 0, 6);
    typ(&mut h, &mut st, "D");
    assert_eq!((text(&st).as_str(), st.cursor.col), ("alpha \ngamma", 5));
    typ(&mut h, &mut st, "X");
    assert_eq!(text(&st), "alph \ngamma", "the char before the cursor");
    typ(&mut h, &mut st, "0Cx<Esc>");
    assert_eq!(text(&st), "x\ngamma");
    typ(&mut h, &mut st, "jsG<Esc>");
    assert_eq!(text(&st), "x\nGamma");
    typ(&mut h, &mut st, "Y");
    assert_eq!(clip(&mut st), "\nGamma");
    typ(&mut h, &mut st, "Snew<Esc>");
    assert_eq!(text(&st), "x\nnew");
    typ(&mut h, &mut st, "yyP");
    assert_eq!(text(&st), "x\nnew\nnew");
    // `s` on an empty line: insert mode all the same
    let (mut h, mut st) = ed("", 0, 0);
    typ(&mut h, &mut st, "sab<Esc>");
    assert_eq!(text(&st), "ab");
    // `S` keeps the indent
    let (mut h, mut st) = ed("    - item", 0, 6);
    typ(&mut h, &mut st, "Sz<Esc>");
    assert_eq!(text(&st), "    z");
}

#[test]
fn word_motions_and_finds() {
    let (mut h, mut st) = ed("foo.bar baz-qux end\nnext", 0, 0);
    typ(&mut h, &mut st, "w");
    assert_eq!(st.cursor.col, 3);
    typ(&mut h, &mut st, "0W");
    assert_eq!(st.cursor.col, 8);
    typ(&mut h, &mut st, "E");
    assert_eq!(st.cursor.col, 14);
    typ(&mut h, &mut st, "B");
    assert_eq!(st.cursor.col, 8);
    typ(&mut h, &mut st, "e");
    assert_eq!(st.cursor.col, 10);
    typ(&mut h, &mut st, "ge");
    assert_eq!(st.cursor.col, 6);
    typ(&mut h, &mut st, "$w");
    assert_eq!(st.cursor, Index2::new(1, 0), "w goes on to the next line");
    typ(&mut h, &mut st, "b");
    assert_eq!(st.cursor, Index2::new(0, 16));
    // `dw` on the last word of a line keeps the line break
    typ(&mut h, &mut st, "dw");
    assert_eq!(text(&st), "foo.bar baz-qux \nnext");
    // non-ASCII letters are word chars
    let (mut h, mut st) = ed("Grüße aus Köln", 0, 0);
    typ(&mut h, &mut st, "w");
    assert_eq!(st.cursor.col, 6);
    typ(&mut h, &mut st, "e");
    assert_eq!(st.cursor.col, 8);
    // (and in insert mode `Ctrl-w` deletes the word before the cursor whole)
    typ(&mut h, &mut st, "A<C-w><Esc>");
    assert_eq!(text(&st), "Grüße aus ");

    let (mut h, mut st) = ed("a,b,c,d,e", 0, 0);
    typ(&mut h, &mut st, "f,");
    assert_eq!(st.cursor.col, 1);
    typ(&mut h, &mut st, ";;");
    assert_eq!(st.cursor.col, 5);
    typ(&mut h, &mut st, ",");
    assert_eq!(st.cursor.col, 3);
    typ(&mut h, &mut st, "2t,");
    assert_eq!(st.cursor.col, 6);
    typ(&mut h, &mut st, ";");
    assert_eq!(st.cursor.col, 6, "no , after it: nothing");
    typ(&mut h, &mut st, "0t,;");
    assert_eq!(st.cursor.col, 2, "`;` after `t` skips the char next to the cursor");
    typ(&mut h, &mut st, "$F,");
    assert_eq!(st.cursor.col, 7);
    typ(&mut h, &mut st, "T,");
    assert_eq!(st.cursor.col, 6);
    typ(&mut h, &mut st, "0dt,");
    assert_eq!(text(&st), ",b,c,d,e");
    typ(&mut h, &mut st, "$dF,");
    assert_eq!(text(&st), ",b,c,de", "F excludes the cursor's char? no: dF takes up to it, not it");
}

#[test]
fn brackets_paragraphs_and_lines() {
    let (mut h, mut st) = ed("if (a[1] + b) {\n  x\n}\n\nnext para\nmore\n\nend", 0, 0);
    typ(&mut h, &mut st, "%");
    assert_eq!(st.cursor, Index2::new(0, 12), "the bracket after the cursor, then its match");
    typ(&mut h, &mut st, "%");
    assert_eq!(st.cursor, Index2::new(0, 3));
    typ(&mut h, &mut st, "$%");
    assert_eq!(st.cursor, Index2::new(2, 0));
    typ(&mut h, &mut st, "gg}");
    assert_eq!(st.cursor, Index2::new(3, 0));
    typ(&mut h, &mut st, "}");
    assert_eq!(st.cursor, Index2::new(6, 0));
    typ(&mut h, &mut st, "2{");
    assert_eq!(st.cursor, Index2::new(0, 0));
    typ(&mut h, &mut st, "d}");
    assert_eq!(text(&st), "\nnext para\nmore\n\nend", "d}} from the first column: whole lines");
    typ(&mut h, &mut st, "jlld}");
    assert_eq!(text(&st), "\nne\n\nend", "from inside a line: up to the end of the paragraph");
    let (mut h, mut st) = ed("  indented\nx", 1, 0);
    typ(&mut h, &mut st, "k$^");
    assert_eq!(st.cursor.col, 2);
    typ(&mut h, &mut st, "0");
    assert_eq!(st.cursor.col, 0);
    typ(&mut h, &mut st, "5|");
    assert_eq!(st.cursor.col, 4);
    typ(&mut h, &mut st, "dj");
    assert_eq!(text(&st), "");
}

#[test]
fn dot_repeats_whole_changes() {
    let (mut h, mut st) = ed("abcdefghijkl", 0, 0);
    typ(&mut h, &mut st, "3x.");
    assert_eq!(text(&st), "ghijkl");
    typ(&mut h, &mut st, "2.");
    assert_eq!(text(&st), "ijkl", "a count replaces the change's");
    typ(&mut h, &mut st, ".");
    assert_eq!(text(&st), "kl", "and stays for the next `.`");
    let (mut h, mut st) = ed("one two three four", 0, 0);
    typ(&mut h, &mut st, "cwONE<Esc>w.");
    assert_eq!(text(&st), "ONE ONE three four");
    typ(&mut h, &mut st, "w2.");
    assert_eq!(text(&st), "ONE ONE ONE", "`2.` changes two words");
    // an insert session with Backspace and an edit of the host
    let (mut h, mut st) = ed("- a\n- b", 0, 0);
    typ(&mut h, &mut st, "Axy<BS>");
    st.host_edit(|st| {
        // (as the host continues a list on Enter)
        let row = st.cursor.row + 1;
        st.lines.insert(crate::RowIndex::new(row), vec!['-', ' ']);
        st.cursor = Index2::new(row, 2);
    });
    typ(&mut h, &mut st, "z<Esc>");
    assert_eq!(text(&st), "- ax\n- z\n- b");
    typ(&mut h, &mut st, "G.");
    assert_eq!(text(&st), "- ax\n- z\n- bx\n- z", "`.` replays the host's edit too");
    typ(&mut h, &mut st, "u");
    assert_eq!(text(&st), "- ax\n- z\n- b", "and is one undo step");
    // a visual change repeats on as much text
    let (mut h, mut st) = ed("1\n2\n3\n4\n5", 0, 0);
    typ(&mut h, &mut st, "Vjd.");
    assert_eq!(text(&st), "5");
    let (mut h, mut st) = ed("abcdef", 0, 0);
    typ(&mut h, &mut st, "vlU0l.");
    assert_eq!(text(&st), "ABCdef");
}

#[test]
fn an_insert_session_is_one_undo_step() {
    let (mut h, mut st) = ed("start", 0, 0);
    typ(&mut h, &mut st, "Aabc<BS><BS>de<Left>X<Esc>");
    assert_eq!(text(&st), "startadXe");
    typ(&mut h, &mut st, "u");
    assert_eq!(text(&st), "start");
    typ(&mut h, &mut st, "<C-r>");
    assert_eq!(text(&st), "startadXe");
    typ(&mut h, &mut st, "onew<Esc>u");
    assert_eq!(text(&st), "startadXe", "`o` and what is typed: one step");
    // an insert mode left without typing takes no step of its own
    typ(&mut h, &mut st, "xi<Esc>a<Esc>u");
    assert_eq!(text(&st), "startadXe");
    // a new change: what was undone is not redone over it
    typ(&mut h, &mut st, "xux<C-r>");
    assert_eq!(text(&st), "startade");
}

#[test]
fn visual_mode() {
    let (mut h, mut st) = ed("one two three\nfour five", 0, 4);
    typ(&mut h, &mut st, "vee");
    assert_eq!(st.cursor.col, 12);
    typ(&mut h, &mut st, "o");
    assert_eq!(st.cursor.col, 4, "o: to the other end");
    typ(&mut h, &mut st, "hy");
    assert_eq!(clip(&mut st), " two three");
    assert_eq!(st.mode, EditorMode::Normal);
    typ(&mut h, &mut st, "gv");
    assert_eq!(st.mode, EditorMode::Visual);
    typ(&mut h, &mut st, "Vd");
    assert_eq!(text(&st), "four five", "V in visual: linewise");
    typ(&mut h, &mut st, "viwrx");
    assert_eq!(text(&st), "xxxx five");
    typ(&mut h, &mut st, "wvawc!<Esc>");
    assert_eq!(text(&st), "xxxx!", "a word at the line's end: with the blank before");
    let (mut h, mut st) = ed("a\nb\nc", 0, 0);
    typ(&mut h, &mut st, "VjjJ");
    assert_eq!(text(&st), "a b c");
    let (mut h, mut st) = ed("Mixed Case", 0, 0);
    typ(&mut h, &mut st, "v$~");
    assert_eq!(text(&st), "mIXED cASE");
    typ(&mut h, &mut st, "Vu");
    assert_eq!(text(&st), "mixed case");
    typ(&mut h, &mut st, "vlv");
    assert_eq!(st.mode, EditorMode::Normal, "v in characterwise visual: out");
}

#[test]
fn words_wrap_at_blanks_and_long_words_at_chars() {
    let mut st = EditorState::new(Lines::from(PROSE));
    assert_eq!(
        draw(&mut st, 20, 6),
        ["The quick brown fox", "jumps over the lazy", "dog and keeps on", "running far away", "", ""]
    );
    assert_eq!(st.lines.to_string(), PROSE, "the text is not changed");
    let mut st = EditorState::new(Lines::from("see https://example.com/a/very/long/path here"));
    assert_eq!(draw(&mut st, 12, 5), ["see", "https://exam", "ple.com/a/ve", "ry/long/path", "here"]);
    // wide chars take two cells: a row never splits one
    let mut st = EditorState::new(Lines::from("你好世界你好 ab"));
    assert_eq!(draw(&mut st, 5, 4), ["你好", "世界", "你好", "ab"]);
    // a combining mark stays with its letter
    let mut st = EditorState::new(Lines::from("abcde\u{301} fg"));
    let rows = draw(&mut st, 5, 3);
    assert_eq!(rows[0], "abcde\u{301}");
}

#[test]
fn blanks_at_a_break_hang() {
    use crate::view::line_wrapper::LineWrapper;
    let l: Vec<char> = "word   next".chars().collect();
    // the three blanks stay with the first row (past its edge), the next starts with "next"
    assert_eq!(LineWrapper::break_points(&l, 6, 4), [0, 7]);
    assert_eq!(LineWrapper::position(&l, 6, 6, 4), (0, 5), "a hanging blank: on the row's last cell");
    assert_eq!(LineWrapper::position(&l, 7, 6, 4), (1, 0));
    // blanks at the end: an empty last row, where the cursor after them is
    let l: Vec<char> = "abc  ".chars().collect();
    assert_eq!(LineWrapper::break_points(&l, 3, 4), [0, 5]);
    assert_eq!(LineWrapper::position(&l, 5, 3, 4), (1, 0));
    // the char at a screen column
    let l: Vec<char> = "ab 你好 cd".chars().collect();
    assert_eq!(LineWrapper::break_points(&l, 4, 4), [0, 3, 6]);
    assert_eq!(LineWrapper::col_at(&l, 1, 1, 4, 4, false), 3, "the wide char covering column 1");
    assert_eq!(LineWrapper::col_at(&l, 1, 3, 4, 4, false), 4);
    assert_eq!(LineWrapper::col_at(&l, 2, 9, 4, 4, false), 7, "past the end: the last char");
    assert_eq!(LineWrapper::col_at(&l, 2, 9, 4, 4, true), 8, "in insert mode after it");
}

#[test]
fn screen_rows_move_over_wrapped_lines() {
    let (mut h, mut st) = ed(&format!("{PROSE}\nshort"), 0, 4);
    draw(&mut st, 20, 6);
    typ(&mut h, &mut st, "gj");
    assert_eq!(st.cursor, Index2::new(0, 24), "one row down, the same column: `over`");
    typ(&mut h, &mut st, "gj");
    assert_eq!(st.cursor, Index2::new(0, 44));
    typ(&mut h, &mut st, "2gj");
    assert_eq!(st.cursor, Index2::new(1, 4), "on to the next line, at its last char");
    typ(&mut h, &mut st, "gk");
    assert_eq!(st.cursor, Index2::new(0, 61), "the column kept from before");
    typ(&mut h, &mut st, "g0");
    assert_eq!(st.cursor.col, 57);
    typ(&mut h, &mut st, "g$");
    assert_eq!(st.cursor.col, 72);
    typ(&mut h, &mut st, "0j");
    assert_eq!(st.cursor, Index2::new(1, 0), "j: the next text line");
    typ(&mut h, &mut st, "k$");
    assert_eq!(st.cursor, Index2::new(0, 72));
    let pos = st.cursor_screen_position();
    draw(&mut st, 20, 6);
    assert_eq!(st.cursor_screen_position().map(|p| (p.x, p.y)), Some((15, 3)), "after `$`: the end of the last row ({pos:?})");
    // `dgj` takes the text up to the same column a row down
    let (mut h, mut st) = ed(PROSE, 0, 0);
    draw(&mut st, 20, 6);
    typ(&mut h, &mut st, "dgj");
    assert!(text(&st).starts_with("jumps over"), "{}", text(&st));
}

#[test]
fn the_view_keeps_the_cursor_in_sight() {
    let long = format!("{PROSE} {PROSE}");
    let text = format!("top\n{long}\nmiddle\n{long}\nbottom");
    let (mut h, mut st) = ed(&text, 0, 0);
    draw(&mut st, 20, 4);
    typ(&mut h, &mut st, "j$");
    let rows = draw(&mut st, 20, 4);
    let p = st.cursor_screen_position().unwrap();
    assert!(p.y < 4, "{rows:?} {p:?}");
    assert_eq!(rows[p.y as usize], "running far away", "the cursor's row is shown: {rows:?}");
    typ(&mut h, &mut st, "G");
    let rows = draw(&mut st, 20, 4);
    assert_eq!(rows[st.cursor_screen_position().unwrap().y as usize], "bottom");
    typ(&mut h, &mut st, "k0");
    let rows = draw(&mut st, 20, 4);
    assert_eq!(rows[st.cursor_screen_position().unwrap().y as usize], "The quick brown fox", "{rows:?}");
    // scrolling: half a view, a view, the cursor's row at the top, the middle, the bottom
    typ(&mut h, &mut st, "gg");
    draw(&mut st, 20, 4);
    typ(&mut h, &mut st, "<C-d>");
    assert_eq!((st.cursor.row, st.viewport_offset().1), (1, 1));
    typ(&mut h, &mut st, "<C-f>");
    let rows = draw(&mut st, 20, 4);
    // (two rows on: a view of four less two; the cursor to the top of the view)
    assert_eq!((rows[0].as_str(), st.cursor_screen_position().unwrap().y), ("running far away The", 0), "{rows:?}");
    typ(&mut h, &mut st, "<C-b><C-b>");
    draw(&mut st, 20, 4);
    assert_eq!(st.viewport_offset().1, 0);
    typ(&mut h, &mut st, "Gzt");
    assert_eq!(draw(&mut st, 20, 4)[0], "bottom");
    typ(&mut h, &mut st, "zb");
    assert_eq!(draw(&mut st, 20, 4)[0], "bottom", "the line above is taller than the rows above: not shown cut");
    let (mut h, mut st) = ed("a\nb\nc\nd\ne\nf\ng\nh\ni\nj", 0, 0);
    draw(&mut st, 20, 4);
    typ(&mut h, &mut st, "Gzb");
    assert_eq!(draw(&mut st, 20, 4), ["g", "h", "i", "j"]);
    typ(&mut h, &mut st, "kkzz");
    assert_eq!(draw(&mut st, 20, 4), ["g", "h", "i", "j"], "h in the middle (of four: the second)");
    typ(&mut h, &mut st, "zt");
    assert_eq!(draw(&mut st, 20, 4)[0], "h");
    typ(&mut h, &mut st, "L");
    assert_eq!(st.cursor.row, 9);
    typ(&mut h, &mut st, "H");
    assert_eq!(st.cursor.row, 7);
    typ(&mut h, &mut st, "M");
    assert_eq!(st.cursor.row, 8);
    typ(&mut h, &mut st, "2H");
    assert_eq!(st.cursor.row, 8);
}

#[test]
fn shift_is_taken_from_the_char() {
    let (mut h, mut st) = ed("abc def", 0, 0);
    h.on_key_event(KeyInput::shift('$'), &mut st);
    assert_eq!(st.cursor.col, 6, "`$` reported with Shift");
    let (mut h, mut st) = ed("a\nb\nc", 0, 0);
    h.on_key_event(KeyInput::with_modifiers('G', crossterm::event::KeyModifiers::NONE), &mut st);
    assert_eq!(st.cursor.row, 2, "`G` reported without Shift");
}


/// What is in the editor that a refused edit must leave alone: the text, the cursor, and
/// (seen from outside) the undo history, of which a new step would drop what can be redone.
fn untouched(h: &mut EditorEventHandler, st: &mut EditorState, what: &str, f: impl FnOnce(&mut EditorEventHandler, &mut EditorState)) {
    // a change taken back: `Ctrl-r` does it again only while no undo step was taken since
    typ(h, st, "ix<Esc>u");
    let (before, cursor) = (text(st), st.cursor);
    f(h, st);
    assert_eq!(st.lines.len(), before.split('\n').count(), "{what}: the text is as it was");
    assert!(text(st) == before, "{what}: the text is as it was ({} chars, {} before)", text(st).len(), before.len());
    assert_eq!(st.cursor, cursor, "{what}: the cursor is where it was");
    typ(h, st, "<C-r>");
    assert!(text(st) != before, "{what}: no undo step was taken (the redo is still there)");
    typ(h, st, "u");
    assert!(text(st) == before);
}

const HUGE: &str = "99999999999999999999999999999999";

/// Counts typed are bounded (`MAX_COUNT`): however many digits, both counts multiplied, on
/// every motion, operator and text object; the cursor stays in the text and nothing loops
/// or overflows (these tests run with overflow checks).
#[test]
fn huge_counts_typed_stay_in_the_text() {
    use crate::actions::MAX_COUNT;
    let doc = "one two (three)\n\n  four five\nsix\n\nseven eight";
    for keys in ["j", "k", "l", "h", "gj", "gk", "w", "W", "e", "E", "b", "B", "ge", "gE", "G", "gg", "$", "|", "_", "}", "{", "H", "M", "L", "%", "fe", "Fe", "te", "Te", ";", ","] {
        for at in [(0, 0), (2, 5), (5, 10)] {
            let (mut h, mut st) = ed(doc, at.0, at.1);
            draw(&mut st, 12, 4);
            typ(&mut h, &mut st, "fe");
            typ(&mut h, &mut st, &format!("{HUGE}{keys}"));
            assert!(st.cursor.row < 6 && st.cursor.col <= st.lines.len_col(st.cursor.row).unwrap(), "{keys} from {at:?}: {:?}", st.cursor);
            assert_eq!(text(&st), doc, "{keys}");
            draw(&mut st, 12, 4);
            // (and under every operator, the count before it, after it and both)
            for op in ["d", "c", "y", ">", "<", "g~", "gu", "gU", "v"] {
                for typed in [format!("{HUGE}{op}{keys}"), format!("{op}{HUGE}{keys}"), format!("{HUGE}{op}{HUGE}{keys}")] {
                    let (mut h, mut st) = ed(doc, at.0, at.1);
                    draw(&mut st, 12, 4);
                    typ(&mut h, &mut st, "fe");
                    typ(&mut h, &mut st, &typed);
                    assert!(st.cursor.row < st.lines.len().max(1), "{typed} from {at:?}");
                    typ(&mut h, &mut st, "<Esc>");
                    draw(&mut st, 12, 4);
                }
            }
        }
    }
    for keys in ["x", "X", "dd", "cc", "yy", ">>", "<lt><lt>", "g~~", "~", "J", "gJ", "rx", "s", "S", "D", "C", "Y", "diw", "daw", "dip", "dap", "di(", "da(", "viw", "vap", "vj>", "."] {
        let (mut h, mut st) = ed(doc, 2, 5);
        typ(&mut h, &mut st, "x");
        typ(&mut h, &mut st, &format!("{HUGE}{keys}<Esc>"));
        assert!(st.cursor.row < st.lines.len(), "{keys}");
        draw(&mut st, 12, 4);
    }
    // the count taken is the largest there is: the lines from the cursor's on, the chars of
    // the line, the last line
    let (mut h, mut st) = ed(doc, 2, 0);
    typ(&mut h, &mut st, &format!("{HUGE}dd"));
    assert_eq!(text(&st), "one two (three)\n");
    let (mut h, mut st) = ed(doc, 0, 4);
    typ(&mut h, &mut st, &format!("{HUGE}x"));
    assert_eq!(text(&st).lines().next(), Some("one "));
    typ(&mut h, &mut st, &format!("2d{HUGE}j"));
    assert_eq!(text(&st), "");
    // one more than the largest count is the largest count
    let (mut h, mut st) = ed("", 0, 0);
    typ(&mut h, &mut st, "ia<Esc>yl");
    typ(&mut h, &mut st, &format!("{}p", MAX_COUNT + 1));
    assert_eq!(st.lines.len_col(0), Some(1 + MAX_COUNT));
    typ(&mut h, &mut st, "0l1000d1000l");
    assert_eq!(text(&st), "a", "1000×1000 chars deleted: all there are after the first");
    typ(&mut h, &mut st, "uu");
    assert_eq!(text(&st), "a");
    // ordinary counts are what they were
    let (mut h, mut st) = ed("a b c d e f g h\n1\n2\n3\n4", 0, 0);
    typ(&mut h, &mut st, "2d3w");
    assert_eq!(text(&st).lines().next(), Some("g h"));
    typ(&mut h, &mut st, "yl3pj2.");
    assert_eq!(text(&st), "gggg h\n1gg\n2\n3\n4", "3p, and `2.` puts two where `.` would have put three");
    typ(&mut h, &mut st, "j.");
    assert_eq!(text(&st), "gggg h\n1gg\n2gg\n3\n4", "the count of `2.` is kept");
}

/// A counted put is done up to `MAX_GROWTH` chars added and not at all past it; without a
/// count the clipboard is put whatever its size.
#[test]
fn puts_are_bounded_by_what_they_add() {
    use crate::actions::{Execute, Put, RepeatLastChange, MAX_GROWTH};
    use crate::clipboard::ClipboardTrait;
    // chars: "ab" (two) fits MAX_GROWTH / 2 times
    let (mut h, mut st) = ed("ab\nsecond", 0, 0);
    let n = MAX_GROWTH / 2;
    typ(&mut h, &mut st, &format!("y2l{n}p"));
    assert_eq!((st.lines.len(), st.lines.len_col(0)), (2, Some(2 + MAX_GROWTH)));
    assert_eq!(st.cursor, Index2::new(0, MAX_GROWTH), "on the last char put");
    typ(&mut h, &mut st, "u");
    assert_eq!(text(&st), "ab\nsecond");
    for keys in [format!("{}p", n + 1), format!("{}P", n + 1), format!("{HUGE}p"), format!("{HUGE}P")] {
        untouched(&mut h, &mut st, &keys, |h, st| typ(h, st, &keys));
    }
    // (as the action itself, with any count)
    for before in [false, true] {
        untouched(&mut h, &mut st, "Put usize::MAX", |_, st| Put { before, count: Some(usize::MAX) }.execute(st));
        untouched(&mut h, &mut st, "Put n + 1", |_, st| Put { before, count: Some(n + 1) }.execute(st));
    }
    Put { before: true, count: Some(n) }.execute(&mut st);
    assert_eq!(st.lines.len_col(0), Some(2 + MAX_GROWTH));
    typ(&mut h, &mut st, "u");

    // whole lines: "\nab" is three (the line break counts)
    let n = MAX_GROWTH / 3;
    typ(&mut h, &mut st, &format!("yyj{n}p"));
    assert_eq!(st.lines.len(), 2 + n);
    assert_eq!(st.cursor, Index2::new(2, 0), "on the first line put");
    assert_eq!(crate::actions::vim::line(&st.lines, 1 + n), ['a', 'b']);
    typ(&mut h, &mut st, &format!("u{n}P"));
    assert_eq!((st.lines.len(), st.cursor), (2 + n, Index2::new(1, 0)));
    assert_eq!(crate::actions::vim::line(&st.lines, 1 + n), ['s', 'e', 'c', 'o', 'n', 'd'], "above the cursor's line");
    typ(&mut h, &mut st, "u");
    assert_eq!(text(&st), "ab\nsecond");
    for keys in [format!("{}p", n + 1), format!("{}P", n + 1), format!("{HUGE}p")] {
        untouched(&mut h, &mut st, &keys, |h, st| typ(h, st, &keys));
    }

    // chars over several lines ("x\n": two), put near the start of a long text: the lines
    // go in at once, the line the cursor was in split around them
    let n = MAX_GROWTH / 2;
    let long: String = "ab\n".to_string() + &"tail\n".repeat(50_000) + "end";
    let (mut h2, mut st2) = ed(&long, 0, 0);
    st2.clip.set_text("x\n".to_string());
    typ(&mut h2, &mut st2, &format!("{n}p"));
    assert_eq!((st2.lines.len(), st2.cursor), (50_002 + n, Index2::new(0, 1)), "the cursor at the start of what was put");
    let row = |st: &EditorState, r: usize| crate::actions::vim::line(&st.lines, r).iter().collect::<String>();
    assert_eq!((row(&st2, 0).as_str(), row(&st2, 1).as_str(), row(&st2, n - 1).as_str(), row(&st2, n).as_str(), row(&st2, n + 1).as_str()), ("ax", "x", "x", "b", "tail"));
    assert_eq!(row(&st2, 50_001 + n), "end");
    typ(&mut h2, &mut st2, "u");
    assert!(text(&st2) == long);
    untouched(&mut h2, &mut st2, "x\\n too often", |h, st| typ(h, st, &format!("{}P", n + 1)));
    // (the same text put once, and with empty lines in it and at its ends)
    for (clip, keys, want, cursor) in [
        ("x\ny", "p", "ax\nyb\ncd", (0, 1)),
        ("x\ny", "P", "x\nyab\ncd", (0, 0)),
        ("x\n", "2p", "ax\nx\nb\ncd", (0, 1)),
        ("x\n\ny\n", "p", "ax\n\ny\nb\ncd", (0, 1)),
        ("x\n\n", "jp", "ab\ncx\n\nd", (1, 1)),
        ("xy", "j$3p", "ab\ncdxyxyxy", (1, 7)),
    ] {
        let (mut h2, mut st2) = ed("ab\ncd", 0, 0);
        st2.clip.set_text(clip.to_string());
        typ(&mut h2, &mut st2, keys);
        assert_eq!((text(&st2).as_str(), st2.cursor), (want, Index2::new(cursor.0, cursor.1)), "{clip:?} {keys}");
    }

    // `.` with a count that is refused: nothing is done, and the next `.` is the put it was
    typ(&mut h, &mut st, "ggy2l2p");
    assert_eq!(text(&st), "aababb\nsecond");
    // (not through `untouched`: the change it makes for its redo would be the last one)
    let cursor = st.cursor;
    typ(&mut h, &mut st, &format!("{HUGE}."));
    RepeatLastChange(Some(usize::MAX)).execute(&mut st);
    assert_eq!((text(&st).as_str(), st.cursor), ("aababb\nsecond", cursor));
    typ(&mut h, &mut st, ".");
    assert_eq!(text(&st), "aabababab".to_string() + "b\nsecond", "two again: the refused count was not kept");

    // without a count: a clipboard larger than a counted put may add
    let (mut h, mut st) = ed("", 0, 0);
    st.clip.set_text("x".repeat(MAX_GROWTH + 10));
    typ(&mut h, &mut st, "p");
    assert_eq!(st.lines.len_col(0), Some(MAX_GROWTH + 10));
    untouched(&mut h, &mut st, "2p of it", |h, st| typ(h, st, "2p"));
}

/// The actions take any count given to them directly (not through the keys): the largest
/// `usize` is as the largest count, or the edit is refused.
#[test]
fn counts_given_to_the_actions_directly_are_bounded() {
    use crate::actions::motion::{MoveBackward, MoveDown, MoveForward, MoveUp, MoveWordBackward, MoveWordForward, MoveWordForwardToEndOfWord};
    use crate::actions::*;
    const M: usize = usize::MAX;
    let doc = "one two (three)\n\n  four five\nsix\n\nseven eight";
    let fresh = || ed(doc, 2, 4).1;
    let motions = [
        Motion::Left, Motion::Right, Motion::Up, Motion::Down, Motion::ScreenUp, Motion::ScreenDown, Motion::LineStart, Motion::FirstNonBlank,
        Motion::FirstNonBlankDown, Motion::LineEnd, Motion::Column, Motion::ScreenLineStart, Motion::ScreenLineEnd, Motion::WordForward(false),
        Motion::WordForward(true), Motion::WordEnd(false), Motion::WordEnd(true), Motion::WordBackward(false), Motion::WordBackward(true),
        Motion::WordEndBackward(false), Motion::WordEndBackward(true), Motion::FirstLine, Motion::LastLine,
        Motion::Find { ch: Some('e'), forward: true, till: false }, Motion::Find { ch: Some('o'), forward: false, till: true },
        Motion::RepeatFind { reverse: false }, Motion::MatchingPair, Motion::ParagraphForward, Motion::ParagraphBackward, Motion::ScreenTop,
        Motion::ScreenMiddle, Motion::ScreenBottom,
    ];
    let ops = [Operator::Delete, Operator::Change, Operator::Yank, Operator::Indent, Operator::Outdent, Operator::ToggleCase, Operator::Lower, Operator::Upper];
    for m in motions {
        for count in [0, M] {
            let mut st = fresh();
            draw(&mut st, 12, 4);
            st.execute(Move::times(m, count));
            assert!(st.cursor.row < 6, "{m:?}");
            assert_eq!(text(&st), doc);
            for op in ops {
                let mut st = fresh();
                Operate { op, target: Target::Motion(m), count: Some(count) }.execute(&mut st);
                assert!(st.cursor.row < st.lines.len());
            }
        }
    }
    for op in ops {
        let mut targets = vec![Target::Line];
        for around in [false, true] {
            targets.extend([TextObject::Word { big: false, around }, TextObject::Paragraph { around }, TextObject::Pair { open: '(', close: ')', around }, TextObject::Quote { quote: '"', around }].map(Target::Object));
        }
        for target in targets {
            let mut st = fresh();
            Operate { op, target, count: Some(M) }.execute(&mut st);
            assert!(st.cursor.row < st.lines.len(), "{op:?} {target:?}");
        }
        // in visual mode the count is how often lines shift: too often is not done
        let mut st = fresh();
        st.execute(SwitchMode(EditorMode::Visual));
        let mut act = OperateSelection::new(op);
        act.set_count(M);
        act.execute(&mut st);
        if matches!(op, Operator::Indent | Operator::Outdent) {
            assert_eq!((text(&st).as_str(), st.mode), (doc, EditorMode::Visual), "{op:?}");
        }
    }
    let mut st = fresh();
    st.execute(Operate { op: Operator::Delete, target: Target::Line, count: Some(M) });
    assert_eq!(text(&st), "one two (three)\n", "all lines from the cursor's on");
    let mut st = fresh();
    st.execute(Replace { ch: Some('x'), count: Some(M) });
    assert_eq!(text(&st), doc, "more chars than the line has: not replaced");
    st.execute(ToggleCaseChars(M));
    assert_eq!(text(&st).lines().nth(2), Some("  foUR FIVE"));
    st.execute(Join { spaces: true, count: Some(M) });
    assert_eq!(text(&st), "one two (three)\n\n  foUR FIVE six seven eight");
    st.execute(SwitchMode(EditorMode::Visual));
    st.execute(SelectObject(TextObject::Word { big: false, around: true }, Some(M)));
    st.execute(SelectObject(TextObject::Paragraph { around: true }, Some(M)));
    st.execute(SwitchMode(EditorMode::Normal));

    // upstream's counted actions
    let mut st = fresh();
    st.execute(MoveDown(M));
    assert_eq!(st.cursor.row, 5);
    st.execute(MoveUp(M));
    assert_eq!(st.cursor.row, 0);
    st.execute(MoveForward(M));
    assert_eq!(st.cursor.col, 14);
    st.execute(MoveBackward(M));
    assert_eq!(st.cursor.col, 0);
    st.execute(MoveWordForward(M));
    st.execute(MoveWordForwardToEndOfWord(M));
    assert_eq!(st.cursor.row, 5);
    st.execute(MoveWordBackward(M));
    assert_eq!(st.cursor, Index2::new(0, 0));
    assert_eq!(text(&st), doc);
    for mut act in [
        Action::from(RemoveChar(M)), DeleteCharForward(M).into(), DeleteWordForward(M).into(), DeleteBigWordForward(M).into(), DeleteWordEnd(M).into(),
        DeleteBigWordEnd(M).into(), DeleteLine(M).into(), ChangeWord(M).into(), ChangeBigWord(M).into(),
    ] {
        let mut st = fresh();
        act.execute(&mut st);
        assert!(st.cursor.row < st.lines.len().max(1), "{act:?}");
    }
    let mut st = fresh();
    st.execute(SwitchMode(EditorMode::Insert));
    st.execute(DeleteChar(M));
    assert_eq!(text(&st), "ur five\nsix\n\nseven eight", "back to the start of the text");
    st.execute(DeleteWordBackward(M));

    // new lines by count: up to `MAX_GROWTH`, past it none
    let (mut h, mut st) = ed("ab\ncd", 0, 1);
    for count in [MAX_GROWTH + 1, M] {
        untouched(&mut h, &mut st, "AppendNewline", |_, st| st.execute(AppendNewline(count)));
        untouched(&mut h, &mut st, "InsertNewline", |_, st| st.execute(InsertNewline(count)));
        untouched(&mut h, &mut st, "LineBreak", |_, st| st.execute(LineBreak(count)));
    }
    st.execute(AppendNewline(MAX_GROWTH));
    assert_eq!((st.lines.len(), st.cursor), (2 + MAX_GROWTH, Index2::new(MAX_GROWTH, 0)));
    assert_eq!(crate::actions::vim::line(&st.lines, MAX_GROWTH + 1), ['c', 'd']);
    typ(&mut h, &mut st, "u");
    st.cursor = Index2::new(1, 1);
    st.execute(InsertNewline(MAX_GROWTH));
    assert_eq!((st.lines.len(), st.cursor), (2 + MAX_GROWTH, Index2::new(1, 0)));
    assert_eq!(crate::actions::vim::line(&st.lines, MAX_GROWTH + 1), ['c', 'd']);
    let (_, mut st) = ed("ab\ncd", 0, 1);
    st.execute(LineBreak(MAX_GROWTH));
    assert_eq!((st.lines.len(), st.cursor), (2 + MAX_GROWTH, Index2::new(MAX_GROWTH, 0)));
    assert_eq!((crate::actions::vim::line(&st.lines, 0), crate::actions::vim::line(&st.lines, MAX_GROWTH)), (&['a'][..], &['b'][..]));
    // (ordinary counts as they were)
    let (_, mut st) = ed("ab\ncd", 0, 1);
    st.execute(LineBreak(2));
    assert_eq!((text(&st).as_str(), st.cursor), ("a\n\nb\ncd", Index2::new(2, 0)));
    st.execute(AppendNewline(2));
    assert_eq!((text(&st).as_str(), st.cursor), ("a\n\nb\n\n\ncd", Index2::new(4, 0)));
    st.execute(InsertNewline(2));
    assert_eq!((text(&st).as_str(), st.cursor), ("a\n\nb\n\n\n\n\ncd", Index2::new(4, 0)));
    let mut st = EditorState::default();
    st.execute(AppendNewline(3));
    assert_eq!((st.lines.len(), st.cursor), (3, Index2::new(2, 0)));
}

/// `>` and `<` in visual mode shift as often as their count, up to `MAX_SHIFT` times.
#[test]
fn shifts_are_bounded() {
    use crate::actions::MAX_SHIFT;
    let (mut h, mut st) = ed("a\nb\nc", 0, 0);
    typ(&mut h, &mut st, &format!("vj{MAX_SHIFT}>"));
    assert_eq!(text(&st), format!("{0}a\n{0}b\nc", "\t".repeat(MAX_SHIFT)));
    assert_eq!(st.mode, EditorMode::Normal);
    for keys in [format!("vj{}>", MAX_SHIFT + 1), format!("vj{}<lt>", MAX_SHIFT + 1), format!("V{HUGE}>")] {
        untouched(&mut h, &mut st, &keys, |h, st| {
            let cursor = st.cursor;
            typ(h, st, &keys);
            assert_eq!(st.mode, EditorMode::Visual, "the selection stays");
            typ(h, st, "<Esc>");
            st.cursor = cursor;
        });
    }
    typ(&mut h, &mut st, &format!("vj{MAX_SHIFT}<lt>"));
    assert_eq!(text(&st), "a\nb\nc");
    // (in normal mode the count is of lines)
    typ(&mut h, &mut st, &format!("{HUGE}>>"));
    assert_eq!(text(&st), "\ta\n\tb\n\tc");
}

/// A paste of the terminal in insert mode goes in at the cursor as typed, the cursor after
/// it; in normal mode it is put as `p` does, in visual mode over the selection.
#[test]
fn a_paste_in_insert_mode_is_typed_text() {
    let paste = |h: &mut EditorEventHandler, st: &mut EditorState, t: &str| h.on_paste_event(t.to_string(), st);
    let (mut h, mut st) = ed("abcd\nsecond", 0, 0);
    typ(&mut h, &mut st, "i");
    paste(&mut h, &mut st, "XY");
    assert_eq!((text(&st).as_str(), st.cursor, st.mode), ("XYabcd\nsecond", Index2::new(0, 2), EditorMode::Insert));
    typ(&mut h, &mut st, "Z<Esc>");
    assert_eq!((text(&st).as_str(), st.cursor), ("XYZabcd\nsecond", Index2::new(0, 2)));
    // one undo step with the session, and `.` types the same again (not what is in the
    // clipboard by then)
    typ(&mut h, &mut st, "u");
    assert_eq!(text(&st), "abcd\nsecond");
    typ(&mut h, &mut st, "<C-r>jyiw0.");
    assert_eq!(text(&st), "XYZabcd\nXYZsecond");
    typ(&mut h, &mut st, "uu");
    assert_eq!(text(&st), "abcd\nsecond");

    // inside a line, after it, on an empty line; several lines, chars of any width
    let (mut h, mut st) = ed("abcd\n\nlast", 0, 2);
    typ(&mut h, &mut st, "i");
    paste(&mut h, &mut st, "ä😀\nzwei\n");
    assert_eq!((text(&st).as_str(), st.cursor), ("abä😀\nzwei\ncd\n\nlast", Index2::new(2, 0)));
    typ(&mut h, &mut st, "!<Esc>jjA");
    paste(&mut h, &mut st, "日本");
    assert_eq!((text(&st).as_str(), st.cursor), ("abä😀\nzwei\n!cd\n\nlast日本", Index2::new(4, 6)));
    typ(&mut h, &mut st, "<Esc>ki");
    paste(&mut h, &mut st, "\nx");
    assert_eq!((text(&st).as_str(), st.cursor), ("abä😀\nzwei\n!cd\n\nx\nlast日本", Index2::new(4, 1)), "a line break first is one, not a whole line put below");
    paste(&mut h, &mut st, "");
    typ(&mut h, &mut st, "<Esc>u");
    assert_eq!(text(&st), "abä😀\nzwei\n!cd\n\nlast日本");
    typ(&mut h, &mut st, "uu");
    assert_eq!(text(&st), "abcd\n\nlast");
    let (mut h, mut st) = ed("", 0, 0);
    typ(&mut h, &mut st, "i");
    paste(&mut h, &mut st, "a\nb");
    assert_eq!((text(&st).as_str(), st.cursor), ("a\nb", Index2::new(1, 1)));
    let (mut h, mut st) = ed("ab", 0, 1);
    st.set_single_line(true);
    typ(&mut h, &mut st, "i");
    paste(&mut h, &mut st, "x\ny");
    assert_eq!((text(&st).as_str(), st.cursor), ("ax yb", Index2::new(0, 4)));

    // normal mode: after the cursor's char, a text beginning with a line break as lines
    let (mut h, mut st) = ed("abcd\nsecond", 0, 0);
    paste(&mut h, &mut st, "XY");
    assert_eq!((text(&st).as_str(), st.cursor, st.mode), ("aXYbcd\nsecond", Index2::new(0, 2), EditorMode::Normal));
    typ(&mut h, &mut st, "j.");
    assert_eq!(text(&st), "aXYbcd\nsecXYond");
    typ(&mut h, &mut st, "gg");
    paste(&mut h, &mut st, "\nline");
    assert_eq!(text(&st), "aXYbcd\nline\nsecXYond");
    typ(&mut h, &mut st, "uuu");
    assert_eq!(text(&st), "abcd\nsecond");
    // visual mode: over the selection
    typ(&mut h, &mut st, "ggvl");
    paste(&mut h, &mut st, "ä\nö");
    assert_eq!(text(&st), "ä\nöcd\nsecond");
}

/// A paste of the terminal in normal mode is put as `p` puts it: whole lines below the
/// cursor's line, also below the last one (upstream's `Paste` put them above it); one undo
/// step, and `.` puts them again. Insert mode types it, visual mode puts it over the selection.
#[test]
fn a_paste_event_in_normal_mode_is_a_put() {
    use crate::actions::{Execute, Undo};
    let (mut h, mut st) = (EditorEventHandler::vim_mode(), EditorState::new(Lines::from("one\ntwo")));
    st.set_clipboard(crate::clipboard::InternalClipboard::default());
    st.cursor = Index2::new(1, 2);
    h.on_paste_event("\n  new\nlines".into(), &mut st);
    assert_eq!((text(&st).as_str(), st.cursor), ("one\ntwo\n  new\nlines", Index2::new(2, 2)));
    Undo.execute(&mut st);
    assert_eq!(text(&st), "one\ntwo");
    st.cursor = Index2::new(0, 0);
    h.on_paste_event("\nX".into(), &mut st);
    assert_eq!((text(&st).as_str(), st.cursor), ("one\nX\ntwo", Index2::new(1, 0)));
    typ(&mut h, &mut st, "G.");
    assert_eq!((text(&st).as_str(), st.cursor), ("one\nX\ntwo\nX", Index2::new(3, 0)));
    typ(&mut h, &mut st, "ggp");
    assert_eq!(text(&st), "one\nX\nX\ntwo\nX");
    // chars: after the cursor's char
    h.on_paste_event("ab".into(), &mut st);
    assert_eq!((text(&st).as_str(), st.cursor), ("one\nXab\nX\ntwo\nX", Index2::new(1, 2)));
    // insert mode: typed at the cursor; visual mode: over the selection
    typ(&mut h, &mut st, "ggi");
    h.on_paste_event("\nI".into(), &mut st);
    assert_eq!((text(&st).as_str(), st.cursor), ("\nIone\nXab\nX\ntwo\nX", Index2::new(1, 1)));
    typ(&mut h, &mut st, "<Esc>Gv");
    h.on_paste_event("V".into(), &mut st);
    assert_eq!(text(&st), "\nIone\nXab\nX\ntwo\nV");
}

/// A clipboard that says its text is characters (`ClipboardTrait::charwise`, the host's
/// word for a text it copied itself): `p` and `P` put it at the cursor also where it begins
/// with a line break, with a count and again by `.`, one undo step each. The same text held
/// as a yank leaves it is whole lines; a yank of the editor makes the clipboard say so again;
/// a paste event puts whole lines whatever was held before. Upstream's `Paste` and
/// `PasteBefore` ask the same.
#[test]
fn a_clipboard_of_characters_is_put_at_the_cursor_whatever_it_begins_with() {
    use crate::actions::{Execute, Paste, PasteBefore};
    use crate::clipboard::ClipboardTrait;
    /// What a host holds: the text, and whether it is characters as they are.
    #[derive(Clone, Default)]
    struct Kind(std::rc::Rc<std::cell::RefCell<(String, bool)>>);
    impl ClipboardTrait for Kind {
        fn set_text(&mut self, text: String) {
            *self.0.borrow_mut() = (text, false);
        }
        fn get_text(&mut self) -> String {
            self.0.borrow().0.clone()
        }
        fn charwise(&mut self) -> bool {
            self.0.borrow().1
        }
    }
    let clip = Kind::default();
    let copied = |text: &str| *clip.0.borrow_mut() = (text.to_string(), true);
    let (mut h, mut st) = ed("abcd\nsecond", 0, 0);
    st.set_clipboard(clip.clone());
    copied("\nTitle");
    typ(&mut h, &mut st, "p");
    assert_eq!((text(&st).as_str(), st.cursor), ("a\nTitlebcd\nsecond", Index2::new(0, 1)));
    typ(&mut h, &mut st, "u");
    assert_eq!(text(&st), "abcd\nsecond");
    typ(&mut h, &mut st, "gg0.");
    assert_eq!(text(&st), "a\nTitlebcd\nsecond", "`.` asks the clipboard again");
    typ(&mut h, &mut st, "ugg0P");
    assert_eq!(text(&st), "\nTitleabcd\nsecond");
    typ(&mut h, &mut st, "ugg02p");
    assert_eq!(text(&st), "a\nTitle\nTitlebcd\nsecond");
    typ(&mut h, &mut st, "ugg03.");
    assert_eq!(text(&st), "a\nTitle\nTitle\nTitlebcd\nsecond");
    typ(&mut h, &mut st, "u");
    assert_eq!(text(&st), "abcd\nsecond");
    // the same text as a yank leaves it: whole lines, below and above
    clip.0.borrow_mut().1 = false;
    typ(&mut h, &mut st, "gg0p");
    assert_eq!((text(&st).as_str(), st.cursor), ("abcd\nTitle\nsecond", Index2::new(1, 0)));
    typ(&mut h, &mut st, "uggP");
    assert_eq!(text(&st), "Title\nabcd\nsecond");
    typ(&mut h, &mut st, "u");
    // a yank of the editor is the editor's again: `yy` after a text of characters
    copied("\nTitle");
    typ(&mut h, &mut st, "ggyyp");
    assert_eq!((text(&st).as_str(), clip.0.borrow().clone()), ("abcd\nabcd\nsecond", ("\nabcd".to_string(), false)));
    typ(&mut h, &mut st, "u");
    // and so is a paste event: whole lines below, whatever was held
    copied("\nTitle");
    h.on_paste_event("\nX".into(), &mut st);
    assert_eq!(text(&st), "abcd\nX\nsecond");
    typ(&mut h, &mut st, "u");
    // upstream's own puts
    copied("\nT");
    st.cursor = Index2::new(0, 0);
    Paste.execute(&mut st);
    assert_eq!(text(&st), "a\nTbcd\nsecond");
    typ(&mut h, &mut st, "u");
    st.cursor = Index2::new(0, 1);
    PasteBefore.execute(&mut st);
    assert_eq!(text(&st), "a\nTbcd\nsecond");
    typ(&mut h, &mut st, "u");
    clip.0.borrow_mut().1 = false;
    st.cursor = Index2::new(0, 0);
    Paste.execute(&mut st);
    assert_eq!(text(&st), "abcd\nT\nsecond");
}
