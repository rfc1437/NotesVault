//! Git in the window: the panel of the right sidebar (`RightView::Git`) that says where the
//! repository of the vault stands and lists its changed files. What it shows is the plain
//! data the core holds of the repository (`notes_core::git::State`), read on a thread of its
//! own by `notes_git`; nothing here asks git anything. And the panel of the commits that
//! changed the file shown (`RightView::History`), which asks the core to have that history
//! read (`Command::GitLog`) and shows it as far as it is.
use super::*;
use notes_core::git::{
    Commit, DiffPair, DiffRow, FileChange, FileDiff, IncomingFile, Row, Side, State, Tone,
};

/// What the git panel holds beside what git tells it: what is typed into it, and the forms
/// that are open. It stays whatever is read of the repository and whatever the sidebar shows.
#[derive(Default)]
pub(crate) struct GitUi {
    /// the message of the next commit
    pub(crate) message: String,
    /// the message the commit that is being made was asked with: the field is emptied for
    /// it only where it still holds that (what was typed since is for the next commit)
    submitted: Option<String>,
    /// the last outcome of git's that was taken in (`Host::outcome`), by its number
    seen: u64,
    /// what the last one came to, where that went well
    pub(crate) note: Option<String>,
    /// the name and address that are asked for, while a commit waits for them
    pub(crate) who: Option<(String, String)>,
    /// the address of the remote, while it is typed
    pub(crate) remote: Option<String>,
    /// the field that was asked for takes the keys with the next frame
    focus: bool,
    /// the user is asked whether the merge is to be given up (`App::abort_merge_ui`)
    pub(crate) abort: bool,
    /// the user is asked to sign in at a remote (`App::sign_in_ui`)
    pub(crate) sign_in: Option<SignIn>,
    /// a remote asked who is there while the user was at something else (another dialog,
    /// the palette): they are asked to sign in once that is over — (the host, whether a
    /// kept sign-in was refused)
    pub(crate) sign_in_due: Option<(String, bool)>,
    /// git could not do something, which a dialog says (`App::problem_ui`): what was being
    /// done, and why not
    pub(crate) problem: Option<(String, String)>,
    /// the same, come while another dialog was open: shown once that is over
    pub(crate) problem_due: Option<(String, String)>,
    /// the merge the question whether to give one up is about (`abort`): where the
    /// repository stood when the question was first put
    pub(crate) abort_of: Option<notes_core::git::Standing>,
    /// a merge stopped at conflicts, which a dialog says (`App::conflicts_ui`): the merge
    /// it is shown for (`Conflicts::merge`) — and for no other
    pub(crate) conflicts: Option<String>,
    /// the same, not shown yet: the repository was not read with that merge (`_due`), or
    /// another dialog is open (`_for`: the merge it waits to be shown for)
    pub(crate) conflicts_due: bool,
    pub(crate) conflicts_for: Option<String>,
    /// the message the agent suggested and that was put into the field (`message` is that
    /// still, where the user changed nothing of it)
    pub(crate) suggested: Option<String>,
    /// the last suggestion that was taken in (`Suggestion::text`), by its number
    suggestion: u64,
    /// which vault's message field this is, counted: another vault has another field, with
    /// nothing of what was typed into the last one to undo back to
    field: u64,
    /// how often the sign-in dialog was opened: each time its fields are new ones, with
    /// nothing of what was typed into the last (egui keeps a field's undo steps by its name)
    opened: u64,
    /// a repository is asked to be cloned (`App::clone_ui`): what is typed for that
    pub(crate) clone: Option<CloneForm>,
    /// what waits to be pulled was announced (`Effect::GitIncoming`): said in a notice once
    /// no dialog is open (`App::incoming_ui`)
    pub(crate) incoming_due: bool,
    /// that notice is shown
    pub(crate) incoming: bool,
}

/// What the sync chip of the vault bar says (`App::chip`), where it says something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Chip {
    /// commits wait to be pulled: how many, and whether a file they change is changed here too
    Behind(usize, bool),
    /// a check of the remote runs
    Checking,
    /// the last check failed: why, and when one last went well
    Failed(String),
}

/// What is typed to clone a repository: its address, the name of the folder it goes into
/// (empty: the one the address ends in) and the folder that one is made in.
#[derive(Default)]
pub(crate) struct CloneForm {
    pub(crate) url: String,
    pub(crate) name: String,
    pub(crate) parent: Option<PathBuf>,
    focus: bool,
    /// the clone was asked for with what the form holds now: what became of it is the
    /// form's to show (not what became of one asked for with something else)
    asked: bool,
}

/// What is typed to sign in at a git remote.
#[derive(Default)]
pub(crate) struct SignIn {
    /// the host that asks, as the sign-in is kept for it
    pub(crate) host: String,
    pub(crate) user: String,
    /// the password or token, as typed: let go of once it is sent on or the dialog is left
    pub(crate) secret: String,
    /// a sign-in that is kept for the host was not taken
    pub(crate) rejected: bool,
    focus: bool,
    /// which opening of the dialog this is (`GitUi::opened`)
    opening: u64,
}

impl GitUi {
    /// Another vault is open: the message that was typed or suggested was for the last
    /// one's repository, and is nobody's here. The field is a new one, empty.
    pub(crate) fn another_vault(&mut self) {
        (self.message, self.submitted, self.suggested, self.note) =
            (String::new(), None, None, None);
        self.field += 1;
        (
            self.sign_in,
            self.sign_in_due,
            self.abort,
            self.who,
            self.remote,
        ) = (None, None, false, None, None);
        (
            self.problem,
            self.problem_due,
            self.conflicts,
            self.conflicts_due,
            self.conflicts_for,
        ) = (None, None, None, false, None);
        self.clone = None;
        // (what waits is the last vault's: the next one's own check says what waits there)
        (self.incoming, self.incoming_due) = (false, false);
    }

    /// The form a repository is cloned with is opened: it goes where a new vault does.
    pub(crate) fn ask_clone(&mut self) {
        let parent = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Documents"));
        self.clone = Some(CloneForm {
            parent,
            focus: true,
            ..CloneForm::default()
        });
    }

    /// The sign-in dialog is opened for `host`, with fields nobody typed into.
    pub(crate) fn ask_sign_in(&mut self, host: String, rejected: bool) {
        self.opened += 1;
        self.sign_in = Some(SignIn {
            host,
            rejected,
            focus: true,
            opening: self.opened,
            ..SignIn::default()
        });
    }

    /// The panel is asked for from the palette: its message field, or (`remote`) the field
    /// of the remote's address, is typed into.
    pub(crate) fn ask(&mut self, remote: bool) {
        self.focus = true;
        if remote {
            self.remote.get_or_insert_default();
        }
    }

    /// What became of the thing number `n` that changed the repository.
    fn took(&mut self, n: u64, outcome: notes_core::git::Outcome) {
        use notes_core::git::Outcome;
        let tr = crate::i18n::tr;
        self.seen = n;
        // (who makes the commits is asked for only while something waits for it)
        if !matches!(outcome, Outcome::NeedsIdentity { .. }) {
            self.who = None;
        }
        // (the clone that was asked for is made: its form is over)
        if matches!(outcome, Outcome::Cloned { .. }) {
            self.clone = None;
        }
        self.note = match outcome {
            // (the message is the commit's now: the field is for the next, unless something
            // else was typed into it meanwhile)
            Outcome::Committed { short, note, .. } => {
                if self
                    .submitted
                    .take()
                    .is_some_and(|submitted| submitted == self.message)
                {
                    self.message.clear();
                }
                // (the next commit's message is nobody's yet: suggested anew)
                self.suggested = None;
                let done = tr("Committed {}.").replace("{}", &short);
                Some(note.map_or(done.clone(), |note| format!("{done} {note}")))
            }
            Outcome::NeedsIdentity { name, email } => {
                self.who = Some((name, email));
                None
            }
            Outcome::Initialised => Some(tr("The vault is a git repository now.").to_string()),
            Outcome::RemoteSet => {
                self.remote = None;
                Some(tr("The remote is set.").to_string())
            }
            // (said where a pull is offered for it, in the panel)
            Outcome::PushRejected => None,
            // the remote asks who is there: asked of the user (`App::sign_in_ui`)
            Outcome::Failed(_, notes_core::git::Problem::NeedsAuth { host, rejected }) => {
                self.sign_in_due = Some((host, rejected));
                None
            }
            // (a failure is told as an error, by the core)
            other => other.told(),
        };
    }
}

/// The name egui knows the password field of the sign-in dialog by, at its opening `n`.
fn secret_field(n: u64) -> Id {
    Id::unique(("git sign in secret", n))
}

/// How high a row of the list of changed files is.
const ROW: f32 = 24.0;

/// What a click on a changed file of the panel does: its changes that are not committed are
/// shown in a tab, also those of a file that is gone. `new_tab`: asked for with the click.
fn open_change(change: &FileChange, new_tab: bool) -> Option<Act> {
    open_uncommitted(&change.rel, new_tab)
}

/// How high a commit of a file's history is: its first line, and under it when and by whom.
const COMMIT_ROW: f32 = 40.0;

/// What a click on a commit of a file's history does: what the commit changed in the file
/// is shown in a tab.
fn open_commit(rel: &Path, commit: &Commit, new_tab: bool) -> Option<Act> {
    Some(Act::Cmd(Command::Show {
        tab: Tab::Diff {
            rel: rel.to_path_buf(),
            rev: Some(commit.id.clone()),
        },
        new_tab,
    }))
}

/// What a click on the changes of a file that are not committed does: they are shown in a
/// tab, against the last commit.
fn open_uncommitted(rel: &Path, new_tab: bool) -> Option<Act> {
    Some(Act::Cmd(Command::Show {
        tab: Tab::Diff {
            rel: rel.to_path_buf(),
            rev: None,
        },
        new_tab,
    }))
}

/// How high a line of a comparison is, and the size of its text.
const DIFF_ROW: f32 = 19.0;
const DIFF_TEXT: f32 = 13.0;

/// What git says of the repository where there is nothing else to show of it (`State::summary`).
fn summary(ui: &mut egui::Ui, state: &State, sync: &notes_core::git::Sync, p: &Pal) {
    for (tone, text) in state.summary(sync, std::time::SystemTime::now()) {
        ui.label(match tone {
            Tone::Title => bold(RichText::new(text)),
            Tone::Muted => RichText::new(text).color(p.muted),
            Tone::Warn => RichText::new(text).color(p.conflict),
        });
    }
}

impl App {
    /// What became of the last thing that changed the repository, taken in once: with
    /// every frame, whether the panel is in sight or not (a remote that asks who is there
    /// is answered in a dialog, wherever the fetch was asked from).
    pub(crate) fn git_outcomes(&mut self) {
        if let Some((n, outcome)) = self
            .core
            .git_outcome()
            .filter(|(n, _)| *n != self.git_ui.seen)
            .cloned()
        {
            // (a clone is opened by the core: the vault manager it was asked from is left for it)
            if let notes_core::git::Outcome::Cloned { dir } = &outcome
                && self.core.is_open(dir)
            {
                (self.manage, self.new_vault) = (false, None);
            }
            self.git_ui.took(n, outcome);
        }
        // A remote asked who is there: the user is asked, once they are at nothing else
        // that takes the keys — a dialog that is open, the palette, the settings. Nothing
        // they are typing there is taken from them.
        if self.git_may_ask()
            && let Some((host, rejected)) = self.git_ui.sign_in_due.take()
        {
            self.git_ui.ask_sign_in(host, rejected);
        }
    }

    /// Whether a dialog of git's that waits (to sign in, a problem) may open now: where
    /// the user is at nothing else that takes the keys (`modal_open`) — but what a clone
    /// asks and says is shown over the form it was asked with, and the vault manager.
    fn git_may_ask(&self) -> bool {
        if self.git_ui.clone.is_some() {
            !self.dialog_open()
        } else {
            !self.modal_open()
        }
    }

    /// The form a repository is cloned with (`Command::GitClone`): its address, the name of
    /// the new folder and where that goes. While it is cloned: how far that is, and a way
    /// to give it up. Over once the clone is made (and opened, by the core) or it is left.
    pub(crate) fn clone_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        use notes_core::git::{Doing, Outcome, Problem};
        let tr = crate::i18n::tr;
        let doing = self.core.git_doing();
        let cloning = doing == Some(Doing::Clone);
        let progress = self.core.git_progress().filter(|_| cloning).cloned();
        // (it ended for the want of a sign-in, and the dialog that asks for one was left)
        let unsigned = match self.core.git_outcome().filter(|_| doing.is_none()) {
            Some((
                _,
                Outcome::Failed(Doing::Clone, problem @ Problem::NeedsAuth { host, rejected }),
            )) => Some((problem.text(), host.clone(), *rejected)),
            _ => None,
        };
        let Some(form) = &mut self.git_ui.clone else {
            return;
        };
        let unsigned = unsigned.filter(|_| form.asked);
        let (mut leave, mut sign_in, mut changed) = (false, false, false);
        let modal = egui::Modal::new(Id::unique("git clone")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(bold(RichText::new(tr("Clone a repository")).size(17.0)));
            ui.add_space(8.0);
            ui.add_enabled_ui(!cloning, |ui| {
                let url = ui.add(
                    egui::TextEdit::singleline(&mut form.url)
                        .hint_text(tr("Remote address (https://… or git@host:path)"))
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut form.focus) {
                    url.request_focus();
                }
                changed = url.changed();
                // (no name typed: the one the address ends in, which the field shows)
                let named = notes_core::git::clone_name(&form.url);
                let hint = if named.is_empty() {
                    tr("Name of the new vault folder").to_string()
                } else {
                    named
                };
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut form.name)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY),
                    )
                    .changed();
                ui.horizontal(|ui| {
                    ui.label(tr("Location"));
                    let shown = form
                        .parent
                        .as_ref()
                        .map_or_else(|| "–".into(), |parent| parent.display().to_string());
                    ui.label(
                        RichText::new(shown)
                            .size(12.5)
                            .color(ui.visuals().weak_text_color()),
                    );
                    if ui.button(tr("Browse…")).clicked()
                        && let Some(dir) = rfd::FileDialog::new()
                            .set_title(tr("Location for the new vault"))
                            .pick_folder()
                    {
                        (form.parent, changed) = (Some(dir), true);
                    }
                });
            });
            if let Some((said, ..)) = &unsigned {
                ui.label(
                    RichText::new(format!(
                        "{} {said}",
                        tr(notes_core::git::failure_title(Doing::Clone))
                    ))
                    .color(Color32::from_rgb(0xc0, 0x39, 0x2b)),
                );
                sign_in = ui.link(tr("Sign in…")).clicked();
            }
            ui.add_space(12.0);
            match &progress {
                Some(at) => {
                    ui.horizontal(|ui| {
                        ui.label(at.told(Doing::Clone));
                        if ui
                            .add_enabled(!at.cancelling, egui::Button::new(tr("Cancel")))
                            .clicked()
                        {
                            acts.push(Act::Cmd(Command::GitCancel));
                        }
                    });
                    if at.total > 0 {
                        ui.add(
                            egui::ProgressBar::new(at.objects as f32 / at.total as f32)
                                .desired_height(4.0),
                        );
                    }
                }
                None => drop(ui.horizontal(|ui| {
                    let ready =
                        doing.is_none() && !form.url.trim().is_empty() && form.parent.is_some();
                    if ui
                        .add_enabled(ready, egui::Button::new(tr("Clone")))
                        .clicked()
                        && let Some(parent) = form.parent.clone()
                    {
                        form.asked = true;
                        acts.push(Act::Cmd(Command::GitClone {
                            url: form.url.clone(),
                            parent,
                            name: form.name.clone(),
                        }));
                    }
                    leave = ui.button(tr("Close")).clicked();
                })),
            }
        });
        if sign_in && let Some((_, host, rejected)) = unsigned {
            self.git_ui.ask_sign_in(host, rejected);
        }
        // (not left while it is cloned: that is given up first, with "Cancel")
        let left = (leave || modal.should_close()) && !cloning;
        // A clone that waits for a sign-in is the one this form asked for as it stood:
        // with the form changed or left, it is given up, and no sign-in clones it later.
        if (left || changed)
            && doing.is_none()
            && self
                .git_ui
                .clone
                .as_mut()
                .is_some_and(|form| std::mem::take(&mut form.asked))
        {
            acts.push(Act::Cmd(Command::GitCancel));
        }
        if left {
            self.git_ui.clone = None;
        }
    }

    /// The user is asked to sign in at the host of the repository's remote: from the
    /// palette, before anything was refused (to give a token, or another one).
    pub(crate) fn ask_sign_in(&mut self) {
        match self.core.git_remote_host() {
            Some(host) => self.git_ui.ask_sign_in(host, false),
            None => self.error = Some((crate::i18n::tr("This vault has no remote to sign in at (only https:// remotes are signed in at).").to_string(), None)),
        }
    }

    /// The dialog that asks who is there, for a git remote: the host, a user name, a
    /// password or token (never shown), and what such a host takes. Signed in, what failed
    /// for the want of it is done again; left, the failure stands in the panel.
    pub(crate) fn sign_in_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let tr = crate::i18n::tr;
        let doing = self.core.git_doing();
        let Some(form) = &mut self.git_ui.sign_in else {
            return;
        };
        let (mut go, mut leave) = (false, false);
        let modal = egui::Modal::new(Id::unique("git sign in")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(bold(
                RichText::new(tr("Sign in to {}").replace("{}", &form.host)).size(17.0),
            ));
            ui.add_space(8.0);
            if form.rejected {
                ui.label(
                    RichText::new(
                        notes_core::git::Problem::NeedsAuth {
                            host: form.host.clone(),
                            rejected: true,
                        }
                        .text(),
                    )
                    .color(Color32::from_rgb(0xc0, 0x39, 0x2b)),
                );
                ui.add_space(4.0);
            }
            ui.label(tr(notes_core::git::sign_in_hint(&form.host)));
            ui.add_space(8.0);
            let user = ui.add(
                egui::TextEdit::singleline(&mut form.user)
                    .id(Id::unique(("git sign in name", form.opening)))
                    .hint_text(tr("User name (may stay empty with a token)"))
                    .desired_width(f32::INFINITY),
            );
            let secret = ui.add(
                egui::TextEdit::singleline(&mut form.secret)
                    .id(secret_field(form.opening))
                    .password(true)
                    .hint_text(tr("Password or token"))
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut form.focus) {
                user.request_focus();
            }
            ui.label(
                RichText::new(tr(
                    "Kept in the system's password store, never in the vault.",
                ))
                .size(12.0)
                .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(12.0);
            let entered = secret.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let ready = doing.is_none() && !form.secret.is_empty();
                go = (ui
                    .add_enabled(ready, egui::Button::new(tr("Sign in")))
                    .clicked()
                    || entered)
                    && ready;
                leave = ui.button(tr("Cancel")).clicked();
            });
        });
        if go || leave || modal.should_close() {
            let form = self.git_ui.sign_in.take().unwrap_or_default();
            // (what egui keeps of the password field — its text as it was typed, step by
            // step, to undo — goes with the dialog)
            ctx.data_mut(|kept| {
                kept.remove::<egui::text_edit::TextEditState>(secret_field(form.opening))
            });
            if go {
                acts.push(Act::Cmd(Command::GitSignIn {
                    host: Some(form.host),
                    user: form.user,
                    secret: notes_core::secrets::Secret::new(form.secret),
                }));
            }
        }
    }

    /// Git could not do something (`Effect::GitProblem`): said in a dialog, which offers to
    /// ask the agent about it — in a new session, shown in a tab (`Command::GitChat`).
    /// A problem that comes while another dialog is open waits for that one to be over.
    pub(crate) fn problem_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let tr = crate::i18n::tr;
        if self.git_ui.problem.is_none() && self.git_may_ask() {
            self.git_ui.problem = self.git_ui.problem_due.take();
        }
        let Some((title, detail)) = self.git_ui.problem.clone() else {
            return;
        };
        let ready = self.core.agent.as_ref().is_some_and(|agent| agent.ready());
        let mut over = false;
        let modal = egui::Modal::new(Id::unique("git problem")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(bold(RichText::new(&title).size(17.0)));
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    ui.label(&detail);
                });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let chat = ui.add_enabled(ready, egui::Button::new(tr("Start chat")));
                let chat = if ready {
                    chat.on_hover_text(tr("Ask the agent about this, in a new session."))
                } else {
                    chat.on_disabled_hover_text(tr(
                        "The agent is not set up: its endpoint is set in the settings (AI agent).",
                    ))
                };
                if chat.clicked() {
                    acts.push(Act::Cmd(Command::GitChat {
                        about: Some((title.clone(), detail.clone())),
                    }));
                    over = true;
                }
                over |= ui.button(tr("Close")).clicked();
            });
        });
        if over || modal.should_close() {
            self.git_ui.problem = None;
        }
    }

    /// A merge the user asked for stopped at conflicts (`Effect::GitConflicts`): said in a
    /// dialog that offers the agent's help — a new session, shown in a tab
    /// (`Command::GitConflictChat`) —, to settle them by hand, or to give the merge up
    /// (which asks once more, saying what is lost). It waits for another dialog that is open.
    pub(crate) fn conflicts_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let tr = crate::i18n::tr;
        // (shown once the repository is read with that merge in it — a moment after the
        // merge stopped —, and not at all once git did something else since)
        // (and about the merge it stopped in, known by the commit that is merged in: not
        // about another one that goes on later, and not once it is over — by a commit, by
        // giving it up, here or with another program)
        let going = self.core.git_conflicts();
        let merge = going.as_ref().map(|conflicts| conflicts.merge.clone());
        if self.git_ui.conflicts_due {
            let stopped = matches!(
                self.core.git_outcome(),
                Some((_, notes_core::git::Outcome::Conflicts { .. }))
            );
            if !stopped || merge.is_some() {
                (self.git_ui.conflicts_due, self.git_ui.conflicts_for) =
                    (false, merge.clone().filter(|_| stopped));
            }
        }
        if self.git_ui.conflicts_for.is_some() && self.git_ui.conflicts_for != merge {
            self.git_ui.conflicts_for = None;
        }
        if self.git_ui.conflicts.is_some() && self.git_ui.conflicts != merge {
            self.git_ui.conflicts = None;
        }
        if self.git_ui.conflicts.is_none()
            && self.git_ui.conflicts_for.is_some()
            && !self.modal_open()
        {
            self.git_ui.conflicts = self.git_ui.conflicts_for.take();
        }
        let (Some(_), Some(conflicts)) = (&self.git_ui.conflicts, going) else {
            return;
        };
        let help = self.core.git_help();
        let help_of = help;
        let ready = help == notes_core::git::Help::Ready;
        let can = ready && !conflicts.files.is_empty();
        let (mut over, mut abort) = (false, false);
        let modal = egui::Modal::new(Id::unique("git conflicts")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(bold(RichText::new(tr("Merge conflicts")).size(17.0)));
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    ui.label(conflicts.said(help));
                });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let help = ui.add_enabled(can, egui::Button::new(tr("Let the agent help")));
                let why_not = match help_of {
                    notes_core::git::Help::Ready => {
                        "None of the files in conflict is one the agent can read and edit."
                    }
                    notes_core::git::Help::OutOfReach => {
                        "The agent is set up, but its endpoint cannot be reached right now."
                    }
                    notes_core::git::Help::None => {
                        "The agent is not set up: its endpoint is set in the settings (AI agent)."
                    }
                };
                let help = if can {
                    help.on_hover_text(tr(
                        "A new session of the agent, which asks before every change.",
                    ))
                } else {
                    help.on_disabled_hover_text(tr(why_not))
                };
                if help.clicked() {
                    acts.push(Act::Cmd(Command::GitConflictChat));
                    over = true;
                }
                over |= ui.button(tr("Settle them myself")).clicked();
                abort = ui.button(tr("Abort merge")).clicked();
            });
        });
        if over || abort || modal.should_close() {
            self.git_ui.conflicts = None;
        }
        // (asked once more, by the question every giving up of a merge has)
        self.git_ui.abort |= abort;
    }

    /// The question before a merge is given up, which says what is lost with it: asked from
    /// the panel's button and from the palette.
    pub(crate) fn abort_merge_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let tr = crate::i18n::tr;
        if !self.git_ui.abort {
            return self.git_ui.abort_of = None;
        }
        // The question is about the merge that goes on when it is first put: that one is
        // given up on a yes, and no other. Where it is over by other means meanwhile, or
        // the repository stands otherwise (another merge, another branch or commit — also
        // one merging the same commit), there is nothing to ask.
        let stands = self
            .core
            .git
            .as_ref()
            .and_then(|git| git.state().repo())
            .filter(|repo| repo.merging)
            .map(|repo| repo.standing());
        let asked = self
            .git_ui
            .abort_of
            .get_or_insert_with(|| stands.clone().unwrap_or_default())
            .clone();
        if stands.as_ref() != Some(&asked) {
            (self.git_ui.abort, self.git_ui.abort_of) = (false, None);
            return;
        }
        let modal = egui::Modal::new(Id::unique("abort merge")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(bold(RichText::new(tr("Abort the merge?")).size(17.0)));
            ui.add_space(8.0);
            ui.label(tr("The files the merge changed go back to the last commit. What you edited in them since, to settle conflicts, is lost."));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(tr("Abort merge")).color(Color32::WHITE)).fill(Color32::from_rgb(0xc0, 0x39, 0x2b))).clicked() {
                    acts.push(Act::Cmd(Command::GitAbortMerge { expect: Some(asked.clone()) }));
                    self.git_ui.abort = false;
                }
                if ui.button(tr("Cancel")).clicked() {
                    self.git_ui.abort = false;
                }
            });
        });
        if modal.should_close() {
            self.git_ui.abort = false;
        }
    }

    /// What was read for a diff tab that is closed is let go: whenever the diff tabs that
    /// are open are others than before, in any pane or window, git is told which they are
    /// (and holds what it read for those alone, however many tabs show the same).
    pub(crate) fn release_diffs(&mut self, ctx: &egui::Context) {
        use notes_core::git::diff_tabs_mark;
        let mut mark = diff_tabs_mark(self.core.ws.tabs.iter().map(|t| &t.tab));
        self.each_other_shown_tab(&mut |tab| {
            mark = mark.wrapping_add(diff_tabs_mark(std::iter::once(&*tab)))
        });
        if std::mem::replace(&mut self.diff_tabs, mark) == mark {
            return;
        }
        let mut open: Vec<Tab> = self
            .core
            .ws
            .tabs
            .iter()
            .map(|t| t.tab.clone())
            .filter(|tab| matches!(tab, Tab::Diff { .. }))
            .collect();
        self.each_other_shown_tab(&mut |tab| {
            open.extend(matches!(tab, Tab::Diff { .. }).then(|| tab.clone()))
        });
        self.command(Command::GitDiffKeep(open), ctx);
    }

    /// A diff tab: what changed in the file at `rel` — as it is saved against the last
    /// commit, or (`rev`) in that commit against the one before — in one column or side by
    /// side, as the settings say (the button at its top changes that for all of them).
    pub(crate) fn diff_view(
        &self,
        ui: &mut egui::Ui,
        rel: &Path,
        rev: Option<&str>,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) {
        let tr = crate::i18n::tr;
        let say = |ui: &mut egui::Ui, text: &str, colour| {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new(text).color(colour));
            });
        };
        // no repository that was read: that is what there is to say (what was read of one
        // before is not shown as if it still stood)
        let state = self
            .core
            .git
            .as_ref()
            .map_or(&State::Unknown, |git| git.state());
        if state.repo().is_none() {
            return state
                .summary(self.core.git_sync(), std::time::SystemTime::now())
                .iter()
                .for_each(|(tone, text)| {
                    say(
                        ui,
                        text,
                        if *tone == Tone::Warn {
                            p.conflict
                        } else {
                            p.muted
                        },
                    )
                });
        }
        // (read for this tab from now on, and again once the file or the repository changed)
        if self.core.git_diff_due(rel, rev) {
            acts.push(Act::Cmd(Command::GitDiff {
                rel: rel.to_path_buf(),
                rev: rev.map(str::to_string),
            }));
        }
        let split = self.core.stored.diff_split;
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new(tr(notes_core::git::diff_about(rev))).color(p.muted));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                // (not a file that is not in the vault, of what a pull would bring)
                if notes_core::git::diff_file_opens(rev, self.core.vault.holds(rel))
                    && ui.button(tr("Open file")).clicked()
                {
                    acts.push(Act::Open(
                        rel.to_path_buf(),
                        ui.input(|i| i.modifiers.command),
                    ));
                }
                if ui
                    .button(tr(if split { "One column" } else { "Side by side" }))
                    .clicked()
                {
                    acts.push(Act::Cmd(Command::SetPref(
                        notes_core::settings::Pref::DiffSplit(!split),
                    )));
                }
            });
        });
        ui.add_space(6.0);
        let held = self.core.git_diff(rel, rev);
        // why it could not be read; what is being read; and what was read, each for itself
        let problem = held.and_then(|held| held.problem.as_ref());
        if let Some(notes_core::git::Problem::Other(why)) = problem {
            say(ui, why, p.conflict);
        }
        let Some((held, diff)) = held.and_then(|held| Some((held, held.diff.as_ref()?))) else {
            if problem.is_none() {
                say(ui, tr("Reading the changes…"), p.muted);
            }
            return;
        };
        if let Some(why) = diff.note() {
            return say(ui, tr(why), p.muted);
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let look = Look {
            font: FontId::monospace(DIFF_TEXT),
            number: 0.0,
            p,
        };
        let letter = ui
            .painter()
            .layout_no_wrap("0".to_string(), look.font.clone(), p.text)
            .size()
            .x;
        // (room for the largest line number there is)
        let look = Look {
            number: (diff.numbers().max(1).ilog10() + 1) as f32 * letter + 20.0,
            ..look
        };
        // Every line is one row, and only the rows in sight are laid out. A long line is
        // scrolled to, as in a text file: as far as the widest line that was laid out
        // reaches, by its real width (kept from frame to frame for this comparison).
        let id = ui.scope_id().with(("diff", rel, rev, split, held.stamp));
        if !split {
            let wide: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
            let mut widest = wide;
            egui::ScrollArea::both()
                .id_salt(id)
                .auto_shrink(false)
                .show_rows(ui, DIFF_ROW, diff.unified().len(), |ui, rows| {
                    let width = (2.0 * look.number + 28.0 + wide).max(ui.available_width());
                    for k in rows {
                        let (r, _) =
                            ui.allocate_exact_size(Vec2::new(width, DIFF_ROW), Sense::hover());
                        let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                        widest =
                            widest.max(unified_row(&painter, r, diff, diff.unified()[k], &look));
                    }
                });
            if widest > wide {
                ui.data_mut(|d| d.insert_temp(id, widest));
                ui.ctx().request_repaint();
            }
            return;
        }
        // Side by side: each side in its own half of the tab, which it stays in however
        // long a line is. Each half scrolls sideways by itself; up and down they go together.
        let down: f32 = ui.data(|d| d.get_temp(id.with("down"))).unwrap_or(0.0);
        let mut moved = None;
        ui.columns(2, |halves| {
            for (half, removed) in halves.iter_mut().zip([true, false]) {
                let side = id.with(removed);
                let wide: f32 = half.data(|d| d.get_temp(side)).unwrap_or(0.0);
                let mut widest = wide;
                let scrolled = egui::ScrollArea::both()
                    .id_salt(side)
                    .auto_shrink(false)
                    .vertical_scroll_offset(down)
                    .show_rows(half, DIFF_ROW, diff.split().len(), |ui, rows| {
                        let width = (look.number + 12.0 + wide).max(ui.available_width());
                        for k in rows {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(width, DIFF_ROW), Sense::hover());
                            let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                            widest = widest.max(split_row(
                                &painter,
                                r,
                                diff,
                                diff.split()[k],
                                removed,
                                &look,
                            ));
                        }
                    });
                if (scrolled.state.clamped_offset().y - down).abs() > 0.5 {
                    moved = Some(scrolled.state.clamped_offset().y);
                }
                if widest > wide {
                    half.data_mut(|d| d.insert_temp(side, widest));
                    half.ctx().request_repaint();
                }
            }
        });
        if let Some(to) = moved {
            ui.data_mut(|d| d.insert_temp(id.with("down"), to));
            ui.ctx().request_repaint();
        }
    }

    /// The history panel: the commits that changed the file the active tab shows, the
    /// newest first, with its changes that are not committed above them.
    pub(crate) fn history_view(&self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>) {
        let tr = crate::i18n::tr;
        let state = self
            .core
            .git
            .as_ref()
            .map_or(&State::Unknown, |git| git.state());
        let Some(repo) = state.repo() else {
            return summary(ui, state, self.core.git_sync(), p);
        };
        let Some(rel) = self.core.git_file() else {
            ui.label(RichText::new(tr("No file is shown.")).color(p.muted));
            return;
        };
        // (read for this file from now on, and again once the repository has a new commit)
        if self.core.git_log_due(&rel) {
            acts.push(Act::Cmd(Command::GitLog(rel.clone())));
        }
        ui.label(bold(RichText::new(
            rel.file_name().unwrap_or_default().to_string_lossy(),
        )));
        ui.add_space(6.0);
        if let Some(kind) = repo.changes.kind(&rel) {
            let r = ui
                .add(
                    egui::Label::new(
                        RichText::new(format!("{}  {}", kind.letter(), tr("Uncommitted changes")))
                            .color(p.git(kind)),
                    )
                    .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked()
                && let Some(act) = open_uncommitted(&rel, ui.input(|i| i.modifiers.command))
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
        egui::ScrollArea::vertical()
            .id_salt("history")
            .auto_shrink(false)
            .show_rows(ui, COMMIT_ROW, rows, |ui, rows| {
                for k in rows {
                    match log.commits.get(k) {
                        Some(commit) => {
                            if commit_row(ui, commit, p).clicked()
                                && let Some(act) =
                                    open_commit(&rel, commit, ui.input(|i| i.modifiers.command))
                            {
                                acts.push(act);
                            }
                        }
                        None => {
                            let (r, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), COMMIT_ROW),
                                Sense::hover(),
                            );
                            let mut ui = ui.new_child(
                                egui::UiBuilder::new().max_rect(r.shrink2(Vec2::new(2.0, 8.0))),
                            );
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

    /// The git scenes of a `--screenshot` run (`--view git`, `git-diff`, `git-diff-split`,
    /// `git-history`, and `git-incoming`, `git-incoming-diff`, `git-notice`: `shot_sync_step`): the sample vault of the run is made a repository with two commits
    /// and changes since, by the app's own commands — one step with each frame that finds
    /// git at rest and the repository read as the step before left it — and then shown.
    /// The picture is taken once this is over (`App::shot`).
    pub(crate) fn shot_git(&mut self) {
        const NOTE: &str = "Projects/Website relaunch.md";
        let Some((view, step, bound)) = self.shot_git.clone() else {
            return;
        };
        let Some(root) = self.core.vault.root.clone() else {
            return;
        };
        // (the sample vault it began in, and no other: over where another vault is opened)
        if bound.as_ref().is_some_and(|bound| *bound != root) {
            return self.shot_git = None;
        }
        if self.core.git_doing().is_some() {
            return;
        }
        // (how many files are changed; none: the vault is in no repository, or it is being read)
        let (no_repo, changed) = match self.core.git.as_ref().map(|git| git.state()) {
            Some(State::NoRepo) => (true, None),
            Some(State::Repo(repo)) => (false, Some(repo.changes.files().len())),
            _ => (false, None),
        };
        let edit = |rel: &str, was: &str, is: &str| {
            if let Ok(text) = fs::read_to_string(root.join(rel)) {
                let _ = fs::write(root.join(rel), text.replace(was, is));
            }
        };
        if matches!(
            view.as_str(),
            "git-incoming" | "git-incoming-diff" | "git-notice"
        ) {
            if !self.shot_sync_step(&view, step, &root) {
                return;
            }
        } else {
            match (step, changed) {
                (0, _) if no_repo => self.run_cmd(Command::GitInit),
                (1, Some(_)) => self.run_cmd(Command::GitIdentity {
                    name: "Ada Example".into(),
                    email: "ada@example.invalid".into(),
                }),
                (2, Some(1..)) => self.run_cmd(Command::GitCommit {
                    message: "Add the notes of the vault".into(),
                }),
                (3, Some(0)) => {
                    edit(NOTE, "in under a second", "in under two seconds");
                    self.rescan();
                }
                (4, Some(1)) => self.run_cmd(Command::GitCommit {
                    message: "Give the pages two seconds to load".into(),
                }),
                (5, Some(0)) => {
                    edit(NOTE, "calm colors", "calm colours and more white space");
                    edit(
                        NOTE,
                        "- finally test",
                        "- then move the blog over\n- finally test",
                    );
                    edit("Ideas.md", "| Lake | planned |", "| Lake | booked |");
                    let _ = fs::write(
                        root.join("Projects/Launch checklist.md"),
                        "# Launch checklist\n\n- [ ] Backup of the old site\n- [ ] Redirects\n",
                    );
                    let _ = fs::remove_file(root.join("Archive/2025 review.md"));
                    self.rescan();
                }
                (6, Some(4..)) => {
                    match view.as_str() {
                        "git-history" => (self.right, self.right_view) = (true, RightView::History),
                        "git" => (self.right, self.right_view) = (true, RightView::Git),
                        _ => {
                            (self.right, self.right_view) = (view == "git-diff", RightView::Git);
                            self.run_cmd(Command::SetPref(notes_core::settings::Pref::DiffSplit(
                                view == "git-diff-split",
                            )));
                            self.run_cmd(Command::GitChanges(Some(NOTE.into())));
                        }
                    }
                    self.shot_git = None;
                }
                _ => return,
            }
        }
        self.shot_git = self
            .shot_git
            .take()
            .map(|(view, step, _)| (view, step + 1, Some(root)));
        // (the frames before the picture are counted from the last step)
        if let Some((_, frames)) = &mut self.shot {
            *frames = 0;
        }
    }

    /// A step of the git scenes of what waits on the remote (`--view git-incoming`,
    /// `git-notice`), from the vault made a repository with one commit on: a remote of the
    /// run's own (a folder beside the vault, `shot_side`) takes it, and a second commit
    /// that changes two notes and adds a third; then the repository is put back to before
    /// that second commit — as if somebody else had pushed it —, a commit of the vault's own
    /// changes one of those notes too (a clash), and the remote is checked, as the user
    /// checks it. For `git-incoming` a note is changed besides and not committed, and the
    /// Git panel is shown — for `git-incoming-diff` with what a pull would bring to the note
    /// both sides changed in a tab; for `git-notice` the notice of that check is. Whether the step
    /// was taken (each waits for the repository read as the one before left it).
    fn shot_sync_step(&mut self, view: &str, step: u8, root: &Path) -> bool {
        const NOTE: &str = "Projects/Website relaunch.md";
        let side = shot_side();
        let state = self.core.git.as_ref().map(|git| git.state());
        let repo = state.and_then(State::repo);
        let changed = repo.map(|repo| repo.changes.files().len());
        let apart = repo
            .and_then(|repo| repo.upstream.as_ref())
            .map(|upstream| (upstream.ahead, upstream.behind));
        let remote = repo.is_some_and(|repo| repo.remote.is_some());
        let incoming = view.starts_with("git-incoming");
        let edit = |rel: &str, was: &str, is: &str| {
            if let Ok(text) = fs::read_to_string(root.join(rel)) {
                let _ = fs::write(root.join(rel), text.replace(was, is));
            }
        };
        match step {
            0 if matches!(state, Some(State::NoRepo)) => self.run_cmd(Command::GitInit),
            1 if changed.is_some() => self.run_cmd(Command::GitIdentity {
                name: "Ada Example".into(),
                email: "ada@example.invalid".into(),
            }),
            2 if changed.is_some_and(|n| n > 0) => self.run_cmd(Command::GitCommit {
                message: "Add the notes of the vault".into(),
            }),
            // the remote: an empty repository without files, made here, and known to the
            // vault's (the app sets no remote that is a folder: written as git writes it)
            3 if changed == Some(0) => {
                let bare = side.join("remote.git");
                for dir in ["objects/info", "objects/pack", "refs/heads", "refs/tags"] {
                    let _ = fs::create_dir_all(bare.join(dir));
                }
                let _ = fs::write(bare.join("HEAD"), "ref: refs/heads/main\n");
                let _ = fs::write(
                    bare.join("config"),
                    "[core]\n\trepositoryformatversion = 0\n\tbare = true\n",
                );
                let url = bare.to_string_lossy().replace('\\', "/");
                let config = root.join(".git/config");
                let text = fs::read_to_string(&config).unwrap_or_default();
                let _ = fs::write(
                    &config,
                    format!(
                        "{text}[remote \"origin\"]\n\turl = {url}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n"
                    ),
                );
                self.git_refresh();
            }
            4 if remote && apart.is_none() => self.run_cmd(Command::GitPush),
            // what the repository is before the commit that is "somebody else's" is put aside
            5 if apart == Some((0, 0)) && changed == Some(0) => {
                let _ = copy_tree(&root.join(".git"), &side.join("before.git"));
                edit(NOTE, "in under a second", "in under two seconds");
                edit("Ideas.md", "| Lake | planned |", "| Lake | booked |");
                let _ = fs::write(
                    root.join("Projects/Launch checklist.md"),
                    "# Launch checklist\n\n- [ ] Backup of the old site\n- [ ] Redirects\n",
                );
                self.rescan();
            }
            6 if changed.is_some_and(|n| n >= 3) => self.run_cmd(Command::GitCommit {
                message: "Give the pages two seconds to load".into(),
            }),
            7 if changed == Some(0) && apart == Some((1, 0)) => self.run_cmd(Command::GitPush),
            // the repository as it was before that commit, and the files with it; and a
            // change of the vault's own to one of the notes that commit changed
            8 if apart == Some((0, 0)) => {
                let back = fs::rename(root.join(".git"), side.join("pushed.git"))
                    .and_then(|()| fs::rename(side.join("before.git"), root.join(".git")));
                if back.is_err() {
                    // (no picture of this scene, then: the vault as it is)
                    self.shot_git = None;
                    return false;
                }
                edit(NOTE, "in under two seconds", "in under a second");
                edit("Ideas.md", "| Lake | booked |", "| Lake | planned |");
                let _ = fs::remove_file(root.join("Projects/Launch checklist.md"));
                edit(NOTE, "calm colors", "calm colours and more white space");
                self.rescan();
                self.git_refresh();
            }
            9 if changed == Some(1) && apart == Some((0, 0)) => self.run_cmd(Command::GitCommit {
                message: "Say more of the design".into(),
            }),
            10 if changed == Some(0) && apart == Some((1, 0)) => {
                if incoming {
                    if let Ok(text) = fs::read_to_string(root.join("Goals.md")) {
                        let _ =
                            fs::write(root.join("Goals.md"), format!("{text}- Learn to sail\n"));
                    }
                    self.rescan();
                }
                self.run_cmd(Command::GitCheck);
            }
            11 if apart == Some((1, 1))
                && !self.core.git_sync().checking
                && (!incoming || changed == Some(1)) =>
            {
                if incoming {
                    (self.right, self.right_view) = (true, RightView::Git);
                    (self.git_ui.incoming, self.git_ui.incoming_due) = (false, false);
                }
                if view == "git-incoming-diff"
                    && let Some(rev) = repo.and_then(notes_core::git::Repo::incoming_rev)
                {
                    self.run_cmd(Command::Show {
                        tab: Tab::Diff {
                            rel: NOTE.into(),
                            rev: Some(rev),
                        },
                        new_tab: false,
                    });
                }
                // (what the commits of the setting up came to is nothing to show)
                self.git_ui.note = None;
                self.shot_git = None;
            }
            _ => return false,
        }
        true
    }

    /// The repository is read again now (what changed in it is nothing the vault's folder
    /// tells of: its settings, the repository put back).
    fn git_refresh(&mut self) {
        if let Some(mut git) = self.core.git.take() {
            git.refresh(&self.core);
            self.core.git = Some(git);
        }
    }

    /// The page of the settings that is git's: how a diff tab is laid out, whether and how
    /// often the remote is checked by itself, and the remotes a sign-in is kept for (by their
    /// hosts, never what signs in), each with a button that forgets it.
    pub(crate) fn git_settings_ui(&self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>) {
        use notes_core::settings::Pref;
        let tr = crate::i18n::tr;
        let stored = &self.core.stored;
        let switches = [(
            Pref::DiffSplit(!stored.diff_split),
            "Show changes side by side",
            "A diff tab shows what was beside what is, in two columns. Off: in one column, under each other.",
        )];
        // (each with what turning it over sets)
        for (turned, title, desc) in switches {
            let mut on = !matches!(turned, Pref::DiffSplit(true));
            if ui
                .checkbox(&mut on, RichText::new(tr(title)).size(14.5))
                .changed()
            {
                acts.push(Act::Cmd(Command::SetPref(turned)));
            }
            ui.add(egui::Label::new(RichText::new(tr(desc)).size(12.5).color(p.muted)).wrap());
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);
        }
        // the checks of the remote that come by themselves, and how far apart
        let mut auto = stored.git_auto_fetch;
        if ui
            .checkbox(
                &mut auto,
                RichText::new(tr("Check the remote in the background")).size(14.5),
            )
            .changed()
        {
            acts.push(Act::Cmd(Command::SetPref(Pref::GitAutoFetch(auto))));
        }
        ui.add(egui::Label::new(RichText::new(tr("The app fetches from the vault's remote now and then by itself, without a dialog, to show what a pull would bring.")).size(12.5).color(p.muted)).wrap());
        ui.add_space(6.0);
        ui.add_enabled_ui(stored.git_auto_fetch, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Minutes between checks")).size(14.5));
                let mut minutes = stored.git_fetch_minutes;
                if ui
                    .add(
                        egui::DragValue::new(&mut minutes)
                            .range(1..=notes_core::settings::FETCH_MINUTES_MAX),
                    )
                    .changed()
                {
                    acts.push(Act::Cmd(Command::SetPref(Pref::GitFetchMinutes(minutes))));
                }
            });
            ui.add(
                egui::Label::new(
                    RichText::new(tr(
                        "After a check that failed, the next one waits longer, up to an hour.",
                    ))
                    .size(12.5)
                    .color(p.muted),
                )
                .wrap(),
            );
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label(RichText::new(tr("Stored sign-ins")).size(14.5));
        ui.add(egui::Label::new(RichText::new(tr("The remotes a user name and a password or token are kept for, in the system's password store. Forget one, and the remote asks again.")).size(12.5).color(p.muted)).wrap());
        ui.add_space(4.0);
        let kept = self.core.git_signins();
        if kept.is_empty() {
            ui.label(RichText::new(tr("No sign-in is kept.")).color(p.muted));
        }
        for (host, refused) in kept {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&host).size(13.0));
                if refused {
                    ui.label(
                        RichText::new(tr("not accepted when last offered"))
                            .size(12.5)
                            .color(p.muted),
                    );
                }
                if ui.small_button(tr("Forget")).clicked() {
                    acts.push(Act::Cmd(Command::GitSignOut {
                        host: Some(host.clone()),
                    }));
                }
            });
        }
    }

    /// The git panel: the branch and how it stands, then the changed files by their groups.
    pub(crate) fn git_view(&mut self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>) {
        let tr = crate::i18n::tr;
        self.git_outcomes();
        let form = &self.git_ui;
        let unchanged = !form.message.is_empty() && Some(&form.message) == form.suggested.as_ref();
        // Put into the field only where nothing of the user's would be replaced: it is
        // empty, or holds the last suggestion as it came.
        let suggestion = self.core.git_suggestion().cloned().unwrap_or_default();
        let form = &mut self.git_ui;
        if let Some((n, text)) = suggestion
            .text
            .clone()
            .filter(|(n, _)| *n != form.suggestion)
        {
            form.suggestion = n;
            if form.message.is_empty() || unchanged {
                (form.message, form.suggested) = (text.clone(), Some(text));
            }
        }
        let state = self
            .core
            .git
            .as_ref()
            .map_or(&State::Unknown, |git| git.state());
        let agent_can = self.core.agent.as_ref().is_some_and(|agent| agent.ready())
            && self
                .core
                .git_conflicts()
                .is_some_and(|conflicts| !conflicts.files.is_empty());
        let doing = self.core.git_doing();
        let waits_merge = self.core.git.as_ref().and_then(|git| git.waits())
            == Some(notes_core::git::Doing::Merge);
        summary(ui, state, self.core.git_sync(), p);
        let form = &mut self.git_ui;
        if let Some(note) = &form.note {
            ui.label(RichText::new(note).color(p.added));
        }
        // What was asked of the remote ended for the want of a sign-in, and the dialog that
        // asks for one was left: it stands here, with the way back to the dialog.
        if let Some((
            _,
            notes_core::git::Outcome::Failed(
                failed,
                problem @ notes_core::git::Problem::NeedsAuth { host, rejected },
            ),
        )) = self.core.git_outcome().filter(|_| doing.is_none())
        {
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    tr(notes_core::git::failure_title(*failed)),
                    problem.text()
                ))
                .color(p.conflict),
            );
            if ui.link(tr("Sign in…")).clicked() {
                form.ask_sign_in(host.clone(), *rejected);
            }
        }
        // While something is fetched or sent: how far it is, and a way to give it up —
        // whatever is known of the repository and its remote at this moment.
        match (
            doing.filter(|doing| doing.remote()),
            self.core.git_progress(),
        ) {
            (Some(doing), Some(at)) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(at.told(doing)).color(p.muted));
                    if ui
                        .add_enabled(!at.cancelling, egui::Button::new(tr("Cancel")).small())
                        .clicked()
                    {
                        acts.push(Act::Cmd(Command::GitCancel));
                    }
                });
                if at.total > 0 {
                    ui.add(
                        egui::ProgressBar::new(at.objects as f32 / at.total as f32)
                            .desired_height(4.0),
                    );
                }
            }
            // (the merge of a pull, after what was fetched)
            (Some(_), None) => drop(ui.label(RichText::new(tr("Merging…")).color(p.muted))),
            _ => {}
        }
        let Some(repo) = state.repo() else {
            // a vault in no repository: one can be made of its folder
            if *state == State::NoRepo {
                ui.add_space(6.0);
                if ui
                    .add_enabled(
                        doing.is_none(),
                        egui::Button::new(tr("Initialise repository")),
                    )
                    .clicked()
                {
                    acts.push(Act::Cmd(Command::GitInit));
                }
            }
            return;
        };
        // no remote yet: where it is, typed here (nothing is sent to it in this version)
        if repo.remote.is_none() || form.remote.is_some() {
            ui.add_space(4.0);
            match &mut form.remote {
                None => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("No remote is set.")).color(p.muted));
                        if ui.link(tr("Set remote…")).clicked() {
                            form.remote = Some(String::new());
                        }
                    });
                }
                Some(url) => {
                    let field = ui.add(
                        egui::TextEdit::singleline(url)
                            .hint_text(tr("Remote address (https://… or git@host:path)"))
                            .desired_width(f32::INFINITY),
                    );
                    if std::mem::take(&mut form.focus) {
                        field.request_focus();
                    }
                    let entered =
                        field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui
                        .add_enabled(
                            doing.is_none() && !url.trim().is_empty(),
                            egui::Button::new(tr("Set remote")),
                        )
                        .clicked()
                        || entered)
                        && doing.is_none()
                        && !url.trim().is_empty()
                    {
                        acts.push(Act::Cmd(Command::GitSetRemote { url: url.clone() }));
                    }
                }
            }
        }
        // What is asked of the remote: fetch, pull and push, with how far the branch is from
        // the one it follows. While one of them is done: how far it is, and a way to give
        // it up.
        if repo.remote.is_some() {
            ui.add_space(6.0);
            let (ahead, behind) = repo
                .upstream
                .as_ref()
                .map_or((0, 0), |upstream| (upstream.ahead, upstream.behind));
            let counted = |name: &str, arrow: &str, n: usize| {
                if n > 0 {
                    format!("{} {arrow}{n}", tr(name))
                } else {
                    tr(name).to_string()
                }
            };
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(doing.is_none(), egui::Button::new(tr("Fetch")))
                    .clicked()
                {
                    acts.push(Act::Cmd(Command::GitFetch));
                }
                if ui
                    .add_enabled(
                        doing.is_none() && repo.to_pull(),
                        egui::Button::new(counted("Pull", "↓", behind)),
                    )
                    .clicked()
                {
                    acts.push(Act::Cmd(Command::GitPull));
                }
                if ui
                    .add_enabled(
                        doing.is_none() && repo.to_push(),
                        egui::Button::new(counted("Push", "↑", ahead)),
                    )
                    .clicked()
                {
                    acts.push(Act::Cmd(Command::GitPush));
                }
            });
            if !doing.is_some_and(|doing| doing.remote()) {
                // the remote has commits the branch has not: it did not take the push
                if self
                    .core
                    .git_outcome()
                    .is_some_and(|(_, outcome)| *outcome == notes_core::git::Outcome::PushRejected)
                {
                    ui.label(
                        RichText::new(
                            notes_core::git::Outcome::PushRejected
                                .told()
                                .unwrap_or_default(),
                        )
                        .color(p.conflict),
                    );
                }
                for hint in repo.remote_hints() {
                    ui.label(RichText::new(tr(hint)).size(12.0).color(p.faint));
                }
            }
        }
        // who makes the commits, asked once where git does not know
        if let Some((name, email)) = &mut form.who {
            ui.add_space(6.0);
            ui.label(RichText::new(notes_core::git::Problem::NoIdentity.text()).color(p.muted));
            ui.add(
                egui::TextEdit::singleline(name)
                    .hint_text(tr("Your name"))
                    .desired_width(f32::INFINITY),
            );
            ui.add(
                egui::TextEdit::singleline(email)
                    .hint_text(tr("Your e-mail address"))
                    .desired_width(f32::INFINITY),
            );
            ui.label(
                RichText::new(tr("They are kept in this repository's settings."))
                    .size(12.0)
                    .color(p.faint),
            );
            if ui
                .add_enabled(
                    doing.is_none() && !name.trim().is_empty() && !email.trim().is_empty(),
                    egui::Button::new(tr(if waits_merge {
                        "Save and merge"
                    } else {
                        "Save and commit"
                    })),
                )
                .clicked()
            {
                acts.push(Act::Cmd(Command::GitIdentity {
                    name: name.clone(),
                    email: email.clone(),
                }));
            }
        }
        // The message of the next commit, and the commit of all that is listed below. What
        // is typed stays, whatever is read of the repository meanwhile and whatever the
        // sidebar shows, until a commit took it. (Where the field is empty, a
        // message the agent suggests is put into it here.)
        ui.add_space(6.0);
        let field = ui.add(
            egui::TextEdit::multiline(&mut form.message)
                .id(Id::unique(("git message", form.field)))
                .hint_text(tr("Commit message"))
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut form.focus) && form.remote.is_none() {
            field.request_focus();
        }
        // (quiet: that a message is being asked for, that the one in the field is the
        // agent's, or that there is nobody to ask — none of it stands in the way of
        // typing or of the commit)
        let quiet = if suggestion.asking {
            Some("Suggesting a commit message…")
        } else if !form.message.is_empty() && Some(&form.message) == form.suggested.as_ref() {
            Some("Suggested by the agent: change it as you like.")
        } else if suggestion.no_agent && form.message.is_empty() {
            Some("Commit messages are suggested once the agent is set up.")
        } else {
            None
        };
        if let Some(quiet) = quiet.filter(|_| !repo.merging) {
            ui.label(RichText::new(tr(quiet)).size(12.0).color(p.faint));
        }
        // (a merge that is going on is concluded by the commit, once no file is in conflict
        // any more; it has a message of its own where none is typed)
        let left = if repo.merging {
            repo.conflicts_outside.len()
                + repo
                    .changes
                    .files()
                    .iter()
                    .filter(|change| change.kind == notes_core::git::Kind::Conflicted)
                    .count()
        } else {
            0
        };
        let ready = doing.is_none()
            && if repo.merging {
                left == 0
            } else {
                !repo.changes.is_empty() && !form.message.trim().is_empty()
            };
        let keys = field.has_focus()
            && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
        let (mut commit, mut abort) = (false, false);
        ui.horizontal(|ui| {
            let label = if doing == Some(notes_core::git::Doing::Commit) {
                "Committing…"
            } else if repo.merging {
                "Conclude merge"
            } else {
                "Commit"
            };
            commit = ui.add_enabled(ready, egui::Button::new(tr(label))).clicked();
            abort = repo.merging && ui.add_enabled(doing.is_none(), egui::Button::new(tr("Abort merge"))).clicked();
            // (the command, one click away: the agent is asked for a message for these changes)
            if !repo.merging && !repo.changes.is_empty() && !suggestion.asking && crate::icon_btn(ui, "agent", tr("Suggest a commit message (asks the agent)"), false, p) {
                acts.push(Act::Cmd(Command::GitSuggest));
            }
            // (while files are in conflict: the agent's help with them, in a session of its own)
            if repo.merging && left > 0 {
                let ask = ui.add_enabled(agent_can, egui::Button::new(tr("Ask the agent")));
                let ask = if agent_can { ask.on_hover_text(tr("A new session of the agent, which asks before every change.")) } else { ask.on_disabled_hover_text(tr("The agent is not set up, or none of the files in conflict is one it can read and edit.")) };
                if ask.clicked() {
                    acts.push(Act::Cmd(Command::GitConflictChat));
                }
            }
        });
        if (commit || keys) && ready {
            form.note = None;
            form.submitted = Some(form.message.clone());
            acts.push(Act::Cmd(Command::GitCommit {
                message: form.message.clone(),
            }));
        }
        // (asked first: it is the one thing here that takes something away)
        form.abort |= abort;
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        // Below the changed files, what a pull would bring: first what is changed here too,
        // then the rest — each group with its title, where it has files.
        let (clashing, coming): (Vec<&IncomingFile>, Vec<&IncomingFile>) =
            repo.incoming.files().iter().partition(|file| file.clash);
        let groups = [
            ("Changed here and on the remote", clashing),
            ("Incoming", coming),
        ];
        let local = repo.changes.rows();
        let more: usize = groups
            .iter()
            .filter(|(_, files)| !files.is_empty())
            .map(|(_, files)| files.len() + 1)
            .sum();
        // only the rows in sight are laid out: the list may be a long one
        egui::ScrollArea::vertical()
            .id_salt("git")
            .auto_shrink(false)
            .show_rows(ui, ROW, local + more, |ui, rows| {
                for k in rows {
                    let Some(row) = repo.changes.row(k) else {
                        let mut k = k - local;
                        for (title, files) in groups.iter().filter(|(_, files)| !files.is_empty()) {
                            match k {
                                0 => group_row(ui, tr(title), files.len(), p),
                                _ if k <= files.len() => {
                                    let file = files[k - 1];
                                    // what a pull would bring to it is shown in a tab (also of a file
                                    // the remote added, or one deleted here)
                                    if incoming_row(ui, file, p).clicked()
                                        && let Some(rev) = repo.incoming_rev()
                                    {
                                        acts.push(Act::Cmd(Command::Show {
                                            tab: Tab::Diff {
                                                rel: file.rel.clone(),
                                                rev: Some(rev),
                                            },
                                            new_tab: ui.input(|i| i.modifiers.command),
                                        }));
                                    }
                                }
                                _ => {
                                    k -= files.len() + 1;
                                    continue;
                                }
                            }
                            break;
                        }
                        continue;
                    };
                    match row {
                        Row::Group { title, count } => {
                            group_row(ui, crate::i18n::tr(title), count, p)
                        }
                        Row::File { change, .. } => {
                            let r = change_row(ui, change, p);
                            // a file in conflict is marked as settled here, as it is saved
                            if change.kind == notes_core::git::Kind::Conflicted
                                && resolve_button(ui, r.rect, change, doing.is_none(), p)
                            {
                                acts.push(Act::Cmd(Command::GitResolve {
                                    rel: Some(change.rel.clone()),
                                    anyway: false,
                                }));
                            } else if r.clicked()
                                && let Some(act) =
                                    open_change(change, ui.input(|i| i.modifiers.command))
                            {
                                acts.push(act);
                            }
                        }
                    }
                }
            });
    }
}

/// The folder of a screenshot run that its git scenes of what waits on the remote keep
/// their remote in, and what they put aside (`App::shot_sync_step`): gone with the run.
pub(crate) fn shot_side() -> PathBuf {
    std::env::temp_dir().join(format!("nv-shot-git-{}", std::process::id()))
}

/// The folder `from` and all in it, copied to `to` (which is made).
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// The colour of what waits to be pulled, as the chip, the status bar and the dot on the
/// Git icon show it: blue, red where a file it changes is changed here too (`Pal::mark`).
pub(crate) fn behind_colour(clash: bool, p: &Pal) -> Color32 {
    p.mark(if clash {
        notes_core::git::Mark::Clash
    } else {
        notes_core::git::Mark::Incoming
    })
}

impl App {
    /// What the sync chip of the vault bar says, where it says something: how many commits
    /// wait to be pulled — whatever else there is to say —, else that a check of the remote
    /// runs, else that the last one failed. Nothing where there is no repository, nothing
    /// waits and the last check (if any) went well.
    pub(crate) fn chip(&self) -> Option<Chip> {
        let repo = self.core.git.as_ref()?.state().repo()?;
        let sync = self.core.git_sync();
        match repo.upstream.as_ref().map_or(0, |upstream| upstream.behind) {
            0 if sync.checking => Some(Chip::Checking),
            0 => sync
                .failed
                .is_some()
                .then(|| Chip::Failed(sync.said(SystemTime::now()).join("\n"))),
            behind => Some(Chip::Behind(behind, repo.incoming.clashes() > 0)),
        }
    }

    /// How wide the sync chip is (none: it is not shown), for what stands beside it.
    pub(crate) fn chip_width(&self, ui: &egui::Ui) -> f32 {
        match self.chip() {
            Some(Chip::Behind(n, _)) => {
                ui.painter()
                    .layout_no_wrap(format!("↓{n}"), FontId::proportional(12.5), Color32::WHITE)
                    .size()
                    .x
                    + 12.0
            }
            Some(_) => 22.0,
            None => 0.0,
        }
    }

    /// The sync chip of the vault bar: what waits to be pulled (`↓3`, in blue — red where a
    /// file it changes is changed here too), a dim sign while the remote is checked, a dim
    /// `!` where the last check failed (why, on hover). A click opens a small menu: pull,
    /// show the changes, check now. Not drawn where there is nothing to say.
    pub(crate) fn sync_chip(&self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>) {
        let tr = crate::i18n::tr;
        let Some(chip) = self.chip() else { return };
        let (r, resp) =
            ui.allocate_exact_size(Vec2::new(self.chip_width(ui), 22.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 5.0, p.hover);
        }
        let repo = self.core.git.as_ref().and_then(|git| git.state().repo());
        let tip = match &chip {
            Chip::Behind(n, clash) => {
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    format!("↓{n}"),
                    FontId::proportional(12.5),
                    behind_colour(*clash, p),
                );
                let upstream = repo
                    .and_then(|repo| repo.upstream.as_ref())
                    .map_or("", |upstream| upstream.name.as_str());
                let (head, more) = notes_core::git::incoming_said(
                    *n,
                    repo.map_or(0, |repo| repo.incoming.files().len()),
                    repo.map_or(0, |repo| repo.incoming.clashes()),
                    upstream,
                );
                format!("{head}\n{more}")
            }
            Chip::Checking => {
                icons::draw(ui.painter(), r, "sync", p.faint);
                tr("Checking the remote…").to_string()
            }
            Chip::Failed(why) => {
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "!",
                    FontId::proportional(13.0),
                    p.faint,
                );
                why.clone()
            }
        };
        let resp = resp.on_hover_text(tip);
        let idle = self.core.git_doing().is_none();
        let can_pull = repo.is_some_and(|repo| repo.to_pull());
        egui::Popup::menu(&resp).show(|ui| {
            let pull = ui.add_enabled(idle && can_pull, egui::Button::new(tr("Pull")));
            if pull.on_disabled_hover_text(tr(if can_pull { "Something else is being done with the repository. Try again when it is finished." } else { "Commit your changes before you pull." })).clicked() {
                acts.push(Act::Cmd(Command::GitPull));
            }
            if ui.button(tr("Show changes")).clicked() {
                acts.push(Act::RightView(RightView::Git));
            }
            if ui.add_enabled(idle && chip != Chip::Checking, egui::Button::new(tr("Check now"))).clicked() {
                acts.push(Act::Cmd(Command::GitCheck));
            }
        });
    }

    /// The notice of what waits to be pulled (`Effect::GitIncoming`: after the first check
    /// of a visit of the vault, and after one the user asked for): a card at the top right
    /// of the note area, which stays until it is answered or closed — and is not modal.
    /// It waits for a dialog that is open, as git's dialogs do (`git_may_ask`), and is not
    /// drawn over the settings. Pull is the pull of the palette, with all it says; where a
    /// pull cannot begin, what to do first is said in its place. It closes by itself once
    /// nothing waits any more (pulled elsewhere), and with the vault (`GitUi::another_vault`).
    pub(crate) fn incoming_ui(
        &mut self,
        ctx: &egui::Context,
        main: Rect,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) {
        let tr = crate::i18n::tr;
        let repo = self.core.git.as_ref().and_then(|git| git.state().repo());
        let Some((repo, upstream)) = repo.and_then(|repo| {
            Some((
                repo,
                repo.upstream
                    .as_ref()
                    .filter(|upstream| upstream.behind > 0)?,
            ))
        }) else {
            (self.git_ui.incoming, self.git_ui.incoming_due) = (false, false);
            return;
        };
        if self.git_ui.incoming_due && self.git_may_ask() {
            (self.git_ui.incoming, self.git_ui.incoming_due) = (true, false);
        }
        // (kept, not drawn, while a dialog is open: back when it is closed)
        if !self.git_ui.incoming || !self.git_may_ask() {
            return;
        }
        let clashes = repo.incoming.clashes();
        let (head, more) = notes_core::git::incoming_said(
            upstream.behind,
            repo.incoming.files().len(),
            clashes,
            &upstream.name,
        );
        let (can_pull, idle) = (repo.to_pull(), self.core.git_doing().is_none());
        let mut over = false;
        // (below the row of a pane's buttons and its path, at the right)
        egui::Area::new(Id::unique("git incoming"))
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(main.right_top() + Vec2::new(-16.0, 52.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.side)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin {
                        left: 14,
                        right: 8,
                        top: 10,
                        bottom: 12,
                    })
                    .show(ui, |ui| {
                        ui.set_width(330.0);
                        ui.horizontal(|ui| {
                            ui.label(bold(
                                RichText::new("↓")
                                    .size(16.0)
                                    .color(behind_colour(clashes > 0, p)),
                            ));
                            ui.label(bold(RichText::new(&head).size(14.5)));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                over |= icon_btn(ui, "close", tr("Close"), false, p);
                            });
                        });
                        ui.label(RichText::new(&more).size(12.5).color(p.muted));
                        ui.add_space(8.0);
                        if !can_pull {
                            ui.label(
                                RichText::new(tr("Commit your changes before you pull."))
                                    .size(12.5)
                                    .color(p.muted),
                            );
                            ui.add_space(4.0);
                        }
                        ui.horizontal(|ui| {
                            if can_pull
                                && ui
                                    .add_enabled(
                                        idle,
                                        egui::Button::new(
                                            RichText::new(tr("Pull")).color(Color32::WHITE),
                                        )
                                        .fill(p.accent),
                                    )
                                    .clicked()
                            {
                                acts.push(Act::Cmd(Command::GitPull));
                                over = true;
                            }
                            if ui.button(tr("Show changes")).clicked() {
                                acts.push(Act::RightView(RightView::Git));
                                over = true;
                            }
                        });
                    });
            });
        if over {
            self.git_ui.incoming = false;
        }
    }
}

/// A file a pull would change, below the groups of changed files: `↕` and its name in red
/// where it is changed here too, else `↓` in blue; its folder after it, muted, and what
/// the pull does to it at the right (`Coming::letter`).
fn incoming_row(ui: &mut egui::Ui, file: &IncomingFile, p: &Pal) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, 6.0, p.hover.gamma_multiply(0.6));
    }
    let painter = ui.painter().with_clip_rect(r);
    let colour = behind_colour(file.clash, p);
    painter.text(
        Pos2::new(r.left() + 10.0, r.center().y),
        Align2::CENTER_CENTER,
        if file.clash { "↕" } else { "↓" },
        FontId::proportional(14.0),
        colour,
    );
    let name = file.rel.file_name().unwrap_or_default().to_string_lossy();
    let name = painter.text(
        Pos2::new(r.left() + 24.0, r.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(14.0),
        colour,
    );
    if let Some(folder) = file
        .rel
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        painter.text(
            Pos2::new(name.right() + 8.0, r.center().y),
            Align2::LEFT_CENTER,
            notes_core::paths::rel_str(folder),
            FontId::proportional(12.0),
            p.faint,
        );
    }
    painter.text(
        Pos2::new(r.right() - 8.0, r.center().y),
        Align2::RIGHT_CENTER,
        file.kind.letter(),
        FontId::monospace(12.0),
        p.faint,
    );
    resp
}

/// The title of a group of changed files, with how many it has.
fn group_row(ui: &mut egui::Ui, title: &str, count: usize, p: &Pal) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
    let painter = ui.painter().with_clip_rect(r);
    let title = painter.text(
        Pos2::new(r.left() + 2.0, r.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(12.5),
        p.muted,
    );
    painter.text(
        Pos2::new(title.right() + 8.0, r.center().y),
        Align2::LEFT_CENTER,
        count.to_string(),
        FontId::proportional(12.5),
        p.faint,
    );
}

/// A changed file: the letter of its change and its name in the colour of the change
/// (`Pal::git`), and the folder it is in after them, muted.
fn change_row(ui: &mut egui::Ui, change: &FileChange, p: &Pal) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, 6.0, p.hover.gamma_multiply(0.6));
    }
    let painter = ui.painter().with_clip_rect(r);
    let colour = p.git(change.kind);
    painter.text(
        Pos2::new(r.left() + 10.0, r.center().y),
        Align2::CENTER_CENTER,
        change.kind.letter(),
        FontId::monospace(13.0),
        colour,
    );
    let name = change.rel.file_name().unwrap_or_default().to_string_lossy();
    let name = painter.text(
        Pos2::new(r.left() + 24.0, r.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(14.0),
        colour,
    );
    if let Some(folder) = change
        .rel
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        painter.text(
            Pos2::new(name.right() + 8.0, r.center().y),
            Align2::LEFT_CENTER,
            notes_core::paths::rel_str(folder),
            FontId::proportional(12.0),
            p.faint,
        );
    }
    resp
}

/// "Mark resolved", at the right of the row `row` of a file in conflict: whether it was
/// pressed (not while git is at something: `ready`).
fn resolve_button(ui: &mut egui::Ui, row: Rect, change: &FileChange, ready: bool, p: &Pal) -> bool {
    let text = ui.painter().layout_no_wrap(
        crate::i18n::tr("Mark resolved").to_string(),
        FontId::proportional(12.0),
        if ready { p.text } else { p.faint },
    );
    let r = Rect::from_min_max(
        Pos2::new(row.right() - text.size().x - 14.0, row.top() + 3.0),
        Pos2::new(row.right() - 2.0, row.bottom() - 3.0),
    );
    let resp = ui.interact(
        r,
        ui.scope_id().with(("resolve", &change.rel)),
        Sense::click(),
    );
    ui.painter().rect(
        r,
        5.0,
        if resp.hovered() && ready {
            p.hover
        } else {
            p.side
        },
        Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(r.center() - text.size() / 2.0, text, p.text);
    resp.clicked() && ready
}

/// A commit of a file's history: the first line of its message, and under it when it was
/// made, by whom, and its short name.
fn commit_row(ui: &mut egui::Ui, commit: &Commit, p: &Pal) -> egui::Response {
    let (r, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), COMMIT_ROW), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, 6.0, p.hover.gamma_multiply(0.6));
    }
    let painter = ui.painter().with_clip_rect(r);
    painter.text(
        Pos2::new(r.left() + 6.0, r.top() + 12.0),
        Align2::LEFT_CENTER,
        &commit.summary,
        FontId::proportional(14.0),
        p.text,
    );
    let when = painter.text(
        Pos2::new(r.left() + 6.0, r.top() + 29.0),
        Align2::LEFT_CENTER,
        commit.date(),
        FontId::proportional(12.0),
        p.muted,
    );
    let who = painter.text(
        Pos2::new(when.right() + 8.0, r.top() + 29.0),
        Align2::LEFT_CENTER,
        &commit.author,
        FontId::proportional(12.0),
        p.muted,
    );
    painter.text(
        Pos2::new(who.right() + 8.0, r.top() + 29.0),
        Align2::LEFT_CENTER,
        &commit.short,
        FontId::monospace(11.5),
        p.faint,
    );
    resp
}

/// How a comparison is drawn: its font, how wide its line numbers stand, and the colours.
struct Look<'a> {
    font: FontId,
    number: f32,
    p: &'a Pal,
}

/// The colour of a line of a comparison by its side, and what is behind it (none: the page).
fn side_colours(side: Side, p: &Pal) -> (Color32, Option<Color32>) {
    match side {
        Side::Added => (p.added, Some(p.tint(p.added))),
        Side::Removed => (p.deleted, Some(p.tint(p.deleted))),
        Side::Context => (p.text, None),
    }
}

/// The header of a stretch of changes, over the whole row.
fn hunk_row(painter: &egui::Painter, r: Rect, header: &str, look: &Look) {
    painter.rect_filled(r, 0.0, look.p.code_bg);
    painter.text(
        Pos2::new(r.left() + 12.0, r.center().y),
        Align2::LEFT_CENTER,
        header,
        look.font.clone(),
        look.p.muted,
    );
}

fn number(painter: &egui::Painter, right: f32, y: f32, n: Option<u32>, look: &Look) {
    if let Some(n) = n {
        painter.text(
            Pos2::new(right - 8.0, y),
            Align2::RIGHT_CENTER,
            n,
            look.font.clone(),
            look.p.faint,
        );
    }
}

/// A text of a comparison at `x`, in the middle of the row `r`: how wide it is, as laid out.
fn text_at(
    painter: &egui::Painter,
    r: Rect,
    x: f32,
    text: &str,
    colour: Color32,
    look: &Look,
) -> f32 {
    let galley = painter.layout_no_wrap(text.to_string(), look.font.clone(), colour);
    let wide = galley.size().x;
    painter.galley(
        Pos2::new(x, r.center().y - galley.size().y / 2.0),
        galley,
        colour,
    );
    wide
}

/// Git's remark under a line that ends its file without a line end.
fn no_newline(painter: &egui::Painter, r: Rect, x: f32, look: &Look) -> f32 {
    text_at(
        painter,
        r,
        x,
        crate::i18n::tr("No newline at end of file"),
        look.p.faint,
        look,
    )
}

/// A row of a comparison in one column: the numbers of the line as it was and as it is,
/// its sign, and its text in the colour of its side on a tint of that colour. How wide its
/// text is.
fn unified_row(
    painter: &egui::Painter,
    r: Rect,
    diff: &FileDiff,
    row: DiffRow,
    look: &Look,
) -> f32 {
    let text = r.left() + 2.0 * look.number + 20.0;
    let at = match row {
        DiffRow::Hunk(at) => {
            hunk_row(painter, r, diff.header(at), look);
            return 0.0;
        }
        DiffRow::NoNewline => return no_newline(painter, r, text, look),
        DiffRow::Line(at) => at,
    };
    let line = diff.line(at);
    let (colour, behind) = side_colours(line.side, look.p);
    if let Some(behind) = behind {
        painter.rect_filled(r, 0.0, behind);
    }
    let y = r.center().y;
    number(painter, r.left() + look.number, y, line.old, look);
    number(painter, r.left() + 2.0 * look.number, y, line.new, look);
    let sign = match line.side {
        Side::Added => "+",
        Side::Removed => "-",
        Side::Context => "",
    };
    painter.text(
        Pos2::new(r.left() + 2.0 * look.number + 4.0, y),
        Align2::LEFT_CENTER,
        sign,
        look.font.clone(),
        colour,
    );
    text_at(painter, r, text, &line.text, colour, look)
}

/// One side of a row of a comparison side by side (`removed`: the left one, the file as it
/// was): its line with its number, or nothing where that side has none. How wide its text is.
fn split_row(
    painter: &egui::Painter,
    r: Rect,
    diff: &FileDiff,
    row: DiffPair,
    removed: bool,
    look: &Look,
) -> f32 {
    let text = r.left() + look.number + 4.0;
    let at = match row {
        DiffPair::Hunk(at) => {
            // (the header stands on the left, its band goes through both)
            hunk_row(painter, r, if removed { diff.header(at) } else { "" }, look);
            return 0.0;
        }
        DiffPair::NoNewline { was, is } => {
            return if (removed && was) || (!removed && is) {
                no_newline(painter, r, text, look)
            } else {
                0.0
            };
        }
        DiffPair::Lines(was, is) => {
            if removed {
                was
            } else {
                is
            }
        }
    };
    let Some(line) = at.map(|at| diff.line(at)) else {
        return 0.0;
    };
    // (a line that did not change is on both sides, and in no colour)
    let side = if line.side == Side::Context {
        Side::Context
    } else if removed {
        Side::Removed
    } else {
        Side::Added
    };
    let (colour, behind) = side_colours(side, look.p);
    if let Some(behind) = behind {
        painter.rect_filled(r, 0.0, behind);
    }
    number(
        painter,
        r.left() + look.number,
        r.center().y,
        if removed { line.old } else { line.new },
        look,
    );
    text_at(painter, r, text, &line.text, colour, look)
}
