//! Connects Bases to the vault: writing property edits back into notes, and the actions
//! coming out of a base view. The file index formulas run on is the core's (`Vault::base_index`).
use super::*;

/// What the bases embedded in notes keep between frames (their view, their scroll place),
/// by note, base and view.
pub(crate) type EmbedStates = std::rc::Rc<std::cell::RefCell<HashMap<String, bases::ui::BaseUi>>>;

/// Where the user wants an export saved (asked in a dialog).
fn ask_csv(name: &str) -> Option<PathBuf> {
    #[cfg(test)]
    return crate::extras::review_tests::EXPORT_DIR
        .take()
        .map(|dir| dir.join(format!("{name}.csv")));
    #[cfg(not(test))]
    rfd::FileDialog::new()
        .set_file_name(format!("{name}.csv"))
        .add_filter("CSV", &["csv"])
        .save_file()
}

impl App {
    /// Set (or remove) one property of a note, as an edit typed into a base view (`Vault::set_prop`).
    pub(crate) fn set_note_prop(&mut self, path: &Path, key: &str, value: Option<String>) {
        let (_, fx) = self.with_docs(|v, d| v.set_prop(path, key, value, d));
        self.apply_effects(fx, None);
    }

    /// One change of a base view's history, taken back or (`redo`) made again
    /// (`Vault::history_prop`). False when the property was left as it is.
    pub(crate) fn history_note_prop(
        &mut self,
        (path, key, old, new): &bases::ui::Change,
        redo: bool,
    ) -> bool {
        let (edited, fx) =
            self.with_docs(|v, d| v.history_prop(path, key, old.as_ref(), new.clone(), redo, d));
        self.apply_effects(fx, None);
        edited
    }

    /// Carry out what a base view asked for.
    pub(crate) fn base_outs(
        &mut self,
        outs: Vec<bases::ui::Out>,
        base_rel: Option<&Path>,
        acts: &mut Vec<Act>,
    ) {
        use bases::ui::Out;
        for o in outs {
            match o {
                Out::Open(path, new_tab) => acts.push(Act::Open(path, new_tab)),
                Out::SetProp(path, key, value) => self.set_note_prop(&path, &key, value),
                Out::History(batch, redo) => {
                    let skipped: Vec<_> = batch
                        .iter()
                        .filter(|c| !self.history_note_prop(c, redo))
                        .cloned()
                        .collect();
                    if let Some((_, st)) = base_rel.and_then(|r| self.bases.get_mut(r)) {
                        st.passed_over(redo, &batch, &skipped);
                    }
                }
                Out::NewNote(spec) => {
                    // "folder" or "folder\u{1}property\u{1}value" (new card in a kanban column)
                    let mut parts = spec.split('\u{1}');
                    // the folder of the base itself, not what is shown of its name (`A\B` is no `A/B`)
                    let shown = parts.next().unwrap_or("");
                    let folder = base_rel
                        .and_then(|r| r.parent())
                        .map_or_else(|| PathBuf::from(shown), Path::to_path_buf);
                    let prop = parts.next().zip(parts.next());
                    self.run(|v, d| v.new_note_with(&folder, prop, d));
                    self.focus_title = self.current();
                }
                Out::Save => {
                    // as a pending edit: held back by a conflict, and kept and tried again when the write fails
                    if let Some(rel) = base_rel.filter(|r| self.bases.contains_key(*r)) {
                        self.core.vault.edit_doc(rel);
                        self.flush();
                    }
                }
                Out::ExportCsv(csv) => {
                    let name = base_rel
                        .and_then(|r| r.file_stem())
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "export".into());
                    if let Some(f) = ask_csv(&name) {
                        self.export(&f, csv.as_bytes());
                    }
                }
            }
        }
    }

    /// Draws bases embedded in the note `rel` (code blocks and ![[File.base]]); read-only views.
    /// The index of the vault's files for Bases is asked for only when a base is drawn, and
    /// once per frame (`Vault::base_index`): a note without a base asks nothing of it.
    /// (Parts of the app, not the app: Live Preview draws with it while it changes the rest.)
    pub(crate) fn embed_base_fn<'a>(
        vault: &'a notes_core::vault::Vault,
        states: &EmbedStates,
        keys: bool,
        rel: &Path,
        folder: &Path,
        p: &'a md::Pal,
    ) -> impl Fn(&mut egui::Ui, &str, Option<&str>, &mut Vec<Click>) + 'a {
        let ix = std::cell::OnceCell::new();
        let rel = rel.to_path_buf();
        let states = states.clone();
        let folder = folder.to_path_buf();
        let note = rel_str(&rel);
        move |ui: &mut egui::Ui, yaml: &str, view: Option<&str>, clicks: &mut Vec<Click>| {
            let (ix, this) = ix.get_or_init(|| {
                let ix = vault.base_index();
                let this = ix.rel_index(&rel);
                (ix, this)
            });
            let mut b = bases::Base::parse(yaml);
            let key = format!("{note}\u{1}{yaml}\u{1}{}", view.unwrap_or(""));
            let mut map = states.borrow_mut();
            let fresh = !map.contains_key(&key);
            let st = map.entry(key).or_default();
            if fresh && let Some(v) = view {
                st.view = b.views.iter().position(|x| x.name == v).unwrap_or(0);
            }
            bases::ui::set_vault(&folder);
            ui.push_id(("embedded-base", yaml.len(), view), |ui| {
                for o in bases::ui::show(ui, &mut b, st, ix, *this, "", p, true, keys) {
                    match o {
                        bases::ui::Out::Open(path, _) => clicks.push(Click::Open(path)),
                        bases::ui::Out::ExportCsv(csv) => clicks.push(Click::ExportCsv(csv)),
                        _ => {} // read only: neither the notes nor the base are changed from here
                    }
                }
            });
        }
    }
}
