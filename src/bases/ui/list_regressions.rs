use super::*;
use crate::extras::review_tests::Vault;
use std::alloc::{GlobalAlloc, Layout as AllocLayout, System};
use std::cell::Cell;
use yaml_rust2::{Yaml, YamlLoader};

fn saved_values(vault: &Vault) -> Yaml {
    let file = std::fs::read_to_string(vault.0.join("A.md")).unwrap();
    let yaml = file.strip_prefix("---\n").unwrap().strip_suffix("\n---\nbody").unwrap();
    YamlLoader::load_from_str(yaml).unwrap()[0]["values"].clone()
}

#[test]
fn deleting_a_comma_item_then_undo_redo_round_trips_the_disk_list() {
    let remaining = Yaml::Array(vec![Yaml::String("Paris".into())]);
    cell_history("cell-history", r#"["Berlin, Germany", Paris]"#, egui::Event::Paste("Paris".into()), remaining);
}

#[test]
fn clearing_list_cell_then_undo_restores_the_sequence() {
    clear_and_restore("clear-cell-history", r#"["Berlin, Germany", Paris]"#);
}

fn clear_and_restore(name: &str, yaml: &str) {
    let delete = egui::Event::Key {
        key: egui::Key::Delete, physical_key: None, pressed: true,
        repeat: false, modifiers: Default::default(),
    };
    cell_history(name, yaml, delete, Yaml::BadValue);
}

#[test]
fn empty_sequence_can_be_deleted_and_restored() {
    clear_and_restore("undo-empty-list", "[]");
}

#[test]
fn undo_restores_each_list_items_original_yaml_type() {
    clear_and_restore("undo-typed-list", r#"[1.0, 1, "~", null, "7", 7, false, "", "a,b"]"#);
}

#[test]
fn undo_restores_bracketed_text_as_a_scalar() {
    clear_and_restore("undo-bracketed-text", "'[draft, final]'");
}

#[test]
fn list_paste_can_deliberately_change_integer_to_real_and_undo_it() {
    let expected = Yaml::Array(vec![Yaml::Real("1.0".into()), Yaml::String("keep".into())]);
    cell_history("paste-explicit-type", "[1, keep]", egui::Event::Paste("1.0, keep".into()), expected);
}

fn cell_history(name: &str, yaml: &str, event: egui::Event, remaining: Yaml) {
    let src = format!("---\nkeep: yes\nvalues: {yaml}\n---\nbody");
    let (vault, mut app) = Vault::open(name, &[("A.md", src.as_bytes())]);
    let ctx = egui::Context::default();
    let base = Base::parse("views:\n  - type: table\n    order: [note.values]");
    let mut state = BaseUi {
        sel: Some((0, (0, 0), (0, 0))),
        ..Default::default()
    };
    let initial = saved_values(&vault);
    let undo = |redo| egui::Event::Key {
        key: egui::Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            command: true,
            shift: redo,
            ..Default::default()
        },
    };
    for (event, expected) in [
        (event, &remaining),
        (undo(false), &initial),
        (undo(true), &remaining),
        (undo(false), &initial),
    ] {
        let ix = app.base_index();
        let result = run(&base, 0, &ix, None, "");
        let mut actions = vec![];
        ctx.run_ui(
            egui::RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ui| {
                table_keys(ui, 0, &result.groups[0], &result.cols, &ix, &mut state, false, &mut actions);
            },
        )
        .textures_delta
        .clear();
        assert!(!actions.is_empty(), "the selected cell must receive the action");
        app.base_outs(actions, None, &mut vec![]);
        assert_eq!(&saved_values(&vault), expected);
        let file = std::fs::read_to_string(vault.0.join("A.md")).unwrap();
        assert!(file.lines().any(|line| line == "keep: yes"), "an unrelated property changed");
    }
}

#[test]
fn editing_one_item_preserves_yaml_types_empty_strings_and_literal_hashes() {
    let (vault, mut app) = Vault::open(
        "typed-cell",
        &[("A.md", b"---\nvalues: [\"true\", \"\", \"#tag\", '7', 7, false, 0.123456789, \"~\", 2026-11-27T12:34:56, old]\n---\nbody")],
    );
    let ix = app.base_index();
    let mut expected = saved_values(&vault);
    *expected.as_mut_vec().unwrap().last_mut().unwrap() = Yaml::String("new".into());
    let (key, value) = &ix.rows[0].props[0];
    let edited = edit_text(value, &ix).replace("old", "new");
    app.base_outs(vec![Out::SetProp("A.md".into(), key.clone(), Some(edited))], None, &mut vec![]);
    assert_eq!(saved_values(&vault), expected);
}

// Count allocations made by the actual cell-save path on this test's thread. Other
// tests and the file watcher cannot contribute to the count. Production uses its usual allocator.
struct CountingAllocator;
thread_local! { static COUNT: Cell<Option<usize>> = const { Cell::new(None) }; }
thread_local! { static HEAP: Cell<Option<(isize, isize)>> = const { Cell::new(None) }; }

fn heap_delta(bytes: isize) {
    let _ = HEAP.try_with(|cell| {
        if let Some((live, peak)) = cell.get() {
            let live = live + bytes;
            cell.set(Some((live, peak.max(live))));
        }
    });
}

pub(crate) fn peak_heap_during<T>(run: impl FnOnce() -> T) -> (T, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) { HEAP.set(None); }
    }
    let _reset = Reset;
    HEAP.set(Some((0, 0)));
    let result = run();
    (result, HEAP.get().unwrap().1 as usize)
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn count_allocation() {
    let _ = COUNT.try_with(|count| count.set(count.get().map(|n| n + 1)));
}

// SAFETY: all allocations and deallocations use System with the original pointer and layout.
// The thread-local counter is a constant-initialized integer and never allocates.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: AllocLayout) -> *mut u8 {
        count_allocation();
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() { heap_delta(layout.size() as isize); }
        ptr
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: AllocLayout, size: usize) -> *mut u8 {
        count_allocation();
        let ptr = unsafe { System.realloc(ptr, layout, size) };
        if !ptr.is_null() { heap_delta(size as isize - layout.size() as isize); }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: AllocLayout) -> *mut u8 {
        count_allocation();
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() { heap_delta(layout.size() as isize); }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: AllocLayout) {
        heap_delta(-(layout.size() as isize));
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[test]
fn ordinary_list_edit_allocations_scale_with_item_count() {
    fn allocations(n: usize) -> usize {
        let items: Vec<_> = (0..n).map(|i| format!("city-{i:03}")).collect();
        let source = format!("---\nvalues: [{}]\n---\nbody", items.join(", "));
        let (vault, mut app) = Vault::open("cell-work", &[("A.md", source.as_bytes())]);
        let ix = app.base_index();
        let (key, value) = &ix.rows[0].props[0];
        let edited = edit_text(value, &ix).replace("city-000", "changed");
        COUNT.set(Some(0));
        app.set_note_prop("A.md", key, Some(edited));
        let calls = COUNT.replace(None).unwrap();
        let saved = saved_values(&vault);
        assert_eq!(saved.as_vec().unwrap().len(), n);
        assert_eq!(saved[0].as_str(), Some("changed"));
        calls
    }
    allocations(2); // warm one-time parser and storage setup
    let (small_n, large_n) = (16, 64);
    let (small, large) = (allocations(small_n), allocations(large_n));
    // Twice linear growth allows parser buffers and hash tables to grow at different boundaries.
    assert!(
        large <= 2 * (large_n / small_n) * small,
        "{small_n} items: {small} allocations; {large_n} items: {large}"
    );
}

#[test]
fn first_item_of_an_empty_list_survives_save_and_rescan() {
    for key in ["values", "tags", "aliases"] {
        let src = format!("---\n{key}: []\nkeep: intact\n---\nbody");
        let (vault, mut app) = Vault::open("first-list-item", &[("A.md", src.as_bytes())]);
        app.set_note_prop("A.md", key, Some("first".into()));
        app.rescan();
        let ix = app.base_index();
        let (_, value) = ix.rows[0].props.iter().find(|(k, _)| k == key).unwrap();
        assert!(matches!(value, Value::List(items) if matches!(items.as_slice(), [Value::Str(s)] if s == "first")));
        let file = std::fs::read_to_string(vault.0.join("A.md")).unwrap();
        let yaml = file.strip_prefix("---\n").unwrap().strip_suffix("\n---\nbody").unwrap();
        let docs = YamlLoader::load_from_str(yaml).unwrap();
        assert_eq!(docs[0][key], Yaml::Array(vec![Yaml::String("first".into())]));
        assert_eq!(docs[0]["keep"].as_str(), Some("intact"));
    }
}

#[test]
fn base_index_preserves_unicode_scalars_alongside_real_dates() {
    let src = "---\nlabel: 日本語日本語\nother: 🦊🦊🦊\nwhen: 2025-01-01T12:34:56\n---\nbody";
    let (_vault, mut app) = Vault::open("unicode-base-index", &[("A.md", src.as_bytes())]);
    let ix = app.base_index();
    let props = &ix.rows[0].props;
    let get = |name| &props.iter().find(|(k, _)| k == name).unwrap().1;
    assert!(matches!(get("label"), Value::Str(s) if s == "日本語日本語"));
    assert!(matches!(get("other"), Value::Str(s) if s == "🦊🦊🦊"));
    assert!(matches!(get("when"), Value::Date(_, true)));
}

#[test]
fn base_list_editor_round_trips_multibyte_strings() {
    let src = "---\nvalues: [\"日本語日本語\", '🦊🦊🦊', old]\n---\nbody";
    let (vault, mut app) = Vault::open("unicode-base-cell", &[("A.md", src.as_bytes())]);
    let mut expected = saved_values(&vault);
    *expected.as_mut_vec().unwrap().last_mut().unwrap() = Yaml::String("new".into());
    let ix = app.base_index();
    let (key, value) = &ix.rows[0].props[0];
    let edited = edit_text(value, &ix).replace("old", "new");
    app.set_note_prop("A.md", key, Some(edited));
    assert_eq!(saved_values(&vault), expected);
}

#[test]
fn multirow_list_paste_visits_at_most_one_vault_of_index_rows() {
    use crate::extras::review_tests::{BASE_INDEX_ROWS, NOTE_VISITS};
    let measure = |total: usize, edited: usize, start: usize, descending: bool| {
        let names: Vec<_> = (0..total).map(|i| format!("N{i:03}.md")).collect();
        let original = b"---\nvalues: [keep, old]\n---\nbody";
        let files: Vec<_> = names.iter().map(|s| (s.as_str(), original.as_slice())).collect();
        let (vault, mut app) = Vault::open("list-paste-work", &files);
        let ix = app.base_index();
        let mut base = Base::parse("views:\n  - type: table\n    order: [note.values]");
        if descending {
            base.views[0].sort = vec![("file.name".into(), true)];
        }
        let result = run(&base, 0, &ix, None, "");
        let mut state = BaseUi { sel: Some((0, (start, 0), (start, 0))), ..Default::default() };
        let mut actions = Vec::new();
        // Build the oracle from the visible selection and clipboard, independently of the
        // commands the table emits. Both typed edits and text edits are valid transports.
        let clipboard: Vec<_> = (0..edited).map(|i| format!("keep, new-{i}")).collect();
        let selected = &result.groups[0].rows[start..start + edited];
        if descending {
            assert_eq!(ix.rows[selected[0].row].path, names[total - 1 - start]);
        }
        let expected: std::collections::HashMap<_, _> = selected.iter().zip(&clipboard).map(|(row, line)| {
            let items = line.split(", ").map(|s| Yaml::String(s.into())).collect();
            (ix.rows[row.row].path.clone(), Yaml::Array(items))
        }).collect();
        assert_eq!(expected.len(), edited);
        let ctx = egui::Context::default();
        let input = egui::RawInput { events: vec![egui::Event::Paste(clipboard.join("\n"))], ..Default::default() };
        BASE_INDEX_ROWS.set(0);
        NOTE_VISITS.set(0);
        ctx.run_ui(input, |ui| table_keys(ui, 0, &result.groups[0], &result.cols, &ix, &mut state, false, &mut actions)).textures_delta.clear();
        app.base_outs(actions, None, &mut vec![]);
        let rows = BASE_INDEX_ROWS.get();
        let candidates = NOTE_VISITS.get();
        for name in names {
            let bytes = std::fs::read(vault.0.join(&name)).unwrap();
            if let Some(values) = expected.get(&name) {
                let text = std::str::from_utf8(&bytes).unwrap();
                let yaml = text.strip_prefix("---\n").unwrap().strip_suffix("\n---\nbody").unwrap();
                assert_eq!(&YamlLoader::load_from_str(yaml).unwrap()[0]["values"], values, "{name}");
            } else {
                assert_eq!(bytes, original);
            }
        }
        (rows, total, candidates, 8 * (total + edited))
    };
    let counts = [measure(16, 4, 0, false), measure(16, 4, 12, false), measure(64, 16, 48, false), measure(64, 32, 0, false), measure(32, 8, 3, true)];
    assert!(counts.iter().all(|(rows, total, candidates, budget)| rows <= total && candidates <= budget), "(index rows, budget, lookup candidates, budget): {counts:?}");
}

#[test]
fn list_paste_can_deliberately_change_real_to_integer_and_undo_it() {
    cell_history("paste-integer-type", "[1.0, keep]", egui::Event::Paste("1, keep".into()),
        Yaml::Array(vec![Yaml::Integer(1), Yaml::String("keep".into())]));
}

#[test]
fn checking_if_a_table_cell_is_editable_has_constant_allocation_cost() {
    fn allocations(n: usize, raw: bool) -> usize {
        let property = if raw {
            (0..n).map(|i| format!("  field{i}: value\n")).collect::<String>()
        } else {
            (0..n).map(|i| format!("  - value-{i}\n")).collect::<String>()
        };
        let text = format!("---\nvalues:\n{property}---\nbody");
        let (_vault, mut app) = Vault::open("cell-eligibility", &[("A.md", text.as_bytes())]);
        let ix = app.base_index();
        COUNT.set(Some(0));
        let editable = cell_key(&ix.rows[0], "note.values", false);
        let calls = COUNT.replace(None).unwrap();
        assert_eq!(editable.as_deref(), (!raw).then_some("values"));
        calls
    }
    let counts = [false, true].map(|raw| (raw, allocations(2, raw), allocations(128, raw)));
    assert!(counts.iter().all(|(_, small, large)| *large <= small + 2),
        "(raw property, allocations at 2 items, allocations at 128 items): {counts:?}");
}

#[test]
fn inline_editor_commits_explicit_type_changes_but_preserves_unedited_values() {
    let (vault, mut app) = Vault::open("inline-type", &[("A.md", b"---\nvalues: [1.0, keep]\n---\nbody")]);
    let ctx = egui::Context::default();
    let mut base = Base::parse("views:\n  - type: table\n    order: [note.values]");
    let mut state = BaseUi { sel: Some((0, (0, 0), (0, 0))), ..Default::default() };
    let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let command = egui::Modifiers { command: true, ctrl: true, mac_cmd: true, ..Default::default() };
    let enter = || key(egui::Key::Enter, Default::default());
    let mut frame = |events, state: &mut BaseUi| {
        let ix = app.base_index();
        let result = run(&base, 0, &ix, None, "");
        let mut actions = vec![];
        let input = egui::RawInput { focused: true, events, ..Default::default() };
        ctx.run_ui(input, |ui| {
            table(ui, &mut base, 0, 0, &result.groups[0], &result, &ix, state, &crate::md::pal(false), false, &mut actions);
        }).textures_delta.clear();
        app.base_outs(actions, None, &mut vec![]);
    };
    let before = saved_values(&vault);
    frame(vec![], &mut state);
    frame(vec![enter()], &mut state);
    frame(vec![], &mut state);
    assert!(state.edit.is_some());
    frame(vec![enter()], &mut state);
    assert!(state.edit.is_none());
    assert_eq!(saved_values(&vault), before, "leaving an untouched editor preserves the real");
    ctx.memory_mut(|m| m.stop_text_input());
    frame(vec![], &mut state);
    frame(vec![enter()], &mut state);
    frame(vec![], &mut state);
    assert!(state.edit.is_some(), "second editor session must be active");
    frame(vec![key(egui::Key::A, command), egui::Event::Text("1, keep".into())], &mut state);
    assert_eq!(state.edit.as_ref().map(|(_, _, text)| text.as_str()), Some("1, keep"));
    frame(vec![enter()], &mut state);
    assert!(state.edit.is_none());
    let typed = Yaml::Array(vec![Yaml::Integer(1), Yaml::String("keep".into())]);
    assert_eq!(saved_values(&vault), typed);
    frame(vec![key(egui::Key::Z, command)], &mut state);
    assert_eq!(saved_values(&vault), before);
    frame(vec![key(egui::Key::Z, egui::Modifiers { shift: true, ..command })], &mut state);
    assert_eq!(saved_values(&vault), typed);
}

#[test]
fn clicking_a_checkbox_cell_records_undo_and_clears_redo() {
    use egui::{Event, PointerButton, pos2};
    let (vault, mut app) = Vault::open("checkbox-history", &[("A.md", b"---\nkeep: 1\ndone: false\n---\nbody")]);
    let ctx = egui::Context::default();
    let mut base = Base::parse("views:\n  - type: table\n    order: [note.done]");
    let mut state = BaseUi::default();
    let pal = crate::md::pal(false);
    // one frame of the real table with these events; what it asks for is done as the app does it
    let mut frame = |state: &mut BaseUi, events: Vec<Event>| -> usize {
        let ix = app.base_index();
        let result = run(&base, 0, &ix, None, "");
        let mut actions = vec![];
        ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            table(ui, &mut base, 0, 0, &result.groups[0], &result, &ix, state, &pal, false, &mut actions);
        })
        .textures_delta
        .clear();
        let n = actions.len();
        app.base_outs(actions, None, &mut vec![]);
        n
    };
    let done = || {
        let file = std::fs::read_to_string(vault.0.join("A.md")).unwrap();
        assert!(file.lines().any(|line| line == "keep: 1"), "an unrelated property changed");
        file.lines().find_map(|line| line.strip_prefix("done: ").map(str::to_string)).unwrap()
    };
    type Frame<'a> = &'a mut dyn FnMut(&mut BaseUi, Vec<Event>) -> usize;
    let click = |frame: Frame, state: &mut BaseUi, at: egui::Pos2| {
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(state, vec![Event::PointerMoved(at)]) + frame(state, vec![button(true)]) + frame(state, vec![button(false)])
    };
    // find the box: the first place down the column where a click sets the property
    let at = (0..40).map(|i| pos2(14.0, 2.0 + 3.0 * i as f32)).find(|at| click(&mut frame, &mut state, *at) > 0 || done() != "false").expect("a click must reach the checkbox");
    assert_eq!(done(), "true");
    assert_eq!((state.undo.len(), state.redo.len()), (1, 0));
    let z = |frame: Frame, state: &mut BaseUi, redo| {
        let key = Event::Key { key: egui::Key::Z, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers { command: true, shift: redo, ..Default::default() } };
        frame(state, vec![Event::PointerGone]);
        frame(state, vec![key])
    };
    assert_eq!(z(&mut frame, &mut state, false), 1, "undo must reach the clicked cell");
    assert_eq!(done(), "false");
    assert_eq!(z(&mut frame, &mut state, true), 1);
    assert_eq!(done(), "true");
    assert_eq!(z(&mut frame, &mut state, false), 1);
    assert_eq!(done(), "false");
    // a new click is a new edit: what was undone can no longer be redone
    assert_eq!(state.redo.len(), 1);
    assert_eq!(click(&mut frame, &mut state, at), 1);
    assert_eq!(done(), "true");
    assert_eq!((state.undo.len(), state.redo.len()), (1, 0));
    assert_eq!(z(&mut frame, &mut state, true), 0);
    assert_eq!(done(), "true");
    assert_eq!(z(&mut frame, &mut state, false), 1);
    assert_eq!(done(), "false");
}
