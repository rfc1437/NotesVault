//! Changes made to the vault by other programs show up at once.
//!
//! A watcher thread (the `notify` crate: ReadDirectoryChangesW on Windows, FSEvents on macOS,
//! inotify on Linux) queues the paths that changed; `App::poll_watch` picks them up each frame,
//! lets a burst of events settle, and then reloads what changed. The app's own writes are told
//! apart by content: a file holding what we show, or what we just wrote, is nothing new.
//!
//! A note that is changed on disk while it has unsaved edits here, or right after we saved it,
//! is a conflict: a dialog asks whether to reload it (dropping the edits made here) or to
//! overwrite it (dropping the outside changes). A clean note is reloaded in place: the cursor,
//! selection and scroll position of its editor stay where they are.
use super::*;
use notify::Watcher as _;

/// Outside changes within this time of our own save are concurrent edits, not a plain update.
const JUST_SAVED: Duration = Duration::from_secs(2);
/// Wait for a burst of events (truncate + write, copy in chunks) to settle before reading.
const SETTLE: Duration = Duration::from_millis(300);

pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    /// absolute paths reported by the watcher thread
    queue: Arc<Mutex<Vec<PathBuf>>>,
    /// vault-relative paths waiting for their burst of events to settle
    pending: HashMap<PathBuf, Instant>,
}

impl Watch {
    /// Watch the vault folder recursively; `None` when the system refuses.
    pub fn new(root: &Path) -> Option<Self> {
        let queue: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let q = queue.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            if matches!(ev.kind, notify::EventKind::Access(_)) {
                return;
            }
            q.lock().unwrap().extend(ev.paths);
            sys::wake();
        })
        .ok()?;
        watcher.watch(root, notify::RecursiveMode::Recursive).ok()?;
        Some(Watch { _watcher: watcher, queue, pending: HashMap::new() })
    }
}

fn hidden(rel: &Path) -> bool {
    rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
}

impl App {
    /// Write a file of the vault, remembering the text so the watcher knows the change was ours.
    pub(crate) fn write_vault(&mut self, rel: &Path, text: &str) {
        let Some(v) = &self.vault else { return };
        let _ = fs::write(v.join(rel), text);
        if let Some(k) = self.known.get_mut(rel) {
            *k = text.to_string();
        }
        self.written.insert(rel.to_path_buf(), (text.to_string(), Instant::now()));
    }

    /// Act on the change notifications the system delivered (once a burst has settled).
    /// The watcher thread wakes the window for each one; nothing here scans the disk.
    pub(crate) fn take_fs_events(&mut self, ctx: &egui::Context) {
        let (Some(w), Some(v)) = (&mut self.watch, self.vault.clone()) else { return };
        let now = Instant::now();
        for p in std::mem::take(&mut *w.queue.lock().unwrap()) {
            if let Ok(rel) = p.strip_prefix(&v) {
                if !rel.as_os_str().is_empty() && !hidden(rel) {
                    w.pending.insert(rel.to_path_buf(), now);
                }
            }
        }
        if w.pending.is_empty() {
            return;
        }
        let due: Vec<PathBuf> = w.pending.iter().filter(|(_, t)| t.elapsed() >= SETTLE).map(|(p, _)| p.clone()).collect();
        for p in &due {
            w.pending.remove(p);
        }
        if !w.pending.is_empty() {
            ctx.request_repaint_after(SETTLE);
        }
        let mut rescan = false;
        for rel in due {
            rescan |= self.outside_change(&rel, ctx);
        }
        if rescan {
            self.flush();
            self.rescan();
        }
    }

    /// A path changed on disk. Returns true when the file list must be read again
    /// (something appeared, vanished or was renamed).
    fn outside_change(&mut self, rel: &Path, ctx: &egui::Context) -> bool {
        let Some(v) = self.vault.clone() else { return false };
        let abs = v.join(rel);
        let known = self.note(rel).is_some() || self.files.iter().any(|f| f == rel) || self.folders.iter().any(|f| f == rel);
        if abs.is_dir() {
            return !known;
        }
        if !abs.is_file() {
            return known;
        }
        if !known {
            return true;
        }
        let s = rel_str(rel).to_lowercase();
        if s.ends_with(".md") {
            let Ok(text) = fs::read_to_string(&abs) else { return false };
            let Some(n) = self.note(rel) else { return true };
            if n.text == text || self.written.get(rel).is_some_and(|(w, _)| *w == text) {
                return false; // our own write, or only the metadata changed
            }
            let editing_here = self.dirty.as_ref().is_some_and(|(d, _)| d == rel) || self.written.get(rel).is_some_and(|(_, t)| t.elapsed() < JUST_SAVED);
            if editing_here {
                self.conflict = Some(rel.to_path_buf());
            } else {
                self.reload_note(rel, text);
            }
        } else if s.ends_with(".canvas") || s.ends_with(".base") {
            // only open ones are held in memory
            if !self.known.contains_key(rel) {
                return false;
            }
            let Ok(text) = fs::read_to_string(&abs) else { return false };
            if self.known.get(rel) == Some(&text) || self.written.get(rel).is_some_and(|(w, _)| *w == text) {
                return false;
            }
            if self.canvases.get(rel).is_some_and(|c| c.dirty) {
                self.conflict = Some(rel.to_path_buf());
            } else {
                self.reload_file(rel, text);
            }
        } else {
            // a picture or other attachment: show the new one next time
            ctx.forget_image(&format!("file://{}", abs.display()));
            ctx.request_repaint();
        }
        false
    }

    /// Take the new text of a note, keeping the editor as it is. The block being edited in
    /// Live Preview follows its text when that moved.
    pub(crate) fn reload_note(&mut self, rel: &Path, text: String) {
        if let Some((r, s, c)) = self.live_edit.clone() {
            if r == rel {
                let new: Vec<&str> = text.split('\n').collect();
                let block: Vec<&str> = self.edit_buf.split('\n').collect();
                let at = if new.get(s..s + c) == Some(&block[..]) { Some(s) } else { (0..new.len()).find(|&i| new.get(i..i + c) == Some(&block[..])) };
                match at {
                    Some(i) => self.live_edit = Some((r, i, c)),
                    None if s < new.len() => self.edit_buf = new[s..(s + c).min(new.len())].join("\n"),
                    None => self.live_edit = None,
                }
            }
        }
        if let Some(n) = self.note_mut(rel) {
            n.text = text;
            n.reparse();
        }
        self.data_gen += 1;
        if self.dirty.as_ref().is_some_and(|(d, _)| d == rel) {
            self.dirty = None;
        }
    }

    /// Take the new text of an open canvas or base, keeping its view (pan, zoom, selection).
    fn reload_file(&mut self, rel: &Path, text: String) {
        if let Some(view) = self.canvases.get_mut(rel) {
            if let Ok(doc) = serde_json::from_str(&text) {
                view.doc = doc;
                view.dirty = false;
            }
        }
        if let Some((b, _)) = self.bases.get_mut(rel) {
            *b = bases::Base::parse(&text);
        }
        self.known.insert(rel.to_path_buf(), text);
    }

    /// Write what is shown here over the version on disk.
    fn keep_mine(&mut self, rel: &Path) {
        if let Some(t) = self.note(rel).map(|n| n.text.clone()) {
            self.dirty = None;
            self.write_vault(rel, &t);
            self.snapshot(rel, &t);
        } else if let Some(s) = self.canvases.get_mut(rel).and_then(|v| {
            v.dirty = false;
            serde_json::to_string_pretty(&v.doc).ok()
        }) {
            self.write_vault(rel, &s);
        }
    }

    /// Take the version on disk, dropping the changes made here.
    fn take_disk(&mut self, rel: &Path) {
        let Some(v) = self.vault.clone() else { return };
        let Ok(text) = fs::read_to_string(v.join(rel)) else { return };
        if self.note(rel).is_some() {
            self.reload_note(rel, text);
        } else {
            self.reload_file(rel, text);
        }
    }

    /// The dialog for a file changed on disk and in the app at the same time.
    pub(crate) fn conflict_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let Some(rel) = self.conflict.clone() else { return };
        let tr = crate::i18n::tr;
        let mut choice = None;
        egui::Modal::new(Id::new("conflict")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(bold(RichText::new(tr("File changed on disk")).size(17.0)));
            ui.add_space(8.0);
            ui.label(tr("“{}” was changed by another program while it was being edited here.").replace("{}", &rel_str(&rel)));
            ui.add_space(6.0);
            ui.label(RichText::new(tr("Reload takes the version on disk and drops the changes made here. Overwrite keeps the version shown here and drops the outside changes.")).color(p.muted));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(tr("Reload")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                    choice = Some(true);
                }
                if ui.button(tr("Overwrite")).clicked() {
                    choice = Some(false);
                }
            });
        });
        // Esc keeps the dialog open: without a choice the next autosave would decide
        if let Some(reload) = choice {
            self.conflict = None;
            if reload {
                self.take_disk(&rel);
            } else {
                self.keep_mine(&rel);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The system watcher itself: a write inside a subfolder reaches the queue.
    #[test]
    fn system_reports_changes() {
        let dir = std::env::temp_dir().join(format!("nv-watch-sys-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Sub")).unwrap();
        let w = Watch::new(&dir).expect("watcher");
        std::thread::sleep(Duration::from_millis(200)); // the watch is being set up
        fs::write(dir.join("Sub/B.md"), "hello").unwrap();
        let start = Instant::now();
        let seen = loop {
            let q = w.queue.lock().unwrap();
            if q.iter().any(|p| p.ends_with("B.md")) {
                break true;
            }
            drop(q);
            if start.elapsed() > Duration::from_secs(5) {
                break false;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let _ = fs::remove_dir_all(&dir);
        assert!(seen, "the system did not report the write");
    }

    fn vault(name: &str) -> (PathBuf, App) {
        let dir = std::env::temp_dir().join(format!("nv-watch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("A.md"), "one\ntwo\nthree").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.watch = None; // the tests feed changes by hand
        (dir, app)
    }

    #[test]
    fn own_write_is_ignored() {
        let (dir, mut app) = vault("own");
        app.set_text(Path::new("A.md"), "one\ntwo\nthree\nfour".into());
        app.flush();
        let ctx = egui::Context::default();
        assert!(!app.outside_change(Path::new("A.md"), &ctx));
        assert!(app.conflict.is_none());
        assert_eq!(app.note(Path::new("A.md")).unwrap().text, "one\ntwo\nthree\nfour");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn clean_note_is_reloaded_and_edit_block_follows() {
        let (dir, mut app) = vault("reload");
        app.written.clear();
        // editing the second line in Live Preview, nothing unsaved
        app.live_edit = Some((PathBuf::from("A.md"), 1, 1));
        app.edit_buf = "two".into();
        fs::write(dir.join("A.md"), "zero\none\ntwo\nthree").unwrap();
        let ctx = egui::Context::default();
        assert!(!app.outside_change(Path::new("A.md"), &ctx));
        assert!(app.conflict.is_none());
        assert_eq!(app.note(Path::new("A.md")).unwrap().text, "zero\none\ntwo\nthree");
        assert_eq!(app.live_edit, Some((PathBuf::from("A.md"), 2, 1)));
        assert_eq!(app.edit_buf, "two");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unsaved_edit_is_a_conflict() {
        let (dir, mut app) = vault("conflict");
        app.written.clear();
        app.set_text(Path::new("A.md"), "one\ntwo\nthree\nmine".into());
        fs::write(dir.join("A.md"), "one\ntwo\nthree\ntheirs").unwrap();
        let ctx = egui::Context::default();
        assert!(!app.outside_change(Path::new("A.md"), &ctx));
        assert_eq!(app.conflict.as_deref(), Some(Path::new("A.md")));
        // overwrite: ours lands on disk
        app.keep_mine(Path::new("A.md"));
        assert_eq!(fs::read_to_string(dir.join("A.md")).unwrap(), "one\ntwo\nthree\nmine");
        assert!(app.dirty.is_none());
        // and the other way round
        fs::write(dir.join("A.md"), "theirs again").unwrap();
        app.set_text(Path::new("A.md"), "mine again".into());
        app.take_disk(Path::new("A.md"));
        assert_eq!(app.note(Path::new("A.md")).unwrap().text, "theirs again");
        assert!(app.dirty.is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn just_saved_then_changed_outside_is_a_conflict() {
        let (dir, mut app) = vault("race");
        app.set_text(Path::new("A.md"), "saved here".into());
        app.flush();
        fs::write(dir.join("A.md"), "saved elsewhere").unwrap();
        let ctx = egui::Context::default();
        app.outside_change(Path::new("A.md"), &ctx);
        assert_eq!(app.conflict.as_deref(), Some(Path::new("A.md")));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn new_and_removed_files_need_a_rescan() {
        let (dir, mut app) = vault("scan");
        let ctx = egui::Context::default();
        fs::write(dir.join("B.md"), "new").unwrap();
        assert!(app.outside_change(Path::new("B.md"), &ctx));
        app.rescan();
        assert!(app.note(Path::new("B.md")).is_some());
        fs::remove_file(dir.join("B.md")).unwrap();
        assert!(app.outside_change(Path::new("B.md"), &ctx));
        assert!(!app.outside_change(Path::new("C.tmp"), &ctx));
        let _ = fs::remove_dir_all(dir);
    }
}
