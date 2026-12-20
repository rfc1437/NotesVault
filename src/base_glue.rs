//! Connects Bases to the vault: writing property edits back into notes, and the actions
//! coming out of a base view. The file index formulas run on is the core's (`Vault::base_index`).
use super::*;

/// What the bases drawn keep between frames: the index of the vault they share
/// (`bases::work::IndexWork`), and for each base embedded in a note what it shows and computed.
pub(crate) type EmbedStates = std::rc::Rc<std::cell::RefCell<BaseStates>>;

#[derive(Default)]
pub(crate) struct BaseStates {
    /// the index of the vault for Bases, for the bases of the notes and those in tabs of their own
    pub(crate) index: bases::work::IndexWork,
    /// the bases embedded in notes, by note, base (its YAML) and view
    embeds: HashMap<String, Embedded>,
}

/// A base embedded in a note.
#[derive(Default)]
struct Embedded {
    /// its view, its scroll place, its selection
    st: bases::ui::BaseUi,
    /// the base read from its YAML (none while it is not drawn: see `BaseStates::drawn`)
    base: Option<bases::Base>,
    /// what was computed for it (as `base`)
    kept: bases::work::Kept,
    /// the pass of the window it was last drawn in
    pass: u64,
    /// the room it took when last drawn: what it takes while the index is read
    room: Option<f32>,
}

/// How many embedded bases are kept (`BaseStates::drawn`), besides those drawn in this pass of
/// the window or the one before.
const KEPT_EMBEDS: usize = 32;

impl BaseStates {
    /// The embedded base `key`, drawn in `pass`. A base new here (a YAML typed into a note
    /// changes with each key) lets go of what the bases not drawn in this pass or the one
    /// before have read and computed (their state and the room they took stay, their results
    /// go), and of the bases drawn longest ago beyond `KEPT_EMBEDS`: as many are kept at
    /// most, or as many as were drawn in these two passes.
    fn drawn(&mut self, key: String, pass: u64) -> &mut Embedded {
        if !self.embeds.contains_key(&key) {
            let unseen = |e: &Embedded| e.pass + 1 < pass;
            for e in self.embeds.values_mut().filter(|e| unseen(e)) {
                e.base = None;
                // (the room its results took stays: drawn again, it is kept while they are
                // computed again)
                let room = e.kept.room;
                e.kept = Default::default();
                e.kept.room = room;
            }
            while self.embeds.len() >= KEPT_EMBEDS {
                let oldest = (self.embeds.iter().filter(|(_, e)| unseen(e)))
                    .min_by_key(|(_, e)| e.pass)
                    .map(|(k, _)| k.clone());
                let Some(oldest) = oldest else { break };
                self.embeds.remove(&oldest);
            }
        }
        let e = self.embeds.entry(key).or_default();
        e.pass = pass;
        e
    }
}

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
                        self.save_typed();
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
    /// once per frame (`bases::work::IndexWork`): a note without a base asks nothing of it.
    /// While it is read (on a thread, in a large vault) each base says so in the room it took
    /// when last drawn. A base is read from its YAML once, and computed once per change
    /// (`bases::work::Kept`). (Parts of the app, not the app: Live Preview draws with it
    /// while it changes the rest.)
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
            let mut states = states.borrow_mut();
            let read = ix.get_or_init(|| {
                let ix = states.index.get(ui.ctx(), vault)?;
                let this = ix.rel_index(&rel);
                Some((ix, this))
            });
            let key = format!("{note}\u{1}{yaml}\u{1}{}", view.unwrap_or(""));
            let e = states.drawn(key, ui.ctx().cumulative_pass_nr());
            let Some((ix, this)) = read else {
                let room = e.room.unwrap_or(md::EMBED_BASE_LOADING_H);
                crate::loads::waiting(ui, room, crate::i18n::tr("Computing…"), p);
                return;
            };
            let b = e.base.get_or_insert_with(|| bases::Base::parse(yaml));
            // (the view it names, when it is first drawn: then it shows what the user picks)
            if e.room.is_none()
                && let Some(v) = view
            {
                e.st.view = b.views.iter().position(|x| x.name == v).unwrap_or(0);
            }
            bases::ui::set_vault(&folder);
            let top = ui.cursor().top();
            ui.push_id(("embedded-base", yaml.len(), view), |ui| {
                for o in bases::ui::show(
                    ui,
                    b,
                    &mut e.st,
                    Some(ix),
                    *this,
                    "",
                    p,
                    true,
                    keys,
                    &mut e.kept,
                ) {
                    match o {
                        bases::ui::Out::Open(path, _) => clicks.push(Click::Open(path)),
                        bases::ui::Out::ExportCsv(csv) => clicks.push(Click::ExportCsv(csv)),
                        _ => {} // read only: neither the notes nor the base are changed from here
                    }
                }
            });
            e.room = Some(ui.min_rect().bottom() - top);
        }
    }
}

/// The embedded bases kept are bounded: a YAML typed into a note (a new base with each key)
/// leaves at most `KEPT_EMBEDS` behind, and those drawn in this pass and the one before stay.
#[test]
fn the_embedded_bases_kept_are_bounded() {
    let mut states = BaseStates::default();
    for pass in 0..200u64 {
        states.drawn("shown".into(), pass);
        states.drawn(format!("typed {pass}"), pass);
        assert!(states.embeds.len() <= KEPT_EMBEDS, "pass {pass}");
        assert!(states.embeds.contains_key("shown"));
    }
    let with_results = states.embeds.values().filter(|e| e.pass + 1 >= 199).count();
    assert_eq!(
        with_results, 3,
        "shown, and what was typed in the last two passes"
    );
    // as many as are drawn in a pass are kept, however many
    for i in 0..50 {
        states.drawn(format!("many {i}"), 500);
    }
    assert!((0..50).all(|i| states.embeds.contains_key(&format!("many {i}"))));
}
