//! Split panes, stacked tabs, pop-out windows and the web viewer.
//!
//! The focused pane's tabs are the core's (`Workspace::tabs`/`active`/`hist`); the others wait
//! in `App::panes`.
//! To draw or change another pane its state is swapped in, so all tab code keeps working on
//! `self.core.ws.tabs`.
use super::*;

pub(crate) const POPOUT_PANE: usize = usize::MAX;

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
        Self::of(TabS::new(tab, mode))
    }
    fn of(tab: TabS) -> Self {
        Pane {
            tabs: vec![tab],
            ..Default::default()
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How often the tabs of the other panes and windows were gone through (`shown_elsewhere`).
    pub(crate) static WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The files shown in the other panes and windows (`Docs::shown_elsewhere`): every tab of
/// theirs is gone through, so this is asked only where something may be let go
/// (`Core::release`).
pub(crate) fn shown_elsewhere(panes: &[Pane], popouts: &[PopOut]) -> Vec<PathBuf> {
    #[cfg(test)]
    WALKS.set(WALKS.get() + 1);
    let panes = panes.iter().chain(popouts.iter().map(|w| &w.pane));
    panes
        .flat_map(|p| p.tabs.iter())
        .filter_map(|t| t.tab.file().cloned())
        .collect()
}

/// A pane in its own OS window.
pub struct PopOut {
    id: egui::ViewportId,
    pane: Pane,
}

pub use notes_core::workspace::tab_title;

impl App {
    fn swap_with(&mut self, p: &mut Pane) {
        std::mem::swap(&mut self.core.ws.tabs, &mut p.tabs);
        std::mem::swap(&mut self.core.ws.active, &mut p.active);
        std::mem::swap(&mut self.core.ws.hist, &mut p.hist);
        std::mem::swap(&mut self.core.ws.hist_pos, &mut p.hist_pos);
        std::mem::swap(&mut self.stacked, &mut p.stacked);
    }

    fn swap_pane(&mut self, i: usize) {
        let mut p = std::mem::take(&mut self.panes[i]);
        self.swap_with(&mut p);
        self.panes[i] = p;
    }

    /// What "Copy path" offers for the file `rel`: the link that opens it from anywhere, its
    /// path in the vault, and its whole path. That one is where the file is, in the vault's
    /// folder (`Vault::folder`): the path the vault is shown under can be a link, which
    /// leads to another folder's file of that name once it is pointed elsewhere.
    pub(crate) fn copy_paths(&self, rel: &Path) -> [(&'static str, String); 3] {
        let folder = self
            .core
            .vault
            .folder()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        [
            ("Copy NotesVault URL", self.uri_for(rel)),
            ("Copy relative path", rel_str(rel)),
            ("Copy absolute path", folder.join(rel).display().to_string()),
        ]
    }

    /// Every tab that is shown: in all panes and windows.
    #[cfg(test)]
    pub(crate) fn each_shown_tab(&mut self, f: &mut dyn FnMut(&mut Tab)) {
        let panes = self
            .panes
            .iter_mut()
            .chain(self.popouts.iter_mut().map(|w| &mut w.pane));
        self.core
            .ws
            .tabs
            .iter_mut()
            .chain(panes.flat_map(|p| p.tabs.iter_mut()))
            .map(|t| &mut t.tab)
            .for_each(f);
    }

    /// Every tab there is: in all panes and windows, shown or in a history.
    #[cfg(test)]
    pub(crate) fn each_tab(&mut self, f: &mut dyn FnMut(&mut Tab)) {
        self.core
            .ws
            .tabs
            .iter_mut()
            .map(|t| &mut t.tab)
            .chain(&mut self.core.ws.hist)
            .for_each(&mut *f);
        self.each_other_tab(f);
    }

    /// Every tab of the other panes and windows (those of the core's `Workspace` aside),
    /// shown or in a history.
    pub(crate) fn each_other_tab(&mut self, f: &mut dyn FnMut(&mut Tab)) {
        let panes = self
            .panes
            .iter_mut()
            .chain(self.popouts.iter_mut().map(|w| &mut w.pane));
        panes
            .flat_map(|p| p.tabs.iter_mut().map(|t| &mut t.tab).chain(&mut p.hist))
            .for_each(f);
    }

    /// Every tab shown in the other panes and windows.
    pub(crate) fn each_other_shown_tab(&mut self, f: &mut dyn FnMut(&mut Tab)) {
        let panes = self
            .panes
            .iter_mut()
            .chain(self.popouts.iter_mut().map(|w| &mut w.pane));
        panes
            .flat_map(|p| p.tabs.iter_mut())
            .map(|t| &mut t.tab)
            .for_each(f);
    }

    /// Make pane `i` the one that menus, shortcuts and commands work on.
    pub(crate) fn focus_pane(&mut self, i: usize) {
        if i == self.focus || i >= self.panes.len() {
            return;
        }
        self.save_typed();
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
        self.core.ws.tabs.clear();
        self.core.ws.hist.clear();
        self.core.ws.active = 0;
        self.core.ws.hist_pos = 0;
        self.stacked = false;
        self.focus = self.focus.min(self.panes.len() - 1);
        // the pane at `focus` holds real tabs now; take them in, leaving a placeholder
        let i = self.focus;
        self.swap_pane(i);
    }

    /// File ▸ New Window: an empty tab in a window of its own.
    pub(crate) fn new_window(&mut self) {
        self.popout_n += 1;
        self.popouts.push(PopOut {
            id: egui::ViewportId::from_hash_of(("popout", self.popout_n)),
            pane: Pane::single(Tab::Empty, self.core.ws.default_mode),
        });
    }

    /// Move the current tab into its own window.
    pub(crate) fn pop_out(&mut self) {
        if self.tab() == Tab::Empty {
            return;
        }
        // the tab itself moves: what it holds (an address being typed) goes along
        let Some(tab) = self.apply_close(self.core.ws.active) else {
            return;
        };
        self.popout_n += 1;
        self.popouts.push(PopOut {
            id: egui::ViewportId::from_hash_of(("popout", self.popout_n)),
            pane: Pane::of(tab),
        });
    }

    /// Take the tab at `i` out of the focused pane (`Workspace::take`); its last one closes
    /// the pane, where there are others.
    fn apply_close(&mut self, i: usize) -> Option<TabS> {
        if self.last_of_panes(i) {
            let tab = self.core.ws.tabs.remove(i);
            self.close_pane();
            return Some(tab);
        }
        self.core.ws.take(i)
    }

    /// The tab at `i` is the last one of the focused pane, and there are other panes.
    fn last_of_panes(&self, i: usize) -> bool {
        i < self.core.ws.tabs.len() && self.core.ws.tabs.len() == 1 && self.panes.len() > 1
    }

    /// Let go of the canvases and bases no tab shows any more, in any pane or window
    /// (`Core::release`). Called whenever tabs went, and once a frame for what was settled
    /// meanwhile (a save that went through on a later try).
    pub(crate) fn release_closed(&mut self) {
        self.with_core(|c, d| c.release(d));
    }

    /// Close the tab at `i` (`usize::MAX`: the active one): `Command::CloseTab`, unless it is
    /// the last one of a pane among others, which closes the pane.
    pub(crate) fn close_tab(&mut self, i: usize) {
        let i = if i == usize::MAX {
            self.core.ws.active
        } else {
            i
        };
        if !self.last_of_panes(i) {
            return self.run_cmd(Command::CloseTab(Some(i)));
        }
        self.save_typed();
        self.live_edit = None;
        self.apply_close(i);
        self.release_closed();
    }

    /// Put the tab at `from` into slot `to` of the current order (`Command::MoveTab`).
    #[cfg(test)]
    pub(crate) fn move_tab(&mut self, from: usize, to: usize) {
        self.run_cmd(Command::MoveTab { from, to });
    }

    /// Tab headers of the pane whose tabs are in `self.core.ws.tabs`.
    pub(crate) fn tab_strip(
        &self,
        ui: &mut egui::Ui,
        p: &Pal,
        acts: &mut Vec<Act>,
        avail: f32,
        h: f32,
        salt: usize,
    ) {
        let tw = (avail.max(100.0) / self.core.ws.tabs.len().max(1) as f32).clamp(60.0, 230.0);
        let mut rects = Vec::with_capacity(self.core.ws.tabs.len());
        // the tab being dragged along the strip, and whether it was dropped this frame
        let mut drag: Option<(usize, bool)> = None;
        for (i, t) in self.core.ws.tabs.iter().enumerate() {
            // (the output of a script that still runs says so, whatever tab is shown)
            let runs = matches!(&t.tab, Tab::Output(rel) if notes_script::run_of(&self.core, rel).is_some_and(|r| r.active()));
            let title = if runs {
                format!("{} …", tab_title(&t.tab))
            } else {
                tab_title(&t.tab)
            };
            let on = i == self.core.ws.active;
            let (r, resp) = ui.allocate_exact_size(Vec2::new(tw, h), Sense::click_and_drag());
            rects.push(r);
            if resp.dragged() || resp.drag_stopped() {
                drag = Some((i, resp.drag_stopped()));
            }
            let tr = Rect::from_min_max(Pos2::new(r.left(), r.top() + 4.0), r.max);
            if on {
                ui.painter().rect(
                    tr,
                    CornerRadius {
                        nw: 8,
                        ne: 8,
                        sw: 0,
                        se: 0,
                    },
                    p.bg,
                    Stroke::new(1.0, p.border),
                    egui::StrokeKind::Inside,
                );
                ui.painter().hline(
                    tr.x_range().shrink(1.0),
                    tr.bottom() - 0.5,
                    Stroke::new(2.0, p.bg),
                );
            } else if resp.hovered() {
                ui.painter().rect_filled(tr.shrink(3.0), 6.0, p.hover);
            }
            let mut job = LayoutJob::simple_singleline(
                title,
                FontId::proportional(13.5),
                if on { p.text } else { p.muted },
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(tw - 44.0);
            let g = ui.painter().layout_job(job);
            ui.painter().galley(
                Pos2::new(tr.left() + 14.0, tr.center().y - g.size().y / 2.0),
                g,
                p.text,
            );
            let xr = Rect::from_center_size(
                Pos2::new(tr.right() - 16.0, tr.center().y),
                Vec2::splat(18.0),
            );
            let xresp = ui.interact(xr, Id::unique(("tabclose", salt, i)), Sense::click());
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
                    (
                        if self.stacked {
                            "Unstack tabs"
                        } else {
                            "Stack tabs"
                        },
                        Act::ToggleStacked,
                    ),
                ] {
                    if ui.button(crate::i18n::tr(label)).clicked() {
                        acts.push(Act::SelectTab(i));
                        acts.push(a);
                        ui.close();
                    }
                }
                // (a script is run by the app alone, never by the system's Python)
                if let Tab::Note(f) | Tab::Canvas(f) | Tab::Base(f) | Tab::File(f) = &t.tab
                    && ui.button(crate::i18n::tr("Open in default app")).clicked()
                {
                    acts.push(Act::OpenDefault(f.clone()));
                    ui.close();
                }
            });
        }
        // dragging a tab: an insertion cue at the slot under the pointer, dropping reorders
        if let (Some((from, dropped)), Some(pos)) = (drag, ui.input(|i| i.pointer.interact_pos())) {
            let slot = rects.iter().filter(|r| r.center().x < pos.x).count();
            if slot != from && slot != from + 1 {
                let x = rects
                    .get(slot)
                    .map_or(rects[rects.len() - 1].right() + 2.0, |r| r.left() - 2.0);
                let y = rects[from].y_range();
                ui.painter()
                    .vline(x, (y.min + 6.0)..=(y.max - 2.0), Stroke::new(2.0, p.accent));
                if dropped {
                    acts.push(Act::MoveTab(from, slot));
                }
            }
            if !dropped {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                egui::Area::new(Id::unique(("tabdrag", salt)))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(pos + Vec2::new(12.0, 6.0))
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::new()
                            .fill(p.side)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.label(tab_title(&self.core.ws.tabs[from].tab));
                            });
                    });
            }
        }
        if icon_btn(ui, "plus", crate::i18n::tr("New tab"), false, p) {
            acts.push(Act::NewTab);
        }
    }

    /// What the raw input hook of the main window does for Bases (`bases::work::hook`): the
    /// base in front with the keys is the active tab of the focused pane, as the app stands
    /// after the frame before.
    /// While a custom shortcut is recorded, every key is the recording's. The app's shortcuts
    /// act at once, the others wait for a base that has the keys.
    pub(crate) fn base_keys_hook(&self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let front = match &self.core.ws.tabs.get(self.core.ws.active).map(|t| &t.tab) {
            Some(Tab::Base(rel)) if self.recording.is_none() => Some(bases::work::owner_of(rel)),
            _ => None,
        };
        let custom = self.hotkeys.iter().map(|(_, m, k)| (*m, *k));
        let fixed = crate::view::app_shortcuts().map(|(m, k, _)| (m, k));
        let menu = crate::view::window_menu_shortcuts().into_iter();
        use egui::gui_zoom::kb_shortcuts as zoom;
        let at_once = custom
            .chain(fixed)
            .chain(menu.map(|(_, m, k)| (m, k)))
            .map(|(m, k)| egui::KeyboardShortcut::new(m, k))
            // (egui's own: zoom)
            .chain([
                zoom::ZOOM_IN,
                zoom::ZOOM_IN_SECONDARY,
                zoom::ZOOM_OUT,
                zoom::ZOOM_RESET,
            ])
            .collect();
        bases::work::hook(ctx, raw, front, at_once);
    }

    /// Everything below the title bar: one pane, or several side by side / on top of each other.
    pub(crate) fn panes_ui(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, p: &Pal) {
        self.pane_key = 0;
        self.keys_here = true;
        self.in_panes = true;
        if self.panes.len() == 1 {
            self.pane_body(ui, acts, p);
            self.in_panes = false;
            return;
        }
        let rect = ui.max_rect();
        let n = self.panes.len();
        let mut new_focus = None;
        let mut out = vec![];
        for i in 0..n {
            let f = |k: usize| k as f32 / n as f32;
            let r = if self.split_down {
                Rect::from_x_y_ranges(
                    rect.x_range(),
                    (rect.top() + rect.height() * f(i))..=(rect.top() + rect.height() * f(i + 1)),
                )
            } else {
                Rect::from_x_y_ranges(
                    (rect.left() + rect.width() * f(i))..=(rect.left() + rect.width() * f(i + 1)),
                    rect.y_range(),
                )
            };
            let mut cui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(r)
                    .id_salt(("pane", i))
                    .layout(egui::Layout::top_down(Align::Min)),
            );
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
            ui.painter().hline(
                r.x_range(),
                cui.min_rect().bottom(),
                Stroke::new(1.0, p.border),
            );
            self.pane_body(&mut cui, &mut a, p);
            if i != self.focus {
                self.swap_pane(i);
            }
            let pressed = ui.input(|inp| {
                inp.pointer.any_pressed()
                    && inp
                        .pointer
                        .interact_pos()
                        .is_some_and(|pos| r.contains(pos))
            });
            if (pressed || !a.is_empty()) && i != self.focus {
                new_focus = Some(i);
            }
            out.extend(a);
            if i + 1 < n {
                if self.split_down {
                    ui.painter()
                        .hline(r.x_range(), r.bottom(), Stroke::new(1.0, p.border));
                } else {
                    ui.painter()
                        .vline(r.right(), r.y_range(), Stroke::new(1.0, p.border));
                }
            }
        }
        self.in_panes = false;
        if let Some(i) = new_focus {
            self.focus_pane(i);
        }
        acts.extend(out);
    }

    /// One pane: the active tab, or all its tabs side by side when stacked.
    fn pane_body(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, p: &Pal) {
        if !self.stacked || self.core.ws.tabs.len() < 2 {
            self.main_area(ui, acts, p);
            return;
        }
        // stacked tabs: every tab is a column with its title on a vertical spine
        let n = self.core.ws.tabs.len();
        let avail = ui.available_width();
        let spine = 30.0;
        let colw = ((avail - spine * n as f32) / n as f32).max(480.0);
        let height = ui.available_height();
        let (keep, pane_keys) = (self.core.ws.active, self.keys_here);
        egui::ScrollArea::horizontal()
            .id_salt("stack")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for j in 0..n {
                        let (sr, sresp) =
                            ui.allocate_exact_size(Vec2::new(spine, height), Sense::click());
                        ui.painter()
                            .rect_filled(sr, 0.0, if j == keep { p.bg } else { p.side });
                        ui.painter()
                            .vline(sr.left(), sr.y_range(), Stroke::new(1.0, p.border));
                        let g = ui.painter().layout_no_wrap(
                            tab_title(&self.core.ws.tabs[j].tab),
                            FontId::proportional(13.0),
                            if j == keep { p.text } else { p.muted },
                        );
                        let pos = Pos2::new(sr.center().x + g.size().y / 2.0, sr.top() + 12.0);
                        ui.painter().add(
                            egui::epaint::TextShape::new(pos, g, p.text)
                                .with_angle(std::f32::consts::FRAC_PI_2),
                        );
                        if sresp.clicked() {
                            acts.push(Act::SelectTab(j));
                        }
                        let (cr, _) =
                            ui.allocate_exact_size(Vec2::new(colw, height), Sense::hover());
                        let mut cui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(cr)
                                .id_salt(("stackcol", j))
                                .layout(egui::Layout::top_down(Align::Min)),
                        );
                        cui.set_clip_rect(cr.intersect(ui.clip_rect()));
                        self.core.ws.active = j;
                        self.keys_here = pane_keys && j == keep;
                        let mut a = vec![];
                        self.main_area(&mut cui, &mut a, p);
                        let pressed = ui.input(|i| {
                            i.pointer.any_pressed()
                                && i.pointer.interact_pos().is_some_and(|pos| cr.contains(pos))
                        });
                        if pressed || !a.is_empty() {
                            acts.push(Act::SelectTab(j));
                        }
                        acts.extend(a);
                    }
                });
            });
        self.core.ws.active = keep;
        self.keys_here = pane_keys;
    }

    /// Windows holding popped-out tabs.
    pub(crate) fn popouts_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let mut pops = std::mem::take(&mut self.popouts);
        pops.retain_mut(|po| {
            let title = po
                .pane
                .tabs
                .get(po.pane.active)
                .map(|t| tab_title(&t.tab))
                .unwrap_or_default();
            let builder = egui::ViewportBuilder::default()
                .with_title(format!("{title} — {APP_TITLE}"))
                .with_inner_size([820.0, 720.0]);
            let mut open = true;
            let mut pane = std::mem::take(&mut po.pane);
            ctx.show_viewport_immediate(po.id, builder, |ui, _class| {
                self.swap_with(&mut pane);
                let previous_pane = std::mem::replace(&mut self.pane_key, POPOUT_PANE);
                self.keys_here = true; // a window has its own keyboard input
                let mut acts = vec![];
                egui::Panel::top("ptabs")
                    .exact_size(36.0)
                    .frame(egui::Frame::new().fill(p.side))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.add_space(8.0);
                            let w = ui.available_width() - 40.0;
                            self.tab_strip(ui, p, &mut acts, w, 36.0, 1000);
                        });
                    });
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(p.bg))
                    .show(ui, |ui| {
                        self.main_area(ui, &mut acts, p);
                    });
                // structural commands belong to the main window
                acts.retain(|a| !matches!(a, Act::Split(_) | Act::PopOut | Act::ToggleStacked));
                let ctx2 = ui.ctx().clone();
                for a in acts {
                    if let Act::CloseTab(i) = a {
                        let i = if i == usize::MAX {
                            self.core.ws.active
                        } else {
                            i
                        };
                        if i < self.core.ws.tabs.len() {
                            self.core.ws.tabs.remove(i);
                        }
                        self.core.ws.active = self
                            .core
                            .ws
                            .active
                            .min(self.core.ws.tabs.len().saturating_sub(1));
                        continue;
                    }
                    self.apply(a, &ctx2);
                }
                if ui.input(|i| i.viewport().close_requested()) || self.core.ws.tabs.is_empty() {
                    open = false;
                }
                self.swap_with(&mut pane);
                self.pane_key = previous_pane;
            });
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
                            if ui
                                .add(egui::Button::selectable(
                                    self.doc_backlinks,
                                    tr("Backlinks in document"),
                                ))
                                .clicked()
                            {
                                acts.push(Act::DocBacklinks);
                                ui.close();
                            }
                            if ui
                                .add(egui::Button::selectable(
                                    mode == Mode::Reading,
                                    tr("Reading view"),
                                ))
                                .clicked()
                            {
                                acts.push(Act::ToggleReading);
                                ui.close();
                            }
                            if ui
                                .add(egui::Button::selectable(
                                    mode == Mode::Source,
                                    tr("Source mode"),
                                ))
                                .clicked()
                            {
                                acts.push(Act::SetMode(if mode == Mode::Source {
                                    Mode::Live
                                } else {
                                    Mode::Source
                                }));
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
                        item(
                            ui,
                            acts,
                            if self.bookmarked(&cur) {
                                "Remove bookmark"
                            } else {
                                "Bookmark…"
                            },
                            Act::ToggleBookmark(cur.clone()),
                        );
                        if note {
                            item(
                                ui,
                                acts,
                                "Merge entire file with…",
                                Act::Palette(PKind::Merge),
                            );
                            item(ui, acts, "Add file property", Act::AddProperty);
                            item(ui, acts, "Export to PDF…", Act::Menu("export_pdf"));
                            ui.separator();
                            item(ui, acts, "Find…", Act::Find(false));
                            item(ui, acts, "Replace…", Act::Find(true));
                        }
                        ui.separator();
                        ui.menu_button(tr("Copy path"), |ui| {
                            for (label, text) in self.copy_paths(&cur) {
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
                            for (label, v) in [
                                ("Backlinks", RightView::Backlinks),
                                ("Outgoing links", RightView::Outgoing),
                                ("Outline", RightView::Outline),
                            ] {
                                if ui.button(tr(label)).clicked() {
                                    acts.push(Act::RightView(v));
                                    ui.close();
                                }
                            }
                        });
                        ui.separator();
                        // (a script is run by the app alone, never by the system's Python)
                        if !matches!(tab, Tab::Script(_)) {
                            item(ui, acts, "Open in default app", Act::Menu("open_default"));
                        }
                        item(
                            ui,
                            acts,
                            if cfg!(target_os = "macos") {
                                "Reveal in Finder"
                            } else {
                                "Show in system explorer"
                            },
                            Act::Menu("reveal_os"),
                        );
                        item(
                            ui,
                            acts,
                            "Reveal file in navigation",
                            Act::Reveal(cur.clone()),
                        );
                        ui.separator();
                        item(ui, acts, "Delete file", Act::AskDelete(cur.clone()));
                    });
                    if let Tab::Script(rel) = &tab {
                        // run: what it prints is shown in a tab of its own
                        let running =
                            notes_script::run_of(&self.core, rel).is_some_and(|r| r.active());
                        if running {
                            if icon_btn(ui, "pause", crate::i18n::tr("Stop the script"), false, p) {
                                acts.push(Act::Cmd(Command::StopScript(Some(rel.clone()))));
                            }
                        } else if icon_btn(ui, "play", crate::i18n::tr("Run the script"), false, p)
                        {
                            acts.push(Act::Cmd(Command::RunScript(Some(rel.clone()))));
                        }
                    }
                    if let Tab::Note(_) = tab {
                        let (icon, tip) = if mode == Mode::Reading {
                            ("pencil", "Switch to editing view")
                        } else {
                            ("book", "Switch to reading view")
                        };
                        if icon_btn(ui, icon, &format!("{tip} ({})", key_hint("E")), false, p) {
                            acts.push(Act::ToggleReading);
                        }
                    }
                }
                // (the path in the room the buttons leave, cut where it is longer: it never
                // runs under them)
                ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                    ui.add_space(12.0);
                    let mut job = egui::text::LayoutJob::default();
                    let mut part = |text: &str, colour: Color32| {
                        job.append(
                            text,
                            0.0,
                            egui::TextFormat::simple(egui::FontId::proportional(14.5), colour),
                        )
                    };
                    if let Some(cur) = self.current() {
                        for f in cur.parent().into_iter().flat_map(|p| p.components()) {
                            part(&f.as_os_str().to_string_lossy(), p.muted);
                            part(" / ", p.faint);
                        }
                        // (a script by its whole name, as its tab has it)
                        let name = if matches!(tab, Tab::Script(_)) {
                            cur.file_name()
                        } else {
                            cur.file_stem()
                        };
                        part(&name.unwrap_or_default().to_string_lossy(), p.text);
                    } else if let Tab::Diff { rel, .. } = &tab {
                        let what = format!("{} {}", crate::i18n::tr("Changes of"), rel_str(rel));
                        part(&what, p.muted);
                    } else if let Tab::Output(rel) = &tab {
                        part(
                            &format!("{} {}", crate::i18n::tr("Output of"), rel_str(rel)),
                            p.muted,
                        );
                    }
                    // (one line, cut at its end; none where not even a few letters fit)
                    if !job.is_empty() && ui.available_width() >= 40.0 {
                        ui.add(egui::Label::new(job).truncate());
                    }
                });
            });
        });

        // (the folder its files are read from: `Vault::folder`)
        let vault = self
            .core
            .vault
            .folder()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let size = self.font_size;
        match tab.clone() {
            Tab::Empty => {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.3);
                    ui.label(
                        RichText::new(crate::i18n::tr("No file is open"))
                            .size(22.0)
                            .color(p.muted),
                    );
                    ui.add_space(12.0);
                    for (t, a) in [
                        (
                            format!("Create new note ({})", key_hint("N")),
                            Act::NewNote(PathBuf::new()),
                        ),
                        (
                            format!("Go to file ({})", key_hint("O")),
                            Act::Palette(PKind::Switcher),
                        ),
                        ("Open graph view".to_string(), Act::Graph),
                        ("Open web viewer".to_string(), Act::OpenWeb(String::new())),
                        ("Close".to_string(), Act::CloseTab(usize::MAX)),
                    ] {
                        if ui
                            .add(
                                egui::Label::new(RichText::new(t).size(15.0).color(p.accent))
                                    .sense(Sense::click()),
                            )
                            .clicked()
                        {
                            acts.push(a);
                        }
                        ui.add_space(4.0);
                    }
                });
            }
            Tab::Note(rel) | Tab::Canvas(rel) | Tab::Base(rel) | Tab::Script(rel)
                if self.core.vault.unreadable().contains(&rel) =>
            {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(
                            crate::i18n::tr(
                                "“{}” could not be read. It is not shown and stays untouched.",
                            )
                            .replace("{}", &rel_str(&rel)),
                        )
                        .color(p.muted),
                    )
                });
            }
            Tab::Graph => self.graph(ui, acts, p),
            Tab::Trash => self.trash_ui(ui, acts, p),
            Tab::Web(url) => self.web_view(ui, &url, p),
            Tab::File(rel) => {
                use notes_core::content::Kind;
                match notes_core::content::kind(&rel_str(&rel)) {
                    Kind::Pdf | Kind::Audio => media::view(ui, &vault.join(&rel), p),
                    Kind::Text(notes_core::content::Lang::Html) => {
                        self.html_view(ui, &rel, &vault, size, p)
                    }
                    Kind::Text(lang) => {
                        crate::files::text_view(ui, &vault.join(&rel), lang, size, p)
                    }
                    Kind::Sheets => crate::files::book_view(ui, &vault.join(&rel), size, p),
                    Kind::Document | Kind::Slides => {
                        self.document_view(ui, &rel, &vault, p, acts, None)
                    }
                    Kind::Image => crate::files::image_view(ui, &vault.join(&rel), p),
                    Kind::Other => {
                        if crate::files::other_view(ui, &vault.join(&rel), p, true) {
                            acts.push(Act::OpenDefault(rel.clone()));
                        }
                    }
                }
            }
            Tab::Base(rel) => {
                // (while the index of the vault is read on a thread, the base says so below its
                // toolbar, which is drawn: what is typed into it stays there)
                let ix = self
                    .embed_states
                    .borrow_mut()
                    .index
                    .get(ui.ctx(), &self.core.vault);
                let this = ix.as_ref().and_then(|ix| ix.rel_index(&rel));
                let folder = rel.parent().map(rel_str).unwrap_or_default();
                bases::ui::set_vault(&vault);
                let mut outs = vec![];
                let keys = self.keys_here;
                // what was computed for the bases of the tabs, kept while they are open
                self.base_kept.retain(|r, _| self.bases.contains_key(r));
                let kept = self.base_kept.entry(rel.clone()).or_default();
                // (the keys that wait for it are its own: `bases::work::Waiting`)
                kept.owner = Some(bases::work::owner_of(&rel));
                if let Some((b, st)) = self.bases.get_mut(&rel) {
                    egui::ScrollArea::both()
                        .id_salt(("base", &rel))
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin {
                                    left: 20,
                                    right: 20,
                                    top: 6,
                                    bottom: 40,
                                })
                                .show(ui, |ui| {
                                    outs = bases::ui::show(
                                        ui,
                                        b,
                                        st,
                                        ix.as_ref(),
                                        this,
                                        &folder,
                                        p,
                                        false,
                                        keys,
                                        kept,
                                    );
                                });
                        });
                }
                self.base_outs(outs, Some(&rel), acts);
            }
            Tab::Canvas(rel) => {
                let mut outs = vec![];
                let mut save = false;
                {
                    let ix = self.core.vault.link_index();
                    let resolve = |t: &str| ix.resolve(t);
                    let rx = Rx::new(p, size, &vault, &resolve, &self.core.vault);
                    let vault = &self.core.vault;
                    let note_text = |f: &str| vault.note(Path::new(f)).map(|n| n.text.clone());
                    if let Some(view) = self.canvases.get_mut(&rel) {
                        outs = canvas::show(ui, view, &rx, &note_text);
                        // a change is saved once the pointer lets go, not in the middle of a drag
                        save = view.dirty && !ui.input(|i| i.pointer.any_down());
                    }
                }
                if save {
                    // as a pending edit: held back by a conflict, and kept and tried again when the write fails
                    self.save_typed();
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
            Tab::Script(rel) => self.script_view(ui, &rel, p),
            Tab::Output(rel) => self.output_view(ui, &rel, &vault, p, acts),
            Tab::Diff { rel, rev } => self.diff_view(ui, &rel, rev.as_deref(), p, acts),
            Tab::Agent => self.agent_view(ui, &vault, p, acts, true),
        }
    }

    // ---------- web viewer ----------

    /// Address bar plus the page; the page itself is a native web view placed over this area.
    /// Both belong to the tab (`TabS::id`), not to where it is drawn: they stay with it when
    /// tabs around it close, when it is moved along the strip or into a window of its own.
    fn web_view(&mut self, ui: &mut egui::Ui, url: &str, p: &Pal) {
        let Some(key) = self.core.ws.tabs.get(self.core.ws.active).map(|t| t.id) else {
            return;
        };
        let engine = self.core.stored.engine();
        let buf = self.web_buf(key, url);
        let mut go = None;
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            icons::draw(
                ui.painter(),
                Rect::from_min_size(ui.cursor().min, Vec2::splat(24.0)),
                "globe",
                p.muted,
            );
            ui.add_space(28.0);
            // the field is the tab's as well: its cursor and undo are not those of the tab shown here before
            let r = ui.add(
                egui::TextEdit::singleline(buf)
                    .id(Id::unique(("webaddr", key)))
                    .hint_text(crate::i18n::tr("Search or enter a web address"))
                    .desired_width(ui.available_width() - 120.0)
                    .margin(Vec2::new(8.0, 5.0)),
            );
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                go = Some(buf.clone());
            }
            if ui.button(crate::i18n::tr("Open in browser")).clicked() {
                let u = browser_address(buf, url, &engine);
                if !u.is_empty() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(u));
                }
            }
        });
        ui.add_space(4.0);
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        if let Some(u) = go {
            self.web_go(self.core.ws.active, &u);
        }
        let url = match self.tab() {
            Tab::Web(u) => u,
            _ => return,
        };
        let say = |t: &str| {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr(t),
                FontId::proportional(16.0),
                p.muted,
            )
        };
        if url.is_empty() {
            say("Enter an address above.");
        } else if !cfg!(any(target_os = "macos", target_os = "windows")) {
            say("Web pages open in your browser on this system.");
        } else if self.pane_key == POPOUT_PANE {
            // ponytail: the native view is a child of the main window; build one per window if pages should show here
            say("Web pages are shown in the main window.");
        } else {
            self.web_want.push((key, url, rect));
        }
    }

    // ---------- documents ----------

    /// A document of a word processor or a presentation: the Markdown made from it, at the
    /// width of a note.
    /// Its links are followed as a note's are. One of the trash (`trash_from`: the item's
    /// place before) reads a Markdown link from there (`trash::local_link`).
    pub(crate) fn document_view(
        &mut self,
        ui: &mut egui::Ui,
        rel: &Path,
        vault: &Path,
        p: &Pal,
        acts: &mut Vec<Act>,
        trash_from: Option<&Path>,
    ) {
        let avail = ui.available_width();
        let width = if self.readable {
            700.0f32.min(avail - 48.0)
        } else {
            avail - 80.0
        };
        let side = ((avail - width) / 2.0).max(16.0);
        let mut clicks = vec![];
        {
            let resolve = |t: &str| self.core.vault.resolve(t);
            let local =
                |from: &Path, place: &str| crate::trash::local_link(&self.core.vault, from, place);
            let rx = Rx {
                local: trash_from.map(|f| (f, &local as crate::md::LocalLink)),
                ..Rx::new(p, self.font_size, vault, &resolve, &self.core.vault)
            };
            crate::files::document_view(ui, &vault.join(rel), &rx, width, side, &mut clicks);
        }
        for c in clicks {
            match c {
                Click::Link(t) => acts.push(Act::OpenLink(t)),
                Click::Open(f) => acts.push(Act::Open(f, false)),
                Click::Tag(t) => acts.push(Act::Search(t)),
                Click::Url(u) => acts.push(Act::OpenWeb(u)),
                // (a task box or a heading of a document belongs to no note: nothing to check or fold)
                Click::Task(_) | Click::Fold(_) | Click::ExportCsv(_) => {}
            }
        }
    }

    // ---------- HTML files ----------

    /// An HTML file of the vault: its page in a native web view, placed as a web tab's is, or
    /// its source (`files::text_view`); a line above offers both. Where no page can be shown
    /// (no web view on this system, a window of its own) it is the source alone.
    fn html_view(&mut self, ui: &mut egui::Ui, rel: &Path, vault: &Path, size: f32, p: &Pal) {
        let path = vault.join(rel);
        let lang = notes_core::content::Lang::Html;
        // ponytail: the native view is a child of the main window, as a web tab's is
        let key = self
            .core
            .ws
            .tabs
            .get(self.core.ws.active)
            .map(|t| t.id)
            .filter(|_| PAGES && self.pane_key != POPOUT_PANE);
        let Some(key) = key else {
            return crate::files::text_view(ui, &path, lang, size, p);
        };
        let raw = crate::files::is_raw(&path);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let tr = crate::i18n::tr;
            if ui
                .add(egui::Button::selectable(
                    !raw,
                    RichText::new(tr("Page")).size(12.5),
                ))
                .clicked()
            {
                crate::files::set_raw(&path, false);
            }
            if ui
                .add(egui::Button::selectable(
                    raw,
                    RichText::new(tr("As in file")).size(12.5),
                ))
                .clicked()
            {
                crate::files::set_raw(&path, true);
            }
            if !raw {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(tr(
                        "Scripts do not run, and nothing is loaded from the web.",
                    ))
                    .size(12.5)
                    .color(p.muted),
                );
            }
        });
        if raw {
            return crate::files::text_view(ui, &path, lang, size, p);
        }
        ui.add_space(4.0);
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        let facts = self.core.vault.file_facts(rel);
        self.web_want.push((key, page_address(rel, facts), rect));
    }

    /// The address being typed in the web tab `id`, which shows `url`. Text typed over
    /// another address than `url` is not this page's: the tab went on (back, forward).
    fn web_buf(&mut self, id: u64, url: &str) -> &mut String {
        let b = self
            .web_bufs
            .entry(id)
            .or_insert_with(|| (url.to_string(), url.to_string()));
        if b.0 != url {
            *b = (url.to_string(), url.to_string());
        }
        &mut b.1
    }

    /// What typed text is as an address: an address, or a search with the engine of the
    /// settings (`notes_core::web::address`).
    pub(crate) fn web_address(&self, typed: &str) -> String {
        notes_core::web::address(typed, &self.core.stored.engine())
    }

    /// Enter in the address field of the tab at `i`: that tab goes to what was typed.
    fn web_go(&mut self, i: usize, typed: &str) {
        let u = self.web_address(typed);
        if let Some(t) = self.core.ws.tabs.get_mut(i) {
            self.web_bufs.insert(t.id, (u.clone(), u.clone()));
            t.tab = Tab::Web(u);
        }
    }

    /// The web tabs there are, and which of them can show a page (those of the main window).
    /// What is kept for a tab that is not among them is let go: typed text, the native view.
    fn web_tabs(&self) -> (HashSet<u64>, HashSet<u64>) {
        // (an HTML file is shown by a native view as well: `html_view`)
        let page = |t: &Tab| match t {
            Tab::Web(_) => true,
            Tab::File(rel) => {
                notes_core::content::text_lang(rel) == Some(notes_core::content::Lang::Html)
            }
            _ => false,
        };
        let web = |tabs: &[TabS]| {
            tabs.iter()
                .filter(|t| page(&t.tab))
                .map(|t| t.id)
                .collect::<Vec<_>>()
        };
        let main: HashSet<u64> = web(&self.core.ws.tabs)
            .into_iter()
            .chain(self.panes.iter().flat_map(|p| web(&p.tabs)))
            .collect();
        let all = main
            .iter()
            .copied()
            .chain(self.popouts.iter().flat_map(|w| web(&w.pane.tabs)))
            .collect();
        (all, main)
    }

    /// Whether something of the app lies over the panes or stands in their place. A native
    /// view is drawn above everything the app draws itself, so it is hidden for as long: the
    /// vault manager, a dialog, a message with its button, the picker, a presentation, an
    /// open menu.
    // ponytail: hidden whole, wherever the thing on top stands; compare the rectangles if a
    // page should stay visible beside a small menu
    fn web_covered(&self, ctx: &egui::Context) -> bool {
        self.modal_open()
            || self.devtools
            || self.peek.is_some()
            || self.error.is_some()
            || self.core.vault.watch_error().is_some()
            || egui::Popup::is_any_open(ctx)
    }

    /// Whether something is open that takes the keys and stands before the window until
    /// it is answered or closed: a dialog, a question, the palette, the settings, the
    /// vault manager, a presentation, a name that is being typed. Every such thing the app
    /// has is named here, and only here: what must not open on top of another (a dialog
    /// that asks for something while the user types elsewhere) asks this.
    pub(crate) fn modal_open(&self) -> bool {
        (self.core.vault.root.is_none() || self.manage || self.git_ui.clone.is_some())
            || self.dialog_open()
    }

    /// The same, but for the vault manager and the form a repository is cloned with: what
    /// a clone asks and says (to sign in, a problem) is shown over these two.
    pub(crate) fn dialog_open(&self) -> bool {
        (self.settings
            || self.agent_ui.settings_shown()
            || self.help
            || self.release_notes
            || self.debug_info
            || self.quit_ask)
            || (self.palette.is_some() || self.slides.is_some() || self.renaming.is_some())
            || (self.confirm_delete.is_some()
                || self.trash.confirm.is_some()
                || self.git_ui.abort
                || self.git_ui.sign_in.is_some()
                || self.vault_prefs.is_some()
                || self.git_ui.problem.is_some()
                || self.git_ui.conflicts.is_some())
            || !(self.core.vault.conflicts().is_empty() && self.link_choices.is_empty())
    }

    /// Create, move, show and hide the native web views for this frame, and let go of what
    /// was kept for web tabs that are closed (also all of them, with their vault). Called at
    /// the end of every frame, whatever was drawn in it: a frame that drew no page hides them.
    pub(crate) fn sync_webviews(&mut self, frame: &eframe::Frame, ctx: &egui::Context) {
        let want = std::mem::take(&mut self.web_want);
        let (all, main) = self.web_tabs();
        self.web_bufs.retain(|k, _| all.contains(k));
        let covered = self.web_covered(ctx);
        self.web_shown = want
            .iter()
            .map(|(k, _, _)| *k)
            .filter(|k| !covered && main.contains(k))
            .collect();
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            // (the view of the agent's web tools that a request waits for)
            if let Some(scrape) = &self.scrape {
                scrape.run(frame);
            }
            let z = ctx.zoom_factor();
            let bounds = |r: Rect| wry::Rect {
                position: wry::dpi::LogicalPosition::new(r.left() * z, r.top() * z).into(),
                size: wry::dpi::LogicalSize::new(r.width() * z, r.height() * z).into(),
            };
            // Closed tabs release their views immediately. Hidden pages retain the existing idle limit.
            self.webviews.retain(|k, _| main.contains(k));
            for (k, (wv, url, idle)) in self.webviews.iter_mut() {
                match want.iter().find(|(wk, _, _)| wk == k) {
                    Some((_, u, r)) => {
                        *idle = 0;
                        let _ = wv.set_bounds(bounds(*r));
                        let _ = wv.set_visible(self.web_shown.contains(k));
                        if u != url {
                            let _ = wv.load_url(u);
                            *url = u.clone();
                        }
                    }
                    None => {
                        *idle += 1;
                        let _ = wv.set_visible(false);
                    }
                }
            }
            self.webviews.retain(|_, (_, _, idle)| *idle < 600);
            let vault = self.core.vault.folder().map(|v| v.to_path_buf());
            for (k, u, r) in want.into_iter().filter(|(k, _, _)| main.contains(k)) {
                if self.webviews.contains_key(&k) {
                    continue;
                }
                let mut b = wry::WebViewBuilder::new()
                    .with_url(&u)
                    .with_visible(!covered)
                    .with_bounds(bounds(r));
                if let (true, Some(vault)) = (u.starts_with(&page_base()), vault.clone()) {
                    // a file of the vault: it gets the files of the vault and nothing else, it
                    // runs no scripts, and it stays where it is (a link to the web opens in
                    // the browser)
                    let ctx = ctx.clone();
                    b = b
                        .with_javascript_disabled()
                        .with_custom_protocol(PAGE_SCHEME.to_string(), move |_, req| {
                            page_response(&vault, req.uri().path())
                        })
                        .with_navigation_handler(move |to| {
                            let here = to.starts_with(&page_base()) || to == "about:blank";
                            if !here && (to.starts_with("http://") || to.starts_with("https://")) {
                                ctx.open_url(egui::OpenUrl::new_tab(to));
                                ctx.request_repaint();
                            }
                            here
                        })
                        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny);
                }
                if let Ok(wv) = b.build_as_child(frame) {
                    self.webviews.insert(k, (wv, u, 0));
                }
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (want, main, frame, ctx);
        }
    }
}

/// Whether this system has a web view to show pages in.
const PAGES: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// The scheme under which the web view of an HTML file asks for the files of the vault.
const PAGE_SCHEME: &str = "nvfile";

/// What a page of the vault may do, told with every file it gets: load pictures, styles,
/// fonts and sound from the vault and from itself. No scripts, no frames, no forms, and
/// nothing from the web: a saved page calls nobody.
// (only a system with a web view serves pages: see `PAGES`)
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const PAGE_POLICY: &str = "default-src 'none'; img-src 'self' nvfile: data: blob:; media-src 'self' nvfile: data:; style-src 'self' nvfile: 'unsafe-inline'; font-src 'self' nvfile: data:; form-action 'none'";

/// The address of the vault for a web view; the path of a file in the vault follows it.
fn page_base() -> String {
    // (WebView2 knows a scheme of the app's own as a host)
    if cfg!(target_os = "windows") {
        format!("http://{PAGE_SCHEME}.localhost/")
    } else {
        format!("{PAGE_SCHEME}://localhost/")
    }
}

/// The address of the HTML file `rel` of the vault. It names the state of the file as well
/// (`facts`, as the vault knows them: `Vault::file_facts`, which the watcher keeps up to
/// date): a file that changed on disk has another address, and is loaded anew.
fn page_address(rel: &Path, facts: Option<notes_core::note::FileFacts>) -> String {
    let state = facts
        .map(|f| {
            (
                f.size,
                f.modified
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis()),
            )
        })
        .unwrap_or_default();
    format!(
        "{}{}?v={}-{}",
        page_base(),
        notes_core::paths::pct_encode(&rel_str(rel)),
        state.0,
        state.1
    )
}

/// What a page gets for the path `path` of an address in the vault: the file there and its
/// media type. None: no file inside the vault.
// (only a system with a web view serves pages: see `PAGES`)
#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn page_file(vault: &Path, path: &str) -> Option<(&'static str, Vec<u8>)> {
    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_start_matches('/');
    // (a `+` in an address path is a plus)
    let rel = PathBuf::from(notes_core::paths::pct_decode(&path.replace('+', "%2B")));
    if !notes_core::paths::inside(&rel) {
        return None;
    }
    let bytes = fs::read(vault.join(&rel)).ok()?;
    Some((notes_core::content::mime(&rel_str(&rel)), bytes))
}

/// The answer to a web view that asks for `path`: the file with what it may do, or nothing.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn page_response(vault: &Path, path: &str) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    let b = wry::http::Response::builder()
        .header("Content-Security-Policy", PAGE_POLICY)
        .header("Cache-Control", "no-store");
    match page_file(vault, path) {
        Some((mime, bytes)) => b
            .status(200)
            .header("Content-Type", mime)
            .body(bytes.into()),
        None => b.status(404).body(Vec::new().into()),
    }
    .unwrap_or_default()
}

/// What "Open in browser" opens: the address in the field as Enter would take it (a search
/// with `engine` where it is no address), or the page of the tab when the field is empty.
fn browser_address(typed: &str, url: &str, engine: &notes_core::web::Engine) -> String {
    let t = notes_core::web::address(typed, engine);
    if t.is_empty() { url.to_string() } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In a narrow pane the path above a note is cut in the room its buttons leave, and
    /// never runs under them (it did: the reading view's icon stood over the note's name).
    #[test]
    fn the_path_above_a_note_leaves_room_for_its_buttons() {
        let name = "A rather long name of a note.md";
        let (_vault, mut app) =
            crate::extras::review_tests::Vault::open("narrow-path", &[(name, b"text")]);
        app.open(PathBuf::from(name), false);
        let (ctx, p) = (egui::Context::default(), crate::md::pal(true));
        let width = 260.0;
        // (the pointer on the button of the reading view, the second from the right: its
        // background is drawn then, as large as the button)
        let on_book = Pos2::new(width - 10.0 - 28.0 - 14.0, 20.0);
        let (mut name_at, mut book) = (None, None);
        for events in [
            vec![],
            vec![],
            vec![egui::Event::PointerMoved(on_book)],
            vec![],
        ] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 400.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.main_area(ui, &mut vec![], &p));
            out.textures_delta.clear();
            name_at = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with("A rather") => {
                    Some((t.galley.elided, t.visual_bounding_rect()))
                }
                _ => None,
            });
            book = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.rect.size() == Vec2::splat(28.0) && r.rect.contains(on_book) =>
                {
                    Some(r.rect)
                }
                _ => None,
            });
        }
        let (cut, rect) = name_at.expect("the name is shown");
        let book = book.expect("the button of the reading view, hovered");
        assert!(cut, "the name is cut");
        assert!(
            rect.max.x <= book.min.x,
            "{rect:?} runs under the button at {book:?}"
        );
    }

    /// A page gets the files of the vault and no others, and its address follows the file.
    #[test]
    fn a_page_gets_the_files_of_its_vault_only() {
        let dir = notes_core::test_hooks::TestDir::named("nv-page");
        fs::create_dir_all(dir.join("vault/Saved pages")).unwrap();
        let vault = dir.join("vault");
        fs::write(dir.join("secret.txt"), "no").unwrap();
        fs::write(vault.join("Saved pages/a+b ü.html"), "<p>hi</p>").unwrap();
        fs::write(vault.join("Saved pages/s.css"), "p{}").unwrap();
        let rel = Path::new("Saved pages/a+b ü.html");
        let facts = || notes_core::note::FileFacts::read(&vault.join(rel));
        let at = page_address(rel, facts());
        let path = at.strip_prefix(&page_base()).unwrap();
        assert!(
            path.starts_with("Saved%20pages/a%2Bb%20%C3%BC.html?v=9-"),
            "{path}"
        );
        assert_eq!(
            page_file(&vault, &format!("/{path}")),
            Some(("text/html", b"<p>hi</p>".to_vec()))
        );
        assert_eq!(
            page_file(&vault, "/Saved%20pages/s.css#top"),
            Some(("text/css", b"p{}".to_vec()))
        );
        assert_eq!(
            page_file(&vault, "/Saved pages/a+b ü.html").map(|f| f.0),
            Some("text/html")
        );
        for out in [
            "/../secret.txt",
            "/Saved%20pages/../../secret.txt",
            "/%2e%2e/secret.txt",
            "/..%5Csecret.txt",
            "/",
            "",
            "/none.html",
            "/Saved%20pages",
        ] {
            assert_eq!(page_file(&vault, out), None, "{out}");
        }
        let abs = dir.join("secret.txt");
        assert_eq!(
            page_file(
                &vault,
                &format!("/{}", notes_core::paths::pct_encode(&abs.to_string_lossy()))
            ),
            None
        );
        fs::write(vault.join(rel), "<p>changed</p>").unwrap();
        assert_ne!(page_address(rel, facts()), at);
        assert!(
            PAGE_POLICY.contains("default-src 'none'")
                && !PAGE_POLICY.contains("script-src")
                && !PAGE_POLICY.contains("http")
        );

        // its tab is among those a native view is kept for
        let mut app = App::new();
        app.open_vault(vault.clone());
        app.open(rel.into(), false);
        assert_eq!(app.tab(), Tab::File(rel.into()));
        let id = app.core.ws.tabs[app.core.ws.active].id;
        assert!(app.web_tabs().1.contains(&id));
    }

    #[test]
    fn rename_follows_the_note_across_panes_popouts_and_history() {
        let dir = notes_core::test_hooks::TestDir::new("nv-pane-rename");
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
        drop((app, dir));

        let renamed = Tab::Note("New.md".into());
        assert_eq!(
            [focused, unfocused, popped, back],
            [renamed.clone(), renamed.clone(), renamed.clone(), renamed]
        );
    }

    #[test]
    fn split_and_close() {
        let dir = notes_core::test_hooks::TestDir::new("notesvault-pane-test");
        for f in ["a.md", "b.md"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        let mut app = App::new();
        app.open_vault(dir.to_path_buf());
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
        assert_eq!(app.web_address("example.org"), "https://example.org");
        assert_eq!(
            app.web_address("rust egui"),
            "https://html.duckduckgo.com/html/?q=rust%20egui"
        );
        // (the engine of the settings is the one searched with)
        app.core.stored.web_engine = "Wikipedia".into();
        assert_eq!(
            app.web_address("rust egui"),
            "https://en.wikipedia.org/w/index.php?search=rust%20egui"
        );
    }

    #[test]
    fn move_tab_keeps_active() {
        let dir = notes_core::test_hooks::TestDir::new("notesvault-movetab-test");
        for f in ["a.md", "b.md", "c.md"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        let mut app = App::new();
        app.open_vault(dir.to_path_buf());
        app.open(PathBuf::from("a.md"), false);
        app.open(PathBuf::from("b.md"), true);
        app.open(PathBuf::from("c.md"), true);
        let order = |app: &App| {
            app.core
                .ws
                .tabs
                .iter()
                .map(|t| tab_title(&t.tab))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (order(&app), app.core.ws.active),
            (vec!["a".to_string(), "b".into(), "c".into()], 2)
        );
        // the active tab moves to the front and stays active
        app.move_tab(2, 0);
        assert_eq!(
            (order(&app), app.core.ws.active),
            (vec!["c".to_string(), "a".into(), "b".into()], 0)
        );
        // another tab moves past the active one, which keeps its identity
        app.move_tab(1, 3);
        assert_eq!(
            (order(&app), app.tab()),
            (
                vec!["c".to_string(), "b".into(), "a".into()],
                Tab::Note(PathBuf::from("c.md"))
            )
        );
        app.core.ws.active = 2;
        app.move_tab(0, 2);
        assert_eq!(
            (order(&app), app.tab()),
            (
                vec!["b".to_string(), "c".into(), "a".into()],
                Tab::Note(PathBuf::from("a.md"))
            )
        );
        // dropping on its own slot or out of range changes nothing
        app.move_tab(1, 1);
        app.move_tab(1, 2);
        app.move_tab(7, 0);
        assert_eq!(
            (order(&app), app.core.ws.active),
            (vec!["b".to_string(), "c".into(), "a".into()], 2)
        );
        // the saved session carries the new order
        let session = app.session();
        let lines: Vec<&str> = session
            .lines()
            .map(|l| l.split('\t').next_back().unwrap_or(""))
            .collect();
        assert_eq!(lines, ["2", "b.md", "c.md", "a.md"]);
    }

    // ---------- what closed tabs leave behind ----------

    const BOARD: &str = "{\"nodes\":[],\"edges\":[]}";
    const LIST: &str = "views:\n  - type: table\n    name: T\n";

    fn card(t: &str) -> String {
        format!(
            "{{\"nodes\":[{{\"id\":\"1\",\"type\":\"text\",\"text\":\"{t}\",\"x\":0,\"y\":0,\"width\":10,\"height\":10}}],\"edges\":[]}}"
        )
    }

    /// A vault with two notes, a canvas and a base, and the app on the note A.
    fn docs(name: &str) -> (notes_core::test_hooks::TestDir, App) {
        let dir = notes_core::test_hooks::TestDir::new(&format!("nv-pane-{name}"));
        for (f, t) in [
            ("A.md", "note"),
            ("B.md", "other"),
            ("C.canvas", BOARD),
            ("L.base", LIST),
        ] {
            fs::write(dir.join(f), t).unwrap();
        }
        let mut app = App::new();
        app.open_vault(dir.clone());
        *app.core.vault.watch_mut() = None;
        app.open("A.md".into(), false);
        (dir, app)
    }

    /// How many canvases, bases, known file texts and saved copies are held.
    fn held(app: &App) -> [usize; 4] {
        [
            app.canvases.len(),
            app.bases.len(),
            app.core.vault.known().len(),
            app.core.vault.written().len(),
        ]
    }

    fn cards(app: &App) -> Vec<String> {
        app.canvases[Path::new("C.canvas")]
            .doc
            .nodes
            .iter()
            .filter_map(|n| n.text.clone())
            .collect()
    }

    fn add_card(app: &mut App, t: &str) {
        let view = app.canvases.get_mut(Path::new("C.canvas")).unwrap();
        view.doc.nodes.push(canvas::Node {
            text: Some(t.into()),
            ..canvas::Node::new("text", Vec2::ZERO, Vec2::splat(50.0))
        });
        view.dirty = true;
    }

    fn read_only(p: &Path, on: bool) {
        let mut perm = fs::metadata(p).unwrap().permissions();
        perm.set_readonly(on);
        fs::set_permissions(p, perm).unwrap();
    }

    /// One frame of the whole app. Returns the addresses it asked the system to open.
    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<String> {
        let mut frame = eframe::Frame::_new_kittest();
        let input = egui::RawInput {
            focused: true,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
        out.textures_delta.clear();
        out.platform_output
            .commands
            .iter()
            .filter_map(|c| {
                if let egui::OutputCommand::OpenUrl(u) = c {
                    Some(u.url.clone())
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn closed_clean_documents_are_released_and_read_anew() {
        let (dir, mut app) = docs("release");
        let (c, l) = (PathBuf::from("C.canvas"), PathBuf::from("L.base"));
        let ctx = egui::Context::default();
        app.open(c.clone(), true);
        app.open(l.clone(), true);
        assert_eq!(held(&app), [1, 1, 2, 0]);

        // closing the only tab of each lets it go; a tab opened later reads the file as it is then
        app.close_tab(usize::MAX);
        assert_eq!(held(&app), [1, 0, 1, 0]);
        app.close_tab(usize::MAX);
        assert_eq!(held(&app), [0, 0, 0, 0]);
        fs::write(dir.join(&c), card("disk")).unwrap();
        fs::write(dir.join(&l), LIST.replace("name: T", "name: Disk")).unwrap();
        app.open(l.clone(), true);
        assert_eq!(app.bases[&l].0.views[0].name, "Disk");

        // another file takes the place of the base in its tab, and history brings the canvas back
        app.open(c.clone(), false);
        assert_eq!(
            (held(&app), cards(&app)),
            ([1, 0, 1, 0], vec!["disk".to_string()])
        );
        app.open("B.md".into(), false);
        assert_eq!(held(&app), [0, 0, 0, 0]);
        fs::write(dir.join(&c), card("later")).unwrap();
        app.apply(Act::Back, &ctx);
        assert_eq!(
            (app.tab(), cards(&app)),
            (Tab::Canvas(c.clone()), vec!["later".to_string()])
        );

        // shown in another pane or in a window of its own, it stays: with its view
        app.canvases.get_mut(&c).unwrap().zoom = 3.0;
        app.split(false);
        app.close_tab(usize::MAX);
        assert_eq!((app.panes.len(), app.canvases[&c].zoom), (1, 3.0));
        app.pop_out();
        assert_eq!(
            (app.tab(), app.canvases[&c].zoom),
            (Tab::Note("A.md".into()), 3.0)
        );
        frame(&mut app, &ctx, vec![]);
        assert_eq!(held(&app), [1, 0, 1, 0]);
        // the window closes: the frame that takes it away lets the canvas go
        app.popouts[0].pane.tabs.clear();
        frame(&mut app, &ctx, vec![]);
        assert_eq!((app.popouts.len(), held(&app)), (0, [0, 0, 0, 0]));

        // an unreadable file is asked again when it is opened, not remembered as bad
        fs::write(dir.join(&c), "no canvas").unwrap();
        app.open(c.clone(), false);
        assert!(app.core.vault.unreadable().contains(&c));
        app.open("B.md".into(), false);
        assert!(app.core.vault.unreadable().is_empty());
        fs::write(dir.join(&c), card("mended")).unwrap();
        app.open(c.clone(), false);
        assert!(app.core.vault.unreadable().is_empty());
        assert_eq!(cards(&app), ["mended"]);
    }

    #[test]
    fn closed_documents_stay_while_an_edit_or_a_conflict_waits() {
        let (dir, mut app) = docs("retry");
        let (c, l) = (PathBuf::from("C.canvas"), PathBuf::from("L.base"));
        let ctx = egui::Context::default();
        let disk = |f: &Path| fs::read_to_string(dir.join(f)).unwrap();

        // a canvas changed in a window that closes before anything flushed it
        app.open(c.clone(), true);
        app.pop_out();
        add_card(&mut app, "unflushed");
        app.popouts.clear();
        app.release_closed();
        assert_eq!(
            (held(&app), cards(&app)),
            ([1, 0, 1, 0], vec!["unflushed".to_string()])
        );
        // the next save writes it, and then it goes
        frame(&mut app, &ctx, vec![]);
        app.flush();
        app.release_closed();
        assert!(disk(&c).contains("unflushed"));
        assert_eq!(held(&app), [0, 0, 0, 0]);

        // saves that fail: both stay through the close and every try, and go with the one that works
        app.open(c.clone(), true);
        app.open(l.clone(), true);
        read_only(&dir.join(&c), true);
        read_only(&dir.join(&l), true);
        app.bases.get_mut(&l).unwrap().0.edit(|h| {
            h.insert(
                yaml_rust2::Yaml::String("mine".into()),
                yaml_rust2::Yaml::Boolean(true),
            );
        });
        app.base_outs(vec![bases::ui::Out::Save], Some(&l), &mut vec![]);
        app.close_tab(usize::MAX);
        add_card(&mut app, "mine");
        app.close_tab(usize::MAX);
        assert!(app.error.take().is_some());
        assert_eq!(
            (app.tab(), held(&app)),
            (Tab::Note("A.md".into()), [1, 1, 2, 0])
        );
        for _ in 0..2 {
            app.flush();
            app.release_closed();
            assert_eq!(held(&app), [1, 1, 2, 0]);
        }
        read_only(&dir.join(&c), false);
        read_only(&dir.join(&l), false);
        app.flush();
        assert!(disk(&c).contains("mine") && disk(&l).contains("mine"));
        frame(&mut app, &ctx, vec![]); // every frame looks for what was settled
        assert_eq!(held(&app), [0, 0, 0, 0]);
        assert!(app.core.vault.dirty().is_empty() && app.error.is_none());

        // a conflict without an answer: held until the answer, then let go
        app.open(c.clone(), true);
        add_card(&mut app, "here");
        fs::write(dir.join(&c), card("elsewhere")).unwrap();
        app.close_tab(usize::MAX);
        assert!(app.core.vault.conflicts().contains(&c));
        app.release_closed();
        assert_eq!(held(&app)[..3], [1, 0, 1]);
        app.core.vault.conflicts_mut().clear();
        app.reload_file(&c, disk(&c)); // "Reload": the version on disk
        app.release_closed();
        assert_eq!(held(&app), [0, 0, 0, 0]);
        assert!(disk(&c).contains("elsewhere"));

        // text typed into a cell of a base that left the view is not dropped with the tab
        app.open(l.clone(), true);
        app.bases.get_mut(&l).unwrap().1.draft =
            Some(("A.md".into(), "status".into(), "typed".into()));
        app.close_tab(usize::MAX);
        assert_eq!(held(&app), [0, 1, 1, 0]);
        app.bases.get_mut(&l).unwrap().1.draft = None;
        app.release_closed();
        assert_eq!(held(&app), [0, 0, 0, 0]);
    }

    #[test]
    fn navigation_inside_a_popout_preserves_other_windows_documents() {
        let (_dir, mut app) = docs("popout-navigation");
        app.open("L.base".into(), false);
        app.open("B.md".into(), true);
        app.pop_out();
        app.open("C.canvas".into(), true);
        app.pop_out();

        // Same swap as popouts_ui: only the window issuing the action is on App.
        let mut windows = std::mem::take(&mut app.popouts);
        app.swap_with(&mut windows[0].pane);
        app.pane_key = POPOUT_PANE;
        app.open("A.md".into(), false);
        app.swap_with(&mut windows[0].pane);
        app.pane_key = 0;
        app.popouts = windows;
        app.release_closed();
        assert_eq!(held(&app), [1, 1, 2, 0]);
    }

    /// The tabs of the other panes and windows are gone through only where a canvas or base
    /// may be let go, not with every call of the core: frames, notes opened and closed and
    /// saves leave them alone, and what they show is kept all the same.
    #[test]
    fn other_panes_and_windows_are_asked_only_where_something_may_go() {
        let (dir, mut app) = docs("lazy-release");
        let (c, l) = (PathBuf::from("C.canvas"), PathBuf::from("L.base"));
        let ctx = egui::Context::default();
        let walks = || WALKS.get();

        // notes in another pane and in a window of its own: nothing is held, nothing is asked
        app.open("B.md".into(), true);
        app.pop_out();
        app.split(false);
        frame(&mut app, &ctx, vec![]);
        let n = walks();
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        app.open("B.md".into(), true);
        app.close_tab(usize::MAX);
        app.flush();
        app.release_closed();
        assert_eq!((walks(), held(&app)), (n, [0, 0, 0, 0]));

        // a canvas and a base shown here, in the focused pane: its own tabs say they stay
        app.open(c.clone(), true);
        app.open(l.clone(), true);
        frame(&mut app, &ctx, vec![]);
        assert_eq!((walks(), held(&app)), (n, [1, 1, 2, 0]));
        // the canvas is closed with a change: saved, and then it may go, so the other panes
        // and windows are asked whether they show it; the base, shown here, stays
        app.apply(Act::SelectTab(1), &ctx);
        assert_eq!(app.tab(), Tab::Canvas(c.clone()));
        add_card(&mut app, "kept");
        app.close_tab(usize::MAX);
        assert!(walks() > n && fs::read_to_string(dir.join(&c)).unwrap().contains("kept"));
        assert_eq!(held(&app), [0, 1, 1, 0]);

        // the base goes to a window of its own: from now on only that window says it stays
        app.popouts.clear();
        app.open(l.clone(), false);
        app.pop_out();
        let n = walks();
        app.release_closed();
        frame(&mut app, &ctx, vec![]);
        assert!(walks() > n);
        assert_eq!(held(&app), [0, 1, 1, 0]);
        // the canvas in the other pane, the focus back here: kept with its view
        app.focus_pane(0);
        app.open(c.clone(), true);
        app.canvases.get_mut(&c).unwrap().zoom = 3.0;
        app.focus_pane(1);
        let n = walks();
        app.open("B.md".into(), true);
        app.close_tab(usize::MAX);
        assert!(walks() > n);
        assert_eq!((held(&app), app.canvases[&c].zoom), ([1, 1, 2, 0], 3.0));

        // while a window of its own is drawn nothing can be told, and nothing is let go
        let mut windows = std::mem::take(&mut app.popouts);
        app.swap_with(&mut windows[0].pane);
        app.pane_key = POPOUT_PANE;
        let n = walks();
        app.open("B.md".into(), true);
        app.close_tab(usize::MAX);
        assert_eq!(
            (walks(), held(&app), app.tab()),
            (n, [1, 1, 2, 0], Tab::Base(l.clone()))
        );
        app.swap_with(&mut windows[0].pane);
        app.pane_key = 1;
        app.popouts = windows;

        // the window of the base closes, the canvas leaves the other pane: both go
        app.popouts[0].pane.tabs.clear();
        frame(&mut app, &ctx, vec![]);
        assert_eq!(held(&app), [1, 0, 1, 0]);
        app.focus_pane(0);
        app.close_tab(usize::MAX);
        assert_eq!(held(&app), [0, 0, 0, 0]);
        // and the frames after that ask nothing again
        frame(&mut app, &ctx, vec![]);
        let n = walks();
        frame(&mut app, &ctx, vec![]);
        assert_eq!(walks(), n);
    }

    #[test]
    fn layouts_vaults_and_reload_keep_only_what_is_shown() {
        let (dir, mut app) = docs("layouts");
        let (c, l) = (PathBuf::from("C.canvas"), PathBuf::from("L.base"));
        app.save_workspace("note");
        app.open(c.clone(), true);
        app.open(l.clone(), true);
        app.save_workspace("all");
        app.canvases.get_mut(&c).unwrap().zoom = 3.0;

        app.bases.get_mut(&l).unwrap().1.draft =
            Some(("A.md".into(), "status".into(), "pending".into()));
        // File > Reload reads every shown tab's file again, not the active one alone
        fs::write(dir.join(&c), card("reloaded")).unwrap();
        app.menu_command("reload", &egui::Context::default(), &mut vec![]);
        assert_eq!(
            (held(&app), cards(&app)),
            ([1, 1, 2, 0], vec!["reloaded".to_string()])
        );

        assert_eq!(
            app.bases.get_mut(&l).unwrap().1.draft.take().unwrap().2,
            "pending"
        );
        // a layout with the same files keeps their views; one without them lets them go
        app.canvases.get_mut(&c).unwrap().zoom = 3.0;
        app.load_workspace("all");
        assert_eq!((held(&app), app.canvases[&c].zoom), ([1, 1, 2, 0], 3.0));
        app.load_workspace("note");
        assert_eq!((app.core.ws.tabs.len(), held(&app)), (1, [0, 0, 0, 0]));

        // a canvas held without a tab for cards that follow a move goes once they are saved
        fs::write(dir.join(&c), "{\"nodes\":[{\"id\":\"1\",\"type\":\"file\",\"file\":\"A.md\",\"x\":0,\"y\":0,\"width\":10,\"height\":10}],\"edges\":[]}").unwrap();
        app.rename("A.md".into(), "Z".into());
        assert!(fs::read_to_string(dir.join(&c)).unwrap().contains("Z.md"));
        assert_eq!(held(&app), [0, 0, 0, 0]);

        // another vault: nothing of this one is held
        app.open(c.clone(), true);
        app.open(l, true);
        let other = dir.with_extension("other");
        let _ = fs::remove_dir_all(&other);
        fs::create_dir_all(&other).unwrap();
        assert!(app.switch_vault(other.clone()));
        assert_eq!(held(&app), [0, 0, 0, 0]);
        assert!(app.switch_vault(dir.clone()));
        assert_eq!(held(&app), [1, 1, 2, 0]);
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(other);
    }

    // ---------- web tabs ----------

    /// Click into the address field of the shown web tab and type `text` over what it holds.
    fn type_address(app: &mut App, ctx: &egui::Context, text: &str) {
        frame(app, ctx, vec![]);
        let id = app.core.ws.tabs[app.core.ws.active].id;
        let pos = ctx
            .read_response(Id::unique(("webaddr", id)))
            .expect("the address field of the tab")
            .rect
            .center();
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(app, ctx, vec![egui::Event::PointerMoved(pos), click(true)]);
        frame(app, ctx, vec![click(false)]);
        let all = egui::Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        frame(app, ctx, vec![all, egui::Event::Text(text.into())]);
    }

    fn enter(app: &mut App, ctx: &egui::Context) {
        frame(
            app,
            ctx,
            vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
    }

    /// Click "Open in browser" of the shown web tab; what the system was asked to open.
    fn open_in_browser(app: &mut App, ctx: &egui::Context) -> Vec<String> {
        frame(app, ctx, vec![]);
        let field = ctx
            .read_response(Id::unique((
                "webaddr",
                app.core.ws.tabs[app.core.ws.active].id,
            )))
            .unwrap()
            .rect;
        let pos = Pos2::new(field.right() + 40.0, field.center().y);
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(app, ctx, vec![egui::Event::PointerMoved(pos), click(true)]);
        frame(app, ctx, vec![click(false)])
    }

    fn typed(app: &App, id: u64) -> Option<&str> {
        app.web_bufs.get(&id).map(|b| b.1.as_str())
    }

    #[test]
    fn web_tabs_with_one_address_keep_their_own_field_and_page() {
        let (dir, mut app) = docs("web");
        let ctx = egui::Context::default();
        let page = "https://example.org".to_string();
        // two web tabs, the same address typed into each
        for _ in 0..2 {
            app.apply(Act::OpenWeb(String::new()), &ctx);
            type_address(&mut app, &ctx, "example.org");
            enter(&mut app, &ctx);
        }
        assert_eq!(
            app.core
                .ws
                .tabs
                .iter()
                .map(|t| t.tab.clone())
                .collect::<Vec<_>>(),
            [
                Tab::Note("A.md".into()),
                Tab::Web(page.clone()),
                Tab::Web(page.clone())
            ]
        );
        let mut restored = App::new();
        restored.core.vault.root = app.core.vault.root.clone();
        restored.restore_session(&app.session());
        assert_eq!(restored.core.ws.tabs[1].tab, Tab::Web(page.clone()));
        assert_eq!(restored.core.ws.tabs[2].tab, Tab::Web(page.clone()));
        assert_ne!(restored.core.ws.tabs[1].id, restored.core.ws.tabs[2].id);
        assert_eq!(restored.core.ws.active, 2);
        let (one, two) = (app.core.ws.tabs[1].id, app.core.ws.tabs[2].id);
        assert_ne!(one, two);

        // each holds what was typed into it and not entered yet
        type_address(&mut app, &ctx, "two.example");
        app.apply(Act::SelectTab(1), &ctx);
        type_address(&mut app, &ctx, "one.example");
        assert_eq!(
            (typed(&app, one), typed(&app, two)),
            (Some("one.example"), Some("two.example"))
        );
        // "Open in browser" opens the address in the field of the tab that is shown
        assert_eq!(open_in_browser(&mut app, &ctx), ["https://one.example"]);
        app.apply(Act::SelectTab(2), &ctx);
        assert_eq!(open_in_browser(&mut app, &ctx), ["https://two.example"]);

        // moved along the strip, each is still itself
        app.move_tab(2, 0);
        frame(&mut app, &ctx, vec![]);
        assert_eq!(
            (app.core.ws.tabs[0].id, typed(&app, two), typed(&app, one)),
            (two, Some("two.example"), Some("one.example"))
        );
        assert_eq!(open_in_browser(&mut app, &ctx), ["https://two.example"]);

        // the tab before the other closes: the other moves into its slot with its own text,
        // and what the closed one held is let go
        app.close_tab(0);
        app.apply(Act::SelectTab(1), &ctx);
        frame(&mut app, &ctx, vec![]);
        assert_eq!(
            (app.core.ws.tabs[1].id, typed(&app, one), typed(&app, two)),
            (one, Some("one.example"), None)
        );
        let (all, main) = app.web_tabs();
        assert_eq!(
            (all.clone(), main),
            (HashSet::from([one]), HashSet::from([one]))
        );

        // a tab opened in the freed slot starts from its own address, not from the old text
        app.apply(Act::OpenWeb("rust-lang.org".into()), &ctx);
        let three = app.core.ws.tabs[2].id;
        frame(&mut app, &ctx, vec![]);
        assert_eq!(typed(&app, three), Some("https://rust-lang.org"));
        // Enter takes this tab to the address, the other one with the same page stays
        app.apply(Act::SelectTab(1), &ctx);
        enter(&mut app, &ctx); // the field is not focused: nothing is entered
        type_address(&mut app, &ctx, "one.example");
        enter(&mut app, &ctx);
        assert_eq!(
            (
                app.core.ws.tabs[1].tab.clone(),
                app.core.ws.tabs[2].tab.clone()
            ),
            (
                Tab::Web("https://one.example".into()),
                Tab::Web("https://rust-lang.org".into())
            )
        );

        // back in the history the tab shows the page before, and the field that page's address
        type_address(&mut app, &ctx, "never entered");
        app.apply(Act::Back, &ctx);
        frame(&mut app, &ctx, vec![]);
        assert_eq!(
            (
                app.core.ws.tabs[1].id,
                app.core.ws.tabs[1].tab.clone(),
                typed(&app, one)
            ),
            (one, Tab::Web(String::new()), Some(""))
        );
        // a note takes the place of the page: nothing of the page is kept for the tab
        app.open("B.md".into(), false);
        frame(&mut app, &ctx, vec![]);
        assert_eq!((app.core.ws.tabs[1].id, typed(&app, one)), (one, None));
        app.apply(Act::SelectTab(2), &ctx);

        // in a window of its own the tab keeps its text; its page is not drawn there
        type_address(&mut app, &ctx, "pending.example");
        app.pop_out();
        frame(&mut app, &ctx, vec![]);
        assert_eq!(app.popouts[0].pane.tabs[0].id, three);
        assert_eq!(typed(&app, three), Some("pending.example"));
        let (all, main) = app.web_tabs();
        assert!(all.contains(&three) && !main.contains(&three) && app.web_want.is_empty());

        // another vault: nothing of the web tabs is kept
        let other = dir.with_extension("other");
        let _ = fs::remove_dir_all(&other);
        fs::create_dir_all(&other).unwrap();
        assert!(app.switch_vault(other.clone()));
        frame(&mut app, &ctx, vec![]);
        assert!(app.web_bufs.is_empty() && app.web_tabs().0.is_empty());
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(other);
    }

    /// The native view of a page is to be seen only while nothing of the app lies over the
    /// panes: not under the vault manager, a dialog, a message, the picker or a menu, and not
    /// once its vault is left.
    #[test]
    fn a_page_is_shown_only_while_nothing_covers_the_panes() {
        let (dir, mut app) = docs("webcover");
        let ctx = egui::Context::default();
        app.apply(Act::OpenWeb("example.org".into()), &ctx);
        let id = app.core.ws.tabs[app.core.ws.active].id;
        let native = cfg!(any(target_os = "macos", target_os = "windows"));
        let page = if native {
            HashSet::from([id])
        } else {
            HashSet::new()
        };
        let shown = |app: &mut App| {
            frame(app, &ctx, vec![]);
            app.web_shown.clone()
        };
        assert_eq!(shown(&mut app), page);

        type Cover = fn(&mut App, bool);
        let covers: [(&str, Cover); 13] = [
            ("vault manager", |a, on| a.manage = on),
            ("settings", |a, on| a.settings = on),
            ("shortcuts", |a, on| a.help = on),
            ("release notes", |a, on| a.release_notes = on),
            ("debug info", |a, on| a.debug_info = on),
            ("developer tools", |a, on| a.devtools = on),
            ("picker", |a, on| {
                a.palette = on.then(|| (PKind::Commands, String::new(), 0))
            }),
            ("presentation", |a, on| {
                a.slides = on.then(|| ("A.md".into(), 0))
            }),
            ("delete question", |a, on| {
                a.confirm_delete = on.then(|| "B.md".into())
            }),
            ("message", |a, on| {
                a.error = on.then(|| ("said".into(), None))
            }),
            ("watcher unavailable", |a, on| {
                *a.core.vault.watch_error_mut() = on.then(|| "Reload".into())
            }),
            ("changed elsewhere", |a, on| {
                *a.core.vault.conflicts_mut() = if on { vec!["A.md".into()] } else { vec![] }
            }),
            ("which vault", |a, on| {
                a.link_choices = if on {
                    vec![("notesvault://open?vault=x".into(), vec![])]
                } else {
                    vec![]
                }
            }),
        ];
        for (what, set) in covers {
            set(&mut app, true);
            assert!(shown(&mut app).is_empty(), "the page stands over: {what}");
            assert!(shown(&mut app).is_empty(), "the page stands over: {what}");
            set(&mut app, false);
            assert_eq!(shown(&mut app), page, "the page stays hidden after: {what}");
        }
        // the question before quitting (it stands only while a quit is held back: a frame
        // with nothing held takes it away again, `quit_ui`)
        app.quit_ask = true;
        assert!(app.web_covered(&ctx));
        app.quit_ask = false;
        // an open menu
        frame(&mut app, &ctx, vec![]);
        egui::Popup::open_id(&ctx, Id::unique("some menu"));
        assert!(app.web_covered(&ctx));
        egui::Popup::close_all(&ctx);
        assert!(!app.web_covered(&ctx));

        // another tab in its place, and back
        app.apply(Act::SelectTab(0), &ctx);
        assert!(shown(&mut app).is_empty());
        app.apply(Act::SelectTab(1), &ctx);
        assert_eq!(shown(&mut app), page);

        // the vault is left for the manager, then for another vault: nothing of the page is left to see
        app.manage = true;
        let other = dir.with_extension("other");
        let _ = fs::remove_dir_all(&other);
        fs::create_dir_all(&other).unwrap();
        assert!(shown(&mut app).is_empty());
        assert!(app.switch_vault(other.clone()));
        assert!(shown(&mut app).is_empty() && app.web_tabs().0.is_empty());
        app.manage = false;
        assert!(shown(&mut app).is_empty());
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(other);
    }

    /// Two panes showing the same address ask for two pages, each for its own tab and place.
    #[test]
    fn panes_with_one_address_show_two_pages() {
        let (_dir, mut app) = docs("webpanes");
        let ctx = egui::Context::default();
        app.apply(Act::OpenWeb("example.org".into()), &ctx);
        app.split(false);
        let mut ids = vec![];
        app.each_shown_tab(&mut |t| ids.push(t.clone()));
        assert_eq!(
            ids.iter()
                .filter(|t| **t == Tab::Web("https://example.org".into()))
                .count(),
            2
        );
        let pal = crate::md::pal(false);
        let draw = |app: &mut App| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                    ..Default::default()
                },
                // (what a pass wants, as the app takes it at the end of each pass,
                // `sync_webviews`: a frame drawn again, a note's first, wants it once)
                |ui| {
                    app.web_want.clear();
                    app.panes_ui(ui, &mut vec![], &pal)
                },
            )
            .textures_delta
            .clear();
            app.web_want.clone()
        };
        let want = draw(&mut app);
        let native = cfg!(any(target_os = "macos", target_os = "windows"));
        assert_eq!(want.len(), if native { 2 } else { 0 });
        if native {
            let right = app.core.ws.tabs[app.core.ws.active].id;
            assert!(
                want[0].0 != want[1].0 && want[1].0 == right && want[0].2.left() < want[1].2.left()
            );
            // the left pane closes: the page of the right one is still that tab's, in the left place now
            app.focus_pane(0);
            app.close_tab(usize::MAX);
            let want = draw(&mut app);
            assert_eq!(
                (want.len(), want[0].0, want[0].1.as_str()),
                (1, right, "https://example.org")
            );
            assert_eq!(app.web_tabs().1, HashSet::from([right]));
        }
        let engine = app.core.stored.engine();
        assert_eq!(
            browser_address("  ", "https://example.org", &engine),
            "https://example.org"
        );
        assert_eq!(
            browser_address("rust egui", "https://example.org", &engine),
            app.web_address("rust egui")
        );
    }
}
