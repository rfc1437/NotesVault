//! What the app can ask of the core (`Command`) and what it is told came of it (`Effect`),
//! as Swift has them: the core's own (`notes_core::command::Command`,
//! `notes_core::vault::Effect`) with paths as text and places in UTF-16 units.
//!
//! Not every command of the core is one here. The agent's and the scripts' are none, and
//! never will be: there is no way to say them from Swift. Those of git come with git (N4 of
//! IPHONEPLAN.md). What is done to an open canvas or base is no command: `crate::canvas`,
//! `crate::base`.
use crate::offsets::byte_of;
use crate::thread::Host;
use notes_core::command::Command as CoreCommand;
use notes_core::i18n::tr;
use notes_core::paths::rel_str;
use notes_core::props;
use notes_core::settings::Pref as CorePref;
use notes_core::vault::Effect as CoreEffect;
use notes_core::workspace::Mode as CoreMode;
use std::path::{Path, PathBuf};

/// How a note is shown (`notes_core::workspace::Mode`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Live,
    Source,
    Reading,
}

impl From<CoreMode> for Mode {
    fn from(m: CoreMode) -> Self {
        match m {
            CoreMode::Live => Mode::Live,
            CoreMode::Source => Mode::Source,
            CoreMode::Reading => Mode::Reading,
        }
    }
}

impl From<Mode> for CoreMode {
    fn from(m: Mode) -> Self {
        match m {
            Mode::Live => CoreMode::Live,
            Mode::Source => CoreMode::Source,
            Mode::Reading => CoreMode::Reading,
        }
    }
}

/// The type of a property, as its editor shows and edits it (`notes_core::props::Kind`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyKind {
    Text,
    List,
    Tags,
    Number,
    Checkbox,
    Date,
    DateTime,
    /// what the editor has no form for: shown, and kept as it is
    Raw,
}

impl From<props::Kind> for PropertyKind {
    fn from(k: props::Kind) -> Self {
        match k {
            props::Kind::Text => PropertyKind::Text,
            props::Kind::List => PropertyKind::List,
            props::Kind::Tags => PropertyKind::Tags,
            props::Kind::Number => PropertyKind::Number,
            props::Kind::Bool => PropertyKind::Checkbox,
            props::Kind::Date => PropertyKind::Date,
            props::Kind::DateTime => PropertyKind::DateTime,
            props::Kind::Raw => PropertyKind::Raw,
        }
    }
}

impl From<PropertyKind> for props::Kind {
    fn from(k: PropertyKind) -> Self {
        match k {
            PropertyKind::Text => props::Kind::Text,
            PropertyKind::List => props::Kind::List,
            PropertyKind::Tags => props::Kind::Tags,
            PropertyKind::Number => props::Kind::Number,
            PropertyKind::Checkbox => props::Kind::Bool,
            PropertyKind::Date => props::Kind::Date,
            PropertyKind::DateTime => props::Kind::DateTime,
            PropertyKind::Raw => props::Kind::Raw,
        }
    }
}

/// A preference (`notes_core::settings::Pref`): set with `Command::SetPref`, read with
/// `NotesApp::prefs`.
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum Pref {
    /// new tabs open in Reading view
    Reading { on: bool },
    /// new tabs are edited in Source mode (else Live Preview)
    SourceMode { on: bool },
    /// the note is shown in a column of a readable width
    Readable { on: bool },
    SmartQuotes { on: bool },
    SmartDashes { on: bool },
    TextReplace { on: bool },
    /// an entry of `Prefs::languages`
    Language { index: u32 },
    TemplateFolder { folder: String },
    AttachmentFolder { folder: String },
    UniqueFolder { folder: String },
    /// minutes between two snapshots of a note (1 to 120)
    SnapshotMinutes { minutes: u32 },
    /// days a snapshot is kept (1 to 365)
    SnapshotDays { days: u32 },
}

impl From<Pref> for CorePref {
    fn from(p: Pref) -> Self {
        match p {
            Pref::Reading { on } => CorePref::Reading(on),
            Pref::SourceMode { on } => CorePref::SourceMode(on),
            Pref::Readable { on } => CorePref::Readable(on),
            Pref::SmartQuotes { on } => CorePref::SmartQuotes(on),
            Pref::SmartDashes { on } => CorePref::SmartDashes(on),
            Pref::TextReplace { on } => CorePref::TextReplace(on),
            Pref::Language { index } => CorePref::Language(index as usize),
            Pref::TemplateFolder { folder } => CorePref::TemplateFolder(folder),
            Pref::AttachmentFolder { folder } => CorePref::AttachmentFolder(folder),
            Pref::UniqueFolder { folder } => CorePref::UniqueFolder(folder),
            Pref::SnapshotMinutes { minutes } => CorePref::SnapshotMinutes(minutes),
            Pref::SnapshotDays { days } => CorePref::SnapshotDays(days),
        }
    }
}

/// Something the user asked for (`NotesApp::run`). A file is named by its path in the open
/// vault, with `/` between the folders; a vault by its folder in Documents (`VaultRow::dir`);
/// a line by its number from 0; a place in a text in UTF-16 units.
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum Command {
    /// Show a file of the vault, in a new tab or in the active one.
    Open { rel: String, new_tab: bool },
    /// Show the note at its line `line` (`Effect::ShowLine`): a search result.
    OpenAt { rel: String, line: u32, new_tab: bool },
    /// Follow a link: `Note`, `Note#Heading`, `Note#^block`, `#Heading`. Where it means no
    /// note, a note of that name is made.
    OpenLink { target: String },
    /// Show the graph of the notes (`NotesApp::graph_step`), in a new tab or in the active one.
    ShowGraph { new_tab: bool },
    /// A new note in this folder (empty: the vault's own).
    NewNote { folder: String },
    /// A new canvas in the vault's own folder, shown in a tab (`NotesApp::canvas`).
    NewCanvas,
    /// A new base in this folder, shown in a tab (`NotesApp::base`); none: the folder of
    /// the file shown.
    NewBase { folder: Option<String> },
    /// A new folder in this one (empty: the vault's own).
    NewFolder { parent: String },
    NewTab,
    /// Today's daily note.
    Daily,
    RandomNote,
    /// A note named by the current time.
    UniqueNote,
    Rename { rel: String, name: String },
    /// Move a file or folder into another folder (empty: the vault's own).
    Move { from: String, to_folder: String },
    /// Move a file or folder to the vault's trash.
    Trash { rel: String },
    /// Check or uncheck the task in line `line` of the note.
    ToggleTask { rel: String, line: u32 },
    /// The note holds `text` now, as typed: saved shortly after the last of these.
    SetText { rel: String, text: String },
    /// Insert `text` into the note before line `at` (none: at the end).
    InsertText { rel: String, at: Option<u32>, text: String },
    /// Insert the template into the note shown, before line `at` (none: at the end).
    InsertTemplate { template: String, at: Option<u32> },
    /// Insert a new base into the note shown, before line `at` (none: at the end).
    InsertBase { at: Option<u32> },
    /// Append the file shown to this note, point links at it, and trash the file shown.
    MergeInto { target: String },
    /// Move what is selected of the note (`start` to `end`, in UTF-16 units of its text as
    /// `NotesApp::note` gives it) into a new note, linked from where it was.
    Extract { rel: String, start: u32, end: u32 },
    /// Bookmark this file, or take the bookmark away; none: the file shown.
    ToggleBookmark { rel: Option<String> },
    SelectTab { index: u32 },
    /// Close this tab; none: the active one.
    CloseTab { index: Option<u32> },
    /// Put the tab at `from` into slot `to` (before the tab now at that index).
    MoveTab { from: u32, to: u32 },
    Back,
    Forward,
    ToggleReading,
    ToggleLiveSource,
    SetMode { mode: Mode },
    /// Leave the open vault for the one in this folder of Documents, with the tabs it had.
    /// A folder that was copied there and is no known vault yet becomes one.
    SwitchVault { dir: String },
    /// The vault is no longer listed; its tabs are forgotten. Its folder stays.
    ForgetVault { dir: String },
    /// Make a vault folder `name` in Documents and open it.
    CreateVault { name: String },
    /// Read the whole vault again (nothing watches it: IPHONEPLAN.md, D4).
    Reload,
    /// The property `key` of the note is what `text` says, typed as its editor shows it
    /// (`Property::text`; a list as its items between commas), or is removed (none). What
    /// the property editor does not understand stays as it is.
    SetProperty { rel: String, key: String, text: Option<String> },
    /// Add the property `key` to the note, empty.
    AddProperty { rel: String, key: String },
    /// Give the property `key` another type.
    RetypeProperty { rel: String, key: String, to: PropertyKind },
    /// Put this text (a snapshot's, `NotesApp::snapshot_text`) in place of the note.
    RestoreSnapshot { rel: String, text: String },
    /// Change a preference, and save the settings.
    SetPref { pref: Pref },
}

/// A file of the vault as Swift names it (`paths::rel_str` gives that name).
pub(crate) fn rel(text: &str) -> PathBuf {
    PathBuf::from(text)
}

impl Command {
    /// The core's command for it. Where there is none (a property that does not take what
    /// was typed), why: for the user.
    pub(crate) fn into_core(self, host: &Host) -> Result<CoreCommand, String> {
        let line = |n: u32| n as usize;
        Ok(match self {
            Command::Open { rel: r, new_tab } => CoreCommand::Open { rel: rel(&r), new_tab },
            Command::OpenAt { rel: r, line: l, new_tab } => CoreCommand::OpenAt { rel: rel(&r), line: line(l), new_tab },
            Command::OpenLink { target } => CoreCommand::OpenLink(target),
            Command::ShowGraph { new_tab } => CoreCommand::Show { tab: notes_core::workspace::Tab::Graph, new_tab },
            Command::NewNote { folder } => CoreCommand::NewNote(rel(&folder)),
            Command::NewCanvas => CoreCommand::NewCanvas,
            Command::NewBase { folder } => CoreCommand::NewBase(folder.as_deref().map(rel)),
            Command::InsertBase { at } => CoreCommand::InsertBase { at: at.map(line) },
            Command::NewFolder { parent } => CoreCommand::NewFolder(rel(&parent)),
            Command::NewTab => CoreCommand::NewTab,
            Command::Daily => CoreCommand::Daily,
            Command::RandomNote => CoreCommand::RandomNote,
            Command::UniqueNote => CoreCommand::UniqueNote,
            Command::Rename { rel: r, name } => CoreCommand::Rename { rel: rel(&r), name },
            Command::Move { from, to_folder } => CoreCommand::Move { from: rel(&from), to_folder: rel(&to_folder) },
            Command::Trash { rel: r } => CoreCommand::Trash(rel(&r)),
            Command::ToggleTask { rel: r, line: l } => CoreCommand::ToggleTask { rel: rel(&r), line: line(l) },
            Command::SetText { rel: r, text } => CoreCommand::SetText { rel: rel(&r), text },
            Command::InsertText { rel: r, at, text } => CoreCommand::InsertText { rel: rel(&r), at: at.map(line), text },
            Command::InsertTemplate { template, at } => CoreCommand::InsertTemplate { template: rel(&template), at: at.map(line) },
            Command::MergeInto { target } => CoreCommand::MergeInto(rel(&target)),
            Command::Extract { rel: r, start, end } => {
                let r = rel(&r);
                // (of a note that is not there, nothing is moved: the core looks)
                let range = host.core.vault.note(&r).map_or((0, 0), |n| (byte_of(&n.text, start), byte_of(&n.text, end)));
                CoreCommand::Extract { rel: r, range }
            }
            Command::ToggleBookmark { rel: r } => CoreCommand::ToggleBookmark(r.as_deref().map(rel)),
            Command::SelectTab { index } => CoreCommand::SelectTab(index as usize),
            Command::CloseTab { index } => CoreCommand::CloseTab(index.map(|i| i as usize)),
            Command::MoveTab { from, to } => CoreCommand::MoveTab { from: from as usize, to: to as usize },
            Command::Back => CoreCommand::Back,
            Command::Forward => CoreCommand::Forward,
            Command::ToggleReading => CoreCommand::ToggleReading,
            Command::ToggleLiveSource => CoreCommand::ToggleLiveSource,
            Command::SetMode { mode } => CoreCommand::SetMode(mode.into()),
            Command::SwitchVault { dir } => CoreCommand::SwitchVault(host.vault_folder(&dir)),
            Command::ForgetVault { dir } => CoreCommand::ForgetVault(host.vault_folder(&dir)),
            Command::CreateVault { name } => CoreCommand::CreateVault { parent: host.documents.clone(), name },
            Command::Reload => CoreCommand::Reload,
            Command::SetProperty { rel: r, key, text } => {
                let r = rel(&r);
                let value = match text {
                    Some(text) => Some(typed(host, &r, &key, &text)?),
                    None => None,
                };
                CoreCommand::SetProperty { rel: r, key, value }
            }
            Command::AddProperty { rel: r, key } => CoreCommand::AddProperty { rel: rel(&r), key },
            Command::RetypeProperty { rel: r, key, to } => CoreCommand::RetypeProperty { rel: rel(&r), key, to: to.into() },
            Command::RestoreSnapshot { rel: r, text } => CoreCommand::RestoreSnapshot { rel: rel(&r), text },
            Command::SetPref { pref } => CoreCommand::SetPref(pref.into()),
        })
    }

    /// A command of the core's catalogue (`notes_core::command::catalogue`) as the app can
    /// say it; none for one it cannot (the agent's, the scripts', and for now those of git).
    pub(crate) fn listed(cmd: &CoreCommand) -> Option<Command> {
        Some(match cmd {
            CoreCommand::NewNote(folder) => Command::NewNote { folder: rel_str(folder) },
            CoreCommand::NewCanvas => Command::NewCanvas,
            CoreCommand::NewBase(folder) => Command::NewBase { folder: folder.as_deref().map(rel_str) },
            CoreCommand::InsertBase { at } => Command::InsertBase { at: at.map(|l| l as u32) },
            CoreCommand::Show { tab: notes_core::workspace::Tab::Graph, new_tab } => Command::ShowGraph { new_tab: *new_tab },
            CoreCommand::ToggleReading => Command::ToggleReading,
            CoreCommand::ToggleLiveSource => Command::ToggleLiveSource,
            CoreCommand::Daily => Command::Daily,
            CoreCommand::NewTab => Command::NewTab,
            CoreCommand::CloseTab(i) => Command::CloseTab { index: i.map(|i| i as u32) },
            CoreCommand::Back => Command::Back,
            CoreCommand::Forward => Command::Forward,
            CoreCommand::ToggleBookmark(r) => Command::ToggleBookmark { rel: r.as_deref().map(rel_str) },
            CoreCommand::RandomNote => Command::RandomNote,
            CoreCommand::UniqueNote => Command::UniqueNote,
            _ => return None,
        })
    }
}

/// What `text`, typed for the property `key` of the note `rel`, makes of it
/// (`props::typed`: by the type the property has). A property the note has not yet is a
/// text.
fn typed(host: &Host, rel: &Path, key: &str, text: &str) -> Result<props::Val, String> {
    let held = host.core.vault.note(rel).and_then(|n| props::parse(&n.text)).and_then(|(ps, _)| ps.into_iter().find(|p| p.key == key));
    match held {
        Some(prop) => props::typed(&prop, text).map_err(|why| tr(why).to_string()),
        None => Ok(props::Val::Text(text.to_string(), false)),
    }
}

/// What came of a command, a save or a look at the vault (`Listener::effects`), in the
/// order it happened. The core is up to date already: these are for what the app shows
/// beside it, which it asks for again (`NotesApp::tabs`, `NotesApp::note`, …).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Something failed that the user must know about. `file`: the file whose save failed;
    /// the message is over once that file is written (`Written`).
    Error { message: String, file: Option<String> },
    /// The file holds what the vault has now: a message about a failed save of it is over.
    Written { rel: String },
    /// The settings and the tabs could not be written; `SettingsWritten` ends the message.
    SettingsError { message: String },
    SettingsWritten,
    /// A save wrote this note.
    NoteSaved { rel: String },
    /// The file changed on disk and here at once: it waits for the user's answer
    /// (`NotesApp::answer_conflict`, in the order of `NotesApp::conflicts`); no save writes it before.
    Conflict { rel: String },
    /// The note took the text its file holds now: an editor of it follows.
    NoteReloaded { rel: String },
    /// The open canvas or base took what its file holds now, and the changes made here
    /// are dropped: what is shown of it is asked for again (`NotesApp::canvas`,
    /// `NotesApp::base`).
    DocReloaded { rel: String },
    /// The open canvases and bases at this path or inside it are gone from disk: nothing
    /// more is held of them, and their tabs are gone.
    DocGone { rel: String },
    /// A file that is no note, canvas or base changed on disk: what is shown of it is read
    /// anew.
    FileChanged { rel: String },
    /// The vault was read again: what is shown of notes and files that are gone goes.
    Rescanned,
    /// The file or folder `from`, and all inside it, is at `to` now.
    Moved { from: String, to: String },
    /// The file or folder at this path went to the trash.
    Trashed { rel: String },
    /// A note was changed by a command (not typed), or the tab shown is another one now: a
    /// block being edited on its own is left; an editor of the whole text shows the new one.
    StopEditing,
    /// Another vault is open and read: nothing shown of the last one stays. `first` is the
    /// note shown first; none: an empty tab.
    Opened { first: Option<String> },
    /// The note `rel`, shown now, is to be scrolled to its line `line`; what was folded
    /// over it is open (`Note::folds`).
    ShowLine { rel: String, line: u32 },
}

impl Effect {
    /// An effect of the core as the app is told it; none for what is not the app's to
    /// take in. Every effect of the core is named, so a new one is not passed over.
    pub(crate) fn of(e: CoreEffect) -> Option<Effect> {
        let r = |p: PathBuf| rel_str(&p);
        Some(match e {
            CoreEffect::Error { msg, file } => Effect::Error { message: msg, file: file.map(r) },
            CoreEffect::Written(rel) => Effect::Written { rel: r(rel) },
            CoreEffect::SettingsError(message) => Effect::SettingsError { message },
            CoreEffect::SettingsWritten => Effect::SettingsWritten,
            CoreEffect::NoteSaved(rel) => Effect::NoteSaved { rel: r(rel) },
            CoreEffect::Conflict(rel) => Effect::Conflict { rel: r(rel) },
            CoreEffect::NoteReloaded(rel) => Effect::NoteReloaded { rel: r(rel) },
            CoreEffect::FileChanged(rel) => Effect::FileChanged { rel: r(rel) },
            CoreEffect::Rescanned => Effect::Rescanned,
            CoreEffect::Moved { from, to } => Effect::Moved { from: r(from), to: r(to) },
            CoreEffect::Trashed(rel) => Effect::Trashed { rel: r(rel) },
            CoreEffect::StopEditing => Effect::StopEditing,
            CoreEffect::Opened { first } => Effect::Opened { first: first.map(r) },
            CoreEffect::ShowLine { rel, line } => Effect::ShowLine { rel: r(rel), line: line as u32 },
            // the core's thread looks again by itself (`thread`): Swift never ticks
            CoreEffect::WakeAfter(_) => return None,
            // the core acted on these already (it read the vault again, it shows the file):
            // `Rescanned`, `StopEditing` and the getters tell what came of it
            CoreEffect::Rescan | CoreEffect::Reread | CoreEffect::Created(_) | CoreEffect::Open { .. } => return None,
            CoreEffect::DocReloaded(rel) => Effect::DocReloaded { rel: r(rel) },
            CoreEffect::Gone(rel) => Effect::DocGone { rel: r(rel) },
            // a canvas no tab shows, held for an edit made from outside it and let go of
            // now: the app showed nothing of it
            CoreEffect::Released(_) => return None,
            // no git host is installed yet (N4)
            CoreEffect::GitProblem { .. } | CoreEffect::GitConflicts => return None,
        })
    }
}
