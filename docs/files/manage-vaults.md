# Manage vaults

You can have any number of vaults, for example one for work and one for yourself. One vault is
open at a time; each remembers its own tabs and which folders of its file tree are collapsed.

## Switch vaults

Select the vault name at the bottom left and choose another vault.

![The vault switcher](../images/vault-switcher.png)

## The vault screen

**Manage vaults…** in that list, the command **Manage vaults**, or **File → Open Vault…** opens
the vault screen. It is also what the app shows when no vault is open.

![The vault screen](../images/vault-manager.png)

- The list on the left has all vaults the app knows, with their folders. Click one to open it.
- **⋯** next to a vault has **Reveal in Finder** / **Show in file manager**,
  [**Preferences…**](#vault-preferences) and **Remove from list**.
- **Create new vault** and **Open folder as vault** are described in
  [Create a vault](../getting-started/create-a-vault.md).
- **Clone a repository** makes a vault of a git repository that is kept elsewhere:
  [Clone a repository](../features/git.md#clone-a-repository).
- **×** at the top right goes back to the open vault.

## Vault preferences

**Preferences…** in the **⋯** menu of a vault opens what is set for that vault alone. The
vault need not be open. For the open vault, the command **Vault preferences…** and the
**Vault preferences…** buttons in the settings open the same panel.

![The preferences of a vault](../images/vault-preferences.png)

**Folders.** Each is a path inside the vault; empty is the top folder of the vault.

| Folder | Default | What it is for |
| --- | --- | --- |
| Template folder location | `Templates` | The notes of this folder are offered by **Insert template**. See [Templates](../features/templates.md). |
| Default location for new attachments | empty | Folder for dropped and pasted files. See [Attachments](../editing/attachments.md). |
| Folder for unique notes | empty | Where [unique notes](../features/daily-notes.md#unique-notes) are made. |

What you type is set when you close the panel. A vault for which you never set a folder
uses the one that an earlier version of the app kept for all vaults.

**Git sign-in.** A user name and a password or token for this vault alone, for the host of
its `https://` remote. The vault then signs in with it, and no longer with the sign-in the
app keeps for that host; other vaults with a remote at the same host are not affected. Use
it when two vaults need different accounts or tokens at the same host. **Sign in for this
vault** keeps it at once, **Forget** removes it, and the vault signs in with the host's
sign-in again. See [Git: Sign in](../features/git.md#sign-in).

These preferences are kept in the app's settings, under the vault's folder, not in the
vault itself. The password or token is kept in the system's password store.

## Remove a vault

**Remove from list** makes the app forget the vault and its tabs. The folder and its files stay
on disk. The vault that is open cannot be removed. A git sign-in the vault had of its own is
forgotten with it.

## Rename or move a vault

Rename or move the folder with the file manager of your system, then open it again with **Open
folder as vault** and remove the old entry from the list.

## Other ways to open a vault

- The command **Open another vault** and **Settings → Vault → Open another vault…** ask for a
  folder.
- **Help → Open Sandbox Vault** opens the sample vault.
- A [NotesVault URL](../advanced/notesvault-url.md) can name the vault to open.
