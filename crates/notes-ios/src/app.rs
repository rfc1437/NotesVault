//! The object Swift holds: `NotesApp`. It owns nothing of the core but the way to its thread
//! (`crate::thread`): each call sends a closure there and waits for its answer. Calls are
//! short, as the same calls are on the UI thread of the window; what takes long is a
//! worker's, and tells of itself through the listener.
use crate::base::{self, BaseOp, BaseView};
use crate::canvas::{self, CanvasOp, CanvasView, Point};
use crate::command::{Command, rel as path};
use crate::content::{self, Picture, TextFile};
use crate::data::{
    self, Candidate, Note, NoteEmbed, PaletteRow, Pool, Prefs, SearchHit, Shortcut, Snapshot,
    SourceMark, Tabs, TagCount, TreeRow, VaultRow,
};
use crate::edit::{self, EditOp, Edited, Key, Offer};
use crate::git::{self, GitConflicts, GitDiff, GitLog, GitProgress, GitSignIn, GitView};
use crate::graph::{self, Graph};
use crate::thread::{self, Host, Listener, Msg, turn};
use notes_core::command::Command as CoreCommand;
use notes_core::md::{doc, fold_end, foldable};
use notes_core::paths::rel_str;
use notes_core::workspace::{Tab, tab_title};
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread::{JoinHandle, ThreadId};

/// What a call says where the core's thread is gone: it panicked (the panic is on
/// stderr). Nothing of the core can be asked any more, and no call waits for it.
const GONE: &str = "notes-ios: the core's thread has ended; see its panic above";

/// The app, as far as it is Rust: the core on a thread of its own, the vault it has open,
/// its tabs, and what Swift is told and can ask of them.
///
/// Every method may be called from any thread, and returns once the core has done what
/// was asked and the listener was told what came of it. Three methods ask nothing of the
/// core and are plain functions of what they are handed (`source_marks`, `key`, `format`):
/// they run on the caller's thread, make no turn of the core's, and work also where the
/// core's thread is gone. The listener is called on the
/// core's thread: it hands the effects on and returns (`Listener`). A call made from
/// inside the listener is taken at once, on that thread.
///
/// Dropping the app saves what is pending and ends the thread. If the core's thread
/// panics, every call panics as well, at once and from then on: none hangs.
#[derive(uniffi::Object)]
pub struct NotesApp {
    tx: Sender<Msg>,
    core: ThreadId,
    thread: Option<JoinHandle<()>>,
}

impl NotesApp {
    /// `f` on the core's thread, with the core; its answer, once the turn is over
    /// (`thread::turn`: the tick made, the listener told).
    pub(crate) fn call<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Host) -> R + Send + 'static,
    ) -> R {
        // (from inside the listener: this is the core's thread, and the core is free)
        if std::thread::current().id() == self.core {
            return turn(f);
        }
        let (reply, answer) = mpsc::channel();
        let sent = self.tx.send(Msg::Call(Box::new(move || {
            let _ = reply.send(turn(f));
        })));
        // (a thread that panicked dropped the call, and with it the way to answer)
        match sent.ok().and_then(|()| answer.recv().ok()) {
            Some(answer) => answer,
            None => panic!("{GONE}"),
        }
    }
}

#[uniffi::export]
impl NotesApp {
    /// Start the core: its settings are kept in `data_dir` (Application Support of the
    /// app's container), its vaults are the folders in `documents_dir` (Documents). The
    /// vault open last is opened with its tabs. Returns once that is done; `listener` has
    /// been told what came of it by then, and is told all that follows.
    ///
    /// One app per program: the folders are named once (`settings::name_data_dir`).
    #[uniffi::constructor]
    pub fn new(
        data_dir: String,
        documents_dir: String,
        listener: Box<dyn Listener>,
    ) -> Arc<NotesApp> {
        // (before the core's thread, and with it the first that could use libgit2)
        crate::start();
        let (tx, rx) = mpsc::channel();
        let (started, start) = mpsc::channel();
        let wakes = tx.clone();
        let thread = std::thread::Builder::new()
            .name("notes-core".into())
            .spawn(move || {
                thread::run(
                    data_dir.into(),
                    documents_dir.into(),
                    listener,
                    wakes,
                    rx,
                    started,
                )
            })
            .expect("the core's thread starts");
        if start.recv().is_err() {
            panic!("{GONE}");
        }
        Arc::new(NotesApp {
            tx,
            core: thread.thread().id(),
            thread: Some(thread),
        })
    }

    /// Run a command. What came of it is told to the listener, before this returns.
    pub fn run(&self, command: Command) {
        self.call(move |host| host.run(command));
    }

    /// The app leaves the foreground, and may be ended without another word: everything
    /// is saved at once, the edits, the tabs and the settings. An edit that cannot be
    /// written (a conflict about its file waits for an answer) is kept in a copy beside
    /// the file. Call it inside a background task, and wait for it.
    pub fn background(&self) {
        self.call(Host::save_at_once);
    }

    /// The app is in the foreground again. Nothing but the app writes its vaults, so
    /// there is nothing to take in: the core looks at what is due, as after every call.
    pub fn foreground(&self) {
        self.call(|_| ());
    }

    // ---------- vaults ----------

    /// The vaults the app knows (`Command::CreateVault`, `SwitchVault`, `ForgetVault`),
    /// and the folders in Documents that are none yet (`VaultRow::known`).
    pub fn vaults(&self) -> Vec<VaultRow> {
        self.call(|host| data::vaults(host))
    }

    // ---------- the workspace ----------

    /// The rows of the file tree that are in sight.
    pub fn tree(&self) -> Vec<TreeRow> {
        self.call(|host| data::tree(host))
    }

    /// Close the folder `rel` of the file tree, or open it. Kept with the tabs of the vault.
    pub fn toggle_folder(&self, rel: String) {
        self.call(move |host| {
            let folder = path(&rel);
            let closed = &mut host.core.ws.collapsed;
            if !closed.remove(&folder) && host.core.vault.folders.contains(&folder) {
                closed.insert(folder);
            }
        });
    }

    /// The tabs of the open vault.
    pub fn tabs(&self) -> Tabs {
        self.call(|host| data::tabs(host))
    }

    /// The bookmarked files of the open vault, in the order they were marked
    /// (`Command::ToggleBookmark`): each by the name a tab shows it under, and the file.
    pub fn bookmarks(&self) -> Vec<Candidate> {
        self.call(|host| {
            host.core
                .marks()
                .into_iter()
                .map(|p| Candidate {
                    name: tab_title(&Tab::of_file(p.clone())),
                    rel: rel_str(&p),
                })
                .collect()
        })
    }

    /// The command palette's list for what was typed, the best match first.
    pub fn palette(&self, query: String) -> Vec<PaletteRow> {
        self.call(move |host| data::palette(host, &query))
    }

    /// The commands that are on a key of a keyboard that is attached, whatever is shown
    /// (`command::catalogue` and the app's own): for the list the system shows while the
    /// command key is held. The editor has its own (`edit_commands`).
    pub fn shortcuts(&self) -> Vec<Shortcut> {
        self.call(|_| crate::data::shortcuts())
    }

    /// The link that opens the file `rel` of the open vault from anywhere
    /// (`Core::uri_for`): `notesvault://open?vault=…&file=…&exact=…`.
    pub fn uri_for(&self, rel: String) -> String {
        self.call(move |host| host.core.uri_for(&path(&rel)))
    }

    /// Follow a `notesvault://` link the system handed over, as the window does: its vault
    /// is opened where the app knows it, then its file is shown, a note made or today's
    /// note opened. What could not be done is told to the listener. A link that asks for a
    /// search hands back what to look for; a text that is no such link does nothing.
    pub fn follow_link(&self, uri: String) -> Option<String> {
        self.call(move |host| crate::data::follow_link(host, &uri))
    }

    /// The folders the file or folder `from` can be moved into, for what was typed: not
    /// the one it is in, nor itself or what is inside it.
    pub fn move_targets(&self, from: String, query: String) -> Vec<Candidate> {
        self.call(move |host| data::move_targets(host, &path(&from), &query))
    }

    /// What a picker lists for what was typed, the best match first, at most 60.
    pub fn candidates(&self, pool: Pool, query: String) -> Vec<Candidate> {
        self.call(move |host| data::candidates(host, pool, &query))
    }

    /// The notes a search finds, each with its matching lines.
    pub fn search(&self, query: String) -> Vec<SearchHit> {
        self.call(move |host| data::search(host, &query))
    }

    /// Every tag of the vault with the number of notes that carry it (`tagged` lists them).
    pub fn tags(&self) -> Vec<TagCount> {
        self.call(|host| data::tags(host))
    }

    /// The notes that carry the tag `tag` (`#tag`), in their properties or their text,
    /// each with its lines that write it.
    pub fn tagged(&self, tag: String) -> Vec<SearchHit> {
        self.call(move |host| data::tagged(host, &tag))
    }

    /// The notes that name the note at `rel` without linking to it. Every note of the
    /// vault is read for it: asked for where it is shown, off the main thread.
    pub fn mentions(&self, rel: String) -> Vec<Candidate> {
        self.call(move |host| data::mentions(host, &path(&rel)))
    }

    // ---------- a note ----------

    /// The note at `rel` as it is shown; none where the vault has no such note.
    pub fn note(&self, rel: String) -> Option<Note> {
        self.call(move |host| data::note(host, &path(&rel), true))
    }

    /// The note at `rel` after it was typed into: as `note` gives it, but with no
    /// backlinks, which typing in it does not change and every keystroke would pay for.
    pub fn note_typed(&self, rel: String) -> Option<Note> {
        self.call(move |host| data::note(host, &path(&rel), false))
    }

    /// The note at `rel` as another note shows it in place (`BlockKind::Embed`): without
    /// its front matter, or its section `fragment` alone. None: no such note.
    pub fn note_embed(&self, rel: String, fragment: Option<String>) -> Option<NoteEmbed> {
        self.call(move |host| data::note_embed(host, &path(&rel), fragment.as_deref()))
    }

    /// What an editor of the source marks in `text` (headings, links, code, tags). A
    /// plain function of the text: run on the caller's thread, not the core's.
    pub fn source_marks(&self, text: String) -> Vec<SourceMark> {
        data::source_marks(&text)
    }

    /// Fold what is below line `line` of the note, or show it again. A line that folds
    /// nothing (`Note::foldable`) is left alone.
    pub fn toggle_fold(&self, rel: String, line: u32) {
        self.call(move |host| {
            let (rel, line) = (path(&rel), line as usize);
            // (a callout is closed and opened by a fold on its line as well)
            let can = host.core.vault.note(&rel).is_some_and(|n| {
                let lines: Vec<&str> = n.text.split('\n').collect();
                fold_end(&lines, line) > line + 1
                    || doc::parse(&lines, 0)
                        .iter()
                        .any(|b| b.line == line && matches!(b.kind, doc::Kind::Callout { .. }))
            });
            let folds = host.folds.entry(rel).or_default();
            match folds.iter().position(|l| *l == line) {
                Some(i) => {
                    folds.remove(i);
                }
                None if can => folds.push(line),
                None => {}
            }
        });
    }

    /// Fold all that folds in the note (`folded`), or nothing.
    pub fn fold_all(&self, rel: String, folded: bool) {
        self.call(move |host| {
            let rel = path(&rel);
            let all = host
                .core
                .vault
                .note(&rel)
                .filter(|_| folded)
                .map(|n| foldable(&n.text.split('\n').collect::<Vec<_>>()))
                .unwrap_or_default();
            host.folds.insert(rel, all);
        });
    }

    /// The files that changed on disk and here at once, in the order they were noticed
    /// (`Effect::Conflict`): each waits for its answer, and is not saved before.
    pub fn conflicts(&self) -> Vec<String> {
        self.call(|host| {
            host.core
                .vault
                .conflicts()
                .iter()
                .map(|p| rel_str(p))
                .collect()
        })
    }

    /// The answer to the conflict about `rel`: take what the file holds now (`reload`), or
    /// keep what was typed here and write it over the file.
    pub fn answer_conflict(&self, rel: String, reload: bool) {
        self.call(move |host| {
            let fx = host
                .core
                .vault
                .answer_conflict(&path(&rel), reload, &mut host.docs);
            let fx = host.core.settle(fx, &mut host.docs);
            host.take_in(fx);
        });
    }

    /// The snapshots of the note, newest first (file recovery).
    pub fn snapshots(&self, rel: String) -> Vec<Snapshot> {
        self.call(move |host| data::snapshots(host, &path(&rel)))
    }

    /// The text of a snapshot (`Snapshot::id`), to show and to put back
    /// (`Command::RestoreSnapshot`); none where it is gone.
    pub fn snapshot_text(&self, rel: String, id: String) -> Option<String> {
        self.call(move |host| data::snapshot_text(host, &path(&rel), &id))
    }

    // ---------- a canvas ----------
    //
    // The canvas a tab shows (`Command::Open`, `Command::NewCanvas`) is held with the core.
    // Places and sizes are in the units of the board, as its file has them.

    /// The canvas at `rel` as it is drawn at `zoom` (how large the board is shown: how far
    /// an arrow bends does not grow with the board); none where no tab shows one there.
    pub fn canvas(&self, rel: String, zoom: f32) -> Option<CanvasView> {
        self.call(move |host| canvas::canvas(host, &path(&rel), zoom))
    }

    /// Change the canvas at `rel`: the id of the card or arrow that was made, where one
    /// was. What changed of the document is saved shortly after the last change, and at
    /// once when the app leaves the foreground (`background`).
    pub fn canvas_do(&self, rel: String, op: CanvasOp) -> Option<String> {
        self.call(move |host| canvas::apply(host, &path(&rel), op))
    }

    /// The card at this place of the board, as its place in `CanvasView::cards`: of cards over
    /// each other the one drawn last, a group only by the strip at its top.
    pub fn canvas_card_at(&self, rel: String, at: Point) -> Option<u32> {
        self.call(move |host| canvas::card_at(host, &path(&rel), at))
    }

    /// The id of the arrow that passes this place of the board no further away than
    /// `within`, on a board shown at `zoom`: of several the one drawn last.
    pub fn canvas_arrow_at(
        &self,
        rel: String,
        at: Point,
        zoom: f32,
        within: f32,
    ) -> Option<String> {
        self.call(move |host| canvas::arrow_at(host, &path(&rel), at, zoom, within))
    }

    // ---------- a base ----------
    //
    // The base a tab shows (`Command::Open`, `Command::NewBase`) is held with the core, and
    // with it what is shown of it: the view, the search, the selected cells, the open cell
    // and the history of the property changes made in it.

    /// The base at `rel` as it is shown: its view, with its rows; none where no tab shows
    /// one there.
    pub fn base(&self, rel: String) -> Option<BaseView> {
        self.call(move |host| base::base(host, &path(&rel)))
    }

    /// Do something to the base at `rel`, and to the notes it shows. The text that was
    /// copied, where a key copied some (`BaseKey::Copy`).
    pub fn base_do(&self, rel: String, op: BaseOp) -> Option<String> {
        self.call(move |host| base::apply(host, &path(&rel), op))
    }

    /// The rows of the view shown of the base at `rel` as CSV, or (`markdown`) as a
    /// Markdown table: text for the app to hand on (a file, the clipboard, another app).
    pub fn base_export(&self, rel: String, markdown: bool) -> Option<String> {
        self.call(move |host| base::export(host, &path(&rel), markdown))
    }

    /// A base inside the note `note`, of the YAML `source` (`BlockKind::Base`, or
    /// `doc_text` of the base file an embed names): its view named `view` (none, or no
    /// such name: the first), with `search` looked for in its rows. Read only: its files
    /// open, nothing is edited.
    pub fn embedded_base(
        &self,
        note: String,
        source: String,
        view: Option<String>,
        search: String,
    ) -> BaseView {
        self.call(move |host| base::embedded(host, &path(&note), &source, view.as_deref(), &search))
    }

    /// The text of the canvas or base at `rel`: where a tab shows it and a change of it is
    /// not saved yet, as it will be written; else as the tab read it, else as it is on disk
    /// (one embedded in a note). None where it cannot be read.
    pub fn doc_text(&self, rel: String) -> Option<String> {
        self.call(move |host| {
            let rel = path(&rel);
            let pending =
                host.core.vault.dirty().contains_key(&rel) && !canvas::unreadable(host, &rel);
            pending
                .then(|| notes_core::vault::Docs::text(&host.docs, &rel))
                .flatten()
                .or_else(|| host.core.vault.doc_text(&rel))
        })
    }

    // ---------- files that are no notes ----------
    //
    // What a file is, and with that which view shows it, says `file_kind` (and
    // `BlockKind::Embed` of an embed). The views of the system read a file themselves
    // (`file_path`); what the core formats or decodes comes as data (`text_file`, `picture`).

    /// Where the file `rel` of the open vault is, for a view of the system that reads it
    /// itself (PDFKit, ImageIO, AVFoundation, Quick Look, the share sheet): its absolute
    /// path, every link on the way followed (a link inside the vault gives the path of the
    /// file it leads to). None where there is no such file in the open vault: also where
    /// `rel` leads out of the vault as it is written, or through a link in it. Asked for
    /// when the file is shown, not kept: the folder of the app is another after a restore.
    pub fn file_path(&self, rel: String) -> Option<String> {
        self.call(move |host| content::at(host, &path(&rel)))
            .and_then(|at| at.to_str().map(str::to_owned))
    }

    /// The text or data file `rel` (`FileKind::Text`) as it is shown: formatted or as a
    /// table (`formatted`) where it has such a view (`TextDoc::views`), else as it is in
    /// the file. Of a long file its first megabytes (`Pref::ViewTextMb`); `whole` reads on,
    /// as far as a file is read at all (64 MB). None: no such file in the open vault, or
    /// none that is shown as text.
    pub fn text_file(&self, rel: String, formatted: bool, whole: bool) -> Option<TextFile> {
        self.call(move |host| content::text_file(host, &path(&rel), formatted, whole))
    }

    /// The picture `rel` as pixels, where the system does not read its file
    /// (`FileKind::Pixels`, `FileKind::Svg`): its longer side `max_px` pixels at most, and
    /// 4096 at most whatever is asked for. An SVG is drawn at that size (ask again for a
    /// larger one); another picture is made smaller, never larger. None: no such file in
    /// the open vault, or none of these kinds.
    ///
    /// The file is found on the core's thread and read and drawn on the caller's: call it
    /// off the main thread, a large picture takes a moment.
    pub fn picture(&self, rel: String, max_px: u32) -> Option<Picture> {
        let rel = path(&rel);
        let at = {
            let rel = rel.clone();
            self.call(move |host| content::at(host, &rel))?
        };
        Some(match content::picture(&rel, &at, max_px)? {
            Ok(pixels) => pixels,
            Err(why) => self.call(move |_| content::unreadable(why)),
        })
    }

    /// A file from outside becomes an attachment of the open vault, as in the window
    /// (`docs/editing/attachments.md`): `path` (anywhere: a file a picker or a drop handed
    /// over, copied to a temporary place) is copied into the folder for new attachments
    /// under its own name, or the next that is free (`Vault::attach`); `pasted`: the file
    /// is a PNG from the pasteboard and gets the name of a pasted picture
    /// (`Vault::save_pasted`). The embed that shows it, for the editor to insert at the
    /// cursor. None where it could not be added: the listener is told why. The source is
    /// left as it is (the caller removes its temporary file).
    ///
    /// The copy is made on the core's thread: call it off the main thread for a large file.
    pub fn attach(&self, path: String, pasted: bool) -> Option<String> {
        self.call(move |host| {
            let from = std::path::Path::new(&path);
            if !pasted {
                let (embed, fx) = host.core.vault.attach(from, &mut host.docs);
                host.take_in(fx);
                return embed;
            }
            let (rel, fx) = host.core.vault.save_pasted(|| std::fs::read(from));
            host.take_in(fx);
            let rel = rel?;
            // (listed, so that the link names it as briefly as it may)
            let fx = host.core.rescan(&mut host.docs);
            host.take_in(fx);
            Some(format!("![[{}]]", host.core.vault.link_to(&rel)))
        })
    }

    // ---------- the graph ----------

    /// The graph of the notes (`Command::ShowGraph`) after `steps` more steps of its
    /// forces (0: as it stands; one call makes 64 at most). Called once a frame while it
    /// is shown and not settled. Its dots stay where they stand from call to call, also
    /// when notes come, go or are renamed.
    pub fn graph_step(&self, steps: u32) -> Graph {
        self.call(move |host| graph::step(host, steps))
    }

    // ---------- git ----------
    //
    // What git does is begun by a command and told through the listener; these say where
    // it stands. None of them waits for git.

    /// The repository the vault is in: its branch and remote, and its changed files. Asked
    /// again after `Effect::GitChanged`.
    pub fn git(&self) -> GitView {
        self.call(|host| git::view(host))
    }

    /// What git is doing now, and how far a transfer is; none: nothing. Asked again after
    /// `Effect::GitProgress`.
    pub fn git_progress(&self) -> Option<GitProgress> {
        self.call(|host| git::progress(host))
    }

    /// The files the merge that is going on left in conflict; none: no merge is going on.
    pub fn git_conflicts(&self) -> Option<GitConflicts> {
        self.call(|host| git::conflicts(host))
    }

    /// The history of the file at `rel`, for a view that shows it: read where git holds
    /// another file's or the repository has changed since (`GitLog::reading`, then
    /// `Effect::GitChanged`), a page at a time (`Command::GitLogMore`). Asked again after
    /// each `Effect::GitChanged` for as long as it is shown. None: the vault is in no
    /// repository that was read.
    pub fn git_log(&self, rel: String) -> Option<GitLog> {
        self.call(move |host| {
            let rel = path(&rel);
            if host.core.git_log_due(&rel) {
                let fx = host
                    .core
                    .run(CoreCommand::GitLog(rel.clone()), &mut host.docs);
                host.take_in(fx);
            }
            git::log(host, &rel)
        })
    }

    /// What changed in the file at `rel`, for the tab that shows it (`TabKind::Diff`:
    /// `Command::ShowDiff`, `Command::GitChanges`): read where it was not yet, or before
    /// the file or the repository changed (`GitDiff::reading`, then `Effect::GitChanged`).
    /// Asked again after each `Effect::GitChanged` for as long as the tab is shown. None:
    /// the vault is in no repository that was read.
    pub fn git_diff(&self, rel: String, rev: Option<String>) -> Option<GitDiff> {
        self.call(move |host| {
            let rel = path(&rel);
            if host.core.git_diff_due(&rel, rev.as_deref()) {
                let fx = host.core.run(
                    CoreCommand::GitDiff {
                        rel: rel.clone(),
                        rev: rev.clone(),
                    },
                    &mut host.docs,
                );
                host.take_in(fx);
            }
            git::diff(host, &rel, rev.as_deref())
        })
    }

    /// The sign-ins that are kept for git remotes, by their hosts: never what signs in
    /// (`Command::GitSignOut`, `Command::VaultSignOut`).
    pub fn git_signins(&self) -> Vec<GitSignIn> {
        self.call(|host| git::signins(host))
    }

    // ---------- settings ----------

    /// The preferences as they are (`Command::SetPref`).
    pub fn prefs(&self) -> Prefs {
        self.call(|host| data::prefs(host))
    }

    // ---------- editing ----------
    //
    // For a text view: it hands in the text it holds (a note, or the lines of a block)
    // and its cursor in UTF-16 units, shows what comes back, and tells the core what the
    // note holds now (`Command::SetText`). `typed`, `offer` and `take` ask the core (the
    // preferences, the link names of the vault) and go through its thread as every call;
    // `key` and `format` are plain functions of the text, run on the caller's thread.

    /// After a character was typed, the cursor behind it: curly quotes, em dashes and
    /// replacements like (c) → ©, as the preferences say. None: the text stays as it is.
    pub fn typed(&self, text: String, cursor: u32) -> Option<Edited> {
        self.call(move |host| {
            let s = &host.core.stored;
            edit::typed(
                text,
                cursor,
                (s.smart_quotes, s.smart_dashes, s.text_replace),
            )
        })
    }

    /// Before the text view acts on Enter, Tab or Shift+Tab with nothing selected: what
    /// the key does to a list, a task or a quote. None: the key is the text view's. A
    /// plain function of the text: run on the caller's thread, not the core's.
    pub fn key(&self, text: String, cursor: u32, key: Key) -> Option<Edited> {
        edit::key(text, cursor, key)
    }

    /// What can be completed at the cursor: a link after `[[`, a slash command after a `/`,
    /// a tag of the vault after a `#`.
    pub fn offer(&self, text: String, cursor: u32) -> Option<Offer> {
        self.call(move |host| {
            edit::offer(&text, cursor, &host.core.vault.link_names(), || {
                host.core.vault.tag_names()
            })
            .map(|(_, shown)| shown)
        })
    }

    /// Take entry `index` of what `offer` lists for this text and cursor.
    pub fn take(&self, text: String, cursor: u32, index: u32) -> Option<Edited> {
        self.call(move |host| {
            edit::take(text, cursor, index, &host.core.vault.link_names(), || {
                host.core.vault.tag_names()
            })
        })
    }

    /// A Format or Insert action on what is selected (`start` to `end`). A plain
    /// function of the text: run on the caller's thread, not the core's.
    pub fn format(&self, text: String, start: u32, end: u32, op: EditOp) -> Edited {
        edit::format(text, start, end, op)
    }
}

impl Drop for NotesApp {
    /// The thread is told to end, and waited for: it saves what is pending first
    /// (`thread::run`). Not waited for where this is the core's thread itself (the last
    /// hold on the app was let go of inside the listener): it ends after this turn.
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Quit);
        if let Some(thread) = self.thread.take()
            && std::thread::current().id() != self.core
        {
            let _ = thread.join();
        }
    }
}
