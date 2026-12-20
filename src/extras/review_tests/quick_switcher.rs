//! The quick switcher (PERFPLAN step 6, E3): its list is ranked once per query and state of the
//! vault, not in every frame, and is what a fresh ranking gives, also after a note is made,
//! renamed, deleted or given an alias while it is open.
use super::frame_counts::frame_out;
use super::*;
use notes_core::command::{Pool, candidates};
use notes_core::test_hooks::RANKINGS;

/// The names the switcher lists, top to bottom, as the frame painted them (to the right of the
/// file tree, at the size of its rows: any name it can list, and its row to create one).
fn listed(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<String> {
    let out = frame_out(app, ctx, events);
    let names = ranked(app, "");
    let mut rows: Vec<(f32, String)> = (out.shapes.iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.pos.x > 320.0
                    && (t.galley.job.sections.first())
                        .is_some_and(|f| f.format.font_id.size == 16.0)
                    && (names.iter().any(|n| n == t.galley.text())
                        || t.galley.text().starts_with("Create “")) =>
            {
                Some((t.pos.y, t.galley.text().to_string()))
            }
            _ => None,
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, t)| t).collect()
}

/// The names the switcher's pool ranks for `q`, not counted as the window's rankings.
fn ranked(app: &App, q: &str) -> Vec<String> {
    let counted = RANKINGS.get();
    let names = (candidates(&app.core.vault, Pool::Switcher, q).into_iter())
        .map(|(n, _)| n)
        .collect();
    RANKINGS.set(counted);
    names
}

/// What the switcher lists for its query, ranked anew.
fn fresh(app: &App) -> Vec<String> {
    let q = &app.palette.as_ref().expect("the switcher is open").1;
    let mut names = ranked(app, q);
    if !q.trim().is_empty() && app.core.vault.resolve(q).is_none() {
        names.push(format!("Create “{}”", q.trim()));
    }
    names
}

#[test]
fn the_switcher_ranks_once_per_query_and_change() {
    let mut files: Vec<(String, Vec<u8>)> = (0..30)
        .map(|i| (format!("Apple {i}.md"), b"text".to_vec()))
        .collect();
    files.extend((0..8).map(|i| (format!("Garden {i}.md"), b"text".to_vec())));
    files.push((
        "Yard.md".into(),
        b"---\naliases: [Garth]\n---\ntext".to_vec(),
    ));
    let files: Vec<(&str, &[u8])> = (files.iter())
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let (_vault, mut app) = Vault::open("switcher-ranks", &files);
    let ctx = egui::Context::default();
    app.palette = Some((PKind::Switcher, String::new(), 0));
    for _ in 0..3 {
        listed(&mut app, &ctx, vec![]);
    }
    let before = RANKINGS.get();
    for _ in 0..10 {
        assert_eq!(listed(&mut app, &ctx, vec![]), fresh(&app));
    }
    assert_eq!(RANKINGS.get() - before, 0, "ranked at rest");
    // each key ranks once (in the frame after it, which shows its query)
    for key in ["g", "a", "r"] {
        let before = RANKINGS.get();
        listed(&mut app, &ctx, vec![egui::Event::Text(key.into())]);
        let shown = listed(&mut app, &ctx, vec![]);
        assert_eq!(RANKINGS.get() - before, 1, "key {key}");
        assert_eq!(shown, fresh(&app), "key {key}");
    }
    assert_eq!(app.palette.as_ref().unwrap().1, "gar");
    let shown = listed(&mut app, &ctx, vec![]);
    assert!(shown.contains(&"Garth → Yard".to_string()), "{shown:?}");
    // the vault changed while it is open: a note made, renamed, deleted, given an alias
    for name in ["Garage", "Gardenia", "Garden 5", "Garnet → Apple 7"] {
        let had = listed(&mut app, &ctx, vec![]).contains(&name.to_string());
        match name {
            "Garage" => app.create(PathBuf::from("Garage.md"), ""),
            "Gardenia" => app.rename(PathBuf::from("Garden 3.md"), "Gardenia".into()),
            "Garden 5" => app.trash(PathBuf::from("Garden 5.md")),
            _ => app.set_text(
                Path::new("Apple 7.md"),
                "---\naliases: [Garnet]\n---\ntext".into(),
            ),
        }
        crate::loads::settle();
        for _ in 0..3 {
            listed(&mut app, &ctx, vec![]);
        }
        let shown = listed(&mut app, &ctx, vec![]);
        assert_eq!(shown, fresh(&app), "after {name}");
        assert_ne!(shown.contains(&name.to_string()), had, "{name}: {shown:?}");
        let before = RANKINGS.get();
        for _ in 0..5 {
            listed(&mut app, &ctx, vec![]);
        }
        assert_eq!(RANKINGS.get() - before, 0, "ranked at rest after {name}");
    }
}
