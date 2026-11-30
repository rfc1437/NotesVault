use crate::{
    actions::{cpaste::PasteOverSelection, Execute, InsertText, Put},
    clipboard::ClipboardTrait,
    EditorState,
};

/// Handles a paste event.
#[derive(Clone, Debug, Default)]
pub(crate) struct PasteEventHandler {}
impl PasteEventHandler {
    pub(crate) fn on_event(text: String, state: &mut EditorState) {
        state.clip.set_text(text.clone());
        match state.mode {
            // (NotesVault) put as `p` puts it (`Put`, not upstream's `Paste`): whole lines go
            // below the cursor's line, also below the last one (`Paste` put them above it)
            crate::EditorMode::Normal => state.execute_recorded(Put { before: false, count: None }.into()),
            // (NotesVault) in insert mode the text goes in where the next char typed would,
            // as typed (not after the cursor's char or as whole lines, as `p` puts it), and
            // the cursor comes after it; recorded, so `.` replays it with the insert session
            crate::EditorMode::Insert => state.execute_recorded(InsertText(text).into()),
            crate::EditorMode::Visual => PasteOverSelection.execute(state),
            crate::EditorMode::Search => {} // TODO: Insert into search
        }
    }
}
