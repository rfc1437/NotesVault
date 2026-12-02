# Agent

The agent is an AI assistant that works on your vault: it finds and reads notes to answer
questions, edits notes, and runs Python on the vault for everything else. It talks to a model
at an endpoint **you** name, such as a local Ollama or llama.cpp server, or a hosted API.

Until you set an endpoint there is no agent, and nothing of your vault is sent anywhere. With
one set, nothing is sent before you send a message.

> [!note]
> This page describes the window. In the terminal app the agent is a tab with a prompt for
> messages, and its settings are in the settings list:
> [what the terminal does](../../TUIGAP.md#agent).

## Set it up

Open **Settings → AI agent** (or run **Agent: Settings**).

| Setting | What it is |
| --- | --- |
| Endpoint | **OpenAI-compatible** (chat completions: OpenAI, Ollama, llama.cpp, LM Studio, OpenRouter and most gateways) or **Anthropic-compatible** (messages) |
| Base URL | Where the endpoint is: `http://localhost:11434/v1`, `https://api.openai.com/v1`, `https://api.anthropic.com`. Empty: there is no agent |
| API key | The key the endpoint asks for; leave it empty for a local server that takes none |
| Model | The name the endpoint knows the model by. **List models** asks the endpoint now for the models it offers and lets you pick one; a name can always be typed |
| Context size | How many tokens the model's context holds (32 000 where empty). The app goes by it for what the panel shows as used. It is never sent. Picking a model from the list fills it in where the endpoint tells it |
| Reasoning effort | **Default** sends nothing about it. **Low**, **Medium** and **High** ask the model to reason that much, in the way the kind of endpoint takes it; a server that knows no such setting answers with an error |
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

| In the field | Does |
| --- | --- |
| `@` and a few letters | Completes a note (`Tab` takes the first): `@[[Plan]]`. A mentioned note is sent with the message |
| `/` | Lists commands: `/new`, `/save`, `/model name`, `/compact`, `/retry`, `/skills`, `/help`, and one for every skill |
| `↑` in an empty field | Brings back what you sent before |

Above the field a line names the note you have open, and how much you selected in it (in
Source mode): that goes with your message, so "summarise this" works. The **×** takes it off
for one message.

Each tool the agent uses is one line (`read Projects/Plan.md`); click it to see what was asked
and what came back. Under the last answer, **Copy** copies it, **Insert into note** adds it
to the end of the note shown, and **Retry** asks for it again. **Edit** under a message of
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
come back to.

Sessions are kept in the app's data folder, not in the vault: a vault you sync or share
carries no conversations unless you save one as a note.

### Long conversations

A model's context holds only so much (the **Context size** of the settings). When a
conversation fills four fifths of it, the app asks the model for a summary of the older turns
before your next message, and the model goes on from that summary. The panel says so, and
still shows everything that was said. `/compact` (**Agent: Summarise older turns**) does it
at once. A message from before a summary cannot be edited and sent again.

### When the endpoint cannot be reached

If no answer comes from the endpoint (the server is down, the address is wrong, you are
offline), the panel says so in place of the field, and the session stays to be read. The app
looks again every 15 seconds and the field comes back by itself. Nothing else in the app
waits for the endpoint.

An endpoint that answers with an error, such as a key it refuses or a model it does not know,
is there: the error is shown in the session.

## What the agent can do

| Tool | Does |
| --- | --- |
| `glob`, `search`, `read` | Lists files, finds lines in notes, reads a note or text file. Never asked for |
| `edit` | Replaces a text in a note or file, or makes a new file |
| `run_python` | Runs Python it writes in the [sandbox of the scripts](scripts.md), with the same `vault` module: properties, tags, tasks, bases, canvases, renaming, moving, trashing |

It reaches nothing outside the vault, and the sandbox has no network. Folders whose name
starts with a dot (`.obsidian`, `.trash`) are not read.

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

So allowing Python to write notes does not allow it to trash them, or to write scripts.

**How Python is judged.** Before code runs, the app asks the model in a separate request,
which holds only the code and nothing of the conversation, which of these kinds the code
makes. Code that only reads runs at once. For the kinds you have not allowed, you are asked
before it runs. The sandbox then holds the code to that: if it tries a change of another
kind, it stops there and you are asked for that kind. A wrong judgement costs you a question,
never a change you did not allow.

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

- If the endpoint refuses a request because the conversation is too long for the model
  after all (the context size in the settings is larger than what the model holds), the
  error is shown: lower the context size, or summarise with `/compact`.
- Editing a message replaces what came after it: the earlier course of the conversation is
  not kept beside the new one.
- There is no web access.
- A mermaid diagram in an answer is drawn only if it is a flowchart, as in a note.
