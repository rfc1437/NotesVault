//! `notes-vault-tui` started without a terminal (its output a pipe: a script, a job, `ssh`
//! without `-t`): it says so and ends, before it has read or opened anything.
use std::fs;
use std::process::{Command, Stdio};

#[test]
fn without_a_terminal_nothing_is_opened_or_written() {
    let root = std::env::temp_dir().join(format!("nv-tui-no-terminal-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (vault, home) = (root.join("V"), root.join("home"));
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&home).unwrap();
    // with a vault named (an empty folder gets a note when it is opened as one), and without
    for named in [true, false] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_notes-vault-tui"));
        if named {
            cmd.arg(&vault);
        }
        // the data folder of the app, wherever this build looks for it: under `home` (a test
        // build: in the folder for temporary files, whatever the system)
        let out = cmd
            .env("HOME", &home)
            .env("XDG_DATA_HOME", &home)
            .env("APPDATA", &home)
            .env("TMPDIR", &home)
            .env("TMP", &home)
            .env("TEMP", &home)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{err}");
        assert!(
            err.starts_with("notes-vault-tui: ") && err.contains("the output is no terminal"),
            "{err}"
        );
        assert!(
            out.stdout.is_empty(),
            "nothing is drawn into a pipe: {:?}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(
            fs::read_dir(&vault).unwrap().next().is_none(),
            "the vault was opened"
        );
        assert!(
            fs::read_dir(&home).unwrap().next().is_none(),
            "settings were read or written"
        );
    }
    // what needs no terminal runs without one
    let out = Command::new(env!("CARGO_BIN_EXE_notes-vault-tui"))
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success()
            && String::from_utf8_lossy(&out.stdout).starts_with("notes-vault-tui ")
    );
    fs::remove_dir_all(&root).unwrap();
}
