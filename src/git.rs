//! Git in the window: the panel of the right sidebar (`RightView::Git`) that says where the
//! repository of the vault stands and lists its changed files. What it shows is the plain
//! data the core holds of the repository (`notes_core::git::State`), read on a thread of its
//! own by `notes_git`; nothing here asks git anything. And the panel of the commits that
//! changed the file shown (`RightView::History`), which asks the core to have that history
//! read (`Command::GitLog`) and shows it as far as it is.
use super::*;
use notes_core::git::{Commit, FileChange, Kind, Row, State, Tone};

/// How high a row of the list of changed files is.
const ROW: f32 = 24.0;

/// What a click on a changed file of the panel does. `new_tab`: asked for with the click.
/// (G7 shows the file's diff here; until then the file is opened, and one that is gone has
/// nothing to open.)
fn open_change(change: &FileChange, new_tab: bool) -> Option<Act> {
    (change.kind != Kind::Deleted).then(|| Act::Open(change.rel.clone(), new_tab))
}

/// How high a commit of a file's history is: its first line, and under it when and by whom.
const COMMIT_ROW: f32 = 40.0;

/// What a click on a commit of a file's history does. (G7 shows what the commit changed in
/// the file here; until then there is nothing to open.)
fn open_commit(_rel: &Path, _commit: &Commit) -> Option<Act> {
    None
}

/// What a click on the changes of the file that are not committed does. (G7 shows them
/// here, against the last commit.)
fn open_uncommitted(_rel: &Path) -> Option<Act> {
    None
}

/// What git says of the repository where there is nothing else to show of it (`State::summary`).
fn summary(ui: &mut egui::Ui, state: &State, p: &Pal) {
    for (tone, text) in state.summary() {
        ui.label(match tone {
            Tone::Title => bold(RichText::new(text)),
            Tone::Muted => RichText::new(text).color(p.muted),
            Tone::Warn => RichText::new(text).color(p.conflict),
        });
    }
}

impl App {
    /// The history panel: the commits that changed the file the active tab shows, the
    /// newest first, with its changes that are not committed above them.
    pub(crate) fn history_view(&self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>) {
        let tr = crate::i18n::tr;
        let state = self.core.git.as_ref().map_or(&State::Unknown, |git| git.state());
        let Some(repo) = state.repo() else { return summary(ui, state, p) };
        let Some(rel) = self.current() else {
            ui.label(RichText::new(tr("No file is shown.")).color(p.muted));
            return;
        };
        // (read for this file from now on, and again once the repository has a new commit)
        if self.core.git_log_due(&rel) {
            acts.push(Act::Cmd(Command::GitLog(rel.clone())));
        }
        ui.label(bold(RichText::new(rel.file_name().unwrap_or_default().to_string_lossy())));
        ui.add_space(6.0);
        if let Some(kind) = repo.changes.kind(&rel) {
            let r = ui.add(egui::Label::new(RichText::new(format!("{}  {}", kind.letter(), tr("Uncommitted changes"))).color(p.git(kind))).sense(Sense::click()));
            if r.clicked()
                && let Some(act) = open_uncommitted(&rel)
            {
                acts.push(act);
            }
            ui.add_space(4.0);
        }
        let Some(log) = self.core.git_log().filter(|log| log.rel == rel) else {
            ui.label(RichText::new(tr("Reading the history…")).color(p.muted));
            return;
        };
        if let Some(notes_core::git::Problem::Other(why)) = &log.problem {
            ui.label(RichText::new(why).color(p.conflict));
        }
        if log.commits.is_empty() && !log.reading && log.problem.is_none() {
            ui.label(RichText::new(tr("This file is not committed yet.")).color(p.muted));
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        // (a row after the commits for what follows them: more to read, or being read)
        let rows = log.commits.len() + usize::from(log.more || log.reading);
        egui::ScrollArea::vertical().id_salt("history").auto_shrink(false).show_rows(ui, COMMIT_ROW, rows, |ui, rows| {
            for k in rows {
                match log.commits.get(k) {
                    Some(commit) => {
                        if commit_row(ui, commit, p).clicked()
                            && let Some(act) = open_commit(&rel, commit)
                        {
                            acts.push(act);
                        }
                    }
                    None => {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), COMMIT_ROW), Sense::hover());
                        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(Vec2::new(2.0, 8.0))));
                        if log.reading {
                            ui.label(RichText::new(tr("Reading the history…")).color(p.muted));
                        } else if ui.button(tr("Show more")).clicked() {
                            acts.push(Act::Cmd(Command::GitLogMore));
                        }
                    }
                }
            }
        });
    }

    /// The git panel: the branch and how it stands, then the changed files by their groups.
    pub(crate) fn git_view(&self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>) {
        let state = self.core.git.as_ref().map_or(&State::Unknown, |git| git.state());
        summary(ui, state, p);
        // (G8: "Initialise repository" goes here, for a vault that is in none)
        let Some(repo) = state.repo() else { return };
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        // only the rows in sight are laid out: the list may be a long one
        egui::ScrollArea::vertical().id_salt("git").auto_shrink(false).show_rows(ui, ROW, repo.changes.rows(), |ui, rows| {
            for row in rows.filter_map(|k| repo.changes.row(k)) {
                match row {
                    Row::Group { title, count } => group_row(ui, crate::i18n::tr(title), count, p),
                    Row::File { change, .. } => {
                        let r = change_row(ui, change, p);
                        if r.clicked()
                            && let Some(act) = open_change(change, ui.input(|i| i.modifiers.command))
                        {
                            acts.push(act);
                        }
                    }
                }
            }
        });
    }
}

/// The title of a group of changed files, with how many it has.
fn group_row(ui: &mut egui::Ui, title: &str, count: usize, p: &Pal) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
    let painter = ui.painter().with_clip_rect(r);
    let title = painter.text(Pos2::new(r.left() + 2.0, r.center().y), Align2::LEFT_CENTER, title, FontId::proportional(12.5), p.muted);
    painter.text(Pos2::new(title.right() + 8.0, r.center().y), Align2::LEFT_CENTER, count.to_string(), FontId::proportional(12.5), p.faint);
}

/// A changed file: the letter of its change and its name in the colour of the change
/// (`Pal::git`), and the folder it is in after them, muted.
fn change_row(ui: &mut egui::Ui, change: &FileChange, p: &Pal) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, p.hover.gamma_multiply(0.6));
    }
    let painter = ui.painter().with_clip_rect(r);
    let colour = p.git(change.kind);
    painter.text(Pos2::new(r.left() + 10.0, r.center().y), Align2::CENTER_CENTER, change.kind.letter(), FontId::monospace(13.0), colour);
    let name = change.rel.file_name().unwrap_or_default().to_string_lossy();
    let name = painter.text(Pos2::new(r.left() + 24.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(14.0), colour);
    if let Some(folder) = change.rel.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        painter.text(Pos2::new(name.right() + 8.0, r.center().y), Align2::LEFT_CENTER, notes_core::paths::rel_str(folder), FontId::proportional(12.0), p.faint);
    }
    resp
}

/// A commit of a file's history: the first line of its message, and under it when it was
/// made, by whom, and its short name.
fn commit_row(ui: &mut egui::Ui, commit: &Commit, p: &Pal) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), COMMIT_ROW), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, p.hover.gamma_multiply(0.6));
    }
    let painter = ui.painter().with_clip_rect(r);
    painter.text(Pos2::new(r.left() + 6.0, r.top() + 12.0), Align2::LEFT_CENTER, &commit.summary, FontId::proportional(14.0), p.text);
    let when = painter.text(Pos2::new(r.left() + 6.0, r.top() + 29.0), Align2::LEFT_CENTER, commit.date(), FontId::proportional(12.0), p.muted);
    let who = painter.text(Pos2::new(when.right() + 8.0, r.top() + 29.0), Align2::LEFT_CENTER, &commit.author, FontId::proportional(12.0), p.muted);
    painter.text(Pos2::new(who.right() + 8.0, r.top() + 29.0), Align2::LEFT_CENTER, &commit.short, FontId::monospace(11.5), p.faint);
    resp
}
