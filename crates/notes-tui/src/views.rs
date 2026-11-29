//! What the note's place shows besides a note, and what is done in the reading view beyond
//! moving around: a base in its tab (`BaseView`, the view as the core computes it), the file
//! recovery (`Rec`: the notes with snapshots, a snapshot shown, restored), the find in the
//! note (`Find`), the folds, the properties, the tree's collapse and reveal. The state is the
//! terminal's; what is computed and changed is the core's.
use crate::app::{App, Focus, LeftView, Overlay, Question, keep_in_sight, list_move};
use crate::base::{self, Drawn};
use crate::keys::Act;
use crate::pick::{Ask, Field, PKind, Prompt};
use crate::read::Target;
use notes_core::bases::table::Table;
use notes_core::command::Command;
use notes_core::i18n::tr;
use notes_core::snapshots::{SnapEntry, fmt_ts, read_snap, snaps_in};
use notes_core::workspace::Tab;
use std::path::PathBuf;
use std::rc::Rc;

/// What the tab of a base shows of it: the view, the row selected, the first column shown,
/// the first row in sight.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BaseView {
    pub rel: PathBuf,
    pub view: usize,
    pub sel: usize,
    pub col: usize,
    pub top: usize,
}

/// The file recovery: the notes that have snapshots (`Vault::snapshot_files`), the one
/// selected, its snapshots (newest first) once it is opened and the one selected, how far
/// the snapshot is scrolled, whether it is shown against the note, and where one kept by
/// an earlier version goes.
#[derive(Clone, Debug, Default)]
pub struct Rec {
    pub files: Vec<SnapEntry>,
    pub file: usize,
    pub snaps: Option<Vec<(i64, PathBuf)>>,
    pub snap: usize,
    pub scroll: usize,
    pub diff: bool,
    pub dest: Option<PathBuf>,
}

impl Rec {
    pub fn entry(&self) -> Option<&SnapEntry> {
        self.files.get(self.file)
    }

    /// The snapshot selected: its time and file.
    pub fn snapshot(&self) -> Option<&(i64, PathBuf)> {
        self.snaps.as_ref()?.get(self.snap)
    }

    /// Where the snapshot shown is restored to: the note; for an earlier version's entry, the
    /// file the user chose.
    pub fn dest(&self) -> Option<PathBuf> {
        let e = self.entry()?;
        if e.legacy { self.dest.clone().filter(|d| e.dests.contains(d)) } else { e.dests.first().cloned() }
    }
}

/// A find in the note shown: what is typed, the match moved to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Find {
    pub rel: PathBuf,
    pub field: Field,
    pub at: usize,
}

/// The widest the column of a note is where the settings ask for a readable line length
/// (the window's is 700 points: about this many characters of its font).
pub const READABLE: usize = 80;

impl App {
    // ---------- a base in its tab ----------

    /// What the active tab, a base's, shows of it.
    pub fn base_view(&self) -> Option<BaseView> {
        let Tab::Base(rel) = self.core.ws.tab() else { return None };
        let id = self.core.ws.tabs.get(self.core.ws.active)?.id;
        Some(self.bases.get(&id).filter(|b| b.rel == rel).cloned().unwrap_or(BaseView { rel, ..Default::default() }))
    }

    /// The view of the base the active tab shows, as text (made again when the base, the
    /// vault or the view changed).
    pub fn base_table(&self) -> Option<Rc<Table>> {
        let bv = self.base_view()?;
        let text = self.core.vault.doc_text(&bv.rel).unwrap_or_default();
        let key = (bv.rel.clone(), bv.view, self.core.vault.made_from(), text.clone());
        if let Some((k, t)) = &*self.table.borrow()
            && *k == key
        {
            return Some(t.clone());
        }
        let b = notes_core::bases::Base::parse(&text);
        let ix = self.core.vault.base_index_now();
        let t = Rc::new(notes_core::bases::table::table(&b, bv.view, &ix, None, false));
        *self.table.borrow_mut() = Some((key, t.clone()));
        Some(t)
    }

    /// The view drawn `width` columns wide, from its first column shown.
    pub fn base_drawn(&self, width: usize) -> Option<(Drawn, BaseView)> {
        let bv = self.base_view()?;
        let t = self.base_table()?;
        Some((base::draw(&t, self.theme, width, bv.col, false, Some(bv.sel)), bv))
    }

    fn set_base_view(&mut self, bv: BaseView) {
        if let Some(id) = self.core.ws.tabs.get(self.core.ws.active).map(|t| t.id) {
            self.bases.insert(id, bv);
        }
    }

    /// A key in a base's tab: rows, columns, views, a row's note opened.
    pub(crate) fn base_act(&mut self, a: Act) {
        let (w, h) = self.main_size();
        let Some((d, mut bv)) = self.base_drawn(w) else { return };
        let n = d.rows.len();
        let body = h.saturating_sub(d.head).max(1);
        if !list_move(&mut bv.sel, n, &a, body) {
            match a {
                Act::Left => bv.col = bv.col.saturating_sub(1),
                Act::Right if d.cols.1 < d.cols.2 => bv.col += 1,
                Act::Right => {}
                Act::View(next) => {
                    let views = self.base_table().map_or(1, |t| t.views.len().max(1));
                    bv.view = if next { (bv.view + 1) % views } else { (bv.view + views - 1) % views };
                    (bv.sel, bv.col, bv.top) = (0, 0, 0);
                    return self.set_base_view(bv);
                }
                Act::Enter | Act::EnterNewTab => {
                    match d.rows.get(bv.sel) {
                        Some((_, rel)) => self.run(Command::Open { rel: rel.clone(), new_tab: a == Act::EnterNewTab }),
                        None => self.note(tr("No results").to_string()),
                    }
                    return;
                }
                _ => return,
            }
        }
        // the row selected in sight, below the headings that stay
        if let Some((line, _)) = d.rows.get(bv.sel) {
            bv.top = keep_in_sight(bv.top, line - d.head, body);
        }
        self.set_base_view(bv);
    }

    // ---------- the file recovery ----------

    /// Open the file recovery: the note shown selected where it has snapshots.
    pub(crate) fn open_recovery(&mut self) {
        let files = self.core.vault.snapshot_files();
        let cur = self.core.ws.current();
        let file = cur.and_then(|c| files.iter().position(|f| !f.legacy && f.dests.first() == Some(&c))).unwrap_or(0);
        self.recovery = Some(Rec { files, file, ..Default::default() });
        self.focus = Focus::Main;
        self.recovery_text.replace(None);
    }

    /// The text of the snapshot shown, or why it cannot be read (read once for each).
    pub fn snapshot_text(&self) -> Option<Result<String, String>> {
        let (_, path) = self.recovery.as_ref()?.snapshot()?.clone();
        if let Some((p, t)) = &*self.recovery_text.borrow()
            && *p == path
        {
            return Some(t.clone());
        }
        let t = read_snap(&path).map_err(|e| e.to_string());
        *self.recovery_text.borrow_mut() = Some((path, t.clone()));
        Some(t)
    }

    /// A key in the file recovery.
    pub(crate) fn recovery_act(&mut self, a: Act) {
        let h = self.main_size().1;
        let half = h / 2;
        let Some(r) = &mut self.recovery else { return };
        let opened = r.snaps.is_some();
        let n = r.snaps.as_ref().map_or(r.files.len(), Vec::len);
        let mut sel = if opened { r.snap } else { r.file };
        match a {
            Act::Down | Act::Up | Act::Top | Act::Bottom => {
                list_move(&mut sel, n, &a, half);
                if opened {
                    r.snap = sel;
                } else {
                    r.file = sel;
                }
                r.scroll = 0;
            }
            // (the snapshot scrolls; how far it can is up to what is drawn, `draw::recovery`)
            Act::HalfDown => r.scroll += half.max(1),
            Act::HalfUp => r.scroll = r.scroll.saturating_sub(half.max(1)),
            Act::PageDown => r.scroll += h.saturating_sub(1).max(1),
            Act::PageUp => r.scroll = r.scroll.saturating_sub(h.saturating_sub(1).max(1)),
            Act::ScrollLine { down } => r.scroll = if down { r.scroll + 1 } else { r.scroll.saturating_sub(1) },
            Act::Right if !opened => {
                if let Some(e) = r.entry() {
                    r.snaps = Some(snaps_in(&e.dirs).into_iter().map(|s| (s.ts, s.path)).collect());
                    (r.snap, r.scroll) = (0, 0);
                }
            }
            Act::Left if opened => (r.snaps, r.scroll) = (None, 0),
            Act::Diff => r.diff = !r.diff,
            Act::Escape => self.recovery = None,
            Act::Restore => self.ask_restore(),
            Act::RestoreTo(d) => {
                r.dest = Some(d);
                self.ask_restore();
            }
            Act::CopyText => match self.snapshot_text() {
                Some(Ok(t)) => {
                    edtui::clipboard::ClipboardTrait::set_text(&mut self.clip.clone(), t);
                    self.note(tr("Copied to the clipboard.").to_string());
                }
                _ => self.note(tr("Choose a snapshot first.").to_string()),
            },
            _ => {}
        }
    }

    /// Ask before the snapshot shown takes the place of its note; for an entry of an earlier
    /// version, first where it goes.
    fn ask_restore(&mut self) {
        let Some(r) = &self.recovery else { return };
        let Some((ts, path)) = r.snapshot().cloned() else { return self.note(tr("Choose a snapshot first.").to_string()) };
        match (r.dest(), r.entry()) {
            (Some(rel), _) => self.overlay = Some(Overlay::Ask(Question::Restore { rel, snap: path, ts })),
            (None, Some(e)) => {
                let dests = e.dests.clone();
                self.overlay = Some(Overlay::Picker(crate::pick::Picker { kind: PKind::RestoreTo(dests), field: Field::default(), sel: 0 }));
            }
            (None, None) => {}
        }
    }

    /// The snapshot restored, as asked (`Command::RestoreSnapshot`). One that cannot be read
    /// restores nothing: an empty text would take the note's place.
    pub(crate) fn restore(&mut self, rel: PathBuf, snap: PathBuf, ts: i64) {
        match read_snap(&snap) {
            Ok(text) => {
                self.run(Command::RestoreSnapshot { rel: rel.clone(), text });
                if self.msg.as_ref().is_none_or(|m| !m.error) {
                    self.note(tr("“{}” is back as it was at {}.").replacen("{}", &notes_core::paths::rel_str(&rel), 1).replacen("{}", &fmt_ts(ts), 1));
                }
            }
            Err(e) => self.note(format!("{} ({e})", tr("“{}” could not be read, so nothing was changed.").replace("{}", &fmt_ts(ts)))),
        }
    }

    // ---------- find in the note ----------

    /// The find of the note shown, if one is open for it.
    pub fn find_of(&self) -> Option<&Find> {
        let f = self.find.as_ref()?;
        (self.core.ws.tab() == Tab::Note(f.rel.clone()) && self.editor().is_none()).then_some(f)
    }

    /// Where what is found stands in the reading view: (row, start, end), the bytes of the
    /// row's text, case and accents as `md::find_ranges` takes them.
    pub fn find_hits(&self) -> Vec<(usize, usize, usize)> {
        let Some(f) = self.find_of() else { return vec![] };
        if f.field.text.is_empty() {
            return vec![];
        }
        let Some(page) = self.page() else { return vec![] };
        let q = f.field.text.to_lowercase();
        let mut out = vec![];
        for (row, l) in page.lines.iter().enumerate() {
            let text: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
            out.extend(notes_core::md::find_ranges(&text, &q).into_iter().map(|(a, b)| (row, a, b)));
        }
        out
    }

    pub(crate) fn open_find(&mut self) {
        let Tab::Note(rel) = self.core.ws.tab() else { return self.note(tr("Open a note first.").to_string()) };
        let keep = self.find.as_ref().filter(|f| f.rel == rel).map(|f| Field::selected(&f.field.text));
        self.find = Some(Find { rel, field: keep.unwrap_or_default(), at: 0 });
        self.focus = Focus::Main;
    }

    /// A key of the find: the next or the one before (in sight), the note scrolled, closed.
    pub(crate) fn find_act(&mut self, a: Act) {
        match a {
            Act::FindNext | Act::FindPrev => {
                let hits = self.find_hits();
                if hits.is_empty() {
                    return;
                }
                let n = hits.len();
                let Some(f) = &mut self.find else { return };
                f.at = if a == Act::FindNext { (f.at + 1) % n } else { (f.at + n - 1) % n };
                let row = hits[f.at].0;
                self.show_row(row);
            }
            Act::PageDown | Act::PageUp => self.main_act(a),
            Act::Escape => self.find = None,
            _ => {}
        }
    }

    /// The find typed into changed: the first match from the top of what is shown on.
    pub(crate) fn find_typed(&mut self) {
        let scroll = self.view().scroll;
        let hits = self.find_hits();
        let at = hits.iter().position(|h| h.0 >= scroll).unwrap_or(0);
        if let Some(f) = &mut self.find {
            f.at = at;
        }
        if let Some(h) = hits.get(at) {
            self.show_row(h.0);
        }
    }

    /// Scroll the note so that row `row` is in sight (a third down where it was not).
    fn show_row(&mut self, row: usize) {
        let h = self.main_size().1;
        let Some(page) = self.page() else { return };
        let max = page.lines.len().saturating_sub(h);
        let mut v = self.view();
        if row < v.scroll || row >= v.scroll + h {
            v.scroll = row.saturating_sub(h / 3).min(max);
        }
        *self.view_mut() = v;
    }

    // ---------- folds ----------

    /// The line folds act on: that of the link, task or property selected where it is in
    /// sight, else the first line shown.
    fn fold_line(&self) -> Option<usize> {
        let page = self.page()?;
        let v = self.view();
        let h = self.main_size().1;
        let row = v.link.and_then(|i| page.links.get(i)).map(|l| l.row).filter(|r| (v.scroll..v.scroll + h).contains(r)).unwrap_or(v.scroll);
        Some(page.line_at(row))
    }

    /// Fold or unfold what the line looked at belongs to: the heading, list item or callout
    /// it is (or the nearest one above it that holds it), as the window's arrows do.
    pub(crate) fn fold_here(&mut self) {
        let Tab::Note(rel) = self.core.ws.tab() else { return };
        let Some(line) = self.fold_line() else { return };
        let Some(text) = self.core.vault.note(&rel).map(|n| n.text.clone()) else { return };
        let lines: Vec<&str> = text.split('\n').collect();
        let callout = |i: usize| lines.get(i).is_some_and(|l| l.trim_start().strip_prefix('>').is_some_and(|q| q.trim_start().starts_with("[!")) && lines.get(i + 1).is_some_and(|n| n.trim_start().starts_with('>')));
        let folds = self.folds.entry(rel).or_default();
        // folded at this very line: it opens
        if let Some(i) = folds.iter().position(|f| *f == line) {
            folds.remove(i);
            return;
        }
        // the callout of this line, else the nearest line at or above it whose fold holds it
        let end = |i: usize| notes_core::md::fold_end(&lines, i);
        let at = if callout(line) { Some(line) } else { (0..=line.min(lines.len().saturating_sub(1))).rev().find(|&i| end(i) > i + 1 && (i == line || end(i) > line)) };
        match at {
            Some(i) => folds.push(i),
            None => return self.note(tr("Nothing to fold here.").to_string()),
        }
        // (the row folded stays in sight)
        let v = self.view();
        if let Some(p) = self.page() {
            let max = p.lines.len().saturating_sub(self.main_size().1);
            self.view_mut().scroll = v.scroll.min(max);
        }
    }

    /// Fold all headings and lists of the note shown, or unfold all (none: whichever undoes
    /// what is there).
    pub(crate) fn fold_all(&mut self, on: Option<bool>) {
        let Tab::Note(rel) = self.core.ws.tab() else { return };
        let Some(text) = self.core.vault.note(&rel).map(|n| n.text.clone()) else { return };
        let lines: Vec<&str> = text.split('\n').collect();
        let on = on.unwrap_or_else(|| self.folds.get(&rel).is_none_or(|f| f.is_empty()));
        self.folds.insert(rel, if on { notes_core::md::foldable(&lines) } else { vec![] });
        let max = self.page().map_or(0, |p| p.lines.len().saturating_sub(self.main_size().1));
        let v = self.view();
        self.view_mut().scroll = v.scroll.min(max);
    }

    // ---------- properties ----------

    /// The property moved to (`n`/`N`) in the note shown.
    pub fn selected_prop(&self) -> Option<(PathBuf, String)> {
        let Tab::Note(rel) = self.core.ws.tab() else { return None };
        let page = self.page()?;
        match &page.links.get(self.view().link?)?.target {
            Target::Prop(k) => Some((rel, k.clone())),
            _ => None,
        }
    }

    /// Edit the property `key` of the note `rel`: a checkbox is ticked or unticked at once,
    /// anything else asked for as a line of text (a list as its items between commas).
    pub(crate) fn edit_prop(&mut self, rel: PathBuf, key: String) {
        if self.unreadable() {
            return;
        }
        let prop = self.core.vault.note(&rel).and_then(|n| notes_core::props::parse(&n.text)).and_then(|(ps, _)| ps.into_iter().find(|p| p.key == key));
        let Some(prop) = prop else { return };
        if notes_core::props::kind(&prop) == notes_core::props::Kind::Bool {
            return self.run(Command::SetProperty { rel, key, value: Some(notes_core::props::toggled(&prop.val)) });
        }
        match notes_core::props::edit_text(&prop) {
            Some(text) => self.overlay = Some(Overlay::Prompt(Prompt { ask: Ask::Prop(rel, key), field: Field::new(&text), error: None })),
            None => self.note(tr("This property cannot be edited here.").to_string()),
        }
    }

    /// The link (property) of `key` moved to in the page shown, if it is there.
    pub(crate) fn select_prop(&mut self, key: &str) {
        let Some(page) = self.page() else { return };
        if let Some(i) = page.links.iter().position(|l| l.target == Target::Prop(key.to_string())) {
            self.view_mut().link = Some(i);
        }
    }

    // ---------- the tree ----------

    /// All folders closed, or all open where some are closed (the window's "Collapse/expand all").
    pub(crate) fn collapse_all(&mut self) {
        if self.collapsed.is_empty() {
            self.collapsed = self.core.vault.folders.iter().cloned().collect();
        } else {
            self.collapsed.clear();
        }
        let rows = self.tree_rows();
        if !self.tree_sel.as_ref().is_some_and(|p| rows.iter().any(|r| r.path == *p)) {
            // (the row selected went into a closed folder: its topmost folder is selected)
            self.tree_sel = self.tree_sel.as_ref().and_then(|p| p.ancestors().filter(|a| !a.as_os_str().is_empty()).last().map(PathBuf::from));
        }
    }

    /// The file shown, selected in the tree: its folders opened, the tree shown and focused.
    pub(crate) fn reveal(&mut self) {
        let Some(rel) = self.core.ws.current() else { return self.note(tr("No file is shown.").to_string()) };
        for a in rel.ancestors().skip(1) {
            self.collapsed.remove(a);
        }
        (self.left, self.left_view, self.focus) = (true, LeftView::Files, Focus::Tree);
        let rows = self.tree_rows();
        let i = rows.iter().position(|r| r.path == rel).unwrap_or(0);
        self.tree_sel = Some(rel);
        let h = self.areas().and_then(|a| a.left).map_or(10, |r| crate::draw::list_area(r, true).height as usize).max(1);
        self.tree_top = keep_in_sight(self.tree_top, i, h);
    }

    /// The index of Bases kept up to date for what is shown (`Vault::base_index`): drawing
    /// can only read it (`base_index_now`).
    pub(crate) fn warm_index(&mut self) {
        let wants = match self.core.ws.tab() {
            Tab::Base(_) => true,
            Tab::Note(rel) => self.core.vault.note(&rel).is_some_and(|n| n.text.contains("```base") || n.text.contains(".base")),
            _ => false,
        };
        if wants {
            self.core.vault.base_index();
        }
    }
}
