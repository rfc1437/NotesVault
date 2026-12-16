//! The language of the settings is the language of the screen: what the terminal draws in
//! German, read back from the screen it drew (the help, the pickers, the settings, the
//! prompts, the panels, the placeholders of the reading view).
use super::screens::FILES;
use super::*;
use crate::keys::KEYS;
use crate::pick;
use notes_core::command::Command;
use notes_core::i18n::tr;

/// The app on the sample vault, switched to German the way a user does it: in the settings.
fn german(name: &str, w: u16, h: u16) -> (Dir, App) {
    let (d, mut app) = app(name, FILES, w, h);
    typ(
        &mut app,
        ":open settings<Enter>language<Enter>deutsch<Enter><Esc>",
    );
    assert!(app.overlay.is_none(), "{:?}", app.overlay.is_some());
    (d, app)
}

/// What a list of the app's own texts looks like in German: each on the screen as `tr` gives
/// it, and none left English.
#[track_caller]
fn all_german(screen: &str, texts: impl IntoIterator<Item = &'static str>) {
    for en in texts {
        let de = tr(en);
        assert_ne!(de, en, "no German text for {en:?}");
        assert!(
            screen.contains(de),
            "{de:?} ({en:?}) is not on the screen:\n{screen}"
        );
    }
}

/// The help overlay lists every binding of the key table in German, and its title and the
/// headings of the places with them; nothing of it stays English.
#[test]
fn the_help_is_drawn_in_german() {
    let (_d, mut app) = german("i18n-help", 160, 400);
    typ(&mut app, "?");
    let s = screen(&app);
    assert!(s.contains("Tasten — Esc, q oder ? schließt"), "{s}");
    // what the overlay holds, a text that takes two rows put together again
    let s = s
        .lines()
        .filter_map(|l| l.trim_end().strip_suffix('│')?.rsplit('│').next())
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    all_german(&s, KEYS.iter().map(|b| b.help));
    // (a base is „Base“ in German too)
    all_german(
        &s,
        KEYS.iter().map(|b| b.ctx.title()).filter(|t| *t != "Base"),
    );
    all_german(&s, KEYS.iter().filter_map(|b| b.ctx.note()));
    assert!(
        s.contains("Überall")
            && s.contains("Beenden (speichert vorher)")
            && s.contains("Bewegen (überall)"),
        "{s}"
    );
    assert!(
        !s.contains("Everywhere") && !s.contains("Quit (saves first)") && !s.contains("closes"),
        "{s}"
    );
    // the keys themselves are the same in every language
    assert!(s.contains("q / Ctrl-c") && s.contains("j / ↓"), "{s}");
}

/// The palette lists the commands in German and finds them by their German names; the
/// settings it opens are named in German, with their values. Switched back, all is English
/// again.
#[test]
fn the_palette_and_the_settings_are_listed_and_found_in_german() {
    let (_d, mut app) = german("i18n-palette", 120, 120);
    typ(&mut app, ":");
    let s = screen(&app);
    assert!(
        s.contains("Befehlspalette")
            && s.contains("Befehl auswählen")
            && s.contains("Enter übernehmen · Ctrl-t neuer Tab"),
        "{s}"
    );
    all_german(&s, pick::commands().into_iter().map(|(name, _)| name));
    assert!(
        s.contains("Beenden (speichert vorher)")
            && !s.contains("Command palette")
            && !s.contains("Quit (saves first)"),
        "{s}"
    );
    // found by the German name
    typ(&mut app, "einstellungen<Enter>");
    let s = screen(&app);
    // each setting has its whole German name in the list, and that name is what is drawn:
    // all of it, or cut with an ellipsis where the row is too narrow for it and its value
    for (en, ..) in pick::settings(&app) {
        let de = tr(en);
        assert_ne!(de, en, "no German text for {en:?}");
        let cut = |n: usize| format!("{}…", de.chars().take(n).collect::<String>());
        assert!(
            s.contains(de) || (20..de.chars().count()).any(|n| s.contains(&cut(n))),
            "{de:?} ({en:?}) is not on the screen:\n{s}"
        );
    }
    assert!(
        s.contains("Sprache")
            && s.contains("Deutsch")
            && s.lines()
                .any(|l| l.contains("Lesbare Zeilenlänge") && l.contains("an")),
        "{s}"
    );
    typ(&mut app, "<C-u>sprache<Enter>");
    let s = screen(&app);
    assert!(
        s.lines()
            .any(|l| l.contains("Deutsch") && l.contains("aktuell")),
        "{s}"
    );
    typ(&mut app, "english<Enter>");
    let s = screen(&app);
    assert!(
        s.contains("Language")
            && s.lines()
                .any(|l| l.contains("Readable line length") && l.contains("on"))
            && !s.contains("Sprache"),
        "{s}"
    );
    typ(&mut app, "<Esc>:");
    let s = screen(&app);
    assert!(
        s.contains("Command palette")
            && s.contains("Quit (saves first)")
            && !s.contains("Befehlspalette"),
        "{s}"
    );
}

/// The panels, the status bar, the placeholders of the reading view, the pickers, a prompt
/// and a question, as they are drawn in German. The names of vim's modes stay English.
#[test]
fn the_screen_the_prompts_and_the_questions_are_drawn_in_german() {
    let (_d, mut app) = german("i18n-screen", 150, 60);
    app.run(Command::Open {
        rel: "Sample.md".into(),
        new_tab: false,
    });
    let s = screen(&app);
    for de in [
        "Dateien · Suche · Lesezeichen",
        "Eigenschaften",
        "▢ Diagramm: Mermaid-Flussdiagramm (2 Kästen, 1 Pfeil)",
        "▢ Bild: Pic.png",
        "▢ Audio: Song.mp3",
        " READ   ? Tasten",
        "2 Rückverweise  107 Wörter  642 Zeichen",
    ] {
        assert!(s.contains(de), "{de:?} is not on the screen:\n{s}");
    }
    for en in [
        "Files",
        "Properties",
        "Diagram:",
        "Image",
        "? keys",
        "backlinks",
        "words",
    ] {
        assert!(!s.contains(en), "{en:?} is on the German screen:\n{s}");
    }
    for (keys, shown) in [
        (
            "<C-o>",
            &["Schnellwechsler", "Datei suchen oder erstellen"][..],
        ),
        (
            "m",
            &[
                "Datei verschieben nach…",
                "Datei in einen Ordner verschieben…",
            ],
        ),
        ("<F2>", &["Aktuelle Datei umbenennen"]),
        (
            "Fd",
            &[
                "Datei löschen",
                "in den Papierkorb des Tresors verschieben?",
                "y Löschen    n Abbrechen",
            ],
        ),
        (
            "B",
            &[
                "Rückverweise",
                "Verlinkte Erwähnungen  2",
                "Unverlinkte Erwähnungen  0",
            ],
        ),
    ] {
        typ(&mut app, keys);
        let s = screen(&app);
        for de in shown {
            assert!(s.contains(de), "{keys}: {de:?} is not on the screen:\n{s}");
        }
        typ(&mut app, "<Esc><Esc>");
    }
}
