//! What is done for a script that runs: taking in what its runner tells once a frame
//! (`Scripts::pump_into`), and answering the calls of its `vault` module (`serve`; the
//! functions are listed in `crate::proto::API`) on the public interface of the core. What a script reads is
//! the vault as the app holds it, pending edits included; what it changes is changed as a
//! command of the user's changes it (links rewritten, tabs following, saved like every edit),
//! and what it could not get back from the trash or a snapshot it must be allowed first.
use crate::Scripts;
use crate::proto::{FromWorker, ToWorker};
use crate::run::{Ask, Call, Event, Gate, Question, Run, State, Verdict};
use notes_core::app::Core;
use notes_core::command::Command;
use notes_core::i18n::tr;
use notes_core::paths::{inside, rel_str};
use notes_core::props::Val;
use notes_core::vault::{Docs, Effect};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod bases;
mod canvas;

/// An exception for the script: its Python type, and its message.
pub(crate) type Raise = (&'static str, String);

/// How long one frame goes on answering a script that calls again at once.
const BUDGET: Duration = Duration::from_millis(8);

/// The arguments of a call, by the names of its parameters: given in their order or by name.
pub(crate) struct Args<'a> {
    call: &'a Call,
    names: &'static [&'static str],
}

impl<'a> Args<'a> {
    pub(crate) fn new(call: &'a Call, names: &'static [&'static str]) -> Result<Self, Raise> {
        let f = &call.name;
        if call.args.len() > names.len() {
            return Err((
                "TypeError",
                format!(
                    "{f}() takes {} arguments but {} were given",
                    names.len(),
                    call.args.len()
                ),
            ));
        }
        for k in call.kwargs.keys() {
            match names.iter().position(|n| n == k) {
                None => {
                    return Err((
                        "TypeError",
                        format!("{f}() got an unexpected keyword argument '{k}'"),
                    ));
                }
                Some(i) if i < call.args.len() => {
                    return Err((
                        "TypeError",
                        format!("{f}() got multiple values for argument '{k}'"),
                    ));
                }
                Some(_) => {}
            }
        }
        Ok(Args { call, names })
    }

    /// The argument `name` as it is given, `None` too.
    fn given(&self, name: &str) -> Option<&'a Value> {
        let i = self.names.iter().position(|n| *n == name)?;
        self.call.args.get(i).or_else(|| self.call.kwargs.get(name))
    }

    /// The argument `name`, where it is given and not `None`: one that need not be.
    pub(crate) fn get(&self, name: &str) -> Option<&'a Value> {
        self.given(name).filter(|v| !v.is_null())
    }

    pub(crate) fn need(&self, name: &str) -> Result<&'a Value, Raise> {
        self.given(name).ok_or_else(|| {
            (
                "TypeError",
                format!("{}() missing required argument '{name}'", self.call.name),
            )
        })
    }

    pub(crate) fn str(&self, name: &str) -> Result<&'a str, Raise> {
        self.need(name)?.as_str().ok_or_else(|| {
            (
                "TypeError",
                format!("{}(): '{name}' must be a str", self.call.name),
            )
        })
    }

    /// A file or folder of the vault (`rel_arg`).
    pub(crate) fn path(&self, name: &str) -> Result<PathBuf, Raise> {
        rel_arg(self.str(name)?)
    }

    /// A text that need not be given.
    pub(crate) fn opt_str(&self, name: &str) -> Result<Option<&'a str>, Raise> {
        self.get(name)
            .map(|v| {
                v.as_str().ok_or_else(|| {
                    (
                        "TypeError",
                        format!("{}(): '{name}' must be a str", self.call.name),
                    )
                })
            })
            .transpose()
    }

    /// A number that need not be given.
    pub(crate) fn opt_num(&self, name: &str) -> Result<Option<f64>, Raise> {
        self.get(name)
            .map(|v| {
                v.as_f64().ok_or_else(|| {
                    (
                        "TypeError",
                        format!("{}(): '{name}' must be a number", self.call.name),
                    )
                })
            })
            .transpose()
    }

    /// A line of a note, from 0, that need not be given.
    pub(crate) fn opt_line(&self, name: &str) -> Result<Option<usize>, Raise> {
        self.get(name)
            .map(|v| {
                v.as_u64().map(|n| n as usize).ok_or_else(|| {
                    (
                        "TypeError",
                        format!("{}(): '{name}' must be an int, from 0", self.call.name),
                    )
                })
            })
            .transpose()
    }
}

/// The path in the vault a script names: with `/` between its folders, as the app's own
/// paths are told to it; as the script's own `open()` sees it under `/vault`, too. It stays
/// inside the vault, and names nothing the vault does not list (`.obsidian`, `.trash`).
pub(crate) fn rel_arg(text: &str) -> Result<PathBuf, Raise> {
    let t = text
        .strip_prefix("/vault/")
        .unwrap_or(text)
        .trim_matches('/');
    let rel: PathBuf = t.split(['/', '\\']).collect();
    if !inside(&rel)
        || t.split(['/', '\\'])
            .any(|part| part.is_empty() || part.starts_with('.'))
    {
        return Err(("ValueError", format!("'{text}' is no path in the vault")));
    }
    Ok(rel)
}

/// A folder a script names: as `rel_arg`, the vault's own as `""` or `"/"`.
fn folder_arg(text: &str) -> Result<PathBuf, Raise> {
    if text.trim_matches('/').is_empty() {
        Ok(PathBuf::new())
    } else {
        rel_arg(text)
    }
}

pub(crate) fn missing(rel: &Path) -> Raise {
    (
        "FileNotFoundError",
        format!("no such file in the vault: '{}'", rel_str(rel)),
    )
}

impl Scripts {
    /// The user's word for the run that waits for it (`State::Asking`): it goes on, and may
    /// rename, move and trash from here on; or it is stopped.
    pub(crate) fn allow_into(
        &mut self,
        core: &mut Core,
        rel: &Path,
        allow: bool,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        let seen = out.len();
        if let Some(run) = self
            .runs
            .get_mut(rel)
            .filter(|r| matches!(r.state, State::Asking(_)))
        {
            if allow {
                run.allowed = true;
                if let Some(call) = run.resume() {
                    answer(core, run, call, docs, out);
                }
            } else {
                run.stop();
            }
        }
        self.follow(&out[seen..]);
        self.pump_into(core, Instant::now(), docs, out);
    }

    /// The user's word for a run of the agent's code that waits for it (`State::Asking`):
    /// the call is done, this once or with all later ones of its kind, or it is refused —
    /// which the code is told as a `PermissionError`, and goes on from.
    pub fn decide(
        &mut self,
        core: &mut Core,
        rel: &Path,
        verdict: Verdict,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        let seen = out.len();
        if let Some(run) = self
            .runs
            .get_mut(rel)
            .filter(|r| matches!(r.state, State::Asking(_)))
        {
            if let (Verdict::Kind, Some(kind), Gate::Agent { may }) =
                (verdict, run.asking, &mut run.gate)
                && !may.contains(&kind)
            {
                may.push(kind);
            }
            if let Some(call) = run.resume() {
                if verdict == Verdict::Reject {
                    let refused = ToWorker::Raise {
                        kind: "PermissionError".into(),
                        msg: format!("the user did not allow {}()", call.name),
                    };
                    go_on(core, run, &refused, docs, out);
                } else {
                    answer(core, run, call, docs, out);
                }
            }
        }
        self.follow(&out[seen..]);
        self.pump_into(core, Instant::now(), docs, out);
    }

    /// Run `source`, code that is no file of the vault (the agent's), under the name `key`,
    /// which no file of the vault has; `gate` says what it must be allowed first. Its run is
    /// read like a script's (`crate::run_of`), and taken out when it is over (`Runs::take`).
    pub fn run_code(
        &mut self,
        key: PathBuf,
        source: String,
        vault: &Path,
        active: Option<PathBuf>,
        gate: Gate,
        wake: fn(),
    ) {
        let mut run = match self.worker.clone().or_else(crate::run::worker_path) {
            Some(worker) => Run::start(&worker, key, source, vault, self.limits, wake),
            None => Run::failed(
                key,
                tr("The script runner ({}) was not found next to the app.")
                    .replace("{}", crate::run::WORKER),
            ),
        };
        (run.active, run.gate) = (active, gate);
        self.runs.put(run);
    }

    /// Once a frame (`Core::tick`): what the runners told since the last one. What a script
    /// printed is added to its output, each of its calls is answered (the next one waited
    /// for a moment, so a script that makes many does not take a frame for each), a script
    /// that is over is marked so, and what can be shown of the output is (`Run::commit`).
    pub(crate) fn pump_into(
        &mut self,
        core: &mut Core,
        now: Instant,
        docs: &mut dyn Docs,
        out: &mut Vec<Effect>,
    ) {
        let until = Instant::now() + BUDGET;
        let seen = out.len();
        for run in self.runs.iter_mut() {
            let mut wait = None;
            while run.state == State::Running {
                let Some(event) = run.next(wait.take()) else {
                    break;
                };
                match event {
                    Event::Msg(FromWorker::Out(text)) => {
                        run.print(&text);
                    }
                    Event::Msg(FromWorker::Call { name, args, kwargs }) => {
                        if !run.count_call() {
                            break;
                        }
                        let call = Call { name, args, kwargs };
                        // what it asks the user is answered by them (`Scripts::answer`)
                        match question(&call) {
                            Some(Ok(q)) => {
                                run.input(q);
                                break;
                            }
                            Some(Err((kind, msg))) => {
                                let raise = ToWorker::Raise {
                                    kind: kind.to_string(),
                                    msg,
                                };
                                go_on(core, run, &raise, docs, out);
                                continue;
                            }
                            None => {}
                        }
                        match asks(core, run, &call) {
                            Some((kind, what)) => run.ask(kind, what, call),
                            None => {
                                answer(core, run, call, docs, out);
                                if Instant::now() < until {
                                    wait = Some(Duration::from_millis(2));
                                }
                            }
                        }
                    }
                    Event::Spawned(child, stdin) => {
                        // (what it starts with is read from disk: `go_on`)
                        out.extend(core.relinks_first(docs));
                        run.spawned(child, stdin)
                    }
                    Event::Unstarted(why) => run.unstarted(why),
                    Event::Msg(FromWorker::Done { error }) => run.finish(error),
                    Event::Stderr(line) => run.complain(line),
                    Event::Eof => run.lost(),
                }
                // a script that prints without end does not hold the frame: the rest is
                // taken in by the next one, which is asked for at once
                if wait.is_none() && Instant::now() >= until && run.state == State::Running {
                    out.push(Effect::WakeAfter(Duration::ZERO));
                    break;
                }
            }
            if let Some(after) = run.commit(now) {
                out.push(Effect::WakeAfter(after));
            }
        }
        self.follow(&out[seen..]);
    }

    /// A script that was renamed or moved by a call (its own, or another's) is still the one
    /// its run and its output are of. (The core does not tell while it asks: `Core::tick`.)
    fn follow(&mut self, fx: &[Effect]) {
        for e in fx {
            if let Effect::Moved { from, to } = e {
                self.runs.moved(&|p| notes_core::paths::moved(p, from, to));
            }
        }
    }
}

/// Answer the call `call` of `run`.
fn answer(core: &mut Core, run: &mut Run, call: Call, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
    // (what is the run's own to tell: the file it was run on)
    let served = if call.name == "active" {
        Args::new(&call, &[]).map(|_| json!(run.active.as_deref().map(rel_str)))
    } else {
        as_command(core, |core| serve(core, &call, docs, out))
    };
    let reply = match served {
        Ok(value) => ToWorker::Return(value),
        Err((kind, msg)) => ToWorker::Raise {
            kind: kind.to_string(),
            msg,
        },
    };
    go_on(core, run, &reply, docs, out);
}

/// Hand `msg` to `run`, which lets its Python go on: it reads the files on disk itself, so
/// the links a rename rewrote are written first (`Core::relinks_first`). Every reply to the
/// runner goes through here; `Scripts::answer` writes them before `Run::reply` likewise.
fn go_on(
    core: &mut Core,
    run: &mut Run,
    msg: &ToWorker,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) {
    out.extend(core.relinks_first(docs));
    if !run.tell(msg) {
        run.lost();
    }
}

/// What `call` asks the user, where it is one that does (`vault.ask`, `vault.pick`).
fn question(call: &Call) -> Option<Result<Question, Raise>> {
    let text = |a: &Args| a.str("prompt").map(|t| t.trim().to_string());
    Some(match call.name.as_str() {
        "ask" => Args::new(call, &["prompt", "default"]).and_then(|a| {
            Ok(Question {
                text: text(&a)?,
                options: vec![],
                default: a.opt_str("default")?.unwrap_or_default().to_string(),
            })
        }),
        "pick" => Args::new(call, &["prompt", "options"]).and_then(|a| {
            let options: Option<Vec<String>> = a.need("options")?.as_array().and_then(|items| {
                items
                    .iter()
                    .map(|i| i.as_str().map(str::to_string))
                    .collect()
            });
            match options.filter(|o| !o.is_empty()) {
                Some(options) => Ok(Question {
                    text: text(&a)?,
                    options,
                    default: String::new(),
                }),
                None => Err((
                    "TypeError",
                    "pick(): 'options' must be a list of at least one str".to_string(),
                )),
            }
        }),
        _ => return None,
    })
}

/// The kind of change `call` makes; none where it changes nothing. What a file is, its name
/// says: a script, a note, or another file.
pub fn kind_of(call_name: &str, path: Option<&Path>) -> Option<Ask> {
    let by_file = || match path {
        Some(rel) if notes_core::script::is_script(rel) => Ask::Scripts,
        Some(rel) if rel.extension().is_none_or(|x| x.eq_ignore_ascii_case("md")) => Ask::Notes,
        _ => Ask::Files,
    };
    match call_name {
        "rename" | "move" => Some(Ask::Move),
        "trash" | "merge" => Some(Ask::Delete),
        "create" | "write" | "append" | "insert" | "set_property" | "insert_template"
        | "toggle_task" => Some(by_file()),
        "daily" | "unique_note" | "bookmark" => Some(Ask::Notes),
        name if crate::proto::CHANGES.contains(&name) => Some(Ask::Files),
        _ => None,
    }
}

/// What the user is asked before `call` of `run` is done, and of which kind that is; none
/// where the run may do it. A script of the vault is asked for a call that takes files away
/// from where they are — a rename (the links to it are rewritten in every note), a move,
/// the trash, and a file that is no note written over (a note has its snapshots). The
/// agent's code is asked for every change of a kind it may not make (`Gate::Agent`).
fn asks(core: &Core, run: &Run, call: &Call) -> Option<(Ask, String)> {
    let first = call
        .args
        .first()
        .or_else(|| call.kwargs.get("path"))
        .and_then(Value::as_str)
        .and_then(|p| rel_arg(p).ok());
    let name = first.as_deref().map(rel_str).unwrap_or_default();
    let kind = kind_of(&call.name, first.as_deref())?;
    let over_file = call.name == "write"
        && first.as_deref().is_some_and(|rel| {
            core.vault.note(rel).is_none() && core.vault.files.iter().any(|f| f == rel)
        });
    let what = match call.name.as_str() {
        "rename" => tr("The script wants to rename “{}”."),
        "move" => tr("The script wants to move “{}”."),
        "trash" => tr("The script wants to move “{}” to the trash."),
        "merge" => tr("The script wants to merge “{}” into another note."),
        _ if over_file => tr("The script wants to replace “{}”."),
        _ => "",
    };
    match &run.gate {
        Gate::Script => {
            (!what.is_empty() && !run.allowed).then(|| (kind, what.replace("{}", &name)))
        }
        Gate::Agent { may } if may.contains(&kind) => None,
        Gate::Agent { .. } if !what.is_empty() => Some((kind, what.replace("{}", &name))),
        Gate::Agent { .. } => {
            let call = if name.is_empty() {
                format!("vault.{}()", call.name)
            } else {
                format!("vault.{}(“{name}”)", call.name)
            };
            Some((
                kind,
                tr("The script wants to change the vault: {}").replace("{}", &call),
            ))
        }
    }
}

/// The file at `rel` holds `text` from now on, for a caller that is no script (the agent's
/// `edit`), which worked `text` out from `was`, what the file held as the app held it then
/// (what was typed and not saved included; none: no file was there). It is done only while
/// that still is so: a file that holds something else by now — typed here, or written by
/// another program, which is taken in first as when the watcher reports it — is left as it
/// is, and one that was not there is made, never written over. A note takes the text as
/// typed and is saved at once, another file is written whole and shown by the tab that has
/// it open. Why not, where it was not done or is not on disk: said for the caller to go on
/// from.
pub fn write_file(
    core: &mut Core,
    rel: &Path,
    text: &str,
    was: Option<&str>,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<(), String> {
    let name = rel_str(rel);
    let stale = || {
        format!(
            "“{name}” was changed since this edit was proposed, so nothing was written: the edit was made for another text than the file holds now. Read it again, and propose the edit anew."
        )
    };
    text_file(rel).map_err(|(_, why)| why)?;
    let (rescan, fx) = core.vault.outside_change(rel, docs);
    out.extend(core.settle(fx, docs));
    if rescan {
        out.extend(core.rescan(docs));
    }
    let now = if core.vault.note(rel).is_some() {
        core.vault.note(rel).map(|n| n.text.clone())
    } else {
        doc_text(core, rel, docs).ok()
    };
    let done = match (was, now) {
        (None, None) => make(core, rel, text, docs, out).map(drop),
        (None, Some(_)) => {
            return Err(format!(
                "“{name}” was made by someone else since this was proposed, so nothing was written. Read it, and propose an edit of it instead."
            ));
        }
        // (`was` goes along to the write itself: what another program writes from here on
        // is held against it too, not against a later reading of the file)
        (Some(was), Some(now)) if was == now => {
            as_command(core, |core| write(core, rel, text, Some(was), docs, out))
        }
        (Some(_), _) => return Err(stale()),
    };
    done.map_err(|(_, why)| {
        // not written, and the file holds another text than the edit was made for by now:
        // that is what the caller goes on from
        // (a file that is gone is said to be that)
        let moved_on = was.is_some_and(|was| {
            core.vault.note(rel).is_none() && doc_text(core, rel, docs).is_ok_and(|now| now != was)
        });
        if moved_on { stale() } else { why }
    })
}

/// `text` for the file at `rel`. `base`: what the caller made it from, where that is not
/// what the file holds at this moment (a file that is no note is written over that alone).
fn write(
    core: &mut Core,
    rel: &Path,
    text: &str,
    base: Option<&str>,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<(), Raise> {
    text_file(rel)?;
    if core.vault.note(rel).is_some() {
        editable(core, rel)?;
        core.vault.set_text(rel, text.to_string());
        out.push(Effect::StopEditing);
        out.extend(core.flush(docs));
        saved(core, rel)?;
    } else if core.vault.files.iter().any(|f| f == rel) {
        let read;
        let base = match base {
            Some(base) => base,
            None => {
                read = doc_text(core, rel, docs)?;
                &read
            }
        };
        rewrite(core, rel, text, base, docs, out)?;
    } else {
        make(core, rel, text, docs, out)?;
    }
    Ok(())
}

/// What came of a change a script asked for is taken in as that of any command, but for
/// what would show itself: a file it made is not opened in a tab, and what failed is
/// the script's to hear of, as an exception, not the user's to click away.
pub(crate) fn settle_quiet(
    core: &mut Core,
    fx: Vec<Effect>,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<(), Raise> {
    let mut failed = None;
    let fx: Vec<Effect> = fx
        .into_iter()
        .filter(|e| match e {
            Effect::Error { msg, file: None } => {
                failed.get_or_insert_with(|| msg.clone());
                false
            }
            Effect::Created(_) | Effect::Open { .. } => false,
            _ => true,
        })
        .collect();
    out.extend(core.settle(fx, docs));
    failed.map_or(Ok(()), |msg| Err(("OSError", msg)))
}

/// A note the script names, which must be there and readable.
pub(crate) fn note_arg(core: &Core, rel: &Path) -> Result<(), Raise> {
    if core.vault.note(rel).is_none() {
        return Err(if core.vault.files.iter().any(|f| f == rel) {
            ("ValueError", format!("'{}' is no note", rel_str(rel)))
        } else {
            missing(rel)
        });
    }
    if core.vault.unreadable().iter().any(|p| p == rel) {
        return Err((
            "OSError",
            format!("'{}' could not be read, and stays untouched", rel_str(rel)),
        ));
    }
    Ok(())
}

/// A note the script changes: as `note_arg`, and not one that was changed by another
/// program and here at once and waits for the user's answer (`Vault::conflicts`). What is
/// held of it here is one of the two versions they choose between, and is not made another.
pub(crate) fn editable(core: &Core, rel: &Path) -> Result<(), Raise> {
    note_arg(core, rel)?;
    if core.vault.conflicts().iter().any(|c| c == rel) {
        return Err((
            "OSError",
            format!(
                "'{}' was changed by another program and in the app at once: it waits for the user's answer, and stays untouched",
                rel_str(rel)
            ),
        ));
    }
    Ok(())
}

/// The note at `rel` was changed for a script and saved with what else waited
/// (`Vault::flush`): whether its own save went through — not whether every save did, and
/// not just that the app holds the new text. A note that is not on disk keeps what was
/// changed as an edit that waits (the save is tried again, or the user answers the
/// conflict), which the script is told: it does not go on as if the file held it.
pub(crate) fn saved(core: &Core, rel: &Path) -> Result<(), Raise> {
    // (moved away or deleted by another program before it was written: the change was
    // taken back, and the file is not made anew under this name, `Vault::by_command`)
    if core.vault.folder().is_some_and(|v| !v.join(rel).is_file()) {
        return Err((
            "OSError",
            format!(
                "'{}' was moved away or deleted by another program meanwhile, so nothing was written",
                rel_str(rel)
            ),
        ));
    }
    if !core.vault.dirty().contains_key(rel) {
        return Ok(());
    }
    let why = if core.vault.conflicts().iter().any(|c| c == rel) {
        "another program changed the file meanwhile, and the user is asked which version to keep"
    } else {
        "the file could not be written, and saving is tried again"
    };
    Err((
        "OSError",
        format!(
            "'{}' is changed in the app but not saved: {why}",
            rel_str(rel)
        ),
    ))
}

/// `f` changes the vault for a command (a script's call, the agent's edit), not for the user
/// at the keys: what it changes of a note is saved only over the note's file, which is not
/// made anew where another program moved it away meanwhile (`Vault::by_command`).
fn as_command<R>(core: &mut Core, f: impl FnOnce(&mut Core) -> R) -> R {
    core.vault.by_command(true);
    let done = f(core);
    core.vault.by_command(false);
    done
}

/// Do what `call` asks, and give what it returns.
fn serve(
    core: &mut Core,
    call: &Call,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<Value, Raise> {
    let paths = |ps: &mut dyn Iterator<Item = &PathBuf>| {
        Value::Array(ps.map(|p| Value::String(rel_str(p))).collect())
    };
    match call.name.as_str() {
        "notes" => {
            Args::new(call, &[])?;
            Ok(Value::Array(
                core.vault
                    .notes()
                    .iter()
                    .map(|n| Value::String(rel_str(&n.rel)))
                    .collect(),
            ))
        }
        "files" => {
            Args::new(call, &[])?;
            Ok(paths(&mut core.vault.files.iter()))
        }
        "glob" => {
            let a = Args::new(call, &["pattern"])?;
            let pattern = a.str("pattern")?;
            let mut found: Vec<String> = core
                .vault
                .notes()
                .iter()
                .map(|n| &n.rel)
                .chain(&core.vault.files)
                .map(|p| rel_str(p))
                .filter(|p| crate::glob_match(pattern, p))
                .collect();
            found.sort();
            Ok(json!(found))
        }
        "read" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            if let Some(n) = core.vault.note(&rel) {
                return Ok(Value::String(n.text.clone()));
            }
            doc_text(core, &rel, docs).map(Value::String)
        }
        "search" => {
            let a = Args::new(call, &["query"])?;
            let found = core.vault.search_lines(&a.str("query")?.to_lowercase());
            let notes = core.vault.notes();
            Ok(Value::Array(found.iter().flat_map(|(i, lines)| lines.iter().map(|(line, text)| json!({"path": rel_str(&notes[*i].rel), "line": line, "text": text}))).collect()))
        }
        "resolve" => {
            let a = Args::new(call, &["link"])?;
            let target = a
                .str("link")?
                .trim()
                .trim_start_matches("[[")
                .trim_end_matches("]]");
            let target = target.split(['|', '#']).next().unwrap_or(target);
            Ok(core
                .vault
                .resolve(target)
                .map_or(Value::Null, |p| Value::String(rel_str(&p))))
        }
        "link" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            let target = if core.vault.note(&rel).is_some() {
                core.vault.note_link(&rel)
            } else {
                core.vault.link_to(&rel)
            };
            Ok(Value::String(format!("[[{target}]]")))
        }
        "backlinks" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            Ok(Value::Array(
                core.vault
                    .backlinks(&rel)
                    .iter()
                    .map(|n| Value::String(rel_str(&n.rel)))
                    .collect(),
            ))
        }
        "links" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            note_arg(core, &rel)?;
            Ok(Value::Array(core.vault.outgoing(&rel).into_iter().map(|(target, to)| json!({"target": target, "path": to.file().map(|p| rel_str(&p))})).collect()))
        }
        "tags" => {
            Args::new(call, &[])?;
            Ok(Value::Object(
                core.vault
                    .tags()
                    .iter()
                    .map(|(t, n)| (t.clone(), json!(n)))
                    .collect(),
            ))
        }
        "properties" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            note_arg(core, &rel)?;
            let props = core
                .vault
                .note(&rel)
                .and_then(|n| notes_core::props::parse(&n.text))
                .map(|(p, _)| p)
                .unwrap_or_default();
            let value = |v: &Val| match v {
                Val::Text(s, _) => Value::String(s.clone()),
                Val::List(items) => Value::Array(
                    items
                        .iter()
                        .map(|(s, _)| Value::String(s.clone()))
                        .collect(),
                ),
                Val::Raw(lines) => Value::String(lines.join("\n")),
            };
            Ok(Value::Object(
                props
                    .iter()
                    .map(|p| (p.key.clone(), value(&p.val)))
                    .collect::<Map<String, Value>>(),
            ))
        }
        "create" => {
            let a = Args::new(call, &["path", "text"])?;
            let rel = a.path("path")?;
            let text = a.get("text").map_or(Ok(""), |t| {
                t.as_str()
                    .ok_or(("TypeError", "create(): 'text' must be a str".to_string()))
            })?;
            text_file(&rel)?;
            make(core, &rel, text, docs, out)
        }
        "write" => {
            let a = Args::new(call, &["path", "text"])?;
            let (rel, text) = (a.path("path")?, a.str("text")?);
            write(core, &rel, text, None, docs, out)?;
            Ok(Value::String(rel_str(&rel)))
        }
        "append" | "insert" => {
            let insert = call.name == "insert";
            let a = Args::new(
                call,
                if insert {
                    &["path", "line", "text"]
                } else {
                    &["path", "text"]
                },
            )?;
            let (rel, text) = (a.path("path")?, a.str("text")?);
            editable(core, &rel)?;
            if insert {
                let at = a.need("line")?.as_u64().ok_or((
                    "TypeError",
                    "insert(): 'line' must be an int, from 0".to_string(),
                ))? as usize;
                let fx = core.vault.insert_text(&rel, Some(at), text, docs);
                settle_quiet(core, fx, docs, out)?;
            } else {
                // right after what the note ends with, on a line of its own
                let mut whole = core
                    .vault
                    .note(&rel)
                    .map(|n| n.text.clone())
                    .unwrap_or_default();
                if !whole.is_empty() && !whole.ends_with('\n') {
                    whole.push('\n');
                }
                whole.push_str(text);
                core.vault.set_text(&rel, whole);
                out.push(Effect::StopEditing);
                out.extend(core.flush(docs));
            }
            saved(core, &rel)?;
            Ok(Value::Null)
        }
        "set_property" => {
            let a = Args::new(call, &["path", "key", "value"])?;
            let (rel, key, value) = (a.path("path")?, a.str("key")?.trim(), a.need("value")?);
            editable(core, &rel)?;
            if key.is_empty() || matches!(value, Value::Object(_)) {
                return Err((
                    "ValueError",
                    "set_property(): a key, and a str, number, bool, list or None as its value"
                        .to_string(),
                ));
            }
            let plain = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
            let new = |old: Option<&Val>| match value {
                Value::Null => None,
                Value::Array(items) => {
                    Some(Val::List(items.iter().map(|i| (plain(i), false)).collect()))
                }
                v => notes_core::bases::typed(key, old, Some(plain(v))),
            };
            let (edited, fx) = core.vault.edit_prop(&rel, key, |old| Some(new(old)), docs);
            settle_quiet(core, fx, docs, out)?;
            if !edited {
                return Err((
                    "ValueError",
                    format!(
                        "the properties of '{}' are kept as they are: they cannot be changed here",
                        rel_str(&rel)
                    ),
                ));
            }
            out.push(Effect::StopEditing);
            saved(core, &rel)?;
            Ok(Value::Null)
        }
        "open" => {
            let a = Args::new(call, &["path", "line"])?;
            let rel = a.path("path")?;
            if core.vault.note(&rel).is_none() && !core.vault.files.contains(&rel) {
                return Err(missing(&rel));
            }
            let cmd = match a.opt_line("line")? {
                Some(line) => Command::OpenAt {
                    rel,
                    line,
                    new_tab: true,
                },
                None => Command::Open { rel, new_tab: true },
            };
            out.extend(core.run(cmd, docs));
            Ok(Value::Null)
        }
        "folders" => {
            Args::new(call, &[])?;
            Ok(paths(&mut core.vault.folders.iter()))
        }
        "exists" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            Ok(json!(listed(core, &rel).is_ok()))
        }
        "create_folder" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            let Some(at) = core.vault.folder().map(|v| v.join(&rel)) else {
                return Err(("OSError", "no vault is open".to_string()));
            };
            if !at.is_dir() {
                if std::fs::symlink_metadata(&at).is_ok() {
                    return Err((
                        "FileExistsError",
                        format!("'{}' is there already, and is no folder", rel_str(&rel)),
                    ));
                }
                std::fs::create_dir_all(&at).map_err(|e| {
                    (
                        "OSError",
                        format!("'{}' could not be created: {e}", rel_str(&rel)),
                    )
                })?;
                out.extend(core.rescan(docs));
            }
            Ok(Value::String(rel_str(&rel)))
        }
        "info" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            listed(core, &rel)?;
            let ix = core.vault.base_index();
            let Some(r) = ix.rel_index(&rel).map(|i| &ix.rows[i]) else {
                return Err(("ValueError", format!("'{}' is a folder", rel_str(&rel))));
            };
            let (created, modified) = (
                r.ctime.map(|d| d.strftime("%Y-%m-%dT%H:%M:%S").to_string()),
                r.mtime.map(|d| d.strftime("%Y-%m-%dT%H:%M:%S").to_string()),
            );
            Ok(
                json!({"path": rel_str(&rel), "name": r.basename, "folder": r.folder, "ext": r.ext, "size": r.size as u64, "created": created, "modified": modified, "tags": r.tags, "links": r.links, "embeds": r.embeds}),
            )
        }
        "headings" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            note_arg(core, &rel)?;
            let headings = core
                .vault
                .note(&rel)
                .map(|n| n.headings.as_slice())
                .unwrap_or_default();
            Ok(Value::Array(
                headings
                    .iter()
                    .map(|(level, text, line)| json!({"level": level, "text": text, "line": line}))
                    .collect(),
            ))
        }
        "daily" | "unique_note" => {
            Args::new(call, &[])?;
            let fx = if call.name == "daily" {
                core.vault.daily_note(docs)
            } else {
                core.vault.unique_note(docs)
            };
            // (the note there is, or the one made: it is told, and shown in no tab)
            let rel = fx.iter().find_map(|e| match e {
                Effect::Open { rel, .. } | Effect::Created(rel) => Some(rel.clone()),
                _ => None,
            });
            settle_quiet(core, fx, docs, out)?;
            rel.map(|rel| Value::String(rel_str(&rel)))
                .ok_or(("OSError", "the note could not be created".to_string()))
        }
        "templates" => {
            Args::new(call, &[])?;
            Ok(Value::Array(
                core.vault
                    .templates()
                    .iter()
                    .map(|n| Value::String(rel_str(&n.rel)))
                    .collect(),
            ))
        }
        "insert_template" => {
            let a = Args::new(call, &["path", "template", "line"])?;
            let (rel, template, line) = (a.path("path")?, a.path("template")?, a.opt_line("line")?);
            editable(core, &rel)?;
            note_arg(core, &template)?;
            let fx = core.vault.insert_template(&rel, &template, line, docs);
            settle_quiet(core, fx, docs, out)?;
            saved(core, &rel)?;
            Ok(Value::Null)
        }
        "toggle_task" => {
            let a = Args::new(call, &["path", "line"])?;
            let rel = a.path("path")?;
            let line = a.opt_line("line")?.ok_or((
                "TypeError",
                "toggle_task() missing required argument 'line'".to_string(),
            ))?;
            editable(core, &rel)?;
            let done = core
                .vault
                .note(&rel)
                .and_then(|n| n.text.split('\n').nth(line))
                .and_then(notes_core::md::task)
                .map(|t| t.done);
            let Some(done) = done else {
                return Err((
                    "ValueError",
                    format!("line {line} of '{}' is no task", rel_str(&rel)),
                ));
            };
            let fx = core.vault.toggle_task(&rel, line, docs);
            settle_quiet(core, fx, docs, out)?;
            out.push(Effect::StopEditing);
            saved(core, &rel)?;
            Ok(json!(!done))
        }
        "bookmarks" => {
            Args::new(call, &[])?;
            Ok(paths(&mut core.marks().iter()))
        }
        "bookmark" => {
            let a = Args::new(call, &["path", "on"])?;
            let rel = a.path("path")?;
            let on = a.get("on").map_or(Ok(true), |v| {
                v.as_bool().ok_or((
                    "TypeError",
                    "bookmark(): 'on' must be True or False".to_string(),
                ))
            })?;
            listed(core, &rel)?;
            if core.bookmarked(&rel) != on {
                out.extend(core.run(Command::ToggleBookmark(Some(rel)), docs));
            }
            Ok(Value::Null)
        }
        "merge" => {
            let a = Args::new(call, &["path", "into"])?;
            let (rel, into) = (a.path("path")?, a.path("into")?);
            note_arg(core, &rel)?;
            note_arg(core, &into)?;
            if rel == into {
                return Err((
                    "ValueError",
                    "merge(): a note is not merged into itself".to_string(),
                ));
            }
            let fx = core.vault.merge_into(&rel, &into, docs);
            settle_quiet(core, fx, docs, out)?;
            if core.vault.note(&rel).is_some() {
                return Err((
                    "OSError",
                    format!("'{}' could not be merged", rel_str(&rel)),
                ));
            }
            Ok(Value::String(rel_str(&into)))
        }
        "export_pdf" => {
            let a = Args::new(call, &["paths", "out"])?;
            let rels: Vec<PathBuf> = match a.need("paths")? {
                Value::String(p) => vec![rel_arg(p)?],
                Value::Array(ps) => ps
                    .iter()
                    .map(|p| {
                        p.as_str()
                            .ok_or((
                                "TypeError",
                                "export_pdf(): 'paths' must be a path or a list of paths"
                                    .to_string(),
                            ))
                            .and_then(rel_arg)
                    })
                    .collect::<Result<_, _>>()?,
                _ => {
                    return Err((
                        "TypeError",
                        "export_pdf(): 'paths' must be a path or a list of paths".to_string(),
                    ));
                }
            };
            let dest = a.path("out")?;
            if !dest
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("pdf"))
                || rels.is_empty()
            {
                return Err((
                    "ValueError",
                    "export_pdf(): at least one note, and a file name that ends in .pdf"
                        .to_string(),
                ));
            }
            let mut notes = vec![];
            for rel in &rels {
                note_arg(core, rel)?;
                let text = core
                    .vault
                    .note(rel)
                    .map(|n| n.text.clone())
                    .unwrap_or_default();
                notes.push((
                    rel.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    text,
                ));
            }
            let Some(at) = core.vault.folder().map(|v| v.join(&dest)) else {
                return Err(("OSError", "no vault is open".to_string()));
            };
            // (never over a file that is there: nothing of the vault is replaced by an export)
            if std::fs::symlink_metadata(&at).is_ok() {
                return Err((
                    "FileExistsError",
                    format!("'{}' is there already", rel_str(&dest)),
                ));
            }
            let pdf = notes_core::export::pdf_of(
                &notes
                    .iter()
                    .map(|(title, text)| (title.as_str(), text.as_str()))
                    .collect::<Vec<_>>(),
            );
            let written = at
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| notes_core::fs::write_new(&at, &pdf));
            written.map_err(|e| {
                (
                    "OSError",
                    format!("'{}' could not be written: {e}", rel_str(&dest)),
                )
            })?;
            out.extend(core.rescan(docs));
            Ok(Value::String(rel_str(&dest)))
        }
        "rename" | "move" => {
            let rename = call.name == "rename";
            let a = Args::new(
                call,
                if rename {
                    &["path", "name"]
                } else {
                    &["path", "folder"]
                },
            )?;
            let rel = a.path("path")?;
            listed(core, &rel)?;
            let fx = if rename {
                core.vault.rename(&rel, a.str("name")?, docs)
            } else {
                let folder = folder_arg(a.str("folder")?)?;
                if !folder.as_os_str().is_empty() && !core.vault.folders.contains(&folder) {
                    return Err(missing(&folder));
                }
                core.vault.move_path(&rel, &folder, docs)
            };
            let to = fx.iter().find_map(|e| {
                if let Effect::Moved { from, to } = e {
                    (*from == rel).then(|| to.clone())
                } else {
                    None
                }
            });
            settle_quiet(core, fx, docs, out)?;
            // (the links it rewrote are written before the script goes on: `go_on`)
            // (where it is already: a rename to its own name, a move into its own folder)
            Ok(Value::String(rel_str(&to.unwrap_or(rel))))
        }
        "trash" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            listed(core, &rel)?;
            let fx = core.vault.trash(&rel, docs);
            settle_quiet(core, fx, docs, out)?;
            Ok(Value::Null)
        }
        other => bases::serve(core, call, docs, out)
            .or_else(|| canvas::serve(core, call, docs, out))
            .unwrap_or_else(|| {
                Err((
                    "AttributeError",
                    format!("module 'vault' has no attribute '{other}'"),
                ))
            }),
    }
}

/// A note, file or folder the script names, which must be listed in the vault.
pub(crate) fn listed(core: &Core, rel: &Path) -> Result<(), Raise> {
    let v = &core.vault;
    if v.note(rel).is_some()
        || v.files.iter().any(|f| f == rel)
        || v.folders.iter().any(|f| f == rel)
    {
        Ok(())
    } else {
        Err(missing(rel))
    }
}

/// Make the file `rel` holding `text` for a script: never over one that is there.
pub(crate) fn make(
    core: &mut Core,
    rel: &Path,
    text: &str,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<Value, Raise> {
    let Some(folder) = core.vault.folder() else {
        return Err(("OSError", "no vault is open".to_string()));
    };
    if std::fs::symlink_metadata(folder.join(rel)).is_ok() {
        return Err((
            "FileExistsError",
            format!("'{}' is there already", rel_str(rel)),
        ));
    }
    let fx = core.vault.create(rel, text, docs);
    let made = fx.iter().any(|e| matches!(e, Effect::Created(_)));
    settle_quiet(core, fx, docs, out)?;
    if !made {
        return Err((
            "OSError",
            format!("'{}' could not be created", rel_str(rel)),
        ));
    }
    Ok(Value::String(rel_str(rel)))
}

/// The text of the file at `rel` that is no note: as the tab that shows it holds it (an
/// open canvas, base or script, with what is typed and not saved yet), else as on disk.
pub(crate) fn doc_text(core: &Core, rel: &Path, docs: &dyn Docs) -> Result<String, Raise> {
    if !core.vault.files.iter().any(|f| f == rel) {
        return Err(missing(rel));
    }
    // (a file that is no text and can be read as one: Markdown made from it)
    if notes_core::content::is_converted(rel) {
        return core
            .vault
            .folder()
            .and_then(|v| notes_core::content::read_markdown(&v.join(rel)))
            .ok_or((
                "ValueError",
                format!("'{}' could not be read", rel_str(rel)),
            ));
    }
    let text = docs.text(rel).map(Ok).or_else(|| {
        core.vault
            .folder()
            .map(|v| notes_core::fs::read_text(&v.join(rel)))
    });
    match text {
        Some(Ok(t)) => Ok(t),
        _ => Err(("ValueError", format!("'{}' is no text file", rel_str(rel)))),
    }
}

/// `rel` names a file that text can be written to: not one that is read as Markdown made
/// from it (a workbook), which would be no such file any more.
fn text_file(rel: &Path) -> Result<(), Raise> {
    if notes_core::content::is_converted(rel) {
        return Err((
            "ValueError",
            format!(
                "'{}' is no text file: read() gives it as Markdown, and it cannot be written",
                rel_str(rel)
            ),
        ));
    }
    Ok(())
}

/// The file at `rel` that is no note holds `text` from now on: written whole, and shown by
/// the tab that has it open. `text` was made from `base`, what the caller read of the file
/// (`doc_text`): it is written only while the file still holds what that was read from
/// (`Vault::replace`), so that nothing another program wrote meanwhile, and no conflict
/// that waits for the user, is written over. The script is told which file was not written.
pub(crate) fn rewrite(
    core: &mut Core,
    rel: &Path,
    text: &str,
    base: &str,
    docs: &mut dyn Docs,
    out: &mut Vec<Effect>,
) -> Result<(), Raise> {
    let (written, mut fx) = core.vault.replace(rel, text, base, docs);
    // (that its own write failed is the script's to hear, not the user's to be told as of a
    // save that is tried again: nothing tries this one again)
    fx.retain(|e| written || !matches!(e, Effect::Error { file: Some(file), .. } if file == rel));
    settle_quiet(core, fx, docs, out)?;
    if written {
        Ok(())
    } else {
        Err((
            "OSError",
            format!("'{}' could not be written", rel_str(rel)),
        ))
    }
}

/// The file `rel` of the vault with the extension `ext`, for a function that works on such
/// files alone.
pub(crate) fn of_kind(core: &Core, rel: &Path, ext: &str) -> Result<(), Raise> {
    if !core.vault.files.iter().any(|f| f == rel) {
        return Err(if core.vault.note(rel).is_some() {
            (
                "ValueError",
                format!("'{}' is no .{ext} file", rel_str(rel)),
            )
        } else {
            missing(rel)
        });
    }
    if rel.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)) {
        Ok(())
    } else {
        Err((
            "ValueError",
            format!("'{}' is no .{ext} file", rel_str(rel)),
        ))
    }
}
