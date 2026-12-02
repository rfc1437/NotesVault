# Install and run

Notes Vault runs on macOS, Windows and Linux. It comes as two programs that share the same
core, settings and vault list:

| Program | What it is |
| --- | --- |
| `notes-vault` | the window |
| `notes-vault-tui` | the same app in a terminal, see [The terminal app](../advanced/terminal.md) |

## Get the app

- **macOS:** open `NotesVault-<version>.dmg` and drag the app to Applications.
- **Windows:** unpack `NotesVault-<version>-windows-<arch>.7z` anywhere and start
  `notes-vault.exe`. Keep the files of the folder together.
- **From source (all systems):** with a recent Rust toolchain, run `cargo run --release` in the
  project folder. The [README](../../README.md#build-and-run) lists what Linux needs to build
  and how the release packages are made.

### Install from the project folder (Windows)

```powershell
.\packaging\install-windows.ps1
```

This takes the programs from the release build (it makes the build when there is none; after
`release-windows.ps1` nothing is compiled again) and puts them into
`%LOCALAPPDATA%\Programs\NotesVault`, with a **Notes Vault** shortcut in the Start menu. Run it
again to update; close Notes Vault first. The folder and the shortcut stay where they are, so
pins keep working. Options:

- `-Destination <folder>`: install somewhere else.
- `-NoShortcut`: leave the Start menu alone.
- `-Target <triple>`, `-KeepSymbols`: as for the release script.

## First start

Without a vault, Notes Vault shows the vault screen. Create a vault or open a folder you already
have: [Create a vault](create-a-vault.md).

To look around first, choose **Help → Open Sandbox Vault**. It opens a sample vault in the
temporary folder of your system, with notes, a canvas and two bases to try things on.

## Command line

```sh
notes-vault                        # the window, with the vault that was open last
notes-vault "notesvault://open?vault=My%20Notes&file=Plan"   # follow a NotesVault URL
notes-vault --tui [VAULT_DIR]      # the terminal app
notes-vault --version
```

See [NotesVault URL](../advanced/notesvault-url.md) for the links.
