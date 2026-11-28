//! The release scripts pack the executable Cargo reports, wherever the target directory is, and
//! never a file an earlier build left in `target/release`. A stand-in `cargo` plays the build.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{env, fs};

/// A copy of what a release script reads, in a new folder of its own (never one that was there),
/// with a `cargo` that "builds" into `$FAKE_TARGET` and reports it the way Cargo does.
fn fixture(name: &str, cargo: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let root = (0..).map(|i| env::temp_dir().join(format!("nv release {name} {}-{i}", std::process::id()))).find(|d| fs::create_dir(d).is_ok()).unwrap();
    fs::create_dir(root.join("bin")).unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    for f in ["Cargo.toml", "LICENSE", "README.md"] {
        fs::copy(repo.join(f), root.join(f)).unwrap();
    }
    assert!(Command::new("cp").arg("-R").arg(repo.join("packaging")).arg(&root).status().unwrap().success());
    // Without the Icon Composer document the macOS script makes the icon with sips and iconutil.
    // actool would leave a helper of Xcode running in this folder, which is removed afterwards,
    // and that helper then fails every later actool call on this machine.
    fs::remove_dir_all(root.join("packaging/AppIcon.icon")).unwrap();
    fs::write(root.join("bin/cargo"), cargo).unwrap();
    fs::set_permissions(root.join("bin/cargo"), fs::Permissions::from_mode(0o755)).unwrap();
    root
}

/// Run with the stand-in `cargo`, which builds into the folder `target` of the fixture.
fn run(root: &Path, target: &str, cmd: &mut Command) -> Output {
    let path = format!("{}:{}", root.join("bin").display(), env::var("PATH").unwrap());
    cmd.env("PATH", path).env("FAKE_TARGET", root.join(target)).env_remove("CARGO_TARGET_DIR").output().unwrap()
}

fn said(o: &Output) -> String {
    format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn version() -> String {
    let toml = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    toml.lines().find_map(|l| l.strip_prefix("version = \"")).unwrap().trim_end_matches('"').to_string()
}

/// What Cargo prints for a build script, another program and the program, as the JSON it is:
/// a quote or a backslash in a path is escaped.
const REPORT: &str = r#"
json() { local s=${1//\\/\\\\}; printf '%s' "${s//\"/\\\"}"; }
exe_json=$(json "$exe")
echo '{"reason":"compiler-artifact","package_id":"path+file:///x#notes-vault@0.1.1","target":{"kind":["custom-build"],"crate_types":["bin"],"name":"build-script-build"},"filenames":["/x/build-script-build"],"executable":null,"fresh":false}'
echo '{"reason":"compiler-artifact","package_id":"registry+https://github.com/rust-lang/crates.io-index#other@1.0.0","target":{"kind":["bin"],"crate_types":["bin"],"name":"other"},"filenames":["/x/other"],"executable":"/x/other","fresh":false}'
echo "{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///x#notes-vault@0.1.1\",\"target\":{\"kind\":[\"bin\"],\"crate_types\":[\"bin\"],\"name\":\"notes-vault\"},\"filenames\":[\"$exe_json\"],\"executable\":\"$exe_json\",\"fresh\":false}"
echo '{"reason":"build-finished","success":true}'
"#;

#[cfg(target_os = "macos")]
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
case "$t" in aarch64*) cp "$FAKE_SLICES/arm" "$exe" ;; *) cp "$FAKE_SLICES/x86" "$exe" ;; esac
"#;

    fn archs(file: &Path) -> String {
        let o = Command::new("lipo").arg("-archs").arg(file).output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    /// Real one-architecture programs to "build": the two halves of a system tool.
    fn slices(root: &Path) -> PathBuf {
        let dir = root.join("slices");
        fs::create_dir(&dir).unwrap();
        let all = archs(Path::new("/usr/bin/true"));
        let arm = all.split(' ').find(|a| a.starts_with("arm64")).expect("an arm64 half");
        for (arch, name) in [(arm, "arm"), ("x86_64", "x86")] {
            assert!(Command::new("lipo").args(["/usr/bin/true", "-thin", arch, "-output"]).arg(dir.join(name)).status().unwrap().success());
        }
        dir
    }

    /// A target directory as legal as any: spaces, quotes and a backslash in its name.
    const TARGET: &str = r#"custom "target" \dir's"#;

    fn release(name: &str, universal: bool) -> (PathBuf, String) {
        let root = fixture(name, &format!("{CARGO}{REPORT}"));
        let slices = slices(&root);
        // what earlier builds left where the script used to look: the wrong architecture
        for stale in ["target/release", "target/aarch64-apple-darwin/release", "target/x86_64-apple-darwin/release", "target/universal"] {
            fs::create_dir_all(root.join(stale)).unwrap();
            fs::copy(slices.join(if universal { "x86" } else { "arm" }), root.join(stale).join("notes-vault")).unwrap();
        }
        let o = run(&root, TARGET, Command::new("bash").arg(root.join("packaging/release-macos.sh")).env("FAKE_SLICES", &slices).env("UNIVERSAL", if universal { "1" } else { "0" }).env_remove("SIGN_IDENTITY").env_remove("NOTARY_PROFILE"));
        assert!(o.status.success(), "{}", said(&o));
        let app = root.join("dist/NotesVault.app");
        assert!(Command::new("codesign").args(["--verify", "--strict"]).arg(&app).status().unwrap().success());
        assert!(fs::metadata(root.join(format!("dist/NotesVault-{}.dmg", version()))).unwrap().len() > 0);
        let packed = archs(&app.join("Contents/MacOS/notes-vault"));
        (root, packed)
    }

    #[test]
    fn app_holds_the_executable_cargo_built_not_a_stale_one() {
        let (root, packed) = release("mac", false);
        assert_eq!(packed, "x86_64", "the stale target/release/notes-vault is arm64");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn universal_app_merges_what_cargo_built_in_a_custom_target_directory() {
        let (root, packed) = release("mac universal", true);
        let mut halves: Vec<&str> = packed.split(' ').collect();
        halves.sort();
        assert!(matches!(halves[..], [arm, "x86_64"] if arm.starts_with("arm64")), "{packed}");
        assert_eq!(archs(&root.join("target/universal/notes-vault")), "x86_64", "nothing is written under the default target directory");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_build_that_reports_no_executable_packs_nothing() {
        let root = fixture("mac silent", "#!/bin/bash\necho '{\"reason\":\"build-finished\",\"success\":true}'\n");
        fs::create_dir_all(root.join("target/release")).unwrap();
        fs::copy("/usr/bin/true", root.join("target/release/notes-vault")).unwrap();
        let o = run(&root, TARGET, Command::new("bash").arg(root.join("packaging/release-macos.sh")));
        assert!(!o.status.success() && said(&o).contains("did not report") && !root.join("dist").exists(), "{}", said(&o));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_build_that_fails_packs_nothing_though_it_reported_an_executable() {
        let root = fixture("mac failed", &format!("{CARGO}{REPORT}echo 'error: could not compile' >&2\nexit 101\n"));
        let slices = slices(&root);
        let o = run(&root, TARGET, Command::new("bash").arg(root.join("packaging/release-macos.sh")).env("FAKE_SLICES", &slices));
        assert!(root.join(TARGET).join("release/notes-vault").is_file(), "the build got as far as an executable");
        assert!(!o.status.success() && said(&o).contains("could not compile") && !root.join("dist").exists(), "{}", said(&o));
        fs::remove_dir_all(root).unwrap();
    }
}

/// The Windows script, run by a PowerShell on this machine: `NV_PWSH` or `pwsh` on the PATH, with
/// a 7-Zip from `NV_7Z` or the PATH. Without both there is nothing to run it with.
mod windows {
    use super::*;

    const CARGO: &str = r#"#!/bin/bash
[[ " $* " == *" --release "* && " $* " == *" --message-format=json"* && " $* " == *" --target x86_64-pc-windows-gnu "* ]] || exit 0
out="$FAKE_TARGET/x86_64-pc-windows-gnu/release"
mkdir -p "$out"
exe="$out/notes-vault.exe"
printf 'built now' > "$exe"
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
        env::split_paths(&path).flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
    }

    /// Run the script for the GNU target; the files of the archive it made, or what it said.
    fn release(name: &str, loader: &str) -> Option<Result<Vec<(String, String)>, String>> {
        let (Some(pwsh), Some(seven)) = (tool("NV_PWSH", &["pwsh"]), tool("NV_7Z", &["7zz", "7z"])) else {
            eprintln!("skipped: no PowerShell (NV_PWSH) or 7-Zip (NV_7Z) here");
            return None;
        };
        let root = fixture(name, &format!("{CARGO}{REPORT}"));
        // what an earlier build left where the script used to look
        let stale = root.join("target/x86_64-pc-windows-gnu/release");
        fs::create_dir_all(&stale).unwrap();
        fs::write(stale.join("notes-vault.exe"), "stale").unwrap();
        fs::write(stale.join("WebView2Loader.dll"), "stale loader").unwrap();
        let o = run(&root, "custom target dir", Command::new(&pwsh).args(["-NoProfile", "-NonInteractive", "-File"]).arg(root.join("packaging/release-windows.ps1")).args(["-Target", "x86_64-pc-windows-gnu", "-SevenZip"]).arg(&seven).env("FAKE_LOADER", loader));
        let folder = format!("NotesVault-{}-windows-x64", version());
        let archive = root.join(format!("dist/{folder}.7z"));
        let result = if o.status.success() {
            let out = root.join("unpacked");
            let x = Command::new(&seven).arg("x").arg(format!("-o{}", out.display())).arg(&archive).output().unwrap();
            assert!(x.status.success(), "{}", said(&x));
            let mut files: Vec<_> = fs::read_dir(out.join(&folder)).unwrap().map(|e| e.unwrap()).map(|e| (e.file_name().into_string().unwrap(), String::from_utf8_lossy(&fs::read(e.path()).unwrap()).into_owned())).collect();
            files.sort();
            assert_eq!(fs::read_dir(&out).unwrap().count(), 1, "one top-level folder");
            Ok(files)
        } else {
            assert!(!archive.exists(), "a failed release leaves no archive");
            Err(said(&o))
        };
        fs::remove_dir_all(root).unwrap();
        Some(result)
    }

    fn packed(files: &[(String, String)], name: &str) -> String {
        files.iter().find(|f| f.0 == name).unwrap_or_else(|| panic!("{name} is not in {:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>())).1.clone()
    }

    #[test]
    fn archive_holds_the_executable_and_loader_cargo_built_not_stale_ones() {
        let Some(files) = release("win beside", "beside") else { return };
        let files = files.unwrap();
        assert_eq!(files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["LICENSE", "README.md", "WebView2Loader.dll", "notes-vault.exe"]);
        assert_eq!(packed(&files, "notes-vault.exe"), "built now");
        assert_eq!(packed(&files, "WebView2Loader.dll"), "loader beside");
    }

    #[test]
    fn loader_is_taken_from_the_webview2_build_when_none_lies_beside_the_executable() {
        let Some(files) = release("win crate", "crate") else { return };
        let files = files.unwrap();
        assert_eq!(packed(&files, "notes-vault.exe"), "built now");
        assert_eq!(packed(&files, "WebView2Loader.dll"), "loader of crate");
    }

    #[test]
    fn loader_of_this_build_goes_before_one_lying_beside_the_executable() {
        let Some(files) = release("win both", "both") else { return };
        assert_eq!(packed(&files.unwrap(), "WebView2Loader.dll"), "loader of crate");
    }

    #[test]
    fn gnu_release_without_a_loader_fails_and_says_where_it_looked() {
        let Some(result) = release("win none", "none") else { return };
        let said = result.unwrap_err();
        assert!(said.contains("WebView2Loader.dll is missing") && said.contains("x86_64-pc-windows-gnu/release/WebView2Loader.dll"), "{said}");
    }
}
