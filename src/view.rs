//! The window layout: title bar with tabs, ribbon, sidebars, note area, status bar, pickers.
use super::*;

/// The app's own keyboard shortcuts (after the custom ones, `check_hotkeys`).
pub(crate) fn app_shortcuts() -> [(Modifiers, Key, Act); 14] {
    let cmd = Modifiers::COMMAND;
    [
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
    ]
}

/// The shortcuts of the menu the window handles itself: off macOS, where the menu is drawn
/// in the window, its own (bold, italic, …); everywhere Ctrl+Tab and Ctrl+Shift+Tab (the next
/// and the previous tab).
pub(crate) fn window_menu_shortcuts() -> Vec<(&'static str, Modifiers, Key)> {
    #[cfg(not(target_os = "macos"))]
    let mut all = menu::shortcuts();
    #[cfg(target_os = "macos")]
    let mut all = vec![];
    all.extend([
        ("prev_tab", Modifiers::CTRL | Modifiers::SHIFT, Key::Tab),
        ("next_tab", Modifiers::CTRL, Key::Tab),
    ]);
    all
}

impl eframe::App for App {
    /// Two fingers on a trackpad scroll at the speed set, and coast on when they lift
    /// (`scroll::Trackpad`). On Linux alone: macOS and Windows do that themselves.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // (the keys a base table cannot take yet wait, in order, and are given back here)
        self.base_keys_hook(ctx, raw);
        if cfg!(target_os = "linux") && self.trackpad.pass(raw, self.scroll_speed) {
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone()); // (for what is done between two frames: `save`)
        }
        #[cfg(target_os = "windows")]
        sys::fix_dpi_drag();
        let p = pal(self.dark);
        let mut acts: Vec<Act> = vec![];
        let mac = cfg!(target_os = "macos");
        // (once a frame: a frame egui draws twice, as it does for a new grid, is one frame)
        if let Some(m) = &mut self.frame_times
            && ctx.current_pass_index() == 0
        {
            m.record(frame.info().cpu_usage);
        }

        // screenshot mode: draw ~120 frames, then save and quit
        self.shot_git();
        if let Some((path, frames)) = &mut self.shot {
            *frames += 1;
            if *frames == 120 && self.shot_git.is_none() {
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

        // changes other programs made to the vault (the watcher thread wakes us for them), a
        // folder that could not be listed read again, and autosave shortly after the last
        // keystroke (`Core::tick`)
        #[cfg(not(test))]
        let now = Instant::now();
        #[cfg(test)]
        let now = crate::extras::review_tests::AUTOSAVE_NOW
            .get()
            .unwrap_or_else(Instant::now);
        self.core_call(|c, d| ((), c.tick(now, d)), Some(&ctx));
        self.release_diffs(&ctx);

        // quitting (the window's close button, the system's, Quit in the menu, "Try again"):
        // all is saved, and an edit that cannot be saved is kept in a draft; when even that
        // fails the window stays open, so the text is still there to copy. So it does where
        // the settings and the tabs cannot be written (the edits are safe by then): the user
        // is asked (`quit_ui`), and each further try to close saves again, and closes once
        // that works. A window that stays holds every edit and conflict as before (`try_quit`).
        // No try waits for another program that is writing the settings just now: the window
        // stays for that too, drawn and answering as ever, and closes once they are written
        // (`quit_ui`).
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quit_anyway
            && !self.try_quit().is_empty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }

        // notesvault:// links from the system or the command line. They are followed on the
        // vault manager as well, also before any vault was picked: a link names its vault.
        self.links.append(&mut sys::URLS.lock().unwrap());
        for u in std::mem::take(&mut self.links) {
            self.handle_uri(&u, &ctx);
        }

        // no vault yet, or "manage vaults" chosen: the vault manager fills the window
        if self.core.vault.root.is_none() || self.manage {
            self.vault_manager(ui, &p, &mut acts);
            self.vault_prefs_ui(&ctx, &p, &mut acts);
            // (a repository is cloned from here too: its form, and what the clone asks and says)
            self.git_outcomes();
            self.clone_ui(&ctx, &mut acts);
            self.sign_in_ui(&ctx, &mut acts);
            self.problem_ui(&ctx, &mut acts);
            for a in acts {
                self.apply(a, &ctx);
            }
            self.link_choice_ui(&ctx, &p);
            // what must not go unseen is shown on this screen, too: a file changed elsewhere,
            // a failed save, and the question before quitting with changes that are saved nowhere
            self.conflict_ui(&ctx, &p);
            self.error_ui(&ctx, &p);
            self.quit_ui(&ctx, &p);
            complete::forget_hidden(&ctx); // no editor is drawn here: their kept texts go
            self.sync_webviews(frame, &ctx); // no page was drawn: none is left standing over this screen
            return;
        }

        // menu bar clicks
        let picked: Vec<String> = std::mem::take(&mut *self.menu_q.lock().unwrap());
        for id in picked {
            self.menu_command(&id, &ctx, &mut acts);
        }

        md::set_find(self.find.as_ref().map_or("", |f| f.q.as_str()));
        complete::forget_hidden(&ctx);
        md::set_web_links(self.web_links);
        menu::sync(&self.menu_states());
        complete::set_substitutions(self.smart_quotes, self.smart_dashes, self.text_replace);
        if self
            .speech
            .as_mut()
            .is_some_and(|c| c.try_wait().ok().flatten().is_some())
        {
            self.speech = None;
        }

        // the editor's right-click menu uses the menu bar's commands
        if let Some(id) = complete::take_picked() {
            self.menu_command(id, &ctx, &mut acts);
        }

        // keyboard shortcuts: custom ones first
        self.check_hotkeys(&ctx, &mut acts);
        for (m, k, a) in app_shortcuts() {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k))) {
                acts.push(a);
            }
        }

        // off macOS the menu is drawn in the window, so its shortcuts (bold, italic, …) are ours to handle
        for (id, m, k) in window_menu_shortcuts() {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k))) {
                self.menu_command(id, &ctx, &mut acts);
            }
        }

        // files dropped onto the window become attachments
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        for src in dropped {
            if let Some(rel) = self.import_file(&src) {
                self.rescan();
                let name = self.core.vault.link_to(&rel);
                match self.tab() {
                    Tab::Note(n) => self.insert_text(&n, &format!("![[{name}]]")),
                    Tab::Canvas(_) => acts.push(Act::CanvasAddNote(rel)),
                    _ => {}
                }
            }
        }

        // pictures pasted from the clipboard become attachments, too
        let pasted: Vec<Arc<egui::ColorImage>> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| {
                    if let egui::Event::PasteImage(img) = e {
                        Some(img.clone())
                    } else {
                        None
                    }
                })
                .collect()
        });
        for img in pasted {
            if let Some(rel) = self.save_pasted(&img) {
                self.rescan();
                let name = self.core.vault.link_to(&rel);
                match self.tab() {
                    Tab::Note(n) => self.insert_text(&n, &format!("![[{name}]]")),
                    Tab::Canvas(_) => acts.push(Act::CanvasAddNote(rel)),
                    _ => {}
                }
            }
        }

        let tab = self.tab();
        let mode = self.mode();

        // a window under 800 points or of half the screen's width or less starts with the left sidebar closed,
        // a wider one with it open: at the start, and whenever a resize crosses that width
        // (not in a screenshot run, whose pictures are not to depend on the screen)
        if self.shot.is_none()
            && let narrow = narrow_window(
                ctx.content_rect().width(),
                ctx.input(|i| i.viewport().monitor_size),
            )
            && self.narrow.replace(narrow) != Some(narrow)
        {
            self.left = !narrow;
        }

        // ---- title bar with sidebar buttons and tabs ----
        let lead = if mac { 78.0 } else { 8.0 };
        let split = if self.left {
            37.0 + self.left_w
        } else {
            lead + 100.0
        };
        egui::Panel::top("titlebar")
            .exact_size(38.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(p.side))
            .show(ui, |ui| {
                let full = ui.max_rect();
                ui.painter().hline(
                    (full.left() + split)..=full.right(),
                    full.bottom() - 0.5,
                    Stroke::new(1.0, p.border),
                );
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(lead);
                    if !mac {
                        let states = self.menu_states();
                        let checks =
                            move |id: &str| states.iter().any(|(k, on, _)| *k == id && *on);
                        menu::egui_menu(ui, &self.menu_q, &checks);
                    }
                    if icon_btn(
                        ui,
                        "files",
                        crate::i18n::tr("Files"),
                        self.left && self.left_view == LeftView::Files,
                        &p,
                    ) {
                        self.left = true;
                        self.left_view = LeftView::Files;
                    }
                    if icon_btn(
                        ui,
                        "search",
                        crate::i18n::tr("Search"),
                        self.left && self.left_view == LeftView::Search,
                        &p,
                    ) {
                        acts.push(Act::Search(String::new()));
                    }
                    if icon_btn(
                        ui,
                        "bookmark",
                        crate::i18n::tr("Bookmarks"),
                        self.left && self.left_view == LeftView::Bookmarks,
                        &p,
                    ) {
                        self.left = true;
                        self.left_view = LeftView::Bookmarks;
                    }
                    let x = ui.cursor().left() - full.left();
                    ui.add_space((split - 36.0 - x).max(0.0));
                    if icon_btn(
                        ui,
                        "sidebar-l",
                        crate::i18n::tr("Toggle left sidebar"),
                        false,
                        &p,
                    ) {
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
                        if icon_btn(
                            ui,
                            "sidebar-r",
                            crate::i18n::tr("Toggle right sidebar"),
                            self.right,
                            &p,
                        ) {
                            acts.push(Act::ToggleRight);
                        }
                    });
                });
            });

        // ---- ribbon ----
        let mut on_ribbon = None;
        if self.ribbon {
            let ribbon = egui::Panel::left("ribbon")
                .exact_size(37.0)
                .resizable(false)
                .frame(egui::Frame::new().fill(p.side).inner_margin(egui::Margin {
                    left: 4,
                    right: 4,
                    top: 10,
                    bottom: 10,
                }))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (icon, tip, a) in [
                        (
                            "switcher",
                            "Open quick switcher",
                            Act::Palette(PKind::Switcher),
                        ),
                        ("graph", "Open graph view", Act::Graph),
                        ("canvas", "Create new canvas", Act::NewCanvas),
                        ("calendar", "Open today's daily note", Act::Daily),
                        (
                            "template",
                            "Insert template",
                            Act::Palette(PKind::Templates),
                        ),
                        (
                            "terminal",
                            "Open command palette",
                            Act::Palette(PKind::Commands),
                        ),
                        (
                            "base",
                            "Create new base",
                            Act::NewBase(PathBuf::from("\u{1}here")),
                        ),
                    ] {
                        if ribbon_btn(ui, icon, tip, false, &p) {
                            acts.push(a);
                        }
                    }
                    // the trash, always the last item, at the bottom
                    ui.with_layout(egui::Layout::bottom_up(Align::Min), |ui| {
                        if ribbon_btn(ui, "trash", "Open trash", self.tab() == Tab::Trash, &p) {
                            acts.push(Act::Cmd(Command::Show {
                                tab: Tab::Trash,
                                new_tab: true,
                            }));
                        }
                    });
                })
                .response
                .rect;
            on_ribbon = Some(ribbon).filter(|r| ui.rect_contains_pointer(*r));
        }
        self.peek_ui(&ctx, on_ribbon, &p, &mut acts);

        // ---- left sidebar ----
        if self.left {
            let r = egui::Panel::left("left")
                .default_size(290.0)
                .size_range(180.0..=520.0)
                .frame(egui::Frame::new().fill(p.side))
                .show(ui, |ui| {
                    self.left_ui(ui, &p, &mut acts);
                });
            self.left_w = r.response.rect.width();
        }
        self.searched.end_pass();

        // ---- right sidebar ----
        if self.right {
            egui::Panel::right("right")
                .default_size(280.0)
                .size_range(180.0..=520.0)
                .frame(egui::Frame::new().fill(p.side).inner_margin(10.0))
                .show(ui, |ui| {
                    // What is shown is drawn in the room the panel has and takes that room,
                    // however wide it comes out: a panel told of more than its widest is
                    // put further right than it is drawn, and the notes are then drawn over
                    // its left (its icons among that).
                    let room = ui.max_rect();
                    let mut held = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(room)
                            .layout(egui::Layout::top_down(Align::Min)),
                    );
                    held.set_clip_rect(room.expand(4.0).intersect(ui.clip_rect()));
                    ui.allocate_rect(room, Sense::hover());
                    let ui = &mut held;
                    // (wrapped: in a panel narrower than the row, all of them stay in reach)
                    ui.horizontal_wrapped(|ui| {
                        // (the Git icon carries a dot where commits wait to be pulled, in the chip's colour)
                        let waits = match self.chip() {
                            Some(git::Chip::Behind(_, clash)) => {
                                Some(git::behind_colour(clash, &p))
                            }
                            _ => None,
                        };
                        for (v, icon, tip) in [
                            (RightView::Backlinks, "backlinks", "Backlinks"),
                            (RightView::Outgoing, "outgoing", "Outgoing links"),
                            (RightView::Tags, "tags", "Tags"),
                            (RightView::Outline, "outline", "Outline"),
                            (RightView::Agent, "agent", "Agent"),
                            (RightView::Git, "git", "Git"),
                            (RightView::History, "history", "History"),
                        ] {
                            let r =
                                icon_resp(ui, icon, crate::i18n::tr(tip), self.right_view == v, &p);
                            if let Some(colour) = waits.filter(|_| v == RightView::Git) {
                                ui.painter().circle_filled(
                                    r.rect.right_top() + Vec2::new(-6.0, 6.0),
                                    3.5,
                                    colour,
                                );
                            }
                            if r.clicked() {
                                self.right_view = v;
                            }
                        }
                    });
                    ui.add_space(6.0);
                    // (the agent lays out its own: a session that scrolls over a field that stays)
                    if self.right_view == RightView::Agent {
                        let vault = self
                            .core
                            .vault
                            .folder()
                            .map(Path::to_path_buf)
                            .unwrap_or_default();
                        return self.agent_view(ui, &vault, &p, &mut acts, false);
                    }
                    // (so does the list of changed files, of which only the rows in sight are made)
                    if self.right_view == RightView::Git {
                        return self.git_view(ui, &p, &mut acts);
                    }
                    if self.right_view == RightView::History {
                        return self.history_view(ui, &p, &mut acts);
                    }
                    // (after the views that are about no note: the note is copied, and theirs are drawn every frame)
                    let cur = match self.tab() {
                        Tab::Note(c) => self.core.vault.note(&c).cloned(),
                        _ => None,
                    };
                    egui::ScrollArea::vertical()
                        .id_salt("right")
                        .auto_shrink(false)
                        .show(ui, |ui| match self.right_view {
                            RightView::Agent | RightView::Git | RightView::History => {}
                            RightView::Backlinks => {
                                let Some(cur) = cur else { return };
                                let back = self.core.vault.backlinks(&cur.rel);
                                ui.label(bold(RichText::new(format!(
                                    "Linked mentions  {}",
                                    back.len()
                                ))));
                                ui.add_space(4.0);
                                for n in &back {
                                    if link_label(ui, RichText::new(&n.name).color(p.accent))
                                        .clicked()
                                    {
                                        acts.push(Act::Open(n.rel.clone(), false));
                                    }
                                    for l in
                                        self.core.vault.link_lines(n, &cur.rel).into_iter().take(2)
                                    {
                                        ui.label(
                                            RichText::new(
                                                l.trim().chars().take(140).collect::<String>(),
                                            )
                                            .size(12.5)
                                            .color(p.muted),
                                        );
                                    }
                                    ui.add_space(6.0);
                                }
                                ui.add_space(10.0);
                                let unl = self.core.vault.unlinked_mentions(&cur.rel, &cur.name);
                                ui.label(bold(RichText::new(format!(
                                    "Unlinked mentions  {}",
                                    unl.len()
                                ))));
                                for n in unl.iter().map(|i| &self.core.vault.notes()[*i]) {
                                    if link_label(ui, RichText::new(&n.name)).clicked() {
                                        acts.push(Act::Open(n.rel.clone(), false));
                                    }
                                }
                            }
                            RightView::Outgoing => {
                                let Some(cur) = cur else { return };
                                ui.label(bold(RichText::new(crate::i18n::tr("Outgoing links"))));
                                ui.add_space(4.0);
                                for (l, to) in self.core.vault.outgoing(&cur.rel) {
                                    let tr = crate::i18n::tr;
                                    let txt = match &to {
                                        LinkTo::File(_) => RichText::new(&l).color(p.accent),
                                        LinkTo::Folder(_) => {
                                            RichText::new(format!("{l}  ({})", tr("is a folder")))
                                                .color(p.muted)
                                        }
                                        LinkTo::Missing => RichText::new(format!(
                                            "{l}  ({})",
                                            tr("not created yet")
                                        ))
                                        .color(p.muted),
                                    };
                                    if link_label(ui, txt).clicked() {
                                        // (the file it means, as its note reads it; one that means none is
                                        // made, but for a folder: that is shown in the file list)
                                        acts.push(match to {
                                            LinkTo::File(rel) => Act::Open(rel, false),
                                            LinkTo::Folder(rel) => Act::Reveal(rel),
                                            LinkTo::Missing => Act::OpenLink(l.clone()),
                                        });
                                    }
                                }
                            }
                            RightView::Outline => {
                                let Some(cur) = cur else { return };
                                if cur.headings.is_empty() {
                                    ui.label(
                                        RichText::new(crate::i18n::tr("No headings in this note."))
                                            .color(p.muted),
                                    );
                                }
                                for (lvl, h, line) in &cur.headings {
                                    ui.horizontal(|ui| {
                                        ui.add_space((*lvl as f32 - 1.0) * 14.0);
                                        if link_label(ui, RichText::new(h)).clicked() {
                                            acts.push(Act::ScrollTo(*line));
                                        }
                                    });
                                }
                            }
                            RightView::Tags => {
                                let counts = self.core.vault.tags();
                                if counts.is_empty() {
                                    ui.label(
                                        RichText::new(crate::i18n::tr(
                                            "No tags yet. Write #tag in a note.",
                                        ))
                                        .color(p.muted),
                                    );
                                }
                                for (t, c) in counts.iter() {
                                    ui.horizontal(|ui| {
                                        if link_label(ui, RichText::new(t).color(p.accent))
                                            .clicked()
                                        {
                                            acts.push(Act::Search(t.clone()));
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(c.to_string()).color(p.muted),
                                                )
                                            },
                                        );
                                    });
                                }
                            }
                        });
                });
        }

        // ---- main area ----
        let main = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg))
            .show(ui, |ui| {
                self.panes_ui(ui, &mut acts, &p);
            })
            .response
            .rect;
        self.popouts_ui(&ctx, &p);
        // what waits to be pulled, in a notice at the top right of the note area
        self.incoming_ui(&ctx, main, &p, &mut acts);

        self.floating_bars(&ctx, main, &tab, mode, &p, &mut acts);
        if let Some(m) = &self.frame_times {
            m.show(&ctx, main, p.muted, p.side);
        }

        // the file being dragged in the tree follows the pointer
        if let (Some(src), Some(pos)) = (
            egui::DragAndDrop::payload::<PathBuf>(&ctx),
            ctx.pointer_hover_pos(),
        ) {
            egui::Area::new(Id::unique("dragging"))
                .order(egui::Order::Tooltip)
                .fixed_pos(pos + Vec2::new(12.0, 6.0))
                .interactable(false)
                .show(&ctx, |ui| {
                    egui::Frame::new()
                        .fill(p.side)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.label(src.file_name().unwrap_or_default().to_string_lossy());
                        });
                });
        }
        self.palette_ui(&ctx, &p, &mut acts);
        self.slides_ui(&ctx, &p);

        // ---- delete confirmation ----
        if let Some(rel) = self.confirm_delete.clone() {
            let mut go = false;
            let m = egui::Modal::new(Id::unique("delete")).show(&ctx, |ui| {
                ui.set_width(340.0);
                ui.label(bold(
                    RichText::new(crate::i18n::tr("Delete file")).size(17.0),
                ));
                ui.add_space(8.0);
                ui.label(format!("Move “{}” to the vault's trash?", rel_str(&rel)));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(crate::i18n::tr("Delete")).color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(0xc0, 0x39, 0x2b)),
                        )
                        .clicked()
                    {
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

        self.purge_ui(&ctx);
        self.abort_merge_ui(&ctx, &mut acts);
        self.git_outcomes();
        self.clone_ui(&ctx, &mut acts);
        self.sign_in_ui(&ctx, &mut acts);
        self.problem_ui(&ctx, &mut acts);
        self.conflicts_ui(&ctx, &mut acts);
        self.conflict_ui(&ctx, &p);
        self.error_ui(&ctx, &p);
        let action_vault = self.core.vault.root.clone();
        self.link_choice_ui(&ctx, &p);
        self.quit_ui(&ctx, &p);

        // (closed, or another page of them shown: what the page of the agent held is let
        // go, what was typed in a field not left — the key, where Ladybird is — kept)
        if self.agent_ui.settings_shown()
            && !(self.settings && self.settings_page == crate::AGENT_PAGE)
        {
            self.close_agent_settings();
        }
        if self.settings {
            self.settings_ui(&ctx, &p, &mut acts);
        }
        // (after the settings, which open it: it stands before them)
        self.vault_prefs_ui(&ctx, &p, &mut acts);
        // an Insert from the menu with no editor open: add it at the end of the note
        if let Some(complete::EditOp::Insert(s)) = self.edit_op.take()
            && let Tab::Note(rel) = self.tab()
        {
            self.insert_text(&rel, &s.replace('\u{0}', ""));
        }
        self.info_windows(&ctx, &p);
        if self.help {
            let m = egui::Modal::new(Id::unique("help")).show(&ctx, |ui| {
                ui.set_width(460.0);
                ui.label(bold(
                    RichText::new(crate::i18n::tr("Keyboard shortcuts")).size(18.0),
                ));
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(420.0)
                    .show(ui, |ui| {
                        egui::Grid::new("keys")
                            .num_columns(2)
                            .spacing([24.0, 6.0])
                            .show(ui, |ui| {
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
        files::gc(&ctx);
    }

    /// eframe's save, every so often and once more when the window closes: a failure to
    /// write the settings is told once while it lasts (`Core::save_in_background`); the one
    /// that matters at the end was asked about before the window closed (`try_quit`).
    ///
    /// eframe makes it after a frame, not in one, and no frame need follow by itself: a
    /// window nobody touches is not drawn. Where the save found the settings locked by
    /// another program, the frame that tries again (`Effect::WakeAfter`) is therefore asked
    /// of the window here, with the context of its frames; it asks for the next one
    /// itself, until the settings are written or the save has failed.
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        if self.shot.is_some() {
            self.flush();
            return;
        }
        // the window's settings, then the core's with its edits and tabs (`Core::save`)
        self.keep_settings();
        let ctx = self.ctx.clone();
        self.core_call(|c, d| ((), c.save_in_background(d)), ctx.as_ref());
    }

    fn on_exit(&mut self) {
        self.stash_draft();
    }
}

impl App {
    /// The window is asked to close: save all there is to save, as the terminal app does
    /// when it is quit (`Core::shutdown`: the edits, a copy of each that cannot be saved, the
    /// window's settings, the core's and the tabs). What could not be saved: where that is
    /// anything, the user is told why, and the window stays for a choice (`quit_ui`), with
    /// all it held.
    pub(crate) fn try_quit(&mut self) -> notes_core::app::Loss {
        if self.shot.is_some() {
            // (a screenshot run writes no settings: those are the user's, and it changed
            // them for its pictures; an edit made in it is saved, else kept in a draft, as always)
            self.stash_draft();
        } else {
            self.keep_settings();
            self.core_call(|c, d| c.shutdown(d), None);
        }
        let loss = self.at_stake();
        self.quit_ask = !loss.is_empty();
        loss
    }

    /// What closing the window now would lose (`Core::at_stake`). A screenshot run writes no
    /// settings and so loses none: only its edits.
    pub(crate) fn at_stake(&mut self) -> notes_core::app::Loss {
        let mut loss = self.with_core(|c, d| c.at_stake(d));
        loss.settings &= self.shot.is_none();
        loss
    }

    /// "Quit anyway" was clicked: all is tried once more (`Core::end`: the edits and the
    /// settings each for itself, the window's settings with them; a screenshot run writes
    /// none), and the window closes whatever came of it.
    pub(crate) fn quit_anyway(&mut self) {
        if self.shot.is_some() {
            self.stash_draft();
        } else {
            self.keep_settings();
            self.core_call(
                |c, d| ((), c.end(notes_core::settings::LOCK_MOMENT, d).1),
                None,
            );
        }
        self.quit_anyway = true;
    }

    /// Take the shared settings loaded at the start (`notes_core::settings`): the window's,
    /// then the core's (`Core::restore`), which opens the vault open last.
    pub(crate) fn restore_settings(&mut self, s: settings::Settings) {
        self.dark = s.dark;
        self.font_size = s.font_size;
        // (a value no slider gives, written by hand: the nearest one, or the default)
        self.scroll_speed = if s.scroll_speed.is_finite() {
            s.scroll_speed
                .clamp(settings::SCROLL_SPEED_MIN, settings::SCROLL_SPEED_MAX)
        } else {
            settings::SCROLL_SPEED
        };
        self.readable = s.readable;
        self.hotkeys = extras::hotkeys_from_text(&s.hotkeys);
        self.web_links = s.web_links;
        self.doc_backlinks = s.doc_backlinks;
        self.smart_quotes = s.smart_quotes;
        self.smart_dashes = s.smart_dashes;
        self.text_replace = s.text_replace;
        self.ribbon = s.ribbon;
        self.theme = s.theme.min(md::THEMES.len() - 1);
        self.accent = s
            .accent
            .map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a));
        md::set_theme(self.theme, self.accent);
        self.core_call(|c, d| ((), c.restore(s, d)), None);
    }

    /// The window's settings as they are now, over those loaded (`Core::stored`); the core
    /// puts in its own when it saves (`Core::keep`). A value the window holds in another
    /// form than the settings (the hotkeys it could read of them, a theme of those it has,
    /// the accent as a colour of the screen) is put in only where it is no longer what the
    /// stored one gives (`restore_settings`): what the window made of them by reading them
    /// is no change to save.
    pub(crate) fn keep_settings(&mut self) {
        let s = &mut self.core.stored;
        s.dark = self.dark;
        s.font_size = self.font_size;
        s.scroll_speed = self.scroll_speed;
        s.readable = self.readable;
        let hotkeys = extras::hotkeys_to_text(&self.hotkeys);
        if hotkeys != extras::hotkeys_to_text(&extras::hotkeys_from_text(&s.hotkeys)) {
            s.hotkeys = hotkeys;
        }
        if self.theme != s.theme.min(md::THEMES.len() - 1) {
            s.theme = self.theme;
        }
        s.web_links = self.web_links;
        s.doc_backlinks = self.doc_backlinks;
        s.smart_quotes = self.smart_quotes;
        s.smart_dashes = self.smart_dashes;
        s.text_replace = self.text_replace;
        s.ribbon = self.ribbon;
        if self.accent
            != s.accent
                .map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a))
        {
            s.accent = self.accent.map(|c| c.to_srgba_unmultiplied());
        }
    }

    pub(crate) fn note_view(
        &mut self,
        ui: &mut egui::Ui,
        rel: &Path,
        mode: Mode,
        vault: &Path,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) {
        let rel = rel.to_path_buf();
        let size = self.font_size;
        let avail = ui.available_width();
        let width = if self.readable {
            700.0f32.min(avail - 48.0)
        } else {
            avail - 80.0
        };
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
        let area = egui::ScrollArea::vertical()
            .id_salt(("doc", &rel))
            .auto_shrink(false);
        // (the id of the scroll area, as `ScrollArea::id_salt` makes it, which the modes share)
        let salt = egui::IdSalt::new(("doc", &rel));
        let at = (ui.ctx().viewport_id(), ui.make_persistent_id(salt));
        // Another mode of the note opens on the block that was at the top of the view (a mode
        // too where its rooms were let go of), at the block's top (the modes draw
        // a block at other heights: no place inside it is the same in both): which mode drew
        // the scroll area last and that block's line are kept with the scroll area's offset, in
        // egui's memory. Where the view begins in the title or the properties, which both
        // modes draw alike, no block is kept: the offset is, as Source keeps it.
        let top_id = at.1.with(("top", at.0));
        let reading = mode == Mode::Reading;
        // The reading view and Live Preview draw the blocks in sight only (`md::rows`): those
        // the view needs are measured before its scroll area is entered, in the column they
        // are drawn in. What each keeps of a scroll area is its own.
        let rows = mode != Mode::Source;
        let fresh = rows && !(if reading { &self.reading } else { &self.live }).contains_key(&at);
        let place = (ui.data(|d| d.get_temp::<(Mode, usize)>(top_id)))
            .filter(|(was, _)| (*was != mode || fresh) && mode != Mode::Source)
            .map(|(_, line)| line);
        let scroll_to = self.scroll_to.take().or(place);
        let text = rows.then(|| {
            let note = self.core.vault.note(&rel);
            note.map(|n| n.text.clone()).unwrap_or_default()
        });
        let lines: Vec<&str> = text.as_deref().map_or(vec![], |t| t.split('\n').collect());
        let same = md::same_lines(&lines);
        let folded = self.folds.get(&rel).cloned().unwrap_or_default();
        let body = (text.as_deref().and_then(props::parse)).map_or(0, |(_, s)| s.min(lines.len()));
        let mut column = (**ui.style()).clone();
        column.spacing.item_spacing.y = 2.0;
        let mut kept = rows.then(|| {
            let map = if reading {
                &mut self.reading
            } else {
                &mut self.live
            };
            map.remove(&at).unwrap_or_default()
        });
        let mut blocks = vec![];
        // (Live Preview's rows: its blocks and its editor)
        let live =
            (mode == Mode::Live).then(|| self.live_rows(ui.ctx(), &rel, &lines, (body, &folded)));
        let plan = kept.as_mut().map(|kept| {
            let ix = self.core.vault.link_index();
            let resolve = |t: &str| match reading {
                true => self.core.vault.resolve(t),
                false => ix.resolve(t),
            };
            let local = |from: &Path, place: &str| match reading {
                true => self.core.vault.url_link(from, place),
                false => ix.url_link(from, place),
            };
            let embed = App::embed_base_fn(
                &self.core.vault,
                &self.embed_states,
                self.keys_here,
                &rel,
                vault,
                p,
            );
            let rx = Rx {
                base: Some(&embed),
                lines: &lines,
                same: &same,
                folded: &folded,
                local: Some((&rel, &local)),
                ..Rx::new(p, size, vault, &resolve, &self.core.vault)
            };
            let note = match &live {
                Some(live) => md::rows::Note::Live(live),
                None => {
                    blocks = md::unfolded(&lines[body..], body, &rx);
                    md::rows::Note::Reading(&blocks)
                }
            };
            kept.begin(ui, note, &rx, (width, &column), (scroll_to, at.1))
        });
        let (sight, mut rest) = match kept.as_mut() {
            Some(md::rows::Kept { sight, rest }) => (Some(sight), Some(rest)),
            None => (None, None),
        };
        let mut content = |ui: &mut egui::Ui, mut plan: Option<&mut sight::Plan>| {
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
                    let key = (
                        ui.ctx().viewport_id(),
                        ui.make_persistent_id(("title", &rel)),
                    );
                    let mut title = self.titles.remove(&key).unwrap_or_else(|| {
                        rel.file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    });
                    let tr = ui.add(
                        egui::TextEdit::singleline(&mut title)
                            .id(key.1)
                            .frame(egui::Frame::NONE)
                            .margin(Vec2::ZERO)
                            .desired_width(f32::INFINITY)
                            .layouter(&mut lay),
                    );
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
                    // (a property written in this frame, as a click on a block takes the focus
                    // from its field: the acts from `acts.len()` on, after it)
                    let mut wrote = None;
                    match mode {
                        Mode::Reading => {
                            if self.properties_ui(ui, &rel, true, p, acts) {
                                wrote = Some(acts.len());
                            }
                            let embed = App::embed_base_fn(
                                &self.core.vault,
                                &self.embed_states,
                                self.keys_here,
                                &rel,
                                vault,
                                p,
                            );
                            let resolve = |t: &str| self.core.vault.resolve(t);
                            let local =
                                |from: &Path, place: &str| self.core.vault.url_link(from, place);
                            // (as the blocks were measured with, `md::rows::Kept::begin`)
                            let rx = Rx {
                                base: Some(&embed),
                                lines: &lines,
                                same: &same,
                                folded: &folded,
                                local: Some((&rel, &local)),
                                ..Rx::new(p, size, vault, &resolve, &self.core.vault)
                            };
                            if let (Some(rest), Some(plan)) =
                                (rest.as_deref_mut(), plan.as_deref_mut())
                            {
                                let note = md::rows::Note::Reading(&blocks);
                                rest.rows(ui, plan, note, &rx, (width, &column), |ui, k| {
                                    let next = blocks.get(k + 1).map(|b| b.line);
                                    let note = (lines.as_slice(), body);
                                    md::draw_block(ui, (&blocks[k], next), note, &rx, &mut clicks).1
                                });
                            }
                            ui.add_space(if self.doc_backlinks { 24.0 } else { 200.0 });
                        }
                        Mode::Live => {
                            let ix = self.core.vault.link_index(); // not a copy of every note on each frame
                            let resolve = |t: &str| ix.resolve(t);
                            let local = |from: &Path, place: &str| ix.url_link(from, place);
                            // (the texts and bases of the vault are added by
                            // `live_blocks`, which draws while it changes the app; the rows
                            // as they were measured with, `md::rows::Kept::begin`)
                            if self.properties_ui(ui, &rel, true, p, acts) {
                                wrote = Some(acts.len());
                            }
                            let rx = Rx {
                                lines: &lines,
                                same: &same,
                                folded: &folded,
                                local: Some((&rel, &local)),
                                ..Rx::new(p, size, vault, &resolve, &md::NoTexts)
                            };
                            let view = match (rest.as_deref_mut(), plan.as_deref_mut()) {
                                (Some(rest), Some(plan)) => Some((rest, plan, (width, &column))),
                                _ => None,
                            };
                            let (text, live) = (text.as_deref().unwrap_or_default(), &live);
                            if let Some(live) = live {
                                let out = (&mut *acts, &mut clicks);
                                self.live_blocks(ui, &rel, &rx, (text, live), out, view);
                            }
                        }
                        Mode::Source => {
                            let names = self.core.vault.link_names();
                            let mut text = self
                                .core
                                .vault
                                .note(&rel)
                                .map(|n| n.text.clone())
                                .unwrap_or_default();
                            let mut ac = std::mem::take(&mut self.ac);
                            // (find put the match there already)
                            if let Some(line) = scroll_to {
                                let at = text.split('\n').take(line);
                                ac.jump
                                    .get_or_insert(at.map(|l| l.chars().count() + 1).sum());
                            }
                            let mut op = self.edit_op.take();
                            let id = self.editor_id(ui.ctx(), "src", &rel);
                            let (_, ch) = complete::editor(
                                ui, id, &mut text, 30, size, p, &names, &mut ac, false, None,
                                &mut op,
                            );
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
                    // The blocks were drawn from the text read before the properties: a
                    // property written moved them by lines, as what they asked for is moved.
                    if let Some(from) = wrote {
                        let note = self.core.vault.note(&rel);
                        let now = note
                            .and_then(|n| props::parse(&n.text))
                            .map_or(0, |(_, s)| s);
                        let by = |l: &mut usize| *l = (*l + now).saturating_sub(body);
                        for act in &mut acts[from..] {
                            match act {
                                Act::StartEdit(r, l, _) | Act::ToggleTask(r, l) if *r == rel => {
                                    by(l)
                                }
                                Act::Fold(l) => by(l),
                                _ => {}
                            }
                        }
                    }
                    if let Some(plan) = plan {
                        plan.tail(ui);
                    }
                });
            });
        };
        match (sight, plan) {
            (Some(sight), Some(plan)) => {
                sight.show(ui, plan, area, |ui, plan| content(ui, Some(plan)));
            }
            _ => {
                area.show(ui, |ui| content(ui, None));
            }
        }
        // (the line of the block the view begins in: of Live Preview's row, its first, the
        // editor's too; a blank line is no block of Live Preview: the block after it)
        let top = (kept.as_ref().and_then(|k| k.sight.begins_in())).and_then(|k| match &live {
            Some(live) => live.spans.get(k).map(|s| s.0),
            None => {
                let mut after = blocks.get(k..).unwrap_or_default().iter();
                let blank = |b: &&notes_core::md::doc::Block| {
                    matches!(b.kind, notes_core::md::doc::Kind::Blank)
                };
                after.find(|b| !blank(b)).map(|b| b.line)
            }
        });
        ui.data_mut(|d| match top {
            Some(line) => {
                d.insert_temp(top_id, (mode, line));
            }
            None => d.remove::<(Mode, usize)>(top_id),
        });
        if let Some(kept) = kept {
            let map = if reading {
                &mut self.reading
            } else {
                &mut self.live
            };
            map.insert(at, kept);
            md::rows::let_go(map);
        }
    }

    /// "Backlinks in document": the notes linking here, with the lines that link, below the note.
    fn doc_backlinks_ui(&self, ui: &mut egui::Ui, rel: &Path, p: &Pal, acts: &mut Vec<Act>) {
        let back = self.core.vault.backlinks(rel);
        ui.add_space(24.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(bold(
            RichText::new(format!(
                "{}  {}",
                crate::i18n::tr("Linked mentions"),
                back.len()
            ))
            .size(15.0),
        ));
        ui.add_space(6.0);
        if back.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("No backlinks found.")).color(p.muted));
        }
        for n in back {
            if ui
                .add(
                    egui::Label::new(RichText::new(&n.name).size(15.0).color(p.accent))
                        .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                acts.push(Act::Open(n.rel.clone(), false));
            }
            for l in self.core.vault.link_lines(n, rel).into_iter().take(3) {
                egui::Frame::new()
                    .fill(p.code_bg)
                    .corner_radius(4.0)
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(RichText::new(l.trim()).size(13.5).color(p.muted))
                                .wrap(),
                        );
                    });
            }
            ui.add_space(8.0);
        }
        ui.add_space(120.0);
    }

    /// Quick switcher, command palette and the template / canvas pickers.
    fn palette_ui(&mut self, ctx: &egui::Context, p: &Pal, acts: &mut Vec<Act>) {
        let Some((kind, mut q, mut sel)) = self.palette.take() else {
            return;
        };
        let mut keep = true;
        let items: Vec<(String, String, Act)> = match kind {
            PKind::SaveWorkspace | PKind::Workspaces => {
                let mut v: Vec<(String, String, Act)> = self
                    .core
                    .workspaces
                    .keys()
                    .filter(|n| md::fuzzy(&q, n).is_some())
                    .map(|n| {
                        let act = if kind == PKind::Workspaces {
                            Act::LoadWorkspace(n.clone())
                        } else {
                            Act::SaveWorkspace(n.clone())
                        };
                        (
                            n.clone(),
                            if *n == self.core.workspace {
                                "current".into()
                            } else {
                                String::new()
                            },
                            act,
                        )
                    })
                    .collect();
                if kind == PKind::SaveWorkspace
                    && !q.trim().is_empty()
                    && !self.core.workspaces.contains_key(q.trim())
                {
                    v.insert(
                        0,
                        (
                            format!("Save as “{}”", q.trim()),
                            "Enter".into(),
                            Act::SaveWorkspace(q.trim().to_string()),
                        ),
                    );
                }
                if v.is_empty() {
                    v.push((
                        "No saved layouts yet — use “Workspaces: Save layout…”".into(),
                        String::new(),
                        Act::Palette(PKind::SaveWorkspace),
                    ));
                }
                v
            }
            PKind::MoveTo => {
                let cur = self.current().unwrap_or_default();
                notes_core::command::move_targets(&self.core.vault, &cur, &q)
                    .into_iter()
                    .map(|(shown, f)| (shown, String::new(), Act::Move(cur.clone(), f)))
                    .collect()
            }
            // (each script of the vault is a command of its own)
            PKind::Commands => notes_core::command::rank(
                commands(),
                notes_core::command::scripts(&self.core.vault)
                    .into_iter()
                    .chain(notes_core::command::git(&self.core))
                    .map(|(n, c)| (n, String::new(), Act::Cmd(c)))
                    .collect(),
                &q,
            ),
            _ => {
                use notes_core::command::Pool;
                let pool = match kind {
                    PKind::Templates => Pool::Templates,
                    PKind::Merge => Pool::Notes,
                    PKind::CanvasNote => Pool::Cards,
                    // (the aliases of a note find it too, as the README says)
                    PKind::Switcher => Pool::Switcher,
                    _ => Pool::Files,
                };
                // (ranked once per query and change of the names, aliases or files: a frame
                // with the list open only reads it)
                let vault = &self.core.vault;
                let (made, folder) = (
                    vault.made_of(notes_core::vault::ALIASES),
                    &vault.config.template_folder,
                );
                if !matches!(&self.ranked, Some((k, rq, m, f, _)) if (*k, rq, *m, f) == (kind, &q, made, folder))
                {
                    let ranked = notes_core::command::candidates(vault, pool, &q);
                    self.ranked = Some((kind, q.clone(), made, folder.clone(), ranked));
                }
                let ranked = self.ranked.as_ref().map_or(&[][..], |r| &r.4);
                let mut items: Vec<_> = (ranked.iter().cloned())
                    .map(|(n, r)| {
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
                if kind == PKind::Switcher
                    && !q.trim().is_empty()
                    && self.core.vault.resolve(&q).is_none()
                {
                    items.push((
                        format!("Create “{}”", q.trim()),
                        "Enter".into(),
                        Act::OpenLink(q.trim().to_string()),
                    ));
                }
                if kind == PKind::Templates && items.is_empty() && q.is_empty() {
                    items.push((
                        format!(
                            "No templates in folder “{}” — add notes there.",
                            self.core.vault.config.template_folder
                        ),
                        String::new(),
                        Act::Settings,
                    ));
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
        let frame = egui::Frame::new()
            .fill(p.bg)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(12.0)
            .shadow(egui::Shadow {
                offset: [0, 8],
                blur: 28,
                spread: 0,
                color: Color32::from_black_alpha(110),
            });
        let resp = egui::Window::new("palette")
            .title_bar(false)
            .resizable(false)
            .frame(frame)
            .fixed_size([w, 0.0])
            .anchor(Align2::CENTER_TOP, [0.0, 90.0])
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let before = q.clone();
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 20,
                        right: 14,
                        top: 14,
                        bottom: 14,
                    })
                    .show(ui, |ui| {
                        ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut q)
                                    .hint_text(crate::i18n::tr(hint))
                                    .desired_width(ui.available_width() - 34.0)
                                    .font(FontId::proportional(18.0))
                                    .frame(egui::Frame::NONE)
                                    .margin(Vec2::new(0.0, 4.0)),
                            );
                            r.request_focus();
                            // clear button: empties the field, or closes when it is already empty
                            let (xr, xresp) =
                                ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                            let c = xr.center();
                            ui.painter().circle_filled(
                                c,
                                11.0,
                                if xresp.hovered() { p.text } else { p.muted },
                            );
                            icons::draw(
                                ui.painter(),
                                Rect::from_center_size(c, Vec2::splat(12.0)),
                                "close",
                                p.bg,
                            );
                            if xresp.on_hover_text(crate::i18n::tr("Clear")).clicked() {
                                if q.is_empty() {
                                    keep = false;
                                }
                                q.clear();
                            }
                        });
                    });
                ui.painter().hline(
                    ui.min_rect().x_range(),
                    ui.min_rect().bottom(),
                    Stroke::new(1.0, p.border),
                );
                if q != before {
                    sel = 0;
                    moved = true;
                }
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 10,
                        right: 6,
                        top: 8,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(list_h)
                            .min_scrolled_height(list_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.set_width(w - 16.0);
                                if items.is_empty() {
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(crate::i18n::tr("No matches."))
                                            .size(15.0)
                                            .color(p.muted),
                                    );
                                    ui.add_space(10.0);
                                }
                                for (i, (name, extra, act)) in items.iter().enumerate() {
                                    let (rr, resp) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width() - 8.0, 34.0),
                                        Sense::click(),
                                    );
                                    if i == sel || resp.hovered() {
                                        ui.painter().rect_filled(rr, 6.0, p.hover);
                                    }
                                    let mut job = LayoutJob::simple_singleline(
                                        name.clone(),
                                        FontId::proportional(16.0),
                                        p.text,
                                    );
                                    job.wrap = egui::text::TextWrapping::truncate_at_width(
                                        rr.width() - 140.0,
                                    );
                                    let g = ui.painter().layout_job(job);
                                    ui.painter().galley(
                                        Pos2::new(
                                            rr.left() + 14.0,
                                            rr.center().y - g.size().y / 2.0,
                                        ),
                                        g,
                                        p.text,
                                    );
                                    if !extra.is_empty() {
                                        if kind == PKind::Commands {
                                            // shortcut as a small key pill: "⌘ N"
                                            let keys: String = extra
                                                .chars()
                                                .map(|c| c.to_string())
                                                .collect::<Vec<_>>()
                                                .join(" ");
                                            let keys = if keys.contains('+') {
                                                extra.clone()
                                            } else {
                                                keys
                                            };
                                            let kg = ui.painter().layout_no_wrap(
                                                keys,
                                                FontId::proportional(13.0),
                                                p.muted,
                                            );
                                            let pill = Rect::from_center_size(
                                                Pos2::new(
                                                    rr.right() - 14.0 - kg.size().x / 2.0 - 8.0,
                                                    rr.center().y,
                                                ),
                                                kg.size() + Vec2::new(16.0, 8.0),
                                            );
                                            ui.painter().rect_filled(
                                                pill,
                                                8.0,
                                                if i == sel { p.border } else { p.hover },
                                            );
                                            ui.painter().galley(
                                                pill.center() - kg.size() / 2.0,
                                                kg,
                                                p.muted,
                                            );
                                        } else {
                                            ui.painter().text(
                                                rr.right_center() - Vec2::new(14.0, 0.0),
                                                Align2::RIGHT_CENTER,
                                                extra,
                                                FontId::proportional(13.0),
                                                p.faint,
                                            );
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
        if let Some(r) = resp
            && ctx.input(|i| i.pointer.any_click())
            && !r.response.contains_pointer()
        {
            keep = false;
        }
        if keep {
            self.palette = Some((kind, q, sel));
        }
    }
}

impl App {
    fn apply_vault_actions(
        &mut self,
        vault: Option<&Path>,
        actions: Vec<Act>,
        ctx: &egui::Context,
    ) {
        for action in actions {
            if self.core.vault.root.as_deref() != vault {
                break; // the remaining actions came from the view of the previous vault
            }
            self.apply(action, ctx);
        }
    }
}

impl App {
    /// What the left sidebar holds: the view chosen (files, search, bookmarks) over the bar
    /// with the vault button. Drawn in the sidebar, and in the one shown over the notes
    /// while the pointer is on the ribbon (`peek`).
    fn left_ui(&mut self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>) {
        egui::Panel::bottom("vaultbar")
            .exact_size(44.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(p.side)
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    // the running version, so a user can tell at a glance what they have
                    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
                    let version_w = ui
                        .painter()
                        .layout_no_wrap(version.clone(), FontId::proportional(12.0), p.faint)
                        .size()
                        .x;
                    // the switcher leaves room for the gear, the version, the sync chip and the gaps between
                    let chip_w = self.chip_width(ui);
                    self.vault_switcher(
                        ui,
                        p,
                        acts,
                        28.0 + version_w + 24.0 + if chip_w > 0.0 { chip_w + 6.0 } else { 0.0 },
                    );
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if icon_btn(ui, "gear", crate::i18n::tr("Settings"), false, p) {
                            acts.push(Act::Settings);
                        }
                        ui.add_space(4.0);
                        ui.label(RichText::new(version).size(12.0).color(p.faint))
                            .on_hover_text(format!("{APP_TITLE} {}", env!("CARGO_PKG_VERSION")));
                        // what waits on the remote, left of the version (`App::sync_chip`)
                        ui.add_space(2.0);
                        self.sync_chip(ui, p, acts);
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 10,
                right: 10,
                top: 8,
                bottom: 0,
            }))
            .show(ui, |ui| match self.left_view {
                LeftView::Files => {
                    ui.horizontal(|ui| {
                        ui.add_space(((ui.available_width() - 4.0 * 32.0) / 2.0).max(0.0));
                        if icon_btn(ui, "new-note", crate::i18n::tr("New note"), false, p) {
                            acts.push(Act::NewNote(PathBuf::new()));
                        }
                        if icon_btn(ui, "folder-plus", crate::i18n::tr("New folder"), false, p) {
                            acts.push(Act::NewFolder(PathBuf::new()));
                        }
                        if icon_btn(ui, "canvas", crate::i18n::tr("New canvas"), false, p) {
                            acts.push(Act::NewCanvas);
                        }
                        if icon_btn(
                            ui,
                            "collapse",
                            crate::i18n::tr("Collapse/expand all"),
                            false,
                            p,
                        ) {
                            acts.push(Act::CollapseAll);
                        }
                    });
                    ui.add_space(10.0);
                    egui::ScrollArea::vertical()
                        .id_salt("tree")
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            self.file_tree(ui, Path::new(""), 0, acts, p);
                            self.reveal = None;
                            let rest = ui.allocate_response(
                                Vec2::new(ui.available_width(), ui.available_height().max(40.0)),
                                Sense::click(),
                            );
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
                    let cur = self.current();
                    let marks: Vec<PathBuf> = self.core.marks();
                    if marks.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(crate::i18n::tr(
                                "No bookmarks yet. Use ⋯ at the top right of a note to add one.",
                            ))
                            .color(p.faint),
                        );
                    }
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for rel in marks {
                        let name = rel
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        let git = self.core.git_mark(&rel).map(|mark| p.mark(mark));
                        let r = tree_row(
                            ui,
                            &TreeRow {
                                depth: 0,
                                label: &name,
                                badge: "",
                                folder: None,
                                selected: cur.as_ref() == Some(&rel),
                                git,
                            },
                            p,
                        );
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
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text(crate::i18n::tr("Search…"))
                            .desired_width(f32::INFINITY)
                            .margin(Vec2::new(8.0, 6.0)),
                    );
                    if self.focus_search {
                        r.request_focus();
                        self.focus_search = false;
                    }
                    ui.add_space(8.0);
                    let q = self.search.to_lowercase();
                    if q.is_empty() {
                        ui.label(
                            RichText::new(crate::i18n::tr("Tip: #tag finds notes with that tag."))
                                .color(p.faint),
                        );
                        return;
                    }
                    self.searched.ui(ui, &self.core.vault, &q, p, acts);
                }
            });
    }

    /// The left sidebar over the notes, for as long as the pointer is on the ribbon
    /// (`on_ribbon`: its place, where the pointer is on it) or on the sidebar so shown:
    /// what a closed sidebar holds is a move of the pointer away, and takes no room of a
    /// small window. It stays while a button is held (a file is dragged) and while a menu
    /// of it is open, and is not shown over a dialog.
    fn peek_ui(
        &mut self,
        ctx: &egui::Context,
        on_ribbon: Option<Rect>,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) {
        if self.left || self.modal_open() {
            (self.peek, self.peek_since) = (None, None);
            return;
        }
        let held = ctx.input(|i| i.pointer.any_down()) || egui::Popup::is_any_open(ctx);
        // (shown once the pointer rested on the ribbon for `PEEK_DELAY`: not for a pointer
        // that crosses the ribbon, or clicks one of its buttons and goes)
        match on_ribbon.filter(|_| self.peek.is_none() && !held) {
            Some(ribbon) => {
                let now = ctx.input(|i| i.time);
                let rested = now - *self.peek_since.get_or_insert(now);
                if rested >= PEEK_DELAY {
                    self.peek = Some(ribbon);
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                        PEEK_DELAY - rested,
                    ));
                }
            }
            None => self.peek_since = None,
        }
        let Some(ribbon) = self.peek else { return };
        let width = self
            .left_w
            .min(ctx.content_rect().right() - ribbon.right() - 40.0)
            .max(120.0);
        let rect = Rect::from_min_size(ribbon.right_top(), Vec2::new(width, ribbon.height()));
        let on_side = egui::Area::new(Id::unique("left-peek"))
            .order(egui::Order::Middle)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                ui.allocate_rect(rect, Sense::hover());
                ui.painter().rect_filled(rect, 0.0, p.side);
                self.left_ui(
                    &mut ui.new_child(egui::UiBuilder::new().max_rect(rect)),
                    p,
                    acts,
                );
                ui.painter().vline(
                    rect.right() - 0.5,
                    rect.y_range(),
                    Stroke::new(1.0, p.border),
                );
                ui.rect_contains_pointer(rect)
            });
        if !(held || on_ribbon.is_some() || on_side.inner) {
            self.peek = None;
        }
    }
}

/// A button of the ribbon (`icon_resp`), named `tip` (in English: `i18n::tr` gives the one
/// shown) for the tooltip and for accessibility.
fn ribbon_btn(ui: &mut egui::Ui, icon: &str, tip: &str, on: bool, p: &Pal) -> bool {
    let tip = crate::i18n::tr(tip);
    let r = icon_resp(ui, icon, tip, on, p);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    r.clicked()
}

/// How long the pointer rests on the ribbon before the closed left sidebar is shown, in seconds.
const PEEK_DELAY: f64 = 0.2;

/// Whether a window `width` points wide is a small one: under 800 points, or at most half
/// as wide as its screen of the size `monitor` (to a point: a window snapped to half of a
/// screen of an odd width). The width is the one egui draws in, not that of the window's
/// rectangle on the screen (`ViewportInfo::inner_rect`): Wayland tells no window where it
/// stands, so there is no such rectangle there.
pub(crate) fn narrow_window(width: f32, monitor: Option<Vec2>) -> bool {
    width < 800.0 || monitor.is_some_and(|m| width <= m.x / 2.0 + 1.0)
}

impl App {
    /// The bars that float in the bottom right corner of the notes area `main`: the status
    /// bar of a note, and above it the scripts that run. Each lies within `main`, cut at its
    /// left edge where the area is narrower.
    pub(crate) fn floating_bars(
        &mut self,
        ctx: &egui::Context,
        main: Rect,
        tab: &Tab,
        mode: Mode,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) {
        // ---- floating status bar ----
        // In the corner of the notes area, not of the window: over a sidebar it would lie on
        // what stands at that sidebar's foot (the agent's field and its Send button), and
        // take the clicks meant for it. Not while the settings are shown, for the same reason.
        if let Tab::Note(rel) = tab
            && !self.settings
            && let Some(n) = self.core.vault.note(rel)
        {
            let (words, chars) = notes_core::md::counts(&n.text);
            let back = self.core.vault.backlinks(rel).len();
            egui::Area::new(Id::unique("status"))
                .pivot(Align2::RIGHT_BOTTOM)
                .fixed_pos(main.right_bottom())
                .order(egui::Order::Foreground)
                // (the area itself, not only what it draws: a part cut off must take no
                // click meant for a sidebar)
                .constrain_to(main)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(p.side)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius {
                            nw: 8,
                            ne: 0,
                            sw: 0,
                            se: 0,
                        })
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let s = |t: String| RichText::new(t).size(12.5).color(p.muted);
                                // the links a rename rewrote that are still being written
                                let relinks = self.core.vault.relinks_waiting();
                                if relinks > 0 {
                                    ui.label(s(crate::i18n::tr("Updating links… ({} left)")
                                        .replace("{}", &relinks.to_string())));
                                    ui.add_space(8.0);
                                }
                                // what waits to be pulled, first: a click shows the Git panel
                                if let Some(git::Chip::Behind(n, clash)) = self.chip() {
                                    if link_label(
                                        ui,
                                        RichText::new(format!("↓{n}"))
                                            .size(12.5)
                                            .color(git::behind_colour(clash, p)),
                                    )
                                    .on_hover_text(crate::i18n::tr("Show changes"))
                                    .clicked()
                                    {
                                        acts.push(Act::RightView(RightView::Git));
                                    }
                                    ui.add_space(8.0);
                                }
                                if link_label(ui, s(format!("{back} backlinks"))).clicked() {
                                    acts.push(Act::ToggleRight);
                                }
                                ui.add_space(8.0);
                                let icon = match mode {
                                    Mode::Live => "pencil",
                                    Mode::Source => "terminal",
                                    Mode::Reading => "book",
                                };
                                let tip = "Switch view: Live Preview → Source mode → Reading view";
                                if icon_btn(ui, icon, crate::i18n::tr(tip), false, p) {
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

        // ---- the scripts that run, wherever the user is: seen, shown and stopped from here ----
        // (not the one whose output tab is shown: it says so itself)
        let busy: Vec<(PathBuf, bool)> = notes_script::running(&self.core)
            .into_iter()
            .filter(|(rel, _)| *tab != Tab::Output(rel.clone()))
            .collect();
        if !busy.is_empty() && !self.settings {
            // above the status bar of a note
            let up = if matches!(tab, Tab::Note(rel) if self.core.vault.note(rel).is_some()) {
                30.0
            } else {
                0.0
            };
            egui::Area::new(Id::unique("scripts running"))
                .pivot(Align2::RIGHT_BOTTOM)
                .fixed_pos(main.right_bottom() - Vec2::new(0.0, up))
                .order(egui::Order::Foreground)
                // (the area itself, not only what it draws: a part cut off must take no
                // click meant for a sidebar)
                .constrain_to(main)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(p.side)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius {
                            nw: 8,
                            ne: 0,
                            sw: 0,
                            se: 0,
                        })
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            for (rel, waits) in busy {
                                ui.horizontal(|ui| {
                                    if !waits {
                                        ui.add(egui::Spinner::new().size(12.0));
                                    }
                                    let text =
                                        RichText::new(notes_script::running_text(&rel, waits))
                                            .size(12.5)
                                            .color(if waits { p.accent } else { p.muted });
                                    if ui
                                        .add(egui::Label::new(text).sense(Sense::click()))
                                        .on_hover_text(crate::i18n::tr("Show the output"))
                                        .clicked()
                                    {
                                        acts.push(Act::Cmd(Command::Show {
                                            tab: Tab::Output(rel.clone()),
                                            new_tab: true,
                                        }));
                                    }
                                    if icon_btn(
                                        ui,
                                        "pause",
                                        crate::i18n::tr("Stop the script"),
                                        false,
                                        p,
                                    ) {
                                        acts.push(Act::Cmd(Command::StopScript(Some(rel))));
                                    }
                                });
                            }
                        });
                });
        }
    }
}

#[cfg(test)]
mod vault_action_tests {
    use super::*;

    /// The status bar of a note takes no click outside the notes area, also where that is
    /// narrower than the bar: what lies beside the area (a sidebar's button) gets it.
    #[test]
    fn the_status_bar_takes_no_click_beside_a_narrow_notes_area() {
        let (_vault, mut app) =
            extras::review_tests::Vault::open("narrow-status", &[("A.md", b"some words")]);
        app.open(PathBuf::from("A.md"), false);
        let tab = app.tab();
        let (ctx, p) = (egui::Context::default(), pal(true));
        let main = Rect::from_min_max(Pos2::new(300.0, 0.0), Pos2::new(400.0, 600.0));
        // (a button of a sidebar, where a bar as wide as its text would reach)
        let beside = Rect::from_min_max(Pos2::new(200.0, 570.0), Pos2::new(290.0, 600.0));
        let at = beside.center();
        let mut clicked = false;
        let mut frame = |events: Vec<egui::Event>, clicked: &mut bool| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                *clicked |= ui.put(beside, egui::Button::new("Send")).clicked();
                app.floating_bars(ui.ctx(), main, &tab, Mode::Live, &p, &mut vec![]);
            });
            out.textures_delta.clear();
        };
        for _ in 0..3 {
            frame(vec![], &mut clicked);
        }
        let bar = ctx
            .memory(|m| m.area_rect(Id::unique("status")))
            .expect("the bar is shown");
        assert!(bar.contains(at), "the bar reaches over {at:?}: {bar:?}");
        frame(vec![egui::Event::PointerMoved(at)], &mut clicked);
        for pressed in [true, false] {
            let event = egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![event], &mut clicked);
        }
        assert!(clicked, "the click beside the notes area went to the bar");
    }

    /// The links a rename rewrote are told in the status bar of a note while they are
    /// written (`Vault::save_relinks`), and no longer once they are on disk.
    #[test]
    fn the_status_bar_tells_of_the_links_being_written() {
        let (vault, mut app) = extras::review_tests::Vault::open(
            "relinks-status",
            &[
                ("Hub.md", b"hub"),
                ("A.md", b"[[Hub]]"),
                ("B.md", b"[[Hub]]"),
            ],
        );
        app.open(PathBuf::from("A.md"), false);
        app.rename("Hub.md".into(), "Center".into());
        let (ctx, p) = (egui::Context::default(), pal(true));
        let main = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0));
        let shown = |app: &mut App| {
            let tab = app.tab();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.floating_bars(ui.ctx(), main, &tab, Mode::Live, &p, &mut vec![]);
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        shown(&mut app); // (an area shows nothing in its first frame)
        assert!(
            shown(&mut app).contains(&"Updating links… (2 left)".to_string()),
            "{:?}",
            shown(&mut app)
        );
        assert_eq!(fs::read_to_string(vault.0.join("B.md")).unwrap(), "[[Hub]]");
        app.relinks_written();
        assert!(
            !shown(&mut app)
                .iter()
                .any(|t| t.starts_with("Updating links")),
            "{:?}",
            shown(&mut app)
        );
        assert_eq!(
            fs::read_to_string(vault.0.join("B.md")).unwrap(),
            "[[Center]]"
        );
    }

    #[test]
    fn switch_drops_a_rename_already_queued_by_the_old_editor() {
        let (one, mut app) =
            extras::review_tests::Vault::open("frame-rename-one", &[("Plan.md", b"one")]);
        let (two, _) =
            extras::review_tests::Vault::open("frame-rename-two", &[("Plan.md", b"two")]);
        let actions = vec![
            Act::SwitchVault(two.0.clone()),
            Act::Rename("Plan.md".into(), "Other".into()),
        ];
        app.apply_vault_actions(Some(&one.0), actions, &egui::Context::default());
        assert_eq!(app.core.vault.root, Some(two.0.clone()));
        assert_eq!(fs::read(two.0.join("Plan.md")).unwrap(), b"two");
        assert!(!two.0.join("Other.md").exists());
    }
}
