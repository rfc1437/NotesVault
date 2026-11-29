//! The window layout: title bar with tabs, ribbon, sidebars, note area, status bar, pickers.
use super::*;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(target_os = "windows")]
        sys::fix_dpi_drag();
        let p = pal(self.dark);
        let mut acts: Vec<Act> = vec![];
        let mac = cfg!(target_os = "macos");

        // screenshot mode: draw ~120 frames, then save and quit
        if let Some((path, frames)) = &mut self.shot {
            *frames += 1;
            if *frames == 120 {
                let path = path.clone();
                let done = self.shot_done.clone();
                ctx.request_screenshot(move |img| {
                    // the place the developer named for the screenshot: written over, as asked
                    let _ = sys::png_bytes(&img).and_then(|png| fs::write(&path, png));
                    *done.lock().unwrap() = true;
                });
            }
            if *self.shot_done.lock().unwrap() || *frames > 900 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }

        // changes other programs made to the vault (the watcher thread wakes us for them)
        self.take_fs_events(&ctx);
        self.retry_blind(&ctx);

        // autosave shortly after the last keystroke. An edit whose conflict waits for a choice
        // is held back; the others are saved meanwhile.
        #[cfg(not(test))]
        let elapsed = Instant::elapsed;
        #[cfg(test)]
        let elapsed = |t: &Instant| crate::extras::review_tests::AUTOSAVE_NOW.get().unwrap_or_else(Instant::now).saturating_duration_since(*t);
        let waiting = |app: &App| app.dirty.iter().filter(|(r, _)| !app.conflicts.contains(r)).map(|(_, t)| elapsed(t)).max();
        if waiting(self).is_some_and(|t| t > Duration::from_millis(400)) {
            self.flush();
        }
        if waiting(self).is_some() {
            ctx.request_repaint_after(Duration::from_millis(400));
        }

        // quitting: an edit that cannot be saved goes into a draft; when even that fails the
        // window stays open, so the text is still there to copy
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_anyway && !self.stash_draft() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.quit_ask = true;
        }

        // notesvault:// links from the system or the command line. They are followed on the
        // vault manager as well, also before any vault was picked: a link names its vault.
        self.links.append(&mut sys::URLS.lock().unwrap());
        for u in std::mem::take(&mut self.links) {
            self.handle_uri(&u, &ctx);
        }

        // no vault yet, or "manage vaults" chosen: the vault manager fills the window
        if self.vault.is_none() || self.manage {
            self.vault_manager(ui, &p, &mut acts);
            for a in acts {
                self.apply(a, &ctx);
            }
            self.link_choice_ui(&ctx, &p);
            // what must not go unseen is shown on this screen, too: a file changed elsewhere,
            // a failed save, and the question before quitting with changes that are saved nowhere
            self.conflict_ui(&ctx, &p);
            self.error_ui(&ctx, &p);
            self.quit_ui(&ctx, &p);
            self.sync_webviews(frame, &ctx); // no page was drawn: none is left standing over this screen
            return;
        }

        // menu bar clicks
        let picked: Vec<String> = std::mem::take(&mut *self.menu_q.lock().unwrap());
        for id in picked {
            self.menu_command(&id, &ctx, &mut acts);
        }

        md::set_find(self.find.as_ref().map_or("", |f| f.q.as_str()));
        md::set_web_links(self.web_links);
        menu::sync(&self.menu_states());
        complete::set_substitutions(self.smart_quotes, self.smart_dashes, self.text_replace);
        if self.speech.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_some()) {
            self.speech = None;
        }

        // the editor's right-click menu uses the menu bar's commands
        if let Some(id) = complete::take_picked() {
            self.menu_command(id, &ctx, &mut acts);
        }

        // keyboard shortcuts: custom ones first
        self.check_hotkeys(&ctx, &mut acts);
        let cmd = Modifiers::COMMAND;
        for (m, k, a) in [
            (cmd, Key::O, Act::Palette(PKind::Switcher)),
            (cmd, Key::P, Act::Palette(PKind::Commands)),
            (cmd, Key::N, Act::NewNote(PathBuf::new())),
            (cmd, Key::E, Act::ToggleReading),
            (cmd, Key::G, Act::Graph),
            (cmd, Key::T, Act::NewTab),
            (cmd, Key::W, Act::CloseTab(usize::MAX)),
            (cmd, Key::Comma, Act::Settings),
            (cmd | Modifiers::SHIFT, Key::F, Act::Search(String::new())),
            (cmd | Modifiers::ALT, Key::F, Act::Find(true)),
            (Modifiers::CTRL, Key::H, Act::Find(true)),
            (cmd, Key::F, Act::Find(false)),
            (cmd | Modifiers::ALT, Key::ArrowLeft, Act::Back),
            (cmd | Modifiers::ALT, Key::ArrowRight, Act::Forward),
        ] {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k))) {
                acts.push(a);
            }
        }

        // off macOS the menu is drawn in the window, so its shortcuts (bold, italic, …) are ours to handle
        #[cfg(not(target_os = "macos"))]
        for (id, m, k) in menu::shortcuts() {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k))) {
                self.menu_command(id, &ctx, &mut acts);
            }
        }

        // Ctrl+Tab / Ctrl+Shift+Tab: next and previous tab
        for (m, id) in [(Modifiers::CTRL | Modifiers::SHIFT, "prev_tab"), (Modifiers::CTRL, "next_tab")] {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, Key::Tab))) {
                self.menu_command(id, &ctx, &mut acts);
            }
        }

        // files dropped onto the window become attachments
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for src in dropped {
            if let Some(rel) = self.import_file(&src) {
                self.rescan();
                let name = self.link_to(&rel);
                match self.tab() {
                    Tab::Note(n) => self.insert_text(&n, &format!("![[{name}]]")),
                    Tab::Canvas(_) => acts.push(Act::CanvasAddNote(rel)),
                    _ => {}
                }
            }
        }

        // pictures pasted from the clipboard become attachments, too
        let pasted: Vec<Arc<egui::ColorImage>> = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::PasteImage(img) = e { Some(img.clone()) } else { None }).collect());
        for img in pasted {
            if let Some(rel) = self.save_pasted(&img) {
                self.rescan();
                let name = self.link_to(&rel);
                match self.tab() {
                    Tab::Note(n) => self.insert_text(&n, &format!("![[{name}]]")),
                    Tab::Canvas(_) => acts.push(Act::CanvasAddNote(rel)),
                    _ => {}
                }
            }
        }

        let tab = self.tab();
        let mode = self.mode();

        // ---- title bar with sidebar buttons and tabs ----
        let lead = if mac { 78.0 } else { 8.0 };
        let split = if self.left { 37.0 + self.left_w } else { lead + 100.0 };
        egui::Panel::top("titlebar").exact_size(38.0).show_separator_line(false).frame(egui::Frame::new().fill(p.side)).show(ui, |ui| {
            let full = ui.max_rect();
            ui.painter().hline((full.left() + split)..=full.right(), full.bottom() - 0.5, Stroke::new(1.0, p.border));
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_space(lead);
                if !mac {
                    let states = self.menu_states();
                    let checks = move |id: &str| states.iter().any(|(k, on, _)| *k == id && *on);
                    menu::egui_menu(ui, &self.menu_q, &checks);
                }
                if icon_btn(ui, "files", crate::i18n::tr("Files"), self.left && self.left_view == LeftView::Files, &p) {
                    self.left = true;
                    self.left_view = LeftView::Files;
                }
                if icon_btn(ui, "search", crate::i18n::tr("Search"), self.left && self.left_view == LeftView::Search, &p) {
                    acts.push(Act::Search(String::new()));
                }
                if icon_btn(ui, "bookmark", crate::i18n::tr("Bookmarks"), self.left && self.left_view == LeftView::Bookmarks, &p) {
                    self.left = true;
                    self.left_view = LeftView::Bookmarks;
                }
                let x = ui.cursor().left() - full.left();
                ui.add_space((split - 36.0 - x).max(0.0));
                if icon_btn(ui, "sidebar-l", crate::i18n::tr("Toggle left sidebar"), false, &p) {
                    acts.push(Act::ToggleLeft);
                }
                ui.add_space(8.0);
                // tabs (with split panes every pane shows its own)
                if self.panes.len() == 1 {
                    let avail = full.right() - ui.cursor().left() - 80.0;
                    self.tab_strip(ui, &p, &mut acts, avail, 38.0, 0);
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(6.0);
                    if icon_btn(ui, "sidebar-r", crate::i18n::tr("Toggle right sidebar"), self.right, &p) {
                        acts.push(Act::ToggleRight);
                    }
                });
            });
        });

        // ---- ribbon ----
        if self.ribbon {
        egui::Panel::left("ribbon").exact_size(37.0).resizable(false).frame(egui::Frame::new().fill(p.side).inner_margin(egui::Margin { left: 4, right: 4, top: 10, bottom: 10 })).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (icon, tip, a) in [
                ("switcher", "Open quick switcher", Act::Palette(PKind::Switcher)),
                ("graph", "Open graph view", Act::Graph),
                ("canvas", "Create new canvas", Act::NewCanvas),
                ("calendar", "Open today's daily note", Act::Daily),
                ("template", "Insert template", Act::Palette(PKind::Templates)),
                ("terminal", "Open command palette", Act::Palette(PKind::Commands)),
                ("base", "Create new base", Act::NewBase(PathBuf::from("\u{1}here"))),
            ] {
                if icon_btn(ui, icon, crate::i18n::tr(tip), false, &p) {
                    acts.push(a);
                }
            }
        });

        }

        // ---- left sidebar ----
        if self.left {
            let r = egui::Panel::left("left").default_size(290.0).size_range(180.0..=520.0).frame(egui::Frame::new().fill(p.side)).show(ui, |ui| {
                egui::Panel::bottom("vaultbar").exact_size(44.0).show_separator_line(false).frame(egui::Frame::new().fill(p.side).inner_margin(egui::Margin::symmetric(12, 6))).show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        self.vault_switcher(ui, &p, &mut acts);
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if icon_btn(ui, "gear", crate::i18n::tr("Settings"), false, &p) {
                                acts.push(Act::Settings);
                            }
                            if icon_btn(ui, "help", crate::i18n::tr("Show commands"), false, &p) {
                                acts.push(Act::Palette(PKind::Commands));
                            }
                        });
                    });
                });
                egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 8, bottom: 0 })).show(ui, |ui| match self.left_view {
                    LeftView::Files => {
                        ui.horizontal(|ui| {
                            ui.add_space(((ui.available_width() - 4.0 * 32.0) / 2.0).max(0.0));
                            if icon_btn(ui, "new-note", crate::i18n::tr("New note"), false, &p) {
                                acts.push(Act::NewNote(PathBuf::new()));
                            }
                            if icon_btn(ui, "folder-plus", crate::i18n::tr("New folder"), false, &p) {
                                acts.push(Act::NewFolder(PathBuf::new()));
                            }
                            if icon_btn(ui, "canvas", crate::i18n::tr("New canvas"), false, &p) {
                                acts.push(Act::NewCanvas);
                            }
                            if icon_btn(ui, "collapse", crate::i18n::tr("Collapse/expand all"), false, &p) {
                                acts.push(Act::CollapseAll);
                            }
                        });
                        ui.add_space(10.0);
                        egui::ScrollArea::vertical().id_salt("tree").auto_shrink(false).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            self.file_tree(ui, Path::new(""), 0, &mut acts, &p);
                            self.reveal = None;
                            let rest = ui.allocate_response(Vec2::new(ui.available_width(), ui.available_height().max(40.0)), Sense::click());
                            if let Some(src) = rest.dnd_release_payload::<PathBuf>() {
                                acts.push(Act::Move((*src).clone(), PathBuf::new()));
                            }
                            rest.context_menu(|ui| {
                                if ui.button(crate::i18n::tr("New note")).clicked() {
                                    acts.push(Act::NewNote(PathBuf::new()));
                                    ui.close();
                                }
                                if ui.button(crate::i18n::tr("New folder")).clicked() {
                                    acts.push(Act::NewFolder(PathBuf::new()));
                                    ui.close();
                                }
                            });
                        });
                    }
                    LeftView::Bookmarks => {
                        let vk = self.vault_key();
                        let cur = self.current();
                        let marks: Vec<PathBuf> = self.bookmarks.iter().filter(|(bv, _)| *bv == vk).map(|(_, r)| r.clone()).collect();
                        if marks.is_empty() {
                            ui.add_space(6.0);
                            ui.label(RichText::new(crate::i18n::tr("No bookmarks yet. Use ⋯ at the top right of a note to add one.")).color(p.faint));
                        }
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for rel in marks {
                            let name = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                            let r = tree_row(ui, 0, &name, "", None, cur.as_ref() == Some(&rel), &p);
                            if r.clicked() {
                                acts.push(Act::Open(rel.clone(), ui.input(|i| i.modifiers.command)));
                            }
                            r.context_menu(|ui| {
                                if ui.button(crate::i18n::tr("Open in new tab")).clicked() {
                                    acts.push(Act::Open(rel.clone(), true));
                                    ui.close();
                                }
                                if ui.button(crate::i18n::tr("Remove bookmark")).clicked() {
                                    acts.push(Act::ToggleBookmark(rel.clone()));
                                    ui.close();
                                }
                            });
                        }
                    }
                    LeftView::Search => {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(crate::i18n::tr("Search…")).desired_width(f32::INFINITY).margin(Vec2::new(8.0, 6.0)));
                        if self.focus_search {
                            r.request_focus();
                            self.focus_search = false;
                        }
                        ui.add_space(8.0);
                        let q = self.search.to_lowercase();
                        if q.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr("Tip: #tag finds notes with that tag.")).color(p.faint));
                            return;
                        }
                        egui::ScrollArea::vertical().id_salt("search").auto_shrink(false).show(ui, |ui| {
                            let found = self.search_hits(&q);
                            for (i, hits) in found.iter() {
                                let n = &self.notes[*i];
                                if ui.add(egui::Label::new(bold(RichText::new(&n.name).size(14.0))).sense(Sense::click())).clicked() {
                                    acts.push(Act::Open(n.rel.clone(), false));
                                }
                                for h in hits {
                                    egui::Frame::new().fill(p.bg).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        if ui.add(egui::Label::new(RichText::new(h).size(12.5).color(p.muted)).sense(Sense::click())).clicked() {
                                            acts.push(Act::Open(n.rel.clone(), false));
                                        }
                                    });
                                }
                                ui.add_space(8.0);
                            }
                            if found.is_empty() {
                                ui.label(RichText::new(crate::i18n::tr("No matches.")).color(p.muted));
                            }
                        });
                    }
                });
            });
            self.left_w = r.response.rect.width();
        }

        // ---- right sidebar ----
        if self.right {
            egui::Panel::right("right").default_size(280.0).size_range(180.0..=520.0).frame(egui::Frame::new().fill(p.side).inner_margin(10.0)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (v, icon, tip) in [(RightView::Backlinks, "backlinks", "Backlinks"), (RightView::Outgoing, "outgoing", "Outgoing links"), (RightView::Tags, "tags", "Tags"), (RightView::Outline, "outline", "Outline")] {
                        if icon_btn(ui, icon, crate::i18n::tr(tip), self.right_view == v, &p) {
                            self.right_view = v;
                        }
                    }
                });
                ui.add_space(6.0);
                let cur = match self.tab() {
                    Tab::Note(c) => self.note(&c).cloned(),
                    _ => None,
                };
                egui::ScrollArea::vertical().id_salt("right").auto_shrink(false).show(ui, |ui| match self.right_view {
                    RightView::Backlinks => {
                        let Some(cur) = cur else { return };
                        let back = self.backlinks(&cur.rel);
                        ui.label(bold(RichText::new(format!("Linked mentions  {}", back.len()))));
                        ui.add_space(4.0);
                        for n in &back {
                            if ui.add(egui::Label::new(RichText::new(&n.name).color(p.accent)).sense(Sense::click())).clicked() {
                                acts.push(Act::Open(n.rel.clone(), false));
                            }
                            for l in md::link_lines(&n.text, &|t| self.resolve(t).as_ref() == Some(&cur.rel)).into_iter().take(2) {
                                ui.label(RichText::new(l.trim().chars().take(140).collect::<String>()).size(12.5).color(p.muted));
                            }
                            ui.add_space(6.0);
                        }
                        ui.add_space(10.0);
                        let unl = self.unlinked_mentions(&cur.rel, &cur.name);
                        ui.label(bold(RichText::new(format!("Unlinked mentions  {}", unl.len()))));
                        for n in unl.iter().map(|i| &self.notes[*i]) {
                            if ui.add(egui::Label::new(RichText::new(&n.name)).sense(Sense::click())).clicked() {
                                acts.push(Act::Open(n.rel.clone(), false));
                            }
                        }
                    }
                    RightView::Outgoing => {
                        let Some(cur) = cur else { return };
                        ui.label(bold(RichText::new(crate::i18n::tr("Outgoing links"))));
                        ui.add_space(4.0);
                        let mut seen = vec![];
                        for l in &cur.links {
                            if seen.contains(l) {
                                continue;
                            }
                            seen.push(l.clone());
                            let exists = self.resolve(l).is_some();
                            let txt = RichText::new(if exists { l.clone() } else { format!("{l}  (not created yet)") }).color(if exists { p.accent } else { p.muted });
                            if ui.add(egui::Label::new(txt).sense(Sense::click())).clicked() {
                                acts.push(Act::OpenLink(l.clone()));
                            }
                        }
                    }
                    RightView::Outline => {
                        let Some(cur) = cur else { return };
                        if cur.headings.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr("No headings in this note.")).color(p.muted));
                        }
                        for (lvl, h, line) in &cur.headings {
                            ui.horizontal(|ui| {
                                ui.add_space((*lvl as f32 - 1.0) * 14.0);
                                if ui.add(egui::Label::new(RichText::new(h)).sense(Sense::click())).clicked() {
                                    acts.push(Act::ScrollTo(*line));
                                }
                            });
                        }
                    }
                    RightView::Tags => {
                        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
                        for n in &self.notes {
                            for t in &n.tags {
                                *counts.entry(t.to_lowercase()).or_default() += 1;
                            }
                        }
                        if counts.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr("No tags yet. Write #tag in a note.")).color(p.muted));
                        }
                        for (t, c) in counts {
                            ui.horizontal(|ui| {
                                if ui.add(egui::Label::new(RichText::new(&t).color(p.accent)).sense(Sense::click())).clicked() {
                                    acts.push(Act::Search(t.clone()));
                                }
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(c.to_string()).color(p.muted)));
                            });
                        }
                    }
                });
            });
        }

        // ---- main area ----
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg)).show(ui, |ui| {
            self.panes_ui(ui, &mut acts, &p);
        });
        self.popouts_ui(&ctx, &p);

        // ---- floating status bar ----
        if let Tab::Note(rel) = &tab {
            if let Some(n) = self.note(rel) {
                let words = n.text.split_whitespace().count();
                let chars = n.text.chars().count();
                let back = self.backlinks(rel).len();
                egui::Area::new(Id::new("status")).anchor(Align2::RIGHT_BOTTOM, [0.0, 0.0]).order(egui::Order::Foreground).show(&ctx, |ui| {
                    egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius { nw: 8, ne: 0, sw: 0, se: 0 }).inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let s = |t: String| RichText::new(t).size(12.5).color(p.muted);
                            if ui.add(egui::Label::new(s(format!("{back} backlinks"))).sense(Sense::click())).clicked() {
                                acts.push(Act::ToggleRight);
                            }
                            ui.add_space(8.0);
                            let icon = match mode {
                                Mode::Live => "pencil",
                                Mode::Source => "terminal",
                                Mode::Reading => "book",
                            };
                            let tip = "Switch view: Live Preview → Source mode → Reading view";
                            if icon_btn(ui, icon, crate::i18n::tr(tip), false, &p) {
                                acts.push(Act::SetMode(match mode {
                                    Mode::Live => Mode::Source,
                                    Mode::Source => Mode::Reading,
                                    Mode::Reading => Mode::Live,
                                }));
                            }
                            ui.add_space(8.0);
                            ui.label(s(format!("{} words", thousands(words))));
                            ui.add_space(6.0);
                            ui.label(s(format!("{} characters", thousands(chars))));
                        });
                    });
                });
            }
        }

        // the file being dragged in the tree follows the pointer
        if let (Some(src), Some(pos)) = (egui::DragAndDrop::payload::<PathBuf>(&ctx), ctx.pointer_hover_pos()) {
            egui::Area::new(Id::new("dragging")).order(egui::Order::Tooltip).fixed_pos(pos + Vec2::new(12.0, 6.0)).interactable(false).show(&ctx, |ui| {
                egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                    ui.label(src.file_name().unwrap_or_default().to_string_lossy());
                });
            });
        }
        self.palette_ui(&ctx, &p, &mut acts);
        self.slides_ui(&ctx, &p);

        // ---- delete confirmation ----
        if let Some(rel) = self.confirm_delete.clone() {
            let mut go = false;
            let m = egui::Modal::new(Id::new("delete")).show(&ctx, |ui| {
                ui.set_width(340.0);
                ui.label(bold(RichText::new(crate::i18n::tr("Delete file")).size(17.0)));
                ui.add_space(8.0);
                ui.label(format!("Move “{}” to the vault's trash?", rel_str(&rel)));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Delete")).color(Color32::WHITE)).fill(Color32::from_rgb(0xc0, 0x39, 0x2b))).clicked() {
                        go = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        self.confirm_delete = None;
                    }
                });
            });
            if go {
                self.confirm_delete = None;
                self.trash(rel);
            } else if m.should_close() {
                self.confirm_delete = None;
            }
        }

        self.conflict_ui(&ctx, &p);
        self.error_ui(&ctx, &p);
        let action_vault = self.vault.clone();
        self.link_choice_ui(&ctx, &p);
        self.quit_ui(&ctx, &p);

        if self.settings {
            self.settings_ui(&ctx, &p, &mut acts);
        }
        // an Insert from the menu with no editor open: add it at the end of the note
        if let Some(complete::EditOp::Insert(s)) = self.edit_op.take() {
            if let Tab::Note(rel) = self.tab() {
                self.insert_text(&rel, &s.replace('\u{0}', ""));
            }
        }
        self.info_windows(&ctx, &p);
        if self.help {
            let m = egui::Modal::new(Id::new("help")).show(&ctx, |ui| {
                ui.set_width(460.0);
                ui.label(bold(RichText::new(crate::i18n::tr("Keyboard shortcuts")).size(18.0)));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                        for (name, keys, _) in commands() {
                            ui.label(crate::i18n::tr(name));
                            ui.label(RichText::new(keys).color(p.muted));
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(8.0);
                if ui.button(crate::i18n::tr("Close")).clicked() {
                    self.help = false;
                }
            });
            if m.should_close() {
                self.help = false;
            }
        }

        self.apply_vault_actions(action_vault.as_deref(), acts, &ctx);
        self.release_closed(); // a closed canvas or base whose last edit got to disk meanwhile
        self.sync_webviews(frame, &ctx);
        media::gc(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.flush();
        if self.shot.is_some() {
            return;
        }
        if let Some(v) = &self.vault {
            storage.set_string("vault", path_text(v));
            // open tabs of this vault, restored on the next start
            self.sessions.insert(v.clone(), self.session());
        }
        storage.set_string("vaults", self.vaults.iter().map(|v| path_text(v)).collect::<Vec<_>>().join("\n"));
        for (k, s) in &self.sessions {
            storage.set_string(&format!("session:{}", path_text(k)), s.clone());
        }
        storage.set_string("dark", self.dark.to_string());
        storage.set_string("font", self.font_size.to_string());
        storage.set_string("readable", self.readable.to_string());
        storage.set_string("source", (self.default_mode == Mode::Source).to_string());
        storage.set_string("reading", self.default_reading.to_string());
        storage.set_string("templates", self.template_folder.clone());
        storage.set_string("attach", self.attach_folder.clone());
        storage.set_string("hotkeys", extras::hotkeys_to_text(&self.hotkeys));
        storage.set_string("unique", self.unique_folder.clone());
        storage.set_string("snap_minutes", self.snap_minutes.to_string());
        storage.set_string("snap_days", self.snap_days.to_string());
        storage.set_string("workspaces", serde_json::to_string(&self.workspaces).unwrap_or_default());
        storage.set_string("theme", self.theme.to_string());
        storage.set_string("lang", i18n::lang().to_string());
        storage.set_string("web_links", self.web_links.to_string());
        storage.set_string("doc_backlinks", self.doc_backlinks.to_string());
        storage.set_string("smart_quotes", self.smart_quotes.to_string());
        storage.set_string("smart_dashes", self.smart_dashes.to_string());
        storage.set_string("text_replace", self.text_replace.to_string());
        storage.set_string("ribbon", self.ribbon.to_string());
        storage.set_string("recent", self.recent.iter().map(|p| path_text(p)).collect::<Vec<_>>().join("\n"));
        storage.set_string("accent", self.accent.map(|c| c.to_hex()).unwrap_or_default());
        storage.set_string("bookmarks", bookmarks_text(&self.bookmarks));
    }

    fn on_exit(&mut self) {
        self.stash_draft();
    }
}

impl App {
    /// The notes a search for `q` (lower case) finds, each with its first three matching
    /// lines as they are shown. Worked out once for a query and a state of the vault: the
    /// search panel is drawn on every frame.
    pub(crate) fn search_hits(&self, q: &str) -> std::rc::Rc<Vec<(usize, Vec<String>)>> {
        let mut cache = self.search_cache.borrow_mut();
        if let Some((made, query, found)) = &*cache {
            if *made == self.made_from() && query == q {
                return found.clone();
            }
        }
        let mut found = vec![];
        for (i, n) in self.notes.iter().enumerate() {
            let hits: Vec<String> = n.text.lines().filter(|l| l.to_lowercase().contains(q)).take(3).map(|l| l.trim().chars().take(140).collect()).collect();
            if !hits.is_empty() || n.name.to_lowercase().contains(q) {
                found.push((i, hits));
            }
        }
        let found = std::rc::Rc::new(found);
        *cache = Some((self.made_from(), q.to_string(), found.clone()));
        found
    }

    /// The notes that name the note at `rel` without linking to it (where they stand in
    /// `notes`). Worked out once for a note and a state of the vault, like `search_hits`.
    fn unlinked_mentions(&self, rel: &Path, name: &str) -> std::rc::Rc<Vec<usize>> {
        let mut cache = self.mention_cache.borrow_mut();
        if let Some((made, of, found)) = &*cache {
            if *made == self.made_from() && of == rel {
                return found.clone();
            }
        }
        let name = name.to_lowercase();
        let back = self.back_index();
        let linked: HashSet<usize> = back.get(rel).into_iter().flatten().copied().collect();
        let found: Vec<usize> = self.notes.iter().enumerate().filter(|(i, o)| o.rel != rel && !linked.contains(i) && o.text.to_lowercase().contains(&name)).map(|(i, _)| i).collect();
        let found = std::rc::Rc::new(found);
        *cache = Some((self.made_from(), rel.to_path_buf(), found.clone()));
        found
    }

    pub(crate) fn note_view(&mut self, ui: &mut egui::Ui, rel: &Path, mode: Mode, vault: &Path, p: &Pal, acts: &mut Vec<Act>) {
        let rel = rel.to_path_buf();
        let size = self.font_size;
        let avail = ui.available_width();
        let width = if self.readable { 700.0f32.min(avail - 48.0) } else { avail - 80.0 };
        let side = ((avail - width) / 2.0).max(16.0);
        if self.find.is_some() {
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    self.find_bar(ui, &rel, mode, p);
                });
            });
        }
        let scroll_to = self.scroll_to.take();
        egui::ScrollArea::vertical().id_salt(("doc", &rel)).auto_shrink(false).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.add_space(26.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    // inline title; renames the file
                    let tsize = size * 1.75;
                    let tcolor = p.text;
                    let mut lay = |ui: &egui::Ui, b: &dyn egui::TextBuffer, wrap: f32| {
                        let mut f = TextFormat::simple(FontId::proportional(tsize), tcolor);
                        f.coords.push("wght", 700.0);
                        let mut job = LayoutJob::single_section(b.as_str().to_string(), f);
                        job.wrap.max_width = wrap;
                        ui.fonts_mut(|fo| fo.layout_job(job))
                    };
                    // Every title field has its own text while it is typed in: other notes drawn
                    // in the same frame (split, stacked, another window) neither see nor reset it.
                    let key = (ui.ctx().viewport_id(), ui.make_persistent_id(("title", &rel)));
                    let mut title = self.titles.remove(&key).unwrap_or_else(|| rel.file_stem().unwrap_or_default().to_string_lossy().into_owned());
                    let tr = ui.add(egui::TextEdit::singleline(&mut title).id(key.1).frame(egui::Frame::NONE).margin(Vec2::ZERO).desired_width(f32::INFINITY).layouter(&mut lay));
                    if self.keys_here && self.focus_title.as_ref() == Some(&rel) {
                        tr.request_focus();
                        self.focus_title = None;
                    }
                    if tr.lost_focus() {
                        acts.push(Act::Rename(rel.clone(), title));
                    } else if tr.has_focus() {
                        self.titles.insert(key, title);
                    }
                    ui.add_space(12.0);
                    let mut clicks = vec![];
                    match mode {
                        Mode::Reading => {
                            self.properties_ui(ui, &rel, true, p, acts);
                            let embed = self.embed_base_fn(&rel, vault, p);
                            let text = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                            let lines: Vec<&str> = text.split('\n').collect();
                            let resolve = |t: &str| self.resolve(t);
                            let folded = self.folds.get(&rel).cloned().unwrap_or_default();
                            let rx = Rx { base: Some(&embed), lines: &lines, folded: &folded, scroll_line: scroll_to, ..Rx::new(p, size, vault, &resolve) };
                            let body = props::parse(&text).map_or(0, |(_, s)| s).min(lines.len());
                            md::render(ui, &lines[body..], body, &rx, &mut clicks);
                            ui.add_space(if self.doc_backlinks { 24.0 } else { 200.0 });
                        }
                        Mode::Live => {
                            let ix = self.link_index(); // not a copy of every note on each frame
                            let resolve = |t: &str| ix.resolve(t);
                            let embed = self.embed_base_fn(&rel, vault, p);
                            let rx = Rx { base: Some(&embed), ..Rx::new(p, size, vault, &resolve) };
                            self.properties_ui(ui, &rel, true, p, acts);
                            self.live_preview(ui, &rel, &rx, acts, &mut clicks, scroll_to);
                        }
                        Mode::Source => {
                            let names = self.link_names();
                            let mut text = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                            let mut ac = std::mem::take(&mut self.ac);
                            let mut op = self.edit_op.take();
                            let id = self.editor_id(ui.ctx(), "src", &rel);
                            let (r, ch) = complete::editor(ui, id, &mut text, 30, size, p, &names, &mut ac, false, None, &mut op);
                            if let Some(l) = scroll_to {
                                // ponytail: ignores wrapped lines; good enough to bring a match into view
                                let y = r.rect.top() + l as f32 * size * 1.5;
                                ui.scroll_to_rect(Rect::from_min_size(Pos2::new(r.rect.left(), y), Vec2::new(1.0, size * 1.5)), Some(Align::Center));
                            }
                            self.edit_op = op;
                            self.ac = ac;
                            if ch {
                                self.set_text(&rel, text);
                            }
                            ui.add_space(200.0);
                        }
                    }
                    if self.doc_backlinks && mode != Mode::Source {
                        self.doc_backlinks_ui(ui, &rel, p, acts);
                    }
                    for c in clicks {
                        if let Click::ExportCsv(csv) = c {
                            // saved as from a base of its own; the file is named after the note
                            self.base_outs(vec![bases::ui::Out::ExportCsv(csv)], Some(&rel), acts);
                            continue;
                        }
                        acts.push(match c {
                            Click::Link(t) => Act::OpenLink(t),
                            Click::Open(p) => Act::Open(p, false),
                            Click::Tag(t) => Act::Search(t),
                            Click::Task(l) => Act::ToggleTask(rel.clone(), l),
                            Click::Fold(l) => Act::Fold(l),
                            Click::Url(u) => Act::OpenWeb(u),
                            Click::ExportCsv(_) => continue,
                        });
                    }
                });
            });
        });
    }

    /// "Backlinks in document": the notes linking here, with the lines that link, below the note.
    fn doc_backlinks_ui(&self, ui: &mut egui::Ui, rel: &Path, p: &Pal, acts: &mut Vec<Act>) {
        let back = self.backlinks(rel);
        ui.add_space(24.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(bold(RichText::new(format!("{}  {}", crate::i18n::tr("Linked mentions"), back.len())).size(15.0)));
        ui.add_space(6.0);
        if back.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("No backlinks found.")).color(p.muted));
        }
        for n in back {
            if ui.add(egui::Label::new(RichText::new(&n.name).size(15.0).color(p.accent)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                acts.push(Act::Open(n.rel.clone(), false));
            }
            for l in md::link_lines(&n.text, &|t| self.resolve(t).as_deref() == Some(rel)).into_iter().take(3) {
                egui::Frame::new().fill(p.code_bg).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(l.trim()).size(13.5).color(p.muted)).wrap());
                });
            }
            ui.add_space(8.0);
        }
        ui.add_space(120.0);
    }

    /// Quick switcher, command palette and the template / canvas pickers.
    fn palette_ui(&mut self, ctx: &egui::Context, p: &Pal, acts: &mut Vec<Act>) {
        let Some((kind, mut q, mut sel)) = self.palette.take() else { return };
        let mut keep = true;
        let tf = self.template_folder.trim_matches('/').to_lowercase();
        let items: Vec<(String, String, Act)> = match kind {
            PKind::SaveWorkspace | PKind::Workspaces => {
                let mut v: Vec<(String, String, Act)> = self
                    .workspaces
                    .keys()
                    .filter(|n| md::fuzzy(&q, n).is_some())
                    .map(|n| {
                        let act = if kind == PKind::Workspaces { Act::LoadWorkspace(n.clone()) } else { Act::SaveWorkspace(n.clone()) };
                        (n.clone(), if *n == self.workspace { "current".into() } else { String::new() }, act)
                    })
                    .collect();
                if kind == PKind::SaveWorkspace && !q.trim().is_empty() && !self.workspaces.contains_key(q.trim()) {
                    v.insert(0, (format!("Save as “{}”", q.trim()), "Enter".into(), Act::SaveWorkspace(q.trim().to_string())));
                }
                if v.is_empty() {
                    v.push(("No saved layouts yet — use “Workspaces: Save layout…”".into(), String::new(), Act::Palette(PKind::SaveWorkspace)));
                }
                v
            }
            PKind::MoveTo => {
                let cur = self.current().unwrap_or_default();
                let here = cur.parent().map(Path::to_path_buf).unwrap_or_default();
                let mut v: Vec<(usize, (String, String, Act))> = std::iter::once(PathBuf::new())
                    .chain(self.folders.iter().cloned())
                    .filter(|f| *f != here && !f.starts_with(&cur))
                    .filter_map(|f| {
                        let shown = if f.as_os_str().is_empty() { "/".to_string() } else { rel_str(&f) };
                        md::fuzzy(&q, &shown).map(|s| (s, (shown, String::new(), Act::Move(cur.clone(), f))))
                    })
                    .collect();
                v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.0.to_lowercase().cmp(&b.1.0.to_lowercase())));
                v.into_iter().map(|(_, x)| x).collect()
            }
            PKind::Commands => {
                let mut v: Vec<(usize, (&str, String, Act))> = commands().into_iter().filter_map(|c| md::fuzzy(&q, crate::i18n::tr(c.0)).or_else(|| md::fuzzy(&q, c.0)).map(|s| (s, c))).collect();
                // best match first; equal matches (and an empty search) in alphabetical order
                v.sort_by(|(sa, a), (sb, b)| sa.cmp(sb).then_with(|| crate::i18n::tr(a.0).to_lowercase().cmp(&crate::i18n::tr(b.0).to_lowercase())));
                v.into_iter().map(|(_, (n, k, a))| (crate::i18n::tr(n).to_string(), k, a)).collect()
            }
            _ => {
                let pool: Vec<(String, PathBuf)> = match kind {
                    PKind::Templates => self.notes.iter().filter(|n| rel_str(&n.rel).to_lowercase().starts_with(&format!("{tf}/"))).map(|n| (n.name.clone(), n.rel.clone())).collect(),
                    PKind::Merge => self.notes.iter().map(|n| (n.name.clone(), n.rel.clone())).collect(),
                    PKind::CanvasNote => self.notes.iter().map(|n| (n.name.clone(), n.rel.clone())).chain(self.files.iter().filter(|f| md::is_image(&rel_str(f))).map(|f| (rel_str(f), f.clone()))).collect(),
                    _ => self.notes.iter().map(|n| (n.name.clone(), n.rel.clone())).chain(self.files.iter().map(|f| (f.file_name().unwrap_or_default().to_string_lossy().into_owned(), f.clone()))).collect(),
                };
                let mut v: Vec<(usize, (String, PathBuf))> = pool.into_iter().filter_map(|(n, r)| fuzzy_rank(&q, &n, &r).map(|s| (s, (n, r)))).collect();
                v.sort_by_key(|(s, _)| *s);
                let mut items: Vec<_> = v
                    .into_iter()
                    .take(60)
                    .map(|(_, (n, r))| {
                        let folder = r.parent().map(rel_str).unwrap_or_default();
                        let act = match kind {
                            PKind::Templates => Act::InsertTemplate(r.clone()),
                            PKind::CanvasNote => Act::CanvasAddNote(r.clone()),
                            PKind::Merge => Act::MergeInto(r.clone()),
                            _ => Act::Open(r.clone(), false),
                        };
                        (n, folder, act)
                    })
                    .collect();
                if kind == PKind::Switcher && !q.trim().is_empty() && self.resolve(&q).is_none() {
                    items.push((format!("Create “{}”", q.trim()), "Enter".into(), Act::OpenLink(q.trim().to_string())));
                }
                if kind == PKind::Templates && items.is_empty() && q.is_empty() {
                    items.push((format!("No templates in folder “{}” — add notes there.", self.template_folder), String::new(), Act::Settings));
                }
                items
            }
        };
        // only a keyboard move (or a new search) brings the highlighted row into view,
        // so scrolling the list with the mouse or trackpad stays where it is
        let mut moved = false;
        ctx.input(|i| {
            if i.key_pressed(Key::ArrowDown) {
                sel += 1;
                moved = true;
            }
            if i.key_pressed(Key::ArrowUp) {
                sel = sel.saturating_sub(1);
                moved = true;
            }
            if i.key_pressed(Key::Escape) {
                keep = false;
            }
        });
        sel = sel.min(items.len().saturating_sub(1));
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let hint = match kind {
            PKind::Switcher => "Find or create a note…",
            PKind::Commands => "Select a command…",
            PKind::Templates => "Select a template…",
            PKind::CanvasNote => "Choose a file for the canvas…",
            PKind::Merge => "Merge the current file into…",
            PKind::MoveTo => "Move the file to a folder…",
            PKind::SaveWorkspace => "Name of the layout to save…",
            PKind::Workspaces => "Load a saved layout…",
        };
        // a large panel like the original: wide, most of the window high, roomy rows
        let screen = ctx.content_rect();
        let w = (screen.width() * 0.62).clamp(420.0, 720.0);
        let list_h = (screen.height() - 90.0 - 120.0).max(200.0);
        let frame = egui::Frame::new().fill(p.bg).stroke(Stroke::new(1.0, p.border)).corner_radius(12.0).shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(110) });
        let resp = egui::Window::new("palette").title_bar(false).resizable(false).frame(frame).fixed_size([w, 0.0]).anchor(Align2::CENTER_TOP, [0.0, 90.0]).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let before = q.clone();
            egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 14, top: 14, bottom: 14 }).show(ui, |ui| {
                ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut q).hint_text(crate::i18n::tr(hint)).desired_width(ui.available_width() - 34.0).font(FontId::proportional(18.0)).frame(egui::Frame::NONE).margin(Vec2::new(0.0, 4.0)));
                    r.request_focus();
                    // clear button: empties the field, or closes when it is already empty
                    let (xr, xresp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    let c = xr.center();
                    ui.painter().circle_filled(c, 11.0, if xresp.hovered() { p.text } else { p.muted });
                    icons::draw(ui.painter(), Rect::from_center_size(c, Vec2::splat(12.0)), "close", p.bg);
                    if xresp.on_hover_text(crate::i18n::tr("Clear")).clicked() {
                        if q.is_empty() {
                            keep = false;
                        }
                        q.clear();
                    }
                });
            });
            ui.painter().hline(ui.min_rect().x_range(), ui.min_rect().bottom(), Stroke::new(1.0, p.border));
            if q != before {
                sel = 0;
                moved = true;
            }
            egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 6, top: 8, bottom: 8 }).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(list_h).min_scrolled_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(w - 16.0);
                    if items.is_empty() {
                        ui.add_space(10.0);
                        ui.label(RichText::new(crate::i18n::tr("No matches.")).size(15.0).color(p.muted));
                        ui.add_space(10.0);
                    }
                    for (i, (name, extra, act)) in items.iter().enumerate() {
                        let (rr, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 8.0, 34.0), Sense::click());
                        if i == sel || resp.hovered() {
                            ui.painter().rect_filled(rr, 6.0, p.hover);
                        }
                        let mut job = LayoutJob::simple_singleline(name.clone(), FontId::proportional(16.0), p.text);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(rr.width() - 140.0);
                        let g = ui.painter().layout_job(job);
                        ui.painter().galley(Pos2::new(rr.left() + 14.0, rr.center().y - g.size().y / 2.0), g, p.text);
                        if !extra.is_empty() {
                            if kind == PKind::Commands {
                                // shortcut as a small key pill: "⌘ N"
                                let keys: String = extra.chars().map(|c| c.to_string()).collect::<Vec<_>>().join(" ");
                                let keys = if keys.contains('+') { extra.clone() } else { keys };
                                let kg = ui.painter().layout_no_wrap(keys, FontId::proportional(13.0), p.muted);
                                let pill = Rect::from_center_size(Pos2::new(rr.right() - 14.0 - kg.size().x / 2.0 - 8.0, rr.center().y), kg.size() + Vec2::new(16.0, 8.0));
                                ui.painter().rect_filled(pill, 8.0, if i == sel { p.border } else { p.hover });
                                ui.painter().galley(pill.center() - kg.size() / 2.0, kg, p.muted);
                            } else {
                                ui.painter().text(rr.right_center() - Vec2::new(14.0, 0.0), Align2::RIGHT_CENTER, extra, FontId::proportional(13.0), p.faint);
                            }
                        }
                        if i == sel && moved {
                            resp.scroll_to_me(None);
                        }
                        if resp.clicked() || (enter && i == sel) {
                            acts.push(act.clone());
                            keep = false;
                        }
                    }
                });
            });
        });
        if let Some(r) = resp {
            if ctx.input(|i| i.pointer.any_click()) && !r.response.contains_pointer() {
                keep = false;
            }
        }
        if keep {
            self.palette = Some((kind, q, sel));
        }
    }
}

impl App {
    fn apply_vault_actions(&mut self, vault: Option<&Path>, actions: Vec<Act>, ctx: &egui::Context) {
        for action in actions {
            if self.vault.as_deref() != vault {
                break; // the remaining actions came from the view of the previous vault
            }
            self.apply(action, ctx);
        }
    }
}

#[cfg(test)]
mod vault_action_tests {
    use super::*;

    #[test]
    fn switch_drops_a_rename_already_queued_by_the_old_editor() {
        let (one, mut app) = extras::review_tests::Vault::open("frame-rename-one", &[("Plan.md", b"one")]);
        let (two, _) = extras::review_tests::Vault::open("frame-rename-two", &[("Plan.md", b"two")]);
        let actions = vec![Act::SwitchVault(two.0.clone()), Act::Rename("Plan.md".into(), "Other".into())];
        app.apply_vault_actions(Some(&one.0), actions, &egui::Context::default());
        assert_eq!(app.vault, Some(two.0.clone()));
        assert_eq!(fs::read(two.0.join("Plan.md")).unwrap(), b"two");
        assert!(!two.0.join("Other.md").exists());
    }
}
