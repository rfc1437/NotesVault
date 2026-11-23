//! Sample vault used for the `--screenshot` check (written to the temp folder).
use std::fs;
use std::path::PathBuf;

pub const WELCOME: &str = "# Willkommen in deinem Tresor

Dieser Ordner ist jetzt dein **Tresor**. Jede Notiz ist eine einfache Markdown-Datei – deine Notizen gehören dir.

## Erste Schritte
- Neue Notiz mit ⌘N bzw. Strg+N
- Notizen verknüpfen: tippe [[Ideen]] – ein Klick auf den Link öffnet oder erstellt die Notiz
- Zwischen Bearbeiten und Lesen wechseln mit ⌘E bzw. Strg+E
- Jede Datei mit ⌘O finden, jeden Befehl mit ⌘P ausführen
- Bilder und Dateien einfach ins Fenster ziehen
- Tags wie #erste-schritte findest du in der Seitenleiste rechts

## Aufgaben
- [x] Tresor öffnen
- [ ] Erste Notiz schreiben
- [ ] Graphansicht ansehen

> Tipp: Rechtsklick auf eine Datei in der Liste zum Umbenennen oder Löschen.
";

const RELAUNCH: &str = "Die alte Website wird neu aufgebaut. Ziel ist eine schnelle, gut lesbare Seite, die auf dem Handy genauso funktioniert wie am Rechner. Alle Inhalte werden vorher gesichtet und nur das Nötige übernommen.

Reihenfolge der Arbeitspakete:
- zuerst Inhalte sichten und veraltete Seiten aussortieren
- danach Struktur und Navigation neu festlegen
- dann Gestaltung mit klarer Typografie und ruhigen Farben
- anschließend Texte überarbeiten und Bilder verkleinern
- zum Schluss alles auf Handy und Tablet testen

Jede Änderung wird zuerst in einer Testumgebung ausprobiert. Erst wenn alle Seiten fehlerfrei laden und die Links stimmen, geht die neue Version online. Die Ladezeit soll unter einer Sekunde liegen.

Nach dem Start wird eine Woche lang beobachtet, welche Seiten oft besucht werden und wo Besucher abspringen. Daraus entsteht die Liste für die nächste Runde. Offene Fragen landen in den [[Ideen]].

**Wichtig:** Vor dem Umstellen eine vollständige Sicherung der alten Seite anlegen und an einem zweiten Ort aufbewahren, damit nichts verloren geht.

Verwandt: [[Haushaltsbuch]] für das Budget und [[Wochenplanung]] für die Termine. #projekt
";

const CANVAS: &str = r#"{"nodes":[{"id":"a1","type":"text","x":-300,"y":-120,"width":260,"height":120,"text":"Ideen sammeln\n\nAlles, was in den Relaunch soll."},{"id":"b2","type":"file","x":40,"y":-160,"width":360,"height":260,"file":"Projekte/Website-Relaunch.md","color":"6"}],"edges":[{"id":"e1","fromNode":"a1","fromSide":"right","toNode":"b2","toSide":"left"}]}"#;

/// Write the sample vault (files are simply overwritten on each run).
pub fn vault() -> PathBuf {
    let d = std::env::temp_dir().join("notizen-demo-tresor");
    for f in ["Archiv", "Notizen", "Projekte", "Reisen", "Vorlagen"] {
        let _ = fs::create_dir_all(d.join(f));
    }
    let files: &[(&str, &str)] = &[
        ("Willkommen.md", WELCOME),
        ("Einkaufsliste.md", "- [ ] Brot\n- [ ] Äpfel\n- [x] Kaffee\n"),
        ("Ideen.md", "# Ideen\n\nLose Gedanken. Siehe [[Willkommen]] und [[Leseliste]].\n\n- Gartenplaner #idee\n- Wochenende am See #reise\n\n> [!tip] Merken\n> Gute Ideen sofort notieren.\n\n| Idee | Status |\n| --- | --- |\n| Garten | **läuft** |\n| See | geplant |\n"),
        ("Jahresziele.md", "# Jahresziele\n\n- Mehr lesen, siehe [[Leseliste]]\n- [[Umzug 2027]] planen\n"),
        ("Rezepte.md", "# Rezepte\n\nLieblingsgerichte für die Woche. #kochen\n"),
        ("Projekte/Gartenplaner.md", "# Gartenplaner\n\nBeete, Saatzeiten und Gießplan. Verknüpft mit [[Ideen]].\n"),
        ("Projekte/Haushaltsbuch.md", "# Haushaltsbuch\n\nMonatliche Ausgaben im Überblick. #finanzen\n"),
        ("Projekte/Leseliste.md", "# Leseliste\n\n1. Ein Buch über Gewohnheiten\n2. Notizen zum Schreiben\n\nVerwandt: [[Ideen]] #bücher\n"),
        ("Projekte/Umzug 2027.md", "# Umzug 2027\n\n- [ ] Kartons besorgen\n- [ ] Adresse ändern\n"),
        ("Projekte/Website-Relaunch.md", RELAUNCH),
        ("Projekte/Wochenplanung.md", "# Wochenplanung\n\nTermine und Prioritäten der Woche. Siehe [[Website-Relaunch]].\n"),
        ("Vorlagen/Tagesnotiz.md", "# {{title}}\n\nErstellt am {{date}} um {{time}}\n\n## Aufgaben\n- [ ] \n"),
        ("Archiv/2025 Rückblick.md", "# Rückblick 2025\n"),
        ("Reisen/Wochenende am See.md", "# Wochenende am See\n\n#reise\n"),
        ("Notizen/Besprechung.md", "# Besprechung\n\nThemen: [[Website-Relaunch]] und [[Willkommen]]. #arbeit\n"),
        ("Pinnwand.canvas", CANVAS),
    ];
    for (f, t) in files {
        let _ = fs::write(d.join(f), t);
    }
    d
}
