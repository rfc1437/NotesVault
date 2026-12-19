use super::*;
use crate::extras::review_tests::Vault;
use std::alloc::{GlobalAlloc, Layout as AllocLayout, System};
use std::cell::Cell;
use yaml_rust2::{Yaml, YamlLoader};

fn saved_values(vault: &Vault) -> Yaml {
    let file = std::fs::read_to_string(vault.0.join("A.md")).unwrap();
    let yaml = file
        .strip_prefix("---\n")
        .unwrap()
        .strip_suffix("\n---\nbody")
        .unwrap();
    YamlLoader::load_from_str(yaml).unwrap()[0]["values"].clone()
}

#[test]
fn deleting_a_comma_item_then_undo_redo_round_trips_the_disk_list() {
    let remaining = Yaml::Array(vec![Yaml::String("Paris".into())]);
    cell_history(
        "cell-history",
        r#"["Berlin, Germany", Paris]"#,
        egui::Event::Paste("Paris".into()),
        remaining,
    );
}

#[test]
fn clearing_list_cell_then_undo_restores_the_sequence() {
    clear_and_restore("clear-cell-history", r#"["Berlin, Germany", Paris]"#);
}

fn clear_and_restore(name: &str, yaml: &str) {
    let delete = egui::Event::Key {
        key: egui::Key::Delete,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    cell_history(name, yaml, delete, Yaml::BadValue);
}

#[test]
fn empty_sequence_can_be_deleted_and_restored() {
    clear_and_restore("undo-empty-list", "[]");
}

#[test]
fn undo_restores_each_list_items_original_yaml_type() {
    clear_and_restore(
        "undo-typed-list",
        r#"[1.0, 1, "~", null, "7", 7, false, "", "a,b"]"#,
    );
}

#[test]
fn undo_restores_bracketed_text_as_a_scalar() {
    clear_and_restore("undo-bracketed-text", "'[draft, final]'");
}

#[test]
fn list_paste_can_deliberately_change_integer_to_real_and_undo_it() {
    let expected = Yaml::Array(vec![Yaml::Real("1.0".into()), Yaml::String("keep".into())]);
    cell_history(
        "paste-explicit-type",
        "[1, keep]",
        egui::Event::Paste("1.0, keep".into()),
        expected,
    );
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
        let ix = app.core.vault.base_index();
        let result = run(&base, 0, &ix, None, "");
        let mut actions = vec![];
        ctx.run_ui(
            egui::RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ui| {
                table_keys(
                    ui,
                    0,
                    &result.groups[0],
                    &result.cols,
                    &ix,
                    &mut state,
                    false,
                    &mut actions,
                );
            },
        )
        .textures_delta
        .clear();
        assert!(
            !actions.is_empty(),
            "the selected cell must receive the action"
        );
        app.base_outs(actions, None, &mut vec![]);
        assert_eq!(&saved_values(&vault), expected);
        let file = std::fs::read_to_string(vault.0.join("A.md")).unwrap();
        assert!(
            file.lines().any(|line| line == "keep: yes"),
            "an unrelated property changed"
        );
    }
}

#[test]
fn editing_one_item_preserves_yaml_types_empty_strings_and_literal_hashes() {
    let (vault, mut app) = Vault::open(
        "typed-cell",
        &[("A.md", b"---\nvalues: [\"true\", \"\", \"#tag\", '7', 7, false, 0.123456789, \"~\", 2026-11-27T12:34:56, old]\n---\nbody")],
    );
    let ix = app.core.vault.base_index();
    let mut expected = saved_values(&vault);
    *expected.as_mut_vec().unwrap().last_mut().unwrap() = Yaml::String("new".into());
    let (key, value) = &ix.rows[0].props[0];
    let edited = edit_text(value, &ix).replace("old", "new");
    app.base_outs(
        vec![Out::SetProp("A.md".into(), key.clone(), Some(edited))],
        None,
        &mut vec![],
    );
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
        fn drop(&mut self) {
            HEAP.set(None);
        }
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
        if !ptr.is_null() {
            heap_delta(layout.size() as isize);
        }
        ptr
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: AllocLayout, size: usize) -> *mut u8 {
        count_allocation();
        let ptr = unsafe { System.realloc(ptr, layout, size) };
        if !ptr.is_null() {
            heap_delta(size as isize - layout.size() as isize);
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: AllocLayout) -> *mut u8 {
        count_allocation();
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            heap_delta(layout.size() as isize);
        }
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
        let ix = app.core.vault.base_index();
        let (key, value) = &ix.rows[0].props[0];
        let edited = edit_text(value, &ix).replace("city-000", "changed");
        COUNT.set(Some(0));
        app.set_note_prop("A.md".as_ref(), key, Some(edited));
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
        app.set_note_prop("A.md".as_ref(), key, Some("first".into()));
        app.rescan();
        let ix = app.core.vault.base_index();
        let (_, value) = ix.rows[0].props.iter().find(|(k, _)| k == key).unwrap();
        assert!(
            matches!(value, Value::List(items) if matches!(items.as_slice(), [Value::Str(s)] if s == "first"))
        );
        let file = std::fs::read_to_string(vault.0.join("A.md")).unwrap();
        let yaml = file
            .strip_prefix("---\n")
            .unwrap()
            .strip_suffix("\n---\nbody")
            .unwrap();
        let docs = YamlLoader::load_from_str(yaml).unwrap();
        assert_eq!(
            docs[0][key],
            Yaml::Array(vec![Yaml::String("first".into())])
        );
        assert_eq!(docs[0]["keep"].as_str(), Some("intact"));
    }
}

#[test]
fn base_index_preserves_unicode_scalars_alongside_real_dates() {
    let src = "---\nlabel: 日本語日本語\nother: 🦊🦊🦊\nwhen: 2025-01-01T12:34:56\n---\nbody";
    let (_vault, app) = Vault::open("unicode-base-index", &[("A.md", src.as_bytes())]);
    let ix = app.core.vault.base_index();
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
    let ix = app.core.vault.base_index();
    let (key, value) = &ix.rows[0].props[0];
    let edited = edit_text(value, &ix).replace("old", "new");
    app.set_note_prop("A.md".as_ref(), key, Some(edited));
    assert_eq!(saved_values(&vault), expected);
}

#[test]
fn multirow_list_paste_visits_at_most_one_vault_of_index_rows() {
    use crate::extras::review_tests::{BASE_INDEX_ROWS, NOTE_VISITS};
    let measure = |total: usize, edited: usize, start: usize, descending: bool| {
        let names: Vec<_> = (0..total).map(|i| format!("N{i:03}.md")).collect();
        let original = b"---\nvalues: [keep, old]\n---\nbody";
        let files: Vec<_> = names
            .iter()
            .map(|s| (s.as_str(), original.as_slice()))
            .collect();
        let (vault, mut app) = Vault::open("list-paste-work", &files);
        let ix = app.core.vault.base_index();
        let mut base = Base::parse("views:\n  - type: table\n    order: [note.values]");
        if descending {
            base.views[0].sort = vec![("file.name".into(), true)];
        }
        let result = run(&base, 0, &ix, None, "");
        let mut state = BaseUi {
            sel: Some((0, (start, 0), (start, 0))),
            ..Default::default()
        };
        let mut actions = Vec::new();
        // Build the oracle from the visible selection and clipboard, independently of the
        // commands the table emits. Both typed edits and text edits are valid transports.
        let clipboard: Vec<_> = (0..edited).map(|i| format!("keep, new-{i}")).collect();
        let selected = &result.groups[0].rows[start..start + edited];
        if descending {
            assert_eq!(ix.rows[selected[0].row].path, names[total - 1 - start]);
        }
        let expected: std::collections::HashMap<_, _> = selected
            .iter()
            .zip(&clipboard)
            .map(|(row, line)| {
                let items = line.split(", ").map(|s| Yaml::String(s.into())).collect();
                (ix.rows[row.row].path.clone(), Yaml::Array(items))
            })
            .collect();
        assert_eq!(expected.len(), edited);
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events: vec![egui::Event::Paste(clipboard.join("\n"))],
            ..Default::default()
        };
        BASE_INDEX_ROWS.set(0);
        NOTE_VISITS.set(0);
        ctx.run_ui(input, |ui| {
            table_keys(
                ui,
                0,
                &result.groups[0],
                &result.cols,
                &ix,
                &mut state,
                false,
                &mut actions,
            )
        })
        .textures_delta
        .clear();
        app.base_outs(actions, None, &mut vec![]);
        let rows = BASE_INDEX_ROWS.get();
        let candidates = NOTE_VISITS.get();
        for name in names {
            let bytes = std::fs::read(vault.0.join(&name)).unwrap();
            if let Some(values) = expected.get(&name) {
                let text = std::str::from_utf8(&bytes).unwrap();
                let yaml = text
                    .strip_prefix("---\n")
                    .unwrap()
                    .strip_suffix("\n---\nbody")
                    .unwrap();
                assert_eq!(
                    &YamlLoader::load_from_str(yaml).unwrap()[0]["values"],
                    values,
                    "{name}"
                );
            } else {
                assert_eq!(bytes, original);
            }
        }
        (rows, total, candidates, 8 * (total + edited))
    };
    let counts = [
        measure(16, 4, 0, false),
        measure(16, 4, 12, false),
        measure(64, 16, 48, false),
        measure(64, 32, 0, false),
        measure(32, 8, 3, true),
    ];
    assert!(
        counts
            .iter()
            .all(|(rows, total, candidates, budget)| rows <= total && candidates <= budget),
        "(index rows, budget, lookup candidates, budget): {counts:?}"
    );
}

#[test]
fn list_paste_can_deliberately_change_real_to_integer_and_undo_it() {
    cell_history(
        "paste-integer-type",
        "[1.0, keep]",
        egui::Event::Paste("1, keep".into()),
        Yaml::Array(vec![Yaml::Integer(1), Yaml::String("keep".into())]),
    );
}

#[test]
fn checking_if_a_table_cell_is_editable_has_constant_allocation_cost() {
    fn allocations(n: usize, raw: bool) -> usize {
        let property = if raw {
            (0..n)
                .map(|i| format!("  field{i}: value\n"))
                .collect::<String>()
        } else {
            (0..n)
                .map(|i| format!("  - value-{i}\n"))
                .collect::<String>()
        };
        let text = format!("---\nvalues:\n{property}---\nbody");
        let (_vault, app) = Vault::open("cell-eligibility", &[("A.md", text.as_bytes())]);
        let ix = app.core.vault.base_index();
        COUNT.set(Some(0));
        let editable = cell_key(&ix.rows[0], "note.values", false);
        let calls = COUNT.replace(None).unwrap();
        assert_eq!(editable.as_deref(), (!raw).then_some("values"));
        calls
    }
    let counts = [false, true].map(|raw| (raw, allocations(2, raw), allocations(128, raw)));
    assert!(
        counts.iter().all(|(_, small, large)| *large <= small + 2),
        "(raw property, allocations at 2 items, allocations at 128 items): {counts:?}"
    );
}

#[test]
fn inline_editor_commits_explicit_type_changes_but_preserves_unedited_values() {
    let (vault, mut app) = Vault::open(
        "inline-type",
        &[("A.md", b"---\nvalues: [1.0, keep]\n---\nbody")],
    );
    let ctx = egui::Context::default();
    let mut base = Base::parse("views:\n  - type: table\n    order: [note.values]");
    let mut state = BaseUi {
        sel: Some((0, (0, 0), (0, 0))),
        ..Default::default()
    };
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let command = egui::Modifiers {
        command: true,
        ctrl: true,
        mac_cmd: true,
        ..Default::default()
    };
    let enter = || key(egui::Key::Enter, Default::default());
    let mut frame = |events, state: &mut BaseUi| {
        let ix = app.core.vault.base_index();
        let result = run(&base, 0, &ix, None, "");
        let mut actions = vec![];
        let input = egui::RawInput {
            focused: true,
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            table(
                ui,
                &mut base,
                (0, 0, &result.groups[0]),
                &result,
                &ix,
                state,
                &mut Default::default(),
                &crate::md::pal(false),
                false,
                &mut actions,
            );
        })
        .textures_delta
        .clear();
        app.base_outs(actions, None, &mut vec![]);
    };
    let before = saved_values(&vault);
    frame(vec![], &mut state);
    frame(vec![enter()], &mut state);
    frame(vec![], &mut state);
    assert!(state.edit.is_some());
    frame(vec![enter()], &mut state);
    assert!(state.edit.is_none());
    assert_eq!(
        saved_values(&vault),
        before,
        "leaving an untouched editor preserves the real"
    );
    ctx.memory_mut(|m| m.stop_text_input());
    frame(vec![], &mut state);
    frame(vec![enter()], &mut state);
    frame(vec![], &mut state);
    assert!(state.edit.is_some(), "second editor session must be active");
    frame(
        vec![
            key(egui::Key::A, command),
            egui::Event::Text("1, keep".into()),
        ],
        &mut state,
    );
    assert_eq!(
        state.edit.as_ref().map(|(_, _, text)| text.as_str()),
        Some("1, keep")
    );
    frame(vec![enter()], &mut state);
    assert!(state.edit.is_none());
    let typed = Yaml::Array(vec![Yaml::Integer(1), Yaml::String("keep".into())]);
    assert_eq!(saved_values(&vault), typed);
    frame(vec![key(egui::Key::Z, command)], &mut state);
    assert_eq!(saved_values(&vault), before);
    frame(
        vec![key(
            egui::Key::Z,
            egui::Modifiers {
                shift: true,
                ..command
            },
        )],
        &mut state,
    );
    assert_eq!(saved_values(&vault), typed);
}

#[test]
fn clicking_a_checkbox_cell_records_undo_and_clears_redo() {
    use egui::{Event, PointerButton, pos2};
    let (vault, mut app) = Vault::open(
        "checkbox-history",
        &[("A.md", b"---\nkeep: 1\ndone: false\n---\nbody")],
    );
    let ctx = egui::Context::default();
    let mut base = Base::parse("views:\n  - type: table\n    order: [note.done]");
    let mut state = BaseUi::default();
    let pal = crate::md::pal(false);
    // one frame of the real table with these events; what it asks for is done as the app does it
    let mut frame = |state: &mut BaseUi, events: Vec<Event>| -> usize {
        let ix = app.core.vault.base_index();
        let result = run(&base, 0, &ix, None, "");
        let mut actions = vec![];
        ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                table(
                    ui,
                    &mut base,
                    (0, 0, &result.groups[0]),
                    &result,
                    &ix,
                    state,
                    &mut Default::default(),
                    &pal,
                    false,
                    &mut actions,
                );
            },
        )
        .textures_delta
        .clear();
        let n = actions.len();
        app.base_outs(actions, None, &mut vec![]);
        n
    };
    let done = || {
        let file = std::fs::read_to_string(vault.0.join("A.md")).unwrap();
        assert!(
            file.lines().any(|line| line == "keep: 1"),
            "an unrelated property changed"
        );
        file.lines()
            .find_map(|line| line.strip_prefix("done: ").map(str::to_string))
            .unwrap()
    };
    type Frame<'a> = &'a mut dyn FnMut(&mut BaseUi, Vec<Event>) -> usize;
    let click = |frame: Frame, state: &mut BaseUi, at: egui::Pos2| {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(state, vec![Event::PointerMoved(at)])
            + frame(state, vec![button(true)])
            + frame(state, vec![button(false)])
    };
    // find the box: the first place down the column where a click sets the property
    let at = (0..40)
        .map(|i| pos2(14.0, 2.0 + 3.0 * i as f32))
        .find(|at| click(&mut frame, &mut state, *at) > 0 || done() != "false")
        .expect("a click must reach the checkbox");
    assert_eq!(done(), "true");
    assert_eq!((state.undo.len(), state.redo.len()), (1, 0));
    let z = |frame: Frame, state: &mut BaseUi, redo| {
        let key = Event::Key {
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
        frame(state, vec![Event::PointerGone]);
        frame(state, vec![key])
    };
    assert_eq!(
        z(&mut frame, &mut state, false),
        1,
        "undo must reach the clicked cell"
    );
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

// ---- the flows of the latest audit (1, 4, 7, 8, 10): the whole base view, frame by frame ----

fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}
const COMMAND: egui::Modifiers = egui::Modifiers {
    alt: false,
    ctrl: true,
    shift: false,
    mac_cmd: true,
    command: true,
};

/// One frame of the base as the app draws it (`show`), with these events; what it asks for is
/// carried out as the app does. Returns how many actions there were and what was copied.
fn base_frame(
    app: &mut crate::App,
    ctx: &egui::Context,
    base: &mut Base,
    state: &mut BaseUi,
    events: Vec<egui::Event>,
) -> (usize, Option<String>) {
    let ix = app.core.vault.base_index();
    let mut actions = vec![];
    let mut output = ctx.run_ui(
        egui::RawInput {
            focused: true,
            events,
            ..Default::default()
        },
        |ui| {
            actions = show(
                ui,
                base,
                state,
                Some(&ix),
                None,
                "",
                &crate::md::pal(false),
                false,
                true,
                &mut Default::default(),
            );
        },
    );
    output.textures_delta.clear();
    let copied = output.platform_output.commands.into_iter().find_map(|c| {
        if let egui::OutputCommand::CopyText(t) = c {
            Some(t)
        } else {
            None
        }
    });
    let n = actions.len();
    app.base_outs(actions, None, &mut vec![]);
    (n, copied)
}

/// The value of a property line `key: value` of a note on disk.
fn on_disk(vault: &Vault, note: &str, key: &str) -> Option<String> {
    let file = std::fs::read_to_string(vault.0.join(note)).unwrap();
    file.lines()
        .find_map(|line| line.strip_prefix(&format!("{key}: ")).map(str::to_string))
}

#[test]
fn an_open_cell_editor_stays_with_its_note_when_rows_and_columns_shift() {
    let (vault, mut app) = Vault::open(
        "edit-insert",
        &[
            ("B.md", b"---\nstatus: b\n---\nbody"),
            ("C.md", b"---\nstatus: c\n---\nbody"),
        ],
    );
    let ctx = egui::Context::default();
    let mut base = Base::parse("views:\n  - type: table\n    order: [note.status]");
    let at = app
        .core
        .vault
        .base_index()
        .rel_index("C.md".as_ref())
        .unwrap();
    let mut state = BaseUi {
        sel: Some((0, (at, 0), (at, 0))),
        ..Default::default()
    };
    let enter = || key(egui::Key::Enter, Default::default());
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![enter()]);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    assert_eq!(
        state.edit,
        Some(("C.md".into(), "status".into(), "c".into()))
    );
    // while the editor is open: a note is added before it (a sync, another program), and a
    // column is put before the edited one
    std::fs::write(vault.0.join("A.md"), "---\nstatus: a\n---\nbody").unwrap();
    app.rescan();
    let moved = app
        .core
        .vault
        .base_index()
        .rel_index("C.md".as_ref())
        .unwrap();
    assert_ne!(moved, at, "the new note must shift the edited row");
    base = Base::parse("views:\n  - type: table\n    order: [file.name, note.status]");
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    assert_eq!(
        state.edit,
        Some(("C.md".into(), "status".into(), "c".into())),
        "the editor stays open on its note"
    );
    base_frame(
        &mut app,
        &ctx,
        &mut base,
        &mut state,
        vec![key(egui::Key::A, COMMAND), egui::Event::Text("done".into())],
    );
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![enter()]);
    assert_eq!(state.edit, None);
    let status = ["A.md", "B.md", "C.md"].map(|n| on_disk(&vault, n, "status").unwrap());
    assert_eq!(
        status,
        ["a", "b", "done"],
        "only the edited note takes the text"
    );
    assert_eq!(
        state.sel,
        Some((0, (moved, 1), (moved, 1))),
        "the selection moved with its cell"
    );
}

#[test]
fn text_typed_into_a_cell_that_left_the_view_is_kept_as_a_draft_to_copy_or_dismiss() {
    use egui::{Event, PointerButton, pos2};
    let (vault, mut app) = Vault::open(
        "edit-gone",
        &[
            ("A.md", b"---\nstatus: a\n---\nbody"),
            ("B.md", b"---\nstatus: b\n---\nbody"),
        ],
    );
    let ctx = egui::Context::default();
    let mut base = Base::parse("views:\n  - type: table\n    order: [note.status]");
    let mut state = BaseUi {
        sel: Some((0, (0, 0), (0, 0))),
        ..Default::default()
    };
    let enter = || key(egui::Key::Enter, Default::default());
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![enter()]);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    assert_eq!(state.edit.as_ref().and_then(|e| e.0.to_str()), Some("A.md"));
    base_frame(
        &mut app,
        &ctx,
        &mut base,
        &mut state,
        vec![key(egui::Key::A, COMMAND), Event::Text("typed".into())],
    );
    // the note goes (a sync, another program) before the text is committed
    std::fs::remove_file(vault.0.join("A.md")).unwrap();
    app.rescan();
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![enter()]);
    assert_eq!(state.edit, None);
    assert_eq!(
        state.draft,
        Some(("A.md".into(), "status".into(), "typed".into())),
        "what was typed is kept"
    );
    assert_eq!(
        on_disk(&vault, "B.md", "status").as_deref(),
        Some("b"),
        "the note that took the row is untouched"
    );
    // the notice above the table: its buttons are found with the mouse, Copy before Dismiss
    let mut click = |state: &mut BaseUi, at: egui::Pos2| {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        [
            Event::PointerMoved(at),
            button(true),
            button(false),
            Event::PointerGone,
        ]
        .into_iter()
        .find_map(|e| base_frame(&mut app, &ctx, &mut base, state, vec![e]).1)
    };
    let mut copied = None;
    'scan: for y in (50..160).step_by(5) {
        for x in (14..200).step_by(10) {
            copied = copied.or(click(&mut state, pos2(x as f32, y as f32)));
            if state.draft.is_none() {
                break 'scan;
            }
        }
    }
    assert_eq!(copied.as_deref(), Some("typed"), "Copy hands out the draft");
    assert_eq!(state.draft, None, "Dismiss removes the notice");
    assert_eq!(on_disk(&vault, "B.md", "status").as_deref(), Some("b"));
    // an editor that was opened and left as it was leaves no draft behind
    (state.sel, state.sel_ids) = (Some((0, (0, 0), (0, 0))), None);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![enter()]);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    assert_eq!(state.edit.as_ref().and_then(|e| e.0.to_str()), Some("B.md"));
    std::fs::remove_file(vault.0.join("B.md")).unwrap();
    app.rescan();
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    assert_eq!((state.edit.clone(), state.draft.clone()), (None, None));
}

/// Two bases are on screen, the one drawn first is not the active one: in panes side by
/// side, and as stacked tabs of one pane. Undo belongs to the active base alone, also when
/// that one shows no row and the other has nothing to undo.
#[test]
fn undo_goes_to_the_base_of_the_active_pane_or_stacked_tab() {
    use crate::props::Val;
    for stacked in [false, true] {
        let table = b"filters:\n  and:\n    - done == false\nviews:\n  - type: table\n    order: [note.done]";
        let (vault, mut app) = Vault::open(
            "pane-undo",
            &[
                ("A.md", b"---\ndone: true\nother: new\n---\nbody"),
                ("One.base", table),
                ("Two.base", table),
            ],
        );
        let ctx = egui::Context::default();
        app.open("One.base".into(), false);
        if stacked {
            app.open("Two.base".into(), true);
            app.stacked = true;
            assert_eq!(
                (app.panes.len(), app.core.ws.tabs.len(), app.core.ws.active),
                (1, 2, 1)
            );
        } else {
            app.split(false);
            app.open("Two.base".into(), false);
            assert_eq!((app.panes.len(), app.focus), (2, 1));
        }
        let (one, two) = (
            std::path::Path::new("One.base"),
            std::path::Path::new("Two.base"),
        );
        // the task was checked in Two and left its filter: Two shows no row now
        app.bases.get_mut(two).unwrap().1.undo.push(vec![(
            "A.md".into(),
            "done".into(),
            Some(Val::Text("false".into(), false)),
            Some("true".into()),
        )]);
        let z = |app: &mut crate::App| {
            let events = vec![key(egui::Key::Z, COMMAND)];
            ctx.run_ui(
                egui::RawInput {
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ui| app.panes_ui(ui, &mut vec![], &crate::md::pal(false)),
            )
            .textures_delta
            .clear();
        };
        let history =
            |app: &crate::App, rel| (app.bases[rel].1.undo.len(), app.bases[rel].1.redo.len());
        // One is drawn first and has nothing to undo: the key is not lost to it
        z(&mut app);
        assert_eq!(
            on_disk(&vault, "A.md", "done").as_deref(),
            Some("false"),
            "stacked {stacked}: the active base undoes"
        );
        assert_eq!((history(&app, one), history(&app, two)), ((0, 0), (0, 1)));
        // both have something to undo: only the active one does
        app.bases.get_mut(one).unwrap().1.undo.push(vec![(
            "A.md".into(),
            "other".into(),
            Some(Val::Text("old".into(), false)),
            Some("new".into()),
        )]);
        app.bases.get_mut(two).unwrap().1.undo.push(vec![(
            "A.md".into(),
            "done".into(),
            Some(Val::Text("true".into(), false)),
            Some("false".into()),
        )]);
        z(&mut app);
        assert_eq!(
            [
                on_disk(&vault, "A.md", "done"),
                on_disk(&vault, "A.md", "other")
            ],
            [Some("true".into()), Some("new".into())]
        );
        assert_eq!((history(&app, one), history(&app, two)), ((1, 0), (0, 2)));
        // the other base becomes the active one: now the key is its own
        if stacked {
            app.core.ws.active = 0
        } else {
            app.focus_pane(0)
        }
        z(&mut app);
        assert_eq!(
            [
                on_disk(&vault, "A.md", "done"),
                on_disk(&vault, "A.md", "other")
            ],
            [Some("true".into()), Some("old".into())]
        );
        assert_eq!((history(&app, one), history(&app, two)), ((0, 1), (0, 2)));
    }
}

#[test]
fn the_selection_follows_its_cells_when_the_table_shrinks() {
    let note = |v: &str| format!("---\nstatus: {v}\n---\nbody").into_bytes();
    let (a, b, c) = (note("a"), note("b"), note("c"));
    let (vault, mut app) = Vault::open("sel-shrink", &[("A.md", &a), ("B.md", &b), ("C.md", &c)]);
    let ctx = egui::Context::default();
    let mut base = Base::parse("views:\n  - type: table\n    order: [note.status, file.name]");
    let copy = || vec![egui::Event::Copy];
    let delete = || vec![key(egui::Key::Delete, Default::default())];
    // B is selected; the row above it goes: copy and delete still mean B
    let mut state = BaseUi {
        sel: Some((0, (1, 0), (1, 0))),
        ..Default::default()
    };
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    std::fs::remove_file(vault.0.join("A.md")).unwrap();
    app.rescan();
    assert_eq!(
        base_frame(&mut app, &ctx, &mut base, &mut state, copy())
            .1
            .as_deref(),
        Some("b")
    );
    assert_eq!(
        base_frame(&mut app, &ctx, &mut base, &mut state, delete()).0,
        1
    );
    assert_eq!(
        [
            on_disk(&vault, "B.md", "status"),
            on_disk(&vault, "C.md", "status")
        ],
        [None, Some("c".into())]
    );
    // both rows and columns are selected; the last row goes: nothing is selected any more,
    // and no key reaches a row that is not there
    (state.sel, state.sel_ids) = (Some((0, (0, 0), (1, 1))), None);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    std::fs::remove_file(vault.0.join("C.md")).unwrap();
    app.rescan();
    let mut keys = copy();
    keys.extend([
        key(egui::Key::Enter, Default::default()),
        key(egui::Key::Delete, Default::default()),
    ]);
    assert_eq!(
        base_frame(&mut app, &ctx, &mut base, &mut state, keys),
        (0, None)
    );
    assert_eq!(state.sel, None);
    // a cell of the second column is selected; the column goes
    (state.sel, state.sel_ids) = (Some((0, (0, 1), (0, 1))), None);
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    base = Base::parse("views:\n  - type: table\n    order: [note.status]");
    let mut keys = copy();
    keys.push(key(egui::Key::Enter, Default::default()));
    assert_eq!(
        base_frame(&mut app, &ctx, &mut base, &mut state, keys),
        (0, None)
    );
    assert_eq!((state.sel, state.edit.is_some()), (None, false));
}

#[test]
fn undo_reaches_a_checked_task_that_left_the_filter_or_its_group() {
    use egui::{Event, PointerButton, pos2};
    let views = [
        "filters:\n  and:\n    - done == false\nviews:\n  - type: table\n    order: [note.done]",
        "views:\n  - type: table\n    groupBy: note.done\n    order: [note.done]",
    ];
    for (i, yaml) in views.into_iter().enumerate() {
        let (vault, mut app) = Vault::open(
            "task-undo",
            &[("A.md", b"---\nkeep: 1\ndone: false\n---\nbody")],
        );
        let ctx = egui::Context::default();
        let mut base = Base::parse(yaml);
        let mut state = BaseUi::default();
        let done = || on_disk(&vault, "A.md", "done").unwrap();
        let mut click = |state: &mut BaseUi, at: egui::Pos2| {
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for e in [
                Event::PointerMoved(at),
                button(true),
                button(false),
                Event::PointerGone,
            ] {
                base_frame(&mut app, &ctx, &mut base, state, vec![e]);
            }
        };
        // the last task that matches is checked with the mouse: the first box down the column
        assert!(
            (0..80).any(|n| {
                state.collapsed.clear(); // a click on the way down may have closed the group
                click(&mut state, pos2(14.0, 44.0 + 3.0 * n as f32));
                done() == "true"
            }),
            "a click must reach the checkbox"
        );
        let shown = run(&base, 0, &app.core.vault.base_index(), None, "");
        if i == 0 {
            assert_eq!(shown.total, 0, "the checked task left the filter");
        } else {
            assert_eq!(
                shown.groups[0].label, "true",
                "the checked task left its group"
            );
        }
        let z = |redo| {
            vec![key(
                egui::Key::Z,
                egui::Modifiers {
                    shift: redo,
                    ..COMMAND
                },
            )]
        };
        for (redo, want) in [(false, "false"), (true, "true"), (false, "false")] {
            assert_eq!(
                base_frame(&mut app, &ctx, &mut base, &mut state, z(redo)).0,
                1,
                "view {i}: redo {redo}"
            );
            assert_eq!(done(), want);
        }
        // no cell needs to be selected for it
        (state.sel, state.sel_ids) = (None, None);
        assert_eq!(
            base_frame(&mut app, &ctx, &mut base, &mut state, z(true)).0,
            1
        );
        assert_eq!(done(), "true");
        // a text field that has the focus keeps the keys: here the search field
        state.search = Some(String::new());
        base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
        base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
        assert_eq!(
            base_frame(&mut app, &ctx, &mut base, &mut state, z(false)).0,
            0
        );
        assert_eq!(done(), "true");
        assert_eq!(on_disk(&vault, "A.md", "keep").as_deref(), Some("1"));
    }
}

#[test]
fn editing_a_quoted_scalar_in_a_base_keeps_it_a_text() {
    let src = b"---\nflag: \"true\"\nnum: '7'\nplain: x\n---\nbody";
    let (vault, mut app) = Vault::open("quoted-scalar", &[("A.md", src)]);
    let ctx = egui::Context::default();
    let mut base =
        Base::parse("views:\n  - type: table\n    order: [note.flag, note.num, note.plain]");
    let mut state = BaseUi {
        sel: Some((0, (0, 0), (0, 0))),
        ..Default::default()
    };
    let saved = |name: &str| {
        let file = std::fs::read_to_string(vault.0.join("A.md")).unwrap();
        let yaml = file
            .strip_prefix("---\n")
            .unwrap()
            .strip_suffix("\n---\nbody")
            .unwrap();
        YamlLoader::load_from_str(yaml).unwrap()[0][name].clone()
    };
    let plain = |k| key(k, Default::default());
    // "true" is a text, so its cell has an editor and no checkbox: false is typed into it
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    base_frame(
        &mut app,
        &ctx,
        &mut base,
        &mut state,
        vec![plain(egui::Key::Enter)],
    );
    base_frame(&mut app, &ctx, &mut base, &mut state, vec![]);
    assert_eq!(state.edit.as_ref().map(|e| e.2.as_str()), Some("true"));
    base_frame(
        &mut app,
        &ctx,
        &mut base,
        &mut state,
        vec![
            key(egui::Key::A, COMMAND),
            egui::Event::Text("false".into()),
        ],
    );
    base_frame(
        &mut app,
        &ctx,
        &mut base,
        &mut state,
        vec![plain(egui::Key::Enter)],
    );
    assert_eq!(saved("flag"), Yaml::String("false".into()));
    let z = |redo| {
        vec![key(
            egui::Key::Z,
            egui::Modifiers {
                shift: redo,
                ..COMMAND
            },
        )]
    };
    base_frame(&mut app, &ctx, &mut base, &mut state, z(false));
    assert_eq!(saved("flag"), Yaml::String("true".into()));
    base_frame(&mut app, &ctx, &mut base, &mut state, z(true));
    assert_eq!(saved("flag"), Yaml::String("false".into()));
    // pasted over the quoted number and the plain text next to it
    base_frame(
        &mut app,
        &ctx,
        &mut base,
        &mut state,
        vec![plain(egui::Key::ArrowRight)],
    );
    base_frame(
        &mut app,
        &ctx,
        &mut base,
        &mut state,
        vec![egui::Event::Paste("8\t9".into())],
    );
    assert_eq!(saved("num"), Yaml::String("8".into()));
    assert_eq!(
        saved("plain"),
        Yaml::Integer(9),
        "a value without quotes is read as what is typed, as before"
    );
}

#[test]
fn file_size_and_time_in_the_index_follow_an_autosave_that_came_after_it() {
    use std::time::{Duration, SystemTime};
    let (vault, mut app) = Vault::open("row-after-save", &[("A.md", b"short")]);
    let file = vault.0.join("A.md");
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(3 * 86400))
        .unwrap();
    // (as a report of the watcher has it read: the vault knows the file's time from then on)
    app.rescan();
    let rel = std::path::Path::new("A.md");
    assert!(
        app.core.vault.base_index().rows[0].mtime.unwrap()
            < notes_core::bases::to_datetime(Ok(SystemTime::now() - Duration::from_secs(86400)))
                .unwrap(),
        "the backdated time"
    );
    let old = app.core.vault.base_index().rows[0].mtime.unwrap();
    // typed in the editor; a base is drawn before the autosave has written it
    app.set_text(rel, "a much longer text".into());
    let before = app.core.vault.base_index();
    assert_eq!(
        (before.rows[0].size, before.rows[0].mtime),
        (5.0, Some(old)),
        "the file is not written yet"
    );
    drop(before);
    app.flush();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "a much longer text"
    );
    let after = app.core.vault.base_index();
    assert_eq!(after.rows[0].size, 18.0);
    assert!(after.rows[0].mtime.unwrap() > old);
}

// ---- a note is its file: names that show alike, renames, moves and the trash ----

const TABLE: &[u8] = b"views:\n  - type: table\n    order: [note.status, file.name]";
const SHIFT_COMMAND: egui::Modifiers = egui::Modifiers {
    shift: true,
    ..COMMAND
};

fn status(v: &str) -> Vec<u8> {
    format!("---\nstatus: {v}\n---\nbody of {v}").into_bytes()
}

/// One frame of the whole app with `T.base` open and these events; what the base asks for
/// is carried out. Returns the files the frame asked to open.
fn app_frame(app: &mut crate::App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<PathBuf> {
    let mut acts = vec![];
    ctx.run_ui(
        egui::RawInput {
            focused: true,
            events,
            ..Default::default()
        },
        |ui| app.panes_ui(ui, &mut acts, &crate::md::pal(false)),
    )
    .textures_delta
    .clear();
    acts.into_iter()
        .filter_map(|a| {
            if let crate::Act::Open(p, _) = a {
                Some(p)
            } else {
                None
            }
        })
        .collect()
}

fn ui_of(app: &mut crate::App) -> &mut BaseUi {
    &mut app.bases.get_mut(Path::new("T.base")).unwrap().1
}

/// Select cells of the notes `from` to `to` (no filter, no sort: the notes stand as in the index).
fn pick(app: &mut crate::App, from: &Path, to: &Path, col: usize) {
    let ix = app.core.vault.base_index();
    let at = |rel| ix.rel_index(rel).unwrap();
    let st = ui_of(app);
    (st.sel, st.sel_ids) = (Some((0, (at(from), col), (at(to), col))), None);
}

/// Leave the open cell editor without a change; the keys are the table's again.
fn close_editor(app: &mut crate::App, ctx: &egui::Context) {
    ui_of(app).edit = None;
    ctx.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
    app_frame(app, ctx, vec![]);
}

fn history(app: &mut crate::App) -> (usize, usize) {
    let st = ui_of(app);
    (st.undo.len(), st.redo.len())
}

fn undo() -> Vec<egui::Event> {
    vec![key(egui::Key::Z, COMMAND)]
}

fn redo() -> Vec<egui::Event> {
    vec![key(egui::Key::Z, SHIFT_COMMAND)]
}

#[cfg(unix)]
#[test]
fn a_name_with_a_backslash_and_a_nested_note_are_two_notes_to_a_base() {
    let (flat, nested) = (Path::new("A\\B.md"), Path::new("A/B.md"));
    let (vault, mut app) = Vault::open(
        "base-backslash",
        &[("A\\B.md", &status("flat")), ("T.base", TABLE)],
    );
    std::fs::create_dir(vault.0.join("A")).unwrap();
    std::fs::write(vault.0.join(nested), status("nested")).unwrap();
    app.rescan();
    app.open("T.base".into(), false);
    let ctx = egui::Context::default();
    let bytes = |rel: &Path| std::fs::read(vault.0.join(rel)).unwrap();
    let both = || [bytes(flat), bytes(nested)];
    {
        // they are shown alike, as before; each row is its own file
        let ix = app.core.vault.base_index();
        let (f, n) = (ix.rel_index(flat).unwrap(), ix.rel_index(nested).unwrap());
        assert_ne!(f, n);
        assert_eq!([&ix.rows[f].path, &ix.rows[n].path], ["A/B.md", "A/B.md"]);
        assert_eq!([&ix.rows[f].basename, &ix.rows[n].basename], ["A\\B", "B"]);
    }
    for (mine, other) in [(flat, nested), (nested, flat)] {
        let (was, untouched) = (bytes(mine), bytes(other));
        let edited = String::from_utf8(was.clone())
            .unwrap()
            .replace("status: ", "status: new ")
            .replacen(
                &format!("new {}", if mine == flat { "flat" } else { "nested" }),
                "new",
                1,
            )
            .into_bytes();
        pick(&mut app, mine, mine, 0);
        app_frame(&mut app, &ctx, vec![egui::Event::Paste("new".into())]);
        assert_eq!(
            [bytes(mine), bytes(other)],
            [edited.clone(), untouched.clone()],
            "{mine:?}: the edit"
        );
        // the selection stands on this note, not on the one shown alike
        assert!(
            ui_of(&mut app)
                .sel_ids
                .as_ref()
                .unwrap()
                .1
                .iter()
                .all(|id| id.0 == mine)
        );
        app_frame(&mut app, &ctx, undo());
        assert_eq!(
            [bytes(mine), bytes(other)],
            [was.clone(), untouched.clone()],
            "{mine:?}: undo"
        );
        // a redo whose save fails is kept for this note and written when it can be
        crate::extras::review_tests::DENY_SAVE.set(true);
        app_frame(&mut app, &ctx, redo());
        assert_eq!(
            [bytes(mine), bytes(other)],
            [was.clone(), untouched.clone()],
            "{mine:?}: the failed save"
        );
        crate::extras::review_tests::DENY_SAVE.set(false);
        app.flush();
        assert_eq!(
            [bytes(mine), bytes(other)],
            [edited, untouched.clone()],
            "{mine:?}: redo, saved again"
        );
        app_frame(&mut app, &ctx, undo());
        assert_eq!(
            [bytes(mine), bytes(other)],
            [was, untouched],
            "{mine:?}: undo again"
        );
        // Enter on the name opens this file
        pick(&mut app, mine, mine, 1);
        assert_eq!(
            app_frame(
                &mut app,
                &ctx,
                vec![key(egui::Key::Enter, Default::default())]
            ),
            [mine.to_path_buf()]
        );
        // the editor opens on this note and commits to it
        pick(&mut app, mine, mine, 0);
        app_frame(
            &mut app,
            &ctx,
            vec![key(egui::Key::Enter, Default::default())],
        );
        assert_eq!(
            ui_of(&mut app).edit.as_ref().map(|e| e.0.as_path()),
            Some(mine)
        );
        close_editor(&mut app, &ctx);
    }
    // one paste over both rows, undone and made again as one
    let before = both();
    let first = app
        .core
        .vault
        .base_index()
        .rel_index(flat)
        .unwrap()
        .min(app.core.vault.base_index().rel_index(nested).unwrap());
    let (top, bottom) = if app.core.vault.base_index().rel_index(flat) == Some(first) {
        (flat, nested)
    } else {
        (nested, flat)
    };
    pick(&mut app, top, bottom, 0);
    app_frame(&mut app, &ctx, vec![egui::Event::Paste("p\nq".into())]);
    let pasted = both();
    assert_eq!(
        [
            on_disk(&vault, top.to_str().unwrap(), "status"),
            on_disk(&vault, bottom.to_str().unwrap(), "status")
        ],
        [Some("p".into()), Some("q".into())]
    );
    app_frame(&mut app, &ctx, undo());
    assert_eq!(both(), before);
    app_frame(&mut app, &ctx, redo());
    assert_eq!(both(), pasted);
    // a card dropped on a kanban column, a direct action, means its file too
    app.base_outs(
        vec![Out::SetProp(
            flat.into(),
            "status".into(),
            Some("dropped".into()),
        )],
        None,
        &mut vec![],
    );
    assert_eq!(
        [
            on_disk(&vault, "A\\B.md", "status"),
            on_disk(&vault, "A/B.md", "status")
        ],
        [
            Some("dropped".into()),
            if top == nested {
                Some("p".into())
            } else {
                Some("q".into())
            }
        ]
    );
    // a new note of a base goes into the folder of the base, whatever that is shown as
    std::fs::create_dir(vault.0.join("C\\D")).unwrap();
    std::fs::write(vault.0.join("C\\D/In.base"), TABLE).unwrap();
    app.rescan();
    app.base_outs(
        vec![Out::NewNote("C/D".into())],
        Some(Path::new("C\\D/In.base")),
        &mut vec![],
    );
    assert!(vault.0.join("C\\D/Untitled.md").is_file() && !vault.0.join("C").exists());
}

#[cfg(unix)]
#[test]
fn names_that_are_no_utf8_are_notes_of_their_own_to_a_base() {
    use std::os::unix::ffi::OsStrExt;
    let name = |b: &'static [u8]| PathBuf::from(std::ffi::OsStr::from_bytes(b));
    let (one, two) = (name(b"\xff.md"), name(b"\xfe.md"));
    let (vault, mut app) = Vault::open("base-non-utf8", &[("T.base", TABLE)]);
    if std::fs::write(vault.0.join(&one), status("one")).is_err()
        || std::fs::write(vault.0.join(&two), status("two")).is_err()
    {
        return; // this file system takes no such names (APFS): nothing to tell apart
    }
    app.rescan();
    app.open("T.base".into(), false);
    let ctx = egui::Context::default();
    let bytes = |rel: &Path| std::fs::read(vault.0.join(rel)).unwrap();
    let ix = app.core.vault.base_index();
    assert_eq!(
        ix.rows[ix.rel_index(&one).unwrap()].path,
        ix.rows[ix.rel_index(&two).unwrap()].path,
        "shown alike"
    );
    drop(ix);
    for (mine, other) in [(&one, &two), (&two, &one)] {
        let (was, untouched) = (bytes(mine), bytes(other));
        pick(&mut app, mine, mine, 0);
        app_frame(&mut app, &ctx, vec![egui::Event::Paste("new".into())]);
        assert_ne!(bytes(mine), was);
        assert_eq!(bytes(other), untouched);
        app_frame(&mut app, &ctx, undo());
        assert_eq!([bytes(mine), bytes(other)], [was, untouched]);
        pick(&mut app, mine, mine, 1);
        assert_eq!(
            app_frame(
                &mut app,
                &ctx,
                vec![key(egui::Key::Enter, Default::default())]
            ),
            std::slice::from_ref(mine)
        );
    }
}

#[test]
fn base_undo_and_redo_follow_a_renamed_note_and_a_moved_folder() {
    let (old, new, inside, moved) = (
        Path::new("Old.md"),
        Path::new("New.md"),
        Path::new("Dir/In.md"),
        Path::new("Other/Dir/In.md"),
    );
    let (vault, mut app) = Vault::open(
        "base-history-rename",
        &[("Old.md", &status("a")), ("T.base", TABLE)],
    );
    for dir in ["Dir", "Other"] {
        std::fs::create_dir(vault.0.join(dir)).unwrap();
    }
    std::fs::write(vault.0.join(inside), status("in")).unwrap();
    app.rescan();
    app.open("T.base".into(), false);
    let ctx = egui::Context::default();
    let bytes = |rel: &Path| std::fs::read(vault.0.join(rel)).unwrap();
    let (was_old, was_in) = (bytes(old), bytes(inside));
    // one paste changes both notes; an editor is open on one of them
    pick(&mut app, inside, old, 0);
    app_frame(&mut app, &ctx, vec![egui::Event::Paste("x\ny".into())]);
    let (set_in, set_old) = (bytes(inside), bytes(old));
    assert_ne!((&set_in, &set_old), (&was_in, &was_old));
    pick(&mut app, old, old, 0);
    app_frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Enter, Default::default())],
    );
    assert_eq!(
        ui_of(&mut app).edit.as_ref().map(|e| e.0.as_path()),
        Some(old)
    );
    ui_of(&mut app).draft = Some((inside.into(), "status".into(), "typed".into()));
    // the note is renamed, the folder moved; other notes take the old places
    app.rename(old.into(), "New".into());
    app.move_path("Dir".into(), "Other".into());
    assert!(vault.0.join(new).is_file() && vault.0.join(moved).is_file());
    let st = ui_of(&mut app);
    assert_eq!(
        st.edit.as_ref().map(|e| e.0.as_path()),
        Some(new),
        "the open cell goes with its note"
    );
    assert_eq!(
        st.draft.as_ref().map(|e| e.0.as_path()),
        Some(moved),
        "a draft names its note where it is"
    );
    assert!(
        st.sel_ids.as_ref().unwrap().1.iter().all(|id| id.0 == new),
        "the selection goes with its note"
    );
    close_editor(&mut app, &ctx);
    std::fs::create_dir(vault.0.join("Dir")).unwrap();
    let (other_old, other_in) = (status("another"), status("another in"));
    std::fs::write(vault.0.join(old), &other_old).unwrap();
    std::fs::write(vault.0.join(inside), &other_in).unwrap();
    app.rescan();
    let all = || [bytes(new), bytes(moved), bytes(old), bytes(inside)];
    assert_eq!(history(&mut app), (1, 0));
    app_frame(&mut app, &ctx, undo());
    assert_eq!(
        all(),
        [
            was_old.clone(),
            was_in.clone(),
            other_old.clone(),
            other_in.clone()
        ],
        "undo goes to the notes where they are now"
    );
    crate::extras::review_tests::DENY_SAVE.set(true);
    app_frame(&mut app, &ctx, redo());
    crate::extras::review_tests::DENY_SAVE.set(false);
    assert_eq!(
        all(),
        [
            was_old.clone(),
            was_in.clone(),
            other_old.clone(),
            other_in.clone()
        ]
    );
    app.flush();
    assert_eq!(
        all(),
        [set_old, set_in, other_old.clone(), other_in.clone()],
        "redo, saved at the second try"
    );
    app_frame(&mut app, &ctx, undo());
    assert_eq!(all(), [was_old, was_in, other_old, other_in]);
    assert_eq!(history(&mut app), (0, 1));
}

#[test]
fn base_history_ends_with_its_note_and_never_reaches_one_made_at_the_same_path() {
    // how the note goes: the trash (another file stands there at once), the trash of its
    // folder, or another program removes it
    for how in 0..3 {
        let (a, b) = (Path::new("Dir/A.md"), Path::new("B.md"));
        let (vault, mut app) = Vault::open(
            &format!("base-history-gone-{how}"),
            &[("B.md", &status("b")), ("T.base", TABLE)],
        );
        std::fs::create_dir(vault.0.join("Dir")).unwrap();
        std::fs::write(vault.0.join(a), status("a")).unwrap();
        app.rescan();
        app.open("T.base".into(), false);
        let ctx = egui::Context::default();
        let bytes = |rel: &Path| std::fs::read(vault.0.join(rel)).unwrap();
        let was_b = bytes(b);
        // history: [paste over A and B] to undo, [an edit of A] to redo
        pick(&mut app, b, a, 0);
        app_frame(&mut app, &ctx, vec![egui::Event::Paste("x\ny".into())]);
        let set_b = bytes(b);
        pick(&mut app, a, a, 0);
        app_frame(&mut app, &ctx, vec![egui::Event::Paste("z".into())]);
        app_frame(&mut app, &ctx, undo());
        assert_eq!(history(&mut app), (1, 1));
        // an editor is open on A, with something typed
        pick(&mut app, a, a, 0);
        app_frame(
            &mut app,
            &ctx,
            vec![key(egui::Key::Enter, Default::default())],
        );
        ui_of(&mut app).edit.as_mut().unwrap().2 = "typed".into();
        let other = status("another note");
        match how {
            0 => {
                crate::extras::review_tests::AFTER_TRASH_MOVE.set(Some(|binned| {
                    let vault = binned.parent().unwrap().parent().unwrap();
                    std::fs::write(vault.join("Dir/A.md"), status("another note")).unwrap();
                }));
                app.trash(a.into());
            }
            1 => {
                app.trash("Dir".into());
                std::fs::create_dir(vault.0.join("Dir")).unwrap();
                std::fs::write(vault.0.join(a), &other).unwrap();
                app.rescan();
            }
            _ => {
                std::fs::remove_file(vault.0.join(a)).unwrap();
                app.rescan();
                std::fs::write(vault.0.join(a), &other).unwrap();
                app.rescan();
            }
        }
        assert_eq!(bytes(a), other, "{how}");
        let st = ui_of(&mut app);
        assert_eq!(
            (st.undo.len(), st.redo.len()),
            (1, 0),
            "{how}: what is left is the edit of B"
        );
        assert_eq!(
            (st.edit.clone(), st.sel),
            (None, None),
            "{how}: no editor and no selection pass to the other note"
        );
        assert_eq!(
            st.draft,
            Some((a.into(), "status".into(), "typed".into())),
            "{how}: what was typed is kept"
        );
        app_frame(&mut app, &ctx, redo());
        assert_eq!(
            [bytes(a), bytes(b)],
            [other.clone(), set_b.clone()],
            "{how}: nothing to redo"
        );
        app_frame(&mut app, &ctx, undo());
        assert_eq!(
            [bytes(a), bytes(b)],
            [other.clone(), was_b.clone()],
            "{how}: undo reaches B only"
        );
        app_frame(&mut app, &ctx, redo());
        assert_eq!(
            [bytes(a), bytes(b)],
            [other.clone(), set_b.clone()],
            "{how}: redo reaches B only"
        );
        app_frame(&mut app, &ctx, undo());
        app_frame(&mut app, &ctx, undo());
        assert_eq!([bytes(a), bytes(b)], [other, was_b], "{how}");
    }
}

// ---- audit 4, 9, 10: the toolbar and the board by the mouse, an embedded base, `file.embeds` ----

type Seen = Vec<(String, Rect)>;

/// One frame in a window of a fixed size; returns the widgets with a text that it drew.
fn seen_frame(
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    draw: &mut dyn FnMut(&mut egui::Ui),
) -> Seen {
    ctx.enable_accesskit();
    let screen_rect = Some(Rect::from_min_size(
        egui::Pos2::ZERO,
        Vec2::new(1200.0, 900.0),
    ));
    let mut out = ctx.run_ui(
        egui::RawInput {
            focused: true,
            events,
            screen_rect,
            ..Default::default()
        },
        |ui| draw(ui),
    );
    out.textures_delta.clear();
    let nodes = out
        .platform_output
        .accesskit_update
        .map(|u| u.nodes)
        .unwrap_or_default();
    let rect = |b: egui::accesskit::Rect| {
        Rect::from_min_max(
            egui::pos2(b.x0 as f32, b.y0 as f32),
            egui::pos2(b.x1 as f32, b.y1 as f32),
        )
    };
    nodes
        .iter()
        .filter_map(|(_, n)| Some((n.label().or(n.value())?.to_string(), rect(n.bounds()?))))
        .collect()
}

/// Where the widget stands whose text is `label`, or ends with it.
fn spot(seen: &Seen, label: &str) -> Rect {
    let found = seen
        .iter()
        .find(|(l, _)| l == label)
        .or_else(|| seen.iter().find(|(l, _)| l.ends_with(label)));
    found
        .unwrap_or_else(|| {
            panic!(
                "no “{label}” among {:?}",
                seen.iter().map(|s| &s.0).collect::<Vec<_>>()
            )
        })
        .1
}

fn has(seen: &Seen, label: &str) -> bool {
    seen.iter().any(|(l, _)| l == label)
}

/// Press the mouse at `from`, move it to `to` and let go there (a click where both are one
/// place). Returns what the frame drew in which the button came up.
fn mouse(
    ctx: &egui::Context,
    from: egui::Pos2,
    to: egui::Pos2,
    draw: &mut dyn FnMut(&mut egui::Ui),
) -> Seen {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    seen_frame(ctx, vec![egui::Event::PointerMoved(from)], draw);
    seen_frame(ctx, vec![button(from, true)], draw);
    if from != to {
        for step in 1..=4 {
            seen_frame(
                ctx,
                vec![egui::Event::PointerMoved(
                    from + (to - from) * (step as f32 / 4.0),
                )],
                draw,
            );
        }
    }
    seen_frame(ctx, vec![button(to, false)], draw)
}

/// Audit 4. The toolbar went on with the number of the view that was just deleted: with the
/// last one of the list that is a view the base has no more, and nothing was saved.
#[test]
fn deleting_the_view_listed_last_is_saved_and_the_first_view_is_drawn_in_the_same_frame() {
    let base = b"views:\n  - type: table\n    name: First\n    order: [file.name]\n  - type: list\n    name: Last\n    filters: file.basename == \"B\"\n    order: [file.name]\n";
    let (vault, mut app) = Vault::open(
        "delete-last-view",
        &[("A.md", b"a"), ("B.md", b"b"), ("T.base", base)],
    );
    let ctx = egui::Context::default();
    app.open("T.base".into(), false);
    ui_of(&mut app).view = 1;
    let seen = {
        let mut draw = |ui: &mut egui::Ui| app.panes_ui(ui, &mut vec![], &crate::md::pal(false));
        let seen = seen_frame(&ctx, vec![], &mut draw);
        assert!(
            has(&seen, "B") && !has(&seen, "A"),
            "the last view shows B alone: {:?}",
            seen.iter().map(|s| &s.0).collect::<Vec<_>>()
        );
        // the menu of the views is the button left of the results
        let views = spot(&seen, "1 result").left_center() - Vec2::new(20.0, 0.0);
        mouse(&ctx, views, views, &mut draw);
        let delete = spot(&seen_frame(&ctx, vec![], &mut draw), "Delete view").center();
        mouse(&ctx, delete, delete, &mut draw)
    };
    assert!(
        has(&seen, "A") && has(&seen, "B"),
        "the view that is left is drawn in the frame of the click: {:?}",
        seen.iter().map(|s| &s.0).collect::<Vec<_>>()
    );
    let (b, st) = &app.bases[Path::new("T.base")];
    assert_eq!(
        (b.views.len(), b.views[0].name.as_str(), st.view),
        (1, "First", 0)
    );
    let disk = std::fs::read_to_string(vault.0.join("T.base")).unwrap();
    assert!(disk.contains("First") && !disk.contains("Last"), "{disk}");
    assert_eq!(Base::parse(&disk).views.len(), 1);
}

/// Audit 10. With something in the list that is no view, the view shown second was the
/// second entry of the YAML: “Delete view” took the view before it.
#[test]
fn deleting_a_view_of_a_list_with_other_things_takes_that_view_and_says_what_is_no_view() {
    let base = b"views:\n  - placeholder\n  - type: table\n    name: First\n    order: [file.name]\n  - type: list\n    name: Second\n    order: [file.name]\n";
    let (vault, mut app) = Vault::open(
        "delete-view-malformed-list",
        &[("A.md", b"a"), ("T.base", base)],
    );
    let ctx = egui::Context::default();
    app.open("T.base".into(), false);
    ui_of(&mut app).view = 1;
    {
        let mut draw = |ui: &mut egui::Ui| app.panes_ui(ui, &mut vec![], &crate::md::pal(false));
        let seen = seen_frame(&ctx, vec![], &mut draw);
        assert!(
            has(
                &seen,
                "⚠ views: placeholder is not a view and is passed over"
            ),
            "{:?}",
            seen.iter().map(|s| &s.0).collect::<Vec<_>>()
        );
        let views = spot(&seen, "2 results").left_center() - Vec2::new(20.0, 0.0);
        mouse(&ctx, views, views, &mut draw);
        let delete = spot(&seen_frame(&ctx, vec![], &mut draw), "Delete view").center();
        mouse(&ctx, delete, delete, &mut draw);
    }
    let (b, st) = &app.bases[Path::new("T.base")];
    assert_eq!(
        (b.views.len(), b.views[0].name.as_str(), st.view),
        (1, "First", 0)
    );
    let disk = std::fs::read_to_string(vault.0.join("T.base")).unwrap();
    assert!(
        disk.contains("First") && disk.contains("placeholder") && !disk.contains("Second"),
        "{disk}"
    );
}

/// Audit 10. A group with something that is no filter was a group without it: every note of
/// the vault stood in the table, to be selected and changed. Now none does, and it is said.
#[test]
fn a_base_with_what_is_no_filter_shows_no_rows_and_says_why() {
    let base = b"filters:\n  and:\n    - notAFilter: value\nviews:\n  - type: table\n    order: [note.status, file.name]\n";
    let (vault, mut app) = Vault::open(
        "invalid-nested-filter",
        &[
            ("A.md", &status("old")),
            ("B.md", &status("old")),
            ("T.base", base),
        ],
    );
    let ctx = egui::Context::default();
    app.open("T.base".into(), false);
    let seen = seen_frame(&ctx, vec![], &mut |ui: &mut egui::Ui| {
        app.panes_ui(ui, &mut vec![], &crate::md::pal(false))
    });
    let labels: Vec<&String> = seen.iter().map(|s| &s.0).collect();
    assert!(
        has(&seen, "0 results")
            && has(
                &seen,
                "⚠ notAFilter: value: not a filter (a formula, or one of “and”, “or”, “not” with a list)"
            ),
        "{labels:?}"
    );
    assert!(!has(&seen, "A") && !has(&seen, "old"), "{labels:?}");
    // select all and paste: there is no row for it to reach
    app_frame(&mut app, &ctx, vec![key(egui::Key::A, COMMAND)]);
    app_frame(&mut app, &ctx, vec![egui::Event::Paste("changed".into())]);
    for note in ["A.md", "B.md"] {
        assert_eq!(
            std::fs::read(vault.0.join(note)).unwrap(),
            status("old"),
            "{note}"
        );
    }
    assert_eq!(history(&mut app), (0, 0));
}

/// What a kanban board asks for after one gesture of the mouse: `add` (the plus of the
/// column “todo”), `drag` (the card A into the column “done”), `open` (a click on A).
fn board(embedded: bool, gesture: &str) -> Vec<&'static str> {
    let (_vault, app) = Vault::open(
        &format!("board-{embedded}-{gesture}"),
        &[("A.md", &status("todo")), ("B.md", &status("done"))],
    );
    let ctx = egui::Context::default();
    let mut base = Base::parse(
        "views:\n  - type: kanban\n    name: Board\n    groupBy:\n      property: note.status\n      direction: DESC\n    order: [file.name]\n",
    );
    let mut state = BaseUi::default();
    let ix = app.core.vault.base_index();
    let mut asked = vec![];
    let mut draw = |ui: &mut egui::Ui| {
        for o in show(
            ui,
            &mut base,
            &mut state,
            Some(&ix),
            None,
            "",
            &crate::md::pal(false),
            embedded,
            true,
            &mut Default::default(),
        ) {
            asked.push(match o {
                Out::Open(..) => "open",
                Out::SetProp(..) | Out::History(..) => "set",
                Out::NewNote(_) => "new",
                Out::Save => "save",
                Out::ExportCsv(_) => "csv",
            });
        }
    };
    let seen = seen_frame(&ctx, vec![], &mut draw);
    let (todo, done, card) = (
        spot(&seen, "todo"),
        spot(&seen, "done"),
        spot(&seen, "A").center(),
    );
    let (from, to) = match gesture {
        "add" => (
            egui::pos2(todo.left() + 250.0 - 14.0, todo.center().y),
            None,
        ), // the column is 250 wide, the plus stands at its right end
        "drag" => (card, Some(done.center() + Vec2::new(60.0, 60.0))),
        _ => (card, None),
    };
    mouse(&ctx, from, to.unwrap_or(from), &mut draw);
    seen_frame(&ctx, vec![], &mut draw);
    asked
}

/// Audit 9. A board embedded in a note took new cards and dropped ones, and asked for
/// changes to the notes that nobody carried out.
#[test]
fn an_embedded_board_opens_its_cards_and_takes_neither_new_nor_dragged_ones() {
    // the gestures do reach the board: as a tab it takes them
    assert_eq!(board(false, "add"), ["new"]);
    assert_eq!(board(false, "drag"), ["set"]);
    assert_eq!(board(true, "add"), [""; 0]);
    assert_eq!(board(true, "drag"), [""; 0]);
    assert_eq!(board(true, "open"), ["open"]);
}

/// Audit 9. “Export CSV” of a base embedded in a note was shown and did nothing.
#[test]
fn export_csv_of_an_embedded_base_writes_the_file_the_user_chose() {
    let note = b"```base\nviews:\n  - type: table\n    name: Notes\n    order: [file.name]\n```\n";
    let (vault, mut app) = Vault::open("embedded-csv", &[("A.md", b"a"), ("N.md", note)]);
    let ctx = egui::Context::default();
    app.core.ws.default_mode = crate::Mode::Reading;
    app.open("N.md".into(), false);
    let mut draw = |ui: &mut egui::Ui| app.panes_ui(ui, &mut vec![], &crate::md::pal(false));
    let seen = seen_frame(&ctx, vec![], &mut draw);
    let results = spot(&seen, "2 results").center();
    mouse(&ctx, results, results, &mut draw);
    let seen = seen_frame(&ctx, vec![], &mut draw);
    assert!(!has(&seen, "Limit"), "an embedded base has no settings");
    let export = spot(&seen, "Export CSV").center();
    crate::extras::review_tests::EXPORT_DIR.set(Some(vault.0.clone()));
    mouse(&ctx, export, export, &mut draw);
    assert_eq!(
        std::fs::read_to_string(vault.0.join("N.csv")).unwrap(),
        "file name\nA\nN\n"
    );
}

/// Audit 10. `file.embeds` took every `![[` of the text, also in code: a note that only
/// writes about an embed was found by a base that looks for the notes showing a picture.
#[test]
fn file_embeds_are_the_embeds_markdown_draws_and_a_base_finds_notes_by_them() {
    let real = "![[Real.png]] and [[Plain]]\n\\`![[After escape.png|200]]\\` ![[Note#Heading]]\n\n| ![[Cell.png\\|100]] |\n";
    let code = "`![[Real.png]]` and ``a ` ![[Real.png]]``\n\n```md\n![[Real.png]]\n```\n\n~~~~\n![[Real.png]]\n~~~\n![[Real.png]]\n~~~~\n\n\\![[Real.png]] [[Real.png]] ![[ ]]\n";
    let (_vault, app) = Vault::open(
        "file-embeds",
        &[("Code.md", code.as_bytes()), ("Real.md", real.as_bytes())],
    );
    let ix = app.core.vault.base_index();
    let row = |name: &str| &ix.rows[ix.rel_index(Path::new(name)).unwrap()];
    assert_eq!(
        row("Real.md").embeds,
        ["Real.png", "After escape.png", "Note", "Cell.png"]
    );
    assert_eq!(row("Code.md").embeds, [""; 0]);
    // the links are the scanner's as before: an embed is one of them
    assert_eq!(
        row("Real.md").links,
        ["Real.png", "Plain", "After escape.png", "Note", "Cell.png"]
    );
    let base = Base::parse(
        "filters: file.embeds.contains(link(\"Real.png\"))\nviews:\n  - type: table\n    order: [file.name, file.embeds]\n",
    );
    let res = run(&base, 0, &ix, None, "");
    assert_eq!(res.errors, [""; 0]);
    let found: Vec<(&str, String)> = res
        .groups
        .iter()
        .flat_map(|g| &g.rows)
        .map(|r| (ix.rows[r.row].basename.as_str(), display(&ix, &r.cells[1])))
        .collect();
    assert_eq!(
        found,
        [(
            "Real",
            "Real.png, After escape.png, Note, Cell.png".to_string()
        )]
    );
}

#[test]
fn a_selected_attachment_survives_a_rescan_until_removed() {
    let (vault, mut app) = Vault::open(
        "base-attachment-selection",
        &[("T.base", TABLE), ("map.png", b"png")],
    );
    app.open("T.base".into(), false);
    let st = ui_of(&mut app);
    let cell = (PathBuf::from("map.png"), String::from("file.name"));
    st.sel = Some((0, (0, 0), (0, 0)));
    st.sel_ids = Some((String::new(), [cell.clone(), cell]));
    app.rescan();
    assert!(ui_of(&mut app).sel.is_some());
    std::fs::remove_file(vault.0.join("map.png")).unwrap();
    app.rescan();
    assert!(ui_of(&mut app).sel.is_none());
}

/// Undo and redo change a property only where it still is what the step before left there,
/// each cell of one paste by itself: a property that was edited since keeps that edit, and
/// the step that passed it over does not hand it on to the next redo or undo.
#[test]
fn base_undo_and_redo_leave_a_property_that_was_edited_since() {
    let (a, b) = (Path::new("A.md"), Path::new("B.md"));
    let (vault, mut app) = Vault::open(
        "base-history-guard",
        &[
            ("A.md", &status("a")),
            ("B.md", &status("b")),
            ("T.base", TABLE),
        ],
    );
    app.open("T.base".into(), false);
    let ctx = egui::Context::default();
    let now = || {
        [
            on_disk(&vault, "A.md", "status").unwrap(),
            on_disk(&vault, "B.md", "status").unwrap(),
        ]
    };
    pick(&mut app, a, b, 0);
    app_frame(&mut app, &ctx, vec![egui::Event::Paste("x\ny".into())]);
    assert_eq!(
        (now(), history(&mut app)),
        (["x".into(), "y".into()], (1, 0))
    );
    // edited where the base does not see it: in the note, in another view
    app.set_note_prop(b, "status", Some("later".into()));
    app_frame(&mut app, &ctx, undo());
    assert_eq!(
        (now(), history(&mut app)),
        (["a".into(), "later".into()], (0, 1)),
        "the cell that is as the paste left it goes back, the other keeps its edit"
    );
    app_frame(&mut app, &ctx, redo());
    assert_eq!(
        (now(), history(&mut app)),
        (["x".into(), "later".into()], (1, 0)),
        "redo makes again what undo took back, and no more"
    );
    // set back by hand to what it was before the paste: undo has nothing to take back, and
    // redo does not make the paste again over that
    app.set_note_prop(a, "status", Some("a".into()));
    app_frame(&mut app, &ctx, undo());
    assert_eq!(
        (now(), history(&mut app)),
        (["a".into(), "later".into()], (0, 0))
    );
    app_frame(&mut app, &ctx, redo());
    assert_eq!(
        (now(), history(&mut app)),
        (["a".into(), "later".into()], (0, 0))
    );

    // the same of redo: a cell it passes over is not taken back by the undo after it
    pick(&mut app, a, b, 0);
    app_frame(&mut app, &ctx, vec![egui::Event::Paste("p\nq".into())]);
    app_frame(&mut app, &ctx, undo());
    assert_eq!(
        (now(), history(&mut app)),
        (["a".into(), "later".into()], (0, 1))
    );
    app.set_note_prop(b, "status", Some("q".into()));
    app_frame(&mut app, &ctx, redo());
    assert_eq!(
        (now(), history(&mut app)),
        (["p".into(), "q".into()], (1, 0))
    );
    app_frame(&mut app, &ctx, undo());
    assert_eq!(
        (now(), history(&mut app)),
        (["a".into(), "q".into()], (0, 1)),
        "B was set by hand, not by the redo"
    );
}
