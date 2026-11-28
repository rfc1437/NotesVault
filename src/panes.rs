//! Split panes, stacked tabs, pop-out windows and the web viewer.
//!
//! The focused pane's tabs live in `App::tabs`/`active`/`hist`; the others wait in `App::panes`.
//! To draw or change another pane its state is swapped in, so all tab code keeps working on
//! `self.tabs`.
use super::*;

#[derive(Default)]
pub struct Pane {
    tabs: Vec<TabS>,
    active: usize,
    hist: Vec<Tab>,
    hist_pos: usize,
    stacked: bool,
}

impl Pane {
    fn single(tab: Tab, mode: Mode) -> Self {
        Pane { tabs: vec![TabS { tab, mode }], ..Default::default() }
    }
}

/// A pane in its own OS window.
pub struct PopOut {
    id: egui::ViewportId,
    pane: Pane,
}

pub fn tab_title(t: &Tab) -> String {
    match t {
        Tab::Note(r) | Tab::Canvas(r) | Tab::Base(r) | Tab::File(r) => r.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        Tab::Graph => crate::i18n::tr("Graph view").into(),
        Tab::Empty => crate::i18n::tr("New tab").into(),
        Tab::Web(u) => u.split("://").nth(1).unwrap_or(u).split('/').next().unwrap_or(u).to_string(),
    }
}

impl App {
    fn swap_with(&mut self, p: &mut Pane) {
        std::mem::swap(&mut self.tabs, &mut p.tabs);
        std::mem::swap(&mut self.active, &mut p.active);
        std::mem::swap(&mut self.hist, &mut p.hist);
        std::mem::swap(&mut self.hist_pos, &mut p.hist_pos);
        std::mem::swap(&mut self.stacked, &mut p.stacked);
    }

    fn swap_pane(&mut self, i: usize) {
        let mut p = std::mem::take(&mut self.panes[i]);
        self.swap_with(&mut p);
        self.panes[i] = p;
    }

    /// Every tab that is shown: in all panes and windows.
    pub(crate) fn each_shown_tab(&mut self, f: &mut dyn FnMut(&mut Tab)) {
        let panes = self.panes.iter_mut().chain(self.popouts.iter_mut().map(|w| &mut w.pane));
        self.tabs.iter_mut().chain(panes.flat_map(|p| p.tabs.iter_mut())).map(|t| &mut t.tab).for_each(f);
    }

    /// Every tab there is: in all panes and windows, shown or in a history.
    pub(crate) fn each_tab(&mut self, f: &mut dyn FnMut(&mut Tab)) {
        let panes = self.panes.iter_mut().chain(self.popouts.iter_mut().map(|w| &mut w.pane));
        let tabs = panes.flat_map(|p| p.tabs.iter_mut().map(|t| &mut t.tab).chain(&mut p.hist));
        self.tabs.iter_mut().map(|t| &mut t.tab).chain(&mut self.hist).chain(tabs).for_each(f);
    }

    /// Make pane `i` the one that menus, shortcuts and commands work on.
    pub(crate) fn focus_pane(&mut self, i: usize) {
        if i == self.focus || i >= self.panes.len() {
            return;
        }
        self.flush();
        self.live_edit = None;
        self.swap_pane(self.focus);
        self.swap_pane(i);
        self.focus = i;
    }

    /// Open the current tab again in a new pane to the right (or below).
    pub(crate) fn split(&mut self, down: bool) {
        let (tab, mode) = (self.tab(), self.mode());
        self.split_down = down;
        self.panes.insert(self.focus + 1, Pane::single(tab, mode));
        self.focus_pane(self.focus + 1);
    }

    /// Close the focused pane (when its last tab closes).
    pub(crate) fn close_pane(&mut self) {
        if self.panes.len() < 2 {
            return;
        }
        self.panes.remove(self.focus);
        self.tabs.clear();
        self.hist.clear();
        self.active = 0;
        self.hist_pos = 0;
        self.stacked = false;
        self.focus = self.focus.min(self.panes.len() - 1);
        // the pane at `focus` holds real tabs now; take them in, leaving a placeholder
        let i = self.focus;
        self.swap_pane(i);
    }

    /// File ▸ New Window: an empty tab in a window of its own.
    pub(crate) fn new_window(&mut self) {
        self.popout_n += 1;
        self.popouts.push(PopOut { id: egui::ViewportId::from_hash_of(("popout", self.popout_n)), pane: Pane::single(Tab::Empty, self.default_mode) });
    }

    /// Move the current tab into its own window.
    pub(crate) fn pop_out(&mut self) {
        let (tab, mode) = (self.tab(), self.mode());
        if tab == Tab::Empty {
            return;
        }
        self.apply_close(self.active);
        self.popout_n += 1;
        self.popouts.push(PopOut { id: egui::ViewportId::from_hash_of(("popout", self.popout_n)), pane: Pane::single(tab, mode) });
    }

    fn apply_close(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.tabs.remove(i);
            if self.tabs.is_empty() {
                if self.panes.len() > 1 {
                    self.close_pane();
                    return;
                }
                self.tabs.push(TabS { tab: Tab::Empty, mode: self.default_mode });
            }
            if self.active >= i && self.active > 0 {
                self.active -= 1;
            }
            self.active = self.active.min(self.tabs.len() - 1);
        }
    }

    pub(crate) fn close_tab(&mut self, i: usize) {
        self.flush();
        self.live_edit = None;
        let i = if i == usize::MAX { self.active } else { i };
        self.apply_close(i);
        // the copy of a saved file is kept for the watcher only while a tab shows the file
        let tabs = self.tabs.iter().chain(self.panes.iter().chain(self.popouts.iter().map(|w| &w.pane)).flat_map(|p| &p.tabs));
        let shown: HashSet<&Path> = tabs.filter_map(|t| match &t.tab {
            Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) => Some(p.as_path()),
            _ => None,
        }).collect();
        self.written.retain(|rel, _| shown.contains(rel.as_path()));
    }

    /// Put the tab at `from` into slot `to` of the current order (0 = first, `tabs.len()` = last).
    /// The active tab stays active.
    pub(crate) fn move_tab(&mut self, from: usize, to: usize) {
        let n = self.tabs.len();
        if from >= n || to > n {
            return;
        }
        let to = if to > from { to - 1 } else { to };
        if to == from {
            return;
        }
        let t = self.tabs.remove(from);
        self.tabs.insert(to, t);
        self.active = if self.active == from {
            to
        } else if from < self.active && self.active <= to {
            self.active - 1
        } else if to <= self.active && self.active < from {
            self.active + 1
        } else {
            self.active
        };
    }

    /// Tab headers of the pane whose tabs are in `self.tabs`.
    pub(crate) fn tab_strip(&self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>, avail: f32, h: f32, salt: usize) {
        let tw = (avail.max(100.0) / self.tabs.len().max(1) as f32).clamp(60.0, 230.0);
        let mut rects = Vec::with_capacity(self.tabs.len());
        // the tab being dragged along the strip, and whether it was dropped this frame
        let mut drag: Option<(usize, bool)> = None;
        for (i, t) in self.tabs.iter().enumerate() {
            let title = tab_title(&t.tab);
            let on = i == self.active;
            let (r, resp) = ui.allocate_exact_size(Vec2::new(tw, h), Sense::click_and_drag());
            rects.push(r);
            if resp.dragged() || resp.drag_stopped() {
                drag = Some((i, resp.drag_stopped()));
            }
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
            let xresp = ui.interact(xr, Id::new(("tabclose", salt, i)), Sense::click());
            if on || resp.hovered() || xresp.hovered() {
                if xresp.hovered() {
                    ui.painter().rect_filled(xr, 4.0, p.hover);
                }
                icons::draw(ui.painter(), xr.shrink(4.0), "close", p.muted);
            }
            if xresp.clicked() || resp.middle_clicked() {
                acts.push(Act::CloseTab(i));
            } else if resp.clicked() {
                acts.push(Act::SelectTab(i));
            }
            resp.context_menu(|ui| {
                for (label, a) in [
                    ("Close", Act::CloseTab(i)),
                    ("Split right", Act::Split(false)),
                    ("Split down", Act::Split(true)),
                    ("Open in new window", Act::PopOut),
                    (if self.stacked { "Unstack tabs" } else { "Stack tabs" }, Act::ToggleStacked),
                ] {
                    if ui.button(crate::i18n::tr(label)).clicked() {
                        acts.push(Act::SelectTab(i));
                        acts.push(a);
                        ui.close();
                    }
                }
            });
        }
        // dragging a tab: an insertion cue at the slot under the pointer, dropping reorders
        if let (Some((from, dropped)), Some(pos)) = (drag, ui.input(|i| i.pointer.interact_pos())) {
            let slot = rects.iter().filter(|r| r.center().x < pos.x).count();
            if slot != from && slot != from + 1 {
                let x = rects.get(slot).map_or(rects[rects.len() - 1].right() + 2.0, |r| r.left() - 2.0);
                let y = rects[from].y_range();
                ui.painter().vline(x, (y.min + 6.0)..=(y.max - 2.0), Stroke::new(2.0, p.accent));
                if dropped {
                    acts.push(Act::MoveTab(from, slot));
                }
            }
            if !dropped {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                egui::Area::new(Id::new(("tabdrag", salt))).order(egui::Order::Tooltip).fixed_pos(pos + Vec2::new(12.0, 6.0)).interactable(false).show(ui.ctx(), |ui| {
                    egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                        ui.label(tab_title(&self.tabs[from].tab));
                    });
                });
            }
        }
        if icon_btn(ui, "plus", crate::i18n::tr("New tab"), false, p) {
            acts.push(Act::NewTab);
        }
    }

    /// Everything below the title bar: one pane, or several side by side / on top of each other.
    pub(crate) fn panes_ui(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, p: &Pal) {
        self.pane_key = 0;
        self.keys_here = true;
        if self.panes.len() == 1 {
            self.pane_body(ui, acts, p);
            return;
        }
        let rect = ui.max_rect();
        let n = self.panes.len();
        let mut new_focus = None;
        let mut out = vec![];
        for i in 0..n {
            let f = |k: usize| k as f32 / n as f32;
            let r = if self.split_down {
                Rect::from_x_y_ranges(rect.x_range(), (rect.top() + rect.height() * f(i))..=(rect.top() + rect.height() * f(i + 1)))
            } else {
                Rect::from_x_y_ranges((rect.left() + rect.width() * f(i))..=(rect.left() + rect.width() * f(i + 1)), rect.y_range())
            };
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("pane", i)).layout(egui::Layout::top_down(Align::Min)));
            cui.set_clip_rect(r);
            if i != self.focus {
                self.swap_pane(i);
            }
            self.pane_key = i;
            self.keys_here = i == self.focus;
            let mut a = vec![];
            egui::Frame::new().fill(p.side).show(&mut cui, |ui| {
                ui.set_width(r.width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(6.0);
                    self.tab_strip(ui, p, &mut a, r.width() - 60.0, 34.0, i);
                });
            });
            ui.painter().hline(r.x_range(), cui.min_rect().bottom(), Stroke::new(1.0, p.border));
            self.pane_body(&mut cui, &mut a, p);
            if i != self.focus {
                self.swap_pane(i);
            }
            let pressed = ui.input(|inp| inp.pointer.any_pressed() && inp.pointer.interact_pos().is_some_and(|pos| r.contains(pos)));
            if (pressed || !a.is_empty()) && i != self.focus {
                new_focus = Some(i);
            }
            out.extend(a);
            if i + 1 < n {
                if self.split_down {
                    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, p.border));
                } else {
                    ui.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, p.border));
                }
            }
        }
        if let Some(i) = new_focus {
            self.focus_pane(i);
        }
        acts.extend(out);
    }

    /// One pane: the active tab, or all its tabs side by side when stacked.
    fn pane_body(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, p: &Pal) {
        if !self.stacked || self.tabs.len() < 2 {
            self.main_area(ui, acts, p);
            return;
        }
        // stacked tabs: every tab is a column with its title on a vertical spine
        let n = self.tabs.len();
        let avail = ui.available_width();
        let spine = 30.0;
        let colw = ((avail - spine * n as f32) / n as f32).max(480.0);
        let height = ui.available_height();
        let (keep, pane_keys) = (self.active, self.keys_here);
        egui::ScrollArea::horizontal().id_salt("stack").auto_shrink(false).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for j in 0..n {
                    let (sr, sresp) = ui.allocate_exact_size(Vec2::new(spine, height), Sense::click());
                    ui.painter().rect_filled(sr, 0.0, if j == keep { p.bg } else { p.side });
                    ui.painter().vline(sr.left(), sr.y_range(), Stroke::new(1.0, p.border));
                    let g = ui.painter().layout_no_wrap(tab_title(&self.tabs[j].tab), FontId::proportional(13.0), if j == keep { p.text } else { p.muted });
                    let pos = Pos2::new(sr.center().x + g.size().y / 2.0, sr.top() + 12.0);
                    ui.painter().add(egui::epaint::TextShape::new(pos, g, p.text).with_angle(std::f32::consts::FRAC_PI_2));
                    if sresp.clicked() {
                        acts.push(Act::SelectTab(j));
                    }
                    let (cr, _) = ui.allocate_exact_size(Vec2::new(colw, height), Sense::hover());
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(cr).id_salt(("stackcol", j)).layout(egui::Layout::top_down(Align::Min)));
                    cui.set_clip_rect(cr.intersect(ui.clip_rect()));
                    self.active = j;
                    self.keys_here = pane_keys && j == keep;
                    let mut a = vec![];
                    self.main_area(&mut cui, &mut a, p);
                    let pressed = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|pos| cr.contains(pos)));
                    if pressed || !a.is_empty() {
                        acts.push(Act::SelectTab(j));
                    }
                    acts.extend(a);
                }
            });
        });
        self.active = keep;
        self.keys_here = pane_keys;
    }

    /// Windows holding popped-out tabs.
    pub(crate) fn popouts_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let mut pops = std::mem::take(&mut self.popouts);
        pops.retain_mut(|po| {
            let title = po.pane.tabs.get(po.pane.active).map(|t| tab_title(&t.tab)).unwrap_or_default();
            let builder = egui::ViewportBuilder::default().with_title(format!("{title} — {APP_TITLE}")).with_inner_size([820.0, 720.0]);
            let mut open = true;
            let mut pane = std::mem::take(&mut po.pane);
            let web_before = self.web_want.len();
            ctx.show_viewport_immediate(po.id, builder, |ui, _class| {
                self.swap_with(&mut pane);
                self.pane_key = 1000;
                self.keys_here = true; // a window has its own keyboard input
                let mut acts = vec![];
                egui::Panel::top("ptabs").exact_size(36.0).frame(egui::Frame::new().fill(p.side)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.add_space(8.0);
                        let w = ui.available_width() - 40.0;
                        self.tab_strip(ui, p, &mut acts, w, 36.0, 1000);
                    });
                });
                egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg)).show(ui, |ui| {
                    self.main_area(ui, &mut acts, p);
                });
                // structural commands belong to the main window
                acts.retain(|a| !matches!(a, Act::Split(_) | Act::PopOut | Act::ToggleStacked));
                let ctx2 = ui.ctx().clone();
                for a in acts {
                    if let Act::CloseTab(i) = a {
                        let i = if i == usize::MAX { self.active } else { i };
                        if i < self.tabs.len() {
                            self.tabs.remove(i);
                        }
                        self.active = self.active.min(self.tabs.len().saturating_sub(1));
                        continue;
                    }
                    self.apply(a, &ctx2);
                }
                if ui.input(|i| i.viewport().close_requested()) || self.tabs.is_empty() {
                    open = false;
                }
                self.swap_with(&mut pane);
            });
            // web pages are only shown in the main window
            self.web_want.truncate(web_before);
            po.pane = pane;
            open
        });
        // a window may have opened more pop-outs meanwhile
        pops.append(&mut self.popouts);
        self.popouts = pops;
    }

    /// Note, canvas, base, file, graph or web page of the active tab, with the navigation row.
    pub(crate) fn main_area(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, p: &Pal) {
        let tab = self.tab();
        let mode = self.mode();
        // navigation row: back / forward, breadcrumb, view toggle, more
        ui.horizontal(|ui| {
            ui.set_height(40.0);
            ui.add_space(10.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            if icon_btn(ui, "back", crate::i18n::tr("Navigate back"), false, p) {
                acts.push(Act::Back);
            }
            if icon_btn(ui, "forward", crate::i18n::tr("Navigate forward"), false, p) {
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
                    icon_menu(ui, "more", "More options", p, |ui| {
                        ui.set_min_width(250.0);
                        // the original's ⋯ menu, top to bottom
                        let tr = crate::i18n::tr;
                        let item = |ui: &mut egui::Ui, acts: &mut Vec<Act>, label: &str, a: Act| {
                            if ui.button(tr(label)).clicked() {
                                acts.push(a);
                                ui.close();
                            }
                        };
                        let note = matches!(tab, Tab::Note(_));
                        if note {
                            if ui.add(egui::Button::selectable(self.doc_backlinks, tr("Backlinks in document"))).clicked() {
                                acts.push(Act::DocBacklinks);
                                ui.close();
                            }
                            if ui.add(egui::Button::selectable(mode == Mode::Reading, tr("Reading view"))).clicked() {
                                acts.push(Act::ToggleReading);
                                ui.close();
                            }
                            if ui.add(egui::Button::selectable(mode == Mode::Source, tr("Source mode"))).clicked() {
                                acts.push(Act::SetMode(if mode == Mode::Source { Mode::Live } else { Mode::Source }));
                                ui.close();
                            }
                            ui.separator();
                        }
                        item(ui, acts, "Split right", Act::Split(false));
                        item(ui, acts, "Split down", Act::Split(true));
                        item(ui, acts, "Open in new window", Act::PopOut);
                        ui.separator();
                        item(ui, acts, "Rename…", Act::StartRename(cur.clone()));
                        item(ui, acts, "Move file to…", Act::Palette(PKind::MoveTo));
                        item(ui, acts, if self.bookmarked(&cur) { "Remove bookmark" } else { "Bookmark…" }, Act::ToggleBookmark(cur.clone()));
                        if note {
                            item(ui, acts, "Merge entire file with…", Act::Palette(PKind::Merge));
                            item(ui, acts, "Add file property", Act::AddProperty);
                            item(ui, acts, "Export to PDF…", Act::Menu("export_pdf"));
                            ui.separator();
                            item(ui, acts, "Find…", Act::Find(false));
                            item(ui, acts, "Replace…", Act::Find(true));
                        }
                        ui.separator();
                        ui.menu_button(tr("Copy path"), |ui| {
                            let vault = self.vault.clone().unwrap_or_default();
                            for (label, text) in [
                                ("Copy NotesVault URL", self.uri_for(&cur)),
                                ("Copy relative path", rel_str(&cur)),
                                ("Copy absolute path", vault.join(&cur).display().to_string()),
                            ] {
                                if ui.button(tr(label)).clicked() {
                                    ui.ctx().copy_text(text);
                                    ui.close();
                                }
                            }
                        });
                        ui.separator();
                        if note {
                            item(ui, acts, "Open version history", Act::Recovery);
                        }
                        ui.menu_button(tr("Open linked view"), |ui| {
                            for (label, v) in [("Backlinks", RightView::Backlinks), ("Outgoing links", RightView::Outgoing), ("Outline", RightView::Outline)] {
                                if ui.button(tr(label)).clicked() {
                                    acts.push(Act::RightView(v));
                                    ui.close();
                                }
                            }
                        });
                        ui.separator();
                        item(ui, acts, "Open in default app", Act::Menu("open_default"));
                        item(ui, acts, if cfg!(target_os = "macos") { "Reveal in Finder" } else { "Show in system explorer" }, Act::Menu("reveal_os"));
                        item(ui, acts, "Reveal file in navigation", Act::Reveal(cur.clone()));
                        ui.separator();
                        item(ui, acts, "Delete file", Act::AskDelete(cur.clone()));
                    });
                    if let Tab::Note(_) = tab {
                        let (icon, tip) = if mode == Mode::Reading { ("pencil", "Switch to editing view") } else { ("book", "Switch to reading view") };
                        if icon_btn(ui, icon, &format!("{tip} ({})", key_hint("E")), false, p) {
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
                    ui.label(RichText::new(crate::i18n::tr("No file is open")).size(22.0).color(p.muted));
                    ui.add_space(12.0);
                    for (t, a) in [
                        (format!("Create new note ({})", key_hint("N")), Act::NewNote(PathBuf::new())),
                        (format!("Go to file ({})", key_hint("O")), Act::Palette(PKind::Switcher)),
                        ("Open graph view".to_string(), Act::Graph),
                        ("Open web viewer".to_string(), Act::OpenWeb(String::new())),
                        ("Close".to_string(), Act::CloseTab(usize::MAX)),
                    ] {
                        if ui.add(egui::Label::new(RichText::new(t).size(15.0).color(p.accent)).sense(Sense::click())).clicked() {
                            acts.push(a);
                        }
                        ui.add_space(4.0);
                    }
                });
            }
            Tab::Note(rel) | Tab::Canvas(rel) | Tab::Base(rel) if self.unreadable.contains(&rel) => {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(crate::i18n::tr("“{}” could not be read. It is not shown and stays untouched.").replace("{}", &rel_str(&rel))).color(p.muted)));
            }
            Tab::Graph => self.graph(ui, acts, p),
            Tab::Web(url) => self.web_view(ui, &url, p),
            Tab::File(rel) if md::is_media(&rel_str(&rel)) => media::view(ui, &vault.join(&rel), p),
            Tab::File(rel) => {
                egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(20.0);
                        ui.add(egui::Image::new(format!("file://{}", vault.join(&rel).display())).max_width(ui.available_width() - 40.0));
                    });
                });
            }
            Tab::Base(rel) => {
                let ix = self.base_index();
                let this = ix.path_index(&rel_str(&rel));
                let folder = rel.parent().map(rel_str).unwrap_or_default();
                bases::ui::set_vault(&vault);
                let mut outs = vec![];
                let keys = self.keys_here;
                if let Some((b, st)) = self.bases.get_mut(&rel) {
                    egui::ScrollArea::both().id_salt(("base", &rel)).auto_shrink(false).show(ui, |ui| {
                        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 6, bottom: 40 }).show(ui, |ui| {
                            outs = bases::ui::show(ui, b, st, &ix, this, &folder, p, false, keys);
                        });
                    });
                }
                self.base_outs(outs, Some(&rel), acts);
            }
            Tab::Canvas(rel) => {
                let mut outs = vec![];
                let mut save = false;
                {
                    let ix = self.link_index();
                    let resolve = |t: &str| ix.resolve(t);
                    let rx = Rx::new(p, size, &vault, &resolve);
                    let (notes, note_ix) = (&self.notes, &self.note_ix);
                    let note_text = |f: &str| find_note(notes, note_ix, Path::new(f)).map(|i| notes[i].text.clone());
                    if let Some(view) = self.canvases.get_mut(&rel) {
                        outs = canvas::show(ui, view, &rx, &note_text);
                        // a change is saved once the pointer lets go, not in the middle of a drag
                        save = view.dirty && !ui.input(|i| i.pointer.any_down());
                    }
                }
                if save {
                    // as a pending edit: held back by a conflict, and kept and tried again when the write fails
                    self.flush();
                }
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
            Tab::Note(rel) => self.note_view(ui, &rel, mode, &vault, p, acts),
        }
    }

    // ---------- web viewer ----------

    /// Address bar plus the page; the page itself is a native web view placed over this area.
    fn web_view(&mut self, ui: &mut egui::Ui, url: &str, p: &Pal) {
        let key = self.active_web_key();
        let buf = self.web_bufs.entry(key).or_insert_with(|| url.to_string());
        let mut go = None;
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            icons::draw(ui.painter(), Rect::from_min_size(ui.cursor().min, Vec2::splat(24.0)), "globe", p.muted);
            ui.add_space(28.0);
            let r = ui.add(egui::TextEdit::singleline(buf).hint_text(crate::i18n::tr("Search or enter a web address")).desired_width(ui.available_width() - 120.0).margin(Vec2::new(8.0, 5.0)));
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                go = Some(buf.clone());
            }
            if ui.button(crate::i18n::tr("Open in browser")).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(buf.clone()));
            }
        });
        ui.add_space(4.0);
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        if let Some(u) = go {
            let u = web_address(&u);
            self.web_bufs.insert(key, u.clone());
            if let Some(t) = self.tabs.get_mut(self.active) {
                t.tab = Tab::Web(u);
            }
        }
        let url = match self.tab() {
            Tab::Web(u) => u,
            _ => return,
        };
        if url.is_empty() {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Enter an address above.", FontId::proportional(16.0), p.muted);
            return;
        }
        if cfg!(any(target_os = "macos", target_os = "windows")) {
            self.web_want.push((key, url, rect));
        } else {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Web pages open in your browser on this system.", FontId::proportional(16.0), p.muted);
        }
    }

    /// Identifies a web tab across frames: pane, tab position and the tab's identity.
    fn active_web_key(&self) -> u64 {
        (self.pane_key as u64) << 32 | self.active as u64
    }

    /// Create, move, show and hide the native web views for this frame.
    pub(crate) fn sync_webviews(&mut self, frame: &eframe::Frame, ctx: &egui::Context) {
        let want = std::mem::take(&mut self.web_want);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let z = ctx.zoom_factor();
            let bounds = |r: Rect| wry::Rect { position: wry::dpi::LogicalPosition::new(r.left() * z, r.top() * z).into(), size: wry::dpi::LogicalSize::new(r.width() * z, r.height() * z).into() };
            // hide the ones not drawn this frame; free those of closed tabs after a while
            for (k, (wv, url, seen)) in self.webviews.iter_mut() {
                match want.iter().find(|(wk, _, _)| wk == k) {
                    Some((_, u, r)) => {
                        let _ = wv.set_bounds(bounds(*r));
                        let _ = wv.set_visible(!self.settings && self.palette.is_none() && self.slides.is_none() && self.confirm_delete.is_none());
                        if u != url {
                            let _ = wv.load_url(u);
                            *url = u.clone();
                        }
                        *seen = 0;
                    }
                    None => {
                        let _ = wv.set_visible(false);
                        *seen += 1;
                    }
                }
            }
            self.webviews.retain(|_, (_, _, seen)| *seen < 600);
            for (k, u, r) in want {
                if !self.webviews.contains_key(&k) {
                    if let Ok(wv) = wry::WebViewBuilder::new().with_url(&u).with_bounds(bounds(r)).build_as_child(frame) {
                        self.webviews.insert(k, (wv, u, 0));
                    }
                }
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (want, frame, ctx);
        }
    }
}

/// "example.org" -> "https://example.org"; other text becomes a web search.
pub fn web_address(s: &str) -> String {
    let s = s.trim();
    if s.starts_with("http://") || s.starts_with("https://") || s.starts_with("file://") || s.is_empty() {
        s.to_string()
    } else if s.contains('.') && !s.contains(' ') {
        format!("https://{s}")
    } else {
        format!("https://duckduckgo.com/?q={}", sys::pct_encode(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_follows_the_note_across_panes_popouts_and_history() {
        let dir = std::env::temp_dir().join(format!("nv-pane-rename-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("Old.md"), "note").unwrap();
        fs::write(dir.join("Other.md"), "other").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        app.open("Old.md".into(), false);
        app.pop_out();
        app.open("Old.md".into(), false);
        app.split(false);
        app.rename("Old.md".into(), "New".into());

        let focused = app.tab();
        let popout = &app.popouts[0].pane;
        let popped = popout.tabs[popout.active].tab.clone();
        app.focus_pane(0);
        let unfocused = app.tab();
        app.open("Other.md".into(), false);
        app.apply(Act::Back, &egui::Context::default());
        let back = app.tab();
        drop(app);
        fs::remove_dir_all(dir).unwrap();

        let renamed = Tab::Note("New.md".into());
        assert_eq!([focused, unfocused, popped, back], [renamed.clone(), renamed.clone(), renamed.clone(), renamed]);
    }

    #[test]
    fn split_and_close() {
        let dir = std::env::temp_dir().join("notesvault-pane-test");
        let _ = fs::create_dir_all(&dir);
        for f in ["a.md", "b.md"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        let mut app = App::new();
        app.open_vault(dir);
        app.open(PathBuf::from("a.md"), false);
        app.split(false);
        assert_eq!((app.panes.len(), app.focus), (2, 1));
        app.open(PathBuf::from("b.md"), false);
        app.focus_pane(0);
        assert_eq!(app.tab(), Tab::Note(PathBuf::from("a.md")));
        app.focus_pane(1);
        assert_eq!(app.tab(), Tab::Note(PathBuf::from("b.md")));
        app.close_tab(usize::MAX);
        assert_eq!((app.panes.len(), app.focus), (1, 0));
        assert_eq!(app.tab(), Tab::Note(PathBuf::from("a.md")));
        assert_eq!(web_address("example.org"), "https://example.org");
        assert!(web_address("rust egui").starts_with("https://duckduckgo.com/?q=rust"));
    }

    #[test]
    fn move_tab_keeps_active() {
        let dir = std::env::temp_dir().join("notesvault-movetab-test");
        let _ = fs::create_dir_all(&dir);
        for f in ["a.md", "b.md", "c.md"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        let mut app = App::new();
        app.open_vault(dir);
        app.open(PathBuf::from("a.md"), false);
        app.open(PathBuf::from("b.md"), true);
        app.open(PathBuf::from("c.md"), true);
        let order = |app: &App| app.tabs.iter().map(|t| tab_title(&t.tab)).collect::<Vec<_>>();
        assert_eq!((order(&app), app.active), (vec!["a".to_string(), "b".into(), "c".into()], 2));
        // the active tab moves to the front and stays active
        app.move_tab(2, 0);
        assert_eq!((order(&app), app.active), (vec!["c".to_string(), "a".into(), "b".into()], 0));
        // another tab moves past the active one, which keeps its identity
        app.move_tab(1, 3);
        assert_eq!((order(&app), app.tab()), (vec!["c".to_string(), "b".into(), "a".into()], Tab::Note(PathBuf::from("c.md"))));
        app.active = 2;
        app.move_tab(0, 2);
        assert_eq!((order(&app), app.tab()), (vec!["b".to_string(), "c".into(), "a".into()], Tab::Note(PathBuf::from("a.md"))));
        // dropping on its own slot or out of range changes nothing
        app.move_tab(1, 1);
        app.move_tab(1, 2);
        app.move_tab(7, 0);
        assert_eq!((order(&app), app.active), (vec!["b".to_string(), "c".into(), "a".into()], 2));
        // the saved session carries the new order
        let session = app.session();
        let lines: Vec<&str> = session.lines().map(|l| l.split('\t').last().unwrap_or("")).collect();
        assert_eq!(lines, ["2", "b.md", "c.md", "a.md"]);
    }
}
