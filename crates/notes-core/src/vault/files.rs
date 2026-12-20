//! What the commands do to the files of a vault: new notes, canvases, bases and folders,
//! renaming and moving with every link and file card following, the trash, attachments, and
//! the edits a command makes to a note (a template, a task, a selection moved into a note of
//! its own). Each says what came of it in `Effect`s, as the saves do; what the user is asked
//! (a name, a file to pick, a confirmation) is asked by the frontend before.
use super::*;
use crate::canvas::{Doc, canvas_doc};
use crate::fs::{copy_to_free, move_new, read_text, rename_new, trash_name, write_new};
use crate::i18n::tr;
use crate::index::LinkIndex;
use crate::md;
use crate::paths::{exact_link, rekey};

/// `msg` with “{}” for the file, and the system's reason.
pub(super) fn failed(msg: &str, rel: &Path, why: impl std::fmt::Display) -> Effect {
    Effect::Error {
        msg: format!("{} ({why})", tr(msg).replace("{}", &rel_str(rel))),
        file: None,
    }
}

/// Why the links of a note or the cards of a canvas could not follow: it cannot be read now.
pub(super) fn links_unread(rel: &Path) -> String {
    tr("“{}” cannot be read now, so its links could not follow").replace("{}", &rel_str(rel))
}

/// `text` with the lines `ins` inserted before line `at` (at the end where it has fewer).
pub fn insert_lines(text: &str, at: usize, ins: &str) -> String {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let at = at.min(lines.len());
    lines.splice(at..at, ins.split('\n').map(String::from));
    lines.join("\n")
}

/// `text` with the task box of line `line` ticked or cleared (`md::toggle_task`); `None`
/// where that line is no task.
pub fn toggle_task_line(text: &str, line: usize) -> Option<String> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let updated = lines.get(line).and_then(|l| md::toggle_task(l))?;
    lines[line] = &updated;
    Some(lines.join("\n"))
}

/// The note `note` with the template `tpl` (filled in: `fill_template`) put into it: the
/// template's text before line `at` of the note (none: at its end), and its properties with
/// the note's own, at the top, where properties are. A property the note has keeps its
/// value: only where that is empty does the template's take its place, and of a list (tags,
/// aliases) the template's items the note lacks are added. A property the note lacks is the
/// template's. So a template brings its properties along, and takes none away.
pub fn with_template(note: &str, at: Option<usize>, tpl: &str) -> String {
    use crate::props::{Val, parse, replace};
    let Some((theirs, tpl_body)) = parse(tpl) else {
        return insert_lines(note, at.unwrap_or(usize::MAX), tpl);
    };
    let body = tpl
        .split('\n')
        .skip(tpl_body)
        .collect::<Vec<_>>()
        .join("\n");
    let (mut merged, before) = parse(note).unwrap_or((vec![], 0));
    for theirs in theirs {
        match merged.iter_mut().find(|mine| mine.key == theirs.key) {
            None => merged.push(theirs),
            Some(mine) => match (&mut mine.val, theirs.val) {
                (Val::List(have), Val::List(more)) => {
                    for item in more {
                        if !have.iter().any(|h| h.0 == item.0) {
                            have.push(item);
                        }
                    }
                }
                (Val::Text(have, _), val) if have.trim().is_empty() => mine.val = val,
                _ => {}
            },
        }
    }
    let with_props = replace(note, &merged);
    if body.trim().is_empty() {
        return with_props;
    }
    // the line asked for, as it is counted now that the properties grew; never among them
    let after = parse(&with_props).map_or(0, |(_, start)| start);
    let at = at.map_or(usize::MAX, |at| {
        if at >= before {
            at + (after - before.min(after))
        } else {
            after
        }
    });
    insert_lines(&with_props, at, &body)
}

/// A template's text for the note `title`, at the date and time `date`, `time`: what it says
/// of them (`{{title}}`, `{{date}}`, `{{time}}`) filled in.
pub fn fill_template(tpl: &str, title: &str, date: &str, time: &str) -> String {
    tpl.replace("{{title}}", title)
        .replace("{{date}}", date)
        .replace("{{time}}", time)
}

/// The name a note gets that is made of `chunk`, a part of another note: its first line that
/// is not blank, without what marks a heading, a list or a quote, and without the signs a
/// file name or a link cannot hold.
fn chunk_name(chunk: &str) -> String {
    let first = chunk
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Untitled");
    let name: String = first
        .trim_start_matches(['#', '-', '*', '>', ' '])
        .chars()
        .filter(|c| !c.is_control() && !"/\\:[]|#^?*\"<>".contains(*c))
        .take(60)
        .collect();
    // No dot in front: a file of such a name is hidden, in no list and behind no link
    // (".env settings"). None and no blank at the end: not every system keeps those.
    let edge = |c: char| c == '.' || c.is_whitespace();
    let name = name.trim_start_matches(edge).trim_end_matches(edge);
    if name.is_empty() {
        "Untitled".into()
    } else {
        name.into()
    }
}

impl Vault {
    /// Save what waits, read the vault again (`rescan`), and check the open canvases and bases
    /// against what is on disk now. What is shown of what is gone goes with it
    /// (`Effect::Rescanned`). An edit that is not on disk yet survives.
    pub fn refresh(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        self.refresh_into(docs, &mut fx);
        fx
    }

    pub(super) fn refresh_into(&mut self, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        let Some(v) = self.dir() else { return };
        // an edit that is not on disk yet (typed just now, or held back by a failed save or an
        // unanswered conflict) must survive reading the vault again (the links a rename
        // rewrote survive it pending: `relinks`)
        self.save_typed_into(docs, fx);
        // the user is told once about a folder that could not be read (`retry_due`)
        if let Some(new) = self.rescan() {
            let shown = if new.as_os_str().is_empty() {
                v.display().to_string()
            } else {
                rel_str(&new)
            };
            fx.push(Effect::Error { msg: tr("The folder “{}” could not be read. What was last seen of it stays, and reading is tried again.").replace("{}", &shown), file: None });
        }
        // open canvases and bases: what is held of them must still be what is on disk
        let checked = self.check_open_docs(docs);
        fx.extend(checked);
        // the other files that changed on disk: what shows them reads them anew
        for rel in self.take_restated() {
            if !self.known.contains_key(&rel) {
                fx.push(Effect::FileChanged(rel));
            }
        }
        // told once, after the last read: what is shown follows the vault as it is at the end
        // (after a move, say, that came between two reads)
        fx.retain(|e| *e != Effect::Rescanned);
        fx.push(Effect::Rescanned);
    }

    /// Make a file at `rel` holding `body`, and show it (`Effect::Created`). The path can come
    /// from a link or a notesvault:// address: it stays inside the vault, and a file that is
    /// already there (a hidden one, say) is never replaced.
    pub fn create(&mut self, rel: &Path, body: &str, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        let Some(v) = self.dir() else { return fx };
        // ponytail: a folder the user symlinked into the vault counts as inside, as it does for the file list
        let made = if rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            if let Some(parent) = v.join(rel).parent() {
                let _ = fs::create_dir_all(parent);
            }
            write_new(&v.join(rel), body.as_bytes()).map_err(|e| e.to_string())
        } else {
            Err(tr("the path leaves the vault").to_string())
        };
        if let Err(e) = made {
            fx.push(failed("“{}” could not be created.", rel, e));
            return fx;
        }
        self.wrote();
        self.refresh_into(docs, &mut fx);
        fx.push(Effect::Created(rel.to_path_buf()));
        fx
    }

    /// A new empty note in `folder`, under the first free name of "Untitled".
    pub fn new_note(&mut self, folder: &Path, docs: &mut dyn Docs) -> Vec<Effect> {
        let rel = self.unique(folder, "Untitled", ".md");
        self.create(&rel, "", docs)
    }

    /// A new note in `folder` whose property `key` has the value `value` (a new card in a
    /// column of a base's board), else an empty one.
    pub fn new_note_with(
        &mut self,
        folder: &Path,
        prop: Option<(&str, &str)>,
        docs: &mut dyn Docs,
    ) -> Vec<Effect> {
        let rel = self.unique(folder, "Untitled", ".md");
        let body = match prop {
            Some((k, v)) if !v.is_empty() => {
                crate::props::write(&[crate::props::Prop {
                    key: k.to_string(),
                    val: crate::props::Val::Text(v.to_string(), false),
                }]) + "\n"
            }
            _ => String::new(),
        };
        self.create(&rel, &body, docs)
    }

    /// A new empty canvas at the top of the vault.
    pub fn new_canvas(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let rel = self.unique(Path::new(""), "Untitled", ".canvas");
        self.create(&rel, "{\"nodes\":[],\"edges\":[]}", docs)
    }

    /// A new base in `folder`, with one table.
    pub fn new_base(&mut self, folder: &Path, docs: &mut dyn Docs) -> Vec<Effect> {
        let rel = self.unique(folder, "Untitled", ".base");
        self.create(&rel, crate::bases::NEW_BASE, docs)
    }

    /// A new script in `folder`, with a first few lines that use the `vault` module.
    pub fn new_script(&mut self, folder: &Path, docs: &mut dyn Docs) -> Vec<Effect> {
        let rel = self.unique(folder, "Untitled", ".py");
        self.create(&rel, crate::script::NEW_SCRIPT, docs)
    }

    /// A new folder in `parent`, under the first free name of "Untitled folder": where it is.
    pub fn new_folder(
        &mut self,
        parent: &Path,
        docs: &mut dyn Docs,
    ) -> (Option<PathBuf>, Vec<Effect>) {
        let mut fx = vec![];
        let Some(v) = self.dir() else {
            return (None, fx);
        };
        let rel = self.unique(parent, "Untitled folder", "");
        let _ = fs::create_dir_all(v.join(&rel));
        self.wrote();
        self.refresh_into(docs, &mut fx);
        (Some(rel), fx)
    }

    /// A new note named `name` (a path in the vault, `.md` or not) holding `body`: under the
    /// first free name of that, as a link asks for one (`notesvault://new`).
    pub fn new_named(&mut self, name: &str, body: &str, docs: &mut dyn Docs) -> Vec<Effect> {
        let name = name.trim_end_matches(".md");
        let p = Path::new(name);
        let rel = self.unique(
            p.parent().unwrap_or(Path::new("")),
            &p.file_name().unwrap_or_default().to_string_lossy(),
            ".md",
        );
        self.create(&rel, body, docs)
    }

    /// The file a link names by `exact`, its path as it is on disk (`rel_text`): that very
    /// file of the vault, or none, also where a name that is like it is in the vault. A file
    /// made or removed a moment ago is seen by reading the vault again.
    pub fn find_exact(
        &mut self,
        exact: &str,
        docs: &mut dyn Docs,
    ) -> (Option<PathBuf>, Vec<Effect>) {
        let mut fx = vec![];
        let known = |v: &Vault, rel: &PathBuf| {
            crate::paths::inside(rel)
                && (v.note_at(rel).is_some() || v.files.contains(rel))
                && v.folder().is_some_and(|r| r.join(rel).is_file())
        };
        let rel = crate::paths::text_path(exact).filter(|rel| {
            known(self, rel) || {
                self.refresh_into(docs, &mut fx);
                known(self, rel)
            }
        });
        (rel, fx)
    }

    /// Follow a link to `target` (no heading in it): the file it means is shown, and where it
    /// means none, a note of that name is made.
    pub fn open_link(&mut self, target: &str, docs: &mut dyn Docs) -> Vec<Effect> {
        match self.resolve(target) {
            Some(rel) => vec![Effect::Open {
                rel,
                new_tab: false,
            }],
            None => {
                let name = target
                    .trim()
                    .trim_start_matches('/')
                    .replace(['\\', ':'], "-");
                let rel = if name.to_lowercase().ends_with(".md") {
                    PathBuf::from(name)
                } else {
                    PathBuf::from(format!("{name}.md"))
                };
                self.create(&rel, "", docs)
            }
        }
    }

    /// Today's note: shown in a new tab where there is one, else made.
    pub fn daily_note(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let (d, _) = crate::clock::date_time();
        match self.resolve(&d) {
            Some(rel) => vec![Effect::Open { rel, new_tab: true }],
            None => self.create(&PathBuf::from(format!("{d}.md")), "", docs),
        }
    }

    /// A note named by the current time (YYYYMMDDHHmm), like a Zettelkasten id, in the
    /// folder the settings name for it.
    pub fn unique_note(&mut self, docs: &mut dyn Docs) -> Vec<Effect> {
        let id = crate::clock::now().strftime("%Y%m%d%H%M").to_string();
        let rel = self.unique(Path::new(&self.config.unique_folder), &id, ".md");
        self.create(&rel, "", docs)
    }

    /// A note of the vault other than `current`, by chance, to be shown.
    pub fn random_note(&self, current: Option<&Path>) -> Vec<Effect> {
        if self.notes.is_empty() {
            return vec![];
        }
        let n = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos() as usize ^ d.as_secs() as usize);
        let pool: Vec<PathBuf> = self
            .notes
            .iter()
            .map(|n| n.rel.clone())
            .filter(|r| Some(r.as_path()) != current)
            .collect();
        pool.get(n % pool.len().max(1))
            .map(|r| Effect::Open {
                rel: r.clone(),
                new_tab: false,
            })
            .into_iter()
            .collect()
    }

    /// The templates (`Config::template_folder`): the notes in that folder, as listed.
    pub fn templates(&self) -> Vec<&Note> {
        let tf = self.config.template_folder.trim_matches('/').to_lowercase();
        self.notes
            .iter()
            .filter(|n| {
                rel_str(&n.rel)
                    .to_lowercase()
                    .starts_with(&format!("{tf}/"))
            })
            .collect()
    }

    /// Insert `ins` into the note at `rel` before line `at` (at its end where `at` is `None`
    /// or past it), and save it.
    pub fn insert_text(
        &mut self,
        rel: &Path,
        at: Option<usize>,
        ins: &str,
        docs: &mut dyn Docs,
    ) -> Vec<Effect> {
        let mut fx = vec![];
        let Some(n) = self.note(rel) else { return fx };
        let at = at.unwrap_or(usize::MAX);
        let text = insert_lines(&n.text, at, ins);
        fx.push(Effect::StopEditing);
        self.set_text(rel, text);
        self.save_typed_into(docs, &mut fx);
        fx
    }

    /// Insert the template at `template` into the note at `rel`, filled in for that note at
    /// this moment (`fill_template`): its text before line `at` (none: at the end), its
    /// properties with the note's own (`with_template`).
    pub fn insert_template(
        &mut self,
        rel: &Path,
        template: &Path,
        at: Option<usize>,
        docs: &mut dyn Docs,
    ) -> Vec<Effect> {
        let mut fx = vec![];
        let Some(tpl) = self.note(template).map(|n| n.text.clone()) else {
            return fx;
        };
        let Some(note) = self.note(rel).map(|n| n.text.clone()) else {
            return fx;
        };
        let (d, time) = crate::clock::date_time();
        let title = rel
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let text = with_template(&note, at, &fill_template(&tpl, &title, &d, &time));
        fx.push(Effect::StopEditing);
        self.set_text(rel, text);
        self.save_typed_into(docs, &mut fx);
        fx
    }

    /// Tick or clear the task box of line `line` of the note at `rel`, and save it.
    pub fn toggle_task(&mut self, rel: &Path, line: usize, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        let Some(text) = self.note(rel).and_then(|n| toggle_task_line(&n.text, line)) else {
            return fx;
        };
        self.set_text(rel, text);
        self.save_typed_into(docs, &mut fx);
        fx
    }

    /// Move the part `a..b` (bytes) of the note at `rel` into a new note next to it, and link
    /// to that in its place. Where the link stands in the note now (bytes), once it is done.
    /// The new note's lines end as the note's do (`Note::eol`).
    pub fn extract(
        &mut self,
        rel: &Path,
        (a, b): (usize, usize),
        docs: &mut dyn Docs,
    ) -> (Option<std::ops::Range<usize>>, Vec<Effect>) {
        let mut fx = vec![];
        let Some((text, eol)) = self.note(rel).map(|n| (n.text.clone(), n.eol)) else {
            return (None, fx);
        };
        if !(a < b && b <= text.len() && text.is_char_boundary(a) && text.is_char_boundary(b)) {
            return (None, fx);
        }
        let chunk = text[a..b].to_string();
        let name = chunk_name(&chunk);
        let folder = rel.parent().map(Path::to_path_buf).unwrap_or_default();
        let new_rel = self.unique(&folder, &name, ".md");
        let Some(v) = self.dir() else {
            return (None, fx);
        };
        // the selection only leaves the note once the new note holds it
        if let Err(e) = write_new(&v.join(&new_rel), md::unify(&chunk, eol).as_bytes()) {
            fx.push(failed(
                "“{}” could not be written, so nothing was changed.",
                &new_rel,
                e,
            ));
            return (None, fx);
        }
        self.wrote();
        // The new note is listed first: what a link must say to mean it and no other file is
        // asked of the lists it stands in (`note_link`).
        fx.push(Effect::StopEditing);
        self.refresh_into(docs, &mut fx);
        // The selection was of `text`. Where the note holds another one by now (it was
        // changed on disk meanwhile), it stays as it is: the selection is in both notes then.
        if self.note(rel).is_none_or(|n| n.text != text) {
            fx.push(failed(
                "“{}” could not be changed, so the selection stays in it as well.",
                rel,
                tr("it holds another text by now"),
            ));
            return (None, fx);
        }
        if self.note(&new_rel).is_none_or(|n| n.text != chunk) || self.unreadable.contains(&new_rel)
        {
            fx.push(failed(
                "“{}” could not be changed, so the selection stays in it as well.",
                rel,
                new_rel.display(),
            ));
            return (None, fx);
        }
        // (also a selection of one line, which says nothing of a style yet)
        if let Some(n) = self.note_mut(&new_rel) {
            n.eol = eol;
        }
        let link = format!("[[{}]]", self.note_link(&new_rel));
        let mut t = text;
        t.replace_range(a..b, &link);
        self.set_text(rel, t);
        self.flush_into(docs, &mut fx);
        (Some(a..a + link.len()), fx)
    }

    /// Rename the file or folder at `rel` to `new_name` (a file keeps its extension). Signs
    /// that would make the name a path become dashes. See `relocate`.
    pub fn rename(&mut self, rel: &Path, new_name: &str, docs: &mut dyn Docs) -> Vec<Effect> {
        if self.folders.iter().any(|f| f == rel) {
            let n = new_name.trim().replace(['/', '\\', ':'], "-");
            if n.is_empty() {
                return vec![];
            }
            return self.relocate(rel, &rel.with_file_name(n), docs);
        }
        let new_name = new_name.trim().replace(['/', '\\', ':'], "-");
        let ext = rel
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let old = rel
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if new_name.is_empty() || new_name == old {
            return vec![];
        }
        self.relocate(rel, &rel.with_file_name(format!("{new_name}{ext}")), docs)
    }

    /// Move a file or folder into another folder (as drag and drop in the file tree does).
    pub fn move_path(&mut self, from: &Path, to_folder: &Path, docs: &mut dyn Docs) -> Vec<Effect> {
        let Some(name) = from.file_name() else {
            return vec![];
        };
        self.relocate(from, &to_folder.join(name), docs)
    }

    /// Rename or move a file or folder. Links to it and to what is inside it are resolved
    /// first and then rewritten to the new place; the frontend's tabs, bookmarks and open
    /// files follow (`Docs::moved`, `Effect::Moved`).
    pub fn relocate(&mut self, from: &Path, dest: &Path, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        let Some(v) = self.dir() else { return fx };
        // The exclusive move decides whether the destination is taken. Looking it up here
        // cannot distinguish a case-only rename from a collision on every filesystem.
        if dest == from || dest.starts_with(from) {
            return fx;
        }
        self.flush_into(docs, &mut fx);
        // a note whose edit is still not on disk (failed save, open conflict) stays where it is:
        // the edit is kept by the note's path
        if let Some(d) = self.dirty.keys().find(|d| d.starts_with(from)).cloned() {
            fx.push(failed(
                "“{}” could not be moved.",
                from,
                tr("“{}” has changes that are not saved yet").replace("{}", &rel_str(&d)),
            ));
            return fx;
        }
        self.reread_unread(docs, &mut fx);
        let remap = |p: &Path| crate::paths::moved(p, from, dest);
        let target = self.retargeter(&remap);
        // Every note and canvas whose links or cards are to follow must be there to be read
        // now. One that is not would keep pointing at the old place, and nothing would say so
        // once this move is done: so it is not begun, and can be asked for again.
        if let Some(unread) = self.unread_referrer(Some(&target), &*docs) {
            fx.push(failed(
                "“{}” could not be moved.",
                from,
                links_unread(&unread),
            ));
            return fx;
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(write) = crate::test_hooks::BEFORE_RENAME.take() {
            write(&v);
        }
        // One step of the file system, or no move: a place taken since the look above is
        // not replaced, and nothing is copied (a link would not mean the same elsewhere).
        // ponytail: fails where the file system has no such step; no fallback, as each one
        // could replace what another program put there
        if let Err(e) = rename_new(&v.join(from), &v.join(dest)) {
            fx.push(failed("“{}” could not be moved.", from, e));
            return fx;
        }
        self.wrote();
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(write) = crate::test_hooks::AFTER_RENAME.take() {
            write(&v);
        }
        // tabs, bookmarks, what is folded and the editors follow; the open canvases and bases
        // (and what the open bases hold of the notes: undo, an open cell, the selection) at once
        docs.moved(&remap);
        fx.push(Effect::Moved {
            from: from.to_path_buf(),
            to: dest.to_path_buf(),
        });
        rekey(&mut self.known, &remap);
        rekey(&mut self.written, &remap);
        self.held = std::mem::take(&mut self.held)
            .into_iter()
            .map(|p| remap(&p).unwrap_or(p))
            .collect();
        // a file that could not be read is as unreadable in its new place, and as untouchable
        for p in &mut self.unreadable {
            if let Some(n) = remap(p) {
                *p = n;
            }
        }
        self.refresh_into(docs, &mut fx);
        // (a note or canvas that moved along is asked by the place it had: its Markdown links are read from there)
        let was =
            |rel: &Path| crate::paths::moved(rel, dest, from).unwrap_or_else(|| rel.to_path_buf());
        // (what could be read a moment ago and cannot now: its links are not made, and that is said)
        let (_, mut unread) = self.recard(&target, &was, docs);
        unread.extend(self.unread_referrer(None, &*docs));
        if let Some(unread) = unread.first() {
            fx.push(Effect::Error {
                msg: links_unread(unread),
                file: None,
            });
        }
        // The links are rewritten in what the files hold now, also what another program wrote
        // meanwhile. They are edits like any other: a note waiting in a conflict is not
        // written over (its links follow with the answer), and a write that fails is kept and
        // tried again. Not in this call: a note whose links alone changed is written in the
        // frames after, a few in each (`save_relinks`), and only over its file.
        let edits: Vec<(PathBuf, String)> = self
            .notes
            .iter()
            .filter_map(|n| Some((n.rel.clone(), target.text(&was(&n.rel), &n.text)?)))
            .collect();
        drop(target);
        for (note, text) in edits {
            let relink = !self.dirty.contains_key(&note);
            self.set_text(&note, text);
            if relink && self.dirty.contains_key(&note) {
                self.relinks.insert(note);
            }
        }
        // (the canvases whose cards followed are written, and let go, now)
        self.save_typed_into(docs, &mut fx);
        fx
    }

    /// The cards of the canvases follow files that moved, or a note that was merged into
    /// another one (`relink`, asked before the move; `was`: where a canvas was then): the file
    /// cards of those files and the links in the text cards (`crate::canvas::recard`), and
    /// nothing else of a canvas. An edit like any other. The canvases that have one now.
    /// And the canvases that could not be read for it at this moment: their cards are not made.
    pub(super) fn recard(
        &mut self,
        relink: &Relink<'_>,
        was: &dyn Fn(&Path) -> PathBuf,
        docs: &mut dyn Docs,
    ) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let Some(v) = self.dir() else {
            return (vec![], vec![]);
        };
        // (an open canvas whose file is no canvas keeps what it showed last: that is not the
        // file's, and takes no cards, or it would wait to be written over what was never read)
        let unreadable = self.unreadable.clone();
        let follow = |rel: &Path, doc: &mut Doc| {
            !unreadable.iter().any(|p| p == rel) && crate::canvas::recard(doc, &was(rel), relink)
        };
        // A canvas without a tab is held like an open one for that. Its new cards are then
        // saved with the other edits, tried again when that fails, asked about when another
        // program changed the file meanwhile, and kept as a draft when the app or the vault
        // is left before they are on disk. Once they are, it is let go again (`flush`).
        let closed: Vec<PathBuf> = self
            .files
            .iter()
            .filter(|f| {
                f.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("canvas"))
                    && !docs.open(f)
            })
            .cloned()
            .collect();
        let mut cards: Vec<PathBuf> = docs.recard(&follow);
        let mut unread = vec![];
        for rel in closed {
            let text = match read_text(&v.join(&rel)) {
                Ok(text) => text,
                Err(e) => {
                    if e.kind() != std::io::ErrorKind::InvalidData {
                        unread.push(rel);
                    }
                    continue;
                }
            };
            let Some(mut doc) = Some(&text)
                .filter(|t| !t.trim().is_empty())
                .and_then(|t| canvas_doc(t))
            else {
                continue;
            };
            if follow(&rel, &mut doc) {
                docs.hold(&rel, doc);
                self.known.insert(rel.clone(), text);
                self.held.insert(rel.clone());
                cards.push(rel);
            }
        }
        (cards, unread)
    }

    /// A note or canvas that cannot be read at this moment (no permission, a disk that does
    /// not answer) although its links or cards may have to follow files that move: a note
    /// whose links `relink` would write anew, a note that was never read (what it links to is
    /// not known), and a canvas that has no tab. None of them may be passed over silently.
    /// A file whose bytes can be read but are no text is not among them: it holds no links
    /// the app could follow.
    pub(super) fn unread_referrer(
        &self,
        relink: Option<&Relink<'_>>,
        docs: &dyn Docs,
    ) -> Option<PathBuf> {
        let v = self.folder()?;
        if let Some(folder) = self.blind.first() {
            return Some(if folder.as_os_str().is_empty() {
                v.to_path_buf()
            } else {
                folder.clone()
            });
        }
        let unread = |rel: &Path| matches!(read_text(&v.join(rel)), Err(e) if e.kind() != std::io::ErrorKind::InvalidData);
        let notes = self
            .notes
            .iter()
            .filter(|n| {
                self.unreadable.contains(&n.rel)
                    || relink.is_some_and(|r| r.text(&n.rel, &n.text).is_some())
            })
            .map(|n| &n.rel);
        let canvases = self.files.iter().filter(|f| {
            f.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("canvas"))
                && !docs.open(f)
        });
        notes.chain(canvases).find(|rel| unread(rel)).cloned()
    }

    /// Notes that could not be read when the vault was last read are read again: one that
    /// can be read by now takes part in what follows with its links and aliases.
    pub(super) fn reread_unread(&mut self, docs: &mut dyn Docs, fx: &mut Vec<Effect>) {
        if !self.blind.is_empty()
            || self
                .unreadable
                .iter()
                .any(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")))
        {
            self.refresh_into(docs, fx);
        }
    }

    /// The notes whose links point at files about to move (`remap`: old path -> new path),
    /// each with its text after the move.
    pub fn relinked(&self, remap: &dyn Fn(&Path) -> Option<PathBuf>) -> Vec<(PathBuf, String)> {
        let target = self.retargeter(remap);
        self.notes
            .iter()
            .filter_map(|n| Some((n.rel.clone(), target.text(&n.rel, &n.text)?)))
            .collect()
    }

    /// How the links are written once files have moved (`remap`: old path -> new path): a
    /// wiki link by the rules below, `None` for one that stays as it is, and a Markdown link
    /// by `Relink::url`. Links are resolved as they stand, so ask before moving; the answer
    /// holds for whatever text the notes have afterwards.
    pub(super) fn retargeter<'a>(&self, remap: &'a dyn Fn(&Path) -> Option<PathBuf>) -> Relink<'a> {
        let ix = self.link_index();
        let now = ix.clone();
        let low = |p: &Path| rel_str(p).to_lowercase();
        let stem = |p: &Path| {
            p.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        // names the moved notes will have: a bare link to another note of that name could change its meaning
        let moved: HashSet<String> = self
            .notes
            .iter()
            .filter_map(|n| remap(&n.rel))
            .map(|p| stem(&p).to_lowercase())
            .collect();
        // the attachments as they will be listed: a bare file name means the first one of that name
        let mut after: Vec<PathBuf> = self
            .files
            .iter()
            .map(|f| remap(f).unwrap_or_else(|| f.clone()))
            .collect();
        after.sort();
        // what links will mean once the move is done: the notes as they will be listed then
        // (a note moved onto another one is merged into it: its name and aliases are gone)
        let taken = |to: &Path| {
            to.extension().is_some_and(|x| x.eq_ignore_ascii_case("md"))
                && ix
                    .path
                    .get(&low(&to.with_extension("")))
                    .is_some_and(|p| p == to)
        };
        let mut notes_after: Vec<(PathBuf, &Vec<String>)> = self
            .notes
            .iter()
            .filter_map(|n| match remap(&n.rel) {
                Some(to) => (!taken(&to)).then_some((to, &n.aliases)),
                None => Some((n.rel.clone(), &n.aliases)),
            })
            .collect();
        notes_after.sort_by_cached_key(|(r, _)| rel_str(r).to_lowercase());
        let then = Rc::new(LinkIndex::build(
            notes_after.iter().map(|(r, a)| (r, *a)),
            &after,
        ));
        let then_too = then.clone();
        let names = ix.clone();
        let spelled = move |t: &str, old: &Path, new: &Path| -> Option<String> {
            let stays = remap(old).is_none();
            let key = t.trim().to_lowercase();
            let s = if old
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("md"))
            {
                let k = key.trim_end_matches(".md");
                let (old_name, new_name) = (stem(old).to_lowercase(), stem(new));
                let by_path = k == low(&old.with_extension(""));
                if !by_path && k != old_name {
                    return None; // by an alias, which moves along (see below for a name that takes its place)
                }
                let pathy = by_path && k.contains('/');
                if stays && (pathy || !moved.contains(k)) {
                    return None;
                }
                // the bare name only where it still means this note
                let others = names
                    .names
                    .get(&new_name.to_lowercase())
                    .copied()
                    .unwrap_or(0)
                    .saturating_sub((old_name == new_name.to_lowercase()) as usize);
                let s = if pathy || stays || others > 0 {
                    rel_str(&new.with_extension(""))
                } else {
                    new_name
                };
                if key.ends_with(".md") { s + ".md" } else { s }
            } else if key == low(old) && key.contains('/') {
                rel_str(new)
            } else {
                // the bare name; where another attachment would take it, `target` writes the path
                new.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            };
            Some(s)
        };
        let target: Retarget<'a> = Box::new(move |t: &str| -> Option<String> {
            let old = ix.resolve(t)?;
            let new = remap(&old).unwrap_or_else(|| old.clone());
            if t.trim().starts_with('/') {
                // an exact path stays one: that of the file where it is now
                return Some(exact_link(&new)).filter(|s| s != t.trim());
            }
            let key = t.trim().to_lowercase();
            // The spelling the rules below choose (`None`: as it is written). Whatever they
            // choose, the link must open the same file after the move as before: where it
            // would open another one, it is written with the full path. That is so for a link
            // by an alias when a note is renamed to that very name, since names come first.
            let s = match spelled(t, &old, &new) {
                Some(s) if then.resolve(&s).as_ref() == Some(&new) => s,
                None if then.resolve(t).as_ref() == Some(&new) => return None,
                _ if old
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("md")) =>
                {
                    rel_str(&new.with_extension("")) + if key.ends_with(".md") { ".md" } else { "" }
                }
                _ => rel_str(&new),
            };
            (s.to_lowercase() != key).then_some(s)
        });
        Relink {
            target,
            remap,
            now,
            then: then_too,
        }
    }

    /// Move a file or folder into the vault's own `.trash` folder (recoverable), under a name
    /// of its own there.
    pub fn trash(&mut self, rel: &Path, docs: &mut dyn Docs) -> Vec<Effect> {
        let mut fx = vec![];
        if self.trash_into(rel, docs, &mut fx).is_some() {
            fx.push(Effect::StopEditing);
            // the rescan also drops what was held of an open canvas or base that went along
            self.refresh_into(docs, &mut fx);
        }
        fx
    }

    /// The move to the trash itself: where the file is now, or `None` when it stays (the
    /// user is told). What is held of it in memory is still here; a rescan drops that.
    pub fn to_trash(&mut self, rel: &Path, docs: &mut dyn Docs) -> (Option<PathBuf>, Vec<Effect>) {
        let mut fx = vec![];
        let at = self.trash_into(rel, docs, &mut fx);
        (at, fx)
    }

    /// The work of `to_trash`.
    pub(super) fn trash_into(
        &mut self,
        rel: &Path,
        docs: &mut dyn Docs,
        fx: &mut Vec<Effect>,
    ) -> Option<PathBuf> {
        let rel = rel.to_path_buf();
        let v = self.dir()?;
        self.flush_into(docs, fx);
        // an edit still waiting for this file (failed save, open conflict) is not in the file:
        // it would go to the trash as the older text. It stays where it is, like for a rename.
        if let Some(d) = self
            .dirty
            .keys()
            .filter(|d| d.starts_with(&rel))
            .min()
            .cloned()
        {
            fx.push(failed(
                "“{}” could not be moved to the trash.",
                &rel,
                tr("“{}” has changes that are not saved yet").replace("{}", &rel_str(&d)),
            ));
            return None;
        }
        let bin = v.join(".trash");
        let _ = fs::create_dir_all(&bin);
        let name = rel
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let from = v.join(&rel);
        // A free name is looked for, and the file is moved there in one step that cannot
        // replace what another program put there in between: then the next name is tried.
        // What is moved is the file that stood at the source at that instant. A file that
        // stands there afterwards is another one, made since, and none of our business.
        let mut i = 0;
        let dest = loop {
            let dest = bin.join(trash_name(&name, i));
            i += 1;
            if fs::symlink_metadata(&dest).is_ok() {
                continue;
            }
            // a file that stays where it is keeps its unsaved edit and its conflict
            #[cfg(any(test, feature = "test-hooks"))]
            if let Some(interrupt) = crate::test_hooks::BEFORE_TRASH_MOVE.take() {
                interrupt(&dest);
            }
            match move_new(&from, &dest) {
                Ok(()) => break dest,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    fx.push(failed("“{}” could not be moved to the trash.", &rel, e));
                    return None;
                }
            }
        };
        self.wrote();
        // (where it came from, for a restore from the trash: `Vault::restore_trashed`)
        if let Some(name) = dest.file_name() {
            self.record_trashed(&name.to_string_lossy(), &rel);
        }
        // Undo in a base must not reach a file that stands at this path from now on, and be
        // it there before the vault is read again: that is another note.
        fx.push(Effect::Trashed(rel.clone()));
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(interrupt) = crate::test_hooks::AFTER_TRASH_MOVE.take() {
            interrupt(&dest);
        }
        Some(dest)
    }

    /// A file was made in the vault that its lists do not have yet (an attachment). Where the
    /// folder is watched, the report of it has the vault read again; where it is not, it is
    /// read here.
    fn made_unlisted(&mut self) {
        self.wrote();
        if self.watch.is_none() {
            self.rescan();
        }
    }

    /// The folder for new attachments as the settings name it (`Config::attach_folder`),
    /// relative to the vault, and there by now. It is looked at before anything is made or
    /// written: a setting that names another root or a way up (`/tmp`, `../elsewhere`,
    /// `C:\\`) is an error, and nothing is made for it anywhere. The vault itself (nothing
    /// set) and folders inside folders are fine.
    // ponytail: a folder the user symlinked into the vault counts as inside, as it does for
    // the file list and for new notes (`create`)
    pub fn attach_dir(&self) -> std::io::Result<PathBuf> {
        use std::path::Component::{CurDir, Normal};
        let v = self.dir().ok_or(std::io::ErrorKind::NotFound)?;
        let set = Path::new(&self.config.attach_folder);
        if !set.components().all(|c| matches!(c, Normal(_) | CurDir)) {
            return Err(std::io::Error::other(
                tr("the attachment folder “{}” is not a folder inside the vault")
                    .replace("{}", &self.config.attach_folder),
            ));
        }
        let folder: PathBuf = set
            .components()
            .filter(|c| matches!(c, Normal(_)))
            .collect();
        fs::create_dir_all(v.join(&folder))?;
        Ok(folder)
    }

    /// Save a pasted picture (`png`, its bytes, made once the folder is there) as an
    /// attachment: the whole file, under the first name that is free at the moment it gets
    /// the name and that no other file of the vault is known to have: the name is made up
    /// here, so it need not make an embed of that name in a note mean another picture.
    /// Nothing that is there is replaced, also not a file that appeared meanwhile; the
    /// picture gets the next name then. When it cannot be saved the user is told, and no file
    /// of it is left.
    pub fn save_pasted(
        &mut self,
        png: impl FnOnce() -> std::io::Result<Vec<u8>>,
    ) -> (Option<PathBuf>, Vec<Effect>) {
        let Some(v) = self.dir() else {
            return (None, vec![]);
        };
        let (d, t) = crate::clock::date_time();
        let base = format!("Pasted image {d} {}", t.replace(':', "."));
        let taken = self.files_named();
        let saved = self
            .attach_dir()
            .and_then(|folder| Ok((folder, png()?)))
            .and_then(|(folder, png)| {
                let mut names = (0..)
                    .map(|i| {
                        if i == 0 {
                            format!("{base}.png")
                        } else {
                            format!("{base} {i}.png")
                        }
                    })
                    .filter(|n| !taken.contains_key(&n.to_lowercase()))
                    .map(|n| folder.join(n));
                loop {
                    let rel = names.next().unwrap_or_default();
                    match write_new(&v.join(&rel), &png) {
                        Ok(()) => return Ok(rel),
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                        Err(e) => return Err(e),
                    }
                }
            });
        match saved {
            Ok(rel) => {
                self.made_unlisted();
                (Some(rel), vec![])
            }
            Err(e) => (
                None,
                vec![Effect::Error {
                    msg: format!("{} ({e})", tr("The pasted picture could not be saved.")),
                    file: None,
                }],
            ),
        }
    }

    /// Copy the file at `src` (anywhere) into the attachment folder (`attach_dir`), under the
    /// first name that is free there. When it cannot be done the user is told, and nothing of
    /// it is left.
    pub fn import_file(&mut self, src: &Path) -> (Option<PathBuf>, Vec<Effect>) {
        let copied = self.copy_in(src);
        if copied.0.is_some() {
            self.made_unlisted();
        }
        copied
    }

    /// The copy of `import_file`, which no list of the vault has yet.
    fn copy_in(&mut self, src: &Path) -> (Option<PathBuf>, Vec<Effect>) {
        let Some(v) = self.dir() else {
            return (None, vec![]);
        };
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return (None, vec![]);
        };
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) => (s.to_string(), format!(".{e}")),
            None => (name.clone(), String::new()),
        };
        let copied = self.attach_dir().and_then(|folder| {
            // one copy, under the first name that is free when the copy is done
            let names = (0..).map(|i| {
                v.join(&folder).join(if i == 0 {
                    format!("{stem}{ext}")
                } else {
                    format!("{stem} {i}{ext}")
                })
            });
            copy_to_free(&fs::File::open(src)?, names)
        });
        match copied {
            Ok(at) => (at.strip_prefix(&v).ok().map(Path::to_path_buf), vec![]),
            Err(e) => (
                None,
                vec![failed("“{}” could not be added as an attachment.", src, e)],
            ),
        }
    }

    /// Insert ▸ Attachment, once the file is picked: a copy of it in the vault (`import_file`),
    /// listed. The embed that shows it, for the editor to insert.
    pub fn attach(&mut self, picked: &Path, docs: &mut dyn Docs) -> (Option<String>, Vec<Effect>) {
        let (rel, mut fx) = self.copy_in(picked);
        let Some(rel) = rel else { return (None, fx) };
        self.wrote();
        self.refresh_into(docs, &mut fx);
        (Some(format!("![[{}]]", self.link_to(&rel))), fx)
    }

    /// Write an export where the user asked for it (`out`, anywhere): whole, or what stood
    /// there stays and the user is told.
    pub fn write_out(out: &Path, bytes: &[u8]) -> Vec<Effect> {
        match crate::fs::write_replacing(out, bytes) {
            Ok(()) => vec![],
            Err(e) => vec![failed(
                "“{}” could not be written, so nothing was changed.",
                out,
                e,
            )],
        }
    }

    /// The canvas at `rel` is shown in a tab from now on: one held without a tab (`hold`) is
    /// that tab's. Where it is not open yet (`open`), its document as read: an empty file is a
    /// new canvas; anything else that does not parse is marked, so nothing replaces it.
    pub fn open_canvas(&mut self, rel: &Path, open: bool) -> Option<Doc> {
        self.held.remove(rel); // shown in a tab from now on
        if open {
            return None;
        }
        let txt = self.read_open(rel);
        let doc = canvas_doc(&txt);
        if doc.is_none() {
            self.mark_unreadable(rel);
        }
        self.known.insert(rel.to_path_buf(), txt);
        Some(doc.unwrap_or_default())
    }

    /// The base at `rel`, being opened, as read. One that is no YAML is marked: editing the
    /// empty stand-in would replace it.
    pub fn open_base(&mut self, rel: &Path) -> crate::bases::Base {
        let txt = self.read_open(rel);
        let base = crate::bases::Base::parse(&txt);
        if base.error.is_some() {
            self.mark_unreadable(rel);
        }
        self.known.insert(rel.to_path_buf(), txt);
        base
    }

    /// The script at `rel`, being opened, as read: what its tab shows and edits. One that
    /// cannot be read (no text) is marked by `read_open`, and never written.
    pub fn open_script(&mut self, rel: &Path) -> String {
        let txt = self.read_open(rel);
        self.known.insert(rel.to_path_buf(), txt.clone());
        txt
    }

    /// Let go of the canvases and bases no tab shows any more (`shown`): the document
    /// (`Docs::release`), the text its file was known to hold, and what else is kept per
    /// file. A tab opened on the file later reads it anew. One stays while it is still needed
    /// without a tab: an edit of it is not on disk yet (also one the frontend has not handed
    /// over, `Docs::busy`), a conflict about it waits for an answer, or it is held for an
    /// edit made from outside it (`held`). It goes once that is settled.
    pub fn let_go(&mut self, shown: &HashSet<PathBuf>, docs: &mut dyn Docs) {
        for rel in self.gone(shown, docs) {
            docs.release(&rel);
            self.known.remove(&rel);
            self.unreadable.retain(|p| *p != rel); // asked of the file again when it is opened
        }
        // the copy of a saved file is kept for the watcher only while the file is shown or held
        self.written
            .retain(|rel, _| shown.contains(rel) || self.known.contains_key(rel));
    }

    /// What `let_go` lets go of the open canvases and bases.
    fn gone(&self, shown: &HashSet<PathBuf>, docs: &dyn Docs) -> Vec<PathBuf> {
        (self.known.keys().cloned().chain(docs.paths()))
            .filter(|rel| {
                !shown.contains(rel)
                    && !self.dirty.contains_key(rel)
                    && !self.conflicts.contains(rel)
                    && !self.held.contains(rel)
            })
            .filter(|rel| !docs.busy(rel))
            .collect()
    }

    /// `let_go` would let go of something, with no more shown than `shown`.
    pub fn lets_go(&self, shown: &HashSet<PathBuf>, docs: &dyn Docs) -> bool {
        !self.gone(shown, docs).is_empty()
            || self
                .written
                .keys()
                .any(|rel| !shown.contains(rel) && !self.known.contains_key(rel))
    }

    /// Set (or remove) one property of a note, as an edit typed into a base view. What is
    /// typed is taken as it is typed: the cell shows the property as the note spells it
    /// (`editable_text`), so what was not touched comes back unchanged, and `1` over `1.0` is a
    /// change. False when the note stays as it is.
    pub fn set_prop(
        &mut self,
        rel: &Path,
        key: &str,
        value: Option<String>,
        docs: &mut dyn Docs,
    ) -> (bool, Vec<Effect>) {
        self.edit_prop(
            rel,
            key,
            |old| Some(crate::bases::typed(key, old, value)),
            docs,
        )
    }

    /// One change of a base view's history (the property `key` of the note at `rel` was
    /// `old` before an edit that typed `new`), taken back or (`redo`) made again: the property
    /// gets what it was before the edit, with its type and spelling, or what the edit typed.
    /// Only where it still is what that step expects to find, the value the edit made (undo)
    /// or the one it replaced (redo). A property that was edited since keeps that edit,
    /// each one of a batch by itself.
    /// False when the property was left as it is.
    pub fn history_prop(
        &mut self,
        rel: &Path,
        key: &str,
        old: Option<&crate::props::Val>,
        new: Option<String>,
        redo: bool,
        docs: &mut dyn Docs,
    ) -> (bool, Vec<Effect>) {
        use crate::props;
        // as a note spells them: what is read from the file compares with what was typed
        let spelled = |v: Option<&props::Val>| {
            v.map(|v| {
                props::write(&[props::Prop {
                    key: String::new(),
                    val: v.clone(),
                }])
            })
        };
        self.edit_prop(
            rel,
            key,
            |now| {
                let made = crate::bases::typed(key, old, new);
                let (expected, to) = if redo {
                    (old.cloned(), made)
                } else {
                    (made, old.cloned())
                };
                (spelled(now) == spelled(expected.as_ref())).then_some(to)
            },
            docs,
        )
    }

    /// Set (or remove) one property of a note, by the rules of `props::edit`, and save it at
    /// once. False when the note stays as it is.
    pub fn edit_prop(
        &mut self,
        rel: &Path,
        key: &str,
        change: impl FnOnce(Option<&crate::props::Val>) -> Option<Option<crate::props::Val>>,
        docs: &mut dyn Docs,
    ) -> (bool, Vec<Effect>) {
        let mut fx = vec![];
        let Some(new) = self
            .note(rel)
            .and_then(|n| crate::props::edit(&n.text, key, change))
        else {
            return (false, fx);
        };
        // (a note that was never read takes no edit: see `set_text`)
        if self.unreadable.iter().any(|p| p == rel) {
            return (false, fx);
        }
        self.set_text(rel, new);
        self.flush_into(docs, &mut fx);
        (true, fx)
    }
}
