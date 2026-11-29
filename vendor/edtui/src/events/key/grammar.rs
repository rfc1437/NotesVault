//! The vim keys of normal and visual mode made from vim's grammar (NotesVault addition):
//! every motion alone and after every operator, every text object after `i`/`a`, and the
//! commands that take a count. They go over upstream's table (`vim_keybindings`), which
//! keeps insert mode, search, `i a A I o O v V / n N u Ctrl-r` and Esc.
use super::input::{KeyCode, KeyInput};
use super::KeyEventRegister as R;
use crate::actions::cpaste::PasteOverSelection;
use crate::actions::vim::{
    Join, Motion, Move, Operate, OperateSelection, Operator, Put, Replace, Reselect, Scroll,
    ScrollView, SelectObject, SwapEnds, Target, TextObject, ToggleCaseChars, VisualSwitch,
};
use crate::actions::{Action, Chainable, RepeatLastChange, SwitchMode};
use crate::EditorMode;

/// A key as typed: a capital comes with Shift (as edtui's table has it).
fn key(c: char) -> KeyInput {
    if c.is_uppercase() {
        KeyInput::shift(c)
    } else {
        KeyInput::new(c)
    }
}

fn keys(s: &str) -> Vec<KeyInput> {
    s.chars().map(key).collect()
}

fn find(forward: bool, till: bool) -> Motion {
    Motion::Find { ch: None, forward, till }
}

const MOTIONS: &[(&str, Motion)] = &[
    ("h", Motion::Left),
    ("l", Motion::Right),
    ("j", Motion::Down),
    ("k", Motion::Up),
    ("gj", Motion::ScreenDown),
    ("gk", Motion::ScreenUp),
    ("0", Motion::LineStart),
    ("^", Motion::FirstNonBlank),
    ("_", Motion::FirstNonBlankDown),
    ("$", Motion::LineEnd),
    ("|", Motion::Column),
    ("g0", Motion::ScreenLineStart),
    ("g$", Motion::ScreenLineEnd),
    ("w", Motion::WordForward(false)),
    ("W", Motion::WordForward(true)),
    ("e", Motion::WordEnd(false)),
    ("E", Motion::WordEnd(true)),
    ("b", Motion::WordBackward(false)),
    ("B", Motion::WordBackward(true)),
    ("ge", Motion::WordEndBackward(false)),
    ("gE", Motion::WordEndBackward(true)),
    ("gg", Motion::FirstLine),
    ("G", Motion::LastLine),
    (";", Motion::RepeatFind { reverse: false }),
    (",", Motion::RepeatFind { reverse: true }),
    ("%", Motion::MatchingPair),
    ("}", Motion::ParagraphForward),
    ("{", Motion::ParagraphBackward),
    ("H", Motion::ScreenTop),
    ("M", Motion::ScreenMiddle),
    ("L", Motion::ScreenBottom),
];

fn motions() -> Vec<(Vec<KeyInput>, Motion)> {
    let mut out: Vec<(Vec<KeyInput>, Motion)> = MOTIONS.iter().map(|(k, m)| (keys(k), *m)).collect();
    for (k, m) in [("f", find(true, false)), ("F", find(false, false)), ("t", find(true, true)), ("T", find(false, true))] {
        out.push((keys(k), m));
    }
    for (code, m) in [
        (KeyCode::Left, Motion::Left),
        (KeyCode::Right, Motion::Right),
        (KeyCode::Up, Motion::Up),
        (KeyCode::Down, Motion::Down),
        (KeyCode::Home, Motion::LineStart),
        (KeyCode::End, Motion::LineEnd),
    ] {
        out.push((vec![KeyInput::new(code)], m));
    }
    out
}

fn objects() -> Vec<(Vec<KeyInput>, TextObject)> {
    let mut out = vec![];
    for (prefix, around) in [('i', false), ('a', true)] {
        let pair = |open, close| TextObject::Pair { open, close, around };
        let list = [
            ('w', TextObject::Word { big: false, around }),
            ('W', TextObject::Word { big: true, around }),
            ('p', TextObject::Paragraph { around }),
            ('(', pair('(', ')')),
            (')', pair('(', ')')),
            ('b', pair('(', ')')),
            ('[', pair('[', ']')),
            (']', pair('[', ']')),
            ('{', pair('{', '}')),
            ('}', pair('{', '}')),
            ('B', pair('{', '}')),
            ('<', pair('<', '>')),
            ('>', pair('<', '>')),
            ('"', TextObject::Quote { quote: '"', around }),
            ('\'', TextObject::Quote { quote: '\'', around }),
            ('`', TextObject::Quote { quote: '`', around }),
        ];
        for (c, o) in list {
            out.push((vec![key(prefix), key(c)], o));
        }
    }
    out
}

const OPERATORS: &[(&str, &str, Operator)] = &[
    ("d", "d", Operator::Delete),
    ("c", "c", Operator::Change),
    ("y", "y", Operator::Yank),
    (">", ">", Operator::Indent),
    ("<", "<", Operator::Outdent),
    ("g~", "~", Operator::ToggleCase),
    ("gu", "u", Operator::Lower),
    ("gU", "U", Operator::Upper),
];

fn scrolls() -> Vec<(KeyInput, Scroll)> {
    vec![
        (KeyInput::ctrl('d'), Scroll::HalfDown),
        (KeyInput::ctrl('u'), Scroll::HalfUp),
        (KeyInput::ctrl('f'), Scroll::PageDown),
        (KeyInput::ctrl('b'), Scroll::PageUp),
        (KeyInput::new(KeyCode::PageDown), Scroll::PageDown),
        (KeyInput::new(KeyCode::PageUp), Scroll::PageUp),
    ]
}

/// The keys of normal and visual mode (and PageUp/PageDown in insert mode).
pub(crate) fn bindings() -> Vec<(R, Action)> {
    let mut out: Vec<(R, Action)> = vec![];
    let mut n = |k: Vec<KeyInput>, a: Action| out.push((R::n(k), a));
    for (k, m) in motions() {
        n(k.clone(), Move::new(m).into());
        for (op, _, o) in OPERATORS {
            n([keys(op), k.clone()].concat(), Operate::new(*o, Target::Motion(m)).into());
        }
    }
    for (k, obj) in objects() {
        for (op, _, o) in OPERATORS {
            n([keys(op), k.clone()].concat(), Operate::new(*o, Target::Object(obj)).into());
        }
    }
    for (op, again, o) in OPERATORS {
        n([keys(op), keys(again)].concat(), Operate::new(*o, Target::Line).into());
        if op.len() == 2 {
            // (`g~g~`, `gugu`, `gUgU` as well as `g~~`…)
            n([keys(op), keys(op)].concat(), Operate::new(*o, Target::Line).into());
        }
    }
    let op = |o, m| -> Action { Operate::new(o, Target::Motion(m)).into() };
    n(keys("x"), op(Operator::Delete, Motion::Right));
    n(vec![KeyInput::new(KeyCode::Delete)], op(Operator::Delete, Motion::Right));
    n(keys("X"), op(Operator::Delete, Motion::Left));
    n(keys("D"), op(Operator::Delete, Motion::LineEnd));
    n(keys("C"), op(Operator::Change, Motion::LineEnd));
    n(keys("s"), op(Operator::Change, Motion::Right));
    n(keys("S"), Operate::new(Operator::Change, Target::Line).into());
    n(keys("Y"), Operate::new(Operator::Yank, Target::Line).into());
    n(keys("~"), ToggleCaseChars(1).into());
    n(keys("J"), Join::new(true).into());
    n(keys("gJ"), Join::new(false).into());
    n(keys("r"), Replace::new().into());
    n(keys("p"), Put { before: false, count: None }.into());
    n(keys("P"), Put { before: true, count: None }.into());
    n(keys("."), RepeatLastChange(None).into());
    n(keys("gv"), Reselect.into());
    for (k, s) in [("zt", Scroll::CursorTop), ("zz", Scroll::CursorMiddle), ("zb", Scroll::CursorBottom)] {
        n(keys(k), ScrollView(s).into());
    }
    for (k, s) in scrolls() {
        n(vec![k], ScrollView(s).into());
    }

    let mut v = |k: Vec<KeyInput>, a: Action| out.push((R::v(k), a));
    for (k, m) in motions() {
        v(k, Move::new(m).into());
    }
    for (k, obj) in objects() {
        v(k, SelectObject(obj, None).into());
    }
    let sel = |o| -> Action { OperateSelection::new(o).into() };
    let sel_lines = |o| -> Action { OperateSelection::lines(o).into() };
    for (k, a) in [
        ("d", sel(Operator::Delete)),
        ("x", sel(Operator::Delete)),
        ("X", sel_lines(Operator::Delete)),
        ("D", sel_lines(Operator::Delete)),
        ("c", sel(Operator::Change)),
        ("s", sel(Operator::Change)),
        ("C", sel_lines(Operator::Change)),
        ("S", sel_lines(Operator::Change)),
        ("R", sel_lines(Operator::Change)),
        ("y", sel(Operator::Yank)),
        ("Y", sel_lines(Operator::Yank)),
        (">", sel(Operator::Indent)),
        ("<", sel(Operator::Outdent)),
        ("~", sel(Operator::ToggleCase)),
        ("u", sel(Operator::Lower)),
        ("U", sel(Operator::Upper)),
        ("J", Join::new(true).into()),
        ("gJ", Join::new(false).into()),
        ("r", Replace::new().into()),
        ("o", SwapEnds.into()),
        ("O", SwapEnds.into()),
        ("v", VisualSwitch { line: false }.into()),
        ("V", VisualSwitch { line: true }.into()),
        ("p", PasteOverSelection.chain(SwitchMode(EditorMode::Normal)).into()),
        ("P", PasteOverSelection.chain(SwitchMode(EditorMode::Normal)).into()),
    ] {
        v(keys(k), a);
    }
    v(vec![KeyInput::new(KeyCode::Delete)], sel(Operator::Delete));
    for (k, s) in scrolls() {
        v(vec![k], ScrollView(s).into());
    }
    for (code, s) in [(KeyCode::PageDown, Scroll::PageDown), (KeyCode::PageUp, Scroll::PageUp)] {
        out.push((R::i(vec![KeyInput::new(code)]), ScrollView(s).into()));
    }
    out
}
