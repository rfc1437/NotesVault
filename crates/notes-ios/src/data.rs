//! What the app shows, as flat data for Swift: owned copies of what the core lends (the
//! file tree, the tabs, the palette, the pickers, the search, a note as blocks and spans).
//! Made on the core's thread, each time it is asked for: nothing of it is kept in step by
//! hand. A file is named by its path in the vault with `/` between the folders
//! (`paths::rel_str`), a line by its number from 0, a place in a text in UTF-16 units
//! (`crate::offsets`).
use crate::base::{BaseLayout, BaseOp};
use crate::command::{Command, Mode, PropertyKind};
use crate::content::FileKind;
use crate::edit::{EditAct, EditMenu};
use crate::git::GitKind;
use crate::offsets::{line_starts, unit_of};
use crate::thread::Host;
use notes_core::bases::shown::LAYOUTS;
use notes_core::command::{self, Pool as CorePool};
use notes_core::i18n;
use notes_core::md::{self, doc};
use notes_core::paths::{rel_str, vault_name};
use notes_core::props;
use notes_core::vault::Effect as CoreEffect;
use notes_core::vault::Vault;
use notes_core::workspace::{Tab, tab_title};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// A row of the file tree, as it is in sight: a folder, or a note or file in an open one.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub rel: String,
    /// the name shown: a folder's, a note's without `.md`, a file's without its ending
    pub name: String,
    /// what a file that is no note is marked with (its ending, in capitals); else empty
    pub badge: String,
    /// how many folders it is inside
    pub depth: u32,
    pub folder: bool,
    /// a folder whose rows are shown (`NotesApp::toggle_folder`)
    pub open: bool,
    /// how the file differs from the last commit of the repository the vault is in; none:
    /// not at all, or there is none
    pub change: Option<GitKind>,
    /// a folder with a changed file below it
    pub changed: bool,
}

/// The rows of the file tree that are in sight (inside open folders), in the order the
/// window shows them (`Vault::tree`).
pub(crate) fn tree(host: &Host) -> Vec<TreeRow> {
    // depth first: a folder's own folders, then its notes and files
    fn walk(
        tree: &HashMap<PathBuf, notes_core::note::Folder>,
        collapsed: &BTreeSet<PathBuf>,
        changes: Option<&notes_core::git::Changes>,
        folder: &Path,
        depth: u32,
        out: &mut Vec<TreeRow>,
    ) {
        let Some(held) = tree.get(folder) else { return };
        for f in &held.folders {
            let open = !collapsed.contains(f);
            out.push(TreeRow {
                rel: rel_str(f),
                name: f
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                badge: String::new(),
                depth,
                folder: true,
                open,
                change: None,
                changed: changes.is_some_and(|c| c.within(f)),
            });
            if open {
                walk(tree, collapsed, changes, f, depth + 1, out);
            }
        }
        for (name, rel, badge) in &held.items {
            out.push(TreeRow {
                rel: rel_str(rel),
                name: name.clone(),
                badge: badge.clone(),
                depth,
                folder: false,
                open: false,
                change: changes.and_then(|c| c.kind(rel)).map(GitKind::from),
                changed: false,
            });
        }
    }
    let mut out = vec![];
    walk(
        &host.core.vault.tree(),
        &host.core.ws.collapsed,
        host.core.git_changes(),
        Path::new(""),
        0,
        &mut out,
    );
    out
}

/// What a tab shows.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKind {
    Empty,
    Note,
    Canvas,
    Base,
    /// the graph of the notes (`NotesApp::graph_step`)
    Graph,
    /// a file that is none of these (a script is one: shown as text, never run)
    File,
    /// what changed in the file `TabRow::rel` (`NotesApp::git_diff` with `TabRow::rev`)
    Diff,
    /// what the app has no view of
    Other,
}

/// One tab: what it shows, and how.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct TabRow {
    /// which tab this is, whatever it shows and wherever it stands
    pub id: u64,
    pub title: String,
    pub kind: TabKind,
    /// the file it shows, or whose changes it shows
    pub rel: Option<String>,
    /// of a diff tab: the commit whose changes it shows; none: those that are not committed
    pub rev: Option<String>,
    pub mode: Mode,
}

/// The tabs of the open vault.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Tabs {
    pub tabs: Vec<TabRow>,
    /// the tab shown, as it stands in `tabs`
    pub active: u32,
    /// `Command::Back` leads somewhere
    pub can_back: bool,
    pub can_forward: bool,
}

pub(crate) fn tabs(host: &Host) -> Tabs {
    let ws = &host.core.ws;
    let row = |t: &notes_core::workspace::TabS| {
        let kind = match &t.tab {
            Tab::Empty => TabKind::Empty,
            Tab::Note(_) => TabKind::Note,
            Tab::Canvas(_) => TabKind::Canvas,
            Tab::Base(_) => TabKind::Base,
            Tab::File(_) | Tab::Script(_) => TabKind::File,
            Tab::Graph => TabKind::Graph,
            Tab::Diff { .. } => TabKind::Diff,
            Tab::Output(_) | Tab::Agent | Tab::Web(_) | Tab::Trash => TabKind::Other,
        };
        let (rel, rev) = match &t.tab {
            Tab::Diff { rel, rev } => (Some(rel_str(rel)), rev.clone()),
            tab => (tab.file().map(|p| rel_str(p)), None),
        };
        TabRow {
            id: t.id,
            title: tab_title(&t.tab),
            kind,
            rel,
            rev,
            mode: t.mode.into(),
        }
    };
    Tabs {
        tabs: ws.tabs.iter().map(row).collect(),
        active: ws.active as u32,
        can_back: ws.hist_pos > 0,
        can_forward: ws.hist_pos + 1 < ws.hist.len(),
    }
}

/// What the app asks or shows before anything is run: the rows of the palette that are
/// the app's own, under the names the window lists them by.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// the quick switcher (`NotesApp::candidates` of `Pool::Switcher`)
    Switcher,
    /// a new name for the file shown (`Command::Rename`)
    Rename,
    /// a folder for the file shown (`NotesApp::move_targets`, `Command::Move`)
    Move,
    /// whether the file shown goes to the trash (`Command::Trash`)
    Trash,
    /// the vaults (`NotesApp::vaults`)
    Vaults,
    /// the settings (`NotesApp::prefs`)
    Settings,
    /// the headings of the note shown (`Note::outline`), to go to one (`Command::OpenAt`)
    Outline,
    /// fold all that folds in the note shown (`NotesApp::fold_all`), or nothing
    FoldAll,
    UnfoldAll,
    /// the name of a property to add to the note shown (`Command::AddProperty`)
    AddProperty,
    /// the search in all files (`NotesApp::search`, `Command::OpenAt`)
    Search,
    /// what is beside the note shown: the notes that link to it and name it, its links,
    /// the tags, its headings and properties (`Note`, `NotesApp::mentions`, `NotesApp::tags`)
    Inspector,
    /// a template for the note shown (`Pool::Templates`, `Command::InsertTemplate`)
    Template,
    /// the note the file shown is merged into (`Pool::Notes`, `Command::MergeInto`)
    Merge,
    /// what is selected in the editor becomes a note of its own (`Command::Extract`)
    Extract,
    /// the snapshots of the note shown (`NotesApp::snapshots`, `Command::RestoreSnapshot`)
    Recovery,
    /// the Git panel (`NotesApp::git`): the changed files, the message of a commit
    Git,
    /// the address of the remote (`Command::GitSetRemote`)
    GitRemote,
    /// whether the merge is given up (`GitConflicts::standing`, `Command::GitAbortMerge`)
    GitAbort,
    /// what signs in at the remote of the vault (`Command::GitSignIn`)
    GitSignIn,
    /// the address of a repository and the name of its folder (`Command::GitClone`)
    GitClone,
    /// the commits that changed the file shown (`NotesApp::git_log`)
    GitHistory,
    /// a file for the note shown, from the document picker (`NotesApp::attach`)
    Attach,
    /// a picture for the note shown, from the photo picker (`NotesApp::attach`)
    Photo,
    /// the share sheet for the file shown (`NotesApp::file_path`)
    Share,
    /// the preview of the system for the file shown (Quick Look, `NotesApp::file_path`)
    QuickLook,
    /// all of the text file shown, not its first megabytes (`NotesApp::text_file`, `whole`)
    LoadWhole,
    /// the filters of the base shown (`BaseSetup::filter_all`, `filter_view`, `BaseOp::Filter`)
    BaseFilter,
    /// what the view shown of the base is sorted and grouped by (`BaseSetup::sort`, `group`)
    BaseSort,
    /// the properties the view shown of the base shows, and their order (`BaseView::columns`)
    BaseProperties,
    /// the name, the layout and the options of the view shown of the base (`BaseOptions`)
    BaseSettings,
    /// the rows of the base shown as CSV, as a Markdown table, for the share sheet
    /// (`NotesApp::base_export`)
    BaseExport,
    BaseExportMarkdown,
    /// the link that opens the file shown from anywhere, to the pasteboard (`NotesApp::uri_for`)
    CopyLink,
    /// the command palette (`NotesApp::palette`): a key of its own, no row of itself
    Palette,
}

/// What taking a row of the palette does.
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum PaletteAct {
    /// run this (`NotesApp::run`)
    Run { command: Command },
    /// the app asks first, or shows something of its own
    Ask { ask: Ask },
    /// the editor of the note shown does this (`crate::edit::edit_commands`)
    Edit { act: EditAct },
    /// this is done to the base shown (`NotesApp::base_do`)
    Base { op: BaseOp },
    /// the canvas shown does this
    Canvas { act: CanvasAct },
}

/// What the bar and the menu of a card of a canvas do. The app knows where on the board
/// its middle is and which card is selected; what comes of it is a `CanvasOp`.
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum CanvasAct {
    /// a new text card in the middle of what is shown (`CanvasOp::Add`)
    AddCard,
    /// a note or file of the vault as a card: the app asks which (`Pool::Files`)
    AddNote,
    /// a web card: the app asks for its address
    AddLink,
    /// a group: the app asks for its label
    AddGroup,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    ZoomToFit,
    /// edit the text of the selected card (`CanvasOp::Edit`)
    Edit,
    /// an arrow from the selected card to the one tapped next (`CanvasOp::Connect`)
    Connect,
    /// the arrows of the selected card go (`CanvasOp::Disconnect`)
    Disconnect,
    /// the selected card goes, or the selected arrow
    Delete,
    /// the selected card gets this color (a preset `1` to `6`), or none
    Color {
        color: Option<String>,
    },
}

/// What the bar of a canvas does, as the palette names it (without `Canvas: ` before it).
pub(crate) fn canvas_acts() -> Vec<(String, CanvasAct)> {
    let tr = i18n::tr;
    let mut rows: Vec<(String, CanvasAct)> = [
        ("Add card", CanvasAct::AddCard),
        ("Add note", CanvasAct::AddNote),
        ("Add link", CanvasAct::AddLink),
        ("Add group", CanvasAct::AddGroup),
        ("Undo", CanvasAct::Undo),
        ("Redo", CanvasAct::Redo),
        ("Zoom in", CanvasAct::ZoomIn),
        ("Zoom out", CanvasAct::ZoomOut),
        ("Zoom to fit", CanvasAct::ZoomToFit),
        ("Edit", CanvasAct::Edit),
        ("Connect", CanvasAct::Connect),
        ("Remove connections", CanvasAct::Disconnect),
        ("Delete", CanvasAct::Delete),
        ("Remove color", CanvasAct::Color { color: None }),
    ]
    .into_iter()
    .map(|(name, act)| (tr(name).to_string(), act))
    .collect();
    rows.extend((1..=6).map(|n| {
        (
            format!("{} {n}", tr("Color")),
            CanvasAct::Color {
                color: Some(n.to_string()),
            },
        )
    }));
    rows
}

/// A command as the palette lists it: its name in the language of the interface, and what
/// taking it does.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PaletteRow {
    pub name: String,
    /// the keys it is on with a keyboard attached, as shown (`⌘N`); empty: none
    pub keys: String,
    pub act: PaletteAct,
}

/// A command that is on a key of a keyboard that is attached, with the command key: what
/// the system lists while that key is held, by the name the palette has for it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Shortcut {
    pub name: String,
    /// a lower-case letter
    pub key: String,
    pub shift: bool,
    pub act: PaletteAct,
}

/// The keys of the app's own rows, as the window has them: the name, the letter, with Shift.
const OWN_KEYS: [(&str, &str, bool, Ask); 3] = [
    ("Open command palette", "P", false, Ask::Palette),
    ("Open quick switcher", "O", false, Ask::Switcher),
    ("Search in all files", "F", true, Ask::Search),
];

/// Keys as they are shown (`command::key_hint`), with Shift and the option key.
fn keys_shown(key: &str, shift: bool, alt: bool) -> String {
    if key == "\t" {
        return format!("{}⇥", if shift { "⇧" } else { "" });
    }
    let hint = command::key_hint(&key.to_uppercase());
    match hint.strip_prefix('⌘') {
        Some(key) => format!(
            "{}{}⌘{key}",
            if alt { "⌥" } else { "" },
            if shift { "⇧" } else { "" }
        ),
        None => hint.replacen(
            '+',
            &format!(
                "+{}{}",
                if alt { "Alt+" } else { "" },
                if shift { "Shift+" } else { "" }
            ),
            1,
        ),
    }
}

/// The commands that are on a key whatever is shown: those of the core's list
/// (`command::catalogue`, its `keys`) that the app can say, and the app's own (`OWN_KEYS`).
/// The keys of the editor are its own (`crate::edit::edit_commands`).
pub(crate) fn shortcuts() -> Vec<Shortcut> {
    let listed = command::catalogue().into_iter().filter_map(|e| {
        let key = e.keys.chars().last()?.to_lowercase().to_string();
        Some(Shortcut {
            name: i18n::tr(e.name).to_string(),
            key,
            shift: false,
            act: PaletteAct::Run {
                command: Command::listed(&e.command)?,
            },
        })
    });
    let own = OWN_KEYS
        .into_iter()
        .map(|(name, key, shift, ask)| Shortcut {
            name: i18n::tr(name).to_string(),
            key: key.to_lowercase(),
            shift,
            act: PaletteAct::Ask { ask },
        });
    listed.chain(own).collect()
}

/// The palette's list for the search `query` (`command::rank` over `command::catalogue`,
/// and what git adds while a history or a diff tab is shown, `command::git`): the commands
/// the app can say (`Command::listed`), and what the app does itself, as the window and
/// the terminal add theirs; the best match first. What needs a file is listed while one is
/// shown.
pub(crate) fn palette(host: &Host, query: &str) -> Vec<PaletteRow> {
    let run = |command| PaletteAct::Run { command };
    let ask = |ask| PaletteAct::Ask { ask };
    let mut entries: Vec<(&'static str, String, PaletteAct)> = command::catalogue()
        .into_iter()
        .filter_map(|e| Command::listed(&e.command).map(|c| (e.name, e.keys, run(c))))
        .collect();
    let mut own = vec![
        ("Open quick switcher", ask(Ask::Switcher)),
        (
            "Create new folder",
            run(Command::NewFolder {
                parent: String::new(),
            }),
        ),
        ("Read the vault again", run(Command::Reload)),
        ("Manage vaults", ask(Ask::Vaults)),
        ("Open settings", ask(Ask::Settings)),
        ("Search in all files", ask(Ask::Search)),
        // what asks first in git, under the window's names
        ("Git: Show changes", ask(Ask::Git)),
        ("Git: Commit…", ask(Ask::Git)),
        ("Git: Set remote…", ask(Ask::GitRemote)),
        ("Git: Abort merge", ask(Ask::GitAbort)),
        ("Git: Sign in…", ask(Ask::GitSignIn)),
        ("Git: Clone repository…", ask(Ask::GitClone)),
    ];
    // (the history of a file is also that of the file whose changes are shown)
    if host.core.git_file().is_some() {
        own.push(("Git: Show file history", ask(Ask::GitHistory)));
    }
    if let Some(shown) = host.core.ws.current() {
        own.extend([
            (
                "Open in new tab",
                run(Command::Open {
                    rel: rel_str(&shown),
                    new_tab: true,
                }),
            ),
            ("Rename file", ask(Ask::Rename)),
            ("Move file to…", ask(Ask::Move)),
            ("Delete current file", ask(Ask::Trash)),
            ("Share", ask(Ask::Share)),
            ("Quick Look", ask(Ask::QuickLook)),
            ("Copy NotesVault URL", ask(Ask::CopyLink)),
        ]);
        if FileKind::of(&shown) == FileKind::Text {
            own.push(("Load the whole file", ask(Ask::LoadWhole)));
        }
    }
    // a note: read, it has headings to go to and to fold (the editor of its text shows no
    // folds); edited, the commands of its editor, which the window has in its menus
    let ws = &host.core.ws;
    let mut more: Vec<(String, String, PaletteAct)> = vec![];
    if let Some(mode) = ws
        .tabs
        .get(ws.active)
        .filter(|t| matches!(t.tab, Tab::Note(_)))
        .map(|t| t.mode)
    {
        own.extend([
            ("Add file property", ask(Ask::AddProperty)),
            ("Toggle right sidebar", ask(Ask::Inspector)),
            ("Insert template", ask(Ask::Template)),
            (
                "Note composer: Merge current file with another file…",
                ask(Ask::Merge),
            ),
            ("File recovery: Open saved snapshots", ask(Ask::Recovery)),
            ("Insert Attachment…", ask(Ask::Attach)),
            ("Insert Photo…", ask(Ask::Photo)),
        ]);
        if mode == notes_core::workspace::Mode::Reading {
            own.extend([
                ("Outline", ask(Ask::Outline)),
                ("Fold all headings and lists", ask(Ask::FoldAll)),
                ("Unfold all headings and lists", ask(Ask::UnfoldAll)),
            ]);
        } else {
            // (what is selected is the editor's to say)
            own.push((
                "Note composer: Extract current selection",
                ask(Ask::Extract),
            ));
            more.extend(crate::edit::edit_commands().into_iter().map(|c| {
                let menu = match c.menu {
                    EditMenu::Edit => "Edit",
                    EditMenu::Insert => "Insert",
                    EditMenu::Format => "Format",
                };
                // (to find and to replace, under the names the window's palette has)
                let name = match c.act {
                    EditAct::Find => i18n::tr("Search current file").to_string(),
                    EditAct::Replace => i18n::tr("Search and replace in current file").to_string(),
                    _ => format!("{}: {}", i18n::tr(menu), c.name),
                };
                let keys = if c.key.is_empty() {
                    String::new()
                } else {
                    keys_shown(&c.key, c.shift, c.alt)
                };
                (name, keys, PaletteAct::Edit { act: c.act })
            }));
        }
    }
    // a base that can be read: what its bar does and shows, as the bar names it
    if let Some(Tab::Base(rel)) = ws.tabs.get(ws.active).map(|t| &t.tab)
        && host
            .docs
            .bases
            .get(rel)
            .is_some_and(|(base, _)| base.error.is_none())
        && !crate::canvas::unreadable(host, rel)
    {
        let tr = i18n::tr;
        let mut rows = vec![
            (
                tr("Undo").to_string(),
                PaletteAct::Base {
                    op: BaseOp::Undo { redo: false },
                },
            ),
            (
                tr("Redo").to_string(),
                PaletteAct::Base {
                    op: BaseOp::Undo { redo: true },
                },
            ),
            (
                tr("New note").to_string(),
                PaletteAct::Base {
                    op: BaseOp::NewNote,
                },
            ),
            (
                tr("Search…").to_string(),
                PaletteAct::Base {
                    op: BaseOp::Search {
                        text: Some(String::new()),
                    },
                },
            ),
            (
                tr("Delete view").to_string(),
                PaletteAct::Base {
                    op: BaseOp::DeleteView,
                },
            ),
            (tr("Filter").to_string(), ask(Ask::BaseFilter)),
            (tr("Sort").to_string(), ask(Ask::BaseSort)),
            (tr("Group by").to_string(), ask(Ask::BaseSort)),
            (tr("Properties").to_string(), ask(Ask::BaseProperties)),
            (tr("View settings").to_string(), ask(Ask::BaseSettings)),
            (tr("Export CSV").to_string(), ask(Ask::BaseExport)),
            (
                tr("Export Markdown").to_string(),
                ask(Ask::BaseExportMarkdown),
            ),
        ];
        for (layout, (_, name)) in [
            BaseLayout::Table,
            BaseLayout::Cards,
            BaseLayout::List,
            BaseLayout::Kanban,
            BaseLayout::Map,
        ]
        .into_iter()
        .zip(LAYOUTS)
        {
            rows.push((
                format!("{}: {}", tr("Layout"), tr(name)),
                PaletteAct::Base {
                    op: BaseOp::Layout { layout },
                },
            ));
            rows.push((
                format!("{}: {}", tr("Add view"), tr(name)),
                PaletteAct::Base {
                    op: BaseOp::AddView { layout },
                },
            ));
        }
        more.extend(
            rows.into_iter()
                .map(|(name, act)| (format!("Bases: {name}"), String::new(), act)),
        );
    }
    // a canvas that can be read: what its bar and the menu of a card do
    if let Some(Tab::Canvas(rel)) = ws.tabs.get(ws.active).map(|t| &t.tab)
        && host.docs.canvases.contains_key(rel)
        && !crate::canvas::unreadable(host, rel)
    {
        more.extend(canvas_acts().into_iter().map(|(name, act)| {
            (
                format!("{}: {name}", i18n::tr("Canvas")),
                String::new(),
                PaletteAct::Canvas { act },
            )
        }));
    }
    entries.extend(own.into_iter().map(|(name, act)| {
        (
            name,
            OWN_KEYS
                .iter()
                .find(|own| own.0 == name)
                .map(|own| keys_shown(own.1, own.2, false))
                .unwrap_or_default(),
            act,
        )
    }));
    more.extend(
        command::git(&host.core)
            .into_iter()
            .filter_map(|(name, cmd)| Command::listed(&cmd).map(|c| (name, String::new(), run(c)))),
    );
    command::rank(entries, more, query)
        .into_iter()
        .map(|(name, keys, act)| PaletteRow { name, keys, act })
        .collect()
}

/// Follow a `notesvault://` link as the window does (`open`, `new`, `search`, `daily`): the
/// vault it names is opened first, where it is a vault the app knows; a link that names a
/// vault that is none of them does nothing in the open one. What could not be done is told
/// as an error. What a `search` link looks for is handed back, for the app to show.
pub(crate) fn follow_link(host: &mut Host, uri: &str) -> Option<String> {
    use notes_core::vaults::{Link, LinkVault};
    let link = Link::parse(uri)?;
    let tell = |host: &mut Host, text: &str, named: &str| {
        host.take_in(vec![CoreEffect::Error {
            msg: i18n::tr(text).replace("{}", named),
            file: None,
        }])
    };
    const MISSING: &str = "The link leads to a vault that is not available: “{}”.";
    let (vault, file) = host.core.link_vault(&link, None);
    match vault {
        LinkVault::Open => {}
        // (the vaults are the folders of Documents: no two have one name)
        LinkVault::Ask(_) => {
            tell(
                host,
                MISSING,
                link.params.get("vault").map_or("", String::as_str),
            );
            return None;
        }
        LinkVault::Missing(named) => {
            tell(host, MISSING, &named);
            return None;
        }
        LinkVault::Dir(dir) if host.core.is_open(&dir) => {}
        LinkVault::Dir(dir) => {
            // (a path anywhere names its folder: only a vault the app knows is opened)
            if !host.core.vaults.contains(&dir) {
                tell(host, MISSING, &dir.to_string_lossy());
                return None;
            }
            let (opened, fx) = host.core.switch_vault(dir, &mut host.docs);
            host.take_in(fx);
            if !opened {
                return None;
            }
        }
    }
    if host.core.vault.root.is_none() {
        tell(
            host,
            "The link names no vault, and none is open. Open a vault, then follow the link again.",
            "",
        );
        return None;
    }
    let params = &link.params;
    match link.action.as_str() {
        "open" => {
            if let Some(exact) = params.get("exact") {
                let (rel, fx) = host.core.vault.find_exact(exact, &mut host.docs);
                let fx = host.core.settle(fx, &mut host.docs);
                host.take_in(fx);
                match rel {
                    Some(rel) => host.run(Command::Open {
                        rel: rel_str(&rel),
                        new_tab: false,
                    }),
                    None => tell(
                        host,
                        "The link leads to a file that is not in the vault: “{}”.",
                        exact,
                    ),
                }
            } else if let Some(file) = file {
                host.run(Command::OpenLink {
                    target: file.trim_end_matches(".md").to_string(),
                });
            }
        }
        "new" => {
            let name = params
                .get("name")
                .or(file.as_ref())
                .cloned()
                .unwrap_or_else(|| "Untitled".into());
            let fx = host.core.vault.new_named(
                &name,
                params.get("content").map_or("", String::as_str),
                &mut host.docs,
            );
            // (the core shows what was made: `Effect::Created`)
            let fx = host.core.settle(fx, &mut host.docs);
            host.take_in(fx);
        }
        "search" => return Some(params.get("query").cloned().unwrap_or_default()),
        "daily" => host.run(Command::Daily),
        _ => {}
    }
    None
}

/// The folders the file or folder `from` can be moved into, for the search `query`
/// (`command::move_targets`): the name shown (the vault's own folder as `/`), and the
/// folder as `Command::Move` takes it.
pub(crate) fn move_targets(host: &Host, from: &Path, query: &str) -> Vec<Candidate> {
    command::move_targets(&host.core.vault, from, query)
        .into_iter()
        .map(|(name, folder)| Candidate {
            name,
            rel: rel_str(&folder),
        })
        .collect()
}

/// The files a picker offers (`notes_core::command::Pool`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    /// notes and files
    Files,
    /// notes, each also by its aliases (shown as `alias → name`), and files: the quick switcher
    Switcher,
    /// the templates
    Templates,
    /// the notes
    Notes,
}

/// A file a picker lists: the name shown, and the file.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub rel: String,
}

/// What a picker lists for the search `query`, the best match first (`command::candidates`).
pub(crate) fn candidates(host: &Host, pool: Pool, query: &str) -> Vec<Candidate> {
    let pool = match pool {
        Pool::Files => CorePool::Files,
        Pool::Switcher => CorePool::Switcher,
        Pool::Templates => CorePool::Templates,
        Pool::Notes => CorePool::Notes,
    };
    command::candidates(&host.core.vault, pool, query)
        .into_iter()
        .map(|(name, rel)| Candidate {
            name,
            rel: rel_str(&rel),
        })
        .collect()
}

/// A line of a note that a search found.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct SearchLine {
    /// the line of the note (`Command::OpenAt`)
    pub line: u32,
    /// the line as it is shown: trimmed, its start
    pub text: String,
}

/// A note a search found: by its name, or by these lines.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub rel: String,
    pub name: String,
    pub lines: Vec<SearchLine>,
}

/// The notes a search for `query` finds, each with its matching lines
/// (`Vault::search_lines`); none for an empty search.
pub(crate) fn search(host: &Host, query: &str) -> Vec<SearchHit> {
    let q = query.to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let vault = &host.core.vault;
    let found = vault.search_lines(&q);
    found
        .iter()
        .map(|(i, hits)| {
            let n = &vault.notes()[*i];
            SearchHit {
                rel: rel_str(&n.rel),
                name: n.name.clone(),
                lines: hits
                    .iter()
                    .map(|(line, text)| SearchLine {
                        line: *line as u32,
                        text: text.clone(),
                    })
                    .collect(),
            }
        })
        .collect()
}

/// The notes that carry the tag `tag` (`#tag`, in any case), in their properties or in
/// their text, each with its lines that write it. Not a search for the text: a tag that
/// stands in the `tags` property alone is found, one that only begins alike is not.
pub(crate) fn tagged(host: &Host, tag: &str) -> Vec<SearchHit> {
    let tag = tag.to_lowercase();
    let carries = |t: &String| t.to_lowercase() == tag;
    let notes = host
        .core
        .vault
        .notes()
        .iter()
        .filter(|n| n.tags.iter().any(carries));
    notes
        .map(|n| {
            let lines = n
                .text
                .split('\n')
                .enumerate()
                .filter(|(_, l)| md::tags_in(l).iter().any(carries))
                .map(|(k, l)| SearchLine {
                    line: k as u32,
                    text: l.trim().chars().take(140).collect(),
                })
                .collect();
            SearchHit {
                rel: rel_str(&n.rel),
                name: n.name.clone(),
                lines,
            }
        })
        .collect()
}

/// The notes that name the note at `rel` without linking to it (`Vault::unlinked_mentions`:
/// every note is read for it, so it is asked for by itself, where it is shown).
pub(crate) fn mentions(host: &Host, rel: &Path) -> Vec<Candidate> {
    let vault = &host.core.vault;
    let Some(n) = vault.note(rel) else {
        return vec![];
    };
    vault
        .unlinked_mentions(rel, &n.name)
        .iter()
        .map(|i| &vault.notes()[*i])
        .map(|from| Candidate {
            name: from.name.clone(),
            rel: rel_str(&from.rel),
        })
        .collect()
}

/// A piece of one line of inline Markdown (`notes_core::md::Span`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum Span {
    Text {
        text: String,
    },
    Bold {
        text: String,
    },
    Italic {
        text: String,
    },
    Code {
        text: String,
    },
    Strike {
        text: String,
    },
    Highlight {
        text: String,
    },
    /// A wiki link: what `Command::OpenLink` follows (as written; `[[#Heading]]` of a
    /// note shown inside another names that note), the text shown, and the file it means
    /// (none: none yet, following it makes the note).
    Wiki {
        target: String,
        label: String,
        rel: Option<String>,
    },
    /// A Markdown link `[label](url)`. `link`: it means a file of the vault
    /// (`Vault::url_link`) or a section of the note itself (`#Heading`), and this is what
    /// `Command::OpenLink` follows to it; none: an address for the system to open.
    Url {
        label: String,
        url: String,
        link: Option<String>,
    },
    /// a tag, with its `#`
    Tag {
        tag: String,
    },
    /// inline math: its source, and as readable text (`mathtext::to_text`)
    Math {
        source: String,
        text: String,
    },
    /// `[^id]`: a reference to the footnote `id`, its number (0: nothing counts it), and
    /// the text of the footnote as it is written (none: the note has no such footnote)
    Footnote {
        id: String,
        number: u32,
        text: Option<String>,
    },
    /// `^[text]`: a footnote written in place, and its number among all footnotes of the
    /// note, in the order they are referred to (`md::footnote_num`)
    InlineNote {
        text: String,
        number: u32,
    },
}

/// Where in the text of a note what is shown of it is written: for a tap on drawn text,
/// which is to become a cursor in its Markdown (`Block::places`). As the window finds it
/// (`md::live::Piece`): what is drawn is handed pieces of the text itself, and a piece
/// knows where in the text it lies.
struct Places<'a> {
    text: &'a str,
    /// the byte and the UTF-16 unit each line of the text begins at
    bytes: Vec<usize>,
    units: Vec<u32>,
    /// the places of the spans made since they were last taken, in the order they were made
    found: RefCell<Vec<Option<u32>>>,
}

impl<'a> Places<'a> {
    fn new(text: &'a str, lines: &[&str]) -> Self {
        Places {
            text,
            bytes: md::live::line_starts(lines),
            units: line_starts(text),
            found: RefCell::new(vec![]),
        }
    }

    /// Where `shown` begins in the text, in UTF-16 units; none for what is no piece of it
    /// (a copy, another text).
    fn of(&self, shown: &str) -> Option<u32> {
        let at = md::live::Piece::of(shown)
            .offset(self.text)
            .filter(|at| at + shown.len() <= self.text.len())?;
        let line = self.bytes.partition_point(|start| *start <= at) - 1;
        Some(self.units[line] + self.text[self.bytes[line]..at].encode_utf16().count() as u32)
    }

    fn note(&self, shown: Option<&str>) {
        self.found.borrow_mut().push(shown.and_then(|s| self.of(s)));
    }
}

/// The inline pieces of the line `s` of the note at `rel`, whose lines are `all`. Where
/// each is written is noted in `places`, one for each piece, in their order. `inner`: the
/// note is shown inside another, so a link to a section of the note itself names the note
/// (followed, it would else be looked for in the note the tab shows).
fn spans(
    vault: &Vault,
    rel: &Path,
    all: &[&str],
    s: &str,
    places: &Places,
    inner: bool,
) -> Vec<Span> {
    let t = |s: &str| s.to_string();
    let here = |section: &str| {
        if inner {
            format!("{}{section}", notes_core::paths::exact_link(rel))
        } else {
            t(section)
        }
    };
    md::spans(s)
        .into_iter()
        .filter_map(|span| {
            // what is shown as it is written; none for what is shown as something else
            // (the name a link leads to, math, the number of a footnote)
            places.note(match &span {
                md::Span::Text("") => return None,
                md::Span::Text(x)
                | md::Span::Bold(x)
                | md::Span::Italic(x)
                | md::Span::Code(x)
                | md::Span::Strike(x)
                | md::Span::Mark(x)
                | md::Span::Tag(x)
                | md::Span::Url(x, _) => Some(*x).filter(|x| !x.is_empty()),
                md::Span::Wiki(..) | md::Span::Math(_) | md::Span::Foot(_) => None,
            });
            Some(match span {
                // (a comment, `%%..%%`, is shown only while editing)
                md::Span::Text("") => return None,
                md::Span::Text(x) => Span::Text { text: t(x) },
                md::Span::Bold(x) => Span::Bold { text: t(x) },
                md::Span::Italic(x) => Span::Italic { text: t(x) },
                md::Span::Code(x) => Span::Code { text: t(x) },
                md::Span::Strike(x) => Span::Strike { text: t(x) },
                md::Span::Mark(x) => Span::Highlight { text: t(x) },
                md::Span::Wiki(target, label) => {
                    // (`[[#Heading]]` is of this note)
                    let file = target
                        .split_once('#')
                        .map_or(target.as_str(), |(file, _)| file);
                    let own = file.trim().is_empty();
                    let to = if own {
                        Some(rel.to_path_buf())
                    } else {
                        vault.resolve(file)
                    };
                    Span::Wiki {
                        rel: to.as_deref().map(rel_str),
                        target: if own { here(&target) } else { target },
                        label,
                    }
                }
                md::Span::Url(label, url) => {
                    // (`[label](#Heading)` is of this note)
                    let section = || {
                        url.trim()
                            .strip_prefix('#')
                            .map(|f| here(&format!("#{}", notes_core::paths::pct_decode_path(f))))
                    };
                    Span::Url {
                        label: t(label),
                        link: vault.url_link(rel, url).or_else(section),
                        url: t(url),
                    }
                }
                md::Span::Tag(x) => Span::Tag { tag: t(x) },
                md::Span::Math(x) => Span::Math {
                    source: t(x),
                    text: notes_core::mathtext::to_text(x),
                },
                md::Span::Foot(id) => match id.strip_prefix('\u{1}') {
                    // (counted with the others, as the window numbers it)
                    Some(text) => Span::InlineNote {
                        text: t(text),
                        number: md::footnote_num(
                            all,
                            &format!("^{}", md::inline_note_index(all, text)),
                        ) as u32,
                    },
                    None => Span::Footnote {
                        number: md::footnote_num(all, &id) as u32,
                        text: md::footnote_def(all, &id).map(t),
                        id,
                    },
                },
            })
        })
        .collect()
}

/// What a list item begins with.
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum ListMarker {
    Bullet,
    /// `1.`, as written
    Ordered {
        label: String,
    },
    /// a task: done or not (`Command::ToggleTask` with the line of its block)
    Task {
        done: bool,
    },
}

/// What an embed shows, by the file its target means (`notes_core::md::doc::Embedded`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Embedded {
    Base,
    Image,
    Pdf,
    Audio,
    /// a text file that is no note
    Text,
    /// a workbook
    Sheets,
    /// a document of a word processor, or a presentation
    Document,
    /// a note: its text, or the section the target names, shown in place
    Note,
    Canvas,
    /// a file nothing is shown of
    Other,
    /// no file of the vault has that name
    Missing,
}

/// A line of the front matter as it is written: its key, and what stands behind the colon.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct FrontRow {
    pub key: String,
    pub value: String,
}

/// The kinds of blocks (`notes_core::md::doc::Kind`). Inline Markdown is read already
/// (`Span`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum BlockKind {
    /// The front matter as its lines show it; what it means is `Note::properties`.
    FrontMatter {
        rows: Vec<FrontRow>,
    },
    /// A fenced code block: its language (may be empty) and its text.
    Code {
        lang: String,
        text: String,
    },
    /// A ```` ```base ```` block: the YAML of a base embedded in the note.
    Base {
        source: String,
    },
    /// A ```` ```mermaid ```` block that parses.
    Mermaid {
        source: String,
    },
    /// Display math: its source, and as readable text.
    Math {
        source: String,
        text: String,
    },
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Rule,
    /// `[^id]: text`, and its number (0: nothing refers to it)
    Footnote {
        id: String,
        number: u32,
        spans: Vec<Span>,
    },
    /// An embed on a line of its own: its target as written, what that shows, the file it
    /// means and which view shows a file of its kind (a picture from its file or from its
    /// pixels, a PDF, a sound, a text file…), the section named after a `#`, and the width
    /// asked for.
    Embed {
        target: String,
        shows: Embedded,
        rel: Option<String>,
        kind: Option<FileKind>,
        fragment: Option<String>,
        width: Option<f32>,
    },
    /// The rows of a table, the header first, each cell as its spans.
    Table {
        rows: Vec<Vec<Vec<Span>>>,
    },
    /// A callout: its kind, its title, whether it is shown closed (as written, turned by a
    /// fold on its line: `NotesApp::toggle_fold`), and the lines below it.
    Callout {
        kind: String,
        title: Vec<Span>,
        folded: bool,
        body: Vec<Vec<Span>>,
    },
    /// one line of a quote
    Quote {
        spans: Vec<Span>,
    },
    /// A list item: its nesting level, what it begins with, and its text.
    Item {
        level: u32,
        marker: ListMarker,
        spans: Vec<Span>,
    },
    /// an empty line: space between blocks
    Blank,
    /// any other line (each line its own paragraph)
    Text {
        spans: Vec<Span>,
    },
}

/// One block of a note, and the line of the note it starts on: what a link to a heading,
/// the outline, a search and a fold find it by.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Block {
    pub line: u32,
    pub kind: BlockKind,
    /// Where the block is written in the text of the note (`Note::text`), for a tap on it
    /// as it is drawn (Live Preview): one entry for each `Span` of the block, in the order
    /// the block has them (a callout's title, then its lines; a table's rows, cell after
    /// cell), and one for the text of a code block. The place where the text the span
    /// shows begins, in UTF-16 units: a tap so many units into that text is a cursor so
    /// many units after the place (and that less the start of the editor's lines,
    /// `LiveBlock::start`, in the editor). None for a span that shows something else than
    /// is written (the label of a wiki link, math, the number of a footnote, a cell of a
    /// table): the cursor goes to the place of a span beside it, or to the end of the block.
    pub places: Vec<Option<u32>>,
}

/// The blocks of the lines `part` of the note at `rel`, whose text is `text` and whose
/// lines are `lines` (`doc::parse`). `inner`: the note is shown inside another (`spans`).
pub(crate) fn blocks(
    vault: &Vault,
    rel: &Path,
    text: &str,
    lines: &[&str],
    part: std::ops::Range<usize>,
    folds: &[usize],
    inner: bool,
) -> Vec<Block> {
    let places = Places::new(text, lines);
    let sp = |s: &str| spans(vault, rel, lines, s, &places, inner);
    let t = |s: &str| s.to_string();
    doc::parse(&lines[part.clone()], part.start)
        .into_iter()
        .map(|b| {
            let kind = match b.kind {
                doc::Kind::FrontMatter(rows) => BlockKind::FrontMatter {
                    rows: rows
                        .into_iter()
                        .map(|(key, value)| FrontRow {
                            key,
                            value: t(value),
                        })
                        .collect(),
                },
                doc::Kind::Code { lang, lines } => {
                    // (its lines follow each other in the note: its text is written there as it is shown)
                    places.note(lines.first().copied());
                    BlockKind::Code {
                        lang: t(lang),
                        text: lines.join("\n"),
                    }
                }
                doc::Kind::Base(source) => BlockKind::Base { source },
                doc::Kind::Mermaid(source) => BlockKind::Mermaid { source },
                doc::Kind::Math(source) => BlockKind::Math {
                    text: notes_core::mathtext::to_text(&source),
                    source,
                },
                doc::Kind::Heading { level, text } => BlockKind::Heading {
                    level: level as u8,
                    spans: sp(text),
                },
                doc::Kind::Rule => BlockKind::Rule,
                doc::Kind::Footnote { id, text } => BlockKind::Footnote {
                    id: t(id),
                    number: md::footnote_num(lines, id) as u32,
                    spans: sp(text),
                },
                doc::Kind::Embed {
                    target,
                    file,
                    frag,
                    width,
                } => {
                    // (`![[#Heading]]`, `![[#^block]]`: a section of this note)
                    let to = if file.trim().is_empty() && frag.is_some() {
                        Some(rel.to_path_buf())
                    } else {
                        vault.resolve(&file)
                    };
                    let shows = match doc::embedded(&file, to.as_deref()) {
                        doc::Embedded::Base => Embedded::Base,
                        doc::Embedded::Image => Embedded::Image,
                        doc::Embedded::Pdf => Embedded::Pdf,
                        doc::Embedded::Audio => Embedded::Audio,
                        doc::Embedded::Text => Embedded::Text,
                        doc::Embedded::Sheets => Embedded::Sheets,
                        doc::Embedded::Document => Embedded::Document,
                        doc::Embedded::Note => Embedded::Note,
                        doc::Embedded::Canvas => Embedded::Canvas,
                        doc::Embedded::Other => Embedded::Other,
                        doc::Embedded::Missing => Embedded::Missing,
                    };
                    BlockKind::Embed {
                        target,
                        shows,
                        rel: to.as_deref().map(rel_str),
                        kind: to.as_deref().map(FileKind::of),
                        fragment: frag,
                        width,
                    }
                }
                doc::Kind::Table(rows) => BlockKind::Table {
                    rows: rows
                        .iter()
                        .map(|row| row.iter().map(|cell| sp(cell)).collect())
                        .collect(),
                },
                // (its line among the folds turns it the other way, as in the window)
                doc::Kind::Callout {
                    kind,
                    title,
                    folded,
                    body,
                } => BlockKind::Callout {
                    kind: t(kind),
                    title: sp(&title),
                    folded: folded != folds.contains(&b.line),
                    body: body.into_iter().map(sp).collect(),
                },
                doc::Kind::Quote(q) => BlockKind::Quote { spans: sp(q) },
                doc::Kind::Item {
                    level,
                    marker,
                    text,
                } => {
                    let marker = match marker {
                        doc::Marker::Bullet => ListMarker::Bullet,
                        doc::Marker::Ordered(label) => ListMarker::Ordered { label: t(label) },
                        doc::Marker::Task(done) => ListMarker::Task { done },
                    };
                    BlockKind::Item {
                        level: level as u32,
                        marker,
                        spans: sp(text),
                    }
                }
                doc::Kind::Blank => BlockKind::Blank,
                doc::Kind::Text(line) => BlockKind::Text { spans: sp(line) },
            };
            Block {
                line: b.line as u32,
                kind,
                places: places.found.take(),
            }
        })
        .collect()
}

/// A property of a note, as its editor shows it.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Property {
    pub key: String,
    pub kind: PropertyKind,
    /// its value as one line of text to edit (`Command::SetProperty` takes it back): a list
    /// as its items between commas. None for what the editor has no form for.
    pub text: Option<String>,
    /// the items of a list or of tags (a tag without its `#`); else none
    pub items: Vec<String>,
}

fn properties(text: &str) -> Vec<Property> {
    let Some((held, _)) = props::parse(text) else {
        return vec![];
    };
    held.into_iter()
        .map(|p| {
            let kind = props::kind(&p);
            let items = if matches!(kind, props::Kind::List | props::Kind::Tags) {
                props::listed(&p.val, kind == props::Kind::Tags)
                    .into_iter()
                    .map(|(item, _)| item)
                    .collect()
            } else {
                vec![]
            };
            Property {
                text: props::edit_text(&p),
                kind: kind.into(),
                items,
                key: p.key,
            }
        })
        .collect()
}

/// A heading of a note, for its outline.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub line: u32,
}

/// What is folded at a line: the lines after it, up to `end` (not included), are hidden.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    pub line: u32,
    pub end: u32,
}

/// A note that links to another, with its lines that do.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Backlink {
    pub rel: String,
    pub name: String,
    pub lines: Vec<String>,
}

/// What a link of a note leads to (`notes_core::vault::LinkTo`).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum LinkTo {
    /// this file (`Command::Open`)
    File { rel: String },
    /// a folder: nothing to show
    Folder,
    /// no file yet: following the link makes the note (`Command::OpenLink`)
    Missing,
}

/// A link of a note, as it is written, and what it leads to.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    pub link: String,
    pub to: LinkTo,
}

/// A tag of the vault, as `#tag` in lower case, and how many notes carry it.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct TagCount {
    pub tag: String,
    pub count: u32,
}

/// Every tag of the notes with its count, in the order of the tags (`Vault::tags`).
pub(crate) fn tags(host: &Host) -> Vec<TagCount> {
    host.core
        .vault
        .tags()
        .iter()
        .map(|(tag, count)| TagCount {
            tag: tag.clone(),
            count: *count as u32,
        })
        .collect()
}

/// A note as the app shows it.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Note {
    pub rel: String,
    pub name: String,
    /// its whole text, front matter included, its lines ending in `\n` alone
    pub text: String,
    /// how the tab that shows it shows it (a new tab's, where none does)
    pub mode: Mode,
    pub blocks: Vec<Block>,
    pub properties: Vec<Property>,
    /// the lines that fold something (a heading, a list item with lines below it)
    pub foldable: Vec<u32>,
    /// what is folded now (`NotesApp::toggle_fold`, `NotesApp::fold_all`)
    pub folds: Vec<Fold>,
    pub outline: Vec<Heading>,
    /// its tags as `#tag`: from the properties, then from the body
    pub tags: Vec<String>,
    pub backlinks: Vec<Backlink>,
    /// its links, each once, in the order it writes them (`Vault::outgoing`)
    pub outgoing: Vec<Outgoing>,
}

/// The note at `rel`; none where the vault has no such note. `linked`: with the notes
/// that link to it, each read for its lines that do.
pub(crate) fn note(host: &Host, rel: &Path, linked: bool) -> Option<Note> {
    let vault = &host.core.vault;
    let n = vault.note(rel)?;
    let lines: Vec<&str> = n.text.split('\n').collect();
    let ws = &host.core.ws;
    let shows = |t: &&notes_core::workspace::TabS| t.tab == Tab::Note(rel.to_path_buf());
    let mode = ws
        .tabs
        .get(ws.active)
        .filter(shows)
        .or_else(|| ws.tabs.iter().find(shows))
        .map_or_else(|| ws.new_mode(), |t| t.mode);
    let folded: &[usize] = host.folds.get(rel).map_or(&[], Vec::as_slice);
    let mut folds: Vec<Fold> = folded
        .iter()
        .filter(|l| **l < lines.len())
        .map(|l| Fold {
            line: *l as u32,
            end: md::fold_end(&lines, *l) as u32,
        })
        .collect();
    folds.sort_by_key(|f| f.line);
    Some(Note {
        rel: rel_str(&n.rel),
        name: n.name.clone(),
        text: n.text.clone(),
        mode: mode.into(),
        blocks: blocks(vault, rel, &n.text, &lines, 0..lines.len(), folded, false),
        properties: properties(&n.text),
        foldable: md::foldable(&lines).into_iter().map(|l| l as u32).collect(),
        folds,
        outline: n
            .headings
            .iter()
            .map(|(level, text, line)| Heading {
                level: *level as u8,
                text: text.clone(),
                line: *line as u32,
            })
            .collect(),
        tags: n.tags.clone(),
        // (not while it is typed into: each note that links here is read for its lines)
        backlinks: if linked {
            vault
                .backlinks(rel)
                .into_iter()
                .map(|from| Backlink {
                    rel: rel_str(&from.rel),
                    name: from.name.clone(),
                    lines: vault
                        .link_lines(from, rel)
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                })
                .collect()
        } else {
            Vec::new()
        },
        outgoing: vault
            .outgoing(rel)
            .into_iter()
            .map(|(link, to)| {
                let to = match to {
                    notes_core::vault::LinkTo::File(to) => LinkTo::File { rel: rel_str(&to) },
                    notes_core::vault::LinkTo::Folder(_) => LinkTo::Folder,
                    notes_core::vault::LinkTo::Missing => LinkTo::Missing,
                };
                Outgoing { link, to }
            })
            .collect(),
    })
}

/// A note shown inside another (`BlockKind::Embed` that shows `Embedded::Note`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct NoteEmbed {
    /// what stands above it: the name of the note, and the section where one is named
    pub title: String,
    /// the blocks of the note without its front matter, or of the section alone; their
    /// lines and places are those of the embedded note
    pub blocks: Vec<Block>,
}

/// The note at `rel` as another note shows it in place: all of it but its front matter,
/// or the section `fragment` names (`Heading`, `^block`; all of it where it has none of
/// that name), as the window shows it. None where the vault has no such note.
pub(crate) fn note_embed(host: &Host, rel: &Path, fragment: Option<&str>) -> Option<NoteEmbed> {
    let vault = &host.core.vault;
    let n = vault.note(rel)?;
    let lines: Vec<&str> = n.text.split('\n').collect();
    let body = props::parse(&n.text)
        .map_or(0, |(_, start)| start)
        .min(lines.len());
    let (start, end) = fragment
        .and_then(|f| md::section(&lines, f))
        .unwrap_or((body, lines.len()));
    let title = match fragment {
        Some(f) => format!("{} > {}", n.name, f.trim_start_matches('^')),
        None => n.name.clone(),
    };
    Some(NoteEmbed {
        title,
        blocks: blocks(vault, rel, &n.text, &lines, start..end, &[], true),
    })
}

/// What an editor of the source shows marked (`notes_core::md::Mark`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// a heading of this level (the whole line)
    Heading {
        level: u8,
    },
    /// a wiki link or an embed, brackets and all
    Link,
    /// inline code, a code block, the front matter
    Code,
    Tag,
}

/// A marked range of a text, in UTF-16 units: from `start` to before `end`.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceMark {
    pub start: u32,
    pub end: u32,
    pub kind: MarkKind,
}

/// The marks of `text` for an editor of its source (`md::source_marks`), in the order of
/// the text.
pub(crate) fn source_marks(text: &str) -> Vec<SourceMark> {
    let lines: Vec<&str> = text.split('\n').collect();
    let starts = line_starts(text);
    md::source_marks(text, 0..lines.len())
        .into_iter()
        .map(|(line, a, b, mark)| {
            let kind = match mark {
                md::Mark::Heading(level) => MarkKind::Heading { level: level as u8 },
                md::Mark::Link => MarkKind::Link,
                md::Mark::Code => MarkKind::Code,
                md::Mark::Tag => MarkKind::Tag,
            };
            SourceMark {
                start: starts[line] + unit_of(lines[line], a),
                end: starts[line] + unit_of(lines[line], b),
                kind,
            }
        })
        .collect()
}

/// A snapshot of a note (file recovery).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// what `NotesApp::snapshot_text` reads it by
    pub id: String,
    /// when it was taken, as shown: a line of its own among those of the note
    pub label: String,
}

/// The snapshots of the note at `rel`, newest first, each with the file it is.
fn snaps(host: &Host, rel: &Path) -> Vec<(Snapshot, PathBuf)> {
    let held = host.core.vault.snapshots(rel);
    let seconds: Vec<i64> = held.iter().map(|s| s.ts).collect();
    let labels = notes_core::snapshots::snap_labels(&seconds);
    // (two of one second are told apart by their place among those of that second)
    let mut seen: HashMap<i64, usize> = HashMap::new();
    held.into_iter()
        .zip(labels)
        .map(|(snap, label)| {
            let n = seen.entry(snap.ts).or_default();
            *n += 1;
            let id = if *n == 1 {
                snap.ts.to_string()
            } else {
                format!("{}#{n}", snap.ts)
            };
            (Snapshot { id, label }, snap.path)
        })
        .collect()
}

pub(crate) fn snapshots(host: &Host, rel: &Path) -> Vec<Snapshot> {
    snaps(host, rel).into_iter().map(|(snap, _)| snap).collect()
}

/// The text of the snapshot `id` of the note at `rel`; none where it is gone or cannot be
/// read.
pub(crate) fn snapshot_text(host: &Host, rel: &Path, id: &str) -> Option<String> {
    let (_, path) = snaps(host, rel)
        .into_iter()
        .find(|(snap, _)| snap.id == id)?;
    notes_core::snapshots::read_snap(&path).ok()
}

/// The preferences (`Command::SetPref`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    /// new tabs open in Reading view
    pub reading: bool,
    /// new tabs are edited in Source mode (else Live Preview)
    pub source_mode: bool,
    /// the note is shown in a column of a readable width
    pub readable: bool,
    /// the changes of a file are shown side by side (else in one column)
    pub diff_split: bool,
    pub smart_quotes: bool,
    pub smart_dashes: bool,
    pub text_replace: bool,
    /// the language of the interface, among `languages`
    pub language: u32,
    pub languages: Vec<String>,
    /// the folders of the open vault
    pub template_folder: String,
    pub attachment_folder: String,
    pub unique_folder: String,
    pub snapshot_minutes: u32,
    pub snapshot_days: u32,
    /// megabytes of a text or data file that are shown; 0: as many as are read at all
    pub view_text_mb: u32,
}

pub(crate) fn prefs(host: &Host) -> Prefs {
    let (core, config) = (&host.core, &host.core.vault.config);
    Prefs {
        reading: core.ws.default_reading,
        source_mode: core.ws.default_mode == notes_core::workspace::Mode::Source,
        readable: core.stored.readable,
        diff_split: core.stored.diff_split,
        smart_quotes: core.stored.smart_quotes,
        smart_dashes: core.stored.smart_dashes,
        text_replace: core.stored.text_replace,
        language: i18n::lang() as u32,
        languages: i18n::LANGUAGES.iter().map(|l| l.to_string()).collect(),
        template_folder: config.template_folder.clone(),
        attachment_folder: config.attach_folder.clone(),
        unique_folder: config.unique_folder.clone(),
        snapshot_minutes: config.snap_minutes,
        snapshot_days: config.snap_days,
        view_text_mb: core.stored.limits.view_text_mb,
    }
}

/// A vault of the app: a folder in Documents.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct VaultRow {
    /// its folder in Documents: what `Command::SwitchVault` and `ForgetVault` name it by
    pub dir: String,
    /// the name it is shown by
    pub name: String,
    /// it is the open one
    pub open: bool,
    /// it is a vault the app knows; else a folder that was put into Documents (copied in
    /// with the Files app, or a vault that was forgotten), which `Command::SwitchVault`
    /// opens as a vault and makes known
    pub known: bool,
}

/// The known vaults, in the order of their names, and after them the other folders of
/// Documents (none whose name begins with a dot: those are the system's; and not the one
/// a clone is being made in).
pub(crate) fn vaults(host: &Host) -> Vec<VaultRow> {
    let core = &host.core;
    // (every vault of the app is in Documents)
    let mut rows: Vec<VaultRow> = core
        .vaults
        .iter()
        .filter_map(|v| {
            Some(VaultRow {
                dir: rel_str(v.strip_prefix(&host.documents).ok()?),
                name: vault_name(v),
                open: core.vault.root.as_deref() == Some(v.as_path()),
                known: true,
            })
        })
        .collect();
    let mut found: Vec<String> = std::fs::read_dir(&host.documents)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            !name.starts_with('.')
                && !rows.iter().any(|row| row.dir == *name)
                && crate::git::being_cloned(host) != Some(name.as_str())
        })
        .collect();
    found.sort_by_key(|name| name.to_lowercase());
    rows.extend(found.into_iter().map(|name| VaultRow {
        dir: name.clone(),
        name,
        open: false,
        known: false,
    }));
    rows
}
