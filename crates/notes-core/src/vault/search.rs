//! Searching the notes for a text, case aside: the query as it is matched (`Needle`), what a
//! search found in each note (`Found`), kept and brought up to date note by note
//! (`Found::update`), and a search of the whole vault on another thread (`SearchJob`, with
//! the copy of the notes it reads, `Texts`).
use super::Vault;
use crate::note::Note;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A query (in lower case) as it is looked for in a text: whether `text.to_lowercase()`
/// contains it, found without that copy of the text. The characters of the text are
/// lowered one by one (`char::to_lowercase`), which is what `str::to_lowercase` does to
/// every character but `Σ`, whose lower case depends on the letters around it: a text that
/// has one is lowered whole as before. A query in ASCII is looked for byte by byte in a
/// text where no character lowers to ASCII but ASCII itself (`K`, the Kelvin sign, and `İ`
/// do: see `in_text`).
#[derive(Clone, Debug)]
pub struct Needle {
    query: String,
    /// its characters, and for each the length of the longest proper prefix of the query up
    /// to it that is also a suffix there (Knuth–Morris–Pratt)
    chars: Vec<char>,
    fail: Vec<usize>,
}

impl Needle {
    /// The needle of `query`, which is taken as it is (the callers lower it: a letter in
    /// upper case is never found, as before).
    pub fn new(query: &str) -> Needle {
        let chars: Vec<char> = query.chars().collect();
        let mut fail = vec![0; chars.len()];
        let mut k = 0;
        for i in 1..chars.len() {
            while k > 0 && chars[i] != chars[k] {
                k = fail[k - 1];
            }
            if chars[i] == chars[k] {
                k += 1;
            }
            fail[i] = k;
        }
        Needle {
            query: query.to_string(),
            chars,
            fail,
        }
    }

    /// The query.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Whether `text`, in lower case, contains the query: `text.to_lowercase().contains(q)`.
    pub fn in_text(&self, text: &str) -> bool {
        if self.chars.is_empty() {
            return true;
        }
        let ascii = self.query.is_ascii();
        if text.is_ascii() {
            return ascii && self.in_ascii(text.as_bytes());
        }
        if text.contains('Σ') {
            // (its lower case is `ς` or `σ` by the letters around it: as `str::to_lowercase`)
            return text.to_lowercase().contains(&self.query);
        }
        // (no other character lowers to ASCII but these two: an ASCII query in a text
        // without them is matched by its ASCII bytes alone, which no other character's
        // bytes are)
        if ascii && !text.contains('\u{130}') && !text.contains('\u{212A}') {
            return self.in_ascii(text.as_bytes());
        }
        self.in_chars(text)
    }

    /// The query (ASCII) in `bytes`, each in lower case: once over them (Knuth–Morris–Pratt,
    /// the query's characters being its bytes).
    fn in_ascii(&self, bytes: &[u8]) -> bool {
        let q = self.query.as_bytes();
        let (mut at, mut k) = (0, 0);
        while at < bytes.len() {
            if k == 0 {
                // (nothing of the query begun: on to where its first byte is)
                let p = bytes[at..]
                    .iter()
                    .position(|b| b.to_ascii_lowercase() == q[0]);
                #[cfg(test)]
                STEPS.set(STEPS.get() + p.map_or(bytes.len() - at, |p| p + 1));
                match p {
                    Some(p) => at += p,
                    None => return false,
                }
            }
            let b = bytes[at].to_ascii_lowercase();
            while k > 0 && q[k] != b {
                #[cfg(test)]
                STEPS.set(STEPS.get() + 1);
                k = self.fail[k - 1];
            }
            #[cfg(test)]
            STEPS.set(STEPS.get() + 1);
            if q[k] == b {
                k += 1;
                if k == q.len() {
                    return true;
                }
            }
            at += 1;
        }
        false
    }

    /// The query in the characters of `text`, each lowered.
    fn in_chars(&self, text: &str) -> bool {
        let q = &self.chars;
        let mut k = 0;
        for c in text.chars().flat_map(char::to_lowercase) {
            while k > 0 && q[k] != c {
                k = self.fail[k - 1];
            }
            if q[k] == c {
                k += 1;
                if k == q.len() {
                    return true;
                }
            }
        }
        false
    }
}

/// What the search panel shows of a note that a search finds: its first three lines that
/// have the query, as they are shown (trimmed, at most 140 characters). None where neither
/// its name nor a line of it has the query; no lines where only its name has it.
pub fn note_lines(needle: &Needle, name: &str, text: &str) -> Option<Vec<String>> {
    // (a line that has the query is in a text that has it: one pass where none has it)
    let lines: Vec<String> = if needle.in_text(text) {
        text.lines()
            .filter(|l| needle.in_text(l))
            .take(3)
            .map(|l| l.trim().chars().take(140).collect())
            .collect()
    } else {
        vec![]
    };
    (!lines.is_empty() || needle.in_text(name)).then_some(lines)
}

/// One note of the vault as a search saw it (`Found`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// its path in the vault
    pub rel: PathBuf,
    /// the text it had (`Note::rev`)
    rev: u64,
    /// its name
    pub name: String,
    /// what the panel shows of it (`note_lines`), None where it was not found; while it is
    /// `waiting`, what it was of the text before
    pub lines: Option<Vec<String>>,
    /// its text (of `rev`) is still to be searched, on another thread (`Found::job`)
    waiting: bool,
}

impl Seen {
    fn note(needle: &Needle, n: &Note) -> Seen {
        Seen {
            rel: n.rel.clone(),
            rev: n.rev,
            name: n.name.clone(),
            lines: note_lines(needle, &n.name, &n.text),
            waiting: false,
        }
    }

    /// The text it is of (`Note::rev`).
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Whether its text is still to be searched (on another thread): what it shows of the
    /// note is not of its text.
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// `note`, searched again where a search was kept (`Found::update`), if its text fits
    /// into `budget` (bytes; taken from it); else it waits to be searched, showing what it
    /// was (`was`, of the same note) meanwhile.
    fn again(needle: &Needle, n: &Note, was: Option<Seen>, budget: &mut usize) -> Seen {
        if n.text.len() <= *budget {
            *budget -= n.text.len();
            #[cfg(any(test, feature = "test-hooks"))]
            crate::test_hooks::bump(&crate::test_hooks::NOTES_SEARCHED);
            return Seen::note(needle, n);
        }
        Seen {
            rel: n.rel.clone(),
            rev: n.rev,
            name: n.name.clone(),
            lines: was.and_then(|w| w.lines),
            waiting: true,
        }
    }
}

/// What a search for a query found: every note of the vault as it saw it, in the order of
/// the vault (`Vault::notes`). Kept for its query, and brought up to date with the notes
/// changed since (`update`), not searched again. As large as the vault has notes, with at
/// most three lines of 140 characters for each note found.
#[derive(Clone, Debug)]
pub struct Found {
    needle: Needle,
    notes: Vec<Seen>,
    /// the state of the vault it was last brought up to date with
    made: Option<super::Made>,
}

/// What `Found::update` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// nothing changed
    Same,
    /// the notes at these places of `Found::notes` were searched again (or wait to be), the
    /// others stand where they stood
    Notes(Vec<usize>),
    /// the list of notes is another one (a note came, went or was renamed): what was found
    /// of each note that did not change is kept, the others were searched again (or wait to
    /// be)
    List,
}

impl Found {
    /// Search every note of `v` for the query of `needle`, here and now.
    pub fn of(v: &Vault, needle: Needle) -> Found {
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
        let notes = v.notes().iter().map(|n| Seen::note(&needle, n)).collect();
        Found {
            needle,
            notes,
            made: Some(v.made_from()),
        }
    }

    /// The query.
    pub fn query(&self) -> &str {
        self.needle.query()
    }

    /// Every note as the search saw it, in the order of the vault.
    pub fn notes(&self) -> &[Seen] {
        &self.notes
    }

    /// Bring it up to date with the notes of `v`: each note whose text or path is another
    /// one than the search saw is searched again, and one that came is searched; one that
    /// went is left out. Notes are searched here up to `up_to` bytes of their text, in the
    /// order of the vault; the others that changed wait to be searched on another thread
    /// (`Seen::waiting`, `job`).
    pub fn update(&mut self, v: &Vault, up_to: usize) -> Update {
        let made = v.made_from();
        if self.made == Some(made) {
            return Update::Same;
        }
        let notes = v.notes();
        let same = |n: &Note, s: &Seen| n.rel == s.rel && n.rev == s.rev;
        let update = if notes.len() == self.notes.len()
            && notes.iter().zip(&self.notes).all(|(n, s)| n.rel == s.rel)
        {
            let changed: Vec<usize> = (0..notes.len())
                .filter(|i| !same(&notes[*i], &self.notes[*i]))
                .collect();
            let mut budget = up_to;
            for i in &changed {
                let was = std::mem::take(&mut self.notes[*i]);
                self.notes[*i] = Seen::again(&self.needle, &notes[*i], Some(was), &mut budget);
            }
            if changed.is_empty() {
                Update::Same
            } else {
                Update::Notes(changed)
            }
        } else {
            let had: HashMap<&Path, usize> = self
                .notes
                .iter()
                .enumerate()
                .map(|(i, s)| (s.rel.as_path(), i))
                .collect();
            // (where each note stands in what was found, if it is there with the same text)
            let kept: Vec<Option<usize>> = notes
                .iter()
                .map(|n| {
                    had.get(n.rel.as_path())
                        .copied()
                        .filter(|i| same(n, &self.notes[*i]))
                })
                .collect();
            // (the place of each note in what was found, whatever its text)
            let was: Vec<Option<usize>> = notes
                .iter()
                .map(|n| had.get(n.rel.as_path()).copied())
                .collect();
            let mut old: Vec<Option<Seen>> = std::mem::take(&mut self.notes)
                .into_iter()
                .map(Some)
                .collect();
            let mut budget = up_to;
            self.notes = kept
                .into_iter()
                .zip(was)
                .zip(notes)
                .map(|((kept, was), n)| match kept.and_then(|i| old[i].take()) {
                    Some(seen) => seen,
                    None => {
                        let was = was.and_then(|i| old[i].take());
                        Seen::again(&self.needle, n, was, &mut budget)
                    }
                })
                .collect();
            Update::List
        };
        self.made = Some(made);
        update
    }
}

impl Found {
    /// The notes that wait to be searched (`Seen::waiting`): where they stand in `notes`.
    pub fn waiting(&self) -> Vec<usize> {
        (0..self.notes.len())
            .filter(|i| self.notes[*i].waiting)
            .collect()
    }

    /// A search of the notes at `at` in `notes` (of those that wait: `waiting`) for another
    /// thread, with a copy of their texts from `v` (with which it is up to date: `update`).
    /// Its result goes in with `take`. Counted where it is begun, a note searched each.
    pub fn job(&self, v: &Vault, at: &[usize]) -> SearchJob {
        let texts = at
            .iter()
            .copied()
            .map(|i| {
                #[cfg(any(test, feature = "test-hooks"))]
                crate::test_hooks::bump(&crate::test_hooks::NOTES_SEARCHED);
                let n = &v.notes()[i];
                Arc::new(NoteText {
                    rel: n.rel.clone(),
                    rev: n.rev,
                    name: n.name.clone(),
                    text: n.text.clone(),
                })
            })
            .collect();
        SearchJob {
            needle: self.needle.clone(),
            texts: Texts(Arc::new(texts)),
            wanted: Arc::new(AtomicBool::new(true)),
        }
    }

    /// What a `job` found: each note that still waits with the text it searched takes it.
    /// Where they stand in `notes`.
    pub fn take(&mut self, done: Found) -> Vec<usize> {
        let waiting: HashMap<(PathBuf, u64), usize> = self
            .waiting()
            .into_iter()
            .map(|i| ((self.notes[i].rel.clone(), self.notes[i].rev), i))
            .collect();
        let mut took = vec![];
        for seen in done.notes {
            if let Some(i) = waiting.get(&(seen.rel.clone(), seen.rev)) {
                self.notes[*i] = seen;
                took.push(*i);
            }
        }
        took.sort_unstable();
        took
    }
}

/// A note as a search on another thread reads it (`Texts`).
#[derive(Debug)]
struct NoteText {
    rel: PathBuf,
    rev: u64,
    name: String,
    text: String,
}

/// The notes of the vault as a search on another thread reads them (`SearchJob`): a copy,
/// shared. Copied whole once (`Vault::texts`), then only the notes changed since: the copy
/// kept takes the others along. As large as the text of the notes of the vault.
#[derive(Clone, Debug, Default)]
pub struct Texts(Arc<Vec<Arc<NoteText>>>);

impl Texts {
    /// How many notes it holds.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether it holds none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What `Vault::search_lines` gives for `q` (lower case), of these notes: for another
    /// thread. Counted as a search of the vault where it is begun (the caller's).
    pub fn search_lines(&self, q: &str) -> super::SearchLines {
        super::read::lines_of(q, self.0.iter().map(|t| (&*t.name, &*t.text)))
    }

    /// The path of the note at `i`, of those it holds in their order.
    pub fn rel(&self, i: usize) -> Option<&Path> {
        self.0.get(i).map(|t| t.rel.as_path())
    }

    /// How many of its notes are the very copies `other` holds (not copied again).
    #[cfg(test)]
    pub(super) fn shared(&self, other: &Texts) -> usize {
        self.0
            .iter()
            .filter(|t| other.0.iter().any(|o| Arc::ptr_eq(t, o)))
            .count()
    }
}

impl Vault {
    /// The notes as they are now, for a search on another thread (`SearchJob`): what of
    /// `kept` (a copy made before) is still so (the same path and text) is taken along, the
    /// rest copied.
    pub fn texts(&self, kept: Option<Texts>) -> Texts {
        let kept = kept.unwrap_or_default();
        let had: HashMap<(&Path, u64), &Arc<NoteText>> = kept
            .0
            .iter()
            .map(|t| ((t.rel.as_path(), t.rev), t))
            .collect();
        Texts(Arc::new(
            self.notes
                .iter()
                .map(|n| match had.get(&(n.rel.as_path(), n.rev)) {
                    Some(t) => Arc::clone(t),
                    None => Arc::new(NoteText {
                        rel: n.rel.clone(),
                        rev: n.rev,
                        name: n.name.clone(),
                        text: n.text.clone(),
                    }),
                })
                .collect(),
        ))
    }
}

/// A search of the whole vault, to be run on another thread (`run`): the query, and the
/// notes as they were when it was begun (`Vault::texts`). What it finds is brought up to
/// date with the vault by `Found::update` once it is back (the notes edited meanwhile).
pub struct SearchJob {
    needle: Needle,
    texts: Texts,
    wanted: Arc<AtomicBool>,
}

impl SearchJob {
    /// A search for `query` in `texts`. Counted where it is begun, as a search of the vault.
    pub fn new(query: &str, texts: Texts) -> SearchJob {
        #[cfg(any(test, feature = "test-hooks"))]
        crate::test_hooks::bump(&crate::test_hooks::VAULT_SCANS);
        SearchJob {
            needle: Needle::new(query),
            texts,
            wanted: Arc::new(AtomicBool::new(true)),
        }
    }

    /// What tells it that its result is no longer wanted (`Wanted::drop`): it stops then, at
    /// the next note.
    pub fn wanted(&self) -> Wanted {
        Wanted(self.wanted.clone())
    }

    /// Search every note; None where it was no longer wanted.
    pub fn run(self) -> Option<Found> {
        let mut notes = Vec::with_capacity(self.texts.len());
        for t in self.texts.0.iter() {
            if !self.wanted.load(Ordering::Relaxed) {
                return None;
            }
            notes.push(Seen {
                rel: t.rel.clone(),
                rev: t.rev,
                name: t.name.clone(),
                lines: note_lines(&self.needle, &t.name, &t.text),
                waiting: false,
            });
        }
        Some(Found {
            needle: self.needle,
            notes,
            made: None,
        })
    }
}

/// Held by whoever waits for a `SearchJob`: let go of, the search stops.
#[derive(Debug)]
pub struct Wanted(Arc<AtomicBool>);

impl Drop for Wanted {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
thread_local! {
    /// The steps `Needle::in_ascii` took: bytes looked at, and steps back in the query.
    static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A query in ASCII is found in a text in ASCII in steps as many as the text has bytes,
    /// some times over, whatever the two repeat; and found as the lowered text has it.
    #[test]
    fn an_ascii_query_takes_steps_by_the_bytes_of_the_text() {
        let long = |q: &str, text: &str| {
            let n = Needle::new(q);
            STEPS.set(0);
            let found = n.in_text(text);
            assert!(STEPS.get() <= 3 * text.len(), "{} steps", STEPS.get());
            found
        };
        let a = "a".repeat(256 * 1024);
        assert!(!long(&format!("{}b", "a".repeat(4096)), &a));
        assert!(long(&"a".repeat(4096), &a));
        let ab = "ab".repeat(128 * 1024);
        assert!(!long(&format!("{}b", "ab".repeat(256)), &ab));
        assert!(!long(
            &format!("{}c", "a".repeat(511)),
            &"A".repeat(256 * 1024)
        ));
        // (every text of up to seven of `a`, `A`, `b` and every query of up to four of `a`
        // and `b`)
        let mut texts = vec![String::new()];
        for _ in 0..7 {
            let longer: Vec<String> = texts
                .iter()
                .filter(|t| t.len() == texts.last().map_or(0, String::len))
                .flat_map(|t| ["a", "A", "b"].map(|c| format!("{t}{c}")))
                .collect();
            texts.extend(longer);
        }
        let mut queries = vec![String::new()];
        for _ in 0..4 {
            let longer: Vec<String> = queries
                .iter()
                .filter(|t| t.len() == queries.last().map_or(0, String::len))
                .flat_map(|t| ["a", "b"].map(|c| format!("{t}{c}")))
                .collect();
            queries.extend(longer);
        }
        for q in &queries[1..] {
            let n = Needle::new(q);
            for t in &texts {
                assert_eq!(
                    n.in_text(t),
                    t.to_lowercase().contains(q.as_str()),
                    "{q} in {t}"
                );
            }
        }
    }

    /// The needle finds what `to_lowercase().contains` finds, in every kind of text: ASCII,
    /// other scripts, the characters that lower to ASCII or to more than one character,
    /// and `Σ` at the end of a word and inside one.
    #[test]
    fn a_needle_finds_what_the_lowered_text_contains() {
        let parts = [
            "a", "B", "k", "K", "\u{212A}", "i", "I", "\u{130}", "\u{307}", "Σ", "σ", "ς", "ΟΔΟΣ",
            " ", "\n", "ß", "SS", "é", "É", "Straße", "日本", "x", "İx", "ﬃ", "Å", "\u{212B}", "å",
        ];
        // every text of up to three parts with every query of one lowered part, every text
        // of up to two parts with every query of two
        let mut texts = vec![String::new()];
        let mut short = vec![];
        for _ in 0..3 {
            short = texts.clone();
            let more: Vec<String> = texts
                .iter()
                .flat_map(|t| parts.iter().map(move |p| format!("{t}{p}")))
                .collect();
            texts.extend(more);
        }
        let mut queries: Vec<(String, &Vec<String>)> =
            parts.iter().map(|p| (p.to_lowercase(), &texts)).collect();
        for a in parts {
            for b in parts {
                queries.push((format!("{a}{b}").to_lowercase(), &short));
            }
        }
        for q in ["", "i\u{307}", "ss", "σς", "οδος"] {
            queries.push((q.to_string(), &texts));
        }
        for (q, texts) in &queries {
            let needle = Needle::new(q);
            for t in texts.iter() {
                assert_eq!(
                    needle.in_text(t),
                    t.to_lowercase().contains(q.as_str()),
                    "{q:?} in {t:?}"
                );
            }
        }
    }

    /// A query with a letter in upper case is found nowhere, as before (the text is lowered,
    /// the query not).
    #[test]
    fn a_query_is_taken_as_it_is() {
        assert!(!Needle::new("Apple").in_text("apple"));
        assert!(!Needle::new("Apple").in_text("Apple"));
        assert!(Needle::new("apple").in_text("an APPLE"));
        assert!(Needle::new("aab").in_text("aaab"));
        assert!(Needle::new("ab").in_text("xAb"));
        assert!(!Needle::new("ab").in_text("a"));
    }
}
