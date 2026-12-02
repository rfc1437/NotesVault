# The agent in Notes Vault: plan

An AI agent that lives in the vault: it runs in the right sidebar of the window and the
terminal app, talks to an OpenAI- or Anthropic-compatible endpoint the user configures, and
works on the vault with a small set of tools. Its instructions (`AGENTS.md`) and skills
(`Skills/`) are files of the vault, so they travel with it like notes, templates and scripts.

Status: **all five phases built**: the agent is in the window (panel, tab, settings page,
kept sessions) and in the terminal (tab, prompt, pickers, settings list), tested against a
stub endpoint of both wire formats, and against one real endpoint: an OpenAI-compatible
gateway with a local model (section 8). An Anthropic-compatible endpoint was not tried.
Decisions marked **Taken** follow from the request, from the user's
answers, or from how the code is built. None is open at this point.

## 1. Shape

```
frontend (GUI / TUI)          notes-agent                       endpoint
  sidebar panel   ── Command ──▶ Agent (on Core's public      ◀── HTTPS ──▶ OpenAI- or
  draws Session   ◀── Effect ──  interface, pumped per frame)               Anthropic-compatible
                                  │  channel + wake()
                                  ▼
                               worker thread: our loop over rig's stream (async), streams
                               events back, sends each tool call to the UI thread and waits
```

- A new crate `crates/notes-agent`, built like `notes-script`: it depends on `notes-core`
  (and on `notes-script` for `run_python`), is installed into the core by each frontend, gets
  the agent's commands handed on, and is pumped once a frame.
- `Core` is single-threaded. The rig loop runs on one background thread; a tool call crosses
  to the UI thread as a message and is answered in the pump — the call/return pattern scripts
  already use (`notes_script::proto`).
- The frontends only draw a session and turn keys into commands. No LLM code in `src/` or
  `crates/notes-tui`.

## 2. Decisions

### Taken

| # | Decision | Why |
| --- | --- | --- |
| T1 | A crate of its own, `notes-agent`, on the public interface of the core | AGENTS.md: separation of crates; the pattern of `notes-script` |
| T2 | rig-core, pinned exactly (`=0.47.1`), with its Anthropic and OpenAI providers and a custom base URL. The loop of a turn (ask, answer the tool calls, ask again) is ours, about 60 lines in `turn.rs`: rig-core has none — that is the separate crate `rig-agent` — and ours must hand each call to the UI thread anyway | Requested; its API moves fast between releases |
| T3 | Five tools, no more: `glob`, `search`, `read`, `edit`, `run_python` | Requested; everything else the vault can do is reached through `run_python` and the `vault` module |
| T4 | `run_python` runs in the existing sandbox (`notes-vault-script`), with its limits and its question before rename/move/trash/merge | It exists, and it bounds what a misled model can do |
| T5 | Lives in the right sidebar of both frontends (a new `RightView::Agent`), and can be opened as a tab for width | Requested; tables and diagrams are cramped in a sidebar |
| T6 | A session is drawn by the Markdown renderer the notes use (`md::render`, `read::output_page`), so links, tables, code and mermaid work as in a note | Requested; the script output tab already streams Markdown this way |
| T7 | The vault's `AGENTS.md` (at its top) is read into the system prompt of every session | Requested |
| T8 | Skills are folders in `Skills/` of the vault, each with a `SKILL.md` (front matter `name`, `description`); the built-in skills ship in the app and a vault skill of the same name replaces one | Requested; a visible folder like `Scripts/`, plain Markdown Obsidian shows as notes with properties |
| T9 | A session can be saved as a note of the vault, as plain Markdown | Requested; Obsidian-compatible by construction |
| T10 | Every agent action is a `Command` with a palette entry in both frontends | AGENTS.md |
| T11 | The agent is off until an endpoint is configured, and nothing of the vault is sent anywhere before the user sends a message | Local-first app |
| T12 | The built-in skill on the `vault` module is generated from `notes_script::proto::API` | One source for runner, docs and agent; a test already checks docs against it |
| T13 | The API key is kept in the system's own password store: Keychain (macOS), Credential Manager (Windows), Secret Service (Linux: GNOME Keyring, KWallet). Never in the vault, never in a session file; in `settings.json` only in the case of T18 | Decided by the user. The `keyring` crate (4.2) covers the three |
| T14 | What changes the vault asks first, with four answers: **Reject** (the model is told, and goes on without it), **Allow** (this once), **Allow for session** (until this session ends), **Always allow** (for this vault, kept in the app's data folder until taken back in the settings). The last two are given per *kind* of change, never per file or per piece of code. The kinds: **editing notes and files** · **editing scripts** (the `edit` tool), and for Python what it does: **creates or changes notes** · **creates or changes other files** (bases, canvases, folders) · **creates or changes scripts** · **renames or moves files** · **trashes or merges files** | Decided by the user: by kinds, and not per script, which gets annoying fast; and by what is changed (T26), so that allowing Python to write notes does not allow it to trash them, or to write code that runs later |
| T15 | `AGENTS.md` and the skills of a vault are trusted without asking; the panel shows which were loaded | Decided by the user |
| T16 | Sessions are JSON files in the app's data folder, per vault; one goes into the vault only when the user saves it as a note (T9) | Decided by the user. A vault that is synced or shared carries no conversations unasked |
| T17 | Transport: an adapter of our own over the `ureq` already in the build (`rig_http::HttpClientExt`), tried first; rig's stock transport (tokio + reqwest) only if streaming or stopping is not solid in the spike | Decided by the user, on the figures of section 6. The choice stays inside one file of `notes-agent` |
| T27 | A message sent while a turn runs waits for its end, and is sent then; a stop sends none of what waits | Asked for. Kept by the agent (`Session::queued`), so both frontends have it |
| T28 | An endpoint that is too busy (429, 503, 529) is asked again by itself: after the wait it names, else 2 s, 4 s, 8 s, 16 s, at most four times and never more than two minutes at once; only while nothing of the answer was shown | Asked for. A request that failed half-way is not sent twice |
| T29 | How full the context is, is counted here (`Session::context`): the endpoint's count of its last answer, plus an estimate (three characters to a token) of what was added since, and of all of it where the endpoint counts nothing. Older turns are summarised before a message that would fill 80 %, in the middle of a turn whose tools fill 90 %, and once after an endpoint refused a request as too long (told by the words the known servers use) | Asked for: compaction must normally come before the endpoint refuses, and a refusal must be handled, not shown |
| T30 | The line the cursor is in goes with a message, beside the note and the selection (T19), and **Insert into note** puts an answer after that line. The model is told that "here" means that place | Asked for: so that the model knows where the user is and can put text there |
| T31 | **Import from opencode** in the agent's settings lists the models opencode is set up with on the machine (those of providers with an address of their own, the default first) and takes the chosen one over: address, key, model, context size, read from opencode's own files (`opencode.rs`) | Asked for: a choice of what is set up there, not its default alone |
| T18 | On Linux without a password store (no Secret Service: the terminal app over SSH, a bare window manager) the key is kept in `settings.json` in the app's data folder. Only there, and only then: where a store answers, it is used, and a key found in the file is moved into it | Decided by the user. The settings say which of the two holds the key; the file is written readable by its owner alone (`0600`) |
| T19 | A message carries, unasked, the path of the note shown and the text selected in it, as a line of its own above the input field: visible, and removable before sending | Decided by the user: "summarise this" works, and nothing goes out unseen |
| T20 | The model: a default in the settings, and a picker in the panel that changes it for a session, listing what the endpoint offers where it tells | Decided by the user |
| T21 | No sub-agents and no MCP servers, now or planned: this is a tool for inside the vault, and other agents exist for the rest. Web access is left out of this plan and named as a later package (section 7) | Decided by the user |
| T22 | **Context size** is a setting: the number of tokens the model's context holds. It is our own bound — for when to compact and for the usage line — and is not sent to the endpoint. Empty means a cautious default (32 000) | Requested. The wire formats do not tell it reliably, and a local server is often started with less than the model could hold |
| T23 | **Reasoning effort** is a setting: **Default**, **Low**, **Medium**, **High**, **Extra high** (`xhigh`: the first real endpoint tried knew that and no `high`). **Default** sends nothing about it; the others are put into what the kind of endpoint has for it: `reasoning_effort` for OpenAI-compatible, `output_config.effort` for Anthropic-compatible, and for Anthropic's own address what rig maps for the model (adaptive thinking where the model has it) | Requested. Sending nothing by default keeps servers working that refuse a parameter they do not know. Fixed in the spike: rig refuses its portable reasoning option for an endpoint that is only compatible, so there the parameter is written as the wire format has it |
| T24 | Beside the model field in the settings, a button **List models** asks the endpoint, now, for its models and shows them to pick from; the one picked is put into the model field. The field stays a text field: a name can always be typed | Requested. Not every compatible server lists its models, and none should be unusable for that |
| T25 | An endpoint that cannot be reached never holds up the app. The agent says that it is not available and takes no message meanwhile; the session stays to be read. It looks again by itself every 15 seconds, and is usable as soon as the endpoint answers. Out of reach means that no answer came at all (no such host, a refused or lost connection, a server gone silent); an endpoint that answers with an error (a refused key, an unknown model) is there: the error is shown in the session, and the agent stays usable | Decided by the user. Everything that talks to the endpoint runs on a thread of its own (a turn, the list of models, the look whether it is there), so nothing waits for it on the thread of the app |
| T26 | Before `run_python` runs code, the app asks the model in a request of its own (one shot, not streamed) what kinds of change the code makes; that request holds the code and nothing of the conversation or the vault. The user is asked, before the code runs, for the kinds that are not allowed yet, with the code shown, and their answer is for those kinds. Code found to only read runs without a question. The classification decides what is *asked*, not what is *safe*: the sandbox holds the code to the kinds it was found to make plus those allowed, and stops at any other change to ask for it, as it does where no classification could be had. Where every kind is allowed already, nothing is classified | Decided by the user, after the way Claude Code's auto mode judges a command apart from the conversation that led to it. One request more per run of code; a classifier that is wrong or misled costs a question in the middle of a run, never a change nobody allowed |

### Open

None. What comes up while building is added here.

## 3. What the agent is

### Tools

| Tool | Arguments | Does | Built on |
| --- | --- | --- | --- |
| `glob` | `pattern` | Paths of notes and files that match | `vault.glob` (`notes_script::api`) |
| `search` | `query`, `path?` (a folder or glob to stay in), `limit?` | Lines that contain the query: path, line, text | `Vault::search_lines` |
| `read` | `path`, `offset?`, `limit?` | Text of a note or text file as the app holds it (also what is typed and not saved), with line numbers | `Docs::text`, `fs::read_text` |
| `edit` | `path`, `old`, `new`, `all?`; an empty `old` on a missing path creates the file | Replaces an exact text; fails where `old` is absent or not unique | `Command::SetText` — saved at once, tabs follow, snapshots kept |
| `run_python` | `code` | Runs the code in the sandbox with the `vault` module; returns what it printed and its error | `notes_script::Run` |

- Results are cut to a bound (lines, bytes) with a note saying so, so that one call cannot
  fill the context.
- Paths are relative to the vault; dot folders (`.obsidian`, `.trash`) are refused, as for scripts.
- **Asking (T14, T26).** Changes are asked for and allowed by kind:
  - *The `edit` tool*: asks before it changes a file, showing the lines that go and come.
    Editing a script (`.py`) is a kind of its own.
  - *`run_python`*: the code is classified first, by a request to the model that holds only
    the code: does it make or change notes, other files, scripts; does it rename or move;
    does it trash or merge. Code that only reads runs at once. For the kinds not allowed
    yet the user is asked before the code runs, showing the code and naming the kinds
    (**Run Python that will: create or change notes; trash or merge files**). Their answer
    is for those kinds, not for this code.
  - The sandbox holds running code to what it was found to change: a call of another kind
    stops it and asks for that kind, in place of the script runner's own question.

  The answers are **Reject**, **Allow** (this once), **Allow for session** and **Always allow**
  (this vault, until taken back in the settings). **Reject** is an answer to the model, not an
  error for the user: the turn goes on. A session that is resumed starts with nothing allowed
  for the session.
- `run_python` needs `Run`s keyed by something other than a script's path: a synthetic key per
  call. `vault.ask`/`vault.pick` and the question of T14 surface in the panel, not in a tab.

### Instructions and skills from the vault

- **`AGENTS.md`** at the top of the vault: appended to the system prompt. Read when a session
  starts and again when the file changes (the watcher tells); the panel names it as loaded.
- **Skills**: `Skills/<name>/SKILL.md`. Only `name` and `description` of each go into the
  system prompt; the model reads the body with `read` when it needs it. A skill may hold
  further files (notes, `.py` scripts) it refers to.
- **Built-in skills**, compiled into the app (`include_str!`), listed with the same mechanism
  under a reserved path the `read` tool serves:
  - `vault-python` — the `vault` module (from `proto::API`), what Monty can and cannot do (no
    packages, no network, the standard-library modules there are), when to use `run_python`
    over the plain tools.
  - `vault-markdown` — what this app renders: wiki links, embeds, callouts, properties, tasks,
    math, and **mermaid `graph`/`flowchart` only** (other diagram types are not drawn).
  - `bases` and `canvas` — their file formats and the `vault` functions for them.
- **Commands from the vault**: a skill is also a slash command (`/name` in the input field
  inserts its body as the message). No separate mechanism.

### Chat features

| Feature | Notes |
| --- | --- |
| Streaming answers | Drawn block by block, as script output is |
| Stop | Ends the turn at once; what was streamed stays; a running `run_python` is stopped |
| Tool calls shown | One folded line per call (`read Projects/Plan.md`), unfolding to arguments and result; an edit unfolds to its change |
| Thinking shown | Where the endpoint sends it: folded, dimmed |
| Multi-line input, history of sent messages | `Enter` sends, `Shift+Enter` breaks the line; `↑` in an empty field recalls |
| `@` mentions | `@` completes notes and files (the completion the editor has for `[[`); a mentioned file is attached as text |
| Slash commands | `/new`, `/clear`, `/compact`, `/save`, `/model`, `/skills`, and one per skill |
| Sessions | New, list, resume, rename, delete; the last one of a vault is restored with the layout |
| Edit and resend | Change an earlier message of one's own; the session forks from there (rig's `Conversation` keeps lineage) |
| Retry | Ask again for the last answer |
| Copy | A message, or a code block of it |
| Insert into note | An answer, or a block of it, at the cursor of the note shown |
| Save as note | The session as Markdown: messages under headings, tool calls as folded callouts, mermaid and code as they are |
| Compaction | When the conversation fills four fifths of the context size of the settings (T22), older turns are replaced by a summary before the next message; also on `/compact` |
| Usage | Tokens of the session in the panel's foot, where the endpoint tells them, and how much of the context size (T22) is filled |
| Errors | An endpoint's error is shown in the session with **Retry**; rate limits are retried with a wait |
| Endpoint out of reach | The panel says so in place of its input field and is read-only; it looks again by itself and comes back when the endpoint answers (T25). Nothing else of the app is affected |
| Links | `[[Note]]`, `#tag` and web links in an answer are clicked as in a note |
| Queued message | A message sent while a turn runs is sent when it ends |

### Settings

A section **AI agent** in the settings of both frontends: the kind of endpoint (OpenAI-compatible
/ Anthropic-compatible), base URL, API key, model with a **List models** button beside it,
context size, reasoning effort, a **Test connection** button, and what is always allowed in this
vault (T14), each with a way to take it back. The key is typed into the settings and handed to
the system's password store (T13); the settings file holds only that there is one — or, on
Linux without such a store, the key itself (T18), and the section says so. Empty
base URL: the agent's panel says how to set it up, and nothing else of the agent is shown.

- **List models (T24).** The button sends one request for the endpoint's list of models
  (`GET <base URL>/models`, in the form of the kind chosen), with the base URL and the key as
  they stand in the fields at that moment, saved or not. Nothing is cached: every press asks
  again. The answer opens as a list under the field, with a filter to type into; choosing a
  line puts its id into the model field and closes the list, `Esc` closes it and leaves the
  field alone. While the request runs the button shows it and the settings stay usable; an
  error (no such address, key refused, a server without a list) is shown in the list's place,
  and the field can still be typed into. Disabled while the base URL is empty. The request is
  the one the panel's picker uses (T20).
- **Context size (T22).** A number of tokens. Compaction and the usage line go by it; it is
  never sent. Where the list of models tells a context size for the model picked (some servers
  do), it is put into the field along with the name, and can be changed after.
- **Reasoning effort (T23).** A choice of **Default**, **Low**, **Medium**, **High**.
  **Default** leaves the request as it is. The others send `reasoning_effort` (OpenAI-compatible)
  or `output_config.effort` (Anthropic-compatible); a server that refuses them answers with an
  error the session shows, and **Test connection** sends the effort chosen, so that this is
  seen in the settings and not in the first conversation.
- Model, context size and effort belong to an endpoint and are kept with it; the panel's
  picker (T20) changes the model for a session and leaves the other two as set.

## 4. Parts to do

### Phase 1 — spike: the loop, headless — built

1. ✅ `crates/notes-agent` with rig (`=0.47.1`): endpoint config (kind, base URL, model, context
   size, reasoning effort), worker thread, events over a channel with `wake()`.
2. ✅ The read-only tools (`glob`, `search`, `read`), answered on the calling thread through a
   `Host`-like trait in `notes_core` (`notes_core::agent::Host`, pumped by `Core::tick`).
3. ✅ A stub endpoint for tests (`notes_agent::stub`: a local listener that answers streams of
   both wire formats); no test reaches the network. Its streams are written by hand to the
   formats as documented, not recorded from servers: recordings of real ones (Ollama,
   llama.cpp, OpenRouter, Anthropic) are still to be added, see the risk on compatible endpoints.
4. ✅ The `ureq` adapter (T17, `http.rs`, about 130 lines): streaming and stopping are proven
   against the stub — an answer is shown piece by piece while the server holds the rest back,
   and a stop closes the connection at once (`ureq`'s `Agent::shutdown`, which ends a read that
   waits) — and against a real OpenAI-compatible endpoint (section 8): the fallback to rig's
   stock transport is not needed. An Anthropic-compatible endpoint was not tried. The key:
   `key.rs` reads and writes the system's password store (`keyring`), and decides where the
   key goes without one (T13, T18).
5. ✅ Listing the endpoint's models (T24) as a request of the crate, off the UI thread, answered
   as an event; the stub serves a list in both forms, one with context sizes and one without.
6. ✅ Reasoning effort (T23) put into the request for both kinds; a test reads what the stub
   received for each value, and that **Default** adds nothing.
7. ✅ An endpoint out of reach (T25): the agent is read-only, looks again every 15 seconds, and
   comes back; a test runs it against a server that hangs up.

Done when: a test asks a question of the sample vault through the stub, the model calls
`search` and `read`, and the streamed answer arrives as events — for both kinds of endpoint;
and the list of models arrives from the stub in both forms. **Reached**, with the exception
named in 4.

### Phase 2 — changing the vault — built

1. ✅ `edit`, with the question of T14 (Reject / Allow / Allow for session / Always allow, per
   kind) as a state of the session (`Session::asking`: the kind, what is wanted in a line, and
   the lines that go and come) and a call to answer it (`Agent::decide`; a `Command` for it
   comes with the panel). The change is worked out before anything is asked
   (`tools::plan_edit`) and made by the path a script's `vault.write` takes
   (`notes_script::write_file`): a note takes it as typed and is saved at once, with its
   snapshots; another file is written whole; a missing one is made. What is always allowed
   is kept by vault in `agent-allowed.json` in the app's data folder (`allow.rs`).
2. ✅ `run_python`: before it runs, the code is classified by the model in a request of its
   own (T26, `provider::classify`); the user is asked for the kinds of change that are not
   allowed yet (`Session::asking`, with the kinds, a line that names them, and the code), and
   a rejected piece of code never runs. It then runs in the sandbox under a name no file of
   a vault has (`.agent/python-N.py`), with a gate of its own in `notes-script`
   (`Gate::Agent`, the kinds it may make; `notes_script::kind_of` tells the kind of each
   call by its function and the file it names): any other change stops it and asks, and a
   call rejected there raises `PermissionError` in the code, which goes on. Its output and
   traceback are the tool's answer; `vault.ask`/`vault.pick` surface as `Session::input`
   (`Agent::answer`). A turn that ends, ends its code.
3. ✅ Built-in skills (`skills.rs`, `crates/notes-agent/skills/*.md`): `vault-python`,
   `vault-markdown`, `bases`, `canvas`. Their names and descriptions are in the system
   prompt; the model reads one with `read` under the path `skill:<name>`. The functions of
   `vault-python` are written from `proto::API`, under the heading that says what each is
   asked for; a test fails when a function is in `API` and in none of `READS`, `CHANGES`,
   `TAKES`, and one checks that the skill lists every function.
4. ✅ Bounds: a tool's answer is cut at 48 KiB; the model is asked at most 50 times in a turn
   (`MAX_ROUNDS`); a turn is ended after 30 minutes, the time it waits for the user not
   counted (`MAX_TURN`, looked at with every frame); the code keeps the limits of a script's
   run (memory, computing time).

The tests of `run_python` start the real runner (`crates/notes-script-runner/tests/agent.rs`).

### Phase 3 — the panel in the window — built

1. ✅ `RightView::Agent` (`src/agent.rs`): the input field, the session drawn with `md::render`
   (mermaid, tables, links), tool calls as one line that unfolds, thinking folded, stop. The
   panel asks whether the endpoint is there when it is first shown (`Agent::check`), and
   shows `Agent::notice` in place of the input field while it is not (T25). The question
   before a change (T14, T26) and what the agent's code asks are answered in the panel.
   The same view is a tab (`Tab::Agent`), for width.
2. ✅ Settings page **AI agent**: kind, base URL, key, model with **List models** beside it and
   its list to pick from (T24; a context size the endpoint tells is taken with the model),
   context size, reasoning effort, **Test connection** (asks for a tool call, with the effort
   chosen), and what is always allowed with **Take back**. The endpoint is kept in
   `settings.json` (`agent`); the key in the password store, read off the UI thread at the
   start (`notes_agent::setup`), or in `settings.json` (`agent_key`) where there is no store
   (T18).
3. ✅ `AGENTS.md` and `Skills/` of the vault: read from the vault as the app holds it at the
   start of every turn, so a change counts at once and nothing has to be watched; the panel
   shows what is loaded (T15). A skill of the vault stands in for a built-in of its name.
4. ✅ `@` mentions (`@[[Note]]`, completed in the field, attached as text), slash commands
   (`/new`, `/clear`, `/save`, `/model`, `/skills`, `/help`, one per skill;
   `notes_agent::message`, the same for both frontends), the context line (T19: the note
   shown, and the selection in Source mode), the model picker (T20).
5. ✅ Commands and palette entries: **Agent: New session**, **Stop**, **Save session as note**,
   **Insert last answer into note** (the core's: `Command::Agent…`), and the window's
   **Toggle agent**, **Open session in tab**, **Settings**.
6. ✅ Save as note (T9), copy and insert into note (of the last answer).

Not done of phase 3, and why:

- **The selection for the context line** is read in Source mode only: Live Preview edits a
  note block by block and holds no selection of the note to read.
- **Copy** copies the last answer whole; copying one code block of it, and copying or
  inserting an earlier answer, are not there: `md::render` draws an answer as it draws a
  note, and has no place to hang a button on a block.
- **`/compact`** comes with compaction (phase 4).
- **The terminal** has no panel yet (phase 5; `TUIGAP.md` says so).
- No screenshot of the panel in the README: there is none to take without an endpoint.

### Phase 4 — sessions — built

1. ✅ A session is kept per vault in the data folder (T16; `store.rs`:
   `agent-sessions/<vault>/<id>.json`, the vault's folder named by a hash of its path), from
   its first message on, written when it changes and never on the thread's hot path of a
   stream (once per answered request, and at the end of a turn). List, resume, rename,
   delete (`Command::AgentResume`…, the **Sessions** list in the panel). What is kept is the
   session as shown and the messages as the model is sent them (rig's `Message`, as JSON),
   not rig's `Conversation` type: we hold the history ourselves since the loop is ours (T2).
2. ✅ Edit-and-resend (`Agent::resend`) and retry (`Agent::retry`). The session is cut back to
   the message and goes on from there; the course it had before is not kept beside it (no
   fork: rig's lineage is its `Conversation`'s, which we do not use).
3. ✅ Compaction (`Agent::compact`, `provider::summarise`): at four fifths of the context
   size of the settings (T22) the older turns are summarised by a request of its own before
   the next message goes out, and on `/compact`. The model is sent the summary in their
   place; the session shows all that was said. A summary that fails is said in the session,
   and the message is sent as it is. The usage line shows tokens of the context size.
4. ✅ A vault that is switched ends its running turn and keeps its session; the session a
   vault was last in is there again when it is opened, also at the start of the app.

Done since: T27 to T31 (queued messages, the retry of a busy endpoint, the count of the
context with compaction before a message, within a turn and after a refusal, the cursor,
the import from opencode), and T18's file mode: `settings.json` is its owner's alone to read
from before a key is written into it (`settings::owner_alone`; its test runs on Unix only).

### Phase 5 — terminal, docs — built

1. ◐ The agent in the TUI (`crates/notes-tui/src/agent.rs`): its session is a tab
   (`Tab::Agent`), a page made by the reader that shows what a script printed
   (`read::agent_page`); a message is typed into a prompt, what the agent asks is answered
   from a picker, the sessions and the endpoint's models are pickers, and the endpoint is set
   in the settings list. The commands are the core's, as in the window. **Different from
   the plan:** no `RightView::Agent` (a conversation cannot be read in a sidebar a terminal
   has room for: the tab is the panel), and the input is the one-line prompt the terminal
   has, not the editor widget. The keys on the tab are those of a script's output (`i`,
   `y`, `s`, `r`), not rows of their own in the key table.
2. ✅ `TUIGAP.md` has a section on the agent: what is the same, what differs, what is not
   built (the context line, edit-and-resend, thinking, renaming a session).
3. ✅ `docs/features/agent.md` (set-up, what leaves the machine, tools, questions, `AGENTS.md`,
   skills, sessions), `docs/user-interface/settings.md`, README, both languages in `i18n`.
   **Not done:** a screenshot in the README (none can be taken without an endpoint).

## 5. Risks

| Risk | What is done about it |
| --- | --- |
| **Dependencies.** The app has no async runtime; rig's stock transport brings tokio, reqwest and hyper | Measured (section 6); the `ureq` adapter adds no runtime and no second HTTP stack (T17) |
| **rig moves.** 0.47 differs much from older releases and from most examples | Exact pin; rig's types stay inside `notes-agent` (`provider.rs`, `turn.rs`), the frontends see the crate's own `Session` |
| **The endpoint is down, slow or gone** | T25: nothing waits for it on the thread of the app; the agent goes read-only and looks again by itself |
| **Prompt injection.** A note (or a web clip in the vault) can tell the model what to do | The sandbox has no network; changes ask by kind, and trashing, moving and writing scripts are kinds of their own (T14); code is classified by a request that sees only the code (T26), and the sandbox holds it to the result; edits keep snapshots; the tools reach nothing outside the vault. What remains: a misled model can still edit notes and send their text to the endpoint the user chose |
| **Privacy.** Note text leaves the machine | Off by default (T11); the docs and the settings section say what is sent and to whom; a local endpoint (Ollama, llama.cpp behind an OpenAI-compatible address) works the same |
| **No password store** on some Linux machines; a keychain that asks the user on first use | T18: the key falls back to `settings.json`, owner-readable only, and the settings say so. It is then as safe as the user's account on that machine, and travels with a backup of the data folder |
| **Compatible endpoints that are not quite** (tool calls, streaming, thinking differ between servers) | The stub replays streams of more than one server; **Test connection** checks a tool call, not only a greeting, and sends the reasoning effort chosen (T23). A server without a list of models still works: the model's name is typed (T24) |
| **A context size set wrong.** Too high, and the endpoint refuses a request before we compact; too low, and turns are summarised early | The default is cautious; the size is taken from the list of models where it tells one; an endpoint's "context too long" error compacts and retries once |
| **Scope of "a proper agent"** | The table of chat features above is the scope; T21 and section 7 name what is left out |
| **Parity of the two frontends** | The session and its events are the crate's; a frontend only draws them. Gaps go into `TUIGAP.md` |

## 6. Transport: the two options (decided: T17)

rig-core 0.47 does not do HTTP itself. It sends through a trait of three methods
(`rig_http::HttpClientExt`: `send`, `send_multipart`, `send_streaming`); `rig-reqwest` is the
implementation it ships. Without it, rig-core pulls in neither tokio nor reqwest and runs on
any executor (`futures::executor::block_on` on our worker thread).

Measured on this machine (macOS, aarch64, Rust 1.100) with a scratch crate, against what
`notes-vault` builds today (403 crates):

| | (a) stock: rig-core + rig-reqwest + tokio | (b) rig-core + our adapter over `ureq` |
| --- | --- | --- |
| New crates in the build | 58 | 29 |
| Clean release build of the addition | 28 s (148 s of CPU) | 19 s (77 s of CPU) |
| Async runtime | tokio, one worker thread, for the life of the process | none; `futures-executor`, which rig brings anyway |
| HTTP stack | reqwest, hyper, h2, tower — a second one beside `ureq` (which `egui_extras` uses for images) | the `ureq` 3.5 already there |
| TLS | rustls on **aws-lc-rs** (`aws-lc-sys`: C and assembly, needs a C compiler; the app's rustls uses `ring` today) — two crypto libraries in one program | the rustls on `ring` already there |
| Certificates | the system's (`rustls-platform-verifier`) | `webpki-roots` as today, or the system's with a feature of `ureq` |
| HTTP/2, system proxy, connection pool | yes | HTTP/1.1; proxy from the environment; a pool of `ureq`'s own. Enough for one conversation at a time |
| Stopping a turn | dropping the future ends the request at once | the adapter must end a blocking read: closing the connection from the other thread, or a read timeout it polls |
| Our code | none | the adapter: about 150–250 lines (a thread per request, chunks handed to a stream) and its tests |
| Who keeps it working | rig's maintainers; the path every user of rig is on | us; the trait can change with any rig release (the pin holds until we move it) |
| What goes wrong first | build trouble on a release machine (`aws-lc-sys` on Windows and for cross builds) | an endpoint that streams in a way our adapter has not seen: stalls, a chunk cut mid-event |

As built (phase 1, on Windows): `Cargo.lock` grew by 44 crates, more than the 29 measured
for (b), because the lock file names the key stores of all three systems (`keyring`, with the
Secret Service client for Linux) and rig-core's own dependencies beside the adapter's. No
tokio, no reqwest, no hyper, no second TLS library among them.

Not measured: the size of the finished program (the scratch crate calls nothing, so the linker
drops all of it); from programs of this kind, the stock transport adds a few megabytes, most of
it aws-lc. Not tried: building `aws-lc-sys` for the Windows and Linux packages in `packaging/`.

**In short.** (a) costs build weight and a second TLS and HTTP stack, and saves us from owning
any network code. (b) keeps the build as it is and costs a small piece of code that is ours to
keep correct, in the one place where a mistake shows as a hanging answer. Decided: **(b), tried
in phase 1 against the stub endpoint and one real endpoint of each kind; if streaming or
stopping is not solid within the spike, (a)** — the choice touches nothing outside one file of
`notes-agent`.

## 7. Not in this plan

**A later package: web access.** A `web_fetch` (and perhaps `web_search`) tool. It needs
plumbing of its own: a way to fetch and reduce pages to text, its own kind in the question of
T14, a setting to switch it on, and an answer to what it changes for safety — today note text
can only reach the endpoint the user configured, and a tool that fetches addresses a misled
model chose would end that. To be planned when wanted.

**Not planned.** Sub-agents and MCP servers (T21). Embeddings and semantic search; inline
completion in the editor; images in messages; voice.

## 8. Tests against a real model

`crates/notes-agent/src/tests/live.rs`, built only with the feature `live-tests` and run by
name; never part of `cargo test`:

```sh
cargo test -p notes-agent --features live-tests live_ -- --test-threads=1 --nocapture
```

They read the endpoint when they run, from the settings of opencode on the machine
(`~/.config/opencode/opencode.jsonc`, or the file `NOTES_VAULT_LIVE_CONFIG` names): the
provider and model of its `model`, that provider's `baseURL` and `apiKey`. Nothing of it is
in the repository, and the key is not printed. The model is sent a few notes of a vault of
the test's own.

What they cover: the list of models and the test of the connection; a question answered from
the vault with `search` and `read`, streamed; an answer stopped while it is written; an edit
asked for, allowed and made; the reasoning effort; the classification of code, with an
instruction planted in a comment; the summary of a conversation.

What the first run against a real model found (2026-12-02, an OpenAI-compatible gateway in
front of a local Qwen model):

- **The transport holds** (T17): streaming, tool calls over several requests, a stop in the
  middle of an answer.
- **The summary was answered, not written.** Given the conversation alone, the model went on
  with it. The request now frames the conversation and asks for the summary after it; the
  test checks that what was found in the vault is in the summary.
- **Reasoning effort is the server's vocabulary.** This one takes `low`, `medium` and
  `xhigh`, and refuses `high`. The session shows the refusal, and the agent stays usable; the
  setting offers no `xhigh`. Whether the setting should be a list the server's error can
  widen, or a free text, is open (it was not asked for).
- **An endpoint's error was shown raw**, with all a gateway adds of its routing. It is told
  now by its status and its own message (`provider::failure`).
- **The list of models told no context sizes**; opencode's settings do. The context size of
  the agent's settings stays the user's to set.
- **opencode sends this provider a header of its own** (`options.headers`). The agent has no
  setting for extra headers and sends none; nothing tried here needed it.
