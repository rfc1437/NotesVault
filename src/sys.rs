//! Small OS helpers.
use std::path::Path;

/// Open an attachment (PDF, audio, …) in the system's default app.
pub fn open_external(p: &Path) {
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(p).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(p).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(p).spawn();
    let _ = r;
}

/// Show a file selected in Finder / Explorer (its folder elsewhere).
pub fn reveal(p: &Path) {
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(p).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn();
    let _ = r;
}

/// An RGBA image as the bytes of a PNG file.
pub fn png_bytes(img: &eframe::egui::ColorImage) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.size[0] as u32, img.size[1] as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
    enc.write_header().and_then(|mut w| w.write_image_data(&bytes)).map_err(std::io::Error::other)?;
    Ok(out)
}

/// `notesvault://…` links handed to the app while it runs (or at launch).
pub static URLS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static WAKE: std::sync::OnceLock<eframe::egui::Context> = std::sync::OnceLock::new();

/// Wake the window when a link arrives.
pub fn set_wake(ctx: eframe::egui::Context) {
    let _ = WAKE.set(ctx);
}

/// Repaint the window from another thread (a link arrived, a file changed).
pub fn wake() {
    if let Some(c) = WAKE.get() {
        c.request_repaint();
    }
}

#[cfg(target_os = "macos")]
fn push_url(u: String) {
    URLS.lock().unwrap().push(u);
    wake();
}

/// macOS delivers clicked URLs as an Apple Event ("GURL"), not as a program argument.
#[cfg(target_os = "macos")]
pub fn install_url_handler() {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{AllocAnyThread, define_class, msg_send, sel};
    use objc2_foundation::NSString;

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "NotesVaultUrlHandler"]
        struct Handler;

        impl Handler {
            #[unsafe(method(handleGetURL:withReplyEvent:))]
            fn handle(&self, event: &AnyObject, _reply: &AnyObject) {
                // keyDirectObject = '----'
                let d: Option<Retained<AnyObject>> = unsafe { msg_send![event, paramDescriptorForKeyword: 0x2d2d_2d2du32] };
                if let Some(d) = d {
                    let s: Option<Retained<NSString>> = unsafe { msg_send![&*d, stringValue] };
                    if let Some(s) = s {
                        push_url(s.to_string());
                    }
                }
            }
        }
    );

    const GURL: u32 = u32::from_be_bytes(*b"GURL");
    let h: Retained<Handler> = unsafe { msg_send![Handler::alloc(), init] };
    let cls = objc2::class!(NSAppleEventManager);
    let mgr: Retained<AnyObject> = unsafe { msg_send![cls, sharedAppleEventManager] };
    let _: () = unsafe { msg_send![&*mgr, setEventHandler: &*h, andSelector: sel!(handleGetURL:withReplyEvent:), forEventClass: GURL, andEventID: GURL] };
    // the manager keeps a weak reference; the handler lives as long as the app
    std::mem::forget(h);
}

#[cfg(not(target_os = "macos"))]
pub fn install_url_handler() {}

/// Percent-encode a URL query value.
pub fn pct_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Undo `pct_encode`. An escape that is not `%` and two hex digits stays as it is written.
pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    // by bytes: an escape can stand right before a character of several bytes
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn percent() {
        let s = "Notes/Café plan & more.md";
        assert_eq!(super::pct_decode(&super::pct_encode(s)), s);
        assert_eq!(super::pct_decode("a%20b+c"), "a b c");
        // an escape cut short by a character of several bytes is no escape, and no panic
        assert_eq!(super::pct_decode("%aé%é%"), "%aé%é%");
        assert_eq!(super::pct_decode("%C3%A9%2x%+f"), "é%2x% f");
        assert_eq!(super::pct_decode("%ff"), "\u{fffd}");
    }
    /// A new folder of this test alone (never one that was there), removed when dropped.
    struct Own(std::path::PathBuf);
    impl Own {
        fn new(name: &str) -> Own {
            (0..).map(|i| std::env::temp_dir().join(format!("nv-{name}-{}-{i}", std::process::id()))).find(|d| std::fs::create_dir(d).is_ok()).map(Own).unwrap()
        }
        fn names(&self) -> Vec<String> {
            let mut v: Vec<_> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            v.sort();
            v
        }
    }
    impl Drop for Own {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn share_probe_takes_no_file_that_exists_and_no_file_twice() {
        let dir = Own::new("share-probe");
        // files of other owners under every name the next calls would try, and the old fixed name
        let mut theirs = vec![dir.0.join("Notes Vault share.md")];
        let first = super::with_share_probe(&dir.0, |p| p.to_path_buf()).unwrap();
        let n: u64 = first.file_stem().unwrap().to_str().unwrap().rsplit('-').next().unwrap().parse().unwrap();
        theirs.extend((n + 1..n + 40).map(|i| dir.0.join(format!("Notes Vault share {}-{i}.md", std::process::id()))));
        for t in &theirs {
            std::fs::write(t, "someone's work").unwrap();
        }
        // every call holds its file while the others run
        let gate = std::sync::Barrier::new(16);
        let made: Vec<_> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..16)
                .map(|_| {
                    s.spawn(|| {
                        super::with_share_probe(&dir.0, |p| {
                            gate.wait();
                            assert!(std::fs::read(p).unwrap().is_empty() && p.extension().unwrap() == "md");
                            p.to_path_buf()
                        })
                        .unwrap()
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let distinct: std::collections::HashSet<_> = made.iter().collect();
        assert_eq!(distinct.len(), 16, "every call has a file of its own");
        assert!(made.iter().all(|m| !theirs.contains(m)));
        // the probes are gone, with nothing left of their removal; the others' files are whole
        let mut kept: Vec<_> = theirs.iter().map(|t| t.file_name().unwrap().to_str().unwrap().to_string()).collect();
        kept.sort();
        assert_eq!(dir.names(), kept);
        for t in &theirs {
            assert_eq!(std::fs::read_to_string(t).unwrap(), "someone's work", "{t:?}");
        }
    }

    #[test]
    fn share_probe_cleanup_keeps_a_file_that_replaced_the_probe() {
        // another program removes the probe and puts a file of its own there while the system
        // is asked: one with the same (empty) content, one with content, one moved onto it
        type Replace = fn(&std::path::Path);
        let cases: [(Replace, &str); 3] = [
            (
                |p| {
                    std::fs::remove_file(p).unwrap();
                    std::fs::write(p, "").unwrap();
                },
                "",
            ),
            (
                |p| {
                    std::fs::remove_file(p).unwrap();
                    std::fs::write(p, "theirs").unwrap();
                },
                "theirs",
            ),
            (
                |p| {
                    let other = p.with_file_name("other");
                    std::fs::write(&other, "moved here").unwrap();
                    std::fs::rename(other, p).unwrap();
                },
                "moved here",
            ),
        ];
        for (replace, content) in cases {
            let dir = Own::new("share-replaced");
            let probe = super::with_share_probe(&dir.0, |p| {
                replace(p);
                p.to_path_buf()
            })
            .unwrap();
            assert_eq!(std::fs::read_to_string(&probe).unwrap(), content, "the replacement stays");
            assert_eq!(dir.names(), [probe.file_name().unwrap().to_str().unwrap()], "and nothing else is left");
        }
        // a probe that is gone already is nobody's to remove, and one left alone is removed
        let dir = Own::new("share-gone");
        super::with_share_probe(&dir.0, |p| std::fs::remove_file(p).unwrap()).unwrap();
        super::with_share_probe(&dir.0, |_| ()).unwrap();
        assert!(dir.names().is_empty(), "{:?}", dir.names());
    }

    #[test]
    fn share_menu_lists_services() {
        // the system decides which services exist; this must just not fail
        let names = super::share_services();
        println!("share services: {names:?}");
        assert!(names.iter().all(|n| !n.is_empty()));
    }
}

/// Names of the system's share services for a note (File ▸ Share), in a fixed order.
#[cfg(target_os = "macos")]
pub fn share_services() -> Vec<String> {
    // the system answers for a file that exists; ours is a new empty one and nobody else's
    with_share_probe(&std::env::temp_dir(), |probe| services_for(probe).into_iter().map(|(t, _)| t).collect()).unwrap_or_default()
}

/// Run `ask` with a new empty Markdown file in `dir` that this call alone made, and take that
/// file away again. A file already there is never opened, emptied or handed out, and two calls
/// (threads, processes) never get the same one. The file stays open meanwhile, and afterwards
/// only the file that was made is removed (`retire`): one that another program put under its
/// name while `ask` ran stays where it is, also one with the same (empty) content.
#[cfg(any(target_os = "macos", test))]
fn with_share_probe<T>(dir: &Path, ask: impl FnOnce(&Path) -> T) -> std::io::Result<T> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let (probe, made) = loop {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let probe = dir.join(format!("Notes Vault share {}-{n}.md", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
            Ok(made) => break (probe, made),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    };
    let answer = ask(&probe);
    let _ = crate::retire(&probe, |held| Ok(is_open_file(&made, held) == Some(true)));
    Ok(answer)
}

#[cfg(not(target_os = "macos"))]
pub fn share_services() -> Vec<String> {
    vec![]
}

#[cfg(target_os = "macos")]
fn file_items(path: &Path) -> objc2::rc::Retained<objc2_foundation::NSArray<objc2_foundation::NSURL>> {
    use objc2_foundation::{NSArray, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSArray::from_retained_slice(&[url])
}

/// (title, service) for every share service that accepts this file.
#[cfg(target_os = "macos")]
fn services_for(path: &Path) -> Vec<(String, objc2::rc::Retained<objc2::runtime::AnyObject>)> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;
    let items = file_items(path);
    let list: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSSharingService), sharingServicesForItems: &*items] };
    let Some(list) = list else { return vec![] };
    let n: usize = unsafe { msg_send![&*list, count] };
    (0..n)
        .filter_map(|i| {
            let s: Retained<AnyObject> = unsafe { msg_send![&*list, objectAtIndex: i] };
            let t: Option<Retained<NSString>> = unsafe { msg_send![&*s, title] };
            Some((t?.to_string(), s))
        })
        .collect()
}

/// Share a file with the service of that name (AirDrop, Mail, Messages, Notes, …).
#[cfg(target_os = "macos")]
pub fn share(title: &str, path: &Path) {
    use objc2::msg_send;
    if let Some((_, s)) = services_for(path).into_iter().find(|(t, _)| t == title) {
        let items = file_items(path);
        let _: () = unsafe { msg_send![&*s, performWithItems: &*items] };
    }
}

#[cfg(not(target_os = "macos"))]
pub fn share(_title: &str, _path: &Path) {}

/// Read text aloud with the system voice; the returned process can be stopped.
pub fn speak(text: &str) -> Option<std::process::Child> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("say");
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak([Console]::In.ReadToEnd())"]);
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = {
        let mut c = Command::new("espeak");
        c.arg("--stdin");
        c
    };
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let text = text.to_string();
    std::thread::spawn(move || {
        let _ = stdin.write_all(text.as_bytes());
    });
    Some(child)
}

/// Let the window be dragged onto a monitor with another scale.
///
/// When Windows reports a new DPI for a window being dragged, winit 0.30 moves and resizes the
/// window itself, and on Windows 11 its arithmetic lands the window back on the monitor it came
/// from, so it snaps back (rust-windowing/winit#4041, fixed only in winit 0.31). A subclass on
/// each of our windows makes that move use the rectangle Windows suggested instead, which is what
/// the fixed winit does. Safe to call every frame: windows already handled are skipped.
#[cfg(target_os = "windows")]
pub fn fix_dpi_drag() {
    dpi_drag::subclass_all();
}

#[cfg(target_os = "windows")]
mod dpi_drag {
    use std::cell::{Cell, RefCell};
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, SWP_NOMOVE, SWP_NOSIZE, WINDOWPOS, WM_DPICHANGED, WM_NCDESTROY, WM_WINDOWPOSCHANGING};

    const ID: usize = 0x4e56;

    thread_local! {
        /// The rectangle Windows suggested in the `WM_DPICHANGED` being handled right now.
        static SUGGESTED: Cell<Option<RECT>> = const { Cell::new(None) };
        /// Windows already subclassed. (comctl32's `GetWindowSubclass` would tell, but the
        /// system32 copy loaded without a common-controls manifest does not export it by name.)
        static DONE: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    }

    /// Subclass every top-level window of this thread (the main window and the pop-outs).
    pub fn subclass_all() {
        if !windows_11() {
            return;
        }
        unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(add), 0) };
    }

    unsafe extern "system" fn add(hwnd: HWND, _: LPARAM) -> BOOL {
        let new = DONE.with_borrow(|d| !d.contains(&hwnd));
        if new && unsafe { SetWindowSubclass(hwnd, Some(hook), ID, 0) } != 0 {
            DONE.with_borrow_mut(|d| d.push(hwnd));
        }
        1
    }

    /// winit's own handling of older Windows 10 builds is kept there, as upstream does.
    fn windows_11() -> bool {
        #[repr(C)]
        struct OsVersionInfoW {
            size: u32,
            major: u32,
            minor: u32,
            build: u32,
            platform: u32,
            csd: [u16; 128],
        }
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn RtlGetVersion(v: *mut OsVersionInfoW) -> i32;
        }
        static WIN11: OnceLock<bool> = OnceLock::new();
        *WIN11.get_or_init(|| {
            let mut v: OsVersionInfoW = unsafe { std::mem::zeroed() };
            v.size = std::mem::size_of::<OsVersionInfoW>() as u32;
            let ok = unsafe { RtlGetVersion(&mut v) } >= 0;
            ok && v.major >= 10 && v.build >= 22000
        })
    }

    unsafe extern "system" fn hook(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
        match msg {
            WM_DPICHANGED => {
                SUGGESTED.set(Some(unsafe { *(lp as *const RECT) }));
                let r = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
                SUGGESTED.set(None);
                r
            }
            WM_WINDOWPOSCHANGING => {
                // winit's SetWindowPos from inside its WM_DPICHANGED handler arrives here first
                let p = unsafe { &mut *(lp as *mut WINDOWPOS) };
                if p.flags & (SWP_NOMOVE | SWP_NOSIZE) == 0
                    && let Some(s) = SUGGESTED.take()
                {
                    p.x = s.left;
                    p.y = s.top;
                    p.cx = s.right - s.left;
                    p.cy = s.bottom - s.top;
                }
                unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
            }
            WM_NCDESTROY => {
                // the handle may be reused by a later window
                DONE.with_borrow_mut(|d| d.retain(|h| *h != hwnd));
                unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
            }
            _ => unsafe { DefSubclassProc(hwnd, msg, wp, lp) },
        }
    }
}

/// Give the file at `to` what the one at `from` has besides its bytes, as far as the system
/// lets a program do that: the creation time (macOS, Windows), extended attributes such as
/// Finder tags and the access list (macOS), and the permissions. A file that takes the place
/// of another stays the same note to the eye that way.
pub fn keep_meta(from: &Path, to: &Path) {
    let Ok(meta) = std::fs::metadata(from) else { return };
    #[cfg(any(target_os = "macos", windows))]
    if let (Ok(created), Ok(file)) = (meta.created(), std::fs::OpenOptions::new().write(true).open(to)) {
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::FileTimesExt as _;
        #[cfg(windows)]
        use std::os::windows::fs::FileTimesExt as _;
        let _ = file.set_times(std::fs::FileTimes::new().set_created(created));
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt as _;
        // copyfile(3), <copyfile.h>: COPYFILE_ACL (1 << 0) | COPYFILE_XATTR (1 << 2), no data
        unsafe extern "C" {
            fn copyfile(from: *const std::ffi::c_char, to: *const std::ffi::c_char, state: *mut std::ffi::c_void, flags: u32) -> std::ffi::c_int;
        }
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
        if let (Ok(from), Ok(to)) = (c(from), c(to)) {
            // SAFETY: both are NUL-terminated paths that live through the call; a null state is allowed
            unsafe { copyfile(from.as_ptr(), to.as_ptr(), std::ptr::null_mut(), 1 | 4) };
        }
    }
    let _ = std::fs::set_permissions(to, meta.permissions()); // last: it may take the right to write
}

/// What the system says an open file is: its volume and its file index.
#[cfg(windows)]
fn file_id(file: &std::fs::File) -> Option<(u32, u32, u32)> {
    use std::os::windows::io::AsRawHandle as _;
    // BY_HANDLE_FILE_INFORMATION, <fileapi.h>: thirteen DWORDs, of which the eighth is
    // dwVolumeSerialNumber and the last two are nFileIndexHigh and nFileIndexLow
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut [u32; 13]) -> i32;
    }
    let mut info = [0u32; 13];
    // SAFETY: the handle is open for the call, and `info` has the size of the structure
    (unsafe { GetFileInformationByHandle(file.as_raw_handle() as *mut _, &mut info) } != 0).then_some((info[7], info[11], info[12]))
}

/// True when both paths name the same file: one file under two names (a hard link), not two
/// files with the same bytes. Told by what the file system says the file is (device and file
/// number; on Windows volume and file index), never by comparing contents: two files that
/// were made independently can hold the same bytes. False where that cannot be asked, so a
/// file whose identity is unknown is never taken for ours.
pub fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let (Ok(ma), Ok(mb)) = (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b)) else { return false };
        ma.dev() == mb.dev() && ma.ino() == mb.ino()
    }
    #[cfg(windows)]
    {
        let id = |p: &Path| file_id(&std::fs::File::open(p).ok()?);
        matches!((id(a), id(b)), (Some(x), Some(y)) if x == y)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (a, b);
        false
    }
}

/// Whether `path` names the file that is open as `file`: the very file, as `same_file` tells
/// it. `None` where that cannot be asked.
pub fn is_open_file(file: &std::fs::File, path: &Path) -> Option<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let (open, there) = (file.metadata().ok()?, std::fs::symlink_metadata(path).ok()?);
        Some(open.dev() == there.dev() && open.ino() == there.ino())
    }
    #[cfg(windows)]
    {
        // (a link is not followed: it is another file than the one it leads to)
        if std::fs::symlink_metadata(path).ok()?.is_symlink() {
            return Some(false);
        }
        Some(file_id(file)? == file_id(&std::fs::File::open(path).ok()?)?)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (file, path);
        None
    }
}

/// Move a file or folder to a place that must be free, in one step of the file system: there
/// is no moment with two names or with none, the thing moved is the one that stood at
/// `from` (not a later one of that name), and what stands at `to` is never replaced. An
/// error of the kind `AlreadyExists` where the place is taken; another error where the
/// system or the file system has no such step, or the move fails for a reason of its own.
pub fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(any(target_os = "macos", all(target_os = "linux", target_env = "gnu")))]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput));
        let (from, to) = (c(from)?, c(to)?);
        #[cfg(target_os = "macos")]
        let done = {
            // renamex_np(2), <sys/stdio.h>: RENAME_EXCL is 0x4
            unsafe extern "C" {
                fn renamex_np(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: std::ffi::c_uint) -> std::ffi::c_int;
            }
            // SAFETY: both are NUL-terminated paths that live through the call
            unsafe { renamex_np(from.as_ptr(), to.as_ptr(), 0x4) }
        };
        #[cfg(target_os = "linux")]
        let done = {
            // renameat2(2): AT_FDCWD is -100, RENAME_NOREPLACE is 1
            unsafe extern "C" {
                fn renameat2(from_dir: std::ffi::c_int, from: *const std::ffi::c_char, to_dir: std::ffi::c_int, to: *const std::ffi::c_char, flags: std::ffi::c_uint) -> std::ffi::c_int;
            }
            // SAFETY: both are NUL-terminated paths that live through the call
            unsafe { renameat2(-100, from.as_ptr(), -100, to.as_ptr(), 1) }
        };
        if done == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt as _;
        // MoveFileExW without MOVEFILE_REPLACE_EXISTING and without MOVEFILE_COPY_ALLOWED
        unsafe extern "system" {
            fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        }
        let w = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
        let (from, to) = (w(from), w(to));
        // SAFETY: both are NUL-terminated wide strings that live through the call
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
    #[cfg(not(any(target_os = "macos", all(target_os = "linux", target_env = "gnu"), windows)))]
    {
        let _ = (from, to);
        Err(std::io::ErrorKind::Unsupported.into())
    }
}
