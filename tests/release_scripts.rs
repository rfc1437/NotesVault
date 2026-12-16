//! The release scripts pack the executables Cargo reports (the app's and the terminal program's),
//! wherever the target directory is, and never a file an earlier build left in `target/release`.
//! A stand-in `cargo` plays the build.
//! What they publish in `dist` is replaced only by a run that got through: one that fails leaves
//! what was there as it was, and nothing half made.
//!
//! The scripts are run for real, so these tests need the tools the scripts need: the macOS ones
//! macOS (`lipo`, `codesign`, `hdiutil`), the Windows ones a PowerShell and a 7-Zip (`NV_PWSH`,
//! `NV_7Z`, or `pwsh` and `7zz`/`7z` on the PATH). A plain `cargo test` runs the macOS ones on
//! macOS and reports them as ignored elsewhere, with what they need. The Windows ones it runs
//! in the one test `windows::cases_where_powershell_and_7zip_are` wherever both tools are, on
//! any Unix; where one is missing that test runs none and writes so to the terminal (not held
//! back by the harness), naming each case not run. A CI that must run them asks for each alone, the tools required:
//!
//!     cargo test --test release_scripts -- --ignored windows::required
//!
//! and a case whose tools are missing then fails and says which.
#![cfg(unix)]

use notes_core::test_hooks::TestDir;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{env, fs};

/// A copy of what a release script reads, in a new folder of its own (never one that was there),
/// with a `cargo` that "builds" into `$FAKE_TARGET` and reports it the way Cargo does. The
/// folder goes when it is dropped, also where the test failed (or failed making it).
fn fixture(name: &str, cargo: &str) -> TestDir {
    let root = TestDir::new(&format!("nv release {name}"));
    fs::create_dir(root.join("bin")).unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    for f in ["Cargo.toml", "LICENSE", "README.md"] {
        fs::copy(repo.join(f), root.join(f)).unwrap();
    }
    assert!(
        Command::new("cp")
            .arg("-R")
            .arg(repo.join("packaging"))
            .arg(&*root)
            .status()
            .unwrap()
            .success()
    );
    // Without the Icon Composer document the macOS script makes the icon with sips and iconutil.
    // actool would leave a helper of Xcode running in this folder, which is removed afterwards,
    // and that helper then fails every later actool call on this machine.
    fs::remove_dir_all(root.join("packaging/AppIcon.icon")).unwrap();
    stand_in(&root, "cargo", cargo);
    stand_in(
        &root,
        "hdiutil",
        &format!("#!/bin/bash\n{}", hdiutil_alone()),
    );
    root
}

/// macOS's hdiutil, one at a time among these tests: run by several at once, its `verify`
/// now and then fails ("resource temporarily unavailable"), which `-quiet` does not even
/// say. Every fixture has it on its PATH as this. Its lock file is in the folder of the test
/// run (`run_folder`), shared by all its tests, and goes with it.
///
/// The lock holds off these tests alone. An hdiutil that anything else on the machine runs
/// meanwhile fails a `verify` here all the same, so only the tests that are about the image
/// keep this one; the others take `HDIUTIL_NO_IMAGE` in its place.
fn hdiutil_alone() -> String {
    let lock = notes_core::test_hooks::run_folder("nv-release").join("hdiutil.lock");
    format!(
        "exec /usr/bin/lockf -k '{}' /usr/bin/hdiutil \"$@\"\n",
        lock.display()
    )
}

/// An hdiutil that asks nothing of the machine, for the tests that are about what is published
/// and not about the image: `create` writes a file where the image goes, `verify` finds it
/// there.
const HDIUTIL_NO_IMAGE: &str = r#"case "$1" in
    create) printf 'image' > "${@: -1}" ;;
    verify) [[ -s "${@: -1}" ]] ;;
    *) echo "hdiutil stand-in: $1 is not played" >&2; exit 64 ;;
esac
"#;

/// A program in the fixture's `bin`, which goes first on the PATH.
fn stand_in(root: &Path, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let file = root.join("bin").join(name);
    fs::write(&file, script).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    file
}

/// The names in `dist`, hidden ones too; none when it was never made.
fn dist(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(root.join("dist"))
        .map(|d| {
            d.map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Run with the stand-in `cargo`, which builds into the folder `target` of the fixture.
fn run(root: &Path, target: &str, cmd: &mut Command) -> Output {
    let path = format!(
        "{}:{}",
        root.join("bin").display(),
        env::var("PATH").unwrap()
    );
    cmd.env("PATH", path)
        .env("FAKE_TARGET", root.join(target))
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap()
}

fn said(o: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn version() -> String {
    let toml =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    toml.lines()
        .find_map(|l| l.strip_prefix("version = \""))
        .unwrap()
        .trim_end_matches('"')
        .to_string()
}

/// What Cargo prints for a build script, another program, the program, the terminal program
/// (`$tui`, left out with `FAKE_NO_TUI`) and the script runner (`$script`, left out with
/// `FAKE_NO_SCRIPT`), as the JSON it is: a quote or a backslash in a path is
/// escaped.
const REPORT: &str = r#"
json() { local s=${1//\\/\\\\}; printf '%s' "${s//\"/\\\"}"; }
exe_json=$(json "$exe")
tui_json=$(json "$tui")
script_json=$(json "$script")
[[ -n "$FAKE_NO_SCRIPT" ]] || echo "{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///x/crates/notes-script-runner#0.1.1\",\"target\":{\"kind\":[\"bin\"],\"crate_types\":[\"bin\"],\"name\":\"notes-vault-script\"},\"filenames\":[\"$script_json\"],\"executable\":\"$script_json\",\"fresh\":false}"
[[ -n "$FAKE_NO_TUI" ]] || echo "{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///x/crates/notes-tui#0.1.1\",\"target\":{\"kind\":[\"bin\"],\"crate_types\":[\"bin\"],\"name\":\"notes-vault-tui\"},\"filenames\":[\"$tui_json\"],\"executable\":\"$tui_json\",\"fresh\":false}"
echo '{"reason":"compiler-artifact","package_id":"path+file:///x#notes-vault@0.1.1","target":{"kind":["custom-build"],"crate_types":["bin"],"name":"build-script-build"},"filenames":["/x/build-script-build"],"executable":null,"fresh":false}'
echo '{"reason":"compiler-artifact","package_id":"registry+https://github.com/rust-lang/crates.io-index#other@1.0.0","target":{"kind":["bin"],"crate_types":["bin"],"name":"other"},"filenames":["/x/other"],"executable":"/x/other","fresh":false}'
echo "{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///x#notes-vault@0.1.1\",\"target\":{\"kind\":[\"bin\"],\"crate_types\":[\"bin\"],\"name\":\"notes-vault\"},\"filenames\":[\"$exe_json\"],\"executable\":\"$exe_json\",\"fresh\":false}"
echo '{"reason":"build-finished","success":true}'
"#;

mod macos {
    use super::*;

    const CARGO: &str = r#"#!/bin/bash
# a build that is not asked where it puts things tells nothing
[[ " $* " == *" --release "* && " $* " == *" --message-format=json"* ]] || exit 0
t=""
while [[ $# -gt 0 ]]; do [[ "$1" == --target ]] && t="$2/"; shift; done
out="$FAKE_TARGET/${t}release"
mkdir -p "$out"
exe="$out/notes-vault"
tui="$out/notes-vault-tui"
script="$out/notes-vault-script"
case "$t" in aarch64*) slice=arm ;; *) slice=x86 ;; esac
cp "$FAKE_SLICES/$slice" "$exe"
cp "$FAKE_SLICES/$slice" "$tui"
cp "$FAKE_SLICES/$slice" "$script"
"#;

    fn archs(file: &Path) -> String {
        let o = Command::new("lipo")
            .arg("-archs")
            .arg(file)
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    /// Real one-architecture programs to "build": the two halves of a system tool.
    fn slices(root: &Path) -> PathBuf {
        let dir = root.join("slices");
        fs::create_dir(&dir).unwrap();
        let all = archs(Path::new("/usr/bin/true"));
        let arm = all
            .split(' ')
            .find(|a| a.starts_with("arm64"))
            .expect("an arm64 half");
        for (arch, name) in [(arm, "arm"), ("x86_64", "x86")] {
            assert!(
                Command::new("lipo")
                    .args(["/usr/bin/true", "-thin", arch, "-output"])
                    .arg(dir.join(name))
                    .status()
                    .unwrap()
                    .success()
            );
        }
        dir
    }

    /// A target directory as legal as any: spaces, quotes and a backslash in its name.
    const TARGET: &str = r#"custom "target" \dir's"#;

    /// A release (universal or not); the folder of its fixture, and the architectures of the
    /// app's executable and of the terminal program as packed.
    fn release(name: &str, universal: bool) -> (TestDir, String, String) {
        let root = fixture(name, &format!("{CARGO}{REPORT}"));
        let slices = slices(&root);
        // what earlier builds left where the script used to look: the wrong architecture
        for stale in [
            "target/release",
            "target/aarch64-apple-darwin/release",
            "target/x86_64-apple-darwin/release",
            "target/universal",
        ] {
            fs::create_dir_all(root.join(stale)).unwrap();
            for bin in ["notes-vault", "notes-vault-tui", "notes-vault-script"] {
                fs::copy(
                    slices.join(if universal { "x86" } else { "arm" }),
                    root.join(stale).join(bin),
                )
                .unwrap();
            }
        }
        let o = run(
            &root,
            TARGET,
            Command::new("bash")
                .arg(root.join("packaging/release-macos.sh"))
                .env("FAKE_SLICES", &slices)
                .env("UNIVERSAL", if universal { "1" } else { "0" })
                .env_remove("SIGN_IDENTITY")
                .env_remove("NOTARY_PROFILE"),
        );
        assert!(o.status.success(), "{}", said(&o));
        let app = root.join("dist/NotesVault.app");
        assert!(
            Command::new("codesign")
                .args(["--verify", "--strict"])
                .arg(&app)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            fs::metadata(root.join(format!("dist/NotesVault-{}.dmg", version())))
                .unwrap()
                .len()
                > 0
        );
        let tui = app.join("Contents/MacOS/notes-vault-tui");
        assert!(
            Command::new("codesign")
                .args(["--verify", "--strict"])
                .arg(&tui)
                .status()
                .unwrap()
                .success(),
            "the terminal program is signed on its own"
        );
        let script = app.join("Contents/MacOS/notes-vault-script");
        assert!(
            Command::new("codesign")
                .args(["--verify", "--strict"])
                .arg(&script)
                .status()
                .unwrap()
                .success(),
            "the script runner is signed on its own"
        );
        assert_eq!(
            archs(&script),
            archs(&tui),
            "the script runner is the one cargo built, as the terminal program is"
        );
        let packed = archs(&app.join("Contents/MacOS/notes-vault"));
        (root, packed, archs(&tui))
    }

    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "needs macOS: lipo, codesign, hdiutil"
    )]
    fn app_holds_the_executable_cargo_built_not_a_stale_one() {
        let (root, packed, tui) = release("mac", false);
        assert_eq!(
            packed, "x86_64",
            "the stale target/release/notes-vault is arm64"
        );
        assert_eq!(
            tui, "x86_64",
            "the stale target/release/notes-vault-tui is arm64"
        );
        drop(root);
    }

    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "needs macOS: lipo, codesign, hdiutil"
    )]
    fn universal_app_merges_what_cargo_built_in_a_custom_target_directory() {
        let (root, packed, tui) = release("mac universal", true);
        for packed in [packed, tui] {
            let mut halves: Vec<&str> = packed.split(' ').collect();
            halves.sort();
            assert!(
                matches!(halves[..], [arm, "x86_64"] if arm.starts_with("arm64")),
                "{packed}"
            );
        }
        assert_eq!(
            archs(&root.join("target/universal/notes-vault")),
            "x86_64",
            "nothing is written under the default target directory"
        );
        assert_eq!(
            archs(&root.join("target/universal/notes-vault-tui")),
            "x86_64",
            "nothing is written under the default target directory"
        );
        drop(root);
    }

    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "needs macOS: lipo, codesign, hdiutil"
    )]
    fn a_build_that_reports_no_terminal_program_packs_nothing() {
        let root = fixture("mac no tui", &format!("{CARGO}{REPORT}"));
        let slices = slices(&root);
        let o = run(
            &root,
            TARGET,
            Command::new("bash")
                .arg(root.join("packaging/release-macos.sh"))
                .env("FAKE_SLICES", &slices)
                .env("FAKE_NO_TUI", "1")
                .env("UNIVERSAL", "0"),
        );
        assert!(
            !o.status.success()
                && said(&o).contains("did not report a usable notes-vault-tui")
                && !root.join("dist").exists(),
            "{}",
            said(&o)
        );
        drop(root);
    }

    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "needs macOS: lipo, codesign, hdiutil"
    )]
    fn a_build_that_reports_no_executable_packs_nothing() {
        let root = fixture(
            "mac silent",
            "#!/bin/bash\necho '{\"reason\":\"build-finished\",\"success\":true}'\n",
        );
        fs::create_dir_all(root.join("target/release")).unwrap();
        fs::copy("/usr/bin/true", root.join("target/release/notes-vault")).unwrap();
        let o = run(
            &root,
            TARGET,
            Command::new("bash").arg(root.join("packaging/release-macos.sh")),
        );
        assert!(
            !o.status.success()
                && said(&o).contains("did not report")
                && !root.join("dist").exists(),
            "{}",
            said(&o)
        );
        drop(root);
    }

    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "needs macOS: lipo, codesign, hdiutil"
    )]
    fn a_build_that_fails_packs_nothing_though_it_reported_an_executable() {
        let root = fixture(
            "mac failed",
            &format!("{CARGO}{REPORT}echo 'error: could not compile' >&2\nexit 101\n"),
        );
        let slices = slices(&root);
        let o = run(
            &root,
            TARGET,
            Command::new("bash")
                .arg(root.join("packaging/release-macos.sh"))
                .env("FAKE_SLICES", &slices),
        );
        assert!(
            root.join(TARGET).join("release/notes-vault").is_file(),
            "the build got as far as an executable"
        );
        assert!(
            !o.status.success()
                && said(&o).contains("could not compile")
                && !root.join("dist").exists(),
            "{}",
            said(&o)
        );
        drop(root);
    }

    /// "Test ID" is no identity of this machine: it signs ad hoc, or not at all for the image.
    const CODESIGN: &str = r#"#!/bin/bash
if [[ " $* " == *" --sign Test ID "* ]]; then
    file="${@: -1}"
    if [[ "$FAKE_FAIL" == sign && "$file" == *.dmg ]]; then echo "codesign: cannot sign the image" >&2; exit 1; fi
    exec /usr/bin/codesign --force --sign - "$file"
fi
exec /usr/bin/codesign "$@"
"#;

    /// Apple's notary service is not asked: it accepts, or refuses when told to.
    const XCRUN: &str = r#"#!/bin/bash
case "$1" in
    notarytool) if [[ "$FAKE_FAIL" == notarize ]]; then echo "notarytool: rejected" >&2; exit 1; fi; exit 0 ;;
    stapler) if [[ "$FAKE_FAIL" == staple ]]; then echo "stapler: no ticket" >&2; exit 1; fi; exit 0 ;;
esac
exec /usr/bin/xcrun "$@"
"#;

    /// An image that cannot be made is left half written.
    const HDIUTIL: &str = r#"#!/bin/bash
if [[ "$FAKE_FAIL" == verify && "$1" == verify ]]; then echo "image verification failed" >&2; exit 1; fi
if [[ "$FAKE_FAIL" == create && "$1" == create ]]; then printf 'half' > "${@: -1}"; echo "hdiutil: create failed" >&2; exit 1; fi
"#;

    /// The script renames with python3; this one refuses to give the new image or app its
    /// published name (putting an old one back is not refused), and is python3 otherwise.
    const PYTHON3: &str = r#"#!/bin/bash
if [[ $# == 4 && "$FAKE_FAIL" == rollback && "$4" == dist/NotesVault.app ]]; then echo "rename refused" >&2; exit 1; fi
if [[ $# == 4 && "$3" != */old/* ]]; then
    case "$FAKE_FAIL:$4" in
        rename-dmg:dist/NotesVault-*.dmg | rename-app:dist/NotesVault.app) echo "rename: refused" >&2; exit 1 ;;
    esac
fi
PATH="${PATH#*:}" exec python3 "$@"
"#;

    const OLD_IMAGE: &str = "previous image";
    const OLD_APP: &str = "previous app";

    /// A signed and notarized release that fails at `fail` (nowhere when empty), over what an
    /// earlier release published when `prior`. The one that is to get through makes its image
    /// with the hdiutil of this machine; one that is to fail has a stand-in for it, so that it
    /// fails where it is made to and nowhere else.
    fn publish(name: &str, prior: bool, fail: &str) -> (TestDir, Output) {
        let root = fixture(name, &format!("{CARGO}{REPORT}"));
        let slices = slices(&root);
        for (tool, script) in [
            ("codesign", CODESIGN),
            ("xcrun", XCRUN),
            (
                "hdiutil",
                &format!(
                    "{HDIUTIL}{}",
                    if fail.is_empty() {
                        hdiutil_alone()
                    } else {
                        HDIUTIL_NO_IMAGE.to_string()
                    }
                )[..],
            ),
            ("python3", PYTHON3),
        ] {
            stand_in(&root, tool, script);
        }
        if prior {
            fs::create_dir_all(root.join("dist/NotesVault.app")).unwrap();
            fs::write(root.join("dist/NotesVault.app/old"), OLD_APP).unwrap();
            fs::write(
                root.join(format!("dist/NotesVault-{}.dmg", version())),
                OLD_IMAGE,
            )
            .unwrap();
        }
        let o = run(
            &root,
            TARGET,
            Command::new("bash")
                .arg(root.join("packaging/release-macos.sh"))
                .env("FAKE_SLICES", &slices)
                .env("UNIVERSAL", "0")
                .env("SIGN_IDENTITY", "Test ID")
                .env("NOTARY_PROFILE", "test")
                .env("FAKE_FAIL", fail),
        );
        (root, o)
    }

    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "needs macOS: lipo, codesign, hdiutil"
    )]
    fn a_release_that_fails_at_the_image_or_at_publishing_keeps_what_was_published_and_leaves_nothing_half_made()
     {
        let dmg = format!("NotesVault-{}.dmg", version());
        for (fail, says) in [
            ("create", "hdiutil: create failed"),
            ("verify", "image verification failed"),
            ("sign", "codesign: cannot sign the image"),
            ("notarize", "notarytool: rejected"),
            ("staple", "stapler: no ticket"),
            ("rename-dmg", "could not publish"),
            ("rename-app", "could not publish"),
        ] {
            for prior in [true, false] {
                let (root, o) = publish(&format!("mac {fail} {prior}"), prior, fail);
                assert!(
                    !o.status.success() && said(&o).contains(says),
                    "{fail}: {}",
                    said(&o)
                );
                if prior {
                    assert_eq!(dist(&root), [dmg.as_str(), "NotesVault.app"], "{fail}");
                    assert_eq!(
                        fs::read_to_string(root.join("dist").join(&dmg)).unwrap(),
                        OLD_IMAGE,
                        "{fail}"
                    );
                    assert_eq!(
                        fs::read_to_string(root.join("dist/NotesVault.app/old")).unwrap(),
                        OLD_APP,
                        "{fail}"
                    );
                } else {
                    assert_eq!(dist(&root), [""; 0], "{fail}");
                }
                drop(root);
            }
        }
    }

    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "needs macOS: lipo, codesign, hdiutil"
    )]
    fn failed_rollback_keeps_the_previous_app_and_reports_its_folder() {
        let (root, o) = publish("mac rollback", true, "rollback");
        assert!(!o.status.success(), "{}", said(&o));
        let stage = dist(&root)
            .into_iter()
            .find(|n| n.starts_with(".release."))
            .unwrap_or_else(|| panic!("no backup folder in dist {:?}: {}", dist(&root), said(&o)));
        assert!(
            said(&o).contains(&format!("kept in dist/{stage}/old")),
            "{}",
            said(&o)
        );
        assert_eq!(
            fs::read_to_string(root.join("dist").join(stage).join("old/app/old")).unwrap(),
            OLD_APP
        );
        assert_eq!(
            fs::read_to_string(root.join(format!("dist/NotesVault-{}.dmg", version()))).unwrap(),
            OLD_IMAGE
        );
        drop(root);
    }

    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "needs macOS: lipo, codesign, hdiutil"
    )]
    fn a_release_does_not_publish_over_something_of_another_kind() {
        let dmg = format!("NotesVault-{}.dmg", version());
        // a folder where the image goes, then a file where the app goes
        for image_is_folder in [true, false] {
            let root = fixture(
                &format!("mac kind {image_is_folder}"),
                &format!("{CARGO}{REPORT}"),
            );
            let slices = slices(&root);
            stand_in(
                &root,
                "hdiutil",
                &format!("#!/bin/bash\n{HDIUTIL_NO_IMAGE}"),
            );
            let (kept, says) = if image_is_folder {
                fs::create_dir_all(root.join("dist").join(&dmg)).unwrap();
                (root.join("dist").join(&dmg).join("kept"), "is not a file")
            } else {
                fs::create_dir(root.join("dist")).unwrap();
                (root.join("dist/NotesVault.app"), "is not a folder")
            };
            fs::write(&kept, "kept").unwrap();
            let before = dist(&root);
            let o = run(
                &root,
                TARGET,
                Command::new("bash")
                    .arg(root.join("packaging/release-macos.sh"))
                    .env("FAKE_SLICES", &slices)
                    .env("UNIVERSAL", "0")
                    .env_remove("SIGN_IDENTITY")
                    .env_remove("NOTARY_PROFILE"),
            );
            assert!(
                !o.status.success() && said(&o).contains(says),
                "{}",
                said(&o)
            );
            assert_eq!(
                dist(&root),
                before,
                "nothing published beside it, nothing half made"
            );
            assert_eq!(fs::read_to_string(&kept).unwrap(), "kept");
            drop(root);
        }
    }

    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "needs macOS: lipo, codesign, hdiutil"
    )]
    fn a_release_that_gets_through_replaces_what_was_published() {
        let (root, o) = publish("mac replace", true, "");
        assert!(o.status.success(), "{}", said(&o));
        let dmg = format!("NotesVault-{}.dmg", version());
        assert_eq!(dist(&root), [dmg.as_str(), "NotesVault.app"]);
        let (dmg, app) = (
            root.join("dist").join(dmg),
            root.join("dist/NotesVault.app"),
        );
        assert!(!app.join("old").exists(), "the app is the new one alone");
        assert!(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict"])
                .arg(&app)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new(root.join("bin/hdiutil"))
                .arg("verify")
                .arg("-quiet")
                .arg(&dmg)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("/usr/bin/codesign")
                .arg("--verify")
                .arg(&dmg)
                .status()
                .unwrap()
                .success(),
            "the image that was signed is the one published"
        );
        drop(root);
    }
}

/// The Windows script, run by a PowerShell on this machine: `NV_PWSH` or `pwsh` on the PATH, with
/// a 7-Zip from `NV_7Z` or the PATH. Without both there is nothing to run it with:
/// `cases_where_powershell_and_7zip_are` then runs none and says so on the terminal, and the
/// cases asked for alone (`required`) fail.
mod windows {
    use super::*;

    const CARGO: &str = r#"#!/bin/bash
[[ " $* " == *" --release "* && " $* " == *" --message-format=json"* && " $* " == *" --target x86_64-pc-windows-gnu "* ]] || exit 0
out="$FAKE_TARGET/x86_64-pc-windows-gnu/release"
mkdir -p "$out"
exe="$out/notes-vault.exe"
tui="$out/notes-vault-tui.exe"
script="$out/notes-vault-script.exe"
printf 'built now' > "$exe"
printf 'terminal built now' > "$tui"
printf 'runner built now' > "$script"
case "$FAKE_LOADER" in beside | both) printf 'loader beside' > "$out/WebView2Loader.dll" ;; esac
case "$FAKE_LOADER" in
    crate | both)
        sys="$FAKE_TARGET/build dir/webview2-com-sys-0123/out"
        mkdir -p "$sys/x64" "$sys/arm64"
        printf 'loader of crate' > "$sys/x64/WebView2Loader.dll"
        printf 'other machine' > "$sys/arm64/WebView2Loader.dll"
        echo "{\"reason\":\"build-script-executed\",\"package_id\":\"registry+https://github.com/rust-lang/crates.io-index#webview2-com-sys@0.39.1\",\"linked_libs\":[],\"out_dir\":\"$sys\"}"
        echo '{"reason":"build-script-executed","package_id":"registry+https://github.com/rust-lang/crates.io-index#not-webview2-com-sys@1.0.0","linked_libs":[],"out_dir":"/nowhere"}'
        ;;
esac
"#;

    fn tool(var: &str, names: &[&str]) -> Option<PathBuf> {
        if let Some(p) = env::var_os(var) {
            return Some(p.into());
        }
        let path = env::var_os("PATH")?;
        env::split_paths(&path)
            .flat_map(|d| names.iter().map(move |n| d.join(n)))
            .find(|p| p.is_file())
    }

    /// The PowerShell and the 7-Zip to run the script with, or which of the two is missing.
    fn tools() -> Result<(PathBuf, PathBuf), String> {
        match (tool("NV_PWSH", &["pwsh"]), tool("NV_7Z", &["7zz", "7z"])) {
            (Some(pwsh), Some(seven)) => Ok((pwsh, seven)),
            (pwsh, seven) => {
                let mut missing = vec![];
                if pwsh.is_none() {
                    missing.push("no PowerShell (NV_PWSH, or pwsh on the PATH)");
                }
                if seven.is_none() {
                    missing.push("no 7-Zip (NV_7Z, or 7zz or 7z on the PATH)");
                }
                Err(format!("{} here", missing.join(" and ")))
            }
        }
    }

    /// The cases, run by the test `cases_where_powershell_and_7zip_are`, and each also as a
    /// test of its own in `required`.
    macro_rules! cases {
        ($($case:ident),* $(,)?) => {
            const CASES: &[(&str, fn())] = &[$((stringify!($case), $case as fn())),*];

            /// Each case alone, for a CI that must run them: ignored by a plain `cargo test`
            /// (where `cases_where_powershell_and_7zip_are` runs them, the tools there), and
            /// failing without the tools.
            mod required {
                $(
                    #[test]
                    #[ignore = "run by windows::cases_where_powershell_and_7zip_are when both are here; alone, tools required: --ignored windows::required"]
                    fn $case() {
                        super::$case()
                    }
                )*
            }
        };
    }

    cases![
        archive_holds_the_executable_and_loader_cargo_built_not_stale_ones,
        a_build_that_reports_no_terminal_program_publishes_nothing,
        loader_is_taken_from_the_webview2_build_when_none_lies_beside_the_executable,
        loader_of_this_build_goes_before_one_lying_beside_the_executable,
        gnu_release_without_a_loader_fails_and_says_where_it_looked,
        a_release_that_fails_at_packing_testing_or_listing_keeps_the_archive_that_was_there,
        a_release_that_cannot_put_its_archive_in_place_keeps_the_archive_that_was_there,
        a_release_does_not_publish_into_a_folder_that_has_the_name_of_the_archive,
        a_release_that_gets_through_replaces_the_archive_that_was_there,
    ];

    /// Every case where a PowerShell and a 7-Zip are, one after the other, each said as it
    /// ends; all are run though one fails, and then this fails. Without the tools none is run,
    /// and that is written to the terminal itself (past the test harness, which would keep it
    /// from view for a test that passes), with the cases not run and what they need.
    #[test]
    fn cases_where_powershell_and_7zip_are() {
        use std::io::Write;
        let say = |line: String| {
            let _ = writeln!(std::io::stderr().lock(), "release_scripts windows: {line}");
        };
        if let Err(missing) = tools() {
            say(format!(
                "NOT RUN, {missing}: {} cases of the Windows release script",
                CASES.len()
            ));
            for (name, _) in CASES {
                say(format!("  not run: {name}"));
            }
            return;
        }
        let mut failed = vec![];
        for (name, case) in CASES {
            let ok = std::panic::catch_unwind(case).is_ok();
            say(format!("{} {name}", if ok { "ok    " } else { "FAILED" }));
            if !ok {
                failed.push(*name);
            }
        }
        assert!(
            failed.is_empty(),
            "{} of {} cases failed: {failed:?}",
            failed.len(),
            CASES.len()
        );
    }

    /// The 7-Zip of this machine, which fails at the step named in `FAKE_FAIL`; packing that
    /// fails leaves half an archive. With `gone` the new archive is listed, the last thing before
    /// it is published, and then is not there to be published.
    const SEVEN: &str = r#"#!/bin/bash
if [[ "$1" == l && "$FAKE_FAIL" == gone ]]; then "$REAL_7Z" "$@" && rm "${@: -1}"; exit; fi
if [[ "$1" == "$FAKE_FAIL" ]]; then
    if [[ "$1" == a ]]; then for f; do [[ "$f" == *.7z ]] && printf 'half' > "$f"; done; fi
    echo "7-Zip: cannot $1" >&2
    exit 2
fi
exec "$REAL_7Z" "$@"
"#;

    const OLD_ARCHIVE: &str = "previous archive";

    fn release(name: &str, loader: &str) -> Result<Vec<(String, String)>, String> {
        release_over(name, loader, "", "")
    }

    /// Run the script for the GNU target, over the archive of an earlier release (`prior` is
    /// `file`), a folder of that name (`dir`) or nothing, with a 7-Zip that fails at the step
    /// `fail` (`a`, `t`, `l`, `gone`; none when empty), or a build that reports no terminal
    /// program (`no-tui`). The files of the archive it made, or what it said.
    fn release_over(
        name: &str,
        loader: &str,
        prior: &str,
        fail: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let (pwsh, seven) = tools().unwrap_or_else(|missing| panic!("{missing}"));
        let root = fixture(name, &format!("{CARGO}{REPORT}"));
        // what an earlier build left where the script used to look
        let stale = root.join("target/x86_64-pc-windows-gnu/release");
        fs::create_dir_all(&stale).unwrap();
        fs::write(stale.join("notes-vault.exe"), "stale").unwrap();
        fs::write(stale.join("notes-vault-tui.exe"), "stale").unwrap();
        fs::write(stale.join("notes-vault-script.exe"), "stale").unwrap();
        fs::write(stale.join("WebView2Loader.dll"), "stale loader").unwrap();
        let folder = format!("NotesVault-{}-windows-x64", version());
        let archive = root.join(format!("dist/{folder}.7z"));
        let kept = match prior {
            "file" => archive.clone(),
            "dir" => archive.join("kept"),
            _ => PathBuf::new(),
        };
        if !prior.is_empty() {
            fs::create_dir_all(kept.parent().unwrap()).unwrap();
            fs::write(&kept, OLD_ARCHIVE).unwrap();
        }
        let packer = stand_in(&root, "7z-stand-in", SEVEN);
        let mut cmd = Command::new(&pwsh);
        cmd.args(["-NoProfile", "-NonInteractive", "-File"])
            .arg(root.join("packaging/release-windows.ps1"))
            .args(["-Target", "x86_64-pc-windows-gnu", "-SevenZip"])
            .arg(&packer)
            .env("FAKE_LOADER", loader)
            .env("REAL_7Z", &seven)
            .env("FAKE_FAIL", fail);
        if fail == "no-tui" {
            cmd.env("FAKE_NO_TUI", "1");
        }
        if fail == "no-script" {
            cmd.env("FAKE_NO_SCRIPT", "1");
        }
        let o = run(&root, "custom target dir", &mut cmd);
        let result = if o.status.success() {
            assert_eq!(
                dist(&root),
                [format!("{folder}.7z")],
                "the archive and nothing half made"
            );
            let out = root.join("unpacked");
            let x = Command::new(&seven)
                .arg("x")
                .arg(format!("-o{}", out.display()))
                .arg(&archive)
                .output()
                .unwrap();
            assert!(x.status.success(), "{}", said(&x));
            let mut files: Vec<_> = fs::read_dir(out.join(&folder))
                .unwrap()
                .map(|e| e.unwrap())
                .map(|e| {
                    (
                        e.file_name().into_string().unwrap(),
                        String::from_utf8_lossy(&fs::read(e.path()).unwrap()).into_owned(),
                    )
                })
                .collect();
            files.sort();
            assert_eq!(
                fs::read_dir(&out).unwrap().count(),
                1,
                "one top-level folder"
            );
            Ok(files)
        } else {
            if !prior.is_empty() {
                assert_eq!(
                    dist(&root),
                    [format!("{folder}.7z")],
                    "a failed release leaves nothing half made: {}",
                    said(&o)
                );
                assert_eq!(
                    fs::read_to_string(&kept).unwrap(),
                    OLD_ARCHIVE,
                    "a failed release keeps what was there"
                );
            } else {
                assert_eq!(
                    dist(&root),
                    [""; 0],
                    "a failed release leaves no archive: {}",
                    said(&o)
                );
            }
            Err(said(&o))
        };
        drop(root);
        result
    }

    fn packed(files: &[(String, String)], name: &str) -> String {
        files
            .iter()
            .find(|f| f.0 == name)
            .unwrap_or_else(|| {
                panic!(
                    "{name} is not in {:?}",
                    files.iter().map(|f| &f.0).collect::<Vec<_>>()
                )
            })
            .1
            .clone()
    }

    fn archive_holds_the_executable_and_loader_cargo_built_not_stale_ones() {
        let files = release("win beside", "beside");
        let files = files.unwrap();
        assert_eq!(
            files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(),
            [
                "LICENSE",
                "README.md",
                "WebView2Loader.dll",
                "notes-vault-script.exe",
                "notes-vault-tui.exe",
                "notes-vault.exe"
            ]
        );
        assert_eq!(packed(&files, "notes-vault.exe"), "built now");
        assert_eq!(packed(&files, "notes-vault-tui.exe"), "terminal built now");
        assert_eq!(packed(&files, "notes-vault-script.exe"), "runner built now");
        assert_eq!(packed(&files, "WebView2Loader.dll"), "loader beside");
    }

    fn a_build_that_reports_no_terminal_program_publishes_nothing() {
        let result = release_over("win no tui", "beside", "file", "no-tui");
        let said = result.unwrap_err();
        assert!(
            said.contains("cargo reported no notes-vault-tui executable"),
            "{said}"
        );
        // nor without the program that runs the scripts: the app would find none
        let result = release_over("win no script", "beside", "file", "no-script");
        let said = result.unwrap_err();
        assert!(
            said.contains("cargo reported no notes-vault-script executable"),
            "{said}"
        );
    }

    fn loader_is_taken_from_the_webview2_build_when_none_lies_beside_the_executable() {
        let files = release("win crate", "crate");
        let files = files.unwrap();
        assert_eq!(packed(&files, "notes-vault.exe"), "built now");
        assert_eq!(packed(&files, "WebView2Loader.dll"), "loader of crate");
    }

    fn loader_of_this_build_goes_before_one_lying_beside_the_executable() {
        let files = release("win both", "both");
        assert_eq!(
            packed(&files.unwrap(), "WebView2Loader.dll"),
            "loader of crate"
        );
    }

    fn gnu_release_without_a_loader_fails_and_says_where_it_looked() {
        let result = release("win none", "none");
        let said = result.unwrap_err();
        assert!(
            said.contains("WebView2Loader.dll is missing")
                && said.contains("x86_64-pc-windows-gnu/release/WebView2Loader.dll"),
            "{said}"
        );
    }

    fn a_release_that_fails_at_packing_testing_or_listing_keeps_the_archive_that_was_there() {
        for fail in ["a", "t", "l"] {
            for prior in ["file", ""] {
                let result = release_over(&format!("win {fail} {prior}"), "beside", prior, fail);
                let said = result.unwrap_err();
                assert!(
                    said.contains(&format!("7-Zip: cannot {fail}")) && said.contains("exit code 2"),
                    "{said}"
                );
            }
        }
    }

    fn a_release_that_cannot_put_its_archive_in_place_keeps_the_archive_that_was_there() {
        for prior in ["file", ""] {
            let result = release_over(&format!("win gone {prior}"), "beside", prior, "gone");
            let said = result.unwrap_err();
            assert!(
                said.contains("notes-vault.exe") && !said.contains("==> Done"),
                "it failed after the listing: {said}"
            );
        }
    }

    fn a_release_does_not_publish_into_a_folder_that_has_the_name_of_the_archive() {
        let result = release_over("win dir", "beside", "dir", "");
        let said = result.unwrap_err();
        assert!(said.contains("is not a file"), "{said}");
    }

    fn a_release_that_gets_through_replaces_the_archive_that_was_there() {
        let files = release_over("win replace", "beside", "file", "");
        assert_eq!(packed(&files.unwrap(), "notes-vault.exe"), "built now");
    }
}
