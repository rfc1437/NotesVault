//! Windows build steps.
//!
//! The executable gets `packaging/AppIcon.ico` as its icon resource. The running window sets
//! its icon through eframe, but a shortcut pinned to the taskbar, the Start menu and Explorer
//! read the icon from the executable itself and show a generic one when it has none.
//!
//! With the GNU toolchain (`x86_64-pc-windows-gnu`) the `webview2-com-sys` crate links the
//! WebView2 loader dynamically, so the program needs `WebView2Loader.dll` next to the
//! executable or it refuses to start. This script copies the DLL from the crate into the
//! target directory. With the MSVC toolchain the loader is linked statically and nothing is
//! needed.

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    embed_icon();
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        copy_webview2_loader();
    }
}

/// Icon and version resource of the executable (needs `rc.exe` with MSVC, `windres` with GNU).
fn embed_icon() {
    let ico = "packaging/AppIcon.ico";
    println!("cargo:rerun-if-changed={ico}");
    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico);
    // shown by the taskbar tooltip, Task Manager and the file's Details tab
    res.set("ProductName", "Notes Vault");
    res.set("FileDescription", "Notes Vault");
    if let Err(e) = res.compile() {
        println!("cargo:warning=could not embed the icon resource: {e}");
    }
}

fn copy_webview2_loader() {
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => "x64",
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => return,
    };
    // OUT_DIR is <target>/<profile>/build/notes-vault-<hash>/out; the executable lands in
    // <target>/<profile>.
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let Some(profile_dir) = out_dir.ancestors().nth(3).map(PathBuf::from) else { return };

    let dll = "WebView2Loader.dll";
    let mut candidates = Vec::new();
    // The webview2-com-sys build script copies the loader into its own OUT_DIR, which is
    // populated before this script runs.
    if let Ok(entries) = fs::read_dir(profile_dir.join("build")) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("webview2-com-sys-") {
                candidates.push(entry.path().join("out").join(arch).join(dll));
            }
        }
    }
    // Fallback: the crate source in the cargo registry.
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".cargo")));
    if let Some(home) = cargo_home {
        if let Ok(indexes) = fs::read_dir(home.join("registry").join("src")) {
            for index in indexes.flatten() {
                if let Ok(crates) = fs::read_dir(index.path()) {
                    for krate in crates.flatten() {
                        if krate.file_name().to_string_lossy().starts_with("webview2-com-sys-") {
                            candidates.push(krate.path().join(arch).join(dll));
                        }
                    }
                }
            }
        }
    }

    let Some(src) = candidates.into_iter().find(|p| p.is_file()) else {
        println!("cargo:warning={dll} not found; the web viewer needs it next to the executable");
        return;
    };
    let dest = profile_dir.join(dll);
    if let Err(e) = fs::copy(&src, &dest) {
        println!("cargo:warning=could not copy {} to {}: {e}", src.display(), dest.display());
    }
}
