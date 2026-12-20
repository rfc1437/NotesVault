# Agent

The agent is an AI assistant that works on your vault: it finds and reads notes to answer
questions, edits notes, and runs Python on the vault for everything else. It talks to a model
at an endpoint **you** name, such as a local Ollama or llama.cpp server, or a hosted API.

Until you set an endpoint there is no agent, and nothing of your vault is sent anywhere. With
one set, nothing is sent before you send a message or ask for a
[suggested commit message](git.md#a-suggested-message), for which the changes of your
notes are sent. The agent is asked for that beside its session: nothing of it shows up in
the conversation or counts to its context.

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
| Summarise after | How many tokens a conversation may fill before its older turns are [summarised](#long-conversations). Four fifths of the context size where empty |
| Reasoning effort | **Default** sends nothing about it. **Low**, **Medium**, **High** and **Extra high** ask the model to reason that much, in the way the kind of endpoint takes it. Which levels a server knows is the server's: one it does not know it refuses, and the session says so (some know *Extra high* and no *High*) |
| The model reads pictures | Off at first. On: the agent may ask for a [picture of a web page](#the-web) it opens, which goes to the endpoint with the page's text. Only for a model that takes pictures. **Import from opencode** switches it on where opencode's settings say the model takes images |
| Test connection | Asks the model to call a tool, with the settings as they stand: it tells whether the address answers, the key and the model are accepted, and the model can call tools, which the agent needs |
| Always allowed in this vault | The kinds of change you allowed for good (see below), each with **Take back** |
| Web access, and the rows under it | Whether the agent may search the web and open pages, with which browser and which search engines: see [The web](#the-web) |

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
its end is still sent. If you open another vault meanwhile, you are told that what was said
since the session was last kept is lost.

Quitting keeps what is not kept yet at once, also what is on screen of an answer that is
still coming. If that cannot be done, the app does not
quit: it says that what was said since the session was last kept would be lost, and you
choose to stay, to try again, or to quit all the same.

If the app runs twice (the window and the terminal) and both hold the same session, each
writes the session whole: the one that saves last wins, and what the other added is lost.

Sessions are kept in the app's data folder, not in the vault: a vault you sync or share
carries no conversations unless you save one as a note.

### Long conversations

A model's context holds only so much (the **Context size** of the settings). The app keeps
count of how full it is: by what the endpoint reports, and by its own estimate of what was
added since (and of all of it, for an endpoint that reports nothing). The foot of the panel
shows it.

Before a message with which the conversation would reach the number of tokens set as
**Summarise after** (four fifths of the context size unless you set another), the app asks
the model for a summary of the older turns, and the model goes on from that summary.

That is the only time it does so by itself. A turn in which the agent's tools bring in more
than the context holds is not paused for a summary: the endpoint refuses the request, and
the turn fails with what the endpoint said. Run `/compact` and `/retry` then, and set
**Summarise after** lower (or the context size, if it is larger than what the model really
holds) so that there is room for such turns.

The panel says when it summarised, and still shows everything that was said. `/compact`
(**Agent: Summarise older turns**) does it at once. A message from before a summary cannot be
edited and sent again.

## What the agent can do

| Tool | Does |
| --- | --- |
| `glob`, `search`, `read` | Lists files, finds lines in notes, reads a note or text file. A workbook (`xlsx`, `xls`, `ods`) is read as Markdown, a table per sheet, and a document (`docx`) or presentation (`pptx`) as Markdown too. `search` looks through the vault beside the window, which goes on meanwhile, in the notes as they were when the model asked. Never asked for |
| `edit` | Replaces a text in a note or text file, or makes a new file. Not in a workbook, a document or a presentation: those are read only |
| `run_python` | Runs Python it writes in the [sandbox of the scripts](scripts.md), with the same `vault` module: properties, tags, tasks, bases, canvases, renaming, moving, trashing |
| `web_search`, `web_fetch` | Searches the web, and reads a page as Markdown; `web_fetch` can also give a picture of the page, to a model that reads pictures. Only with **Web access** on: see [The web](#the-web) |

The tools above the web's reach nothing outside the vault, and the sandbox has no network.
Only the [web tools](#the-web), where you switch them on, reach the web. Folders whose name
starts with a dot (`.obsidian`, `.trash`) are not read.

### Git

In a vault that is in a [git repository](git.md) the agent has ten more tools. They are
only offered there; in a vault without a repository the model is not told of them.

| Tool | Does |
| --- | --- |
| `git_status` | The branch, the branch of the remote it follows and how far apart they are, whether a merge is in progress, the changed files with the kind of each change, the files in conflict, and the files a pull would change (as of the last fetch or [check](git.md#remote-changes)), with those also changed here marked. Never asked for |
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
says what the last git operation came to before it lists the changed files, and when a
list is long it says how many files are not named; the files a pull would change come after
the changed files, in the room those leave. The same status is part of the first message of
a chat about [what failed](git.md#when-something-fails). In a vault that is a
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

### The web

**Where it works:** on Linux in the window and the terminal, with a browser you install
(below); on macOS in the window, with the system's web view. On Windows the web tools are
written but have never been built or run: they are not known to work there. A terminal on
macOS or Windows has no browser to give the agent.

![The agent searched the web and read a page for a note](../images/agent-web.png)

With **Web access** on (off at first) the agent has two more tools:

| Tool | Does |
| --- | --- |
| `web_search` | Searches with a search engine and gives the page of results as Markdown: titles, links and snippets |
| `web_fetch` | Opens a page of the web (`http` or `https`) and gives its text as Markdown. A long page is given in parts. With **The model reads pictures** on, also a picture of the page where the model asks for one: of what a window shows, or of the whole page |

It searches with **Search engine** (DuckDuckGo at first; the [web viewer](web-viewer.md)
searches with it too) unless the model names another engine of the list, which **Search
engines** edits: DuckDuckGo, Brave, Startpage, Bing, Google and Wikipedia at first, and any
you add. DuckDuckGo's ads are left out of its results. **Agent: Toggle web access** switches
it on and off from the palette.

**What is sent where.** What the model searches for goes to the search engine; a page it
opens is loaded from its site. The text that comes back (and a picture) goes to your
endpoint like a note the agent reads. None of your sign-ins or cookies go along.

**Asked for every session.** Searching the web and opening web pages are two
[kinds](#before-it-changes-anything) you allow once or for the session, never always: a
page can tell the model to put text of the vault into the next address it opens, and an
"always" would let that go unasked for good. An address that neither you (in a message of
the session) nor a result of the web tools gave is asked for every time, also where the kind
is allowed: the question shows the whole address and says that the agent made it.

**The address rules.** These are refused, before a page is loaded and where it ended:

- anything but `http` and `https`; more than 2000 characters; a space, a backslash or a
  control character; a user name or password in the address;
- a host with letters outside ASCII (it is written in its `xn--` form), and a host that is a
  number but no plain IPv4 address (`127.1`, `0x7f.0.0.1`);
- this computer and its network: `localhost`, names ending in `.localhost` or `.local`;
  IPv4 loopback, private (`10.`, `172.16–31.`, `192.168.`), link-local, `100.64/10`, `0/8`,
  broadcast and multicast; IPv6 loopback, unspecified, multicast, `fc00::/7`, `fe80::/10`,
  and those IPv4 addresses written as IPv6.

A search engine you added yourself on this computer or its network (a SearXNG) is the one
exception: its own searches go through, and may end at the same scheme, host and port. Names are not
looked up: a public name that leads to an address of your network is not caught.

**A page is data, not orders.** Text of a page can try to steer the model (prompt
injection). The guards: the questions above, the address rules, text hidden in the common
ways (`hidden`, `aria-hidden`, `display: none`, `visibility: hidden`) is left out — not
all ways: text made transparent, tiny or moved off the screen is read — and every result
starts with a line that tells the model it is data, before the page's address and title.
That makes it harder, not impossible: read what the agent asks to do after it read a page.

**On macOS and Windows** the pages are loaded by the system's web view (WebKit on macOS,
WebView2 on Windows), in a view of the window that is never shown: one for every search
and every page, closed once its text is read. It stores nothing: none of your sign-ins or
cookies, nor those of the web viewer, and nothing it is given stays after the request — it
writes no cookies, storage or cache to disk. A page is granted nothing it asks for (camera,
microphone, place, notifications) and plays no sound (on macOS 11 and on Windows it may). Every address it goes to on the way
(a redirect, a link, a script; on macOS its frames too) is held to the rules of the
addresses: where the page is sent to one it may not go to before it has begun to load (a
redirect), the request ends at once and says so; a way a script or a link takes after that
is not followed, and the page stays as it is; a frame of that kind is left empty. What a page loads by itself (pictures,
scripts, its own requests) is not checked, and on Windows neither are its frames. A
download gives no page and is not saved.

**On Linux a browser of your own is needed.** The pages are loaded by
[Ladybird](https://ladybird.org) or [Obscura](https://github.com/h4ckf0r0day/obscura),
which you install yourself (on Arch and Omarchy: `ladybird-bin`, or
`obscura-browser-bin` from the AUR), and by the app's helper program `notes-vault-web`,
which comes with the app. Without them everything else works, and the **Web access** row
says what is missing.

| Setting | What it is |
| --- | --- |
| Browser for the web tools | The one used where both are found: **Ladybird** at first. Where one alone is found, that one is used. Under it: the one in use, or why there is none |
| Ladybird for the web tools | Where Ladybird's `ladybird-driver` is: its path, its folder, or the program `ladybird` with `ladybird-driver` beside it. Empty: `ladybird-driver` on the `PATH`, else beside the program `ladybird` on the `PATH` (Omarchy: `/opt/ladybird/bin`). Under it: where it was found |
| Obscura for the web tools | Where the program `obscura` is: its path, or its folder. Empty: `obscura` on the `PATH`. Under it: where it was found, and its version |

The browsers are looked for again when the settings are opened and when one of these rows
changes; nothing needs a restart. In the terminal the same rows are in the settings list.

**Each request has a browser of its own.** For every search and every page the browser is
started unseen, with nothing stored, in an empty folder of its own, and ended with all it started
once the text is read. The browser keeps nothing from one request to the next: no sign-ins,
cookies or history, yours or its own. What the tools gave the agent is part of the session,
and is kept with it like the rest of the conversation ([Sessions](#sessions)).

**Pictures of a page**, with **The model reads pictures** on: the model may ask `web_fetch`
for one, and gets it with the text. It goes to the endpoint like the text. The window shows
it small under the tool's line; it is kept beside the session in the app's data folder and
deleted with it. **Save session as note** names it, without putting it in the note. Where a picture was
asked for and cannot be given (the setting is off, the browser could not take it in time),
the tool's result tells the model why.

Ladybird gives the agent no text for a download: it saves the file in its own temporary
folder, which is deleted with it at the end of the request. Obscura saves
nothing, and refuses anything that is not text, HTML or XML; a text file sent as a download
is read as a page. A page has 20 seconds to load (Obscura gives up after 12).

**What the agent cannot be held to on Linux:**

- The addresses are checked before a page is loaded and where it ended, but not on the
  way: a redirect in between, and what a page loads by itself (pictures, scripts, its own
  requests), are not seen. In Ladybird a page of the web can reach addresses on this
  computer or its network, as in any browser. Obscura refuses those by itself, also for
  what a page loads, except during a search with a search engine you added yourself.
- Ladybird asks for pages in the app's language. Obscura always asks for them in English.
- Obscura names itself honestly (`Mozilla/5.0 (X11; Linux <arch>) Obscura/<version>
  NotesVault`), but its `Sec-Ch-Ua` headers name Chrome; it has no switch for them. Its
  stealth mode is never switched on (settings of yours in `OBSCURA_…` variables are not
  passed on). A build of Obscura made with its `stealth` feature cannot be told apart from
  the standard one, and is used as it is.
- Page scripts run in Obscura's own process, without a sandbox. One process for each page,
  an empty folder and no storage are the guard.
- While a request runs, Ladybird's driver listens on a port of `127.0.0.1` without a
  password: another program of this computer could drive that browser for those seconds.
  It holds nothing of yours.
- Ladybird is not started where the path of the runtime folder (`XDG_RUNTIME_DIR`) is
  longer than 44 bytes: its driver cannot make its sockets there.
- Some sites turn an unseen browser away; Google's search does. With Obscura, Bing gives no
  results either.

**What it cannot do anywhere:**

- A page behind a sign-in, a cookie wall or a captcha gives what a visitor without an
  account sees; a search engine may answer with a captcha. The model gets the text that came
  and can try another engine.
- PDF files and other downloads give no text, with one exception: Obscura reads a
  download that is text, HTML or XML as a page.
- One address in, one page out: no clicking, typing or scrolling in a page.

**What differs by system**, most important first:

| | Linux | macOS | Windows (never built or run) |
| --- | --- | --- | --- |
| Checked on the way (redirects, links, scripts) | no: before and where it ended | yes, frames too | yes, not its frames |
| A page's sound | not tried (both run headless) | silent; on macOS 11 it may play | may play |
| Language the pages are asked in | Ladybird: the app's; Obscura: English | the system's | the system's |
| Pictures | both browsers | yes | written |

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
- the web: searching the web · opening web pages (`web_search`, `web_fetch`)

So allowing Python to write notes does not allow it to trash them, or to write scripts.

Two things are held tighter. **Fetch, pull and push**, and **the web**, can be allowed for a
session at most, never always: a push shows your commits to others and cannot be taken
back, and a page can tell the model to send text of the vault to an address; so every new
session asks again. An address the agent made itself is asked for each time
([The web](#the-web)). **Aborting a merge** is asked for every single time, whatever you
allowed, and the question says what is lost: the files the merge changed go back to the last
commit, with what was edited in them since. For these the answers that do not apply are
not offered.

**How Python is asked for.** Code starts at once in the sandbox, and reads without a
question. At the first change of a kind you have not allowed, it waits there and you are
asked for that kind, with the code shown. If you say no, that change is not made, and the
code hears of it; what it changed before, of kinds you had allowed, stays changed. The code
may do what is allowed at the moment it starts: a kind you take back while it runs is asked
for again by the next code.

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
| Agent: Toggle web access | Switches the [web tools](#the-web) on or off; says why where there is no browser for them |

## Limits

- Editing a message replaces what came after it: the earlier course of the conversation is
  not kept beside the new one.
- [The web](#the-web) is not there in a terminal on macOS and Windows. On Windows it was
  never built or run. A page is no more than what an anonymous visitor sees, and text of a
  page can try to steer the model.
- A picture of a page is at most 1280 pixels wide, 8000 tall (a longer page is cut, and the
  model is told) and 1 MB (PNG, else JPEG, made narrower until it fits). Endpoints scale a
  tall picture down further, so the text of a whole page may be too small for the model to
  read; a picture of the window keeps it legible. The newest two pictures stay in the
  conversation; older ones, and all of them when it is summarised, are replaced by a line
  that says so.
- What a tool gives at once is cut (48 KB, 2000 lines of a file, 2000 rows of a sheet): the
  agent is told, and reads on from there. **Settings → Files & links** sets these
  [limits](text-and-data-files.md#limits); 0 turns one off.
- A mermaid diagram in an answer is drawn only if it is a flowchart, as in a note.
