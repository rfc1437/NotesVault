//! The agent's web in the terminal's settings list, as the window's settings page of the
//! agent has it: whether the agent may use the web (or why there is no browser to give it),
//! the browser used and where Ladybird and Obscura are (Linux), the engine it searches with,
//! and the list of engines (each edited or removed, one added, the app's own list again).
//! The engines are shared settings, changed through the core's `with_engine` and
//! `without_engine` as in the window.
use crate::app::{App, Overlay};
use crate::keys::Act;
use crate::pick::{Ask, Field, Item, PKind, Picker, Prompt};
use notes_core::command::Command;
use notes_core::i18n::tr;
use notes_core::md::fuzzy;
use notes_core::settings::Pref;
use notes_core::web::Engine;

/// What is done with the engines.
#[derive(Clone, Debug, PartialEq)]
pub enum WebAct {
    /// ask for the name of an engine, then its address: a new one (none), or the one at
    /// this place of the list
    Ask(Option<usize>),
    /// the list of engines is this one, the default named so (the list is shown again)
    Engines(Vec<Engine>, String),
}

/// The names of the entries of the settings list.
pub const ACCESS: &str = "Agent: Web access";
pub const ENGINE: &str = "Agent: Search engine";
pub const ENGINES: &str = "Agent: Search engines";
#[cfg(target_os = "linux")]
pub const BROWSER: &str = "Agent: Browser for the web tools";
#[cfg(target_os = "linux")]
pub const LADYBIRD: &str = "Agent: Ladybird for the web tools";
#[cfg(target_os = "linux")]
pub const OBSCURA: &str = "Agent: Obscura for the web tools";

/// What is typed for the place of Ladybird (`PrefText::Ladybird`), under its line.
#[cfg(target_os = "linux")]
pub const LADYBIRD_HINT: &str = "Where Ladybird's ladybird-driver is: its path, its folder, or the program ladybird beside it. Empty: looked for by itself.";

/// What is typed for the place of Obscura (`PrefText::Obscura`), under its line.
#[cfg(target_os = "linux")]
pub const OBSCURA_HINT: &str =
    "Where the program obscura is: its path, or its folder. Empty: looked for by itself.";

/// The entries of the settings list for the web, each with what it is now and what taking
/// it does.
pub fn settings(app: &App) -> Vec<(&'static str, String, Act)> {
    let s = &app.core.stored;
    let access = if app.core.web.is_some() {
        tr(if s.agent_web { "on" } else { "off" }).to_string()
    } else {
        tr(app.core.web_why).to_string()
    };
    let mut v = vec![(
        ACCESS,
        access,
        Act::Cmd(Command::AgentWeb(Some(!s.agent_web))),
    )];
    #[cfg(target_os = "linux")]
    let rows = app
        .web_rows
        .clone()
        .unwrap_or_else(|| notes_web::ladybird::rows(s));
    #[cfg(target_os = "linux")]
    v.extend([
        (
            BROWSER,
            browser(s, &rows),
            Act::Cmd(Command::SetPref(Pref::WebBrowser(s.web_browser.other()))),
        ),
        (
            LADYBIRD,
            place(&s.web_ladybird, &rows.ladybird_text()),
            Act::AskPref(crate::pick::PrefText::Ladybird),
        ),
        (
            OBSCURA,
            place(&s.web_obscura, &rows.obscura_text()),
            Act::AskPref(crate::pick::PrefText::Obscura),
        ),
    ]);
    v.push((ENGINE, s.engine().name, Act::Palette(PKind::WebEngine)));
    let names: Vec<String> = s.engines().into_iter().map(|e| e.name).collect();
    v.push((ENGINES, names.join(", "), Act::Palette(PKind::WebEngines)));
    v
}

/// Where a browser is by the setting `at`, and where it was found by it or why not (`found`,
/// a line of `notes_web::ladybird::Rows`): as the window's line under its field says it.
#[cfg(target_os = "linux")]
pub fn place(at: &str, found: &str) -> String {
    let at = if at.is_empty() {
        tr("found by itself")
    } else {
        at
    };
    format!("{at} · {found}")
}

/// The browser the settings pick where both are found, and the one in use or why there is
/// none: as the window's line under its choice says it.
#[cfg(target_os = "linux")]
pub fn browser(s: &notes_core::settings::Settings, rows: &notes_web::ladybird::Rows) -> String {
    let first = notes_core::i18n::fill(tr("{} where both are found"), &[s.web_browser.name()]);
    format!("{first} · {}", rows.in_use_text())
}

/// Whether `c` changes a setting of the browser (where Ladybird or Obscura is, the one picked
/// first): after it, the browsers are looked for again (`look_again`).
pub fn changes_browser(c: &Command) -> bool {
    matches!(
        c,
        Command::SetPref(Pref::WebLadybird(_) | Pref::WebObscura(_) | Pref::WebBrowser(_))
    )
}

/// The browsers looked for again and the host given what was found (`look_again`): where
/// the settings are opened, and where a setting of the browser changed. Elsewhere nothing.
pub fn look_again(app: &mut App) {
    #[cfg(target_os = "linux")]
    if app.core.web_setup.is_some() {
        app.web_rows = Some(notes_web::ladybird::look_again(&mut app.core));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

/// The engines as the settings hold them, the app's own where the list is empty.
fn shown(app: &App) -> Vec<Engine> {
    let listed = &app.core.stored.web_engines;
    if listed.is_empty() {
        notes_core::web::engines()
    } else {
        listed.clone()
    }
}

/// The entries of a picker of the web for what is typed in it; none: the picker is not one
/// of the web's.
pub fn items(app: &App, kind: &PKind, q: &str) -> Option<Vec<Item>> {
    let s = &app.core.stored;
    let it = |name: String, hint: String, act: Act| Item { name, hint, act };
    let found = |name: &str| fuzzy(q, name).is_some();
    Some(match kind {
        PKind::WebEngine => {
            let chosen = s.engine().name;
            s.engines()
                .into_iter()
                .filter(|e| found(&e.name))
                .map(|e| {
                    let hint = if e.name == chosen {
                        format!("{} · {}", tr("current"), e.url)
                    } else {
                        e.url.clone()
                    };
                    it(
                        e.name.clone(),
                        hint,
                        Act::Cmd(Command::SetPref(Pref::WebEngine(e.name))),
                    )
                })
                .collect()
        }
        PKind::WebEngines => {
            let (listed, chosen) = (&s.web_engines, &s.web_engine);
            let shown = shown(app);
            let mut v = vec![];
            for (i, e) in shown.iter().enumerate() {
                v.push(it(
                    format!("{}: {}", tr("Edit"), e.name),
                    e.url.clone(),
                    Act::Web(WebAct::Ask(Some(i))),
                ));
                // (one is left at least, as in the window)
                if shown.len() > 1 {
                    v.push(it(
                        format!("{}: {}", tr("Remove"), e.name),
                        String::new(),
                        Act::Web(WebAct::Engines(
                            notes_core::web::without_engine(listed, i),
                            chosen.clone(),
                        )),
                    ));
                }
            }
            v.push(it(
                tr("Add").to_string(),
                "https://searx.example/search?q={}".into(),
                Act::Web(WebAct::Ask(None)),
            ));
            if !listed.is_empty() {
                v.push(it(
                    tr("Reset").to_string(),
                    tr("Use the app's own list of engines again").to_string(),
                    Act::Web(WebAct::Engines(vec![], chosen.clone())),
                ));
            }
            v.into_iter().filter(|i| found(&i.name)).collect()
        }
        _ => return None,
    })
}

impl App {
    /// What is done with the engines (`WebAct`).
    pub(crate) fn web_act(&mut self, act: WebAct) {
        match act {
            WebAct::Ask(at) => {
                let name = at
                    .and_then(|i| shown(self).get(i).map(|e| e.name.clone()))
                    .unwrap_or_default();
                self.overlay = Some(Overlay::Prompt(Prompt {
                    ask: Ask::EngineName(at),
                    field: Field::selected(&name),
                    error: None,
                }));
            }
            WebAct::Engines(list, chosen) => {
                self.run(Command::SetPref(Pref::WebEngines(list, chosen)));
            }
        }
    }

    /// The name of an engine was typed (`Ask::EngineName`): its address is asked next, the
    /// one it has where it is edited. Why not, where there is no name.
    pub(crate) fn engine_named(
        &mut self,
        at: Option<usize>,
        name: &str,
    ) -> Result<Overlay, String> {
        if name.trim().is_empty() {
            return Err(tr(notes_core::web::ENGINE_NO_NAME).to_string());
        }
        // (the address it has, to change or type over; a new one's start)
        let field = match at.and_then(|i| shown(self).get(i).map(|e| e.url.clone())) {
            Some(url) => Field::selected(&url),
            None => Field::new("https://"),
        };
        Ok(Overlay::Prompt(Prompt {
            ask: Ask::EngineUrl {
                at,
                name: name.trim().to_string(),
            },
            field,
            error: None,
        }))
    }

    /// The engine `name` at `url` is put into the list (`at`: in place of the one there; none:
    /// at its end), and the list is shown again. Why not, where it cannot be.
    pub(crate) fn engine_typed(
        &mut self,
        at: Option<usize>,
        name: &str,
        url: &str,
    ) -> Result<(Vec<notes_core::vault::Effect>, Overlay), String> {
        let s = &self.core.stored;
        let engine = Engine {
            name: name.to_string(),
            url: url.to_string(),
        };
        let (list, chosen) =
            notes_core::web::with_engine(&s.web_engines, &s.web_engine, at, engine)
                .map_err(|why| tr(why).to_string())?;
        let fx = self.core.run(
            Command::SetPref(Pref::WebEngines(list, chosen)),
            &mut self.docs,
        );
        let sel = at.map_or(0, |i| i * 2);
        Ok((
            fx,
            Overlay::Picker(Picker {
                kind: PKind::WebEngines,
                field: Field::default(),
                sel,
            }),
        ))
    }
}
