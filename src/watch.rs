//! Changes made to the vault by other programs show up at once.
//!
//! A watcher thread (the `notify` crate: ReadDirectoryChangesW on Windows, FSEvents on macOS,
//! inotify on Linux) queues the paths that changed; `Core::tick` picks them up each
//! frame, and the vault (`Vault::take_changes`) lets a burst of events settle and then reloads
//! what changed. The app's own writes are told apart by content: a file holding what we show,
//! or what we just wrote, is nothing new.
//!
//! A file that is changed on disk while it has unsaved edits here, or right after we saved it,
//! is a conflict: a dialog asks whether to reload it (dropping the edits made here) or to
//! overwrite it (dropping the outside changes). Several files can wait for that answer at
//! once; each is held back from every save until it has its own. A clean note is reloaded in
//! place: the cursor, selection and scroll position of its editor stay where they are.
//!
//! What the vault's saves and the watcher bring about for what the app shows beside the vault
//! (`Effect`) is taken in here, in one place: the core's part first (`Core::settle`, done in
//! every call of the core), then the window's (`App::take_in`).
use super::*;
use notes_core::paths::rekey;
#[cfg(test)]
pub(crate) use notes_core::stage::{Claim, Published, Stage};
// (the tests that use it are Unix ones)
#[cfg(all(test, unix))]
pub(crate) use notes_core::stage::claim;
pub(crate) use notes_core::vault::{Docs, Effect};
#[cfg(test)]
pub(crate) use notes_core::watch::{SETTLE, Watch};

/// The open canvases and bases, as the vault asks for them and keeps them in step (see `Docs`).
pub(crate) struct OpenDocs<'a> {
    pub(crate) canvases: &'a mut HashMap<PathBuf, canvas::View>,
    pub(crate) bases: &'a mut HashMap<PathBuf, (bases::Base, bases::ui::BaseUi)>,
    pub(crate) scripts: &'a mut notes_core::script::Open,
    /// the other panes and windows, for the files they show (`panes::shown_elsewhere`); none
    /// while a pop-out is drawn
    pub(crate) elsewhere: Option<(&'a [panes::Pane], &'a [panes::PopOut])>,
}

impl Docs for OpenDocs<'_> {
    fn open(&self, rel: &Path) -> bool {
        self.canvases.contains_key(rel) || self.bases.contains_key(rel) || self.scripts.is_open(rel)
    }
    fn text(&self, rel: &Path) -> Option<String> {
        if let Some(view) = self.canvases.get(rel) {
            return serde_json::to_string_pretty(&view.doc).ok();
        }
        if let Some(text) = self.scripts.text(rel) {
            return Some(text.to_string());
        }
        self.bases.get(rel).map(|(b, _)| b.to_text())
    }
    /// A canvas marks its own changes; `flush` hands them over.
    fn unsaved(&self, rel: &Path) -> bool {
        self.canvases.get(rel).is_some_and(|c| c.dirty)
    }
    /// Also a cell of a base that holds typed text.
    fn busy(&self, rel: &Path) -> bool {
        self.unsaved(rel) || self.bases.get(rel).is_some_and(|(_, st)| st.edit.is_some() || st.draft.is_some())
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.canvases.keys().chain(self.bases.keys()).chain(self.scripts.paths()).cloned().collect()
    }
    fn hand_over(&mut self) -> Vec<PathBuf> {
        self.canvases.iter_mut().filter_map(|(rel, view)| std::mem::take(&mut view.dirty).then(|| rel.clone())).collect()
    }
    fn reload(&mut self, rel: &Path, text: &str) {
        if let Some(view) = self.canvases.get_mut(rel) {
            if let Some(doc) = canvas_doc(text) {
                view.doc = doc;
            }
            view.dirty = false;
        }
        if let Some((b, _)) = self.bases.get_mut(rel) {
            let new = bases::Base::parse(text);
            if new.error.is_none() {
                *b = new;
            }
        }
        self.scripts.reload(rel, text);
    }
    fn forget(&mut self, rel: &Path) {
        self.canvases.retain(|k, _| !k.starts_with(rel));
        self.bases.retain(|k, _| !k.starts_with(rel));
        self.scripts.forget(rel);
    }
    fn release(&mut self, rel: &Path) {
        self.canvases.remove(rel);
        self.bases.remove(rel);
        self.scripts.release(rel);
    }
    fn clear(&mut self) {
        self.canvases.clear();
        self.bases.clear();
        self.scripts.clear();
    }
    fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        rekey(self.canvases, remap);
        rekey(self.bases, remap);
        self.scripts.moved(remap);
        // what the open bases hold of the notes (undo, an open cell, the selection) goes along
        self.bases.values_mut().for_each(|(_, st)| st.moved(remap));
    }
    fn recard(&mut self, follow: &dyn Fn(&Path, &mut notes_core::canvas::Doc) -> bool) -> Vec<PathBuf> {
        let mut cards = vec![];
        for (rel, view) in self.canvases.iter_mut() {
            if follow(rel, &mut view.doc) {
                view.dirty = true;
                cards.push(rel.clone());
            }
        }
        cards
    }
    fn hold(&mut self, rel: &Path, doc: notes_core::canvas::Doc) {
        let mut view = canvas::View::new(doc);
        view.dirty = true;
        self.canvases.insert(rel.to_path_buf(), view);
    }
    fn show_canvas(&mut self, rel: &Path, doc: notes_core::canvas::Doc) {
        self.canvases.insert(rel.to_path_buf(), canvas::View::new(doc));
    }
    fn show_base(&mut self, rel: &Path, base: bases::Base) {
        self.bases.insert(rel.to_path_buf(), (base, bases::ui::BaseUi::default()));
    }
    fn show_script(&mut self, rel: &Path, text: &str) {
        self.scripts.show(rel, text);
    }
    fn shown_elsewhere(&self) -> Option<Vec<PathBuf>> {
        self.elsewhere.map(|(panes, popouts)| panes::shown_elsewhere(panes, popouts))
    }
}

impl App {
    /// A call of the core, with what the window holds of the open canvases and bases and
    /// shows in its other panes and windows.
    pub(crate) fn with_core<R>(&mut self, call: impl FnOnce(&mut notes_core::app::Core, &mut dyn Docs) -> R) -> R {
        // (none while a pop-out is drawn: the main pane and the other pop-outs are off `App`)
        let elsewhere = (self.pane_key != panes::POPOUT_PANE).then_some((&self.panes[..], &self.popouts[..]));
        call(&mut self.core, &mut OpenDocs { canvases: &mut self.canvases, bases: &mut self.bases, scripts: &mut self.scripts, elsewhere })
    }

    /// The same, and what came of it taken in (`take_in`). `ctx`: the frame's, where the call
    /// has one.
    pub(crate) fn core_call<R>(&mut self, call: impl FnOnce(&mut notes_core::app::Core, &mut dyn Docs) -> (R, Vec<Effect>), ctx: Option<&egui::Context>) -> R {
        let (r, fx) = self.with_core(call);
        self.take_in(fx, ctx);
        r
    }

    /// Run a command of the core (`Core::run`) as it is; `App::command` adds the window's part.
    pub(crate) fn run_cmd(&mut self, c: Command) {
        self.core_call(|core, d| ((), core.run(c, d)), None);
    }

    /// A call of the vault, with what the window holds of the open canvases and bases.
    pub(crate) fn with_docs<R>(&mut self, call: impl FnOnce(&mut notes_core::vault::Vault, &mut dyn Docs) -> R) -> R {
        self.with_core(|c, d| call(&mut c.vault, d))
    }

    /// The same, and what came of it taken in.
    pub(crate) fn run(&mut self, call: impl FnOnce(&mut notes_core::vault::Vault, &mut dyn Docs) -> Vec<Effect>) {
        let fx = self.with_docs(call);
        self.apply_effects(fx, None);
    }

    /// Take in what came of a call of the vault made here, in the order it happened: the
    /// core's part first (`Core::settle`: its tabs open, follow or leave files), then the
    /// window's (`take_in`).
    pub(crate) fn apply_effects(&mut self, fx: Vec<Effect>, ctx: Option<&egui::Context>) {
        let fx = self.with_core(|c, d| c.settle(fx, d));
        self.take_in(fx, ctx);
    }

    /// Take in what came of a call of the core, in the order it happened: what is shown
    /// beside the core follows it. `ctx`: the frame's, where the call has one.
    pub(crate) fn take_in(&mut self, fx: Vec<Effect>, ctx: Option<&egui::Context>) {
        for e in fx {
            match e {
                Effect::Error { msg, file } => self.error = Some((msg, file)),
                // (shown once no other dialog is: `problem_ui`. The last one there was.)
                Effect::GitProblem { title, detail } => self.git_ui.problem_due = Some((title, detail)),
                Effect::GitConflicts => self.git_ui.conflicts_due = true,
                Effect::SettingsError(msg) => {
                    self.settings_told = Some(msg.clone());
                    self.error = Some((msg, None));
                }
                Effect::Written(rel) => {
                    if self.error.as_ref().is_some_and(|(_, p)| p.as_deref() == Some(rel.as_path())) {
                        self.error = None; // the save that failed went through now
                    }
                }
                Effect::SettingsWritten => {
                    // (its own message only, as it was told, whatever the language is now:
                    // another message that took its place meanwhile stays)
                    if let Some(told) = self.settings_told.take()
                        && self.error.as_ref().is_some_and(|(msg, p)| p.is_none() && *msg == told)
                    {
                        self.error = None; // the settings are written now
                    }
                }
                Effect::NoteSaved(_) => {} // (its snapshot was taken: `Vault::snapshot`)
                Effect::Conflict(_) => {} // `conflict_ui` asks, in the order of `Vault::conflicts`
                Effect::NoteReloaded(rel) => {
                    // The block being edited in Live Preview follows its text when that moved.
                    if self.live_edit.as_ref().is_some_and(|(r, ..)| *r == rel)
                        && let Some(text) = self.core.vault.note(&rel).map(|n| n.text.clone()) {
                            self.follow_edit(&rel, &text);
                        }
                }
                // the open canvas or base was told at once (`OpenDocs`)
                Effect::DocReloaded(_) | Effect::Gone(_) | Effect::Released(_) => {}
                Effect::FileChanged(rel) => {
                    // a picture or other attachment: show the new one next time
                    // (by the path it is drawn from: the vault's folder, `Vault::folder`)
                    if let (Some(ctx), Some(v)) = (ctx, self.core.vault.folder()) {
                        let abs = v.join(&rel);
                        media::forget(&abs);
                        crate::files::forget(&abs);
                        ctx.forget_image(&crate::md::file_uri(&abs));
                        ctx.request_repaint();
                    }
                }
                // the core read the vault again
                Effect::Rescan => {}
                Effect::Reread => {
                    let v = self.core.vault.folder().map(Path::to_path_buf);
                    // ponytail: every attachment is shown anew, changed or not; compare time and
                    // length per file if a large vault shows it
                    if let (Some(ctx), Some(v)) = (ctx, v) {
                        for abs in self.core.vault.files.iter().map(|f| v.join(f)) {
                            media::forget(&abs);
                            crate::files::forget(&abs);
                            ctx.forget_image(&crate::md::file_uri(&abs));
                        }
                        ctx.request_repaint();
                    }
                }
                Effect::WakeAfter(after) => {
                    if let Some(ctx) = ctx {
                        ctx.request_repaint_after(after);
                    }
                }
                Effect::Rescanned => self.rescanned(),
                Effect::Moved { from, to } => self.moved(&from, &to),
                // Undo in a base must not reach a file that stands at this path from now on:
                // that is another note.
                Effect::Trashed(rel) => self.bases.values_mut().for_each(|(_, st)| st.gone(&|p| p.starts_with(&rel))),
                Effect::StopEditing => self.live_edit = None,
                // the core shows them
                Effect::Created(_) | Effect::Open { .. } => {}
                Effect::Opened { .. } => self.opened(),
                Effect::ShowLine { rel, line } => {
                    // what is folded over the line opens
                    let text = self.core.vault.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                    let lines: Vec<&str> = text.split('\n').collect();
                    if let Some(f) = self.folds.get_mut(&rel) {
                        md::unfold_over(&lines, f, line);
                    }
                    self.scroll_to = Some(line);
                }
            }
        }
        // File ▸ Open Recent shows the files opened recently
        if self.recent_shown != self.core.ws.recent {
            self.recent_shown = self.core.ws.recent.clone();
            self.update_recent_menu();
        }
    }

    /// The vault was read again: a note that is gone takes along what the bases held of it
    /// (undo, an open cell, the selection): a note made at its path later is another one. So
    /// with what is folded in it and with its editors (their undo history, their selection).
    fn rescanned(&mut self) {
        let (mut folds, mut doc_ids) = (std::mem::take(&mut self.folds), std::mem::take(&mut self.doc_ids));
        folds.retain(|rel, _| self.core.vault.note(rel).is_some());
        doc_ids.retain(|rel, _| self.core.vault.note(rel).is_some());
        (self.folds, self.doc_ids) = (folds, doc_ids);
        let vault = &self.core.vault;
        self.bases.values_mut().for_each(|(_, st)| st.gone(&|p| vault.note_at(p).is_none() && vault.files.binary_search_by(|f| f.as_path().cmp(p)).is_err()));
        // the block being edited follows what the note holds now
        if let Some(text) = self.live_edit.as_ref().and_then(|(r, ..)| self.core.vault.note(r)).map(|n| n.text.clone()) {
            let rel = self.live_edit.as_ref().unwrap().0.clone();
            self.follow_edit(&rel, &text);
        }
        // a file that is gone leaves its tab, in every other pane and window (the core's tabs
        // left it already); it keeps it while an edit of it waits to be saved
        // (so does one in a folder that could not be listed: whether it is gone is not known.
        // A folder, a pipe or a device that took the place of a file is no file to show.)
        let vault = std::mem::take(&mut self.core.vault);
        self.each_other_shown_tab(&mut |tab| {
            if let Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) | Tab::Script(p) = tab
                && vault.lost(p) {
                    *tab = Tab::Empty;
                }
        });
        self.core.vault = vault;
    }

    /// A file or folder was renamed or moved from `from` to `to`: the tabs of the other panes
    /// and windows, what is folded in its notes and what their editors hold (undo, selection)
    /// follow it. (The core's tabs and the bookmarks followed already.)
    fn moved(&mut self, from: &Path, to: &Path) {
        let remap = |p: &Path| notes_core::paths::moved(p, from, to);
        self.each_other_tab(&mut |t| {
            if let Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) | Tab::Script(p) | Tab::Output(p) | Tab::Diff { rel: p, rev: None } = t
                && let Some(n) = remap(p) {
                    *p = n;
                }
        });
        rekey(&mut self.folds, &remap);
        rekey(&mut self.doc_ids, &remap);
        // the dots of the graph stay where they are under their new names
        for rel in self.graph.iter_mut().flat_map(|g| &mut g.rels) {
            if let Some(n) = remap(rel) {
                *rel = n;
            }
        }
    }

    /// Another vault is open: nothing of the last one's layout stays (a relative path means
    /// another file here), nor what was asked of its files. (The core shows its first note.)
    fn opened(&mut self) {
        self.titles.clear();
        self.focus_title = None;
        // asked of the vault that is left: the same relative path is another file in the next one
        self.confirm_delete = None;
        self.git_ui.abort = false;
        self.git_ui.another_vault();
        self.renaming = None;
        // the presentation and the property drafts are of a note of the vault that is left
        self.slides = None;
        self.props = Default::default();
        *self.snap_list.borrow_mut() = None;
        *self.snap_shown.borrow_mut() = None;
        // ponytail: the session brings back the focused pane's tabs only; save the panes and windows with it if they should return
        self.focus = 0;
        self.panes = vec![panes::Pane::default()];
        self.popouts.clear();
        self.graph = None;
        self.live_edit = None;
        // what is folded and what the editors hold is of the notes of the vault that is left
        self.folds.clear();
        self.doc_ids.clear();
    }

    /// `Vault::write_checked` whatever the file holds now, as the tests ask for it.
    #[cfg(test)]
    pub(crate) fn write_vault(&mut self, rel: &Path, text: &str) -> bool {
        let (written, fx) = self.core.vault.write_checked(rel, text, false);
        self.apply_effects(fx, None);
        written
    }

    /// Whatever failed (a save, a move, creating a note), until the user has seen it. Then,
    /// in its turn, that the vault is not watched: no other message takes its place.
    pub(crate) fn error_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let Some(msg) = self.shown_error() else { return };
        egui::Area::new(Id::new("error")).anchor(Align2::RIGHT_BOTTOM, [-16.0, -40.0]).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.accent)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                ui.set_max_width(380.0);
                ui.label(msg);
                ui.add_space(6.0);
                if ui.button("OK").clicked() {
                    self.dismiss_error();
                }
            });
        });
    }

    /// The message `error_ui` shows now.
    pub(crate) fn shown_error(&self) -> Option<String> {
        self.error.as_ref().map(|(msg, _)| msg.clone()).or_else(|| self.core.vault.watch_error().map(str::to_string))
    }

    /// The user has seen the message that is shown.
    pub(crate) fn dismiss_error(&mut self) {
        if self.error.take().is_none() {
            self.core.vault.dismiss_watch_error();
        }
    }

    /// Act on the change notifications the system delivered (once a burst has settled).
    /// The watcher thread wakes the window for each one; nothing here scans the disk.
    #[cfg(test)]
    pub(crate) fn take_fs_events(&mut self, ctx: &egui::Context) {
        let fx = self.with_docs(|v, d| v.take_changes(d));
        self.apply_effects(fx, Some(ctx));
    }

    /// A path changed on disk. Returns true when the file list must be read again
    /// (something appeared, vanished or was renamed).
    #[cfg(test)]
    fn outside_change(&mut self, rel: &Path, ctx: &egui::Context) -> bool {
        let (rescan, fx) = self.with_docs(|v, d| v.outside_change(rel, d));
        self.apply_effects(fx, Some(ctx));
        rescan
    }

    /// The block being edited in Live Preview follows its text into `text`, the new text of
    /// the note at `rel`: to the lines it moved to, else it shows what stands in its place.
    pub(crate) fn follow_edit(&mut self, rel: &Path, text: &str) {
        let Some((r, s, c)) = self.live_edit.clone().filter(|(r, ..)| r == rel) else { return };
        let new: Vec<&str> = text.split('\n').collect();
        let block: Vec<&str> = self.edit_buf.split('\n').collect();
        let at = if new.get(s..s + c) == Some(&block[..]) { Some(s) } else { (0..new.len()).find(|&i| new.get(i..i + c) == Some(&block[..])) };
        match at {
            Some(i) => self.live_edit = Some((r, i, c)),
            None if s < new.len() => self.edit_buf = new[s..(s + c).min(new.len())].join("\n"),
            None => self.live_edit = None,
        }
    }

    /// `Vault::add_conflict`, as the tests ask for it.
    #[cfg(test)]
    pub(crate) fn add_conflict(&mut self, rel: &Path) {
        let fx = self.core.vault.add_conflict(rel);
        self.apply_effects(fx, None);
    }

    /// Take the new text of an open canvas or base, keeping its view (pan, zoom, selection).
    #[cfg(test)]
    pub(crate) fn reload_file(&mut self, rel: &Path, text: String) {
        let fx = self.with_docs(|v, d| v.reload_file(rel, text, d));
        self.apply_effects(fx, None);
    }

    /// Write what is shown here over the version on disk. When that fails the edit stays
    /// pending and is tried again, like any save.
    #[cfg(test)]
    fn keep_mine(&mut self, rel: &Path) {
        if let Some(view) = self.canvases.get_mut(rel) {
            view.dirty = false;
        }
        let fx = self.with_docs(|v, d| v.keep_mine(rel, d));
        self.apply_effects(fx, None);
    }


    /// The dialog for a file changed on disk and in the app at the same time. With several
    /// such files it asks about one after the other.
    pub(crate) fn conflict_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let Some(rel) = self.core.vault.conflicts().first().cloned() else { return };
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
        // Esc keeps the dialog open: the file stays held back until there is a choice
        if let Some(reload) = choice {
            self.answer_conflict(&rel, reload);
        }
    }

    /// The user's choice for one conflict; the others keep waiting for theirs.
    fn answer_conflict(&mut self, rel: &Path, reload: bool) {
        if !reload
            && let Some(view) = self.canvases.get_mut(rel) {
                view.dirty = false; // what is shown here is written over the version on disk
            }
        let fx = self.with_docs(|v, d| v.answer_conflict(rel, reload, d));
        self.apply_effects(fx, None);
    }

    /// Quitting was held back because changes could be saved nowhere, because the settings
    /// and the tabs could not be written (`quit_settings`; the reason is shown here and by
    /// `error_ui`), or because what was said to the agent could not be kept (the reason is
    /// shown by `error_ui`): stay, try to save and quit again, or quit and lose them. Asked only while
    /// that still holds (`Core::quit_held`, from what the core holds: no disk is read at a
    /// frame): once a save went through meanwhile (the storage is back, the autosave or
    /// another try wrote what was left) or every pending edit has its copy, there is nothing
    /// to ask about, and the question goes; no frame brings it back but a close that fails
    /// anew (`try_quit`).
    ///
    /// The question says what is lost (`quit_loss`): the files whose changes could be kept
    /// nowhere by their names, and the settings with the tabs. "Quit anyway" is the answer
    /// to that as it was drawn, and to nothing else (`answers`, `App::quit_anyway`).
    ///
    /// A close held back while another program writes the settings (`quit_wait`) asks
    /// nothing yet: the window says that it waits, with the choice to stay or to quit all the
    /// same, and every frame is drawn and answers as ever (the core looks again by itself,
    /// `Core::tick`). Once the settings are written the window closes, as it was
    /// asked to; where they could not be after all, that is asked about as above.
    pub(crate) fn quit_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        // (what the frame before this one showed: over with this one, which says its own)
        let seen = self.quit_shown.take();
        if !self.quit_ask {
            return;
        }
        if self.quit_wait {
            if self.core.settings_waiting() {
                return self.quit_wait_ui(ctx, p, seen);
            }
            self.quit_wait = false;
            match self.core.settings_error() {
                // written: the window closes (which saves once more, and finds nothing to do)
                None => {
                    self.quit_ask = false;
                    return ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Some(e) => {
                    self.quit_settings = Some(e.to_string());
                    self.quit_armed = false;
                }
            }
        }
        let held = self.quit_loss.held_as();
        if !self.with_core(|c, d| c.quit_held(held, d)) {
            (self.quit_ask, self.quit_settings) = (false, None);
            return;
        }
        // (why they cannot be written now: a later save may have failed otherwise)
        if let (Some(shown), Some(now)) = (&mut self.quit_settings, self.core.settings_error()) {
            *shown = now.to_string();
        }
        let tr = crate::i18n::tr;
        let loss = self.quit_loss.clone();
        let title = if !loss.edits.is_empty() {
            tr("Unsaved changes")
        } else if loss.settings {
            tr("Settings not saved")
        } else {
            tr("Session of the agent not saved")
        };
        let said = loss.sessions.then(said_lost);
        let settings = self.quit_settings.as_ref().map(|e| format!("{} ({e})", tr("The settings and the open tabs could not be saved. Quitting now loses the changes to them.")));
        let armed = self.answers(ctx, &seen, &loss);
        egui::Modal::new(Id::new("quit")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(bold(RichText::new(title).size(17.0)));
            ui.add_space(8.0);
            if !loss.edits.is_empty() {
                ui.label(tr("Some changes could not be saved, neither in the vault nor as a draft. Quitting now loses them."));
                // (however many they are, the buttons below stay in the window)
                egui::ScrollArea::vertical().id_salt("quit files").max_height(132.0).show(ui, |ui| {
                    for rel in &loss.edits {
                        ui.label(bold(RichText::new(tr("“{}”").replacen("{}", &rel_str(rel), 1))));
                    }
                });
                if settings.is_some() {
                    ui.add_space(8.0);
                }
            }
            if let Some(text) = &settings {
                ui.label(text);
            }
            if let Some(text) = said {
                if settings.is_some() || !loss.edits.is_empty() {
                    ui.add_space(8.0);
                }
                ui.label(text);
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(tr("Stay")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                    self.quit_ask = false;
                }
                // (as closing the window once more: all is saved again, and it closes if that works)
                if ui.button(tr("Try again")).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.button(tr("Quit anyway")).clicked() && armed && self.quit_anyway(&loss) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        self.quit_shown = Some(loss);
    }

    /// Whether a click that ends in this frame answers the question as it stands, with
    /// `loss`: the frame before this one showed it so (`seen`), and where the click is the
    /// mouse's, its button went down on it so as well (`quit_armed`, said here when it goes
    /// down). A click begun while the question said something else (it is asked anew where
    /// more would be lost than was agreed to: `App::quit_anyway`), or before it was drawn
    /// at all, is no answer to what stands there now.
    fn answers(&mut self, ctx: &egui::Context, seen: &Option<notes_core::app::Loss>, loss: &notes_core::app::Loss) -> bool {
        let shown = seen.as_ref() == Some(loss);
        let (pressed, released) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_released()));
        if pressed {
            self.quit_armed = shown;
        }
        shown && (self.quit_armed || !released)
    }

    /// The window is to close, and waits for another program to be done with the settings
    /// (`quit_ui`): stay (the save goes on by itself, and the window stays open), or quit
    /// without them (`seen`: what the frame before showed, as for the question). What else
    /// quitting now loses is said with it — what was said to the agent and could not be
    /// kept, an edit that could be kept nowhere: "Quit anyway" is the word for all of it.
    fn quit_wait_ui(&mut self, ctx: &egui::Context, p: &Pal, seen: Option<notes_core::app::Loss>) {
        let tr = crate::i18n::tr;
        let loss = self.quit_loss.clone();
        let armed = self.answers(ctx, &seen, &loss);
        egui::Modal::new(Id::new("quit")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(bold(RichText::new(tr("Saving the settings")).size(17.0)));
            ui.add_space(8.0);
            ui.label(tr("Another program is writing the settings just now. Notes Vault quits as soon as they are saved."));
            // (all that "Quit anyway" is the word for: also what failed beside the wait)
            if !loss.edits.is_empty() {
                ui.add_space(8.0);
                ui.label(tr("Some changes could not be saved, neither in the vault nor as a draft. Quitting now loses them."));
                for rel in &loss.edits {
                    ui.label(bold(RichText::new(tr("“{}”").replacen("{}", &rel_str(rel), 1))));
                }
            }
            if loss.sessions {
                ui.add_space(8.0);
                ui.label(said_lost());
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(tr("Stay")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                    (self.quit_ask, self.quit_wait) = (false, false);
                }
                if ui.button(tr("Quit anyway")).clicked() && armed && self.quit_anyway(&loss) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        self.quit_shown = Some(loss);
    }
}

/// What the question before quitting says of a session of the agent that could not be kept.
fn said_lost() -> &'static str {
    crate::i18n::tr("What was said to the agent since its session was last kept could not be saved. Quitting now loses it.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(name: &str) -> (PathBuf, App) {
        let dir = std::env::temp_dir().join(format!("nv-watch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("A.md"), "one\ntwo\nthree").unwrap();
        let mut app = App::new();
        app.open_vault(dir.clone());
        *app.core.vault.watch_mut() = None; // the tests feed changes by hand
        (dir, app)
    }

    #[test]
    fn clean_note_is_reloaded_and_edit_block_follows() {
        let (dir, mut app) = vault("reload");
        app.core.vault.written_mut().clear();
        // editing the second line in Live Preview, nothing unsaved
        app.live_edit = Some((PathBuf::from("A.md"), 1, 1));
        app.edit_buf = "two".into();
        fs::write(dir.join("A.md"), "zero\none\ntwo\nthree").unwrap();
        let ctx = egui::Context::default();
        assert!(!app.outside_change(Path::new("A.md"), &ctx));
        assert!(app.core.vault.conflicts().is_empty());
        assert_eq!(app.core.vault.note(Path::new("A.md")).unwrap().text, "zero\none\ntwo\nthree");
        assert_eq!(app.live_edit, Some((PathBuf::from("A.md"), 2, 1)));
        assert_eq!(app.edit_buf, "two");
        let _ = fs::remove_dir_all(dir);
    }

    /// The version here outlives a rescan while the conflict is open: Overwrite writes it,
    /// and leaving without an answer makes it a draft next to the outside version.
    #[test]
    fn just_saved_then_changed_outside_is_a_conflict() {
        for overwrite in [true, false] {
            let (dir, mut app) = vault(if overwrite { "race-mine" } else { "race-quit" });
            let rel = Path::new("A.md");
            for name in ["Other.md", "Closing.md"] {
                fs::write(dir.join(name), name).unwrap();
            }
            app.rescan();
            app.open(rel.into(), false);
            app.split(false);
            app.open("Other.md".into(), false);
            app.open("Closing.md".into(), true);
            app.focus_pane(0);
            app.set_text(rel, "saved here".into());
            app.flush();
            app.focus_pane(1);
            app.close_tab(app.core.ws.active);
            assert_eq!(app.tab(), Tab::Note("Other.md".into()));
            app.focus_pane(0);
            assert_eq!(app.tab(), Tab::Note(rel.into()));
            fs::write(dir.join(rel), "saved elsewhere").unwrap();
            let ctx = egui::Context::default();
            app.outside_change(rel, &ctx);
            assert_eq!(app.core.vault.conflicts(), [rel]);
            fs::write(dir.join("B.md"), "new").unwrap();
            assert!(app.outside_change(Path::new("B.md"), &ctx));
            app.rescan();
            assert_eq!(app.core.vault.note(rel).unwrap().text, "saved here");
            assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "saved elsewhere");
            if overwrite {
                app.core.vault.conflicts_mut().clear();
                app.keep_mine(rel);
                assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "saved here");
                assert!(app.core.vault.dirty().is_empty());
            } else {
                assert!(app.stash_draft());
                assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "saved elsewhere");
                assert_eq!(fs::read_to_string(dir.join("A (unsaved draft).md")).unwrap(), "saved here");
            }
            let _ = fs::remove_dir_all(dir);
        }
    }

    /// A file that can be read and renamed, but not written.
    fn read_only(p: &Path, on: bool) {
        let mut perm = fs::metadata(p).unwrap().permissions();
        perm.set_readonly(on);
        fs::set_permissions(p, perm).unwrap();
    }

    /// An edit whose save failed stays pending while another note is edited.
    #[test]
    fn failed_save_survives_editing_another_note() {
        let (dir, mut app) = vault("two");
        let (a, b) = (Path::new("A.md"), Path::new("B.md"));
        fs::write(dir.join(b), "b").unwrap();
        app.rescan();
        read_only(&dir.join(a), true);
        app.set_text(a, "edit a".into());
        app.open(b.to_path_buf(), false);
        app.set_text(b, "edit b".into());
        app.rescan();
        assert_eq!(app.core.vault.note(a).unwrap().text, "edit a");
        assert_eq!(fs::read_to_string(dir.join(b)).unwrap(), "edit b");
        assert_eq!(fs::read_to_string(dir.join(a)).unwrap(), "one\ntwo\nthree");
        read_only(&dir.join(a), false);
        app.flush();
        assert_eq!(fs::read_to_string(dir.join(a)).unwrap(), "edit a");
        assert!(app.core.vault.dirty().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// A rename, a trip to the trash or a restored snapshot that would lose an unsaved edit
    /// does not happen: the note stays, and its text is saved once that is possible.
    #[test]
    fn unsaved_edit_survives_rename_trash_and_restore() {
        let (dir, mut app) = vault("held");
        let rel = Path::new("A.md");
        read_only(&dir.join(rel), true);
        fs::write(dir.join(".trash"), "in the way").unwrap(); // nothing can be moved to the trash
        app.set_text(rel, "typed".into());

        app.rename(rel.to_path_buf(), "Renamed".into());
        assert!(app.error.take().is_some() && !dir.join("Renamed.md").exists());
        app.trash(rel.to_path_buf());
        assert!(app.error.take().is_some());
        app.restore_snapshot(rel, "old");
        assert!(app.error.take().is_some());

        assert_eq!(app.core.vault.note(rel).unwrap().text, "typed");
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "one\ntwo\nthree");
        read_only(&dir.join(rel), false);
        app.flush();
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed");
        // and a snapshot that can be written does replace what is typed
        app.set_text(rel, "typed more".into());
        app.core.vault.conflicts_mut().push(rel.to_path_buf()); // holds the edit back
        app.restore_snapshot(rel, "old");
        assert_eq!(app.core.vault.note(rel).unwrap().text, "old");
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "old");
        assert!(app.core.vault.dirty().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// An open note or canvas that turns into something unreadable is not written over;
    /// editing goes on once it can be read again.
    #[test]
    fn open_file_that_becomes_unreadable_is_left_untouched() {
        let (dir, mut app) = vault("turns-bad");
        let (note, canvas, ctx) = (Path::new("A.md"), Path::new("C.canvas"), egui::Context::default());
        fs::write(dir.join(canvas), "{}").unwrap();
        app.rescan();
        app.show_tab(Tab::Canvas(canvas.to_path_buf()), true, true);

        fs::write(dir.join(note), [0xff, 0xfe, b'x']).unwrap();
        fs::write(dir.join(canvas), "{ not json").unwrap();
        app.outside_change(note, &ctx);
        app.outside_change(canvas, &ctx);
        app.set_text(note, "new".into());
        app.flush();
        assert!(!app.write_vault(canvas, "{}"));
        assert_eq!(fs::read(dir.join(note)).unwrap(), [0xff, 0xfe, b'x']);
        assert_eq!(fs::read_to_string(dir.join(canvas)).unwrap(), "{ not json");

        fs::write(dir.join(note), "text again").unwrap();
        fs::write(dir.join(canvas), "{\"nodes\": []}").unwrap();
        app.outside_change(note, &ctx);
        app.outside_change(canvas, &ctx);
        assert_eq!(app.core.vault.note(note).unwrap().text, "text again");
        app.set_text(note, "new".into());
        app.flush();
        assert!(app.write_vault(canvas, "{}"));
        assert_eq!(fs::read_to_string(dir.join(note)).unwrap(), "new");
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 3: while the conflict waits for an answer, nothing writes over the outside version;
    /// leaving without an answer keeps the edit in a file of its own.
    #[test]
    fn open_conflict_holds_back_every_save() {
        let (dir, mut app) = vault("hold");
        let rel = Path::new("A.md");
        app.core.vault.written_mut().clear();
        app.set_text(rel, "mine".into());
        fs::write(dir.join(rel), "theirs").unwrap();
        app.outside_change(rel, &egui::Context::default());
        app.flush();
        app.rescan();
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "theirs");
        assert_eq!(app.core.vault.note(rel).unwrap().text, "mine");
        app.stash_draft();
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "theirs");
        assert_eq!(fs::read_to_string(dir.join("A (unsaved draft).md")).unwrap(), "mine");
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 1 and 2: an edit survives a rescan, and a save that fails is not taken for done.
    #[test]
    fn edits_survive_rescans_and_failed_saves() {
        let (dir, mut app) = vault("keep");
        let rel = Path::new("A.md");
        app.set_text(rel, "typed".into());
        app.apply(Act::NewNote(PathBuf::new()), &egui::Context::default());
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed");
        // the file cannot be written: a folder took its place
        fs::remove_file(dir.join(rel)).unwrap();
        fs::create_dir(dir.join(rel)).unwrap();
        app.set_text(rel, "typed more".into());
        app.flush();
        assert!(!app.core.vault.dirty().is_empty() && app.error.is_some());
        fs::remove_dir(dir.join(rel)).unwrap();
        app.flush();
        assert!(app.core.vault.dirty().is_empty() && app.error.is_none());
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed more");
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 8: a note that is not text is listed, and nothing overwrites its bytes.
    #[test]
    fn unreadable_note_is_left_untouched() {
        let (dir, mut app) = vault("bad");
        let rel = Path::new("Bad.md");
        fs::write(dir.join(rel), [0xff, 0xfe, b'x']).unwrap();
        fs::write(dir.join("C.canvas"), "{ not json").unwrap();
        app.rescan();
        app.set_text(rel, "new".into());
        app.flush();
        app.show_tab(Tab::Canvas("C.canvas".into()), true, true);
        assert!(!app.write_vault(Path::new("C.canvas"), "{}"));
        assert_eq!(fs::read(dir.join(rel)).unwrap(), [0xff, 0xfe, b'x']);
        assert_eq!(fs::read_to_string(dir.join("C.canvas")).unwrap(), "{ not json");
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 7: a link cannot create a file outside the vault or replace one that exists.
    #[test]
    fn create_stays_inside_and_replaces_nothing() {
        let (dir, mut app) = vault("inside");
        let out = dir.with_extension("out.md");
        let _ = fs::remove_file(&out);
        let up = format!("../{}", out.file_stem().unwrap().to_string_lossy());
        app.apply(Act::OpenLink(up), &egui::Context::default());
        assert!(!out.exists() && app.error.take().is_some());
        fs::create_dir(dir.join(".trash")).unwrap();
        fs::write(dir.join(".trash/Old.md"), "kept").unwrap();
        app.apply(Act::OpenLink(".trash/Old".into()), &egui::Context::default());
        assert_eq!(fs::read_to_string(dir.join(".trash/Old.md")).unwrap(), "kept");
        app.apply(Act::OpenLink("Sub/New".into()), &egui::Context::default());
        assert!(dir.join("Sub/New.md").exists());
        let _ = fs::remove_dir_all(dir);
    }

    /// FIXES 4: a base of the same name in another vault is another file.
    #[test]
    fn bases_do_not_cross_vaults() {
        let (a, mut app) = vault("base-a");
        let b = a.with_extension("b");
        let _ = fs::remove_dir_all(&b);
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("List.base"), "views:\n  - type: table\n    name: FromA\n").unwrap();
        fs::write(b.join("List.base"), "views:\n  - type: table\n    name: FromB\n").unwrap();
        app.show_tab(Tab::Base("List.base".into()), true, true);
        app.open_vault(b.clone());
        *app.core.vault.watch_mut() = None;
        app.show_tab(Tab::Base("List.base".into()), true, true);
        assert_eq!(app.bases[Path::new("List.base")].0.views[0].name, "FromB");
        let _ = fs::remove_dir_all(a);
        let _ = fs::remove_dir_all(b);
    }

    /// Two notes changed elsewhere while both have edits here: each waits for its own answer,
    /// and neither is written before it has one.
    #[test]
    fn every_conflict_waits_for_its_own_answer() {
        let (dir, mut app) = vault("two-conflicts");
        let (a, b, ctx) = (Path::new("A.md"), Path::new("B.md"), egui::Context::default());
        fs::write(dir.join(b), "b").unwrap();
        app.rescan();
        app.set_text(a, "mine a".into());
        app.flush(); // just saved
        app.set_text(b, "mine b".into()); // not saved yet
        fs::write(dir.join(a), "theirs a").unwrap();
        fs::write(dir.join(b), "theirs b").unwrap();
        app.outside_change(a, &ctx);
        app.outside_change(b, &ctx);
        assert_eq!(app.core.vault.conflicts(), [a, b]);
        app.flush();
        app.rescan();
        let disk = |f: &Path| fs::read_to_string(dir.join(f)).unwrap();
        assert_eq!((disk(a).as_str(), disk(b).as_str()), ("theirs a", "theirs b"));
        assert_eq!((app.core.vault.note(a).unwrap().text.as_str(), app.core.vault.note(b).unwrap().text.as_str()), ("mine a", "mine b"));

        app.answer_conflict(a, false); // Overwrite
        assert_eq!(app.core.vault.conflicts(), [b]);
        app.flush();
        assert_eq!((disk(a).as_str(), disk(b).as_str()), ("mine a", "theirs b"));
        assert_eq!(app.core.vault.note(b).unwrap().text, "mine b");
        app.answer_conflict(b, true); // Reload
        assert_eq!(app.core.vault.note(b).unwrap().text, "theirs b");
        assert!(app.core.vault.conflicts().is_empty() && app.core.vault.dirty().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// Renaming a note rewrites the links to it, but not on disk in a note whose conflict is
    /// still open: the outside version stays until the user has chosen.
    #[test]
    fn link_rewrites_respect_an_open_conflict() {
        let (dir, mut app) = vault("relink-conflict");
        let (a, ctx) = (Path::new("A.md"), egui::Context::default());
        fs::write(dir.join("B.md"), "b").unwrap();
        fs::write(dir.join(a), "see [[B]]").unwrap();
        app.rescan();
        app.core.vault.written_mut().clear();
        app.set_text(a, "see [[B]], mine".into());
        fs::write(dir.join(a), "see [[B]], theirs").unwrap();
        app.outside_change(a, &ctx);
        app.rename(PathBuf::from("B.md"), "C".into());
        assert!(dir.join("C.md").is_file());
        assert_eq!(fs::read_to_string(dir.join(a)).unwrap(), "see [[B]], theirs");
        assert_eq!(app.core.vault.note(a).unwrap().text, "see [[C]], mine");
        assert_eq!(app.core.vault.conflicts(), [a]);
        app.answer_conflict(a, false);
        assert_eq!(fs::read_to_string(dir.join(a)).unwrap(), "see [[C]], mine");
        let _ = fs::remove_dir_all(dir);
    }

    /// A canvas and a base whose save failed stay pending: quitting saves them once that is
    /// possible, and leaving the vault while it is not keeps them as drafts.
    #[test]
    fn failed_canvas_and_base_saves_stay_pending() {
        for access_returns in [true, false] {
            let (dir, mut app) = vault(if access_returns { "cb-retry" } else { "cb-draft" });
            let (c, b) = (Path::new("C.canvas"), Path::new("L.base"));
            fs::write(dir.join(c), "{\"nodes\":[],\"edges\":[]}").unwrap();
            fs::write(dir.join(b), "views:\n  - type: table\n    name: T\n").unwrap();
            app.rescan();
            app.open(c.to_path_buf(), true);
            app.open(b.to_path_buf(), true);
            let disk = |f: &Path| fs::read_to_string(dir.join(f)).unwrap();
            let before = (disk(c), disk(b));
            read_only(&dir.join(c), true);
            read_only(&dir.join(b), true);

            let view = app.canvases.get_mut(c).unwrap();
            view.doc.nodes.push(canvas::Node { text: Some("mine".into()), ..canvas::Node::new("text", Vec2::ZERO, Vec2::splat(50.0)) });
            view.dirty = true;
            app.flush(); // what the canvas does when the pointer lets go
            app.bases.get_mut(b).unwrap().0.edit(|h| {
                h.insert(yaml_rust2::Yaml::String("mine".into()), yaml_rust2::Yaml::Boolean(true));
            });
            app.base_outs(vec![bases::ui::Out::Save], Some(b), &mut vec![]);
            assert!(app.error.take().is_some());
            assert!(app.core.vault.dirty().contains_key(c) && app.core.vault.dirty().contains_key(b));
            assert_eq!((disk(c), disk(b)), before);
            // reading the files again does not drop what is only here
            app.menu_command("reload", &egui::Context::default(), &mut vec![]);
            assert!(app.core.vault.dirty().contains_key(c) && app.core.vault.dirty().contains_key(b));

            if access_returns {
                read_only(&dir.join(c), false);
                read_only(&dir.join(b), false);
                assert!(app.stash_draft()); // quitting, without another edit
                assert!(disk(c).contains("mine") && disk(b).contains("mine"));
                assert!(!dir.join("C (unsaved draft).canvas").exists() && !dir.join("L (unsaved draft).base").exists());
            } else {
                let other = dir.with_extension("other");
                let _ = fs::remove_dir_all(&other);
                fs::create_dir_all(&other).unwrap();
                assert!(app.switch_vault(other.clone()));
                assert_eq!((disk(c), disk(b)), before);
                assert!(disk(Path::new("C (unsaved draft).canvas")).contains("mine"));
                assert!(disk(Path::new("L (unsaved draft).base")).contains("mine"));
                let _ = fs::remove_dir_all(other);
            }
            let _ = fs::remove_dir_all(dir);
        }
    }

    /// A canvas that could not be read is as unreadable under its new name and in its moved
    /// folder: it is not shown, takes no edit, and keeps its bytes.
    #[test]
    fn unreadable_canvas_stays_locked_where_it_is_moved() {
        let (dir, mut app) = vault("bad-moved");
        fs::create_dir(dir.join("Sub")).unwrap();
        for f in ["C.canvas", "Sub/D.canvas"] {
            fs::write(dir.join(f), "{ not json").unwrap();
        }
        app.rescan();
        app.open(PathBuf::from("C.canvas"), true);
        app.open(PathBuf::from("Sub/D.canvas"), true);
        app.rename(PathBuf::from("C.canvas"), "E".into());
        app.relocate(Path::new("Sub"), Path::new("Moved"));
        for f in ["E.canvas", "Moved/D.canvas"] {
            let rel = PathBuf::from(f);
            assert!(app.core.vault.unreadable().contains(&rel), "{f}");
            app.open(rel.clone(), false);
            assert_eq!(app.tab(), Tab::Canvas(rel.clone()));
            app.apply(Act::CanvasAddNote(PathBuf::from("A.md")), &egui::Context::default());
            app.flush();
            assert!(!app.write_vault(&rel, "{}"));
            assert_eq!(fs::read_to_string(dir.join(f)).unwrap(), "{ not json");
        }
        assert!(app.core.vault.dirty().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// A note whose save failed is not moved to the trash with the older text: it stays, and
    /// goes there with the edit once that could be saved.
    #[test]
    fn trash_waits_for_a_failed_save() {
        let (dir, mut app) = vault("trash-held");
        let rel = Path::new("A.md");
        fs::create_dir(dir.join("Sub")).unwrap();
        fs::write(dir.join("Sub/N.md"), "n").unwrap();
        app.rescan();
        read_only(&dir.join(rel), true);
        app.set_text(rel, "typed".into());
        app.trash(rel.to_path_buf());
        assert!(app.error.take().is_some());
        assert!(!dir.join(".trash/A.md").exists());
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "one\ntwo\nthree");
        assert_eq!(app.core.vault.note(rel).unwrap().text, "typed");
        assert!(app.core.vault.dirty().contains_key(rel));
        read_only(&dir.join(rel), false);
        app.flush();
        assert_eq!(fs::read_to_string(dir.join(rel)).unwrap(), "typed");
        app.trash(rel.to_path_buf());
        assert_eq!(fs::read_to_string(dir.join(".trash/A.md")).unwrap(), "typed");
        assert!(app.core.vault.note(rel).is_none());

        // the same for a folder with such a note inside
        let n = Path::new("Sub/N.md");
        read_only(&dir.join(n), true);
        app.set_text(n, "typed".into());
        app.trash(PathBuf::from("Sub"));
        assert!(app.error.take().is_some() && dir.join(n).is_file() && !dir.join(".trash/Sub").exists());
        assert_eq!(app.core.vault.note(n).unwrap().text, "typed");
        read_only(&dir.join(n), false);
        let _ = fs::remove_dir_all(dir);
    }

    /// What is held of an open canvas goes with it: a file put in its place later (by the
    /// app or by another program) is read anew, never shown or saved from the old one.
    #[test]
    fn open_canvas_is_not_kept_past_its_file() {
        let (dir, mut app) = vault("stale");
        let (rel, ctx) = (Path::new("C.canvas"), egui::Context::default());
        let card = |t: &str| format!("{{\"nodes\":[{{\"id\":\"1\",\"type\":\"text\",\"text\":\"{t}\",\"x\":0,\"y\":0,\"width\":10,\"height\":10}}],\"edges\":[]}}");
        let shown = |app: &App| app.canvases[rel].doc.nodes.iter().filter_map(|n| n.text.clone()).collect::<Vec<_>>();
        fs::write(dir.join(rel), card("old")).unwrap();
        app.rescan();
        app.open(rel.to_path_buf(), true);
        assert_eq!(shown(&app), ["old"]);
        app.trash(rel.to_path_buf());
        app.create(rel.to_path_buf(), "{\"nodes\":[],\"edges\":[]}");
        assert!(shown(&app).is_empty());
        // removed and put back by another program, with one rescan for both
        fs::remove_file(dir.join(rel)).unwrap();
        assert!(app.outside_change(rel, &ctx));
        fs::write(dir.join(rel), card("new")).unwrap();
        app.rescan();
        app.open(rel.to_path_buf(), false);
        assert_eq!(shown(&app), ["new"]);
        // removed for good: nothing of it is held, so nothing can be edited or saved back
        fs::remove_file(dir.join(rel)).unwrap();
        app.rescan();
        assert!(!app.canvases.contains_key(rel) && !app.core.vault.known().contains_key(rel));
        assert_eq!(app.tab(), Tab::Empty);
        let _ = fs::remove_dir_all(dir);
    }

    /// A canvas or base that became unreadable is edited again once its bytes are back, also
    /// the very bytes it had before; one that was no canvas when it was opened stays locked
    /// while it is the same text.
    #[test]
    fn restored_bytes_end_the_lock() {
        let (dir, mut app) = vault("restored");
        let ctx = egui::Context::default();
        let files = [("C.canvas", "{\"nodes\":[],\"edges\":[]}"), ("L.base", "views:\n  - type: table\n    name: T\n")];
        for (f, text) in files {
            fs::write(dir.join(f), text).unwrap();
        }
        app.rescan();
        for (f, _) in files {
            app.open(PathBuf::from(f), true);
        }
        for by_event in [true, false] {
            for (f, text) in files {
                let rel = Path::new(f);
                let seen = |app: &mut App| if by_event { app.outside_change(rel, &ctx); } else { app.rescan() };
                fs::write(dir.join(f), [0xff, 0xfe, b'x']).unwrap();
                seen(&mut app);
                assert!(app.core.vault.unreadable().iter().any(|p| p == rel) && !app.write_vault(rel, text), "{f}");
                assert_eq!(fs::read(dir.join(f)).unwrap(), [0xff, 0xfe, b'x']);
                fs::write(dir.join(f), text).unwrap();
                seen(&mut app);
                assert!(!app.core.vault.unreadable().iter().any(|p| p == rel), "{f} stays locked (event: {by_event})");
                assert!(app.write_vault(rel, text));
            }
        }
        app.error = None;

        for (f, bad, good) in [("Bad.canvas", "{ not json", "{\"nodes\":[],\"edges\":[]}"), ("Bad.base", "views: [a, \"b", "views:\n  - type: table\n    name: T\n")] {
            let rel = Path::new(f);
            fs::write(dir.join(f), bad).unwrap();
            app.rescan();
            app.open(rel.to_path_buf(), true);
            app.outside_change(rel, &ctx);
            app.rescan();
            assert!(app.core.vault.unreadable().iter().any(|p| p == rel) && !app.write_vault(rel, good), "{f}");
            assert_eq!(fs::read_to_string(dir.join(f)).unwrap(), bad);
            fs::write(dir.join(f), good).unwrap();
            app.outside_change(rel, &ctx);
            assert!(!app.core.vault.unreadable().iter().any(|p| p == rel) && app.write_vault(rel, good), "{f}");
        }
        assert_eq!(app.bases[Path::new("Bad.base")].0.views[0].name, "T");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn new_and_removed_files_need_a_rescan() {
        let (dir, mut app) = vault("scan");
        let ctx = egui::Context::default();
        fs::write(dir.join("B.md"), "new").unwrap();
        assert!(app.outside_change(Path::new("B.md"), &ctx));
        app.rescan();
        assert!(app.core.vault.note(Path::new("B.md")).is_some());
        fs::remove_file(dir.join("B.md")).unwrap();
        assert!(app.outside_change(Path::new("B.md"), &ctx));
        assert!(!app.outside_change(Path::new("C.tmp"), &ctx));
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod recovery_regressions {
    use super::*;
    use crate::extras::review_tests::Vault;

    #[test]
    fn identical_disk_event_while_typing_allows_save_and_real_changes_still_conflict() {
        let (vault, mut app) = Vault::open("edit-events", &[("A.md", b"first")]);
        let rel = Path::new("A.md");
        let ctx = egui::Context::default();
        app.set_text(rel, "second".into());
        fs::write(vault.0.join(rel), "first").unwrap();
        app.outside_change(rel, &ctx);
        app.flush();
        assert_eq!(fs::read_to_string(vault.0.join(rel)).unwrap(), "second");
        assert!(app.core.vault.conflicts().is_empty());

        app.set_text(rel, "third".into());
        fs::write(vault.0.join(rel), "outside").unwrap();
        app.outside_change(rel, &ctx);
        app.flush();
        assert_eq!(app.core.vault.conflicts(), [rel]);
        assert_eq!(app.core.vault.note(rel).unwrap().text, "third");
        assert_eq!(fs::read_to_string(vault.0.join(rel)).unwrap(), "outside");
    }

    #[test]
    fn canvas_restore_updates_open_doc_and_next_edit_saves_the_restored_version() {
        let (vault, mut app) = Vault::open("canvas-restore", &[("C.canvas", b"{}")]);
        let rel = Path::new("C.canvas");
        app.open(rel.into(), false);
        let view = app.canvases.get_mut(rel).unwrap();
        view.doc.extra.insert("version".into(), "recent".into());
        view.dirty = true;
        app.flush();
        app.restore_snapshot(rel, r#"{"version":"restored"}"#);
        app.outside_change(rel, &egui::Context::default());
        let view = app.canvases.get_mut(rel).unwrap();
        assert_eq!(view.doc.extra["version"], "restored");
        view.doc.extra.insert("next".into(), true.into());
        view.dirty = true;
        app.flush();
        assert!(app.core.vault.conflicts().is_empty() && !app.core.vault.dirty().contains_key(rel));
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(vault.0.join(rel)).unwrap()).unwrap();
        assert_eq!(saved["version"], "restored");
        assert_eq!(saved["next"], true);
    }

    #[test]
    fn base_restore_survives_the_watch_event_and_next_base_save() {
        use yaml_rust2::Yaml;
        let (vault, mut app) = Vault::open("base-restore", &[("List.base", b"views: []")]);
        let rel = Path::new("List.base");
        app.open(rel.into(), false);
        let edit = |app: &mut App, name: &str| {
            app.bases.get_mut(rel).unwrap().0.edit(|h| { h.insert(Yaml::String(name.into()), Yaml::Boolean(true)); });
            app.base_outs(vec![bases::ui::Out::Save], Some(rel), &mut vec![]);
        };
        edit(&mut app, "recent");
        app.restore_snapshot(rel, "restored: true\nviews: []\n");
        app.outside_change(rel, &egui::Context::default());
        edit(&mut app, "next");
        assert!(app.core.vault.conflicts().is_empty() && !app.core.vault.dirty().contains_key(rel));
        let saved = yaml_rust2::YamlLoader::load_from_str(&fs::read_to_string(vault.0.join(rel)).unwrap()).unwrap();
        assert_eq!(saved[0]["restored"].as_bool(), Some(true));
        assert_eq!(saved[0]["next"].as_bool(), Some(true));
        assert!(saved[0]["recent"].is_badvalue());
    }
}

#[cfg(all(test, unix))]
mod native_stage_name_tests {
    use super::*;
    use crate::extras::review_tests::Vault;
    use notes_core::fs::stage_name;
    use notes_core::stage::put_field;
    use notes_core::test_hooks::{OWNER, STAGE_RECORD_TEXT};
    use std::os::unix::ffi::OsStrExt as _;

    fn abandon(mut stage: Stage) -> PathBuf {
        drop(stage.lock_mut().take());
        let dir = stage.dir().to_path_buf();
        std::mem::forget(stage);
        dir
    }

    #[test]
    fn an_interrupted_save_of_a_name_that_is_no_text_recovers_beside_that_very_file() {
        let (v, mut app) = Vault::open("native-stage", &[]);
        // two files whose names are the same text, and a third that has that text as its name
        let (raw, other, text) = (std::ffi::OsStr::from_bytes(b"note-\xff.md"), std::ffi::OsStr::from_bytes(b"note-\xfe.md"), "note-\u{FFFD}.md");
        if fs::write(v.0.join(raw), "one").is_err() {
            return; // a file system that takes only UTF-8 names
        }
        fs::write(v.0.join(other), "two").unwrap();
        fs::write(v.0.join(text), "three").unwrap();
        let dir = abandon(Stage::new(&v.0.join(raw), "draft").unwrap());
        let Claim::Ours(lock, false, name) = claim(&dir) else { panic!("no claim") };
        assert_eq!(name, raw);
        drop(lock);
        app.rescan();
        app.recover();
        assert!(!dir.exists(), "{:?}", app.error);
        assert_eq!(fs::read(v.0.join(raw)).unwrap(), b"one");
        assert_eq!(fs::read(v.0.join(other)).unwrap(), b"two");
        assert_eq!(fs::read(v.0.join(text)).unwrap(), b"three");
        assert_eq!(fs::read(v.0.join("note-\u{FFFD} (unsaved draft).md")).unwrap(), b"draft");
    }

    #[test]
    fn a_record_of_an_earlier_version_is_recovered_unless_its_name_is_unclear() {
        let (v, mut app) = Vault::open("legacy-stage", &[("Plan.md", b"old"), ("note-\u{FFFD}.md", b"kept")]);
        let legacy = |name: &str, draft: &str| {
            let dir = v.0.join(stage_name(name, 0));
            fs::create_dir(&dir).unwrap();
            let mut record = STAGE_RECORD_TEXT.to_vec();
            put_field(&mut record, b"save");
            put_field(&mut record, name.as_bytes());
            fs::write(dir.join(OWNER), record).unwrap();
            fs::write(dir.join("new"), draft).unwrap();
            dir
        };
        let (clear, unclear) = (legacy("Plan.md", "draft"), legacy("note-\u{FFFD}.md", "whose?"));
        assert!(matches!(claim(&unclear), Claim::Unsure));
        app.rescan();
        app.recover();
        assert!(!clear.exists());
        assert_eq!(fs::read(v.0.join("Plan (unsaved draft).md")).unwrap(), b"draft");
        // the unclear one: nothing moved, nothing made, and the user is told where it is
        assert_eq!(fs::read(unclear.join("new")).unwrap(), b"whose?");
        assert!(unclear.join(OWNER).exists());
        assert_eq!(fs::read(v.0.join("note-\u{FFFD}.md")).unwrap(), b"kept");
        assert!(!v.0.join("note-\u{FFFD} (unsaved draft).md").exists());
        assert!(app.error.as_ref().is_some_and(|(e, _)| e.contains(".note-\u{FFFD}.md.saving")), "{:?}", app.error);
    }

    #[test]
    fn unreadable_staged_text_and_target_stay_until_they_can_be_read() {
        use std::os::unix::fs::PermissionsExt as _;
        let (v, mut app) = Vault::open("unread-stage", &[("Plan.md", b"original")]);
        let at = v.0.join("Plan.md");
        let dir = abandon(Stage::new(&at, "unpublished draft").unwrap());
        let new = dir.join("new");
        let mode = |p: &Path, m| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
        let draft = v.0.join("Plan (unsaved draft).md");
        // neither can be read, then only the staged text, then only the file: never is the
        // staged text taken for what the file holds
        for (deny_new, deny_at) in [(true, true), (true, false), (false, true)] {
            mode(&new, if deny_new { 0 } else { 0o600 });
            mode(&at, if deny_at { 0 } else { 0o600 });
            if deny_new && fs::read(&new).is_ok() {
                return; // (run by a user no permission stops)
            }
            app.rescan();
            app.recover();
            assert!(new.exists() && dir.join(OWNER).exists() && !draft.exists(), "new={deny_new} at={deny_at}");
            assert!(app.error.as_ref().is_some_and(|(e, _)| e.contains(".Plan.md.saving")), "{:?}", app.error);
        }
        // readable again: the next time the vault is looked at the draft gets its place
        mode(&new, 0o600);
        mode(&at, 0o600);
        app.error = None;
        app.rescan();
        app.recover();
        assert_eq!(fs::read(&draft).unwrap(), b"unpublished draft");
        assert_eq!(fs::read(&at).unwrap(), b"original");
        assert!(!dir.exists() && app.error.is_none(), "{:?}", app.error);
    }

    #[test]
    fn a_merge_whose_files_cannot_be_read_is_neither_finished_nor_undone() {
        use crate::extras::review_tests::DENY_READ;
        let (v, mut app) = Vault::open("unread-merge", &[("Source.md", b"source"), ("Target.md", b"target"), ("Links.md", b"[[Source]]")]);
        // a merge that was cut short after its result arrived
        crate::extras::review_tests::AFTER_PUBLICATION.set(Some(Box::new(|| std::panic::resume_unwind(Box::new(())))));
        app.open("Source.md".into(), false);
        let cut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.merge_into("Target.md".into())));
        assert!(cut.is_err());
        let dir = v.0.join(".Target.md.saving");
        let before = |p: &Path| fs::read_dir(p).unwrap().count();
        let held = before(&dir);
        // (opening the vault is the first time it is looked at)
        DENY_READ.set(vec![dir.join("result")]);
        let mut app = App::new();
        app.open_vault(v.0.clone());
        *app.core.vault.watch_mut() = None;
        for unread in ["result", "base", "old"] {
            DENY_READ.set(vec![dir.join(unread)]);
            app.rescan();
            app.recover();
            assert_eq!(before(&dir), held, "{unread}");
            assert_eq!(fs::read(v.0.join("Links.md")).unwrap(), b"[[Source]]");
            assert!(app.error.as_ref().is_some_and(|(e, _)| e.contains(".Target.md.saving")), "{:?}", app.error);
        }
        DENY_READ.set(vec![]);
        app.error = None;
        app.rescan();
        app.recover();
        assert!(!dir.exists(), "{:?}", app.error);
        assert_eq!(fs::read(v.0.join("Target.md")).unwrap(), b"target\n\nsource");
        assert_eq!(fs::read(v.0.join("Links.md")).unwrap(), b"[[Target]]");
        assert!(!v.0.join("Source.md").exists() && v.0.join(".trash/Source.md").exists());
    }
}

/// Audit 12: what the watcher reports is brought in line with the disk, whatever it reports.
#[cfg(test)]
mod reconcile_tests {
    use super::*;
    use crate::extras::review_tests::Vault;
    use std::sync::atomic::Ordering;

    fn changed(app: &mut App, rel: &str) {
        if app.outside_change(Path::new(rel), &egui::Context::default()) {
            app.rescan();
        }
    }

    #[test]
    fn a_changed_attachment_is_listed_by_bases_with_its_new_size() {
        let (v, mut app) = Vault::open("attachment-row", &[("asset.png", b"1"), ("Board.canvas", b"{}"), ("Note.md", b"n")]);
        let size = |app: &mut App, rel: &str| app.core.vault.base_index().rows.iter().find(|r| r.rel == Path::new(rel)).unwrap().size;
        for rel in ["asset.png", "Board.canvas"] {
            assert!(size(&mut app, rel) <= 2.0);
            fs::write(v.0.join(rel), b"{\n\n\n}").unwrap();
            changed(&mut app, rel);
            assert_eq!(size(&mut app, rel), 5.0, "{rel}");
        }
        // a note whose text is the same and whose time is not
        let mtime = |app: &mut App| app.core.vault.base_index().rows.iter().find(|r| r.rel == Path::new("Note.md")).unwrap().mtime;
        let before = mtime(&mut app);
        let later = SystemTime::now() + Duration::from_secs(3600);
        fs::File::options().write(true).open(v.0.join("Note.md")).unwrap().set_modified(later).unwrap();
        changed(&mut app, "Note.md");
        assert_ne!(mtime(&mut app), before);
    }

    #[test]
    fn a_file_replaced_by_a_folder_and_a_folder_replaced_by_a_file_are_read_anew() {
        let (v, mut app) = Vault::open("type-replaced", &[("T.md", b"note"), ("pic.png", b"png")]);
        fs::create_dir(v.0.join("Dir.md")).unwrap();
        fs::write(v.0.join("Dir.md/Inner.md"), "inner").unwrap();
        app.rescan();
        app.open("T.md".into(), false);
        for file in ["T.md", "pic.png"] {
            fs::remove_file(v.0.join(file)).unwrap();
            fs::create_dir(v.0.join(file)).unwrap();
            changed(&mut app, file);
            assert!(app.core.vault.note(Path::new(file)).is_none() && !app.core.vault.files.contains(&file.into()), "{file}");
            assert!(app.core.vault.folders.contains(&file.into()), "{file}");
        }
        assert_eq!(app.current(), None); // a folder is no note to show
        fs::remove_dir_all(v.0.join("Dir.md")).unwrap();
        fs::write(v.0.join("Dir.md"), "now a note").unwrap();
        changed(&mut app, "Dir.md");
        assert_eq!(app.core.vault.note(Path::new("Dir.md")).unwrap().text, "now a note");
        assert!(!app.core.vault.folders.contains(&"Dir.md".into()) && app.core.vault.note(Path::new("Dir.md/Inner.md")).is_none());
    }

    #[test]
    fn a_lapse_in_the_reports_reads_the_vault_again() {
        let (v, mut app) = Vault::open("lapse", &[("A.md", b"a"), ("Gone.md", b"gone")]);
        let ctx = egui::Context::default();
        let size = |app: &mut App| app.core.vault.base_index().rows.iter().find(|r| r.rel == Path::new("pic.png")).map(|r| r.size);
        // by the flag (an error, a report without a path), and by a report of the vault folder itself
        for (round, by_root) in [false, true].into_iter().enumerate() {
            *app.core.vault.watch_mut() = Some(Watch::new(&v.0, sys::wake).expect("the system watches a folder"));
            assert_eq!(size(&mut app), (round > 0).then_some(1.0));
            fs::write(v.0.join("A.md"), format!("changed {round}")).unwrap();
            fs::write(v.0.join("pic.png"), "p".repeat(round + 1)).unwrap();
            let _ = fs::remove_file(v.0.join("Gone.md"));
            let w = app.core.vault.watch_mut().as_mut().unwrap();
            w.queue().lock().unwrap().clear(); // none of the single reports arrives
            w.pending_mut().clear();
            if by_root {
                w.queue().lock().unwrap().push(v.0.clone());
            } else {
                w.rescan().store(true, Ordering::SeqCst);
            }
            app.take_fs_events(&ctx);
            assert_eq!(app.core.vault.note(Path::new("A.md")).unwrap().text, format!("changed {round}"));
            assert!(app.core.vault.note(Path::new("Gone.md")).is_none());
            assert_eq!(size(&mut app), Some(round as f64 + 1.0));
            assert!(!app.core.vault.watch().as_ref().unwrap().rescan().load(Ordering::SeqCst));
        }
    }
}

/// What is no regular file is never read; a lapse in the reports trusts no remembered file;
/// a vault that cannot be watched says so.
#[cfg(test)]
mod special_files_and_lapses {
    use super::*;
    use crate::extras::review_tests::{DENY_WATCH, Vault};
    use std::sync::atomic::Ordering;

    /// `work` on a thread of its own: a read that waits for a pipe fails the test, and does
    /// not hold it for ever.
    #[cfg(unix)]
    fn within_seconds(work: impl FnOnce() + Send + 'static) {
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            work();
            let _ = done.send(());
        });
        wait.recv_timeout(Duration::from_secs(20)).expect("it failed (see above), or it waits for a pipe that no one writes to");
    }

    #[cfg(unix)]
    fn pipe(at: &Path) {
        // (run under the gate of the claims: `notes_core::test_hooks::FORKS`)
        assert!(notes_core::test_hooks::output(std::process::Command::new("mkfifo").arg(at)).unwrap().status.success());
        assert!(std::os::unix::fs::FileTypeExt::is_fifo(&fs::metadata(at).unwrap().file_type()));
    }

    /// The reports for `rels` arrive and settle, as from the watcher thread.
    // (the tests that use it are Unix ones)
    #[cfg_attr(not(unix), allow(dead_code))]
    fn reported(app: &mut App, rels: &[&str]) {
        let ctx = egui::Context::default();
        let root = app.core.vault.root.clone().unwrap();
        app.core.vault.watch().as_ref().unwrap().queue().lock().unwrap().extend(rels.iter().map(|r| root.join(r)));
        app.take_fs_events(&ctx);
        app.core.vault.watch_mut().as_mut().unwrap().pending_mut().values_mut().for_each(|at| *at -= SETTLE);
        app.take_fs_events(&ctx);
    }

    /// Put `text` into the file with the time `at`, as a sync tool that keeps times does.
    fn replace(file: &Path, text: &str, at: SystemTime) {
        fs::write(file, text).unwrap();
        fs::File::options().write(true).open(file).unwrap().set_modified(at).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_vault_with_pipes_and_devices_opens_and_lists_none_of_them() {
        within_seconds(|| {
            use std::os::unix::fs::{PermissionsExt as _, symlink};
            let all = Vault(std::env::temp_dir().join(format!("nv-special-scan-{}", std::process::id())));
            let (v, out) = (all.0.join("vault"), all.0.join("outside"));
            fs::create_dir_all(out.join("Folder")).unwrap();
            fs::create_dir_all(v.join("Sub")).unwrap();
            // what is no file to read: by its own name, in a folder, and at the end of a link
            pipe(&v.join("events.md"));
            pipe(&v.join("Sub/queue.md"));
            pipe(&v.join("pipe.png"));
            pipe(&out.join("fifo"));
            symlink(out.join("fifo"), v.join("linked pipe.md")).unwrap();
            symlink("/dev/zero", v.join("zero.md")).unwrap();
            symlink("/dev/null", v.join("null.canvas")).unwrap();
            // and what stays as it was: files, links to a file and to a folder, a link that
            // leads nowhere, and notes that cannot be read
            fs::write(v.join("A.md"), "a [[linked]]").unwrap();
            fs::write(v.join("pic.png"), "png").unwrap();
            fs::write(out.join("target.md"), "behind a link").unwrap();
            fs::write(out.join("target.png"), "png").unwrap();
            fs::write(out.join("Folder/Inner.md"), "inner").unwrap();
            symlink(out.join("target.md"), v.join("linked.md")).unwrap();
            symlink(out.join("target.png"), v.join("linked.png")).unwrap();
            symlink(out.join("Folder"), v.join("Linked folder")).unwrap();
            symlink(out.join("nothing"), v.join("dangling.md")).unwrap();
            fs::write(v.join("bytes.md"), [0xff, 0xfe, b'x']).unwrap();
            fs::write(v.join("closed.md"), "secret").unwrap();
            fs::set_permissions(v.join("closed.md"), fs::Permissions::from_mode(0o000)).unwrap();
            let closed = fs::read(v.join("closed.md")).is_err(); // (not for root)

            let mut app = App::new();
            assert!(app.open_vault(v.clone()));
            let notes: Vec<String> = app.core.vault.notes().iter().map(|n| rel_str(&n.rel)).collect();
            assert_eq!(notes, ["A.md", "bytes.md", "closed.md", "dangling.md", "Linked folder/Inner.md", "linked.md"]);
            assert_eq!(app.core.vault.files, [PathBuf::from("linked.png"), "pic.png".into()]);
            assert_eq!(app.core.vault.folders, [PathBuf::from("Linked folder"), "Sub".into()]);
            assert_eq!(app.core.vault.note(Path::new("linked.md")).unwrap().text, "behind a link");
            assert_eq!(app.core.vault.note(Path::new("Linked folder/Inner.md")).unwrap().text, "inner");
            let mut unreadable = app.core.vault.unreadable().to_vec();
            unreadable.sort();
            let expected: Vec<PathBuf> = ["bytes.md", "closed.md", "dangling.md"].iter().filter(|n| closed || **n != "closed.md").map(PathBuf::from).collect();
            assert_eq!(unreadable, expected);
            assert_eq!(app.shown_error(), None);
            // read again, by the menu and after a lapse of the watcher: the same
            app.menu_command("reload", &egui::Context::default(), &mut vec![]);
            app.core.vault.watch().as_ref().unwrap().rescan().store(true, Ordering::SeqCst);
            app.take_fs_events(&egui::Context::default());
            assert_eq!(app.core.vault.notes().iter().map(|n| rel_str(&n.rel)).collect::<Vec<_>>(), notes);
            // a note behind a link is written through the link, as before
            app.set_text(Path::new("linked.md"), "edited".into());
            app.flush();
            assert_eq!(fs::read_to_string(out.join("target.md")).unwrap(), "edited");
            assert!(fs::symlink_metadata(v.join("linked.md")).unwrap().is_symlink() && app.core.vault.dirty().is_empty());
            fs::set_permissions(v.join("closed.md"), fs::Permissions::from_mode(0o600)).unwrap();
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_note_replaced_by_a_pipe_keeps_its_edit_and_is_never_read_or_written() {
        within_seconds(|| {
            let (v, mut app) = Vault::open("special-swap", &[("A.md", b"a"), ("B.md", b"b"), ("C.canvas", b"{}")]);
            let (a, b, c) = (Path::new("A.md"), Path::new("B.md"), Path::new("C.canvas"));
            *app.core.vault.watch_mut() = Some(Watch::new(&v.0, sys::wake).expect("the system watches a folder"));
            app.open(a.into(), false);
            app.open(b.into(), true);
            app.open(c.into(), true);
            app.set_text(a, "typed".into()); // not saved yet
            let is_pipe = |name: &Path| std::os::unix::fs::FileTypeExt::is_fifo(&fs::metadata(v.0.join(name)).unwrap().file_type());
            for name in [a, b, c] {
                fs::remove_file(v.0.join(name)).unwrap();
                pipe(&v.0.join(name));
            }
            // the reports of the three files; then a lapse; then the menu: each reads the vault
            reported(&mut app, &["A.md", "B.md", "C.canvas"]);
            for round in 0..3 {
                // the edit is held, with its tab, and the user is told why it is not saved
                assert_eq!(app.core.vault.note(a).unwrap().text, "typed", "{round}");
                assert!(app.core.vault.dirty().contains_key(a) && is_pipe(a) && app.core.ws.tabs.iter().any(|t| t.tab == Tab::Note(a.into())));
                assert!(app.error.take().is_some_and(|(msg, at)| msg.contains("it is not a regular file") && at.as_deref() == Some(a)));
                // the clean note and the canvas are no files of the vault any more
                assert!(app.core.vault.note(b).is_none() && app.core.vault.files.is_empty() && is_pipe(b) && is_pipe(c));
                assert!(!app.core.ws.tabs.iter().any(|t| matches!(&t.tab, Tab::Note(p) | Tab::Canvas(p) if p == b || p == c)));
                assert!(!app.canvases.contains_key(c) && !app.core.vault.known().contains_key(c));
                if round == 0 {
                    app.core.vault.watch().as_ref().unwrap().rescan().store(true, Ordering::SeqCst);
                    app.take_fs_events(&egui::Context::default());
                } else {
                    app.menu_command("reload", &egui::Context::default(), &mut vec![]);
                }
            }
            app.error = None;
            // a save, and either answer to a conflict that was open: the pipe is not opened
            app.flush();
            assert!(app.core.vault.dirty().contains_key(a) && app.error.take().is_some());
            app.add_conflict(a);
            app.answer_conflict(a, true); // Reload: nothing to take
            assert!(app.error.take().is_some() && app.core.vault.conflicts() == [a] && app.core.vault.note(a).unwrap().text == "typed");
            app.answer_conflict(a, false); // Overwrite: not over a pipe
            assert!(app.error.take().is_some() && app.core.vault.dirty().contains_key(a) && is_pipe(a));
            assert_eq!(app.core.vault.note(a).unwrap().text, "typed");
            // once the pipe is gone the edit is saved; had the app been left, it was a draft
            fs::remove_file(v.0.join(a)).unwrap();
            app.flush();
            assert_eq!(fs::read_to_string(v.0.join(a)).unwrap(), "typed");
            assert!(app.core.vault.dirty().is_empty() && app.error.is_none());
            app.set_text(a, "typed more".into());
            fs::remove_file(v.0.join(a)).unwrap();
            pipe(&v.0.join(a));
            assert!(app.stash_draft());
            assert_eq!(fs::read_to_string(v.0.join("A (unsaved draft).md")).unwrap(), "typed more");
            assert!(is_pipe(a));
        });
    }

    /// The watcher lost reports (an error, a request to look again, a report of the vault
    /// folder itself) while a note was replaced by a text as long, with the time it had.
    #[test]
    fn a_lapse_reads_a_note_again_whose_file_kept_its_time_and_length() {
        use notify::event::{Event, EventKind, Flag};
        let (v, mut app) = Vault::open("lapse-stamp", &[("B.md", b"b"), ("C.md", b"c")]);
        let (a, ctx) = (Path::new("A.md"), egui::Context::default());
        let at = SystemTime::now() - Duration::from_secs(3600);
        replace(&v.0.join(a), "see [[B]] #one", at);
        app.rescan();
        assert_eq!(app.core.vault.note(a).unwrap().stamp, Some((at, 14)), "the note is remembered by time and length");
        let linked = |app: &App, to: &str| app.core.vault.backlinks(Path::new(to)).iter().any(|n| n.rel == a);
        assert!(linked(&app, "B.md") && !linked(&app, "C.md"));
        *app.core.vault.watch_mut() = Some(Watch::new(&v.0, sys::wake).expect("the system watches a folder"));
        let lapses: [&dyn Fn() -> notify::Result<Event>; 3] = [
            &|| Err(notify::Error::generic("the queue ran over")),
            &|| Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)),
            &|| Ok(Event::new(EventKind::Any).add_path(v.0.clone())),
        ];
        for (round, lapse) in lapses.into_iter().enumerate() {
            let (to, other, tag) = if round % 2 == 0 { ("C.md", "B.md", "#two") } else { ("B.md", "C.md", "#one") };
            let text = format!("see [[{}]] {tag}", &to[..1]);
            replace(&v.0.join(a), &text, at);
            assert_eq!(fs::metadata(v.0.join(a)).map(|m| (m.modified().unwrap(), m.len())).unwrap(), (at, 14));
            // (this is what a scan that trusts its memory makes of it)
            app.rescan();
            assert_ne!(app.core.vault.note(a).unwrap().text, text, "{round}");
            let w = app.core.vault.watch_mut().as_mut().unwrap();
            w.queue().lock().unwrap().clear(); // none of the single reports arrived
            w.pending_mut().clear();
            w.report(lapse());
            app.take_fs_events(&ctx);
            let n = app.core.vault.note(a).unwrap();
            assert_eq!((n.text.as_str(), n.links.as_slice(), n.tags.as_slice()), (text.as_str(), &[to[..1].to_string()][..], &[tag.to_string()][..]), "{round}");
            assert!(linked(&app, to) && !linked(&app, other), "{round}");
            assert!(app.core.vault.search_hits(&tag[1..]).len() == 1 && app.core.vault.conflicts().is_empty() && app.core.vault.dirty().is_empty(), "{round}");
        }
    }

    /// The same replacement under an edit that is not saved, and right after a save: the
    /// lapse takes neither version away. The user is asked.
    #[test]
    fn a_lapse_over_an_edit_is_a_conflict() {
        for saved in [false, true] {
            let (v, mut app) = Vault::open(if saved { "lapse-saved" } else { "lapse-edit" }, &[("B.md", b"b")]);
            let (a, ctx) = (Path::new("A.md"), egui::Context::default());
            let at = SystemTime::now() - Duration::from_secs(3600);
            replace(&v.0.join(a), "first", at);
            app.rescan();
            app.set_text(a, "mine!".into());
            if saved {
                app.flush();
                assert!(app.core.vault.dirty().is_empty());
            } else {
                assert!(app.core.vault.note(a).unwrap().stamp.is_some());
            }
            let at = fs::metadata(v.0.join(a)).unwrap().modified().unwrap();
            replace(&v.0.join(a), "other", at);
            *app.core.vault.watch_mut() = Some(Watch::new(&v.0, sys::wake).expect("the system watches a folder"));
            let w = app.core.vault.watch_mut().as_mut().unwrap();
            w.queue().lock().unwrap().clear();
            w.rescan().store(true, Ordering::SeqCst);
            if saved {
                // Watcher registration can outlast the just-saved interval on a busy machine.
                app.core.vault.written_mut().get_mut(a).unwrap().1 = Instant::now();
            }
            app.take_fs_events(&ctx);
            assert_eq!(app.core.vault.conflicts(), [a], "{saved}");
            assert_eq!(app.core.vault.note(a).unwrap().text, "mine!", "{saved}");
            assert_eq!(fs::read_to_string(v.0.join(a)).unwrap(), "other", "{saved}");
            // and it stays so over the next lapse, until there is an answer
            app.core.vault.watch().as_ref().unwrap().rescan().store(true, Ordering::SeqCst);
            app.take_fs_events(&ctx);
            assert_eq!((app.core.vault.note(a).unwrap().text.as_str(), fs::read_to_string(v.0.join(a)).unwrap().as_str()), ("mine!", "other"));
            app.answer_conflict(a, true);
            assert_eq!(app.core.vault.note(a).unwrap().text, "other");
            assert!(app.core.vault.dirty().is_empty() && app.core.vault.conflicts().is_empty());
        }
    }

    #[test]
    fn a_vault_that_cannot_be_watched_is_open_and_says_why() {
        // the reason is the system's own
        let missing = std::env::temp_dir().join(format!("nv-no-such-folder-{}", std::process::id()));
        assert!(Watch::new(&missing, sys::wake).is_err_and(|e| !e.to_string().is_empty()));

        let (v, mut app) = Vault::open("unwatched", &[("A.md", b"a")]);
        let other = Vault(v.0.with_extension("other"));
        fs::create_dir(&other.0).unwrap();
        fs::write(other.0.join("O.md"), "o").unwrap();
        let (a, ctx) = (Path::new("A.md"), egui::Context::default());
        let told = |app: &App| app.shown_error().is_some_and(|msg| msg.contains("could not be watched (no watches left)") && msg.contains("View > Force Reload"));
        DENY_WATCH.set(true);
        // at the start and on a switch (both `switch_vault`), and on opening a vault
        for dir in [&other.0, &v.0, &other.0] {
            assert!(app.switch_vault(dir.clone()));
            assert!(app.core.vault.watch().is_none() && told(&app) && !app.core.vault.notes().is_empty());
        }
        assert!(app.open_vault(v.0.clone()));
        assert!(app.core.vault.watch().is_none() && told(&app));
        // the vault works: a note is edited and saved
        app.set_text(a, "typed".into());
        app.flush();
        assert_eq!(fs::read_to_string(v.0.join(a)).unwrap(), "typed");
        assert!(app.core.vault.dirty().is_empty() && told(&app));
        // another failure is shown first, and the notice after it, until it has been seen
        app.error = Some(("something else".into(), None));
        assert_eq!(app.shown_error().as_deref(), Some("something else"));
        app.dismiss_error();
        assert!(told(&app));
        app.dismiss_error();
        assert_eq!(app.shown_error(), None);
        // nothing arrives of an outside change, and nothing waits for it
        fs::write(v.0.join(a), "outside").unwrap();
        fs::write(v.0.join("New.md"), "new").unwrap();
        app.take_fs_events(&ctx);
        assert_eq!(app.core.vault.note(a).unwrap().text, "typed");
        // Force Reload reads it, and says again that the vault is still not watched
        app.core.vault.written_mut().clear(); // (the save above was a while ago)
        app.menu_command("reload", &ctx, &mut vec![]);
        assert_eq!(app.core.vault.note(a).unwrap().text, "outside");
        assert!(app.core.vault.note(Path::new("New.md")).is_some() && app.core.vault.watch().is_none() && told(&app));
        // once the system allows it, Force Reload watches the vault, and the notice goes
        DENY_WATCH.set(false);
        app.menu_command("reload", &ctx, &mut vec![]);
        assert!(app.core.vault.watch().is_some() && app.shown_error().is_none());
        // a notice that was not looked at does not follow into a vault that is watched
        DENY_WATCH.set(true);
        assert!(app.switch_vault(other.0.clone()) && told(&app));
        DENY_WATCH.set(false);
        assert!(app.switch_vault(v.0.clone()));
        assert!(app.core.vault.watch().is_some() && app.shown_error().is_none());
    }
}
