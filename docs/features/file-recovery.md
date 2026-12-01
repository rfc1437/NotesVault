# File recovery

File recovery keeps snapshots of your notes while you edit them, so you can go back to an
earlier version after a mistake.

## How snapshots are made

After a note is saved, a snapshot of it is taken if the last one is older than the **snapshot
interval** and the text has changed since.

| Setting | Default | Range |
| --- | --- | --- |
| Snapshot interval (minutes) | 5 | 1 to 120 |
| Keep for (days) | 7 | 1 to 365 |

Both are in **Settings → File recovery**. Snapshots older than the second setting are removed
when a new snapshot of the same note is taken.

Snapshots are made of notes, not of canvases, bases or attachments.

## Restore a snapshot

1. Run **File recovery: Open saved snapshots**, or open **Settings → File recovery**, or choose
   **More options (⋯) → Open version history**.
2. Choose the note, then one of its snapshots. They are named by date and time.
3. Read the text that is shown.
4. Select **Restore** to put this text in place of the note, or **Copy to clipboard** to take
   only a part of it.

**Restore** replaces the whole note, including changes that are not saved yet.

A note that was deleted stays in the list with its snapshots and can be restored to its old
place.

## Where snapshots are

Outside the vault, in the `recovery` folder of the app's data. See
[How Notes Vault stores data](../files/how-notes-vault-stores-data.md#outside-the-vault). They
are not part of a backup of the vault folder and do not sync with it.

File recovery is a safety net, not a backup. Keep backups of your vault.
