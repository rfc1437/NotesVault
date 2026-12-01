//! What is done for a script that runs: taking in what its runner tells once a frame
//! (`Scripts::pump_into`), and answering the calls of its `vault` module (`serve`; the
//! functions are listed in `crate::proto::API`) on the public interface of the core. What a script reads is
//! the vault as the app holds it, pending edits included; what it changes is changed as a
//! command of the user's changes it (links rewritten, tabs following, saved like every edit),
//! and what it could not get back from the trash or a snapshot it must be allowed first.
use crate::Scripts;
use crate::proto::{FromWorker, ToWorker};
use crate::run::{Call, Event, Run, State};
use notes_core::app::Core;
use notes_core::command::Command;
use notes_core::i18n::tr;
use notes_core::paths::{inside, rel_str};
use notes_core::props::Val;
use notes_core::vault::{Docs, Effect};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// An exception for the script: its Python type, and its message.
type Raise = (&'static str, String);

/// How long one frame goes on answering a script that calls again at once.
const BUDGET: Duration = Duration::from_millis(8);

/// The arguments of a call, by the names of its parameters: given in their order or by name.
struct Args<'a> {
    call: &'a Call,
    names: &'static [&'static str],
}

impl<'a> Args<'a> {
    fn new(call: &'a Call, names: &'static [&'static str]) -> Result<Self, Raise> {
        let f = &call.name;
        if call.args.len() > names.len() {
            return Err(("TypeError", format!("{f}() takes {} arguments but {} were given", names.len(), call.args.len())));
        }
        for k in call.kwargs.keys() {
            match names.iter().position(|n| n == k) {
                None => return Err(("TypeError", format!("{f}() got an unexpected keyword argument '{k}'"))),
                Some(i) if i < call.args.len() => return Err(("TypeError", format!("{f}() got multiple values for argument '{k}'"))),
                Some(_) => {}
            }
        }
        Ok(Args { call, names })
    }

    fn get(&self, name: &str) -> Option<&'a Value> {
        let i = self.names.iter().position(|n| *n == name)?;
        self.call.args.get(i).or_else(|| self.call.kwargs.get(name))
    }

    fn need(&self, name: &str) -> Result<&'a Value, Raise> {
        self.get(name).ok_or_else(|| ("TypeError", format!("{}() missing required argument '{name}'", self.call.name)))
    }

    fn str(&self, name: &str) -> Result<&'a str, Raise> {
        self.need(name)?.as_str().ok_or_else(|| ("TypeError", format!("{}(): '{name}' must be a str", self.call.name)))
    }

    /// A file or folder of the vault (`rel_arg`).
    fn path(&self, name: &str) -> Result<PathBuf, Raise> {
        rel_arg(self.str(name)?)
    }
}

/// The path in the vault a script names: with `/` between its folders, as the app's own
/// paths are told to it; as the script's own `open()` sees it under `/vault`, too. It stays
/// inside the vault, and names nothing the vault does not list (`.obsidian`, `.trash`).
fn rel_arg(text: &str) -> Result<PathBuf, Raise> {
    let t = text.strip_prefix("/vault/").unwrap_or(text).trim_matches('/');
    let rel: PathBuf = t.split(['/', '\\']).collect();
    if !inside(&rel) || t.split(['/', '\\']).any(|part| part.is_empty() || part.starts_with('.')) {
        return Err(("ValueError", format!("'{text}' is no path in the vault")));
    }
    Ok(rel)
}

/// A folder a script names: as `rel_arg`, the vault's own as `""` or `"/"`.
fn folder_arg(text: &str) -> Result<PathBuf, Raise> {
    if text.trim_matches('/').is_empty() { Ok(PathBuf::new()) } else { rel_arg(text) }
}

fn missing(rel: &Path) -> Raise {
    ("FileNotFoundError", format!("no such file in the vault: '{}'", rel_str(rel)))
}

impl Scripts {
    /// The user's word for the run that waits for it (`State::Asking`): it goes on, and may
    /// rename, move and trash from here on; or it is stopped.
    pub(crate) fn allow_into(&mut self, core: &mut Core, rel: &Path, allow: bool, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let seen = out.len();
        if let Some(run) = self.runs.get_mut(rel).filter(|r| matches!(r.state, State::Asking(_))) {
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

    /// Once a frame (`Core::tick`): what the runners told since the last one. What a script
    /// printed is added to its output, each of its calls is answered (the next one waited
    /// for a moment, so a script that makes many does not take a frame for each), a script
    /// that is over is marked so, and what can be shown of the output is (`Run::commit`).
    pub(crate) fn pump_into(&mut self, core: &mut Core, now: Instant, docs: &mut dyn Docs, out: &mut Vec<Effect>) {
        let until = Instant::now() + BUDGET;
        let seen = out.len();
        for run in self.runs.iter_mut() {
            let mut wait = None;
            while run.state == State::Running {
                let Some(event) = run.next(wait.take()) else { break };
                match event {
                    Event::Msg(FromWorker::Out(text)) => {
                        run.print(&text);
                    }
                    Event::Msg(FromWorker::Call { name, args, kwargs }) => {
                        if !run.count_call() {
                            break;
                        }
                        let call = Call { name, args, kwargs };
                        match (!run.allowed).then(|| asks(core, &call)).flatten() {
                            Some(what) => run.ask(what, call),
                            None => {
                                answer(core, run, call, docs, out);
                                if Instant::now() < until {
                                    wait = Some(Duration::from_millis(2));
                                }
                            }
                        }
                    }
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
    let reply = match serve(core, &call, docs, out) {
        Ok(value) => ToWorker::Return(value),
        Err((kind, msg)) => ToWorker::Raise { kind: kind.to_string(), msg },
    };
    if !run.tell(&reply) {
        run.lost();
    }
}

/// What the user is asked before `call` is done, where it is one that takes files away
/// from where they are: a rename (the links to it are rewritten in every note), a move,
/// the trash, and a file that is no note written over (a note has its snapshots).
fn asks(core: &Core, call: &Call) -> Option<String> {
    let first = call.args.first().or_else(|| call.kwargs.get("path")).and_then(Value::as_str).and_then(|p| rel_arg(p).ok());
    let name = first.as_deref().map(rel_str).unwrap_or_default();
    Some(match call.name.as_str() {
        "rename" => tr("The script wants to rename “{}”.").replace("{}", &name),
        "move" => tr("The script wants to move “{}”.").replace("{}", &name),
        "trash" => tr("The script wants to move “{}” to the trash.").replace("{}", &name),
        "write" if first.as_deref().is_some_and(|rel| core.vault.note(rel).is_none() && core.vault.files.iter().any(|f| f == rel)) => tr("The script wants to replace “{}”.").replace("{}", &name),
        _ => return None,
    })
}

/// What came of a change a script asked for is taken in as that of any command, but for
/// what would show itself: a file it made is not opened in a tab, and what failed is
/// the script's to hear of, as an exception, not the user's to click away.
fn settle_quiet(core: &mut Core, fx: Vec<Effect>, docs: &mut dyn Docs, out: &mut Vec<Effect>) -> Result<(), Raise> {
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
fn note_arg(core: &Core, rel: &Path) -> Result<(), Raise> {
    if core.vault.note(rel).is_none() {
        return Err(if core.vault.files.iter().any(|f| f == rel) { ("ValueError", format!("'{}' is no note", rel_str(rel))) } else { missing(rel) });
    }
    if core.vault.unreadable().iter().any(|p| p == rel) {
        return Err(("OSError", format!("'{}' could not be read, and stays untouched", rel_str(rel))));
    }
    Ok(())
}

/// Do what `call` asks, and give what it returns.
fn serve(core: &mut Core, call: &Call, docs: &mut dyn Docs, out: &mut Vec<Effect>) -> Result<Value, Raise> {
    let paths = |ps: &mut dyn Iterator<Item = &PathBuf>| Value::Array(ps.map(|p| Value::String(rel_str(p))).collect());
    match call.name.as_str() {
        "notes" => {
            Args::new(call, &[])?;
            Ok(Value::Array(core.vault.notes().iter().map(|n| Value::String(rel_str(&n.rel))).collect()))
        }
        "files" => {
            Args::new(call, &[])?;
            Ok(paths(&mut core.vault.files.iter()))
        }
        "glob" => {
            let a = Args::new(call, &["pattern"])?;
            let pattern = a.str("pattern")?;
            let mut found: Vec<String> = core.vault.notes().iter().map(|n| &n.rel).chain(&core.vault.files).map(|p| rel_str(p)).filter(|p| crate::glob_match(pattern, p)).collect();
            found.sort();
            Ok(json!(found))
        }
        "read" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            if let Some(n) = core.vault.note(&rel) {
                return Ok(Value::String(n.text.clone()));
            }
            if !core.vault.files.contains(&rel) {
                return Err(missing(&rel));
            }
            // (an open canvas, base or script as its tab shows it)
            let text = docs.text(&rel).map(Ok).or_else(|| core.vault.folder().map(|v| notes_core::fs::read_text(&v.join(&rel))));
            match text {
                Some(Ok(t)) => Ok(Value::String(t)),
                _ => Err(("ValueError", format!("'{}' is no text file", rel_str(&rel)))),
            }
        }
        "search" => {
            let a = Args::new(call, &["query"])?;
            let found = core.vault.search_lines(&a.str("query")?.to_lowercase());
            let notes = core.vault.notes();
            Ok(Value::Array(found.iter().flat_map(|(i, lines)| lines.iter().map(|(line, text)| json!({"path": rel_str(&notes[*i].rel), "line": line, "text": text}))).collect()))
        }
        "resolve" => {
            let a = Args::new(call, &["link"])?;
            let target = a.str("link")?.trim().trim_start_matches("[[").trim_end_matches("]]");
            let target = target.split(['|', '#']).next().unwrap_or(target);
            Ok(core.vault.resolve(target).map_or(Value::Null, |p| Value::String(rel_str(&p))))
        }
        "link" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            let target = if core.vault.note(&rel).is_some() { core.vault.note_link(&rel) } else { core.vault.link_to(&rel) };
            Ok(Value::String(format!("[[{target}]]")))
        }
        "backlinks" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            Ok(Value::Array(core.vault.backlinks(&rel).iter().map(|n| Value::String(rel_str(&n.rel))).collect()))
        }
        "links" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            note_arg(core, &rel)?;
            Ok(Value::Array(core.vault.outgoing(&rel).into_iter().map(|(target, to)| json!({"target": target, "path": to.map(|p| rel_str(&p))})).collect()))
        }
        "tags" => {
            Args::new(call, &[])?;
            Ok(Value::Object(core.vault.tags().into_iter().map(|(t, n)| (t, json!(n))).collect()))
        }
        "properties" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            note_arg(core, &rel)?;
            let props = core.vault.note(&rel).and_then(|n| notes_core::props::parse(&n.text)).map(|(p, _)| p).unwrap_or_default();
            let value = |v: &Val| match v {
                Val::Text(s, _) => Value::String(s.clone()),
                Val::List(items) => Value::Array(items.iter().map(|(s, _)| Value::String(s.clone())).collect()),
                Val::Raw(lines) => Value::String(lines.join("\n")),
            };
            Ok(Value::Object(props.iter().map(|p| (p.key.clone(), value(&p.val))).collect::<Map<String, Value>>()))
        }
        "create" => {
            let a = Args::new(call, &["path", "text"])?;
            let rel = a.path("path")?;
            let text = a.get("text").map_or(Ok(""), |t| t.as_str().ok_or(("TypeError", "create(): 'text' must be a str".to_string())))?;
            make(core, &rel, text, docs, out)
        }
        "write" => {
            let a = Args::new(call, &["path", "text"])?;
            let (rel, text) = (a.path("path")?, a.str("text")?);
            if core.vault.note(&rel).is_some() {
                note_arg(core, &rel)?;
                core.vault.set_text(&rel, text.to_string());
                out.push(Effect::StopEditing);
                out.extend(core.flush(docs));
            } else if core.vault.files.contains(&rel) {
                let (written, fx) = core.vault.restore(&rel, text, docs);
                settle_quiet(core, fx, docs, out)?;
                if !written {
                    return Err(("OSError", format!("'{}' could not be written", rel_str(&rel))));
                }
            } else {
                return make(core, &rel, text, docs, out);
            }
            Ok(Value::String(rel_str(&rel)))
        }
        "append" | "insert" => {
            let insert = call.name == "insert";
            let a = Args::new(call, if insert { &["path", "line", "text"] } else { &["path", "text"] })?;
            let (rel, text) = (a.path("path")?, a.str("text")?);
            note_arg(core, &rel)?;
            if insert {
                let at = a.need("line")?.as_u64().ok_or(("TypeError", "insert(): 'line' must be an int, from 0".to_string()))? as usize;
                let fx = core.vault.insert_text(&rel, Some(at), text, docs);
                settle_quiet(core, fx, docs, out)?;
            } else {
                // right after what the note ends with, on a line of its own
                let mut whole = core.vault.note(&rel).map(|n| n.text.clone()).unwrap_or_default();
                if !whole.is_empty() && !whole.ends_with('\n') {
                    whole.push('\n');
                }
                whole.push_str(text);
                core.vault.set_text(&rel, whole);
                out.push(Effect::StopEditing);
                out.extend(core.flush(docs));
            }
            Ok(Value::Null)
        }
        "set_property" => {
            let a = Args::new(call, &["path", "key", "value"])?;
            let (rel, key, value) = (a.path("path")?, a.str("key")?.trim(), a.need("value")?);
            note_arg(core, &rel)?;
            if key.is_empty() || matches!(value, Value::Object(_)) {
                return Err(("ValueError", "set_property(): a key, and a str, number, bool, list or None as its value".to_string()));
            }
            let plain = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
            let new = |old: Option<&Val>| match value {
                Value::Null => None,
                Value::Array(items) => Some(Val::List(items.iter().map(|i| (plain(i), false)).collect())),
                v => notes_core::bases::typed(key, old, Some(plain(v))),
            };
            let (edited, fx) = core.vault.edit_prop(&rel, key, |old| Some(new(old)), docs);
            settle_quiet(core, fx, docs, out)?;
            if !edited {
                return Err(("ValueError", format!("the properties of '{}' are kept as they are: they cannot be changed here", rel_str(&rel))));
            }
            out.push(Effect::StopEditing);
            Ok(Value::Null)
        }
        "open" => {
            let rel = Args::new(call, &["path"])?.path("path")?;
            if core.vault.note(&rel).is_none() && !core.vault.files.contains(&rel) {
                return Err(missing(&rel));
            }
            out.extend(core.run(Command::Open { rel, new_tab: true }, docs));
            Ok(Value::Null)
        }
        "rename" | "move" => {
            let rename = call.name == "rename";
            let a = Args::new(call, if rename { &["path", "name"] } else { &["path", "folder"] })?;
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
            let to = fx.iter().find_map(|e| if let Effect::Moved { from, to } = e { (*from == rel).then(|| to.clone()) } else { None });
            settle_quiet(core, fx, docs, out)?;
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
        other => Err(("AttributeError", format!("module 'vault' has no attribute '{other}'"))),
    }
}

/// A note, file or folder the script names, which must be listed in the vault.
fn listed(core: &Core, rel: &Path) -> Result<(), Raise> {
    let v = &core.vault;
    if v.note(rel).is_some() || v.files.iter().any(|f| f == rel) || v.folders.iter().any(|f| f == rel) { Ok(()) } else { Err(missing(rel)) }
}

/// Make the file `rel` holding `text` for a script: never over one that is there.
fn make(core: &mut Core, rel: &Path, text: &str, docs: &mut dyn Docs, out: &mut Vec<Effect>) -> Result<Value, Raise> {
    let Some(folder) = core.vault.folder() else { return Err(("OSError", "no vault is open".to_string())) };
    if std::fs::symlink_metadata(folder.join(rel)).is_ok() {
        return Err(("FileExistsError", format!("'{}' is there already", rel_str(rel))));
    }
    let fx = core.vault.create(rel, text, docs);
    let made = fx.iter().any(|e| matches!(e, Effect::Created(_)));
    settle_quiet(core, fx, docs, out)?;
    if !made {
        return Err(("OSError", format!("'{}' could not be created", rel_str(rel))));
    }
    Ok(Value::String(rel_str(rel)))
}
