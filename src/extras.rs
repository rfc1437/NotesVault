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

pub use notes_core::md::slides_of;
pub(crate) use notes_core::paths::inside;
use notes_core::paths::shown;
#[cfg(all(test, windows))]
pub(crate) use notes_core::paths::{native_bytes_path, native_path_bytes};
pub(crate) use notes_core::snapshots::SnapEntry;
use notes_core::snapshots::{fmt_ts, read_snap, snap_key, snap_labels, snaps_in, snapshot_meta};
// (the tests that use these are Unix ones)
#[cfg(all(test, unix))]
use notes_core::snapshots::{snap_name, snap_rel};

/// "a c s m C" modifier bits as text, and back.
fn mods_str(m: Modifiers) -> String {
    [m.alt, m.ctrl, m.shift, m.mac_cmd, m.command]
        .iter()
        .map(|b| if *b { '1' } else { '0' })
        .collect()
}
fn mods_from(s: &str) -> Modifiers {
    let b: Vec<bool> = s.chars().map(|c| c == '1').collect();
    let g = |i: usize| b.get(i).copied().unwrap_or(false);
    Modifiers {
        alt: g(0),
        ctrl: g(1),
        shift: g(2),
        mac_cmd: g(3),
        command: g(4),
    }
}

pub fn hotkeys_to_text(h: &[(String, Modifiers, Key)]) -> String {
    h.iter()
        .map(|(n, m, k)| format!("{n}\t{}\t{}", mods_str(*m), k.name()))
        .collect::<Vec<_>>()
        .join("\n")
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

/// What a frame showed of a snapshot in the file recovery (`App::recovery_ui`): the entry of
/// the list it stands under (`SnapEntry::id`), the file of the snapshot, where it would be
/// restored to (none chosen yet, for an entry of an earlier version) and its text as it was
/// drawn. A restore is of all four together: another one of them is another question.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SeenSnap {
    pub(crate) entry: String,
    pub(crate) snap: PathBuf,
    pub(crate) dest: Option<PathBuf>,
    pub(crate) text: String,
}

impl App {
    // ---------- find & replace ----------

    /// The find bar above a note: highlight, step through and replace matches.
    pub(crate) fn find_bar(&mut self, ui: &mut egui::Ui, rel: &Path, mode: Mode, p: &Pal) {
        let Some(mut fb) = self.find.take() else {
            return;
        };
        let text = self
            .core
            .vault
            .note(rel)
            .map(|n| n.text.clone())
            .unwrap_or_default();
        let ranges = md::find_ranges(&text, &fb.q.to_lowercase());
        let mut close = false;
        let mut go: Option<isize> = None;
        let mut new_text: Option<String> = None;
        egui::Frame::new()
            .fill(p.side)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let fw = (ui.available_width() - 250.0).clamp(100.0, 260.0);
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut fb.q)
                            .hint_text(crate::i18n::tr("Find…"))
                            .desired_width(fw),
                    );
                    if fb.focus {
                        r.request_focus();
                        fb.focus = false;
                    }
                    if r.changed() {
                        fb.cur = 0;
                        go = Some(0);
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        go = Some(if ui.input(|i| i.modifiers.shift) {
                            -1
                        } else {
                            1
                        });
                        r.request_focus();
                    }
                    if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        close = true;
                    }
                    let info = if fb.q.is_empty() {
                        String::new()
                    } else if ranges.is_empty() {
                        "No results".into()
                    } else {
                        format!("{} of {}", fb.cur.min(ranges.len() - 1) + 1, ranges.len())
                    };
                    ui.label(RichText::new(info).size(12.5).color(p.muted));
                    if icon_btn(
                        ui,
                        "up",
                        crate::i18n::tr("Previous match (⇧Enter)"),
                        false,
                        p,
                    ) {
                        go = Some(-1);
                    }
                    if icon_btn(ui, "down", crate::i18n::tr("Next match (Enter)"), false, p) {
                        go = Some(1);
                    }
                    if ui
                        .selectable_label(fb.replace, crate::i18n::tr("Replace"))
                        .clicked()
                    {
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
                        ui.add(
                            egui::TextEdit::singleline(&mut fb.repl)
                                .hint_text(crate::i18n::tr("Replace with…"))
                                .desired_width(fw),
                        );
                        if ui
                            .add_enabled(
                                !ranges.is_empty(),
                                egui::Button::new(crate::i18n::tr("Replace")),
                            )
                            .clicked()
                        {
                            let at = fb.cur.min(ranges.len() - 1);
                            new_text = Some(md::find_replace(&text, &ranges[at..=at], &fb.repl));
                            go = Some(0);
                        }
                        if ui
                            .add_enabled(
                                !ranges.is_empty(),
                                egui::Button::new(crate::i18n::tr("Replace all")),
                            )
                            .clicked()
                        {
                            new_text = Some(md::find_replace(&text, &ranges, &fb.repl));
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
            fb.cur = md::find_step(fb.cur, ranges.len(), step);
            let (a, b) = ranges[fb.cur];
            self.scroll_to = Some(text[..a].matches('\n').count());
            if mode == Mode::Source {
                // select the match in the editor
                let id = self.editor_id(ui.ctx(), "src", rel);
                let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                let (ca, cb) = (text[..a].chars().count(), text[..b].chars().count());
                // (the view goes to the match, not to its line's first row)
                self.ac.jump = Some(ca);
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(ca),
                    egui::text::CCursor::new(cb),
                )));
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
            egui::Window::new(crate::i18n::tr("Developer Tools"))
                .open(&mut open)
                .default_size([520.0, 600.0])
                .vscroll(true)
                .show(ctx, |ui| {
                    ui.collapsing("Memory", |ui| ctx.memory_ui(ui));
                    ui.collapsing("Inspection", |ui| ctx.inspection_ui(ui));
                    ui.collapsing("Style", |ui| ctx.style_ui(ui, ctx.theme()));
                });
            self.devtools = open;
        }
        if self.release_notes {
            let m = egui::Modal::new(Id::unique("release_notes")).show(ctx, |ui| {
                ui.set_width(480.0);
                ui.label(bold(
                    RichText::new(crate::i18n::tr("Release Notes")).size(18.0),
                ));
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
                self.core
                    .vault
                    .root
                    .as_ref()
                    .map(|v| v.display().to_string())
                    .unwrap_or_default(),
                self.core.vault.notes().len(),
                self.core.vault.files.len(),
                self.core.vault.folders.len(),
                self.panes.len(),
                self.popouts.len() + 1,
                crate::i18n::LANGUAGES[crate::i18n::lang()],
                md::THEMES[self.theme],
                if self.dark { "dark" } else { "light" },
            );
            let m = egui::Modal::new(Id::unique("debug_info")).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(bold(
                    RichText::new(crate::i18n::tr("Debug info")).size(18.0),
                ));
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
        let Some((rel, mut k)) = self.slides.clone() else {
            return;
        };
        let text = self
            .core
            .vault
            .note(&rel)
            .map(|n| n.text.clone())
            .unwrap_or_default();
        let slides = slides_of(&text);
        let mut close = false;
        ctx.input(|i| {
            if i.key_pressed(Key::ArrowRight)
                || i.key_pressed(Key::Space)
                || i.key_pressed(Key::PageDown)
                || i.key_pressed(Key::ArrowDown)
            {
                k += 1;
            }
            if i.key_pressed(Key::ArrowLeft)
                || i.key_pressed(Key::PageUp)
                || i.key_pressed(Key::ArrowUp)
            {
                k = k.saturating_sub(1);
            }
            if i.key_pressed(Key::Escape) {
                close = true;
            }
        });
        k = k.min(slides.len() - 1);
        let screen = ctx.content_rect();
        let vault = self
            .core
            .vault
            .folder()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        egui::Area::new(Id::unique("slides"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(rect, 0.0, p.bg);
                let inner = rect.shrink2(Vec2::new(rect.width() * 0.1, rect.height() * 0.09));
                let mut cui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::top_down(Align::Min)),
                );
                cui.set_clip_rect(rect);
                let ls: Vec<&str> = slides[k].split('\n').collect();
                let resolve = |t: &str| self.core.vault.resolve(t);
                let size = (inner.height() / 18.0).clamp(18.0, 40.0);
                let rx = Rx {
                    lines: &ls,
                    ..Rx::new(p, size, &vault, &resolve, &self.core.vault)
                };
                md::render(&mut cui, &ls, 1, &rx, &mut vec![]);
                ui.painter().text(
                    rect.right_bottom() - Vec2::new(24.0, 20.0),
                    Align2::RIGHT_BOTTOM,
                    format!("{} / {}", k + 1, slides.len()),
                    FontId::proportional(14.0),
                    p.muted,
                );
                let xr = Rect::from_min_size(
                    rect.right_top() + Vec2::new(-44.0, 16.0),
                    Vec2::splat(28.0),
                );
                let x = ui.interact(xr, Id::unique("slides-x"), Sense::click());
                icons::draw(
                    ui.painter(),
                    xr.shrink(6.0),
                    "close",
                    if x.hovered() { p.text } else { p.muted },
                );
                if x.on_hover_text(crate::i18n::tr("End presentation (Esc)"))
                    .clicked()
                {
                    close = true;
                } else if resp.clicked() {
                    k = (k + 1).min(slides.len() - 1);
                }
            });
        self.slides = if close { None } else { Some((rel, k)) };
    }

    // ---------- file recovery ----------

    /// Put a snapshot back in place of the note (`Vault::restore_snapshot`).
    pub(crate) fn restore_snapshot(&mut self, rel: &Path, text: &str) {
        self.run(|v, d| v.restore_snapshot(rel, text, d));
    }

    /// What the snapshot picker lists (`Vault::snapshot_files`). (Listed anew at most once a
    /// second, and when a snapshot was kept: the page that shows it is drawn on every frame.)
    pub(crate) fn snapshot_files(&self) -> Vec<SnapEntry> {
        if self.snaps_seen.replace(self.core.vault.snaps_made()) != self.core.vault.snaps_made() {
            *self.snap_list.borrow_mut() = None;
            *self.snap_shown.borrow_mut() = None;
        }
        if let Some((at, files)) = &*self.snap_list.borrow()
            && at.elapsed() < Duration::from_secs(1)
        {
            return files.clone();
        }
        let files = self.core.vault.snapshot_files();
        *self.snap_list.borrow_mut() = Some((Instant::now(), files.clone()));
        files
    }

    /// Settings page: pick a file, a snapshot, look at it and restore it.
    ///
    /// A snapshot is chosen as the file it is (`recovery_sel` holds its path), not as its
    /// second: one note can have two snapshots of one second, in two histories of the vault
    /// (`Vault::recovery_dirs`), and each has a line of its own in the list
    /// (`snap_labels`) that shows and restores its own text.
    ///
    /// Restored is only what the user was shown: the very text a frame before this one drew
    /// of this snapshot, under this entry, for this destination (`SeenSnap`). A click of the
    /// mouse must have begun on that as well (`recovery_armed`): between the button going
    /// down and coming up the file can be replaced, and the frame the click ends in would
    /// draw the new text and restore it at once, unseen. And the file is read again when the
    /// click or the key is taken, whatever its time and length say (the text shown is kept
    /// by those: `snap_shown`): where it holds another text by then, is gone or cannot be
    /// read, nothing is written, the destination stays as it is, and the snapshot is read
    /// and shown anew, to be looked at before it is asked for again.
    pub(crate) fn recovery_ui(&mut self, ui: &mut egui::Ui, p: &Pal) {
        // What the frame before this one showed. (A frame can be laid out more than once:
        // only the last time is seen, so what an earlier pass of this frame drew is dropped.)
        let frame = ui.ctx().cumulative_frame_nr();
        match self.recovery_drawn.take() {
            Some(drawn) if drawn.0 < frame => self.recovery_seen = Some(drawn),
            _ => {}
        }
        let seen = self
            .recovery_seen
            .clone()
            .filter(|(at, _)| at + 1 == frame)
            .map(|(_, seen)| seen);
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Snapshot interval (minutes)"));
            ui.add(egui::DragValue::new(&mut self.core.vault.config.snap_minutes).range(1..=120));
            ui.add_space(16.0);
            ui.label(crate::i18n::tr("Keep for (days)"));
            ui.add(egui::DragValue::new(&mut self.core.vault.config.snap_days).range(1..=365));
        });
        ui.add_space(8.0);
        let files = self.snapshot_files();
        if files.is_empty() {
            ui.label(
                RichText::new(crate::i18n::tr(
                    "No snapshots yet. They are taken while you edit notes.",
                ))
                .color(p.muted),
            );
            return;
        }
        let (mut file, mut snap) = self.recovery_sel.clone().unwrap_or_default();
        // the note that is open, else the first one; also when the chosen one is gone
        if !files.iter().any(|f| f.id == file) {
            let open = self
                .current()
                .map(|c| snap_key(&c).0)
                .filter(|c| files.iter().any(|f| f.id == *c));
            (file, snap) = (open.unwrap_or_else(|| files[0].id.clone()), None);
        }
        let label = |id: &str| {
            files
                .iter()
                .find(|f| f.id == id)
                .map(|f| f.label.clone())
                .unwrap_or_default()
        };
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("File"));
            egui::ComboBox::from_id_salt("recfile")
                .width(300.0)
                .selected_text(label(&file))
                .show_ui(ui, |ui| {
                    for f in &files {
                        if ui.selectable_label(f.id == file, &f.label).clicked() {
                            file = f.id.clone();
                            snap = None;
                        }
                    }
                });
        });
        let Some(entry) = files.iter().find(|f| f.id == file).cloned() else {
            return;
        };
        // (this page is drawn on every frame: the folder is listed at most once a second, and
        // the snapshot that is shown is read again only when its file has changed)
        let snaps = match &*self.snap_shown.borrow() {
            Some((of, at, snaps, _)) if *of == file && at.elapsed() < Duration::from_secs(1) => {
                Some(snaps.clone())
            }
            _ => None,
        };
        let snaps = snaps.unwrap_or_else(|| {
            let snaps: Vec<(i64, PathBuf)> = snaps_in(&entry.dirs)
                .into_iter()
                .map(|s| (s.ts, s.path))
                .collect();
            let read = self
                .snap_shown
                .borrow_mut()
                .take()
                .and_then(|(_, _, _, read)| read);
            *self.snap_shown.borrow_mut() =
                Some((file.clone(), Instant::now(), snaps.clone(), read));
            snaps
        });
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            egui::ScrollArea::vertical().id_salt("snaps").max_height(250.0).max_width(170.0).show(ui, |ui| {
                // (one under the other: the scroll area stands in a row, and would lay its
                // entries out as that row does, side by side and over each other)
                ui.vertical(|ui| {
                    ui.set_width(160.0);
                    let labels = snap_labels(&snaps.iter().map(|(ts, _)| *ts).collect::<Vec<_>>());
                    for ((_, path), label) in snaps.iter().zip(labels) {
                        if ui.selectable_label(snap.as_ref() == Some(path), label).clicked() {
                            snap = Some(path.clone());
                        }
                    }
                });
            });
            ui.vertical(|ui| {
                let Some((ts, path)) = snaps.iter().find(|(_, path)| Some(path) == snap.as_ref()) else {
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
                // what this frame shows, and whether the one before showed the same
                let this = SeenSnap { entry: entry.id.clone(), snap: path.clone(), dest: dest.clone(), text: t.clone() };
                let shown = seen.as_ref() == Some(&this);
                // (why not, where not: another text of it was shown before, or when the click
                // began; else nothing of it was shown yet, or not for this destination)
                let other_text = |was: &Option<SeenSnap>| was.as_ref().is_some_and(|s| s.snap == this.snap && s.text != this.text);
                let unshown = if other_text(&seen) || other_text(&self.recovery_armed) {
                    "The snapshot of {} changed since it was shown, so nothing was changed. Look at it again, then restore it."
                } else {
                    "The snapshot of {} is not shown yet, so nothing was changed. Look at it, then restore it."
                };
                let (pressed, released) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_released()));
                if pressed {
                    self.recovery_armed = shown.then(|| this.clone());
                }
                // (a key has no beginning: it is taken of what the frame before showed)
                let answers = shown && (!released || self.recovery_armed.as_ref() == Some(&this));
                self.recovery_drawn = Some((frame, this));
                ui.horizontal(|ui| {
                    if ui.add_enabled(dest.is_some(), egui::Button::new(crate::i18n::tr("Restore"))).clicked()
                        && let Some(dest) = &dest {
                            let told = |text: &str| crate::i18n::tr(text).replace("{}", &fmt_ts(*ts));
                            // read again now: the file itself says what it holds, not its time and length
                            let unseen = match read_snap(path) {
                                _ if !answers => Some(told(unshown)),
                                Ok(now) if now == t => None,
                                Ok(_) => Some(told("The snapshot of {} changed since it was shown, so nothing was changed. Look at it again, then restore it.")),
                                Err(e) => Some(format!("{} ({e})", told("“{}” could not be read, so nothing was changed."))),
                            };
                            match unseen {
                                None => self.restore_snapshot(dest, &t),
                                Some(why) => {
                                    // shown anew as the file is now, and nothing of it counts as seen yet
                                    if let Some(shown) = self.snap_shown.borrow_mut().as_mut() {
                                        shown.3 = None;
                                    }
                                    (self.recovery_drawn, self.recovery_seen, self.recovery_armed) = (None, None, None);
                                    self.error = Some((why, None));
                                }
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
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if got.is_none() => {
                        got = Some((*key, *modifiers));
                        false
                    }
                    _ => true,
                });
                got
            });
            if let Some((k, m)) = got {
                if k != Key::Escape {
                    self.hotkeys
                        .retain(|(n, hm, hk)| *n != name && !(*hm == m && *hk == k));
                    self.hotkeys.push((name, m, k));
                }
                self.recording = None;
            }
            return;
        }
        for (name, m, k) in self.hotkeys.clone() {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)))
                && let Some(c) = commands().into_iter().find(|c| c.0 == name)
            {
                acts.push(c.2);
            }
        }
    }

    pub(crate) fn hotkeys_ui(&mut self, ui: &mut egui::Ui, p: &Pal) {
        ui.add(
            egui::TextEdit::singleline(&mut self.hotkey_filter)
                .hint_text(crate::i18n::tr("Filter commands…"))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(6.0);
        let q = self.hotkey_filter.clone();
        // (down to the bottom of the settings, whatever their height is)
        egui::ScrollArea::vertical()
            .id_salt("hotkeys")
            .max_height(ui.available_height())
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width() - crate::SETTINGS_GUTTER);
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
                                ui.label(
                                    RichText::new(crate::i18n::tr(
                                        "Press a key combination… (Esc cancels)",
                                    ))
                                    .color(p.accent),
                                );
                            } else {
                                if custom.is_some()
                                    && icon_btn(
                                        ui,
                                        "close",
                                        crate::i18n::tr("Remove hotkey"),
                                        false,
                                        p,
                                    )
                                {
                                    self.hotkeys.retain(|(n, _, _)| n != name);
                                }
                                if icon_btn(ui, "plus", crate::i18n::tr("Set hotkey"), false, p) {
                                    self.recording = Some(name.to_string());
                                }
                                let shown = match &custom {
                                    Some((_, m, k)) => {
                                        ui.ctx().format_shortcut(&KeyboardShortcut::new(*m, *k))
                                    }
                                    None if default.is_empty() => "Blank".into(),
                                    None => default,
                                };
                                egui::Frame::new()
                                    .fill(p.hover)
                                    .corner_radius(6.0)
                                    .inner_margin(egui::Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(shown).size(12.5).color(
                                            if custom.is_some() { p.text } else { p.muted },
                                        ));
                                    });
                            }
                        });
                    });
                }
            });
    }

    // ---------- note composer ----------

    /// Append the current note to `target`, point links at the target and trash the current
    /// note (`Vault::merge_into`).
    #[cfg(test)]
    pub(crate) fn merge_into(&mut self, target: PathBuf) {
        self.run_cmd(Command::MergeInto(target));
    }

    /// Move the selected text of the open editor into a new note and link to it (`Command::Extract`).
    pub(crate) fn extract_selection(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.current() else { return };
        if self.core.vault.note(&rel).is_none() {
            return;
        }
        let Some(range) = self.selected_range(ctx) else {
            return;
        };
        self.run_cmd(Command::Extract { rel, range });
    }

    // ---------- random / unique notes ----------

    /// A note named by the current time (`Command::UniqueNote`).
    #[cfg(test)]
    pub(crate) fn unique_note(&mut self) {
        self.run_cmd(Command::UniqueNote);
    }

    // ---------- workspaces ----------

    /// The current layout: sidebars and open tabs (`Command::SaveLayout`).
    pub(crate) fn save_workspace(&mut self, name: &str) {
        self.run_cmd(Command::SaveLayout {
            name: name.to_string(),
            left: self.left,
            right: self.right,
        });
    }

    /// A saved layout (`Core::load_layout`): its tabs, and the sidebars it shows.
    pub(crate) fn load_workspace(&mut self, name: &str) {
        if let Some((l, r)) = self.core_call(|c, d| c.load_layout(name, d), None) {
            (self.left, self.right) = (l, r);
        }
    }

    // ---------- moving files ----------

    /// Move a file or folder into another folder (drag and drop in the file tree).
    #[cfg(test)]
    pub(crate) fn move_path(&mut self, from: PathBuf, to_folder: PathBuf) {
        self.run_cmd(Command::Move { from, to_folder });
    }

    /// Rename or move a file or folder (`Vault::relocate`).
    #[cfg(test)]
    pub(crate) fn relocate(&mut self, from: &Path, dest: &Path) {
        self.run(|v, d| v.relocate(from, dest, d));
    }

    /// The frames after a rename or move (`Core::tick`), until the links it rewrote are on
    /// disk (`Vault::save_relinks`, a few a frame).
    #[cfg(test)]
    pub(crate) fn relinks_written(&mut self) {
        for _ in 0..1000 {
            if self.core.vault.relinks_waiting() == 0 {
                return;
            }
            self.core_call(|c, d| ((), c.tick(std::time::Instant::now(), d)), None);
        }
        panic!("the links a rename rewrote are never written");
    }

    /// Save, and keep a copy of what cannot be saved (`Core::keep_pending`: the edits stay
    /// pending here, their conflicts open). False when an edit could
    /// be saved nowhere: the user is told, and the caller must not drop the notes.
    pub(crate) fn stash_draft(&mut self) -> bool {
        self.core_call(|c, d| c.keep_pending(d), None)
    }

    // ---------- notesvault:// links ----------

    /// Link that opens the file `rel` from anywhere (`vaults::uri_for`).
    pub(crate) fn uri_for(&self, rel: &Path) -> String {
        self.core.uri_for(rel)
    }

    /// `notesvault://open|new|search|daily?vault=…&file=…&path=…&name=…&content=…&query=…`
    pub(crate) fn handle_uri(&mut self, uri: &str, ctx: &egui::Context) {
        self.follow_uri(uri, None, ctx);
    }

    /// `chosen` is the vault picked for a link whose `vault=` name several vaults have.
    fn follow_uri(&mut self, uri: &str, chosen: Option<PathBuf>, ctx: &egui::Context) {
        use notes_core::vaults::{Link, LinkVault};
        let Some(link) = Link::parse(uri) else { return };
        // (a vault named as the app keeps it is the folder it was kept for: `Core::link_vault`)
        let (vault, file) = self.core.link_vault(&link, chosen);
        match vault {
            LinkVault::Open => {}
            LinkVault::Ask(same) => {
                // which vault it means is asked first, and nothing is opened, made or left before the answer
                self.link_choices.push((uri.to_string(), same));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                return;
            }
            LinkVault::Missing(named) => {
                self.error = Some((
                    crate::i18n::tr("The link leads to a vault that is not available: “{}”.")
                        .replace("{}", &named),
                    None,
                ));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                return;
            }
            LinkVault::Dir(dir) => {
                if !self.core.is_open(&dir) && !self.switch_vault(dir) {
                    return; // the open vault could not be left: nothing is opened in the wrong one
                }
            }
        }
        if self.core.vault.root.is_none() {
            self.error = Some((crate::i18n::tr("The link names no vault, and none is open. Open a vault, then follow the link again.").to_string(), None));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            return;
        }
        // what the link does is seen: the vault manager gives way to the vault
        self.manage = false;
        self.new_vault = None;
        let params = &link.params;
        match link.action.as_str() {
            "open" => {
                if let Some(exact) = params.get("exact") {
                    let (rel, fx) = self.with_docs(|v, d| v.find_exact(exact, d));
                    self.apply_effects(fx, None);
                    match rel {
                        Some(rel) => self.open(rel, false),
                        None => {
                            self.error = Some((
                                crate::i18n::tr(
                                    "The link leads to a file that is not in the vault: “{}”.",
                                )
                                .replace("{}", exact),
                                None,
                            ));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        }
                    }
                } else if let Some(f) = file {
                    let f = f.trim_end_matches(".md").to_string();
                    self.apply(Act::OpenLink(f), ctx);
                }
            }
            "new" => {
                let name = params
                    .get("name")
                    .or(file.as_ref())
                    .cloned()
                    .unwrap_or_else(|| "Untitled".into());
                let content = params.get("content").map_or("", |c| c.as_str());
                self.run(|v, d| v.new_named(&name, content, d));
            }
            "search" => self.apply(
                Act::Search(params.get("query").cloned().unwrap_or_default()),
                ctx,
            ),
            "daily" => self.apply(Act::Daily, ctx),
            _ => {}
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// The question which vault a link means, where several known vaults have the name it
    /// gives. Until one is picked the link does nothing; "Cancel" drops it.
    pub(crate) fn link_choice_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let Some((uri, dirs)) = self.link_choices.first().cloned() else {
            return;
        };
        let mut picked = None;
        egui::Area::new(Id::unique("linkchoice"))
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.side)
                    .stroke(Stroke::new(1.0, p.accent))
                    .corner_radius(8.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_max_width(520.0);
                        ui.label(crate::i18n::tr(
                            "Several vaults have the name this link gives. Which one is meant?",
                        ));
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
        assert_eq!(
            slides_of("---\na: 1\n---\n# One\n---\n# Two\n```\n---\n```").len(),
            2
        );
        let h = vec![(
            "Open graph view".to_string(),
            Modifiers::COMMAND | Modifiers::SHIFT,
            Key::G,
        )];
        let back = hotkeys_from_text(&hotkeys_to_text(&h));
        assert_eq!(back.len(), 1);
        assert!(back[0].1 == h[0].1 && back[0].2 == Key::G);
    }
    #[test]
    fn uri_and_move() {
        let dir = notes_core::test_hooks::TestDir::new("notesvault-uri-test");
        let _ = fs::create_dir_all(dir.join("Sub"));
        fs::write(dir.join("A.md"), "see [[Sub/B]]").unwrap();
        fs::write(dir.join("Sub/B.md"), "b").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        let ctx = egui::Context::default();
        app.handle_uri("notesvault://open?file=Sub%2FB", &ctx);
        assert_eq!(app.current(), Some(PathBuf::from("Sub/B.md")));
        assert!(
            app.uri_for(Path::new("Sub/B.md"))
                .ends_with("&file=Sub/B&exact=Sub/B.md")
        );
        app.move_path(PathBuf::from("Sub/B.md"), PathBuf::new());
        app.relinks_written();
        assert!(dir.join("B.md").is_file());
        assert_eq!(fs::read_to_string(dir.join("A.md")).unwrap(), "see [[B]]");
        assert_eq!(app.current(), Some(PathBuf::from("B.md")));
        app.move_path(PathBuf::from("B.md"), PathBuf::from("Sub"));
    }

    /// A link that names a vault that is not known or not there does nothing in the open
    /// vault and says so; one that names the open vault, or a folder that exists, still works.
    #[test]
    fn uri_for_another_vault_never_runs_in_the_open_one() {
        let base = notes_core::test_hooks::TestDir::named("notesvault-uri-vault-test");
        let (dir, other) = (base.join("Mine"), base.join("Other"));
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(dir.join("A.md"), "a").unwrap();
        fs::write(dir.join("B.md"), "b").unwrap();
        fs::write(other.join("O.md"), "o").unwrap();
        let mut app = App::new();
        app.core.vaults.clear();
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
            assert_eq!(app.core.vault.root.as_ref(), Some(&dir), "{uri}");
            assert_eq!(app.current(), Some(PathBuf::from("A.md")), "{uri}");
            assert!(
                !dir.join("Made.md").exists() && !dir.join("X.md").exists(),
                "{uri}"
            );
        }
        // a known vault whose folder is gone is not opened either
        app.core.vaults.push(base.join("Unplugged"));
        app.error = None;
        app.handle_uri("notesvault://open?vault=Unplugged&file=B", &ctx);
        assert!(app.error.is_some());
        assert_eq!(app.core.vault.root.as_ref(), Some(&dir));
        app.error = None;
        // the open vault by its name, as `uri_for` writes it, though it is in no list
        app.handle_uri(&app.uri_for(Path::new("B.md")), &ctx);
        assert_eq!(
            (app.current(), app.error.is_none()),
            (Some(PathBuf::from("B.md")), true)
        );
        // a path in a folder that exists opens that folder as the vault
        app.handle_uri(
            &format!(
                "notesvault://open?path={}",
                sys::pct_encode(&other.join("O.md").to_string_lossy())
            ),
            &ctx,
        );
        assert_eq!(
            (app.core.vault.root.as_ref(), app.current()),
            (Some(&other), Some(PathBuf::from("O.md")))
        );
        // and back by a path inside a known vault, and by its name
        app.handle_uri(
            &format!(
                "notesvault://open?path={}",
                sys::pct_encode(&dir.join("B.md").to_string_lossy())
            ),
            &ctx,
        );
        assert_eq!(
            (app.core.vault.root.as_ref(), app.current()),
            (Some(&dir), Some(PathBuf::from("B.md")))
        );
        app.handle_uri("notesvault://open?vault=other&file=O", &ctx);
        assert_eq!(
            (
                app.core.vault.root.as_ref(),
                app.current(),
                app.error.is_none()
            ),
            (Some(&other), Some(PathBuf::from("O.md")), true)
        );
    }

    /// FIXES 9: links written with a path follow a moved folder and a renamed nested note;
    /// a note of the same name elsewhere keeps its own links.
    #[test]
    fn links_follow_folders_and_nested_renames() {
        let dir = notes_core::test_hooks::TestDir::named("nv-relink");
        fs::create_dir_all(dir.join("Projects")).unwrap();
        fs::create_dir_all(dir.join("Other")).unwrap();
        fs::write(dir.join("Projects/Plan.md"), "plan").unwrap();
        fs::write(dir.join("Other/Plan.md"), "other").unwrap();
        fs::write(
            dir.join("A.md"),
            "[[Projects/Plan]] [[Projects/Plan#Goals|the plan]] ![[Other/Plan]] [[Plan]]",
        )
        .unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        *app.core.vault.watch_mut() = None;
        let a = |dir: &Path| fs::read_to_string(dir.join("A.md")).unwrap();
        // "[[Plan]]" meant Other/Plan, the first of that name; Archive/Plan would come before it
        app.relocate(Path::new("Projects"), Path::new("Archive"));
        app.relinks_written();
        assert_eq!(
            a(&dir),
            "[[Archive/Plan]] [[Archive/Plan#Goals|the plan]] ![[Other/Plan]] [[Other/Plan]]"
        );
        app.rename(PathBuf::from("Archive/Plan.md"), "Roadmap".into());
        app.relinks_written();
        assert_eq!(
            a(&dir),
            "[[Archive/Roadmap]] [[Archive/Roadmap#Goals|the plan]] ![[Other/Plan]] [[Other/Plan]]"
        );
        app.rename(PathBuf::from("Other/Plan.md"), "Roadmap".into());
        app.relinks_written();
        assert_eq!(
            a(&dir),
            "[[Archive/Roadmap]] [[Archive/Roadmap#Goals|the plan]] ![[Other/Roadmap]] [[Other/Roadmap]]"
        );
        for l in ["Archive/Roadmap", "Other/Roadmap"] {
            assert_eq!(
                app.core.vault.resolve(l),
                Some(PathBuf::from(format!("{l}.md")))
            );
        }
    }

    /// A bare embed keeps meaning the attachment it meant: when another one of that name
    /// would take the bare name after a move, the embed gets the path.
    #[test]
    fn bare_embed_follows_a_moved_attachment() {
        let dir = notes_core::test_hooks::TestDir::named("nv-attach");
        for d in ["A", "B", "Z"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["A/photo.png", "B/photo.png", "A/doc.pdf"] {
            fs::write(dir.join(f), f).unwrap();
        }
        fs::write(
            dir.join("N.md"),
            "![[photo.png]] ![[doc.pdf|the doc]] ![[B/photo.png]]",
        )
        .unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        *app.core.vault.watch_mut() = None;
        let n = |dir: &Path| fs::read_to_string(dir.join("N.md")).unwrap();
        assert_eq!(
            app.core.vault.resolve("photo.png"),
            Some(PathBuf::from("A/photo.png"))
        );
        app.move_path(PathBuf::from("A/photo.png"), PathBuf::from("Z"));
        app.move_path(PathBuf::from("A/doc.pdf"), PathBuf::from("Z"));
        assert_eq!(
            n(&dir),
            "![[Z/photo.png]] ![[doc.pdf|the doc]] ![[B/photo.png]]"
        );
        assert_eq!(
            app.core.vault.resolve("Z/photo.png"),
            Some(PathBuf::from("Z/photo.png"))
        );
        assert_eq!(
            app.core.vault.resolve("doc.pdf"),
            Some(PathBuf::from("Z/doc.pdf"))
        );
        // the other way round: a bare embed of a file that stays, when a moved one would take its name
        fs::write(dir.join("N.md"), "![[photo.png]]").unwrap();
        app.rescan();
        assert_eq!(
            app.core.vault.resolve("photo.png"),
            Some(PathBuf::from("B/photo.png"))
        );
        app.move_path(PathBuf::from("Z/photo.png"), PathBuf::from("A"));
        app.relinks_written();
        assert_eq!(n(&dir), "![[B/photo.png]]");
    }

    /// An edit that can be saved nowhere (not to its note, not as a draft, not with the
    /// snapshots) stays pending, and the vault stays open.
    #[test]
    fn draft_that_cannot_be_written_keeps_the_edit() {
        let dir = notes_core::test_hooks::TestDir::named("nv-nodraft");
        fs::create_dir_all(dir.join("Sub")).unwrap();
        fs::write(dir.join("Sub/N.md"), "n").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        *app.core.vault.watch_mut() = None;
        let rel = Path::new("Sub/N.md");
        app.set_text(rel, "typed".into());
        // the folder is gone, and a file sits where the snapshots would go
        fs::remove_dir_all(dir.join("Sub")).unwrap();
        let snaps = app.core.vault.snap_dir(rel).unwrap();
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
        assert_eq!(app.core.vault.root.as_deref(), Some(dir.as_path()));
        assert_eq!(app.core.vault.note(rel).unwrap().text, "typed");

        fs::create_dir(dir.join("Sub")).unwrap();
        assert!(app.stash_draft());
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed");
        let _ = fs::remove_dir_all(app.core.vault.recovery_dir().unwrap());
    }

    /// An edit whose folder is removed before it could be saved stays in memory over every
    /// rescan, and quitting puts it with the snapshots. When even that fails the app stays open.
    #[test]
    fn edit_outlives_its_folder() {
        let dir = notes_core::test_hooks::TestDir::named("nv-lost");
        fs::create_dir_all(dir.join("Sub")).unwrap();
        fs::write(dir.join("Sub/N.md"), "n").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        *app.core.vault.watch_mut() = None;
        let rel = Path::new("Sub/N.md");
        let _ = fs::remove_dir_all(app.core.vault.snap_dir(rel).unwrap());
        app.open(rel.to_path_buf(), false);
        app.set_text(rel, "typed".into());
        fs::remove_dir_all(dir.join("Sub")).unwrap();
        for _ in 0..2 {
            app.rescan();
            app.flush();
        }
        assert_eq!(app.core.vault.note(rel).unwrap().text, "typed");
        assert!(app.core.vault.dirty().contains_key(rel) && app.error.take().is_some());
        assert_eq!(app.tab(), Tab::Note(rel.to_path_buf()));
        assert!(!dir.join("Sub").exists());

        // no draft can be written: quitting is refused, and the text is still here afterwards
        let snaps = app.core.vault.snap_dir(rel).unwrap();
        fs::create_dir_all(snaps.parent().unwrap()).unwrap();
        fs::write(&snaps, "in the way").unwrap();
        assert!(!app.stash_draft());
        app.rescan();
        assert_eq!(app.core.vault.note(rel).unwrap().text, "typed");

        // the snapshots can be written: quitting leaves the exact text there
        fs::remove_file(&snaps).unwrap();
        assert!(app.stash_draft());
        let drafts = app.core.vault.snapshots(rel);
        assert_eq!(fs::read_to_string(&drafts[0].path).unwrap(), "typed");
        let _ = fs::remove_dir_all(app.core.vault.recovery_dir().unwrap());
    }

    /// A link by an alias keeps opening its note when another note is renamed to that alias
    /// (a name comes before an alias): it gets the path. An alias that still means its note
    /// keeps its spelling.
    #[test]
    fn alias_link_survives_a_note_taking_its_name() {
        let dir = notes_core::test_hooks::TestDir::named("nv-alias");
        fs::create_dir_all(dir.join("Projects")).unwrap();
        fs::write(
            dir.join("Projects/Plan.md"),
            "---\naliases: [Roadmap, Big Plan]\n---\nplan",
        )
        .unwrap();
        fs::write(dir.join("Other.md"), "other").unwrap();
        fs::write(dir.join("Third.md"), "third").unwrap();
        fs::write(
            dir.join("A.md"),
            "[[Roadmap]] [[Roadmap#Goals|the plan]] [[Big Plan]] [[Other]]",
        )
        .unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        *app.core.vault.watch_mut() = None;
        let plan = Some(PathBuf::from("Projects/Plan.md"));
        let a = |dir: &Path| fs::read_to_string(dir.join("A.md")).unwrap();
        assert_eq!(app.core.vault.resolve("Roadmap"), plan);
        // nothing takes the alias: it stays as written, also when its own note moves
        app.rename(PathBuf::from("Third.md"), "Fourth".into());
        app.rename(PathBuf::from("Projects/Plan.md"), "Plan 2".into());
        app.rename(PathBuf::from("Projects/Plan 2.md"), "Plan".into());
        app.relinks_written();
        assert_eq!(
            a(&dir),
            "[[Roadmap]] [[Roadmap#Goals|the plan]] [[Big Plan]] [[Other]]"
        );
        // another note takes the name
        app.rename(PathBuf::from("Other.md"), "Roadmap".into());
        app.relinks_written();
        assert_eq!(
            a(&dir),
            "[[Projects/Plan]] [[Projects/Plan#Goals|the plan]] [[Big Plan]] [[Roadmap]]"
        );
        assert_eq!(app.core.vault.resolve("Projects/Plan"), plan);
        assert_eq!(app.core.vault.resolve("Big Plan"), plan);
        assert_eq!(
            app.core.vault.resolve("Roadmap"),
            Some(PathBuf::from("Roadmap.md"))
        );
        // two notes with one alias: the first in the list has it, and a move changes who is first
        for (f, text) in [
            ("A/One.md", "---\naliases: Shared\n---\n"),
            ("B/Two.md", "---\naliases: Shared\n---\n"),
            ("A.md", "[[Shared]] [[Roadmap]]"),
        ] {
            fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            fs::write(dir.join(f), text).unwrap();
        }
        app.rescan();
        assert_eq!(
            app.core.vault.resolve("Shared"),
            Some(PathBuf::from("A/One.md"))
        );
        app.relocate(Path::new("A"), Path::new("Z"));
        app.relinks_written();
        assert_eq!(a(&dir), "[[Z/One]] [[Roadmap]]");
        assert_eq!(
            app.core.vault.resolve("Shared"),
            Some(PathBuf::from("B/Two.md"))
        );
    }

    /// With the vault manager open, a window that refuses to close says why and offers the
    /// choice: the failed save and the question before quitting are drawn there as well.
    #[test]
    fn vault_manager_shows_why_the_window_stays_open() {
        let dir = notes_core::test_hooks::TestDir::named("nv-manager");
        fs::create_dir_all(dir.join("Sub")).unwrap();
        fs::write(dir.join("Sub/N.md"), "n").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        *app.core.vault.watch_mut() = None;
        let rel = Path::new("Sub/N.md");
        app.set_text(rel, "typed".into());
        // the edit can be saved nowhere: its folder is gone, and a file sits where the snapshots go
        fs::remove_dir_all(dir.join("Sub")).unwrap();
        let snaps = app.core.vault.snap_dir(rel).unwrap();
        let _ = fs::remove_dir_all(&snaps);
        fs::create_dir_all(snaps.parent().unwrap()).unwrap();
        fs::write(&snaps, "in the way").unwrap();
        app.manage = true;

        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut run = |app: &mut App, events: Vec<egui::Event>, close: bool| {
            let mut input = egui::RawInput {
                focused: true,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                events,
                ..Default::default()
            };
            if close {
                input
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .events
                    .push(egui::ViewportEvent::Close);
            }
            let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
            out.textures_delta.clear();
            out.viewport_output
                .values()
                .flat_map(|v| v.commands.clone())
                .collect::<Vec<_>>()
        };
        let cmds = run(&mut app, vec![], true);
        assert!(cmds.contains(&egui::ViewportCommand::CancelClose));
        assert!(app.quit_ask && app.manage);
        run(&mut app, vec![], false);
        let area = |id: &str| ctx.memory(|m| m.area_rect(Id::unique(id)));
        assert!(area("error").is_some(), "the reason is not shown");
        let quit = area("quit").expect("the question is not shown");

        // both choices can be used: click along the row of buttons, from the left
        type Run<'a> =
            dyn FnMut(&mut App, Vec<egui::Event>, bool) -> Vec<egui::ViewportCommand> + 'a;
        let click = |app: &mut App, run: &mut Run, pos: Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            run(app, vec![egui::Event::PointerMoved(pos)], false);
            run(app, vec![button(true)], false);
            run(app, vec![button(false)], false)
        };
        let row: Vec<Pos2> = (0..40)
            .map(|i| Pos2::new(quit.left() + 8.0 + i as f32 * 8.0, quit.bottom() - 20.0))
            .collect();
        for pos in &row {
            click(&mut app, &mut run, *pos);
            if !app.quit_ask {
                break;
            }
        }
        assert!(
            !app.quit_ask && !app.quit_anyway,
            "“Stay” cannot be clicked"
        );
        assert_eq!(app.core.vault.note(rel).unwrap().text, "typed");
        run(&mut app, vec![], true);
        run(&mut app, vec![], false);
        let mut closing = false;
        for pos in row.iter().rev() {
            closing = click(&mut app, &mut run, *pos).contains(&egui::ViewportCommand::Close);
            if app.quit_anyway {
                break;
            }
        }
        assert!(
            app.quit_anyway && closing,
            "“Quit anyway” cannot be clicked"
        );
        let _ = fs::remove_dir_all(app.core.vault.recovery_dir().unwrap());
    }

    /// Closing the window with settings and tabs that cannot be written: it stays open and
    /// says why, with the choice; closing again saves again, and closes once that works.
    #[test]
    fn a_window_stays_open_while_the_settings_cannot_be_saved() {
        let dir = notes_core::test_hooks::TestDir::named("nv-close-settings");
        let (vault, data) = (dir.join("vault"), dir.join("data"));
        fs::create_dir_all(&vault).unwrap();
        fs::write(vault.join("N.md"), "n").unwrap();
        let mut app = App::new();
        app.open_vault(vault.clone());
        *app.core.vault.watch_mut() = None;
        app.core.store = Some(notes_core::settings::Store::at(&data));
        // (no lock, no save: a folder has the lock file's name)
        fs::create_dir_all(data.join("settings.json.lock")).unwrap();
        app.set_text(Path::new("N.md"), "typed".into());

        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut run = |app: &mut App, close: bool| {
            let mut input = egui::RawInput {
                focused: true,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                ..Default::default()
            };
            if close {
                input
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .events
                    .push(egui::ViewportEvent::Close);
            }
            let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
            out.textures_delta.clear();
            out.viewport_output
                .values()
                .flat_map(|v| v.commands.clone())
                .collect::<Vec<_>>()
        };
        for _ in 0..2 {
            assert!(run(&mut app, true).contains(&egui::ViewportCommand::CancelClose));
            assert!(app.quit_ask && app.at_stake().settings && !app.quit_anyway);
            assert!(
                app.shown_error()
                    .is_some_and(|e| e.starts_with("The settings could not be saved.")),
                "{:?}",
                app.shown_error()
            );
            run(&mut app, false);
            assert!(
                ctx.memory(|m| m.area_rect(Id::unique("quit"))).is_some(),
                "the question is not shown"
            );
            // the edit is saved all the same
            assert_eq!(fs::read_to_string(vault.join("N.md")).unwrap(), "typed");
            assert!(!data.join("settings.json").exists());
        }
        // the saves eframe makes by itself say the same failure no second time
        app.dismiss_error();
        app.core_call(|c, d| ((), c.save_in_background(d)), None);
        assert_eq!(app.error, None);
        // what was in the way is gone: closing again saves, and closes
        fs::remove_dir(data.join("settings.json.lock")).unwrap();
        assert!(!run(&mut app, true).contains(&egui::ViewportCommand::CancelClose));
        assert!(!app.quit_ask && !app.at_stake().settings);
        assert!(
            fs::read_to_string(data.join("settings.json"))
                .unwrap()
                .contains("N.md")
        );
    }

    /// FIXES 6: when the destination cannot be written, the source keeps its text.
    #[test]
    fn merge_keeps_the_source_when_the_target_fails() {
        let dir = notes_core::test_hooks::TestDir::new("nv-merge");
        fs::write(dir.join("A.md"), "a").unwrap();
        fs::write(dir.join("B.md"), "b").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        *app.core.vault.watch_mut() = None;
        app.open(PathBuf::from("A.md"), false);
        // B cannot be written: a folder took its place
        fs::remove_file(dir.join("B.md")).unwrap();
        fs::create_dir(dir.join("B.md")).unwrap();
        app.merge_into(PathBuf::from("B.md"));
        assert!(app.error.is_some());
        assert_eq!(fs::read_to_string(dir.join("A.md")).unwrap(), "a");
    }
}

#[cfg(test)]
pub(crate) mod review_tests;
