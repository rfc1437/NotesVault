//! What the user can ask of the app, whatever the frontend: a `Command` is run by
//! `crate::app::Core::run`, and what came of it is told by the `Effect`s it returns. The
//! frontends turn keys, clicks and menu items into commands; the command palette of each lists
//! the same ones (`catalogue`) under the same names, and finds them the same way (`rank`), as
//! the quick switcher finds files (`candidates`).
use crate::index::fuzzy_rank;
use crate::md::{fuzzy, is_image};
use crate::paths::rel_str;
use crate::vault::Vault;
use crate::workspace::{Mode, Tab};
use std::path::PathBuf;

/// Something the user asked for. Plain data: paths relative to the vault, names, lines, byte
/// ranges.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Show a file of the vault, in a new tab or in the active one. A file the app does not
    /// show itself is handed to the system.
    Open {
        rel: PathBuf,
        new_tab: bool,
    },
    /// Show the note at `rel` (in a new tab or the active one) at its line `line`
    /// (`Effect::ShowLine`): a search result.
    OpenAt {
        rel: PathBuf,
        line: usize,
        new_tab: bool,
    },
    /// Follow a link: `Note`, `Note#Heading`, `Note#^block`, `#Heading`. Where it means no
    /// note, a note of that name is made.
    OpenLink(String),
    /// Show a tab that is no file (the graph, a web page, an empty tab).
    Show {
        tab: Tab,
        new_tab: bool,
    },
    /// A new note in this folder (empty: the vault's own).
    NewNote(PathBuf),
    NewCanvas,
    /// A new folder in this one; `Core::new_folder` also tells which.
    NewFolder(PathBuf),
    /// A new base in this folder; none: the folder of the file shown.
    NewBase(Option<PathBuf>),
    NewTab,
    /// Today's daily note.
    Daily,
    RandomNote,
    /// A note named by the current time.
    UniqueNote,
    Rename {
        rel: PathBuf,
        name: String,
    },
    /// Move a file or folder into another folder.
    Move {
        from: PathBuf,
        to_folder: PathBuf,
    },
    /// Move a file or folder to the vault's trash.
    Trash(PathBuf),
    /// Read what is in the vault's trash again (`Core::trash`); showing the trash tab
    /// (`Tab::Trash`) reads it too.
    ListTrash,
    /// Put the item of this name in the trash back into the vault (`Vault::restore_trashed`).
    RestoreTrashed(String),
    /// Remove the item of this name from the trash for good (the frontend asked the user first).
    DeleteTrashed(String),
    /// Remove everything in the trash for good (the frontend asked the user first).
    EmptyTrash,
    /// Check or uncheck the task in line `line` of the note.
    ToggleTask {
        rel: PathBuf,
        line: usize,
    },
    /// The note holds `text` now, as typed.
    SetText {
        rel: PathBuf,
        text: String,
    },
    /// Insert `text` into the note before line `at` (none: at the end).
    InsertText {
        rel: PathBuf,
        at: Option<usize>,
        text: String,
    },
    /// Insert the template into the note shown, before line `at` (none: at the end).
    InsertTemplate {
        template: PathBuf,
        at: Option<usize>,
    },
    /// Insert a new base into the note shown, before line `at` (none: at the end).
    InsertBase {
        at: Option<usize>,
    },
    /// Append the file shown to this note, point links at it, and trash the file shown.
    MergeInto(PathBuf),
    /// Move the bytes `range` of the note into a new note, linked from where they were.
    Extract {
        rel: PathBuf,
        range: (usize, usize),
    },
    /// Bookmark this file, or take the bookmark away; none: the file shown.
    ToggleBookmark(Option<PathBuf>),
    SelectTab(usize),
    /// Close this tab; none: the active one.
    CloseTab(Option<usize>),
    /// Put the tab at `from` into slot `to` (before the tab now at that index).
    MoveTab {
        from: usize,
        to: usize,
    },
    Back,
    Forward,
    ToggleReading,
    ToggleLiveSource,
    SetMode(Mode),
    /// Leave the open vault for the one in this folder, with the tabs it had.
    SwitchVault(PathBuf),
    /// The vault is no longer listed; its tabs are forgotten.
    ForgetVault(PathBuf),
    /// Make a vault folder `name` in `parent` and open it.
    CreateVault {
        parent: PathBuf,
        name: String,
    },
    /// Keep the open tabs and the side panels shown as a layout of this name.
    SaveLayout {
        name: String,
        left: bool,
        right: bool,
    },
    /// Bring back the layout of this name (`Core::load_layout` also tells the side panels).
    LoadLayout(String),
    ClearRecent,
    /// Read the whole vault again, watching it where it was not watched.
    Reload,
    /// Set the property `key` of the note to `value`, or remove it (none), by the rules of
    /// the property editor (`props::edit`): what it does not understand stays as it is.
    SetProperty {
        rel: PathBuf,
        key: String,
        value: Option<crate::props::Val>,
    },
    /// Add the property `key` to the note, empty (`props::blank`).
    AddProperty {
        rel: PathBuf,
        key: String,
    },
    /// Give the property `key` another type (`props::convert`).
    RetypeProperty {
        rel: PathBuf,
        key: String,
        to: crate::props::Kind,
    },
    /// Put this text (a snapshot's) in place of the note (`Vault::restore_snapshot`).
    RestoreSnapshot {
        rel: PathBuf,
        text: String,
    },
    /// Change a preference, and save the settings.
    SetPref(crate::settings::Pref),
    /// A new script in this folder; none: the folder of the scripts (`crate::script::FOLDER`).
    NewScript(Option<PathBuf>),
    /// Run this script, and show what it prints in a tab; none: the script the active tab
    /// shows (or shows the output of).
    RunScript(Option<PathBuf>),
    /// Stop the run of this script; none: of the one the active tab shows, else every run.
    StopScript(Option<PathBuf>),
    /// The answer to what the run of this script asks before it renames, moves or trashes
    /// (`crate::script::State::Asking`): it goes on, or is stopped.
    AllowScript {
        rel: PathBuf,
        allow: bool,
    },
    /// The user's answer to what the run of this script asks them (`vault.ask`,
    /// `vault.pick`): the text typed, or the choice made.
    AnswerScript {
        rel: PathBuf,
        answer: String,
    },
    /// Send the message `text` to the agent (`crate::agent::Host`). With it goes what the
    /// user is looking at, where the frontend shows that above the field and the user left
    /// it there: the note shown, the line the cursor is in (from 0), and what is selected.
    AgentSend {
        text: String,
        note: Option<PathBuf>,
        line: Option<usize>,
        selection: String,
    },
    /// Stop the turn of the agent that runs.
    AgentStop,
    /// Start a new session of the agent.
    AgentNew,
    /// The user's word on the change the agent asks for.
    AgentDecide(crate::agent::Answer),
    /// The user's answer to what the agent's code asks them.
    AgentAnswer(String),
    /// Ask this model from the next message of the session on; empty: the one of the settings.
    AgentModel(String),
    /// Go on with the session of the agent that is kept under this name, in place of the
    /// one there is (which is kept).
    AgentResume(String),
    /// The session kept under the name `id` is called `title` from now on.
    AgentRename {
        id: String,
        title: String,
    },
    /// The session kept under this name is kept no longer.
    AgentDelete(String),
    /// Read the history of this file of the vault for the panel that shows it
    /// (`crate::git::Host::follow`), in place of the one read before.
    GitLog(PathBuf),
    /// Read the next page of that history.
    GitLogMore,
    /// Commit all of the vault as it is, with this message, after all that was typed is
    /// saved (`Core::git_commit`).
    GitCommit {
        message: String,
    },
    /// Who makes the commits of this repository: written to its settings, and the commit
    /// that waited for it goes on.
    GitIdentity {
        name: String,
        email: String,
    },
    /// Make the vault's folder a git repository.
    GitInit,
    /// Merge the branch that the branch checked out follows into it (`Core::git_merge`).
    GitMerge,
    /// The file (none: the one shown), which a merge left in conflict, is settled as it is
    /// saved. `anyway`: also where it still holds the marks of the two sides.
    GitResolve {
        rel: Option<PathBuf>,
        anyway: bool,
    },
    /// Give up the merge that is going on (the frontend asked the user first).
    /// `expect`: where the repository stood when they were asked — the merge that was
    /// going on then is given up, and no other (`Core::git_abort_merge`).
    GitAbortMerge {
        expect: Option<crate::git::Standing>,
    },
    /// Fetch what the remote has (`Host::fetch`).
    GitFetch,
    /// Send the branch checked out to the remote (`Host::push`).
    GitPush,
    /// Fetch, and merge the upstream (`Host::pull`).
    GitPull,
    /// Check the remote for what waits to be pulled, in the background, and say so where
    /// commits wait (`Host::check`, announcing; `Core::git_check`).
    GitCheck,
    /// Clone the repository at `url` into a new folder `name` in `parent` (no name: the
    /// one the address ends in), and open it as a vault (`Core::git_clone`). Needs no
    /// vault to be open.
    GitClone {
        url: String,
        parent: PathBuf,
        name: String,
    },
    /// Give up what is being fetched, sent or cloned (`Host::cancel`).
    GitCancel,
    /// Ask the agent for a message for the next commit (`Host::suggest`).
    GitSuggest,
    /// Keep `user` and `secret` as what signs in at the git remote at `host` (none: the
    /// one of the repository's remote), and do again what failed for the want of it
    /// (`Host::sign_in`). The secret is not printed with the command (`Secret`).
    GitSignIn {
        host: Option<String>,
        user: String,
        secret: crate::secrets::Secret,
    },
    /// Forget what signs in at `host` (none: the host of the repository's remote).
    GitSignOut {
        host: Option<String>,
    },
    /// Keep `user` and `secret` as the sign-in of the listed vault `vault` alone, for the
    /// host of its remote: offered there before the one kept for the host (`GitSignIn`).
    VaultSignIn {
        vault: PathBuf,
        user: String,
        secret: crate::secrets::Secret,
    },
    /// Forget the sign-in the listed vault `vault` has of its own.
    VaultSignOut {
        vault: PathBuf,
    },
    /// The folder `which` of the listed vault `vault` is `folder` from now on.
    SetVaultFolder {
        vault: PathBuf,
        which: crate::settings::VaultFolder,
        folder: String,
    },
    /// Where the remote `origin` of the repository is.
    GitSetRemote {
        url: String,
    },
    /// Read what a diff tab shows (`Tab::Diff` of this file and commit), anew where it was
    /// read before (`crate::git::Host::compare`).
    GitDiff {
        rel: PathBuf,
        rev: Option<String>,
    },
    /// These are all the diff tabs the frontend has open, in every pane and window: what
    /// was read for a tab that is closed is let go.
    GitDiffKeep(Vec<Tab>),
    /// Ask the agent about a problem git had, in a new session shown in a tab
    /// (`Core::git_chat`): `about` (what was being done, why it was not — as
    /// `Effect::GitProblem` told them), or the last problem there was.
    GitChat {
        about: Option<(String, String)>,
    },
    /// Ask the agent to help settle the conflicts of the merge that is going on, in a new
    /// session shown in a tab (`Core::git_conflict_chat`).
    GitConflictChat,
    /// Show the changes of this file that are not committed, in a tab; none: of the file
    /// the active tab shows. An error where it has none.
    GitChanges(Option<PathBuf>),
    /// Ask again for the answer to the last message of the user.
    AgentRetry,
    /// The message of the user at place `item` of the session is `text` instead, and is
    /// sent again: what came after it is gone.
    AgentResend {
        item: usize,
        text: String,
    },
    /// Summarise the older turns of the session now, to make room in the model's context.
    AgentCompact,
    /// Save the session of the agent as a note of the vault, and show it.
    AgentSaveNote,
    /// The agent may search the web and read pages (`Settings::agent_web`), or no longer;
    /// none: the other way round from now. Where the frontend has no browser to give it,
    /// the user is told why instead (`Core::web_why`).
    AgentWeb(Option<bool>),
    /// Insert what the agent answered last into the note shown, before line `at` (none: at
    /// its end).
    AgentInsert {
        at: Option<usize>,
    },
}

/// The key a command is on, as shown: ⌘ on macOS and iOS, Ctrl elsewhere.
pub fn key_hint(k: &str) -> String {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        format!("⌘{k}")
    } else {
        format!("Ctrl+{k}")
    }
}

/// A command as the palette lists it: its name (English, `crate::i18n::tr` gives the one
/// shown), the keys it is on by default (empty: none), and what it runs.
pub struct Entry {
    pub name: &'static str,
    pub keys: String,
    pub command: Command,
}

/// The commands every frontend lists. A frontend adds what only it can do.
pub fn catalogue() -> Vec<Entry> {
    let e = |name, keys: String, command| Entry {
        name,
        keys,
        command,
    };
    vec![
        e(
            "Create new note",
            key_hint("N"),
            Command::NewNote(PathBuf::new()),
        ),
        e("Create new canvas", String::new(), Command::NewCanvas),
        e("Toggle reading view", key_hint("E"), Command::ToggleReading),
        e(
            "Toggle Live Preview/Source mode",
            String::new(),
            Command::ToggleLiveSource,
        ),
        e(
            "Open graph view",
            key_hint("G"),
            Command::Show {
                tab: Tab::Graph,
                new_tab: true,
            },
        ),
        e("Open today's daily note", String::new(), Command::Daily),
        e("New tab", key_hint("T"), Command::NewTab),
        e("Close current tab", key_hint("W"), Command::CloseTab(None)),
        e("Navigate back", String::new(), Command::Back),
        e("Navigate forward", String::new(), Command::Forward),
        e(
            "Bookmark/unbookmark current file",
            String::new(),
            Command::ToggleBookmark(None),
        ),
        e(
            "Bases: Create new base",
            String::new(),
            Command::NewBase(None),
        ),
        e(
            "Bases: Insert new base",
            String::new(),
            Command::InsertBase { at: None },
        ),
        e(
            "Open trash",
            String::new(),
            Command::Show {
                tab: Tab::Trash,
                new_tab: true,
            },
        ),
        e("Empty trash", String::new(), Command::EmptyTrash),
        e("Open random note", String::new(), Command::RandomNote),
        e("Create new unique note", String::new(), Command::UniqueNote),
        e(
            "Scripts: Create new script",
            String::new(),
            Command::NewScript(None),
        ),
        e(
            "Scripts: Run current script",
            String::new(),
            Command::RunScript(None),
        ),
        e(
            "Scripts: Stop running script",
            String::new(),
            Command::StopScript(None),
        ),
        e("Agent: New session", String::new(), Command::AgentNew),
        e("Agent: Stop", String::new(), Command::AgentStop),
        e(
            "Agent: Retry last message",
            String::new(),
            Command::AgentRetry,
        ),
        e(
            "Agent: Summarise older turns",
            String::new(),
            Command::AgentCompact,
        ),
        e(
            "Agent: Save session as note",
            String::new(),
            Command::AgentSaveNote,
        ),
        e(
            "Agent: Insert last answer into note",
            String::new(),
            Command::AgentInsert { at: None },
        ),
        e(
            "Agent: Toggle web access",
            String::new(),
            Command::AgentWeb(None),
        ),
        e(
            "Git: Show changes of current file",
            String::new(),
            Command::GitChanges(None),
        ),
        e(
            "Git: Initialise repository",
            String::new(),
            Command::GitInit,
        ),
        e("Git: Fetch", String::new(), Command::GitFetch),
        e("Git: Pull", String::new(), Command::GitPull),
        e("Git: Push", String::new(), Command::GitPush),
        e(
            "Git: Check for remote changes",
            String::new(),
            Command::GitCheck,
        ),
        e("Git: Cancel", String::new(), Command::GitCancel),
        e(
            "Git: Suggest commit message",
            String::new(),
            Command::GitSuggest,
        ),
        e(
            "Git: Ask the agent about the last problem",
            String::new(),
            Command::GitChat { about: None },
        ),
        e(
            "Git: Let the agent help with the conflicts",
            String::new(),
            Command::GitConflictChat,
        ),
        e(
            "Git: Sign out",
            String::new(),
            Command::GitSignOut { host: None },
        ),
        e("Git: Merge upstream", String::new(), Command::GitMerge),
        e(
            "Git: Mark file resolved",
            String::new(),
            Command::GitResolve {
                rel: None,
                anyway: false,
            },
        ),
        e(
            "Git: Mark file resolved (keep conflict markers)",
            String::new(),
            Command::GitResolve {
                rel: None,
                anyway: true,
            },
        ),
    ]
}

/// The scripts of the vault as the palette lists them, each a command of its own: its name
/// as shown ("Scripts: Run “Scripts/report”", the path without `.py`), and what runs it.
pub fn scripts(vault: &Vault) -> Vec<(String, Command)> {
    let name = |rel: &PathBuf| {
        crate::i18n::tr("Scripts: Run “{}”").replace("{}", &rel_str(&rel.with_extension("")))
    };
    vault
        .files
        .iter()
        .filter(|f| crate::script::is_script(f))
        .map(|f| (name(f), Command::RunScript(Some(f.clone()))))
        .collect()
}

/// What the palette lists of git beside the commands that are always there, each with its
/// name as shown: to read on in the history of a file, while the one that is shown has more
/// (`Command::GitLogMore`; the panel has a row for it).
pub fn git(core: &crate::app::Core) -> Vec<(String, Command)> {
    // (of the file shown: the history held may be of the one shown before, where its panel is not in sight)
    let more = core
        .git_log()
        .is_some_and(|log| log.more && !log.reading && core.git_file().as_ref() == Some(&log.rel));
    let mut listed: Vec<(String, Command)> = more
        .then(|| {
            (
                crate::i18n::tr("Git: Show more of the file history").to_string(),
                Command::GitLogMore,
            )
        })
        .into_iter()
        .collect();
    // a diff tab is shown: what its buttons and keys do
    if let Tab::Diff { rel, rev } = core.ws.tab() {
        // (not a file that is not in the vault, of what a pull would bring)
        if crate::git::diff_file_opens(rev.as_deref(), core.vault.holds(&rel)) {
            listed.push((
                crate::i18n::tr("Git: Open the file of these changes").to_string(),
                Command::Open {
                    rel,
                    new_tab: false,
                },
            ));
        }
        listed.push((
            crate::i18n::tr("Git: Toggle changes side by side").to_string(),
            Command::SetPref(crate::settings::Pref::DiffSplit(!core.stored.diff_split)),
        ));
    }
    listed
}

/// The palette's list for the search `q`: the entries (name, keys, what it runs) whose name,
/// as shown or in English, matches, and those of `more`, which are named as they are shown
/// (the scripts of the vault: `scripts`); the best match first, equal matches (and all of
/// them for an empty search) in the alphabetical order of the names shown. The names come
/// back as shown.
pub fn rank<T>(
    entries: Vec<(&'static str, String, T)>,
    more: Vec<(String, String, T)>,
    q: &str,
) -> Vec<(String, String, T)> {
    // the name shown is looked up once for each entry: the order compares what was looked up,
    // never the language as it is at the moment of a comparison (a sort whose keys change
    // under it is no order, and Rust's sort may panic on one)
    let mut v: Vec<(usize, String, (String, String, T))> = entries
        .into_iter()
        .filter_map(|(en, k, a)| {
            let shown = crate::i18n::tr(en).to_string();
            let score = fuzzy(q, &shown).or_else(|| fuzzy(q, en))?;
            Some((score, shown.to_lowercase(), (shown, k, a)))
        })
        .chain(more.into_iter().filter_map(|(shown, k, a)| {
            Some((fuzzy(q, &shown)?, shown.to_lowercase(), (shown, k, a)))
        }))
        .collect();
    // best match first; equal matches (and an empty search) in alphabetical order, names that
    // differ in case alone by the name itself (so the order never depends on the input's)
    v.sort_by(|(sa, la, (na, ..)), (sb, lb, (nb, ..))| {
        sa.cmp(sb).then_with(|| la.cmp(lb)).then_with(|| na.cmp(nb))
    });
    v.into_iter().map(|(_, _, e)| e).collect()
}

/// The files a picker offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pool {
    /// notes and files (the quick switcher)
    Files,
    /// notes, each also by its aliases (shown as `alias → name`), and files
    Switcher,
    /// the templates
    Templates,
    /// the notes
    Notes,
    /// notes and pictures (cards of a canvas)
    Cards,
}

/// What a picker lists for the search `q`: the name shown and the file, the best match first,
/// at most 60.
pub fn candidates(vault: &Vault, pool: Pool, q: &str) -> Vec<(String, PathBuf)> {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::RANKINGS);
    let pool: Vec<(String, PathBuf)> = match pool {
        Pool::Templates => vault
            .templates()
            .into_iter()
            .map(|n| (n.name.clone(), n.rel.clone()))
            .collect(),
        Pool::Notes => vault
            .notes()
            .iter()
            .map(|n| (n.name.clone(), n.rel.clone()))
            .collect(),
        Pool::Cards => vault
            .notes()
            .iter()
            .map(|n| (n.name.clone(), n.rel.clone()))
            .chain(
                vault
                    .files
                    .iter()
                    .filter(|f| is_image(&rel_str(f)))
                    .map(|f| (rel_str(f), f.clone())),
            )
            .collect(),
        Pool::Files | Pool::Switcher => {
            let by_alias = pool == Pool::Switcher;
            let aliases = |n: &crate::note::Note| {
                n.aliases
                    .iter()
                    .filter(|_| by_alias)
                    .map(|a| (format!("{a} → {}", n.name), n.rel.clone()))
                    .collect::<Vec<_>>()
            };
            vault
                .notes()
                .iter()
                .flat_map(|n| std::iter::once((n.name.clone(), n.rel.clone())).chain(aliases(n)))
                .chain(vault.files.iter().map(|f| {
                    (
                        f.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        f.clone(),
                    )
                }))
                .collect()
        }
    };
    let mut v: Vec<(usize, (String, PathBuf))> = pool
        .into_iter()
        .filter_map(|(n, r)| fuzzy_rank(q, &n, &r).map(|s| (s, (n, r))))
        .collect();
    v.sort_by_key(|(s, _)| *s);
    v.into_iter().take(60).map(|(_, x)| x).collect()
}

/// The folders a file or folder at `from` can be moved into for the search `q`: the vault's
/// own (shown as `/`) and every other folder, but not the one it is in nor itself and what is
/// inside it; the best match first, equal ones in alphabetical order.
pub fn move_targets(vault: &Vault, from: &std::path::Path, q: &str) -> Vec<(String, PathBuf)> {
    let here = from
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    let mut v: Vec<(usize, (String, PathBuf))> = std::iter::once(PathBuf::new())
        .chain(vault.folders.iter().cloned())
        .filter(|f| *f != here && !f.starts_with(from))
        .filter_map(|f| {
            let shown = if f.as_os_str().is_empty() {
                "/".to_string()
            } else {
                rel_str(&f)
            };
            fuzzy(q, &shown).map(|s| (s, (shown, f)))
        })
        .collect();
    v.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.0.to_lowercase().cmp(&b.1.0.to_lowercase()))
    });
    v.into_iter().map(|(_, x)| x).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A vault of these files, in a folder of the test's own (gone again at its end).
    fn vault(name: &str, files: &[(&str, &str)]) -> (crate::test_hooks::TestDir, Vault) {
        let d = crate::test_hooks::TestDir::new(&format!("nv-core-cmd-{name}"));
        for (f, t) in files {
            fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            fs::write(d.join(f), t).unwrap();
        }
        let v = Vault::open(d.to_path_buf());
        (d, v)
    }

    /// The quick switcher finds a note by its aliases too; the other pickers by name alone.
    #[test]
    fn the_switcher_finds_notes_by_alias() {
        let (_d, v) = vault(
            "alias",
            &[
                ("Plan.md", "---\naliases: [Roadmap]\n---\nplan"),
                ("Other.md", "o"),
            ],
        );
        assert_eq!(
            candidates(&v, Pool::Switcher, "roadm"),
            [("Roadmap → Plan".to_string(), PathBuf::from("Plan.md"))]
        );
        assert!(
            candidates(&v, Pool::Files, "roadm").is_empty()
                && candidates(&v, Pool::Notes, "roadm").is_empty()
        );
        assert_eq!(
            candidates(&v, Pool::Switcher, "oth")[0].1,
            PathBuf::from("Other.md")
        );
    }

    /// Each script of the vault is a command of the palette, found by its name and folder,
    /// among the commands the app has.
    #[test]
    fn the_palette_lists_the_scripts_of_the_vault() {
        let (_d, v) = vault(
            "scripts",
            &[
                ("Scripts/report.py", "print(1)"),
                ("tidy.PY", ""),
                ("Note.md", "n"),
                ("pic.png", "x"),
            ],
        );
        let found = scripts(&v);
        assert_eq!(
            found.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["Scripts: Run “Scripts/report”", "Scripts: Run “tidy”"]
        );
        assert_eq!(
            found[0].1,
            Command::RunScript(Some("Scripts/report.py".into()))
        );
        let listed = |q: &str| {
            rank(
                vec![("Scripts: Run current script", String::new(), None)],
                found
                    .iter()
                    .map(|(n, c)| (n.clone(), String::new(), Some(c.clone())))
                    .collect(),
                q,
            )
            .into_iter()
            .map(|(n, _, _)| n)
            .collect::<Vec<_>>()
        };
        assert_eq!(
            listed(""),
            [
                "Scripts: Run current script",
                "Scripts: Run “Scripts/report”",
                "Scripts: Run “tidy”"
            ]
        );
        assert_eq!(listed("report"), ["Scripts: Run “Scripts/report”"]);
        assert!(listed("nothing like it").is_empty());
    }

    /// The palette's order is a total order of the entries, whatever order they come in: the
    /// best match first, equal ones by the name shown (case aside), in either language. (A
    /// comparison that looked the language up each time was none once another thread switched
    /// it: the sort panicked.)
    #[test]
    fn the_palette_order_is_total() {
        let names: Vec<&'static str> = catalogue()
            .iter()
            .map(|e| e.name)
            .chain([
                "Zeta",
                "alpha",
                "Alpha",
                "Search in all files",
                "Open settings",
                "Ö umlaut",
            ])
            .collect();
        for lang in [0, 1] {
            crate::i18n::set_lang(lang);
            for q in ["", "n", "new", "open", "tab", "bases", "note", "x", "Ö"] {
                let ranked = |order: &[&'static str]| {
                    rank(
                        order.iter().map(|n| (*n, String::new(), *n)).collect(),
                        vec![],
                        q,
                    )
                    .into_iter()
                    .map(|(_, _, n)| n)
                    .collect::<Vec<_>>()
                };
                let want = ranked(&names);
                // a total order sorts every arrangement alike: reversed, rotated, swapped in pairs
                let mut rev = names.clone();
                rev.reverse();
                assert_eq!(ranked(&rev), want, "{q:?}");
                for i in 0..names.len() {
                    let mut rot = names.clone();
                    rot.rotate_left(i);
                    let mut swapped = names.clone();
                    swapped.swap(i, (i + 1) % names.len());
                    assert_eq!(
                        (ranked(&rot), ranked(&swapped)),
                        (want.clone(), want.clone()),
                        "{q:?}"
                    );
                }
                // and each pair in the order the score and the name shown say
                let key = |n: &str| {
                    (
                        fuzzy(q, crate::i18n::tr(n))
                            .or_else(|| fuzzy(q, n))
                            .unwrap(),
                        crate::i18n::tr(n).to_lowercase(),
                        crate::i18n::tr(n).to_string(),
                    )
                };
                assert!(
                    want.windows(2).all(|w| key(w[0]) <= key(w[1])),
                    "{q:?}: {want:?}"
                );
            }
        }
        crate::i18n::set_lang(0);
    }

    /// A file moves into any folder but its own, a folder not into itself or what it holds.
    #[test]
    fn move_targets_leave_out_where_it_is() {
        let (_d, v) = vault(
            "move",
            &[("A/Note.md", "n"), ("A/Deep/x.md", "x"), ("B/y.md", "y")],
        );
        let names = |from: &str, q: &str| {
            move_targets(&v, std::path::Path::new(from), q)
                .into_iter()
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        assert_eq!(names("A/Note.md", ""), ["/", "A/Deep", "B"]);
        assert_eq!(names("A", ""), ["B"]);
        assert_eq!(names("B/y.md", "deep"), ["A/Deep"]);
        assert_eq!(
            move_targets(&v, std::path::Path::new("Top.md"), "")[0].1,
            PathBuf::from("A")
        );
    }
}
