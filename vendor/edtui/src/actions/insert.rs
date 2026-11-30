use super::vim::{insert_rows, insert_text, may_grow};
use super::Execute;
use crate::{
    helper::{insert_char, line_break},
    EditorState, Index2,
};

/// Inserts a single character at the current cursor position.
///
/// In single-line mode, newline characters (`\n`, `\r`) are ignored.
#[derive(Clone, Debug, Copy)]
pub struct InsertChar(pub char);

impl Execute for InsertChar {
    fn execute(&mut self, state: &mut EditorState) {
        // Block newline characters in single-line mode
        if state.view.single_line && matches!(self.0, '\n' | '\r') {
            return;
        }
        insert_char(&mut state.lines, &mut state.cursor, self.0, false);
        // (NotesVault: the insert session is recorded as actions, by `execute_recorded`)
    }

    fn is_repeatable(&self) -> bool {
        true
    }
}

/// Inserts a newline at the current cursor position.
///
/// In single-line mode, this action is ignored.
#[derive(Clone, Debug, Copy)]
pub struct LineBreak(pub usize);

impl Execute for LineBreak {
    fn set_count(&mut self, count: usize) {
        self.0 = count;
    }

    fn execute(&mut self, state: &mut EditorState) {
        if state.view.single_line {
            return;
        }
        // (NotesVault: a count that would make the text enormous is not done, `MAX_GROWTH`;
        // its lines go in at once)
        let n = self.0;
        if n == 0 || !may_grow(1, n) {
            return;
        }
        if state.lines.is_empty() {
            state.lines.push(Vec::new());
        }
        line_break(&mut state.lines, &mut state.cursor);
        // (each further break is an empty line before the cursor's, now in column 0)
        insert_rows(&mut state.lines, state.cursor.row, (1..n).map(|_| Vec::new()));
        state.cursor.row += n - 1;
    }

    fn is_repeatable(&self) -> bool {
        true
    }
}

/// Appends a newline below the current cursor position.
///
/// In single-line mode, this action is ignored.
#[derive(Clone, Debug, Copy)]
pub struct AppendNewline(pub usize);

impl Execute for AppendNewline {
    fn set_count(&mut self, count: usize) {
        self.0 = count;
    }

    fn execute(&mut self, state: &mut EditorState) {
        if state.view.single_line {
            return;
        }
        // (NotesVault: a count that would make the text enormous is not done, `MAX_GROWTH`,
        // refused before the undo step is taken; its lines go in at once)
        let n = self.0;
        if !may_grow(1, n) {
            return;
        }
        state.capture();
        state.cursor.col = 0;
        if n == 0 {
            return;
        }
        let empty = state.lines.is_empty();
        let at = if empty { 0 } else { state.cursor.row.saturating_add(1) };
        insert_rows(&mut state.lines, at, (0..n).map(|_| Vec::new()));
        state.cursor.row = if empty { n - 1 } else { state.cursor.row.saturating_add(n) };
    }

    fn is_repeatable(&self) -> bool {
        true
    }
}

/// Appends a newline at the current cursor position.
///
/// In single-line mode, this action is ignored.
#[derive(Clone, Debug, Copy)]
pub struct InsertNewline(pub usize);

impl Execute for InsertNewline {
    fn set_count(&mut self, count: usize) {
        self.0 = count;
    }

    fn execute(&mut self, state: &mut EditorState) {
        if state.view.single_line {
            return;
        }
        // (NotesVault: a count that would make the text enormous is not done, `MAX_GROWTH`;
        // its lines go in at once)
        let n = self.0;
        if !may_grow(1, n) {
            return;
        }
        state.cursor.col = 0;
        insert_rows(&mut state.lines, state.cursor.row, (0..n).map(|_| Vec::new()));
    }

    fn is_repeatable(&self) -> bool {
        true
    }
}

/// (NotesVault) Text put in at the cursor as if typed there (a paste of the terminal in
/// insert mode): its line breaks split the line, the cursor comes after it. Done in an
/// insert session it is part of its undo step and replayed with it by `.`, the same text.
///
/// In single-line mode its line breaks are blanks.
#[derive(Clone, Debug)]
pub struct InsertText(pub String);

impl Execute for InsertText {
    fn execute(&mut self, state: &mut EditorState) {
        if self.0.is_empty() {
            return;
        }
        state.capture();
        if state.lines.is_empty() {
            state.lines.push(Vec::new());
        }
        let row = state.cursor.row.min(state.lines.len() - 1);
        let at = Index2::new(row, state.cursor.col);
        state.cursor = if state.view.single_line {
            insert_text(&mut state.lines, at, &self.0.replace('\n', " ").replace('\r', ""))
        } else {
            insert_text(&mut state.lines, at, &self.0)
        };
    }

    fn is_repeatable(&self) -> bool {
        true
    }
}

/// Pushes a line to the back of the buffer.
/// Does not affect the cursor position.
#[derive(Clone, Debug, Copy)]
pub struct PushLine<'a>(pub &'a str);

impl Execute for PushLine<'_> {
    fn execute(&mut self, state: &mut EditorState) {
        let chars: Vec<char> = self.0.chars().collect();
        state.lines.push(chars);
    }
}

#[cfg(test)]
mod tests {
    use crate::{Index2, Lines};

    use super::*;
    fn test_state() -> EditorState {
        EditorState::new(Lines::from("Hello World!\n\n123."))
    }

    #[test]
    fn test_insert_char() {
        let mut state = test_state();

        InsertChar('!').execute(&mut state);
        assert_eq!(state.cursor, Index2::new(0, 1));
        assert_eq!(state.lines, Lines::from("!Hello World!\n\n123."));

        state.cursor = Index2::new(0, 13);
        InsertChar('!').execute(&mut state);
        assert_eq!(state.cursor, Index2::new(0, 14));
        assert_eq!(state.lines, Lines::from("!Hello World!!\n\n123."));
    }

    #[test]
    fn test_insert_char_into_empty_buffer() {
        let mut state = EditorState::new(Lines::from("\n"));
        state.cursor.row = 1;

        InsertChar('a').execute(&mut state);
        assert_eq!(state.cursor, Index2::new(1, 1));
        assert_eq!(state.lines, Lines::from("\na"));
    }

    #[test]
    fn test_insert_char_out_of_bounds() {
        let mut state = EditorState::new(Lines::from("\nb"));
        state.cursor = Index2::new(0, 1);

        InsertChar('a').execute(&mut state);
        assert_eq!(state.cursor, Index2::new(0, 1));
        assert_eq!(state.lines, Lines::from("a\nb"));
    }

    #[test]
    fn test_line_break() {
        let mut state = test_state();

        LineBreak(1).execute(&mut state);
        assert_eq!(state.cursor, Index2::new(1, 0));
        assert_eq!(state.lines, Lines::from("\nHello World!\n\n123."));

        state.cursor = Index2::new(1, 5);
        LineBreak(1).execute(&mut state);
        assert_eq!(state.cursor, Index2::new(2, 0));
        assert_eq!(state.lines, Lines::from("\nHello\n World!\n\n123."));
    }

    #[test]
    fn test_line_break_col_out_of_bounds() {
        let mut state = test_state();
        state.cursor.col = 99;

        LineBreak(1).execute(&mut state);
        assert_eq!(state.cursor, Index2::new(1, 0));
        assert_eq!(state.lines, Lines::from("Hello World!\n\n\n123."));

        state.cursor.col = 99;
        state.cursor.row = 4;
        LineBreak(1).execute(&mut state);
        assert_eq!(state.cursor, Index2::new(5, 0));
        assert_eq!(state.lines, Lines::from("Hello World!\n\n\n123.\n"));
    }

    #[test]
    fn test_append_newline() {
        let mut state = test_state();

        AppendNewline(1).execute(&mut state);
        assert_eq!(state.cursor, Index2::new(1, 0));
        assert_eq!(state.lines, Lines::from("Hello World!\n\n\n123."));

        state.cursor = Index2::new(3, 0);
        AppendNewline(1).execute(&mut state);
        assert_eq!(state.cursor, Index2::new(4, 0));
        assert_eq!(state.lines, Lines::from("Hello World!\n\n\n123.\n"));
    }

    #[test]
    fn test_insert_newline() {
        let mut state = test_state();

        InsertNewline(1).execute(&mut state);
        assert_eq!(state.cursor, Index2::new(0, 0));
        assert_eq!(state.lines, Lines::from("\nHello World!\n\n123."));

        state.cursor = Index2::new(2, 1);
        InsertNewline(1).execute(&mut state);
        assert_eq!(state.cursor, Index2::new(2, 0));
        assert_eq!(state.lines, Lines::from("\nHello World!\n\n\n123."));
    }

    #[test]
    fn test_push_line() {
        let mut state = test_state();

        PushLine("456.").execute(&mut state);
        assert_eq!(state.lines, Lines::from("Hello World!\n\n123.\n456."));
    }
}
