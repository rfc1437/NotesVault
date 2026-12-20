//! What is open, whatever the frontend: the tabs of the vault (what each shows, in which
//! mode), the active one, back and forward, the folders of the file tree that are closed, the
//! files opened recently and the bookmarks.
//! Changed by the commands (`crate::app::Core::run`); the session text (`session`) is what
//! the settings keep of the tabs and the closed folders of each vault, so both frontends
//! bring back the same ones.
//! What a frontend shows of a tab beside this (scroll position, editor, layout of panes) is
//! its own, kept by `TabS::id` or by the file.
use crate::paths::{rel_str, rel_text, text_path};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// How a note is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Live,
    Source,
    Reading,
}

/// What a tab shows.
#[derive(Clone, PartialEq, Debug)]
pub enum Tab {
    Empty,
    Note(PathBuf),
    Canvas(PathBuf),
    Base(PathBuf),
    File(PathBuf),
    /// a Python script of the vault, in its editor (`crate::script`)
    Script(PathBuf),
    /// what the script at this path printed when it was last run (`crate::script::Run`): no
    /// file, and not kept from one session to the next
    Output(PathBuf),
    /// what git tells is changed in the file at `rel` (`crate::git::FileDiff`): as it is in
    /// the vault against the last commit, or (`rev`: the name of a commit) in that commit
    /// against the one before it, or (`rev`: `crate::git::INCOMING`) what a
    /// pull would bring to it. No file, and not kept from one session to the next.
    Diff {
        rel: PathBuf,
        rev: Option<String>,
    },
    /// the session of the agent (`crate::agent`), where the sidebar is too narrow for it:
    /// no file, and not kept from one session of the app to the next
    Agent,
    Graph,
    /// what is in the vault's trash (`crate::app::Core::trash`), shown and never edited: no
    /// file, and not kept from one session to the next
    Trash,
    /// web viewer with its address
    Web(String),
}

impl Tab {
    /// The tab that shows the file `rel`, by its extension.
    pub fn of_file(rel: PathBuf) -> Tab {
        let s = rel_str(&rel).to_lowercase();
        if s.ends_with(".md") {
            Tab::Note(rel)
        } else if s.ends_with(".canvas") {
            Tab::Canvas(rel)
        } else if s.ends_with(".base") {
            Tab::Base(rel)
        } else if crate::script::is_script(&rel) {
            Tab::Script(rel)
        } else {
            Tab::File(rel)
        }
    }

    /// The file it shows.
    pub fn file(&self) -> Option<&PathBuf> {
        match self {
            Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) | Tab::Script(p) => Some(p),
            _ => None,
        }
    }

    fn file_mut(&mut self) -> Option<&mut PathBuf> {
        match self {
            Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) | Tab::Script(p) => Some(p),
            _ => None,
        }
    }

    /// The file it shows, or shows something of (the output of a script, the changes of a
    /// file that are not committed): what follows a move. What a commit changed in a file
    /// does not: that is of the file under the name it had.
    fn path_mut(&mut self) -> Option<&mut PathBuf> {
        match self {
            Tab::Output(p) | Tab::Diff { rel: p, rev: None } => Some(p),
            t => t.file_mut(),
        }
    }
}

/// The title of a tab, as the tab strip shows it.
pub fn tab_title(t: &Tab) -> String {
    match t {
        Tab::Note(r) | Tab::Canvas(r) | Tab::Base(r) | Tab::File(r) => r
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        // (a script by its whole name: `plan.py` beside the note `plan`)
        Tab::Script(r) => r
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        Tab::Output(r) => format!("▶ {}", r.file_stem().unwrap_or_default().to_string_lossy()),
        // (the file by its whole name, and which of its changes: a commit by its short name,
        // what a pull would bring as such)
        Tab::Diff { rel, rev } => {
            let which = match rev.as_deref() {
                None => crate::i18n::tr("changes"),
                Some(rev) if crate::git::is_incoming_rev(rev) => crate::i18n::tr("incoming"),
                Some(id) => id.get(..7).unwrap_or(id),
            };
            format!(
                "{} ({which})",
                rel.file_name().unwrap_or_default().to_string_lossy()
            )
        }
        Tab::Graph => crate::i18n::tr("Graph view").into(),
        Tab::Trash => crate::i18n::tr("Trash").into(),
        Tab::Agent => crate::i18n::tr("Agent").into(),
        Tab::Empty => crate::i18n::tr("New tab").into(),
        Tab::Web(u) => u
            .split("://")
            .nth(1)
            .unwrap_or(u)
            .split('/')
            .next()
            .unwrap_or(u)
            .to_string(),
    }
}

/// One tab: what it shows, and how.
pub struct TabS {
    pub tab: Tab,
    pub mode: Mode,
    /// Which tab this is, whatever it shows and wherever it stands: what belongs to the tab
    /// itself (the address being typed, the web page) is kept by it. No two tabs share one.
    pub id: u64,
}

impl TabS {
    pub fn new(tab: Tab, mode: Mode) -> Self {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        TabS {
            tab,
            mode,
            id: N.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }
}

/// The tabs, their history and what else is opened (see the module).
pub struct Workspace {
    pub tabs: Vec<TabS>,
    pub active: usize,
    pub hist: Vec<Tab>,
    pub hist_pos: usize,
    /// the folders of the file tree that are closed (the others are open); kept with the
    /// tabs of the vault (`session`)
    pub collapsed: BTreeSet<PathBuf>,
    /// recently opened files (absolute paths), newest first
    pub recent: Vec<PathBuf>,
    /// (vault, file in it)
    pub bookmarks: Vec<(PathBuf, PathBuf)>,
    /// the mode new tabs get
    pub default_mode: Mode,
    /// new tabs show the note for reading
    pub default_reading: bool,
}

impl Default for Workspace {
    fn default() -> Self {
        Workspace {
            tabs: vec![],
            active: 0,
            hist: vec![],
            hist_pos: 0,
            collapsed: BTreeSet::new(),
            recent: vec![],
            bookmarks: vec![],
            default_mode: Mode::Live,
            default_reading: false,
        }
    }
}

impl Workspace {
    /// What the active tab shows.
    pub fn tab(&self) -> Tab {
        self.tabs
            .get(self.active)
            .map(|t| t.tab.clone())
            .unwrap_or(Tab::Empty)
    }
    pub fn mode(&self) -> Mode {
        self.tabs
            .get(self.active)
            .map(|t| t.mode)
            .unwrap_or(self.default_mode)
    }
    /// The file the active tab shows.
    pub fn current(&self) -> Option<PathBuf> {
        self.tab().file().cloned()
    }
    /// The mode a new tab on a file gets.
    pub fn new_mode(&self) -> Mode {
        if self.default_reading {
            Mode::Reading
        } else {
            self.default_mode
        }
    }

    /// Open tabs as text: first line the active index, then "mode<TAB>file" per tab, then
    /// "closed<TAB>folder" per closed folder of the tree (after the tabs: a version that does
    /// not know these lines reads them as tabs whose files are gone, and counts the tabs right).
    pub fn session(&self) -> String {
        let mut out = vec![self.active.to_string()];
        for t in &self.tabs {
            let mode = match t.mode {
                Mode::Live => "live",
                Mode::Source => "source",
                Mode::Reading => "reading",
            };
            let what = match &t.tab {
                Tab::Note(p) | Tab::Canvas(p) | Tab::Base(p) | Tab::File(p) | Tab::Script(p) => {
                    rel_text(p)
                }
                // (named so that the active tab is still counted right; never brought back)
                Tab::Output(_) | Tab::Agent | Tab::Diff { .. } | Tab::Trash => "\u{1}output".into(),
                Tab::Graph => "\u{1}graph".into(),
                Tab::Web(u) => format!("\u{1}web:{u}"),
                Tab::Empty => "\u{1}empty".into(),
            };
            out.push(format!("{mode}\t{what}"));
        }
        out.extend(
            self.collapsed
                .iter()
                .map(|f| format!("closed\t{}", rel_text(f))),
        );
        out.join("\n")
    }

    /// The tabs saved by `session` that are still there in the vault at `root` (files that
    /// no longer exist are skipped), and which of them is the active one. None: no tab is left.
    pub fn read_session(s: &str, root: &Path) -> Option<(Vec<(Tab, Mode)>, usize)> {
        let mut lines = s.lines();
        // the active index counts the saved lines: tabs before it may be gone by now
        let saved: usize = lines.next().and_then(|l| l.parse().ok()).unwrap_or(0);
        let (mut active, mut tabs) = (0, vec![]);
        for (i, l) in lines.enumerate() {
            let Some((mode, what)) = l.split_once('\t') else {
                continue;
            };
            if mode == "closed" {
                continue; // a closed folder: `read_collapsed`
            }
            let mode = match mode {
                "source" => Mode::Source,
                "reading" => Mode::Reading,
                _ => Mode::Live,
            };
            let tab = match what {
                "\u{1}graph" => Tab::Graph,
                w if w.starts_with("\u{1}web:") => Tab::Web(w["\u{1}web:".len()..].to_string()),
                "\u{1}empty" => Tab::Empty,
                // the output of a run is not kept: there is none to show
                "\u{1}output" => continue,
                // (a line that names a file outside the vault is no tab of the vault)
                f => match text_path(f)
                    .filter(|f| crate::paths::inside(f) && root.join(f).is_file())
                {
                    Some(f) => Tab::of_file(f),
                    None => continue,
                },
            };
            if i <= saved {
                active = tabs.len(); // the saved tab itself, or the nearest one before it that is left
            }
            tabs.push((tab, mode));
        }
        (!tabs.is_empty()).then_some((tabs, active))
    }

    /// The closed folders saved by `session` that are still folders of the vault at `root`.
    pub fn read_collapsed(s: &str, root: &Path) -> BTreeSet<PathBuf> {
        let folders = s
            .lines()
            .filter_map(|l| text_path(l.strip_prefix("closed\t")?));
        folders
            .filter(|f| crate::paths::inside(f) && root.join(f).is_dir())
            .collect()
    }

    /// Take the tab at `i` out of the strip; the last one leaves an empty tab.
    pub fn take(&mut self, i: usize) -> Option<TabS> {
        if i >= self.tabs.len() {
            return None;
        }
        let tab = self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.tabs.push(TabS::new(Tab::Empty, self.default_mode));
        }
        if self.active >= i && self.active > 0 {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len() - 1);
        Some(tab)
    }

    /// Put the tab at `from` into slot `to` of the current order (0 = first, `tabs.len()` = last).
    /// The active tab stays active.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        let n = self.tabs.len();
        if from >= n || to > n {
            return;
        }
        let to = if to > from { to - 1 } else { to };
        if to == from {
            return;
        }
        let t = self.tabs.remove(from);
        self.tabs.insert(to, t);
        self.active = if self.active == from {
            to
        } else if from < self.active && self.active <= to {
            self.active - 1
        } else if to <= self.active && self.active < from {
            self.active + 1
        } else {
            self.active
        };
    }

    /// The files of the tabs, shown or in the history, and the closed folders follow a move
    /// (`remap`: old path -> new path).
    pub fn moved(&mut self, remap: &dyn Fn(&Path) -> Option<PathBuf>) {
        for p in self
            .tabs
            .iter_mut()
            .map(|t| &mut t.tab)
            .chain(&mut self.hist)
            .filter_map(Tab::path_mut)
        {
            if let Some(n) = remap(p) {
                *p = n;
            }
        }
        self.collapsed = std::mem::take(&mut self.collapsed)
            .into_iter()
            .map(|p| remap(&p).unwrap_or(p))
            .collect();
    }

    /// A tab whose file is `lost` shows nothing from now on.
    pub fn lose(&mut self, lost: &dyn Fn(&Path) -> bool) {
        for t in &mut self.tabs {
            if t.tab.file().is_some_and(|p| lost(p)) {
                t.tab = Tab::Empty;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A diff tab is not kept from one session to the next: the tabs around it are, and the
    /// one shown is then the nearest before it that is left (the first where it was the first).
    #[test]
    fn a_diff_tab_is_not_kept_in_the_session() {
        let root = crate::test_hooks::TestDir::new("nv-session-diff");
        for name in ["A.md", "B.md"] {
            std::fs::write(root.join(name), "text\n").unwrap();
        }
        let (a, b) = (Tab::Note("A.md".into()), Tab::Note("B.md".into()));
        let diff = |rev: Option<&str>| Tab::Diff {
            rel: "A.md".into(),
            rev: rev.map(str::to_string),
        };
        let kept = |tabs: Vec<Tab>, active: usize| {
            let ws = Workspace {
                tabs: tabs
                    .into_iter()
                    .map(|tab| TabS::new(tab, Mode::Reading))
                    .collect(),
                active,
                ..Workspace::default()
            };
            Workspace::read_session(&ws.session(), &root).map(|(tabs, active)| {
                (
                    tabs.into_iter().map(|(tab, _)| tab).collect::<Vec<_>>(),
                    active,
                )
            })
        };
        assert_eq!(
            kept(vec![a.clone(), diff(None), b.clone()], 1),
            Some((vec![a.clone(), b.clone()], 0))
        );
        assert_eq!(
            kept(vec![a.clone(), diff(Some("0123abc")), b.clone()], 2),
            Some((vec![a.clone(), b.clone()], 1))
        );
        assert_eq!(
            kept(vec![diff(None), a.clone(), b.clone()], 0),
            Some((vec![a.clone(), b.clone()], 0))
        );
        assert_eq!(kept(vec![diff(None)], 0), None, "no tab is left");
    }
}
