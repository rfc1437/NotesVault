//! The vault read with no frontend: a folder on disk, opened, looked up and searched.
use super::*;
use crate::paths::rel_str;
use crate::test_hooks::BASE_INDEX_ROWS;

mod commands;
mod eol;
mod rescan;
mod write;

/// A folder of files for one test, gone again at its end.
struct Dir(crate::test_hooks::TestDir);

impl Dir {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let root = crate::test_hooks::TestDir::new(&format!("nv-core-vault-{name}"));
        let dir = Dir(root);
        for (rel, text) in files {
            dir.write(rel, text);
        }
        dir
    }
    fn write(&self, rel: &str, text: &str) {
        let at = self.0.join(rel);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
    }
    fn open(&self) -> Vault {
        Vault::open(self.0.clone())
    }
}

fn rels(notes: &[&Note]) -> Vec<String> {
    notes.iter().map(|n| rel_str(&n.rel)).collect()
}

#[test]
fn open_lists_notes_files_and_folders_in_order() {
    let dir = Dir::new(
        "open",
        &[
            ("b.md", "b"),
            ("Sub/A.md", "a"),
            ("Sub/pic.PNG", "x"),
            (".trash/Gone.md", "g"),
            ("doc.pdf", "p"),
        ],
    );
    let v = dir.open();
    assert_eq!(v.root.as_deref(), Some(dir.0.as_path()));
    assert_eq!(v.key(), *dir.0);
    assert_eq!(
        v.notes.iter().map(|n| rel_str(&n.rel)).collect::<Vec<_>>(),
        ["b.md", "Sub/A.md"]
    );
    assert_eq!(v.files, [PathBuf::from("Sub/pic.PNG"), "doc.pdf".into()]);
    assert_eq!(v.folders, [PathBuf::from("Sub")]);
    assert_eq!(v.note_at(Path::new("Sub/A.md")), Some(1));
    assert_eq!(
        v.note(Path::new("Sub/A.md")).map(|n| n.text.as_str()),
        Some("a")
    );
    assert!(
        v.note(Path::new("Gone.md")).is_none() && v.note(Path::new(".trash/Gone.md")).is_none()
    );
    assert!(v.unreadable.is_empty() && v.blind.is_empty());
}

#[test]
fn no_vault_is_empty_and_reads_nothing() {
    let mut v = Vault::default();
    assert_eq!(v.rescan(), None);
    assert_eq!(v.key(), PathBuf::new());
    assert!(
        v.notes.is_empty()
            && v.resolve("A").is_none()
            && v.search_hits("a").is_empty()
            && v.tags().is_empty()
            && v.tree().is_empty()
    );
    assert!(v.base_index().rows.is_empty());
}

#[test]
fn links_resolve_and_backlinks_and_outgoing_follow_them() {
    let dir = Dir::new(
        "links",
        &[
            (
                "A.md",
                "---\naliases: [Alpha]\n---\nsee [[B]] and [[Nowhere]] and [[B]]",
            ),
            ("Sub/B.md", "back to [[Alpha]] and ![[pic.png]]"),
            ("C.md", "[[Sub/B]] [[A]] [[C]]"),
            ("pic.png", ""),
        ],
    );
    let v = dir.open();
    assert_eq!(v.resolve("B"), Some("Sub/B.md".into()));
    assert_eq!(v.resolve("sub/b"), Some("Sub/B.md".into()));
    assert_eq!(v.resolve("Alpha"), Some("A.md".into()));
    assert_eq!(v.resolve("pic.png"), Some("pic.png".into()));
    assert_eq!(v.resolve("Nowhere"), None);
    assert_eq!(rels(&v.backlinks(Path::new("Sub/B.md"))), ["A.md", "C.md"]);
    // a note that links to itself is no backlink of it
    assert_eq!(rels(&v.backlinks(Path::new("A.md"))), ["C.md", "Sub/B.md"]);
    assert!(v.backlinks(Path::new("C.md")).is_empty());
    assert_eq!(rels(&v.backlinks(Path::new("pic.png"))), ["Sub/B.md"]);
    assert_eq!(
        v.outgoing(Path::new("A.md")),
        [
            ("B".to_string(), LinkTo::File(PathBuf::from("Sub/B.md"))),
            ("Nowhere".to_string(), LinkTo::Missing)
        ]
    );
    assert_eq!(v.note_link(Path::new("Sub/B.md")), "B");
    assert_eq!(v.link_to(Path::new("pic.png")), "pic.png");
    assert!(v.reads_as("Alpha", Path::new("A.md")) && !v.reads_as("Alpha", Path::new("C.md")));
}

/// A Markdown link to a folder means the `README.md` of that folder, as where git hosts the
/// vault; a folder without one is told as a folder, not as a note to make. Moving files
/// leaves such a link as it is written.
#[test]
fn a_markdown_link_to_a_folder_means_its_readme() {
    let text = "[one](01-team/) [two](02-context) [three](./03-empty/) [top](/) [gone](04-none/)";
    let dir = Dir::new(
        "folderlinks",
        &[
            ("README.md", text),
            ("01-team/README.md", "team"),
            ("02-context/readme.md", "[up](../) [side](../01-team)"),
            ("03-empty/Other.md", ""),
        ],
    );
    let mut v = dir.open();
    let (top, file) = (Path::new("README.md"), |p: &str| {
        LinkTo::File(PathBuf::from(p))
    });
    let folder = LinkTo::Folder(PathBuf::from("03-empty"));
    assert_eq!(
        v.outgoing(top),
        [
            ("01-team/".to_string(), file("01-team/README.md")),
            ("02-context".to_string(), file("02-context/readme.md")),
            ("03-empty".to_string(), folder),
            ("/".to_string(), file("README.md")),
            ("04-none".to_string(), LinkTo::Missing)
        ]
    );
    assert_eq!(
        v.outgoing(Path::new("02-context/readme.md")),
        [
            ("../".to_string(), file("README.md")),
            ("../01-team".to_string(), file("01-team/README.md"))
        ]
    );
    assert_eq!(
        rels(&v.backlinks(Path::new("01-team/README.md"))),
        ["02-context/readme.md", "README.md"]
    );
    // a click on one follows it to that file
    assert_eq!(
        v.url_link(top, "01-team/#people").as_deref(),
        Some("/01-team/README.md#people")
    );
    assert_eq!(
        (v.url_link(top, "03-empty/"), v.url_link(top, "04-none/")),
        (None, None)
    );
    // a note of that name next to the linking note comes first
    assert_eq!(
        v.link_index()
            .resolve_url(Path::new("03-empty/Other.md"), "../01-team"),
        Some("01-team/README.md".into())
    );
    // the folder is renamed: the link names a folder, not the file, and is not rewritten
    v.rename(Path::new("01-team"), "01-people", &mut ());
    assert!(
        v.note(top).unwrap().text.starts_with("[one](01-team/) "),
        "{}",
        v.note(top).unwrap().text
    );
}

#[test]
fn markdown_links_count_as_links_read_from_the_folder_of_their_note() {
    let text = "[up](../B.md#part) [same](My%20Note.md)\n![p](/pic.png) [far](C) [gone](./New.md)\n[web](https://x.org) [out](../../X.md) `[code](../D.md)`";
    let dir = Dir::new(
        "urls",
        &[
            ("Sub/A.md", text),
            ("Sub/My Note.md", ""),
            ("B.md", "b"),
            ("C.md", "c"),
            ("D.md", ""),
            ("pic.png", ""),
        ],
    );
    let mut v = dir.open();
    let a = Path::new("Sub/A.md");
    let to = |p: &str| Some(PathBuf::from(p));
    assert_eq!(
        v.targets(v.note(a).unwrap()),
        ["B.md", "Sub/My Note.md", "pic.png", "C.md"].map(PathBuf::from)
    );
    let file = |p: &str| LinkTo::File(PathBuf::from(p));
    assert_eq!(
        v.outgoing(a),
        [
            ("../B.md".to_string(), file("B.md")),
            ("My Note.md".to_string(), file("Sub/My Note.md")),
            ("/pic.png".to_string(), file("pic.png")),
            ("C".to_string(), file("C.md")),
            ("Sub/New.md".to_string(), LinkTo::Missing)
        ]
    );
    for linked in ["B.md", "Sub/My Note.md", "pic.png", "C.md"] {
        assert_eq!(
            rels(&v.backlinks(Path::new(linked))),
            ["Sub/A.md"],
            "{linked}"
        );
    }
    assert!(v.backlinks(Path::new("D.md")).is_empty());
    assert_eq!(
        v.link_lines(v.note(a).unwrap(), Path::new("pic.png")),
        ["![p](/pic.png) [far](C) [gone](./New.md)"]
    );
    // what a click on one follows: that very file and its section, or nothing of the vault
    assert_eq!(
        v.url_link(a, "../B.md#my%20part \"a title\"").as_deref(),
        Some("/B.md#my part")
    );
    assert_eq!(
        v.url_link(a, "<My Note.md>").and_then(|t| v.resolve(&t)),
        to("Sub/My Note.md")
    );
    assert_eq!(
        (
            v.url_link(a, "https://x.org"),
            v.url_link(a, "#part"),
            v.url_link(a, "./New.md")
        ),
        (None, None, None)
    );
    let ix = v.base_index();
    assert_eq!(
        ix.rows[ix.rel_index(a).unwrap()].links,
        [
            "B.md",
            "Sub/My Note.md",
            "pic.png",
            "C.md",
            "./New.md",
            "../../X.md"
        ]
    );
    drop(ix);
    // another program writes a link: it is one after the vault is read again
    dir.write("C.md", "now [b](B.md) links");
    v.rescan();
    assert_eq!(rels(&v.backlinks(Path::new("B.md"))), ["C.md", "Sub/A.md"]);
}

#[test]
fn unlinked_mentions_leave_out_the_note_and_the_notes_linking_to_it() {
    let dir = Dir::new(
        "mentions",
        &[
            ("Plan.md", "the plan itself"),
            ("Linked.md", "[[Plan]] the plan"),
            ("Named.md", "about the PLAN"),
            ("Other.md", "nothing"),
        ],
    );
    let v = dir.open();
    let found = v.unlinked_mentions(Path::new("Plan.md"), "Plan");
    assert_eq!(
        found
            .iter()
            .map(|i| rel_str(&v.notes[*i].rel))
            .collect::<Vec<_>>(),
        ["Named.md"]
    );
    // asked again for the same state of the vault: the same list, not worked out anew
    assert!(Rc::ptr_eq(
        &found,
        &v.unlinked_mentions(Path::new("Plan.md"), "Plan")
    ));
}

/// The unlinked mentions are searched for again only in the notes that changed, never in the
/// note they are of: typing into it searches nothing (PERFPLAN step 2.6). A note that comes to
/// name it, or to link to it (also through an alias it is given), is taken in or left out.
#[test]
fn unlinked_mentions_are_searched_again_only_in_other_notes_that_changed() {
    use crate::test_hooks::{NOTES_SEARCHED, VAULT_SCANS};
    let dir = Dir::new(
        "mentions-kept",
        &[
            ("Plan.md", "the plan itself"),
            ("Named.md", "about the PLAN"),
            ("Other.md", "nothing"),
            ("Later.md", "[[Draft]] links here"),
        ],
    );
    let mut v = dir.open();
    let plan = Path::new("Plan.md");
    let names = |v: &Vault| -> Vec<String> {
        v.unlinked_mentions(plan, "Plan")
            .iter()
            .map(|i| rel_str(&v.notes[*i].rel))
            .collect()
    };
    let count = || (VAULT_SCANS.get(), NOTES_SEARCHED.get());
    assert_eq!(names(&v), ["Named.md"]);
    let at = count();
    // typed into the note itself: nothing searched, the same list
    let found = v.unlinked_mentions(plan, "Plan");
    v.set_text(plan, "the plan itself, Plan and more".into());
    assert!(Rc::ptr_eq(&found, &v.unlinked_mentions(plan, "Plan")));
    assert_eq!(count(), at);
    // another note comes to name it: that note alone is searched
    v.set_text(Path::new("Other.md"), "a plan now".into());
    assert_eq!(names(&v), ["Named.md", "Other.md"]);
    assert_eq!(count(), (at.0, at.1 + 1));
    // it is given the alias another note links to, which leaves out that one, if it names it
    v.set_text(
        Path::new("Later.md"),
        "[[Draft]] links here, to the plan".into(),
    );
    assert_eq!(names(&v), ["Later.md", "Named.md", "Other.md"]);
    v.set_text(plan, "---\naliases: [Draft]\n---\nthe plan itself".into());
    assert_eq!(names(&v), ["Named.md", "Other.md"]);
    assert_eq!(count(), (at.0, at.1 + 2));
    // a note that came: searched; the list as a search from scratch has it
    dir.write("New.md", "plans");
    v.rescan();
    let kept = names(&v);
    assert_eq!(kept, ["Named.md", "New.md", "Other.md"]);
    // (asked for another note, then for this one again: searched from scratch)
    v.unlinked_mentions(Path::new("Other.md"), "Other");
    assert_eq!(names(&v), kept);
}

/// A search kept for its query is brought up to date note by note: an edit searches the note
/// edited again and no other, a note that comes is searched, one that goes is left out, and
/// what it holds is what a search from scratch finds (PERFPLAN step 2.5). A note with more
/// text than may be searched in a frame waits for a search on a thread, the others stay; a
/// search of the copy of the notes (on a thread) takes the edits made meanwhile the same way.
#[test]
fn a_kept_search_is_brought_up_to_date_note_by_note() {
    use crate::test_hooks::{NOTES_SEARCHED, VAULT_SCANS};
    let dir = Dir::new(
        "search-kept",
        &[
            ("Apple.md", "red"),
            ("B.md", "one apple\nno\nApple pie\napple tree\napple four"),
            ("C.md", "pear"),
        ],
    );
    let mut v = dir.open();
    let fresh = |v: &Vault| Found::of(v, Needle::new("apple")).notes().to_vec();
    let mut found = Found::of(&v, Needle::new("apple"));
    assert_eq!(found.query(), "apple");
    let shown: Vec<(String, Option<Vec<String>>)> = found
        .notes()
        .iter()
        .map(|s| (rel_str(&s.rel), s.lines.clone()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Apple.md".to_string(), Some(vec![])),
            (
                "B.md".to_string(),
                Some(vec![
                    "one apple".to_string(),
                    "Apple pie".into(),
                    "apple tree".into()
                ])
            ),
            ("C.md".to_string(), None),
        ]
    );
    assert_eq!(found.update(&v, usize::MAX), Update::Same);
    let at = (VAULT_SCANS.get(), NOTES_SEARCHED.get());
    v.set_text(Path::new("C.md"), "an apple".into());
    assert_eq!(found.update(&v, usize::MAX), Update::Notes(vec![2]));
    assert_eq!((VAULT_SCANS.get(), NOTES_SEARCHED.get()), (at.0, at.1 + 1));
    assert_eq!(found.update(&v, usize::MAX), Update::Same);
    assert_eq!(found.notes(), fresh(&v));
    // more than may be searched here: the note waits, as it was, for a search on a thread;
    // the others stay
    let at = (VAULT_SCANS.get(), NOTES_SEARCHED.get());
    v.set_text(Path::new("B.md"), "apple, no more".into());
    assert_eq!(found.update(&v, 0), Update::Notes(vec![1]));
    assert_eq!(found.waiting(), [1]);
    assert!(found.notes()[1].waiting());
    assert_eq!(
        found.notes()[1].lines.as_ref().map(Vec::len),
        Some(3),
        "as it was"
    );
    assert_eq!(
        (VAULT_SCANS.get(), NOTES_SEARCHED.get()),
        at,
        "nothing searched"
    );
    assert_eq!(
        found.update(&v, 0),
        Update::Same,
        "waits, not searched again"
    );
    let job = found.job(&v, &found.waiting());
    assert_eq!(
        NOTES_SEARCHED.get(),
        at.1 + 1,
        "the note, counted where begun"
    );
    assert_eq!(found.notes()[2], fresh(&v)[2]);
    let done = std::thread::spawn(move || job.run())
        .join()
        .unwrap()
        .unwrap();
    assert_eq!(found.take(done), [1]);
    assert!(found.waiting().is_empty());
    assert_eq!(found.notes(), fresh(&v));
    // what a search on a thread found of a text edited since is not taken
    v.set_text(Path::new("B.md"), "apple pie".into());
    assert_eq!(found.update(&v, 0), Update::Notes(vec![1]));
    let job = found.job(&v, &found.waiting());
    v.set_text(Path::new("B.md"), "no".into());
    assert_eq!(found.update(&v, 0), Update::Notes(vec![1]));
    assert_eq!(found.take(job.run().unwrap()), Vec::<usize>::new());
    assert_eq!(found.waiting(), [1]);
    assert_eq!(
        found.take(found.job(&v, &found.waiting()).run().unwrap()),
        [1]
    );
    assert_eq!(found.notes(), fresh(&v));
    let at = (VAULT_SCANS.get(), NOTES_SEARCHED.get());
    // a note came, one went
    dir.write("Ab.md", "APPLE");
    fs::remove_file(dir.0.join("Apple.md")).unwrap();
    let revs: Vec<u64> = v.notes.iter().map(|n| n.rev).collect();
    v.rescan();
    // (the scan reads again what it cannot be sure of: a file written in the last moments)
    let other = v.notes.iter().filter(|n| !revs.contains(&n.rev)).count();
    assert!(other >= 1, "the note that came");
    assert_eq!(found.update(&v, usize::MAX), Update::List);
    assert_eq!(found.notes(), fresh(&v));
    assert_eq!(
        NOTES_SEARCHED.get(),
        at.1 + other,
        "the notes read anew alone"
    );
    // searched on a thread from a copy, edited meanwhile: the edit is taken in
    let texts = v.texts(None);
    v.set_text(Path::new("C.md"), "pear".into());
    let again = v.texts(Some(texts.clone()));
    assert_eq!(
        (again.len(), again.shared(&texts)),
        (3, 2),
        "the edited note copied anew"
    );
    let job = SearchJob::new("apple", again);
    v.set_text(Path::new("B.md"), "no more".into());
    let mut done = std::thread::spawn(move || job.run())
        .join()
        .unwrap()
        .unwrap();
    assert_eq!(done.update(&v, usize::MAX), Update::Notes(vec![1]));
    assert_eq!(done.notes(), fresh(&v));
    // a job let go of stops
    let job = SearchJob::new("apple", v.texts(None));
    drop(job.wanted());
    assert!(job.run().is_none());
}

/// A search kept for one vault is not taken for another one of the same folder, opened after
/// its notes changed: its state (`Vault::made_from`) is no other vault's.
#[test]
fn a_search_is_not_taken_for_another_vault_of_the_same_folder() {
    let dir = Dir::new("search-two", &[("A.md", "apple"), ("B.md", "pear")]);
    let one = dir.open();
    let mut found = Found::of(&one, Needle::new("apple"));
    dir.write("A.md", "pear");
    dir.write("B.md", "apple");
    let two = dir.open();
    assert_ne!(found.update(&two, usize::MAX), Update::Same);
    assert_eq!(found.notes(), Found::of(&two, Needle::new("apple")).notes());
}

#[test]
fn search_finds_names_and_lines_and_is_made_anew_after_an_edit() {
    let dir = Dir::new(
        "search",
        &[
            ("Apple.md", "red"),
            ("B.md", "one apple\nno\nApple pie\napple tree\napple four"),
            ("C.md", "pear"),
        ],
    );
    let mut v = dir.open();
    let hits = v.search_hits("apple");
    let shown: Vec<(String, Vec<String>)> = hits
        .iter()
        .map(|(i, l)| (rel_str(&v.notes[*i].rel), l.clone()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Apple.md".to_string(), vec![]),
            (
                "B.md".to_string(),
                vec![
                    "one apple".to_string(),
                    "Apple pie".into(),
                    "apple tree".into()
                ]
            )
        ]
    );
    assert!(Rc::ptr_eq(&hits, &v.search_hits("apple")));
    let c = Path::new("C.md");
    v.note_mut(c).unwrap().text = "an apple".into();
    v.edited(c);
    assert_eq!(v.search_hits("apple").len(), 3);
}

/// The lines a search finds come with their numbers, all of them, from the same notes.
#[test]
fn search_lines_tell_where_each_hit_is() {
    let dir = Dir::new(
        "searchlines",
        &[
            ("Apple.md", "red"),
            ("B.md", "one apple\nno\n  Apple pie\napple tree\napple four"),
            ("C.md", "pear"),
        ],
    );
    let mut v = dir.open();
    let found = v.search_lines("apple");
    let shown: Vec<(String, Vec<(usize, String)>)> = found
        .iter()
        .map(|(i, l)| (rel_str(&v.notes[*i].rel), l.clone()))
        .collect();
    let b = vec![
        (0, "one apple".to_string()),
        (2, "Apple pie".into()),
        (3, "apple tree".into()),
        (4, "apple four".into()),
    ];
    assert_eq!(
        shown,
        [("Apple.md".to_string(), vec![]), ("B.md".to_string(), b)]
    );
    assert!(Rc::ptr_eq(&found, &v.search_lines("apple")));
    assert_eq!(
        found.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        v.search_hits("apple")
            .iter()
            .map(|(i, _)| *i)
            .collect::<Vec<_>>()
    );
    let c = Path::new("C.md");
    v.note_mut(c).unwrap().text = "pear\nan apple".into();
    v.edited(c);
    assert_eq!(v.search_lines("apple")[2].1, [(1, "an apple".to_string())]);
}

#[test]
fn tags_are_counted_in_lower_case() {
    let dir = Dir::new(
        "tags",
        &[
            ("A.md", "#Work #home"),
            ("B.md", "---\ntags: [work]\n---\n#work again"),
            ("C.md", "no tags"),
        ],
    );
    let v = dir.open();
    let tags: Vec<(String, usize)> = v.tags().iter().map(|(t, n)| (t.clone(), *n)).collect();
    assert_eq!(tags, [("#home".to_string(), 1), ("#work".to_string(), 2)]);
}

#[test]
fn names_and_tree_list_what_completion_and_the_file_list_show() {
    let dir = Dir::new(
        "names",
        &[
            ("Note.md", "---\naliases: [Nick]\n---\n# Head"),
            ("Sub/Deep.md", ""),
            ("Sub/a.png", ""),
        ],
    );
    let v = dir.open();
    assert_eq!(
        *v.link_names(),
        ["Note", "Nick", "Note#Head", "Deep", "a.png"]
    );
    let tree = v.tree();
    assert_eq!(tree[Path::new("")].folders, [PathBuf::from("Sub")]);
    assert_eq!(
        tree[Path::new("")].items,
        [("Note".to_string(), PathBuf::from("Note.md"), String::new())]
    );
    assert_eq!(
        tree[Path::new("Sub")].items,
        [
            (
                "a".to_string(),
                PathBuf::from("Sub/a.png"),
                "PNG".to_string()
            ),
            ("Deep".to_string(), "Sub/Deep.md".into(), String::new())
        ]
    );
    assert!(Rc::ptr_eq(&tree, &v.tree()) && Rc::ptr_eq(&v.link_names(), &v.link_names()));
}

#[test]
fn caches_stay_until_what_they_read_changes() {
    let dir = Dir::new("caches", &[("A.md", "[[B]]"), ("B.md", "b")]);
    let mut v = dir.open();
    let (links, back) = (v.link_index(), v.back_index());
    // an edit that changes no link, alias or heading keeps them
    let a = Path::new("A.md");
    v.note_mut(a).unwrap().text = "[[B]] more".into();
    let shape = v.note_mut(a).unwrap().reparse();
    v.edited(a);
    v.reshaped(shape);
    assert_eq!(shape, [false; 4]);
    assert!(Rc::ptr_eq(&links, &v.link_index()) && Rc::ptr_eq(&back, &v.back_index()));
    // one that changes a link makes the backlinks anew, and the link index stays
    v.note_mut(a).unwrap().text = "nothing".into();
    let shape = v.note_mut(a).unwrap().reparse();
    v.edited(a);
    v.reshaped(shape);
    assert!(Rc::ptr_eq(&links, &v.link_index()) && !Rc::ptr_eq(&back, &v.back_index()));
    assert!(v.backlinks(Path::new("B.md")).is_empty());
    // everything is made anew after the vault is read again
    v.changed_all();
    assert!(!Rc::ptr_eq(&links, &v.link_index()));
}

/// The lines that link are found once for a text of the linking note, kept for the notes
/// last asked for (`KEEP_TARGETS` of them) and found again for the one edited, or for all
/// where an alias may make a link mean another note.
#[test]
fn link_lines_are_kept_per_text_for_the_notes_last_asked_for() {
    let mut files = vec![
        ("A.md".to_string(), "[[B]] one\n[[B]] two".to_string()),
        ("C.md".to_string(), "[[B]] three".to_string()),
        ("B.md".to_string(), "b".to_string()),
    ];
    for i in 0..super::read::KEEP_TARGETS {
        files.push((format!("T{i}.md"), String::new()));
        files.push((format!("L{i}.md"), format!("[[T{i}]]")));
    }
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(f, t)| (f.as_str(), t.as_str()))
        .collect();
    let dir = Dir::new("kept-lines", &files);
    let mut v = dir.open();
    let (a, b, c) = (Path::new("A.md"), Path::new("B.md"), Path::new("C.md"));
    let found = |v: &Vault| {
        let before = crate::test_hooks::LINK_LINES.get();
        let lines: Vec<Vec<String>> = [a, c]
            .map(|n| {
                v.link_lines(v.note(n).unwrap(), b)
                    .iter()
                    .map(|l| l.to_string())
                    .collect()
            })
            .into();
        (lines, crate::test_hooks::LINK_LINES.get() - before)
    };
    let both = |one: &str, three: &str| {
        vec![
            vec![one.to_string(), "[[B]] two".to_string()],
            vec![three.to_string()],
        ]
    };
    assert_eq!(found(&v), (both("[[B]] one", "[[B]] three"), 2));
    assert_eq!(found(&v), (both("[[B]] one", "[[B]] three"), 0));
    v.set_text(a, "[[B]] uno\n[[B]] two".into());
    assert_eq!(found(&v), (both("[[B]] uno", "[[B]] three"), 1));
    // an alias of B: the line of C that names it is one now, C unchanged
    v.set_text(c, "[[B]] three\n[[Bee]] four".into());
    found(&v);
    v.set_text(b, "---\naliases: [Bee]\n---\nb".into());
    let (lines, extracted) = found(&v);
    assert_eq!(lines[1], ["[[B]] three", "[[Bee]] four"]);
    assert_eq!(extracted, 2);
    // as many other notes asked for as are kept: B's lines are let go of
    for i in 0..super::read::KEEP_TARGETS - 1 {
        let l = v.note(Path::new(&format!("L{i}.md"))).unwrap();
        v.link_lines(l, Path::new(&format!("T{i}.md")));
    }
    assert_eq!(found(&v).1, 0);
    for i in 0..super::read::KEEP_TARGETS {
        let l = v.note(Path::new(&format!("L{i}.md"))).unwrap();
        v.link_lines(l, Path::new(&format!("T{i}.md")));
    }
    assert_eq!(found(&v).1, 2);
}

#[test]
fn rescan_picks_up_new_and_gone_files_and_keeps_a_pending_edit() {
    let dir = Dir::new("rescan", &[("A.md", "a"), ("B.md", "[[New]]")]);
    let mut v = dir.open();
    assert_eq!(v.resolve("New"), None);
    let names = v.link_names();
    dir.write("New.md", "new");
    dir.write("Sub/pic.png", "");
    fs::remove_file(dir.0.join("A.md")).unwrap();
    // an edit not on disk yet survives, here also of a note whose file is gone
    v.note_mut(Path::new("A.md")).unwrap().text = "edited".into();
    v.dirty.insert("A.md".into(), Instant::now());
    assert_eq!(v.rescan(), None);
    assert_eq!(
        v.notes.iter().map(|n| rel_str(&n.rel)).collect::<Vec<_>>(),
        ["A.md", "B.md", "New.md"]
    );
    assert_eq!(v.note(Path::new("A.md")).unwrap().text, "edited");
    assert_eq!(
        (v.files.clone(), v.folders.clone()),
        (
            vec![PathBuf::from("Sub/pic.png")],
            vec![PathBuf::from("Sub")]
        )
    );
    assert_eq!(v.resolve("New"), Some("New.md".into()));
    assert_eq!(rels(&v.backlinks(Path::new("New.md"))), ["B.md"]);
    assert!(
        !Rc::ptr_eq(&names, &v.link_names()) && v.link_names().contains(&"pic.png".to_string())
    );
}

#[test]
fn reset_forgets_the_vault_that_was_open() {
    let (one, two) = (
        Dir::new("reset-one", &[("A.md", "[[B]]"), ("B.md", "")]),
        Dir::new("reset-two", &[("A.md", "other")]),
    );
    let mut v = one.open();
    v.written
        .insert("A.md".into(), ("[[B]]".into(), Instant::now()));
    v.conflicts.push("A.md".into());
    v.reset(two.0.clone());
    assert!(v.notes.is_empty() && v.written.is_empty() && v.conflicts.is_empty());
    v.rescan();
    assert_eq!(v.note(Path::new("A.md")).unwrap().text, "other");
    assert!(v.resolve("B").is_none() && v.backlinks(Path::new("B.md")).is_empty());
}

#[test]
fn base_index_reads_only_the_rows_of_edited_notes() {
    let dir = Dir::new(
        "bases",
        &[
            ("A.md", "---\nstatus: open\n---\n#t [[B]]"),
            ("B.md", "b"),
            ("pic.png", "12345"),
        ],
    );
    let mut v = dir.open();
    let before = BASE_INDEX_ROWS.get();
    let ix = v.base_index();
    assert_eq!(BASE_INDEX_ROWS.get() - before, 2);
    assert_eq!(
        ix.rows.iter().map(|r| rel_str(&r.rel)).collect::<Vec<_>>(),
        ["A.md", "B.md", "pic.png"]
    );
    assert_eq!(
        (ix.rows[0].tags.clone(), ix.rows[0].links.clone()),
        (vec!["#t".to_string()], vec!["B".to_string()])
    );
    assert_eq!(ix.rows[0].source.len(), 1);
    assert_eq!((ix.rows[2].ext.as_str(), ix.rows[2].size), ("png", 5.0));
    assert!(std::sync::Arc::ptr_eq(&ix, &v.base_index()));
    drop(ix);
    let b = Path::new("B.md");
    v.note_mut(b).unwrap().text = "#new".into();
    v.note_mut(b).unwrap().reparse();
    v.edited(b);
    let before = BASE_INDEX_ROWS.get();
    let ix = v.base_index();
    assert_eq!(BASE_INDEX_ROWS.get() - before, 1);
    assert_eq!(ix.rows[1].tags, ["#new"]);
    drop(ix);
    // a file that is no note changed: only its row is read anew, from what is known of it
    let pic = Path::new("pic.png");
    std::fs::write(dir.0.join(pic), "1234567").unwrap();
    v.restat(pic);
    v.file_changed(pic);
    let before = BASE_INDEX_ROWS.get();
    let ix = v.base_index();
    assert_eq!(BASE_INDEX_ROWS.get() - before, 0);
    assert_eq!(ix.rows[2].size, 7.0);
}

/// An edit that changes nothing of a note's row (text typed into its body) leaves the index
/// of Bases the same one, by its stamp: what was computed from it stands. One that changes a
/// property gives another.
#[test]
fn an_edit_that_changes_no_row_keeps_the_index() {
    let dir = Dir::new(
        "same-row",
        &[("A.md", "---\nstatus: open\n---\nbody"), ("B.md", "b")],
    );
    let mut v = dir.open();
    let a = Path::new("A.md");
    let edit = |v: &mut Vault, text: &str| {
        v.note_mut(a).unwrap().text = text.into();
        v.note_mut(a).unwrap().reparse();
        v.edited(a);
    };
    let stamp = v.base_index().stamp();
    edit(&mut v, "---\nstatus: open\n---\nbody, longer");
    let ix = v.base_index();
    assert_eq!(ix.stamp(), stamp);
    drop(ix);
    edit(&mut v, "---\nstatus: done\n---\nbody, longer");
    let ix = v.base_index();
    assert_ne!(ix.stamp(), stamp);
    assert_eq!(ix.rows[0].source[0].0, "status");
    assert_eq!(
        format!("{:?}", ix.rows[0].props[0].1),
        format!("{:?}", crate::bases::prop_value("done", false))
    );
}

/// A note given an alias another note's Markdown link names: that link means the note now,
/// in the row of the other note too (the whole index is read anew, not only the edited row).
#[test]
fn an_alias_given_reaches_the_links_of_other_notes() {
    let dir = Dir::new("alias-row", &[("A.md", "[x](Nick)"), ("B.md", "b")]);
    let mut v = dir.open();
    let links = |v: &Vault| v.base_index().rows[0].links.clone();
    let before = links(&v);
    v.set_text(Path::new("B.md"), "---\naliases: [Nick]\n---\nb".into());
    assert_ne!(links(&v), before);
}

/// The index of Bases read on another thread (`index_job`) is what `base_index` reads, and is
/// kept with the edits of notes and files made while it was read (their rows read anew);
/// where a file came or went meanwhile, another reading was begun since, or an index was
/// made meanwhile, it is not.
#[test]
fn an_index_read_on_a_thread_takes_the_edits_made_meanwhile() {
    let dir = Dir::new(
        "index-job",
        &[
            ("A.md", "---\nstatus: open\n---\nbody"),
            ("B.md", "b"),
            ("pic.png", "12345"),
        ],
    );
    let mut v = dir.open();
    let whole = v.base_index();
    let rows = |ix: &crate::bases::expr::Index| {
        ix.rows
            .iter()
            .map(|r| format!("{} {:?} {:?} {}", r.path, r.source, r.tags, r.size))
            .collect::<Vec<_>>()
    };
    let job = v.index_job();
    assert!(v.base_index_ready().is_none(), "none while it is read");
    let ticket = job.ticket();
    let read = std::thread::spawn(move || job.run()).join().unwrap();
    assert_eq!(rows(&read), rows(&whole));
    drop(whole);
    // an edit while it was read
    let b = Path::new("B.md");
    v.note_mut(b).unwrap().text = "#new".into();
    v.note_mut(b).unwrap().reparse();
    v.edited(b);
    v.take_index(ticket, read);
    let ix = v.base_index_ready().expect("kept");
    assert_eq!(ix.rows[1].tags, ["#new"]);
    drop(ix);
    // a file that is no note changed while it was read: its row is read anew
    let job = v.index_job();
    let ticket = job.ticket();
    let pic = Path::new("pic.png");
    std::fs::write(dir.0.join(pic), "1234567").unwrap();
    v.restat(pic);
    v.file_changed(pic);
    v.take_index(ticket, job.run());
    assert_eq!(v.base_index_ready().expect("kept").rows[2].size, 7.0);
    // a file added while it was read: let go of
    let job = v.index_job();
    let ticket = job.ticket();
    v.files.push("other.pdf".into());
    v.take_index(ticket, job.run());
    assert!(v.base_index_ready().is_none());
    v.files.pop();
    // of two readings begun, only the last is taken, whichever ends first
    let (first, last) = (v.index_job(), v.index_job());
    let (t1, t2) = (first.ticket(), last.ticket());
    v.take_index(t1, first.run());
    assert!(
        v.base_index_ready().is_none(),
        "an earlier one is not taken"
    );
    v.take_index(t2, last.run());
    assert!(v.base_index_ready().is_some());
    // an index made meanwhile is kept, not the one read
    let job = v.index_job();
    let ticket = job.ticket();
    let meanwhile = v.base_index();
    v.take_index(ticket, job.run());
    assert!(std::sync::Arc::ptr_eq(
        &meanwhile,
        &v.base_index_ready().unwrap()
    ));
}

/// The index of Bases takes the size and times of each file from what the vault knows of it
/// (`file_facts`: the scan, a save here, a report of the watcher), and asks the disk nothing
/// when it is made (PERFPLAN step 1.3). Each change brings the new ones.
#[test]
fn the_index_takes_file_times_from_what_the_vault_knows() {
    use crate::test_hooks::Work;
    let dir = Dir::new("facts", &[("A.md", "a"), ("pic.png", "12345")]);
    let mut v = dir.open();
    let on_disk = |rel: &str| crate::note::FileFacts::read(&dir.0.join(rel));
    let (a, pic) = (Path::new("A.md"), Path::new("pic.png"));
    assert_eq!(v.file_facts(a), on_disk("A.md"));
    assert_eq!(v.file_facts(pic), on_disk("pic.png"));
    let mtime = |ix: &crate::bases::expr::Index, i: usize| ix.rows[i].mtime;
    let before = Work::now();
    let ix = v.base_index();
    assert_eq!(before.since().file_calls(), 0);
    let time = |rel: &str| crate::bases::to_datetime(Ok(on_disk(rel).unwrap().modified.unwrap()));
    assert_eq!((ix.rows[0].size, mtime(&ix, 0)), (1.0, time("A.md")));
    assert_eq!((ix.rows[1].size, mtime(&ix, 1)), (5.0, time("pic.png")));
    drop(ix);
    // a save here: what is known of the file is what it is after the write
    assert!(v.write_checked(a, "a longer text", true).0);
    assert_eq!(v.file_facts(a), on_disk("A.md"));
    let before = Work::now();
    let ix = v.base_index();
    assert_eq!(before.since().file_calls(), 0);
    assert_eq!(ix.rows[0].size, 13.0);
    drop(ix);
    // a report of the watcher: so for a file that is no note
    fs::write(dir.0.join(pic), "1234567").unwrap();
    let (rescan, fx) = v.outside_change(pic, &mut ());
    assert!(!rescan);
    assert_eq!(fx, [Effect::FileChanged(pic.into())]);
    assert_eq!(v.file_facts(pic).map(|f| f.size), Some(7));
    assert_eq!(v.base_index().rows[1].size, 7.0);
}

/// A rescan tells of the files that are no notes and changed on disk since the scan before
/// (`Effect::FileChanged`), not of those that did not; a reread (`forget_stamps`) of all.
/// "Reload from disk" in a conflict looks at the file again too.
#[test]
fn a_rescan_tells_of_the_files_that_changed() {
    let dir = Dir::new(
        "restated",
        &[("A.md", "a"), ("same.csv", "1,2"), ("L.base", "views: []")],
    );
    let mut v = dir.open();
    let told = |fx: Vec<Effect>| -> Vec<PathBuf> {
        fx.into_iter()
            .filter_map(|e| match e {
                Effect::FileChanged(rel) => Some(rel),
                _ => None,
            })
            .collect()
    };
    assert_eq!(told(v.refresh(&mut ())), Vec::<PathBuf>::new());
    dir.write("L.base", "views:\n  - type: table\n    name: T\n");
    assert_eq!(told(v.refresh(&mut ())), [PathBuf::from("L.base")]);
    assert_eq!(told(v.refresh(&mut ())), Vec::<PathBuf>::new(), "told once");
    v.forget_stamps();
    assert_eq!(
        told(v.refresh(&mut ())),
        [PathBuf::from("L.base"), PathBuf::from("same.csv")]
    );
    // a conflict answered with the version on disk: what is known of the file is its own
    let a = Path::new("A.md");
    let _ = v.add_conflict(a);
    dir.write("A.md", "changed elsewhere, and longer");
    let _ = v.answer_conflict(a, true, &mut ());
    assert_eq!(
        v.file_facts(a),
        crate::note::FileFacts::read(&dir.0.join("A.md"))
    );
    assert_eq!(v.base_index().rows[0].size, 29.0);
}

/// A canvas or base that no tab holds and that changed on disk is told of as a file that
/// changed (`Effect::FileChanged`): what shows it embedded in a note reads it anew.
#[test]
fn a_changed_base_no_tab_holds_is_told_of() {
    let dir = Dir::new(
        "embedded-base",
        &[("A.md", "![[L.base]]"), ("L.base", "views: []")],
    );
    let mut v = dir.open();
    dir.write("L.base", "views:\n  - type: table\n    name: T\n");
    let l = Path::new("L.base");
    assert_eq!(
        v.outside_change(l, &mut ()),
        (false, vec![Effect::FileChanged(l.into())])
    );
}

/// A folder linked back into what holds it ends the scan there; one linked to another
/// place is read as before, also twice when two links lead to it.
#[cfg(unix)]
#[test]
fn scan_leaves_out_folders_linked_into_a_loop() {
    use std::os::unix::fs::symlink;
    let base = crate::test_hooks::TestDir::named("notesvault-scan-loop-test");
    let (dir, out) = (base.join("Vault"), base.join("Outside"));
    fs::create_dir_all(dir.join("A/Deep")).unwrap();
    fs::create_dir_all(dir.join("B")).unwrap();
    fs::create_dir_all(out.join("In")).unwrap();
    fs::write(dir.join("A/Deep/N.md"), "n").unwrap();
    fs::write(dir.join("B/M.md"), "m").unwrap();
    fs::write(out.join("In/O.md"), "o").unwrap();
    symlink(&dir, dir.join("A/Deep/Root")).unwrap(); // up to the vault
    symlink("..", dir.join("A/Deep/Up")).unwrap(); // up to the folder above
    symlink(dir.join("B"), dir.join("A/ToB")).unwrap(); // A and B lead to each other
    symlink(dir.join("A"), dir.join("B/ToA")).unwrap();
    symlink(&out, dir.join("Linked")).unwrap(); // no loop: outside, twice, and back in from there
    symlink(&out, dir.join("Linked2")).unwrap();
    symlink(&dir, out.join("In/Back")).unwrap();
    let v = Vault::open(dir.clone());
    let mut notes: Vec<String> = v.notes.iter().map(|n| rel_str(&n.rel)).collect();
    notes.sort();
    assert_eq!(
        notes,
        [
            "A/Deep/N.md",
            "A/ToB/M.md",
            "B/M.md",
            "B/ToA/Deep/N.md",
            "Linked/In/O.md",
            "Linked2/In/O.md"
        ]
    );
    let mut folders: Vec<String> = v.folders.iter().map(|f| rel_str(f)).collect();
    folders.sort();
    assert_eq!(
        folders,
        [
            "A",
            "A/Deep",
            "A/ToB",
            "B",
            "B/ToA",
            "B/ToA/Deep",
            "Linked",
            "Linked/In",
            "Linked2",
            "Linked2/In"
        ]
    );
}

#[test]
fn rescan_checks_each_note_at_most_once_against_saved_baselines() {
    let mut notes: Vec<_> = (0..64)
        .map(|i| Note::new(format!("Note-{i}.md").into(), "saved".into()))
        .collect();
    let mut written: HashMap<_, _> = notes
        .iter()
        .step_by(4)
        .map(|n| (n.rel.clone(), (n.text.clone(), Instant::now())))
        .collect();
    notes[0].text = "external edit".into();

    let visits = std::cell::Cell::new(0);
    reconcile_saved_notes(
        &mut written,
        notes.iter().inspect(|_| visits.set(visits.get() + 1)),
    );

    for (i, n) in notes.iter().enumerate() {
        assert_eq!(
            written.contains_key(&n.rel),
            i != 0 && i % 4 == 0,
            "{}",
            n.rel.display()
        );
    }
    assert!(
        visits.get() <= notes.len(),
        "examined {} notes for {} scanned notes",
        visits.get(),
        notes.len()
    );
}

/// What stands in a fenced block is no heading and no tag, whatever sign fences it: tildes,
/// and a longer fence with a shorter one inside. What follows the closing line is read again.
#[test]
fn fenced_code_gives_no_headings_and_no_tags() {
    for text in [
        "~~~\n# Example #demo\n~~~\n# Real #tag",
        "````md\n```\n# Example #demo\n```\n# Still #demo\n````\n# Real #tag",
        "```\n# Example #demo\n~~~\n``` x\n```\n# Real #tag",
    ] {
        let n = Note::new(PathBuf::from("N.md"), text.to_string());
        assert_eq!(
            n.headings
                .iter()
                .map(|(_, h, _)| h.as_str())
                .collect::<Vec<_>>(),
            ["Real #tag"],
            "{text}"
        );
        assert_eq!(n.tags, ["#tag"], "{text}");
        let lines: Vec<&str> = text.split('\n').collect();
        let real = lines.len() - 1;
        assert_eq!(crate::md::foldable(&lines), [0usize; 0], "{text}");
        assert_eq!(
            (
                crate::md::section(&lines, "Real #tag"),
                crate::md::section(&lines, "Example #demo")
            ),
            (Some((real, real + 1)), None),
            "{text}"
        );
        assert_eq!(
            crate::md::blocks(&lines),
            [(0, real), (real, real + 1)],
            "{text}"
        );
        assert_eq!(
            crate::md::source_marks(text, 0..lines.len())
                .iter()
                .filter(|m| m.3 != crate::md::Mark::Code)
                .map(|m| m.0)
                .collect::<Vec<_>>(),
            [real],
            "{text}"
        );
        assert_eq!(
            crate::md::slides_of(&text.replace("# Example", "---")).len(),
            1,
            "{text}"
        );
    }
}
