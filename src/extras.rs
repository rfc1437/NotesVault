//! Find & replace, slides, file recovery, hotkeys, note composer, random/unique notes,
//! workspaces, moving files and `notesvault://` links.
use super::*;

#[derive(Default)]
pub struct FindBar {
    pub q: String,
    pub repl: String,
    pub replace: bool,
    pub focus: bool,
    pub cur: usize,
}

/// One saved snapshot of a note.
pub struct Snap {
    pub ts: i64,
    pub path: PathBuf,
}

/// The snapshots in these folders, newest first. A snapshot is a file of its own under the
/// name its writer gives (`snap_new`, and every version before it): the second it was made,
/// as that number is written, and `.md`. Whatever else lies in such a folder, the record of
/// its path, a folder, a link, a file another program left there with a number in its name,
/// is not one: it is not listed, not restored and not removed when old snapshots go.
fn snaps_in(dirs: &[PathBuf]) -> Vec<Snap> {
    let mut v: Vec<Snap> = dirs
        .iter()
        .filter(|dir| own_dir(dir))
        .flat_map(|dir| fs::read_dir(dir).into_iter().flatten().flatten())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let ts: i64 = name.strip_suffix(".md")?.parse().ok()?;
            // (the type of the entry itself: a link is a link, wherever it leads)
            (ts >= 0 && format!("{ts}.md") == name && e.file_type().is_ok_and(|t| t.is_file())).then(|| Snap { ts, path: e.path() })
        })
        .collect();
    v.sort_by_key(|s| -s.ts);
    v
}

/// True for a folder that is one itself. A link in the place of a note's snapshot folder
/// leads to files that are not snapshots of ours, whatever their names: nothing is listed
/// there, written there or removed there.
// ponytail: asked just before the folder is used, by name; a folder swapped for a link
// between the two is not seen. Hold the folder open and work under it if that has to hold.
fn own_dir(dir: &Path) -> bool {
    fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
}

fn snapshot_meta(path: &Path) -> Option<fs::Metadata> {
    if !own_dir(path.parent()?) { return None; }
    fs::symlink_metadata(path).ok().filter(|m| m.is_file())
}

/// The text of a snapshot, if it is (still) a file of its own: what stands under its name
/// may have changed since the folder was listed. A link is not followed, and nothing that
/// is no file is read (a pipe would never answer).
pub(crate) fn read_snap(path: &Path) -> std::io::Result<String> {
    use std::io::Read as _;
    let no_file = || std::io::Error::other("not a snapshot file");
    if snapshot_meta(path).is_none() {
        return Err(no_file());
    }
    let mut file = open_regular(path, fs::OpenOptions::new().read(true), false)?;
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok(text)
}

fn fmt_ts(ts: i64) -> String {
    jiff::Timestamp::from_second(ts).map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

/// Give the entries of moved files their new paths.
/// A path as a record holds it: with `/` between its parts, byte for byte where the system
/// has bytes for names.
pub(crate) fn path_bytes(p: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        p.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        rel_str(p).into_bytes()
    }
}

pub(crate) fn bytes_path(b: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(b)))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(b).ok().map(PathBuf::from)
    }
}

pub(crate) fn native_path_bytes(p: &Path) -> Vec<u8> {
    #[cfg(windows)]
    if p.to_str().is_none_or(|s| s.contains(char::REPLACEMENT_CHARACTER)) {
        use std::os::windows::ffi::OsStrExt as _;
        // Older Windows records contain UTF-8. An invalid first byte distinguishes exact wide names.
        let mut bytes = vec![0xff];
        for unit in p.as_os_str().encode_wide() {
            bytes.extend(format!("{unit:04X}").bytes());
        }
        return bytes;
    }
    path_bytes(p)
}

pub(crate) fn native_bytes_path(b: &[u8]) -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(hex) = b.strip_prefix(&[0xff]) {
        use std::os::windows::ffi::OsStringExt as _;
        if !hex.len().is_multiple_of(4) || !hex.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        let units = hex.chunks_exact(4).map(|unit| u16::from_str_radix(std::str::from_utf8(unit).ok()?, 16).ok().filter(|&u| u != 0)).collect::<Option<Vec<_>>>()?;
        return Some(PathBuf::from(std::ffi::OsString::from_wide(&units)));
    }
    bytes_path(b)
}

/// The name of the folder that holds the snapshots of the note at `rel`: its whole path as
/// one name, written so that exactly this path is read back from it (`snap_rel`). Byte for
/// byte where the system has bytes for names: the `/` between two parts is `%00`, and `%`,
/// a `\` inside a name, U+FFFD and every byte that is not UTF-8 are written as `%XX`. So
/// `A/B.md` and a file named `A\B.md` have folders of their own, as have two names that
/// differ only in bytes that are no text.
// ponytail: a Windows name that is not Unicode is written as U+FFFD and is not read back as
// itself; write its UTF-16 units out if such names ever have to be told apart
fn snap_name(rel: &Path) -> String {
    let hex = |name: &mut String, bytes: &[u8]| bytes.iter().for_each(|b| name.push_str(&format!("%{b:02X}")));
    let mut name = String::new();
    for chunk in path_bytes(rel).utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '/' => name.push_str("%00"),
                '%' | '\\' | '\u{FFFD}' => hex(&mut name, c.encode_utf8(&mut [0; 4]).as_bytes()),
                c => name.push(c),
            }
        }
        hex(&mut name, chunk.invalid());
    }
    name
}

/// The path that `snap_name` wrote as `name`. `None` for every other name: one of an
/// earlier version (`legacy_name`), or one that is nobody's.
fn snap_rel(name: &str) -> Option<PathBuf> {
    let (mut bytes, mut rest) = (Vec::new(), name.as_bytes());
    while let Some((&b, tail)) = rest.split_first() {
        if b != b'%' {
            bytes.push(b);
            rest = tail;
            continue;
        }
        let byte = u8::from_str_radix(std::str::from_utf8(tail.get(..2)?).ok()?, 16).ok()?;
        bytes.push(if byte == 0 { b'/' } else { byte });
        rest = &tail[2..];
    }
    bytes_path(&bytes).filter(|rel| snap_name(rel) == name)
}

/// The folder name an earlier version gave the snapshots of `rel`: the path as text, `/` as
/// `%2F`, `%` as `%25`. That text has `/` for a `\` inside a name as well, and U+FFFD for
/// whatever is not UTF-8: more than one path has the same name (`legacy_reading`).
fn legacy_name(rel: &Path) -> String {
    rel_str(rel).replace('%', "%25").replace('/', "%2F")
}

/// True when the text an earlier version made of a path (`legacy_name`) is the text of more
/// than one path here, or of one that cannot be known: its snapshots are restored only
/// where the user says.
fn legacy_unclear(text: &str) -> bool {
    cfg!(unix) && text.contains('/') || text.contains('\u{FFFD}')
}

/// A folder name of at most 255 bytes for `name`. A longer one (which never had a folder)
/// keeps its beginning and gets a number made from all of it; `true` then: the path cannot
/// be read back from that name, and is written into the folder (`SNAP_PATH`).
fn short_key(name: String) -> (String, bool) {
    if name.len() <= 255 {
        return (name, false);
    }
    // FNV-1a: the same number for the same path in every version of the app
    let number = name.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let mut end = 230;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    (format!("{}~{number:016x}", &name[..end]), true)
}

fn snap_key(rel: &Path) -> (String, bool) {
    short_key(snap_name(rel))
}

/// Whether a file of the vault stands in the vault for the file system as well: the folder
/// it is in, with every link on the way followed, is the vault or a folder in it. Asked by
/// a merge before it changes anything, and of what an interrupted one wrote down (`recover`).
pub(crate) fn within(v: &Path, rel: &Path) -> bool {
    fs::canonicalize(v).is_ok_and(|real| fs::canonicalize(v.join(rel).parent().unwrap_or(v)).is_ok_and(|p| p.starts_with(real)))
}

/// A path that stays inside the vault as it is written: no way up, no other root. What a
/// file card, a saved tab or a link names is opened, shown or handed to the system only when
/// it is that. A folder the user linked into the vault is a folder of the vault, as it is in
/// the file list: where such a path really leads is not asked here.
pub(crate) fn inside(rel: &Path) -> bool {
    rel.components().next().is_some() && rel.components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// How a path is shown where the very name matters: as the system has it.
fn shown(rel: &Path) -> String {
    if cfg!(unix) { rel.to_string_lossy().into_owned() } else { rel_str(rel) }
}

/// One line of the snapshot picker: the snapshots of one note, or those an earlier version
/// kept under a name that does not say which note they are of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SnapEntry {
    /// what the picker remembers it by: the folder name of the note, or of the old folder
    pub id: String,
    pub label: String,
    /// where a snapshot may be restored: the note, or every path the old name can stand for
    pub dests: Vec<PathBuf>,
    /// kept by an earlier version, and not known to be of one note: restored only where the user chose
    pub legacy: bool,
    dirs: Vec<PathBuf>,
}

/// In the snapshot folder of a note with a long path: that path.
const SNAP_PATH: &str = "path";

const MERGE_RECORD: &[u8] = b"notesvault merge 1\n";

/// What a merge writes down before it moves anything: the note that is merged, the note it
/// is merged into, and where the first one goes in the trash, all relative to the vault.
/// Each path is written with its length, so no name can run into the next one.
pub(crate) fn merge_record(source: &Path, target: &Path, bin: &Path) -> Vec<u8> {
    let mut record = MERGE_RECORD.to_vec();
    for p in [source, target, bin] {
        watch::put_field(&mut record, &path_bytes(p));
    }
    record
}

/// Read what `merge_record` wrote, for the stage of the note at `target`. `None` unless all
/// of it is there and all of it fits together: nothing is done on the strength of a record
/// that is cut off, or that names anything but two different notes of the vault, this very
/// target, and a trash entry with the name of the source. No file is touched to find out.
pub(crate) fn decode_merge_record(record: &[u8], target: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    use std::path::Component;
    let mut rest = record.strip_prefix(MERGE_RECORD)?;
    let mut field = || watch::take_field(&mut rest).and_then(bytes_path);
    let (source, to, bin) = (field()?, field()?, field()?);
    if !rest.is_empty() {
        return None;
    }
    // inside the vault as it is written: no way up, no other root
    let within = |p: &Path| p.components().next().is_some() && p.components().all(|c| matches!(c, Component::Normal(_)));
    let note = |p: &Path| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md"));
    if ![&source, &to, &bin].into_iter().all(|p| within(p)) || to != target || source == to || !note(&source) || !note(&to) {
        return None;
    }
    // the trash entry: `.trash/Name.md`, or `.trash/3 Name.md` where that name was taken
    // (as `trash_name` makes it, which shortens a very long name for the number)
    let (name, entry) = (source.file_name()?.to_str()?, bin.file_name()?.to_str()?);
    let number = if entry == name { 0 } else { entry.split_once(' ')?.0.parse::<usize>().ok().filter(|n| *n > 0)? };
    (bin.parent() == Some(Path::new(".trash")) && entry == trash_name(name, number)).then_some((source, to, bin))
}

fn rekey<V>(m: &mut HashMap<PathBuf, V>, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
    let moved: Vec<(PathBuf, PathBuf)> = m.keys().filter_map(|k| Some((k.clone(), remap(k)?))).collect();
    for (old, new) in moved {
        if let Some(x) = m.remove(&old) {
            m.insert(new, x);
        }
    }
}

fn unix_now() -> i64 {
    #[cfg(test)]
    if let Some(second) = review_tests::SNAP_SECOND.get() { return second; }
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Slides of a note: the body split at `---` lines (outside code blocks).
pub fn slides_of(text: &str) -> Vec<String> {
    let body = props::parse(text).map_or(0, |(_, s)| s);
    let mut out = vec![String::new()];
    let mut fence = false;
    for l in text.split('\n').skip(body) {
        if l.trim_start().starts_with("```") {
            fence = !fence;
        }
        if !fence && l.trim() == "---" {
            out.push(String::new());
        } else {
            let s = out.last_mut().unwrap();
            s.push_str(l);
            s.push('\n');
        }
    }
    out.retain(|s| !s.trim().is_empty());
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// "a c s m C" modifier bits as text, and back.
fn mods_str(m: Modifiers) -> String {
    [m.alt, m.ctrl, m.shift, m.mac_cmd, m.command].iter().map(|b| if *b { '1' } else { '0' }).collect()
}
fn mods_from(s: &str) -> Modifiers {
    let b: Vec<bool> = s.chars().map(|c| c == '1').collect();
    let g = |i: usize| b.get(i).copied().unwrap_or(false);
    Modifiers { alt: g(0), ctrl: g(1), shift: g(2), mac_cmd: g(3), command: g(4) }
}

pub fn hotkeys_to_text(h: &[(String, Modifiers, Key)]) -> String {
    h.iter().map(|(n, m, k)| format!("{n}\t{}\t{}", mods_str(*m), k.name())).collect::<Vec<_>>().join("\n")
}
pub fn hotkeys_from_text(s: &str) -> Vec<(String, Modifiers, Key)> {
    s.lines()
        .filter_map(|l| {
            let mut it = l.split('\t');
            let (n, m, k) = (it.next()?, it.next()?, it.next()?);
            Some((n.to_string(), mods_from(m), Key::from_name(k)?))
        })
        .collect()
}

impl App {
    // ---------- find & replace ----------

    /// The find bar above a note: highlight, step through and replace matches.
    pub(crate) fn find_bar(&mut self, ui: &mut egui::Ui, rel: &Path, mode: Mode, p: &Pal) {
        let Some(mut fb) = self.find.take() else { return };
        let text = self.note(rel).map(|n| n.text.clone()).unwrap_or_default();
        let ranges = md::find_ranges(&text, &fb.q.to_lowercase());
        let mut close = false;
        let mut go: Option<isize> = None;
        let mut new_text: Option<String> = None;
        egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let fw = (ui.available_width() - 250.0).clamp(100.0, 260.0);
                let r = ui.add(egui::TextEdit::singleline(&mut fb.q).hint_text(crate::i18n::tr("Find…")).desired_width(fw));
                if fb.focus {
                    r.request_focus();
                    fb.focus = false;
                }
                if r.changed() {
                    fb.cur = 0;
                    go = Some(0);
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    go = Some(if ui.input(|i| i.modifiers.shift) { -1 } else { 1 });
                    r.request_focus();
                }
                if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
                let info = if fb.q.is_empty() { String::new() } else if ranges.is_empty() { "No results".into() } else { format!("{} of {}", fb.cur.min(ranges.len() - 1) + 1, ranges.len()) };
                ui.label(RichText::new(info).size(12.5).color(p.muted));
                if icon_btn(ui, "up", crate::i18n::tr("Previous match (⇧Enter)"), false, p) {
                    go = Some(-1);
                }
                if icon_btn(ui, "down", crate::i18n::tr("Next match (Enter)"), false, p) {
                    go = Some(1);
                }
                if ui.selectable_label(fb.replace, crate::i18n::tr("Replace")).clicked() {
                    fb.replace = !fb.replace;
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if icon_btn(ui, "close", crate::i18n::tr("Close (Esc)"), false, p) {
                        close = true;
                    }
                });
            });
            if fb.replace {
                ui.horizontal(|ui| {
                    let fw = (ui.available_width() - 190.0).clamp(100.0, 260.0);
                    ui.add(egui::TextEdit::singleline(&mut fb.repl).hint_text(crate::i18n::tr("Replace with…")).desired_width(fw));
                    if ui.add_enabled(!ranges.is_empty(), egui::Button::new(crate::i18n::tr("Replace"))).clicked() {
                        let (a, b) = ranges[fb.cur.min(ranges.len() - 1)];
                        let mut t = text.clone();
                        t.replace_range(a..b, &fb.repl);
                        new_text = Some(t);
                        go = Some(0);
                    }
                    if ui.add_enabled(!ranges.is_empty(), egui::Button::new(crate::i18n::tr("Replace all"))).clicked() {
                        let mut t = String::new();
                        let mut at = 0;
                        for (a, b) in &ranges {
                            t.push_str(&text[at..*a]);
                            t.push_str(&fb.repl);
                            at = *b;
                        }
                        t.push_str(&text[at..]);
                        new_text = Some(t);
                    }
                });
            }
        });
        ui.add_space(6.0);
        if let Some(t) = new_text {
            self.live_edit = None;
            self.set_text(rel, t);
        }
        if let (Some(step), false) = (go, ranges.is_empty()) {
            let n = ranges.len() as isize;
            fb.cur = ((fb.cur.min(ranges.len() - 1) as isize + step).rem_euclid(n)) as usize;
            let (a, b) = ranges[fb.cur];
            self.scroll_to = Some(text[..a].matches('\n').count());
            if mode == Mode::Source {
                // select the match in the editor
                let id = self.editor_id(ui.ctx(), "src", rel);
                let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                let (ca, cb) = (text[..a].chars().count(), text[..b].chars().count());
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(ca), egui::text::CCursor::new(cb))));
                st.store(ui.ctx(), id);
            }
        }
        if !close {
            self.find = Some(fb);
        }
    }

    // ---------- Help and View windows ----------

    /// Developer tools, release notes and debug info.
    pub(crate) fn info_windows(&mut self, ctx: &egui::Context, p: &Pal) {
        if self.devtools {
            let mut open = true;
            egui::Window::new(crate::i18n::tr("Developer Tools")).open(&mut open).default_size([520.0, 600.0]).vscroll(true).show(ctx, |ui| {
                ui.collapsing("Memory", |ui| ctx.memory_ui(ui));
                ui.collapsing("Inspection", |ui| ctx.inspection_ui(ui));
                ui.collapsing("Style", |ui| ctx.style_ui(ui, ctx.theme()));
            });
            self.devtools = open;
        }
        if self.release_notes {
            let m = egui::Modal::new(Id::new("release_notes")).show(ctx, |ui| {
                ui.set_width(480.0);
                ui.label(bold(RichText::new(crate::i18n::tr("Release Notes")).size(18.0)));
                ui.add_space(8.0);
                ui.label(RELEASE_NOTES);
                ui.add_space(10.0);
                if ui.button(crate::i18n::tr("Close")).clicked() {
                    self.release_notes = false;
                }
            });
            if m.should_close() {
                self.release_notes = false;
            }
        }
        if self.debug_info {
            let info = format!(
                "{APP_TITLE} {}\nSystem: {} {}\nVault: {}\nNotes: {}, other files: {}, folders: {}\nPanes: {}, windows: {}\nLanguage: {}\nTheme: {} ({})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH,
                self.vault.as_ref().map(|v| v.display().to_string()).unwrap_or_default(),
                self.notes.len(),
                self.files.len(),
                self.folders.len(),
                self.panes.len(),
                self.popouts.len() + 1,
                crate::i18n::LANGUAGES[crate::i18n::lang()],
                md::THEMES[self.theme],
                if self.dark { "dark" } else { "light" },
            );
            let m = egui::Modal::new(Id::new("debug_info")).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(bold(RichText::new(crate::i18n::tr("Debug info")).size(18.0)));
                ui.add_space(8.0);
                ui.label(RichText::new(&info).monospace().size(12.5).color(p.muted));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Copy to clipboard")).clicked() {
                        ctx.copy_text(info.clone());
                    }
                    if ui.button(crate::i18n::tr("Close")).clicked() {
                        self.debug_info = false;
                    }
                });
            });
            if m.should_close() {
                self.debug_info = false;
            }
        }
    }

    // ---------- slides ----------

    /// Presentation: each `---`-separated part of the note fills the window.
    pub(crate) fn slides_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let Some((rel, mut k)) = self.slides.clone() else { return };
        let text = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
        let slides = slides_of(&text);
        let mut close = false;
        ctx.input(|i| {
            if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::Space) || i.key_pressed(Key::PageDown) || i.key_pressed(Key::ArrowDown) {
                k += 1;
            }
            if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::PageUp) || i.key_pressed(Key::ArrowUp) {
                k = k.saturating_sub(1);
            }
            if i.key_pressed(Key::Escape) {
                close = true;
            }
        });
        k = k.min(slides.len() - 1);
        let screen = ctx.content_rect();
        let vault = self.vault.clone().unwrap_or_default();
        egui::Area::new(Id::new("slides")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, 0.0, p.bg);
            let inner = rect.shrink2(Vec2::new(rect.width() * 0.1, rect.height() * 0.09));
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(Align::Min)));
            cui.set_clip_rect(rect);
            let ls: Vec<&str> = slides[k].split('\n').collect();
            let resolve = |t: &str| self.resolve(t);
            let size = (inner.height() / 18.0).clamp(18.0, 40.0);
            let rx = Rx { lines: &ls, ..Rx::new(p, size, &vault, &resolve) };
            md::render(&mut cui, &ls, 1, &rx, &mut vec![]);
            ui.painter().text(rect.right_bottom() - Vec2::new(24.0, 20.0), Align2::RIGHT_BOTTOM, format!("{} / {}", k + 1, slides.len()), FontId::proportional(14.0), p.muted);
            let xr = Rect::from_min_size(rect.right_top() + Vec2::new(-44.0, 16.0), Vec2::splat(28.0));
            let x = ui.interact(xr, Id::new("slides-x"), Sense::click());
            icons::draw(ui.painter(), xr.shrink(6.0), "close", if x.hovered() { p.text } else { p.muted });
            if x.on_hover_text(crate::i18n::tr("End presentation (Esc)")).clicked() {
                close = true;
            } else if resp.clicked() {
                k = (k + 1).min(slides.len() - 1);
            }
        });
        self.slides = if close { None } else { Some((rel, k)) };
    }

    // ---------- file recovery ----------

    fn recovery_dir(&self) -> Option<PathBuf> {
        use std::hash::{Hash, Hasher};
        let v = self.vault.as_ref()?;
        // ponytail: DefaultHasher is stable in practice, not guaranteed across Rust releases
        let mut h = std::collections::hash_map::DefaultHasher::new();
        v.hash(&mut h);
        Some(eframe::storage_dir(APP_ID)?.join("recovery").join(format!("{:016x}", h.finish())))
    }

    #[cfg(test)]
    fn snap_dir(&self, rel: &Path) -> Option<PathBuf> {
        Some(self.recovery_dir()?.join(snap_key(rel).0))
    }

    /// Keep `text` with the snapshots of the note, under a time of its own: the current
    /// second, or the next one that no snapshot has yet. So no snapshot is ever replaced,
    /// also where several are kept within one second, and each is written whole. Where it
    /// is now; `None` when it could not be kept.
    pub(crate) fn snap_new(&self, rel: &Path, text: &[u8]) -> Option<PathBuf> {
        let (key, shortened) = snap_key(rel);
        let dir = self.recovery_dir()?.join(key);
        fs::create_dir_all(&dir).ok()?;
        if !own_dir(&dir) {
            return None; // a link stands there: no snapshot is written to where it leads
        }
        if shortened {
            // which note this folder is for stands in it: its name no longer says
            match write_new(&dir.join(SNAP_PATH), &path_bytes(rel)) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return None,
                _ => {}
            }
        }
        *self.snap_list.borrow_mut() = None;
        *self.snap_shown.borrow_mut() = None;
        let mut second = unix_now();
        loop {
            let path = dir.join(format!("{second}.md"));
            match write_new(&path, text) {
                Ok(()) => {
                    self.snapped.borrow_mut().insert(rel.to_path_buf(), second);
                    return Some(path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => second += 1,
                Err(_) => return None,
            }
        }
    }

    /// Keep a copy of the note every few minutes while it is edited.
    pub(crate) fn snapshot(&self, rel: &Path, text: &str) {
        if self.shot.is_some() {
            return;
        }
        // Asked after every save: when the last snapshot of a note was made is remembered,
        // and its folder is listed only once another one may be due.
        let (now, wait) = (unix_now(), self.snap_minutes as i64 * 60);
        if self.snapped.borrow().get(rel).is_some_and(|last| now - last < wait) {
            return;
        }
        let snaps = self.snapshots(rel);
        if let Some(last) = snaps.first() {
            self.snapped.borrow_mut().insert(rel.to_path_buf(), last.ts);
            if now - last.ts < wait || read_snap(&last.path).is_ok_and(|t| t == text) {
                return;
            }
        }
        if self.snap_new(rel, text.as_bytes()).is_none() {
            return; // nothing new was kept: the old ones stay, however old
        }
        for s in snaps.iter().filter(|s| now - s.ts > self.snap_days as i64 * 86400) {
            if snapshot_meta(&s.path).is_some() {
                let _ = fs::remove_file(&s.path);
            }
        }
    }

    /// The folders that hold the snapshots of the note at `rel`: its own, and the one an
    /// earlier version kept them in, where that one's name can only mean this note.
    fn snap_dirs(&self, rel: &Path) -> Vec<PathBuf> {
        let Some(root) = self.recovery_dir() else { return vec![] };
        let (key, (old, cut)) = (snap_key(rel).0, short_key(legacy_name(rel)));
        let mut dirs = vec![root.join(&key)];
        let old_dir = root.join(&old);
        if old != key && !legacy_unclear(&rel_str(rel)) && (!cut || fs::read(old_dir.join(SNAP_PATH)).is_ok_and(|b| b == path_bytes(rel))) {
            dirs.push(old_dir);
        }
        dirs
    }

    /// Snapshots of a note, newest first.
    pub(crate) fn snapshots(&self, rel: &Path) -> Vec<Snap> {
        snaps_in(&self.snap_dirs(rel))
    }

    /// Put a snapshot back in place of the note. It replaces what is being typed, too, but
    /// only once it is on disk: when the write fails, the unsaved edit stays as it was.
    pub(crate) fn restore_snapshot(&mut self, rel: &Path, text: &str) {
        if self.vault.is_none() {
            return;
        }
        self.flush();
        // Written like every save: the whole text takes the place of the file, or the file
        // stays as it is. The user chose this version, so it replaces whatever is there,
        // also a version another program wrote, and a file that could not be read.
        if !self.write_over(rel, text, false, true) {
            return; // told why; the edit made here, and its conflict, are as they were
        }
        // the snapshot is the user's answer, also to a conflict that was still open
        self.dirty.remove(rel);
        self.conflicts.retain(|c| c != rel);
        // what is on disk now is what was last saved and seen: no notification about this
        // write, and no save after the next edit, may take it for an outside change
        self.written.remove(rel);
        if self.known.contains_key(rel) {
            self.reload_file(rel, text.to_string()); // an open canvas or base shows it
        }
        self.rescan();
        self.live_edit = None;
    }

    /// What the snapshot picker lists: the notes that have snapshots, each known by its
    /// very path, which is read back from the folder's name, or from the folder where the
    /// name is a shortened one. A folder of an earlier version, whose name is the name of
    /// more than one path, is a line of its own: nothing is guessed about where its
    /// snapshots belong, the user says so before one is restored. A folder that says nothing
    /// about its note, or leads out of the vault, is left out, and left alone. (Listed anew
    /// at most once a second: the page that shows it is drawn on every frame.)
    pub(crate) fn snapshot_files(&self) -> Vec<SnapEntry> {
        if let Some((at, files)) = &*self.snap_list.borrow() {
            if at.elapsed() < Duration::from_secs(1) {
                return files.clone();
            }
        }
        let shortened = |name: &str| name.len() > 200 && name.rsplit_once('~').is_some_and(|(_, n)| n.len() == 16 && n.bytes().all(|b| b.is_ascii_hexdigit()));
        let mut files: Vec<SnapEntry> = vec![];
        for e in self.recovery_dir().and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) { continue; }
            let Ok(name) = e.file_name().into_string() else { continue };
            // a shortened name says nothing: the folder holds the path
            let said = shortened(&name).then(|| fs::read(e.path().join(SNAP_PATH)).ok().and_then(|b| bytes_path(&b)));
            let exact = match &said {
                Some(rel) => rel.clone().filter(|rel| snap_key(rel).0 == name),
                None => snap_rel(&name),
            };
            // else an earlier version's folder, if the name is one it made
            let (rel, text) = match (exact, said) {
                (Some(rel), _) => (Some(rel), String::new()),
                (None, Some(Some(rel))) if short_key(legacy_name(&rel)).0 == name => (None, rel_str(&rel)),
                (None, Some(_)) => continue,
                (None, None) => {
                    let text = name.replace("%2F", "/").replace("%25", "%");
                    if legacy_name(Path::new(&text)) != name {
                        continue;
                    }
                    (None, text)
                }
            };
            // that name can still mean one note only
            let rel = rel.or_else(|| (!legacy_unclear(&text)).then(|| PathBuf::from(&text)));
            match rel {
                Some(rel) if !inside(&rel) => {}
                Some(rel) => {
                    let id = snap_key(&rel).0;
                    match files.iter_mut().find(|f| f.id == id) {
                        Some(f) => f.dirs.push(e.path()),
                        None => files.push(SnapEntry { id, label: shown(&rel), dests: vec![rel], legacy: false, dirs: vec![e.path()] }),
                    }
                }
                None => {
                    let dests = self.legacy_readings(&text);
                    if !dests.is_empty() {
                        let label = crate::i18n::tr("{} (kept by an earlier version)").replace("{}", &text);
                        files.push(SnapEntry { id: name, label, dests, legacy: true, dirs: vec![e.path()] });
                    }
                }
            }
        }
        *self.snap_list.borrow_mut() = Some((Instant::now(), files.clone()));
        files
    }

    /// Every path of this vault that an earlier version wrote as `text` (see `legacy_name`):
    /// the files that are there now, first, then what the text can be read as, each `/` as
    /// the end of a folder's name or as a `\` inside a name.
    // ponytail: beyond four `/` only the reading as folders is offered besides the files that
    // exist; a deleted file with a `\` in a name that deep is restored from the clipboard
    fn legacy_readings(&self, text: &str) -> Vec<PathBuf> {
        let mut dests: Vec<PathBuf> = self.notes.iter().map(|n| &n.rel).chain(&self.files).filter(|p| rel_str(p) == text).cloned().collect();
        let parts: Vec<&str> = text.split('/').collect();
        let readings = if cfg!(unix) && parts.len() <= 5 { 1u32 << (parts.len() - 1) } else { 1 };
        for reading in 0..readings {
            let mut path = parts[0].to_string();
            for (i, part) in parts[1..].iter().enumerate() {
                path.push(if readings > 1 && reading >> i & 1 == 1 { '\\' } else { '/' });
                path.push_str(part);
            }
            dests.push(path.into());
        }
        let mut seen = HashSet::new();
        dests.retain(|d| inside(d) && seen.insert(d.clone()));
        dests
    }

    /// Settings page: pick a file, a snapshot, look at it and restore it.
    pub(crate) fn recovery_ui(&mut self, ui: &mut egui::Ui, p: &Pal) {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Snapshot interval (minutes)"));
            ui.add(egui::DragValue::new(&mut self.snap_minutes).range(1..=120));
            ui.add_space(16.0);
            ui.label(crate::i18n::tr("Keep for (days)"));
            ui.add(egui::DragValue::new(&mut self.snap_days).range(1..=365));
        });
        ui.add_space(8.0);
        let files = self.snapshot_files();
        if files.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("No snapshots yet. They are taken while you edit notes.")).color(p.muted));
            return;
        }
        let (mut file, mut snap) = self.recovery_sel.clone().unwrap_or_default();
        // the note that is open, else the first one; also when the chosen one is gone
        if !files.iter().any(|f| f.id == file) {
            let open = self.current().map(|c| snap_key(&c).0).filter(|c| files.iter().any(|f| f.id == *c));
            (file, snap) = (open.unwrap_or_else(|| files[0].id.clone()), None);
        }
        let label = |id: &str| files.iter().find(|f| f.id == id).map(|f| f.label.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("File"));
            egui::ComboBox::from_id_salt("recfile").width(300.0).selected_text(label(&file)).show_ui(ui, |ui| {
                for f in &files {
                    if ui.selectable_label(f.id == file, &f.label).clicked() {
                        file = f.id.clone();
                        snap = None;
                    }
                }
            });
        });
        let Some(entry) = files.iter().find(|f| f.id == file).cloned() else { return };
        // (this page is drawn on every frame: the folder is listed at most once a second, and
        // the snapshot that is shown is read again only when its file has changed)
        let snaps = match &*self.snap_shown.borrow() {
            Some((of, at, snaps, _)) if *of == file && at.elapsed() < Duration::from_secs(1) => Some(snaps.clone()),
            _ => None,
        };
        let snaps = snaps.unwrap_or_else(|| {
            let snaps: Vec<(i64, PathBuf)> = snaps_in(&entry.dirs).into_iter().map(|s| (s.ts, s.path)).collect();
            let read = self.snap_shown.borrow_mut().take().and_then(|(_, _, _, read)| read);
            *self.snap_shown.borrow_mut() = Some((file.clone(), Instant::now(), snaps.clone(), read));
            snaps
        });
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            egui::ScrollArea::vertical().id_salt("snaps").max_height(250.0).max_width(170.0).show(ui, |ui| {
                ui.set_width(160.0);
                for (ts, _) in &snaps {
                    if ui.selectable_label(snap == Some(*ts), fmt_ts(*ts)).clicked() {
                        snap = Some(*ts);
                    }
                }
            });
            ui.vertical(|ui| {
                let Some((ts, path)) = snaps.iter().find(|(ts, _)| Some(*ts) == snap) else {
                    ui.label(RichText::new(crate::i18n::tr("Choose a snapshot on the left.")).color(p.muted));
                    return;
                };
                // what its file holds, as it stands now: asked by its time and length
                let stamp = snapshot_meta(path).and_then(|m| Some((path.clone(), m.modified().ok()?, m.len())));
                let kept = match &*self.snap_shown.borrow() {
                    Some((_, _, _, Some((of, read)))) if stamp.as_ref() == Some(of) => Some(read.clone()),
                    _ => None,
                };
                let read = kept.unwrap_or_else(|| {
                    let read = read_snap(path).map_err(|e| e.to_string());
                    if let (Some(shown), Some(stamp)) = (self.snap_shown.borrow_mut().as_mut(), stamp) {
                        shown.3 = Some((stamp, read.clone()));
                    }
                    read
                });
                // a snapshot that cannot be read restores nothing: an empty text would take the note's place
                let t = match read {
                    Ok(t) => t,
                    Err(e) => {
                        let msg = crate::i18n::tr("“{}” could not be read, so nothing was changed.").replace("{}", &fmt_ts(*ts));
                        ui.label(RichText::new(format!("{msg} ({e})")).color(p.muted));
                        return;
                    }
                };
                egui::ScrollArea::vertical().id_salt("snapview").max_height(210.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&t).monospace().size(12.0));
                });
                // where it goes: the note; for a folder of an earlier version, whose name
                // does not say, only where the user chose among the paths it can mean
                let chosen = self.recovery_dest.clone().filter(|(of, dest)| *of == entry.id && entry.dests.contains(dest)).map(|(_, dest)| dest);
                let dest = if entry.legacy { chosen } else { entry.dests.first().cloned() };
                if entry.legacy {
                    ui.label(RichText::new(crate::i18n::tr("An earlier version kept these snapshots under a name that more than one file can have. Choose the file to restore.")).color(p.muted));
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Restore to"));
                        egui::ComboBox::from_id_salt("recdest").width(300.0).selected_text(dest.as_deref().map_or_else(|| crate::i18n::tr("Choose a file…").to_string(), shown)).show_ui(ui, |ui| {
                            for d in &entry.dests {
                                if ui.selectable_label(dest.as_ref() == Some(d), shown(d)).clicked() {
                                    self.recovery_dest = Some((entry.id.clone(), d.clone()));
                                }
                            }
                        });
                    });
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(dest.is_some(), egui::Button::new(crate::i18n::tr("Restore"))).clicked() {
                        if let Some(dest) = &dest {
                            self.restore_snapshot(dest, &t);
                        }
                    }
                    if ui.button(crate::i18n::tr("Copy to clipboard")).clicked() {
                        ui.ctx().copy_text(t.clone());
                    }
                });
            });
        });
        self.recovery_sel = Some((file, snap));
    }

    // ---------- hotkeys ----------

    /// Custom hotkeys: record a key press for a command, run commands on their keys.
    pub(crate) fn check_hotkeys(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if let Some(name) = self.recording.clone() {
            let got = ctx.input_mut(|i| {
                let mut got = None;
                i.events.retain(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } if got.is_none() => {
                        got = Some((*key, *modifiers));
                        false
                    }
                    _ => true,
                });
                got
            });
            if let Some((k, m)) = got {
                if k != Key::Escape {
                    self.hotkeys.retain(|(n, hm, hk)| *n != name && !(*hm == m && *hk == k));
                    self.hotkeys.push((name, m, k));
                }
                self.recording = None;
            }
            return;
        }
        for (name, m, k) in self.hotkeys.clone() {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k))) {
                if let Some(c) = commands().into_iter().find(|c| c.0 == name) {
                    acts.push(c.2);
                }
            }
        }
    }

    pub(crate) fn hotkeys_ui(&mut self, ui: &mut egui::Ui, p: &Pal) {
        ui.add(egui::TextEdit::singleline(&mut self.hotkey_filter).hint_text(crate::i18n::tr("Filter commands…")).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        let q = self.hotkey_filter.clone();
        egui::ScrollArea::vertical().id_salt("hotkeys").max_height(330.0).show(ui, |ui| {
            for (name, default, _) in commands() {
                if md::fuzzy(&q, name).is_none() {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.set_height(26.0);
                    ui.label(RichText::new(name).size(14.0));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let custom = self.hotkeys.iter().find(|(n, _, _)| n == name).cloned();
                        if self.recording.as_deref() == Some(name) {
                            ui.label(RichText::new(crate::i18n::tr("Press a key combination… (Esc cancels)")).color(p.accent));
                        } else {
                            if custom.is_some() && icon_btn(ui, "close", crate::i18n::tr("Remove hotkey"), false, p) {
                                self.hotkeys.retain(|(n, _, _)| n != name);
                            }
                            if icon_btn(ui, "plus", crate::i18n::tr("Set hotkey"), false, p) {
                                self.recording = Some(name.to_string());
                            }
                            let shown = match &custom {
                                Some((_, m, k)) => ui.ctx().format_shortcut(&KeyboardShortcut::new(*m, *k)),
                                None if default.is_empty() => "Blank".into(),
                                None => default,
                            };
                            egui::Frame::new().fill(p.hover).corner_radius(6.0).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                                ui.label(RichText::new(shown).size(12.5).color(if custom.is_some() { p.text } else { p.muted }));
                            });
                        }
                    });
                });
            }
        });
    }

    // ---------- note composer ----------

    /// Append the current note to `target`, point links at the target and trash the current note.
    pub(crate) fn merge_into(&mut self, target: PathBuf) {
        let (Some(cur), Some(v)) = (self.current(), self.vault.clone()) else { return };
        if cur == target || self.unreadable.contains(&cur) || self.unreadable.contains(&target) {
            return;
        }
        // only notes merge: an attachment has no text to take, and none to be replaced by
        if self.note(&cur).is_none() || self.note(&target).is_none() {
            return;
        }
        // Source, target and trash must stand in the vault for the file system as well, not
        // only by their paths: a folder on the way that is a link may lead out of it. What
        // is cut short out there is not finished when the vault is opened again (`recover`
        // asks the same of all three, and leaves alone what does not pass), so it is not
        // begun. The trash folder is made in the vault where there is none yet.
        let bin = Path::new(".trash");
        let trash_within = match fs::symlink_metadata(v.join(bin)) {
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            Ok(_) => within(&v, &bin.join("x")),
        };
        if let Some(out) = [(&*cur, within(&v, &cur)), (&*target, within(&v, &target)), (bin, trash_within)].into_iter().find_map(|(rel, ok)| (!ok).then_some(rel)) {
            let why = crate::i18n::tr("“{}” leads out of the vault through a link").replace("{}", &rel_str(out));
            self.fail("“{}” could not be written, so nothing was changed.", &target, why);
            return;
        }
        self.flush();
        self.reread_unread();
        // an edit of either note that still waits (failed save, open conflict) is not on disk:
        // merging would write around it, or over the version it conflicts with
        if let Some(d) = [&cur, &target].into_iter().find(|r| self.dirty.contains_key(*r)) {
            self.fail("“{}” could not be written, so nothing was changed.", &target, crate::i18n::tr("“{}” has changes that are not saved yet").replace("{}", &rel_str(d)));
            return;
        }
        // what another program wrote in the meantime is shown first: nothing is merged into,
        // or out of, a text that was never seen
        if let Some(r) = [&cur, &target].into_iter().find(|r| read_text(&v.join(r)).ok() != self.note(r).map(|n| n.text.clone())) {
            let why = crate::i18n::tr("“{}” was changed by another program").replace("{}", &rel_str(r));
            self.rescan();
            self.fail("“{}” could not be written, so nothing was changed.", &target, why);
            return;
        }
        let src = self.note(&cur).map(|n| n.text.clone()).unwrap_or_default();
        let body = &src[props::parse(&src).map_or(0, |(_, s)| src.split('\n').take(s).map(|l| l.len() + 1).sum::<usize>().min(src.len()))..];
        let mut t = self.note(&target).map(|n| n.text.clone()).unwrap_or_default();
        if !t.is_empty() && !t.ends_with('\n') {
            t.push('\n');
        }
        t.push('\n');
        t.push_str(body.trim_start_matches('\n'));
        // The links that open the source open the target from now on, and only those: also
        // the ones in the merged text itself, in what the target held and in what the source
        // brings. They are rewritten before the result is written down and published, so
        // that the text recorded as the result is the text the target ends up with.
        let remap = |p: &Path| (p == cur).then(|| target.clone());
        let relink = self.retargeter(&remap);
        if let Some(linked) = md::retarget(&t, &*relink) {
            t = linked;
        }
        let unread = self.unread_referrer(&*relink);
        drop(relink);
        if let Some(unread) = unread {
            self.fail("“{}” could not be written, so nothing was changed.", &target, Self::links_unread(&unread));
            return;
        }
        // The whole result is staged before anything moves, and what the merge is about is
        // written down next to it. A merge that is cut short (the app is quit, the machine
        // goes down) is finished or undone from that when the vault is opened again: see
        // `recover`.
        let tr = crate::i18n::tr;
        let at = v.join(&target);
        let old_target = self.note(&target).map(|n| n.text.clone());
        let changed = |rel: &Path| tr("“{}” was changed by another program").replace("{}", &rel_str(rel));
        let kept_in = |rel: &Path| tr("a version is kept in “{}”").replace("{}", &rel_str(rel));
        // A target that is a link is merged into the file the link leads to, and the links
        // of other notes are pointed at the link, as they would open it. That file must be in
        // the vault: what is staged next to it is looked for there when the vault is opened.
        let linked_target = fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink());
        let outside = linked_target && !fs::canonicalize(&at).is_ok_and(|real| fs::canonicalize(&v).is_ok_and(|root| real.starts_with(root)));
        let stage = match if outside { Err(std::io::Error::other(tr("it is a link that leads out of the vault"))) } else { watch::Stage::for_merge(&at, &t) } {
            Ok(stage) => stage,
            Err(e) => {
                self.fail("“{}” could not be written, so nothing was changed.", &target, e);
                return;
            }
        };
        let [journal, journal_new, base, held, result, logical] = ["journal", "journal.new", "base", "source", "result", "logical"].map(|f| stage.dir.join(f));
        let clear = || [&journal, &journal_new, &base, &held, &result, &logical].into_iter().for_each(|f| drop(fs::remove_file(f)));
        // What must be known exactly afterwards: the text that is merged into, the text that
        // comes out (a file standing at the target later proves nothing; this very text
        // does), and the source itself, under a second name of the same file (a copy of it
        // where the file system has no second names). Whatever happens, the source is found
        // again there.
        // Of a target that is a link, also the name of the link: the stage stands next to
        // the file the link leads to, and while that file is out of its place the link leads
        // nowhere and could not be asked.
        let named = if linked_target { fs::write(&logical, path_bytes(&target)) } else { Ok(()) };
        let prepared = named
            .and_then(|_| fs::write(&base, old_target.as_deref().unwrap_or_default()))
            .and_then(|_| fs::write(&result, &t))
            .and_then(|_| fs::hard_link(v.join(&cur), &held).or_else(|_| copy_in(&v.join(&cur), &held)));
        if let Err(e) = prepared {
            clear();
            self.fail("“{}” could not be written, so nothing was changed.", &target, e);
            return;
        }
        // The record is there, whole, before the source moves, and names the trash entry the
        // move is about to make: told again when that name was taken in between.
        let noted = |bin: &Path| {
            fs::write(&journal_new, merge_record(&cur, &target, bin.strip_prefix(&v).unwrap_or(bin)))?;
            fs::rename(&journal_new, &journal)
        };
        // The source goes to the trash first: where that fails nothing has changed yet, and
        // the merge can be asked for again. Where its text then cannot arrive, it comes back.
        let Some(binned) = self.to_trash(&cur, Some(&noted)) else {
            clear();
            return;
        };
        // Both notes must still be what was read: another program may have written either
        // one meanwhile (see `Stage::publish_with` for the target, which must also still be
        // there: one that was moved away is not made anew).
        let (published, kept) = if read_text(&binned).ok().as_deref() != Some(src.as_str()) {
            (watch::Published::Failed(changed(&cur)), None)
        } else {
            #[cfg(test)]
            if let Some(sync) = review_tests::BEFORE_MERGE_REPLACE.take() {
                sync(&at);
            }
            stage.publish_with(Some(&|disk: &str| Some(disk) == old_target.as_deref()), true)
        };
        // a version of the target that must not be lost goes where it is seen
        let kept = kept.map(|k| kept_in(&self.keep_version(&target, &k)));
        let undone = match published {
            watch::Published::Done => None,
            watch::Published::Changed => Some(changed(&target)),
            watch::Published::Failed(e) => Some(e),
        };
        if let Some(mut why) = undone {
            if let Some(kept) = &kept {
                why = format!("{why}; {kept}");
            }
            // The source comes back, but never over a file that took its place meanwhile:
            // then it stays in the trash, and the user is told where.
            if let Some(still) = watch::put_back(&binned, &v.join(&cur)) {
                why = format!("{why}; {}", kept_in(still.strip_prefix(&v).unwrap_or(&still)));
            }
            clear();
            drop(stage);
            self.rescan();
            self.fail("“{}” could not be written, so nothing was changed.", &target, why);
            return;
        }
        self.reload_note(&target, t);
        // the same for the links in the other notes
        let edits: Vec<(PathBuf, String)> = self.relinked(&remap).into_iter().filter(|(rel, _)| *rel != cur).collect();
        // the new links are edits like any other: a note waiting in a conflict is not written
        // over, and a write that fails is kept and tried again (the rescan saves them)
        let linked: Vec<PathBuf> = edits.iter().map(|(rel, _)| rel.clone()).collect();
        for (rel, x) in edits {
            self.set_text(&rel, x);
        }
        self.live_edit = None;
        self.rescan();
        // the cards of the source in the canvases show the target from now on, as after a rename
        let (cards, mut unread) = self.recard(&remap);
        unread.extend(self.unread_referrer(&|_| None));
        self.flush();
        // The merge is whole once the links and the cards are on disk. Until then what was
        // written down stays (the stage folder with it), and they are made again from it:
        // also for a canvas that could not be read just now.
        if unread.is_empty() && !linked.iter().chain(&cards).any(|rel| self.dirty.contains_key(rel)) {
            clear();
        }
        drop(stage);
        if let Some(unread) = unread.first() {
            self.error = Some((Self::links_unread(unread), None));
        }
        if let Some(kept) = kept {
            // merged, and what another program wrote into the target at that moment is not lost
            self.error = Some((format!("{}; {kept}", changed(&target)), None));
        }
        self.open(target, false);
    }

    /// Finish or undo what was cut short when the app last ran in this vault: a save or a
    /// merge whose stage folder (`watch::Stage`) the scan found. Nothing is lost on either
    /// way: a file that was moved out of its place goes back, a text that did not arrive
    /// becomes a draft, and a merge is either whole (target, source in the trash, links) or
    /// as if it had not been asked for.
    ///
    /// Only a folder that is provably ours and provably left behind is touched (`watch::claim`),
    /// and it is emptied only as far as each file in it has got a safe place. Whatever is
    /// unclear stays exactly as it is, and the user is told where: a record that is cut off
    /// or does not fit, paths that lead out of the vault through a link, a draft that could
    /// be put nowhere.
    pub(crate) fn recover(&mut self) {
        let Some(v) = self.vault.clone() else { return };
        let stages = std::mem::take(&mut self.stages);
        if stages.is_empty() {
            return;
        }
        let inside = |rel: &Path| within(&v, rel); // as a merge asks before it begins
        // What a file holds, and whether anything stands at a path. `Err` where that cannot
        // be told (no permission, a disk that does not answer): a file that could not be read
        // is not an empty one, and two that could not be read are not the same. Only what is
        // surely not there counts as gone, and what surely is no file as holding nothing.
        let missing = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        let bytes = |p: &Path| -> Result<Option<Vec<u8>>, ()> {
            #[cfg(test)]
            if review_tests::DENY_READ.with_borrow(|denied| denied.iter().any(|d| d == p)) {
                return Err(());
            }
            match fs::read(p) {
                Ok(b) => Ok(Some(b)),
                Err(e) if missing(&e) => Ok(None),
                Err(_) if fs::metadata(p).is_ok_and(|m| !m.is_file()) => Ok(None),
                Err(_) => Err(()),
            }
        };
        let gone = |p: &Path| -> Result<bool, ()> {
            match fs::symlink_metadata(p) {
                Ok(_) => Ok(false),
                Err(e) if missing(&e) => Ok(true),
                Err(_) => Err(()),
            }
        };
        let mut left: Vec<PathBuf> = vec![]; // folders that stay as they are
        let mut merged = vec![]; // merges whose result is in place: their links are made below
        let mut touched = false;
        for dir in stages {
            let claim = watch::claim(&dir);
            #[cfg(test)]
            if let Some(observe) = review_tests::OBSERVE_CLAIM.take() { observe(&dir, &claim); }
            let (lock, merge, name) = match claim {
                watch::Claim::NotOurs | watch::Claim::Live => continue,
                watch::Claim::Unsure => {
                    left.push(dir);
                    continue;
                }
                watch::Claim::Ours(lock, merge, name) => (lock, merge, name),
            };
            // the file the stage is for (its record says which), where it really stands
            let at = dir.with_file_name(&name);
            let rel = at.strip_prefix(&v).unwrap_or(&at).to_path_buf();
            let [new, old, journal, journal_new, base, held, result] = ["new", "old", "journal", "journal.new", "base", "source", "result"].map(|f| dir.join(f));
            // What a merge wrote down. All of it must be right; a save has none. The note it
            // merges into is this file, under its own name or under the name of a link in
            // the vault that leads to it: the links of other notes go to that name.
            let record: Result<Option<(PathBuf, PathBuf, PathBuf)>, ()> = match fs::read(&journal) {
                Ok(j) => {
                    // (the name of the link was written into the stage before anything moved)
                    let target = match fs::read(dir.join("logical")) {
                        Ok(b) => bytes_path(&b).filter(|to| *to != rel),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(rel.clone()),
                        Err(_) => None,
                    };
                    let read = target.and_then(|to| decode_merge_record(&j, &to));
                    // (the result must be written down, too: without it nothing shows whether the merge arrived)
                    read.filter(|(source, to, bin)| merge && inside(source) && inside(to) && inside(bin) && gone(&result) == Ok(false)).map(Some).ok_or(())
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(_) => Err(()),
            };
            let Ok(record) = record else {
                left.push(dir);
                continue;
            };
            // Everything the decision rests on is looked at before anything is changed. Where
            // one of it cannot be told, the folder stays as it is, record and all, and is
            // looked at again the next time the vault is opened.
            let seen = (|| {
                let (new_gone, old_gone, at_gone) = (gone(&new)?, gone(&old)?, gone(&at)?);
                // (the file itself is read only where something is to be compared with it)
                let at_now = if record.is_some() || !new_gone { bytes(&at)? } else { None };
                let new_now = if new_gone { None } else { bytes(&new)? };
                let (result_now, base_now, old_now) = match &record {
                    Some(_) => (bytes(&result)?, bytes(&base)?, if old_gone { None } else { bytes(&old)? }),
                    None => (None, None, None),
                };
                let source_gone = match &record {
                    Some((source, _, _)) => gone(&v.join(source))?,
                    None => false,
                };
                Ok::<_, ()>((new_gone, old_gone, at_gone, at_now, new_now, result_now, base_now, old_now, source_gone, gone(&held)?))
            })();
            let Ok((new_gone, old_gone, at_gone, at_now, new_now, result_now, base_now, old_now, source_gone, held_gone)) = seen else {
                left.push(dir);
                continue;
            };
            touched = true;
            if merge && record.is_none() {
                // a merge that had moved nothing yet: what it had prepared goes
                [&new, &journal_new, &base, &held, &result, &dir.join("logical")].into_iter().for_each(|f| drop(fs::remove_file(f)));
                if !watch::release(&dir, Some(lock)) {
                    left.push(dir);
                }
                continue;
            }
            // Is the new text in its place? Of a merge only if the target holds, byte for
            // byte, the result that was written down: a file that merely stands there may be
            // one a sync put back, or another one of the same length, and then the merge did
            // not last. Of a save, the staged text was moved there out of the folder.
            let placed = match &record {
                Some(_) => at_now.is_some() && at_now == result_now,
                None => new_gone || (at_now.is_some() && new_now == at_now),
            };
            let mut safe = true; // every file of the folder has a place by now
            if !old_gone {
                // What stood there before goes back where the place is empty. Where
                // something stands there, it is done with only if it is, byte for byte, the
                // text the merge started from; anything else may be what another program
                // wrote at that moment, and is kept where it is seen.
                let back = if at_gone { watch::put_back(&old, &at) } else { Some(old.clone()) };
                if let Some(still) = back {
                    if record.is_some() && old_now.is_some() && old_now == base_now {
                        let _ = fs::remove_file(&still);
                    } else {
                        self.keep_version(&rel, &still);
                        safe &= gone(&still) == Ok(true);
                    }
                }
            }
            match record {
                Some((source, target, _)) if placed => {
                    if safe {
                        merged.push((source, target, dir, lock));
                    } else {
                        left.push(dir);
                    }
                    continue;
                }
                Some((source, _, bin)) => {
                    // Undone: the source returns from its second name, where its place is
                    // free. The trash entry goes only if it is that very file.
                    let (source, bin) = (v.join(source), v.join(bin));
                    if source_gone {
                        safe &= !held_gone && move_new(&held, &source).is_ok();
                    }
                    if safe {
                        if sys::same_file(&bin, &source) {
                            let _ = fs::remove_file(&bin);
                        }
                        [&held, &journal, &journal_new, &base, &result, &dir.join("logical")].into_iter().for_each(|f| drop(fs::remove_file(f)));
                    }
                }
                // a save: the text that did not arrive is kept as a draft next to the file,
                // else with the snapshots, and leaves the folder only then
                None if !placed => {
                    let beside = move_new(&new, &v.join(self.spare(&rel, "unsaved draft"))).is_ok();
                    safe &= beside || new_now.is_some_and(|text| self.snap_new(&rel, &text).is_some());
                }
                None => {}
            }
            if safe {
                let _ = fs::remove_file(&new);
            }
            if !safe || !watch::release(&dir, Some(lock)) {
                left.push(dir);
            }
        }
        if touched {
            self.rescan();
        }
        for (source, target, dir, lock) in merged {
            // The links that opened the source are found as they were before the merge: with
            // the source in the list of notes for a moment, where it stood. (A note that has
            // its name by now has those links.)
            let held = dir.join("source");
            let mut linked = vec![];
            if self.note(&source).is_none() {
                let key = |rel: &Path| rel_str(rel).to_lowercase();
                let i = self.notes.partition_point(|n| key(&n.rel) < key(&source));
                self.notes.insert(i, Note::new(source.clone(), fs::read_to_string(&held).unwrap_or_default()));
                self.changed_all();
                let remap = |p: &Path| (p == source).then(|| target.clone());
                let edits: Vec<(PathBuf, String)> = self.relinked(&remap).into_iter().filter(|(rel, _)| *rel != source).collect();
                self.notes.remove(i);
                self.changed_all();
                for (rel, text) in edits {
                    self.set_text(&rel, text);
                    linked.push(rel);
                }
                // the cards of the canvases as well, in what those hold by now
                let (cards, unread) = self.recard(&remap);
                linked.extend(cards);
                self.flush();
                // A note or canvas that cannot be read now may hold such a link or card: the
                // folder waits for it, and all of this is done again the next time.
                if !unread.is_empty() || self.unread_referrer(&|_| None).is_some() {
                    left.push(dir);
                    continue;
                }
            }
            // whole once the links and the cards are on disk; until then the folder waits for the next time
            if !linked.iter().any(|rel| self.dirty.contains_key(rel)) {
                ["source", "journal", "journal.new", "base", "result", "logical"].into_iter().for_each(|f| drop(fs::remove_file(dir.join(f))));
                if !watch::release(&dir, Some(lock)) {
                    left.push(dir);
                }
            }
        }
        if !left.is_empty() {
            let places: Vec<String> = left.iter().map(|d| rel_str(d.strip_prefix(&v).unwrap_or(d))).collect();
            self.error = Some((crate::i18n::tr("An interrupted save was left as it is in “{}”.").replace("{}", &places.join("”, “")), None));
        }
    }

    /// Move the selected text of the open editor into a new note and link to it.
    pub(crate) fn extract_selection(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.current() else { return };
        let Some(text) = self.note(&rel).map(|n| n.text.clone()) else { return };
        let Some((a, b)) = self.selected_range(ctx) else { return };
        let chunk = text[a..b].to_string();
        let first = chunk.lines().find(|l| !l.trim().is_empty()).unwrap_or("Untitled");
        let name: String = first.trim_start_matches(['#', '-', '*', '>', ' ']).chars().filter(|c| !c.is_control() && !"/\\:[]|#^?*\"<>".contains(*c)).take(60).collect();
        // No dot in front: a file of such a name is hidden, in no list and behind no link
        // (".env settings"). None and no blank at the end: not every system keeps those.
        let edge = |c: char| c == '.' || c.is_whitespace();
        let name = name.trim_start_matches(edge).trim_end_matches(edge);
        let name = if name.is_empty() { "Untitled" } else { name };
        let folder = rel.parent().map(Path::to_path_buf).unwrap_or_default();
        let new_rel = self.unique(&folder, name, ".md");
        let Some(v) = self.vault.clone() else { return };
        // the selection only leaves the note once the new note holds it
        if let Err(e) = write_new(&v.join(&new_rel), chunk.as_bytes()) {
            self.fail("“{}” could not be written, so nothing was changed.", &new_rel, e);
            return;
        }
        // The new note is listed first: what a link must say to mean it and no other file is
        // asked of the lists it stands in (`note_link`).
        self.live_edit = None;
        self.rescan();
        // The selection was of `text`. Where the note holds another one by now (it was
        // changed on disk meanwhile), it stays as it is: the selection is in both notes then.
        if self.note(&rel).is_none_or(|n| n.text != text) {
            self.fail("“{}” could not be changed, so the selection stays in it as well.", &rel, crate::i18n::tr("it holds another text by now"));
            return;
        }
        if self.note(&new_rel).is_none_or(|n| n.text != chunk) || self.unreadable.contains(&new_rel) {
            self.fail("“{}” could not be changed, so the selection stays in it as well.", &rel, new_rel.display());
            return;
        }
        let mut t = text;
        t.replace_range(a..b, &format!("[[{}]]", self.note_link(&new_rel)));
        self.set_text(&rel, t);
        self.flush();
    }

    // ---------- random / unique notes ----------

    pub(crate) fn random_note(&mut self) {
        if self.notes.is_empty() {
            return;
        }
        let n = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as usize ^ d.as_secs() as usize);
        let cur = self.current();
        let pool: Vec<PathBuf> = self.notes.iter().map(|n| n.rel.clone()).filter(|r| Some(r) != cur.as_ref()).collect();
        if let Some(r) = pool.get(n % pool.len().max(1)) {
            self.open(r.clone(), false);
        }
    }

    /// A note named by the current time (YYYYMMDDHHmm), like a Zettelkasten id.
    pub(crate) fn unique_note(&mut self) {
        let id = now().strftime("%Y%m%d%H%M").to_string();
        let rel = self.unique(Path::new(&self.unique_folder), &id, ".md");
        self.create(rel, "");
    }

    // ---------- workspaces ----------

    /// The current layout: sidebars and open tabs.
    pub(crate) fn save_workspace(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let w = format!("{}\t{}\n{}", self.left, self.right, self.session());
        self.workspaces.insert(name.to_string(), w);
        self.workspace = name.to_string();
    }

    pub(crate) fn load_workspace(&mut self, name: &str) {
        let Some(w) = self.workspaces.get(name).cloned() else { return };
        let (head, session) = w.split_once('\n').unwrap_or((&w, ""));
        let (l, r) = head.split_once('\t').unwrap_or(("true", "false"));
        self.left = l == "true";
        self.right = r == "true";
        self.restore_session(session);
        self.workspace = name.to_string();
    }

    // ---------- moving files ----------

    /// Move a file or folder into another folder (drag and drop in the file tree).
    pub(crate) fn move_path(&mut self, from: PathBuf, to_folder: PathBuf) {
        let Some(name) = from.file_name() else { return };
        self.relocate(&from, &to_folder.join(name));
    }

    /// Rename or move a file or folder. Links to it and to what is inside it are resolved
    /// first and then rewritten to the new place; tabs, bookmarks and open files follow.
    pub(crate) fn relocate(&mut self, from: &Path, dest: &Path) {
        let Some(v) = self.vault.clone() else { return };
        // The exclusive move decides whether the destination is taken. Looking it up here
        // cannot distinguish a case-only rename from a collision on every filesystem.
        if dest == from || dest.starts_with(from) {
            return;
        }
        self.flush();
        // a note whose edit is still not on disk (failed save, open conflict) stays where it is:
        // the edit is kept by the note's path
        if let Some(d) = self.dirty.keys().find(|d| d.starts_with(from)).cloned() {
            self.fail("“{}” could not be moved.", from, crate::i18n::tr("“{}” has changes that are not saved yet").replace("{}", &rel_str(&d)));
            return;
        }
        self.reread_unread();
        let remap = |p: &Path| -> Option<PathBuf> { p.strip_prefix(from).ok().map(|r| if r.as_os_str().is_empty() { dest.to_path_buf() } else { dest.join(r) }) };
        let target = self.retargeter(&remap);
        // Every note and canvas whose links or cards are to follow must be there to be read
        // now. One that is not would keep pointing at the old place, and nothing would say so
        // once this move is done: so it is not begun, and can be asked for again.
        if let Some(unread) = self.unread_referrer(&*target) {
            self.fail("“{}” could not be moved.", from, Self::links_unread(&unread));
            return;
        }
        #[cfg(test)]
        if let Some(write) = review_tests::BEFORE_RENAME.take() {
            write(&v);
        }
        // One step of the file system, or no move: a place taken since the look above is
        // not replaced, and nothing is copied (a link would not mean the same elsewhere).
        // ponytail: fails where the file system has no such step; no fallback, as each one
        // could replace what another program put there
        if let Err(e) = sys::rename_new(&v.join(from), &v.join(dest)) {
            self.fail("“{}” could not be moved.", from, e);
            return;
        }
        #[cfg(test)]
        if let Some(write) = review_tests::AFTER_RENAME.take() {
            write(&v);
        }
        self.each_tab(&mut |t| {
            if let Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) = t {
                if let Some(n) = remap(p) {
                    *p = n;
                }
            }
        });
        let vk = self.vault_key();
        for b in &mut self.bookmarks {
            if b.0 == vk {
                if let Some(n) = remap(&b.1) {
                    b.1 = n;
                }
            }
        }
        rekey(&mut self.canvases, &remap);
        // what is folded in a note, and what its editors hold (undo, selection), goes along
        rekey(&mut self.folds, &remap);
        rekey(&mut self.doc_ids, &remap);
        // the dots of the graph stay where they are under their new names
        for rel in self.graph.iter_mut().flat_map(|g| &mut g.rels) {
            if let Some(n) = remap(rel) {
                *rel = n;
            }
        }
        rekey(&mut self.bases, &remap);
        // what the open bases hold of the notes (undo, an open cell, the selection) goes along
        self.bases.values_mut().for_each(|(_, st)| st.moved(&remap));
        rekey(&mut self.known, &remap);
        rekey(&mut self.written, &remap);
        self.held = std::mem::take(&mut self.held).into_iter().map(|p| remap(&p).unwrap_or(p)).collect();
        // a file that could not be read is as unreadable in its new place, and as untouchable
        for p in &mut self.unreadable {
            if let Some(n) = remap(p) {
                *p = n;
            }
        }
        self.rescan();
        // (what could be read a moment ago and cannot now: its links are not made, and that is said)
        let (_, mut unread) = self.recard(&remap);
        unread.extend(self.unread_referrer(&|_| None));
        if let Some(unread) = unread.first() {
            self.error = Some((Self::links_unread(unread), None));
        }
        // The links are rewritten in what the files hold now, also what another program wrote
        // meanwhile. They are edits like any other: a note waiting in a conflict is not
        // written over (its links follow with the answer), and a write that fails is kept and
        // tried again.
        let edits: Vec<(PathBuf, String)> = self.notes.iter().filter(|n| !n.links.is_empty()).filter_map(|n| Some((n.rel.clone(), md::retarget(&n.text, &*target)?))).collect();
        for (note, text) in edits {
            self.set_text(&note, text);
        }
        self.flush();
    }

    /// The file cards of the canvases follow files that moved, or a note that was merged into
    /// another one (`remap`: old path -> new path): exactly the cards of those files, and
    /// nothing else of a canvas. An edit like any other. The canvases that have one now.
    /// And the canvases that could not be read for it at this moment: their cards are not made.
    fn recard(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let Some(v) = self.vault.clone() else { return (vec![], vec![]) };
        let recard = |doc: &mut canvas::Doc| {
            let mut changed = false;
            for n in &mut doc.nodes {
                if let Some(to) = n.file.as_deref().and_then(|f| remap(Path::new(f))) {
                    n.file = Some(rel_str(&to));
                    changed = true;
                }
            }
            changed
        };
        // A canvas without a tab is held like an open one for that. Its new cards are then
        // saved with the other edits, tried again when that fails, asked about when another
        // program changed the file meanwhile, and kept as a draft when the app or the vault
        // is left before they are on disk. Once they are, it is let go again (`flush`).
        let closed: Vec<PathBuf> = self.files.iter().filter(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("canvas")) && !self.canvases.contains_key(*f)).cloned().collect();
        let mut cards: Vec<PathBuf> = vec![];
        for (rel, view) in &mut self.canvases {
            if recard(&mut view.doc) {
                view.dirty = true;
                cards.push(rel.clone());
            }
        }
        let mut unread = vec![];
        for rel in closed {
            let text = match read_text(&v.join(&rel)) {
                Ok(text) => text,
                Err(e) => {
                    if e.kind() != std::io::ErrorKind::InvalidData {
                        unread.push(rel);
                    }
                    continue;
                }
            };
            let Some(mut doc) = Some(&text).filter(|t| !t.trim().is_empty()).and_then(|t| canvas_doc(t)) else { continue };
            if recard(&mut doc) {
                let mut view = canvas::View::new(doc);
                view.dirty = true;
                self.canvases.insert(rel.clone(), view);
                self.known.insert(rel.clone(), text);
                self.held.insert(rel.clone());
                cards.push(rel);
            }
        }
        (cards, unread)
    }

    /// A note or canvas that cannot be read at this moment (no permission, a disk that does
    /// not answer) although its links or cards may have to follow files that move: a note
    /// whose links `links` would write anew, a note that was never read (what it links to is
    /// not known), and a canvas that has no tab. None of them may be passed over silently.
    /// A file whose bytes can be read but are no text is not among them: it holds no links
    /// the app could follow.
    fn unread_referrer(&self, links: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
        let v = self.vault.as_ref()?;
        if let Some(folder) = self.blind.first() {
            return Some(if folder.as_os_str().is_empty() { v.clone() } else { folder.clone() });
        }
        let unread = |rel: &Path| matches!(read_text(&v.join(rel)), Err(e) if e.kind() != std::io::ErrorKind::InvalidData);
        let notes = self.notes.iter().filter(|n| self.unreadable.contains(&n.rel) || (!n.links.is_empty() && md::retarget(&n.text, links).is_some())).map(|n| &n.rel);
        let canvases = self.files.iter().filter(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("canvas")) && !self.canvases.contains_key(*f));
        notes.chain(canvases).find(|rel| unread(rel)).cloned()
    }

    /// Notes that could not be read when the vault was last read are read again: one that
    /// can be read by now takes part in what follows with its links and aliases.
    fn reread_unread(&mut self) {
        if !self.blind.is_empty() || self.unreadable.iter().any(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md"))) {
            self.rescan();
        }
    }

    fn links_unread(rel: &Path) -> String {
        crate::i18n::tr("“{}” cannot be read now, so its links could not follow").replace("{}", &rel_str(rel))
    }

    /// The notes whose links point at files about to move (`remap`: old path -> new path),
    /// each with its text after the move.
    fn relinked(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) -> Vec<(PathBuf, String)> {
        let target = self.retargeter(remap);
        self.notes.iter().filter(|n| !n.links.is_empty()).filter_map(|n| Some((n.rel.clone(), md::retarget(&n.text, &*target)?))).collect()
    }

    /// How a link is written once files have moved (`remap`: old path -> new path); `None`
    /// for one that stays as it is. Links are resolved as they stand, so ask before moving;
    /// the answer holds for whatever text the notes have afterwards.
    fn retargeter<'a>(&mut self, remap: &'a dyn Fn(&Path) -> Option<PathBuf>) -> Box<dyn Fn(&str) -> Option<String> + 'a> {
        let ix = self.link_index();
        let low = |p: &Path| rel_str(p).to_lowercase();
        let stem = |p: &Path| p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // names the moved notes will have: a bare link to another note of that name could change its meaning
        let moved: HashSet<String> = self.notes.iter().filter_map(|n| remap(&n.rel)).map(|p| stem(&p).to_lowercase()).collect();
        // the attachments as they will be listed: a bare file name means the first one of that name
        let mut after: Vec<PathBuf> = self.files.iter().map(|f| remap(f).unwrap_or_else(|| f.clone())).collect();
        after.sort();
        // what links will mean once the move is done: the notes as they will be listed then
        // (a note moved onto another one is merged into it: its name and aliases are gone)
        let taken = |to: &Path| to.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")) && ix.path.get(&low(&to.with_extension(""))).is_some_and(|p| p == to);
        let mut notes_after: Vec<(PathBuf, &Vec<String>)> = self.notes.iter().filter_map(|n| match remap(&n.rel) {
            Some(to) => (!taken(&to)).then_some((to, &n.aliases)),
            None => Some((n.rel.clone(), &n.aliases)),
        }).collect();
        notes_after.sort_by_cached_key(|(r, _)| rel_str(r).to_lowercase());
        let then = LinkIndex::build(notes_after.iter().map(|(r, a)| (r, *a)), &after);
        let names = ix.clone();
        let spelled = move |t: &str, old: &Path, new: &Path| -> Option<String> {
            let stays = remap(old).is_none();
            let key = t.trim().to_lowercase();
            let s = if old.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")) {
                let k = key.trim_end_matches(".md");
                let (old_name, new_name) = (stem(old).to_lowercase(), stem(new));
                let by_path = k == low(&old.with_extension(""));
                if !by_path && k != old_name {
                    return None; // by an alias, which moves along (see below for a name that takes its place)
                }
                let pathy = by_path && k.contains('/');
                if stays && (pathy || !moved.contains(k)) {
                    return None;
                }
                // the bare name only where it still means this note
                let others = names.names.get(&new_name.to_lowercase()).copied().unwrap_or(0).saturating_sub((old_name == new_name.to_lowercase()) as usize);
                let s = if pathy || stays || others > 0 { rel_str(&new.with_extension("")) } else { new_name };
                if key.ends_with(".md") { s + ".md" } else { s }
            } else if key == low(old) && key.contains('/') {
                rel_str(new)
            } else {
                // the bare name; where another attachment would take it, `target` writes the path
                new.file_name().unwrap_or_default().to_string_lossy().into_owned()
            };
            Some(s)
        };
        Box::new(move |t: &str| -> Option<String> {
            let old = ix.resolve(t)?;
            let new = remap(&old).unwrap_or_else(|| old.clone());
            if t.trim().starts_with('/') {
                // an exact path stays one: that of the file where it is now
                return Some(exact_link(&new)).filter(|s| s != t.trim());
            }
            let key = t.trim().to_lowercase();
            // The spelling the rules below choose (`None`: as it is written). Whatever they
            // choose, the link must open the same file after the move as before: where it
            // would open another one, it is written with the full path. That is so for a link
            // by an alias when a note is renamed to that very name, since names come first.
            let s = match spelled(t, &old, &new) {
                Some(s) if then.resolve(&s).as_ref() == Some(&new) => s,
                None if then.resolve(t).as_ref() == Some(&new) => return None,
                _ if old.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")) => rel_str(&new.with_extension("")) + if key.ends_with(".md") { ".md" } else { "" },
                _ => rel_str(&new),
            };
            (s.to_lowercase() != key).then_some(s)
        })
    }

    /// Last resort for an edit that cannot be saved before its file goes away (the save fails,
    /// or a conflict was left unanswered): it is kept next to the file, else with the snapshots.
    /// That goes for notes, canvases and bases alike.
    /// An edit stops being pending only once its draft is written. False when one could be
    /// saved nowhere: the user is told, and the caller must not drop the notes.
    pub(crate) fn stash_draft(&mut self) -> bool {
        self.flush();
        let Some(v) = self.vault.clone() else { return true };
        let mut rels: Vec<PathBuf> = self.dirty.keys().cloned().collect();
        rels.sort();
        for rel in rels {
            let Some(t) = self.pending_text(&rel) else {
                self.dirty.remove(&rel);
                continue;
            };
            // a draft of a canvas or base is a canvas or base, too
            let dest = self.spare(&rel, "unsaved draft");
            let saved = write_new(&v.join(dest), t.as_bytes()).or_else(|e| self.snap_new(&rel, t.as_bytes()).map(|_| ()).ok_or(e));
            match saved {
                Ok(()) => {
                    self.dirty.remove(&rel);
                }
                Err(e) => self.fail("The changes to “{}” could not be saved anywhere. They are kept here.", &rel, e),
            }
        }
        self.dirty.is_empty()
    }

    // ---------- notesvault:// links ----------

    /// The known vaults (and the open one) that go by `name`, as a link's `vault=` means it.
    fn vaults_named(&self, name: &str) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = vec![];
        for v in self.vaults.iter().chain(self.vault.iter()) {
            if v.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)) && !found.contains(v) {
                found.push(v.clone());
            }
        }
        found
    }

    /// Link that opens the file `rel` from anywhere. The vault goes by its name; where
    /// several known vaults have that name, or the name is no text, by its whole path as it
    /// is on disk (`path_text`), so the link means this one.
    ///
    /// The file is named twice. `exact=` is its path in the vault as it is on disk
    /// (`rel_text`): this version opens that file and no other, also once the file is gone
    /// and another note answers to its name. `file=` is what links always carried, the path
    /// as a wiki link has it: a version that knows no `exact=` follows that, as does this
    /// one for a link without `exact=`.
    pub(crate) fn uri_for(&self, rel: &Path) -> String {
        let name = self.vault.as_ref().and_then(|v| v.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let vault = match &self.vault {
            Some(v) if self.vaults_named(&name).len() > 1 || v.file_name().is_some_and(|n| n.to_str().is_none()) => path_text(v),
            _ => name,
        };
        let file = if rel.extension().is_some_and(|e| e == "md") { rel_str(&rel.with_extension("")) } else { rel_str(rel) };
        format!("notesvault://open?vault={}&file={}&exact={}", sys::pct_encode(&vault), sys::pct_encode(&file), sys::pct_encode(&rel_text(rel)))
    }

    /// `notesvault://open|new|search|daily?vault=…&file=…&path=…&name=…&content=…&query=…`
    pub(crate) fn handle_uri(&mut self, uri: &str, ctx: &egui::Context) {
        self.follow_uri(uri, None, ctx);
    }

    /// `chosen` is the vault picked for a link whose `vault=` name several vaults have.
    fn follow_uri(&mut self, uri: &str, chosen: Option<PathBuf>, ctx: &egui::Context) {
        let Some(rest) = uri.strip_prefix("notesvault://").or_else(|| uri.strip_prefix("notesvault:")) else { return };
        let (action, query) = rest.split_once('?').unwrap_or((rest, ""));
        let action = action.trim_matches('/').to_lowercase();
        let params: HashMap<String, String> = query.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_lowercase(), sys::pct_decode(v))).collect();
        let mut file = params.get("file").cloned();
        // A link that names a vault means that vault and no other: when it is not known or not
        // there, nothing is done in the open one.
        let named = params.get("path").or(params.get("vault"));
        let dir = if let Some(path) = params.get("path").map(PathBuf::from) {
            // an absolute path picks the vault that contains it (the innermost, where one known
            // vault lies in another), or the folder it is in
            let inner = self.vaults.iter().chain(self.vault.iter()).filter(|v| path.starts_with(v)).max_by_key(|v| v.components().count()).cloned();
            let dir = path.is_absolute().then(|| inner.or_else(|| path.parent().map(Path::to_path_buf))).flatten();
            file = dir.as_ref().and_then(|d| path.strip_prefix(d).ok()).map(rel_str);
            dir
        } else if let Some(name) = params.get("vault") {
            // by its whole path (as `uri_for` writes it where names are shared), else by its name
            // (as `path_text` has it; an earlier version wrote the text of the path)
            let whole = self.vaults.iter().chain(self.vault.iter()).find(|v| text_path(name).as_ref() == Some(v) || v.to_string_lossy() == *name).cloned();
            let mut same = self.vaults_named(name);
            match (whole.or(chosen), same.len()) {
                (Some(dir), _) => Some(dir),
                (None, 0 | 1) => same.pop(),
                (None, _) => {
                    // An older link, or one written by hand: which vault it means is asked first,
                    // and nothing is opened, made or left before the answer.
                    self.link_choices.push((uri.to_string(), same));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    return;
                }
            }
        } else {
            None
        };
        if let Some(named) = named {
            let Some(dir) = dir.filter(|d| d.is_dir()) else {
                self.error = Some((crate::i18n::tr("The link leads to a vault that is not available: “{}”.").replace("{}", named), None));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                return;
            };
            if self.vault.as_ref() != Some(&dir) && !self.switch_vault(dir) {
                return; // the open vault could not be left: nothing is opened in the wrong one
            }
        }
        if self.vault.is_none() {
            self.error = Some((crate::i18n::tr("The link names no vault, and none is open. Open a vault, then follow the link again.").to_string(), None));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            return;
        }
        // what the link does is seen: the vault manager gives way to the vault
        self.manage = false;
        self.new_vault = None;
        match action.as_str() {
            "open" => {
                if let Some(exact) = params.get("exact") {
                    // the very file, or nothing: a name that is like it is not what was linked
                    // (a file made or removed a moment ago is seen by looking again)
                    let known = |app: &Self, rel: &PathBuf| inside(rel) && (app.note_at(rel).is_some() || app.files.contains(rel)) && app.vault.as_ref().is_some_and(|v| v.join(rel).is_file());
                    let rel = text_path(exact).filter(|rel| known(self, rel) || {
                        self.rescan();
                        known(self, rel)
                    });
                    match rel {
                        Some(rel) => self.open(rel, false),
                        None => {
                            self.error = Some((crate::i18n::tr("The link leads to a file that is not in the vault: “{}”.").replace("{}", exact), None));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        }
                    }
                } else if let Some(f) = file {
                    let f = f.trim_end_matches(".md").to_string();
                    self.apply(Act::OpenLink(f), ctx);
                }
            }
            "new" => {
                let name = params.get("name").or(file.as_ref()).cloned().unwrap_or_else(|| "Untitled".into());
                let name = name.trim_end_matches(".md");
                let p = Path::new(name);
                let rel = self.unique(p.parent().unwrap_or(Path::new("")), &p.file_name().unwrap_or_default().to_string_lossy(), ".md");
                self.create(rel, params.get("content").map_or("", |c| c.as_str()));
            }
            "search" => self.apply(Act::Search(params.get("query").cloned().unwrap_or_default()), ctx),
            "daily" => self.apply(Act::Daily, ctx),
            _ => {}
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// The question which vault a link means, where several known vaults have the name it
    /// gives. Until one is picked the link does nothing; "Cancel" drops it.
    pub(crate) fn link_choice_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let Some((uri, dirs)) = self.link_choices.first().cloned() else { return };
        let mut picked = None;
        egui::Area::new(Id::new("linkchoice")).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.accent)).corner_radius(8.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_max_width(520.0);
                ui.label(crate::i18n::tr("Several vaults have the name this link gives. Which one is meant?"));
                ui.label(RichText::new(&uri).size(12.5).color(p.muted));
                ui.add_space(6.0);
                for d in &dirs {
                    if ui.button(d.display().to_string()).clicked() {
                        picked = Some(Some(d.clone()));
                    }
                }
                ui.add_space(6.0);
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    picked = Some(None);
                }
            });
        });
        if let Some(dir) = picked {
            self.link_choices.remove(0);
            if let Some(dir) = dir {
                self.follow_uri(&uri, Some(dir), ctx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slides_and_keys() {
        assert_eq!(slides_of("---\na: 1\n---\n# One\n---\n# Two\n```\n---\n```").len(), 2);
        let h = vec![("Open graph view".to_string(), Modifiers::COMMAND | Modifiers::SHIFT, Key::G)];
        let back = hotkeys_from_text(&hotkeys_to_text(&h));
        assert_eq!(back.len(), 1);
        assert!(back[0].1 == h[0].1 && back[0].2 == Key::G);
    }
    #[test]
    fn uri_and_move() {
        let dir = std::env::temp_dir().join("notesvault-uri-test");
        let _ = fs::create_dir_all(dir.join("Sub"));
        fs::write(dir.join("A.md"), "see [[Sub/B]]").unwrap();
        fs::write(dir.join("Sub/B.md"), "b").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        let ctx = egui::Context::default();
        app.handle_uri("notesvault://open?file=Sub%2FB", &ctx);
        assert_eq!(app.current(), Some(PathBuf::from("Sub/B.md")));
        assert!(app.uri_for(Path::new("Sub/B.md")).ends_with("&file=Sub/B&exact=Sub/B.md"));
        app.move_path(PathBuf::from("Sub/B.md"), PathBuf::new());
        assert!(dir.join("B.md").is_file());
        assert_eq!(fs::read_to_string(dir.join("A.md")).unwrap(), "see [[B]]");
        assert_eq!(app.current(), Some(PathBuf::from("B.md")));
        app.move_path(PathBuf::from("B.md"), PathBuf::from("Sub"));
    }

    #[test]
    fn deep_legacy_recovery_path_offers_its_nested_destination() {
        let path = format!("{}Note.md", "sub/".repeat(40));
        assert_eq!(App::new().legacy_readings(&path), [PathBuf::from(path)]);
    }

    /// A link that names a vault that is not known or not there does nothing in the open
    /// vault and says so; one that names the open vault, or a folder that exists, still works.
    #[test]
    fn uri_for_another_vault_never_runs_in_the_open_one() {
        let base = std::env::temp_dir().join(format!("notesvault-uri-vault-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (dir, other) = (base.join("Mine"), base.join("Other"));
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(dir.join("A.md"), "a").unwrap();
        fs::write(dir.join("B.md"), "b").unwrap();
        fs::write(other.join("O.md"), "o").unwrap();
        let mut app = App::new();
        app.vaults.clear();
        app.open_vault(dir.clone());
        let ctx = egui::Context::default();
        app.handle_uri("notesvault://open?file=A", &ctx);
        let gone = sys::pct_encode(&base.join("Gone/X.md").to_string_lossy());
        for uri in [
            "notesvault://new?vault=Nowhere&name=Made&content=x".to_string(),
            "notesvault://open?vault=Nowhere&file=B".to_string(),
            format!("notesvault://new?path={gone}&content=x"),
            format!("notesvault://open?path={gone}"),
            "notesvault://new?path=X.md".to_string(),
            "notesvault://new?path=src/X.md".to_string(),
        ] {
            app.error = None;
            app.handle_uri(&uri, &ctx);
            assert!(app.error.is_some(), "{uri} must be explained");
            assert_eq!(app.vault.as_ref(), Some(&dir), "{uri}");
            assert_eq!(app.current(), Some(PathBuf::from("A.md")), "{uri}");
            assert!(!dir.join("Made.md").exists() && !dir.join("X.md").exists(), "{uri}");
        }
        // a known vault whose folder is gone is not opened either
        app.vaults.push(base.join("Unplugged"));
        app.error = None;
        app.handle_uri("notesvault://open?vault=Unplugged&file=B", &ctx);
        assert!(app.error.is_some());
        assert_eq!(app.vault.as_ref(), Some(&dir));
        app.error = None;
        // the open vault by its name, as `uri_for` writes it, though it is in no list
        app.handle_uri(&app.uri_for(Path::new("B.md")), &ctx);
        assert_eq!((app.current(), app.error.is_none()), (Some(PathBuf::from("B.md")), true));
        // a path in a folder that exists opens that folder as the vault
        app.handle_uri(&format!("notesvault://open?path={}", sys::pct_encode(&other.join("O.md").to_string_lossy())), &ctx);
        assert_eq!((app.vault.as_ref(), app.current()), (Some(&other), Some(PathBuf::from("O.md"))));
        // and back by a path inside a known vault, and by its name
        app.handle_uri(&format!("notesvault://open?path={}", sys::pct_encode(&dir.join("B.md").to_string_lossy())), &ctx);
        assert_eq!((app.vault.as_ref(), app.current()), (Some(&dir), Some(PathBuf::from("B.md"))));
        app.handle_uri("notesvault://open?vault=other&file=O", &ctx);
        assert_eq!((app.vault.as_ref(), app.current(), app.error.is_none()), (Some(&other), Some(PathBuf::from("O.md")), true));
        let _ = fs::remove_dir_all(&base);
    }

    /// A folder linked back into what holds it ends the scan there; one linked to another
    /// place is read as before, also twice when two links lead to it.
    #[cfg(unix)]
    #[test]
    fn scan_leaves_out_folders_linked_into_a_loop() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("notesvault-scan-loop-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (dir, out) = (base.join("Vault"), base.join("Outside"));
        fs::create_dir_all(dir.join("A/Deep")).unwrap();
        fs::create_dir_all(dir.join("B")).unwrap();
        fs::create_dir_all(out.join("In")).unwrap();
        fs::write(dir.join("A/Deep/N.md"), "n").unwrap();
        fs::write(dir.join("B/M.md"), "m").unwrap();
        fs::write(out.join("In/O.md"), "o").unwrap();
        symlink(&dir, dir.join("A/Deep/Root")).unwrap(); // up to the vault
        symlink("..", dir.join("A/Deep/Up")).unwrap(); // up to the folder above
        symlink(dir.join("B"), dir.join("A/ToB")).unwrap(); // A and B lead to each other
        symlink(dir.join("A"), dir.join("B/ToA")).unwrap();
        symlink(&out, dir.join("Linked")).unwrap(); // no loop: outside, twice, and back in from there
        symlink(&out, dir.join("Linked2")).unwrap();
        symlink(&dir, out.join("In/Back")).unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        let mut notes: Vec<String> = app.notes.iter().map(|n| rel_str(&n.rel)).collect();
        notes.sort();
        assert_eq!(notes, ["A/Deep/N.md", "A/ToB/M.md", "B/M.md", "B/ToA/Deep/N.md", "Linked/In/O.md", "Linked2/In/O.md"]);
        let mut folders: Vec<String> = app.folders.iter().map(|f| rel_str(f)).collect();
        folders.sort();
        assert_eq!(folders, ["A", "A/Deep", "A/ToB", "B", "B/ToA", "B/ToA/Deep", "Linked", "Linked/In", "Linked2", "Linked2/In"]);
        let _ = fs::remove_dir_all(&base);
    }

    /// FIXES 9: links written with a path follow a moved folder and a renamed nested note;
    /// a note of the same name elsewhere keeps its own links.
    #[test]
    fn links_follow_folders_and_nested_renames() {
        let dir = std::env::temp_dir().join(format!("nv-relink-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Projects")).unwrap();
        fs::create_dir_all(dir.join("Other")).unwrap();
        fs::write(dir.join("Projects/Plan.md"), "plan").unwrap();
        fs::write(dir.join("Other/Plan.md"), "other").unwrap();
        fs::write(dir.join("A.md"), "[[Projects/Plan]] [[Projects/Plan#Goals|the plan]] ![[Other/Plan]] [[Plan]]").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.watch = None;
        let a = |dir: &Path| fs::read_to_string(dir.join("A.md")).unwrap();
        // "[[Plan]]" meant Other/Plan, the first of that name; Archive/Plan would come before it
        app.relocate(Path::new("Projects"), Path::new("Archive"));
        assert_eq!(a(&dir), "[[Archive/Plan]] [[Archive/Plan#Goals|the plan]] ![[Other/Plan]] [[Other/Plan]]");
        app.rename(PathBuf::from("Archive/Plan.md"), "Roadmap".into());
        assert_eq!(a(&dir), "[[Archive/Roadmap]] [[Archive/Roadmap#Goals|the plan]] ![[Other/Plan]] [[Other/Plan]]");
        app.rename(PathBuf::from("Other/Plan.md"), "Roadmap".into());
        assert_eq!(a(&dir), "[[Archive/Roadmap]] [[Archive/Roadmap#Goals|the plan]] ![[Other/Roadmap]] [[Other/Roadmap]]");
        for l in ["Archive/Roadmap", "Other/Roadmap"] {
            assert_eq!(app.resolve(l), Some(PathBuf::from(format!("{l}.md"))));
        }
        let _ = fs::remove_dir_all(dir);
    }

    /// A bare embed keeps meaning the attachment it meant: when another one of that name
    /// would take the bare name after a move, the embed gets the path.
    #[test]
    fn bare_embed_follows_a_moved_attachment() {
        let dir = std::env::temp_dir().join(format!("nv-attach-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for d in ["A", "B", "Z"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["A/photo.png", "B/photo.png", "A/doc.pdf"] {
            fs::write(dir.join(f), f).unwrap();
        }
        fs::write(dir.join("N.md"), "![[photo.png]] ![[doc.pdf|the doc]] ![[B/photo.png]]").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.watch = None;
        let n = |dir: &Path| fs::read_to_string(dir.join("N.md")).unwrap();
        assert_eq!(app.resolve("photo.png"), Some(PathBuf::from("A/photo.png")));
        app.move_path(PathBuf::from("A/photo.png"), PathBuf::from("Z"));
        app.move_path(PathBuf::from("A/doc.pdf"), PathBuf::from("Z"));
        assert_eq!(n(&dir), "![[Z/photo.png]] ![[doc.pdf|the doc]] ![[B/photo.png]]");
        assert_eq!(app.resolve("Z/photo.png"), Some(PathBuf::from("Z/photo.png")));
        assert_eq!(app.resolve("doc.pdf"), Some(PathBuf::from("Z/doc.pdf")));
        // the other way round: a bare embed of a file that stays, when a moved one would take its name
        fs::write(dir.join("N.md"), "![[photo.png]]").unwrap();
        app.rescan();
        assert_eq!(app.resolve("photo.png"), Some(PathBuf::from("B/photo.png")));
        app.move_path(PathBuf::from("Z/photo.png"), PathBuf::from("A"));
        assert_eq!(n(&dir), "![[B/photo.png]]");
        let _ = fs::remove_dir_all(dir);
    }

    /// An edit that can be saved nowhere (not to its note, not as a draft, not with the
    /// snapshots) stays pending, and the vault stays open.
    #[test]
    fn draft_that_cannot_be_written_keeps_the_edit() {
        let dir = std::env::temp_dir().join(format!("nv-nodraft-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Sub")).unwrap();
        fs::write(dir.join("Sub/N.md"), "n").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.watch = None;
        let rel = Path::new("Sub/N.md");
        app.set_text(rel, "typed".into());
        // the folder is gone, and a file sits where the snapshots would go
        fs::remove_dir_all(dir.join("Sub")).unwrap();
        let snaps = app.snap_dir(rel).unwrap();
        let _ = fs::remove_dir_all(&snaps);
        fs::create_dir_all(snaps.parent().unwrap()).unwrap();
        fs::write(&snaps, "in the way").unwrap();

        assert!(!app.stash_draft());
        assert!(app.error.take().is_some());
        // what was asked of this vault is still asked while it stays open
        app.confirm_delete = Some(rel.to_path_buf());
        app.renaming = Some((rel.to_path_buf(), "M".into()));
        app.slides = Some((rel.to_path_buf(), 1)); // and so is the presentation of its note
        assert!(!app.switch_vault(std::env::temp_dir()));
        assert_eq!(app.slides.take(), Some((rel.to_path_buf(), 1)));
        assert_eq!(app.confirm_delete.take().as_deref(), Some(rel));
        assert_eq!(app.renaming.take(), Some((rel.to_path_buf(), "M".into())));
        assert_eq!(app.vault.as_deref(), Some(dir.as_path()));
        assert_eq!(app.note(rel).unwrap().text, "typed");

        fs::create_dir(dir.join("Sub")).unwrap();
        assert!(app.stash_draft());
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed");
        let _ = fs::remove_dir_all(app.recovery_dir().unwrap());
        let _ = fs::remove_dir_all(dir);
    }

    /// An edit whose folder is removed before it could be saved stays in memory over every
    /// rescan, and quitting puts it with the snapshots. When even that fails the app stays open.
    #[test]
    fn edit_outlives_its_folder() {
        let dir = std::env::temp_dir().join(format!("nv-lost-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Sub")).unwrap();
        fs::write(dir.join("Sub/N.md"), "n").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.watch = None;
        let rel = Path::new("Sub/N.md");
        let _ = fs::remove_dir_all(app.snap_dir(rel).unwrap());
        app.open(rel.to_path_buf(), false);
        app.set_text(rel, "typed".into());
        fs::remove_dir_all(dir.join("Sub")).unwrap();
        for _ in 0..2 {
            app.rescan();
            app.flush();
        }
        assert_eq!(app.note(rel).unwrap().text, "typed");
        assert!(app.dirty.contains_key(rel) && app.error.take().is_some());
        assert_eq!(app.tab(), Tab::Note(rel.to_path_buf()));
        assert!(!dir.join("Sub").exists());

        // no draft can be written: quitting is refused, and the text is still here afterwards
        let snaps = app.snap_dir(rel).unwrap();
        fs::create_dir_all(snaps.parent().unwrap()).unwrap();
        fs::write(&snaps, "in the way").unwrap();
        assert!(!app.stash_draft());
        app.rescan();
        assert_eq!(app.note(rel).unwrap().text, "typed");

        // the snapshots can be written: quitting leaves the exact text there
        fs::remove_file(&snaps).unwrap();
        assert!(app.stash_draft());
        let drafts = app.snapshots(rel);
        assert_eq!(fs::read_to_string(&drafts[0].path).unwrap(), "typed");
        let _ = fs::remove_dir_all(app.recovery_dir().unwrap());
        let _ = fs::remove_dir_all(dir);
    }

    /// A link by an alias keeps opening its note when another note is renamed to that alias
    /// (a name comes before an alias): it gets the path. An alias that still means its note
    /// keeps its spelling.
    #[test]
    fn alias_link_survives_a_note_taking_its_name() {
        let dir = std::env::temp_dir().join(format!("nv-alias-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Projects")).unwrap();
        fs::write(dir.join("Projects/Plan.md"), "---\naliases: [Roadmap, Big Plan]\n---\nplan").unwrap();
        fs::write(dir.join("Other.md"), "other").unwrap();
        fs::write(dir.join("Third.md"), "third").unwrap();
        fs::write(dir.join("A.md"), "[[Roadmap]] [[Roadmap#Goals|the plan]] [[Big Plan]] [[Other]]").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.watch = None;
        let plan = Some(PathBuf::from("Projects/Plan.md"));
        let a = |dir: &Path| fs::read_to_string(dir.join("A.md")).unwrap();
        assert_eq!(app.resolve("Roadmap"), plan);
        // nothing takes the alias: it stays as written, also when its own note moves
        app.rename(PathBuf::from("Third.md"), "Fourth".into());
        app.rename(PathBuf::from("Projects/Plan.md"), "Plan 2".into());
        app.rename(PathBuf::from("Projects/Plan 2.md"), "Plan".into());
        assert_eq!(a(&dir), "[[Roadmap]] [[Roadmap#Goals|the plan]] [[Big Plan]] [[Other]]");
        // another note takes the name
        app.rename(PathBuf::from("Other.md"), "Roadmap".into());
        assert_eq!(a(&dir), "[[Projects/Plan]] [[Projects/Plan#Goals|the plan]] [[Big Plan]] [[Roadmap]]");
        assert_eq!(app.resolve("Projects/Plan"), plan);
        assert_eq!(app.resolve("Big Plan"), plan);
        assert_eq!(app.resolve("Roadmap"), Some(PathBuf::from("Roadmap.md")));
        // two notes with one alias: the first in the list has it, and a move changes who is first
        for (f, text) in [("A/One.md", "---\naliases: Shared\n---\n"), ("B/Two.md", "---\naliases: Shared\n---\n"), ("A.md", "[[Shared]] [[Roadmap]]")] {
            fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            fs::write(dir.join(f), text).unwrap();
        }
        app.rescan();
        assert_eq!(app.resolve("Shared"), Some(PathBuf::from("A/One.md")));
        app.relocate(Path::new("A"), Path::new("Z"));
        assert_eq!(a(&dir), "[[Z/One]] [[Roadmap]]");
        assert_eq!(app.resolve("Shared"), Some(PathBuf::from("B/Two.md")));
        let _ = fs::remove_dir_all(dir);
    }

    /// With the vault manager open, a window that refuses to close says why and offers the
    /// choice: the failed save and the question before quitting are drawn there as well.
    #[test]
    fn vault_manager_shows_why_the_window_stays_open() {
        let dir = std::env::temp_dir().join(format!("nv-manager-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Sub")).unwrap();
        fs::write(dir.join("Sub/N.md"), "n").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.watch = None;
        let rel = Path::new("Sub/N.md");
        app.set_text(rel, "typed".into());
        // the edit can be saved nowhere: its folder is gone, and a file sits where the snapshots go
        fs::remove_dir_all(dir.join("Sub")).unwrap();
        let snaps = app.snap_dir(rel).unwrap();
        let _ = fs::remove_dir_all(&snaps);
        fs::create_dir_all(snaps.parent().unwrap()).unwrap();
        fs::write(&snaps, "in the way").unwrap();
        app.manage = true;

        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut run = |app: &mut App, events: Vec<egui::Event>, close: bool| {
            let mut input = egui::RawInput { focused: true, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))), events, ..Default::default() };
            if close {
                input.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
            }
            let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
            out.textures_delta.clear();
            out.viewport_output.values().flat_map(|v| v.commands.clone()).collect::<Vec<_>>()
        };
        let cmds = run(&mut app, vec![], true);
        assert!(cmds.contains(&egui::ViewportCommand::CancelClose));
        assert!(app.quit_ask && app.manage);
        run(&mut app, vec![], false);
        let area = |id: &str| ctx.memory(|m| m.area_rect(Id::new(id)));
        assert!(area("error").is_some(), "the reason is not shown");
        let quit = area("quit").expect("the question is not shown");

        // both choices can be used: click along the row of buttons, from the left
        let click = |app: &mut App, run: &mut dyn FnMut(&mut App, Vec<egui::Event>, bool) -> Vec<egui::ViewportCommand>, pos: Pos2| {
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            run(app, vec![egui::Event::PointerMoved(pos)], false);
            run(app, vec![button(true)], false);
            run(app, vec![button(false)], false)
        };
        let row: Vec<Pos2> = (0..40).map(|i| Pos2::new(quit.left() + 8.0 + i as f32 * 8.0, quit.bottom() - 20.0)).collect();
        for pos in &row {
            click(&mut app, &mut run, *pos);
            if !app.quit_ask {
                break;
            }
        }
        assert!(!app.quit_ask && !app.quit_anyway, "“Stay” cannot be clicked");
        assert_eq!(app.note(rel).unwrap().text, "typed");
        run(&mut app, vec![], true);
        run(&mut app, vec![], false);
        let mut closing = false;
        for pos in row.iter().rev() {
            closing = click(&mut app, &mut run, *pos).contains(&egui::ViewportCommand::Close);
            if app.quit_anyway {
                break;
            }
        }
        assert!(app.quit_anyway && closing, "“Quit anyway” cannot be clicked");
        let _ = fs::remove_dir_all(app.recovery_dir().unwrap());
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 6: when the destination cannot be written, the source keeps its text.
    #[test]
    fn merge_keeps_the_source_when_the_target_fails() {
        let dir = std::env::temp_dir().join(format!("nv-merge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("A.md"), "a").unwrap();
        fs::write(dir.join("B.md"), "b").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.watch = None;
        app.open(PathBuf::from("A.md"), false);
        // B cannot be written: a folder took its place
        fs::remove_file(dir.join("B.md")).unwrap();
        fs::create_dir(dir.join("B.md")).unwrap();
        app.merge_into(PathBuf::from("B.md"));
        assert!(app.error.is_some());
        assert_eq!(fs::read_to_string(dir.join("A.md")).unwrap(), "a");
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
pub(crate) mod review_tests;
