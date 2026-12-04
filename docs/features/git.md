# Git

A vault that is kept in a [git](https://git-scm.com) repository shows which of its files
changed since the last commit, and commits them. Git is built into the app: no `git` program
has to be installed.

For a vault that is in no repository nothing is coloured, and the Git panel offers to make
it one.

> [!note]
> Git support is being built. For now the app shows what changed and commits it; sending
> commits to a remote and fetching from it (push, pull) are still done with your git tool.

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

A folder is yellow while any file inside it is changed, open or closed, so a change deep in
the vault is found from the top.

A file is compared with the last commit as a whole. Whether a change is staged makes no
difference, and a change that was undone again shows nothing. Files that the vault's
`.gitignore` leaves out are not shown as changed. Deleted files are not in the file list.

The colours follow the vault as you work: after a save, and after a commit, a checkout or a
pull made with another program, the list is read again within a moment.

## The Git panel

The Git panel is a view of the right sidebar: select the branch icon at its top, or run
**Git: Show changes** from the command palette.

At the top it says where the repository stands:

- the branch that is checked out, or that none is (a detached HEAD)
- the branch it follows on the remote, with `↑` the number of commits you have that the
  remote has not, and `↓` the number the remote has that you have not
- that a merge is in progress, while one is

Below are the changed files, in groups: **Conflicts**, **Changes** (changed and renamed
files), **Added** and **Deleted**. A group without files is not shown. Each file has the
letter and the colour of the table above, and the folder it is in after its name. Deleted
files are listed here, since the file list no longer has them.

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
  submodule or a folder with a `.git` of its own, which stays exactly as the last commit
  has it), and the app's own temporary folders beside a file while it is being saved. The vault's `.trash` and `.obsidian` folders are
  files like any other: add them to `.gitignore` if you do not want them committed.
- In a vault that is a folder of a larger repository, only the vault's files are
  committed. What is staged elsewhere in that repository stays staged and is in no commit
  made here.
- Files kept with **Git LFS** or through any other git filter program, and files git is
  told to store in another encoding (`working-tree-encoding`), cannot be committed here: the
  app cannot run the filter or the conversion, and would commit the file as it is on disk
  where git keeps a small pointer or converted text. Deleting such a file can be committed. A commit that would include such a file is refused and names it; commit
  those with your git tool, or leave them out with `.gitignore`. The panel says when a
  repository uses LFS.
- The field keeps your text while you work elsewhere, until a commit took it. Afterwards
  the panel says which commit was made.
- Git's hooks (`pre-commit`, `commit-msg`…) are **not** run: the app does not start
  programs for git.

A commit is not made, and the app says why, when the message is empty, when nothing
changed, while another git program is working on the repository, while a merge or another
git operation is unfinished (finish it with your git tool; merges in the app come later), and
while no branch is checked out (a detached HEAD: a commit made then would belong to no
branch), and while a file of the vault has a conflict that is not settled (also one left by
a stash or cherry-pick: the file holds both sides, and is not committed like that). A commit that is not made changes nothing, also not what you staged with another
tool.

If another program commits or switches the branch at the very moment of your commit, the app
says that **the repository changed meanwhile** and commits nothing: try again. If that
happens just after your commit was made, or another program holds git's list of staged files
then, your commit stands and the app says that the list could not be brought up to date;
other git tools then show the committed files as staged, and nothing is lost. A file that
another program staged while your commit was made keeps what that program staged.

### Your name and e-mail address

A commit says who made it. Git takes the name and e-mail address from its own settings.
Where it has none, the panel asks for them once and writes them to **this repository's**
settings (not to your user-wide git settings), then makes the commit.

### Start a repository

In a vault that is in no repository, **Initialise repository** in the Git panel (or
**Git: Initialise repository** in the command palette) makes the vault's folder one. No
commit is made for you: all files then show as new, and you commit them as described above.
The first branch gets the name git is set up to give it (`init.defaultBranch`), else `main`.
A vault that is a folder of an existing repository is not made a repository of its own.

### The remote

While a repository has no remote, the panel says so and **Set remote…** (also
**Git: Set remote…** in the palette) takes the address of one, which is kept as `origin`.
Only `https://` addresses are taken in this version; SSH remotes are not supported yet.
Nothing is sent or fetched here: that comes with a later version.

## The history of a file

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
- A merge is listed where it changed the file itself; a merge that took the file from one of
  its sides as it was is not.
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

Lines that were added are green and marked `+`, lines that were removed red and marked `-`,
each with its line number; three unchanged lines are shown around every change, and a grey
line (`@@ -3,7 +3,8 @@`) starts each stretch of changes with the line numbers it covers.

- **Side by side** at the top of the tab puts what was on the left beside what is on the
  right; **One column** goes back. The choice is remembered for all diff tabs.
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

## In the terminal

The terminal app shows the same, in the terminal's own colours. The Git panel is a
view of the right sidebar (`B`, then `l` to go through the views), or **Git: Show changes**
in the palette; `j`/`k` move over the files and `Enter` shows the changes of one. `c` in
the panel (or **Git: Commit…**) asks for the message and commits; your name and address are
asked for the same way when git has none; `Enter` in a vault without a repository makes it
one, and **Git: Set remote…** asks for the remote's address. A message that was not
committed is offered again the next time. The History panel is the view
after it, or **Git: Show file history**; `Enter` on a commit shows what it changed, on **Show more** it reads on.
In a diff tab `v` switches between one column and side by side, and `o` opens the file; side
by side needs a terminal at least 100 columns wide for the tab, and a narrower one shows one
column. Long lines are wrapped, as everywhere in the terminal. Where colours are switched off
(`NO_COLOR`), the letter of the table stands after the name in the file list and the
bookmarks instead: `Plan M`. In the Git panel the letter always stands before the name.
