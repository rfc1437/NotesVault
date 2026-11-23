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

fn fmt_ts(ts: i64) -> String {
    jiff::Timestamp::from_second(ts).map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

fn unix_now() -> i64 {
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
                let id = Id::new(("src", rel));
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

    fn snap_dir(&self, rel: &Path) -> Option<PathBuf> {
        Some(self.recovery_dir()?.join(rel_str(rel).replace('%', "%25").replace('/', "%2F")))
    }

    /// Keep a copy of the note every few minutes while it is edited.
    pub(crate) fn snapshot(&self, rel: &Path, text: &str) {
        if self.shot.is_some() {
            return;
        }
        let Some(dir) = self.snap_dir(rel) else { return };
        let snaps = self.snapshots(rel);
        let now = unix_now();
        if snaps.first().is_some_and(|s| now - s.ts < self.snap_minutes as i64 * 60) {
            return;
        }
        if snaps.first().is_some_and(|s| fs::read_to_string(&s.path).is_ok_and(|t| t == text)) {
            return;
        }
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dir.join(format!("{now}.md")), text);
        for s in snaps.iter().filter(|s| now - s.ts > self.snap_days as i64 * 86400) {
            let _ = fs::remove_file(&s.path);
        }
    }

    /// Snapshots of a note, newest first.
    pub(crate) fn snapshots(&self, rel: &Path) -> Vec<Snap> {
        let Some(dir) = self.snap_dir(rel) else { return vec![] };
        let mut v: Vec<Snap> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let ts = e.path().file_stem()?.to_str()?.parse().ok()?;
                Some(Snap { ts, path: e.path() })
            })
            .collect();
        v.sort_by_key(|s| -s.ts);
        v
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
        let files: Vec<String> = self
            .recovery_dir()
            .and_then(|d| fs::read_dir(d).ok())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().replace("%2F", "/").replace("%25", "%"))
            .collect();
        if files.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("No snapshots yet. They are taken while you edit notes.")).color(p.muted));
            return;
        }
        let (mut file, mut snap) = self.recovery_sel.clone().unwrap_or_else(|| (self.current().map(|c| rel_str(&c)).filter(|c| files.contains(c)).unwrap_or_else(|| files[0].clone()), None));
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("File"));
            egui::ComboBox::from_id_salt("recfile").width(300.0).selected_text(file.clone()).show_ui(ui, |ui| {
                for f in &files {
                    if ui.selectable_label(*f == file, f).clicked() {
                        file = f.clone();
                        snap = None;
                    }
                }
            });
        });
        let snaps = self.snapshots(Path::new(&file));
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            egui::ScrollArea::vertical().id_salt("snaps").max_height(250.0).max_width(170.0).show(ui, |ui| {
                ui.set_width(160.0);
                for s in &snaps {
                    if ui.selectable_label(snap == Some(s.ts), fmt_ts(s.ts)).clicked() {
                        snap = Some(s.ts);
                    }
                }
            });
            ui.vertical(|ui| {
                if let Some(s) = snaps.iter().find(|s| Some(s.ts) == snap) {
                    let t = fs::read_to_string(&s.path).unwrap_or_default();
                    egui::ScrollArea::vertical().id_salt("snapview").max_height(210.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(&t).monospace().size(12.0));
                    });
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Restore")).clicked() {
                            if let Some(v) = &self.vault {
                                let rel = PathBuf::from(&file);
                                let _ = fs::write(v.join(&rel), &t);
                                self.rescan();
                                self.live_edit = None;
                            }
                        }
                        if ui.button(crate::i18n::tr("Copy to clipboard")).clicked() {
                            ui.ctx().copy_text(t.clone());
                        }
                    });
                } else {
                    ui.label(RichText::new(crate::i18n::tr("Choose a snapshot on the left.")).color(p.muted));
                }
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
        if cur == target {
            return;
        }
        self.flush();
        let src = self.note(&cur).map(|n| n.text.clone()).unwrap_or_default();
        let body = &src[props::parse(&src).map_or(0, |(_, s)| src.split('\n').take(s).map(|l| l.len() + 1).sum::<usize>().min(src.len()))..];
        let mut t = self.note(&target).map(|n| n.text.clone()).unwrap_or_default();
        if !t.is_empty() && !t.ends_with('\n') {
            t.push('\n');
        }
        t.push('\n');
        t.push_str(body.trim_start_matches('\n'));
        let _ = fs::write(v.join(&target), &t);
        let (old, new) = (cur.file_stem().unwrap_or_default().to_string_lossy().into_owned(), target.file_stem().unwrap_or_default().to_string_lossy().into_owned());
        for n in &self.notes {
            if n.rel == cur {
                continue;
            }
            let mut x = if n.rel == target { t.clone() } else { n.text.clone() };
            for end in ["]]", "|", "#"] {
                x = x.replace(&format!("[[{old}{end}"), &format!("[[{new}{end}"));
            }
            if x != n.text {
                let _ = fs::write(v.join(&n.rel), &x);
            }
        }
        self.trash(cur);
        self.open(target, false);
    }

    /// Move the selected text of the open editor into a new note and link to it.
    pub(crate) fn extract_selection(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.current() else { return };
        let Some(text) = self.note(&rel).map(|n| n.text.clone()) else { return };
        let Some((a, b)) = self.selected_range(ctx) else { return };
        let chunk = text[a..b].to_string();
        let first = chunk.lines().find(|l| !l.trim().is_empty()).unwrap_or("Untitled");
        let name: String = first.trim_start_matches(['#', '-', '*', '>', ' ']).replace(['/', '\\', ':', '[', ']', '|', '#', '^'], "").chars().take(60).collect();
        let name = if name.trim().is_empty() { "Untitled".to_string() } else { name.trim().to_string() };
        let folder = rel.parent().map(Path::to_path_buf).unwrap_or_default();
        let new_rel = self.unique(&folder, &name, ".md");
        let link = new_rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let Some(v) = self.vault.clone() else { return };
        let _ = fs::write(v.join(&new_rel), chunk.trim_matches('\n'));
        let mut t = text.clone();
        t.replace_range(a..b, &format!("[[{link}]]"));
        self.live_edit = None;
        self.set_text(&rel, t);
        self.flush();
        self.rescan();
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
        let id = jiff::Zoned::now().strftime("%Y%m%d%H%M").to_string();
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
        let Some(v) = self.vault.clone() else { return };
        let Some(name) = from.file_name() else { return };
        let dest = to_folder.join(name);
        if dest == from || to_folder.starts_with(&from) || v.join(&dest).exists() {
            return;
        }
        self.flush();
        if fs::rename(v.join(&from), v.join(&dest)).is_err() {
            return;
        }
        // links written with a folder path ("[[Old/Note]]") follow the move
        let strip = |p: &Path| rel_str(&p.with_extension(""));
        if from.extension().is_some_and(|e| e == "md") {
            let (old, new) = (strip(&from), strip(&dest));
            for n in &self.notes {
                if n.text.contains(&format!("[[{old}")) {
                    let mut t = n.text.clone();
                    for end in ["]]", "|", "#"] {
                        t = t.replace(&format!("[[{old}{end}"), &format!("[[{new}{end}"));
                    }
                    let p = if n.rel == from { &dest } else { &n.rel };
                    let _ = fs::write(v.join(p), t);
                }
            }
        }
        let remap = |p: &Path| -> Option<PathBuf> { p.strip_prefix(&from).ok().map(|r| if r.as_os_str().is_empty() { dest.clone() } else { dest.join(r) }) };
        for t in &mut self.tabs {
            if let Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) = &mut t.tab {
                if let Some(n) = remap(p) {
                    *p = n;
                }
            }
        }
        let vk = self.vault_key();
        for b in &mut self.bookmarks {
            if b.0 == vk {
                if let Some(n) = remap(Path::new(&b.1)) {
                    b.1 = rel_str(&n);
                }
            }
        }
        self.title_for = None;
        self.rescan();
    }

    // ---------- notesvault:// links ----------

    /// Link that opens the current file from anywhere.
    pub(crate) fn uri_for(&self, rel: &Path) -> String {
        let vault = self.vault.as_ref().and_then(|v| v.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let file = if rel.extension().is_some_and(|e| e == "md") { rel_str(&rel.with_extension("")) } else { rel_str(rel) };
        format!("notesvault://open?vault={}&file={}", sys::pct_encode(&vault), sys::pct_encode(&file))
    }

    /// `notesvault://open|new|search|daily?vault=…&file=…&path=…&name=…&content=…&query=…`
    pub(crate) fn handle_uri(&mut self, uri: &str, ctx: &egui::Context) {
        let Some(rest) = uri.strip_prefix("notesvault://").or_else(|| uri.strip_prefix("notesvault:")) else { return };
        let (action, query) = rest.split_once('?').unwrap_or((rest, ""));
        let action = action.trim_matches('/').to_lowercase();
        let params: HashMap<String, String> = query.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_lowercase(), sys::pct_decode(v))).collect();
        let mut file = params.get("file").cloned();
        // an absolute path picks the vault that contains it
        if let Some(path) = params.get("path").map(PathBuf::from) {
            let known = self.vaults.iter().chain(self.vault.iter()).find(|v| path.starts_with(v)).cloned();
            let dir = known.or_else(|| path.parent().map(Path::to_path_buf));
            if let Some(dir) = dir {
                if self.vault.as_ref() != Some(&dir) && dir.is_dir() {
                    self.switch_vault(dir.clone());
                }
                file = path.strip_prefix(&dir).ok().map(rel_str);
            }
        } else if let Some(name) = params.get("vault") {
            let want = self.vaults.iter().find(|v| v.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)) || v.to_string_lossy() == *name).cloned();
            if let Some(d) = want {
                if self.vault.as_ref() != Some(&d) {
                    self.switch_vault(d);
                }
            }
        }
        match action.as_str() {
            "open" => {
                if let Some(f) = file {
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
        assert!(app.uri_for(Path::new("Sub/B.md")).ends_with("&file=Sub/B"));
        app.move_path(PathBuf::from("Sub/B.md"), PathBuf::new());
        assert!(dir.join("B.md").is_file());
        assert_eq!(fs::read_to_string(dir.join("A.md")).unwrap(), "see [[B]]");
        assert_eq!(app.current(), Some(PathBuf::from("B.md")));
        app.move_path(PathBuf::from("B.md"), PathBuf::from("Sub"));
    }
}
