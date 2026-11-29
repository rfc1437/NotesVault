use crate::{
    actions::{cpaste::PasteOverSelection, Execute, Paste},
    clipboard::ClipboardTrait,
    EditorState,
};

/// Handles a paste event.
#[derive(Clone, Debug, Default)]
pub(crate) struct PasteEventHandler {}
impl PasteEventHandler {
    pub(crate) fn on_event(text: String, state: &mut EditorState) {
        state.clip.set_text(text);
        // (NotesVault: recorded, so a paste in an insert session is replayed by `.`)
        match state.mode {
            crate::EditorMode::Normal | crate::EditorMode::Insert => {
                state.execute_recorded(Paste.into())
            }
            crate::EditorMode::Visual => PasteOverSelection.execute(state),
            crate::EditorMode::Search => {} // TODO: Insert into search
        }
    }
}
