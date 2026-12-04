//! Git in the window: the panel of the right sidebar (`RightView::Git`) that says where the
//! repository of the vault stands and lists its changed files. What it shows is the plain
//! data the core holds of the repository (`notes_core::git::State`), read on a thread of its
//! own by `notes_git`; nothing here asks git anything.
use super::*;
use notes_core::git::{FileChange, Kind, Row, State, Tone};

/// How high a row of the list of changed files is.
const ROW: f32 = 24.0;

/// What a click on a changed file of the panel does. `new_tab`: asked for with the click.
/// (G7 shows the file's diff here; until then the file is opened, and one that is gone has
/// nothing to open.)
fn open_change(change: &FileChange, new_tab: bool) -> Option<Act> {
    (change.kind != Kind::Deleted).then(|| Act::Open(change.rel.clone(), new_tab))
}

impl App {
    /// The git panel: the branch and how it stands, then the changed files by their groups.
    pub(crate) fn git_view(&self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>) {
        let state = self.core.git.as_ref().map_or(&State::Unknown, |git| git.state());
        for (tone, text) in state.summary() {
            ui.label(match tone {
                Tone::Title => bold(RichText::new(text)),
                Tone::Muted => RichText::new(text).color(p.muted),
                Tone::Warn => RichText::new(text).color(p.conflict),
            });
        }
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
