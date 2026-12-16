//! The program that runs one script of a vault for Notes Vault: a sandboxed Python (Monty)
//! that sees the vault folder, read-only, under `/vault`, and nothing else of the machine: no
//! other file, no network, no other program. Of the vault it reads what the app itself hands
//! out: nothing in a folder whose name starts with a dot (`.git`, `.obsidian`, `.trash`). What the script prints, and what it asks of the
//! app through its `vault` module, goes to the app over this program's output; the app's
//! answers come in over its input (`notes_script::proto`, one JSON value per line).
//!
//! The app starts one of these for each run and ends it when the run is stopped: a script
//! that loops, or takes more memory than a run may, ends here and takes nothing with it.
use monty::{MontyRun, RunProgress};
use monty_fs::{MountCallOutcome, MountMode, MountTable};
use monty_types::{
    CallArgs, CompileOptions, ExcType, ExtFunctionResult, ImportArgs, MontyException, MontyObject,
    MontyUuid, NameLookupResult, ObjectRef, OsFunctionCall, PrintWriter, PrintWriterCallback,
    ResourceLimits, ResourceTracker, find_module_file, memory_limit_with_headroom,
};
use notes_script::proto::{API, FromWorker, ToWorker};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::time::Duration;

/// Bounds the memory of a script: a run that takes more ends this program with the exit
/// code the app knows (`notes_script::run::OOM_EXIT`).
#[global_allocator]
static ALLOC: monty_alloc::LimitedAllocator = monty_alloc::LimitedAllocator;

/// Where the vault folder is for the script.
const VAULT: &str = "/vault";

/// The longest a script sleeps in one call.
const MAX_SLEEP: Duration = Duration::from_secs(10);

/// The line to the app: what goes out (the script's output, line by line, and its calls),
/// and what comes back.
struct Wire {
    out: std::io::Stdout,
    answers: std::io::Lines<std::io::StdinLock<'static>>,
    /// what the script printed of a line that is not ended yet
    line: String,
}

impl Wire {
    fn send(&mut self, m: &FromWorker) {
        let Ok(mut text) = serde_json::to_string(m) else {
            return;
        };
        text.push('\n');
        // (the app is gone where this fails: so is the run)
        if self
            .out
            .write_all(text.as_bytes())
            .and_then(|()| self.out.flush())
            .is_err()
        {
            std::process::exit(1);
        }
    }

    /// What the script printed so far goes out, also a line that is not ended.
    fn flush(&mut self) {
        if !self.line.is_empty() {
            let text = std::mem::take(&mut self.line);
            self.send(&FromWorker::Out(text));
        }
    }

    /// Ask the app for the call, and wait for its answer.
    fn call(&mut self, name: &str, args: &CallArgs) -> ExtFunctionResult {
        let wrong = |what: String| {
            ExtFunctionResult::Error(MontyException::new(ExcType::TypeError, Some(what)))
        };
        let mut positional = vec![];
        for a in args.args() {
            match to_json(a) {
                Ok(v) => positional.push(v),
                Err(e) => return wrong(format!("{name}(): {e}")),
            }
        }
        let mut kwargs = Map::new();
        for (k, v) in args.kwargs() {
            match (k.as_str(), to_json(v)) {
                (Some(k), Ok(v)) => drop(kwargs.insert(k.to_string(), v)),
                (_, Err(e)) => return wrong(format!("{name}(): {e}")),
                (None, _) => return wrong(format!("{name}(): keywords must be strings")),
            }
        }
        self.flush();
        self.send(&FromWorker::Call {
            name: name.to_string(),
            args: positional,
            kwargs,
        });
        // (no answer: the app ended the run, or is gone)
        let Some(Ok(line)) = self.answers.next() else {
            std::process::exit(1)
        };
        match serde_json::from_str::<ToWorker>(&line) {
            Ok(ToWorker::Return(v)) => ExtFunctionResult::Return(from_json(&v)),
            Ok(ToWorker::Raise { kind, msg }) => ExtFunctionResult::Error(MontyException::new(
                kind.parse().unwrap_or(ExcType::RuntimeError),
                Some(msg),
            )),
            _ => ExtFunctionResult::Error(MontyException::new(
                ExcType::RuntimeError,
                Some("the app gave no answer".to_string()),
            )),
        }
    }
}

impl PrintWriterCallback for Wire {
    fn stdout_write(&mut self, output: Cow<'_, str>) -> Result<(), MontyException> {
        self.line.push_str(&output);
        // (what holds line ends itself goes out up to the last of them)
        if let Some(end) = self.line.rfind('\n') {
            let rest = self.line.split_off(end + 1);
            let text = std::mem::replace(&mut self.line, rest);
            self.send(&FromWorker::Out(text));
        }
        Ok(())
    }

    fn stdout_push(&mut self, end: char) -> Result<(), MontyException> {
        self.line.push(end);
        if end == '\n' {
            let text = std::mem::take(&mut self.line);
            self.send(&FromWorker::Out(text));
        }
        Ok(())
    }
}

/// A value the script hands to the app: what JSON holds, and nothing else.
fn to_json(v: ObjectRef<'_>) -> Result<Value, String> {
    Ok(match v.type_name() {
        "NoneType" => Value::Null,
        "bool" => Value::Bool(v.as_bool().unwrap_or_default()),
        "int" => v.as_int().map(Value::from).ok_or("an int too large")?,
        "float" => v
            .as_float()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .ok_or("a float that is no number")?,
        "str" => Value::String(v.as_str().unwrap_or_default().to_string()),
        "list" | "tuple" => Value::Array(
            v.items()
                .unwrap_or_default()
                .into_iter()
                .map(to_json)
                .collect::<Result<_, _>>()?,
        ),
        "dict" => {
            let mut map = Map::new();
            for (k, val) in v.pairs().unwrap_or_default() {
                map.insert(
                    k.as_str()
                        .ok_or("a dict with a key that is no str")?
                        .to_string(),
                    to_json(val)?,
                );
            }
            Value::Object(map)
        }
        // (a `pathlib.Path` is the path it names)
        _ if v.as_str().is_some() => Value::String(v.as_str().unwrap_or_default().to_string()),
        other => {
            return Err(format!(
                "a {other} cannot be handed to the app (str, int, float, bool, None, list and dict can)"
            ));
        }
    })
}

/// A value the app answers with, as the script gets it.
fn from_json(v: &Value) -> MontyObject {
    match v {
        Value::Null => MontyObject::none(),
        Value::Bool(b) => MontyObject::bool(*b),
        Value::Number(n) => n
            .as_i64()
            .map(MontyObject::int)
            .unwrap_or_else(|| MontyObject::float(n.as_f64().unwrap_or_default())),
        Value::String(s) => MontyObject::string(s.as_str()),
        Value::Array(items) => MontyObject::list(items.iter().map(from_json)),
        Value::Object(map) => MontyObject::dict(
            map.iter()
                .map(|(k, v)| (MontyObject::string(k.as_str()), from_json(v))),
        ),
    }
}

/// The `vault` module a script imports: one function of the app for each entry of `API`.
fn vault_module() -> MontyObject {
    let attrs = API.iter().map(|(name, call, what)| {
        (
            MontyObject::string(*name),
            MontyObject::function(*name, Some(format!("{call}\n\n{what}"))),
        )
    });
    MontyObject::module(
        "vault",
        MontyUuid::from_u128(0x6e6f_7465_735f_7661_756c_745f_6d6f_6475),
        attrs,
    )
}

/// What the script asks of the system: its files are those of the vault folder (read-only),
/// its imports the `vault` module and the `.py` files of the vault, next to the script first.
struct Host {
    mounts: MountTable,
    /// the folder of the script, as it sees it
    here: String,
}

/// Whether `path` (as a script names it, with `.` and `..` taken out of it already) leads
/// into a folder whose name starts with a dot: what the `vault` module and the tools of the
/// agent do not hand out either (`.git` with its sign-ins, `.obsidian`, `.trash`).
fn hidden(path: &str) -> bool {
    path.split('/')
        .any(|part| part.starts_with('.') && part != "." && part != "..")
}

impl Host {
    fn os_call(&mut self, mut call: OsFunctionCall) -> ExtFunctionResult {
        if let OsFunctionCall::SystemSleep(delay) | OsFunctionCall::AsyncSystemSleep(delay) = call {
            std::thread::sleep(delay.min(MAX_SLEEP));
            return MontyObject::none().into();
        }
        if let OsFunctionCall::Import(args) = &call {
            if args.module == "vault" {
                return vault_module().into();
            }
            // a module of its own stands next to the script, wherever the vault is looked at from
            let mut wide = ImportArgs::new(args.module.clone());
            wide.search_path = args.search_path.clone();
            if !args.module.contains('.') && !wide.search_path.contains(&self.here) {
                wide.search_path.insert(0, self.here.clone());
            }
            wide.search_path.retain(|folder| !hidden(folder));
            let mounts = &mut self.mounts;
            return find_module_file(&wide, |path| mounts.read_module(path))
                .unwrap_or_else(|| call.no_handler_result());
        }
        if let Some(path) = call
            .fs_paths_mut()
            .map(|p| monty_types::normalize_virtual_path(p).into_owned())
            .find(|p| hidden(p))
        {
            return ExtFunctionResult::Error(MontyException::new(
                ExcType::PermissionError,
                Some(format!(
                    "'{path}' is in a folder that starts with a dot: those are not read"
                )),
            ));
        }
        match self.mounts.handle_os_call(call) {
            MountCallOutcome::Handled(Ok(value)) => value.into(),
            MountCallOutcome::Handled(Err(e)) => e.into_exception().into(),
            MountCallOutcome::NotHandled(call) => call.no_handler_result(),
        }
    }
}

/// Run the script to its end: its error as Python prints it (the traceback), or none.
fn run(
    path: &str,
    source: String,
    limits: ResourceLimits,
    wire: &mut Wire,
    host: &mut Host,
) -> Result<(), String> {
    let told = |e: MontyException| e.to_string();
    let mut runner =
        MontyRun::new(source, path, vec![], CompileOptions::default()).map_err(told)?;
    runner.set_cwd(VAULT);
    let mut progress = runner
        .start(
            vec![],
            ResourceTracker::new(limits),
            PrintWriter::Callback(wire),
        )
        .map_err(told)?;
    loop {
        progress = match progress {
            RunProgress::Complete(_) => return Ok(()),
            RunProgress::FunctionCall(call) => {
                let result = wire.call(&call.function_name, &call.args);
                call.resume(result, PrintWriter::Callback(wire))
            }
            // (a name the script did not define is one it does not have)
            RunProgress::NameLookup(lookup) => {
                lookup.resume(NameLookupResult::Undefined, PrintWriter::Callback(wire))
            }
            RunProgress::OsCall(call) => {
                call.resume_with(PrintWriter::Callback(wire), |c| host.os_call(c))
            }
            RunProgress::ResolveFutures(waiting) => waiting.abort(
                MontyException::new(
                    ExcType::RuntimeError,
                    Some("the functions of the vault module are not awaited".to_string()),
                ),
                PrintWriter::Callback(wire),
            ),
        }
        .map_err(told)?;
    }
}

fn main() -> ExitCode {
    let mut wire = Wire {
        out: std::io::stdout(),
        answers: std::io::stdin().lock().lines(),
        line: String::new(),
    };
    let Some(Ok(first)) = wire.answers.next() else {
        return ExitCode::FAILURE;
    };
    let Ok(ToWorker::Start {
        path,
        source,
        vault,
        limits,
    }) = serde_json::from_str(&first)
    else {
        eprintln!(
            "notes-vault-script runs a script for Notes Vault, which starts it; it is not run by hand."
        );
        return ExitCode::FAILURE;
    };
    // (the allocator ends the program where the interpreter's own check comes too late)
    let _ = monty_alloc::set_hard_limit(memory_limit_with_headroom(Some(limits.memory), false));
    let limits = ResourceLimits {
        max_feed_duration: Some(Duration::from_secs(limits.seconds)),
        max_memory: Some(limits.memory),
        ..ResourceLimits::default()
    };
    let mut mounts = MountTable::new();
    let error = match mounts.mount(VAULT, &vault, MountMode::ReadOnly, None) {
        Err(e) => Some(format!(
            "the vault folder could not be opened for the script: {e}"
        )),
        Ok(()) => {
            let here = match path.rsplit_once('/') {
                Some((folder, _)) => format!("{VAULT}/{folder}"),
                None => VAULT.to_string(),
            };
            run(&path, source, limits, &mut wire, &mut Host { mounts, here }).err()
        }
    };
    wire.flush();
    wire.send(&FromWorker::Done { error });
    ExitCode::SUCCESS
}
