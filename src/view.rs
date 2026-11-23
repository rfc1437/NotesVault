//! The window layout: title bar with tabs, ribbon, sidebars, note area, status bar, pickers.
use super::*;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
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
                    sys::save_png(&path, &img);
                    *done.lock().unwrap() = true;
                });
            }
            if *self.shot_done.lock().unwrap() || *frames > 900 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }

        // autosave shortly after the last keystroke
        if let Some((_, t)) = &self.dirty {
            if t.elapsed() > Duration::from_millis(400) {
                self.flush();
            } else {
                ctx.request_repaint_after(Duration::from_millis(400));
            }
        }

        if self.vault.is_none() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg)).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.3);
                    ui.label(RichText::new("◆").size(52.0).color(p.accent));
                    ui.label(bold(RichText::new("Notizen").size(28.0)));
                    ui.label(RichText::new("Deine Notizen sind einfache Markdown-Dateien in einem Ordner deiner Wahl.").color(p.muted));
                    ui.add_space(20.0);
                    if ui.add(egui::Button::new(RichText::new("Ordner als Tresor öffnen oder anlegen …").size(15.0).color(Color32::WHITE)).fill(p.accent).min_size(Vec2::new(0.0, 34.0))).clicked() {
                        acts.push(Act::OpenVault);
                    }
                });
            });
            for a in acts {
                self.apply(a, &ctx);
            }
            return;
        }

        // menu bar clicks
        let picked: Vec<String> = std::mem::take(&mut *self.menu_q.lock().unwrap());
        for id in picked {
            self.menu_command(&id, &ctx, &mut acts);
        }

        // keyboard shortcuts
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
            (cmd | Modifiers::ALT, Key::ArrowLeft, Act::Back),
            (cmd | Modifiers::ALT, Key::ArrowRight, Act::Forward),
        ] {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k))) {
                acts.push(a);
            }
        }

        // files dropped onto the window become attachments
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for src in dropped {
            if let Some(rel) = self.import_file(&src) {
                self.rescan();
                let name = rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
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
                let name = rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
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
                    menu::egui_menu(ui, &self.menu_q);
                }
                if icon_btn(ui, "files", "Dateien", self.left && self.left_view == LeftView::Files, &p) {
                    self.left = true;
                    self.left_view = LeftView::Files;
                }
                if icon_btn(ui, "search", "Suche", self.left && self.left_view == LeftView::Search, &p) {
                    acts.push(Act::Search(String::new()));
                }
                if icon_btn(ui, "bookmark", "Lesezeichen", self.left && self.left_view == LeftView::Bookmarks, &p) {
                    self.left = true;
                    self.left_view = LeftView::Bookmarks;
                }
                let x = ui.cursor().left() - full.left();
                ui.add_space((split - 36.0 - x).max(0.0));
                if icon_btn(ui, "sidebar-l", "Linke Seitenleiste ein-/ausblenden", false, &p) {
                    acts.push(Act::ToggleLeft);
                }
                ui.add_space(8.0);
                // tabs
                let tabs_w = (full.right() - ui.cursor().left() - 80.0).max(100.0);
                let tw = (tabs_w / self.tabs.len().max(1) as f32).clamp(60.0, 230.0);
                for (i, t) in self.tabs.iter().enumerate() {
                    let title = match &t.tab {
                        Tab::Note(r) | Tab::Canvas(r) | Tab::File(r) => r.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                        Tab::Graph => "Graphansicht".into(),
                        Tab::Empty => "Neuer Tab".into(),
                    };
                    let on = i == self.active;
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(tw, 38.0), Sense::click());
                    let tr = Rect::from_min_max(Pos2::new(r.left(), r.top() + 4.0), r.max);
                    if on {
                        ui.painter().rect(tr, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, p.bg, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                        ui.painter().hline(tr.x_range().shrink(1.0), tr.bottom() - 0.5, Stroke::new(2.0, p.bg));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(tr.shrink(3.0), 6.0, p.hover);
                    }
                    let mut job = LayoutJob::simple_singleline(title, FontId::proportional(13.5), if on { p.text } else { p.muted });
                    job.wrap = egui::text::TextWrapping::truncate_at_width(tw - 44.0);
                    let g = ui.painter().layout_job(job);
                    ui.painter().galley(Pos2::new(tr.left() + 14.0, tr.center().y - g.size().y / 2.0), g, p.text);
                    let xr = Rect::from_center_size(Pos2::new(tr.right() - 16.0, tr.center().y), Vec2::splat(18.0));
                    let xresp = ui.interact(xr, Id::new(("tabclose", i)), Sense::click());
                    if on || resp.hovered() || xresp.hovered() {
                        if xresp.hovered() {
                            ui.painter().rect_filled(xr, 4.0, p.hover);
                        }
                        ui.painter().text(xr.center(), Align2::CENTER_CENTER, "×", FontId::proportional(16.0), p.muted);
                    }
                    if xresp.clicked() || resp.middle_clicked() {
                        acts.push(Act::CloseTab(i));
                    } else if resp.clicked() {
                        acts.push(Act::SelectTab(i));
                    }
                }
                if icon_btn(ui, "plus", "Neuer Tab", false, &p) {
                    acts.push(Act::NewTab);
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(6.0);
                    if icon_btn(ui, "sidebar-r", "Rechte Seitenleiste ein-/ausblenden", self.right, &p) {
                        acts.push(Act::ToggleRight);
                    }
                });
            });
        });

        // ---- ribbon ----
        egui::Panel::left("ribbon").exact_size(37.0).resizable(false).frame(egui::Frame::new().fill(p.side).inner_margin(egui::Margin { left: 4, right: 4, top: 10, bottom: 10 })).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (icon, tip, a) in [
                ("switcher", "Schnellwechsler öffnen", Act::Palette(PKind::Switcher)),
                ("graph", "Graphansicht öffnen", Act::Graph),
                ("canvas", "Neue Leinwand erstellen", Act::NewCanvas),
                ("calendar", "Heutige tägliche Notiz öffnen", Act::Daily),
                ("template", "Vorlage einfügen", Act::Palette(PKind::Templates)),
                ("terminal", "Befehlspalette öffnen", Act::Palette(PKind::Commands)),
            ] {
                if icon_btn(ui, icon, tip, false, &p) {
                    acts.push(a);
                }
            }
        });

        // ---- left sidebar ----
        if self.left {
            let r = egui::Panel::left("left").default_size(290.0).size_range(180.0..=520.0).frame(egui::Frame::new().fill(p.side)).show(ui, |ui| {
                egui::Panel::bottom("vaultbar").exact_size(44.0).show_separator_line(false).frame(egui::Frame::new().fill(p.side).inner_margin(egui::Margin::symmetric(12, 6))).show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        let vname = self.vault.as_ref().and_then(|v| v.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        let r = ui.add(egui::Button::new(bold(RichText::new(format!("      {vname}")).size(14.5))).frame(false));
                        icons::draw(ui.painter(), Rect::from_center_size(r.rect.left_center() + Vec2::new(6.0, 0.0), Vec2::splat(16.0)), "updown", p.muted);
                        if r.on_hover_text("Anderen Tresor öffnen").clicked() {
                            acts.push(Act::OpenVault);
                        }
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if icon_btn(ui, "gear", "Einstellungen", false, &p) {
                                acts.push(Act::Settings);
                            }
                            if icon_btn(ui, "help", "Befehle anzeigen", false, &p) {
                                acts.push(Act::Palette(PKind::Commands));
                            }
                        });
                    });
                });
                egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 8, bottom: 0 })).show(ui, |ui| match self.left_view {
                    LeftView::Files => {
                        ui.horizontal(|ui| {
                            ui.add_space(((ui.available_width() - 4.0 * 32.0) / 2.0).max(0.0));
                            if icon_btn(ui, "new-note", "Neue Notiz", false, &p) {
                                acts.push(Act::NewNote(PathBuf::new()));
                            }
                            if icon_btn(ui, "folder-plus", "Neuer Ordner", false, &p) {
                                acts.push(Act::NewFolder(PathBuf::new()));
                            }
                            if icon_btn(ui, "canvas", "Neue Leinwand", false, &p) {
                                acts.push(Act::NewCanvas);
                            }
                            if icon_btn(ui, "collapse", "Alle ein-/ausklappen", false, &p) {
                                acts.push(Act::CollapseAll);
                            }
                        });
                        ui.add_space(10.0);
                        egui::ScrollArea::vertical().id_salt("tree").auto_shrink(false).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            self.file_tree(ui, Path::new(""), 0, &mut acts, &p);
                            let rest = ui.allocate_response(Vec2::new(ui.available_width(), ui.available_height().max(40.0)), Sense::click());
                            rest.context_menu(|ui| {
                                if ui.button("Neue Notiz").clicked() {
                                    acts.push(Act::NewNote(PathBuf::new()));
                                    ui.close();
                                }
                                if ui.button("Neuer Ordner").clicked() {
                                    acts.push(Act::NewFolder(PathBuf::new()));
                                    ui.close();
                                }
                            });
                        });
                    }
                    LeftView::Bookmarks => {
                        let vk = self.vault_key();
                        let cur = self.current();
                        let marks: Vec<PathBuf> = self.bookmarks.iter().filter(|(bv, _)| *bv == vk).map(|(_, r)| PathBuf::from(r)).collect();
                        if marks.is_empty() {
                            ui.add_space(6.0);
                            ui.label(RichText::new("Noch keine Lesezeichen. Über ⋯ oben rechts in einer Notiz setzt du eins.").color(p.faint));
                        }
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for rel in marks {
                            let name = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                            let r = tree_row(ui, 0, &name, "", None, cur.as_ref() == Some(&rel), &p);
                            if r.clicked() {
                                acts.push(Act::Open(rel.clone(), ui.input(|i| i.modifiers.command)));
                            }
                            r.context_menu(|ui| {
                                if ui.button("In neuem Tab öffnen").clicked() {
                                    acts.push(Act::Open(rel.clone(), true));
                                    ui.close();
                                }
                                if ui.button("Lesezeichen entfernen").clicked() {
                                    acts.push(Act::ToggleBookmark(rel.clone()));
                                    ui.close();
                                }
                            });
                        }
                    }
                    LeftView::Search => {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Suchen …").desired_width(f32::INFINITY).margin(Vec2::new(8.0, 6.0)));
                        if self.focus_search {
                            r.request_focus();
                            self.focus_search = false;
                        }
                        ui.add_space(8.0);
                        let q = self.search.to_lowercase();
                        if q.is_empty() {
                            ui.label(RichText::new("Tipp: #tag findet Notizen mit diesem Tag.").color(p.faint));
                            return;
                        }
                        egui::ScrollArea::vertical().id_salt("search").auto_shrink(false).show(ui, |ui| {
                            let mut total = 0;
                            for n in &self.notes {
                                let hits: Vec<&str> = n.text.lines().filter(|l| l.to_lowercase().contains(&q)).collect();
                                if hits.is_empty() && !n.name.to_lowercase().contains(&q) {
                                    continue;
                                }
                                total += 1;
                                if ui.add(egui::Label::new(bold(RichText::new(&n.name).size(14.0))).sense(Sense::click())).clicked() {
                                    acts.push(Act::Open(n.rel.clone(), false));
                                }
                                for h in hits.iter().take(3) {
                                    let h: String = h.trim().chars().take(140).collect();
                                    egui::Frame::new().fill(p.bg).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        if ui.add(egui::Label::new(RichText::new(h).size(12.5).color(p.muted)).sense(Sense::click())).clicked() {
                                            acts.push(Act::Open(n.rel.clone(), false));
                                        }
                                    });
                                }
                                ui.add_space(8.0);
                            }
                            if total == 0 {
                                ui.label(RichText::new("Keine Treffer.").color(p.muted));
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
                    for (v, icon, tip) in [(RightView::Backlinks, "backlinks", "Rückverweise"), (RightView::Outgoing, "outgoing", "Ausgehende Links"), (RightView::Tags, "tags", "Tags"), (RightView::Outline, "outline", "Gliederung")] {
                        if icon_btn(ui, icon, tip, self.right_view == v, &p) {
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
                        ui.label(bold(RichText::new(format!("Verlinkte Erwähnungen  {}", back.len()))));
                        ui.add_space(4.0);
                        for n in &back {
                            if ui.add(egui::Label::new(RichText::new(&n.name).color(p.accent)).sense(Sense::click())).clicked() {
                                acts.push(Act::Open(n.rel.clone(), false));
                            }
                            for l in n.text.lines().filter(|l| md::wikilinks(l).iter().any(|(t, _)| self.resolve(t).as_ref() == Some(&cur.rel))).take(2) {
                                ui.label(RichText::new(l.trim().chars().take(140).collect::<String>()).size(12.5).color(p.muted));
                            }
                            ui.add_space(6.0);
                        }
                        ui.add_space(10.0);
                        let lname = cur.name.to_lowercase();
                        let unl: Vec<&Note> = self.notes.iter().filter(|o| o.rel != cur.rel && o.text.to_lowercase().contains(&lname) && !back.iter().any(|b| b.rel == o.rel)).collect();
                        ui.label(bold(RichText::new(format!("Unverlinkte Erwähnungen  {}", unl.len()))));
                        for n in unl {
                            if ui.add(egui::Label::new(RichText::new(&n.name)).sense(Sense::click())).clicked() {
                                acts.push(Act::Open(n.rel.clone(), false));
                            }
                        }
                    }
                    RightView::Outgoing => {
                        let Some(cur) = cur else { return };
                        ui.label(bold(RichText::new("Ausgehende Links")));
                        ui.add_space(4.0);
                        let mut seen = vec![];
                        for l in &cur.links {
                            if seen.contains(l) {
                                continue;
                            }
                            seen.push(l.clone());
                            let exists = self.resolve(l).is_some();
                            let txt = RichText::new(if exists { l.clone() } else { format!("{l}  (noch nicht erstellt)") }).color(if exists { p.accent } else { p.muted });
                            if ui.add(egui::Label::new(txt).sense(Sense::click())).clicked() {
                                acts.push(Act::OpenLink(l.clone()));
                            }
                        }
                    }
                    RightView::Outline => {
                        let Some(cur) = cur else { return };
                        if cur.headings.is_empty() {
                            ui.label(RichText::new("Keine Überschriften in dieser Notiz.").color(p.muted));
                        }
                        for (i, (lvl, h)) in cur.headings.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.add_space((*lvl as f32 - 1.0) * 14.0);
                                if ui.add(egui::Label::new(RichText::new(h)).sense(Sense::click())).clicked() {
                                    acts.push(Act::ScrollTo(i));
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
                            ui.label(RichText::new("Noch keine Tags. Schreibe #tag in eine Notiz.").color(p.muted));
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
            // navigation row: back / forward, breadcrumb, view toggle, more
            ui.horizontal(|ui| {
                ui.set_height(40.0);
                ui.add_space(10.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                if icon_btn(ui, "back", "Zurück", false, &p) {
                    acts.push(Act::Back);
                }
                if icon_btn(ui, "forward", "Vorwärts", false, &p) {
                    acts.push(Act::Forward);
                }
                ui.add_space(12.0);
                if let Some(cur) = self.current() {
                    for f in cur.parent().into_iter().flat_map(|p| p.components()) {
                        ui.label(RichText::new(f.as_os_str().to_string_lossy()).size(14.5).color(p.muted));
                        ui.label(RichText::new(" / ").size(14.5).color(p.faint));
                    }
                    ui.label(RichText::new(cur.file_stem().unwrap_or_default().to_string_lossy()).size(14.5));
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(10.0);
                    if let Some(cur) = self.current() {
                        icon_menu(ui, "more", "Weitere Optionen", &p, |ui| {
                            if let Tab::Note(_) = tab {
                                for (m, l) in [(Mode::Live, "Live-Vorschau"), (Mode::Source, "Quelltextmodus"), (Mode::Reading, "Leseansicht")] {
                                    if ui.radio(mode == m, l).clicked() {
                                        acts.push(Act::SetMode(m));
                                        ui.close();
                                    }
                                }
                                ui.separator();
                                if ui.button("Vorlage einfügen").clicked() {
                                    acts.push(Act::Palette(PKind::Templates));
                                    ui.close();
                                }
                            }
                            let bm = if self.bookmarked(&cur) { "Lesezeichen entfernen" } else { "Lesezeichen setzen" };
                            if ui.button(bm).clicked() {
                                acts.push(Act::ToggleBookmark(cur.clone()));
                                ui.close();
                            }
                            if ui.button("Umbenennen …").clicked() {
                                acts.push(Act::StartRename(cur.clone()));
                                ui.close();
                            }
                            if ui.button("Löschen").clicked() {
                                acts.push(Act::AskDelete(cur.clone()));
                                ui.close();
                            }
                        });
                        if let Tab::Note(_) = tab {
                            let (icon, tip) = if mode == Mode::Reading { ("pencil", "Zur Bearbeitungsansicht wechseln") } else { ("book", "Zur Leseansicht wechseln") };
                            if icon_btn(ui, icon, &format!("{tip} ({})", key_hint("E")), false, &p) {
                                acts.push(Act::ToggleReading);
                            }
                        }
                    }
                });
            });

            let vault = self.vault.clone().unwrap_or_default();
            let size = self.font_size;
            match tab.clone() {
                Tab::Empty => {
                    ui.vertical_centered(|ui| {
                        ui.add_space(ui.available_height() * 0.3);
                        ui.label(RichText::new("Keine Datei geöffnet").size(22.0).color(p.muted));
                        ui.add_space(12.0);
                        for (t, a) in [
                            (format!("Neue Notiz erstellen ({})", key_hint("N")), Act::NewNote(PathBuf::new())),
                            (format!("Datei öffnen ({})", key_hint("O")), Act::Palette(PKind::Switcher)),
                            ("Graphansicht öffnen".to_string(), Act::Graph),
                            ("Schließen".to_string(), Act::CloseTab(usize::MAX)),
                        ] {
                            if ui.add(egui::Label::new(RichText::new(t).size(15.0).color(p.accent)).sense(Sense::click())).clicked() {
                                acts.push(a);
                            }
                            ui.add_space(4.0);
                        }
                    });
                }
                Tab::Graph => self.graph(ui, &mut acts, &p),
                Tab::File(rel) => {
                    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(20.0);
                            ui.add(egui::Image::new(format!("file://{}", vault.join(&rel).display())).max_width(ui.available_width() - 40.0));
                        });
                    });
                }
                Tab::Canvas(rel) => {
                    let notes = std::mem::take(&mut self.notes);
                    let files = std::mem::take(&mut self.files);
                    let mut outs = vec![];
                    {
                        let resolve = |t: &str| resolve_in(&notes, &files, t);
                        let rx = Rx { p: &p, size, vault: &vault, resolve: &resolve, depth: 0 };
                        let note_text = |f: &str| notes.iter().find(|n| rel_str(&n.rel) == f).map(|n| n.text.clone());
                        if let Some(view) = self.canvases.get_mut(&rel) {
                            outs = canvas::show(ui, view, &rx, &note_text);
                            if view.dirty && !ui.input(|i| i.pointer.any_down()) {
                                view.dirty = false;
                                if let Ok(s) = serde_json::to_string_pretty(&view.doc) {
                                    let _ = fs::write(vault.join(&rel), s);
                                }
                            }
                        }
                    }
                    self.notes = notes;
                    self.files = files;
                    for o in outs {
                        match o {
                            canvas::Out::OpenFile(f) => acts.push(Act::Open(PathBuf::from(f), true)),
                            canvas::Out::AddNote(pos) => {
                                self.canvas_pos = pos;
                                acts.push(Act::Palette(PKind::CanvasNote));
                            }
                        }
                    }
                }
                Tab::Note(rel) => self.note_view(ui, &rel, mode, &vault, &p, &mut acts),
            }
        });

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
                            if ui.add(egui::Label::new(s(format!("{back} Rückverweise"))).sense(Sense::click())).clicked() {
                                acts.push(Act::ToggleRight);
                            }
                            ui.add_space(8.0);
                            let icon = match mode {
                                Mode::Live => "pencil",
                                Mode::Source => "terminal",
                                Mode::Reading => "book",
                            };
                            let tip = "Ansicht wechseln: Live-Vorschau → Quelltextmodus → Leseansicht";
                            if icon_btn(ui, icon, tip, false, &p) {
                                acts.push(Act::SetMode(match mode {
                                    Mode::Live => Mode::Source,
                                    Mode::Source => Mode::Reading,
                                    Mode::Reading => Mode::Live,
                                }));
                            }
                            ui.add_space(8.0);
                            ui.label(s(format!("{} Wörter", de(words))));
                            ui.add_space(6.0);
                            ui.label(s(format!("{} Zeichen", de(chars))));
                        });
                    });
                });
            }
        }

        self.palette_ui(&ctx, &p, &mut acts);

        // ---- delete confirmation ----
        if let Some(rel) = self.confirm_delete.clone() {
            let mut go = false;
            let m = egui::Modal::new(Id::new("delete")).show(&ctx, |ui| {
                ui.set_width(340.0);
                ui.label(bold(RichText::new("Datei löschen").size(17.0)));
                ui.add_space(8.0);
                ui.label(format!("„{}“ in den Papierkorb des Tresors verschieben?", rel_str(&rel)));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Löschen").color(Color32::WHITE)).fill(Color32::from_rgb(0xc0, 0x39, 0x2b))).clicked() {
                        go = true;
                    }
                    if ui.button("Abbrechen").clicked() {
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

        if self.settings {
            self.settings_ui(&ctx, &p, &mut acts);
        }
        // an Insert from the menu with no editor open: add it at the end of the note
        if let Some(complete::EditOp::Insert(s)) = self.edit_op.take() {
            if let Tab::Note(rel) = self.tab() {
                self.insert_text(&rel, &s.replace('\u{0}', ""));
            }
        }
        if self.help {
            let m = egui::Modal::new(Id::new("help")).show(&ctx, |ui| {
                ui.set_width(460.0);
                ui.label(bold(RichText::new("Tastenkürzel").size(18.0)));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                        for (name, keys, _) in commands() {
                            ui.label(name);
                            ui.label(RichText::new(keys).color(p.muted));
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(8.0);
                if ui.button("Schließen").clicked() {
                    self.help = false;
                }
            });
            if m.should_close() {
                self.help = false;
            }
        }

        for a in acts {
            self.apply(a, &ctx);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.flush();
        if self.shot.is_some() {
            return;
        }
        if let Some(v) = &self.vault {
            storage.set_string("vault", v.to_string_lossy().into_owned());
            // open tabs of this vault, restored on the next start
            storage.set_string(&format!("session:{}", v.to_string_lossy()), self.session());
        }
        storage.set_string("dark", self.dark.to_string());
        storage.set_string("font", self.font_size.to_string());
        storage.set_string("readable", self.readable.to_string());
        storage.set_string("source", (self.default_mode == Mode::Source).to_string());
        storage.set_string("reading", self.default_reading.to_string());
        storage.set_string("templates", self.template_folder.clone());
        storage.set_string("attach", self.attach_folder.clone());
        storage.set_string("bookmarks", self.bookmarks.iter().map(|(v, r)| format!("{v}\t{r}")).collect::<Vec<_>>().join("\n"));
    }

    fn on_exit(&mut self) {
        self.flush();
    }
}

impl App {
    fn note_view(&mut self, ui: &mut egui::Ui, rel: &Path, mode: Mode, vault: &Path, p: &Pal, acts: &mut Vec<Act>) {
        let rel = rel.to_path_buf();
        if self.title_for.as_ref() != Some(&rel) {
            self.title_for = Some(rel.clone());
            self.title_buf = rel.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }
        let size = self.font_size;
        let avail = ui.available_width();
        let width = if self.readable { 700.0f32.min(avail - 48.0) } else { avail - 80.0 };
        let side = ((avail - width) / 2.0).max(16.0);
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
                    let tr = ui.add(egui::TextEdit::singleline(&mut self.title_buf).frame(egui::Frame::NONE).margin(Vec2::ZERO).desired_width(f32::INFINITY).layouter(&mut lay));
                    if self.focus_title {
                        tr.request_focus();
                        self.focus_title = false;
                    }
                    if tr.lost_focus() {
                        acts.push(Act::Rename(rel.clone(), self.title_buf.clone()));
                    }
                    ui.add_space(12.0);
                    let mut clicks = vec![];
                    match mode {
                        Mode::Reading => {
                            let text = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                            let lines: Vec<&str> = text.split('\n').collect();
                            let resolve = |t: &str| self.resolve(t);
                            let rx = Rx { p, size, vault, resolve: &resolve, depth: 0 };
                            let mut h = 0;
                            md::render(ui, &lines, 0, &rx, &mut clicks, &mut h, scroll_to);
                            ui.add_space(200.0);
                        }
                        Mode::Live => {
                            let notes = self.notes.clone();
                            let files = self.files.clone();
                            let resolve = |t: &str| resolve_in(&notes, &files, t);
                            let rx = Rx { p, size, vault, resolve: &resolve, depth: 0 };
                            self.live_preview(ui, &rel, &rx, acts, &mut clicks, scroll_to);
                        }
                        Mode::Source => {
                            let names = self.link_names();
                            let mut text = self.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                            let mut ac = std::mem::take(&mut self.ac);
                            let mut op = self.edit_op.take();
                            let (_, ch) = complete::editor(ui, Id::new(("src", &rel)), &mut text, 30, size, p, &names, &mut ac, false, None, &mut op);
                            self.edit_op = op;
                            self.ac = ac;
                            if ch {
                                self.set_text(&rel, text);
                            }
                            ui.add_space(200.0);
                        }
                    }
                    for c in clicks {
                        acts.push(match c {
                            Click::Link(t) => Act::OpenLink(t),
                            Click::Tag(t) => Act::Search(t),
                            Click::Task(l) => Act::ToggleTask(l),
                        });
                    }
                });
            });
        });
    }

    /// Quick switcher, command palette and the template / canvas pickers.
    fn palette_ui(&mut self, ctx: &egui::Context, p: &Pal, acts: &mut Vec<Act>) {
        let Some((kind, mut q, mut sel)) = self.palette.take() else { return };
        let mut keep = true;
        let tf = self.template_folder.trim_matches('/').to_lowercase();
        let items: Vec<(String, String, Act)> = match kind {
            PKind::Commands => {
                let mut v: Vec<(usize, (&str, String, Act))> = commands().into_iter().filter_map(|c| md::fuzzy(&q, c.0).map(|s| (s, c))).collect();
                v.sort_by_key(|(s, _)| *s);
                v.into_iter().map(|(_, (n, k, a))| (n.to_string(), k, a)).collect()
            }
            _ => {
                let pool: Vec<(String, PathBuf)> = match kind {
                    PKind::Templates => self.notes.iter().filter(|n| rel_str(&n.rel).to_lowercase().starts_with(&format!("{tf}/"))).map(|n| (n.name.clone(), n.rel.clone())).collect(),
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
                            _ => Act::Open(r.clone(), false),
                        };
                        (n, folder, act)
                    })
                    .collect();
                if kind == PKind::Switcher && !q.trim().is_empty() && self.resolve(&q).is_none() {
                    items.push((format!("„{}“ erstellen", q.trim()), "Enter".into(), Act::OpenLink(q.trim().to_string())));
                }
                if kind == PKind::Templates && items.is_empty() && q.is_empty() {
                    items.push((format!("Keine Vorlagen im Ordner „{}“ – lege dort Notizen an.", self.template_folder), String::new(), Act::Settings));
                }
                items
            }
        };
        ctx.input(|i| {
            if i.key_pressed(Key::ArrowDown) {
                sel += 1;
            }
            if i.key_pressed(Key::ArrowUp) {
                sel = sel.saturating_sub(1);
            }
            if i.key_pressed(Key::Escape) {
                keep = false;
            }
        });
        sel = sel.min(items.len().saturating_sub(1));
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let hint = match kind {
            PKind::Switcher => "Datei suchen oder erstellen …",
            PKind::Commands => "Befehl auswählen …",
            PKind::Templates => "Vorlage auswählen …",
            PKind::CanvasNote => "Datei für die Leinwand wählen …",
        };
        let resp = egui::Window::new("palette").title_bar(false).resizable(false).fixed_size([560.0, 0.0]).anchor(Align2::CENTER_TOP, [0.0, 90.0]).show(ctx, |ui| {
            let before = q.clone();
            let r = ui.add(egui::TextEdit::singleline(&mut q).hint_text(hint).desired_width(f32::INFINITY).font(FontId::proportional(16.0)).frame(egui::Frame::NONE).margin(Vec2::new(6.0, 8.0)));
            r.request_focus();
            if q != before {
                sel = 0;
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (i, (name, extra, act)) in items.iter().enumerate() {
                    let (rr, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
                    if i == sel || resp.hovered() {
                        ui.painter().rect_filled(rr, 5.0, p.hover);
                    }
                    ui.painter().text(rr.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(14.5), p.text);
                    ui.painter().text(rr.right_center() - Vec2::new(10.0, 0.0), Align2::RIGHT_CENTER, extra, FontId::proportional(12.5), p.faint);
                    if i == sel {
                        resp.scroll_to_me(None);
                    }
                    if resp.clicked() || (enter && i == sel) {
                        acts.push(act.clone());
                        keep = false;
                    }
                }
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
