//! What is shown over the screen to be typed into or answered: a picker (a line to type a
//! search into, and the entries that match it: the command palette, the quick switcher, the
//! templates, the notes to merge into, the folders to move to, the vaults, the layouts), a
//! prompt for one text (a new name, a folder), and a question (delete?). Like the rest they
//! are state the screen is drawn from (`crate::draw`); what an entry does is an `Act`, so
//! taking it is applying it.
//!
//! The entries come from the core as the window's do (`command::catalogue`, `candidates`,
//! `rank`, `move_targets`), under the same names; the palette also lists what only the
//! terminal does, each with the key it is on (`keys::key_of`).
use crate::app::{App, LeftView};
use crate::keys::{self, Act};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use notes_core::command::{self, Command, Pool};
use notes_core::i18n::tr;
use notes_core::md::fuzzy;
use notes_core::paths::{rel_str, vault_name};
use notes_core::settings::Pref;
use notes_core::workspace::Tab;
use std::path::PathBuf;

/// A line of text being typed, and where its cursor is (a char of it). `all`: the whole text
/// is selected, as a field that offers a name to change is: the first key typed replaces it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub text: String,
    pub at: usize,
    pub all: bool,
}

impl Field {
    pub fn new(text: &str) -> Field {
        Field {
            text: text.to_string(),
            at: text.chars().count(),
            all: false,
        }
    }

    /// `text`, selected whole.
    pub fn selected(text: &str) -> Field {
        Field {
            all: !text.is_empty(),
            ..Field::new(text)
        }
    }

    fn byte(&self, ci: usize) -> usize {
        self.text
            .char_indices()
            .nth(ci)
            .map_or(self.text.len(), |(b, _)| b)
    }

    /// Put `s` where the cursor is (in place of the text where it is selected).
    pub fn insert(&mut self, s: &str) {
        if std::mem::take(&mut self.all) {
            (self.text, self.at) = (String::new(), 0);
        }
        let b = self.byte(self.at);
        self.text.insert_str(b, s);
        self.at += s.chars().count();
    }

    /// A key as a line of a shell takes it; whether the text changed. Keys that are no
    /// editing of a line are nothing.
    pub fn key(&mut self, k: &KeyEvent) -> bool {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let before = self.text.clone();
        let n = self.text.chars().count();
        let all = std::mem::take(&mut self.all);
        // Ctrl-h is Backspace where a terminal sends `^H` for it (crossterm reports Ctrl-h
        // then), Ctrl-d the char under the cursor, as in a shell
        let code = match k.code {
            KeyCode::Char('h') if ctrl => KeyCode::Backspace,
            KeyCode::Char('d') if ctrl => KeyCode::Delete,
            c => c,
        };
        match code {
            KeyCode::Char(c) if !ctrl && !k.modifiers.contains(KeyModifiers::ALT) => {
                self.all = all;
                self.insert(&c.to_string());
            }
            KeyCode::Backspace | KeyCode::Delete if all => {
                (self.text, self.at) = (String::new(), 0)
            }
            KeyCode::Backspace if self.at > 0 => {
                let (a, b) = (self.byte(self.at - 1), self.byte(self.at));
                self.text.replace_range(a..b, "");
                self.at -= 1;
            }
            KeyCode::Delete if self.at < n => {
                let (a, b) = (self.byte(self.at), self.byte(self.at + 1));
                self.text.replace_range(a..b, "");
            }
            KeyCode::Left => self.at = self.at.saturating_sub(1),
            KeyCode::Right => self.at = (self.at + 1).min(n),
            KeyCode::Home => self.at = 0,
            KeyCode::End => self.at = n,
            KeyCode::Char('a') if ctrl => self.at = 0,
            KeyCode::Char('e') if ctrl => self.at = n,
            KeyCode::Char('u') if ctrl => {
                let b = self.byte(self.at);
                self.text.replace_range(..b, "");
                self.at = 0;
            }
            KeyCode::Char('k') if ctrl => {
                let b = self.byte(self.at);
                self.text.truncate(b);
            }
            KeyCode::Char('w') if ctrl => {
                // the word before the cursor, and the blanks after it
                let chars: Vec<char> = self.text.chars().collect();
                let mut i = self.at;
                while i > 0 && chars[i - 1] == ' ' {
                    i -= 1;
                }
                while i > 0 && chars[i - 1] != ' ' {
                    i -= 1;
                }
                let (a, b) = (self.byte(i), self.byte(self.at));
                self.text.replace_range(a..b, "");
                self.at = i;
            }
            _ => self.all = all,
        }
        self.text != before
    }
}

/// What a picker picks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PKind {
    /// the command palette
    Commands,
    /// the quick switcher: a note or file to open, or a note to make
    Switcher,
    /// a template to insert into the note shown
    Templates,
    /// a note to merge the file shown into
    Merge,
    /// the folder to move this file or folder into
    MoveTo(PathBuf),
    /// a known vault to switch to, or a folder to open
    Vaults,
    /// the name to save the layout under, a saved layout to bring back
    SaveLayout,
    Layouts,
    /// the settings the terminal offers, each with its value (`settings`)
    Settings,
    /// the language of the interface
    Language,
    /// the vault manager: a new vault, a folder to open, the known vaults to switch to or to
    /// take off the list
    ManageVaults,
    /// what is set for this listed vault alone: its folders, its own sign-in at its remote
    VaultPrefs(PathBuf),
    /// another type for the property `key` of the note `rel`
    PropType(PathBuf, String),
    /// where a snapshot kept by an earlier version goes (`SnapEntry::dests`)
    RestoreTo(Vec<PathBuf>),
    /// an answer to what the run of this script asks (`vault.pick`)
    ScriptPick(PathBuf),
    /// the answer to what the agent asks before a change; an answer to what its code asks
    AgentAnswer,
    AgentPick,
    /// the sessions of the agent kept for this vault: one to go on with, or to delete
    AgentSessions,
    /// the models the agent's endpoint offers, asked for now: one for the settings
    AgentModels,
    /// the models opencode is set up with on this machine: one to take over
    AgentImport,
    /// the engine the agent searches with, where it names none
    WebEngine,
    /// the agent's search engines: one to edit or remove, one to add, the app's own again
    WebEngines,
    /// what is in the vault's trash (`Core::trash`): an item to look at (in the trash tab,
    /// where it is restored or deleted), or all of it to empty
    Trash,
}

impl PKind {
    /// The title of its box.
    pub fn title(&self) -> &'static str {
        match self {
            PKind::Switcher => "Quick switcher",
            PKind::Commands => "Command palette",
            PKind::Templates => "Insert template",
            PKind::Merge => "Merge into…",
            PKind::MoveTo(_) => "Move file to…",
            PKind::Vaults => "Switch vault",
            PKind::SaveLayout => "Workspaces: Save layout…",
            PKind::Layouts => "Workspaces: Load layout…",
            PKind::Settings => "Settings",
            PKind::Language => "Language",
            PKind::ManageVaults => "Manage vaults",
            PKind::VaultPrefs(_) => "Vault preferences…",
            PKind::PropType(..) => "Property type",
            PKind::RestoreTo(_) => "Restore to",
            PKind::ScriptPick(_) => "Answer the script",
            PKind::AgentAnswer | PKind::AgentPick => "Answer the agent",
            PKind::AgentSessions => "Sessions",
            PKind::AgentModels => "List models",
            PKind::AgentImport => "Import from opencode",
            PKind::WebEngine => "Search engine",
            PKind::WebEngines => "Search engines",
            PKind::Trash => "Trash",
        }
    }

    /// What the line says before anything is typed (the window's words).
    pub fn hint(&self) -> &'static str {
        match self {
            PKind::Switcher => "Find or create a note…",
            PKind::Commands => "Select a command…",
            PKind::Templates => "Select a template…",
            PKind::Merge => "Merge the current file into…",
            PKind::MoveTo(_) => "Move the file to a folder…",
            PKind::Vaults => "Switch vault…",
            PKind::SaveLayout => "Name of the layout to save…",
            PKind::Layouts => "Load a saved layout…",
            PKind::Settings => "Find a setting…",
            PKind::Language => "Language of the app…",
            PKind::ManageVaults => "Create, open or remove a vault…",
            PKind::VaultPrefs(_) => "Folders and git sign-in of this vault…",
            PKind::PropType(..) => "Choose a type…",
            PKind::RestoreTo(_) => "Choose a file…",
            PKind::ScriptPick(_) | PKind::AgentAnswer | PKind::AgentPick => "Choose an answer…",
            PKind::AgentSessions => "Go on with a session…",
            PKind::AgentModels | PKind::AgentImport => "Choose a model…",
            PKind::WebEngine => {
                "What the agent and the web viewer search with, where no other engine is named."
            }
            PKind::WebEngines => notes_core::web::ENGINES_HINT,
            PKind::Trash => "Look at an item of the trash…",
        }
    }
}

/// A setting that is typed (`Ask::Pref`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefText {
    SnapshotMinutes,
    SnapshotDays,
    /// how much of a file is shown or read
    Limit(notes_core::content::Limit),
    /// how often the remote is checked by itself (`Settings::git_fetch_minutes`)
    FetchMinutes,
    /// where Ladybird is, for the agent's web tools (`Settings::web_ladybird`)
    #[cfg(target_os = "linux")]
    Ladybird,
    /// where Obscura is, for the agent's web tools (`Settings::web_obscura`)
    #[cfg(target_os = "linux")]
    Obscura,
}

impl PrefText {
    /// Its name, as the window's settings call it.
    pub fn name(self) -> &'static str {
        match self {
            PrefText::SnapshotMinutes => "Snapshot interval (minutes)",
            PrefText::SnapshotDays => "Keep for (days)",
            PrefText::Limit(l) => l.name(),
            PrefText::FetchMinutes => "Git: Minutes between checks",
            #[cfg(target_os = "linux")]
            PrefText::Ladybird => crate::web::LADYBIRD,
            #[cfg(target_os = "linux")]
            PrefText::Obscura => crate::web::OBSCURA,
        }
    }

    /// What it is now, as text.
    pub fn value(self, app: &App) -> String {
        let c = &app.core.vault.config;
        match self {
            PrefText::SnapshotMinutes => c.snap_minutes.to_string(),
            PrefText::SnapshotDays => c.snap_days.to_string(),
            PrefText::Limit(l) => app.core.stored.limits.get(l).to_string(),
            PrefText::FetchMinutes => app.core.stored.git_fetch_minutes.to_string(),
            #[cfg(target_os = "linux")]
            PrefText::Ladybird => app.core.stored.web_ladybird.clone(),
            #[cfg(target_os = "linux")]
            PrefText::Obscura => app.core.stored.web_obscura.clone(),
        }
    }

    /// What the line typed sets, or why it is not taken (the window's ranges for the numbers).
    pub fn pref(self, text: &str) -> Result<Pref, String> {
        let num = |lo: u32, hi: u32| {
            text.trim()
                .parse::<u32>()
                .ok()
                .filter(|n| (lo..=hi).contains(n))
                .ok_or_else(|| {
                    tr("Type a number from {} to {}.")
                        .replacen("{}", &lo.to_string(), 1)
                        .replacen("{}", &hi.to_string(), 1)
                })
        };
        Ok(match self {
            PrefText::SnapshotMinutes => Pref::SnapshotMinutes(num(1, 120)?),
            PrefText::SnapshotDays => Pref::SnapshotDays(num(1, 365)?),
            PrefText::Limit(l) => Pref::Limit(l, num(0, u32::MAX)?),
            PrefText::FetchMinutes => {
                Pref::GitFetchMinutes(num(1, notes_core::settings::FETCH_MINUTES_MAX)?)
            }
            #[cfg(target_os = "linux")]
            PrefText::Ladybird => Pref::WebLadybird(text.to_string()),
            #[cfg(target_os = "linux")]
            PrefText::Obscura => Pref::WebObscura(text.to_string()),
        })
    }

    /// What the prompt says under the line.
    pub fn hint(self) -> &'static str {
        match self {
            PrefText::SnapshotMinutes => {
                "A snapshot of a note is kept at most this often while it is edited (1 to 120)."
            }
            PrefText::SnapshotDays => "Snapshots are kept this long (1 to 365).",
            PrefText::Limit(_) => notes_core::content::LIMIT_HINT,
            PrefText::FetchMinutes => {
                "The remote is checked this often while it is checked in the background (1 to 1440). After a check that failed, the next one waits longer, up to an hour."
            }
            #[cfg(target_os = "linux")]
            PrefText::Ladybird => crate::web::LADYBIRD_HINT,
            #[cfg(target_os = "linux")]
            PrefText::Obscura => crate::web::OBSCURA_HINT,
        }
    }
}

/// A picker: what it picks, what is typed, the entry selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picker {
    pub kind: PKind,
    pub field: Field,
    pub sel: usize,
}

/// An entry of a picker: what it is shown as, beside it (a key, a folder), and what taking it
/// does.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub hint: String,
    pub act: Act,
}

/// What a prompt asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// a new name of this file or folder
    Rename(PathBuf),
    /// the folder of a vault to open
    Folder,
    /// the value of the property `key` of the note `rel`, as text (`props::edit_text`)
    Prop(PathBuf, String),
    /// the name of a property to add to the note `rel`
    NewProp(PathBuf),
    /// the name of a new vault, then the folder it goes into
    VaultName,
    VaultParent(String),
    /// a setting typed
    Pref(PrefText),
    /// the answer to what the run of this script asks (`vault.ask`)
    Script(PathBuf),
    /// a message to the agent, or a command of its field (`/new`, `/save`…)
    Agent,
    /// the answer to what the agent's code asks (`vault.ask`)
    AgentAnswer,
    /// a setting of the agent that is typed
    AgentPref(crate::agent::AgentField),
    /// the message of a commit of all changes
    GitCommit,
    /// who makes the commits, where git does not know: the name, then (with it) the address
    GitName,
    GitEmail(String),
    /// where the remote of the repository is
    GitRemote,
    /// a repository to clone: its address, then (with it) the name of its folder, then
    /// (with both) the folder that one goes into
    CloneUrl,
    CloneName(String),
    CloneParent {
        url: String,
        name: String,
    },
    /// who signs in at the git host: the user name, then (with it) the password or token,
    /// which is not shown as it is typed
    GitUser(String),
    GitSecret {
        host: String,
        user: String,
    },
    /// a folder of this listed vault
    VaultFolder(PathBuf, notes_core::settings::VaultFolder),
    /// who signs in for this listed vault alone at the host of its remote: as `GitUser`,
    /// `GitSecret`
    VaultUser {
        vault: PathBuf,
        host: String,
    },
    VaultSecret {
        vault: PathBuf,
        host: String,
        user: String,
    },
    /// a search engine of the agent: its name, then (with it) the address of its results;
    /// one added (none), or the one at this place of the list
    EngineName(Option<usize>),
    EngineUrl {
        at: Option<usize>,
        name: String,
    },
}

impl Ask {
    /// Whether what is typed is shown as dots: a password.
    pub fn masked(&self) -> bool {
        matches!(self, Ask::GitSecret { .. } | Ask::VaultSecret { .. })
    }
}

/// (A password that is typed is not printed with the prompt, wherever that is looked at.)
impl std::fmt::Debug for Prompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let typed = if self.ask.masked() {
            "•".repeat(self.field.text.chars().count())
        } else {
            self.field.text.clone()
        };
        f.debug_struct("Prompt")
            .field("ask", &self.ask)
            .field("typed", &typed)
            .field("error", &self.error)
            .finish()
    }
}

/// A prompt: what it asks, what is typed, why the last answer was not taken (the core's word).
#[derive(Clone, PartialEq, Eq)]
pub struct Prompt {
    pub ask: Ask,
    pub field: Field,
    pub error: Option<String>,
}

impl Prompt {
    pub fn title(&self, app: &App) -> &'static str {
        match &self.ask {
            Ask::Rename(rel) if app.core.vault.folders.contains(rel) => "Rename folder",
            Ask::Rename(_) => "Rename file",
            Ask::Folder => "Open another vault",
            Ask::Prop(..) => "Edit property",
            Ask::NewProp(_) => "Add file property",
            Ask::VaultName | Ask::VaultParent(_) => "Create new vault",
            Ask::Pref(p) => p.name(),
            Ask::Script(_) => "Answer the script",
            Ask::Agent => "Agent: Send message",
            Ask::AgentAnswer => "Answer the agent",
            Ask::AgentPref(field) => field.name(),
            Ask::GitCommit => "Commit message",
            Ask::GitName => "Your name",
            Ask::GitEmail(_) => "Your e-mail address",
            Ask::GitRemote => "Set remote",
            Ask::CloneUrl | Ask::CloneName(_) | Ask::CloneParent { .. } => "Git: Clone repository…",
            Ask::GitUser(_) | Ask::GitSecret { .. } => "Git: Sign in…",
            Ask::VaultFolder(_, which) => which.name(),
            Ask::VaultUser { .. } | Ask::VaultSecret { .. } => "Git: Sign in for this vault…",
            Ask::EngineName(_) | Ask::EngineUrl { .. } => "Search engines",
        }
    }

    /// What it says under the line before an answer was refused.
    pub fn hint(&self, app: &App) -> String {
        match &self.ask {
            Ask::Folder => tr("The folder of a vault (~ is the home folder).").to_string(),
            Ask::Rename(rel) => rel_str(rel),
            Ask::Prop(rel, key) => {
                let kind = app
                    .core
                    .vault
                    .note(rel)
                    .and_then(|n| notes_core::props::parse(&n.text))
                    .and_then(|(ps, _)| ps.into_iter().find(|p| p.key == *key))
                    .map(|p| notes_core::props::kind(&p));
                let how = match kind {
                    Some(notes_core::props::Kind::List | notes_core::props::Kind::Tags) => {
                        tr("the items between commas")
                    }
                    Some(notes_core::props::Kind::Date) => tr("a date: YYYY-MM-DD"),
                    _ => "",
                };
                if how.is_empty() {
                    key.clone()
                } else {
                    format!("{key} · {how}")
                }
            }
            Ask::NewProp(_) => tr("Property name").to_string(),
            Ask::VaultName => tr("Name").to_string(),
            Ask::VaultParent(name) => {
                tr("Location of “{}” (~ is the home folder).").replace("{}", name)
            }
            Ask::Pref(p) => tr(p.hint()).to_string(),
            Ask::Script(rel) => notes_script::run_of(&app.core, rel)
                .map(|r| r.status())
                .unwrap_or_default(),
            Ask::Agent => {
                tr("Ask about your vault. /help lists commands, @[[Note]] sends a note along.")
                    .to_string()
            }
            Ask::AgentAnswer => notes_agent::agent(&app.core)
                .and_then(|a| a.session.input.as_ref().map(|q| q.text.clone()))
                .unwrap_or_default(),
            Ask::AgentPref(field) => tr(field.hint()).to_string(),
            Ask::GitCommit
                if app
                    .core
                    .git
                    .as_ref()
                    .and_then(|git| git.state().repo())
                    .is_some_and(|repo| repo.merging) =>
            {
                tr("Concludes the merge. Empty: git's own message for it.").to_string()
            }
            Ask::GitCommit => tr("All changes of the vault are committed with it.").to_string(),
            Ask::GitName | Ask::GitEmail(_) => format!(
                "{} {}",
                notes_core::git::Problem::NoIdentity.text(),
                tr("They are kept in this repository's settings.")
            ),
            Ask::GitRemote | Ask::CloneUrl => {
                tr("Remote address (https://… or git@host:path)").to_string()
            }
            Ask::CloneName(_) => tr("Name of the new vault folder").to_string(),
            Ask::CloneParent { name, .. } => {
                tr("Location of “{}” (~ is the home folder).").replace("{}", name)
            }
            Ask::VaultFolder(_, which) => tr(which.hint()).to_string(),
            Ask::GitUser(host) | Ask::VaultUser { host, .. } => format!(
                "{} {}",
                tr("User name at {} (may stay empty with a token).").replace("{}", host),
                tr(notes_core::git::sign_in_hint(host))
            ),
            Ask::GitSecret { host, .. } | Ask::VaultSecret { host, .. } => format!(
                "{} {}",
                tr("Password or token for {}: not shown, and kept in the system's password store.")
                    .replace("{}", host),
                tr(notes_core::git::sign_in_hint(host))
            ),
            Ask::EngineName(_) => tr("Name").to_string(),
            Ask::EngineUrl { name, .. } => format!("{name} · {}", tr(PKind::WebEngines.hint())),
        }
    }
}

/// The command palette: the core's commands (`command::catalogue`, by their names) and what
/// the terminal does itself, each under the name the window lists it by where it has one.
/// Left out: what only a window can show (slides, split panes, a pop-out window, a web page,
/// the colours, replace in the find bar) and Live Preview/Source, which are the same here.
pub fn commands() -> Vec<(&'static str, Act)> {
    let mut core: Vec<Option<command::Entry>> =
        command::catalogue().into_iter().map(Some).collect();
    let mut c = |name: &str| {
        let e = core
            .iter_mut()
            .find(|e| e.as_ref().is_some_and(|e| e.name == name))
            .and_then(Option::take)
            .expect("a command of the core");
        (e.name, Act::Cmd(e.command))
    };
    let mut v = vec![
        c("Create new note"),
        // a canvas, a base and the graph are made and shown in a tab, which the terminal names
        // (the window shows them)
        c("Create new canvas"),
        ("Open quick switcher", Act::Palette(PKind::Switcher)),
        ("Toggle reading view", Act::ToggleReading),
        c("Open graph view"),
        c("Open today's daily note"),
        ("Insert template", Act::Palette(PKind::Templates)),
        ("Search in all files", Act::ShowLeft(LeftView::Search)),
        ("Toggle left sidebar", Act::ToggleLeft),
        ("Toggle right sidebar", Act::ToggleRight),
        c("New tab"),
        c("Close current tab"),
        c("Navigate back"),
        c("Navigate forward"),
        ("Rename file", Act::RenameCurrent),
        ("Delete current file", Act::DeleteCurrent),
        c("Bookmark/unbookmark current file"),
        c("Bases: Create new base"),
        c("Bases: Insert new base"),
        c("Open random note"),
        c("Create new unique note"),
        (
            "Note composer: Merge current file with another file…",
            Act::Palette(PKind::Merge),
        ),
        ("Note composer: Extract current selection", Act::Extract),
        ("Workspaces: Save layout…", Act::Palette(PKind::SaveLayout)),
        ("Workspaces: Load layout…", Act::Palette(PKind::Layouts)),
        ("Copy NotesVault URL", Act::CopyUri),
        ("Open another vault", Act::AskFolder),
        ("Add file property", Act::AddProperty),
        ("Search current file", Act::Find),
        ("Fold all headings and lists", Act::FoldAll(Some(true))),
        ("Unfold all headings and lists", Act::FoldAll(Some(false))),
        ("Toggle formatted view", Act::ToggleFormatted),
        ("Load the whole file", Act::LoadWhole),
        ("File recovery: Open saved snapshots", Act::Recovery),
        ("Manage vaults", Act::Palette(PKind::ManageVaults)),
        ("Vault preferences…", Act::VaultPrefs),
        ("Open settings", Act::Palette(PKind::Settings)),
        ("Reveal file in navigation", Act::Reveal),
        (
            "Agent: Toggle agent",
            Act::Cmd(Command::Show {
                tab: Tab::Agent,
                new_tab: false,
            }),
        ),
        (
            "Agent: Open session in tab",
            Act::Cmd(Command::Show {
                tab: Tab::Agent,
                new_tab: true,
            }),
        ),
        ("Agent: Settings", Act::Palette(PKind::Settings)),
        c("Agent: Toggle web access"),
        // the terminal's own
        (
            "Agent: Send message",
            Act::Agent(crate::agent::AgentAct::Write),
        ),
        (
            "Agent: Answer what it asks",
            Act::Agent(crate::agent::AgentAct::Answer),
        ),
        ("Agent: Sessions", Act::Palette(PKind::AgentSessions)),
        ("Collapse/expand all", Act::CollapseAll),
        ("Switch vault", Act::Palette(PKind::Vaults)),
        ("Move file to…", Act::MoveTo),
        (
            "Create new folder",
            Act::Cmd(Command::NewFolder(PathBuf::new())),
        ),
        ("Files in the left sidebar", Act::ShowLeft(LeftView::Files)),
        (
            "Bookmarks in the left sidebar",
            Act::ShowLeft(LeftView::Bookmarks),
        ),
        ("Outline in the right sidebar", Act::ToggleOutline),
        (
            "Git: Show changes",
            Act::ShowRight(crate::app::RightView::Git),
        ),
        ("Git: Commit…", Act::GitCommit),
        ("Git: Set remote…", Act::GitRemote),
        ("Git: Clone repository…", Act::GitClone),
        ("Git: Abort merge", Act::GitAbort),
        ("Git: Sign in…", Act::GitSignIn),
        (
            "Git: Show file history",
            Act::ShowRight(crate::app::RightView::History),
        ),
        ("Read the vault again", Act::Cmd(Command::Reload)),
        ("Save now", Act::Save),
        ("Show the keys", Act::Help),
        ("Open online documentation", Act::Docs),
        ("Redraw the screen", Act::Redraw),
        ("Suspend (fg comes back)", Act::Suspend),
        ("Quit (saves first)", Act::Quit),
    ];
    // the reading view is the terminal's own (above); Live Preview and Source are both the
    // editor here: no command for them
    core.retain(|e| {
        e.as_ref().is_some_and(|e| {
            !["Toggle reading view", "Toggle Live Preview/Source mode"].contains(&e.name)
        })
    });
    // (a command the core has that is not placed above comes last)
    v.extend(
        core.into_iter()
            .flatten()
            .map(|e| (e.name, Act::Cmd(e.command))),
    );
    v
}

/// The entries of the picker `p` for what is typed in it, as the window lists them.
pub fn items(app: &App, p: &Picker) -> Vec<Item> {
    let q = p.field.text.as_str();
    let v = &app.core.vault;
    let it = |name: String, hint: String, act: Act| Item { name, hint, act };
    if let Some(found) = crate::agent::items(app, &p.kind, q) {
        return found;
    }
    if let Some(found) = crate::web::items(app, &p.kind, q) {
        return found;
    }
    match &p.kind {
        // (the agent's and the web's: listed above)
        PKind::AgentAnswer
        | PKind::AgentPick
        | PKind::AgentSessions
        | PKind::AgentModels
        | PKind::AgentImport
        | PKind::WebEngine
        | PKind::WebEngines => vec![],
        // (each script of the vault is a command of its own)
        PKind::Commands => command::rank(
            commands()
                .into_iter()
                .map(|(n, a)| (n, keys::key_of(&a), a))
                .collect(),
            command::scripts(v)
                .into_iter()
                .chain(command::git(&app.core))
                .map(|(n, c)| (n, String::new(), Act::Cmd(c)))
                .collect(),
            q,
        )
        .into_iter()
        .map(|(n, k, a)| it(n, k, a))
        .collect(),
        PKind::Trash => {
            let items = &app.core.trash;
            let mut out: Vec<Item> = items
                .iter()
                .filter(|i| fuzzy(q, &i.name).is_some())
                .map(|i| {
                    let size = if i.dir {
                        tr("{} files").replace("{}", &i.files.len().to_string())
                    } else {
                        notes_core::content::size_text(i.size)
                    };
                    it(
                        i.name.clone(),
                        format!(
                            "{} · {size}",
                            tr("Restores to “{}”").replace("{}", &rel_str(&i.back_to()))
                        ),
                        Act::ShowTrashed(i.name.clone()),
                    )
                })
                .collect();
            if items.is_empty() {
                out.push(it(
                    tr("The trash is empty.").to_string(),
                    String::new(),
                    Act::Escape,
                ));
            } else if fuzzy(q, tr("Empty trash")).is_some() {
                out.push(it(
                    tr("Empty trash").to_string(),
                    String::new(),
                    Act::Cmd(Command::EmptyTrash),
                ));
            }
            out
        }
        PKind::ScriptPick(rel) => {
            let options = match notes_script::run_of(&app.core, rel).map(|r| &r.state) {
                Some(notes_script::State::Input(question)) => question.options.clone(),
                _ => vec![],
            };
            options
                .into_iter()
                .filter(|o| fuzzy(q, o).is_some())
                .map(|o| {
                    it(
                        o.clone(),
                        String::new(),
                        Act::Cmd(Command::AnswerScript {
                            rel: rel.clone(),
                            answer: o,
                        }),
                    )
                })
                .collect()
        }
        PKind::Switcher | PKind::Templates | PKind::Merge => {
            let pool = match p.kind {
                PKind::Templates => Pool::Templates,
                PKind::Merge => Pool::Notes,
                _ => Pool::Switcher,
            };
            let mut out: Vec<Item> = command::candidates(v, pool, q)
                .into_iter()
                .map(|(n, r)| {
                    let folder = r.parent().map(rel_str).unwrap_or_default();
                    let act = match p.kind {
                        PKind::Templates => Act::Cmd(Command::InsertTemplate {
                            template: r,
                            at: None,
                        }),
                        PKind::Merge => Act::Cmd(Command::MergeInto(r)),
                        _ => Act::Cmd(Command::Open {
                            rel: r,
                            new_tab: false,
                        }),
                    };
                    it(n, folder, act)
                })
                .collect();
            if p.kind == PKind::Switcher && !q.trim().is_empty() && v.resolve(q).is_none() {
                out.push(it(
                    format!("{} “{}”", tr("Create"), q.trim()),
                    "Enter".into(),
                    Act::Cmd(Command::OpenLink(q.trim().to_string())),
                ));
            }
            if p.kind == PKind::Templates && out.is_empty() && q.is_empty() {
                out.push(it(
                    tr("No templates in folder “{}” — add notes there.")
                        .replace("{}", &v.config.template_folder),
                    String::new(),
                    Act::Escape,
                ));
            }
            out
        }
        PKind::MoveTo(from) => command::move_targets(v, from, q)
            .into_iter()
            .map(|(n, f)| {
                it(
                    n,
                    String::new(),
                    Act::Cmd(Command::Move {
                        from: from.clone(),
                        to_folder: f,
                    }),
                )
            })
            .collect(),
        PKind::Vaults => {
            let mut out: Vec<Item> = app
                .core
                .vaults
                .iter()
                .filter(|d| fuzzy(q, &vault_name(d)).is_some())
                .map(|d| {
                    let current = v.root.as_ref() == Some(d);
                    let hint = if current {
                        format!("{} · {}", tr("current"), d.display())
                    } else {
                        d.display().to_string()
                    };
                    it(
                        vault_name(d),
                        hint,
                        if current {
                            Act::Escape
                        } else {
                            Act::Cmd(Command::SwitchVault(d.clone()))
                        },
                    )
                })
                .collect();
            out.push(it(
                tr("Open folder…").to_string(),
                String::new(),
                Act::AskFolder,
            ));
            out
        }
        PKind::SaveLayout | PKind::Layouts => {
            let ws = &app.core.workspaces;
            let mut out: Vec<Item> = ws
                .keys()
                .filter(|n| fuzzy(q, n).is_some())
                .map(|n| {
                    let act = if p.kind == PKind::Layouts {
                        Act::LoadLayout(n.clone())
                    } else {
                        Act::Cmd(Command::SaveLayout {
                            name: n.clone(),
                            left: app.left,
                            right: app.right,
                        })
                    };
                    it(
                        n.clone(),
                        if *n == app.core.workspace {
                            tr("current").to_string()
                        } else {
                            String::new()
                        },
                        act,
                    )
                })
                .collect();
            if p.kind == PKind::SaveLayout && !q.trim().is_empty() && !ws.contains_key(q.trim()) {
                out.insert(
                    0,
                    it(
                        format!("{} “{}”", tr("Save as"), q.trim()),
                        "Enter".into(),
                        Act::Cmd(Command::SaveLayout {
                            name: q.trim().to_string(),
                            left: app.left,
                            right: app.right,
                        }),
                    ),
                );
            }
            if out.is_empty() {
                out.push(it(
                    tr("No saved layouts yet — use “Workspaces: Save layout…”").to_string(),
                    String::new(),
                    Act::Palette(PKind::SaveLayout),
                ));
            }
            out
        }
        PKind::Settings => {
            let named: Vec<(&'static str, String, Act)> = settings(app);
            named
                .into_iter()
                .filter(|(n, _, _)| fuzzy(q, tr(n)).is_some() || fuzzy(q, n).is_some())
                .map(|(n, h, a)| it(tr(n).to_string(), h, a))
                .collect()
        }
        PKind::Language => notes_core::i18n::LANGUAGES
            .iter()
            .enumerate()
            .filter(|(_, l)| fuzzy(q, l).is_some())
            .map(|(i, l)| {
                it(
                    l.to_string(),
                    if i == notes_core::i18n::lang() {
                        tr("current").to_string()
                    } else {
                        String::new()
                    },
                    Act::Cmd(Command::SetPref(Pref::Language(i))),
                )
            })
            .collect(),
        PKind::ManageVaults => {
            let mut out = vec![
                it(
                    tr("Create new vault").to_string(),
                    tr("Create a new vault in a folder.").to_string(),
                    Act::NewVault,
                ),
                it(
                    tr("Open folder as vault").to_string(),
                    tr("Choose an existing folder of Markdown files.").to_string(),
                    Act::AskFolder,
                ),
                it(
                    tr("Git: Clone repository…").to_string(),
                    tr("Clone a vault from a git remote.").to_string(),
                    Act::GitClone,
                ),
            ];
            for d in &app.core.vaults {
                let current = v.root.as_ref() == Some(d);
                let name = vault_name(d);
                out.push(it(
                    format!("{}: {name}", tr("Preferences…")),
                    d.display().to_string(),
                    Act::Palette(PKind::VaultPrefs(d.clone())),
                ));
                if current {
                    out.push(it(
                        name,
                        format!("{} · {}", tr("current"), d.display()),
                        Act::Escape,
                    ));
                } else {
                    out.push(it(
                        name.clone(),
                        d.display().to_string(),
                        Act::Cmd(Command::SwitchVault(d.clone())),
                    ));
                    // (the open vault stays in the list, as in the window)
                    out.push(it(
                        format!("{}: {name}", tr("Remove from list")),
                        d.display().to_string(),
                        Act::Cmd(Command::ForgetVault(d.clone())),
                    ));
                }
            }
            out.retain(|i| fuzzy(q, &i.name).is_some());
            out
        }
        PKind::VaultPrefs(d) => {
            let mut out: Vec<Item> = notes_core::settings::VaultFolder::ALL
                .into_iter()
                .map(|which| {
                    it(
                        tr(which.name()).to_string(),
                        app.core.vault_folder(d, which),
                        Act::AskVaultFolder(d.clone(), which),
                    )
                })
                .collect();
            // (its own sign-in at its remote: before the one kept for the host)
            match app.core.vault_remote_host(d) {
                Some(host) => out.push(it(tr("Git: Sign in for this vault…").to_string(), host, Act::VaultSignIn(d.clone()))),
                None => out.push(it(tr("Git: Sign in for this vault…").to_string(), tr("This vault has no remote to sign in at (only https:// remotes are signed in at).").to_string(), Act::Escape)),
            }
            if let Some((host, refused)) = app.core.vault_signin(d) {
                let shown = if refused {
                    format!("{host} · {}", tr("not accepted when last offered"))
                } else {
                    host
                };
                out.push(it(
                    tr("Git: Forget this vault's sign-in").to_string(),
                    shown,
                    Act::Cmd(Command::VaultSignOut { vault: d.clone() }),
                ));
            }
            out.retain(|i| fuzzy(q, &i.name).is_some());
            out
        }
        PKind::PropType(rel, key) => {
            let now = v
                .note(rel)
                .and_then(|n| notes_core::props::parse(&n.text))
                .and_then(|(ps, _)| ps.into_iter().find(|p| p.key == *key))
                .map(|p| notes_core::props::kind(&p));
            notes_core::props::KINDS
                .iter()
                .filter(|(_, n)| fuzzy(q, tr(n)).is_some())
                .map(|(k, n)| {
                    it(
                        tr(n).to_string(),
                        if now == Some(*k) {
                            tr("current").to_string()
                        } else {
                            String::new()
                        },
                        if now == Some(*k) {
                            Act::Escape
                        } else {
                            Act::Cmd(Command::RetypeProperty {
                                rel: rel.clone(),
                                key: key.clone(),
                                to: *k,
                            })
                        },
                    )
                })
                .collect()
        }
        PKind::RestoreTo(dests) => dests
            .iter()
            .filter(|d| fuzzy(q, &rel_str(d)).is_some())
            .map(|d| it(rel_str(d), String::new(), Act::RestoreTo(d.clone())))
            .collect(),
    }
}

/// The settings the terminal offers, as the window's settings name them, with what each is
/// now and what taking it does (a switch is turned over at once, a text asked for). What
/// only a window has (colours, fonts, the ribbon, hotkeys) is left out.
pub fn settings(app: &App) -> Vec<(&'static str, String, Act)> {
    let (s, ws) = (&app.core.stored, &app.core.ws);
    let on = |b: bool| tr(if b { "on" } else { "off" }).to_string();
    let set = |p: Pref| Act::Cmd(Command::SetPref(p));
    let mut v = vec![
        (
            "Default view for new tabs",
            tr(if ws.default_reading {
                "Reading view"
            } else {
                "Editing view"
            })
            .to_string(),
            set(Pref::Reading(!ws.default_reading)),
        ),
        (
            "Default editing mode",
            tr(if ws.default_mode == notes_core::workspace::Mode::Source {
                "Source mode"
            } else {
                "Live Preview"
            })
            .to_string(),
            set(Pref::SourceMode(
                ws.default_mode != notes_core::workspace::Mode::Source,
            )),
        ),
        (
            "Readable line length",
            on(s.readable),
            set(Pref::Readable(!s.readable)),
        ),
        (
            "Smart quotes",
            on(s.smart_quotes),
            set(Pref::SmartQuotes(!s.smart_quotes)),
        ),
        (
            "Smart dashes",
            on(s.smart_dashes),
            set(Pref::SmartDashes(!s.smart_dashes)),
        ),
        (
            "Text Replacement",
            on(s.text_replace),
            set(Pref::TextReplace(!s.text_replace)),
        ),
        (
            "Git: Show changes side by side",
            on(s.diff_split),
            set(Pref::DiffSplit(!s.diff_split)),
        ),
        (
            "Git: Check the remote in the background",
            on(s.git_auto_fetch),
            set(Pref::GitAutoFetch(!s.git_auto_fetch)),
        ),
        (
            PrefText::FetchMinutes.name(),
            PrefText::FetchMinutes.value(app),
            Act::AskPref(PrefText::FetchMinutes),
        ),
        (
            "Language",
            notes_core::i18n::LANGUAGES[notes_core::i18n::lang()].to_string(),
            Act::Palette(PKind::Language),
        ),
    ];
    // (the folders for templates, attachments and unique notes are each vault's own)
    if let Some(open) = &app.core.vault.root {
        v.push(("Vault preferences…", vault_name(open), Act::VaultPrefs));
    }
    for p in [PrefText::SnapshotMinutes, PrefText::SnapshotDays]
        .into_iter()
        .chain(notes_core::content::Limit::ALL.map(PrefText::Limit))
    {
        v.push((p.name(), p.value(app), Act::AskPref(p)));
    }
    // the remotes a sign-in is kept for (the window's settings page “Git” lists them)
    for (host, refused) in app.core.git_signins() {
        let shown = if refused {
            format!("{host} · {}", tr("not accepted when last offered"))
        } else {
            host.clone()
        };
        v.push((
            "Git: Forget the sign-in",
            shown,
            Act::Cmd(Command::GitSignOut { host: Some(host) }),
        ));
    }
    v.extend(crate::agent::settings(app));
    v
}

/// What taking an entry in a new tab does: a file opens in one; anything else is as taken.
pub fn in_new_tab(act: Act) -> Act {
    match act {
        Act::Cmd(Command::Open { rel, .. }) => Act::Cmd(Command::Open { rel, new_tab: true }),
        Act::Cmd(Command::Show { tab, .. }) => Act::Cmd(Command::Show { tab, new_tab: true }),
        a => a,
    }
}

/// The picker can be opened where the app is now: a template goes into a note, a merge and
/// a move need a file (as in the window, which offers them only then).
pub fn can_open(app: &App, kind: &PKind) -> bool {
    match kind {
        PKind::Templates => matches!(app.core.ws.tab(), Tab::Note(_)),
        PKind::Merge => app.core.ws.current().is_some(),
        _ => {
            app.core.vault.root.is_some()
                || matches!(
                    kind,
                    PKind::Vaults
                        | PKind::Commands
                        | PKind::Settings
                        | PKind::Language
                        | PKind::WebEngine
                        | PKind::WebEngines
                        | PKind::ManageVaults
                        | PKind::VaultPrefs(_)
                )
        }
    }
}
