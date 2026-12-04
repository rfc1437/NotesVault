# Git

A vault that is kept in a [git](https://git-scm.com) repository shows which of its files
changed since the last commit. Git is built into the app: no `git` program has to be
installed.

For a vault that is in no repository nothing is coloured, and the Git panel says so.

> [!note]
> Git support is being built. For now the app shows what changed; committing and syncing are
> still done with your git tool.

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

Click a file to open it (`Ctrl`-click, `⌘`-click on a Mac: in a new tab). A deleted file has nothing to open.

When nothing changed since the last commit, the panel says so.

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

A click on a commit does nothing yet.

## In the terminal

The terminal app shows the same, in the terminal's own colours. The Git panel is a
view of the right sidebar (`B`, then `l` to go through the views), or **Git: Show changes**
in the palette; `j`/`k` move over the files and `Enter` opens one. The History panel is the view
after it, or **Git: Show file history**; `Enter` on **Show more** reads on. Where colours are switched off
(`NO_COLOR`), the letter of the table stands after the name in the file list and the
bookmarks instead: `Plan M`. In the Git panel the letter always stands before the name.
