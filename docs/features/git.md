# Git

A vault that is kept in a [git](https://git-scm.com) repository shows which of its files
changed since the last commit, commits them, and fetches from and pushes to a remote. It
also checks the remote by itself and shows what [waits there to be pulled](#remote-changes).
Git is built into the app: no `git` program has to be installed.

For a vault that is in no repository nothing is coloured, and the Git panel offers to make
it one.

![The Git panel with the changed files of a vault](../images/git-panel.png)

> [!note]
> The app fetches, pulls and pushes over `https://`, where it signs in with a user name and
> password or a token, and over [SSH](#ssh-remotes), with the keys your `ssh` program
> offers. What else is left to your git tool is listed under [Not in the app](#not-in-the-app).

Every git action is in the [command palette](../user-interface/command-palette.md) under
**Git: …**, and the [settings](#settings) have a page for git.

The window, the [terminal](#in-the-terminal) and the
[iPhone and iPad app](../advanced/iphone.md#git) all have it; the iPhone and iPad app
speaks to a remote over `https://` alone.

## Which vaults

A vault whose folder is a repository, and a vault that is a folder inside a larger
repository. Of a larger repository only the files of the vault are shown.

## Changed files

The names of changed files are coloured in the file list and in the
[bookmarks](bookmarks.md):

| Colour | Letter | The file |
| --- | --- | --- |
| Green | `A` | is new: not in the last commit, whether git was told of it or not |
| Yellow | `M` | is changed |
| Yellow | `R` | is renamed |
| Red | `D` | is deleted (listed in the [Git panel](#the-git-panel) only) |
| Pink (magenta in the terminal) | `!` | has a merge conflict |
| Blue (cyan in the terminal) | `↓` | is incoming: a pull would change it (see [Remote changes](#remote-changes)) |
| Red | `↕` | clashes: a pull would change it, and it is changed here too |

Where more than one applies, a conflict wins over a clash, a clash over a change here, and a
change here over an incoming file. A folder is yellow while any file inside it is changed,
open or closed, so a change deep in the vault is found from the top; it is red while a file
inside it clashes, and blue while files inside it are only incoming. A file the remote adds
is not in the file list yet (the [Git panel](#the-git-panel) lists it), and a file the remote
deletes is still there, in blue.

A file is compared with the last commit as a whole. Whether a change is staged makes no
difference, and a change that was undone again shows nothing. Files that the vault's
`.gitignore` leaves out are not shown as changed. Deleted files are not in the file list.

The colours follow the vault as you work: after a save, and after a commit, a checkout or a
pull made with another program, the list is read again within a moment.

If a file is being written at the very moment the app reads the repository, the reading
can fail. The app then keeps showing what it read before, says so in the panel, and reads
again a moment later; only a repository that cannot be read three times in a row is
reported as unreadable. A command given while the repository is unreadable or still being
read says so and does nothing.

## The Git panel

The Git panel is a view of the right sidebar: select the branch icon at its top, or run
**Git: Show changes** from the command palette.

At the top it says where the repository stands:

- the branch that is checked out, or that none is (a detached HEAD)
- the branch it follows on the remote, with `↑` the number of commits you have that the
  remote has not, and `↓` the number the remote has that you have not
- when the remote was last [checked](#remote-changes) (`Checked 2 min ago`), or why the
  last check failed
- that a merge is in progress, while one is, and which files outside the vault it left in
  conflict (in a vault that is a folder of a larger repository)

Below are the changed files, in groups: **Conflicts**, **Changes** (changed and renamed
files), **Added** and **Deleted**. A group without files is not shown. Each file has the
letter and the colour of the table above, and the folder it is in after its name. Deleted
files are listed here, since the file list no longer has them.

Where commits wait on the remote, two more groups follow: **Changed here and on the
remote** (`↕`, red) and **Incoming** (`↓`, blue), the files a pull would change. At the
right of each row stands what the pull does to the file: `A` adds it, `M` changes it, `D`
deletes it. Click one to see [what a pull would bring](#what-a-pull-would-bring) to it.

Click a file to see [its changes](#the-changes-of-a-file) in a tab (`Ctrl`-click, `⌘`-click
on a Mac: in a new tab). That works for a deleted file too: all its lines are shown as removed.

When nothing changed since the last commit, the panel says so.

## Commit

Type what changed into the **Commit message** field of the Git panel and select **Commit**
(or press `Ctrl+Enter` in the field, `⌘+Enter` on a Mac). The first line of the message is
its summary; more lines may follow. **Git: Commit…** in the command palette shows the panel
with the field ready to type into.

A commit takes **all changes of the vault at once**: every file that is new, changed,
renamed or deleted, exactly as the panel lists them. There is no staging of single files.

- What you typed and had not saved is saved first. If something cannot be saved, a note
  waits for your answer about a conflict, or a cell of a base is still being typed into,
  nothing is committed and the app says what to finish.
- The commit holds the files as they are on disk at that moment. A file that changes
  between your look at the panel and the commit is committed as it then is.
- Left out are: files your `.gitignore` names, a git repository inside the vault (a
  submodule or a folder with a `.git` of its own; a submodule is committed as it is
  staged, which the app never changes), and the app's own temporary folders beside a file while it is being saved. The vault's `.trash` and `.obsidian` folders are
  files like any other: add them to `.gitignore` if you do not want them committed.
- In a vault that is a folder of a larger repository, only the vault's files are
  committed. What is staged elsewhere in that repository stays staged and is in no commit
  made here.
- Files kept with **Git LFS** or through any other git filter program, and files git is
  told to store in another encoding (`working-tree-encoding`), cannot be committed here: the
  app cannot run the filter or the conversion, and would commit the file as it is on disk
  where git keeps a small pointer or converted text. Deleting such a file can be committed. A commit that would include such a file is refused and names it; commit
  those with your git tool, or leave them out with `.gitignore`. The panel says when a
  repository uses LFS: when the repository's own attributes (`.git/info/attributes`), the
  `.gitattributes` at its top or one that git knows of in any folder says `filter=lfs`. (A
  `.gitattributes` in a folder below that git was never told of is not looked at for the
  warning; a commit is refused by it all the same.)
- The field keeps your text while you work elsewhere, until a commit took it. Afterwards
  the panel says which commit was made.
- Git's hooks (`pre-commit`, `commit-msg`…) are **not** run: the app does not start
  programs for git.

A commit is not made, and the app says why, when the message is empty, when nothing
changed, while another git program is working on the repository, while a git operation other than a
merge is unfinished (a rebase, a revert, a cherry-pick: finish it with your git tool), and
while no branch is checked out (a detached HEAD: a commit made then would belong to no
branch), and while a file of the vault has a conflict that is not settled (also one left by
a stash or cherry-pick: the file holds both sides, and is not committed like that). A
commit that is not made changes no file and no commit.

If another program commits or switches the branch at the very moment of your commit, the app
says that **the repository changed meanwhile** and commits nothing: try again. The vault's
changes are staged by then, as after `git add`, and other git tools show them so.

While a merge is in progress, the commit [concludes it](#conclude-the-merge).

### A suggested message

The [agent](agent.md) can suggest the message, when you ask for one: click the agent
button beside **Commit** in the Git panel (in the terminal: `s` in the Git panel), or run
**Git: Suggest commit message** from the command palette. Nothing is suggested unasked.

The suggestion is put into the message field like text you typed: change it, replace it, or
commit with it. It is never committed by itself, and what you typed is never replaced: it
is put only into an empty field, or in place of an earlier suggestion you did not change.

The message field belongs to the vault: when you open another vault, what was typed or
suggested for the last one is cleared, since it was a message for another repository. While the agent
is asked, the panel says so quietly; you can type and commit meanwhile. If the agent gives
no answer or is not set up, the field simply stays empty.

**What is sent, and when.** To write the message the agent's endpoint is sent: the paths of
the changed files with the kind of each change (at most 60 are named), what changed in
them as diffs (a file that is not text, or is very large, by a note on that), and the first
lines of up to ten earlier commits as examples of how messages read here. At most about
12 000 characters of diffs are sent: the first 30 changed files are taken in turn, each
gets an even share of what is left (so at least 400 characters), and the files after them
are named only. Files that git ignores and files without changes are never sent, and
nothing is read through a link: if a folder of the vault is a link to a folder elsewhere,
the files below it are named but not read (a diff tab shows nothing for them either). In a vault that is a
folder of a larger repository, only commits that changed the vault lend their first lines:
nothing of the projects beside it is sent. Nothing of it becomes part of the agent's
session.

The suggestion is for the changes as they were when you asked. If you edit notes while
the agent is asked, ask again for a message that covers them. What is on its way is
dropped when you open another vault or start a commit, merge, pull or push, and when you
ask again. Nothing is suggested while a merge is in progress: a merge has git's own
message.

### Your name and e-mail address

A commit says who made it. Git takes the name and e-mail address from its own settings.
Where it has none, the panel asks for them once and writes them to **this repository's**
settings (not to your user-wide git settings), then makes the commit. A merge that needs a
commit asks the same way.

### Start a repository

In a vault that is in no repository, **Initialise repository** in the Git panel (or
**Git: Initialise repository** in the command palette) makes the vault's folder one. No
commit is made for you: all files then show as new, and you commit them as described above.
The first branch gets the name git is set up to give it (`init.defaultBranch`), else `main`.
A vault that is a folder of an existing repository is not made a repository of its own.

### Clone a repository

**Git: Clone repository…** in the command palette, or **Clone** next to **Clone a
repository** on the vault screen, makes a vault of a repository that is kept elsewhere. No
vault has to be open for it. The form asks for:

- the **address** of the repository: an `https://` address or an SSH address, as for
  [the remote](#the-remote);
- the **name** of the new folder. Left empty, it is the name the address ends in
  (`notes` for `https://example.org/me/notes.git`);
- the **Location**, the folder the new one is made in.

While the repository is cloned the form shows how far that is, and **Cancel** (or
**Git: Cancel**) gives it up. A remote that asks who is there is [signed in](#sign-in) at
in the same dialog as for a fetch, and the clone then goes on. When the clone is made, the
folder is opened as a vault and is in the list of vaults; its remote is `origin`.

The clone goes into a folder that does not exist yet, or into an empty one. A folder that
holds anything is refused, and nothing in it is touched. A clone that fails or is given up
leaves nothing behind: the app removes what it made, and only that. Opening another vault
while a clone runs gives the clone up. So does quitting the app, which waits up to two
seconds for the clone to be taken away; if a half-made folder is left all the same, the
next clone into it is refused with a message that names the folder, and you delete it
yourself. Leaving the form, or the question who is there, gives up a clone that waited for
the sign-in: signing in at that host later clones nothing.

### The remote

While a repository has no remote, the panel says so and **Set remote…** (also
**Git: Set remote…** in the palette) takes the address of one, which is kept as `origin`.
It takes `https://` addresses and SSH addresses (`ssh://git@host/path`, `git@host:path`:
see [SSH remotes](#ssh-remotes)).
Wherever the app shows the address (the panel, messages, what the agent is told) it shows
scheme, host and path only: a user name or token in it, and anything after a `?` or `#`,
is left out.

**What a remote says.** Before an error message from git or a remote is shown, or given to
the agent, the app takes out of it: the sign-in part, query and fragment of every address
in it (with or without `https://` in front, `name:secret@host` forms included), and every
secret the app itself knows for this remote — the password and user name in its address,
the values after `?` and `#` in it, and the stored sign-in — however they are spelled
(`%2F`, `%2f` or `/`). That is all it can recognise. If a server writes some *other*
secret into its message in a form that is not an address, the app cannot tell it from
ordinary text, and it is shown and passed on as it came.
Setting the address sends and fetches nothing: see [Fetch, pull and push](#fetch-pull-and-push).

## Fetch, pull and push

Once the repository has a remote, the Git panel has three buttons, also in the command
palette as **Git: Fetch**, **Git: Pull** and **Git: Push**:

- **Fetch** asks the remote what it has and brings its commits into the repository. None of
  your files and none of your branches changes by it; afterwards the panel says how far
  your branch is from the one it follows: `↓` commits to pull, `↑` commits to push, also on
  the buttons (**Pull ↓2**, **Push ↑1**). Branches the remote no longer has are forgotten
  only where git is set up to do that (`fetch.prune`).
- **Pull** fetches, then [merges](#merge) the branch your branch follows into it: nothing
  when you are up to date, a fast-forward, a merge commit, or a merge that stops at
  conflicts for you to settle.
- **Push** sends your branch to the branch it follows. The first push of a branch that
  follows none sends it to the branch of the same name at `origin` and sets that up as the
  one it follows from then on.

The remote is the one the branch is set up to follow, else `origin`; the buttons are there
for whichever it is.

**How git's settings are used.** The app fetches into what the repository knows of the
remote (`refs/remotes/<remote>/…`) and its tags, and pushes one branch to one branch of the
remote it pulls from. Settings that ask for more are not half-followed: the app says so,
changes nothing, and leaves that to your git tool.

| Setting | What the app does |
| --- | --- |
| `remote.<name>.url`, `.pushurl` | Used (the push address for a push). Only `https://`, SSH and folders; an address that cannot be read is refused |
| `remote.<name>.fetch` | Used as it is. Refused for fetch, pull and push when it fetches into anything else than `refs/remotes/<name>/…` or tags (a mirror, `+refs/heads/*:refs/heads/*`): a fetch could move the branch you have checked out and drop commits you never pushed. Also refused: a rule that leaves branches out (`^refs/heads/…`) or names no place to fetch into |
| `fetch.prune`, `remote.<name>.prune`, `remote.<name>.tagopt` | Followed, as git does |
| `branch.<name>.remote`, `.merge` | Used: what is pulled, and where a push goes. Refused when only one of the two is set, when the branch follows a branch of the same repository (`remote = .`), and for a pull when the repository does not fetch that branch. A branch of the same name is never taken in its place |
| no upstream set at all | The first push sets it (`origin`, same name); a pull uses the branch of the same name at `origin` and sets it once the merge was begun |
| `push.default` | `simple` (git's default): pushed to the branch it follows when that has the same name, refused otherwise. `upstream`: to the branch it follows. `current`: to the branch of the same name. `nothing`, `matching`: refused |
| `branch.<name>.pushRemote`, `remote.pushDefault` | Refused when they name another remote than the one the branch follows |
| `remote.<name>.push`, `remote.<name>.mirror` | Push refused: the app would push something else than was set up. For a fetch `mirror` is not looked at, as in git itself: a fetch goes by `remote.<name>.fetch` alone (the row above), which is what refuses a mirror's rules |
| `http.proxy`, `remote.<name>.proxy`, `http.<url>.proxy` | Used; an empty one says that no proxy is used. Where none is set: `https_proxy`, then the system's proxy (see below) |

A pull of a branch the remote no longer has is refused as well: what the repository still
remembers of a deleted branch is never merged.

**What a pull requires.** The same as a merge: a branch that is checked out, no merge or
other git operation unfinished, no file in conflict, and **a vault without changes**:
commit first (the panel says so, and the Pull button waits for it). What you typed is saved
first. All of this is checked before anything is fetched, so a pull never fetches for
minutes only to stop at a change that was there all along. Nothing is stashed for you.
A pull merges exactly the commit the remote had when it was fetched, into the commit your
branch stood at when the pull began, also when the merge has to wait for your name and
e-mail address first. A merge without a fetch (**Git: Merge upstream**) is held the same
way: if it has to wait for your name and e-mail address, it merges the commit the
repository knew when you asked, not one a fetch brought in meanwhile.
What you type while a pull is still fetching is saved again before the merge, and is a
change then: nothing is merged, the pull says to commit first, and what was fetched stays
fetched. If another program switches the branch, or what it follows, while the remote is
fetched, or commits on your branch, nothing is merged either — whether you or the agent
asked for the pull: the app says that the repository changed meanwhile. A
branch that follows none and has a branch of the same name at `origin` is merged with that
one, and follows it from then on; not after a pull that was refused or cancelled.

**What a push requires.** A branch that is checked out and has a commit. Changes that are
not committed are no part of a push and do not stand in its way. When the remote already
has everything, the panel says **Nothing to push** (by what the remote itself says it has).

**A push the remote does not take.** A push is never forced. When the remote's branch has
commits yours does not (somebody else pushed), nothing is sent, nothing changes on your
side, and the panel says so in place of "Pushed": **pull first**, then push again. A push
is told as done only when the remote said that it took the branch; another refusal by the
remote (a protected branch, say) is shown with the remote's own words.

**Progress and cancel.** Fetching and pushing never block the app: you go on writing, and
the panel keeps showing what changed. While something is fetched or sent the panel shows
how far it is (objects and bytes) with a **Cancel** button (**Git: Cancel** in the palette).
One thing is asked of the remote at a time; a second request says so. A fetch that is
cancelled leaves the repository as it was; a pull that is cancelled has merged nothing. A
push can be cancelled until its data is on the way: after that it ends as the remote ends
it, and is told as what it was — pushed, or, if the connection breaks before the remote
answered, as unknown: fetch to see what the remote has. While a connection is still being made there is nothing to interrupt: the cancel takes
effect at the next step, at the latest when the connection times out.

**When the remote does not answer.** The app gives up after 30 seconds without a
connection, and after 2 minutes in which a connected remote says nothing, and tells you;
it does not wait for ever.

**Proxies and certificates.** The proxy is the one git is set up with (`http.proxy`), else
the one of the environment (`https_proxy`, with `no_proxy`), else the one the system is set
up with: nothing has to be set up for the app. On Windows that is the proxy of the Windows
settings — one found automatically or by a setup script included, with the hosts that are
set to go without — and after it the machine's (`netsh winhttp`). On macOS and Linux it is
`https_proxy` alone. A proxy that asks you to sign in, and a SOCKS proxy, are not
supported. The remote's certificate is always checked, and a connection
that cannot be trusted is never used: the app says that the certificate could not be
verified, with the detail. If your organisation signs its servers with its own certificate
authority (GitHub Enterprise often does), that authority has to be installed on the
computer.

**Signing in.** See [Sign in](#sign-in) below.

**Addresses with a password.** A user name or token written into the remote's address
(`https://user:token@host/…`) is never shown: not in the panel, not in messages, not in
what the remote says.

**Other addresses.** A remote in a folder of this computer (a path or `file://`) works. One
at a `git://` or `http://` address is not tried: nothing on such a line is encrypted.

### SSH remotes

A remote at an SSH address (`ssh://git@host/path`, `ssh://git@host:2222/path`,
`git@host:path`) is spoken to by the `ssh` program of your computer (OpenSSH, which macOS,
Linux and Windows 10 and later come with). The app starts it and leaves everything of SSH
to it:

- **Keys.** `ssh` offers what it would offer in a terminal: the keys of your SSH agent
  (also the agent of a password manager), and the ones `~/.ssh/config` names. The app
  never asks for a passphrase and keeps none: a key with a passphrase works once your
  agent holds it (`ssh-add`, or the keychain on macOS).
- **Known hosts.** A host is trusted when `ssh` knows its key (`~/.ssh/known_hosts`). The
  app cannot answer the question `ssh` asks about a new host: connect once in a terminal
  (`ssh -T git@host`) and answer it there. A host whose key changed is refused, as in a
  terminal.
- **Your settings.** Host aliases, ports, `IdentityFile`, `ProxyJump` and the rest of
  `~/.ssh/config` apply. `core.sshCommand` and `GIT_SSH_COMMAND` are not followed: the
  program is always the `ssh` found on your `PATH`.

Nothing is asked of you while a transfer runs. When `ssh` cannot sign in or does not know
the host, the transfer ends and the app says which of the two it was, with what `ssh`
said and the command to try in a terminal. A connection that does not come about is given
up after 30 seconds, one that went silent after about 2 minutes. The sign-in of the app
(below) and its proxy are for `https://` remotes only.

After a fetch or a pull the History panel and open diff tabs show the new state.

## Remote changes

The app checks the vault's remote by itself for commits you have not pulled yet, and shows
what they would change: in the file list, in the Git panel, in a small indicator that is
always in sight, and in a notice when you open the vault. This is the window and the
[terminal](#in-the-terminal); the iPhone and iPad app does not show it yet.

![Blue and red names in the file list, the indicator in the vault bar, and the Git panel with what waits on the remote](../images/git-incoming.png)

### The check

A check is a [fetch](#fetch-pull-and-push) nobody asked for: it brings the remote's commits
into the repository and changes none of your files and none of your branches. It runs in
the background, without a dialog, without a progress line and without a question to sign
in. It is made:

- **when a vault is opened**: at the app's start, from the vault screen, and when you switch
  to another vault (also back to one you had open before), once the repository was read;
- then **every 5 minutes** (the [setting](#settings) **Minutes between checks**), counted
  from the end of the last fetch, yours or a check;
- and whenever you ask: **Check now** in the indicator's menu, or **Git: Check for remote
  changes** in the command palette. That one is made also while the setting is off.

Nothing is checked in a vault without a remote, and nothing by itself while a merge is in
progress. A check waits while something else is being done with the repository, while a
commit waits for your name and e-mail address, and while something you asked for waits for
you to sign in.

**When a check fails**, nothing opens: the Git panel says why under the branch, and the
indicator shows a dim `!` (where commits already wait, it keeps their count). The next check waits twice as long as the one before, up to an hour
(or the minutes set, where those are more); a check that goes well, or a fetch of yours,
counts from the minutes set again.

**When the remote asks who you are**, the checks stop coming by themselves: the app does
not ask you to sign in for something you did not ask for, and does not try a refused
sign-in again and again. The `!` says that the remote wants a sign-in. They come again
once you [sign in](#sign-in) (**Git: Sign in…**, or the dialog a fetch, pull or push of
yours opens) or something of yours at the remote went well. **Check now** is made all the
same, and so is the check at the next opening of the vault.

**Your own commands come first.** A **Fetch** while a check runs takes the check over: from
then on it is your fetch, with its progress, its **Cancel** and, if it fails, its dialog.
Anything else that changes the repository (a commit, a pull, a push, a merge…) gives the
check up and is done right after.

### The indicator

While commits wait, `↓3` (how many) stands in the vault bar at the foot of the left
sidebar, left of the version: blue, or red where a file they change is changed here too.
A dim sync sign stands there while a check runs and nothing waits, and a dim `!` when the
last check failed; hover over it to read why, and when a check last went well. When there is
nothing to say, nothing stands there.

Click it for a small menu: **Pull** (the same as **Git: Pull**; not while something else is
being done, nor where a pull cannot begin: the menu then says **Commit your changes before
you pull.**), **Show changes** (the Git panel) and **Check now**.

The same `↓3` is the first item of the floating status bar of a note (a click shows the Git
panel), and the Git icon at the top of the right sidebar carries a dot in its colour.

### The notice

![The notice of commits that wait on the remote](../images/git-notice.png)

When the check made at the opening of a vault finds commits waiting, a notice at the top
right of the note area says how many, on which branch of the remote, how many files they
change, and how many of those are changed here too:

```
↓ 1 new commit on origin/main
  3 files · 1 also changed here
  [ Pull ]  [ Show changes ]        ✕
```

- **Pull** is **Git: Pull**, with everything it checks and asks. Where a pull cannot begin
  (changes that are not committed, a merge in progress), the notice says **Commit your
  changes before you pull.** in place of the button.
- **Show changes** shows the [Git panel](#the-git-panel); `✕` closes the notice.
- It is no dialog: you go on writing while it is there. It stays until you answer it or
  close it, and closes by itself once nothing waits any more (pulled, here or with another
  program) or another vault is opened.
- While a dialog, the settings or the command palette is open, it is not shown; it comes
  back when they are closed.

The notice comes once per opening of a vault; a switch to another vault and back is an
opening again. It comes every time after **Git: Check for remote changes** or **Check
now**, where commits wait. The checks every few minutes never show it: they only update the
colours, the panel and the indicator. With the background check switched off, nothing is
fetched at the opening, but where an earlier fetch left commits to pull, the notice tells of
them all the same.

### What a clash means

A file is **red**, a clash, when a pull would change it and it is changed here as well:
uncommitted, or in commits of yours that are not pushed. It *may* conflict when you pull:
both sides changed the same file, not necessarily the same lines. Red is a warning, not a
verdict: git finds the conflicts when it merges. Before a pull, commit your changes (a pull starts
only from a vault without changes); where both sides did change the same lines, the pull
stops at [conflicts](#conflicts), as any pull would.

### What a pull would bring

A click on a row of **Changed here and on the remote** or **Incoming** in the Git panel
(`Ctrl`-click, `⌘`-click on a Mac: in a new tab) opens a diff tab called
`Note.md (incoming)`, under the title **What a pull would bring to the file.**

![What a pull would bring to a note, in a diff tab](../images/git-incoming-diff.png)

It shows what the remote changed in the file since your branch and its branch on the remote
last met (the commit both have), up to the newest commit the remote has: what the remote's
side brings, not your own changes. A file the remote adds is all added, one it deletes all
removed. The tab follows the repository: after a fetch that brings more, it shows that; once
nothing waits any more (after the pull), it says **No changes.** **Open file** is not offered
where the file is not in the vault (one the remote adds, or one you deleted here).

## Sign in

A remote that asks who you are gets an answer from what is already there, each tried once
and in this order:

1. a name and password written into the remote's address (`https://user:token@host/…`),
   which git itself offers first
2. the sign-in the vault has of its own for that host, if it has one (see
   [A sign-in for one vault](#a-sign-in-for-one-vault))
3. else the sign-in the app keeps for that host (see below)

Git's credential helpers (`credential.helper`: Git Credential Manager, `osxkeychain` and
the like) are **not used** in this version: a helper is a program that a repository's own
settings can name, and the app does not run programs for a vault. Enter the token once in
the app instead; it is kept from then on.

When neither is there, or the remote takes neither, the app asks: a dialog names the host
and has a field for the **user name** and one for the **password or token** (shown as
dots). Select **Sign in**, and what you had asked for (the fetch, the pull, the push) is
done again right away. **Cancel** leaves the failure shown in the Git panel, with **Sign
in…** to open the dialog again. **Git: Sign in…** in the command palette opens the same
dialog for the remote of the vault at any time, to give a token before anything was
refused or to replace one.

A sign-in is offered only to the host of the vault's remote that it was typed for (a
different port is a different host), only over `https://`, and never twice after the remote
refused it: the app does not try on and on. A remote that sends the app on to another host
gets no sign-in there; the app names that host, and you set it as the remote if it is the
right one. If the remote refuses the sign-in the app keeps, the dialog says so; the sign-in
is kept as it is (the remote may only be having a bad moment) until you type a new one or
sign out. If you close the dialog and sign in later, what had failed is done again only
if it still goes to the same place: the same branch, the same address (for a push, the
address pushes are sent to) and the same branch there. If any of them was changed
meanwhile, nothing is sent; the sign-in is kept, and the app says that the remote or the
branch changed. Your own fetch, pull or push is then a fresh run of the same request on the
branch as it stands at that moment — a commit you made while the dialog was open is part
of it, and a pull checks everything a pull checks — while one the agent asked you to allow
is done only for the commit it was allowed for.

**GitHub** (github.com, GitHub Enterprise) takes no account password for git: use a
[personal access token](https://github.com/settings/tokens) as the password, with any user
name or none. For a private repository a classic token needs the **`repo`** scope, a
fine-grained token the repository permission **Contents: read and write**. In an
organisation with single sign-on the token also has to be **authorised for SSO** (on the
token's page), or the remote refuses it. The dialog says this when the host is GitHub's.

**Where it is kept.** In the system's password store (Keychain on macOS, Credential
Manager on Windows, the Secret Service on Linux), under the host's name: never in the
vault, in a note, or in git's settings. The app's own settings only remember *which* hosts
have a sign-in. On a Linux system without a password store the sign-in is kept in the
app's `settings.json`, which the app then makes readable for you alone, and the app says
so when it keeps it there; once a password store answers, signing in again moves it there. The password is never shown, also not in error messages or in
what a remote says.

### A sign-in for one vault

A sign-in is kept for a host, so every vault with a remote at that host uses it. A vault
can have one of its own instead, for example another account or a token with other rights:
open the vault screen (**Manage vaults**), select **⋯** next to the vault and
**Preferences…**, type the user name and the password or token under **Git sign-in**, and
select **Sign in for this vault**. The command **Vault preferences…** opens the same panel
for the open vault. The vault need not be open; the panel names the host of its remote.

The vault's own sign-in is offered to that host alone, in place of the one kept for the
host. It is kept in the system's password store under the host and the vault's folder; the
app's settings remember only that the vault has one, and for which host. **Forget** in the
same panel removes it, and so does taking the vault off the list. If the remote refuses
it, the panel says so, and the sign-in dialog opens as for any refused sign-in; what you
type in that dialog is kept for the host.

**Sign out.** **Git: Sign out** in the command palette forgets the sign-in for the host of
the vault's remote. The [settings](#settings) list every host a sign-in is kept for, each
with **Forget**: that also forgets one of another vault's remote. If the password store cannot be asked at that moment (a locked
keyring), the app says so plainly: the sign-in could not be removed from the store and may
still be used. The host stays listed as signed in; sign out again when the store can be
reached. (A copy the app kept in its settings for want of a store is removed either way.)

In the terminal the app asks in two steps, the user name and then the password or token,
which is typed unseen.

## Merge

**Git: Merge upstream** in the command palette merges the branch your branch follows (its
upstream, `origin/main` for example, as it was last fetched) into the branch that is checked
out. Nothing is fetched by it: it merges what the repository already has of the remote
(**Git: Pull** fetches first).

What happens depends on how the two branches stand:

- **Up to date**: your branch has everything the upstream has. Nothing is done.
- **Fast-forward**: your branch has no commits of its own. It is moved on to the upstream's
  commit and the files are brought up to date. No commit is made.
- **Merge**: both have commits of their own. Where the changes of the two do not touch the
  same lines, they are merged and the merge is committed at once, with both as its parents
  and git's usual message (`Merge remote-tracking branch 'origin/main'`).
- **Conflicts**: where both changed the same lines, the merge stops and waits for you:
  see below.

A merge **starts only from a vault without changes**: commit first. That way a merge can
always be taken back whole, and nothing you typed stands in its way. What you typed and had
not saved is saved first, and counts as a change. The merge is also not begun, and nothing
is changed, when:

- no branch is checked out, the branch follows none, or nothing was fetched of it yet
  (the app says which)
- a merge or another git operation is unfinished, or a file is already in conflict
- the two branches share no history
- a file the merge would write holds something the repository does not have: changes of
  its own, staged or not, or — where the merge brings a new file — a file git does not know
  (also one your `.gitignore` names) in its place. The app says so (a staged change by
  its file's name; the others in git's words, such as “1 uncommitted change would be
  overwritten by merge”). No file is ever written over by a merge. The files a merge
  writes are those that differ between your
  last commit and the merged result; a file both sides changed in the same way is not
  one of them, and may have changes.
- a file the merge would write is kept with Git LFS or another git filter, or in another
  encoding (see [Commit](#commit)), also where the rule for it (`.gitattributes`) comes
  with the merge itself: merge with your git tool then
- git is set to fast-forward only (`merge.ff = only`) and the branches have diverged

All of this is checked before the first file is written. Git's `merge.ff = false` is
followed too: a merge commit is then made where a fast-forward would do.

Open notes, canvases and bases show the merged files right away, in their tabs.

In a vault that is a **folder of a larger repository**, the merge is of the whole
repository: git cannot merge half of a commit. Files outside the vault are merged with it.
The vault itself must be without changes; outside it, only the files the merge would write
must be: one of those with changes of its own, or a file in the way of one, stops the merge
like one inside, and other changes outside the vault are left as they are.

### Conflicts

When a merge stops at conflicts, the panel says that **a merge is in progress** and lists
the files in conflict at the top, under **Conflicts**. Each of them holds both versions
between git's markers:

```
<<<<<<< HEAD
your lines
=======
their lines
>>>>>>> origin/main
```

Edit the file until it reads as it should and the markers are gone, then select **Mark
resolved** on its row in the panel (or run **Git: Mark file resolved** for the file that is
shown). The file is taken as it is saved. A file that still has markers is not taken; if it
is meant to hold such lines (a note about git, say), **Git: Mark file resolved (keep
conflict markers)** takes it anyway. Only the lines that open a side (`<<<<<<<`) or close
the conflict (`>>>>>>>`) count as markers. A line of equals signs or of bars by itself does
not: it is also how Markdown underlines a heading or writes a table row. A file that one side deleted and the other changed is
there with the changed text: keep it and mark it resolved, or delete it and mark it
resolved to settle it as deleted.

Files in conflict **outside the vault** (in a larger repository) are named at the top of
the panel. They are not settled here: settle them with your git tool.

### Conflicts with the agent

When a pull or **Git: Merge upstream** that you started stops at conflicts, a dialog says
how many files conflict and offers three ways on:

| Choice | Does |
| --- | --- |
| **Let the agent help** | Starts a new session of the [agent](agent.md) in a tab. The session you had stays in the list of sessions; an answer still being written in it is stopped |
| **Settle them myself** | Closes the dialog. The merge stays in progress, with the panel as described above |
| **Abort merge** | Asks the question [described below](#abort-the-merge) and, on yes, gives the merge up |

The dialog always comes first; there is no setting that starts the agent without it. It
waits while another dialog or the command palette is open. Later, while files are still in
conflict, **Ask the agent** in the Git panel and **Git: Let the agent help with the
conflicts** in the palette start the same session — also after a restart with a merge
still in progress.

**What the agent is told.** The first message of the session, written by the app, says
which branch was merged into which and lists the files in conflict by name. The names are
passed as data, with control characters written out. Nothing of the files' content is in
that message: the agent reads it with its tools.

**What the agent does, and what you decide.** File by file it reads the three versions
(common ancestor, yours, theirs), tells you what each side changed and what it proposes,
and then asks before each change:

- the **edit** that settles a file, shown as the lines that go and the lines that come;
- **marking the file as resolved**;
- the **commit** that concludes the merge, with git's own merge message.

Answer **Allow** each time, or **Allow for session** once for edits and once for
committing/resolving to let it go through the remaining files without asking. **Reject**
stops that step and tells the agent so. Where the two sides say different things, not just
the same thing in other words, the agent is told to stop and ask you. It is told never to
abort the merge unless you ask for that; and aborting, if it ever proposes it, is asked
for every single time.

**Abort merge** in the panel works the whole time, also while the agent is answering or
waiting for your yes. It throws away the agent's edits to the conflicted files together
with the merge, as its question says. A step the agent was still waiting to make is then
told that there is no merge any more.

**Files the agent cannot settle.** Files in folders whose name starts with a dot
(`.obsidian`), files of which a side is not text, and files of which a side is over 1 MB
are yours to settle. The dialog names them, the agent is told to leave them alone and
remind you, and its tools refuse them: it can neither edit such a file nor mark it as
resolved, whatever you allowed. Before the agent edits any file in a repository, the app
looks the file up in git at that moment, so this also holds for a merge another program
started a second ago. If git cannot be asked (a repository that cannot be read, say), the
agent's edit is not made silently: you are asked for it, whatever you allowed for the
session or always, with a line that says why git could not be asked. That answer is for
that one edit, and you are asked only once for it; if you allow it, what the file held (a
note or any other text file) is kept as a recovery snapshot first. If every file in conflict is of that kind, or no agent can
be asked (none is set up, or its endpoint cannot be reached, which the dialog tells apart),
the agent's help is not offered and the dialog says how to settle a file by hand.
Conflicts outside the vault are yours as before; the merge cannot be concluded while any
remain.

**What a yes covers.** The agent cannot mark a file as resolved while it still has a
conflict marker — any one of the marker lines, in the length the file is set up for
(`conflict-marker-size`, whatever its value) or the usual seven; only you can, with **Git:
Mark file resolved (keep conflict markers)**. Before the agent asks you for a commit, the
app counts the files it would take in; if they cannot be read at that moment, you are not
asked and the agent is told to try again.
A question to mark a file, to conclude the merge or to abort it is for the merge that was
in progress when it was asked. If that merge is over by the time you answer (aborted,
concluded, or another commit checked out), the question stays, but a yes does nothing
then: the agent is told that the repository changed. The dialog itself is shown for the
merge that stopped, and goes away when that merge ends.

This is one rule for everything that is decided first and done later: it is done for the
repository as it stood when it was decided — the branch checked out, its commit, and the
merge in progress — or not at all. It covers what the agent asks you to allow, the
**Abort merge** confirmation (from the dialog, the panel and the palette: it aborts the
merge that was in progress when the question opened, never a later one, and closes when
the branch, its commit or the merge is another), a commit or
merge that waits for your name and e-mail address, and a fetch, pull or push of the agent
that waits for you to sign in.

**Getting a side back.** There are two ways, also after the merge is concluded:

1. *File recovery.* Before the agent edits a note that is in conflict, the app keeps the
   note as it was — with both sides between the markers — as a snapshot. Open [file
   recovery](file-recovery.md) for the note and take the snapshot from just before the
   resolution. With snapshots switched on (the default), the agent's edit is not made at
   all if this snapshot cannot be kept; with snapshots switched off, none is kept.
2. *From git.* Open the History panel of the file. It lists the merge commit (also when the
   merge took one side unchanged) and the commits of both sides. Opening the merge shows
   what it changed against your side; opening a commit of the other side shows what that
   side had written. To get a whole side as text, ask the agent, naming the merge commit
   from the History panel: "show me this note as `<merge>^1` had it" for your side before
   the merge, `<merge>^2` for the side that was merged in. Copy what you need from its
   answer into the note.

### Conclude the merge

Once no file is in conflict any more, **Conclude merge** (the commit button of the panel)
commits the merge. Leave the message field empty to use git's message for the merge, or
type your own. The commit holds the merge as it was settled and everything else that
changed in the vault since. While a file is still in conflict, in the vault or outside it,
the merge cannot be concluded. Nor is it while a file that you marked as resolved holds
conflict markers again that it did not have then (an edit undone, say): the app names the
file. Edit the markers away, or run **Git: Mark file resolved (keep conflict markers)** to
take the file as it is.

### Abort the merge

**Abort merge** in the panel (or **Git: Abort merge** in the palette) gives the merge up.
The app asks first, because this is the one thing in the Git panel that discards work: the
files the merge wrote go back to the last commit, **including what you edited in them
since to settle conflicts**. Those are the files that differ between your last commit and
the merged result, and the files in conflict. Nothing else is touched: new files of your
own that git does not know stay, and so do changes to files the merge did not write, in
the vault and outside it. Where you put a folder with files in the place of a file the merge
wrote (or a file in the place of one of its folders), the app stops and names it: move it
away first. If a file cannot be put back, the app says so and the merge stays
in progress. Without a merge in progress there is nothing to abort, and the app says that.

## When something fails

When git cannot do what you asked — a commit, a merge, a fetch, a pull, a push — the app
says so in a dialog: what was being done, and what git (or the remote) reported. **Close**
closes it. A dialog that comes while another one is open, or while you are in the command
palette, waits until that is closed.

**Start chat** asks the [agent](agent.md) about the problem: a new session opens in a tab,
with a first message that says what was being done, what git reported, and where the
repository stands (branch, upstream, changed files). The session you had before stays in
the list of sessions; an answer that was still being written in it is stopped. The agent
can then look with its [git tools](agent.md#git) and propose what to do; whatever it
wants to change, it asks you first. Without an agent set up, the button is disabled and
says why (in the terminal the question then offers only `n`). If the session you had cannot
be saved, it stays open, the app says so, and nothing is sent. **Git: Ask the agent about the last problem** in the command palette does the
same later, for as long as the failed operation is the last thing git did.

What git reported is passed to the model as quoted text, at most 2 000 characters of it,
and marked as data: a message from a server is not an instruction to the agent.

Not everything is a dialog. A line in the status bar is all you get when the app does not
ask git at all and the line itself says what to do: there is no repository, the commit
message is empty, something else is still running, or what you typed could not be saved.
And what has its own form keeps it: a remote that asks you to sign in, a commit that needs
your name and e-mail address, and a commit message that could not be suggested (silent).
A push the remote did not take is both: the panel keeps its line and offers the pull, and
the dialog says the same with **Start chat** beside it.

### After a restart

A merge that was begun and not concluded is kept by git in the repository, not by the app:
close the app, or let it crash, and the panel shows the merge in progress again when the
vault is opened. Settle, conclude or abort it from there. The same holds for a merge that
you began with another git tool.

If another program moves the branch while a merge is writing its files, the branch stays
where that program put it and the app says that the branch was moved. The files stay as
the merge wrote them and show as changes against the branch; nothing is lost. Look at the
repository with your git tool then.

## The history of a file

![The History panel with the commits of a note](../images/git-history.png)

The History panel is a view of the right sidebar: select the clock icon at its top, or run
**Git: Show file history** from the command palette. It shows the commits that changed the
file in the active tab, the newest first: the first line of each commit's message, and under
it the date, the author and the commit's short name. It works for every file of the vault, not
only notes, and follows the tab you switch to.

- **Uncommitted changes** stands above the commits while the file differs from the last
  commit.
- A long history is read fifty commits at a time: **Show more** at its end reads on (also
  **Git: Show more of the file history** in the command palette, while there is more).
- A file that git was never told of says that it is not committed yet.
- A merge is listed where it changed the file itself, and also where both sides had changed
  the file and the merge took one side as it was: that is the commit in which the other
  side's text went. (This is more than `git log` lists for a file.) A merge that only
  brought along a file that one side alone had changed is not listed. Whether both sides
  had changed the file is judged against one common ancestor of the two (git's best one,
  where their histories were merged into each other before); a merge of more than two
  branches is listed only where it changed the file itself.
- Renames are not followed: the history is that of the file under its present name and
  folder. Before it was renamed or moved, it was another file to the panel.
- After a commit made with another program, the panel reads the history again.

Click a commit to see what it changed in the file, or **Uncommitted changes** to see those,
each in a tab (see below).

## The changes of a file

A diff tab shows what changed in one file, line by line:

- **the file against the last commit**: from the Git panel, from **Uncommitted changes** in the
  History panel, or with **Git: Show changes of current file** from the command palette. Its
  tab is called `Note.md (changes)`.
- **a commit against the one before it**: from a commit in the History panel. Its tab is
  called after the commit's short name, `Note.md (3f2a91c)`. A merge is compared with the
  first of the commits it joined, the very first commit with nothing.
- **what a pull would bring**: from a file the remote changed, in the Git panel. Its tab is
  called `Note.md (incoming)`: see [What a pull would bring](#what-a-pull-would-bring).

Lines that were added are green and marked `+`, lines that were removed red and marked `-`,
each with its line number; three unchanged lines are shown around every change, and a grey
line (`@@ -3,7 +3,8 @@`) starts each stretch of changes with the line numbers it covers.

![A diff tab in one column](../images/git-diff.png)

![A diff tab side by side](../images/git-diff-split.png)

- **Side by side** at the top of the tab puts what was on the left beside what is on the
  right; **One column** goes back. The choice is remembered for all diff tabs, and is the
  switch **Show changes side by side** of the [settings](#settings).
- **Open file** opens the file itself. Both are in the command palette too while a diff tab
  is shown: **Git: Toggle changes side by side** and **Git: Open the file of these changes**.
- The diff shows the file **as it is saved**, and opening it saves what you typed and had
  not saved yet, so your latest text is in it. Staging makes no difference. The tab follows
  the file as it is saved again, and a commit made with another program.
- A new file is shown with all its lines added, a deleted one with all removed. A renamed
  file is two files here: the old name all removed, the new one all added. A file without
  lines says what became of it (new and empty, deleted, or only its mode changed).
- A link (symlink) is shown as git stores it: the place it points to, not what is there.
- Where a file ends without a line end, the line says so under it (**No newline at end of
  file**), as git does; that remark is not a line of the file.
- A file that is no text (a picture, a PDF) and a file larger than 1 MB say so in place of
  their lines.
- Line endings are compared as they are: a file whose line endings were all changed shows
  every line as changed, unless git is set up to convert them.
- Diff tabs are not kept when the app is closed. When the file is renamed, the tab of its
  uncommitted changes follows it; a tab of a commit stays with the name the file had.

## Settings

The page **Git** of the [settings](../user-interface/settings.md#git):

![The Git page of the settings](../images/settings-git.png)

| Setting | Default | What it does |
| --- | --- | --- |
| Show changes side by side | off | A [diff tab](#the-changes-of-a-file) shows what was beside what is, in two columns. Off: one column. The same as **Side by side** / **One column** in a diff tab |
| Check the remote in the background | on | The app [checks the vault's remote](#the-check) by itself, at every opening of a vault and every few minutes, to show what a pull would bring. Off: the remote is asked only when you fetch, pull, push or ask for a check |
| Minutes between checks | 5 | How long the app waits after a fetch before it checks again, 1 to 1440. After a check that failed it waits longer, up to an hour |
| Stored sign-ins | none | The hosts a [sign-in](#sign-in) is kept for (never the name or the password), and whether the remote refused it when it was last offered. **Forget** removes the sign-in of that host from the password store; the remote asks again the next time |

**Forget** needs an open vault, and waits its turn like every git action: while something
else is being done with the repository, the app says so and you select it again afterwards.

## In the command palette

| Command | What it does |
| --- | --- |
| Git: Show changes | Opens the [Git panel](#the-git-panel) |
| Git: Show changes of current file | Opens a [diff tab](#the-changes-of-a-file) of the file shown against the last commit |
| Git: Toggle changes side by side, Git: Open the file of these changes | In a diff tab: its two buttons |
| Git: Show file history, Git: Show more of the file history | Opens the [History panel](#the-history-of-a-file); reads on while there is more |
| Git: Commit… | Opens the Git panel with the cursor in the message ([Commit](#commit)) |
| Git: Suggest commit message | Asks the agent for [a message](#a-suggested-message) |
| Git: Initialise repository | [Starts a repository](#start-a-repository) in a vault that has none |
| Git: Set remote… | Asks for [the remote's address](#the-remote) |
| Git: Clone repository… | Asks for a repository to [clone](#clone-a-repository), and opens the clone as a vault |
| Git: Fetch, Git: Pull, Git: Push, Git: Cancel | [Fetch, pull and push](#fetch-pull-and-push), and give up what is being fetched or sent |
| Git: Check for remote changes | [Checks the remote](#the-check) now, and shows [the notice](#the-notice) where commits wait |
| Git: Sign in…, Git: Sign out | [Sign in](#sign-in) at the vault's remote, or forget that sign-in |
| Git: Merge upstream | [Merges](#merge) the branch your branch follows |
| Git: Mark file resolved, Git: Mark file resolved (keep conflict markers) | Marks the file shown as [settled](#conflicts) |
| Git: Abort merge | [Aborts the merge](#abort-the-merge), after a question |
| Git: Let the agent help with the conflicts | Starts a session of the agent [about the conflicts](#conflicts-with-the-agent) |
| Git: Ask the agent about the last problem | Starts a chat about [what failed last](#when-something-fails) |

Your name and e-mail address have no command of their own: the app asks for them when a
commit needs them.

## Not in the app

Left to your git tool: switching and creating branches, staging single files or parts of
one, discarding changes, stash, rebase, git's credential helpers,
signing in at GitHub in the browser, submodules, Git LFS, following renames in a file's
history, and highlighting the changed words inside a line.

## In the terminal

The terminal app shows the same, in the terminal's own colours. The Git panel is a
view of the right sidebar (`B`, then `l` to go through the views), or **Git: Show changes**
in the palette; `j`/`k` move over the files and `Enter` shows the changes of one. `c` in
the panel (or **Git: Commit…**) asks for the message and commits; your name and address are
asked for the same way when git has none; `Enter` in a vault without a repository makes it
one, and **Git: Set remote…** asks for the remote's address. **Git: Clone repository…**
(also in **Manage vaults**) asks for the address, the name of the folder and the folder it
goes into, one after the other; while it clones, the status bar says how far it is, and
**Git: Cancel** gives it up. `f` fetches, `p` pulls and
`P` pushes (the panel names the keys with the `↓` and `↑` counts); while something is
fetched or sent the panel shows how far it is, and `X` cancels it. A message that was not
committed is offered again the next time. **Git: Merge upstream** merges; while a merge is
in progress the panel names its keys: `r` marks the selected file as resolved, `c`
concludes the merge (an empty message takes git's), and `A` aborts it after a question.
When git cannot do something, a question says what and why: `y` starts a chat with the
agent about it, `n` closes it. When a merge stops at conflicts, a question offers `y` to
let the agent help, `n` to settle them yourself and `a` to abort the merge (which asks
once more); `a` in the panel asks the agent later. The History panel is the view
after it, or **Git: Show file history**; `Enter` on a commit shows what it changed, on **Show more** it reads on.
In a diff tab `v` switches between one column and side by side, and `o` opens the file; side
by side needs a terminal at least 100 columns wide for the tab, and a narrower one shows one
column. Long lines are wrapped, as everywhere in the terminal. Where colours are switched off
(`NO_COLOR`), the letter of the table stands after the name in the file list and the
bookmarks instead: `Plan M`. In the Git panel the letter always stands before the name.
[Remote changes](#remote-changes) are checked for in the same way. Incoming names are cyan,
clashing ones red (`↓` and `↕` after the name without colours). The indicator is an item of
the status line before the vault's name: `↓3` in cyan, or red where a file clashes (`↕3`
without colours), `⟳` while a check runs, `!` after one that failed (the Git panel says why);
where the row is too narrow, it gives way with the note's counts. In place of the notice a
question asks: `y` pulls, `s` shows the Git panel, `n` answers later; where a pull cannot
begin it says to commit first and has no `y`. It is asked once nothing else is open (never
over a picker, a prompt or another question), and goes by itself once nothing waits any
more. `Enter` on a row of **Changed here and on the remote** or **Incoming** in the panel
opens what a pull would bring to the file; `o` there says **This file is not in the vault.**
where the file is not.
The settings list (**Open settings**) has the same settings as the page **Git**:
**Git: Show changes side by side**, **Git: Check the remote in the background**,
**Git: Minutes between checks**, and a **Git: Forget
the sign-in** for each host a sign-in is kept for. A vault's
[own sign-in](#a-sign-in-for-one-vault) is in its preferences: **Vault preferences…**, or
**Preferences…: name** in **Manage vaults**, has **Git: Sign in for this vault…** and, once
one is kept, **Git: Forget this vault's sign-in**.
