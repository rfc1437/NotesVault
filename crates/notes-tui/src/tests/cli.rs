//! The command line both entry points take (`parse`).
use crate::{Cli, parse};
use std::ffi::OsString;
use std::path::PathBuf;

fn args(a: &[&str]) -> Vec<OsString> {
    a.iter().map(OsString::from).collect()
}

#[test]
fn the_command_line_takes_a_vault_and_the_flags() {
    assert_eq!(parse(&args(&[])), Cli::Run(None));
    assert_eq!(
        parse(&args(&["notes"])),
        Cli::Run(Some(PathBuf::from("notes")))
    );
    assert_eq!(parse(&args(&["--keys"])), Cli::Keys);
    assert_eq!(parse(&args(&["notes", "--help"])), Cli::Help);
    assert_eq!(parse(&args(&["-V"])), Cli::Version);
    // ("-" is a name like any other)
    assert_eq!(parse(&args(&["-"])), Cli::Run(Some(PathBuf::from("-"))));
    assert!(matches!(parse(&args(&["--bogus"])), Cli::Wrong(w) if w.contains("--bogus")));
    assert!(matches!(parse(&args(&["a", "b"])), Cli::Wrong(_)));
    let u = crate::usage("notes-vault --tui");
    assert!(
        u.contains("Usage: notes-vault --tui [VAULT_DIR]")
            && u.contains("--keys")
            && u.contains("notes-vault-tui"),
        "{u}"
    );
    // a name that is no UTF-8 is a folder all the same (Unix)
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let odd = OsString::from_vec(vec![b'n', 0xff]);
        assert_eq!(
            parse(std::slice::from_ref(&odd)),
            Cli::Run(Some(PathBuf::from(odd)))
        );
    }
}
