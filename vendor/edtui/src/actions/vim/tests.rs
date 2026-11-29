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

