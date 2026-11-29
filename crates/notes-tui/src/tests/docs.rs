//! What is written about the terminal app is what it does: the command line both entry
//! points take, and TUIGAP.md, whose key reference is the key table (`keys::markdown`) and
//! whose quotes of what the terminal shows are texts of its code.
use super::i18n::SOURCES;
use crate::{Cli, keys, parse};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn args(a: &[&str]) -> Vec<OsString> {
    a.iter().map(OsString::from).collect()
}

#[test]
fn the_command_line_takes_a_vault_and_the_flags() {
    assert_eq!(parse(&args(&[])), Cli::Run(None));
    assert_eq!(parse(&args(&["notes"])), Cli::Run(Some(PathBuf::from("notes"))));
    assert_eq!(parse(&args(&["--keys"])), Cli::Keys);
    assert_eq!(parse(&args(&["notes", "--help"])), Cli::Help);
    assert_eq!(parse(&args(&["-V"])), Cli::Version);
    // ("-" is a name like any other)
    assert_eq!(parse(&args(&["-"])), Cli::Run(Some(PathBuf::from("-"))));
    assert!(matches!(parse(&args(&["--bogus"])), Cli::Wrong(w) if w.contains("--bogus")));
    assert!(matches!(parse(&args(&["a", "b"])), Cli::Wrong(_)));
    let u = crate::usage("notes-vault --tui");
    assert!(u.contains("Usage: notes-vault --tui [VAULT_DIR]") && u.contains("--keys") && u.contains("notes-vault-tui"), "{u}");
    // a name that is no UTF-8 is a folder all the same (Unix)
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let odd = OsString::from_vec(vec![b'n', 0xff]);
        assert_eq!(parse(std::slice::from_ref(&odd)), Cli::Run(Some(PathBuf::from(odd))));
    }
}

/// TUIGAP.md at the top of the repository.
fn tuigap() -> (PathBuf, String) {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../TUIGAP.md");
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    (p, text)
}

const BEGIN: &str = "<!-- keys:begin (made by `notes-vault-tui --keys`; do not edit by hand) -->\n";
const END: &str = "<!-- keys:end -->";

/// The key reference of TUIGAP.md is the table the keys are looked up in. With
/// `UPDATE_TUIGAP=1` the test writes it there instead.
#[test]
fn the_key_reference_of_tuigap_is_the_key_table() {
    let (path, text) = tuigap();
    let (Some(a), Some(b)) = (text.find(BEGIN), text.find(END)) else { panic!("TUIGAP.md has no key section between {BEGIN:?} and {END:?}") };
    let (a, now) = (a + BEGIN.len(), keys::markdown());
    if text[a..b] == now {
        return;
    }
    if std::env::var_os("UPDATE_TUIGAP").is_some() {
        std::fs::write(&path, format!("{}{now}{}", &text[..a], &text[b..])).unwrap();
        return;
    }
    panic!("the key reference in TUIGAP.md is not the key table (crates/notes-tui/src/keys.rs) any more. Regenerate it:\n    UPDATE_TUIGAP=1 cargo test -p notes-tui the_key_reference_of_tuigap\n(or paste the output of `notes-vault-tui --keys` between the markers)");
}

/// What TUIGAP.md quotes of the terminal's screen as `"…"` in a code span is a text of the
/// code, word for word (in English, as the code has it).
#[test]
fn what_tuigap_quotes_of_the_screen_is_in_the_code() {
    let (_, text) = tuigap();
    let code: String = SOURCES.iter().map(|(_, s)| *s).collect();
    let quotes: Vec<&str> = text.split('`').skip(1).step_by(2).filter(|s| s.len() > 2 && s.starts_with('"') && s.ends_with('"')).map(|s| &s[1..s.len() - 1]).collect();
    assert!(quotes.len() >= 5, "TUIGAP.md quotes the screen: {quotes:?}");
    let wrong: Vec<&&str> = quotes.iter().filter(|q| !code.contains(**q)).collect();
    assert!(wrong.is_empty(), "TUIGAP.md quotes what the code does not say: {wrong:?}");
}
