# Agent

The agent is an AI assistant that works on your vault: it finds and reads notes to answer
questions, edits notes, and runs Python on the vault for everything else. It talks to a model
at an endpoint **you** name, such as a local Ollama or llama.cpp server, or a hosted API.

Until you set an endpoint there is no agent, and nothing of your vault is sent anywhere. With
one set, nothing is sent before you send a message — with one exception that is off until
you turn it on: [suggested commit messages](git.md#a-suggested-message), for which the
changes of your notes are sent when the Git panel shows them. The agent is asked for those
beside its session: nothing of it shows up in the conversation or counts to its context.

> [!note]
> This page describes the window. In the terminal app the agent is a tab with a prompt for
> messages, and its settings are in the settings list:
> [what the terminal does](../../TUIGAP.md#agent).

## Set it up

Open **Settings → AI agent** (or run **Agent: Settings**).

| Setting | What it is |
| --- | --- |
| Import from opencode | Lists the models [opencode](https://opencode.ai) is set up with on this machine, its default first; the one you choose is taken over with its provider's address and key and its context size, from opencode's own settings. Only providers with an address of their own are listed: one opencode knows by itself has none to take |
| Endpoint | **OpenAI-compatible** (chat completions: OpenAI, Ollama, llama.cpp, LM Studio, OpenRouter and most gateways) or **Anthropic-compatible** (messages) |
| Base URL | Where the endpoint is: `http://localhost:11434/v1`, `https://api.openai.com/v1`, `https://api.anthropic.com`. Empty: there is no agent |
| API key | The key the endpoint asks for; leave it empty for a local server that takes none |
| Model | The name the endpoint knows the model by. **List models** asks the endpoint now for the models it offers and lets you pick one; a name can always be typed |
| Context size | How many tokens the model's context holds (32 000 where empty). The app goes by it for what the panel shows as used. It is never sent. Picking a model from the list fills it in where the endpoint tells it |
| Reasoning effort | **Default** sends nothing about it. **Low**, **Medium**, **High** and **Extra high** ask the model to reason that much, in the way the kind of endpoint takes it. Which levels a server knows is the server's: one it does not know it refuses, and the session says so (some know *Extra high* and no *High*) |
| Suggest commit messages | Off unless you turn it on. On: whenever the Git panel shows changes and no message is typed, the changed files and their diffs are sent to the endpoint for a one-line [commit message](git.md#a-suggested-message). Off: only when you run **Git: Suggest commit message** |
| Test connection | Asks the model to call a tool, with the settings as they stand: it tells whether the address answers, the key and the model are accepted, and the model can call tools, which the agent needs |
| Always allowed in this vault | The kinds of change you allowed for good (see below), each with **Take back** |

The settings are saved as you change them.

**The key** is kept in your system's password store (Keychain on macOS, Credential Manager on
Windows, the Secret Service on Linux), never in the vault. On a Linux system without one (a
terminal over SSH, a bare window manager) it is kept in `settings.json` in the app's data
folder, and the settings page says so.

## The panel

The agent is a view of the right sidebar: select the speech bubble there, or run
**Agent: Toggle agent**. **Open session in tab** (the window icon, or the command) shows the
same session in a tab, where tables and diagrams have room.

Type a message and press `Enter`; `Shift+Enter` breaks the line. The answer appears as it is
written, as Markdown: links, tags and web addresses in it can be clicked like in a note.
**Stop** ends an answer at once; what was written of it stays.

You need not wait for an answer to write the next message: one sent while the agent is busy
waits, shown under the session, and is sent when the answer before it is there. **Stop**
sends none of what waits.

| In the field | Does |
| --- | --- |
| `@` and a few letters | Completes a note or a script (`Tab` takes the first): `@[[Plan]]`, `@[[Scripts/tidy.py]]`. What is mentioned is sent with the message |
| `/` | Lists commands: `/new`, `/save`, `/model name`, `/compact`, `/retry`, `/skills`, `/help`, and one for every skill |
| `↑` in an empty field | Brings back what you sent before |

Above the field a line names the note you have open, the line your cursor is in, and how
much you selected (the selection in Source mode): that goes with your message, so "summarise
this" and "add a table here" work. The **×** takes it off for one message.

Each tool the agent uses is one line (`read Projects/Plan.md`); click it to see what was asked
and what came back. Under the last answer, **Copy** copies it, **Insert into note** puts it
into the note shown after the line your cursor is in (at its end where there is no cursor),
and **Retry** asks for it again. **Edit** under a message of
your own puts it back into the field: change it and send it, and what came after it is
replaced. The foot of the panel shows how much of the context the conversation fills.

The head of the panel has the model (pick another one for this session), **New session**,
**Sessions**, and **Save session as note**, which writes the conversation into a note of the
vault, tool calls as folded callouts.

### Sessions

A session is kept from its first message on, and is there again when you open the vault. The
**Sessions** list in the head of the panel holds the ones of this vault, the one you added to
last first: select one to go on with it, type into the field at the top to name the one you
are in, **×** deletes one. What you allowed "for the session" is asked again in a session you
come back to, and in the one that takes the place of a session you delete.

A session that cannot be kept (its file cannot be written) is not given up: you are told
once, it is tried again every few seconds, and **New session** or another session does not
take its place before it is kept: the turn that runs goes on, and a message that waits for
its end is still sent. If you open another vault meanwhile, the session stays the one of the
vault it was held in, and is kept there as soon as that works.

Quitting keeps what is not kept yet at once, also the session of a vault you left and what
is on screen of an answer that is still coming. If that cannot be done, the app does not
quit: it says that what was said since the session was last kept would be lost, and you
choose to stay, to try again, or to quit all the same. The same is said while the quit waits
for another program that is writing the settings.

If the app runs twice (the window and the terminal) and both hold the same session, neither
writes over what the other kept: where the other one went on with the session, renamed it or
deleted it meanwhile, what was said here is kept as a session of its own, "… (copy)", and
you are told.

Sessions are kept in the app's data folder, not in the vault: a vault you sync or share
carries no conversations unless you save one as a note.

### Long conversations

A model's context holds only so much (the **Context size** of the settings). The app keeps
count of how full it is: by what the endpoint reports, and by its own estimate of what was
added since (and of all of it, for an endpoint that reports nothing). The foot of the panel
shows it.

- Before a message that would fill four fifths of the context, the app asks the model for a
  summary of the older turns, and the model goes on from that summary.
- A turn in which the agent's tools bring in so much that the context is nearly full is
  paused for such a summary too, and then goes on.
- If the endpoint refuses a request as too long all the same (the context size in the
  settings is larger than what the model really holds), the app summarises and sends the
  message again, once. Lower the context size in the settings if you see that happen.

The panel says when it summarised, and still shows everything that was said. `/compact`
(**Agent: Summarise older turns**) does it at once. A message from before a summary cannot be
edited and sent again.

## What the agent can do

| Tool | Does |
| --- | --- |
| `glob`, `search`, `read` | Lists files, finds lines in notes, reads a note or text file. A workbook (`xlsx`, `xls`, `ods`) is read as Markdown, a table per sheet, and a document (`docx`) or presentation (`pptx`) as Markdown too. Never asked for |
| `edit` | Replaces a text in a note or text file, or makes a new file. Not in a workbook, a document or a presentation: those are read only |
| `run_python` | Runs Python it writes in the [sandbox of the scripts](scripts.md), with the same `vault` module: properties, tags, tasks, bases, canvases, renaming, moving, trashing |

It reaches nothing outside the vault, and the sandbox has no network. Folders whose name
starts with a dot (`.obsidian`, `.trash`) are not read.

### Git

In a vault that is in a [git repository](git.md) the agent has ten more tools. They are
only offered there; in a vault without a repository the model is not told of them.

| Tool | Does |
| --- | --- |
| `git_status` | The branch, the branch of the remote it follows and how far apart they are, whether a merge is in progress, the changed files with the kind of each change, the files in conflict. Never asked for |
| `git_diff` | What changed in a file, as a unified diff: in the vault against the last commit, or in one commit against the one before it. Never asked for |
| `git_log` | The commits that changed the vault, or one file, newest first, 20 at a time. Never asked for |
| `git_show` | A file as a commit has it. For a file in conflict: the three versions the merge has of it (common ancestor, yours, theirs). Never asked for |
| `git_commit` | Commits all changes of the vault with a message; concludes a merge once no file is in conflict |
| `git_resolve` | Marks a file in conflict as resolved, as it is in the vault. The conflict markers are edited away first, with `edit`: a file that still has them is refused, and only you can mark such a file (**Git: Mark file resolved (keep conflict markers)**) |
| `git_abort_merge` | Gives up the merge in progress |
| `git_fetch`, `git_pull`, `git_push` | What the buttons of the Git panel do |

What they read is held to the repository of the vault. `git_diff` shows a file as it is in
the vault only if git knows it: a file git ignores is not read, whatever it is called. A
commit is named as `git_log` names it, or as `HEAD`, a branch or a tag, with `~N` or `^N`
after it (at most 1000 steps back in all); during a merge `MERGE_HEAD` names the commit
that is merged in. Git's search forms (`:/text`, `@{…}`, ranges) are refused. `git_status`
says what the last git operation came to before it lists the changed files, and when the
list is long it says how many files are not named. In a vault that is a
folder of a larger repository, the model is told how many files outside the vault are in
conflict, not their names.

When a pull or merge of yours stops at conflicts, the app offers to start a session in
which the agent settles them with these tools, one file at a time and asking before every
change: see [Conflicts with the agent](git.md#conflicts-with-the-agent).

The tools that change something do exactly what your own commands do, with the same
safeguards: what you typed is saved first, one operation runs at a time, a pull needs a
vault without uncommitted changes, and a push is never forced. Each tells the model what
came of it, also when it failed; a failure of something the agent started is shown in the
session, not in a dialog.

**What you are asked.** The question for a commit shows the message as it will be
committed (tidied as git tidies it; for a merge concluded without a message, the one git
wrote for it) and how many changed files there are as of now. For that the app saves what
you typed and reads the repository first. The commit is then made with exactly the message
you were shown; a file that changes after the question is committed with it, as with every
commit of the whole vault. The question for a
fetch, pull or push shows where it goes: the branch, the address of the remote (the push
address, where the repository has a separate one) and the branch there; for a push also
about how many commits are sent, counted against the last fetch. Your yes is for exactly
that: if the repository is set up to go somewhere else by the time you answer, or — for a
push — the branch has other commits than when you were asked, nothing is fetched or sent
and the model is told why. That also holds when the remote first asks you to sign in:
after the sign-in the push goes out only as the one you allowed. In every question the agent
asks, characters that would not show as what they are (control characters, direction
overrides) are written out, as `\u{202e}`; line breaks and tabs in a message, code or the
lines of an edit stay.

**What they can never do.** No tool signs in, reads a stored sign-in, sets the remote's
address or changes git's settings. When a commit needs your name and e-mail address, or
the remote asks you to sign in, the app asks *you* in its own dialog, and the model is told
to wait. The tools take paths of files in the vault only: nothing outside it, no `..`,
nothing inside `.git`. The address of the remote is shown to the model as the app shows
it to you: scheme, host and path, without a user name or token in it and without anything
after a `?` or `#`. Error messages from a remote are cleaned the same way before the model
sees them, together with every secret the app knows for that remote; a secret of some
other kind that a server puts into its message cannot be recognised
([details](git.md#the-remote)). An "always allowed" entry for fetch, pull and push in a hand-edited
allow file is ignored: those are asked for in every session.

## Before it changes anything

The agent asks first, in the panel, showing what it wants to do: the lines an edit takes out
and puts in, or the Python it wants to run.

| Answer | Means |
| --- | --- |
| **Reject** | Not this. The agent is told, and goes on without it |
| **Allow** | This once |
| **Allow for session** | This and later changes of the same kind, until the next session |
| **Always allow** | The same, in this vault, until you take it back in the settings |

"Kind" is what is changed, never one file or one piece of code:

- editing notes and files · editing scripts (the `edit` tool)
- Python that creates or changes notes · other files (bases, canvases, folders) · scripts
- Python that renames or moves files · Python that trashes or merges files
- git: committing and marking conflicts as resolved (`git_commit`, `git_resolve`)
- git: fetch, pull and push (`git_fetch`, `git_pull`, `git_push`)

So allowing Python to write notes does not allow it to trash them, or to write scripts.

Two things are held tighter. **Fetch, pull and push** can be allowed for a session at most,
never always: a push shows your commits to others and cannot be taken back, so every new
session asks again. **Aborting a merge** is asked for every single time, whatever you
allowed, and the question says what is lost: the files the merge changed go back to the last
commit, with what was edited in them since. For these the answers that do not apply are
not offered.

**How Python is judged.** Before code runs, the app asks the model in a separate request,
which holds only the code and nothing of the conversation, which of these kinds the code
makes. Code that only reads runs at once. For the kinds you have not allowed, you are asked
before it runs. The sandbox then holds the code to that: if it tries a change of another
kind, it stops there and you are asked for that kind. A wrong judgement costs you a question,
never a change you did not allow. Your yes covers the kinds the question names, and with
them the code may do what is allowed at the moment it starts: a kind you took back while the
question stood is asked for like any other.

**An edit is made of the text you were shown.** If the file changes between the question and
your answer (you typed into it, or another program such as Obsidian saved it), the edit is
not made: the agent is told, reads the file again, and asks anew. A file it wanted to make is
never written over one that appeared in the meantime, and a file or note that was moved
away or deleted is not made anew under its old name — also not later, where the edit
waited for a save that had failed. (If you typed into that note yourself meanwhile, your
text is kept and saved as any unsaved edit is.) The agent says "Edited" only once the
file is on disk; if the save fails or meets another program's version, it is told that, and
the change waits in the app like any unsaved edit or [conflict](file-recovery.md).

What is always allowed is kept by vault, outside the vault. If the app runs twice on the same
vault (the window and the terminal), taking a kind back in one holds in the other as well:
the other one sees it before its next change, and in its settings within a second. On a
file system that gives no file locks (some network folders) "Always allow" cannot be kept
safely beside a second running app, so it is not written: you are told, and it holds until
the app is closed.

Notes that are edited keep their [snapshots](file-recovery.md).

## Instructions and skills of the vault

- **`AGENTS.md`** at the top of the vault: what it says is told to the model at the start of
  every turn. Write there how the agent should work in this vault: where things go, how notes
  are named, what language to answer in.
- **Skills**: a folder in `Skills` with a note `SKILL.md`. Its properties `name` and
  `description` say what it is for; the model reads the rest when the work calls for it, and
  you can call it yourself with `/name`.

  ```md
  ---
  name: weekly-review
  description: How the weekly review note is written.
  ---
  List what was done under "Done", link every note that was touched…
  ```

  Four skills come with the app: `vault-python`, `vault-markdown`, `bases` and `canvas`. A
  skill of the vault with the same name stands in for one of them.

The panel shows under its head what was loaded. `AGENTS.md` and skills are part of the vault
and trusted like it: open a vault from someone else as you would run their scripts.

## Commands

| Command | Does |
| --- | --- |
| Agent: Toggle agent | Shows the agent in the right sidebar, or closes it |
| Agent: Open session in tab | The session in a tab |
| Agent: New session | Starts over: nothing is kept of the conversation |
| Agent: Stop | Ends the answer that is being written |
| Agent: Retry last message | Asks again for the last answer |
| Agent: Summarise older turns | Makes room in the model's context now |
| Agent: Save session as note | Writes the session into a note of the vault |
| Agent: Insert last answer into note | Adds the last answer to the note shown |
| Agent: Settings | Opens the settings on the agent's page |

## Limits

- Editing a message replaces what came after it: the earlier course of the conversation is
  not kept beside the new one.
- There is no web access.
- What a tool gives at once is cut (48 KB, 2000 lines of a file, 2000 rows of a sheet): the
  agent is told, and reads on from there. **Settings → Files & links** sets these
  [limits](text-and-data-files.md#limits); 0 turns one off.
- A mermaid diagram in an answer is drawn only if it is a flowchart, as in a note.
