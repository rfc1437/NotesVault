# Git

A vault that is kept in a [git](https://git-scm.com) repository shows which of its files
changed since the last commit. Git is built into the app: no `git` program has to be
installed.

Nothing of this appears for a vault that is in no repository.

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
| Pink (magenta in the terminal) | `!` | has a merge conflict |

A folder is yellow while any file inside it is changed, open or closed, so a change deep in
the vault is found from the top.

A file is compared with the last commit as a whole. Whether a change is staged makes no
difference, and a change that was undone again shows nothing. Files that the vault's
`.gitignore` leaves out are not shown as changed. Deleted files are not in the file list.

The colours follow the vault as you work: after a save, and after a commit, a checkout or a
pull made with another program, the list is read again within a moment.

## In the terminal

The terminal app shows the same, in the terminal's own colours. Where colours are switched off
(`NO_COLOR`), the letter of the table stands after the name instead: `Plan M`.
